use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::db::{
    Asset, AssetKind, BulkUpdateAssetMetadataInput, CreateAssetInput, CreateTextAssetInput,
    LessonDetail, LessonSummary, ListAssetsInput, NavSelection, Tag, UpdateAssetInput,
};
use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME};

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportFileAssetsInput {
    pub source_paths: Vec<String>,
    #[serde(default)]
    #[specta(optional)]
    pub theme_ids: Vec<String>,
    #[serde(default)]
    #[specta(optional)]
    pub tag_names: Vec<String>,
    #[serde(default)]
    #[specta(optional)]
    pub lesson_id: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub move_originals: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportAssetsResult {
    pub assets: Vec<Asset>,
    pub verified_original_paths: Vec<String>,
    pub trashed_original_count: usize,
}

pub(crate) fn split_filename(filename: &str) -> (&str, Option<&str>) {
    if let Some(dot_idx) = filename.rfind('.') {
        if dot_idx > 0 && dot_idx + 1 < filename.len() {
            return (&filename[..dot_idx], Some(&filename[dot_idx + 1..]));
        }
    }
    (filename, None)
}

fn detect_mime_and_kind(filename: &str) -> (&'static str, AssetKind) {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());

    match ext.as_deref() {
        Some("png") => ("image/png", AssetKind::Image),
        Some("jpg" | "jpeg") => ("image/jpeg", AssetKind::Image),
        Some("gif") => ("image/gif", AssetKind::Image),
        Some("webp") => ("image/webp", AssetKind::Image),
        Some("svg") => ("image/svg+xml", AssetKind::Image),
        Some("bmp") => ("image/bmp", AssetKind::Image),
        Some("heic") => ("image/heic", AssetKind::Image),
        Some("tif" | "tiff") => ("image/tiff", AssetKind::Image),
        Some("avif") => ("image/avif", AssetKind::Image),
        Some("pdf") => ("application/pdf", AssetKind::Pdf),
        Some("mp3") => ("audio/mpeg", AssetKind::Audio),
        Some("wav") => ("audio/wav", AssetKind::Audio),
        Some("m4a") => ("audio/mp4", AssetKind::Audio),
        Some("aac") => ("audio/aac", AssetKind::Audio),
        Some("ogg") => ("audio/ogg", AssetKind::Audio),
        Some("flac") => ("audio/flac", AssetKind::Audio),
        Some("aif" | "aiff") => ("audio/aiff", AssetKind::Audio),
        Some("opus") => ("audio/opus", AssetKind::Audio),
        Some("txt") => ("text/plain", AssetKind::Other),
        Some("md" | "markdown") => ("text/markdown", AssetKind::Other),
        Some("csv") => ("text/csv", AssetKind::Other),
        Some("doc") => ("application/msword", AssetKind::Other),
        Some("docx") => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            AssetKind::Other,
        ),
        Some("xls") => ("application/vnd.ms-excel", AssetKind::Other),
        Some("xlsx") => (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            AssetKind::Other,
        ),
        Some("ppt") => ("application/vnd.ms-powerpoint", AssetKind::Other),
        Some("pptx") => (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            AssetKind::Other,
        ),
        Some("rtf") => ("application/rtf", AssetKind::Other),
        Some("zip") => ("application/zip", AssetKind::Other),
        _ => ("application/octet-stream", AssetKind::Other),
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn move_file_across_dirs(from: &Path, to: &Path) -> Result<(), std::io::Error> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    fs::remove_file(from)?;
    Ok(())
}

impl Vault {
    /// Idempotent disk migration on Vault open: relocates legacy `assets/<lesson_id>/<filename>`
    /// files into asset-scoped `assets/<asset_id>/<filename>` folders, updates `relative_path`,
    /// cleans up empty legacy folders, and tolerates externally missing files cleanly.
    pub(crate) fn migrate_legacy_asset_paths(&self) -> Result<(), VaultError> {
        let rows: Vec<(String, String, String)> = {
            let mut stmt = self
                .db
                .conn()
                .prepare(
                    "SELECT id, filename, relative_path
                     FROM assets
                     WHERE kind != 'text' AND filename IS NOT NULL AND relative_path IS NOT NULL",
                )
                .map_err(crate::db::DbError::from)?;
            let mapped = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .map_err(crate::db::DbError::from)?;
            mapped
                .collect::<Result<Vec<_>, _>>()
                .map_err(crate::db::DbError::from)?
        };

        let assets_root = self.root.join(VAULT_ASSETS_DIRNAME);
        let mut legacy_dirs_to_check: HashSet<PathBuf> = HashSet::new();

        for (asset_id, filename, relative_path) in rows {
            let expected_prefix = format!("{VAULT_ASSETS_DIRNAME}/{asset_id}/");
            if relative_path.starts_with(&expected_prefix) {
                continue;
            }

            let old_full = self.root.join(&relative_path);
            let new_dir = self.asset_dir(&asset_id);
            let new_relative = format!("{VAULT_ASSETS_DIRNAME}/{asset_id}/{filename}");
            let new_full = new_dir.join(&filename);

            if let Some(parent) = old_full.parent() {
                if parent != assets_root && parent.starts_with(&assets_root) {
                    legacy_dirs_to_check.insert(parent.to_path_buf());
                }
            }

            if old_full.is_file() {
                fs::create_dir_all(&new_dir)?;
                if !new_full.exists() {
                    move_file_across_dirs(&old_full, &new_full)?;
                } else {
                    let _ = fs::remove_file(&old_full);
                }
            }

            self.db
                .update_asset_relative_path(&asset_id, &new_relative)?;
        }

        for legacy_dir in legacy_dirs_to_check {
            if legacy_dir.is_dir() {
                if let Ok(mut entries) = fs::read_dir(&legacy_dir) {
                    if entries.next().is_none() {
                        let _ = fs::remove_dir(&legacy_dir);
                    }
                }
            }
        }

        Ok(())
    }

    pub(crate) fn hydrate_asset(&self, asset: &mut Asset) {
        if asset.kind == AssetKind::Text {
            asset.is_missing = false;
            return;
        }
        let Some(ref relative_path) = asset.relative_path else {
            asset.is_missing = false;
            return;
        };
        let full_path = self.root.join(relative_path);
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

    pub fn get_asset(&self, asset_id: &str) -> Result<Asset, VaultError> {
        let mut asset = self.db.get_asset(asset_id)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn create_text_asset(
        &mut self,
        input: CreateTextAssetInput,
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.create_text_asset(input)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn update_asset(&self, input: UpdateAssetInput) -> Result<Asset, VaultError> {
        let mut asset = self.db.update_asset(input)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn set_asset_themes(
        &mut self,
        asset_id: &str,
        theme_ids: &[String],
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.set_asset_themes(asset_id, theme_ids)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn attach_tag_to_asset(
        &mut self,
        asset_id: &str,
        name: &str,
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.attach_tag_to_asset(asset_id, name)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn detach_tag_from_asset(
        &mut self,
        asset_id: &str,
        tag_id: &str,
    ) -> Result<Asset, VaultError> {
        let mut asset = self.db.detach_tag_from_asset(asset_id, tag_id)?;
        self.hydrate_asset(&mut asset);
        Ok(asset)
    }

    pub fn list_asset_lessons(&self, asset_id: &str) -> Result<Vec<LessonSummary>, VaultError> {
        let mut lessons = self.db.list_asset_lessons(asset_id)?;
        for summary in &mut lessons {
            if let Some(ref mut cover) = summary.cover_asset {
                self.hydrate_asset(cover);
            }
        }
        Ok(lessons)
    }

    pub fn list_assets(&self, input: ListAssetsInput) -> Result<Vec<Asset>, VaultError> {
        let mut assets = self.db.list_assets(input)?;
        for asset in &mut assets {
            self.hydrate_asset(asset);
        }
        Ok(assets)
    }

    pub fn list_scoped_asset_tags(&self, filter: NavSelection) -> Result<Vec<Tag>, VaultError> {
        Ok(self.db.list_scoped_asset_tags(filter)?)
    }

    pub fn link_assets_to_lesson(
        &mut self,
        lesson_id: &str,
        asset_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.link_assets_to_lesson(lesson_id, asset_ids)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn bulk_update_asset_metadata(
        &mut self,
        input: BulkUpdateAssetMetadataInput,
    ) -> Result<Vec<Asset>, VaultError> {
        let mut assets = self.db.bulk_update_asset_metadata(input)?;
        for asset in &mut assets {
            self.hydrate_asset(asset);
        }
        Ok(assets)
    }

    pub fn bulk_add_asset_tags(
        &mut self,
        asset_ids: &[String],
        tag_names: &[String],
    ) -> Result<Vec<Asset>, VaultError> {
        let mut assets = self.db.bulk_add_asset_tags(asset_ids, tag_names)?;
        for asset in &mut assets {
            self.hydrate_asset(asset);
        }
        Ok(assets)
    }

    pub fn bulk_add_asset_themes(
        &mut self,
        asset_ids: &[String],
        theme_ids: &[String],
    ) -> Result<Vec<Asset>, VaultError> {
        let mut assets = self.db.bulk_add_asset_themes(asset_ids, theme_ids)?;
        for asset in &mut assets {
            self.hydrate_asset(asset);
        }
        Ok(assets)
    }

    pub fn import_assets(
        &mut self,
        lesson_id: &str,
        source_paths: &[PathBuf],
    ) -> Result<ImportAssetsResult, VaultError> {
        self.import_file_assets(ImportFileAssetsInput {
            source_paths: source_paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            theme_ids: Vec::new(),
            tag_names: Vec::new(),
            lesson_id: Some(lesson_id.to_string()),
            move_originals: false,
        })
    }

    pub fn import_file_assets(
        &mut self,
        input: ImportFileAssetsInput,
    ) -> Result<ImportAssetsResult, VaultError> {
        let source_paths: Vec<PathBuf> = input.source_paths.iter().map(PathBuf::from).collect();
        let mut merged_theme_ids = input.theme_ids.clone();
        if let Some(ref lesson_id) = input.lesson_id {
            // Verify Lesson exists and snapshot its current Themes before touching disk
            let lesson = self.db.get_lesson(lesson_id)?;
            for theme_id in lesson.summary.theme_ids {
                if !merged_theme_ids.contains(&theme_id) {
                    merged_theme_ids.push(theme_id);
                }
            }
        }

        if source_paths.is_empty() {
            return Ok(ImportAssetsResult {
                assets: Vec::new(),
                verified_original_paths: Vec::new(),
                trashed_original_count: 0,
            });
        }

        // Validate all source files upfront before creating directories or copying
        for source_path in &source_paths {
            if !source_path.is_file() {
                return Err(VaultError::InvalidSourceFile(source_path.clone()));
            }
            let valid_name = source_path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| !n.trim().is_empty())
                .unwrap_or(false);
            if !valid_name {
                return Err(VaultError::InvalidSourceFile(source_path.clone()));
            }
        }

        let mut created_assets = Vec::with_capacity(source_paths.len());
        let mut external_originals: Vec<PathBuf> = Vec::with_capacity(source_paths.len());
        let mut seen_external_originals: HashSet<PathBuf> = HashSet::new();

        for source_path in &source_paths {
            let original_filename = source_path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.trim().is_empty())
                .ok_or_else(|| VaultError::InvalidSourceFile(source_path.clone()))?
                .to_string();

            let expected_source_size = fs::metadata(source_path)?.len();

            let asset_id = Uuid::new_v4().to_string();
            let target_dir = self.asset_dir(&asset_id);
            fs::create_dir_all(&target_dir)?;

            let target_path = target_dir.join(&original_filename);
            if let Err(err) = fs::copy(source_path, &target_path) {
                let _ = fs::remove_file(&target_path);
                let _ = fs::remove_dir(&target_dir);
                return Err(VaultError::Io(err));
            }

            let size_bytes = match fs::metadata(&target_path) {
                Ok(meta) if meta.is_file() && meta.len() == expected_source_size => {
                    meta.len() as i64
                }
                Ok(_) => {
                    let _ = fs::remove_file(&target_path);
                    let _ = fs::remove_dir(&target_dir);
                    return Err(VaultError::Io(std::io::Error::new(
                        std::io::ErrorKind::Other,
                        "Copied file size verification failed",
                    )));
                }
                Err(err) => {
                    let _ = fs::remove_file(&target_path);
                    let _ = fs::remove_dir(&target_dir);
                    return Err(VaultError::Io(err));
                }
            };

            let (mime_type, kind) = detect_mime_and_kind(&original_filename);
            let relative_path =
                format!("{VAULT_ASSETS_DIRNAME}/{asset_id}/{original_filename}");

            let asset = match self.db.insert_asset(CreateAssetInput {
                id: Some(asset_id),
                title: original_filename.clone(),
                notes_markdown: String::new(),
                filename: Some(original_filename),
                relative_path: Some(relative_path),
                mime_type: mime_type.to_string(),
                kind,
                size_bytes,
                theme_ids: merged_theme_ids.clone(),
                tag_names: input.tag_names.clone(),
                lesson_id: input.lesson_id.clone(),
            }) {
                Ok(asset) => asset,
                Err(err) => {
                    // Roll back copied file & empty asset folder if DB write fails
                    let _ = fs::remove_file(&target_path);
                    let _ = fs::remove_dir(&target_dir);
                    return Err(VaultError::Db(err));
                }
            };

            let normalized_source = normalize_path(source_path);
            if !normalized_source.starts_with(&self.root)
                && seen_external_originals.insert(normalized_source.clone())
            {
                external_originals.push(normalized_source);
            }

            created_assets.push(asset);
        }

        if input.move_originals {
            let mut trashed_original_count = 0usize;
            for orig_path in &external_originals {
                if orig_path.exists() {
                    self.trash.trash_path(orig_path)?;
                    trashed_original_count += 1;
                }
            }
            Ok(ImportAssetsResult {
                assets: created_assets,
                verified_original_paths: Vec::new(),
                trashed_original_count,
            })
        } else {
            let mut verified_originals = Vec::with_capacity(external_originals.len());
            for orig_path in external_originals {
                if let Ok(mut guard) = self.verified_import_originals.lock() {
                    guard.insert(orig_path.clone());
                }
                verified_originals.push(orig_path.to_string_lossy().into_owned());
            }
            Ok(ImportAssetsResult {
                assets: created_assets,
                verified_original_paths: verified_originals,
                trashed_original_count: 0,
            })
        }
    }

    pub fn unlink_asset_from_lesson(
        &mut self,
        lesson_id: &str,
        asset_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.unlink_asset_from_lesson(lesson_id, asset_id)?;
        self.hydrate_lesson_assets(detail)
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

    pub fn delete_asset(&mut self, asset_id: &str) -> Result<Asset, VaultError> {
        let existing = self.db.get_asset(asset_id)?;
        if let Some(ref relative_path) = existing.relative_path {
            let full_path = self.root.join(relative_path);
            if full_path.exists() {
                self.trash.trash_path(&full_path)?;
            }
            let asset_dir = self.asset_dir(&existing.id);
            if asset_dir.is_dir() {
                if let Ok(mut entries) = fs::read_dir(&asset_dir) {
                    if entries.next().is_none() {
                        let _ = fs::remove_dir(&asset_dir);
                    }
                }
            }
        }

        let deleted = self.db.delete_asset(asset_id)?;
        Ok(deleted)
    }

    pub fn resolve_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        let existing = self.db.get_asset(asset_id)?;
        let Some(ref relative_path) = existing.relative_path else {
            return Err(VaultError::AssetFileMissing(PathBuf::from(&existing.title)));
        };
        let full_path = self.root.join(relative_path);
        if !full_path.is_file() {
            return Err(VaultError::AssetFileMissing(full_path));
        }
        Ok(full_path)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rusqlite::Connection;
    use tempfile::TempDir;

    use super::*;
    use crate::db::{CreateLessonInput, CreateThemeInput};
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::VAULT_DB_FILENAME;

    #[test]
    fn migrates_legacy_v1_vault_files_into_asset_scoped_folders_idempotently_and_tolerates_missing_files()
    {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV1Vault");
        fs::create_dir_all(vault_root.join("assets").join("l1")).expect("create legacy lesson dir");

        // Write one existing file and leave another externally missing
        let legacy_present = vault_root.join("assets").join("l1").join("bells.pdf");
        fs::write(&legacy_present, b"%PDF-1.4 bells").expect("write legacy pdf");

        // Build a v1 SQLite database
        {
            let db_path = vault_root.join(VAULT_DB_FILENAME);
            let conn = Connection::open(&db_path).expect("open raw v1 db");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("fk on");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("schema_migrations");
            conn.execute_batch(include_str!("../db/migrations/0001_initial.sql"))
                .expect("v1 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("record v1");

            conn.execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('t1', 'Christmas', 'sparkles', 'rose', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert theme");
            conn.execute(
                "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('l1', 'Holiday Lesson', 'Sing', NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert lesson");
            conn.execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES ('l1', 't1')",
                [],
            )
            .expect("link theme");
            conn.execute(
                "INSERT INTO assets (id, lesson_id, filename, relative_path, mime_type, kind, size_bytes, created_at)
                 VALUES ('a1', 'l1', 'bells.pdf', 'assets/l1/bells.pdf', 'application/pdf', 'pdf', 14, '2026-01-01T01:00:00Z'),
                        ('a2', 'l1', 'missing.png', 'assets/l1/missing.png', 'image/png', 'image', 99, '2026-01-01T02:00:00Z')",
                [],
            )
            .expect("insert legacy assets");
        }

        // First open migrates schema + disk paths
        let vault = Vault::open(&vault_root).expect("open and migrate v1 vault");
        let new_present = vault.root().join("assets").join("a1").join("bells.pdf");
        assert!(new_present.is_file(), "present file relocated to assets/<asset_id>/");
        assert_eq!(fs::read(&new_present).expect("read migrated"), b"%PDF-1.4 bells");
        assert!(
            !vault.root().join("assets").join("l1").exists(),
            "empty legacy assets/<lesson_id> folder cleaned up"
        );

        let assets = vault
            .list_assets(ListAssetsInput {
                filter: NavSelection::Theme {
                    theme_id: "t1".to_string(),
                },
                ..Default::default()
            })
            .expect("list migrated theme assets");
        assert_eq!(assets.len(), 2);

        let a1 = assets.iter().find(|a| a.id == "a1").expect("a1");
        assert_eq!(a1.title, "bells.pdf");
        assert_eq!(a1.relative_path.as_deref(), Some("assets/a1/bells.pdf"));
        assert!(!a1.is_missing);
        assert_eq!(a1.theme_ids, vec!["t1"]);
        assert_eq!(a1.lesson_ids, vec!["l1"]);

        let a2 = assets.iter().find(|a| a.id == "a2").expect("a2");
        assert_eq!(a2.relative_path.as_deref(), Some("assets/a2/missing.png"));
        assert!(a2.is_missing);

        // Second open is completely idempotent
        drop(vault);
        let reopened = Vault::open(&vault_root).expect("reopen migrated vault");
        assert!(reopened.root().join("assets").join("a1").join("bells.pdf").is_file());
        assert_eq!(
            reopened
                .list_assets(ListAssetsInput::default())
                .expect("list all")
                .len(),
            2
        );
    }

    #[test]
    fn imports_files_into_asset_scoped_folders_and_snapshots_lesson_themes_independently() {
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
        let senses = vault
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create senses");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Listening Walk".to_string(),
                theme_ids: vec![senses.id.clone()],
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

        assert_eq!(first.assets[0].title, "worksheet.pdf");
        assert_eq!(first.assets[0].filename.as_deref(), Some("worksheet.pdf"));
        assert_eq!(
            first.assets[0].relative_path.as_deref(),
            Some(format!("assets/{}/worksheet.pdf", first.assets[0].id).as_str())
        );
        assert_eq!(first.assets[0].kind, AssetKind::Pdf);
        assert_eq!(first.assets[0].mime_type, "application/pdf");
        assert_eq!(first.assets[0].size_bytes, 11);
        assert_eq!(first.assets[0].theme_ids, vec![senses.id.clone()]);

        assert_eq!(first.assets[1].filename.as_deref(), Some("flashcard.PNG"));
        assert_eq!(first.assets[1].kind, AssetKind::Image);
        assert_eq!(first.assets[1].mime_type, "image/png");

        assert_eq!(first.assets[2].filename.as_deref(), Some("song.mp3"));
        assert_eq!(first.assets[2].kind, AssetKind::Audio);
        assert_eq!(first.assets[2].mime_type, "audio/mpeg");

        assert_eq!(first.assets[3].filename.as_deref(), Some("template.docx"));
        assert_eq!(first.assets[3].kind, AssetKind::Other);

        // Changing Lesson's Themes later does NOT mutate the snapshotted Asset Themes
        vault
            .set_lesson_themes(&lesson.summary.id, &[music.id.clone()])
            .expect("change lesson theme");
        let senses_assets = vault
            .list_assets(ListAssetsInput {
                filter: NavSelection::Theme {
                    theme_id: senses.id.clone(),
                },
                ..Default::default()
            })
            .expect("list senses assets");
        assert_eq!(senses_assets.len(), 4);

        // Verify original files are untouched (copy-on-import)
        assert!(pdf_src.exists());

        // Import same worksheet.pdf again with new contents -> stored in its own asset_id folder without overwriting v1
        fs::write(&pdf_src, b"%PDF-1.4 v2-longer").expect("update source pdf");
        let second = vault
            .import_assets(&lesson.summary.id, &[pdf_src.clone()])
            .expect("import second copy");
        assert_ne!(second.assets[0].id, first.assets[0].id);
        assert_eq!(second.assets[0].size_bytes, 18);
        assert_eq!(second.assets[0].theme_ids, vec![music.id.clone()]);

        // Original copied v1 inside Vault must still have v1 bytes
        let v1_path = vault
            .root()
            .join(first.assets[0].relative_path.as_deref().unwrap());
        assert_eq!(fs::read(&v1_path).expect("read v1"), b"%PDF-1.4 v1");

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 5);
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

        // Assets directory must have zero leftover folders/files, and source must remain intact
        let entries: Vec<_> = fs::read_dir(vault.root().join(VAULT_ASSETS_DIRNAME))
            .expect("read assets dir")
            .collect();
        assert!(entries.is_empty());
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
        let vault_copy = vault
            .root()
            .join(result.assets[0].relative_path.as_deref().unwrap());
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
        let path_a = vault.root().join(asset_a.relative_path.as_deref().unwrap());
        let path_b = vault.root().join(asset_b.relative_path.as_deref().unwrap());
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

        // Deleting existing asset_b moves Vault file to Trash, cleans empty folder, and removes DB row
        let b_dir = vault.asset_dir(&asset_b.id);
        vault.delete_asset(&asset_b.id).expect("delete asset b");
        assert!(!path_b.exists());
        assert!(!b_dir.exists());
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
                .list_lessons(crate::db::ListLessonsInput::default())
                .expect("list lessons");
            assert_eq!(
                listed[0].cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(pdf.id.as_str())
            );
            assert_eq!(
                listed[0].cover_asset.as_ref().map(|a| a.is_missing),
                Some(false)
            );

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
        let mut reopened = Vault::open(&vault_root)
            .expect("reopen")
            .with_trash_adapter(fake_trash.clone());
        let detail = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(
            detail.summary.cover_asset_id.as_deref(),
            Some(img_id.as_str())
        );
        assert_eq!(
            detail.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(img_id.as_str())
        );

        // Unlinking explicit cover falls back to pdf AND keeps img file intact on disk
        let img_path = reopened
            .root()
            .join(reopened.db().get_asset(&img_id).unwrap().relative_path.unwrap());
        let after_unlink = reopened
            .unlink_asset_from_lesson(&lesson_id, &img_id)
            .expect("unlink cover img");
        assert_eq!(after_unlink.summary.cover_asset_id, None);
        assert_eq!(
            after_unlink
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(pdf_id.as_str())
        );
        assert!(img_path.is_file(), "unlinking must not touch file on disk");
        assert!(fake_trash.trashed_paths().is_empty());

        // Externally remove pdf from disk -> cover_asset.is_missing is hydrated to true on both get & list
        let pdf_path = reopened.root().join(
            after_unlink
                .summary
                .cover_asset
                .as_ref()
                .unwrap()
                .relative_path
                .as_deref()
                .unwrap(),
        );
        fs::remove_file(&pdf_path).expect("remove pdf externally");

        let detail_missing = reopened.get_lesson(&lesson_id).expect("get missing");
        assert_eq!(
            detail_missing
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.is_missing),
            Some(true)
        );
        let listed_missing = reopened
            .list_lessons(crate::db::ListLessonsInput::default())
            .expect("list missing");
        assert_eq!(
            listed_missing[0]
                .cover_asset
                .as_ref()
                .map(|a| a.is_missing),
            Some(true)
        );
    }

    #[test]
    fn vault_bulk_tags_themes_create_lesson_from_assets_and_link_persist_across_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkWorkflowVault");
        let src_dir = dir.path().join("Downloads");
        fs::create_dir_all(&src_dir).expect("src dir");
        let pdf_src = src_dir.join("bingo.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 bingo").expect("write pdf");

        let (created_lesson_id, existing_lesson_id, pdf_id, text_id, christmas_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let christmas = vault
                .create_theme(CreateThemeInput {
                    name: "Christmas".to_string(),
                    icon: "sparkles".to_string(),
                    color: "rose".to_string(),
                })
                .expect("create christmas");
            let seed_lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Existing Holiday Plan".to_string(),
                    theme_ids: vec![christmas.id.clone()],
                })
                .expect("create seed lesson");

            let imported = vault
                .import_assets(&seed_lesson.summary.id, &[pdf_src])
                .expect("import pdf");
            let pdf_asset = imported.assets[0].clone();

            let text_asset = vault
                .db_mut()
                .insert_asset(CreateAssetInput {
                    id: None,
                    title: "Freeze Dance".to_string(),
                    notes_markdown: "Freeze when bells stop.".to_string(),
                    filename: None,
                    relative_path: None,
                    mime_type: "text/markdown".to_string(),
                    kind: AssetKind::Text,
                    size_bytes: 0,
                    theme_ids: vec![],
                    tag_names: vec![],
                    lesson_id: None,
                })
                .expect("insert text asset");

            // Bulk add Tags and Themes to both Assets
            let tagged = vault
                .bulk_add_asset_tags(
                    &[pdf_asset.id.clone(), text_asset.id.clone()],
                    &["Worksheet".to_string(), "Game".to_string()],
                )
                .expect("bulk tags");
            assert_eq!(tagged.len(), 2);
            assert!(!tagged[0].is_missing);

            let themed = vault
                .bulk_add_asset_themes(
                    &[pdf_asset.id.clone(), text_asset.id.clone()],
                    &[christmas.id.clone()],
                )
                .expect("bulk themes");
            assert_eq!(themed[1].theme_ids, vec![christmas.id.clone()]);

            // Create new Lesson from both Assets in [text, pdf] order with shared themes (None)
            let created = vault
                .create_lesson_from_assets(crate::db::CreateLessonFromAssetsInput {
                    asset_ids: vec![text_asset.id.clone(), pdf_asset.id.clone()],
                    theme_ids: None,
                })
                .expect("create lesson from assets");
            assert_eq!(created.summary.theme_ids, vec![christmas.id.clone()]);
            assert_eq!(
                created.assets.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
                vec![text_asset.id.as_str(), pdf_asset.id.as_str()]
            );
            assert_eq!(
                created.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(pdf_asset.id.as_str())
            );
            assert!(!created.summary.cover_asset.as_ref().unwrap().is_missing);

            // Link both Assets to seed_lesson idempotently (pdf_asset is already linked!)
            let linked = vault
                .link_assets_to_lesson(
                    &seed_lesson.summary.id,
                    &[pdf_asset.id.clone(), text_asset.id.clone()],
                )
                .expect("link to existing lesson");
            assert_eq!(linked.assets.len(), 2);

            (
                created.summary.id,
                seed_lesson.summary.id,
                pdf_asset.id,
                text_asset.id,
                christmas.id,
            )
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let created_detail = reopened.get_lesson(&created_lesson_id).expect("get created");
        assert_eq!(created_detail.summary.theme_ids, vec![christmas_id]);
        assert_eq!(
            created_detail
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![text_id.as_str(), pdf_id.as_str()]
        );
        assert_eq!(
            created_detail
                .summary
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Game", "Worksheet"]
        );

        let existing_detail = reopened
            .get_lesson(&existing_lesson_id)
            .expect("get existing");
        assert_eq!(existing_detail.assets.len(), 2);
    }

    #[test]
    fn links_existing_assets_to_another_lesson_hydrates_disk_state_and_updates_bundle_estimate() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LinkVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let pdf_src = source_dir.join("bingo.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 bingo-bytes-1234567890").expect("write pdf");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson A".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson B".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        let imported = vault
            .import_assets(&lesson_a.summary.id, &[pdf_src])
            .expect("import to lesson a");
        let pdf = &imported.assets[0];

        let before_estimate = vault
            .estimate_bundle_size(&[lesson_b.summary.id.clone()])
            .expect("before estimate");
        assert_eq!(before_estimate.asset_count, 0);

        let updated_b = vault
            .link_assets_to_lesson(&lesson_b.summary.id, &[pdf.id.clone()])
            .expect("link existing pdf to lesson b");
        assert_eq!(updated_b.assets.len(), 1);
        assert_eq!(updated_b.assets[0].id, pdf.id);
        assert!(!updated_b.assets[0].is_missing);
        assert_eq!(
            updated_b.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        let after_estimate = vault
            .estimate_bundle_size(&[lesson_b.summary.id.clone()])
            .expect("after estimate");
        assert_eq!(after_estimate.asset_count, 1);
        assert!(after_estimate.total_bytes > before_estimate.total_bytes);
    }

    #[test]
    fn creates_text_assets_standalone_and_inside_lesson_with_theme_snapshot_and_tags() {
        use crate::db::CreateTextAssetInput;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TextAssetVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        // Blank title rejected
        let blank_err = vault.create_text_asset(CreateTextAssetInput {
            title: "   ".to_string(),
            notes_markdown: "Some notes".to_string(),
            theme_ids: Some(vec![]),
            tag_names: vec![],
            lesson_id: None,
        });
        assert!(matches!(blank_err, Err(VaultError::Db(crate::db::DbError::Validation(_)))));

        // Standalone text Asset with Theme and Tags
        let standalone = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Christmas Freeze Dance".to_string(),
                notes_markdown: "Play jingle bells.\n\n- Freeze when music stops!".to_string(),
                theme_ids: Some(vec![christmas.id.clone()]),
                tag_names: vec!["Game".to_string(), "  Movement  ".to_string(), "game".to_string()],
                lesson_id: None,
            })
            .expect("create standalone text asset");

        assert_eq!(standalone.kind, AssetKind::Text);
        assert_eq!(standalone.title, "Christmas Freeze Dance");
        assert_eq!(
            standalone.notes_markdown,
            "Play jingle bells.\n\n- Freeze when music stops!"
        );
        assert_eq!(standalone.filename, None);
        assert_eq!(standalone.relative_path, None);
        assert_eq!(standalone.mime_type, "text/markdown");
        assert_eq!(standalone.size_bytes, 0);
        assert!(!standalone.is_missing);
        assert_eq!(standalone.theme_ids, vec![christmas.id.clone()]);
        assert!(standalone.lesson_ids.is_empty());
        assert_eq!(
            standalone.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Game", "Movement"]
        );

        // Text Asset created inside a Lesson snapshots the Lesson's Themes when theme_ids is None
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Holiday Rhythm".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");

        let linked_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Sleigh Bell Echo".to_string(),
                notes_markdown: "Teacher shakes rhythm; class echoes.".to_string(),
                theme_ids: None,
                tag_names: vec!["GAME".to_string(), "Warmup".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("create lesson text asset");

        assert_eq!(linked_text.theme_ids, vec![christmas.id.clone()]);
        assert_eq!(linked_text.lesson_ids, vec![lesson.summary.id.clone()]);
        assert_eq!(
            linked_text.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Game", "Warmup"]
        );

        // Explicit theme_ids inside a Lesson respects user removal of pre-populated Lesson Themes
        let explicit_empty = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Theme-Free Rhythm".to_string(),
                notes_markdown: "Clap on beats 1 and 3.".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("create explicit-empty-themes text asset");
        assert!(explicit_empty.theme_ids.is_empty());
        assert_eq!(explicit_empty.lesson_ids, vec![lesson.summary.id.clone()]);

        // Changing Lesson Themes later does NOT change the snapshotted Asset Themes
        vault
            .set_lesson_themes(&lesson.summary.id, &[music.id.clone()])
            .expect("change lesson themes");
        let refreshed = vault.get_asset(&linked_text.id).expect("get asset");
        assert_eq!(refreshed.theme_ids, vec![christmas.id]);

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].id, linked_text.id);
        assert_eq!(detail.assets[1].id, explicit_empty.id);
    }

    #[test]
    fn updates_asset_title_notes_and_themes_without_renaming_disk_file() {
        use crate::db::{CreateTextAssetInput, UpdateAssetInput};

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("UpdateAssetVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("scan_04_final_v2.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 craft template").expect("write pdf");

        let (file_asset_id, text_asset_id, music_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let christmas = vault
                .create_theme(CreateThemeInput {
                    name: "Christmas".to_string(),
                    icon: "sparkles".to_string(),
                    color: "rose".to_string(),
                })
                .expect("create christmas");
            let music = vault
                .create_theme(CreateThemeInput {
                    name: "Music".to_string(),
                    icon: "music".to_string(),
                    color: "violet".to_string(),
                })
                .expect("create music");
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Paper Tree".to_string(),
                    theme_ids: vec![christmas.id.clone()],
                })
                .expect("create lesson");

            let imported = vault
                .import_assets(&lesson.summary.id, &[pdf_src])
                .expect("import pdf");
            let file_asset = &imported.assets[0];
            let original_disk_path = vault
                .root()
                .join(file_asset.relative_path.as_deref().unwrap());

            // Update display title and notes on file Asset
            let updated_file = vault
                .update_asset(UpdateAssetInput {
                    id: file_asset.id.clone(),
                    title: Some("Folded Paper Tree Template".to_string()),
                    notes_markdown: Some("Print on **green** cardstock and pre-fold.".to_string()),
                })
                .expect("update file asset");

            assert_eq!(updated_file.title, "Folded Paper Tree Template");
            assert_eq!(
                updated_file.notes_markdown,
                "Print on **green** cardstock and pre-fold."
            );
            assert_eq!(
                updated_file.filename.as_deref(),
                Some("scan_04_final_v2.pdf")
            );
            assert_eq!(
                updated_file.relative_path, file_asset.relative_path,
                "disk path must never change when editing display title"
            );
            assert!(original_disk_path.is_file());

            // Blank title must fail validation
            let blank_err = vault.update_asset(UpdateAssetInput {
                id: file_asset.id.clone(),
                title: Some("   ".to_string()),
                notes_markdown: None,
            });
            assert!(matches!(
                blank_err,
                Err(VaultError::Db(crate::db::DbError::Validation(_)))
            ));

            // Update Themes on file Asset to Music only
            let rethemed = vault
                .set_asset_themes(&file_asset.id, &[music.id.clone()])
                .expect("set asset themes");
            assert_eq!(rethemed.theme_ids, vec![music.id.clone()]);

            // Create text Asset and clear its Themes -> lands in Unassigned
            let text_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Snowball Toss".to_string(),
                    notes_markdown: "Use crumpled paper.".to_string(),
                    theme_ids: Some(vec![christmas.id.clone()]),
                    tag_names: vec![],
                    lesson_id: None,
                })
                .expect("create text asset");
            let updated_text = vault
                .update_asset(UpdateAssetInput {
                    id: text_asset.id.clone(),
                    title: Some("Indoor Snowball Toss".to_string()),
                    notes_markdown: Some("Use soft **cotton balls**.".to_string()),
                })
                .expect("update text asset");
            assert_eq!(updated_text.title, "Indoor Snowball Toss");
            assert_eq!(updated_text.notes_markdown, "Use soft **cotton balls**.");

            let unassigned_text = vault
                .set_asset_themes(&text_asset.id, &[])
                .expect("clear themes");
            assert!(unassigned_text.theme_ids.is_empty());

            (file_asset.id.clone(), text_asset.id, music.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let fetched_file = reopened.get_asset(&file_asset_id).expect("get file");
        assert_eq!(fetched_file.title, "Folded Paper Tree Template");
        assert_eq!(
            fetched_file.notes_markdown,
            "Print on **green** cardstock and pre-fold."
        );
        assert_eq!(
            fetched_file.filename.as_deref(),
            Some("scan_04_final_v2.pdf")
        );
        assert_eq!(fetched_file.theme_ids, vec![music_id]);

        let unassigned = reopened
            .list_assets(ListAssetsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("list unassigned");
        assert_eq!(unassigned.len(), 1);
        assert_eq!(unassigned[0].id, text_asset_id);
    }

    #[test]
    fn manages_asset_tags_lists_asset_lessons_and_deletes_shared_and_text_assets_cleanly() {
        use crate::db::CreateTextAssetInput;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("AssetTagsAndDeleteVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("bingo.pdf");
        let img_src = source_dir.join("cover.png");
        fs::write(&pdf_src, b"%PDF-1.4 bingo").expect("write pdf");
        fs::write(&img_src, b"png-bytes").expect("write png");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Class".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Afternoon Class".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        // Attach "SharedTag" to lesson_a
        vault
            .attach_tag_to_lesson(&lesson_a.summary.id, "SharedTag")
            .expect("attach shared tag to lesson");

        // Import pdf and img into lesson_a, and link img to lesson_b as well
        let imported = vault
            .import_assets(&lesson_a.summary.id, &[pdf_src, img_src])
            .expect("import");
        let pdf_id = imported.assets[0].id.clone();
        let img_id = imported.assets[1].id.clone();
        let img_path = vault
            .root()
            .join(imported.assets[1].relative_path.as_deref().unwrap());
        let img_dir = vault.asset_dir(&img_id);

        // Link img to lesson_b directly via lesson_assets
        vault
            .db()
            .conn()
            .execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, 0, '2026-01-01T00:00:00Z')",
                rusqlite::params![lesson_b.summary.id, img_id],
            )
            .expect("link img to lesson b");

        // Set img as explicit cover on lesson_a
        vault
            .set_lesson_cover_asset(&lesson_a.summary.id, Some(&img_id))
            .expect("set explicit cover");

        // Attach shared tag (case-insensitive) + asset-only tag to img
        let tagged = vault
            .attach_tag_to_asset(&img_id, "sharedtag")
            .expect("attach shared tag");
        assert_eq!(tagged.tags.len(), 1);
        assert_eq!(tagged.tags[0].name, "SharedTag");

        let tagged2 = vault
            .attach_tag_to_asset(&img_id, "AssetOnlyTag")
            .expect("attach asset only tag");
        let asset_only_tag_id = tagged2
            .tags
            .iter()
            .find(|t| t.name == "AssetOnlyTag")
            .expect("asset only tag")
            .id
            .clone();

        // Detach AssetOnlyTag -> immediately pruned because zero Lessons and zero Assets use it
        let after_detach = vault
            .detach_tag_from_asset(&img_id, &asset_only_tag_id)
            .expect("detach asset only tag");
        assert_eq!(after_detach.tags.len(), 1);
        assert_eq!(
            vault
                .list_tags()
                .expect("tags")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );

        // Re-attach an asset-only tag to verify delete_asset also prunes orphaned tags
        vault
            .attach_tag_to_asset(&img_id, "PruneOnDelete")
            .expect("attach prune tag");

        // list_asset_lessons returns both Morning Class and Afternoon Class
        let used_in = vault
            .list_asset_lessons(&img_id)
            .expect("list asset lessons");
        assert_eq!(used_in.len(), 2);
        let used_ids: Vec<&str> = used_in.iter().map(|l| l.id.as_str()).collect();
        assert!(used_ids.contains(&lesson_a.summary.id.as_str()));
        assert!(used_ids.contains(&lesson_b.summary.id.as_str()));

        // Delete img -> trashes file, removes empty asset dir, falls back lesson_a cover to pdf,
        // unlinks from lesson_b, prunes PruneOnDelete while keeping SharedTag
        vault.delete_asset(&img_id).expect("delete img");
        assert!(!img_path.exists());
        assert!(!img_dir.exists());
        assert_eq!(fake_trash.trashed_paths(), vec![img_path]);

        let refreshed_a = vault.get_lesson(&lesson_a.summary.id).expect("get a");
        assert_eq!(refreshed_a.summary.cover_asset_id, None);
        assert_eq!(
            refreshed_a
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(pdf_id.as_str())
        );
        assert_eq!(refreshed_a.assets.len(), 1);

        let refreshed_b = vault.get_lesson(&lesson_b.summary.id).expect("get b");
        assert!(refreshed_b.assets.is_empty());

        assert_eq!(
            vault
                .list_tags()
                .expect("tags after delete")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );

        // Create and delete a Text Asset -> never calls Trash, unlinks from Lesson, prunes orphan tag
        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Game".to_string(),
                notes_markdown: "Freeze!".to_string(),
                theme_ids: None,
                tag_names: vec!["TextOnlyTag".to_string()],
                lesson_id: Some(lesson_b.summary.id.clone()),
            })
            .expect("create text asset");
        let trash_count_before = fake_trash.trashed_paths().len();
        vault.delete_asset(&text_asset.id).expect("delete text asset");
        assert_eq!(fake_trash.trashed_paths().len(), trash_count_before);
        assert!(vault.get_asset(&text_asset.id).is_err());
        assert!(vault
            .get_lesson(&lesson_b.summary.id)
            .expect("get b after text delete")
            .assets
            .is_empty());
        assert_eq!(
            vault
                .list_tags()
                .expect("tags after text delete")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );
    }

    #[test]
    fn imports_standalone_file_assets_with_themes_and_tags_in_copy_mode() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("StandaloneCopyVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let pdf_src = source_dir.join("bingo.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 bingo").expect("write pdf");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create theme");

        let result = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec!["Worksheet".to_string(), "  worksheet ".to_string(), "Game".to_string()],
                lesson_id: None,
                move_originals: false,
            })
            .expect("standalone copy import");

        assert_eq!(result.assets.len(), 1);
        assert_eq!(result.trashed_original_count, 0);
        assert_eq!(result.verified_original_paths.len(), 1);
        assert!(pdf_src.exists(), "copy mode must leave original file untouched");
        assert!(fake_trash.trashed_paths().is_empty());

        let asset = &result.assets[0];
        assert!(asset.lesson_ids.is_empty());
        assert_eq!(asset.theme_ids, vec![christmas.id]);
        let tag_names: Vec<&str> = asset.tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(tag_names, vec!["Game", "Worksheet"]);

        let vault_copy = vault.root().join(asset.relative_path.as_deref().unwrap());
        assert_eq!(fs::read(&vault_copy).expect("read copy"), b"%PDF-1.4 bingo");
    }

    #[test]
    fn move_originals_copies_verifies_persists_then_trashes_only_external_originals() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MoveModeVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let external_src = source_dir.join("craft.pdf");
        fs::write(&external_src, b"%PDF-1.4 craft").expect("write external");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        // Also place a file inside the Vault root to verify Move mode NEVER trashes files inside the Vault
        let internal_src = vault.root().join("already-inside.png");
        fs::write(&internal_src, b"internal-png").expect("write internal");

        let result = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    external_src.to_string_lossy().into_owned(),
                    internal_src.to_string_lossy().into_owned(),
                ],
                theme_ids: vec![],
                tag_names: vec!["Craft".to_string()],
                lesson_id: None,
                move_originals: true,
            })
            .expect("move mode import");

        assert_eq!(result.assets.len(), 2);
        assert_eq!(result.trashed_original_count, 1);
        assert!(
            result.verified_original_paths.is_empty(),
            "move mode must suppress post-import trash prompt by returning empty verified_original_paths"
        );

        assert!(!external_src.exists(), "external original moved to Trash");
        assert!(internal_src.exists(), "file inside Vault must never be trashed");
        assert_eq!(fake_trash.trashed_paths().len(), 1);

        // Both Vault copies must exist on disk
        for asset in &result.assets {
            let copy_path = vault.root().join(asset.relative_path.as_deref().unwrap());
            assert!(copy_path.is_file());
        }
    }

    #[test]
    fn move_originals_rolls_back_and_never_trashes_original_when_db_insert_fails() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MoveRollbackVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let src = source_dir.join("precious.pdf");
        fs::write(&src, b"do-not-lose-me").expect("write src");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        vault
            .db()
            .conn()
            .execute(
                "CREATE TRIGGER fail_asset_insert_move BEFORE INSERT ON assets
                 BEGIN SELECT RAISE(ABORT, 'simulated db failure'); END;",
                [],
            )
            .expect("create trigger");

        let err = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![src.to_string_lossy().into_owned()],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                move_originals: true,
            })
            .err()
            .expect("expected db failure");
        assert!(matches!(err, VaultError::Db(_)));

        // Copied file and asset folder must be rolled back, and original must NOT be trashed
        let entries: Vec<_> = fs::read_dir(vault.root().join(VAULT_ASSETS_DIRNAME))
            .expect("read assets dir")
            .collect();
        assert!(entries.is_empty());
        assert!(src.exists(), "original must remain untouched on DB failure");
        assert!(fake_trash.trashed_paths().is_empty());
    }

    #[test]
    fn vault_bulk_update_asset_metadata_hydrates_disk_state_rolls_back_and_persists_across_reopen()
    {
        use crate::db::BulkUpdateAssetMetadataInput;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkMetadataVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");

        let present_src = source_dir.join("present.pdf");
        let deleted_src = source_dir.join("missing.png");
        fs::write(&present_src, b"pdf-content").expect("write present");
        fs::write(&deleted_src, b"png-content").expect("write missing");

        let (present_id, missing_id, text_id, theme_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let theme = vault
                .create_theme(CreateThemeInput {
                    name: "Winter".to_string(),
                    icon: "snowflake".to_string(),
                    color: "sky".to_string(),
                })
                .expect("create theme");

            let imported = vault
                .import_file_assets(ImportFileAssetsInput {
                    source_paths: vec![
                        present_src.to_string_lossy().into_owned(),
                        deleted_src.to_string_lossy().into_owned(),
                    ],
                    theme_ids: vec![],
                    tag_names: vec![],
                    lesson_id: None,
                    move_originals: false,
                })
                .expect("import files");
            let present = imported.assets[0].clone();
            let missing = imported.assets[1].clone();
            let text_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Snowman Game".to_string(),
                    notes_markdown: "Build a snowman".to_string(),
                    theme_ids: None,
                    tag_names: vec![],
                    lesson_id: None,
                })
                .expect("create text asset");

            // Externally remove one file before bulk metadata update to verify disk hydration
            fs::remove_file(
                vault
                    .root()
                    .join(missing.relative_path.as_deref().expect("relative path")),
            )
            .expect("unlink missing asset");

            // Invalid theme rolls back completely (zero partial tags/themes)
            let err = vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![present.id.clone(), missing.id.clone()],
                tag_names: vec!["RolledBack".to_string()],
                theme_ids: vec![theme.id.clone(), "nonexistent-theme".to_string()],
            });
            assert!(matches!(err, Err(VaultError::Db(crate::db::DbError::NotFound(_)))));
            assert!(vault.list_tags().expect("tags").is_empty());

            // Valid atomic update applies Tags + Themes and returns disk-hydrated Assets
            let updated = vault
                .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                    asset_ids: vec![present.id.clone(), missing.id.clone(), text_asset.id.clone()],
                    tag_names: vec!["Holiday".to_string(), "  holiday ".to_string(), "Craft".to_string()],
                    theme_ids: vec![theme.id.clone()],
                })
                .expect("bulk update");
            assert_eq!(updated.len(), 3);
            assert!(!updated[0].is_missing);
            assert!(updated[1].is_missing);
            assert!(!updated[2].is_missing);
            for asset in &updated {
                assert_eq!(asset.theme_ids, vec![theme.id.clone()]);
                assert_eq!(
                    asset.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                    vec!["Craft", "Holiday"]
                );
            }

            (present.id, missing.id, text_asset.id, theme.id)
        };

        // Reopen Vault from disk and verify persistence + hydration
        let reopened = Vault::open(&vault_root).expect("reopen vault");
        for (asset_id, expect_missing) in [
            (&present_id, false),
            (&missing_id, true),
            (&text_id, false),
        ] {
            let asset = reopened.get_asset(asset_id).expect("get asset");
            assert_eq!(asset.is_missing, expect_missing);
            assert_eq!(asset.theme_ids, vec![theme_id.clone()]);
            assert_eq!(
                asset.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                vec!["Craft", "Holiday"]
            );
        }
    }

    #[test]
    fn import_file_assets_input_deserializes_camel_case_with_defaults() {
        let minimal: ImportFileAssetsInput =
            serde_json::from_str(r#"{"sourcePaths":["/tmp/sheet.pdf"]}"#)
                .expect("minimal ImportFileAssetsInput");
        assert_eq!(
            minimal,
            ImportFileAssetsInput {
                source_paths: vec!["/tmp/sheet.pdf".to_string()],
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                move_originals: false,
            }
        );

        let full: ImportFileAssetsInput = serde_json::from_str(
            r#"{"sourcePaths":["/tmp/a.png","/tmp/b.pdf"],"themeIds":["t1"],"tagNames":["Craft"],"lessonId":"l1","moveOriginals":true}"#,
        )
        .expect("full ImportFileAssetsInput");
        assert_eq!(
            full,
            ImportFileAssetsInput {
                source_paths: vec!["/tmp/a.png".to_string(), "/tmp/b.pdf".to_string()],
                theme_ids: vec!["t1".to_string()],
                tag_names: vec!["Craft".to_string()],
                lesson_id: Some("l1".to_string()),
                move_originals: true,
            }
        );
    }
}
