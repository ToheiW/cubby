//! Consolidated Vault blob containment, destination preparation, RAII temp-file management, and
//! streaming SHA-256 atomic blob installation (`ADR-0002`, `ADR-0015`, `ADR-0019`, `ADR-0020`).
//!
//! All Vault-scoped file resolution and streaming blob writes across `cubby-core`, `cubby-ffi`,
//! and `src-tauri` route through this module so traversal validation, ancestor and leaf symlink
//! refusal, canonical subspace confinement, size limits, constant-time SHA-256 verification, and
//! Inbox manifest hydration stay unified in one place.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::hint::black_box;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

use crate::vault::sync::{compute_file_sha256, schema::build_single_pk_json};
use crate::vault::trash::TrashError;
use crate::vault::{
    Vault, VaultError, VAULT_ASSETS_DIRNAME, VAULT_CLASSROOM_PHOTOS_DIRNAME, VAULT_INBOX_DIRNAME,
};

pub const CLASSROOM_MEDIA_PHOTOS_SUBDIR: &str = "photos";
pub const CLASSROOM_MEDIA_AVATARS_SUBDIR: &str = "avatars";
pub const CLASSROOM_MEDIA_COVERS_SUBDIR: &str = "covers";
pub const CLASSROOM_MEDIA_ENROLMENTS_SUBDIR: &str = "enrolments";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlobKind {
    Asset,
    Inbox,
    ClassroomPhoto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClassroomMediaKind {
    Photo,
    Avatar,
    Cover,
    Enrolment,
}

/// Scoped Vault storage containment domain enforced by [`validate_scoped_vault_path`],
/// [`resolve_contained_file`], [`resolve_existing_contained_file`], and
/// [`prepare_contained_destination`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultPathScope {
    /// Any valid managed Vault blob (`assets/...`, `inbox/...`, or any valid `classroom_photos/...` shape).
    AnyBlob,
    /// Curriculum Assets under `assets/...`.
    Asset,
    /// Inbox files under `inbox/...`.
    Inbox,
    /// Any of the four Classroom Hub managed media subspaces under `classroom_photos/...`.
    ClassroomMedia,
    /// Raw Classroom Photos under `classroom_photos/photos/<photo_id>/<filename>`.
    ClassroomPhoto,
    /// Student avatars under `classroom_photos/avatars/<student_id>/<token>/<filename>`.
    ClassroomAvatar,
    /// Photo Activity covers under `classroom_photos/covers/<activity_id>/<token>/<filename>`.
    ActivityCover,
    /// Either Classroom Photos (`photos/`) or Activity Covers (`covers/`).
    ClassroomPhotoOrCover,
    /// Biometric face enrolment portraits under `classroom_photos/enrolments/<face_ref_id>/<filename>`.
    FaceEnrolment,
}

impl VaultPathScope {
    fn matches(self, kind: BlobKind, classroom_kind: Option<ClassroomMediaKind>) -> bool {
        match self {
            Self::AnyBlob => true,
            Self::Asset => kind == BlobKind::Asset,
            Self::Inbox => kind == BlobKind::Inbox,
            Self::ClassroomMedia => kind == BlobKind::ClassroomPhoto && classroom_kind.is_some(),
            Self::ClassroomPhoto => {
                kind == BlobKind::ClassroomPhoto
                    && classroom_kind == Some(ClassroomMediaKind::Photo)
            }
            Self::ClassroomAvatar => {
                kind == BlobKind::ClassroomPhoto
                    && classroom_kind == Some(ClassroomMediaKind::Avatar)
            }
            Self::ActivityCover => {
                kind == BlobKind::ClassroomPhoto
                    && classroom_kind == Some(ClassroomMediaKind::Cover)
            }
            Self::ClassroomPhotoOrCover => {
                kind == BlobKind::ClassroomPhoto
                    && matches!(
                        classroom_kind,
                        Some(ClassroomMediaKind::Photo | ClassroomMediaKind::Cover)
                    )
            }
            Self::FaceEnrolment => {
                kind == BlobKind::ClassroomPhoto
                    && classroom_kind == Some(ClassroomMediaKind::Enrolment)
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::AnyBlob => "assets/, inbox/, or classroom_photos/",
            Self::Asset => "assets/",
            Self::Inbox => "inbox/",
            Self::ClassroomMedia => "classroom_photos/",
            Self::ClassroomPhoto => "classroom_photos/photos/",
            Self::ClassroomAvatar => "classroom_photos/avatars/",
            Self::ActivityCover => "classroom_photos/covers/",
            Self::ClassroomPhotoOrCover => "classroom_photos/photos/ or classroom_photos/covers/",
            Self::FaceEnrolment => "classroom_photos/enrolments/",
        }
    }
}

/// A structurally validated Vault-relative blob path paired with its classified kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedVaultPath {
    kind: BlobKind,
    classroom_kind: Option<ClassroomMediaKind>,
    clean_rel: PathBuf,
    raw_rel: String,
}

impl ValidatedVaultPath {
    pub fn kind(&self) -> BlobKind {
        self.kind
    }

    pub fn classroom_kind(&self) -> Option<ClassroomMediaKind> {
        self.classroom_kind
    }

    pub fn clean_relative_path(&self) -> &Path {
        &self.clean_rel
    }

    pub fn relative_path(&self) -> &str {
        &self.raw_rel
    }

    /// Returns the tightest containment root directory inside `vault_root` for this path
    /// (`assets/`, `inbox/`, or the exact `classroom_photos/<subspace>/` folder).
    pub fn scope_root(&self, vault_root: &Path) -> PathBuf {
        match self.kind {
            BlobKind::Asset => vault_root.join(VAULT_ASSETS_DIRNAME),
            BlobKind::Inbox => vault_root.join(VAULT_INBOX_DIRNAME),
            BlobKind::ClassroomPhoto => classroom_media_subspace_root(
                vault_root,
                self.classroom_kind
                    .expect("validated classroom media path carries ClassroomMediaKind"),
            ),
        }
    }
}

