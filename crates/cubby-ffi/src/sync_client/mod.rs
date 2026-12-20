//! Thin UniFFI + pinned-TLS `reqwest` transport adapter over [`cubby_core::sync_client`]
//! (`ADR-0015`, `ADR-0016`).
//!
//! All sync protocol state transitions (bootstrap vs incremental push/pull, conflict convergence,
//! cursor advancement, blob upload/download coordination, archive-aware retention, and Phase 7
//! `FaceCache` reconciliation) live in `cubby_core::sync_client`; this module owns only UniFFI
//! exports, `reqwest` + `rustls` certificate-pinned HTTP streaming, and Tokio cancellation.

mod office_print_sync;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use cubby_core::sync_client::{
    run_peer_sync, BlobDownloadSink, PeerSyncCancel, PeerSyncError, PeerSyncProgress,
    PeerSyncProgressSink, PeerSyncSessionConfig, PeerSyncTransport, SyncTrashPolicy,
};
use cubby_core::vault::{
    HandshakeRequest, HandshakeResponse, PairRequest, PairResponse, SyncErrorResponse,
    SyncOpsPullResponse, SyncOpsPushRequest, SyncOpsPushResponse,
};
use futures_util::StreamExt;
use reqwest::header::CONTENT_LENGTH;
use reqwest::{Body, Client, Response, StatusCode};
use tokio::sync::Notify;
use tokio_util::io::ReaderStream;

use crate::error::CubbyFfiError;
use crate::init_process_hygiene;
use crate::models::{MobilePairResult, PeerSyncConfig, SyncProgress, SyncSummary};
use crate::printing::{FfiOfficePdfSyncResult, FfiPrintProvisioningPayload};
use crate::tls::build_pinned_client_config;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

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

impl PeerSyncCancel for SyncCancellationToken {
    fn is_cancelled(&self) -> bool {
        SyncCancellationToken::is_cancelled(self)
    }
}

/// Foreign callback interface implemented in Swift to receive determinate sync progress updates.
#[uniffi::export(with_foreign)]
pub trait SyncProgressCallback: Send + Sync {
    fn on_progress(&self, progress: SyncProgress);
}

struct FfiProgressBridge(Arc<dyn SyncProgressCallback>);

impl PeerSyncProgressSink for FfiProgressBridge {
    fn on_progress(&self, progress: PeerSyncProgress) {
        self.0.on_progress(progress.into());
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

fn error_chain(err: &reqwest::Error) -> String {
    let mut chain = err.to_string();
    let mut src = std::error::Error::source(err);
    while let Some(cause) = src {
        chain.push_str(": ");
        chain.push_str(&cause.to_string());
        src = cause.source();
    }
    chain
}

pub(super) fn classify_reqwest_error(
    err: reqwest::Error,
    pin_mismatch: &AtomicBool,
) -> CubbyFfiError {
    let chain = error_chain(&err);
    if pin_mismatch.load(Ordering::SeqCst) {
        return CubbyFfiError::TlsPinMismatch {
            message: format!(
                "Server TLS certificate does not match pinned SHA-256 fingerprint: {chain}"
            ),
        };
    }
    CubbyFfiError::Network { message: chain }
}

fn classify_reqwest_sync_error(err: reqwest::Error, pin_mismatch: &AtomicBool) -> PeerSyncError {
    let chain = error_chain(&err);
    if pin_mismatch.load(Ordering::SeqCst) {
        return PeerSyncError::TlsPinMismatch(format!(
            "Server TLS certificate does not match pinned SHA-256 fingerprint: {chain}"
        ));
    }
    PeerSyncError::Network(chain)
}

async fn parse_http_error_parts(resp: Response) -> (StatusCode, Option<String>, String) {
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
    (status, code, message)
}

pub(super) async fn map_http_error(resp: Response) -> CubbyFfiError {
    let (status, code, message) = parse_http_error_parts(resp).await;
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

async fn map_http_sync_error(resp: Response) -> PeerSyncError {
    let (status, code, message) = parse_http_error_parts(resp).await;
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => PeerSyncError::Unauthorized(message),
        StatusCode::CONFLICT => PeerSyncError::VaultMismatch(message),
        StatusCode::NOT_FOUND => PeerSyncError::NotFound(message),
        StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE => {
            if code.as_deref() == Some("sha256_mismatch") {
                PeerSyncError::Integrity(message)
            } else {
                PeerSyncError::Validation(message)
            }
        }
        _ => PeerSyncError::Network(message),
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

async fn run_cancellable_sync<T, Fut>(
    cancel: Option<&Arc<SyncCancellationToken>>,
    fut: Fut,
) -> Result<T, PeerSyncError>
where
    Fut: std::future::Future<Output = Result<T, PeerSyncError>>,
{
    if cancel.is_some_and(|c| c.is_cancelled()) {
        return Err(PeerSyncError::Cancelled("Sync cancelled".to_string()));
    }
    match cancel {
        Some(token) => {
            tokio::select! {
                biased;
                _ = token.wait_cancelled() => Err(PeerSyncError::Cancelled("Sync cancelled".to_string())),
                res = fut => res,
            }
        }
        None => fut.await,
    }
}

/// Pinned-TLS `reqwest` implementation of [`PeerSyncTransport`] executed from a Tokio blocking
/// worker thread via [`tokio::runtime::Handle::block_on`].
struct ReqwestPeerSyncTransport {
    rt_handle: tokio::runtime::Handle,
    client: Client,
    pin_mismatch: Arc<AtomicBool>,
    base_url: String,
    bearer_token: String,
    cancel: Option<Arc<SyncCancellationToken>>,
}

impl PeerSyncTransport for ReqwestPeerSyncTransport {
    fn handshake(&self, req: &HandshakeRequest) -> Result<HandshakeResponse, PeerSyncError> {
        self.rt_handle.block_on(run_cancellable_sync(
            self.cancel.as_ref(),
            async {
                let resp = self
                    .client
                    .post(format!("{}/sync/handshake", self.base_url))
                    .bearer_auth(&self.bearer_token)
                    .json(req)
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))?;
                if !resp.status().is_success() {
                    return Err(map_http_sync_error(resp).await);
                }
                resp.json::<HandshakeResponse>()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))
            },
        ))
    }

