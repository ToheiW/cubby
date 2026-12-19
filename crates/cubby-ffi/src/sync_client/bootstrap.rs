use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use cubby_core::vault::trash::SoftDeleteTrashAdapter;
use cubby_core::vault::{
    decode_bootstrap_manifest_json, install_bootstrap_snapshot_for_device_with_trash,
    parse_bootstrap_frame_prefix, BlobKind, BlobManifestEntry, BlobRetentionPolicy,
    BootstrapManifest, HandshakeResponse, OversizedInboxWarning, MAX_BOOTSTRAP_HEADER_BYTES,
    VAULT_DB_FILENAME, VAULT_INBOX_DIRNAME,
};
use futures_util::StreamExt;
use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::error::CubbyFfiError;
use crate::models::{PeerSyncConfig, SyncPhase, SyncProgress, SyncSummary};
use crate::open_mobile_vault;

use super::blobs::{download_and_install_blobs, filter_unhydrated_blobs};
use super::{
    check_cancelled, classify_reqwest_error, emit_progress, hex_lower, map_http_error,
    map_oversized_warnings, run_cancellable, u32_saturating, SyncCancellationToken,
    SyncProgressCallback, TempFileGuard,
};

pub(super) struct LocalVaultHandshakeState {
    pub(super) handshake_vault_id: Option<String>,
    pub(super) last_pulled_seq: i64,
    pub(super) last_pushed_seq: i64,
}

pub(super) fn inspect_local_vault_state(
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

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_bootstrap(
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

    let (manifest, db_bytes_received) = stream_download_bootstrap(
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