/// Prepared, canonicalized, symlink-verified destination for writing a Vault blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedBlobDestination {
    validated: ValidatedVaultPath,
    canon_parent: PathBuf,
    final_path: PathBuf,
}

impl PreparedBlobDestination {
    pub fn validated(&self) -> &ValidatedVaultPath {
        &self.validated
    }

    pub fn parent_dir(&self) -> &Path {
        &self.canon_parent
    }

    pub fn final_path(&self) -> &Path {
        &self.final_path
    }

    pub fn into_final_path(self) -> PathBuf {
        self.final_path
    }
}

/// RAII temp-file cleanup guard ensuring interrupted, cancelled, or tampered transfers never leave
/// stray temporary files behind on disk.
#[derive(Debug)]
pub struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    pub fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn disarm(&mut self) {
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

/// Optional size bounds enforced during [`StagedBlobInstall`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BlobInstallOptions {
    /// Hard upper bound on bytes written (and upfront check against `expected_bytes`).
    pub max_bytes: Option<u64>,
    /// Exact byte length expected (e.g. HTTP `Content-Length`), verified both during streaming
    /// and on finish.
    pub expected_bytes: Option<u64>,
}

/// Structured error returned by [`StagedBlobInstall`] so callers (`cubby-core`, `cubby-ffi`, and
/// `src-tauri`) can map each failure mode cleanly to its domain, UniFFI, or HTTP status semantics.
#[derive(Debug, Error)]
pub enum BlobInstallError {
    #[error("Invalid SHA-256 hex digest: '{0}'")]
    InvalidSha256(String),

    #[error("{0}")]
    InvalidPath(String),

    #[error("Blob '{relative_path}' exceeds maximum allowed size ({max_bytes} bytes)")]
    SizeLimitExceeded {
        relative_path: String,
        max_bytes: u64,
    },

