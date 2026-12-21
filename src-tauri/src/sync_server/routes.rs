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
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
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
use cubby_core::face_analysis;
use cubby_core::vault::blob_store::{BlobKind, ClassroomMediaKind};
use cubby_core::vault::trash::TrashAdapter;
use cubby_core::vault::{
    compute_file_sha256, encode_bootstrap_frame_header, resolve_contained_file,
    validate_sha256_hex, BlobInstallError, BlobInstallOptions, BlobUploadResponse,
    BootstrapManifest, FaceCache, HandshakeRequest, HandshakeResponse, PairRequest, PairResponse,
    RemoteApplyContext, StagedBlobInstall, SyncErrorResponse, SyncOpsPullResponse,
    SyncOpsPushRequest, SyncOpsPushResponse, TempFileGuard, Vault, VaultError, VaultPathScope,
    SYNC_PROTOCOL_VERSION,
};
use futures_util::Stream;
use futures_util::StreamExt;
use serde::Deserialize;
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

pub type AssetBlobInstalledCallback = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone)]
pub struct SyncServerState {
    pub vault_root: PathBuf,
    pub vault_id: String,
    pub config_dir: PathBuf,
    pub face_cache_path: Option<PathBuf>,
    pub device_name: String,
    pub cert_fingerprint: String,
    pub auth: Arc<SyncAuthStore>,
    pub trash: Arc<dyn TrashAdapter>,
    pub print_provider: Arc<dyn SyncPrintProvider>,
    pub max_blob_upload_bytes: u64,
    /// Optional host callback invoked with the affected `asset_id` immediately after a
    /// `BlobKind::Asset` blob is written to disk (used by Desktop to evict `ThumbnailCache` and
    /// emit `vault-changed` so UI refreshes after `POST /sync/ops` -> `PUT /sync/blobs`).
    pub on_asset_blob_installed: Option<AssetBlobInstalledCallback>,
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

/// Stream wrapper yielding an initial in-memory header chunk followed by a file `ReaderStream`,
/// deleting the temporary snapshot file as soon as the stream completes or is dropped mid-transfer.
struct BootstrapFrameStream {
    header: Option<Bytes>,
    file_stream: ReaderStream<tokio::fs::File>,
    _cleanup: TempFileGuard,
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

fn open_server_vault_with_face_cache(state: &SyncServerState) -> Result<Vault, ApiError> {
    let mut vault = open_server_vault(state)?;
    if let Some(ref face_cache_path) = state.face_cache_path {
        let cache = FaceCache::open_for_vault(face_cache_path, &vault)
            .map_err(|e| ApiError::internal(format!("Failed to open FaceCache: {e}")))?;
        vault
            .set_face_cache(Some(Arc::new(Mutex::new(cache))))
            .map_err(|e| ApiError::internal(format!("Failed to attach FaceCache: {e}")))?;
    }
    Ok(vault)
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
            let mut guard = TempFileGuard::new(tmp_snap_path.clone());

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

    let cleanup_guard = TempFileGuard::new(tmp_snap_path.clone());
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
        let mut vault = open_server_vault_with_face_cache(&state_clone)?;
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

        if !req.ops.is_empty() {
            if let Some(cache_arc) = vault.face_cache() {
                let mut cache = cache_arc
                    .lock()
                    .map_err(|_| ApiError::internal("FaceCache lock poisoned"))?;
                let _ = face_analysis::reconcile_face_cache(&vault, &mut cache, None)
                    .map_err(|e| ApiError::internal(format!("FaceCache reconcile failed: {e}")))?;
            }
        }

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
            let Some(canon_full) = resolve_contained_file(
                &state_clone.vault_root,
                VaultPathScope::AnyBlob,
                &rel_path,
            )
            .map_err(|e| match e {
                VaultError::Validation(msg) => ApiError::bad_request("invalid_path", msg),
                other => ApiError::internal(format!("Failed to resolve blob path: {other}")),
            })?
            else {
                return Ok::<_, ApiError>(None);
            };
            let meta = fs::symlink_metadata(&canon_full)
                .map_err(|e| ApiError::internal(format!("Failed to stat blob: {e}")))?;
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

fn asset_id_from_relative_path(relative_path: &str) -> Option<&str> {
    let mut parts = relative_path.split('/');
    let first = parts.next()?;
    let asset_id = parts.next()?;
    if first == "assets" && !asset_id.is_empty() && parts.next().is_some() {
        Some(asset_id)
    } else {
        None
    }
}

fn map_blob_install_error(err: BlobInstallError) -> ApiError {
    match err {
        BlobInstallError::InvalidSha256(msg) => ApiError::bad_request("invalid_sha256", msg),
        BlobInstallError::InvalidPath(msg) => ApiError::bad_request("invalid_path", msg),
        BlobInstallError::SizeLimitExceeded { .. } => ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "blob_too_large",
            err.to_string(),
        ),
        BlobInstallError::SizeMismatch { .. } => {
            ApiError::bad_request("incomplete_upload", err.to_string())
        }
        BlobInstallError::Sha256Mismatch { .. } => {
            ApiError::bad_request("sha256_mismatch", err.to_string())
        }
        BlobInstallError::Io(e) => ApiError::internal(format!("Blob I/O error: {e}")),
        BlobInstallError::Trash(e) => ApiError::internal(format!("Failed to move replaced file to Trash: {e}")),
        BlobInstallError::Hydration(e) => {
            ApiError::internal(format!("Failed to hydrate Vault state: {e}"))
        }
    }
}

async fn handle_put_blob(
    State(state): State<SyncServerState>,
    RequirePeerAuth(_peer): RequirePeerAuth,
    AxumPath(expected_sha256): AxumPath<String>,
    Query(query): Query<PutBlobQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<BlobUploadResponse>, ApiError> {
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

    let vault_root = state.vault_root.clone();
    let rel_for_begin = relative_path.clone();
    let sha_for_begin = expected_sha256.clone();
    let max_bytes = state.max_blob_upload_bytes;
    let staged = tokio::task::spawn_blocking(move || {
        StagedBlobInstall::begin(
            &vault_root,
            &rel_for_begin,
            &sha_for_begin,
            BlobInstallOptions {
                max_bytes: Some(max_bytes),
                expected_bytes: expected_content_len,
            },
        )
        .map_err(map_blob_install_error)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Prepare blob upload task panicked: {e}")))??;

    let mut staged = Some(staged);
    let mut stream = body.into_data_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| {
            ApiError::bad_request(
                "stream_interrupted",
                format!("Blob upload interrupted before completion: {e}"),
            )
        })?;
        let mut active = staged.take().expect("staged blob install present");
        let (active, write_res) = tokio::task::spawn_blocking(move || {
            let res = active.write_chunk(&chunk).map_err(map_blob_install_error);
            (active, res)
        })
        .await
        .map_err(|e| ApiError::internal(format!("Write blob upload chunk task panicked: {e}")))?;
        staged = Some(active);
        write_res?;
    }

    let state_clone = state.clone();
    let active = staged.take().expect("staged blob install present");
    let installed = tokio::task::spawn_blocking(move || {
        let installed = active
            .finish_with_vault_opener(|| open_server_vault(&state_clone).map_err(|e| e.message))
            .map_err(map_blob_install_error)?;

        if installed.kind == BlobKind::Asset && !installed.skipped_stale {
            if let Some(ref on_installed) = state_clone.on_asset_blob_installed {
                if let Some(asset_id) = asset_id_from_relative_path(&installed.relative_path) {
                    on_installed(asset_id);
                }
            }
        }

        let is_face_relevant_blob = installed.kind == BlobKind::ClassroomPhoto
            && matches!(
                installed.classroom_kind,
                Some(ClassroomMediaKind::Photo | ClassroomMediaKind::Enrolment)
            );
        if is_face_relevant_blob {
            if let Some(ref face_cache_path) = state_clone.face_cache_path {
                let reconcile_res = open_server_vault(&state_clone)
                    .map_err(|e| e.message)
                    .and_then(|vault| {
                        let mut cache = FaceCache::open_for_vault(face_cache_path, &vault)
                            .map_err(|e| format!("Failed to open FaceCache: {e}"))?;
                        face_analysis::reconcile_face_cache(&vault, &mut cache, None)
                            .map_err(|e| format!("FaceCache reconcile failed: {e}"))
                    });
                if let Err(err) = reconcile_res {
                    eprintln!(
                        "Warning: post-blob FaceCache reconcile failed after installing '{}': {err}",
                        installed.relative_path
                    );
                }
            }
        }

        Ok::<_, ApiError>(installed)
    })
    .await
    .map_err(|e| ApiError::internal(format!("Finalize blob upload task panicked: {e}")))??;

    Ok(Json(BlobUploadResponse {
        sha256: installed.sha256,
        relative_path: installed.relative_path,
        size_bytes: installed.bytes_written,
    }))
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
            face_cache_path: None,
            device_name: "MacBook".to_string(),
            cert_fingerprint: "00".repeat(32),
            auth,
            trash: Arc::new(FakeTrashAdapter::new()),
            print_provider: Arc::new(DummyPrintProvider),
            max_blob_upload_bytes: DEFAULT_MAX_BLOB_UPLOAD_BYTES,
            on_asset_blob_installed: None,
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

    #[tokio::test]
    async fn asset_blob_put_evicts_thumbnail_cache_emits_notification_and_skips_stale_uploads() {
        use cubby_core::quicklook::NoopQuickLookThumbnailer;
        use cubby_core::vault::CreateFileAssetFromBytesInput;

        use crate::tauri_cmd::ThumbnailCache;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let config_dir = dir.path().join("Config");
        let thumb_dir = dir.path().join("Thumbs");
        fs::create_dir_all(&thumb_dir).expect("thumb dir");

        let (vault_id, asset_id, rel_path, v2_sha) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let asset = vault
                .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                    filename: "sheet.pdf".to_string(),
                    bytes: b"%PDF-1.4 v1".to_vec(),
                    ..Default::default()
                })
                .expect("create asset");
            let v2_sha = compute_bytes_sha256(b"%PDF-1.4 v2-synced");
            let vid = vault.sync_meta().expect("meta").vault_id;
            let rel = asset.relative_path.expect("relative_path");
            (vid, asset.id, rel, v2_sha)
        };

