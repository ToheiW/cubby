//! Managed Classroom Hub media helpers under `<vault>/classroom_photos/` (`ADR-0002`, `ADR-0019`).
//!
//! Enforces strict isolation from curriculum **Assets** (`assets/`) and the **Inbox** (`inbox/`),
//! safe copy-and-verify staging with automatic rollback on database errors, and ADR-0019 deletion
//! hygiene:
//! - Routine deletes of `photos/`, `avatars/`, and `covers/` route through [`TrashAdapter`].
//! - Deletes of `enrolments/` face reference files permanently unlink on disk and never touch OS Trash.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::sync::{
    compute_file_sha256, validate_classroom_photo_relative_path, verify_ancestors_no_symlinks,
    ClassroomMediaKind, CLASSROOM_MEDIA_AVATARS_SUBDIR, CLASSROOM_MEDIA_COVERS_SUBDIR,
    CLASSROOM_MEDIA_ENROLMENTS_SUBDIR, CLASSROOM_MEDIA_PHOTOS_SUBDIR,
};
use crate::vault::{Vault, VaultError, VAULT_CLASSROOM_PHOTOS_DIRNAME};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassroomMediaTarget {
    /// `classroom_photos/photos/<photo_id>/<filename>`
    Photo { photo_id: String },
    /// `classroom_photos/avatars/<student_id>/<token>/<filename>`
    Avatar { student_id: String, token: String },
    /// `classroom_photos/covers/<activity_id>/<token>/<filename>`
    Cover { activity_id: String, token: String },
    /// `classroom_photos/enrolments/<face_ref_id>/<filename>`
    Enrolment { face_ref_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedClassroomMedia {
    pub kind: ClassroomMediaKind,
    /// Vault-relative path (`classroom_photos/<subspace>/...`).
    pub relative_path: String,
    /// Resolved canonical path on disk strictly inside `<vault>/classroom_photos/`.
    pub absolute_path: PathBuf,
    pub sha256: String,
    pub size_bytes: i64,
    pub original_filename: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassroomMediaDeleteSummary {
    pub trashed_count: usize,
    pub permanently_unlinked_count: usize,
}

fn validate_single_segment(label: &str, value: &str) -> Result<(), VaultError> {
    if value.is_empty()
        || value.trim().is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.contains('\0')
    {
        return Err(VaultError::Validation(format!(
            "Invalid classroom media {label}: '{value}'"
        )));
    }
    Ok(())
}

impl ClassroomMediaTarget {
    pub fn kind(&self) -> ClassroomMediaKind {
        match self {
            Self::Photo { .. } => ClassroomMediaKind::Photo,
            Self::Avatar { .. } => ClassroomMediaKind::Avatar,
            Self::Cover { .. } => ClassroomMediaKind::Cover,
            Self::Enrolment { .. } => ClassroomMediaKind::Enrolment,
        }
    }

    pub fn build_relative_path(&self, filename: &str) -> Result<String, VaultError> {
        validate_single_segment("filename", filename)?;
        let relative_path = match self {
            Self::Photo { photo_id } => {
                validate_single_segment("photo_id", photo_id)?;
                format!(
                    "{VAULT_CLASSROOM_PHOTOS_DIRNAME}/{CLASSROOM_MEDIA_PHOTOS_SUBDIR}/{photo_id}/{filename}"
                )
            }
            Self::Avatar { student_id, token } => {
                validate_single_segment("student_id", student_id)?;
                validate_single_segment("token", token)?;
                format!(
                    "{VAULT_CLASSROOM_PHOTOS_DIRNAME}/{CLASSROOM_MEDIA_AVATARS_SUBDIR}/{student_id}/{token}/{filename}"
                )
            }
            Self::Cover { activity_id, token } => {
                validate_single_segment("activity_id", activity_id)?;
                validate_single_segment("token", token)?;
                format!(
                    "{VAULT_CLASSROOM_PHOTOS_DIRNAME}/{CLASSROOM_MEDIA_COVERS_SUBDIR}/{activity_id}/{token}/{filename}"
                )
            }
            Self::Enrolment { face_ref_id } => {
                validate_single_segment("face_ref_id", face_ref_id)?;
                format!(
                    "{VAULT_CLASSROOM_PHOTOS_DIRNAME}/{CLASSROOM_MEDIA_ENROLMENTS_SUBDIR}/{face_ref_id}/{filename}"
                )
            }
        };
        let (validated_kind, _) = validate_classroom_photo_relative_path(&relative_path)?;
        if validated_kind != self.kind() {
            return Err(VaultError::Validation(format!(
                "Mismatched classroom media kind for '{relative_path}'"
            )));
        }
        Ok(relative_path)
    }
}

impl Vault {
    /// Safely copies `source_path` into the target `<vault>/classroom_photos/` subfolder, verifies
    /// the copied file size and computes its SHA-256 digest, runs `persist` to commit SQLite state,
    /// and automatically removes the copied file and empty subdirectories if `persist` fails.
    pub fn copy_and_verify_classroom_media_with_rollback<T, F>(
        &mut self,
        source_path: &Path,
        target: ClassroomMediaTarget,
        persist: F,
    ) -> Result<(ManagedClassroomMedia, T), VaultError>
    where
        F: FnOnce(&mut Vault, &ManagedClassroomMedia) -> Result<T, VaultError>,
    {
        let staged = self.stage_classroom_media_from_file(source_path, &target)?;
        match persist(self, &staged) {
            Ok(value) => Ok((staged, value)),
            Err(err) => {
                let _ = self.rollback_classroom_media(&staged.relative_path);
                Err(err)
            }
        }
    }

    /// Safely writes `bytes` into the target `<vault>/classroom_photos/` subfolder, verifies the
    /// written file size and computes its SHA-256 digest, runs `persist` to commit SQLite state,
    /// and automatically removes the written file and empty subdirectories if `persist` fails.
    pub fn write_and_verify_classroom_media_bytes_with_rollback<T, F>(
        &mut self,
        filename: &str,
        bytes: &[u8],
        target: ClassroomMediaTarget,
        persist: F,
    ) -> Result<(ManagedClassroomMedia, T), VaultError>
    where
        F: FnOnce(&mut Vault, &ManagedClassroomMedia) -> Result<T, VaultError>,
    {
        let staged = self.stage_classroom_media_from_bytes(filename, bytes, &target)?;
        match persist(self, &staged) {
            Ok(value) => Ok((staged, value)),
            Err(err) => {
                let _ = self.rollback_classroom_media(&staged.relative_path);
                Err(err)
            }
        }
    }

    pub fn copy_classroom_photo_with_rollback<T, F>(
        &mut self,
        photo_id: &str,
        source_path: &Path,
        persist: F,
    ) -> Result<(ManagedClassroomMedia, T), VaultError>
    where
        F: FnOnce(&mut Vault, &ManagedClassroomMedia) -> Result<T, VaultError>,
    {
        self.copy_and_verify_classroom_media_with_rollback(
            source_path,
            ClassroomMediaTarget::Photo {
                photo_id: photo_id.to_string(),
            },
            persist,
        )
    }

    pub fn copy_student_avatar_with_rollback<T, F>(
        &mut self,
        student_id: &str,
        source_path: &Path,
        persist: F,
    ) -> Result<(ManagedClassroomMedia, T), VaultError>
    where
        F: FnOnce(&mut Vault, &ManagedClassroomMedia) -> Result<T, VaultError>,
    {
        self.copy_and_verify_classroom_media_with_rollback(
            source_path,
            ClassroomMediaTarget::Avatar {
                student_id: student_id.to_string(),
                token: Uuid::new_v4().to_string(),
            },
            persist,
        )
    }

    pub fn copy_activity_cover_with_rollback<T, F>(
        &mut self,
        activity_id: &str,
        source_path: &Path,
        persist: F,
    ) -> Result<(ManagedClassroomMedia, T), VaultError>
    where
        F: FnOnce(&mut Vault, &ManagedClassroomMedia) -> Result<T, VaultError>,
    {
        self.copy_and_verify_classroom_media_with_rollback(
            source_path,
            ClassroomMediaTarget::Cover {
                activity_id: activity_id.to_string(),
                token: Uuid::new_v4().to_string(),
            },
            persist,
        )
    }

    pub fn copy_face_enrolment_with_rollback<T, F>(
        &mut self,
        face_ref_id: &str,
        source_path: &Path,
        persist: F,
    ) -> Result<(ManagedClassroomMedia, T), VaultError>
    where
        F: FnOnce(&mut Vault, &ManagedClassroomMedia) -> Result<T, VaultError>,
    {
        self.copy_and_verify_classroom_media_with_rollback(
            source_path,
            ClassroomMediaTarget::Enrolment {
                face_ref_id: face_ref_id.to_string(),
            },
            persist,
        )
    }

    /// Resolves a managed student avatar path strictly inside `<vault>/classroom_photos/avatars/`.
    /// Rejects `enrolments/`, `photos/`, `covers/`, path traversal, and symlinks (`ADR-0019`).
    /// Returns `Ok(None)` when the path is structurally valid under `avatars/` but the file is absent.
    pub fn resolve_classroom_avatar_path(
        &self,
        relative_path: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        let (media_kind, clean_rel) = validate_classroom_photo_relative_path(relative_path)?;
        if media_kind != ClassroomMediaKind::Avatar {
            return Err(VaultError::Validation(format!(
                "Refusing to serve non-avatar classroom media path: '{relative_path}'"
            )));
        }
        verify_ancestors_no_symlinks(&self.root, &clean_rel)?;

        let candidate = self.root.join(&clean_rel);
        let meta = match fs::symlink_metadata(&candidate) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(VaultError::Io(err)),
        };
        if meta.file_type().is_symlink() {
            return Err(VaultError::Validation(format!(
                "Refusing to serve symlink avatar path: '{relative_path}'"
            )));
        }
        if !meta.is_file() {
            return Ok(None);
        }

        let avatars_root = classroom_media_subspace_root(&self.root, ClassroomMediaKind::Avatar);
        let canon_root = fs::canonicalize(&avatars_root)?;
        let canon_file = fs::canonicalize(&candidate)?;
        if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
            return Err(VaultError::Validation(format!(
                "Avatar path escapes classroom_photos/avatars/: '{relative_path}'"
            )));
        }

        Ok(Some(canon_file))
    }

    /// Resolves the managed avatar file on disk for `student_id`, strictly bounded inside
    /// `<vault>/classroom_photos/avatars/` (never exposing `enrolments/`).
    pub fn resolve_student_avatar_path(
        &self,
        student_id: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        let student = self.get_student(student_id)?;
        let Some(relative_path) = student.avatar_relative_path else {
            return Ok(None);
        };
        self.resolve_classroom_avatar_path(&relative_path)
    }

    /// Resolves a managed Classroom Photo or Activity Cover file strictly inside
    /// `<vault>/classroom_photos/photos/` or `<vault>/classroom_photos/covers/`.
    /// Rejects `enrolments/`, `avatars/`, path traversal, and symlinks (`ADR-0019`).
    pub fn resolve_classroom_photo_media_path(
        &self,
        relative_path: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        let (media_kind, clean_rel) = validate_classroom_photo_relative_path(relative_path)?;
        if !matches!(
            media_kind,
            ClassroomMediaKind::Photo | ClassroomMediaKind::Cover
        ) {
            return Err(VaultError::Validation(format!(
                "Refusing to serve non-photo/cover classroom media path: '{relative_path}'"
            )));
        }
        verify_ancestors_no_symlinks(&self.root, &clean_rel)?;

        let candidate = self.root.join(&clean_rel);
        let meta = match fs::symlink_metadata(&candidate) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(VaultError::Io(err)),
        };
        if meta.file_type().is_symlink() {
            return Err(VaultError::Validation(format!(
                "Refusing to serve symlink classroom media path: '{relative_path}'"
            )));
        }
        if !meta.is_file() {
            return Ok(None);
        }

        let subspace_root = classroom_media_subspace_root(&self.root, media_kind);
        let canon_root = fs::canonicalize(&subspace_root)?;
        let canon_file = fs::canonicalize(&candidate)?;
        if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
            return Err(VaultError::Validation(format!(
                "Classroom media path escapes its subspace: '{relative_path}'"
            )));
        }

        Ok(Some(canon_file))
    }

    /// Resolves a managed Classroom Photo file on disk for `photo_id`, strictly inside
    /// `<vault>/classroom_photos/photos/`.
    pub fn resolve_classroom_photo_path(
        &self,
        photo_id: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        let photo = self.get_classroom_photo(photo_id)?;
        if photo.file_pruned {
            return Ok(None);
        }
        let (media_kind, _) = validate_classroom_photo_relative_path(&photo.relative_path)?;
        if media_kind != ClassroomMediaKind::Photo {
            return Err(VaultError::Validation(format!(
                "Classroom photo '{photo_id}' does not reside in classroom_photos/photos/."
            )));
        }
        self.resolve_classroom_photo_media_path(&photo.relative_path)
    }

    /// Resolves a managed Photo Activity cover file on disk for `activity_id`, strictly inside
    /// `<vault>/classroom_photos/covers/`.
    pub fn resolve_photo_activity_cover_path(
        &self,
        activity_id: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        let activity = self.get_photo_activity(activity_id)?;
        let Some(relative_path) = activity.cover_relative_path else {
            return Ok(None);
        };
        let (media_kind, _) = validate_classroom_photo_relative_path(&relative_path)?;
        if media_kind != ClassroomMediaKind::Cover {
            return Err(VaultError::Validation(format!(
                "Activity cover '{activity_id}' does not reside in classroom_photos/covers/."
            )));
        }
        self.resolve_classroom_photo_media_path(&relative_path)
    }

    /// Resolves a managed biometric enrolment image strictly inside
    /// `<vault>/classroom_photos/enrolments/` for explicit enrolment inspection or local
    /// CoreML embedding hydration (`ADR-0019`). Never used by general asset/avatar URLs.
    pub fn resolve_face_enrolment_path(
        &self,
        reference_id: &str,
    ) -> Result<Option<PathBuf>, VaultError> {
        let reference = self.get_face_reference(reference_id)?;
        let Some(relative_path) = reference.enrolment_relative_path else {
            return Ok(None);
        };
        let (media_kind, clean_rel) = validate_classroom_photo_relative_path(&relative_path)?;
        if media_kind != ClassroomMediaKind::Enrolment {
            return Err(VaultError::Validation(format!(
                "Face reference '{reference_id}' does not reside in classroom_photos/enrolments/."
            )));
        }
        verify_ancestors_no_symlinks(&self.root, &clean_rel)?;

        let candidate = self.root.join(&clean_rel);
        let meta = match fs::symlink_metadata(&candidate) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(VaultError::Io(err)),
        };
        if meta.file_type().is_symlink() {
            return Err(VaultError::Validation(format!(
                "Refusing to serve symlink face enrolment path: '{relative_path}'"
            )));
        }
        if !meta.is_file() {
            return Ok(None);
        }

        let enrol_root = classroom_media_subspace_root(&self.root, ClassroomMediaKind::Enrolment);
        let canon_root = fs::canonicalize(&enrol_root)?;
        let canon_file = fs::canonicalize(&candidate)?;
        if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
            return Err(VaultError::Validation(format!(
                "Face enrolment path escapes classroom_photos/enrolments/: '{relative_path}'"
            )));
        }

        Ok(Some(canon_file))
    }

    /// Removes a newly staged (uncommitted) classroom media file and prunes any empty parent
    /// directories strictly inside its `classroom_photos/<subspace>/` root.
    pub fn rollback_classroom_media(&self, relative_path: &str) -> Result<(), VaultError> {
        let (media_kind, clean_rel) = validate_classroom_photo_relative_path(relative_path)?;
        verify_ancestors_no_symlinks(&self.root, &clean_rel)?;
        let full_path = self.root.join(&clean_rel);
        if let Ok(meta) = fs::symlink_metadata(&full_path) {
            if meta.is_file() && !meta.file_type().is_symlink() {
                let classroom_root = self.classroom_photos_dir();
                if let (Ok(canon_root), Ok(canon_full)) =
                    (fs::canonicalize(&classroom_root), fs::canonicalize(&full_path))
                {
                    if canon_full.starts_with(&canon_root) && canon_full != canon_root {
                        let _ = fs::remove_file(&canon_full);
                    }
                }
            }
        }
        if let Some(parent) = full_path.parent() {
            prune_empty_classroom_media_dirs(&self.root, media_kind, parent);
        }
        Ok(())
    }

    /// Deletes a managed classroom media file following `ADR-0019` deletion hygiene:
    /// - `photos/`, `avatars/`, and `covers/` route through [`TrashAdapter`] (reversible Trash).
    /// - `enrolments/` are permanently unlinked via `fs::remove_file` and never touch Trash.
    ///
    /// Returns `Ok(true)` if an existing file was removed, or `Ok(false)` if already absent.
    pub fn delete_managed_classroom_media(&self, relative_path: &str) -> Result<bool, VaultError> {
        let summary = self.delete_managed_classroom_media_batch(&[relative_path.to_string()])?;
        Ok(summary.trashed_count + summary.permanently_unlinked_count > 0)
    }

    /// Batch variant of [`Vault::delete_managed_classroom_media`].
    pub fn delete_managed_classroom_media_batch(
        &self,
        relative_paths: &[String],
    ) -> Result<ClassroomMediaDeleteSummary, VaultError> {
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut trash_targets: Vec<(ClassroomMediaKind, PathBuf, Option<PathBuf>)> = Vec::new();
        let mut unlink_targets: Vec<(ClassroomMediaKind, PathBuf, Option<PathBuf>)> = Vec::new();

        for rel in relative_paths {
            let (media_kind, clean_rel) = validate_classroom_photo_relative_path(rel)?;
            verify_ancestors_no_symlinks(&self.root, &clean_rel)?;

            let candidate = self.root.join(&clean_rel);
            let Ok(leaf_meta) = fs::symlink_metadata(&candidate) else {
                continue;
            };
            if leaf_meta.file_type().is_symlink() {
                return Err(VaultError::Validation(format!(
                    "Refusing to delete symlink inside classroom_photos/: '{rel}'"
                )));
            }
            if !leaf_meta.is_file() {
                continue;
            }

            let classroom_root = self.classroom_photos_dir();
            let canon_root = fs::canonicalize(&classroom_root)?;
            let canon_file = fs::canonicalize(&candidate)?;
            if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
                return Err(VaultError::Validation(format!(
                    "Classroom media path escapes classroom_photos/: '{rel}'"
                )));
            }

            if !seen.insert(canon_file.clone()) {
                continue;
            }
            let parent_dir = canon_file.parent().map(Path::to_path_buf);
            match media_kind {
                ClassroomMediaKind::Photo
                | ClassroomMediaKind::Avatar
                | ClassroomMediaKind::Cover => {
                    trash_targets.push((media_kind, canon_file, parent_dir));
                }
                ClassroomMediaKind::Enrolment => {
                    unlink_targets.push((media_kind, canon_file, parent_dir));
                }
            }
        }

        let mut summary = ClassroomMediaDeleteSummary::default();

        // Always permanently unlink biometric enrolment files BEFORE calling `trash_paths` on
        // routine media so a Trash error cannot prevent biometric file deletion (`ADR-0019`).
        for (kind, path, parent) in unlink_targets {
            match fs::remove_file(&path) {
                Ok(()) => summary.permanently_unlinked_count += 1,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(VaultError::Io(err)),
            }
            if let Some(dir) = parent {
                prune_empty_classroom_media_dirs(&self.root, kind, &dir);
            }
        }

        if !trash_targets.is_empty() {
            let paths: Vec<PathBuf> = trash_targets.iter().map(|(_, p, _)| p.clone()).collect();
            self.trash.trash_paths(&paths)?;
            summary.trashed_count = paths.len();
            for (kind, _, parent) in trash_targets {
                if let Some(dir) = parent {
                    prune_empty_classroom_media_dirs(&self.root, kind, &dir);
                }
            }
        }

        Ok(summary)
    }

    fn prepare_classroom_media_dest(
        &self,
        target: &ClassroomMediaTarget,
        filename: &str,
    ) -> Result<(String, ClassroomMediaKind, PathBuf), VaultError> {
        let relative_path = target.build_relative_path(filename)?;
        let (media_kind, clean_rel) = validate_classroom_photo_relative_path(&relative_path)?;
        verify_ancestors_no_symlinks(&self.root, &clean_rel)?;

        let classroom_root = self.classroom_photos_dir();
        fs::create_dir_all(&classroom_root)?;
        let dest_path = self.root.join(&clean_rel);
        let parent_dir = dest_path.parent().ok_or_else(|| {
            VaultError::Validation(format!(
                "Invalid classroom media destination path: '{relative_path}'"
            ))
        })?;
        fs::create_dir_all(parent_dir)?;

        let canon_root = fs::canonicalize(&classroom_root)?;
        let canon_parent = fs::canonicalize(parent_dir)?;
        if !canon_parent.starts_with(&canon_root) || canon_parent == canon_root {
            return Err(VaultError::Validation(format!(
                "Classroom media destination escapes classroom_photos/: '{relative_path}'"
            )));
        }

        let canonical_dest = canon_parent.join(filename);
        if let Ok(meta) = fs::symlink_metadata(&canonical_dest) {
            if meta.file_type().is_symlink() {
                return Err(VaultError::Validation(format!(
                    "Refusing to overwrite symlink at classroom media path: '{relative_path}'"
                )));
            }
        }

        Ok((relative_path, media_kind, canonical_dest))
    }

    fn stage_classroom_media_from_file(
        &self,
        source_path: &Path,
        target: &ClassroomMediaTarget,
    ) -> Result<ManagedClassroomMedia, VaultError> {
        let source_meta = fs::metadata(source_path)
            .map_err(|_| VaultError::InvalidSourceFile(source_path.to_path_buf()))?;
        if !source_meta.is_file() {
            return Err(VaultError::InvalidSourceFile(source_path.to_path_buf()));
        }
        let expected_source_size = source_meta.len();
        let original_filename = source_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.trim().is_empty())
            .ok_or_else(|| VaultError::InvalidSourceFile(source_path.to_path_buf()))?
            .to_string();

        let (relative_path, media_kind, dest_path) =
            self.prepare_classroom_media_dest(target, &original_filename)?;
        if let (Ok(canon_src), Ok(canon_dst)) =
            (fs::canonicalize(source_path), fs::canonicalize(&dest_path))
        {
            if canon_src == canon_dst {
                return Err(VaultError::Validation(format!(
                    "Refusing to copy classroom media onto itself: '{}'",
                    source_path.display()
                )));
            }
        }
        let cleanup = |path: &Path| {
            let _ = fs::remove_file(path);
            if let Some(parent) = path.parent() {
                prune_empty_classroom_media_dirs(&self.root, media_kind, parent);
            }
        };

        if let Err(err) = fs::copy(source_path, &dest_path) {
            cleanup(&dest_path);
            return Err(VaultError::Io(err));
        }

        let size_bytes = match fs::metadata(&dest_path) {
            Ok(meta) if meta.is_file() && meta.len() == expected_source_size => meta.len() as i64,
            Ok(_) => {
                cleanup(&dest_path);
                return Err(VaultError::Io(std::io::Error::other(
                    "Copied classroom media size verification failed",
                )));
            }
            Err(err) => {
                cleanup(&dest_path);
                return Err(VaultError::Io(err));
            }
        };

        let sha256 = match compute_file_sha256(&dest_path) {
            Ok(digest) => digest,
            Err(err) => {
                cleanup(&dest_path);
                return Err(VaultError::Io(err));
            }
        };

        Ok(ManagedClassroomMedia {
            kind: media_kind,
            relative_path,
            absolute_path: dest_path,
            sha256,
            size_bytes,
            original_filename,
        })
    }

    fn stage_classroom_media_from_bytes(
        &self,
        filename: &str,
        bytes: &[u8],
        target: &ClassroomMediaTarget,
    ) -> Result<ManagedClassroomMedia, VaultError> {
        let (relative_path, media_kind, dest_path) =
            self.prepare_classroom_media_dest(target, filename)?;
        let cleanup = |path: &Path| {
            let _ = fs::remove_file(path);
            if let Some(parent) = path.parent() {
                prune_empty_classroom_media_dirs(&self.root, media_kind, parent);
            }
        };

        let write_res = (|| -> Result<(), std::io::Error> {
            let mut file = File::create(&dest_path)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_res {
            cleanup(&dest_path);
            return Err(VaultError::Io(err));
        }

        let expected_size = bytes.len() as u64;
        let size_bytes = match fs::metadata(&dest_path) {
            Ok(meta) if meta.is_file() && meta.len() == expected_size => meta.len() as i64,
            Ok(_) => {
                cleanup(&dest_path);
                return Err(VaultError::Io(std::io::Error::other(
                    "Written classroom media size verification failed",
                )));
            }
            Err(err) => {
                cleanup(&dest_path);
                return Err(VaultError::Io(err));
            }
        };

        let sha256 = match compute_file_sha256(&dest_path) {
            Ok(digest) => digest,
            Err(err) => {
                cleanup(&dest_path);
                return Err(VaultError::Io(err));
            }
        };

        Ok(ManagedClassroomMedia {
            kind: media_kind,
            relative_path,
            absolute_path: dest_path,
            sha256,
            size_bytes,
            original_filename: filename.to_string(),
        })
    }
}

pub(in crate::vault) fn classroom_media_subspace_root(
    vault_root: &Path,
    kind: ClassroomMediaKind,
) -> PathBuf {
    let subdir = match kind {
        ClassroomMediaKind::Photo => CLASSROOM_MEDIA_PHOTOS_SUBDIR,
        ClassroomMediaKind::Avatar => CLASSROOM_MEDIA_AVATARS_SUBDIR,
        ClassroomMediaKind::Cover => CLASSROOM_MEDIA_COVERS_SUBDIR,
        ClassroomMediaKind::Enrolment => CLASSROOM_MEDIA_ENROLMENTS_SUBDIR,
    };
    vault_root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME).join(subdir)
}

