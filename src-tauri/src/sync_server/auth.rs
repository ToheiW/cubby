//! Per-Vault Paired Device Bearer token storage (SHA-256 hashes only, mode `0600` strictly
//! outside the Vault folder), single-use 5-minute pairing codes, constant-time verification
//! (`subtle`), and immediate revocation (`ADR-0015`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Duration, Utc};
use cubby_core::vault::compute_bytes_sha256;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::sync_server::tls::{vault_sync_config_dir, write_private_file_atomic};

const CREDENTIALS_FILENAME: &str = "credentials.json";
const SETTINGS_FILENAME: &str = "settings.json";
pub const DEFAULT_PAIRING_CODE_TTL_SECONDS: i64 = 5 * 60;
const MAX_FAILED_PAIRING_ATTEMPTS: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPairedToken {
    pub device_id: String,
    pub device_name: String,
    pub token_sha256_hex: String,
    pub paired_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialsFile {
    #[serde(default)]
    devices: Vec<StoredPairedToken>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSyncSettings {
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct ActivePairingCode {
    pub code: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedPeer {
    pub device_id: String,
    pub device_name: String,
}

/// Thread-safe per-Vault authentication manager for pairing codes and 256-bit Bearer tokens.
/// All credential material is persisted exclusively in `<config_dir>/sync/<vault_id>/credentials.json`
/// (mode `0600`), never inside the Vault folder or `vault.db`.
pub struct SyncAuthStore {
    credentials_path: PathBuf,
    pairing_ttl: Duration,
    state: Mutex<AuthInner>,
}

struct AuthInner {
    devices: Vec<StoredPairedToken>,
    active_pairing: Option<ActivePairingCode>,
    failed_pairing_attempts: u32,
}

impl SyncAuthStore {
    pub fn load(
        config_dir: &Path,
        vault_id: &str,
        pairing_ttl: Duration,
    ) -> Result<Self, String> {
        let dir = vault_sync_config_dir(config_dir, vault_id)?;
        let credentials_path = dir.join(CREDENTIALS_FILENAME);

        let devices = if credentials_path.is_file() {
            let raw = fs::read_to_string(&credentials_path)
                .map_err(|e| format!("Failed to read sync credentials: {e}"))?;
            let parsed: CredentialsFile = serde_json::from_str(&raw)
                .map_err(|e| format!("Failed to parse sync credentials: {e}"))?;
            parsed.devices
        } else {
            Vec::new()
        };

        Ok(Self {
            credentials_path,
            pairing_ttl,
            state: Mutex::new(AuthInner {
                devices,
                active_pairing: None,
                failed_pairing_attempts: 0,
            }),
        })
    }

    /// Returns the currently active non-expired pairing code, or generates a fresh single-use
    /// pairing code if none is active or the previous code has expired.
    pub fn current_or_generate_pairing_code(&self) -> Result<ActivePairingCode, String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "Sync auth lock poisoned".to_string())?;
        let now = Utc::now();
        if let Some(ref existing) = guard.active_pairing {
            if existing.expires_at > now {
                return Ok(existing.clone());
            }
        }
        let fresh = ActivePairingCode {
            code: generate_pairing_code_string()?,
            expires_at: now + self.pairing_ttl,
        };
        guard.active_pairing = Some(fresh.clone());
        guard.failed_pairing_attempts = 0;
        Ok(fresh)
    }

    /// Unconditionally replaces the active pairing code with a brand-new single-use code.
    pub fn regenerate_pairing_code(&self) -> Result<ActivePairingCode, String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "Sync auth lock poisoned".to_string())?;
        let fresh = ActivePairingCode {
            code: generate_pairing_code_string()?,
            expires_at: Utc::now() + self.pairing_ttl,
        };
        guard.active_pairing = Some(fresh.clone());
        guard.failed_pairing_attempts = 0;
        Ok(fresh)
    }

    /// Validates `submitted_code` in constant time, verifies it has not expired, consumes it
    /// atomically (single-use!), mints a fresh 256-bit Bearer token, persists ONLY its SHA-256
    /// hash to `credentials.json` (`0600`), and returns `(raw_bearer_token, stored_record)`.
    pub fn consume_pairing_code_and_issue_token(
        &self,
        submitted_code: &str,
        device_id: &str,
        device_name: &str,
    ) -> Result<Option<(String, StoredPairedToken)>, String> {
        let trimmed_id = device_id.trim();
        if !is_valid_sync_device_id(trimmed_id) {
            return Err(
                "device_id must be 1..=128 non-whitespace, non-control characters".to_string(),
            );
        }
        let clean_name: String = if device_name.trim().is_empty() {
            trimmed_id.to_string()
        } else {
            device_name.trim().chars().take(128).collect()
        };

        let mut guard = self
            .state
            .lock()
            .map_err(|_| "Sync auth lock poisoned".to_string())?;

        let now = Utc::now();
        let Some(ref active) = guard.active_pairing else {
            return Ok(None);
        };
        if active.expires_at <= now {
            guard.active_pairing = None;
            guard.failed_pairing_attempts = 0;
            return Ok(None);
        }

        // Normalize whitespace/hyphens and compare fixed-length SHA-256 digests in constant time
        // so length mismatches never leak timing information.
        let expected_hash = compute_bytes_sha256(normalize_pairing_code(&active.code).as_bytes());
        let provided_hash = compute_bytes_sha256(normalize_pairing_code(submitted_code).as_bytes());
        let matches: bool = expected_hash
            .as_bytes()
            .ct_eq(provided_hash.as_bytes())
            .into();
        if !matches {
            guard.failed_pairing_attempts = guard.failed_pairing_attempts.saturating_add(1);
            if guard.failed_pairing_attempts >= MAX_FAILED_PAIRING_ATTEMPTS {
                // Invalidate active pairing code after repeated bad guesses (brute-force protection).
                guard.active_pairing = None;
                guard.failed_pairing_attempts = 0;
            }
            return Ok(None);
        }

        // Consume single-use pairing code immediately before issuing token.
        guard.active_pairing = None;
        guard.failed_pairing_attempts = 0;

        let raw_token = generate_256bit_hex_token()?;
        let token_sha256_hex = compute_bytes_sha256(raw_token.as_bytes());
        let paired_at = now.to_rfc3339();
        let record = StoredPairedToken {
            device_id: trimmed_id.to_string(),
            device_name: clean_name,
            token_sha256_hex,
            paired_at,
        };

        // Replace any prior token for the same device_id so re-pairing rotates credentials cleanly.
        guard.devices.retain(|d| d.device_id != trimmed_id);
        guard.devices.push(record.clone());
        persist_credentials(&self.credentials_path, &guard.devices)?;

        Ok(Some((raw_token, record)))
    }

    /// Authenticates an `Authorization: Bearer <token>` token by hashing it with SHA-256 and
    /// scanning all active Paired Device hashes in constant time.
    pub fn verify_bearer_token(&self, raw_token: &str) -> Result<Option<AuthenticatedPeer>, String> {
        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let candidate_hash = compute_bytes_sha256(trimmed.as_bytes());
        let guard = self
            .state
            .lock()
            .map_err(|_| "Sync auth lock poisoned".to_string())?;

        let mut matched: Option<AuthenticatedPeer> = None;
        for dev in &guard.devices {
            let eq: bool = dev
                .token_sha256_hex
                .as_bytes()
                .ct_eq(candidate_hash.as_bytes())
                .into();
            if eq {
                matched = Some(AuthenticatedPeer {
                    device_id: dev.device_id.clone(),
                    device_name: dev.device_name.clone(),
                });
            }
        }
        Ok(matched)
    }

    /// Returns a snapshot of all currently authorized Paired Devices (hashes stripped for callers
    /// that only need metadata, or full records internally).
    pub fn list_authorized_devices(&self) -> Result<Vec<StoredPairedToken>, String> {
        let guard = self
            .state
            .lock()
            .map_err(|_| "Sync auth lock poisoned".to_string())?;
        Ok(guard.devices.clone())
    }

    /// Immediately revokes `device_id`, persisting the updated `credentials.json` so subsequent
    /// requests carrying its Bearer token are rejected with `401 Unauthorized`.
    pub fn revoke_device(&self, device_id: &str) -> Result<bool, String> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "Sync auth lock poisoned".to_string())?;
        let before = guard.devices.len();
        guard.devices.retain(|d| d.device_id != device_id);
        let removed = guard.devices.len() < before;
        if removed {
            persist_credentials(&self.credentials_path, &guard.devices)?;
        }
        Ok(removed)
    }
}

