//! Async pinned-TLS `PeerSyncClient` for iPhone ↔ MacBook zero-cloud Vault sync (`ADR-0015`).
//!
//! Uses `reqwest` + `rustls` with `.no_proxy()` and constant-time leaf certificate SHA-256
//! fingerprint pinning, streaming 64 KiB chunked blob/bootstrap transfers, determinate
//! `X / Y files` progress callbacks, oversized Inbox (> 250 MB) soft warnings, and cooperative
//! cancellation for iOS `beginBackgroundTask` expiration handlers.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use cubby_core::vault::trash::SoftDeleteTrashAdapter;
use cubby_core::vault::{
    compute_file_sha256, decode_bootstrap_manifest_json,
    install_bootstrap_snapshot_for_device_with_trash, parse_bootstrap_frame_prefix,
    validate_sha256_hex, validate_vault_blob_relative_path, verify_ancestors_no_symlinks,
    BlobKind, BlobManifestEntry, BlobRetentionPolicy, BootstrapManifest, HandshakeRequest,
    HandshakeResponse, OversizedInboxWarning, PairRequest, PairResponse, RemoteApplyContext,
    SyncErrorResponse, SyncOpsPullResponse, SyncOpsPushRequest, SyncOpsPushResponse,
    MAX_BOOTSTRAP_HEADER_BYTES, OVERSIZED_INBOX_WARNING_BYTES, VAULT_ASSETS_DIRNAME,
    VAULT_CLASSROOM_PHOTOS_DIRNAME, VAULT_DB_FILENAME, VAULT_INBOX_DIRNAME,
};
use futures_util::StreamExt;
use reqwest::header::CONTENT_LENGTH;
use reqwest::{Body, Client, Response, StatusCode};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::Notify;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::error::CubbyFfiError;
use crate::{init_process_hygiene, open_mobile_vault};
use crate::models::{
    MobileOversizedInboxWarning, MobilePairResult, PeerSyncConfig, SyncPhase, SyncProgress,
    SyncSummary,
};
use crate::printing::{
    FfiOfficePdfCacheEntry, FfiOfficePdfSyncResult, FfiPrintProvisioningPayload,
};
use crate::tls::build_pinned_client_config;

const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
/// Maximum aggregate size of the out-of-Vault iPhone Office print PDF cache (150 MiB).
const MAX_OFFICE_PDF_CACHE_BYTES: u64 = 150 * 1024 * 1024;
/// Upper bound when downloading a ClassroomPhoto blob whose SQLite table omits `size_bytes`
/// (e.g. unhydrated student avatars or activity covers during incremental sync).
const MAX_UNKNOWN_SIZE_CLASSROOM_BLOB_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const OFFICE_PDF_MANIFEST_FILENAME: &str = "manifest.json";
const OFFICE_PDF_SHA_HEADER: &str = "x-cubby-pdf-sha256";

/// Cooperative cancellation handle passed into `PeerSyncClient::sync_with_peer` so iOS
/// `UIApplication.beginBackgroundTask`'s `expirationHandler` can cleanly abort in-flight syncs.
#[derive(uniffi::Object)]
pub struct SyncCancellationToken {
    cancelled: AtomicBool,
    notify: Notify,
}

impl Default for SyncCancellationToken {
    fn default() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }
}

#[uniffi::export]
impl SyncCancellationToken {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Signals cancellation immediately (safe to call synchronously from any thread/actor).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl SyncCancellationToken {
    pub(crate) async fn wait_cancelled(&self) {
        let notified = self.notify.notified();
        if self.cancelled.load(Ordering::SeqCst) {
            return;
        }
        notified.await;
    }
}

/// Foreign callback interface implemented in Swift to receive determinate sync progress updates.
#[uniffi::export(with_foreign)]
pub trait SyncProgressCallback: Send + Sync {
    fn on_progress(&self, progress: SyncProgress);
}

/// RAII temp-file cleanup guard ensuring interrupted/cancelled transfers never leave stray files.
struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn format_base_url(host: &str, port: u16) -> Result<String, CubbyFfiError> {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed.contains('/') || trimmed.contains(char::is_whitespace) {
        return Err(CubbyFfiError::Validation {
            message: format!("Invalid sync host: '{host}'"),
        });
    }
    if port == 0 {
        return Err(CubbyFfiError::Validation {
            message: "Sync port must be greater than 0".to_string(),
        });
    }
    if trimmed.contains(':') && !trimmed.starts_with('[') {
        Ok(format!("https://[{trimmed}]:{port}"))
    } else {
        Ok(format!("https://{trimmed}:{port}"))
    }
}

fn percent_encode_query_value(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        let is_unreserved = matches!(
            b,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~'
        );
        if is_unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn build_pinned_reqwest_client(
    cert_fingerprint: &str,
) -> Result<(Client, Arc<AtomicBool>), CubbyFfiError> {
    let (tls_cfg, pin_mismatch) = build_pinned_client_config(cert_fingerprint)?;
    let client = Client::builder()
        .no_proxy()
        .use_preconfigured_tls(tls_cfg)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Failed to construct pinned-TLS HTTP client: {e}"),
        })?;
    Ok((client, pin_mismatch))
}

fn classify_reqwest_error(err: reqwest::Error, pin_mismatch: &AtomicBool) -> CubbyFfiError {
    let mut chain = err.to_string();
    let mut src = std::error::Error::source(&err);
    while let Some(cause) = src {
        chain.push_str(": ");
        chain.push_str(&cause.to_string());
        src = cause.source();
    }
    if pin_mismatch.load(Ordering::SeqCst) {
        return CubbyFfiError::TlsPinMismatch {
            message: format!(
                "Server TLS certificate does not match pinned SHA-256 fingerprint: {chain}"
            ),
        };
    }
    CubbyFfiError::Network { message: chain }
}

async fn map_http_error(resp: Response) -> CubbyFfiError {
    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    let parsed = serde_json::from_str::<SyncErrorResponse>(&body_text).ok();
    let (code, message) = match parsed {
        Some(err_resp) => (Some(err_resp.code), err_resp.error),
        None => {
            let msg = if body_text.trim().is_empty() {
                format!("HTTP {}", status.as_u16())
            } else {
                format!("HTTP {}: {}", status.as_u16(), body_text.trim())
            };
            (None, msg)
        }
    };

    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => CubbyFfiError::Unauthorized { message },
        StatusCode::CONFLICT => CubbyFfiError::VaultMismatch { message },
        StatusCode::NOT_FOUND => CubbyFfiError::NotFound { message },
        StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE => {
            if code.as_deref() == Some("sha256_mismatch") {
                CubbyFfiError::IntegrityError { message }
            } else {
                CubbyFfiError::Validation { message }
            }
        }
        _ => CubbyFfiError::Network { message },
    }
}

fn check_cancelled(cancel: Option<&Arc<SyncCancellationToken>>) -> Result<(), CubbyFfiError> {
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(CubbyFfiError::Cancelled {
            message: "Sync cancelled".to_string(),
        });
    }
    Ok(())
}

async fn run_cancellable<T, Fut>(
    cancel: Option<&Arc<SyncCancellationToken>>,
    fut: Fut,
) -> Result<T, CubbyFfiError>
where
    Fut: std::future::Future<Output = Result<T, CubbyFfiError>>,
{
    check_cancelled(cancel)?;
    match cancel {
        Some(token) => {
            tokio::select! {
                biased;
                _ = token.wait_cancelled() => Err(CubbyFfiError::Cancelled {
                    message: "Sync cancelled".to_string(),
                }),
                res = fut => res,
            }
        }
        None => fut.await,
    }
}

fn emit_progress(cb: Option<&Arc<dyn SyncProgressCallback>>, progress: SyncProgress) {
    if let Some(callback) = cb {
        callback.on_progress(progress);
    }
}

fn map_oversized_warnings(
    warnings: impl IntoIterator<Item = OversizedInboxWarning>,
) -> Vec<MobileOversizedInboxWarning> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for w in warnings {
        if seen.insert(w.relative_path.clone()) {
            out.push(MobileOversizedInboxWarning {
                relative_path: w.relative_path,
                size_bytes: w.size_bytes,
                threshold_bytes: w.threshold_bytes,
            });
        }
    }
    out
}

fn u32_saturating(val: usize) -> u32 {
    u32::try_from(val).unwrap_or(u32::MAX)
}

/// Pinned-TLS HTTP sync client exported over UniFFI (`async_runtime = "tokio"`).
#[derive(uniffi::Object)]
pub struct PeerSyncClient;

