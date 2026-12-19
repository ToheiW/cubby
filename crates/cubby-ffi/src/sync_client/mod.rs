//! Async pinned-TLS `PeerSyncClient` for iPhone ↔ MacBook zero-cloud Vault sync (`ADR-0015`).
//!
//! Uses `reqwest` + `rustls` with `.no_proxy()` and constant-time leaf certificate SHA-256
//! fingerprint pinning, streaming 64 KiB chunked blob/bootstrap transfers, determinate
//! `X / Y files` progress callbacks, oversized Inbox (> 250 MB) soft warnings, and cooperative
//! cancellation for iOS `beginBackgroundTask` expiration handlers.

mod blobs;
mod bootstrap;
mod office_print_sync;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use cubby_core::vault::{
    BlobKind, BlobRetentionPolicy, HandshakeRequest, HandshakeResponse, OversizedInboxWarning,
    PairRequest, PairResponse, RemoteApplyContext, SyncErrorResponse, SyncOpsPullResponse,
    SyncOpsPushRequest, SyncOpsPushResponse, OVERSIZED_INBOX_WARNING_BYTES,
};
use reqwest::{Client, Response, StatusCode};
use tokio::sync::Notify;

use crate::error::CubbyFfiError;
use crate::models::{
    MobileOversizedInboxWarning, MobilePairResult, PeerSyncConfig, SyncPhase, SyncProgress,
    SyncSummary,
};
use crate::printing::{FfiOfficePdfSyncResult, FfiPrintProvisioningPayload};
use crate::tls::build_pinned_client_config;
use crate::{init_process_hygiene, open_mobile_vault};

use blobs::{download_and_install_blobs, upload_blobs, BlobUploadItem};
use bootstrap::{inspect_local_vault_state, run_bootstrap};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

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
pub(super) struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    pub(super) fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    pub(super) fn disarm(&mut self) {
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

pub(super) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(super) fn format_base_url(host: &str, port: u16) -> Result<String, CubbyFfiError> {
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

pub(super) fn percent_encode_query_value(input: &str) -> String {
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

pub(super) fn build_pinned_reqwest_client(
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

pub(super) fn classify_reqwest_error(
    err: reqwest::Error,
    pin_mismatch: &AtomicBool,
) -> CubbyFfiError {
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

pub(super) async fn map_http_error(resp: Response) -> CubbyFfiError {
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

pub(super) fn check_cancelled(
    cancel: Option<&Arc<SyncCancellationToken>>,
) -> Result<(), CubbyFfiError> {
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(CubbyFfiError::Cancelled {
            message: "Sync cancelled".to_string(),
        });
    }
    Ok(())
}

pub(super) async fn run_cancellable<T, Fut>(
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

pub(super) fn emit_progress(cb: Option<&Arc<dyn SyncProgressCallback>>, progress: SyncProgress) {
    if let Some(callback) = cb {
        callback.on_progress(progress);
    }
}

pub(super) fn map_oversized_warnings(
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

pub(super) fn u32_saturating(val: usize) -> u32 {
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
            run_bootstrap(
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
        office_print_sync::fetch_print_provisioning(config, cancel_token).await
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
        office_print_sync::sync_office_print_pdfs(config, cache_dir, today_iso, cancel_token).await
    }
}

impl PeerSyncClient {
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
