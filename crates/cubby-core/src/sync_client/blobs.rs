//! Content-addressed blob upload & streaming SHA-256-verified download coordination
//! (`ADR-0015`, `ADR-0019`, `ADR-0020`), backed by [`StagedBlobInstall`].

use std::path::{Path, PathBuf};

use crate::vault::{
    compute_file_sha256, resolve_existing_contained_file, validate_scoped_vault_path,
    validate_sha256_hex, BlobInstallOptions, BlobKind, BlobManifestEntry, StagedBlobInstall,
    Vault, VaultPathScope,
};

use super::{
    check_cancelled, emit_progress, u32_saturating, BlobDownloadSink, PeerSyncCancel,
    PeerSyncError, PeerSyncPhase, PeerSyncProgress, PeerSyncProgressSink, PeerSyncTransport,
};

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

pub(super) fn upload_blobs(
    transport: &dyn PeerSyncTransport,
    items: &[BlobUploadItem],
    progress: Option<&dyn PeerSyncProgressSink>,
    cancel: Option<&dyn PeerSyncCancel>,
) -> Result<u32, PeerSyncError> {
    if items.is_empty() {
        return Ok(0);
    }

    let total_files = u32_saturating(items.len());
    let total_bytes: u64 = items.iter().map(|i| i.size_bytes).sum();
    let mut transferred_bytes = 0u64;

    for (idx, item) in items.iter().enumerate() {
        check_cancelled(cancel)?;
        emit_progress(
            progress,
            PeerSyncProgress {
                phase: PeerSyncPhase::UploadingBlobs,
                completed_files: u32_saturating(idx),
                total_files,
                transferred_bytes,
                total_bytes,
                current_item: Some(item.vault_relative_path.clone()),
            },
        );

        let actual_len = transport.upload_blob(
            &item.sha256,
            &item.vault_relative_path,
            &item.local_abs_path,
        )?;

        transferred_bytes = transferred_bytes.saturating_add(actual_len);
        emit_progress(
            progress,
            PeerSyncProgress {
                phase: PeerSyncPhase::UploadingBlobs,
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

struct StagedBlobSink<'a> {
    vault_root: &'a Path,
    relative_path: &'a str,
    expected_sha256: &'a str,
    manifest_size_limit: u64,
    cancel: Option<&'a dyn PeerSyncCancel>,
    staged: Option<StagedBlobInstall>,
}

impl<'a> StagedBlobSink<'a> {
    fn new(
        vault_root: &'a Path,
        relative_path: &'a str,
        expected_sha256: &'a str,
        manifest_size_limit: u64,
        cancel: Option<&'a dyn PeerSyncCancel>,
    ) -> Self {
        Self {
            vault_root,
            relative_path,
            expected_sha256,
            manifest_size_limit,
            cancel,
            staged: None,
        }
    }

    fn ensure_started(&mut self, content_length: Option<u64>) -> Result<&mut StagedBlobInstall, PeerSyncError> {
        if self.staged.is_none() {
            let staged = StagedBlobInstall::begin(
                self.vault_root,
                self.relative_path,
                self.expected_sha256,
                BlobInstallOptions {
                    max_bytes: Some(self.manifest_size_limit),
                    expected_bytes: content_length,
                },
            )?;
            self.staged = Some(staged);
        }
        Ok(self.staged.as_mut().expect("staged blob initialized"))
    }

    fn into_staged(mut self) -> Result<StagedBlobInstall, PeerSyncError> {
        if self.staged.is_none() {
            self.ensure_started(None)?;
        }
        Ok(self.staged.take().expect("staged blob initialized"))
    }
}

impl BlobDownloadSink for StagedBlobSink<'_> {
    fn on_headers(&mut self, content_length: Option<u64>) -> Result<(), PeerSyncError> {
        check_cancelled(self.cancel)?;
        let _ = self.ensure_started(content_length)?;
        Ok(())
    }

    fn on_chunk(&mut self, chunk: &[u8]) -> Result<(), PeerSyncError> {
        check_cancelled(self.cancel)?;
        let staged = self.ensure_started(None)?;
        staged.write_chunk(chunk)?;
        Ok(())
    }
}

pub(super) fn download_and_install_blobs(
    transport: &dyn PeerSyncTransport,
    vault: &Vault,
    blobs: &[BlobManifestEntry],
    progress: Option<&dyn PeerSyncProgressSink>,
    cancel: Option<&dyn PeerSyncCancel>,
) -> Result<u32, PeerSyncError> {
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
            progress,
            PeerSyncProgress {
                phase: PeerSyncPhase::DownloadingBlobs,
                completed_files: u32_saturating(idx),
                total_files,
                transferred_bytes,
                total_bytes,
                current_item: Some(blob.relative_path.clone()),
            },
        );

        // `students` (avatars) and `photo_activities` (covers) do not store a `size_bytes` column
        // in SQLite, so unhydrated incremental-pull manifest entries report `size_bytes == 0`.
        // When `size_bytes > 0` (all Assets, Inbox, photos, enrolments, and bootstrap entries),
        // enforce the exact manifest size bound; otherwise cap at
        // `MAX_UNKNOWN_SIZE_CLASSROOM_BLOB_BYTES` and rely on `Content-Length` + SHA-256.
        let manifest_size_limit =
            if blob.kind == BlobKind::ClassroomPhoto && blob.size_bytes == 0 {
                MAX_UNKNOWN_SIZE_CLASSROOM_BLOB_BYTES
            } else {
                blob.size_bytes
            };

        let mut sink = StagedBlobSink::new(
            vault.root(),
            &blob.relative_path,
            &blob.sha256,
            manifest_size_limit,
            cancel,
        );
        transport.download_blob(&blob.sha256, &mut sink)?;
        let staged = sink.into_staged()?;
        let installed = staged.finish(Some(vault))?;

        transferred_bytes = transferred_bytes.saturating_add(installed.bytes_written);
        emit_progress(
            progress,
            PeerSyncProgress {
                phase: PeerSyncPhase::DownloadingBlobs,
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
