pub mod assets;
pub mod bundle;
pub mod config;
pub mod lessons;
pub(crate) mod migrations;
pub mod trash;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use specta::Type;
use thiserror::Error;

use crate::db::Database;
use crate::vault::trash::{SystemTrashAdapter, TrashAdapter, TrashError};

pub use assets::{ImportAssetsResult, ImportFileAssetsInput};
pub use bundle::{BundleExportResult, BundleSizeEstimate, MissingAssetWarning};
pub use crate::db::{
    Asset, AssetKind, BulkUpdateAssetMetadataInput, CreateLessonFromAssetsInput, CreateLessonInput,
    CreateTextAssetInput, CreateThemeInput, LessonDetail, LessonSummary, ListAssetsInput,
    ListLessonsInput, PropItem, Tag, Theme, UpdateAssetInput, UpdateLessonInput, UpdateThemeInput,
};

pub const VAULT_DB_FILENAME: &str = "vault.db";
pub const VAULT_ASSETS_DIRNAME: &str = "assets";

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum NavSelection {
    #[default]
    All,
    Unassigned,
    #[serde(rename_all = "camelCase")]
    Theme {
        theme_id: String,
    },
}

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("Vault folder does not exist: {0}")]
    VaultNotFound(PathBuf),

    #[error("Selected folder is not an existing Vault (missing vault.db): {0}")]
    InvalidVault(PathBuf),

    #[error("A Vault already exists in this folder: {0}")]
    AlreadyExists(PathBuf),

    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Config serialization error: {0}")]
    Config(#[from] serde_json::Error),

    #[error("Trash error: {0}")]
    Trash(#[from] TrashError),

    #[error("Source file does not exist or is not a file: {0}")]
    InvalidSourceFile(PathBuf),

    #[error("Path is not a verified imported original and cannot be trashed: {0}")]
    UnverifiedTrashPath(PathBuf),

    #[error("Asset file is missing from disk: {0}")]
    AssetFileMissing(PathBuf),

    #[error("Cannot export an empty Bundle")]
    EmptyBundle,

    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("No active Vault is currently open.")]
    NoActiveVault,

    #[error("Application state lock poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultInfo {
    pub path: String,
    pub name: String,
    pub theme_count: usize,
    pub lesson_count: usize,
    pub asset_count: usize,
}

pub struct Vault {
    root: PathBuf,
    db: Database,
    trash: Arc<dyn TrashAdapter>,
    verified_import_originals: Mutex<HashSet<PathBuf>>,
}

impl Vault {
    pub fn create(root: &Path) -> Result<Self, VaultError> {
        let db_path = root.join(VAULT_DB_FILENAME);
        if db_path.exists() {
            return Err(VaultError::AlreadyExists(root.to_path_buf()));
        }

        fs::create_dir_all(root)?;
        fs::create_dir_all(root.join(VAULT_ASSETS_DIRNAME))?;

        let canonical_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let db = Database::open(&canonical_root.join(VAULT_DB_FILENAME))?;

        Ok(Self {
            root: canonical_root,
            db,
            trash: Arc::new(SystemTrashAdapter),
            verified_import_originals: Mutex::new(HashSet::new()),
        })
    }

    pub fn open(root: &Path) -> Result<Self, VaultError> {
        if !root.exists() || !root.is_dir() {
            return Err(VaultError::VaultNotFound(root.to_path_buf()));
        }

        let db_path = root.join(VAULT_DB_FILENAME);
        if !db_path.is_file() {
            return Err(VaultError::InvalidVault(root.to_path_buf()));
        }

        fs::create_dir_all(root.join(VAULT_ASSETS_DIRNAME))?;
        let canonical_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let db = Database::open(&canonical_root.join(VAULT_DB_FILENAME))?;

        let vault = Self {
            root: canonical_root,
            db,
            trash: Arc::new(SystemTrashAdapter),
            verified_import_originals: Mutex::new(HashSet::new()),
        };
        vault.migrate_legacy_asset_paths()?;
        Ok(vault)
    }

    pub fn with_trash_adapter(mut self, trash: Arc<dyn TrashAdapter>) -> Self {
        self.trash = trash;
        self
    }

    pub fn asset_dir(&self, asset_id: &str) -> PathBuf {
        self.root.join(VAULT_ASSETS_DIRNAME).join(asset_id)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn db_mut(&mut self) -> &mut Database {
        &mut self.db
    }

    #[allow(dead_code)]
    pub(crate) fn conn(&self) -> &Connection {
        self.db.conn()
    }

    #[allow(dead_code)]
    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        self.db.conn_mut()
    }

    #[cfg(test)]
    pub(crate) fn migration_version(&self) -> Result<i64, VaultError> {
        self.db.migration_version()
    }

    #[cfg(test)]
    pub(crate) fn journal_mode(&self) -> Result<String, VaultError> {
        self.db.journal_mode()
    }

    #[cfg(test)]
    pub(crate) fn foreign_keys_enabled(&self) -> Result<bool, VaultError> {
        self.db.foreign_keys_enabled()
    }

    pub fn info(&self) -> Result<VaultInfo, VaultError> {
        let stats = self.db.stats()?;
        let name = self
            .root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Vault")
            .to_string();

        Ok(VaultInfo {
            path: self.root.to_string_lossy().into_owned(),
            name,
            theme_count: stats.theme_count,
            lesson_count: stats.lesson_count,
            asset_count: stats.asset_count,
        })
    }

