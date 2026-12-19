use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use cubby_core::vault::{
    compute_file_sha256, validate_sha256_hex, validate_vault_blob_relative_path,
    verify_ancestors_no_symlinks, BlobKind, BlobManifestEntry, VAULT_ASSETS_DIRNAME,
    VAULT_CLASSROOM_PHOTOS_DIRNAME, VAULT_INBOX_DIRNAME,
};
use futures_util::StreamExt;
use reqwest::header::CONTENT_LENGTH;
use reqwest::{Body, Client};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::error::CubbyFfiError;
use crate::models::{SyncPhase, SyncProgress};
use crate::open_mobile_vault;

use super::{
    check_cancelled, classify_reqwest_error, emit_progress, hex_lower, map_http_error,
    percent_encode_query_value, run_cancellable, u32_saturating, SyncCancellationToken,
    SyncProgressCallback, TempFileGuard,
};

const STREAM_CHUNK_BYTES: usize = 64 * 1024;
/// Upper bound when downloading a ClassroomPhoto blob whose SQLite table omits `size_bytes`
/// (e.g. unhydrated student avatars or activity covers during incremental sync).
const MAX_UNKNOWN_SIZE_CLASSROOM_BLOB_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub(super) struct BlobUploadItem {
    pub(super) sha256: String,
    pub(super) vault_relative_path: String,
    pub(super) local_abs_path: PathBuf,
    pub(super) size_bytes: u64,
}

pub(super) fn filter_unhydrated_blobs(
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

pub(super) async fn upload_blobs(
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
pub(super) async fn download_and_install_blobs(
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