#[uniffi::export(async_runtime = "tokio")]
impl PeerSyncClient {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        init_process_hygiene();
        Arc::new(Self)
    }

    /// Pairs this mobile device with MacBook's local sync server using a single-use QR pairing
    /// code over pinned TLS (`POST /sync/pair`), returning a 256-bit Bearer token + `vault_id`.
    pub async fn pair(
        &self,
        host: String,
        port: u16,
        cert_fingerprint: String,
        pairing_code: String,
        device_id: String,
        device_name: String,
    ) -> Result<MobilePairResult, CubbyFfiError> {
        init_process_hygiene();
        let base_url = format_base_url(&host, port)?;
        let (client, pin_mismatch) = build_pinned_reqwest_client(&cert_fingerprint)?;

        let resp = client
            .post(format!("{base_url}/sync/pair"))
            .json(&PairRequest {
                pairing_code,
                device_id,
                device_name,
            })
            .send()
            .await
            .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;

        if !resp.status().is_success() {
            return Err(map_http_error(resp).await);
        }

        let paired = resp
            .json::<PairResponse>()
            .await
            .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;

        Ok(MobilePairResult {
            protocol_version: paired.protocol_version,
            bearer_token: paired.bearer_token,
            vault_id: paired.vault_id,
            server_device_id: paired.server_device_id,
            server_device_name: paired.server_device_name,
            cert_fingerprint: paired.cert_fingerprint,
        })
    }

    /// Executes a full handshake + either initial `CUBB` bootstrap snapshot install OR incremental
    /// bidirectional op/Inbox/blob sync against MacBook's local sync server.
    pub async fn sync_with_peer(
        &self,
        vault_path: String,
        config: PeerSyncConfig,
        progress_callback: Option<Arc<dyn SyncProgressCallback>>,
        cancel_token: Option<Arc<SyncCancellationToken>>,
    ) -> Result<SyncSummary, CubbyFfiError> {
        init_process_hygiene();
        check_cancelled(cancel_token.as_ref())?;

        let trimmed_path = vault_path.trim();
        if trimmed_path.is_empty() {
            return Err(CubbyFfiError::Validation {
                message: "Vault path cannot be empty".to_string(),
            });
        }
        let vault_root = PathBuf::from(trimmed_path);
        let base_url = format_base_url(&config.host, config.port)?;
        let (client, pin_mismatch) = build_pinned_reqwest_client(&config.cert_fingerprint)?;
        let oversized_threshold = config
            .oversized_inbox_threshold_bytes
            .unwrap_or(OVERSIZED_INBOX_WARNING_BYTES);

        emit_progress(
            progress_callback.as_ref(),
            SyncProgress {
                phase: SyncPhase::Handshaking,
                completed_files: 0,
                total_files: 0,
                transferred_bytes: 0,
                total_bytes: 0,
                current_item: None,
            },
        );

        // Inspect local Vault state on blocking pool before handshake.
        let root_for_inspect = vault_root.clone();
        let local_state = tokio::task::spawn_blocking(move || {
            inspect_local_vault_state(&root_for_inspect)
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Inspect local Vault task panicked: {e}"),
        })??;

        let handshake_req = HandshakeRequest {
            vault_id: local_state.handshake_vault_id.clone(),
            device_id: config.device_id.clone(),
            device_name: config.device_name.clone(),
            last_pulled_seq: local_state.last_pulled_seq,
            last_pushed_seq: local_state.last_pushed_seq,
        };

        let hs: HandshakeResponse = run_cancellable(cancel_token.as_ref(), async {
            let resp = client
                .post(format!("{base_url}/sync/handshake"))
                .bearer_auth(&config.bearer_token)
                .json(&handshake_req)
                .send()
                .await
                .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;
            if !resp.status().is_success() {
                return Err(map_http_error(resp).await);
            }
            resp.json::<HandshakeResponse>()
                .await
                .map_err(|e| classify_reqwest_error(e, &pin_mismatch))
        })
        .await?;

        if let Some(ref expected) = config.expected_vault_id {
            if expected != &hs.vault_id {
                return Err(CubbyFfiError::VaultMismatch {
                    message: format!(
                        "Expected Vault '{}' but peer is serving Vault '{}'",
                        expected, hs.vault_id
                    ),
                });
            }
        }

        if hs.bootstrap_required {
            self.run_bootstrap(
                &client,
                &pin_mismatch,
                &base_url,
                &vault_root,
                &config,
                &hs,
                oversized_threshold,
                progress_callback.as_ref(),
                cancel_token.as_ref(),
            )
            .await
        } else {
            self.run_incremental_sync(
                &client,
                &pin_mismatch,
                &base_url,
                &vault_root,
                &config,
                &hs,
                oversized_threshold,
                progress_callback.as_ref(),
                cancel_token.as_ref(),
            )
            .await
        }
    }

    /// Fetches MacBook-provisioned networked printers and opaque Konica Minolta PJL auth lines
    /// (`GET /v1/sync/print-provisioning`) over the pinned-TLS bearer-authenticated sync channel.
    ///
    /// Returns `Ok(None)` softly if the paired MacBook returns `404 Not Found` (older Mac version
    /// that does not yet expose direct mobile print provisioning).
    pub async fn fetch_print_provisioning(
        &self,
        config: PeerSyncConfig,
        cancel_token: Option<Arc<SyncCancellationToken>>,
    ) -> Result<Option<FfiPrintProvisioningPayload>, CubbyFfiError> {
        init_process_hygiene();
        check_cancelled(cancel_token.as_ref())?;

        let base_url = format_base_url(&config.host, config.port)?;
        let (client, pin_mismatch) = build_pinned_reqwest_client(&config.cert_fingerprint)?;

        run_cancellable(cancel_token.as_ref(), async {
            let resp = client
                .get(format!("{base_url}/v1/sync/print-provisioning"))
                .bearer_auth(&config.bearer_token)
                .send()
                .await
                .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;

            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !resp.status().is_success() {
                return Err(map_http_error(resp).await);
            }

            let payload = resp
                .json::<FfiPrintProvisioningPayload>()
                .await
                .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;
            Ok(Some(payload))
        })
        .await
    }

    /// Syncs the scheduled-week (+ already-cached) Office PDF manifest and downloads any missing
    /// or changed PDFs into the bounded out-of-Vault `cache_dir` (`GET /v1/sync/office-print-pdfs`
    /// + `GET /v1/sync/office-print-pdfs/{asset_id}`), verifying `X-Cubby-Pdf-Sha256` and pruning
    /// stale entries not in the latest manifest.
    ///
    /// Returns `Ok(None)` softly if the paired MacBook returns `404 Not Found`.
    pub async fn sync_office_print_pdfs(
        &self,
        config: PeerSyncConfig,
        cache_dir: String,
        today_iso: Option<String>,
        cancel_token: Option<Arc<SyncCancellationToken>>,
    ) -> Result<Option<FfiOfficePdfSyncResult>, CubbyFfiError> {
        init_process_hygiene();
        check_cancelled(cancel_token.as_ref())?;

        let trimmed_cache = cache_dir.trim();
        if trimmed_cache.is_empty() {
            return Err(CubbyFfiError::Validation {
                message: "Office PDF cache directory cannot be empty".to_string(),
            });
        }
        let cache_root = PathBuf::from(trimmed_cache);
        let base_url = format_base_url(&config.host, config.port)?;
        let (client, pin_mismatch) = build_pinned_reqwest_client(&config.cert_fingerprint)?;

        let manifest_url = match today_iso.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(today) => format!(
                "{base_url}/v1/sync/office-print-pdfs?today={}",
                percent_encode_query_value(today)
            ),
            None => format!("{base_url}/v1/sync/office-print-pdfs"),
        };

        let manifest: WireOfficePrintPdfManifest = match run_cancellable(cancel_token.as_ref(), async {
            let resp = client
                .get(&manifest_url)
                .bearer_auth(&config.bearer_token)
                .send()
                .await
                .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;

            if resp.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if !resp.status().is_success() {
                return Err(map_http_error(resp).await);
            }

            let parsed = resp
                .json::<WireOfficePrintPdfManifest>()
                .await
                .map_err(|e| classify_reqwest_error(e, &pin_mismatch))?;
            Ok(Some(parsed))
        })
        .await?
        {
            Some(m) => m,
            None => return Ok(None),
        };

        let cache_root_create = cache_root.clone();
        tokio::task::spawn_blocking(move || {
            fs::create_dir_all(&cache_root_create).map_err(|e| CubbyFfiError::Io {
                message: format!("Failed to create Office PDF cache directory: {e}"),
            })
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Create Office PDF cache dir task panicked: {e}"),
        })??;

        let mut retained_entries: Vec<FfiOfficePdfCacheEntry> = Vec::new();
        let mut retained_filenames: HashSet<String> = HashSet::new();
        let mut total_cache_bytes: u64 = 0;
        let mut downloaded_count: u32 = 0;

        for entry in &manifest.entries {
            check_cancelled(cancel_token.as_ref())?;
            if !is_safe_office_asset_id(&entry.asset_id) {
                continue;
            }
            if validate_sha256_hex(&entry.pdf_sha256).is_err()
                || validate_sha256_hex(&entry.source_sha256).is_err()
            {
                continue;
            }
            if total_cache_bytes.saturating_add(entry.pdf_size_bytes) > MAX_OFFICE_PDF_CACHE_BYTES {
                continue;
            }

            let filename = format!("{}.pdf", entry.asset_id);
            let final_path = cache_root.join(&filename);

            // Reuse already-cached verified PDF when SHA-256 matches.
            let check_path = final_path.clone();
            let expected_sha = entry.pdf_sha256.clone();
            let already_valid = tokio::task::spawn_blocking(move || {
                match fs::symlink_metadata(&check_path) {
                    Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                        compute_file_sha256(&check_path)
                            .map(|sha| sha.eq_ignore_ascii_case(&expected_sha))
                            .unwrap_or(false)
                    }
                    _ => false,
                }
            })
            .await
            .unwrap_or(false);

            if !already_valid {
                let downloaded_ok = download_verified_office_pdf(
                    &client,
                    &pin_mismatch,
                    &base_url,
                    &config.bearer_token,
                    &cache_root,
                    &entry.asset_id,
                    &entry.pdf_sha256,
                    cancel_token.as_ref(),
                )
                .await?;
                if !downloaded_ok {
                    continue;
                }
                downloaded_count = downloaded_count.saturating_add(1);
            }

            total_cache_bytes = total_cache_bytes.saturating_add(entry.pdf_size_bytes);
            retained_filenames.insert(filename);
            retained_entries.push(FfiOfficePdfCacheEntry {
                asset_id: entry.asset_id.clone(),
                source_sha256: entry.source_sha256.clone(),
                pdf_sha256: entry.pdf_sha256.clone(),
                pdf_size_bytes: entry.pdf_size_bytes,
                converted_at: entry.converted_at.clone(),
                local_pdf_path: final_path.to_string_lossy().into_owned(),
            });
        }

        // Prune stale `.pdf` files and persist `manifest.json` atomically.
        let cache_root_prune = cache_root.clone();
        let entries_for_manifest = retained_entries.clone();
        let pruned_count = tokio::task::spawn_blocking(move || -> Result<u32, CubbyFfiError> {
            let mut pruned = 0u32;
            if let Ok(read_dir) = fs::read_dir(&cache_root_prune) {
                for dir_entry in read_dir.flatten() {
                    let path = dir_entry.path();
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if name.ends_with(".pdf") && !retained_filenames.contains(name) {
                        if fs::remove_file(&path).is_ok() {
                            pruned = pruned.saturating_add(1);
                        }
                    }
                }
            }

            let manifest_tmp =
                cache_root_prune.join(format!(".manifest-{}.tmp", Uuid::new_v4()));
            let manifest_final = cache_root_prune.join(OFFICE_PDF_MANIFEST_FILENAME);
            let bytes = serde_json::to_vec_pretty(&entries_for_manifest).map_err(|e| {
                CubbyFfiError::Internal {
                    message: format!("Failed to serialize Office PDF cache manifest: {e}"),
                }
            })?;
            fs::write(&manifest_tmp, &bytes).map_err(|e| CubbyFfiError::Io {
                message: format!("Failed to write Office PDF cache manifest: {e}"),
            })?;
            fs::rename(&manifest_tmp, &manifest_final).map_err(|e| CubbyFfiError::Io {
                message: format!("Failed to install Office PDF cache manifest: {e}"),
            })?;
            Ok(pruned)
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Prune Office PDF cache task panicked: {e}"),
        })??;

        Ok(Some(FfiOfficePdfSyncResult {
            today: manifest.today,
            current_week_start: manifest.current_week_start,
            next_week_start: manifest.next_week_start,
            entries: retained_entries,
            downloaded_count,
            pruned_count,
        }))
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireOfficePrintPdfEntry {
    asset_id: String,
    source_sha256: String,
    pdf_sha256: String,
    pdf_size_bytes: u64,
    converted_at: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireOfficePrintPdfManifest {
    #[allow(dead_code)]
    schema_version: u32,
    today: String,
    current_week_start: String,
    next_week_start: String,
    #[serde(default)]
    entries: Vec<WireOfficePrintPdfEntry>,
}

fn is_safe_office_asset_id(asset_id: &str) -> bool {
    !asset_id.is_empty()
        && asset_id.len() <= 128
        && asset_id != "."
        && asset_id != ".."
        && !asset_id.contains("..")
        && !asset_id.contains('/')
        && !asset_id.contains('\\')
        && !asset_id.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[allow(clippy::too_many_arguments)]
async fn download_verified_office_pdf(
    client: &Client,
    pin_mismatch: &AtomicBool,
    base_url: &str,
    bearer_token: &str,
    cache_root: &Path,
    asset_id: &str,
    expected_pdf_sha256: &str,
    cancel: Option<&Arc<SyncCancellationToken>>,
) -> Result<bool, CubbyFfiError> {
    let encoded_id = percent_encode_query_value(asset_id);
    let url = format!("{base_url}/v1/sync/office-print-pdfs/{encoded_id}");

    let resp = run_cancellable(cancel, async {
        client
            .get(&url)
            .bearer_auth(bearer_token)
            .send()
            .await
            .map_err(|e| classify_reqwest_error(e, pin_mismatch))
    })
    .await?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(false);
    }
    if !resp.status().is_success() {
        return Err(map_http_error(resp).await);
    }

    if let Some(header_val) = resp.headers().get(OFFICE_PDF_SHA_HEADER) {
        let header_str = header_val.to_str().unwrap_or("").trim();
        if !header_str.eq_ignore_ascii_case(expected_pdf_sha256) {
            return Err(CubbyFfiError::IntegrityError {
                message: format!(
                    "Office PDF header SHA-256 mismatch for '{asset_id}': expected {expected_pdf_sha256}, got {header_str}"
                ),
            });
        }
    }

    let tmp_path = cache_root.join(format!(".office-pdf-dl-{}.tmp", Uuid::new_v4()));
    let final_path = cache_root.join(format!("{asset_id}.pdf"));
    let mut guard = TempFileGuard::new(tmp_path.clone());

    let mut tmp_file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to create Office PDF temp file: {e}"),
        })?;

    let mut hasher = Sha256::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = run_cancellable(cancel, async {
        Ok(stream.next().await)
    })
    .await?
    {
        let chunk = chunk_res.map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
        hasher.update(&chunk);
        tmp_file.write_all(&chunk).await.map_err(|e| CubbyFfiError::Io {
            message: format!("Failed writing Office PDF chunk: {e}"),
        })?;
    }

    tmp_file.flush().await.map_err(|e| CubbyFfiError::Io {
        message: format!("Failed flushing Office PDF temp file: {e}"),
    })?;
    tmp_file.sync_all().await.map_err(|e| CubbyFfiError::Io {
        message: format!("Failed syncing Office PDF temp file: {e}"),
    })?;
    drop(tmp_file);

    let actual_sha = hex_lower(&hasher.finalize());
    if !actual_sha.eq_ignore_ascii_case(expected_pdf_sha256) {
        return Err(CubbyFfiError::IntegrityError {
            message: format!(
                "Office PDF SHA-256 mismatch for '{asset_id}': expected {expected_pdf_sha256}, got {actual_sha}"
            ),
        });
    }

    let tmp_for_rename = tmp_path.clone();
    let final_for_rename = final_path.clone();
    tokio::task::spawn_blocking(move || {
        if let Ok(meta) = fs::symlink_metadata(&final_for_rename) {
            if meta.file_type().is_symlink() {
                return Err(CubbyFfiError::Validation {
                    message: "Refusing to overwrite symlink in Office PDF cache".to_string(),
                });
            }
        }
        fs::rename(&tmp_for_rename, &final_for_rename).map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to install verified Office PDF: {e}"),
        })
    })
    .await
    .map_err(|e| CubbyFfiError::Internal {
        message: format!("Install Office PDF rename task panicked: {e}"),
    })??;

    guard.disarm();
    Ok(true)
}

