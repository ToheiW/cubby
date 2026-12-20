use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Asset, AssetKind, CreateAssetInput};
use crate::vault::invariants::ensure_themes_exist;
use crate::vault::lessons::dedup_ids;
use crate::vault::sync::{compute_bytes_sha256, compute_file_sha256};
use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME};

pub const MAX_GENERATED_ASSET_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreateFileAssetFromBytesInput {
    pub filename: String,
    pub bytes: Vec<u8>,
    pub title: Option<String>,
    pub notes_markdown: String,
    pub theme_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub lesson_id: Option<String>,
    pub group_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ImportFileAssetsInput {
    pub source_paths: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_names: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub lesson_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub group_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub move_originals: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ImportAssetsResult {
    pub assets: Vec<Asset>,
    pub verified_original_paths: Vec<String>,
    pub trashed_original_count: usize,
}

pub(in crate::vault) fn split_filename(filename: &str) -> (&str, Option<&str>) {
    if let Some(dot_idx) = filename.rfind('.') {
        if dot_idx > 0 && dot_idx + 1 < filename.len() {
            return (&filename[..dot_idx], Some(&filename[dot_idx + 1..]));
        }
    }
    (filename, None)
}

pub(crate) fn detect_mime_and_kind(filename: &str) -> (&'static str, AssetKind) {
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
        Some("tsv") => ("text/tab-separated-values", AssetKind::Other),
        Some("html" | "htm") => ("text/html", AssetKind::Other),
        Some("xml") => ("application/xml", AssetKind::Other),
        Some("json") => ("application/json", AssetKind::Other),
        Some("doc") => ("application/msword", AssetKind::Office),
        Some("docx") => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            AssetKind::Office,
        ),
        Some("xls") => ("application/vnd.ms-excel", AssetKind::Office),
        Some("xlsx") => (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            AssetKind::Office,
        ),
        Some("ppt") => ("application/vnd.ms-powerpoint", AssetKind::Office),
        Some("pptx") => (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            AssetKind::Office,
        ),
        Some("rtf") => ("application/rtf", AssetKind::Other),
        Some("zip") => ("application/zip", AssetKind::Other),
        _ => ("application/octet-stream", AssetKind::Other),
    }
}

pub(super) fn normalize_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn sanitize_generated_filename(raw: &str) -> Result<String, VaultError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Filename cannot be empty.".to_string(),
        ));
    }
    if trimmed.starts_with('.') {
        return Err(VaultError::Validation(
            "Hidden or dot-prefixed filenames are not allowed.".to_string(),
        ));
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err(VaultError::Validation(
            "Filename must not contain path separators or control characters.".to_string(),
        ));
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains("..") {
        return Err(VaultError::Validation(
            "Filename must not contain path traversal segments.".to_string(),
        ));
    }
    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(trimmed.to_string()),
        _ => Err(VaultError::Validation(
            "Filename must be a single valid file name.".to_string(),
        )),
    }
}

