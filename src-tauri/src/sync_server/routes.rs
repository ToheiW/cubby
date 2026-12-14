//! Axum HTTP route handlers for MacBook's pinned-TLS local sync server (`ADR-0015`).
//!
//! Endpoints:
//! - `POST /sync/pair` (single-use 5-minute pairing code -> 256-bit Bearer token)
//! - `POST /sync/handshake` (Bearer auth; verifies `vault_id`, exchanges cursors, bootstrap flag)
//! - `GET  /sync/bootstrap` (Bearer auth; streams `CUBB` framed `BootstrapManifest` + `VACUUM INTO` DB)
//! - `POST /sync/ops` (Bearer auth; applies batched HLC ops + Inbox manifest; bumps `PRAGMA data_version`)
//! - `GET  /sync/ops` (Bearer auth; returns delta `sync_outbox` ops + refreshed `sync_inbox_manifest`)
//! - `HEAD /sync/blobs/{sha256}` (Bearer auth; 200 vs 404 presence check)
//! - `GET  /sync/blobs/{sha256}` (Bearer auth; streaming 64 KiB blob download)
//! - `PUT  /sync/blobs/{sha256}` (Bearer auth; streaming SHA-256-verified atomic blob install)
//! - `GET  /v1/sync/print-provisioning` (Bearer auth; networked printers + opaque KM PJL auth)
//! - `GET  /v1/sync/office-print-pdfs?today=YYYY-MM-DD` (Bearer auth; scheduled-week + cached Office PDF manifest)
//! - `GET  /v1/sync/office-print-pdfs/{asset_id}` (Bearer auth; streaming cached Office PDF download)

use std::fs;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path as AxumPath, Query, State};
use axum::http::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, head, post};
use axum::{Json, Router};
use bytes::Bytes;
use cubby_core::vault::trash::TrashAdapter;
use cubby_core::vault::{
    compute_file_sha256, encode_bootstrap_frame_header, validate_sha256_hex,
    validate_vault_blob_relative_path, verify_ancestors_no_symlinks, BlobKind,
    BlobUploadResponse, BootstrapManifest, HandshakeRequest, HandshakeResponse, PairRequest,
    PairResponse, RemoteApplyContext, SyncErrorResponse, SyncOpsPullResponse, SyncOpsPushRequest,
    SyncOpsPushResponse, Vault, SYNC_PROTOCOL_VERSION, VAULT_ASSETS_DIRNAME,
    VAULT_CLASSROOM_PHOTOS_DIRNAME, VAULT_INBOX_DIRNAME,
};
use futures_util::Stream;
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::sync_server::auth::{is_valid_sync_device_id, AuthenticatedPeer, SyncAuthStore};
use crate::sync_server::printing::{
    resolve_today_iso, validate_asset_id, MobilePrintProvisioningResponse, OfficePrintPdfManifest,
    SyncPrintProvider,
};
use crate::sync_server::tls::vault_sync_config_dir;

/// Maximum JSON op-batch request size (64 MiB).
const MAX_JSON_BODY_BYTES: usize = 64 * 1024 * 1024;
/// Default streaming upload cap per Asset/Inbox blob (2 GiB).
pub const DEFAULT_MAX_BLOB_UPLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct SyncServerState {
    pub vault_root: PathBuf,
    pub vault_id: String,
    pub config_dir: PathBuf,
    pub device_name: String,
    pub cert_fingerprint: String,
    pub auth: Arc<SyncAuthStore>,
    pub trash: Arc<dyn TrashAdapter>,
    pub print_provider: Arc<dyn SyncPrintProvider>,
    pub max_blob_upload_bytes: u64,
}

pub fn build_sync_router(state: SyncServerState) -> Router {
    let json_routes = Router::new()
        .route("/sync/pair", post(handle_pair))
        .route("/sync/handshake", post(handle_handshake))
        .route("/sync/ops", post(handle_push_ops).get(handle_pull_ops))
        .route("/v1/sync/print-provisioning", get(handle_print_provisioning))
        .route(
            "/v1/sync/office-print-pdfs",
            get(handle_list_office_print_pdfs),
        )
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY_BYTES));

    let stream_routes = Router::new()
        .route("/sync/bootstrap", get(handle_bootstrap))
        .route(
            "/sync/blobs/{sha256}",
            head(handle_head_blob)
                .get(handle_get_blob)
                .put(handle_put_blob),
        )
        .route(
            "/v1/sync/office-print-pdfs/{asset_id}",
            get(handle_get_office_print_pdf),
        )
        .layer(DefaultBodyLimit::disable());

    json_routes.merge(stream_routes).with_state(state)
}

/// Structured HTTP error carrying a stable machine-readable error code.
struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "unauthorized", message)
    }

    fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = SyncErrorResponse {
            code: self.code.to_string(),
            error: self.message,
        };
        (self.status, Json(body)).into_response()
    }
}

/// Axum extractor enforcing `Authorization: Bearer <256-bit token>` via constant-time hash lookup.
struct RequirePeerAuth(AuthenticatedPeer);

