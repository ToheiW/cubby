mod assets;

use std::path::Path;

use rusqlite::Connection;

use crate::vault::VaultError;

pub(crate) use crate::vault::tags;
pub use crate::vault::{
    CreateLessonFromAssetsInput, CreateLessonInput, CreateThemeInput, LessonDetail, LessonSummary,
    ListLessonsInput, NavSelection, PropItem, Tag, Theme, UpdateLessonInput, UpdateThemeInput,
};
pub use assets::{
    Asset, AssetKind, BulkUpdateAssetMetadataInput, CreateAssetInput, CreateTextAssetInput,
    ListAssetsInput, UpdateAssetInput,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultStats {
    pub theme_count: usize,
    pub lesson_count: usize,
    pub asset_count: usize,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, VaultError> {
        let mut conn = Connection::open(path)?;
        configure_connection(&mut conn, true)?;
        crate::vault::migrations::run_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, VaultError> {
        let mut conn = Connection::open_in_memory()?;
        configure_connection(&mut conn, false)?;
        crate::vault::migrations::run_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn migration_version(&self) -> Result<i64, VaultError> {
        let version = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(version)
    }

    pub fn journal_mode(&self) -> Result<String, VaultError> {
        let mode: String = self
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        Ok(mode)
    }

    pub fn foreign_keys_enabled(&self) -> Result<bool, VaultError> {
        let enabled: i64 = self
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
        Ok(enabled != 0)
    }

    pub fn stats(&self) -> Result<VaultStats, VaultError> {
        let theme_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM themes", [], |row| row.get(0))?;
        let lesson_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM lessons", [], |row| row.get(0))?;
        let asset_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM assets", [], |row| row.get(0))?;

        Ok(VaultStats {
            theme_count: theme_count as usize,
            lesson_count: lesson_count as usize,
            asset_count: asset_count as usize,
        })
    }

    pub(crate) fn list_asset_tags(&self, asset_id: &str) -> Result<Vec<Tag>, VaultError> {
        crate::vault::tags::list_asset_tags_on_conn(self.conn(), asset_id)
    }

    pub(crate) fn get_lesson(&self, id: &str) -> Result<LessonDetail, VaultError> {
        crate::vault::lessons::get_lesson_with_assets_on_conn(self.conn(), id, |lesson_id| {
            self.list_lesson_assets(lesson_id)
        })
    }
}

fn configure_connection(conn: &mut Connection, enable_wal: bool) -> Result<(), VaultError> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    if enable_wal {
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    }
    Ok(())
}

#[cfg(test)]
impl Database {
    pub(crate) fn list_themes(&self) -> Result<Vec<Theme>, VaultError> {
        crate::vault::themes::list_themes_on_conn(self.conn())
    }

    pub(crate) fn create_theme(&self, input: CreateThemeInput) -> Result<Theme, VaultError> {
        crate::vault::themes::create_theme_on_conn(self.conn(), input)
    }

    pub(crate) fn list_tags(&self) -> Result<Vec<Tag>, VaultError> {
        crate::vault::tags::list_tags_on_conn(self.conn())
    }

    pub(crate) fn attach_tag_to_lesson(
        &mut self,
        lesson_id: &str,
        name: &str,
    ) -> Result<LessonDetail, VaultError> {
        let _ = self.get_lesson(lesson_id)?;
        crate::vault::tags::attach_tag_to_lesson_on_conn(self.conn_mut(), lesson_id, name)?;
        self.get_lesson(lesson_id)
    }

    pub(crate) fn create_lesson(
        &mut self,
        input: CreateLessonInput,
    ) -> Result<LessonDetail, VaultError> {
        let id = crate::vault::lessons::create_lesson_on_conn(self.conn_mut(), input)?;
        self.get_lesson(&id)
    }

    pub(crate) fn set_lesson_cover_asset(
        &self,
        lesson_id: &str,
        asset_id: Option<&str>,
    ) -> Result<LessonDetail, VaultError> {
        let _ = self.get_lesson(lesson_id)?;
        let target_asset = match asset_id {
            Some(target_id) => Some(self.get_asset(target_id)?),
            None => None,
        };
        crate::vault::lessons::update_lesson_cover_asset_on_conn(
            self.conn(),
            lesson_id,
            target_asset.as_ref(),
        )?;
        self.get_lesson(lesson_id)
    }
}