        // Simulate a winning remote metadata op already applied by `POST /sync/ops` pointing DB
        // at v2 while disk still holds v1 (and Desktop ThumbnailCache holds a cached entry for it).
        {
            let conn = rusqlite::Connection::open(vault_root.join(VAULT_DB_FILENAME)).unwrap();
            conn.execute(
                "UPDATE assets SET content_sha256 = ?1, size_bytes = ?2 WHERE id = ?3",
                rusqlite::params![v2_sha, b"%PDF-1.4 v2-synced".len() as i64, asset_id],
            )
            .expect("update asset sha to v2");
        }

        let thumb_cache = ThumbnailCache::new(thumb_dir.clone(), Arc::new(NoopQuickLookThumbnailer));
        let cached_thumb = thumb_dir.join(format!("{asset_id}__thumbnail__oldhash.jpg"));
        let cached_inspector = thumb_dir.join(format!("{asset_id}__inspector__oldhash.png"));
        fs::write(&cached_thumb, b"stale-thumb").expect("write stale thumb");
        fs::write(&cached_inspector, b"stale-inspector").expect("write stale inspector");
        assert!(cached_thumb.is_file());
        assert!(cached_inspector.is_file());

        let trash = Arc::new(FakeTrashAdapter::new());
        let notified_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let notified_clone = Arc::clone(&notified_ids);
        let cache_clone = thumb_cache.clone();

