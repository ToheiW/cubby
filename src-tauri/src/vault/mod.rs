pub mod assets;
pub mod bundle;
pub mod config;
pub mod trash;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::db::{
    CreateLessonInput, CreateThemeInput, Database, DbError, LessonDetail, LessonFilter,
    LessonSummary, PropItem, Tag, Theme, UpdateLessonInput, UpdateThemeInput,
};
use crate::vault::trash::{SystemTrashAdapter, TrashAdapter, TrashError};

pub use assets::ImportAssetsResult;
pub use bundle::{BundleExportResult, BundleSizeEstimate, MissingAssetWarning};

pub const VAULT_DB_FILENAME: &str = "vault.db";
pub const VAULT_ASSETS_DIRNAME: &str = "assets";

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("Vault folder does not exist: {0}")]
    NotFound(PathBuf),

    #[error("Selected folder is not an existing Vault (missing vault.db): {0}")]
    InvalidVault(PathBuf),

    #[error("A Vault already exists in this folder: {0}")]
    AlreadyExists(PathBuf),

    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database error: {0}")]
    Db(#[from] DbError),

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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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
            return Err(VaultError::NotFound(root.to_path_buf()));
        }

        let db_path = root.join(VAULT_DB_FILENAME);
        if !db_path.is_file() {
            return Err(VaultError::InvalidVault(root.to_path_buf()));
        }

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

    pub fn with_trash_adapter(mut self, trash: Arc<dyn TrashAdapter>) -> Self {
        self.trash = trash;
        self
    }

    pub fn lesson_assets_dir(&self, lesson_id: &str) -> PathBuf {
        self.root.join(VAULT_ASSETS_DIRNAME).join(lesson_id)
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

    pub fn list_lessons(
        &self,
        filter: LessonFilter,
        tag_id: Option<&str>,
        search_query: Option<&str>,
    ) -> Result<Vec<LessonSummary>, VaultError> {
        let mut summaries = self.db.list_lessons(filter, tag_id, search_query)?;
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
        // Ensure lesson exists before touching disk
        let _ = self.db.get_lesson(id)?;

        let asset_dir = self.lesson_assets_dir(id);
        if asset_dir.exists() {
            self.trash.trash_path(&asset_dir)?;
        }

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

        {
            let vault = Vault::create(&vault_root).expect("create vault");
            vault
                .db()
                .conn()
                .execute(
                    "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('t1', 'Weather & Seasons', 'sun', 'amber', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    [],
                )
                .expect("insert theme");
        }

        let reopened = Vault::open(&vault_root).expect("reopen vault");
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

        let missing = Vault::open(&dir.path().join("MissingVault"))
            .err()
            .expect("expected missing");
        assert!(matches!(missing, VaultError::NotFound(_)));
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
                    icon: "cloud-rain".to_string(),
                    color: "teal".to_string(),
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
    fn deleting_lesson_removes_db_row_and_moves_asset_folder_to_trash_when_present() {
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TrashLessonVault");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let with_assets = vault
            .create_lesson(CreateLessonInput {
                title: "Craft Collage".to_string(),
                theme_ids: vec![],
            })
            .expect("create with_assets");
        let without_assets = vault
            .create_lesson(CreateLessonInput {
                title: "Circle Song".to_string(),
                theme_ids: vec![],
            })
            .expect("create without_assets");

        let asset_dir = vault.lesson_assets_dir(&with_assets.summary.id);
        std::fs::create_dir_all(&asset_dir).expect("create lesson asset dir");
        std::fs::write(asset_dir.join("worksheet.pdf"), b"pdf-bytes").expect("write asset file");
        assert!(asset_dir.exists());

        // Delete lesson WITH assets -> moves asset_dir to Trash and removes DB row
        vault
            .delete_lesson(&with_assets.summary.id)
            .expect("delete lesson with assets");
        assert!(!asset_dir.exists());
        assert_eq!(fake_trash.trashed_paths(), vec![asset_dir]);
        assert!(vault.get_lesson(&with_assets.summary.id).is_err());

        // Delete lesson WITHOUT assets -> removes DB row without invoking Trash
        vault
            .delete_lesson(&without_assets.summary.id)
            .expect("delete lesson without assets");
        assert_eq!(fake_trash.trashed_paths().len(), 1);
        assert_eq!(vault.info().expect("info").lesson_count, 0);
    }

    #[test]
    fn deleting_lesson_preserves_db_row_if_trash_adapter_fails() {
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TrashFailVault");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        fake_trash.set_failure(Some("Permission denied".to_string()));
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash);

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Protected Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        let asset_dir = vault.lesson_assets_dir(&lesson.summary.id);
        std::fs::create_dir_all(&asset_dir).expect("create asset dir");

        let err = vault
            .delete_lesson(&lesson.summary.id)
            .err()
            .expect("expected trash error");
        assert!(matches!(err, VaultError::Trash(_)));
        assert!(asset_dir.exists());
        assert!(vault.get_lesson(&lesson.summary.id).is_ok());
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
                .list_lessons(
                    LessonFilter::Theme {
                        theme_id: theme.id.clone(),
                    },
                    Some(&craft_id),
                    None,
                )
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
            .list_lessons(LessonFilter::All, Some(&craft_tag_id), None)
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
            .list_lessons(LessonFilter::All, None, None)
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
                .import_assets(&l1.summary.id, &[audio_src.clone()])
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
                .import_assets(&l2.summary.id, &[worksheet_src.clone()])
                .expect("import l2 pdf");

            (senses.id, weather.id, songs_id, l1.summary.id, l2.summary.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");

        // Match by imported Asset filename
        let by_asset = reopened
            .list_lessons(LessonFilter::All, None, Some("flashcards.pdf"))
            .expect("search asset");
        assert_eq!(by_asset.len(), 1);
        assert_eq!(by_asset[0].id, l2_id);

        // Match across multiple fields (prop + tag + asset filename all contain "tambourin") without duplicates
        let by_tambourin = reopened
            .list_lessons(LessonFilter::All, None, Some("TAMBOURIN"))
            .expect("search tambourin");
        assert_eq!(by_tambourin.len(), 1);
        assert_eq!(by_tambourin[0].id, l1_id);

        // Match by aims_markdown scoped to Theme
        let scoped_aims = reopened
            .list_lessons(
                LessonFilter::Theme {
                    theme_id: weather_id.clone(),
                },
                None,
                Some("yellow paper"),
            )
            .expect("search weather aims");
        assert_eq!(scoped_aims.len(), 1);
        assert_eq!(scoped_aims[0].id, l2_id);

        // Scoped to wrong Theme returns empty, while Theme + Tag + search returns exact match
        assert!(reopened
            .list_lessons(
                LessonFilter::Theme {
                    theme_id: weather_id,
                },
                Some(&songs_tag_id),
                Some("rhythm"),
            )
            .expect("wrong theme")
            .is_empty());

        let exact = reopened
            .list_lessons(
                LessonFilter::Theme {
                    theme_id: senses_id,
                },
                Some(&songs_tag_id),
                Some("rhythm"),
            )
            .expect("exact theme + tag + search");
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].id, l1_id);
    }
}