    #[error(
        "Blob transfer size mismatch for '{relative_path}': expected {expected_bytes} bytes, received {actual_bytes} bytes"
    )]
    SizeMismatch {
        relative_path: String,
        expected_bytes: u64,
        actual_bytes: u64,
    },

    #[error("SHA-256 mismatch for blob '{relative_path}': expected {expected}, got {actual}")]
    Sha256Mismatch {
        relative_path: String,
        expected: String,
        actual: String,
    },

    #[error("Filesystem error: {0}")]
    Io(#[from] io::Error),

    #[error("Trash error: {0}")]
    Trash(#[from] TrashError),

    #[error("Failed to hydrate Inbox manifest: {0}")]
    Hydration(#[source] Box<VaultError>),
}

impl From<BlobInstallError> for VaultError {
    fn from(err: BlobInstallError) -> Self {
        match err {
            BlobInstallError::Io(io_err) => VaultError::Io(io_err),
            BlobInstallError::Trash(trash_err) => VaultError::Trash(trash_err),
            BlobInstallError::Hydration(vault_err) => *vault_err,
            other => VaultError::Validation(other.to_string()),
        }
    }
}

/// Metadata returned when [`StagedBlobInstall`] completes atomic verification and installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledBlob {
    pub path: PathBuf,
    pub kind: BlobKind,
    pub classroom_kind: Option<ClassroomMediaKind>,
    pub relative_path: String,
    pub sha256: String,
    pub bytes_written: u64,
    /// `true` when an incoming `BlobKind::Asset` upload was discarded without writing because the
    /// local Vault holds a winning LWW version or tombstone for that Asset.
    pub skipped_stale: bool,
}

/// Streaming, SHA-256-verified, symlink-safe atomic blob installer.
///
/// Lifecycle:
/// 1. [`StagedBlobInstall::begin`] validates SHA-256, scope/path containment, upfront size bounds,
///    and creates a hidden dot-prefixed sibling temp file protected by [`TempFileGuard`].
/// 2. [`StagedBlobInstall::write_chunk`] (or [`StagedBlobInstall::write_reader`]) streams bytes
///    incrementally while enforcing `max_bytes`/`expected_bytes` and updating the SHA-256 hasher.
/// 3. [`StagedBlobInstall::finish`] (or [`StagedBlobInstall::finish_with_vault_opener`]) flushes
///    and fsyncs the temp file, verifies exact length & constant-time SHA-256 equality, re-checks
///    ancestor and leaf symlink containment immediately prior to atomic `rename`, routes
///    overwritten `assets/` files through `TrashAdapter`, disarms the cleanup guard, and
///    optionally hydrates `sync_inbox_manifest` for Inbox blobs.
///
/// Field declaration order guarantees `file` is closed BEFORE `tmp_guard` unlinks on drop.
pub struct StagedBlobInstall {
    vault_root: PathBuf,
    validated: ValidatedVaultPath,
    expected_sha256: String,
    max_bytes: Option<u64>,
    expected_bytes: Option<u64>,
    bytes_written: u64,
    hasher: Sha256,
    parent_dir: PathBuf,
    final_path: PathBuf,
    file: Option<File>,
    tmp_guard: TempFileGuard,
}

impl StagedBlobInstall {
    pub fn begin(
        vault_root: &Path,
        relative_path: &str,
        expected_sha256: &str,
        options: BlobInstallOptions,
    ) -> Result<Self, BlobInstallError> {
        if validate_sha256_hex(expected_sha256).is_err() {
            return Err(BlobInstallError::InvalidSha256(expected_sha256.to_string()));
        }

        if let (Some(expected), Some(max)) = (options.expected_bytes, options.max_bytes) {
            if expected > max {
                return Err(BlobInstallError::SizeLimitExceeded {
                    relative_path: relative_path.to_string(),
                    max_bytes: max,
                });
            }
        }

        let dest =
            prepare_contained_destination(vault_root, VaultPathScope::AnyBlob, relative_path)
                .map_err(map_vault_path_err)?;

        // Hidden dot-prefixed temp file so Inbox scanner (`ADR-0008`) ignores in-flight writes.
        let tmp_path = dest
            .parent_dir()
            .join(format!(".cubby-blob-{}.tmp", Uuid::new_v4()));
        let tmp_guard = TempFileGuard::new(tmp_path.clone());
        let file = File::create(&tmp_path)?;

        Ok(Self {
            vault_root: vault_root.to_path_buf(),
            validated: dest.validated,
            expected_sha256: expected_sha256.to_string(),
            max_bytes: options.max_bytes,
            expected_bytes: options.expected_bytes,
            bytes_written: 0,
            hasher: Sha256::new(),
            parent_dir: dest.canon_parent,
            final_path: dest.final_path,
            file: Some(file),
            tmp_guard,
        })
    }

    pub fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), BlobInstallError> {
        if chunk.is_empty() {
            return Ok(());
        }
        let next_total = self.bytes_written.saturating_add(chunk.len() as u64);
        if let Some(max_bytes) = self.max_bytes {
            if next_total > max_bytes {
                return Err(BlobInstallError::SizeLimitExceeded {
                    relative_path: self.validated.relative_path().to_string(),
                    max_bytes,
                });
            }
        }
        if let Some(expected_bytes) = self.expected_bytes {
            if next_total > expected_bytes {
                return Err(BlobInstallError::SizeMismatch {
                    relative_path: self.validated.relative_path().to_string(),
                    expected_bytes,
                    actual_bytes: next_total,
                });
            }
        }

        self.hasher.update(chunk);
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| io::Error::other("Staged blob temp file already closed"))?;
        file.write_all(chunk)?;
        self.bytes_written = next_total;
        Ok(())
    }

    pub fn write_reader<R: Read>(&mut self, reader: &mut R) -> Result<(), BlobInstallError> {
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            self.write_chunk(&buf[..n])?;
        }
        Ok(())
    }

    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }

    pub fn kind(&self) -> BlobKind {
        self.validated.kind()
    }

    pub fn relative_path(&self) -> &str {
        self.validated.relative_path()
    }

    /// Verifies exact length & SHA-256, re-checks ancestor and leaf symlink containment, routes any
    /// overwritten existing `assets/` file with differing content to `vault.trash()`, atomically
    /// renames the temp file into place, and (when `vault` is `Some` and the blob is an Inbox item)
    /// hydrates `sync_inbox_manifest` mtime/size.
    pub fn finish(self, vault: Option<&Vault>) -> Result<InstalledBlob, BlobInstallError> {
        let installed = self.finish_inner(vault)?;
        if installed.kind == BlobKind::Inbox {
            if let Some(vault) = vault {
                vault
                    .hydrate_inbox_manifest_blob(
                        &installed.relative_path,
                        &installed.sha256,
                        &installed.path,
                    )
                    .map_err(|e| BlobInstallError::Hydration(Box::new(e)))?;
            }
        }
        Ok(installed)
    }

    /// Variant of [`StagedBlobInstall::finish`] for sync server uploads that lazily opens a
    /// [`Vault`] for `BlobKind::Asset` (stale-LWW guard + reversible Trash on same-path overwrite)
    /// and `BlobKind::Inbox` (`sync_inbox_manifest` hydration), while skipping SQLite opens for
    /// `BlobKind::ClassroomPhoto`.
    pub fn finish_with_vault_opener<F, E>(
        self,
        open_vault: F,
    ) -> Result<InstalledBlob, BlobInstallError>
    where
        F: FnOnce() -> Result<Vault, E>,
        E: std::fmt::Display,
    {
        let needs_vault = matches!(self.validated.kind(), BlobKind::Asset | BlobKind::Inbox);
        let vault = if needs_vault {
            Some(open_vault().map_err(|err| {
                BlobInstallError::Hydration(Box::new(VaultError::Io(io::Error::other(
                    err.to_string(),
                ))))
            })?)
        } else {
            None
        };
        let installed = self.finish_inner(vault.as_ref())?;
        if installed.kind == BlobKind::Inbox {
            if let Some(vault) = vault.as_ref() {
                vault
                    .hydrate_inbox_manifest_blob(
                        &installed.relative_path,
                        &installed.sha256,
                        &installed.path,
                    )
                    .map_err(|e| BlobInstallError::Hydration(Box::new(e)))?;
            }
        }
        Ok(installed)
    }

    fn finish_inner(mut self, vault: Option<&Vault>) -> Result<InstalledBlob, BlobInstallError> {
        if let Some(expected_bytes) = self.expected_bytes {
            if self.bytes_written != expected_bytes {
                return Err(BlobInstallError::SizeMismatch {
                    relative_path: self.validated.relative_path().to_string(),
                    expected_bytes,
                    actual_bytes: self.bytes_written,
                });
            }
        }

        if let Some(mut file) = self.file.take() {
            file.flush()?;
            file.sync_all()?;
        }

        let actual_sha = hex_lower(&self.hasher.finalize_reset());
        if !constant_time_eq_bytes(actual_sha.as_bytes(), self.expected_sha256.as_bytes()) {
            return Err(BlobInstallError::Sha256Mismatch {
                relative_path: self.validated.relative_path().to_string(),
                expected: self.expected_sha256.clone(),
                actual: actual_sha,
            });
        }

        // Re-verify ancestor symlinks, canonical parent containment, and leaf symlink/directory
        // safety immediately before atomic rename.
        verify_ancestors_no_symlinks(&self.vault_root, self.validated.clean_relative_path())
            .map_err(map_vault_path_err)?;
        verify_destination_leaf_writable(&self.final_path, self.validated.relative_path())
            .map_err(map_vault_path_err)?;

        let scope_root = self.validated.scope_root(&self.vault_root);
        let canon_scope = fs::canonicalize(&scope_root)?;
        let canon_parent = fs::canonicalize(&self.parent_dir)?;
        if !canon_parent.starts_with(&canon_scope) {
            return Err(BlobInstallError::InvalidPath(format!(
                "Blob path escapes allowed Vault directory: '{}'",
                self.validated.relative_path()
            )));
        }

        if self.validated.kind() == BlobKind::Asset {
            if let Some(vault) = vault {
                if vault
                    .asset_blob_install_disposition(
                        self.validated.relative_path(),
                        &self.expected_sha256,
                    )
                    .map_err(|e| BlobInstallError::Hydration(Box::new(e)))?
                    == AssetBlobInstallDisposition::SkipStale
                {
                    // Stale upload whose Asset metadata lost LWW or was deleted: discard staged
                    // temp file without clobbering the winning file or leaving an orphan file.
                    return Ok(InstalledBlob {
                        path: self.final_path.clone(),
                        kind: self.validated.kind(),
                        classroom_kind: self.validated.classroom_kind(),
                        relative_path: self.validated.relative_path().to_string(),
                        sha256: self.expected_sha256.clone(),
                        bytes_written: self.bytes_written,
                        skipped_stale: true,
                    });
                }

                // When overwriting an existing Asset file at the exact same `relative_path` with
                // different content, route the superseded file to Trash first so MacBook (and iOS
                // soft-delete Trash) retain a recoverable copy.
                if let Ok(existing_meta) = fs::symlink_metadata(&self.final_path) {
                    if existing_meta.is_file() {
                        let same_content = compute_file_sha256(&self.final_path)
                            .ok()
                            .is_some_and(|existing_sha| {
                                constant_time_eq_bytes(
                                    existing_sha.as_bytes(),
                                    self.expected_sha256.as_bytes(),
                                )
                            });
                        if !same_content {
                            vault.trash().trash_path(&self.final_path)?;
                        }
                    }
                }
            }
        }

        let tmp_path = self
            .tmp_guard
            .path()
            .ok_or_else(|| io::Error::other("Staged blob temp path missing"))?
            .to_path_buf();
        fs::rename(&tmp_path, &self.final_path)?;
        self.tmp_guard.disarm();

        Ok(InstalledBlob {
            path: self.final_path.clone(),
            kind: self.validated.kind(),
            classroom_kind: self.validated.classroom_kind(),
            relative_path: self.validated.relative_path().to_string(),
            sha256: self.expected_sha256.clone(),
            bytes_written: self.bytes_written,
            skipped_stale: false,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AssetBlobInstallDisposition {
    Install,
    SkipStale,
}

impl Vault {
    /// Checks whether an incoming `assets/<asset_id>/<filename>` blob upload/download matches
    /// the local Vault's winning metadata row or was superseded by a newer LWW update/delete.
    pub(crate) fn asset_blob_install_disposition(
        &self,
        relative_path: &str,
        expected_sha256: &str,
    ) -> Result<AssetBlobInstallDisposition, VaultError> {
        use rusqlite::{params, OptionalExtension};

        let mut parts = relative_path.split('/');
        let first = parts.next();
        let asset_id = parts.next();
        if first != Some(VAULT_ASSETS_DIRNAME) {
            return Ok(AssetBlobInstallDisposition::Install);
        }
        let Some(asset_id) = asset_id.filter(|s| !s.is_empty()) else {
            return Ok(AssetBlobInstallDisposition::Install);
        };

        let row: Option<(Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT relative_path, content_sha256 FROM assets WHERE id = ?1",
                params![asset_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        if let Some((db_rel, db_sha)) = row {
            if db_rel.as_deref() == Some(relative_path)
                && db_sha.as_deref() == Some(expected_sha256)
            {
                return Ok(AssetBlobInstallDisposition::Install);
            }
            if db_sha.is_some() {
                return Ok(AssetBlobInstallDisposition::SkipStale);
            }
            return Ok(AssetBlobInstallDisposition::Install);
        }

        // If the Asset was tombstoned in `sync_row_clock`, do not materialize a deleted file.
        let pk_json = build_single_pk_json("id", serde_json::Value::String(asset_id.to_string()));
        let deleted: Option<i64> = self
            .conn
            .query_row(
                "SELECT deleted FROM sync_row_clock WHERE table_name = 'assets' AND pk_json = ?1",
                params![pk_json],
                |row| row.get(0),
            )
            .optional()?;
        if deleted == Some(1) {
            return Ok(AssetBlobInstallDisposition::SkipStale);
        }

        Ok(AssetBlobInstallDisposition::Install)
    }
}

/// Validates that `sha256` is a 64-character lowercase hexadecimal digest.
pub fn validate_sha256_hex(sha256: &str) -> Result<(), VaultError> {
    if sha256.len() != 64 || !sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(VaultError::Validation(format!(
            "Invalid SHA-256 hex digest: '{sha256}'"
        )));
    }
    Ok(())
}

/// Validates that `relative_path` is strictly contained within `assets/`, `inbox/`, or
/// `classroom_photos/` inside the Vault root, rejecting absolute paths, empty segments (`//`),
/// `.`, `..`, backslashes, NUL bytes, whitespace-only segments, and malformed classroom media
/// shapes before `Path::components()` normalization can mask them.
pub fn validate_vault_blob_relative_path(
    relative_path: &str,
) -> Result<(BlobKind, PathBuf), VaultError> {
    let validated = validate_scoped_vault_path(VaultPathScope::AnyBlob, relative_path)?;
    Ok((validated.kind, validated.clean_rel))
}

/// Validates that `relative_path` matches one of the four strict Classroom Hub managed media
/// shapes under `classroom_photos/`:
/// - `classroom_photos/photos/<photo_id>/<filename>`
/// - `classroom_photos/avatars/<student_id>/<token>/<filename>`
/// - `classroom_photos/covers/<activity_id>/<token>/<filename>`
/// - `classroom_photos/enrolments/<face_ref_id>/<filename>`
pub fn validate_classroom_photo_relative_path(
    relative_path: &str,
) -> Result<(ClassroomMediaKind, PathBuf), VaultError> {
    let validated = validate_scoped_vault_path(VaultPathScope::ClassroomMedia, relative_path)?;
    let media_kind = validated.classroom_kind.ok_or_else(|| {
        VaultError::Validation(format!(
            "Classroom media path must reside under classroom_photos/: '{relative_path}'"
        ))
    })?;
    Ok((media_kind, validated.clean_rel))
}

/// Validates that `relative_path` is syntactically safe and strictly matches `scope`.
pub fn validate_scoped_vault_path(
    scope: VaultPathScope,
    relative_path: &str,
) -> Result<ValidatedVaultPath, VaultError> {
    if relative_path.is_empty()
        || relative_path.trim().is_empty()
        || relative_path.contains('\\')
        || relative_path.contains('\0')
        || relative_path
            .split('/')
            .any(|seg| seg.is_empty() || seg.trim().is_empty() || seg == "." || seg == "..")
    {
        return Err(VaultError::Validation(format!(
            "Invalid Vault blob relative path: '{relative_path}'"
        )));
    }

    let mut clean = PathBuf::new();
    let mut components = Path::new(relative_path).components();
    let first = match components.next() {
        Some(Component::Normal(p)) => p,
        _ => {
            return Err(VaultError::Validation(format!(
                "Vault blob path must begin with assets/, inbox/, or classroom_photos/: '{relative_path}'"
            )));
        }
    };

    let kind = if first == VAULT_ASSETS_DIRNAME {
        BlobKind::Asset
    } else if first == VAULT_INBOX_DIRNAME {
        BlobKind::Inbox
    } else if first == VAULT_CLASSROOM_PHOTOS_DIRNAME {
        BlobKind::ClassroomPhoto
    } else {
        return Err(VaultError::Validation(format!(
            "Vault blob path must reside under assets/, inbox/, or classroom_photos/: '{relative_path}'"
        )));
    };
    clean.push(first);

    let mut sub_parts = Vec::new();
    for comp in components {
        match comp {
            Component::Normal(part) => {
                clean.push(part);
                sub_parts.push(part);
            }
            _ => {
                return Err(VaultError::Validation(format!(
                    "Vault blob path contains disallowed path component: '{relative_path}'"
                )));
            }
        }
    }

    if sub_parts.is_empty() {
        return Err(VaultError::Validation(format!(
            "Vault blob path must reference a file inside assets/, inbox/, or classroom_photos/: '{relative_path}'"
        )));
    }

    let classroom_kind = if kind == BlobKind::ClassroomPhoto {
        Some(classify_classroom_media_subparts(&sub_parts, relative_path)?)
    } else {
        None
    };

    if !scope.matches(kind, classroom_kind) {
        return Err(VaultError::Validation(format!(
            "Vault blob path must reside under {}: '{relative_path}'",
            scope.label()
        )));
    }

    Ok(ValidatedVaultPath {
        kind,
        classroom_kind,
        clean_rel: clean,
        raw_rel: relative_path.to_string(),
    })
}

fn classify_classroom_media_subparts(
    sub_parts: &[&OsStr],
    relative_path: &str,
) -> Result<ClassroomMediaKind, VaultError> {
    match sub_parts.first().and_then(|s| s.to_str()) {
        Some(CLASSROOM_MEDIA_PHOTOS_SUBDIR) if sub_parts.len() == 3 => {
            Ok(ClassroomMediaKind::Photo)
        }
        Some(CLASSROOM_MEDIA_AVATARS_SUBDIR) if sub_parts.len() == 4 => {
            Ok(ClassroomMediaKind::Avatar)
        }
        Some(CLASSROOM_MEDIA_COVERS_SUBDIR) if sub_parts.len() == 4 => {
            Ok(ClassroomMediaKind::Cover)
        }
        Some(CLASSROOM_MEDIA_ENROLMENTS_SUBDIR) if sub_parts.len() == 3 => {
            Ok(ClassroomMediaKind::Enrolment)
        }
        _ => Err(VaultError::Validation(format!(
            "Invalid classroom_photos relative path shape: '{relative_path}'"
        ))),
    }
}

/// Walks every component of `relative_clean` below `root` using `symlink_metadata`, returning
/// [`VaultError::Validation`] if any existing ancestor or leaf is a symlink (including dangling
/// symlinks).
pub fn verify_ancestors_no_symlinks(
    root: &Path,
    relative_clean: &Path,
) -> Result<(), VaultError> {
    let mut current = root.to_path_buf();
    for comp in relative_clean.components() {
        current.push(comp);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(VaultError::Validation(format!(
                        "Refusing to traverse symlink (not a regular file) inside Vault blob path: {}",
                        current.display()
                    )));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                // Path doesn't exist yet (will be created as regular directories/file).
            }
            Err(err) => return Err(VaultError::Io(err)),
        }
    }
    Ok(())
}

/// Resolves an existing regular file strictly contained inside `scope` under `vault_root`.
///
/// - Returns `Ok(Some(canonical_path))` when the path is valid for `scope`, contains no ancestor
///   or leaf symlinks, points to a regular file, and canonicalizes strictly inside its scope root.
/// - Returns `Ok(None)` when the path is structurally valid and has no ancestor symlinks, but the
///   target file does not exist on disk.
/// - Returns `Err(VaultError::Validation)` on path traversal, wrong scope, ancestor/leaf symlink,
///   non-regular file (e.g. directory), or canonical escape.
pub fn resolve_contained_file(
    vault_root: &Path,
    scope: VaultPathScope,
    relative_path: &str,
) -> Result<Option<PathBuf>, VaultError> {
    let validated = validate_scoped_vault_path(scope, relative_path)?;
    verify_ancestors_no_symlinks(vault_root, &validated.clean_rel)?;

    let candidate = vault_root.join(&validated.clean_rel);
    let meta = match fs::symlink_metadata(&candidate) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(VaultError::Io(err)),
    };
    if meta.file_type().is_symlink() {
        return Err(VaultError::Validation(format!(
            "Refusing to access symlink (must point to a regular file) inside Vault: '{relative_path}'"
        )));
    }
    if !meta.is_file() {
        return Err(VaultError::Validation(format!(
            "Vault blob path must point to a regular file inside {}: '{relative_path}'",
            scope.label()
        )));
    }

    let scope_root = validated.scope_root(vault_root);
    let canon_root = fs::canonicalize(&scope_root)?;
    let canon_file = fs::canonicalize(&candidate)?;
    if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
        return Err(VaultError::Validation(format!(
            "Vault blob path escapes {}: '{relative_path}'",
            scope.label()
        )));
    }

    Ok(Some(canon_file))
}