        let auth = Arc::new(
            SyncAuthStore::load(&config_dir, &vault_id, chrono::Duration::minutes(5))
                .expect("auth store"),
        );
        let pairing = auth.current_or_generate_pairing_code().expect("code");
        let (token, _) = auth
            .consume_pairing_code_and_issue_token(&pairing.code, "ios-asset-route", "iPhone")
            .expect("issue token")
            .expect("some token");

        let state = SyncServerState {
            vault_root: vault_root.clone(),
            vault_id,
            config_dir,
            face_cache_path: None,
            device_name: "MacBook".to_string(),
            cert_fingerprint: "00".repeat(32),
            auth,
            trash: trash.clone(),
            print_provider: Arc::new(DummyPrintProvider),
            max_blob_upload_bytes: DEFAULT_MAX_BLOB_UPLOAD_BYTES,
            on_asset_blob_installed: Some(Arc::new(move |aid| {
                cache_clone.remove_for_assets(&[aid.to_string()]);
                notified_clone.lock().unwrap().push(aid.to_string());
            })),
        };
        let app = build_sync_router(state);

        // 1. Upload winning v2 blob -> trashes v1, writes v2, evicts ThumbnailCache, fires callback.
        let put_v2 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/sync/blobs/{v2_sha}?path={rel_path}"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(&b"%PDF-1.4 v2-synced"[..]))
                    .unwrap(),
            )
            .await
            .expect("put v2");
        assert_eq!(put_v2.status(), StatusCode::OK);
        assert_eq!(
            fs::read(vault_root.join(&rel_path)).unwrap(),
            b"%PDF-1.4 v2-synced"
        );
        assert_eq!(trash.trashed_paths().len(), 1);
        assert!(
            !cached_thumb.exists() && !cached_inspector.exists(),
            "ThumbnailCache entries for replaced Asset must be evicted after blob install"
        );
        assert_eq!(*notified_ids.lock().unwrap(), vec![asset_id.clone()]);

        // 2. Upload a stale blob whose SHA does not match DB's winning v2 -> must NOT overwrite,
        //    must NOT trash v2, and must NOT fire callback again.
        let stale_bytes = b"%PDF-1.4 stale-loser";
        let stale_sha = compute_bytes_sha256(stale_bytes);
        let put_stale = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/sync/blobs/{stale_sha}?path={rel_path}"))
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(&stale_bytes[..]))
                    .unwrap(),
            )
            .await
            .expect("put stale");
        assert_eq!(put_stale.status(), StatusCode::OK);
        assert_eq!(
            fs::read(vault_root.join(&rel_path)).unwrap(),
            b"%PDF-1.4 v2-synced",
            "stale upload must not overwrite winning Asset blob"
        );
        assert_eq!(trash.trashed_paths().len(), 1);
        assert_eq!(
            *notified_ids.lock().unwrap(),
            vec![asset_id],
            "stale upload must not emit vault-changed / cache eviction"
        );
    }
}
