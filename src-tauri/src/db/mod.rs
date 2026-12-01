mod assets;
mod lessons;

use std::path::Path;

use rusqlite::Connection;

use crate::vault::VaultError;

pub(crate) use crate::vault::tags;
pub use crate::vault::{CreateThemeInput, NavSelection, PropItem, Tag, Theme, UpdateThemeInput};
pub use assets::{
    Asset, AssetKind, BulkUpdateAssetMetadataInput, CreateAssetInput, CreateTextAssetInput,
    ListAssetsInput, UpdateAssetInput,
};
pub use lessons::{
    CreateLessonFromAssetsInput, CreateLessonInput, LessonDetail, LessonSummary, ListLessonsInput,
    UpdateLessonInput,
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

    pub(crate) fn list_props(&self, lesson_id: &str) -> Result<Vec<PropItem>, VaultError> {
        crate::vault::props::list_props_on_conn(self.conn(), lesson_id)
    }

    pub(crate) fn list_lesson_tags(&self, lesson_id: &str) -> Result<Vec<Tag>, VaultError> {
        crate::vault::tags::list_lesson_tags_on_conn(self.conn(), lesson_id)
    }

    pub(crate) fn list_asset_tags(&self, asset_id: &str) -> Result<Vec<Tag>, VaultError> {
        crate::vault::tags::list_asset_tags_on_conn(self.conn(), asset_id)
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

    pub(crate) fn delete_theme(&self, id: &str) -> Result<(), VaultError> {
        crate::vault::themes::delete_theme_on_conn(self.conn(), id)
    }

    pub(crate) fn add_prop(&self, lesson_id: &str, label: &str) -> Result<PropItem, VaultError> {
        crate::vault::props::add_prop_on_conn(self.conn(), lesson_id, label)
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
}