struct LocalVaultHandshakeState {
    handshake_vault_id: Option<String>,
    last_pulled_seq: i64,
    last_pushed_seq: i64,
}

fn inspect_local_vault_state(
    vault_root: &Path,
) -> Result<LocalVaultHandshakeState, CubbyFfiError> {
    let db_path = vault_root.join(VAULT_DB_FILENAME);
    if !db_path.is_file() {
        return Ok(LocalVaultHandshakeState {
            handshake_vault_id: None,
            last_pulled_seq: 0,
            last_pushed_seq: 0,
        });
    }

    let vault = open_mobile_vault(vault_root)?;
    let meta = vault.sync_meta()?;
    let peers = vault.list_sync_peers()?;

    // ONLY a truly virgin empty local Vault (no paired peers, zero outbox ops, zero content,
    // zero Inbox manifest entries, zero Calendar items) may initiate bootstrap over an existing
    // `vault.db`. Any non-empty foreign Vault sends its real `vault_id` so the server enforces
    // 409 `VaultMismatch` and never overwrites local teacher data.
    if peers.is_empty() {
        let info = vault.info()?;
        let is_virgin_empty = vault.latest_outbox_seq()? == 0
            && info.theme_count == 0
            && info.lesson_count == 0
            && info.asset_count == 0
            && info.inbox_count == 0
            && vault.list_inbox_manifest_entries()?.is_empty()
            && vault.list_calendar_events()?.is_empty()
            && vault.list_calendar_todos()?.is_empty()
            && !vault.has_classroom_hub_data()?;
        if is_virgin_empty {
            return Ok(LocalVaultHandshakeState {
                handshake_vault_id: None,
                last_pulled_seq: 0,
                last_pushed_seq: 0,
            });
        }
    }

    // Only report stored peer cursors when unambiguous (single paired peer); otherwise start
    // handshake at (0, 0) and look up the exact peer cursor after `hs.server_device_id` is known.
    let (last_pulled_seq, last_pushed_seq) = if peers.len() == 1 {
        (peers[0].last_pulled_seq, peers[0].last_pushed_seq)
    } else {
        (0, 0)
    };

    Ok(LocalVaultHandshakeState {
        handshake_vault_id: Some(meta.vault_id),
        last_pulled_seq,
        last_pushed_seq,
    })
}