/// Convenience variant of [`resolve_contained_file`] returning `None` on missing, invalid, or
/// symlinked paths for non-failing lookup/read-model callers.
pub fn resolve_existing_contained_file(
    vault_root: &Path,
    scope: VaultPathScope,
    relative_path: &str,
) -> Option<PathBuf> {
    resolve_contained_file(vault_root, scope, relative_path)
        .ok()
        .flatten()
}

/// Validates `relative_path` against `scope`, ensures no ancestor or leaf symlinks exist, creates
/// missing parent directories inside the scope root, verifies canonical parent containment, and
/// returns the canonicalized destination paths ready for writing or atomic rename.
pub fn prepare_contained_destination(
    vault_root: &Path,
    scope: VaultPathScope,
    relative_path: &str,
) -> Result<PreparedBlobDestination, VaultError> {
    let validated = validate_scoped_vault_path(scope, relative_path)?;
    verify_ancestors_no_symlinks(vault_root, &validated.clean_rel)?;

    let scope_root = validated.scope_root(vault_root);
    fs::create_dir_all(&scope_root)?;

    let dest_path = vault_root.join(&validated.clean_rel);
    let parent_dir = dest_path.parent().ok_or_else(|| {
        VaultError::Validation(format!("Invalid blob destination path: '{relative_path}'"))
    })?;
    fs::create_dir_all(parent_dir)?;

    let canon_scope = fs::canonicalize(&scope_root)?;
    let canon_parent = fs::canonicalize(parent_dir)?;
    if !canon_parent.starts_with(&canon_scope) {
        return Err(VaultError::Validation(format!(
            "Blob path escapes allowed Vault directory: '{relative_path}'"
        )));
    }

    let file_name = dest_path.file_name().ok_or_else(|| {
        VaultError::Validation(format!("Missing blob filename: '{relative_path}'"))
    })?;
    let final_path = canon_parent.join(file_name);
    if final_path == canon_scope {
        return Err(VaultError::Validation(format!(
            "Blob path cannot target scope root directory: '{relative_path}'"
        )));
    }
    verify_destination_leaf_writable(&final_path, relative_path)?;

    Ok(PreparedBlobDestination {
        validated,
        canon_parent,
        final_path,
    })
}