impl FromRequestParts<SyncServerState> for RequirePeerAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &SyncServerState,
    ) -> Result<Self, Self::Rejection> {
        let Some(raw_header) = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        else {
            return Err(ApiError::unauthorized("Missing Authorization Bearer token"));
        };
        let Some(token) = raw_header
            .strip_prefix("Bearer ")
            .or_else(|| raw_header.strip_prefix("bearer "))
        else {
            return Err(ApiError::unauthorized("Invalid Authorization scheme"));
        };

        let peer = state
            .auth
            .verify_bearer_token(token)
            .map_err(ApiError::internal)?
            .ok_or_else(|| ApiError::unauthorized("Invalid or revoked Bearer token"))?;
        Ok(Self(peer))
    }
}

/// RAII temp-file cleanup guard ensuring interrupted/failed transfers never leave stray files.
struct TempFileDropGuard {
    path: Option<PathBuf>,
}

impl TempFileDropGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileDropGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Stream wrapper yielding an initial in-memory header chunk followed by a file `ReaderStream`,
/// deleting the temporary snapshot file as soon as the stream completes or is dropped mid-transfer.
struct BootstrapFrameStream {
    header: Option<Bytes>,
    file_stream: ReaderStream<tokio::fs::File>,
    _cleanup: TempFileDropGuard,
}

impl Stream for BootstrapFrameStream {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Some(header) = self.header.take() {
            return Poll::Ready(Some(Ok(header)));
        }
        Pin::new(&mut self.file_stream).poll_next(cx)
    }
}

fn open_server_vault(state: &SyncServerState) -> Result<Vault, ApiError> {
    Vault::open(&state.vault_root)
        .map(|v| v.with_trash_adapter(Arc::clone(&state.trash)))
        .map_err(|e| ApiError::internal(format!("Failed to open Vault: {e}")))
}

async fn handle_pair(
    State(state): State<SyncServerState>,
    Json(req): Json<PairRequest>,
) -> Result<Json<PairResponse>, ApiError> {
    let trimmed_device_id = req.device_id.trim().to_string();
    if !is_valid_sync_device_id(&trimmed_device_id) {
        return Err(ApiError::bad_request(
            "invalid_device_id",
            "deviceId must be 1..=128 non-whitespace, non-control characters",
        ));
    }

    // Verify the pairing device does not collide with MacBook's own `sync_meta.device_id` before
    // consuming the single-use pairing code.
    let state_check = state.clone();
    let check_device_id = trimmed_device_id.clone();
    tokio::task::spawn_blocking(move || {
        let vault = open_server_vault(&state_check)?;
        let meta = vault
            .sync_meta()
            .map_err(|e| ApiError::internal(format!("Failed to read sync_meta: {e}")))?;
        if meta.device_id == check_device_id {
            return Err(ApiError::bad_request(
                "device_id_collision",
                "Paired deviceId must differ from MacBook's local deviceId",
            ));
        }
        Ok::<_, ApiError>(())
    })
    .await
    .map_err(|e| ApiError::internal(format!("Pair precheck task panicked: {e}")))??;

    let issued = state
        .auth
        .consume_pairing_code_and_issue_token(&req.pairing_code, &trimmed_device_id, &req.device_name)
        .map_err(|e| ApiError::bad_request("invalid_pair_request", e))?;

    let Some((bearer_token, stored_record)) = issued else {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_pairing_code",
            "Pairing code is invalid, already used, or expired",
        ));
    };

    let state_clone = state.clone();
    let device_id = stored_record.device_id.clone();
    let device_name = stored_record.device_name.clone();
    let register_result = tokio::task::spawn_blocking(move || {
        let mut vault = open_server_vault(&state_clone)?;
        vault
            .upsert_sync_peer(&device_id, &device_name)
            .map_err(|e| ApiError::internal(format!("Failed to register sync peer: {e}")))?;
        let meta = vault
            .sync_meta()
            .map_err(|e| ApiError::internal(format!("Failed to read sync_meta: {e}")))?;
        Ok::<_, ApiError>((meta.vault_id, meta.device_id))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Pair task panicked: {e}")));

    let (vault_id, server_device_id) = match register_result {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => {
            let _ = state.auth.revoke_device(&stored_record.device_id);
            return Err(err);
        }
        Err(err) => {
            let _ = state.auth.revoke_device(&stored_record.device_id);
            return Err(err);
        }
    };

    Ok(Json(PairResponse {
        protocol_version: SYNC_PROTOCOL_VERSION,
        bearer_token,
        vault_id,
        server_device_id,
        server_device_name: state.device_name.clone(),
        cert_fingerprint: state.cert_fingerprint.clone(),
    }))
}

async fn handle_handshake(
    State(state): State<SyncServerState>,
    RequirePeerAuth(peer): RequirePeerAuth,
    Json(req): Json<HandshakeRequest>,
) -> Result<Json<HandshakeResponse>, ApiError> {
    if req.device_id != peer.device_id {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "device_id_mismatch",
            "Authenticated Bearer token does not match request deviceId",
        ));
    }

    let state_clone = state.clone();
    let response = tokio::task::spawn_blocking(move || {
        let mut vault = open_server_vault(&state_clone)?;
        let meta = vault
            .sync_meta()
            .map_err(|e| ApiError::internal(format!("Failed to read sync_meta: {e}")))?;

        if let Some(ref client_vault_id) = req.vault_id {
            if client_vault_id != &meta.vault_id {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "vault_mismatch",
                    format!(
                        "Device is paired to Vault '{}' but server is serving Vault '{}'",
                        client_vault_id, meta.vault_id
                    ),
                ));
            }
        }

        let server_outbox_seq = vault
            .latest_outbox_seq()
            .map_err(|e| ApiError::internal(format!("Failed to read latest_outbox_seq: {e}")))?;

        let peer_name = if req.device_name.trim().is_empty() {
            peer.device_name.as_str()
        } else {
            req.device_name.trim()
        };
        let mut peer_row = vault
            .upsert_sync_peer(&peer.device_id, peer_name)
            .map_err(|e| ApiError::internal(format!("Failed to upsert sync peer: {e}")))?;

        // Clamp client-reported `last_pulled_seq` to `0..=server_outbox_seq` so a peer can never
        // poison `last_pushed_seq` beyond existing server ops and suppress future conflict detection.
        let clamped_pushed_seq = req.last_pulled_seq.clamp(0, server_outbox_seq);
        if clamped_pushed_seq > peer_row.last_pushed_seq {
            peer_row = vault
                .update_sync_peer_cursors(&peer.device_id, None, Some(clamped_pushed_seq))
                .map_err(|e| ApiError::internal(format!("Failed to update peer cursor: {e}")))?;
        }

        let bootstrap_required = req.vault_id.is_none();

        Ok::<_, ApiError>(HandshakeResponse {
            protocol_version: SYNC_PROTOCOL_VERSION,
            vault_id: meta.vault_id,
            server_device_id: meta.device_id,
            server_device_name: state_clone.device_name.clone(),
            server_outbox_seq,
            server_last_hlc: meta.last_hlc,
            peer_last_pulled_seq: peer_row.last_pulled_seq,
            peer_last_pushed_seq: peer_row.last_pushed_seq,
            bootstrap_required,
        })
    })
    .await
    .map_err(|e| ApiError::internal(format!("Handshake task panicked: {e}")))??;

    Ok(Json(response))
}