struct BlobUploadItem {
    sha256: String,
    vault_relative_path: String,
    local_abs_path: PathBuf,
    size_bytes: u64,
}

impl PeerSyncClient {
    #[allow(clippy::too_many_arguments)]
    async fn run_bootstrap(
        &self,
        client: &Client,
        pin_mismatch: &AtomicBool,
        base_url: &str,
        vault_root: &Path,
        config: &PeerSyncConfig,
        hs: &HandshakeResponse,
        oversized_threshold: u64,
        progress_cb: Option<&Arc<dyn SyncProgressCallback>>,
        cancel: Option<&Arc<SyncCancellationToken>>,
    ) -> Result<SyncSummary, CubbyFfiError> {
        check_cancelled(cancel)?;
        fs::create_dir_all(vault_root).map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to create Vault directory: {e}"),
        })?;

        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::BootstrappingDatabase,
                completed_files: 0,
                total_files: 0,
                transferred_bytes: 0,
                total_bytes: 0,
                current_item: Some("vault.db".to_string()),
            },
        );

        let tmp_snap_path = vault_root.join(format!(".cubby-bootstrap-dl-{}.db.tmp", Uuid::new_v4()));
        let snap_guard = TempFileGuard::new(tmp_snap_path.clone());

        let (manifest, db_bytes_received) =
            stream_download_bootstrap(
                client,
                pin_mismatch,
                base_url,
                &config.bearer_token,
                &tmp_snap_path,
                progress_cb,
                cancel,
            )
            .await?;

        if db_bytes_received != manifest.db_size_bytes {
            return Err(CubbyFfiError::IntegrityError {
                message: format!(
                    "Bootstrap snapshot truncated: expected {} bytes, got {db_bytes_received}",
                    manifest.db_size_bytes
                ),
            });
        }

        // Install snapshot atomically on blocking pool, stamping `sync_meta.device_id` to match
        // the paired `config.device_id` bound to the peer Bearer token.
        let root_clone = vault_root.to_path_buf();
        let snap_clone = tmp_snap_path.clone();
        let source_device_id = manifest.source_device_id.clone();
        let server_name = hs.server_device_name.clone();
        let outbox_seq = manifest.outbox_seq;
        let local_device_id = config.device_id.clone();

        tokio::task::spawn_blocking(move || {
            let trash = Arc::new(SoftDeleteTrashAdapter::for_vault(&root_clone));
            install_bootstrap_snapshot_for_device_with_trash(
                &root_clone,
                &snap_clone,
                &source_device_id,
                &server_name,
                outbox_seq,
                Some(&local_device_id),
                trash,
            )
            .map(|_| ())
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Install bootstrap snapshot task panicked: {e}"),
        })??;

        // Snapshot file is copied & installed; let guard delete the temporary download file now.
        drop(snap_guard);

        // Filter bootstrap blobs against the newly installed `vault.db` under the device-local
        // retention policy (`ADR-0020`, keeping `SYNC_PROTOCOL_VERSION = 1`), then drop any blobs
        // already present & SHA-256-verified on disk.
        let root_for_missing = vault_root.to_path_buf();
        let manifest_blobs = manifest.blobs.clone();
        let retention_policy = BlobRetentionPolicy {
            exclude_archived_semesters: config.auto_offload_archived_semesters,
        };
        let blobs_to_download: Vec<BlobManifestEntry> =
            tokio::task::spawn_blocking(move || -> Result<Vec<BlobManifestEntry>, CubbyFfiError> {
                let vault = open_mobile_vault(&root_for_missing)?;
                let policy_filtered =
                    vault.filter_manifest_for_policy(&manifest_blobs, retention_policy)?;
                Ok(filter_unhydrated_blobs(&root_for_missing, policy_filtered))
            })
            .await
            .map_err(|e| CubbyFfiError::Internal {
                message: format!("Filter bootstrap blobs task panicked: {e}"),
            })??;

        let downloaded_count = download_and_install_blobs(
            client,
            pin_mismatch,
            base_url,
            &config.bearer_token,
            vault_root,
            &blobs_to_download,
            progress_cb,
            cancel,
        )
        .await?;

        // Collect oversized Inbox warnings (both manifest warnings and local threshold check).
        let mut all_warnings = manifest.oversized_inbox_warnings;
        for blob in &manifest.blobs {
            if blob.kind == BlobKind::Inbox && blob.size_bytes > oversized_threshold {
                let inbox_rel = blob
                    .relative_path
                    .strip_prefix(&format!("{VAULT_INBOX_DIRNAME}/"))
                    .unwrap_or(&blob.relative_path)
                    .to_string();
                all_warnings.push(OversizedInboxWarning {
                    relative_path: inbox_rel,
                    size_bytes: blob.size_bytes,
                    threshold_bytes: oversized_threshold,
                });
            }
        }

        let total_files = u32_saturating(blobs_to_download.len());
        let total_bytes: u64 = blobs_to_download.iter().map(|b| b.size_bytes).sum();
        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::Completed,
                completed_files: total_files,
                total_files,
                transferred_bytes: total_bytes,
                total_bytes,
                current_item: None,
            },
        );

        Ok(SyncSummary {
            did_bootstrap: true,
            vault_id: manifest.vault_id,
            server_device_id: manifest.source_device_id,
            server_device_name: hs.server_device_name.clone(),
            pushed_ops: 0,
            pulled_ops: 0,
            uploaded_blobs: 0,
            downloaded_blobs: downloaded_count,
            note_conflicts_merged: 0,
            prep_unions_merged: 0,
            oversized_inbox_warnings: map_oversized_warnings(all_warnings),
            offloaded_photos: 0,
            offloaded_bytes: 0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_incremental_sync(
        &self,
        client: &Client,
        pin_mismatch: &AtomicBool,
        base_url: &str,
        vault_root: &Path,
        config: &PeerSyncConfig,
        hs: &HandshakeResponse,
        oversized_threshold: u64,
        progress_cb: Option<&Arc<dyn SyncProgressCallback>>,
        cancel: Option<&Arc<SyncCancellationToken>>,
    ) -> Result<SyncSummary, CubbyFfiError> {
        check_cancelled(cancel)?;
        let mut all_warnings: Vec<OversizedInboxWarning> = Vec::new();

        // 1. Prepare local push payload (ops since last_pushed_seq + refreshed Inbox manifest).
        let root_clone = vault_root.to_path_buf();
        let server_id = hs.server_device_id.clone();
        let server_name = hs.server_device_name.clone();
        let prep = tokio::task::spawn_blocking(move || -> Result<_, CubbyFfiError> {
            let mut vault = open_mobile_vault(&root_clone)?;
            let peer = vault.upsert_sync_peer(&server_id, &server_name)?;
            vault.backfill_missing_asset_sha256()?;
            let inbox_refresh =
                vault.refresh_local_inbox_manifest_with_threshold(oversized_threshold)?;
            let ops = vault.list_sync_outbox_since(peer.last_pushed_seq)?;
            let inbox_entries = vault.list_inbox_manifest_entries()?;
            let recorded_blobs = vault.list_recorded_blob_manifest()?;
            let max_pushed_seq = ops
                .last()
                .map(|o| o.seq)
                .unwrap_or(peer.last_pushed_seq);
            Ok((
                peer.last_pulled_seq,
                peer.last_pushed_seq,
                max_pushed_seq,
                ops,
                inbox_entries,
                recorded_blobs,
                inbox_refresh.oversized_warnings,
            ))
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Prepare push ops task panicked: {e}"),
        })??;

        let (
            prev_last_pulled_seq,
            prev_last_pushed_seq,
            max_pushed_seq,
            ops_to_push,
            inbox_entries,
            recorded_blobs,
            local_warnings,
        ) = prep;
        all_warnings.extend(local_warnings);

        let pushed_ops_count = u32_saturating(ops_to_push.len());

        // 2. Push local ops + Inbox manifest (`POST /sync/ops`).
        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::PushingOps,
                completed_files: 0,
                total_files: 0,
                transferred_bytes: 0,
                total_bytes: 0,
                current_item: None,
            },
        );

        let push_req = SyncOpsPushRequest {
            device_id: config.device_id.clone(),
            device_name: config.device_name.clone(),
            ops: ops_to_push.clone(),
            inbox_entries: inbox_entries.clone(),
            max_pushed_seq,
        };

        let push_resp: SyncOpsPushResponse = run_cancellable(cancel, async {
            let resp = client
                .post(format!("{base_url}/sync/ops"))
                .bearer_auth(&config.bearer_token)
                .json(&push_req)
                .send()
                .await
                .map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
            if !resp.status().is_success() {
                return Err(map_http_error(resp).await);
            }
            resp.json::<SyncOpsPushResponse>()
                .await
                .map_err(|e| classify_reqwest_error(e, pin_mismatch))
        })
        .await?;

        all_warnings.extend(push_resp.inbox_result.oversized_warnings);

        // 3. Determine which local blobs the server needs and upload them (`HEAD` + `PUT`).
        let mut upload_candidates: Vec<BlobUploadItem> = Vec::new();
        let mut queued_keys: HashSet<(String, String)> = HashSet::new();

        // 3a. Server explicitly requested these Inbox blobs.
        for needed in &push_resp.inbox_result.needed_blobs {
            let local_abs = vault_root.join(&needed.vault_relative_path);
            if let Ok(meta) = fs::symlink_metadata(&local_abs) {
                if meta.is_file() && !meta.file_type().is_symlink() {
                    if queued_keys
                        .insert((needed.sha256.clone(), needed.vault_relative_path.clone()))
                    {
                        upload_candidates.push(BlobUploadItem {
                            sha256: needed.sha256.clone(),
                            vault_relative_path: needed.vault_relative_path.clone(),
                            local_abs_path: local_abs,
                            size_bytes: meta.len(),
                        });
                    }
                }
            }
        }

        // 3b. Any file-backed Asset or Classroom Hub media created/updated in `ops_to_push`, plus
        //     active local Inbox blobs not already queued (ensures mid-transfer upload recovery on retry!).
        let mut probe_candidates: Vec<BlobUploadItem> = Vec::new();
        let mut asset_shas_from_ops: HashSet<String> = HashSet::new();
        let mut classroom_shas_from_ops: HashSet<String> = HashSet::new();
        for op in &ops_to_push {
            if op.op == "delete" {
                continue;
            }
            let Some(ref row_json) = op.row_json else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(row_json) else {
                continue;
            };
            match op.table_name.as_str() {
                "assets" => {
                    if let Some(sha) = val.get("content_sha256").and_then(|v| v.as_str()) {
                        asset_shas_from_ops.insert(sha.to_string());
                    }
                }
                "classroom_photos" => {
                    if let Some(sha) = val.get("content_sha256").and_then(|v| v.as_str()) {
                        classroom_shas_from_ops.insert(sha.to_string());
                    }
                }
                "students" => {
                    if let Some(sha) = val.get("avatar_sha256").and_then(|v| v.as_str()) {
                        classroom_shas_from_ops.insert(sha.to_string());
                    }
                }
                "photo_activities" => {
                    if let Some(sha) = val.get("cover_sha256").and_then(|v| v.as_str()) {
                        classroom_shas_from_ops.insert(sha.to_string());
                    }
                }
                "face_references" => {
                    if let Some(sha) = val.get("enrolment_sha256").and_then(|v| v.as_str()) {
                        classroom_shas_from_ops.insert(sha.to_string());
                    }
                }
                _ => {}
            }
        }

        for entry in &recorded_blobs {
            let should_probe = match entry.kind {
                BlobKind::Asset => asset_shas_from_ops.contains(&entry.sha256),
                BlobKind::Inbox => true,
                BlobKind::ClassroomPhoto => classroom_shas_from_ops.contains(&entry.sha256),
            };
            if !should_probe {
                continue;
            }
            if queued_keys.contains(&(entry.sha256.clone(), entry.relative_path.clone())) {
                continue;
            }
            let local_abs = vault_root.join(&entry.relative_path);
            if let Ok(meta) = fs::symlink_metadata(&local_abs) {
                if meta.is_file() && !meta.file_type().is_symlink() {
                    probe_candidates.push(BlobUploadItem {
                        sha256: entry.sha256.clone(),
                        vault_relative_path: entry.relative_path.clone(),
                        local_abs_path: local_abs,
                        size_bytes: meta.len(),
                    });
                }
            }
        }

        // Probe server via path-scoped `HEAD /sync/blobs/:sha256?path=...` so duplicate-content
        // Assets/Inbox files at a distinct relative path are still uploaded to MacBook.
        let mut head_cache: HashMap<(String, String), bool> = HashMap::new();
        for cand in probe_candidates {
            check_cancelled(cancel)?;
            let cache_key = (cand.sha256.clone(), cand.vault_relative_path.clone());
            let exists_on_server = if let Some(&cached) = head_cache.get(&cache_key) {
                cached
            } else {
                let encoded_path = percent_encode_query_value(&cand.vault_relative_path);
                let head_url = format!("{base_url}/sync/blobs/{}?path={encoded_path}", cand.sha256);
                let exists = run_cancellable(cancel, async {
                    let resp = client
                        .head(&head_url)
                        .bearer_auth(&config.bearer_token)
                        .send()
                        .await
                        .map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
                    match resp.status() {
                        StatusCode::OK => Ok(true),
                        StatusCode::NOT_FOUND => Ok(false),
                        _ => Err(map_http_error(resp).await),
                    }
                })
                .await?;
                head_cache.insert(cache_key, exists);
                exists
            };

            if !exists_on_server
                && queued_keys.insert((cand.sha256.clone(), cand.vault_relative_path.clone()))
            {
                upload_candidates.push(cand);
            }
        }

        let uploaded_blobs = upload_blobs(
            client,
            pin_mismatch,
            base_url,
            &config.bearer_token,
            &upload_candidates,
            progress_cb,
            cancel,
        )
        .await?;

        // Advance `last_pushed_seq` ONLY after both ops push AND all blob uploads succeeded!
        if max_pushed_seq > prev_last_pushed_seq {
            let root_clone = vault_root.to_path_buf();
            let server_id = hs.server_device_id.clone();
            tokio::task::spawn_blocking(move || -> Result<(), CubbyFfiError> {
                let mut vault = open_mobile_vault(&root_clone)?;
                vault.update_sync_peer_cursors(&server_id, None, Some(max_pushed_seq))?;
                Ok(())
            })
            .await
            .map_err(|e| CubbyFfiError::Internal {
                message: format!("Update pushed cursor task panicked: {e}"),
            })??;
        }

        // 4. Pull remote ops & Inbox manifest (`GET /sync/ops?since=...`).
        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::PullingOps,
                completed_files: 0,
                total_files: 0,
                transferred_bytes: 0,
                total_bytes: 0,
                current_item: None,
            },
        );

        let pull_resp: SyncOpsPullResponse = run_cancellable(cancel, async {
            let resp = client
                .get(format!("{base_url}/sync/ops?since={prev_last_pulled_seq}"))
                .bearer_auth(&config.bearer_token)
                .send()
                .await
                .map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
            if !resp.status().is_success() {
                return Err(map_http_error(resp).await);
            }
            resp.json::<SyncOpsPullResponse>()
                .await
                .map_err(|e| classify_reqwest_error(e, pin_mismatch))
        })
        .await?;

        all_warnings.extend(pull_resp.oversized_inbox_warnings);
        let pulled_ops_count = u32_saturating(pull_resp.ops.len());

        // Apply remote ops + reconcile Inbox manifest + find all missing local blobs under policy.
        let root_clone = vault_root.to_path_buf();
        let server_id = hs.server_device_id.clone();
        let server_name = hs.server_device_name.clone();
        let local_name = config.device_name.clone();
        let pulled_ops = pull_resp.ops;
        let pulled_inbox = pull_resp.inbox_entries;
        let retention_policy = BlobRetentionPolicy {
            exclude_archived_semesters: config.auto_offload_archived_semesters,
        };

        let apply_bundle = tokio::task::spawn_blocking(move || -> Result<_, CubbyFfiError> {
            let mut vault = open_mobile_vault(&root_clone)?;
            let ctx = RemoteApplyContext {
                peer_device_id: server_id,
                peer_device_name: server_name,
                local_device_name: local_name,
                local_pushed_seq_watermark: Some(prev_last_pushed_seq),
            };
            let apply_res = vault.apply_remote_ops(&ctx, &pulled_ops)?;
            let inbox_res = vault.reconcile_remote_inbox_manifest_with_threshold(
                &pulled_inbox,
                oversized_threshold,
            )?;
            let missing_blobs = vault.missing_blob_entries_with_policy(retention_policy)?;
            Ok((apply_res, inbox_res, missing_blobs))
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Apply remote ops task panicked: {e}"),
        })??;

        let (apply_res, inbox_res, missing_blobs) = apply_bundle;
        all_warnings.extend(inbox_res.oversized_warnings);

        // 5. Download all missing Asset & Inbox blobs with SHA-256 verification.
        let downloaded_blobs = download_and_install_blobs(
            client,
            pin_mismatch,
            base_url,
            &config.bearer_token,
            vault_root,
            &missing_blobs,
            progress_cb,
            cancel,
        )
        .await?;

        // 6. If local `apply_remote_ops` emitted convergence ops (e.g. conflict merge), push them
        //    so both sides converge in a single sync pass.
        let mut total_pushed_ops = pushed_ops_count;
        if apply_res.converged_ops_emitted > 0 {
            let root_clone = vault_root.to_path_buf();
            let server_id = hs.server_device_id.clone();
            let conv_ops = tokio::task::spawn_blocking(move || -> Result<_, CubbyFfiError> {
                let vault = open_mobile_vault(&root_clone)?;
                let peer = vault.get_sync_peer(&server_id)?;
                let since = peer.map(|p| p.last_pushed_seq).unwrap_or(0);
                let ops = vault.list_sync_outbox_since(since)?;
                let max_seq = ops.last().map(|o| o.seq).unwrap_or(since);
                Ok((ops, max_seq))
            })
            .await
            .map_err(|e| CubbyFfiError::Internal {
                message: format!("Load convergence ops task panicked: {e}"),
            })??;

            if !conv_ops.0.is_empty() {
                let conv_count = u32_saturating(conv_ops.0.len());
                let conv_req = SyncOpsPushRequest {
                    device_id: config.device_id.clone(),
                    device_name: config.device_name.clone(),
                    ops: conv_ops.0,
                    inbox_entries: Vec::new(),
                    max_pushed_seq: conv_ops.1,
                };
                let _: SyncOpsPushResponse = run_cancellable(cancel, async {
                    let resp = client
                        .post(format!("{base_url}/sync/ops"))
                        .bearer_auth(&config.bearer_token)
                        .json(&conv_req)
                        .send()
                        .await
                        .map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
                    if !resp.status().is_success() {
                        return Err(map_http_error(resp).await);
                    }
                    resp.json::<SyncOpsPushResponse>()
                        .await
                        .map_err(|e| classify_reqwest_error(e, pin_mismatch))
                })
                .await?;
                total_pushed_ops = total_pushed_ops.saturating_add(conv_count);

                let root_clone = vault_root.to_path_buf();
                let server_id = hs.server_device_id.clone();
                let conv_max = conv_ops.1;
                tokio::task::spawn_blocking(move || -> Result<(), CubbyFfiError> {
                    let mut vault = open_mobile_vault(&root_clone)?;
                    vault.update_sync_peer_cursors(&server_id, None, Some(conv_max))?;
                    Ok(())
                })
                .await
                .map_err(|e| CubbyFfiError::Internal {
                    message: format!("Update convergence pushed cursor task panicked: {e}"),
                })??;
            }
        }

        // 7. Finalize `last_pulled_seq` + `last_synced_at` ONLY after all downloads completed.
        let root_clone = vault_root.to_path_buf();
        let server_id = hs.server_device_id.clone();
        let final_pulled_seq = pull_resp.server_outbox_seq.max(prev_last_pulled_seq);
        tokio::task::spawn_blocking(move || -> Result<(), CubbyFfiError> {
            let mut vault = open_mobile_vault(&root_clone)?;
            vault.update_sync_peer_cursors(&server_id, Some(final_pulled_seq), None)?;
            Ok(())
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Finalize pulled cursor task panicked: {e}"),
        })??;

        // 8. Post-sync safe auto-offload (`ADR-0020`): ONLY runs after push + blob upload + pull +
        //    blob download + convergence + cursor finalization all succeeded with zero errors.
        let (offloaded_photos, offloaded_bytes) = if config.auto_offload_archived_semesters {
            let root_clone = vault_root.to_path_buf();
            tokio::task::spawn_blocking(move || -> Result<(u32, u64), CubbyFfiError> {
                let vault = open_mobile_vault(&root_clone)?;
                if vault.check_mobile_offload_eligibility()?.eligible {
                    let res = vault.offload_archived_semester_photos(None)?;
                    Ok((u32_saturating(res.offloaded_photo_count), res.bytes_reclaimed))
                } else {
                    Ok((0, 0))
                }
            })
            .await
            .map_err(|e| CubbyFfiError::Internal {
                message: format!("Post-sync auto-offload task panicked: {e}"),
            })??
        } else {
            (0, 0)
        };

        let total_files = uploaded_blobs.saturating_add(downloaded_blobs);
        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::Completed,
                completed_files: total_files,
                total_files,
                transferred_bytes: 0,
                total_bytes: 0,
                current_item: None,
            },
        );

        Ok(SyncSummary {
            did_bootstrap: false,
            vault_id: hs.vault_id.clone(),
            server_device_id: hs.server_device_id.clone(),
            server_device_name: hs.server_device_name.clone(),
            pushed_ops: total_pushed_ops,
            pulled_ops: pulled_ops_count,
            uploaded_blobs,
            downloaded_blobs,
            note_conflicts_merged: u32_saturating(apply_res.note_conflicts_merged),
            prep_unions_merged: u32_saturating(apply_res.prep_unions_merged),
            oversized_inbox_warnings: map_oversized_warnings(all_warnings),
            offloaded_photos,
            offloaded_bytes,
        })
    }
}

