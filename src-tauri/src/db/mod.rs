mod assets;
mod lessons;
mod props;
mod tags;
mod themes;

use std::path::Path;

use rusqlite::Connection;

use crate::vault::VaultError;

pub use crate::vault::NavSelection;
pub use assets::{
    Asset, AssetKind, BulkUpdateAssetMetadataInput, CreateAssetInput, CreateTextAssetInput,
    ListAssetsInput, UpdateAssetInput,
};
pub use lessons::{
    CreateLessonFromAssetsInput, CreateLessonInput, LessonDetail, LessonSummary, ListLessonsInput,
    UpdateLessonInput,
};
pub use props::PropItem;
pub use tags::Tag;
pub use themes::{CreateThemeInput, Theme, UpdateThemeInput};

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
}

fn configure_connection(conn: &mut Connection, enable_wal: bool) -> Result<(), VaultError> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    if enable_wal {
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    }
    Ok(())
}