fn verify_destination_leaf_writable(
    final_path: &Path,
    relative_path: &str,
) -> Result<(), VaultError> {
    match fs::symlink_metadata(final_path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(VaultError::Validation(format!(
            "Refusing to overwrite symlink at blob destination '{relative_path}'"
        ))),
        Ok(meta) if meta.is_dir() => Err(VaultError::Validation(format!(
            "Refusing to overwrite directory at blob destination '{relative_path}'"
        ))),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(VaultError::Io(err)),
    }
}

pub fn classroom_media_subspace_root(vault_root: &Path, kind: ClassroomMediaKind) -> PathBuf {
    let subdir = match kind {
        ClassroomMediaKind::Photo => CLASSROOM_MEDIA_PHOTOS_SUBDIR,
        ClassroomMediaKind::Avatar => CLASSROOM_MEDIA_AVATARS_SUBDIR,
        ClassroomMediaKind::Cover => CLASSROOM_MEDIA_COVERS_SUBDIR,
        ClassroomMediaKind::Enrolment => CLASSROOM_MEDIA_ENROLMENTS_SUBDIR,
    };
    vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME).join(subdir)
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

fn constant_time_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    black_box(diff) == 0
}

fn map_vault_path_err(err: VaultError) -> BlobInstallError {
    match err {
        VaultError::Io(io_err) => BlobInstallError::Io(io_err),
        other => BlobInstallError::InvalidPath(other.to_string()),
    }
}