async fn handle_bootstrap(
    State(state): State<SyncServerState>,
    RequirePeerAuth(peer): RequirePeerAuth,
) -> Result<Response, ApiError> {
    let state_clone = state.clone();
    let peer_device_id = peer.device_id.clone();
    let peer_device_name = peer.device_name.clone();

    let (tmp_snap_path, header_bytes, db_sha256, db_size_bytes) =
        tokio::task::spawn_blocking(move || {
            let sync_cfg_dir = vault_sync_config_dir(&state_clone.config_dir, &state_clone.vault_id)
                .map_err(ApiError::internal)?;
            fs::create_dir_all(&sync_cfg_dir)
                .map_err(|e| ApiError::internal(format!("Failed to create sync dir: {e}")))?;
            let tmp_snap_path =
                sync_cfg_dir.join(format!(".bootstrap-snap-{}.db", Uuid::new_v4()));
            let mut guard = TempFileDropGuard::new(tmp_snap_path.clone());

            let mut vault = open_server_vault(&state_clone)?;
            let meta = vault
                .create_bootstrap_snapshot(&tmp_snap_path)
                .map_err(|e| ApiError::internal(format!("Failed to create bootstrap snapshot: {e}")))?;
            let db_size_bytes = fs::metadata(&tmp_snap_path)
                .map_err(|e| ApiError::internal(format!("Failed to stat bootstrap snapshot: {e}")))?
                .len();
            let db_sha256 = compute_file_sha256(&tmp_snap_path)
                .map_err(|e| ApiError::internal(format!("Failed to hash bootstrap snapshot: {e}")))?;

            let _ = vault.upsert_sync_peer(&peer_device_id, &peer_device_name);
            let _ = vault.update_sync_peer_cursors(&peer_device_id, None, Some(meta.outbox_seq));

            let manifest = BootstrapManifest {
                protocol_version: SYNC_PROTOCOL_VERSION,
                vault_id: meta.vault_id,
                source_device_id: meta.source_device_id,
                outbox_seq: meta.outbox_seq,
                last_hlc: meta.last_hlc,
                db_size_bytes,
                db_sha256: db_sha256.clone(),
                blobs: meta.blobs,
                oversized_inbox_warnings: meta.oversized_inbox_warnings,
            };
            let header_bytes = encode_bootstrap_frame_header(&manifest)
                .map_err(|e| ApiError::internal(format!("Failed to encode bootstrap header: {e}")))?;

            guard.disarm();
            Ok::<_, ApiError>((tmp_snap_path, header_bytes, db_sha256, db_size_bytes))
        })
        .await
        .map_err(|e| ApiError::internal(format!("Bootstrap task panicked: {e}")))??;

    let cleanup_guard = TempFileDropGuard::new(tmp_snap_path.clone());
    let tokio_file = tokio::fs::File::open(&tmp_snap_path)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to open bootstrap snapshot: {e}")))?;

    let total_len = (header_bytes.len() as u64) + db_size_bytes;
    let stream = BootstrapFrameStream {
        header: Some(Bytes::from(header_bytes)),
        file_stream: ReaderStream::with_capacity(tokio_file, STREAM_CHUNK_BYTES),
        _cleanup: cleanup_guard,
    };

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.cubby-bootstrap"),
    );
    if let Ok(val) = HeaderValue::from_str(&total_len.to_string()) {
        headers.insert(CONTENT_LENGTH, val);
    }
    if let Ok(val) = HeaderValue::from_str(&db_sha256) {
        headers.insert("x-cubby-bootstrap-db-sha256", val);
    }
    Ok(resp)
}