pub(in crate::vault) fn move_file_across_dirs(from: &Path, to: &Path) -> Result<(), std::io::Error> {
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
    pub(in crate::vault) fn migrate_legacy_asset_paths(&self) -> Result<(), VaultError> {
        let rows: Vec<(String, String, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, filename, relative_path
                     FROM assets
                     WHERE kind != 'text' AND filename IS NOT NULL AND relative_path IS NOT NULL",
            )?;
            let mapped = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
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

            self.update_asset_relative_path(&asset_id, &new_relative)?;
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

    pub fn import_file_assets(
        &mut self,
        input: ImportFileAssetsInput,
    ) -> Result<ImportAssetsResult, VaultError> {
        let source_paths: Vec<PathBuf> = input.source_paths.iter().map(PathBuf::from).collect();
        if input.group_id.is_some() && input.lesson_id.is_some() {
            return Err(VaultError::Validation(
                "Cannot import files into both a Lesson and an Asset Group at the same time."
                    .to_string(),
            ));
        }

        let (merged_theme_ids, resolved_tag_names) = if let Some(ref group_id) = input.group_id {
            // Verify Asset Group exists before touching disk; grouped members own no member-level Themes/Tags
            let _ = self.get_asset_group(group_id)?;
            (Vec::new(), Vec::new())
        } else {
            let mut merged_theme_ids = input.theme_ids.clone();
            if let Some(ref lesson_id) = input.lesson_id {
                // Verify Lesson exists and snapshot its current Themes before touching disk
                let lesson = self.get_lesson(lesson_id)?;
                for theme_id in lesson.summary.theme_ids {
                    if !merged_theme_ids.contains(&theme_id) {
                        merged_theme_ids.push(theme_id);
                    }
                }
            }
            let merged_theme_ids = dedup_ids(&merged_theme_ids);
            ensure_themes_exist(&self.conn, &merged_theme_ids)?;
            (merged_theme_ids, input.tag_names.clone())
        };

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

            let content_sha256 = match compute_file_sha256(&target_path) {
                Ok(digest) => digest,
                Err(err) => {
                    let _ = fs::remove_file(&target_path);
                    let _ = fs::remove_dir(&target_dir);
                    return Err(VaultError::Io(err));
                }
            };

            let (mime_type, kind) = detect_mime_and_kind(&original_filename);
            let relative_path =
                format!("{VAULT_ASSETS_DIRNAME}/{asset_id}/{original_filename}");

            let asset = match self.insert_asset(CreateAssetInput {
                id: Some(asset_id),
                title: original_filename.clone(),
                notes_markdown: String::new(),
                filename: Some(original_filename),
                relative_path: Some(relative_path),
                mime_type: mime_type.to_string(),
                kind,
                size_bytes,
                content_sha256: Some(content_sha256),
                theme_ids: merged_theme_ids.clone(),
                tag_names: resolved_tag_names.clone(),
                lesson_id: input.lesson_id.clone(),
                group_id: input.group_id.clone(),
            }) {
                Ok(asset) => asset,
                Err(err) => {
                    // Roll back copied file & empty asset folder if DB write fails
                    let _ = fs::remove_file(&target_path);
                    let _ = fs::remove_dir(&target_dir);
                    return Err(err);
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
            let paths_to_trash: Vec<PathBuf> = external_originals
                .into_iter()
                .filter(|orig_path| orig_path.exists())
                .collect();
            let trashed_original_count = paths_to_trash.len();
            if !paths_to_trash.is_empty() {
                self.trash.trash_paths(&paths_to_trash)?;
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

    pub fn trash_original_files(&self, paths: &[PathBuf]) -> Result<usize, VaultError> {
        if paths.is_empty() {
            return Ok(0);
        }

        let mut normalized_pairs = Vec::with_capacity(paths.len());
        let mut paths_to_trash = Vec::with_capacity(paths.len());
        let mut seen = HashSet::with_capacity(paths.len());

        {
            let guard = self
                .verified_import_originals
                .lock()
                .expect("verified originals mutex");

            for raw_path in paths {
                let normalized = normalize_path(raw_path);

                // Never allow trashing anything inside the Vault via this command
                if normalized.starts_with(&self.root) {
                    return Err(VaultError::UnverifiedTrashPath(raw_path.clone()));
                }

                if !guard.contains(&normalized) && !guard.contains(raw_path) {
                    return Err(VaultError::UnverifiedTrashPath(raw_path.clone()));
                }

                if seen.insert(normalized.clone()) && normalized.exists() {
                    paths_to_trash.push(normalized.clone());
                }
                normalized_pairs.push((raw_path.clone(), normalized));
            }
        }

        let trashed_count = paths_to_trash.len();
        if !paths_to_trash.is_empty() {
            self.trash.trash_paths(&paths_to_trash)?;
        }

        if let Ok(mut guard) = self.verified_import_originals.lock() {
            for (raw_path, normalized) in normalized_pairs {
                guard.remove(&normalized);
                guard.remove(&raw_path);
            }
        }

        Ok(trashed_count)
    }

    pub fn create_file_asset_from_bytes(
        &mut self,
        input: CreateFileAssetFromBytesInput,
    ) -> Result<Asset, VaultError> {
        let filename = sanitize_generated_filename(&input.filename)?;

        if input.bytes.is_empty() {
            return Err(VaultError::Validation(
                "Generated file content cannot be empty.".to_string(),
            ));
        }
        if input.bytes.len() > MAX_GENERATED_ASSET_BYTES {
            return Err(VaultError::Validation(format!(
                "Generated file exceeds the maximum allowed size of {} bytes.",
                MAX_GENERATED_ASSET_BYTES
            )));
        }

        if input.group_id.is_some() && input.lesson_id.is_some() {
            return Err(VaultError::Validation(
                "Cannot create a file Asset in both a Lesson and an Asset Group at the same time."
                    .to_string(),
            ));
        }

        let title = match input.title {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(VaultError::Validation(
                        "Asset title cannot be empty.".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => filename.clone(),
        };

        // Always reject unknown Theme IDs upfront (even if group_id is provided).
        let input_theme_ids = dedup_ids(&input.theme_ids);
        ensure_themes_exist(&self.conn, &input_theme_ids)?;

        let (merged_theme_ids, resolved_tag_names) = if let Some(ref group_id) = input.group_id {
            // Verify Asset Group exists before touching disk; grouped members own no member-level Themes/Tags (ADR-0006)
            let _ = self.get_asset_group(group_id)?;
            (Vec::new(), Vec::new())
        } else {
            let mut merged_theme_ids = input_theme_ids;
            if let Some(ref lesson_id) = input.lesson_id {
                let lesson = self.get_lesson(lesson_id)?;
                for theme_id in lesson.summary.theme_ids {
                    if !merged_theme_ids.contains(&theme_id) {
                        merged_theme_ids.push(theme_id);
                    }
                }
            }
            let merged_theme_ids = dedup_ids(&merged_theme_ids);
            ensure_themes_exist(&self.conn, &merged_theme_ids)?;
            (merged_theme_ids, input.tag_names)
        };

        let asset_id = Uuid::new_v4().to_string();
        let target_dir = self.asset_dir(&asset_id);
        fs::create_dir_all(&target_dir)?;

        let tmp_path = target_dir.join(format!(".tmp-{}", Uuid::new_v4()));
        let target_path = target_dir.join(&filename);
        if let Err(err) = fs::write(&tmp_path, &input.bytes).and_then(|()| fs::rename(&tmp_path, &target_path)) {
            let _ = fs::remove_dir_all(&target_dir);
            return Err(VaultError::Io(err));
        }

        let size_bytes = input.bytes.len() as i64;
        let content_sha256 = compute_bytes_sha256(&input.bytes);
        let (mime_type, kind) = detect_mime_and_kind(&filename);
        let relative_path = format!("{VAULT_ASSETS_DIRNAME}/{asset_id}/{filename}");

        match self.insert_asset(CreateAssetInput {
            id: Some(asset_id),
            title,
            notes_markdown: input.notes_markdown,
            filename: Some(filename),
            relative_path: Some(relative_path),
            mime_type: mime_type.to_string(),
            kind,
            size_bytes,
            content_sha256: Some(content_sha256),
            theme_ids: merged_theme_ids,
            tag_names: resolved_tag_names,
            lesson_id: input.lesson_id,
            group_id: input.group_id,
        }) {
            Ok(asset) => Ok(asset),
            Err(err) => {
                let _ = fs::remove_dir_all(&target_dir);
                Err(err)
            }
        }
    }
}

#[cfg(test)]
pub(in crate::vault) fn import_lesson_files(
    vault: &mut Vault,
    lesson_id: &str,
    source_paths: &[PathBuf],
) -> Result<ImportAssetsResult, VaultError> {
    vault.import_file_assets(ImportFileAssetsInput {
        source_paths: source_paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        lesson_id: Some(lesson_id.to_string()),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rusqlite::Connection;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{CreateLessonInput, CreateThemeInput, ListAssetsInput, NavSelection};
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
            conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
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

        let first = import_lesson_files(
            &mut vault,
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
        assert_eq!(first.assets[3].kind, AssetKind::Office);
        assert_eq!(
            first.assets[3].mime_type,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        );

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
        let second = import_lesson_files(&mut vault, &lesson.summary.id, &[pdf_src.clone()])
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
            .conn()
            .execute(
                "CREATE TRIGGER fail_asset_insert BEFORE INSERT ON assets
                 BEGIN SELECT RAISE(ABORT, 'simulated db failure'); END;",
                [],
            )
            .expect("create trigger");

        let err = import_lesson_files(&mut vault, &lesson.summary.id, &[src.clone()])
            .err()
            .expect("expected db error");
        assert!(matches!(err, VaultError::Sqlite(_)));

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

        let imported_b_src = source_dir.join("sheet-2.pdf");
        fs::write(&imported_b_src, b"pdf-data-2").expect("write imported 2");
        let result = import_lesson_files(
            &mut vault,
            &lesson.summary.id,
            &[imported_src.clone(), imported_b_src.clone()],
        )
        .expect("import");
        assert_eq!(result.verified_original_paths.len(), 2);

        // Attempting to trash a batch containing an unverified path must abort upfront
        // without trashing any verified originals in the same batch.
        let mut mixed_paths: Vec<PathBuf> = result
            .verified_original_paths
            .iter()
            .map(PathBuf::from)
            .collect();
        mixed_paths.push(unverified_src.clone());
        let unverified_err = vault
            .trash_original_files(&mixed_paths)
            .err()
            .expect("expected unverified error");
        assert!(matches!(unverified_err, VaultError::UnverifiedTrashPath(_)));
        assert!(imported_src.exists());
        assert!(imported_b_src.exists());
        assert!(unverified_src.exists());
        assert!(fake_trash.trashed_paths().is_empty());
        assert!(fake_trash.trashed_batches().is_empty());

        // Trashing the verified original paths succeeds in a single TrashAdapter batch
        let verified_paths: Vec<PathBuf> = result
            .verified_original_paths
            .iter()
            .map(PathBuf::from)
            .collect();
        let count = vault
            .trash_original_files(&verified_paths)
            .expect("trash verified originals");
        assert_eq!(count, 2);
        assert!(!imported_src.exists());
        assert!(!imported_b_src.exists());
        assert_eq!(fake_trash.trashed_paths().len(), 2);
        assert_eq!(fake_trash.trashed_batches().len(), 1);

        // Vault copy must still exist
        let vault_copy = vault
            .root()
            .join(result.assets[0].relative_path.as_deref().unwrap());
        assert!(vault_copy.exists());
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
                tag_names: vec![
                    "Worksheet".to_string(),
                    "  worksheet ".to_string(),
                    "Game".to_string(),
                ],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("standalone copy import");

        assert_eq!(result.assets.len(), 1);
        assert_eq!(result.trashed_original_count, 0);
        assert_eq!(result.verified_original_paths.len(), 1);
        assert!(
            pdf_src.exists(),
            "copy mode must leave original file untouched"
        );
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
                group_id: None,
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
        assert!(
            internal_src.exists(),
            "file inside Vault must never be trashed"
        );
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
                group_id: None,
                move_originals: true,
            })
            .err()
            .expect("expected db failure");
        assert!(matches!(err, VaultError::Sqlite(_)));

        // Copied file and asset folder must be rolled back, and original must NOT be trashed
        let entries: Vec<_> = fs::read_dir(vault.root().join(VAULT_ASSETS_DIRNAME))
            .expect("read assets dir")
            .collect();
        assert!(entries.is_empty());
        assert!(src.exists(), "original must remain untouched on DB failure");
        assert!(fake_trash.trashed_paths().is_empty());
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
                group_id: None,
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
                group_id: None,
                move_originals: true,
            }
        );
    }

    #[test]
    fn classifies_six_microsoft_office_formats_case_insensitively_and_keeps_non_office_as_other() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("OfficeImportVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Literacy".to_string(),
                icon: "book".to_string(),
                color: "blue".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Story Slides".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");
        let group = vault
            .create_asset_group(crate::vault::CreateAssetGroupInput {
                title: Some("Office Kit".to_string()),
                ..Default::default()
            })
            .expect("create group");

        let office_cases = [
            (
                "Worksheet.DOCX",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ),
            ("legacy.doc", "application/msword"),
            (
                "Slides.Pptx",
                "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            ),
            ("deck.PPT", "application/vnd.ms-powerpoint"),
            (
                "Tracker.Xlsx",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            ),
            ("grades.xls", "application/vnd.ms-excel"),
        ];

        let mut office_paths = Vec::new();
        for (name, _) in office_cases {
            let p = source_dir.join(name);
            fs::write(&p, format!("bytes-{name}").as_bytes()).expect("write office fixture");
            office_paths.push(p.to_string_lossy().into_owned());
        }

        // 1. Standalone Copy import of first two Office files with Themes & Tags
        let standalone = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: office_paths[0..2].to_vec(),
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Worksheet".to_string()],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import standalone office");
        assert_eq!(standalone.assets.len(), 2);
        assert_eq!(standalone.trashed_original_count, 0);
        assert_eq!(standalone.verified_original_paths.len(), 2);
        for (asset, (expected_name, expected_mime)) in
            standalone.assets.iter().zip(&office_cases[0..2])
        {
            assert_eq!(asset.filename.as_deref(), Some(*expected_name));
            assert_eq!(asset.kind, AssetKind::Office);
            assert_eq!(asset.mime_type, *expected_mime);
            assert_eq!(asset.theme_ids, vec![theme.id.clone()]);
            assert_eq!(asset.tags.len(), 1);
            assert_eq!(asset.tags[0].name, "Worksheet");
            assert!(source_dir.join(expected_name).exists());
        }

        // 2. Move-mode import into a Lesson snapshots Lesson Themes and trashes originals
        let into_lesson = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: office_paths[2..4].to_vec(),
                theme_ids: vec![],
                tag_names: vec!["Slides".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
                move_originals: true,
            })
            .expect("import office into lesson");
        assert_eq!(into_lesson.assets.len(), 2);
        assert_eq!(into_lesson.trashed_original_count, 2);
        for (asset, (expected_name, expected_mime)) in
            into_lesson.assets.iter().zip(&office_cases[2..4])
        {
            assert_eq!(asset.filename.as_deref(), Some(*expected_name));
            assert_eq!(asset.kind, AssetKind::Office);
            assert_eq!(asset.mime_type, *expected_mime);
            assert_eq!(asset.theme_ids, vec![theme.id.clone()]);
            assert_eq!(asset.lesson_ids, vec![lesson.summary.id.clone()]);
            assert!(!source_dir.join(expected_name).exists());
        }

        // 3. Copy-mode import into an Asset Group
        let into_group = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: office_paths[4..6].to_vec(),
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: Some(group.id.clone()),
                move_originals: false,
            })
            .expect("import office into group");
        assert_eq!(into_group.assets.len(), 2);
        for (asset, (expected_name, expected_mime)) in
            into_group.assets.iter().zip(&office_cases[4..6])
        {
            assert_eq!(asset.filename.as_deref(), Some(*expected_name));
            assert_eq!(asset.kind, AssetKind::Office);
            assert_eq!(asset.mime_type, *expected_mime);
            assert_eq!(asset.group_id.as_deref(), Some(group.id.as_str()));
        }

        // 4. Non-Office formats remain AssetKind::Other
        let non_office_names = [
            "handout.rtf",
            "roster.csv",
            "readme.txt",
            "notes.md",
            "bundle.zip",
            "plan.pages",
            "deck.key",
            "grades.numbers",
            "doc.odt",
            "slides.odp",
            "sheet.ods",
        ];
        let mut non_office_paths = Vec::new();
        for name in non_office_names {
            let p = source_dir.join(name);
            fs::write(&p, b"non-office").expect("write non-office");
            non_office_paths.push(p.to_string_lossy().into_owned());
        }
        let non_office = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: non_office_paths,
                ..Default::default()
            })
            .expect("import non-office");
        assert_eq!(non_office.assets.len(), non_office_names.len());
        for asset in &non_office.assets {
            assert_eq!(
                asset.kind,
                AssetKind::Other,
                "expected {:?} to remain AssetKind::Other",
                asset.filename
            );
        }
    }

    #[test]
    fn creates_file_asset_from_bytes_with_metadata_links_and_group_invariants() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("GeneratedBytesVault")).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Raindrop Counting".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");
        let group = vault
            .create_asset_group(crate::vault::CreateAssetGroupInput {
                title: Some("Weather Printables".to_string()),
                asset_ids: vec![],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Printable".to_string()],
            })
            .expect("create group");

        // 1. Standalone generated HTML handout with custom title, notes, themes, tags
        let html_bytes = b"<h1>Weather Worksheet</h1>".to_vec();
        let html_asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "weather-handout.html".to_string(),
                bytes: html_bytes.clone(),
                title: Some("Weather Handout".to_string()),
                notes_markdown: "Print 20 copies.".to_string(),
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["printable".to_string(), "Worksheet".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create html asset");

        assert_eq!(html_asset.title, "Weather Handout");
        assert_eq!(html_asset.notes_markdown, "Print 20 copies.");
        assert_eq!(html_asset.filename.as_deref(), Some("weather-handout.html"));
        assert_eq!(
            html_asset.relative_path.as_deref(),
            Some(format!("assets/{}/weather-handout.html", html_asset.id).as_str())
        );
        assert_eq!(html_asset.mime_type, "text/html");
        assert_eq!(html_asset.kind, AssetKind::Other);
        assert_eq!(html_asset.size_bytes, html_bytes.len() as i64);
        assert!(!html_asset.is_missing);
        assert_eq!(html_asset.theme_ids, vec![theme.id.clone()]);
        let tag_names: Vec<&str> = html_asset.tags.iter().map(|t| t.name.as_str()).collect();
        // "printable" must reuse existing "Printable" case-insensitively
        assert_eq!(tag_names, vec!["Printable", "Worksheet"]);
        let written = fs::read(vault.root().join(html_asset.relative_path.as_deref().unwrap()))
            .expect("read written file");
        assert_eq!(written, html_bytes);

        // 2. Generated SVG linked to a Lesson inherits lesson themes and defaults title to filename
        let svg_bytes = b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".to_vec();
        let svg_asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "cloud-cutout.svg".to_string(),
                bytes: svg_bytes.clone(),
                title: None,
                notes_markdown: String::new(),
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("create svg asset");
        assert_eq!(svg_asset.title, "cloud-cutout.svg");
        assert_eq!(svg_asset.mime_type, "image/svg+xml");
        assert_eq!(svg_asset.kind, AssetKind::Image);
        assert_eq!(svg_asset.lesson_ids, vec![lesson.summary.id.clone()]);
        assert_eq!(svg_asset.theme_ids, vec![theme.id.clone()]);

        // 3. Generated PDF inside an Asset Group follows ADR-0006 (no member-level themes/tags)
        let pdf_asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "raindrop-sheet.pdf".to_string(),
                bytes: b"%PDF-1.4 rain".to_vec(),
                title: Some("Raindrop Sheet".to_string()),
                notes_markdown: String::new(),
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
                group_id: Some(group.id.clone()),
            })
            .expect("create grouped pdf asset");
        assert_eq!(pdf_asset.group_id.as_deref(), Some(group.id.as_str()));
        assert_eq!(pdf_asset.kind, AssetKind::Pdf);
        assert_eq!(pdf_asset.mime_type, "application/pdf");
        assert!(pdf_asset.theme_ids.is_empty());
        assert!(pdf_asset.tags.is_empty());

        // 4. Rejects unknown Theme ID without creating Themes or writing files
        let before_dirs = fs::read_dir(vault.root().join(VAULT_ASSETS_DIRNAME))
            .expect("read assets dir")
            .count();
        let unknown_theme_err = vault.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "bad-theme.txt".to_string(),
            bytes: b"hello".to_vec(),
            title: None,
            notes_markdown: String::new(),
            theme_ids: vec!["nonexistent-theme".to_string()],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        });
        assert!(matches!(unknown_theme_err, Err(VaultError::NotFound(_))));
        assert_eq!(
            fs::read_dir(vault.root().join(VAULT_ASSETS_DIRNAME))
                .expect("read assets dir")
                .count(),
            before_dirs
        );
        assert_eq!(vault.list_themes().expect("themes").len(), 1);
    }

    #[test]
    fn create_file_asset_from_bytes_validates_filename_payload_size_and_rolls_back_on_db_error() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("GeneratedGuardVault")).expect("create vault");

        // Invalid filenames
        for bad_name in [
            "",
            "   ",
            ".",
            "..",
            ".env",
            ".hidden.txt",
            "sub/file.txt",
            "sub\\file.txt",
            "../escape.txt",
            "a/../b.txt",
            "bad\0name.txt",
        ] {
            let err = vault.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: bad_name.to_string(),
                bytes: b"data".to_vec(),
                ..Default::default()
            });
            assert!(
                matches!(err, Err(VaultError::Validation(_))),
                "expected Validation error for filename {bad_name:?}, got {err:?}"
            );
        }

        // Empty payload rejected
        let empty_err = vault.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "empty.txt".to_string(),
            bytes: Vec::new(),
            ..Default::default()
        });
        assert!(matches!(empty_err, Err(VaultError::Validation(_))));

        // Oversized payload (> 25 MiB) rejected without touching disk
        let too_large = vec![b'a'; MAX_GENERATED_ASSET_BYTES + 1];
        let cap_err = vault.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "huge.bin".to_string(),
            bytes: too_large,
            ..Default::default()
        });
        assert!(matches!(cap_err, Err(VaultError::Validation(_))));
        assert_eq!(
            fs::read_dir(vault.root().join(VAULT_ASSETS_DIRNAME))
                .expect("read assets dir")
                .count(),
            0
        );

        // Rollback removes created asset folder if SQLite insert fails
        vault
            .conn()
            .execute(
                "CREATE TRIGGER fail_generated_insert BEFORE INSERT ON assets
                 BEGIN SELECT RAISE(ABORT, 'simulated db failure'); END;",
                [],
            )
            .expect("create trigger");

        let db_err = vault.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "rollback.md".to_string(),
            bytes: b"# Rollback".to_vec(),
            ..Default::default()
        });
        assert!(matches!(db_err, Err(VaultError::Sqlite(_))));
        assert_eq!(
            fs::read_dir(vault.root().join(VAULT_ASSETS_DIRNAME))
                .expect("read assets dir")
                .count(),
            0,
            "created asset folder must be removed on SQLite rollback"
        );
    }
}