    fn download_bootstrap(
        &self,
        on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), PeerSyncError>,
    ) -> Result<(), PeerSyncError> {
        self.rt_handle.block_on(async {
            let resp = run_cancellable_sync(self.cancel.as_ref(), async {
                let resp = self
                    .client
                    .get(format!("{}/sync/bootstrap", self.base_url))
                    .bearer_auth(&self.bearer_token)
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))?;
                if !resp.status().is_success() {
                    return Err(map_http_sync_error(resp).await);
                }
                Ok(resp)
            })
            .await?;

            let mut stream = resp.bytes_stream();
            loop {
                let next_chunk = run_cancellable_sync(self.cancel.as_ref(), async {
                    match stream.next().await {
                        Some(Ok(bytes)) => Ok(Some(bytes)),
                        Some(Err(e)) => Err(classify_reqwest_sync_error(e, &self.pin_mismatch)),
                        None => Ok(None),
                    }
                })
                .await?;

                let Some(chunk) = next_chunk else {
                    break;
                };
                on_chunk(&chunk)?;
            }
            Ok(())
        })
    }

    fn push_ops(&self, req: &SyncOpsPushRequest) -> Result<SyncOpsPushResponse, PeerSyncError> {
        self.rt_handle.block_on(run_cancellable_sync(
            self.cancel.as_ref(),
            async {
                let resp = self
                    .client
                    .post(format!("{}/sync/ops", self.base_url))
                    .bearer_auth(&self.bearer_token)
                    .json(req)
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))?;
                if !resp.status().is_success() {
                    return Err(map_http_sync_error(resp).await);
                }
                resp.json::<SyncOpsPushResponse>()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))
            },
        ))
    }

    fn pull_ops(&self, since_seq: i64) -> Result<SyncOpsPullResponse, PeerSyncError> {
        self.rt_handle.block_on(run_cancellable_sync(
            self.cancel.as_ref(),
            async {
                let resp = self
                    .client
                    .get(format!("{}/sync/ops?since={since_seq}", self.base_url))
                    .bearer_auth(&self.bearer_token)
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))?;
                if !resp.status().is_success() {
                    return Err(map_http_sync_error(resp).await);
                }
                resp.json::<SyncOpsPullResponse>()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))
            },
        ))
    }

    fn head_blob(&self, sha256: &str, vault_relative_path: &str) -> Result<bool, PeerSyncError> {
        let encoded_path = percent_encode_query_value(vault_relative_path);
        let head_url = format!("{}/sync/blobs/{sha256}?path={encoded_path}", self.base_url);
        self.rt_handle.block_on(run_cancellable_sync(
            self.cancel.as_ref(),
            async {
                let resp = self
                    .client
                    .head(&head_url)
                    .bearer_auth(&self.bearer_token)
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))?;
                match resp.status() {
                    StatusCode::OK => Ok(true),
                    StatusCode::NOT_FOUND => Ok(false),
                    _ => Err(map_http_sync_error(resp).await),
                }
            },
        ))
    }

    fn upload_blob(
        &self,
        sha256: &str,
        vault_relative_path: &str,
        local_abs_path: &Path,
    ) -> Result<u64, PeerSyncError> {
        let encoded_path = percent_encode_query_value(vault_relative_path);
        let url = format!("{}/sync/blobs/{sha256}?path={encoded_path}", self.base_url);
        self.rt_handle.block_on(async {
            let file = tokio::fs::File::open(local_abs_path).await.map_err(|e| {
                PeerSyncError::Io(format!(
                    "Failed to open local blob '{vault_relative_path}' for upload: {e}"
                ))
            })?;
            let actual_len = file
                .metadata()
                .await
                .map_err(|e| PeerSyncError::Io(format!("Failed to stat local blob: {e}")))?
                .len();

            let stream = ReaderStream::with_capacity(file, STREAM_CHUNK_BYTES);
            run_cancellable_sync(self.cancel.as_ref(), async {
                let resp = self
                    .client
                    .put(&url)
                    .bearer_auth(&self.bearer_token)
                    .header(CONTENT_LENGTH, actual_len)
                    .body(Body::wrap_stream(stream))
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))?;
                if !resp.status().is_success() {
                    return Err(map_http_sync_error(resp).await);
                }
                Ok(())
            })
            .await?;

            Ok(actual_len)
        })
    }

    fn download_blob(
        &self,
        sha256: &str,
        sink: &mut dyn BlobDownloadSink,
    ) -> Result<(), PeerSyncError> {
        let url = format!("{}/sync/blobs/{sha256}", self.base_url);
        self.rt_handle.block_on(async {
            let resp = run_cancellable_sync(self.cancel.as_ref(), async {
                let resp = self
                    .client
                    .get(&url)
                    .bearer_auth(&self.bearer_token)
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_sync_error(e, &self.pin_mismatch))?;
                if !resp.status().is_success() {
                    return Err(map_http_sync_error(resp).await);
                }
                Ok(resp)
            })
            .await?;

            sink.on_headers(resp.content_length())?;

            let mut stream = resp.bytes_stream();
            loop {
                let next_chunk = run_cancellable_sync(self.cancel.as_ref(), async {
                    match stream.next().await {
                        Some(Ok(bytes)) => Ok(Some(bytes)),
                        Some(Err(e)) => Err(classify_reqwest_sync_error(e, &self.pin_mismatch)),
                        None => Ok(None),
                    }
                })
                .await?;

                let Some(chunk) = next_chunk else {
                    break;
                };
                sink.on_chunk(&chunk)?;
            }
            Ok(())
        })
    }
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
        let rt_handle = tokio::runtime::Handle::current();

        let transport = ReqwestPeerSyncTransport {
            rt_handle,
            client,
            pin_mismatch,
            base_url,
            bearer_token: config.bearer_token,
            cancel: cancel_token.clone(),
        };

        let session_config = PeerSyncSessionConfig {
            device_id: config.device_id,
            device_name: config.device_name,
            expected_vault_id: config.expected_vault_id,
            oversized_inbox_threshold_bytes: config.oversized_inbox_threshold_bytes,
            auto_offload_archived_semesters: config.auto_offload_archived_semesters,
            face_cache_path: config
                .face_cache_path
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .map(PathBuf::from),
            active_face_model_id: config
                .active_face_model_id
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty()),
            trash_policy: SyncTrashPolicy::SoftDelete,
        };

        let progress_bridge = progress_callback.map(FfiProgressBridge);

        let summary = tokio::task::spawn_blocking(move || {
            let progress_ref = progress_bridge
                .as_ref()
                .map(|b| b as &dyn PeerSyncProgressSink);
            let cancel_ref = cancel_token.as_deref().map(|c| c as &dyn PeerSyncCancel);
            run_peer_sync(
                &vault_root,
                &session_config,
                &transport,
                progress_ref,
                cancel_ref,
            )
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Peer sync task panicked: {e}"),
        })??;

        Ok(summary.into())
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