/// Streams `GET /sync/bootstrap` (`[CUBB][json_len BE][JSON][SQLite bytes]`) directly to disk
/// while computing SHA-256 incrementally and respecting cooperative cancellation on every chunk.
async fn stream_download_bootstrap(
    client: &Client,
    pin_mismatch: &AtomicBool,
    base_url: &str,
    bearer_token: &str,
    dest_tmp_path: &Path,
    progress_cb: Option<&Arc<dyn SyncProgressCallback>>,
    cancel: Option<&Arc<SyncCancellationToken>>,
) -> Result<(BootstrapManifest, u64), CubbyFfiError> {
    let resp = run_cancellable(cancel, async {
        let resp = client
            .get(format!("{base_url}/sync/bootstrap"))
            .bearer_auth(bearer_token)
            .send()
            .await
            .map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
        if !resp.status().is_success() {
            return Err(map_http_error(resp).await);
        }
        Ok(resp)
    })
    .await?;

    let mut stream = resp.bytes_stream();
    let mut header_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut manifest: Option<BootstrapManifest> = None;
    let mut expected_header_total: Option<usize> = None;

    let mut tmp_file = tokio::fs::File::create(dest_tmp_path)
        .await
        .map_err(|e| CubbyFfiError::Io {
            message: format!("Failed to create bootstrap temp file: {e}"),
        })?;
    let mut hasher = Sha256::new();
    let mut db_bytes_written: u64 = 0;

    loop {
        let next_chunk = run_cancellable(cancel, async {
            match stream.next().await {
                Some(Ok(bytes)) => Ok(Some(bytes)),
                Some(Err(e)) => Err(classify_reqwest_error(e, pin_mismatch)),
                None => Ok(None),
            }
        })
        .await?;

        let Some(chunk) = next_chunk else {
            break;
        };

        if manifest.is_none() {
            if header_buf.len().saturating_add(chunk.len()) > 8 + MAX_BOOTSTRAP_HEADER_BYTES
                && expected_header_total.is_none()
            {
                return Err(CubbyFfiError::IntegrityError {
                    message: "Bootstrap manifest header exceeds maximum allowed size".to_string(),
                });
            }
            header_buf.extend_from_slice(&chunk);
            if expected_header_total.is_none() && header_buf.len() >= 8 {
                let prefix: [u8; 8] = header_buf[..8].try_into().expect("8-byte prefix");
                let json_len = parse_bootstrap_frame_prefix(&prefix).map_err(|e| {
                    CubbyFfiError::IntegrityError {
                        message: e.to_string(),
                    }
                })?;
                expected_header_total = Some(8 + json_len);
            }
            if let Some(total_hdr) = expected_header_total {
                if header_buf.len() >= total_hdr {
                    let parsed =
                        decode_bootstrap_manifest_json(&header_buf[8..total_hdr]).map_err(|e| {
                            CubbyFfiError::IntegrityError {
                                message: format!("Invalid bootstrap manifest JSON: {e}"),
                            }
                        })?;
                    let trailing = &header_buf[total_hdr..];
                    if (trailing.len() as u64) > parsed.db_size_bytes {
                        return Err(CubbyFfiError::IntegrityError {
                            message: format!(
                                "Bootstrap stream exceeded declared db_size_bytes ({} bytes)",
                                parsed.db_size_bytes
                            ),
                        });
                    }
                    if !trailing.is_empty() {
                        hasher.update(trailing);
                        tmp_file
                            .write_all(trailing)
                            .await
                            .map_err(|e| CubbyFfiError::Io {
                                message: format!("Failed writing bootstrap snapshot: {e}"),
                            })?;
                        db_bytes_written = db_bytes_written.saturating_add(trailing.len() as u64);
                    }
                    let db_total = parsed.db_size_bytes;
                    let blob_count = u32_saturating(parsed.blobs.len());
                    manifest = Some(parsed);
                    header_buf.clear();
                    emit_progress(
                        progress_cb,
                        SyncProgress {
                            phase: SyncPhase::BootstrappingDatabase,
                            completed_files: 0,
                            total_files: blob_count,
                            transferred_bytes: db_bytes_written,
                            total_bytes: db_total,
                            current_item: Some("vault.db".to_string()),
                        },
                    );
                }
            }
        } else {
            let db_limit = manifest.as_ref().map(|m| m.db_size_bytes).unwrap_or(0);
            if db_bytes_written.saturating_add(chunk.len() as u64) > db_limit {
                return Err(CubbyFfiError::IntegrityError {
                    message: format!(
                        "Bootstrap stream exceeded declared db_size_bytes ({db_limit} bytes)"
                    ),
                });
            }
            hasher.update(&chunk);
            tmp_file
                .write_all(&chunk)
                .await
                .map_err(|e| CubbyFfiError::Io {
                    message: format!("Failed writing bootstrap snapshot: {e}"),
                })?;
            db_bytes_written = db_bytes_written.saturating_add(chunk.len() as u64);
            if let Some(ref m) = manifest {
                emit_progress(
                    progress_cb,
                    SyncProgress {
                        phase: SyncPhase::BootstrappingDatabase,
                        completed_files: 0,
                        total_files: u32_saturating(m.blobs.len()),
                        transferred_bytes: db_bytes_written,
                        total_bytes: m.db_size_bytes,
                        current_item: Some("vault.db".to_string()),
                    },
                );
            }
        }
    }

    let Some(manifest) = manifest else {
        return Err(CubbyFfiError::IntegrityError {
            message: "Bootstrap stream ended before manifest header completed".to_string(),
        });
    };

    tmp_file.flush().await.map_err(|e| CubbyFfiError::Io {
        message: format!("Failed flushing bootstrap snapshot: {e}"),
    })?;
    tmp_file.sync_all().await.map_err(|e| CubbyFfiError::Io {
        message: format!("Failed syncing bootstrap snapshot: {e}"),
    })?;
    drop(tmp_file);

    let actual_sha = hex_lower(&hasher.finalize());
    if actual_sha != manifest.db_sha256 {
        return Err(CubbyFfiError::IntegrityError {
            message: format!(
                "Bootstrap database SHA-256 mismatch: expected {}, got {actual_sha}",
                manifest.db_sha256
            ),
        });
    }

    Ok((manifest, db_bytes_written))
}