pub fn load_vault_sync_settings(
    config_dir: &Path,
    vault_id: &str,
) -> Result<VaultSyncSettings, String> {
    let dir = vault_sync_config_dir(config_dir, vault_id)?;
    let path = dir.join(SETTINGS_FILENAME);
    if !path.is_file() {
        return Ok(VaultSyncSettings::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read sync settings {}: {e}", path.display()))?;
    serde_json::from_str(&raw)
        .map_err(|e| format!("Failed to parse sync settings {}: {e}", path.display()))
}

pub fn save_vault_sync_settings(
    config_dir: &Path,
    vault_id: &str,
    settings: &VaultSyncSettings,
) -> Result<(), String> {
    let dir = vault_sync_config_dir(config_dir, vault_id)?;
    let path = dir.join(SETTINGS_FILENAME);
    let raw = serde_json::to_vec_pretty(settings)
        .map_err(|e| format!("Failed to serialize sync settings: {e}"))?;
    write_private_file_atomic(&path, &raw)
}

fn persist_credentials(path: &Path, devices: &[StoredPairedToken]) -> Result<(), String> {
    let payload = CredentialsFile {
        devices: devices.to_vec(),
    };
    let raw = serde_json::to_vec_pretty(&payload)
        .map_err(|e| format!("Failed to serialize sync credentials: {e}"))?;
    write_private_file_atomic(path, &raw)
}

/// Validates a peer `device_id` consistently with `HlcTimestamp::validate_device_id`
/// (1..=128 bytes, no whitespace or control characters).
pub fn is_valid_sync_device_id(device_id: &str) -> bool {
    !device_id.is_empty()
        && device_id.len() <= 128
        && !device_id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
}

fn normalize_pairing_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Generates a 128-bit entropy human-readable pairing code (grouped Crockford-like uppercase
/// alphanumeric `XXXX-XXXX-XXXX-XXXX`, 16 chars from 32-char unambiguous alphabet = 80 bits of
/// single-use 5-minute TTL entropy; easily scannable via QR or typed manually if needed).
fn generate_pairing_code_string() -> Result<String, String> {
    const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 16];
    rng.fill(&mut bytes)
        .map_err(|_| "Failed to generate random pairing code".to_string())?;
    let mut out = String::with_capacity(19);
    for (idx, b) in bytes.iter().enumerate() {
        if idx > 0 && idx % 4 == 0 {
            out.push('-');
        }
        out.push(ALPHABET[(b & 0x1f) as usize] as char);
    }
    Ok(out)
}

/// Generates a cryptographically secure 256-bit (64 lowercase hex char) Bearer token.
fn generate_256bit_hex_token() -> Result<String, String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 32];
    rng.fill(&mut bytes)
        .map_err(|_| "Failed to generate 256-bit Bearer token".to_string())?;
    let mut out = String::with_capacity(64);
    for &b in &bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    Ok(out)
}
