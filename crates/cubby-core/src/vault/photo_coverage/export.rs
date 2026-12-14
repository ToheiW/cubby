//! Export helpers for Classroom Photo Coverage.
//!
//! - [`Vault::copy_classroom_photos_into_folder`] (`copy_into`): copies a teacher's single-album
//!   parent selection into a destination folder, preserving original filenames with `-2`, `-3`
//!   collision suffixes and reporting any missing sources cleanly.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::vault::{Vault, VaultError};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CopyPhotosIntoFolderInput {
    pub photo_ids: Vec<String>,
    pub destination_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CopyPhotosIntoFolderResult {
    pub destination_dir: String,
    pub copied_count: usize,
    pub copied_paths: Vec<String>,
    pub missing_filenames: Vec<String>,
}

fn sanitize_export_filename(raw: &str) -> (String, Option<String>) {
    let leaf = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("photo");

    let cleaned: String = leaf
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.');
    if cleaned.is_empty() {
        return ("photo".to_string(), None);
    }

    let p = Path::new(cleaned);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("photo")
        .to_string();
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    (stem, ext)
}

fn next_available_destination_path(dest_dir: &Path, original_filename: &str) -> PathBuf {
    let (stem, ext) = sanitize_export_filename(original_filename);
    let make_name = |suffix: Option<usize>| match (suffix, &ext) {
        (None, Some(e)) => format!("{stem}.{e}"),
        (None, None) => stem.clone(),
        (Some(n), Some(e)) => format!("{stem}-{n}.{e}"),
        (Some(n), None) => format!("{stem}-{n}"),
    };

    let first = dest_dir.join(make_name(None));
    if !first.exists() {
        return first;
    }
    let mut counter = 2usize;
    loop {
        let candidate = dest_dir.join(make_name(Some(counter)));
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

impl Vault {
    /// Copies the selected **Classroom Photos** into `destination_dir` (`copy_into`), keeping
    /// original filenames with `-2`, `-3` collision suffixes and listing any missing source files.
    pub fn copy_classroom_photos_into_folder(
        &self,
        photo_ids: &[String],
        destination_dir: &Path,
    ) -> Result<CopyPhotosIntoFolderResult, VaultError> {
        if photo_ids.is_empty() {
            return Err(VaultError::Validation(
                "Select at least one photo to export.".to_string(),
            ));
        }

        if destination_dir.exists() && !destination_dir.is_dir() {
            return Err(VaultError::Validation(format!(
                "Export destination is not a folder: '{}'",
                destination_dir.display()
            )));
        }
        fs::create_dir_all(destination_dir)?;
        let canon_dest = fs::canonicalize(destination_dir)?;

        let mut copied_paths = Vec::new();
        let mut missing_filenames = Vec::new();

        for photo_id in photo_ids {
            let photo = self.get_classroom_photo(photo_id)?;
            let Some(source_path) = self.resolve_classroom_photo_path(&photo.id)? else {
                missing_filenames.push(photo.original_filename);
                continue;
            };
            let target_path = next_available_destination_path(&canon_dest, &photo.original_filename);
            fs::copy(&source_path, &target_path)?;
            copied_paths.push(target_path.to_string_lossy().into_owned());
        }

        Ok(CopyPhotosIntoFolderResult {
            destination_dir: canon_dest.to_string_lossy().into_owned(),
            copied_count: copied_paths.len(),
            copied_paths,
            missing_filenames,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        ImportClassroomPhotoBytesInput,
    };

    #[test]
    fn copy_into_preserves_original_filenames_adds_collision_suffixes_and_reports_missing() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let dest_dir = dir.path().join("ParentAlbumExport");
        fs::create_dir_all(&dest_dir).expect("mkdir dest");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                ..Default::default()
            })
            .expect("sem");
        let act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id,
                semester_id: sem.id,
                name: "Leaf Rubbings".to_string(),
                activity_date: "2026-10-12".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("act");

        // Pre-populate dest_dir with IMG_001.jpg to verify collision handling against existing files too
        fs::write(dest_dir.join("IMG_001.jpg"), b"existing-file").expect("write existing");

        let p1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "IMG_001.jpg".to_string(),
                bytes: b"photo-one".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p1");
        let p2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "IMG_001.jpg".to_string(),
                bytes: b"photo-two".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p2");
        let p3 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "group_shot.png".to_string(),
                bytes: b"photo-three".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p3");
        let p_missing = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "missing.jpg".to_string(),
                bytes: b"will-vanish".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p_missing");
        fs::remove_file(vault.classroom_photo_absolute_path(&p_missing)).expect("unlink missing");

        // Empty selection is rejected
        assert!(matches!(
            vault.copy_classroom_photos_into_folder(&[], &dest_dir),
            Err(VaultError::Validation(_))
        ));

        let result = vault
            .copy_classroom_photos_into_folder(
                &[
                    p1.id.clone(),
                    p2.id.clone(),
                    p3.id.clone(),
                    p_missing.id.clone(),
                ],
                &dest_dir,
            )
            .expect("copy_into");

        assert_eq!(result.copied_count, 3);
        assert_eq!(result.missing_filenames, vec!["missing.jpg".to_string()]);
        assert_eq!(fs::read(dest_dir.join("IMG_001.jpg")).unwrap(), b"existing-file");
        assert_eq!(fs::read(dest_dir.join("IMG_001-2.jpg")).unwrap(), b"photo-one");
        assert_eq!(fs::read(dest_dir.join("IMG_001-3.jpg")).unwrap(), b"photo-two");
        assert_eq!(fs::read(dest_dir.join("group_shot.png")).unwrap(), b"photo-three");
    }
}