async fn handle_push_ops(
    State(state): State<SyncServerState>,
    RequirePeerAuth(peer): RequirePeerAuth,
    Json(req): Json<SyncOpsPushRequest>,
) -> Result<Json<SyncOpsPushResponse>, ApiError> {
    if req.device_id != peer.device_id {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "device_id_mismatch",
            "Authenticated Bearer token does not match request deviceId",
        ));
    }

    let state_clone = state.clone();
    let response = tokio::task::spawn_blocking(move || {
        let mut vault = open_server_vault(&state_clone)?;
        let peer_name = if req.device_name.trim().is_empty() {
            peer.device_name.clone()
        } else {
            req.device_name.trim().to_string()
        };
        vault
            .upsert_sync_peer(&peer.device_id, &peer_name)
            .map_err(|e| ApiError::internal(format!("Failed to upsert sync peer: {e}")))?;

        let ctx = RemoteApplyContext {
            peer_device_id: peer.device_id.clone(),
            peer_device_name: peer_name,
            local_device_name: state_clone.device_name.clone(),
            local_pushed_seq_watermark: None,
        };
        let apply_result = vault
            .apply_remote_ops(&ctx, &req.ops)
            .map_err(|e| ApiError::bad_request("apply_ops_failed", e.to_string()))?;

        let inbox_result = vault
            .reconcile_remote_inbox_manifest(&req.inbox_entries)
            .map_err(|e| ApiError::bad_request("reconcile_inbox_failed", e.to_string()))?;

        let pulled_seq = req.max_pushed_seq.max(apply_result.max_applied_seq);
        if pulled_seq > 0 {
            vault
                .update_sync_peer_cursors(&peer.device_id, Some(pulled_seq), None)
                .map_err(|e| ApiError::internal(format!("Failed to update peer cursor: {e}")))?;
        } else {
            // Still stamp `last_synced_at` even on an Inbox-only or empty push.
            vault
                .update_sync_peer_cursors(&peer.device_id, None, None)
                .map_err(|e| ApiError::internal(format!("Failed to stamp last_synced_at: {e}")))?;
        }

        let server_outbox_seq = vault
            .latest_outbox_seq()
            .map_err(|e| ApiError::internal(format!("Failed to read latest_outbox_seq: {e}")))?;
        let server_last_hlc = vault
            .sync_meta()
            .map_err(|e| ApiError::internal(format!("Failed to read sync_meta: {e}")))?
            .last_hlc;

        Ok::<_, ApiError>(SyncOpsPushResponse {
            apply_result,
            inbox_result,
            server_outbox_seq,
            server_last_hlc,
        })
    })
    .await
    .map_err(|e| ApiError::internal(format!("Push ops task panicked: {e}")))??;

    Ok(Json(response))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullOpsQuery {
    #[serde(default)]
    since: i64,
    #[serde(default, alias = "inbox_since_hlc")]
    inbox_since_hlc: Option<String>,
}

async fn handle_pull_ops(
    State(state): State<SyncServerState>,
    RequirePeerAuth(peer): RequirePeerAuth,
    Query(query): Query<PullOpsQuery>,
) -> Result<Json<SyncOpsPullResponse>, ApiError> {
    let state_clone = state.clone();
    let response = tokio::task::spawn_blocking(move || {
        let mut vault = open_server_vault(&state_clone)?;
        let refresh = vault
            .refresh_local_inbox_manifest()
            .map_err(|e| ApiError::internal(format!("Failed to refresh Inbox manifest: {e}")))?;

        let since = query.since.max(0);
        let ops = vault
            .list_sync_outbox_since(since)
            .map_err(|e| ApiError::internal(format!("Failed to list sync_outbox: {e}")))?;
        let inbox_entries = match query.inbox_since_hlc.as_deref() {
            Some(hlc) if !hlc.trim().is_empty() => vault
                .list_inbox_manifest_since_hlc(hlc.trim())
                .map_err(|e| ApiError::internal(format!("Failed to list Inbox manifest: {e}")))?,
            _ => vault
                .list_inbox_manifest_entries()
                .map_err(|e| ApiError::internal(format!("Failed to list Inbox manifest: {e}")))?,
        };

        let server_outbox_seq = vault
            .latest_outbox_seq()
            .map_err(|e| ApiError::internal(format!("Failed to read latest_outbox_seq: {e}")))?;

        // Peer pulling `since = N` acknowledges it has already pulled everything <= min(N, server_outbox_seq).
        let clamped_since = since.clamp(0, server_outbox_seq);
        let _ = vault.upsert_sync_peer(&peer.device_id, &peer.device_name);
        let _ = vault.update_sync_peer_cursors(
            &peer.device_id,
            None,
            if clamped_since > 0 {
                Some(clamped_since)
            } else {
                None
            },
        );

        let server_last_hlc = vault
            .sync_meta()
            .map_err(|e| ApiError::internal(format!("Failed to read sync_meta: {e}")))?
            .last_hlc;

        Ok::<_, ApiError>(SyncOpsPullResponse {
            ops,
            inbox_entries,
            server_outbox_seq,
            server_last_hlc,
            oversized_inbox_warnings: refresh.oversized_warnings,
        })
    })
    .await
    .map_err(|e| ApiError::internal(format!("Pull ops task panicked: {e}")))??;

    Ok(Json(response))
}

