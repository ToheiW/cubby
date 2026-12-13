//! Pure-`serde` peer sync wire protocol DTOs and bootstrap framing helpers (`ADR-0015`).
//!
//! Shared by both the MacBook local HTTPS server (`src-tauri/src/sync_server`) and the
//! mobile `PeerSyncClient` (`crates/cubby-ffi`) with zero HTTP or TLS dependencies inside
//! `cubby-core`.

use serde::{Deserialize, Serialize};

use crate::vault::sync::{
    ApplySyncOpsResult, BlobManifestEntry, InboxReconcileResult, OversizedInboxWarning,
    SyncInboxManifestEntry, SyncOutboxEntry,
};
use crate::vault::VaultError;

pub const SYNC_PROTOCOL_VERSION: u8 = 1;
pub const QR_PAIRING_SCHEMA_VERSION: u8 = 1;
pub const BOOTSTRAP_STREAM_MAGIC: [u8; 4] = *b"CUBB";
pub const MAX_BOOTSTRAP_HEADER_BYTES: usize = 32 * 1024 * 1024;
pub const BONJOUR_SERVICE_TYPE: &str = "_cubby-sync._tcp";
pub const BONJOUR_SERVICE_TYPE_LOCAL: &str = "_cubby-sync._tcp.local.";

/// JSON payload encoded into the live MacBook **Pair / Connect QR Code** (`ADR-0015`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QrPairingPayload {
    pub version: u8,
    pub host: String,
    pub port: u16,
    pub vault_id: String,
    pub cert_fingerprint: String,
    pub pairing_code: String,
    #[serde(default)]
    pub fallback_hosts: Vec<String>,
    pub expires_at: String,
}

/// Request body for `POST /sync/pair` (unauthenticated; authenticated by single-use pairing code).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequest {
    pub pairing_code: String,
    pub device_id: String,
    pub device_name: String,
}

/// Response body for `POST /sync/pair`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResponse {
    pub protocol_version: u8,
    pub bearer_token: String,
    pub vault_id: String,
    pub server_device_id: String,
    pub server_device_name: String,
    pub cert_fingerprint: String,
}

/// Request body for `POST /sync/handshake`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandshakeRequest {
    /// `None` when a freshly paired device has not yet installed a bootstrap snapshot;
    /// `Some(vault_id)` on subsequent incremental syncs (server rejects mismatches with 409).
    #[serde(default)]
    pub vault_id: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub last_pulled_seq: i64,
    pub last_pushed_seq: i64,
}

/// Response body for `POST /sync/handshake`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandshakeResponse {
    pub protocol_version: u8,
    pub vault_id: String,
    pub server_device_id: String,
    pub server_device_name: String,
    pub server_outbox_seq: i64,
    pub server_last_hlc: String,
    pub peer_last_pulled_seq: i64,
    pub peer_last_pushed_seq: i64,
    pub bootstrap_required: bool,
}

/// JSON metadata header framed at the start of `GET /sync/bootstrap` immediately before the raw
/// `VACUUM INTO` SQLite snapshot bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapManifest {
    pub protocol_version: u8,
    pub vault_id: String,
    pub source_device_id: String,
    pub outbox_seq: i64,
    pub last_hlc: String,
    pub db_size_bytes: u64,
    pub db_sha256: String,
    pub blobs: Vec<BlobManifestEntry>,
    #[serde(default)]
    pub oversized_inbox_warnings: Vec<OversizedInboxWarning>,
}

/// Encodes `[magic: 4 bytes ("CUBB")][json_len: u32 BE][utf8 JSON BootstrapManifest]`.
pub fn encode_bootstrap_frame_header(manifest: &BootstrapManifest) -> Result<Vec<u8>, VaultError> {
    let json = serde_json::to_vec(manifest)?;
    if json.len() > MAX_BOOTSTRAP_HEADER_BYTES {
        return Err(VaultError::Validation(format!(
            "Bootstrap manifest header exceeds maximum allowed size ({} bytes)",
            json.len()
        )));
    }
    let len_u32 = u32::try_from(json.len()).map_err(|_| {
        VaultError::Validation("Bootstrap manifest header exceeds u32 length".to_string())
    })?;
    let mut header = Vec::with_capacity(8 + json.len());
    header.extend_from_slice(&BOOTSTRAP_STREAM_MAGIC);
    header.extend_from_slice(&len_u32.to_be_bytes());
    header.extend_from_slice(&json);
    Ok(header)
}

