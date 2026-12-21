//! Platform-independent peer sync state machine (`ADR-0015`, `ADR-0019`, `ADR-0020`).
//!
//! Owns the full client-side sync protocol — local Vault inspection, handshake, virgin-Vault
//! `CUBB` bootstrap vs incremental bidirectional push/pull, convergence, cursor advancement,
//! content-addressed blob upload/download coordination (`StagedBlobInstall`), archive-aware
//! `BlobRetentionPolicy`, cooperative cancellation checkpoints, and atomic Phase 7 `FaceCache`
//! reconciliation — behind the synchronous [`PeerSyncTransport`] port with zero HTTP/TLS/Tokio
//! dependencies.

mod blobs;
mod bootstrap;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use thiserror::Error;

use crate::face_analysis;
use crate::vault::trash::{SoftDeleteTrashAdapter, TrashAdapter};
use crate::vault::{
    extract_referenced_blob_shas, resolve_existing_contained_file, BlobInstallError,
    BlobRetentionPolicy, FaceCache, HandshakeRequest, HandshakeResponse, OversizedInboxWarning,
    RemoteApplyContext, SyncOpsPullResponse, SyncOpsPushRequest, SyncOpsPushResponse, Vault,
    VaultError, VaultPathScope, OVERSIZED_INBOX_WARNING_BYTES,
};

use blobs::{download_and_install_blobs, upload_blobs, BlobUploadItem};
use bootstrap::{inspect_local_vault_state, run_bootstrap};

