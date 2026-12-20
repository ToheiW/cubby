//! First-time `CUBB` bootstrap snapshot download, integrity verification, and installation
//! (`ADR-0015`, `ADR-0020`).

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::face_analysis;
use crate::vault::{
    decode_bootstrap_manifest_json, install_bootstrap_snapshot_for_device_with_trash,
    parse_bootstrap_frame_prefix, BlobKind, BlobRetentionPolicy, BootstrapManifest, FaceCache,
    HandshakeResponse, OversizedInboxWarning, TempFileGuard, MAX_BOOTSTRAP_HEADER_BYTES,
    VAULT_DB_FILENAME, VAULT_INBOX_DIRNAME,
};

use super::blobs::{download_and_install_blobs, filter_unhydrated_blobs};
use super::{
    check_cancelled, dedup_oversized_warnings, emit_progress, hex_lower, open_sync_vault,
    u32_saturating, PeerSyncCancel, PeerSyncError, PeerSyncPhase, PeerSyncProgress,
    PeerSyncProgressSink, PeerSyncSessionConfig, PeerSyncSummary, PeerSyncTransport,
    SyncTrashPolicy,
};

pub(super) struct LocalVaultHandshakeState {
    pub(super) handshake_vault_id: Option<String>,
    pub(super) last_pulled_seq: i64,
    pub(super) last_pushed_seq: i64,
}