#[derive(Debug, Deserialize)]
struct HeadBlobQuery {
    path: Option<String>,
}

async fn handle_head_blob(
    State(state): State<SyncServerState>,
    RequirePeerAuth(_peer): RequirePeerAuth,
    AxumPath(sha256): AxumPath<String>,
    Query(query): Query<HeadBlobQuery>,
) -> Result<Response, ApiError> {
    validate_sha256_hex(&sha256)
        .map_err(|e| ApiError::bad_request("invalid_sha256", e.to_string()))?;

    let state_clone = state.clone();
    let sha_clone = sha256.clone();
    let requested_path = query.path;
    let found = tokio::task::spawn_blocking(move || {
        if let Some(rel_path) = requested_path {
            let (kind, clean_rel) = validate_vault_blob_relative_path(&rel_path)
                .map_err(|e| ApiError::bad_request("invalid_path", e.to_string()))?;
            verify_ancestors_no_symlinks(&state_clone.vault_root, &clean_rel)
                .map_err(|e| ApiError::bad_request("invalid_path", e.to_string()))?;

            let allowed_root = match kind {
                BlobKind::Asset => state_clone.vault_root.join(VAULT_ASSETS_DIRNAME),
                BlobKind::Inbox => state_clone.vault_root.join(VAULT_INBOX_DIRNAME),
                BlobKind::ClassroomPhoto => {
                    state_clone.vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME)
                }
            };
            let full = state_clone.vault_root.join(&clean_rel);
            let Ok(meta) = fs::symlink_metadata(&full) else {
                return Ok::<_, ApiError>(None);
            };
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Ok(None);
            }
            let Ok(canon_allowed) = fs::canonicalize(&allowed_root) else {
                return Ok(None);
            };
            let Ok(canon_full) = fs::canonicalize(&full) else {
                return Ok(None);
            };
            if !canon_full.starts_with(&canon_allowed) || canon_full == canon_allowed {
                return Err(ApiError::bad_request(
                    "invalid_path",
                    format!("Blob path escapes allowed Vault directory: '{rel_path}'"),
                ));
            }
            let actual_sha = compute_file_sha256(&canon_full)
                .map_err(|e| ApiError::internal(format!("Failed to hash blob: {e}")))?;
            if actual_sha == sha_clone {
                return Ok(Some(meta.len()));
            }
            return Ok(None);
        }

        let vault = open_server_vault(&state_clone)?;
        let path = vault
            .find_blob_path_by_sha256(&sha_clone)
            .map_err(|e| ApiError::internal(format!("Blob lookup failed: {e}")))?;
        let Some(path) = path else {
            return Ok::<_, ApiError>(None);
        };
        let len = fs::metadata(&path)
            .map_err(|e| ApiError::internal(format!("Failed to stat blob: {e}")))?
            .len();
        Ok(Some(len))
    })
    .await
    .map_err(|e| ApiError::internal(format!("HEAD blob task panicked: {e}")))??;

    let Some(len) = found else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("Blob not found: {sha256}"),
        ));
    };

    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::OK;
    if let Ok(val) = HeaderValue::from_str(&len.to_string()) {
        resp.headers_mut().insert(CONTENT_LENGTH, val);
    }
    if let Ok(val) = HeaderValue::from_str(&sha256) {
        resp.headers_mut().insert("x-cubby-blob-sha256", val);
    }
    Ok(resp)
}

async fn handle_get_blob(
    State(state): State<SyncServerState>,
    RequirePeerAuth(_peer): RequirePeerAuth,
    AxumPath(sha256): AxumPath<String>,
) -> Result<Response, ApiError> {
    validate_sha256_hex(&sha256)
        .map_err(|e| ApiError::bad_request("invalid_sha256", e.to_string()))?;

    let state_clone = state.clone();
    let sha_clone = sha256.clone();
    let found = tokio::task::spawn_blocking(move || {
        let vault = open_server_vault(&state_clone)?;
        let path = vault
            .find_blob_path_by_sha256(&sha_clone)
            .map_err(|e| ApiError::internal(format!("Blob lookup failed: {e}")))?;
        Ok::<_, ApiError>(path)
    })
    .await
    .map_err(|e| ApiError::internal(format!("GET blob task panicked: {e}")))??;

    let Some(path) = found else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("Blob not found: {sha256}"),
        ));
    };

    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to open blob file: {e}")))?;
    // Read Content-Length from the opened file descriptor to avoid stat/open TOCTOU.
    let len = file
        .metadata()
        .await
        .map_err(|e| ApiError::internal(format!("Failed to stat opened blob fd: {e}")))?
        .len();
    let stream = ReaderStream::with_capacity(file, STREAM_CHUNK_BYTES);

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Ok(val) = HeaderValue::from_str(&len.to_string()) {
        resp.headers_mut().insert(CONTENT_LENGTH, val);
    }
    if let Ok(val) = HeaderValue::from_str(&sha256) {
        resp.headers_mut().insert("x-cubby-blob-sha256", val);
    }
    Ok(resp)
}