impl Vault {
    /// Resolves an existing regular file strictly contained inside `scope` under this Vault's root.
    pub fn resolve_contained_blob_path(
        &self,
        scope: VaultPathScope,
        relative_path: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        resolve_contained_file(&self.root, scope, relative_path)
    }

    /// Convenience variant of [`Vault::resolve_contained_blob_path`] returning `None` on missing,
    /// invalid, or symlinked paths.
    pub fn resolve_existing_contained_blob_path(
        &self,
        scope: VaultPathScope,
        relative_path: &str,
    ) -> Option<PathBuf> {
        resolve_existing_contained_file(&self.root, scope, relative_path)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::sync::compute_bytes_sha256;

    #[test]
    fn scoped_path_resolution_rejects_traversal_and_cross_scope_access() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("ScopeVault")).expect("create vault");

        let asset_rel = "assets/a-1/sheet.pdf";
        let inbox_rel = "inbox/notes/handout.txt";
        let photo_rel = "classroom_photos/photos/p-1/pic.jpg";
        let avatar_rel = "classroom_photos/avatars/s-1/tok-1/mia.png";
        let cover_rel = "classroom_photos/covers/act-1/tok-2/cover.webp";
        let enrol_rel = "classroom_photos/enrolments/fr-1/face.jpg";

        for rel in [asset_rel, inbox_rel, photo_rel, avatar_rel, cover_rel, enrol_rel] {
            let full = vault.root().join(rel);
            fs::create_dir_all(full.parent().unwrap()).expect("mkdir");
            fs::write(&full, b"payload").expect("write");
        }