pub(super) fn inspect_local_vault_state(
    vault_root: &Path,
    trash_policy: &SyncTrashPolicy,
) -> Result<LocalVaultHandshakeState, PeerSyncError> {
    let db_path = vault_root.join(VAULT_DB_FILENAME);
    if !db_path.is_file() {
        return Ok(LocalVaultHandshakeState {
            handshake_vault_id: None,
            last_pulled_seq: 0,
            last_pushed_seq: 0,
        });
    }

    let vault = open_sync_vault(vault_root, trash_policy, None)?;
    if vault.is_virgin_empty()? {
        return Ok(LocalVaultHandshakeState {
            handshake_vault_id: None,
            last_pulled_seq: 0,
            last_pushed_seq: 0,
        });
    }

    let meta = vault.sync_meta()?;
    let peers = vault.list_sync_peers()?;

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

#[allow(clippy::too_many_arguments)]
pub(super) fn run_bootstrap(
    vault_root: &Path,
    config: &PeerSyncSessionConfig,
    hs: &HandshakeResponse,
    oversized_threshold: u64,
    transport: &dyn PeerSyncTransport,
    progress: Option<&dyn PeerSyncProgressSink>,
    cancel: Option<&dyn PeerSyncCancel>,
) -> Result<PeerSyncSummary, PeerSyncError> {
    check_cancelled(cancel)?;
    fs::create_dir_all(vault_root)
        .map_err(|e| PeerSyncError::Io(format!("Failed to create Vault directory: {e}")))?;

    emit_progress(
        progress,
        PeerSyncProgress {
            phase: PeerSyncPhase::BootstrappingDatabase,
            completed_files: 0,
            total_files: 0,
            transferred_bytes: 0,
            total_bytes: 0,
            current_item: Some(VAULT_DB_FILENAME.to_string()),
        },
    );

    let tmp_snap_path = vault_root.join(format!(".cubby-bootstrap-dl-{}.db.tmp", Uuid::new_v4()));
    let snap_guard = TempFileGuard::new(tmp_snap_path.clone());

    let (manifest, db_bytes_received) =
        stream_download_bootstrap(transport, &tmp_snap_path, progress, cancel)?;

    if db_bytes_received != manifest.db_size_bytes {
        return Err(PeerSyncError::Integrity(format!(
            "Bootstrap snapshot truncated: expected {} bytes, got {db_bytes_received}",
            manifest.db_size_bytes
        )));
    }

    // Install snapshot atomically, stamping `sync_meta.device_id` to match the paired
    // `config.device_id` bound to the peer Bearer token.
    let trash = config.trash_policy.adapter_for_vault(vault_root);
    let vault = install_bootstrap_snapshot_for_device_with_trash(
        vault_root,
        &tmp_snap_path,
        &manifest.source_device_id,
        &hs.server_device_name,
        manifest.outbox_seq,
        Some(&config.device_id),
        trash,
    )?;

    // Snapshot file is copied & installed; let guard delete the temporary download file now.
    drop(snap_guard);

    // Filter bootstrap blobs against the newly installed `vault.db` under the device-local
    // retention policy (`ADR-0020`, keeping `SYNC_PROTOCOL_VERSION = 1`), then drop any blobs
    // already present & SHA-256-verified on disk.
    let retention_policy = BlobRetentionPolicy {
        exclude_archived_semesters: config.auto_offload_archived_semesters,
    };
    let policy_filtered = vault.filter_manifest_for_policy(&manifest.blobs, retention_policy)?;
    let blobs_to_download = filter_unhydrated_blobs(vault.root(), policy_filtered);

    let downloaded_count =
        download_and_install_blobs(transport, &vault, &blobs_to_download, progress, cancel)?;

    // Reconcile any existing device-local `FaceCache` against the freshly bootstrapped Vault so
    // revoked consents, deleted students, or pruned photos never linger across re-bootstrap.
    if let Some(ref cache_path) = config.face_cache_path {
        let mut cache = FaceCache::open_for_vault(cache_path, &vault)?;
        let _ = face_analysis::reconcile_face_cache(
            &vault,
            &mut cache,
            config.active_face_model_id.as_deref(),
        )?;
    }

    // Collect oversized Inbox warnings (both manifest warnings and local threshold check).
    let mut all_warnings = manifest.oversized_inbox_warnings;
    let inbox_prefix = format!("{VAULT_INBOX_DIRNAME}/");
    for blob in &manifest.blobs {
        if blob.kind == BlobKind::Inbox && blob.size_bytes > oversized_threshold {
            let inbox_rel = blob
                .relative_path
                .strip_prefix(&inbox_prefix)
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
        progress,
        PeerSyncProgress {
            phase: PeerSyncPhase::Completed,
            completed_files: total_files,
            total_files,
            transferred_bytes: total_bytes,
            total_bytes,
            current_item: None,
        },
    );

    Ok(PeerSyncSummary {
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
        oversized_inbox_warnings: dedup_oversized_warnings(all_warnings),
        offloaded_photos: 0,
        offloaded_bytes: 0,
    })
}

/// Streams `GET /sync/bootstrap` (`[CUBB][json_len BE][JSON][SQLite bytes]`) directly to disk
/// while computing SHA-256 incrementally and respecting cooperative cancellation on every chunk.
fn stream_download_bootstrap(
    transport: &dyn PeerSyncTransport,
    dest_tmp_path: &Path,
    progress: Option<&dyn PeerSyncProgressSink>,
    cancel: Option<&dyn PeerSyncCancel>,
) -> Result<(BootstrapManifest, u64), PeerSyncError> {
    let mut header_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut manifest: Option<BootstrapManifest> = None;
    let mut expected_header_total: Option<usize> = None;

    let mut tmp_file = File::create(dest_tmp_path)
        .map_err(|e| PeerSyncError::Io(format!("Failed to create bootstrap temp file: {e}")))?;
    let mut hasher = Sha256::new();
    let mut db_bytes_written: u64 = 0;

    transport.download_bootstrap(&mut |chunk: &[u8]| {
        check_cancelled(cancel)?;
        if chunk.is_empty() {
            return Ok(());
        }

        if manifest.is_none() {
            if header_buf.len().saturating_add(chunk.len()) > 8 + MAX_BOOTSTRAP_HEADER_BYTES
                && expected_header_total.is_none()
            {
                return Err(PeerSyncError::Integrity(
                    "Bootstrap manifest header exceeds maximum allowed size".to_string(),
                ));
            }
            header_buf.extend_from_slice(chunk);
            if expected_header_total.is_none() && header_buf.len() >= 8 {
                let prefix: [u8; 8] = header_buf[..8].try_into().expect("8-byte prefix");
                let json_len = parse_bootstrap_frame_prefix(&prefix)
                    .map_err(|e| PeerSyncError::Integrity(e.to_string()))?;
                expected_header_total = Some(8 + json_len);
            }
            if let Some(total_hdr) = expected_header_total {
                if header_buf.len() >= total_hdr {
                    let parsed = decode_bootstrap_manifest_json(&header_buf[8..total_hdr])
                        .map_err(|e| {
                            PeerSyncError::Integrity(format!("Invalid bootstrap manifest JSON: {e}"))
                        })?;
                    let trailing = &header_buf[total_hdr..];
                    if (trailing.len() as u64) > parsed.db_size_bytes {
                        return Err(PeerSyncError::Integrity(format!(
                            "Bootstrap stream exceeded declared db_size_bytes ({} bytes)",
                            parsed.db_size_bytes
                        )));
                    }
                    if !trailing.is_empty() {
                        hasher.update(trailing);
                        tmp_file.write_all(trailing).map_err(|e| {
                            PeerSyncError::Io(format!("Failed writing bootstrap snapshot: {e}"))
                        })?;
                        db_bytes_written = db_bytes_written.saturating_add(trailing.len() as u64);
                    }
                    let db_total = parsed.db_size_bytes;
                    let blob_count = u32_saturating(parsed.blobs.len());
                    manifest = Some(parsed);
                    header_buf.clear();
                    emit_progress(
                        progress,
                        PeerSyncProgress {
                            phase: PeerSyncPhase::BootstrappingDatabase,
                            completed_files: 0,
                            total_files: blob_count,
                            transferred_bytes: db_bytes_written,
                            total_bytes: db_total,
                            current_item: Some(VAULT_DB_FILENAME.to_string()),
                        },
                    );
                }
            }
        } else {
            let db_limit = manifest.as_ref().map(|m| m.db_size_bytes).unwrap_or(0);
            if db_bytes_written.saturating_add(chunk.len() as u64) > db_limit {
                return Err(PeerSyncError::Integrity(format!(
                    "Bootstrap stream exceeded declared db_size_bytes ({db_limit} bytes)"
                )));
            }
            hasher.update(chunk);
            tmp_file.write_all(chunk).map_err(|e| {
                PeerSyncError::Io(format!("Failed writing bootstrap snapshot: {e}"))
            })?;
            db_bytes_written = db_bytes_written.saturating_add(chunk.len() as u64);
            if let Some(ref m) = manifest {
                emit_progress(
                    progress,
                    PeerSyncProgress {
                        phase: PeerSyncPhase::BootstrappingDatabase,
                        completed_files: 0,
                        total_files: u32_saturating(m.blobs.len()),
                        transferred_bytes: db_bytes_written,
                        total_bytes: m.db_size_bytes,
                        current_item: Some(VAULT_DB_FILENAME.to_string()),
                    },
                );
            }
        }
        Ok(())
    })?;

    let Some(manifest) = manifest else {
        return Err(PeerSyncError::Integrity(
            "Bootstrap stream ended before manifest header completed".to_string(),
        ));
    };

    tmp_file
        .flush()
        .map_err(|e| PeerSyncError::Io(format!("Failed flushing bootstrap snapshot: {e}")))?;
    tmp_file
        .sync_all()
        .map_err(|e| PeerSyncError::Io(format!("Failed syncing bootstrap snapshot: {e}")))?;
    drop(tmp_file);

    let actual_sha = hex_lower(&hasher.finalize());
    if actual_sha != manifest.db_sha256 {
        return Err(PeerSyncError::Integrity(format!(
            "Bootstrap database SHA-256 mismatch: expected {}, got {actual_sha}",
            manifest.db_sha256
        )));
    }

    Ok((manifest, db_bytes_written))
}