fn filter_unhydrated_blobs(
    vault_root: &Path,
    blobs: Vec<BlobManifestEntry>,
) -> Vec<BlobManifestEntry> {
    let mut missing = Vec::new();
    for entry in blobs {
        let Ok((_, clean_rel)) = validate_vault_blob_relative_path(&entry.relative_path) else {
            continue;
        };
        if verify_ancestors_no_symlinks(vault_root, &clean_rel).is_err() {
            missing.push(entry);
            continue;
        }
        let full = vault_root.join(&clean_rel);
        let already_valid = match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                compute_file_sha256(&full)
                    .ok()
                    .is_some_and(|sha| sha == entry.sha256)
            }
            _ => false,
        };
        if !already_valid {
            missing.push(entry);
        }
    }
    missing
}

async fn upload_blobs(
    client: &Client,
    pin_mismatch: &AtomicBool,
    base_url: &str,
    bearer_token: &str,
    items: &[BlobUploadItem],
    progress_cb: Option<&Arc<dyn SyncProgressCallback>>,
    cancel: Option<&Arc<SyncCancellationToken>>,
) -> Result<u32, CubbyFfiError> {
    if items.is_empty() {
        return Ok(0);
    }

    let total_files = u32_saturating(items.len());
    let total_bytes: u64 = items.iter().map(|i| i.size_bytes).sum();
    let mut transferred_bytes = 0u64;

    for (idx, item) in items.iter().enumerate() {
        check_cancelled(cancel)?;
        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::UploadingBlobs,
                completed_files: u32_saturating(idx),
                total_files,
                transferred_bytes,
                total_bytes,
                current_item: Some(item.vault_relative_path.clone()),
            },
        );

        let file = tokio::fs::File::open(&item.local_abs_path)
            .await
            .map_err(|e| CubbyFfiError::Io {
                message: format!(
                    "Failed to open local blob '{}' for upload: {e}",
                    item.vault_relative_path
                ),
            })?;
        let actual_len = file
            .metadata()
            .await
            .map_err(|e| CubbyFfiError::Io {
                message: format!("Failed to stat local blob: {e}"),
            })?
            .len();

        let stream = ReaderStream::with_capacity(file, STREAM_CHUNK_BYTES);
        let encoded_path = percent_encode_query_value(&item.vault_relative_path);
        let url = format!("{base_url}/sync/blobs/{}?path={encoded_path}", item.sha256);

        run_cancellable(cancel, async {
            let resp = client
                .put(&url)
                .bearer_auth(bearer_token)
                .header(CONTENT_LENGTH, actual_len)
                .body(Body::wrap_stream(stream))
                .send()
                .await
                .map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
            if !resp.status().is_success() {
                return Err(map_http_error(resp).await);
            }
            Ok(())
        })
        .await?;

        transferred_bytes = transferred_bytes.saturating_add(actual_len);
        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::UploadingBlobs,
                completed_files: u32_saturating(idx + 1),
                total_files,
                transferred_bytes,
                total_bytes,
                current_item: Some(item.vault_relative_path.clone()),
            },
        );
    }

    Ok(total_files)
}

