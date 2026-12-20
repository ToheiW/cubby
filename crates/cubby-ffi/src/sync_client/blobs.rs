use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use cubby_core::vault::{
    compute_file_sha256, resolve_existing_contained_file, validate_scoped_vault_path,
    validate_sha256_hex, BlobInstallError, BlobInstallOptions, BlobKind, BlobManifestEntry,
    StagedBlobInstall, VaultPathScope,
};
use futures_util::StreamExt;
use reqwest::header::CONTENT_LENGTH;
use reqwest::{Body, Client};
use tokio_util::io::ReaderStream;

use crate::error::CubbyFfiError;
use crate::models::{SyncPhase, SyncProgress};
use crate::open_mobile_vault;

use super::{
    check_cancelled, classify_reqwest_error, emit_progress, map_http_error,
    percent_encode_query_value, run_cancellable, u32_saturating, SyncCancellationToken,
    SyncProgressCallback,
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

fn map_blob_install_error(err: BlobInstallError) -> CubbyFfiError {
    match err {
        BlobInstallError::InvalidSha256(_) | BlobInstallError::InvalidPath(_) => {
            CubbyFfiError::Validation {
                message: err.to_string(),
            }
        }
        BlobInstallError::SizeLimitExceeded { .. }
        | BlobInstallError::SizeMismatch { .. }
        | BlobInstallError::Sha256Mismatch { .. } => CubbyFfiError::IntegrityError {
            message: err.to_string(),
        },
        BlobInstallError::Io(e) => CubbyFfiError::Io {
            message: format!("Blob I/O error: {e}"),
        },
        BlobInstallError::Hydration(e) => CubbyFfiError::from(*e),
    }
}

pub(super) fn filter_unhydrated_blobs(
    vault_root: &Path,
    blobs: Vec<BlobManifestEntry>,
) -> Vec<BlobManifestEntry> {
    let mut missing = Vec::new();
    for entry in blobs {
        if validate_scoped_vault_path(VaultPathScope::AnyBlob, &entry.relative_path).is_err() {
            continue;
        }
        let already_valid = resolve_existing_contained_file(
            vault_root,
            VaultPathScope::AnyBlob,
            &entry.relative_path,
        )
        .and_then(|canon| compute_file_sha256(&canon).ok())
        .is_some_and(|sha| sha == entry.sha256);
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
        let _ = validate_scoped_vault_path(VaultPathScope::AnyBlob, &blob.relative_path)?;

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

        let root_clone = vault_root.to_path_buf();
        let rel_str = blob.relative_path.clone();
        let expected_sha = blob.sha256.clone();
        let staged = tokio::task::spawn_blocking(move || {
            StagedBlobInstall::begin(
                &root_clone,
                &rel_str,
                &expected_sha,
                BlobInstallOptions {
                    max_bytes: Some(manifest_size_limit),
                    expected_bytes: expected_content_len,
                },
            )
            .map_err(map_blob_install_error)
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Prepare blob download path panicked: {e}"),
        })??;

        let mut staged = Some(staged);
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
            let mut active = staged.take().expect("staged blob install present");
            let (active, write_res) = tokio::task::spawn_blocking(move || {
                let res = active.write_chunk(&chunk).map_err(map_blob_install_error);
                (active, res)
            })
            .await
            .map_err(|e| CubbyFfiError::Internal {
                message: format!("Write blob chunk task panicked: {e}"),
            })?;
            staged = Some(active);
            write_res?;
        }

        let root_for_hydrate = vault_root.to_path_buf();
        let active = staged.take().expect("staged blob install present");
        let installed = tokio::task::spawn_blocking(move || {
            active
                .finish_with_inbox_vault(|| open_mobile_vault(&root_for_hydrate))
                .map_err(map_blob_install_error)
        })
        .await
        .map_err(|e| CubbyFfiError::Internal {
            message: format!("Install blob rename task panicked: {e}"),
        })??;

        transferred_bytes = transferred_bytes.saturating_add(installed.bytes_written);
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