#[derive(Debug, Deserialize)]
struct PutBlobQuery {
    path: Option<String>,
}

async fn handle_put_blob(
    State(state): State<SyncServerState>,
    RequirePeerAuth(_peer): RequirePeerAuth,
    AxumPath(expected_sha256): AxumPath<String>,
    Query(query): Query<PutBlobQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<BlobUploadResponse>, ApiError> {
    validate_sha256_hex(&expected_sha256)
        .map_err(|e| ApiError::bad_request("invalid_sha256", e.to_string()))?;

    let relative_path = query
        .path
        .or_else(|| {
            headers
                .get("x-cubby-blob-path")
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned)
        })
        .ok_or_else(|| {
            ApiError::bad_request(
                "missing_blob_path",
                "Missing required 'path' query parameter or X-Cubby-Blob-Path header",
            )
        })?;

    let expected_content_len: Option<u64> = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());
    if let Some(len) = expected_content_len {
        if len > state.max_blob_upload_bytes {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "blob_too_large",
                format!(
                    "Blob exceeds maximum upload limit ({} bytes)",
                    state.max_blob_upload_bytes
                ),
            ));
        }
    }

    let (kind, clean_rel) = validate_vault_blob_relative_path(&relative_path)
        .map_err(|e| ApiError::bad_request("invalid_path", e.to_string()))?;

    // Validate symlink safety and prepare destination parent directory synchronously.
    let vault_root = state.vault_root.clone();
    let clean_rel_clone = clean_rel.clone();
    let rel_for_err = relative_path.clone();
    let (tmp_path, final_path) = tokio::task::spawn_blocking(move || {
        prepare_blob_upload_paths(&vault_root, kind, &clean_rel_clone, &rel_for_err)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Prepare blob upload task panicked: {e}")))??;

    // RAII guard guarantees temp file is ALWAYS deleted on disconnect, EOF, tamper, or panic.
    let mut cleanup_guard = TempFileDropGuard::new(tmp_path.clone());

    let mut tmp_file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to create upload temp file: {e}")))?;

    let mut hasher = Sha256::new();
    let mut total_bytes: u64 = 0;
    let mut stream = body.into_data_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| {
            ApiError::bad_request(
                "stream_interrupted",
                format!("Blob upload interrupted before completion: {e}"),
            )
        })?;
        total_bytes = total_bytes.saturating_add(chunk.len() as u64);
        if total_bytes > state.max_blob_upload_bytes {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "blob_too_large",
                format!(
                    "Blob exceeds maximum upload limit ({} bytes)",
                    state.max_blob_upload_bytes
                ),
            ));
        }
        hasher.update(&chunk);
        tmp_file
            .write_all(&chunk)
            .await
            .map_err(|e| ApiError::internal(format!("Failed writing upload temp file: {e}")))?;
    }

    if let Some(expected_len) = expected_content_len {
        if total_bytes != expected_len {
            return Err(ApiError::bad_request(
                "incomplete_upload",
                format!(
                    "Upload truncated: expected {expected_len} bytes, received {total_bytes} bytes"
                ),
            ));
        }
    }

    tmp_file
        .flush()
        .await
        .map_err(|e| ApiError::internal(format!("Failed flushing upload temp file: {e}")))?;
    tmp_file
        .sync_all()
        .await
        .map_err(|e| ApiError::internal(format!("Failed syncing upload temp file: {e}")))?;
    drop(tmp_file);

    let actual_sha256 = hex_lower(&hasher.finalize());
    let sha_matches: bool = actual_sha256
        .as_bytes()
        .ct_eq(expected_sha256.as_bytes())
        .into();
    if !sha_matches {
        return Err(ApiError::bad_request(
            "sha256_mismatch",
            format!(
                "SHA-256 mismatch for blob '{relative_path}': expected {expected_sha256}, got {actual_sha256}"
            ),
        ));
    }

    // Re-check ancestor/leaf symlink containment immediately before atomic rename.
    let vault_root_recheck = state.vault_root.clone();
    let clean_rel_recheck = clean_rel.clone();
    tokio::task::spawn_blocking(move || {
        verify_ancestors_no_symlinks(&vault_root_recheck, &clean_rel_recheck)
            .map_err(|e| ApiError::bad_request("invalid_path", e.to_string()))
    })
    .await
    .map_err(|e| ApiError::internal(format!("Blob recheck task panicked: {e}")))??;

    tokio::fs::rename(&tmp_path, &final_path)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to finalize uploaded blob: {e}")))?;
    cleanup_guard.disarm();

    // Hydrate `sync_inbox_manifest` mtime_ms >= 0 when an Inbox blob finishes installing so
    // `refresh_local_inbox_manifest()` recognizes the file as hydrated without re-hashing.
    if kind == BlobKind::Inbox {
        let state_clone = state.clone();
        let rel_clone = relative_path.clone();
        let sha_clone = expected_sha256.clone();
        let final_clone = final_path.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Ok(vault) = open_server_vault(&state_clone) {
                let _ = vault.hydrate_inbox_manifest_blob(&rel_clone, &sha_clone, &final_clone);
            }
        })
        .await;
    }

    Ok(Json(BlobUploadResponse {
        sha256: expected_sha256,
        relative_path,
        size_bytes: total_bytes,
    }))
}