    pub fn list_themes(&self) -> Result<Vec<Theme>, VaultError> {
        Ok(self.db.list_themes()?)
    }

    pub fn create_theme(&self, input: CreateThemeInput) -> Result<Theme, VaultError> {
        Ok(self.db.create_theme(input)?)
    }

    pub fn update_theme(&self, input: UpdateThemeInput) -> Result<Theme, VaultError> {
        Ok(self.db.update_theme(input)?)
    }

    pub fn reorder_themes(&mut self, ordered_ids: &[String]) -> Result<Vec<Theme>, VaultError> {
        Ok(self.db.reorder_themes(ordered_ids)?)
    }

    pub fn delete_theme(&self, id: &str) -> Result<(), VaultError> {
        Ok(self.db.delete_theme(id)?)
    }

    pub fn list_lessons(&self, input: ListLessonsInput) -> Result<Vec<LessonSummary>, VaultError> {
        let mut summaries = self.db.list_lessons(input)?;
        for summary in &mut summaries {
            if let Some(ref mut cover) = summary.cover_asset {
                self.hydrate_asset(cover);
            }
        }
        Ok(summaries)
    }

    pub fn get_lesson(&self, id: &str) -> Result<LessonDetail, VaultError> {
        let detail = self.db.get_lesson(id)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn create_lesson(&mut self, input: CreateLessonInput) -> Result<LessonDetail, VaultError> {
        let detail = self.db.create_lesson(input)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn update_lesson(&self, input: UpdateLessonInput) -> Result<LessonDetail, VaultError> {
        let detail = self.db.update_lesson(input)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn set_lesson_themes(
        &mut self,
        lesson_id: &str,
        theme_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.set_lesson_themes(lesson_id, theme_ids)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn set_lesson_cover_asset(
        &self,
        lesson_id: &str,
        asset_id: Option<&str>,
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.set_lesson_cover_asset(lesson_id, asset_id)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn list_tags(&self) -> Result<Vec<Tag>, VaultError> {
        Ok(self.db.list_tags()?)
    }

    pub fn attach_tag_to_lesson(
        &mut self,
        lesson_id: &str,
        name: &str,
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.attach_tag_to_lesson(lesson_id, name)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn detach_tag_from_lesson(
        &mut self,
        lesson_id: &str,
        tag_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        let detail = self.db.detach_tag_from_lesson(lesson_id, tag_id)?;
        self.hydrate_lesson_assets(detail)
    }

    pub fn delete_lesson(&self, id: &str) -> Result<(), VaultError> {
        // Per ADR-0003, deleting a Lesson NEVER touches Asset files on disk.
        self.db.delete_lesson(id)?;
        Ok(())
    }

    pub fn add_prop(&self, lesson_id: &str, label: &str) -> Result<PropItem, VaultError> {
        Ok(self.db.add_prop(lesson_id, label)?)
    }

    pub fn update_prop(&self, id: &str, label: &str) -> Result<PropItem, VaultError> {
        Ok(self.db.update_prop(id, label)?)
    }

    pub fn reorder_props(
        &mut self,
        lesson_id: &str,
        ordered_ids: &[String],
    ) -> Result<Vec<PropItem>, VaultError> {
        Ok(self.db.reorder_props(lesson_id, ordered_ids)?)
    }

    pub fn delete_prop(&self, id: &str) -> Result<(), VaultError> {
        Ok(self.db.delete_prop(id)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::config::VaultConfigStore;
    use tempfile::TempDir;

    #[test]
    fn creates_empty_self_contained_vault_in_selected_folder() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MyTeachingVault");

        let vault = Vault::create(&vault_root).expect("create vault");

        assert!(vault_root.join(VAULT_DB_FILENAME).exists());
        assert!(vault_root.join(VAULT_ASSETS_DIRNAME).is_dir());
        assert_eq!(
            vault.journal_mode().expect("journal mode").to_lowercase(),
            "wal"
        );
        assert!(vault.foreign_keys_enabled().expect("foreign keys"));
        assert!(vault.migration_version().expect("migration version") >= 2);

        let info = vault.info().expect("vault info");
        assert_eq!(info.name, "MyTeachingVault");
        assert_eq!(info.theme_count, 0);
        assert_eq!(info.lesson_count, 0);
        assert_eq!(info.asset_count, 0);
    }

    #[test]
    fn rejects_creating_a_vault_where_one_already_exists() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ExistingVault");
        Vault::create(&vault_root).expect("first create");

        let err = Vault::create(&vault_root).err().expect("expected error");
        assert!(matches!(err, VaultError::AlreadyExists(_)));
    }

    #[test]
    fn reopens_existing_vault_and_preserves_persisted_metadata() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PersistedVault");

        let v1 = {
            let vault = Vault::create(&vault_root).expect("create vault");
            vault
                .conn()
                .execute(
                    "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('t1', 'Weather & Seasons', 'sun', 'amber', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    [],
                )
                .expect("insert theme");
            vault.migration_version().expect("version")
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        assert_eq!(reopened.migration_version().expect("version"), v1);
        assert!(reopened.foreign_keys_enabled().expect("foreign keys"));
        let info = reopened.info().expect("vault info");
        assert_eq!(info.name, "PersistedVault");
        assert_eq!(info.theme_count, 1);
        assert_eq!(info.lesson_count, 0);
    }

    #[test]
    fn opening_non_vault_or_missing_folder_returns_typed_error() {
        let dir = TempDir::new().expect("temp dir");
        let empty_dir = dir.path().join("NotAVault");
        std::fs::create_dir_all(&empty_dir).expect("create dir");

        let invalid = Vault::open(&empty_dir).err().expect("expected invalid");
        assert!(matches!(invalid, VaultError::InvalidVault(_)));

        let missing_path = dir.path().join("MissingVault");
        let missing = Vault::open(&missing_path)
            .err()
            .expect("expected missing");
        assert!(matches!(missing, VaultError::VaultNotFound(_)));
        assert_eq!(
            missing.to_string(),
            format!("Vault folder does not exist: {}", missing_path.display())
        );
    }

    #[test]
    fn flattened_vault_error_messages_omit_database_error_prefix() {
        let validation = VaultError::Validation("Theme name cannot be empty.".to_string());
        assert_eq!(
            validation.to_string(),
            "Validation error: Theme name cannot be empty."
        );
        assert!(!validation.to_string().contains("Database error"));

        let not_found = VaultError::NotFound("Lesson not found: l1".to_string());
        assert_eq!(not_found.to_string(), "Not found: Lesson not found: l1");
        assert!(!not_found.to_string().contains("Database error"));

        let sqlite = VaultError::Sqlite(rusqlite::Error::InvalidQuery);
        assert!(sqlite.to_string().starts_with("SQLite error: "));
        assert!(!sqlite.to_string().contains("Database error"));
    }

    #[test]
    fn enforces_foreign_keys_and_stateless_props_schema() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("SchemaVault")).expect("create vault");

        // Foreign key enforcement: inserting a prop for a nonexistent lesson must fail
        let fk_err = vault.conn().execute(
            "INSERT INTO props (id, lesson_id, label, sort_order, created_at)
             VALUES ('p1', 'nonexistent-lesson', 'Tambourine', 0, '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(fk_err.is_err(), "expected FK constraint violation");

        // Props table must not have an is_checked column
        let mut stmt = vault
            .conn()
            .prepare("PRAGMA table_info(props)")
            .expect("pragma table_info");
        let columns: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("query columns")
            .collect::<Result<_, _>>()
            .expect("collect columns");
        assert!(!columns.iter().any(|c| c == "is_checked"));
    }

    #[test]
    fn migrates_v1_vault_to_v2_reusable_assets_preserving_covers_links_and_themes() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV1Vault");
        std::fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME)).expect("create vault dir");
        let db_path = vault_root.join(VAULT_DB_FILENAME);

        // Build a genuine v1 database using only 0001_initial.sql
        {
            let conn = Connection::open(&db_path).expect("open raw v1");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("fk on");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("create schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql"))
                .expect("apply v1 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("record v1");

            conn.execute(
                "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                 VALUES ('t1', 'Christmas', 'sparkles', 'rose', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
                        ('t2', 'Music', 'music', 'violet', 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert themes");

            conn.execute(
                "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
                 VALUES ('l1', 'Jingle Bells', 'Sing loud', NULL, '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z')",
                [],
            )
            .expect("insert lesson");

            conn.execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES ('l1', 't1'), ('l1', 't2')",
                [],
            )
            .expect("link lesson themes");

            conn.execute(
                "INSERT INTO assets (id, lesson_id, filename, relative_path, mime_type, kind, size_bytes, created_at)
                 VALUES ('a1', 'l1', 'bells.pdf', 'assets/l1/bells.pdf', 'application/pdf', 'pdf', 1024, '2026-01-02T01:00:00Z'),
                        ('a2', 'l1', 'cover.png', 'assets/l1/cover.png', 'image/png', 'image', 2048, '2026-01-02T02:00:00Z')",
                [],
            )
            .expect("insert v1 assets");

            conn.execute(
                "UPDATE lessons SET cover_asset_id = 'a2' WHERE id = 'l1'",
                [],
            )
            .expect("set explicit cover");
        }

        // Opening via Vault::open must run v2 migration cleanly with FK intact
        let vault = Vault::open(&vault_root).expect("open and migrate to v2");
        assert_eq!(vault.migration_version().expect("version"), 2);
        assert!(vault
            .foreign_keys_enabled()
            .expect("fk enabled after migration"));

        let detail = vault.get_lesson("l1").expect("get migrated lesson");
        assert_eq!(detail.summary.cover_asset_id.as_deref(), Some("a2"));
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].id, "a1");
        assert_eq!(detail.assets[1].id, "a2");

        // Verify v2 columns and backfilled asset_themes / lesson_assets
        let (title, notes): (String, String) = vault
            .conn()
            .query_row(
                "SELECT title, notes_markdown FROM assets WHERE id = 'a1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("query migrated asset v2 cols");
        assert_eq!(title, "bells.pdf");
        assert_eq!(notes, "");

        let asset_theme_count: i64 = vault
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM asset_themes WHERE asset_id = 'a1'",
                [],
                |row| row.get(0),
            )
            .expect("count backfilled asset_themes");
        assert_eq!(asset_theme_count, 2);
    }

    #[test]
    fn enforces_v2_asset_file_vs_text_check_constraints() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("CheckVault")).expect("create vault");

        // Text asset with NULL filename & relative_path succeeds
        vault
            .conn()
            .execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
                 VALUES ('txt1', 'Freeze Dance', 'Stop when music stops', NULL, NULL, 'text/markdown', 'text', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert valid text asset");

        // Text asset with non-null filename must fail CHECK
        let bad_text = vault.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('txt2', 'Bad Text', '', 'bad.txt', NULL, 'text/markdown', 'text', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(bad_text.is_err(), "text asset with filename must fail CHECK");

        // File asset with NULL relative_path must fail CHECK
        let bad_file = vault.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('pdf1', 'Bad PDF', '', 'sheet.pdf', NULL, 'application/pdf', 'pdf', 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(
            bad_file.is_err(),
            "file asset without relative_path must fail CHECK"
        );
    }

    #[test]
    fn nav_selection_round_trips_camel_case_json_and_rejects_unknown_kind() {
        let all: NavSelection = serde_json::from_str(r#"{"kind":"all"}"#).expect("deserialize all");
        assert_eq!(all, NavSelection::All);
        assert_eq!(
            serde_json::to_value(&all).expect("serialize all"),
            serde_json::json!({ "kind": "all" })
        );

        let unassigned: NavSelection =
            serde_json::from_str(r#"{"kind":"unassigned"}"#).expect("deserialize unassigned");
        assert_eq!(unassigned, NavSelection::Unassigned);
        assert_eq!(
            serde_json::to_value(&unassigned).expect("serialize unassigned"),
            serde_json::json!({ "kind": "unassigned" })
        );

        let theme: NavSelection =
            serde_json::from_str(r#"{"kind":"theme","themeId":"theme-1"}"#)
                .expect("deserialize theme");
        assert_eq!(
            theme,
            NavSelection::Theme {
                theme_id: "theme-1".to_string(),
            }
        );
        assert_eq!(
            serde_json::to_value(&theme).expect("serialize theme"),
            serde_json::json!({ "kind": "theme", "themeId": "theme-1" })
        );

        let bad_kind = serde_json::from_str::<NavSelection>(r#"{"kind":"archived"}"#);
        assert!(bad_kind.is_err(), "unknown NavSelection kind must fail");

        let snake_field =
            serde_json::from_str::<NavSelection>(r#"{"kind":"theme","theme_id":"theme-1"}"#);
        assert!(
            snake_field.is_err(),
            "NavSelection must require camelCase themeId on wire"
        );
    }

    #[test]
    fn structured_vault_input_structs_deserialize_camel_case_with_defaults() {
        let create_theme_min: CreateThemeInput =
            serde_json::from_str(r#"{"name":"Music"}"#).expect("minimal CreateThemeInput");
        assert_eq!(
            create_theme_min,
            CreateThemeInput {
                name: "Music".to_string(),
                icon: String::new(),
                color: String::new(),
            }
        );

        let update_theme_min: UpdateThemeInput =
            serde_json::from_str(r#"{"id":"t1","name":"Music"}"#)
                .expect("minimal UpdateThemeInput");
        assert_eq!(
            update_theme_min,
            UpdateThemeInput {
                id: "t1".to_string(),
                name: "Music".to_string(),
                icon: None,
                color: None,
            }
        );

        let update_theme: UpdateThemeInput = serde_json::from_str(
            r#"{"id":"t1","name":"Music","icon":"music","color":"violet"}"#,
        )
        .expect("UpdateThemeInput");
        assert_eq!(
            update_theme,
            UpdateThemeInput {
                id: "t1".to_string(),
                name: "Music".to_string(),
                icon: Some("music".to_string()),
                color: Some("violet".to_string()),
            }
        );

        let list_lessons_min: ListLessonsInput =
            serde_json::from_str(r#"{"filter":{"kind":"unassigned"}}"#)
                .expect("minimal ListLessonsInput");
        assert_eq!(
            list_lessons_min,
            ListLessonsInput {
                filter: NavSelection::Unassigned,
                tag_id: None,
                search_query: None,
            }
        );
        let list_lessons_full: ListLessonsInput = serde_json::from_str(
            r#"{"filter":{"kind":"theme","themeId":"t1"},"tagId":"tag-1","searchQuery":"rain"}"#,
        )
        .expect("full ListLessonsInput");
        assert_eq!(
            list_lessons_full,
            ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: "t1".to_string(),
                },
                tag_id: Some("tag-1".to_string()),
                search_query: Some("rain".to_string()),
            }
        );

        let create_lesson_min: CreateLessonInput =
            serde_json::from_str(r#"{"title":"Rainstorm"}"#).expect("minimal CreateLessonInput");
        assert_eq!(
            create_lesson_min,
            CreateLessonInput {
                title: "Rainstorm".to_string(),
                theme_ids: vec![],
            }
        );
        let create_lesson_full: CreateLessonInput =
            serde_json::from_str(r#"{"title":"Rainstorm","themeIds":["t1","t2"]}"#)
                .expect("full CreateLessonInput");
        assert_eq!(create_lesson_full.theme_ids, vec!["t1", "t2"]);

        let from_assets_inherit: CreateLessonFromAssetsInput =
            serde_json::from_str(r#"{"assetIds":["a1","a2"]}"#)
                .expect("inherit CreateLessonFromAssetsInput");
        assert_eq!(
            from_assets_inherit,
            CreateLessonFromAssetsInput {
                asset_ids: vec!["a1".to_string(), "a2".to_string()],
                theme_ids: None,
            }
        );
        let from_assets_explicit_empty: CreateLessonFromAssetsInput =
            serde_json::from_str(r#"{"assetIds":["a1"],"themeIds":[]}"#)
                .expect("explicit empty themeIds");
        assert_eq!(from_assets_explicit_empty.theme_ids, Some(vec![]));

        let update_lesson_min: UpdateLessonInput =
            serde_json::from_str(r#"{"id":"l1"}"#).expect("minimal UpdateLessonInput");
        assert_eq!(
            update_lesson_min,
            UpdateLessonInput {
                id: "l1".to_string(),
                title: None,
                aims_markdown: None,
            }
        );
        let update_lesson_aims: UpdateLessonInput =
            serde_json::from_str(r#"{"id":"l1","aimsMarkdown":"Sing together"}"#)
                .expect("partial UpdateLessonInput");
        assert_eq!(update_lesson_aims.title, None);
        assert_eq!(
            update_lesson_aims.aims_markdown.as_deref(),
            Some("Sing together")
        );

        let list_assets_min: ListAssetsInput =
            serde_json::from_str(r#"{"filter":{"kind":"all"}}"#).expect("minimal ListAssetsInput");
        assert_eq!(
            list_assets_min,
            ListAssetsInput {
                filter: NavSelection::All,
                tag_ids: vec![],
                kind: None,
                unused_only: false,
                search_query: None,
            }
        );
        let list_assets_full: ListAssetsInput = serde_json::from_str(
            r#"{"filter":{"kind":"theme","themeId":"t1"},"tagIds":["g1"],"kind":"pdf","unusedOnly":true,"searchQuery":"star"}"#,
        )
        .expect("full ListAssetsInput");
        assert_eq!(
            list_assets_full,
            ListAssetsInput {
                filter: NavSelection::Theme {
                    theme_id: "t1".to_string(),
                },
                tag_ids: vec!["g1".to_string()],
                kind: Some(AssetKind::Pdf),
                unused_only: true,
                search_query: Some("star".to_string()),
            }
        );

        let create_text_min: CreateTextAssetInput =
            serde_json::from_str(r#"{"title":"Freeze Dance"}"#)
                .expect("minimal CreateTextAssetInput");
        assert_eq!(
            create_text_min,
            CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: String::new(),
                theme_ids: None,
                tag_names: vec![],
                lesson_id: None,
            }
        );
        let create_text_full: CreateTextAssetInput = serde_json::from_str(
            r#"{"title":"Freeze Dance","notesMarkdown":"Pause!","themeIds":["t1"],"tagNames":["Game"],"lessonId":"l1"}"#,
        )
        .expect("full CreateTextAssetInput");
        assert_eq!(create_text_full.notes_markdown, "Pause!");
        assert_eq!(create_text_full.theme_ids, Some(vec!["t1".to_string()]));
        assert_eq!(create_text_full.tag_names, vec!["Game"]);
        assert_eq!(create_text_full.lesson_id.as_deref(), Some("l1"));

        let update_asset_min: UpdateAssetInput =
            serde_json::from_str(r#"{"id":"a1"}"#).expect("minimal UpdateAssetInput");
        assert_eq!(
            update_asset_min,
            UpdateAssetInput {
                id: "a1".to_string(),
                title: None,
                notes_markdown: None,
            }
        );
        let update_asset_notes: UpdateAssetInput =
            serde_json::from_str(r#"{"id":"a1","notesMarkdown":"Updated"}"#)
                .expect("partial UpdateAssetInput");
        assert_eq!(update_asset_notes.title, None);
        assert_eq!(update_asset_notes.notes_markdown.as_deref(), Some("Updated"));

        let bulk_min: BulkUpdateAssetMetadataInput =
            serde_json::from_str(r#"{"assetIds":["a1"]}"#)
                .expect("minimal BulkUpdateAssetMetadataInput");
        assert_eq!(
            bulk_min,
            BulkUpdateAssetMetadataInput {
                asset_ids: vec!["a1".to_string()],
                tag_names: vec![],
                theme_ids: vec![],
            }
        );
        let bulk_full: BulkUpdateAssetMetadataInput = serde_json::from_str(
            r#"{"assetIds":["a1","a2"],"tagNames":["Craft"],"themeIds":["t1"]}"#,
        )
        .expect("full BulkUpdateAssetMetadataInput");
        assert_eq!(bulk_full.asset_ids, vec!["a1", "a2"]);
        assert_eq!(bulk_full.tag_names, vec!["Craft"]);
        assert_eq!(bulk_full.theme_ids, vec!["t1"]);
    }

    #[test]
    fn config_store_persists_and_reloads_last_vault_path() {
        let dir = TempDir::new().expect("temp dir");
        let store = VaultConfigStore::new(dir.path().to_path_buf());

        assert_eq!(store.load_last_vault_path().expect("load empty"), None);

        let target = PathBuf::from("/Users/teacher/SpringVault");
        store.save_last_vault_path(&target).expect("save");

        assert_eq!(
            store.load_last_vault_path().expect("load saved"),
            Some(target)
        );
    }

    #[test]
    fn theme_crud_and_reorder_persist_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ThemeVault");

        let (senses_id, weather_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");

            let senses = vault
                .create_theme(CreateThemeInput {
                    name: "The Senses".to_string(),
                    icon: "ear".to_string(),
                    color: "amber".to_string(),
                })
                .expect("create senses");
            let weather = vault
                .create_theme(CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "sun".to_string(),
                    color: "sky".to_string(),
                })
                .expect("create weather");

            let renamed = vault
                .update_theme(UpdateThemeInput {
                    id: weather.id.clone(),
                    name: "Weather & Seasons".to_string(),
                    icon: Some("cloud-rain".to_string()),
                    color: Some("teal".to_string()),
                })
                .expect("update weather");
            assert_eq!(renamed.name, "Weather & Seasons");
            assert_eq!(renamed.icon, "cloud-rain");
            assert_eq!(renamed.color, "teal");

            let reordered = vault
                .reorder_themes(&[weather.id.clone(), senses.id.clone()])
                .expect("reorder");
            assert_eq!(reordered[0].id, weather.id);
            assert_eq!(reordered[1].id, senses.id);

            (senses.id, weather.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let themes = reopened.list_themes().expect("list themes after reopen");
        assert_eq!(themes.len(), 2);
        assert_eq!(themes[0].id, weather_id);
        assert_eq!(themes[0].name, "Weather & Seasons");
        assert_eq!(themes[0].icon, "cloud-rain");
        assert_eq!(themes[0].color, "teal");
        assert_eq!(themes[0].sort_order, 0);

        assert_eq!(themes[1].id, senses_id);
        assert_eq!(themes[1].name, "The Senses");
        assert_eq!(themes[1].sort_order, 1);
        assert_eq!(reopened.info().expect("info").theme_count, 2);
    }

    #[test]
    fn deleting_theme_through_vault_preserves_associated_lessons() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("DeleteThemeVault");
        let vault = Vault::create(&vault_root).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Animals".to_string(),
                icon: "paw-print".to_string(),
                color: "emerald".to_string(),
            })
            .expect("create theme");

        vault
            .db()
            .conn()
            .execute(
                "INSERT INTO lessons (id, title, aims_markdown, created_at, updated_at)
                 VALUES ('lesson-1', 'Farm Sounds', 'Recognize animals', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert lesson");
        vault
            .db()
            .conn()
            .execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES ('lesson-1', ?1)",
                [&theme.id],
            )
            .expect("link lesson to theme");

        vault.delete_theme(&theme.id).expect("delete theme");

        assert!(vault.list_themes().expect("list themes").is_empty());
        let info = vault.info().expect("vault info");
        assert_eq!(info.theme_count, 0);
        assert_eq!(info.lesson_count, 1);

        let remaining_links: i64 = vault
            .db()
            .conn()
            .query_row("SELECT COUNT(*) FROM lesson_themes", [], |row| row.get(0))
            .expect("count links");
        assert_eq!(remaining_links, 0);
    }

    #[test]
    fn lesson_crud_and_theme_assignment_persist_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LessonVault");

        let (lesson_id, senses_id, music_id) = {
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

            let created = vault
                .create_lesson(CreateLessonInput {
                    title: "Untitled Lesson".to_string(),
                    theme_ids: vec![senses.id.clone()],
                })
                .expect("create lesson");
            assert_eq!(created.summary.theme_ids, vec![senses.id.clone()]);

            let updated = vault
                .update_lesson(UpdateLessonInput {
                    id: created.summary.id.clone(),
                    title: Some("Sound Matching".to_string()),
                    aims_markdown: Some("Match sounds to pictures.".to_string()),
                })
                .expect("update lesson");
            assert_eq!(updated.summary.title, "Sound Matching");

            let relinked = vault
                .set_lesson_themes(
                    &created.summary.id,
                    &[senses.id.clone(), music.id.clone()],
                )
                .expect("set lesson themes");
            assert_eq!(
                relinked.summary.theme_ids,
                vec![senses.id.clone(), music.id.clone()]
            );

            (created.summary.id, senses.id, music.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let detail = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(detail.summary.title, "Sound Matching");
        assert_eq!(detail.summary.theme_ids, vec![senses_id, music_id]);
        assert_eq!(reopened.info().expect("info").lesson_count, 1);
    }

    #[test]
    fn deleting_lesson_never_touches_disk_files_and_keeps_assets_in_vault() {
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PreserveAssetVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("worksheet.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 reusable").expect("write pdf");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Craft Collage".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import asset");
        let asset = &imported.assets[0];
        let asset_disk_path = vault
            .root()
            .join(asset.relative_path.as_deref().unwrap());
        assert!(asset_disk_path.is_file());

        // Delete Lesson -> DB lesson row is removed, but Trash is never called and Asset stays intact on disk & in Vault
        vault
            .delete_lesson(&lesson.summary.id)
            .expect("delete lesson");
        assert!(fake_trash.trashed_paths().is_empty());
        assert!(asset_disk_path.is_file());
        assert!(vault.get_lesson(&lesson.summary.id).is_err());

        let remaining_asset = vault.db().get_asset(&asset.id).expect("asset still in vault");
        assert!(remaining_asset.lesson_ids.is_empty());
        assert_eq!(remaining_asset.theme_ids, vec![theme.id]);
        assert_eq!(vault.info().expect("info").lesson_count, 0);
        assert_eq!(vault.info().expect("info").asset_count, 1);
    }

    #[test]
    fn tags_attach_deduplicate_filter_prune_and_persist_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TagVault");

        let (lesson_a_id, lesson_b_id, craft_tag_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let theme = vault
                .create_theme(CreateThemeInput {
                    name: "The Senses".to_string(),
                    icon: "ear".to_string(),
                    color: "amber".to_string(),
                })
                .expect("create theme");

            let lesson_a = vault
                .create_lesson(CreateLessonInput {
                    title: "Texture Collage".to_string(),
                    theme_ids: vec![theme.id.clone()],
                })
                .expect("create lesson a");
            let lesson_b = vault
                .create_lesson(CreateLessonInput {
                    title: "Shake & Sing".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson b");

            let tagged_a = vault
                .attach_tag_to_lesson(&lesson_a.summary.id, "Craft")
                .expect("attach craft to a");
            let craft_id = tagged_a.summary.tags[0].id.clone();

            vault
                .attach_tag_to_lesson(&lesson_b.summary.id, "craft")
                .expect("attach case-variant craft to b");
            let tagged_b = vault
                .attach_tag_to_lesson(&lesson_b.summary.id, "Songs/Tambourins")
                .expect("attach songs to b");
            let songs_id = tagged_b
                .summary
                .tags
                .iter()
                .find(|t| t.name == "Songs/Tambourins")
                .expect("songs tag")
                .id
                .clone();

            // Filtered query through Vault
            let filtered = vault
                .list_lessons(ListLessonsInput {
                    filter: NavSelection::Theme {
                        theme_id: theme.id.clone(),
                    },
                    tag_id: Some(craft_id.clone()),
                    search_query: None,
                })
                .expect("list filtered");
            assert_eq!(filtered.len(), 1);
            assert_eq!(filtered[0].id, lesson_a.summary.id);

            // Detach Songs/Tambourins -> pruned immediately
            vault
                .detach_tag_from_lesson(&lesson_b.summary.id, &songs_id)
                .expect("detach songs");
            let tags_after_prune = vault.list_tags().expect("list tags");
            assert_eq!(tags_after_prune.len(), 1);
            assert_eq!(tags_after_prune[0].id, craft_id);

            (lesson_a.summary.id, lesson_b.summary.id, craft_id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let persisted_tags = reopened.list_tags().expect("list persisted tags");
        assert_eq!(persisted_tags.len(), 1);
        assert_eq!(persisted_tags[0].id, craft_tag_id);
        assert_eq!(persisted_tags[0].name, "Craft");

        let craft_lessons = reopened
            .list_lessons(ListLessonsInput {
                tag_id: Some(craft_tag_id),
                ..Default::default()
            })
            .expect("list craft lessons");
        assert_eq!(craft_lessons.len(), 2);
        let ids: Vec<&str> = craft_lessons.iter().map(|l| l.id.as_str()).collect();
        assert!(ids.contains(&lesson_a_id.as_str()));
        assert!(ids.contains(&lesson_b_id.as_str()));
    }

    #[test]
    fn aims_markdown_round_trips_faithfully_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MarkdownRoundTripVault");

        let markdown = concat!(
            "# Exploring Weather\n\n",
            "Focus on **rain** and *wind* vocabulary.\n\n",
            "- Sing the rain song\n",
            "- Tap fingers on desks\n\n",
            "1. Listen to storm audio\n",
            "2. Draw cloud shapes\n"
        );

        let lesson_id = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let created = vault
                .create_lesson(CreateLessonInput {
                    title: "Rainstorm Sounds".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");

            let updated = vault
                .update_lesson(UpdateLessonInput {
                    id: created.summary.id.clone(),
                    title: None,
                    aims_markdown: Some(markdown.to_string()),
                })
                .expect("save aims_markdown");
            assert_eq!(updated.summary.aims_markdown, markdown);

            created.summary.id
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let fetched = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(fetched.summary.title, "Rainstorm Sounds");
        assert_eq!(fetched.summary.aims_markdown, markdown);

        let listed = reopened
            .list_lessons(ListLessonsInput::default())
            .expect("list lessons");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].aims_markdown, markdown);
    }

    #[test]
    fn props_crud_and_reorder_persist_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PropsVault");

        let lesson_id = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Rhythm Circle".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");

            let p1 = vault
                .add_prop(&lesson.summary.id, "Tambourine")
                .expect("add p1");
            let p2 = vault
                .add_prop(&lesson.summary.id, "Bongo Drums")
                .expect("add p2");
            let p3 = vault
                .add_prop(&lesson.summary.id, "Blindfolds")
                .expect("add p3");

            let renamed = vault
                .update_prop(&p2.id, "Hand Bongo Drums")
                .expect("update p2");
            assert_eq!(renamed.label, "Hand Bongo Drums");

            let reordered = vault
                .reorder_props(&lesson.summary.id, &[p3.id.clone(), p1.id.clone(), p2.id.clone()])
                .expect("reorder props");
            let labels: Vec<&str> = reordered.iter().map(|p| p.label.as_str()).collect();
            assert_eq!(labels, vec!["Blindfolds", "Tambourine", "Hand Bongo Drums"]);

            vault.delete_prop(&p1.id).expect("delete p1");

            lesson.summary.id
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let detail = reopened.get_lesson(&lesson_id).expect("get lesson");
        let labels: Vec<&str> = detail.props.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, vec!["Blindfolds", "Hand Bongo Drums"]);
    }

    #[test]
    fn deleting_lesson_through_vault_cascades_its_props() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CascadePropsVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Listening Walk".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        vault
            .add_prop(&lesson.summary.id, "Tambourine")
            .expect("add p1");
        vault
            .add_prop(&lesson.summary.id, "Blindfolds")
            .expect("add p2");

        vault
            .delete_lesson(&lesson.summary.id)
            .expect("delete lesson");

        let remaining_props: i64 = vault
            .db()
            .conn()
            .query_row("SELECT COUNT(*) FROM props", [], |row| row.get(0))
            .expect("count remaining props");
        assert_eq!(remaining_props, 0);
    }

    #[test]
    fn searches_across_all_five_fields_and_composes_theme_and_tag_filters_after_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("SearchVault");
        let import_dir = dir.path().join("imports");
        std::fs::create_dir_all(&import_dir).expect("create import dir");

        let worksheet_src = import_dir.join("Weather_Flashcards.pdf");
        std::fs::write(&worksheet_src, b"%PDF-1.4 flashcards").expect("write worksheet");
        let audio_src = import_dir.join("Tambourine_Beat.mp3");
        std::fs::write(&audio_src, b"ID3 audio").expect("write audio");

        let (senses_id, weather_id, songs_tag_id, l1_id, l2_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let senses = vault
                .create_theme(CreateThemeInput {
                    name: "The Senses".to_string(),
                    icon: "ear".to_string(),
                    color: "amber".to_string(),
                })
                .expect("create senses");
            let weather = vault
                .create_theme(CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "sun".to_string(),
                    color: "sky".to_string(),
                })
                .expect("create weather");

            let l1 = vault
                .create_lesson(CreateLessonInput {
                    title: "Rhythm Circle".to_string(),
                    theme_ids: vec![senses.id.clone()],
                })
                .expect("create l1");
            vault
                .update_lesson(UpdateLessonInput {
                    id: l1.summary.id.clone(),
                    title: None,
                    aims_markdown: Some("Build **listening** awareness with steady beats.".to_string()),
                })
                .expect("update l1 aims");
            vault
                .add_prop(&l1.summary.id, "Wooden Tambourine")
                .expect("add l1 prop");
            let tagged_l1 = vault
                .attach_tag_to_lesson(&l1.summary.id, "Songs/Tambourins")
                .expect("tag l1");
            let songs_id = tagged_l1.summary.tags[0].id.clone();
            vault
                .import_file_assets(ImportFileAssetsInput {
                    source_paths: vec![audio_src.to_string_lossy().into_owned()],
                    lesson_id: Some(l1.summary.id.clone()),
                    ..Default::default()
                })
                .expect("import l1 audio");

            let l2 = vault
                .create_lesson(CreateLessonInput {
                    title: "Sunny Sky Craft".to_string(),
                    theme_ids: vec![weather.id.clone()],
                })
                .expect("create l2");
            vault
                .update_lesson(UpdateLessonInput {
                    id: l2.summary.id.clone(),
                    title: None,
                    aims_markdown: Some("Cut yellow paper suns and glue onto blue card.".to_string()),
                })
                .expect("update l2 aims");
            vault
                .add_prop(&l2.summary.id, "Safety Scissors")
                .expect("add l2 prop");
            vault
                .attach_tag_to_lesson(&l2.summary.id, "Craft")
                .expect("tag l2");
            vault
                .import_file_assets(ImportFileAssetsInput {
                    source_paths: vec![worksheet_src.to_string_lossy().into_owned()],
                    lesson_id: Some(l2.summary.id.clone()),
                    ..Default::default()
                })
                .expect("import l2 pdf");

            (senses.id, weather.id, songs_id, l1.summary.id, l2.summary.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");

        // Match by imported Asset filename
        let by_asset = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("flashcards.pdf".to_string()),
                ..Default::default()
            })
            .expect("search asset");
        assert_eq!(by_asset.len(), 1);
        assert_eq!(by_asset[0].id, l2_id);

        // Match across multiple fields (prop + tag + asset filename all contain "tambourin") without duplicates
        let by_tambourin = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("TAMBOURIN".to_string()),
                ..Default::default()
            })
            .expect("search tambourin");
        assert_eq!(by_tambourin.len(), 1);
        assert_eq!(by_tambourin[0].id, l1_id);

        // Match by aims_markdown scoped to Theme
        let scoped_aims = reopened
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: weather_id.clone(),
                },
                tag_id: None,
                search_query: Some("yellow paper".to_string()),
            })
            .expect("search weather aims");
        assert_eq!(scoped_aims.len(), 1);
        assert_eq!(scoped_aims[0].id, l2_id);

        // Scoped to wrong Theme returns empty, while Theme + Tag + search returns exact match
        assert!(reopened
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: weather_id,
                },
                tag_id: Some(songs_tag_id.clone()),
                search_query: Some("rhythm".to_string()),
            })
            .expect("wrong theme")
            .is_empty());

        let exact = reopened
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: senses_id,
                },
                tag_id: Some(songs_tag_id),
                search_query: Some("rhythm".to_string()),
            })
            .expect("exact theme + tag + search");
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].id, l1_id);
    }
}