#[allow(clippy::too_many_arguments)]
async fn download_and_install_blobs(
    client: &Client,
    pin_mismatch: &AtomicBool,
    base_url: &str,
    bearer_token: &str,
    vault_root: &Path,
    blobs: &[BlobManifestEntry],
    progress_cb: Option<&Arc<dyn SyncProgressCallback>>,
    cancel: Option<&Arc<SyncCancellationToken>>,
) -> Result<u32, CubbyFfiError> {
    if blobs.is_empty() {
        return Ok(0);
    }

    let total_files = u32_saturating(blobs.len());
    let total_bytes: u64 = blobs.iter().map(|b| b.size_bytes).sum();
    let mut transferred_bytes = 0u64;

    for (idx, blob) in blobs.iter().enumerate() {
        check_cancelled(cancel)?;
        validate_sha256_hex(&blob.sha256)?;
        let (kind, clean_rel) = validate_vault_blob_relative_path(&blob.relative_path)?;

        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::DownloadingBlobs,
                completed_files: u32_saturating(idx),
                total_files,
                transferred_bytes,
                total_bytes,
                current_item: Some(blob.relative_path.clone()),
            },
        );

        // Prepare validated destination parent + hidden temp file on blocking pool.
        let root_clone = vault_root.to_path_buf();
        let clean_rel_clone = clean_rel.clone();
        let rel_str = blob.relative_path.clone();
        let (tmp_path, final_path) = tokio::task::spawn_blocking(move || {
            prepare_verified_blob_paths(&root_clone, kind, &clean_rel_clone, &rel_str)
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Prepare blob download path panicked: {e}"),
        })??;

        let mut guard = TempFileGuard::new(tmp_path.clone());

        let resp = run_cancellable(cancel, async {
            let resp = client
                .get(format!("{base_url}/sync/blobs/{}", blob.sha256))
                .bearer_auth(bearer_token)
                .send()
                .await
                .map_err(|e| classify_reqwest_error(e, pin_mismatch))?;
            if !resp.status().is_success() {
                return Err(map_http_error(resp).await);
            }
            Ok(resp)
        })
        .await?;

        let expected_content_len = resp.content_length();
        // `students` (avatars) and `photo_activities` (covers) do not store a `size_bytes` column
        // in SQLite, so unhydrated incremental-pull manifest entries report `size_bytes == 0`.
        // When `size_bytes > 0` (all Assets, Inbox, photos, enrolments, and bootstrap entries),
        // enforce the exact manifest size bound; otherwise cap at `MAX_UNKNOWN_SIZE_CLASSROOM_BLOB_BYTES`
        // and rely on `Content-Length` + cryptographic SHA-256 verification.
        let manifest_size_limit =
            if blob.kind == BlobKind::ClassroomPhoto && blob.size_bytes == 0 {
                MAX_UNKNOWN_SIZE_CLASSROOM_BLOB_BYTES
            } else {
                blob.size_bytes
            };
        if let Some(cl) = expected_content_len {
            if cl > manifest_size_limit {
                return Err(CubbyFfiError::IntegrityError {
                    message: format!(
                        "Blob '{}' Content-Length ({cl} bytes) exceeds manifest size ({manifest_size_limit} bytes)",
                        blob.relative_path
                    ),
                });
            }
        }
        let max_allowed_bytes = expected_content_len
            .map(|cl| cl.min(manifest_size_limit))
            .unwrap_or(manifest_size_limit);

        let mut tmp_file = tokio::fs::File::create(&tmp_path)
            .await
            .map_err(|e| CubbyFfiError::Io {
                message: format!("Failed to create blob download temp file: {e}"),
            })?;
        let mut hasher = Sha256::new();
        let mut written_bytes = 0u64;
        let mut stream = resp.bytes_stream();

        loop {
            let next_chunk = run_cancellable(cancel, async {
                match stream.next().await {
                    Some(Ok(bytes)) => Ok(Some(bytes)),
                    Some(Err(e)) => Err(classify_reqwest_error(e, pin_mismatch)),
                    None => Ok(None),
                }
            })
            .await?;

            let Some(chunk) = next_chunk else {
                break;
            };
            if written_bytes.saturating_add(chunk.len() as u64) > max_allowed_bytes {
                return Err(CubbyFfiError::IntegrityError {
                    message: format!(
                        "Blob stream for '{}' exceeded expected size ({max_allowed_bytes} bytes)",
                        blob.relative_path
                    ),
                });
            }
            hasher.update(&chunk);
            tmp_file
                .write_all(&chunk)
                .await
                .map_err(|e| CubbyFfiError::Io {
                    message: format!("Failed writing blob temp file: {e}"),
                })?;
            written_bytes = written_bytes.saturating_add(chunk.len() as u64);
        }

        if let Some(expected_len) = expected_content_len {
            if written_bytes != expected_len {
                return Err(CubbyFfiError::IntegrityError {
                    message: format!(
                        "Truncated blob download for '{}': expected {expected_len} bytes, got {written_bytes}",
                        blob.relative_path
                    ),
                });
            }
        }

        tmp_file.flush().await.map_err(|e| CubbyFfiError::Io {
            message: format!("Failed flushing blob temp file: {e}"),
        })?;
        tmp_file.sync_all().await.map_err(|e| CubbyFfiError::Io {
            message: format!("Failed syncing blob temp file: {e}"),
        })?;
        drop(tmp_file);

        let actual_sha = hex_lower(&hasher.finalize());
        if actual_sha != blob.sha256 {
            return Err(CubbyFfiError::IntegrityError {
                message: format!(
                    "SHA-256 mismatch downloading '{}': expected {}, got {actual_sha}",
                    blob.relative_path, blob.sha256
                ),
            });
        }

        // Re-verify symlink safety immediately before atomic rename + hydrate Inbox manifest mtime.
        let root_clone = vault_root.to_path_buf();
        let clean_rel_for_rename = clean_rel.clone();
        let tmp_for_rename = tmp_path.clone();
        let final_for_rename = final_path.clone();
        let rel_for_hydrate = blob.relative_path.clone();
        let sha_for_hydrate = blob.sha256.clone();

        tokio::task::spawn_blocking(move || -> Result<(), CubbyFfiError> {
            verify_ancestors_no_symlinks(&root_clone, &clean_rel_for_rename)?;
            if let Ok(meta) = fs::symlink_metadata(&final_for_rename) {
                if meta.file_type().is_symlink() {
                    return Err(CubbyFfiError::Validation {
                        message: format!(
                            "Refusing to overwrite symlink at blob destination '{}'",
                            rel_for_hydrate
                        ),
                    });
                }
            }
            fs::rename(&tmp_for_rename, &final_for_rename).map_err(|e| CubbyFfiError::Io {
                message: format!("Failed to install verified blob: {e}"),
            })?;
            if kind == BlobKind::Inbox {
                let vault = open_mobile_vault(&root_clone)?;
                vault.hydrate_inbox_manifest_blob(
                    &rel_for_hydrate,
                    &sha_for_hydrate,
                    &final_for_rename,
                )?;
            }
            Ok(())
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Install blob rename task panicked: {e}"),
        })??;

        guard.disarm();
        transferred_bytes = transferred_bytes.saturating_add(written_bytes);
        emit_progress(
            progress_cb,
            SyncProgress {
                phase: SyncPhase::DownloadingBlobs,
                completed_files: u32_saturating(idx + 1),
                total_files,
                transferred_bytes,
                total_bytes,
                current_item: Some(blob.relative_path.clone()),
            },
        );
    }

    Ok(total_files)
}