/// Structured error returned by [`run_peer_sync`] and [`PeerSyncTransport`].
#[derive(Debug, Error)]
pub enum PeerSyncError {
    #[error(transparent)]
    Vault(#[from] VaultError),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("I/O error: {0}")]
    Io(String),

    #[error("TLS certificate fingerprint mismatch: {0}")]
    TlsPinMismatch(String),

    #[error("Unauthorized: {0}")]
    Unauthorized(String),

    #[error("Vault mismatch: {0}")]
    VaultMismatch(String),

    #[error("Network error: {0}")]
    Network(String),

    #[error("Integrity verification failed: {0}")]
    Integrity(String),

    #[error("Sync cancelled: {0}")]
    Cancelled(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl From<BlobInstallError> for PeerSyncError {
    fn from(err: BlobInstallError) -> Self {
        match err {
            BlobInstallError::InvalidSha256(_) | BlobInstallError::InvalidPath(_) => {
                Self::Validation(err.to_string())
            }
            BlobInstallError::SizeLimitExceeded { .. }
            | BlobInstallError::SizeMismatch { .. }
            | BlobInstallError::Sha256Mismatch { .. } => Self::Integrity(err.to_string()),
            BlobInstallError::Io(e) => Self::Io(format!("Blob I/O error: {e}")),
            BlobInstallError::Trash(e) => Self::Vault(VaultError::Trash(e)),
            BlobInstallError::Hydration(e) => Self::Vault(*e),
        }
    }
}

/// Trash adapter strategy used when opening or bootstrapping the local Vault during peer sync.
#[derive(Clone, Default)]
pub enum SyncTrashPolicy {
    /// Uses `Vault`'s compile-time default trash adapter.
    #[default]
    VaultDefault,
    /// Always uses [`SoftDeleteTrashAdapter`] (required for mobile clients so workspace Cargo
    /// feature unification enabling `desktop-trash` never routes mobile deletions to macOS Trash).
    SoftDelete,
    /// Uses an explicit injected [`TrashAdapter`].
    Custom(Arc<dyn TrashAdapter>),
}

impl SyncTrashPolicy {
    pub(crate) fn adapter_for_vault(&self, vault_root: &Path) -> Arc<dyn TrashAdapter> {
        match self {
            Self::VaultDefault => crate::vault::default_trash_adapter(vault_root),
            Self::SoftDelete => Arc::new(SoftDeleteTrashAdapter::for_vault(vault_root)),
            Self::Custom(adapter) => Arc::clone(adapter),
        }
    }
}

/// Configuration for a single [`run_peer_sync`] execution.
#[derive(Clone)]
pub struct PeerSyncSessionConfig {
    pub device_id: String,
    pub device_name: String,
    /// Optional expected `vault_id` (required on incremental sync, `None` when freshly paired
    /// before bootstrap).
    pub expected_vault_id: Option<String>,
    /// Optional custom oversized Inbox warning threshold in bytes (`None` defaults to 250 MB).
    pub oversized_inbox_threshold_bytes: Option<u64>,
    /// Whether archived-**Semester** **Classroom Photos** are skipped during download and
    /// automatically offloaded locally after a verified sync (`ADR-0020`).
    pub auto_offload_archived_semesters: bool,
    /// Optional path to the device-local SQLite `FaceCache` strictly outside the **Vault**
    /// directory (`ADR-0019`). When `Some`, `FaceCache` is attached to the local [`Vault`] before
    /// applying remote ops so Phase 7 `reconcile_after_sync` and post-download
    /// `face_analysis::reconcile_face_cache` execute atomically during sync.
    pub face_cache_path: Option<PathBuf>,
    /// Optional active CoreML face model ID used for post-sync `FaceCache` reconciliation.
    pub active_face_model_id: Option<String>,
    /// Trash adapter strategy for local Vault opens & bootstrap installation.
    pub trash_policy: SyncTrashPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerSyncPhase {
    Handshaking,
    BootstrappingDatabase,
    DownloadingBlobs,
    PushingOps,
    UploadingBlobs,
    PullingOps,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerSyncProgress {
    pub phase: PeerSyncPhase,
    pub completed_files: u32,
    pub total_files: u32,
    pub transferred_bytes: u64,
    pub total_bytes: u64,
    pub current_item: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerSyncSummary {
    pub did_bootstrap: bool,
    pub vault_id: String,
    pub server_device_id: String,
    pub server_device_name: String,
    pub pushed_ops: u32,
    pub pulled_ops: u32,
    pub uploaded_blobs: u32,
    pub downloaded_blobs: u32,
    pub note_conflicts_merged: u32,
    pub prep_unions_merged: u32,
    pub oversized_inbox_warnings: Vec<OversizedInboxWarning>,
    pub offloaded_photos: u32,
    pub offloaded_bytes: u64,
}

/// Determinate progress listener for [`run_peer_sync`].
pub trait PeerSyncProgressSink: Send + Sync {
    fn on_progress(&self, progress: PeerSyncProgress);
}

/// Cooperative cancellation signal checked throughout [`run_peer_sync`].
pub trait PeerSyncCancel: Send + Sync {
    fn is_cancelled(&self) -> bool;
}

/// Simple atomic cancellation token for synchronous callers and tests.
#[derive(Debug, Default)]
pub struct AtomicSyncCancel {
    cancelled: AtomicBool,
}

impl AtomicSyncCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
}

impl PeerSyncCancel for AtomicSyncCancel {
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Streaming sink fed by [`PeerSyncTransport::download_blob`].
pub trait BlobDownloadSink {
    /// Invoked once when response headers arrive (before any body chunks), supplying an optional
    /// exact byte length (e.g. HTTP `Content-Length`).
    fn on_headers(&mut self, content_length: Option<u64>) -> Result<(), PeerSyncError>;
    /// Invoked sequentially for each streamed body chunk.
    fn on_chunk(&mut self, chunk: &[u8]) -> Result<(), PeerSyncError>;
}

/// Synchronous transport port decoupling the peer sync protocol state machine in `cubby-core`
/// from network/TLS implementations (`cubby-ffi`'s pinned-TLS `reqwest` adapter in production,
/// in-memory `Vault`-backed transport in tests).
pub trait PeerSyncTransport: Send + Sync {
    fn handshake(&self, req: &HandshakeRequest) -> Result<HandshakeResponse, PeerSyncError>;

    /// Streams the `CUBB`-framed bootstrap payload (`[CUBB][json_len BE][JSON][SQLite bytes]`)
    /// chunk-by-chunk into `on_chunk`.
    fn download_bootstrap(
        &self,
        on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), PeerSyncError>,
    ) -> Result<(), PeerSyncError>;

    fn push_ops(&self, req: &SyncOpsPushRequest) -> Result<SyncOpsPushResponse, PeerSyncError>;

    fn pull_ops(&self, since_seq: i64) -> Result<SyncOpsPullResponse, PeerSyncError>;

    /// Path-scoped existence check (`HEAD /sync/blobs/:sha256?path=...`).
    fn head_blob(&self, sha256: &str, vault_relative_path: &str) -> Result<bool, PeerSyncError>;

    /// Streams `local_abs_path` to the peer (`PUT /sync/blobs/:sha256?path=...`), returning the
    /// actual byte count uploaded.
    fn upload_blob(
        &self,
        sha256: &str,
        vault_relative_path: &str,
        local_abs_path: &Path,
    ) -> Result<u64, PeerSyncError>;

    /// Streams a blob from the peer (`GET /sync/blobs/:sha256`) into `sink`.
    fn download_blob(
        &self,
        sha256: &str,
        sink: &mut dyn BlobDownloadSink,
    ) -> Result<(), PeerSyncError>;
}

pub(crate) fn check_cancelled(cancel: Option<&dyn PeerSyncCancel>) -> Result<(), PeerSyncError> {
    if cancel.is_some_and(PeerSyncCancel::is_cancelled) {
        return Err(PeerSyncError::Cancelled("Sync cancelled".to_string()));
    }
    Ok(())
}

pub(crate) fn emit_progress(
    sink: Option<&dyn PeerSyncProgressSink>,
    progress: PeerSyncProgress,
) {
    if let Some(cb) = sink {
        cb.on_progress(progress);
    }
}

pub(crate) fn dedup_oversized_warnings(
    warnings: impl IntoIterator<Item = OversizedInboxWarning>,
) -> Vec<OversizedInboxWarning> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for warning in warnings {
        if seen.insert(warning.relative_path.clone()) {
            out.push(warning);
        }
    }
    out
}

pub(crate) fn u32_saturating(val: usize) -> u32 {
    u32::try_from(val).unwrap_or(u32::MAX)
}

pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn open_sync_vault(
    vault_root: &Path,
    trash_policy: &SyncTrashPolicy,
    face_cache_path: Option<&Path>,
) -> Result<Vault, PeerSyncError> {
    let vault = Vault::open(vault_root)?;
    let trash = trash_policy.adapter_for_vault(vault.root());
    let mut vault = vault.with_trash_adapter(trash);
    if let Some(cache_path) = face_cache_path {
        let cache = FaceCache::open_for_vault(cache_path, &vault)?;
        vault.set_face_cache(Some(Arc::new(Mutex::new(cache))))?;
    }
    Ok(vault)
}

/// Executes a complete peer sync round: local Vault inspection, handshake, and either initial
/// `CUBB` bootstrap snapshot install OR incremental bidirectional op/Inbox/blob sync.
pub fn run_peer_sync(
    vault_root: &Path,
    config: &PeerSyncSessionConfig,
    transport: &dyn PeerSyncTransport,
    progress: Option<&dyn PeerSyncProgressSink>,
    cancel: Option<&dyn PeerSyncCancel>,
) -> Result<PeerSyncSummary, PeerSyncError> {
    check_cancelled(cancel)?;

    let raw_str = vault_root.to_string_lossy();
    if raw_str.trim().is_empty() {
        return Err(PeerSyncError::Validation(
            "Vault path cannot be empty".to_string(),
        ));
    }

    let oversized_threshold = config
        .oversized_inbox_threshold_bytes
        .unwrap_or(OVERSIZED_INBOX_WARNING_BYTES);

    emit_progress(
        progress,
        PeerSyncProgress {
            phase: PeerSyncPhase::Handshaking,
            completed_files: 0,
            total_files: 0,
            transferred_bytes: 0,
            total_bytes: 0,
            current_item: None,
        },
    );

    let local_state = inspect_local_vault_state(vault_root, &config.trash_policy)?;

    let handshake_req = HandshakeRequest {
        vault_id: local_state.handshake_vault_id.clone(),
        device_id: config.device_id.clone(),
        device_name: config.device_name.clone(),
        last_pulled_seq: local_state.last_pulled_seq,
        last_pushed_seq: local_state.last_pushed_seq,
    };

    check_cancelled(cancel)?;
    let hs = transport.handshake(&handshake_req)?;

    if let Some(ref expected) = config.expected_vault_id {
        if expected != &hs.vault_id {
            return Err(PeerSyncError::VaultMismatch(format!(
                "Expected Vault '{}' but peer is serving Vault '{}'",
                expected, hs.vault_id
            )));
        }
    }

    if hs.bootstrap_required {
        run_bootstrap(
            vault_root,
            config,
            &hs,
            oversized_threshold,
            transport,
            progress,
            cancel,
        )
    } else {
        run_incremental_sync(
            vault_root,
            config,
            &hs,
            oversized_threshold,
            transport,
            progress,
            cancel,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn run_incremental_sync(
    vault_root: &Path,
    config: &PeerSyncSessionConfig,
    hs: &HandshakeResponse,
    oversized_threshold: u64,
    transport: &dyn PeerSyncTransport,
    progress: Option<&dyn PeerSyncProgressSink>,
    cancel: Option<&dyn PeerSyncCancel>,
) -> Result<PeerSyncSummary, PeerSyncError> {
    check_cancelled(cancel)?;
    let mut all_warnings: Vec<OversizedInboxWarning> = Vec::new();

    // Open local Vault once for the incremental sync round, attaching `FaceCache` when configured
    // so Phase 7 `reconcile_after_sync` executes atomically during `apply_remote_ops` (`ADR-0019`).
    let mut vault = open_sync_vault(
        vault_root,
        &config.trash_policy,
        config.face_cache_path.as_deref(),
    )?;
    let canonical_root = vault.root().to_path_buf();

    // 1. Prepare local push payload (ops since last_pushed_seq + refreshed Inbox manifest).
    let peer = vault.upsert_sync_peer(&hs.server_device_id, &hs.server_device_name)?;
    vault.backfill_missing_asset_sha256()?;
    let inbox_refresh = vault.refresh_local_inbox_manifest_with_threshold(oversized_threshold)?;
    let ops_to_push = vault.list_sync_outbox_since(peer.last_pushed_seq)?;
    let inbox_entries = vault.list_inbox_manifest_entries()?;
    let recorded_blobs = vault.list_recorded_blob_manifest()?;
    let prev_last_pulled_seq = peer.last_pulled_seq;
    let prev_last_pushed_seq = peer.last_pushed_seq;
    let max_pushed_seq = ops_to_push
        .last()
        .map(|o| o.seq)
        .unwrap_or(prev_last_pushed_seq);
    all_warnings.extend(inbox_refresh.oversized_warnings);

    let pushed_ops_count = u32_saturating(ops_to_push.len());

    // 2. Push local ops + Inbox manifest (`POST /sync/ops`).
    check_cancelled(cancel)?;
    emit_progress(
        progress,
        PeerSyncProgress {
            phase: PeerSyncPhase::PushingOps,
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
        inbox_entries,
        max_pushed_seq,
    };
    let push_resp = transport.push_ops(&push_req)?;
    all_warnings.extend(push_resp.inbox_result.oversized_warnings);

    // 3. Determine which local blobs the server needs and upload them (`HEAD` + `PUT`).
    let mut upload_candidates: Vec<BlobUploadItem> = Vec::new();
    let mut queued_keys: HashSet<(String, String)> = HashSet::new();

    // 3a. Server explicitly requested these Inbox blobs.
    for needed in &push_resp.inbox_result.needed_blobs {
        if let Some(local_abs) = resolve_existing_contained_file(
            &canonical_root,
            VaultPathScope::AnyBlob,
            &needed.vault_relative_path,
        ) {
            if let Ok(meta) = fs::symlink_metadata(&local_abs) {
                if queued_keys.insert((needed.sha256.clone(), needed.vault_relative_path.clone())) {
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
    //     active local Inbox blobs not already queued (ensures mid-transfer upload recovery).
    let referenced_shas = extract_referenced_blob_shas(&ops_to_push);
    let mut probe_candidates: Vec<BlobUploadItem> = Vec::new();
    for entry in &recorded_blobs {
        if !referenced_shas.should_probe_entry(entry) {
            continue;
        }
        if queued_keys.contains(&(entry.sha256.clone(), entry.relative_path.clone())) {
            continue;
        }
        if let Some(local_abs) = resolve_existing_contained_file(
            &canonical_root,
            VaultPathScope::AnyBlob,
            &entry.relative_path,
        ) {
            if let Ok(meta) = fs::symlink_metadata(&local_abs) {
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
    // Assets/Inbox files at a distinct relative path are still uploaded.
    let mut head_cache: HashMap<(String, String), bool> = HashMap::new();
    for cand in probe_candidates {
        check_cancelled(cancel)?;
        let cache_key = (cand.sha256.clone(), cand.vault_relative_path.clone());
        let exists_on_server = if let Some(&cached) = head_cache.get(&cache_key) {
            cached
        } else {
            let exists = transport.head_blob(&cand.sha256, &cand.vault_relative_path)?;
            head_cache.insert(cache_key, exists);
            exists
        };
        if !exists_on_server
            && queued_keys.insert((cand.sha256.clone(), cand.vault_relative_path.clone()))
        {
            upload_candidates.push(cand);
        }
    }

    let uploaded_blobs = upload_blobs(transport, &upload_candidates, progress, cancel)?;

    // Advance `last_pushed_seq` ONLY after both ops push AND all blob uploads succeeded.
    if max_pushed_seq > prev_last_pushed_seq {
        vault.update_sync_peer_cursors(&hs.server_device_id, None, Some(max_pushed_seq))?;
    }

    // 4. Pull remote ops & Inbox manifest (`GET /sync/ops?since=...`).
    check_cancelled(cancel)?;
    emit_progress(
        progress,
        PeerSyncProgress {
            phase: PeerSyncPhase::PullingOps,
            completed_files: 0,
            total_files: 0,
            transferred_bytes: 0,
            total_bytes: 0,
            current_item: None,
        },
    );

    let pull_resp = transport.pull_ops(prev_last_pulled_seq)?;
    all_warnings.extend(pull_resp.oversized_inbox_warnings);
    let pulled_ops_count = u32_saturating(pull_resp.ops.len());

    // Apply remote ops (executing Phase 7 `FaceCache::reconcile_after_sync` atomically when
    // `FaceCache` is attached), reconcile Inbox manifest, and compute missing blobs under policy.
    let ctx = RemoteApplyContext {
        peer_device_id: hs.server_device_id.clone(),
        peer_device_name: hs.server_device_name.clone(),
        local_device_name: config.device_name.clone(),
        local_pushed_seq_watermark: Some(prev_last_pushed_seq),
    };
    let apply_res = vault.apply_remote_ops(&ctx, &pull_resp.ops)?;
    let inbox_res = vault.reconcile_remote_inbox_manifest_with_threshold(
        &pull_resp.inbox_entries,
        oversized_threshold,
    )?;
    all_warnings.extend(inbox_res.oversized_warnings);

    let retention_policy = BlobRetentionPolicy {
        exclude_archived_semesters: config.auto_offload_archived_semesters,
    };
    let missing_blobs = vault.missing_blob_entries_with_policy(retention_policy)?;

    // 5. Download all missing Asset, Inbox & Classroom Hub blobs with SHA-256 verification.
    let downloaded_blobs =
        download_and_install_blobs(transport, &vault, &missing_blobs, progress, cancel)?;

    // Reconcile `FaceCache` once newly downloaded blobs are on disk so newly arrived `Available`
    // photos reopen `Completed` activity jobs and unhydrated references reset stale analysis.
    if let Some(cache_arc) = vault.face_cache() {
        let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
        let _ = face_analysis::reconcile_face_cache(
            &vault,
            &mut cache,
            config.active_face_model_id.as_deref(),
        )?;
    }

    // 6. If local `apply_remote_ops` emitted convergence ops (e.g. conflict merge), push them
    //    so both sides converge in a single sync pass.
    let mut total_pushed_ops = pushed_ops_count;
    if apply_res.converged_ops_emitted > 0 {
        check_cancelled(cancel)?;
        let since = vault
            .get_sync_peer(&hs.server_device_id)?
            .map(|p| p.last_pushed_seq)
            .unwrap_or(0);
        let conv_ops = vault.list_sync_outbox_since(since)?;
        if !conv_ops.is_empty() {
            let conv_max = conv_ops.last().map(|o| o.seq).unwrap_or(since);
            let conv_count = u32_saturating(conv_ops.len());
            let conv_req = SyncOpsPushRequest {
                device_id: config.device_id.clone(),
                device_name: config.device_name.clone(),
                ops: conv_ops,
                inbox_entries: Vec::new(),
                max_pushed_seq: conv_max,
            };
            let _ = transport.push_ops(&conv_req)?;
            total_pushed_ops = total_pushed_ops.saturating_add(conv_count);
            vault.update_sync_peer_cursors(&hs.server_device_id, None, Some(conv_max))?;
        }
    }

    // 7. Finalize `last_pulled_seq` + `last_synced_at` ONLY after all downloads & convergence
    //    completed.
    let final_pulled_seq = pull_resp.server_outbox_seq.max(prev_last_pulled_seq);
    vault.update_sync_peer_cursors(&hs.server_device_id, Some(final_pulled_seq), None)?;

    // 8. Post-sync safe auto-offload (`ADR-0020`): ONLY runs after push + blob upload + pull +
    //    blob download + convergence + cursor finalization all succeeded with zero errors.
    let (offloaded_photos, offloaded_bytes) = if config.auto_offload_archived_semesters {
        if vault.check_mobile_offload_eligibility()?.eligible {
            let res = vault.offload_archived_semester_photos(None)?;
            (u32_saturating(res.offloaded_photo_count), res.bytes_reclaimed)
        } else {
            (0, 0)
        }
    } else {
        (0, 0)
    };

    let total_files = uploaded_blobs.saturating_add(downloaded_blobs);
    emit_progress(
        progress,
        PeerSyncProgress {
            phase: PeerSyncPhase::Completed,
            completed_files: total_files,
            total_files,
            transferred_bytes: 0,
            total_bytes: 0,
            current_item: None,
        },
    );

    Ok(PeerSyncSummary {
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
        oversized_inbox_warnings: dedup_oversized_warnings(all_warnings),
        offloaded_photos,
        offloaded_bytes,
    })
}