fn prepare_blob_upload_paths(
    vault_root: &Path,
    kind: BlobKind,
    clean_rel: &Path,
    raw_rel: &str,
) -> Result<(PathBuf, PathBuf), ApiError> {
    verify_ancestors_no_symlinks(vault_root, clean_rel)
        .map_err(|e| ApiError::bad_request("invalid_path", e.to_string()))?;

    let allowed_root = match kind {
        BlobKind::Asset => vault_root.join(VAULT_ASSETS_DIRNAME),
        BlobKind::Inbox => vault_root.join(VAULT_INBOX_DIRNAME),
        BlobKind::ClassroomPhoto => vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME),
    };
    fs::create_dir_all(&allowed_root)
        .map_err(|e| ApiError::internal(format!("Failed to create blob root directory: {e}")))?;

    let dest_path = vault_root.join(clean_rel);
    let parent_dir = dest_path
        .parent()
        .ok_or_else(|| ApiError::bad_request("invalid_path", format!("Invalid path: {raw_rel}")))?;
    fs::create_dir_all(parent_dir)
        .map_err(|e| ApiError::internal(format!("Failed to create blob parent directory: {e}")))?;

    let canon_allowed = fs::canonicalize(&allowed_root)
        .map_err(|e| ApiError::internal(format!("Failed to canonicalize blob root: {e}")))?;
    let canon_parent = fs::canonicalize(parent_dir)
        .map_err(|e| ApiError::internal(format!("Failed to canonicalize blob parent: {e}")))?;
    if !canon_parent.starts_with(&canon_allowed) {
        return Err(ApiError::bad_request(
            "invalid_path",
            format!("Blob path escapes allowed directory: '{raw_rel}'"),
        ));
    }

    let filename = dest_path.file_name().ok_or_else(|| {
        ApiError::bad_request("invalid_path", format!("Missing filename in path: {raw_rel}"))
    })?;
    let tmp_path = canon_parent.join(format!(".cubby-upload-{}.tmp", Uuid::new_v4()));
    let final_path = canon_parent.join(filename);
    Ok((tmp_path, final_path))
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

