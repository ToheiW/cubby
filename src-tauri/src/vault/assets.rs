use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::db::{Asset, CreateAssetInput, LessonDetail};
use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportAssetsResult {
    pub assets: Vec<Asset>,
    pub verified_original_paths: Vec<String>,
}

pub(crate) fn split_filename(filename: &str) -> (&str, Option<&str>) {
    if let Some(dot_idx) = filename.rfind('.') {
        if dot_idx > 0 && dot_idx + 1 < filename.len() {
            return (&filename[..dot_idx], Some(&filename[dot_idx + 1..]));
        }
    }
    (filename, None)
}

fn resolve_unique_filename(
    target_dir: &Path,
    original_filename: &str,
    used_lower: &mut HashSet<String>,
) -> String {
    let (stem, ext) = split_filename(original_filename);

    let mut attempt: usize = 1;
    loop {
        let candidate = if attempt == 1 {
            original_filename.to_string()
        } else {
            match ext {
                Some(extension) => format!("{stem} ({attempt}).{extension}"),
                None => format!("{stem} ({attempt})"),
            }
        };

        let lower = candidate.to_lowercase();
        if !used_lower.contains(&lower) && !target_dir.join(&candidate).exists() {
            used_lower.insert(lower);
            return candidate;
        }
        attempt += 1;
    }
}