fn prepare_verified_blob_paths(
    vault_root: &Path,
    kind: BlobKind,
    clean_rel: &Path,
    raw_relative_path: &str,
) -> Result<(PathBuf, PathBuf), CubbyFfiError> {
    verify_ancestors_no_symlinks(vault_root, clean_rel)?;

    let allowed_root = match kind {
        BlobKind::Asset => vault_root.join(VAULT_ASSETS_DIRNAME),
        BlobKind::Inbox => vault_root.join(VAULT_INBOX_DIRNAME),
        BlobKind::ClassroomPhoto => vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME),
    };
    fs::create_dir_all(&allowed_root).map_err(|e| CubbyFfiError::Io {
        message: format!("Failed to create blob root directory: {e}"),
    })?;

    let dest_path = vault_root.join(clean_rel);
    let parent_dir = dest_path.parent().ok_or_else(|| CubbyFfiError::Validation {
        message: format!("Invalid blob destination path: '{raw_relative_path}'"),
    })?;
    fs::create_dir_all(parent_dir).map_err(|e| CubbyFfiError::Io {
        message: format!("Failed to create blob parent directory: {e}"),
    })?;

    let canon_allowed = fs::canonicalize(&allowed_root).map_err(|e| CubbyFfiError::Io {
        message: format!("Failed to canonicalize blob root: {e}"),
    })?;
    let canon_parent = fs::canonicalize(parent_dir).map_err(|e| CubbyFfiError::Io {
        message: format!("Failed to canonicalize blob parent: {e}"),
    })?;
    if !canon_parent.starts_with(&canon_allowed) {
        return Err(CubbyFfiError::Validation {
            message: format!("Blob path escapes allowed Vault directory: '{raw_relative_path}'"),
        });
    }

    let file_name = dest_path
        .file_name()
        .ok_or_else(|| CubbyFfiError::Validation {
            message: format!("Missing blob filename: '{raw_relative_path}'"),
        })?;
    let tmp_path = canon_parent.join(format!(".cubby-blob-dl-{}.tmp", Uuid::new_v4()));
    let final_path = canon_parent.join(file_name);
    Ok((tmp_path, final_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubby_core::vault::{install_bootstrap_snapshot, CreateClassInput, Vault};

    #[test]
    fn inspect_local_vault_state_does_not_treat_unpaired_classroom_hub_vault_as_virgin_empty() {
        let dir = tempfile::tempdir().expect("tempdir");
        let empty_root = dir.path().join("empty_vault");
        let _empty = Vault::create(&empty_root).expect("create empty vault");

        // Fresh empty vault with only starter learning domains IS virgin empty.
        let empty_state = inspect_local_vault_state(&empty_root).expect("inspect empty");
        assert_eq!(empty_state.handshake_vault_id, None);

        // Create a source Vault with ONLY a Classroom Hub Class, bootstrap it into `target_root`
        // (which leaves `sync_outbox` empty and `peers` empty, simulating a previously
        // bootstrapped Classroom-Hub-only Vault that was later unpaired).
        let source_root = dir.path().join("source_vault");
        let mut source = Vault::create(&source_root).expect("create source vault");
        source
            .create_class(CreateClassInput {
                name: "Sunbeam".into(),
                academic_year: None,
                coverage_radar_target: None,
            })
            .expect("create class");
        let source_meta = source.sync_meta().expect("source meta");
        let snapshot_path = dir.path().join("bootstrap.db");
        let manifest = source
            .create_bootstrap_snapshot(&snapshot_path)
            .expect("create bootstrap snapshot");

        let target_root = dir.path().join("target_vault");
        let mut target = install_bootstrap_snapshot(
            &target_root,
            &snapshot_path,
            &source_meta.device_id,
            "MacBook",
            manifest.outbox_seq,
        )
        .expect("install bootstrap snapshot");
        target
            .remove_sync_peer(&source_meta.device_id)
            .expect("unpair peer");
        assert_eq!(target.latest_outbox_seq().expect("outbox seq"), 0);
        assert!(target.list_sync_peers().expect("peers").is_empty());
        drop(target);

        let non_empty_state = inspect_local_vault_state(&target_root).expect("inspect non-empty");
        assert_eq!(
            non_empty_state.handshake_vault_id,
            Some(source_meta.vault_id),
            "unpaired Classroom-Hub-only Vault must send its real vault_id to enforce 409 VaultMismatch"
        );
    }
}