async fn handle_print_provisioning(
    State(state): State<SyncServerState>,
    RequirePeerAuth(_peer): RequirePeerAuth,
) -> Result<Json<MobilePrintProvisioningResponse>, ApiError> {
    let provider = Arc::clone(&state.print_provider);
    let response = tokio::task::spawn_blocking(move || {
        provider
            .provision_mobile_printers()
            .map_err(ApiError::internal)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Print provisioning task panicked: {e}")))??;

    Ok(Json(response))
}

#[derive(Debug, Deserialize)]
struct OfficePrintPdfsQuery {
    today: Option<String>,
}

async fn handle_list_office_print_pdfs(
    State(state): State<SyncServerState>,
    RequirePeerAuth(_peer): RequirePeerAuth,
    Query(query): Query<OfficePrintPdfsQuery>,
) -> Result<Json<OfficePrintPdfManifest>, ApiError> {
    let today_iso = resolve_today_iso(query.today.as_deref())
        .map_err(|e| ApiError::bad_request("invalid_date", e))?;

    let state_clone = state.clone();
    let manifest = tokio::task::spawn_blocking(move || {
        let vault = open_server_vault(&state_clone)?;
        state_clone
            .print_provider
            .list_scheduled_office_pdfs(&vault, &today_iso)
            .map_err(ApiError::internal)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Office PDF manifest task panicked: {e}")))??;

    Ok(Json(manifest))
}

async fn handle_get_office_print_pdf(
    State(state): State<SyncServerState>,
    RequirePeerAuth(_peer): RequirePeerAuth,
    AxumPath(asset_id): AxumPath<String>,
) -> Result<Response, ApiError> {
    validate_asset_id(&asset_id)
        .map_err(|e| ApiError::bad_request("invalid_asset_id", e))?;

    let state_clone = state.clone();
    let asset_id_clone = asset_id.clone();
    let found = tokio::task::spawn_blocking(move || {
        let vault = open_server_vault(&state_clone)?;
        state_clone
            .print_provider
            .open_office_print_pdf(&vault, &asset_id_clone)
            .map_err(ApiError::internal)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Office PDF lookup task panicked: {e}")))??;

    let Some((pdf_path, pdf_sha256)) = found else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            format!("Cached Office PDF not found for Asset '{asset_id}'"),
        ));
    };

    // Reject symlinks/non-regular files even if returned by a custom provider.
    let meta = tokio::fs::symlink_metadata(&pdf_path)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to inspect cached Office PDF: {e}")))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(ApiError::bad_request(
            "invalid_path",
            "Cached Office PDF path is not a regular file",
        ));
    }

    let file = tokio::fs::File::open(&pdf_path)
        .await
        .map_err(|e| ApiError::internal(format!("Failed to open cached Office PDF: {e}")))?;
    // Read Content-Length from the opened file descriptor to avoid stat/open TOCTOU.
    let len = file
        .metadata()
        .await
        .map_err(|e| ApiError::internal(format!("Failed to stat opened Office PDF fd: {e}")))?
        .len();
    let stream = ReaderStream::with_capacity(file, STREAM_CHUNK_BYTES);

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/pdf"),
    );
    if let Ok(val) = HeaderValue::from_str(&len.to_string()) {
        resp.headers_mut().insert(CONTENT_LENGTH, val);
    }
    if let Ok(val) = HeaderValue::from_str(&pdf_sha256) {
        resp.headers_mut().insert("x-cubby-pdf-sha256", val);
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;
    use cubby_core::vault::trash::FakeTrashAdapter;
    use cubby_core::vault::{compute_bytes_sha256, VAULT_DB_FILENAME};
    use tempfile::TempDir;
    use tower::ServiceExt;

    struct DummyPrintProvider;
    impl SyncPrintProvider for DummyPrintProvider {
        fn provision_mobile_printers(&self) -> Result<MobilePrintProvisioningResponse, String> {
            Err("unused".to_string())
        }
        fn list_scheduled_office_pdfs(
            &self,
            _vault: &Vault,
            _today_iso: &str,
        ) -> Result<OfficePrintPdfManifest, String> {
            Err("unused".to_string())
        }
        fn open_office_print_pdf(
            &self,
            _vault: &Vault,
            _asset_id: &str,
        ) -> Result<Option<(PathBuf, String)>, String> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn classroom_photo_blob_routes_put_head_get_and_reject_tamper_or_bad_shape() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let config_dir = dir.path().join("Config");
        fs::create_dir_all(&config_dir).expect("mkdir config");

        let vault = Vault::create(&vault_root).expect("create vault");
        let vault_id = vault.sync_meta().expect("meta").vault_id;
        drop(vault);

        let auth = Arc::new(
            SyncAuthStore::load(
                &config_dir,
                &vault_id,
                chrono::Duration::minutes(5),
            )
            .expect("auth store"),
        );
        let pairing = auth.current_or_generate_pairing_code().expect("code");
        let (token, _) = auth
            .consume_pairing_code_and_issue_token(&pairing.code, "ios-route-1", "iPhone")
            .expect("issue token")
            .expect("some token");

        let state = SyncServerState {
            vault_root: vault_root.clone(),
            vault_id,
            config_dir,
            device_name: "MacBook".to_string(),
            cert_fingerprint: "00".repeat(32),
            auth,
            trash: Arc::new(FakeTrashAdapter::new()),
            print_provider: Arc::new(DummyPrintProvider),
            max_blob_upload_bytes: DEFAULT_MAX_BLOB_UPLOAD_BYTES,
        };
        let app = build_sync_router(state);

        let payload = b"classroom-photo-route-bytes";
        let sha = compute_bytes_sha256(payload);
        let rel = "classroom_photos/photos/ph-route/img.jpg";

        // 1. HEAD before upload returns 404.
        let head_missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("HEAD")
                    .uri(format!("/sync/blobs/{sha}?path={rel}"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("head missing");
        assert_eq!(head_missing.status(), StatusCode::NOT_FOUND);

        // 2. PUT with tampered bytes returns 400 and leaves zero files behind.
        let put_tamper = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/sync/blobs/{sha}?path={rel}"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(b"tampered".to_vec()))
                    .unwrap(),
            )
            .await
            .expect("put tamper");
        assert_eq!(put_tamper.status(), StatusCode::BAD_REQUEST);
        assert!(!vault_root.join(rel).exists());

        // 3. PUT with disallowed classroom_photos/ subspace shape returns 400.
        let put_bad_shape = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/sync/blobs/{sha}?path=classroom_photos/unknown/id/x.jpg"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(payload.to_vec()))
                    .unwrap(),
            )
            .await
            .expect("put bad shape");
        assert_eq!(put_bad_shape.status(), StatusCode::BAD_REQUEST);

        // 4. PUT valid classroom_photos/ blob returns 200 and installs atomically on disk.
        let put_ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/sync/blobs/{sha}?path={rel}"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(payload.to_vec()))
                    .unwrap(),
            )
            .await
            .expect("put ok");
        assert_eq!(put_ok.status(), StatusCode::OK);
        assert_eq!(fs::read(vault_root.join(rel)).unwrap(), payload);

        // 5. Path-scoped HEAD now returns 200.
        let head_ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("HEAD")
                    .uri(format!("/sync/blobs/{sha}?path={rel}"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("head ok");
        assert_eq!(head_ok.status(), StatusCode::OK);

        // 6. Record matching `classroom_photos` row and verify GET /sync/blobs/:sha streams it back.
        {
            let conn = rusqlite::Connection::open(vault_root.join(VAULT_DB_FILENAME)).unwrap();
            conn.execute(
                "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                 VALUES ('ph-route', NULL, ?1, ?2, ?3, 'img.jpg', NULL, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
                rusqlite::params![rel, sha, payload.len() as i64],
            )
            .expect("insert classroom_photo row");
        }
        let get_ok = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/sync/blobs/{sha}"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("get ok");
        assert_eq!(get_ok.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(get_ok.into_body(), 1024 * 1024)
            .await
            .expect("read body");
        assert_eq!(body_bytes.as_ref(), payload);
    }
}