/// Prunes empty subdirectories strictly inside `<vault>/classroom_photos/<subspace>/`
/// (e.g. `<photo_id>/`, `<face_ref_id>/`, or `<token>/` followed by `<student_id>/` or
/// `<activity_id>/`), stopping before removing the subspace root itself.
pub(in crate::vault) fn prune_empty_classroom_media_dirs(
    vault_root: &Path,
    kind: ClassroomMediaKind,
    start_dir: &Path,
) {
    let subspace_root = classroom_media_subspace_root(vault_root, kind);
    let Ok(canon_subspace) = fs::canonicalize(&subspace_root) else {
        return;
    };
    let mut current = start_dir.to_path_buf();
    for _ in 0..3 {
        let Ok(canon_dir) = fs::canonicalize(&current) else {
            break;
        };
        if canon_dir == canon_subspace || !canon_dir.starts_with(&canon_subspace) {
            break;
        }
        let is_empty = fs::read_dir(&canon_dir)
            .ok()
            .is_some_and(|mut entries| entries.next().is_none());
        if !is_empty {
            break;
        }
        if fs::remove_dir(&canon_dir).is_err() {
            break;
        }
        match canon_dir.parent() {
            Some(parent) => current = parent.to_path_buf(),
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{compute_bytes_sha256, VAULT_ASSETS_DIRNAME, VAULT_INBOX_DIRNAME};

    #[test]
    fn copy_and_verify_stages_all_four_classroom_media_types_and_rolls_back_on_db_error() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let src_dir = dir.path().join("Sources");
        fs::create_dir_all(&src_dir).expect("mkdir sources");

        let photo_src = src_dir.join("field_trip.jpg");
        let avatar_src = src_dir.join("mia avatar.png");
        let cover_src = src_dir.join("autumn cover.webp");
        let enrol_src = src_dir.join("crop_face.jpg");

        fs::write(&photo_src, b"photo-bytes-001").expect("write photo");
        fs::write(&avatar_src, b"avatar-bytes-002").expect("write avatar");
        fs::write(&cover_src, b"cover-bytes-003").expect("write cover");
        fs::write(&enrol_src, b"enrol-bytes-004").expect("write enrol");

        let mut vault = Vault::create(&vault_root).expect("create vault");

        // 1. All 4 managed media types copy & SHA-256 verify cleanly under classroom_photos/
        let (photo_media, ()) = vault
            .copy_classroom_photo_with_rollback("ph-1", &photo_src, |_v, media| {
                assert_eq!(media.kind, ClassroomMediaKind::Photo);
                assert_eq!(
                    media.relative_path,
                    "classroom_photos/photos/ph-1/field_trip.jpg"
                );
                assert_eq!(media.sha256, compute_bytes_sha256(b"photo-bytes-001"));
                assert_eq!(media.size_bytes, b"photo-bytes-001".len() as i64);
                Ok(())
            })
            .expect("copy photo");
        assert!(photo_media.absolute_path.is_file());

        let (avatar_media, ()) = vault
            .copy_student_avatar_with_rollback("stu-1", &avatar_src, |_v, media| {
                assert_eq!(media.kind, ClassroomMediaKind::Avatar);
                assert!(media
                    .relative_path
                    .starts_with("classroom_photos/avatars/stu-1/"));
                assert!(media.relative_path.ends_with("/mia avatar.png"));
                assert_eq!(media.sha256, compute_bytes_sha256(b"avatar-bytes-002"));
                Ok(())
            })
            .expect("copy avatar");
        assert!(avatar_media.absolute_path.is_file());

        let (cover_media, ()) = vault
            .copy_activity_cover_with_rollback("act-1", &cover_src, |_v, media| {
                assert_eq!(media.kind, ClassroomMediaKind::Cover);
                assert!(media
                    .relative_path
                    .starts_with("classroom_photos/covers/act-1/"));
                assert!(media.relative_path.ends_with("/autumn cover.webp"));
                assert_eq!(media.sha256, compute_bytes_sha256(b"cover-bytes-003"));
                Ok(())
            })
            .expect("copy cover");
        assert!(cover_media.absolute_path.is_file());

        let (enrol_media, ()) = vault
            .copy_face_enrolment_with_rollback("fr-1", &enrol_src, |_v, media| {
                assert_eq!(media.kind, ClassroomMediaKind::Enrolment);
                assert_eq!(
                    media.relative_path,
                    "classroom_photos/enrolments/fr-1/crop_face.jpg"
                );
                assert_eq!(media.sha256, compute_bytes_sha256(b"enrol-bytes-004"));
                Ok(())
            })
            .expect("copy enrol");
        assert!(enrol_media.absolute_path.is_file());

        // Isolation: zero files written into `assets/` or `inbox/`.
        assert!(fs::read_dir(vault_root.join(VAULT_ASSETS_DIRNAME))
            .unwrap()
            .next()
            .is_none());
        assert!(fs::read_dir(vault_root.join(VAULT_INBOX_DIRNAME))
            .unwrap()
            .next()
            .is_none());

        // 2. DB error in persist closure rolls back copied file AND empty created directories,
        //    while preserving any pre-existing sibling token directory for avatars!
        let mut staged_fail_path = None;
        let db_err = vault.copy_student_avatar_with_rollback("stu-1", &avatar_src, |v, media| {
            staged_fail_path = Some(media.absolute_path.clone());
            // Trigger a real SQLite FK error (referencing non-existent class_id).
            v.conn().execute(
                "INSERT INTO students (id, class_id, full_name, short_name, aliases_json, avatar_color, active, face_consent, created_at, updated_at)
                 VALUES ('bad-stu', 'missing-class', 'Bad', 'Bad', '[]', 'blue', 1, 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
                [],
            )?;
            Ok(())
        });
        assert!(db_err.is_err(), "DB error must propagate");
        let failed_file = staged_fail_path.expect("staged path captured");
        assert!(
            !failed_file.exists(),
            "copied file must be removed on DB rollback"
        );
        assert!(
            !failed_file.parent().unwrap().exists(),
            "empty token dir must be pruned on DB rollback"
        );
        // Existing sibling avatar token for stu-1 MUST remain untouched!
        assert!(
            avatar_media.absolute_path.is_file(),
            "pre-existing sibling avatar must remain untouched"
        );

        // Also test rollback on a brand-new student ID removes both `<token>/` and `<student_id>/`.
        let mut new_stu_failed_file = None;
        let err2 = vault.copy_student_avatar_with_rollback("stu-rollback", &avatar_src, |_v, m| {
            new_stu_failed_file = Some(m.absolute_path.clone());
            Err::<(), VaultError>(VaultError::Validation("simulated db failure".to_string()))
        });
        assert!(err2.is_err());
        assert!(!new_stu_failed_file.unwrap().exists());
        assert!(!vault_root
            .join(VAULT_CLASSROOM_PHOTOS_DIRNAME)
            .join(CLASSROOM_MEDIA_AVATARS_SUBDIR)
            .join("stu-rollback")
            .exists());
    }

    #[test]
    fn deletion_hygiene_routes_photos_avatars_covers_to_trash_and_permanently_unlinks_enrolments() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let trash = Arc::new(FakeTrashAdapter::default());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        let (photo, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "p.jpg",
                b"photo-bytes",
                ClassroomMediaTarget::Photo {
                    photo_id: "p1".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage photo");
        let (avatar, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "a.png",
                b"avatar-bytes",
                ClassroomMediaTarget::Avatar {
                    student_id: "s1".to_string(),
                    token: "t1".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage avatar");
        let (cover, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "c.webp",
                b"cover-bytes",
                ClassroomMediaTarget::Cover {
                    activity_id: "act1".to_string(),
                    token: "t2".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage cover");
        let (enrol, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "face.jpg",
                b"enrol-bytes",
                ClassroomMediaTarget::Enrolment {
                    face_ref_id: "fr1".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage enrol");

        // Deleting an enrolment file MUST permanently unlink and NEVER touch TrashAdapter!
        let removed_enrol = vault
            .delete_managed_classroom_media(&enrol.relative_path)
            .expect("delete enrolment");
        assert!(removed_enrol);
        assert!(!enrol.absolute_path.exists());
        assert!(!enrol.absolute_path.parent().unwrap().exists());
        assert!(
            trash.trashed_paths().is_empty(),
            "enrolment face delete must NEVER touch TrashAdapter"
        );

        // Batch delete of routine photo, avatar, cover routes ALL THREE through TrashAdapter.
        let summary = vault
            .delete_managed_classroom_media_batch(&[
                photo.relative_path.clone(),
                avatar.relative_path.clone(),
                cover.relative_path.clone(),
            ])
            .expect("batch delete routine media");
        assert_eq!(summary.trashed_count, 3);
        assert_eq!(summary.permanently_unlinked_count, 0);

        let trashed = trash.trashed_paths();
        assert_eq!(trashed.len(), 3);
        assert!(trashed.iter().any(|p| p.ends_with("p.jpg")));
        assert!(trashed.iter().any(|p| p.ends_with("a.png")));
        assert!(trashed.iter().any(|p| p.ends_with("c.webp")));
        assert!(!photo.absolute_path.exists());
        assert!(!avatar.absolute_path.exists());
        assert!(!cover.absolute_path.exists());
        // Empty nested directories pruned, while subspace roots remain intact.
        assert!(!vault_root.join("classroom_photos/photos/p1").exists());
        assert!(!vault_root.join("classroom_photos/avatars/s1").exists());
        assert!(!vault_root.join("classroom_photos/covers/act1").exists());
        assert!(vault_root.join("classroom_photos").is_dir());

        // Symlinked leaf inside classroom_photos/ must be refused on delete.
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside_secret = dir.path().join("outside.txt");
            fs::write(&outside_secret, b"do not touch").expect("write outside");
            let sym_dir = vault_root.join("classroom_photos/photos/p-sym");
            fs::create_dir_all(&sym_dir).expect("mkdir p-sym");
            symlink(&outside_secret, sym_dir.join("evil.jpg")).expect("symlink");

            let sym_res = vault.delete_managed_classroom_media("classroom_photos/photos/p-sym/evil.jpg");
            assert!(sym_res.is_err(), "symlinked leaf must be rejected on delete");
            assert!(outside_secret.is_file(), "outside file must never be trashed");
        }
    }

    #[test]
    fn mixed_delete_unlinks_enrolment_before_trash_error_and_guards_self_copy() {
        use crate::vault::trash::{TrashAdapter, TrashError};

        struct FailingTrash;
        impl TrashAdapter for FailingTrash {
            fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
                Err(TrashError::Failed {
                    path: paths.first().cloned().unwrap_or_default(),
                    message: "simulated trash error".to_string(),
                })
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let vault_root = dir.path().join("vault");
        let mut vault = Vault::create(&vault_root)
            .expect("create")
            .with_trash_adapter(Arc::new(FailingTrash));

        let (photo, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "p.jpg",
                b"photo-bytes",
                ClassroomMediaTarget::Photo {
                    photo_id: "p-mix".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage photo");
        let (enrol, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "e.jpg",
                b"enrol-bytes",
                ClassroomMediaTarget::Enrolment {
                    face_ref_id: "e-mix".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage enrol");

        // Spec #18: self-copy onto the same managed destination must be rejected.
        let self_copy = vault.stage_classroom_media_from_file(
            &photo.absolute_path,
            &ClassroomMediaTarget::Photo {
                photo_id: "p-mix".to_string(),
            },
        );
        assert!(matches!(self_copy, Err(VaultError::Validation(_))));

        // Spec #12: even when TrashAdapter errors on routine media, biometric enrolment file
        // MUST already have been permanently unlinked.
        let res = vault.delete_managed_classroom_media_batch(&[
            photo.relative_path.clone(),
            enrol.relative_path.clone(),
        ]);
        assert!(res.is_err(), "trash error should still propagate");
        assert!(
            !enrol.absolute_path.exists(),
            "enrolment file must be permanently unlinked even if TrashAdapter fails"
        );
    }

    #[test]
    fn photo_media_path_resolver_serves_photos_and_covers_only_and_rejects_enrolments() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MediaResolveVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let (photo, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "art.jpg",
                b"photo-bytes",
                ClassroomMediaTarget::Photo {
                    photo_id: "ph-1".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage photo");
        let (cover, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "cover.png",
                b"cover-bytes",
                ClassroomMediaTarget::Cover {
                    activity_id: "act-1".to_string(),
                    token: "tok-1".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage cover");
        let (avatar, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "av.png",
                b"avatar-bytes",
                ClassroomMediaTarget::Avatar {
                    student_id: "s-1".to_string(),
                    token: "tok-2".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage avatar");
        let (enrol, ()) = vault
            .write_and_verify_classroom_media_bytes_with_rollback(
                "face.jpg",
                b"enrol-bytes",
                ClassroomMediaTarget::Enrolment {
                    face_ref_id: "fr-1".to_string(),
                },
                |_v, _| Ok(()),
            )
            .expect("stage enrol");

        let resolved_photo = vault
            .resolve_classroom_photo_media_path(&photo.relative_path)
            .expect("resolve photo")
            .expect("some photo");
        assert_eq!(resolved_photo, fs::canonicalize(&photo.absolute_path).unwrap());

        let resolved_cover = vault
            .resolve_classroom_photo_media_path(&cover.relative_path)
            .expect("resolve cover")
            .expect("some cover");
        assert_eq!(resolved_cover, fs::canonicalize(&cover.absolute_path).unwrap());

        // Missing file inside photos/ returns Ok(None)
        assert_eq!(
            vault
                .resolve_classroom_photo_media_path("classroom_photos/photos/missing/a.jpg")
                .expect("missing photo ok none"),
            None
        );

        // Enrolments, avatars, and traversal MUST be rejected
        assert!(vault.resolve_classroom_photo_media_path(&enrol.relative_path).is_err());
        assert!(vault.resolve_classroom_photo_media_path(&avatar.relative_path).is_err());
        assert!(vault
            .resolve_classroom_photo_media_path("classroom_photos/photos/../enrolments/fr-1/face.jpg")
            .is_err());
    }
}