/// Parses the 8-byte prefix `[magic: 4]["CUBB"][json_len: u32 BE]` and returns `json_len`.
pub fn parse_bootstrap_frame_prefix(prefix: &[u8; 8]) -> Result<usize, VaultError> {
    if prefix[0..4] != BOOTSTRAP_STREAM_MAGIC {
        return Err(VaultError::Validation(
            "Invalid bootstrap stream magic header".to_string(),
        ));
    }
    let json_len = u32::from_be_bytes([prefix[4], prefix[5], prefix[6], prefix[7]]) as usize;
    if json_len == 0 || json_len > MAX_BOOTSTRAP_HEADER_BYTES {
        return Err(VaultError::Validation(format!(
            "Invalid bootstrap manifest header length: {json_len}"
        )));
    }
    Ok(json_len)
}

/// Deserializes the UTF-8 JSON `BootstrapManifest` payload from the bootstrap frame header.
pub fn decode_bootstrap_manifest_json(json_bytes: &[u8]) -> Result<BootstrapManifest, VaultError> {
    let manifest: BootstrapManifest = serde_json::from_slice(json_bytes)?;
    Ok(manifest)
}

/// Request body for `POST /sync/ops`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOpsPushRequest {
    pub device_id: String,
    pub device_name: String,
    #[serde(default)]
    pub ops: Vec<SyncOutboxEntry>,
    #[serde(default)]
    pub inbox_entries: Vec<SyncInboxManifestEntry>,
    #[serde(default)]
    pub max_pushed_seq: i64,
}

/// Response body for `POST /sync/ops`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOpsPushResponse {
    pub apply_result: ApplySyncOpsResult,
    pub inbox_result: InboxReconcileResult,
    pub server_outbox_seq: i64,
    pub server_last_hlc: String,
}

/// Response body for `GET /sync/ops?since=<seq>&inbox_since_hlc=<hlc>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOpsPullResponse {
    pub ops: Vec<SyncOutboxEntry>,
    pub inbox_entries: Vec<SyncInboxManifestEntry>,
    pub server_outbox_seq: i64,
    pub server_last_hlc: String,
    #[serde(default)]
    pub oversized_inbox_warnings: Vec<OversizedInboxWarning>,
}

/// Response body for `PUT /sync/blobs/:sha256`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobUploadResponse {
    pub sha256: String,
    pub relative_path: String,
    pub size_bytes: u64,
}

/// Structured JSON error body returned by the sync server on 4xx/5xx responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncErrorResponse {
    pub code: String,
    pub error: String,
}

/// Non-secret Paired Device summary exposed to desktop settings UI (Ticket 05).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PairedDeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub last_synced_at: Option<String>,
    pub paired_at: String,
    pub last_pulled_seq: i64,
    pub last_pushed_seq: i64,
}

/// Live status of MacBook's local sync server exposed to desktop settings UI (Ticket 05).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LocalSyncStatus {
    pub enabled: bool,
    pub running: bool,
    pub vault_id: Option<String>,
    pub host: Option<String>,
    #[serde(default)]
    pub fallback_hosts: Vec<String>,
    pub port: Option<u16>,
    pub cert_fingerprint: Option<String>,
    pub qr_payload: Option<QrPairingPayload>,
    #[serde(default)]
    pub paired_devices: Vec<PairedDeviceInfo>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_frame_header_round_trips_and_rejects_bad_magic() {
        let manifest = BootstrapManifest {
            protocol_version: SYNC_PROTOCOL_VERSION,
            vault_id: "v-1".to_string(),
            source_device_id: "mac-1".to_string(),
            outbox_seq: 42,
            last_hlc: "0000000000000042-0000-mac-1".to_string(),
            db_size_bytes: 16_384,
            db_sha256: "a".repeat(64),
            blobs: vec![],
            oversized_inbox_warnings: vec![],
        };
        let encoded = encode_bootstrap_frame_header(&manifest).expect("encode header");
        let prefix: [u8; 8] = encoded[..8].try_into().expect("8-byte prefix");
        let len = parse_bootstrap_frame_prefix(&prefix).expect("parse prefix");
        assert_eq!(len, encoded.len() - 8);
        let decoded = decode_bootstrap_manifest_json(&encoded[8..]).expect("decode manifest");
        assert_eq!(decoded, manifest);

        let bad_prefix = *b"NOPE\x00\x00\x00\x02";
        assert!(parse_bootstrap_frame_prefix(&bad_prefix).is_err());
    }
}