        // Each scope resolves its own path cleanly.
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::Asset, asset_rel)
            .expect("asset ok")
            .is_some());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::Inbox, inbox_rel)
            .expect("inbox ok")
            .is_some());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ClassroomPhoto, photo_rel)
            .expect("photo ok")
            .is_some());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ClassroomAvatar, avatar_rel)
            .expect("avatar ok")
            .is_some());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ActivityCover, cover_rel)
            .expect("cover ok")
            .is_some());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::FaceEnrolment, enrol_rel)
            .expect("enrol ok")
            .is_some());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ClassroomPhotoOrCover, photo_rel)
            .expect("photo or cover ok")
            .is_some());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ClassroomPhotoOrCover, cover_rel)
            .expect("cover ok")
            .is_some());

        // Cross-scope access is strictly rejected (especially enrolments from avatar/photo scopes).
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ClassroomAvatar, enrol_rel)
            .is_err());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ClassroomPhotoOrCover, enrol_rel)
            .is_err());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::ClassroomPhotoOrCover, avatar_rel)
            .is_err());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::Asset, inbox_rel)
            .is_err());
        assert!(vault
            .resolve_contained_blob_path(VaultPathScope::Inbox, asset_rel)
            .is_err());

        // Path traversal, empty segments, backslashes, NUL bytes, and malformed shapes fail.
        for bad in [
            "",
            "   ",
            "../vault.db",
            "assets/../vault.db",
            "assets/a-1/../../vault.db",
            "assets//a-1/sheet.pdf",
            "assets/./a-1/sheet.pdf",
            "assets\\a-1\\sheet.pdf",
            "assets/a-1/sheet.pdf\0",
            "/etc/passwd",
            "vault.db",
            "classroom_photos/photos/too-short.jpg",
            "classroom_photos/avatars/s-1/missing-token.png",
            "classroom_photos/photos/../enrolments/fr-1/face.jpg",
        ] {
            let err = vault
                .resolve_contained_blob_path(VaultPathScope::AnyBlob, bad)
                .expect_err(&format!("expected traversal/invalid rejection for {bad:?}"));
            assert!(matches!(err, VaultError::Validation(_)));
        }

        // Structurally valid absent file returns Ok(None).
        assert_eq!(
            vault
                .resolve_contained_blob_path(VaultPathScope::Asset, "assets/missing/file.pdf")
                .expect("missing ok none"),
            None
        );

        // Directory at target path is rejected as non-regular file.
        let err = vault
            .resolve_contained_blob_path(VaultPathScope::Asset, "assets/a-1")
            .expect_err("directory must be rejected");
        assert!(matches!(err, VaultError::Validation(_)));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_ancestors_and_leaves_are_rejected_for_read_and_staged_install() {
        use std::os::unix::fs::symlink;

        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("SymlinkVault")).expect("create vault");
        let outside_dir = dir.path().join("outside");
        fs::create_dir_all(&outside_dir).expect("mkdir outside");
        let outside_secret = outside_dir.join("secret.txt");
        fs::write(&outside_secret, b"top-secret").expect("write outside");

        // 1. Ancestor symlink escape on read & install.
        symlink(&outside_dir, vault.root().join("assets/linked_dir")).expect("symlink ancestor");
        let read_err = vault
            .resolve_contained_blob_path(VaultPathScope::Asset, "assets/linked_dir/secret.txt")
            .expect_err("ancestor symlink read must fail");
        assert!(matches!(read_err, VaultError::Validation(_)));

        let payload = b"new-blob";
        let sha = compute_bytes_sha256(payload);
        let begin_err = StagedBlobInstall::begin(
            vault.root(),
            "assets/linked_dir/evil.bin",
            &sha,
            BlobInstallOptions::default(),
        )
        .err()
        .expect("ancestor symlink install must fail");
        assert!(matches!(begin_err, BlobInstallError::InvalidPath(_)));
        assert!(!outside_dir.join("evil.bin").exists());

        // 2. Leaf symlink overwrite refusal (both at begin AND when planted mid-stream before finish).
        let asset_dir = vault.root().join("assets/a-sym");
        fs::create_dir_all(&asset_dir).expect("mkdir a-sym");
        let leaf_link = asset_dir.join("leaf.txt");
        symlink(&outside_secret, &leaf_link).expect("symlink leaf");

        let read_leaf_err = vault
            .resolve_contained_blob_path(VaultPathScope::Asset, "assets/a-sym/leaf.txt")
            .expect_err("leaf symlink read must fail");
        assert!(matches!(read_leaf_err, VaultError::Validation(_)));

        let begin_leaf_err = StagedBlobInstall::begin(
            vault.root(),
            "assets/a-sym/leaf.txt",
            &sha,
            BlobInstallOptions::default(),
        )
        .err()
        .expect("leaf symlink begin must fail");
        assert!(matches!(begin_leaf_err, BlobInstallError::InvalidPath(_)));

        // Mid-stream TOCTOU: plant leaf symlink AFTER begin() and BEFORE finish().
        let race_rel = "assets/a-sym/race.txt";
        let mut staged = StagedBlobInstall::begin(
            vault.root(),
            race_rel,
            &sha,
            BlobInstallOptions::default(),
        )
        .expect("begin race install");
        staged.write_chunk(payload).expect("write chunk");
        let race_dest = vault.root().join(race_rel);
        symlink(&outside_secret, &race_dest).expect("plant mid-stream leaf symlink");

        let finish_err = staged
            .finish(Some(&vault))
            .expect_err("mid-stream leaf symlink overwrite must be refused");
        assert!(matches!(finish_err, BlobInstallError::InvalidPath(_)));
        assert_eq!(
            fs::read(&outside_secret).expect("read outside"),
            b"top-secret",
            "outside symlink target must never be overwritten"
        );
        // Zero stray temp files left behind after failed finish.
        let leftover_tmps: Vec<_> = fs::read_dir(&asset_dir)
            .expect("read_dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".cubby-blob-"))
            .collect();
        assert!(leftover_tmps.is_empty(), "temp file must be cleaned up on drop");
    }

    #[test]
    fn staged_blob_install_enforces_sha256_size_limits_and_raii_cleanup() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("InstallVault")).expect("create vault");

        let good_bytes = b"hello streaming vault blob";
        let good_sha = compute_bytes_sha256(good_bytes);
        let bad_sha = "0".repeat(64);

        // 1. SHA-256 mismatch cleans up temp file and never creates final file.
        let mut staged = StagedBlobInstall::begin(
            vault.root(),
            "assets/a1/tampered.bin",
            &bad_sha,
            BlobInstallOptions::default(),
        )
        .expect("begin tampered");
        staged.write_chunk(b"hello ").expect("chunk 1");
        staged.write_chunk(b"world").expect("chunk 2");
        let err = staged
            .finish(Some(&vault))
            .expect_err("tampered sha must fail");
        assert!(matches!(err, BlobInstallError::Sha256Mismatch { .. }));
        assert!(!vault.root().join("assets/a1/tampered.bin").exists());
        assert!(fs::read_dir(vault.root().join("assets/a1"))
            .expect("read dir")
            .next()
            .is_none());

        // 2. Upfront size limit enforcement rejects before creating temp file.
        let err = StagedBlobInstall::begin(
            vault.root(),
            "assets/a2/too_big.bin",
            &good_sha,
            BlobInstallOptions {
                max_bytes: Some(10),
                expected_bytes: Some(11),
            },
        )
        .err()
        .expect("upfront size limit must fail");
        assert!(matches!(err, BlobInstallError::SizeLimitExceeded { .. }));
        assert!(!vault.root().join("assets/a2").exists());

        // 3. Mid-stream size limit enforcement aborts and RAII cleans up temp file.
        let mut staged = StagedBlobInstall::begin(
            vault.root(),
            "assets/a3/stream_big.bin",
            &good_sha,
            BlobInstallOptions {
                max_bytes: Some(8),
                expected_bytes: None,
            },
        )
        .expect("begin stream_big");
        staged.write_chunk(b"12345").expect("first 5 bytes ok");
        let err = staged
            .write_chunk(b"6789")
            .expect_err("exceeding max_bytes must fail");
        assert!(matches!(err, BlobInstallError::SizeLimitExceeded { .. }));
        drop(staged);
        assert!(fs::read_dir(vault.root().join("assets/a3"))
            .expect("read dir")
            .next()
            .is_none());

        // 4. Truncated stream (fewer bytes than expected_bytes) fails on finish and cleans up.
        let mut staged = StagedBlobInstall::begin(
            vault.root(),
            "assets/a4/truncated.bin",
            &good_sha,
            BlobInstallOptions {
                max_bytes: Some(100),
                expected_bytes: Some(good_bytes.len() as u64 + 5),
            },
        )
        .expect("begin truncated");
        staged.write_chunk(good_bytes).expect("write bytes");
        let err = staged
            .finish(Some(&vault))
            .expect_err("truncated stream must fail");
        assert!(matches!(err, BlobInstallError::SizeMismatch { .. }));
        assert!(fs::read_dir(vault.root().join("assets/a4"))
            .expect("read dir")
            .next()
            .is_none());

        // 5. Happy path streaming install writes exact bytes atomically.
        let mut staged = StagedBlobInstall::begin(
            vault.root(),
            "assets/a5/good.bin",
            &good_sha,
            BlobInstallOptions {
                max_bytes: Some(1024),
                expected_bytes: Some(good_bytes.len() as u64),
            },
        )
        .expect("begin good");
        staged.write_chunk(&good_bytes[..10]).expect("chunk 1");
        staged.write_chunk(&good_bytes[10..]).expect("chunk 2");
        let installed = staged.finish(Some(&vault)).expect("finish good");
        assert_eq!(installed.bytes_written, good_bytes.len() as u64);
        assert_eq!(installed.kind, BlobKind::Asset);
        assert_eq!(fs::read(&installed.path).expect("read good"), good_bytes);
    }

    #[test]
    fn staged_blob_install_hydrates_inbox_manifest_mtime_and_size() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("InboxHydrateVault")).expect("create vault");

        let bytes = b"inbox blob payload for hydration";
        let sha = compute_bytes_sha256(bytes);

        // Seed an unhydrated sync_inbox_manifest row (mtime_ms = -1) on a nested Inbox path.
        let inbox_file = vault.root().join("inbox/Week1/note.txt");
        fs::create_dir_all(inbox_file.parent().unwrap()).expect("mkdir Week1");
        fs::write(&inbox_file, bytes).expect("write initial inbox file");
        vault.refresh_local_inbox_manifest().expect("refresh inbox");
        fs::remove_file(&inbox_file).expect("remove local inbox file");
        vault
            .conn()
            .execute(
                "UPDATE sync_inbox_manifest SET mtime_ms = -1, size_bytes = 0 WHERE relative_path = 'Week1/note.txt'",
                [],
            )
            .expect("mark unhydrated");

        // Install via StagedBlobInstall::finish(Some(&vault)) -> must atomically install AND hydrate mtime_ms >= 0.
        let mut staged = StagedBlobInstall::begin(
            vault.root(),
            "inbox/Week1/note.txt",
            &sha,
            BlobInstallOptions {
                max_bytes: Some(1024),
                expected_bytes: Some(bytes.len() as u64),
            },
        )
        .expect("begin inbox install");
        staged.write_chunk(bytes).expect("write inbox bytes");
        let installed = staged.finish(Some(&vault)).expect("finish inbox install");

        assert_eq!(installed.kind, BlobKind::Inbox);
        assert_eq!(fs::read(&installed.path).expect("read installed"), bytes);

        let (mtime_ms, size_bytes): (i64, i64) = vault
            .conn()
            .query_row(
                "SELECT mtime_ms, size_bytes FROM sync_inbox_manifest WHERE relative_path = 'Week1/note.txt'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("query manifest");
        assert!(mtime_ms >= 0, "expected hydrated mtime_ms >= 0, got {mtime_ms}");
        assert_eq!(size_bytes, bytes.len() as i64);

        // Verify `finish_with_vault_opener` skips vault opening for ClassroomPhoto blobs while
        // still enforcing Vault guards on Asset blobs.
        let photo_bytes = b"classroom-photo-no-vault-open";
        let photo_sha = compute_bytes_sha256(photo_bytes);
        let mut photo_stage = StagedBlobInstall::begin(
            vault.root(),
            "classroom_photos/photos/ph-lazy/img.jpg",
            &photo_sha,
            BlobInstallOptions::default(),
        )
        .expect("begin photo stage");
        photo_stage.write_chunk(photo_bytes).expect("write photo");
        let installed_photo = photo_stage
            .finish_with_vault_opener(|| -> Result<Vault, &'static str> {
                panic!("open_vault must not be invoked for ClassroomPhoto blobs")
            })
            .expect("finish photo without opening vault");
        assert_eq!(installed_photo.kind, BlobKind::ClassroomPhoto);
        assert!(!installed_photo.skipped_stale);
        assert_eq!(
            fs::read(&installed_photo.path).expect("read photo"),
            photo_bytes
        );
    }
}