fn detect_mime_and_kind(filename: &str) -> (&'static str, &'static str) {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());

    match ext.as_deref() {
        Some("png") => ("image/png", "image"),
        Some("jpg" | "jpeg") => ("image/jpeg", "image"),
        Some("gif") => ("image/gif", "image"),
        Some("webp") => ("image/webp", "image"),
        Some("svg") => ("image/svg+xml", "image"),
        Some("bmp") => ("image/bmp", "image"),
        Some("heic") => ("image/heic", "image"),
        Some("tif" | "tiff") => ("image/tiff", "image"),
        Some("avif") => ("image/avif", "image"),
        Some("pdf") => ("application/pdf", "pdf"),
        Some("mp3") => ("audio/mpeg", "audio"),
        Some("wav") => ("audio/wav", "audio"),
        Some("m4a") => ("audio/mp4", "audio"),
        Some("aac") => ("audio/aac", "audio"),
        Some("ogg") => ("audio/ogg", "audio"),
        Some("flac") => ("audio/flac", "audio"),
        Some("aif" | "aiff") => ("audio/aiff", "audio"),
        Some("opus") => ("audio/opus", "audio"),
        Some("txt") => ("text/plain", "other"),
        Some("md" | "markdown") => ("text/markdown", "other"),
        Some("csv") => ("text/csv", "other"),
        Some("doc") => ("application/msword", "other"),
        Some("docx") => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "other",
        ),
        Some("xls") => ("application/vnd.ms-excel", "other"),
        Some("xlsx") => (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "other",
        ),
        Some("ppt") => ("application/vnd.ms-powerpoint", "other"),
        Some("pptx") => (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "other",
        ),
        Some("rtf") => ("application/rtf", "other"),
        Some("zip") => ("application/zip", "other"),
        _ => ("application/octet-stream", "other"),
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl Vault {
    pub(crate) fn hydrate_asset(&self, asset: &mut Asset) {
        let full_path = self.root.join(&asset.relative_path);
        match fs::metadata(&full_path) {
            Ok(meta) if meta.is_file() => {
                asset.is_missing = false;
                let disk_size = meta.len() as i64;
                if disk_size != asset.size_bytes {
                    asset.size_bytes = disk_size;
                    let _ = self.db.update_asset_size(&asset.id, disk_size);
                }
            }
            _ => {
                asset.is_missing = true;
            }
        }
    }

    pub(crate) fn hydrate_lesson_assets(
        &self,
        mut detail: LessonDetail,
    ) -> Result<LessonDetail, VaultError> {
        for asset in &mut detail.assets {
            self.hydrate_asset(asset);
        }
        if let Some(ref mut cover) = detail.summary.cover_asset {
            if let Some(hydrated) = detail.assets.iter().find(|a| a.id == cover.id) {
                *cover = hydrated.clone();
            } else {
                self.hydrate_asset(cover);
            }
        }
        Ok(detail)
    }

    pub fn import_assets(
        &self,
        lesson_id: &str,
        source_paths: &[PathBuf],
    ) -> Result<ImportAssetsResult, VaultError> {
        // Verify Lesson exists before touching disk
        let _ = self.db.get_lesson(lesson_id)?;

        if source_paths.is_empty() {
            return Ok(ImportAssetsResult {
                assets: Vec::new(),
                verified_original_paths: Vec::new(),
            });
        }

        // Validate all source files upfront before creating directories or copying
        for source_path in source_paths {
            if !source_path.is_file() {
                return Err(VaultError::InvalidSourceFile(source_path.clone()));
            }
        }

        let lesson_dir = self.lesson_assets_dir(lesson_id);
        fs::create_dir_all(&lesson_dir)?;

        let mut used_lower: HashSet<String> = self
            .db
            .list_lesson_assets(lesson_id)?
            .into_iter()
            .map(|a| a.filename.to_lowercase())
            .collect();

        let mut created_assets = Vec::with_capacity(source_paths.len());
        let mut verified_originals = Vec::with_capacity(source_paths.len());

        for source_path in source_paths {
            let original_filename = source_path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.trim().is_empty())
                .ok_or_else(|| VaultError::InvalidSourceFile(source_path.clone()))?;

            let final_filename =
                resolve_unique_filename(&lesson_dir, original_filename, &mut used_lower);
            let target_path = lesson_dir.join(&final_filename);

            fs::copy(source_path, &target_path)?;

            let size_bytes = match fs::metadata(&target_path) {
                Ok(meta) => meta.len() as i64,
                Err(err) => {
                    let _ = fs::remove_file(&target_path);
                    return Err(VaultError::Io(err));
                }
            };

            let (mime_type, kind) = detect_mime_and_kind(&final_filename);
            let relative_path = format!("{VAULT_ASSETS_DIRNAME}/{lesson_id}/{final_filename}");

            let asset = match self.db.insert_asset(CreateAssetInput {
                lesson_id: lesson_id.to_string(),
                filename: final_filename,
                relative_path,
                mime_type: mime_type.to_string(),
                kind: kind.to_string(),
                size_bytes,
            }) {
                Ok(asset) => asset,
                Err(err) => {
                    // Roll back the copied file if DB write fails
                    let _ = fs::remove_file(&target_path);
                    return Err(VaultError::Db(err));
                }
            };

            let normalized_source = normalize_path(source_path);
            if !normalized_source.starts_with(&self.root) {
                if let Ok(mut guard) = self.verified_import_originals.lock() {
                    guard.insert(normalized_source.clone());
                }
                verified_originals.push(normalized_source.to_string_lossy().into_owned());
            }

            created_assets.push(asset);
        }

        Ok(ImportAssetsResult {
            assets: created_assets,
            verified_original_paths: verified_originals,
        })
    }

    pub fn trash_original_files(&self, paths: &[PathBuf]) -> Result<usize, VaultError> {
        let mut trashed_count = 0usize;

        for raw_path in paths {
            let normalized = normalize_path(raw_path);

            // Never allow trashing anything inside the Vault via this command
            if normalized.starts_with(&self.root) {
                return Err(VaultError::UnverifiedTrashPath(raw_path.clone()));
            }

            let is_verified = {
                let guard = self
                    .verified_import_originals
                    .lock()
                    .expect("verified originals mutex");
                guard.contains(&normalized) || guard.contains(raw_path)
            };

            if !is_verified {
                return Err(VaultError::UnverifiedTrashPath(raw_path.clone()));
            }

            if normalized.exists() {
                self.trash.trash_path(&normalized)?;
                trashed_count += 1;
            }

            if let Ok(mut guard) = self.verified_import_originals.lock() {
                guard.remove(&normalized);
                guard.remove(raw_path);
            }
        }

        Ok(trashed_count)
    }

    pub fn delete_asset(&self, asset_id: &str) -> Result<Asset, VaultError> {
        let existing = self.db.get_asset(asset_id)?;
        let full_path = self.root.join(&existing.relative_path);

        if full_path.exists() {
            self.trash.trash_path(&full_path)?;
        }

        let deleted = self.db.delete_asset(asset_id)?;
        Ok(deleted)
    }

    pub fn resolve_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        let existing = self.db.get_asset(asset_id)?;
        let full_path = self.root.join(&existing.relative_path);
        if !full_path.is_file() {
            return Err(VaultError::AssetFileMissing(full_path));
        }
        Ok(full_path)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::db::CreateLessonInput;
    use crate::vault::trash::FakeTrashAdapter;

    #[test]
    fn imports_files_into_lesson_folder_detects_kind_and_size_and_renames_collisions() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("AssetVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");

        let pdf_src = source_dir.join("worksheet.pdf");
        let png_src = source_dir.join("flashcard.PNG");
        let mp3_src = source_dir.join("song.mp3");
        let doc_src = source_dir.join("template.docx");
        fs::write(&pdf_src, b"%PDF-1.4 v1").expect("write pdf");
        fs::write(&png_src, b"png-image-bytes").expect("write png");
        fs::write(&mp3_src, b"id3-audio-bytes-123").expect("write mp3");
        fs::write(&doc_src, b"docx-bytes").expect("write doc");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Listening Walk".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let first = vault
            .import_assets(
                &lesson.summary.id,
                &[
                    pdf_src.clone(),
                    png_src.clone(),
                    mp3_src.clone(),
                    doc_src.clone(),
                ],
            )
            .expect("import first batch");

        assert_eq!(first.assets.len(), 4);
        assert_eq!(first.verified_original_paths.len(), 4);

        assert_eq!(first.assets[0].filename, "worksheet.pdf");
        assert_eq!(first.assets[0].kind, "pdf");
        assert_eq!(first.assets[0].mime_type, "application/pdf");
        assert_eq!(first.assets[0].size_bytes, 11);

        assert_eq!(first.assets[1].filename, "flashcard.PNG");
        assert_eq!(first.assets[1].kind, "image");
        assert_eq!(first.assets[1].mime_type, "image/png");

        assert_eq!(first.assets[2].filename, "song.mp3");
        assert_eq!(first.assets[2].kind, "audio");
        assert_eq!(first.assets[2].mime_type, "audio/mpeg");

        assert_eq!(first.assets[3].filename, "template.docx");
        assert_eq!(first.assets[3].kind, "other");

        // Verify original files are untouched (copy-on-import)
        assert!(pdf_src.exists());

        // Import same worksheet.pdf twice more -> automatic (2) and (3) renaming without overwriting v1
        fs::write(&pdf_src, b"%PDF-1.4 v2-longer").expect("update source pdf");
        let second = vault
            .import_assets(&lesson.summary.id, &[pdf_src.clone()])
            .expect("import collision 2");
        assert_eq!(second.assets[0].filename, "worksheet (2).pdf");
        assert_eq!(second.assets[0].size_bytes, 18);

        fs::write(&pdf_src, b"%PDF-1.4 v3").expect("update source pdf again");
        let third = vault
            .import_assets(&lesson.summary.id, &[pdf_src.clone()])
            .expect("import collision 3");
        assert_eq!(third.assets[0].filename, "worksheet (3).pdf");

        // Original copied v1 inside Vault must still have v1 bytes
        let v1_path = vault
            .lesson_assets_dir(&lesson.summary.id)
            .join("worksheet.pdf");
        assert_eq!(fs::read(&v1_path).expect("read v1"), b"%PDF-1.4 v1");

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 6);
    }

    #[test]
    fn rolls_back_copied_file_if_database_insert_fails() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("RollbackVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let src = source_dir.join("broken.pdf");
        fs::write(&src, b"pdf-content").expect("write src");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rollback Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        // Force a DB error on asset insert using a SQLite trigger
        vault
            .db()
            .conn()
            .execute(
                "CREATE TRIGGER fail_asset_insert BEFORE INSERT ON assets
                 BEGIN SELECT RAISE(ABORT, 'simulated db failure'); END;",
                [],
            )
            .expect("create trigger");

        let err = vault
            .import_assets(&lesson.summary.id, &[src.clone()])
            .err()
            .expect("expected db error");
        assert!(matches!(err, VaultError::Db(_)));

        // Copied file must be cleaned up on disk, and source must remain intact
        let target_path = vault
            .lesson_assets_dir(&lesson.summary.id)
            .join("broken.pdf");
        assert!(!target_path.exists());
        assert!(src.exists());
        assert!(vault
            .get_lesson(&lesson.summary.id)
            .expect("get lesson")
            .assets
            .is_empty());
    }

    #[test]
    fn trashes_only_verified_original_files_via_trash_adapter() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TrashOriginalsVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");

        let imported_src = source_dir.join("flashcards.pdf");
        let unverified_src = source_dir.join("do-not-touch.txt");
        fs::write(&imported_src, b"pdf-data").expect("write imported");
        fs::write(&unverified_src, b"keep-me").expect("write unverified");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Senses".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let result = vault
            .import_assets(&lesson.summary.id, &[imported_src.clone()])
            .expect("import");
        assert_eq!(result.verified_original_paths.len(), 1);

        // Attempting to trash an unverified path must fail and leave it intact
        let unverified_err = vault
            .trash_original_files(&[unverified_src.clone()])
            .err()
            .expect("expected unverified error");
        assert!(matches!(unverified_err, VaultError::UnverifiedTrashPath(_)));
        assert!(unverified_src.exists());
        assert!(fake_trash.trashed_paths().is_empty());

        // Trashing the verified original path succeeds via TrashAdapter
        let verified_paths: Vec<PathBuf> = result
            .verified_original_paths
            .iter()
            .map(PathBuf::from)
            .collect();
        let count = vault
            .trash_original_files(&verified_paths)
            .expect("trash verified originals");
        assert_eq!(count, 1);
        assert!(!imported_src.exists());
        assert_eq!(fake_trash.trashed_paths().len(), 1);

        // Vault copy must still exist
        let vault_copy = vault.root().join(&result.assets[0].relative_path);
        assert!(vault_copy.exists());
    }

    #[test]
    fn deletes_asset_to_trash_and_detects_missing_files_and_refreshes_size() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("DeleteAndMissingVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let a_src = source_dir.join("sheet-a.pdf");
        let b_src = source_dir.join("sheet-b.png");
        fs::write(&a_src, b"aaa").expect("write a");
        fs::write(&b_src, b"bbbb").expect("write b");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Weather".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let imported = vault
            .import_assets(&lesson.summary.id, &[a_src, b_src])
            .expect("import");
        let asset_a = &imported.assets[0];
        let asset_b = &imported.assets[1];

        // Externally remove asset_a from disk and edit asset_b size on disk
        let path_a = vault.root().join(&asset_a.relative_path);
        let path_b = vault.root().join(&asset_b.relative_path);
        fs::remove_file(&path_a).expect("remove a externally");
        fs::write(&path_b, b"bbbb-edited-size").expect("edit b externally");

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert!(detail.assets[0].is_missing);
        assert!(!detail.assets[1].is_missing);
        assert_eq!(detail.assets[1].size_bytes, 16);

        // Resolving missing asset path returns AssetFileMissing
        assert!(matches!(
            vault.resolve_asset_path(&asset_a.id),
            Err(VaultError::AssetFileMissing(_))
        ));
        assert_eq!(
            vault.resolve_asset_path(&asset_b.id).expect("resolve b"),
            path_b
        );

        // Deleting existing asset_b moves Vault file to Trash and removes DB row
        vault.delete_asset(&asset_b.id).expect("delete asset b");
        assert!(!path_b.exists());
        assert_eq!(fake_trash.trashed_paths(), vec![path_b]);

        // Deleting already-missing asset_a removes DB row cleanly without crashing
        vault.delete_asset(&asset_a.id).expect("delete missing a");
        assert!(vault
            .get_lesson(&lesson.summary.id)
            .expect("get lesson")
            .assets
            .is_empty());
    }

    #[test]
    fn sets_clears_and_falls_back_lesson_cover_and_hydrates_missing_cover_state() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CoverVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");

        let audio_src = source_dir.join("song.mp3");
        let pdf_src = source_dir.join("worksheet.pdf");
        let img_src = source_dir.join("flashcard.png");
        fs::write(&audio_src, b"audio-bytes").expect("write audio");
        fs::write(&pdf_src, b"%PDF-1.4").expect("write pdf");
        fs::write(&img_src, b"png-bytes").expect("write img");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let (lesson_id, pdf_id, img_id) = {
            let mut vault = Vault::create(&vault_root)
                .expect("create vault")
                .with_trash_adapter(fake_trash.clone());
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Cover Lesson".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");

            let imported = vault
                .import_assets(&lesson.summary.id, &[audio_src, pdf_src, img_src])
                .expect("import");
            let pdf = &imported.assets[1];
            let img = &imported.assets[2];

            // Auto-selected cover should be earliest visual asset (pdf)
            let listed = vault
                .list_lessons(crate::db::LessonFilter::All, None, None)
                .expect("list lessons");
            assert_eq!(
                listed[0].cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(pdf.id.as_str())
            );
            assert_eq!(listed[0].cover_asset.as_ref().map(|a| a.is_missing), Some(false));

            // Explicitly set cover to image
            let updated = vault
                .set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
                .expect("set cover to img");
            assert_eq!(
                updated.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(img.id.as_str())
            );

            (lesson.summary.id, pdf.id.clone(), img.id.clone())
        };

        // Reopen vault: explicit cover persists
        let reopened = Vault::open(&vault_root)
            .expect("reopen")
            .with_trash_adapter(fake_trash.clone());
        let detail = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(detail.summary.cover_asset_id.as_deref(), Some(img_id.as_str()));
        assert_eq!(
            detail.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(img_id.as_str())
        );

        // Delete explicit cover -> falls back to pdf
        reopened.delete_asset(&img_id).expect("delete cover img");
        let after_delete = reopened.get_lesson(&lesson_id).expect("get after delete");
        assert_eq!(after_delete.summary.cover_asset_id, None);
        assert_eq!(
            after_delete.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf_id.as_str())
        );

        // Externally remove pdf from disk -> cover_asset.is_missing is hydrated to true on both get & list
        let pdf_path = reopened
            .root()
            .join(&after_delete.summary.cover_asset.as_ref().unwrap().relative_path);
        fs::remove_file(&pdf_path).expect("remove pdf externally");

        let detail_missing = reopened.get_lesson(&lesson_id).expect("get missing");
        assert_eq!(
            detail_missing.summary.cover_asset.as_ref().map(|a| a.is_missing),
            Some(true)
        );
        let listed_missing = reopened
            .list_lessons(crate::db::LessonFilter::All, None, None)
            .expect("list missing");
        assert_eq!(
            listed_missing[0].cover_asset.as_ref().map(|a| a.is_missing),
            Some(true)
        );
    }
}
