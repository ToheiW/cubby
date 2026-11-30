mod assets;
mod lessons;
mod migrations;
mod props;
mod tags;
mod themes;

use std::path::Path;

use rusqlite::Connection;
use thiserror::Error;

pub use assets::CreateAssetInput;
pub use lessons::{
    Asset, CreateLessonInput, LessonDetail, LessonFilter, LessonSummary, UpdateLessonInput,
};
pub use props::PropItem;
pub use tags::Tag;
pub use themes::{CreateThemeInput, Theme, UpdateThemeInput};

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Not found: {0}")]
    NotFound(String),
}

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
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let mut conn = Connection::open(path)?;
        configure_connection(&mut conn, true)?;
        migrations::run_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, DbError> {
        let mut conn = Connection::open_in_memory()?;
        configure_connection(&mut conn, false)?;
        migrations::run_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn migration_version(&self) -> Result<i64, DbError> {
        let version = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(version)
    }

    pub fn journal_mode(&self) -> Result<String, DbError> {
        let mode: String = self
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        Ok(mode)
    }

    pub fn foreign_keys_enabled(&self) -> Result<bool, DbError> {
        let enabled: i64 = self
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
        Ok(enabled != 0)
    }

    pub fn stats(&self) -> Result<VaultStats, DbError> {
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

fn configure_connection(conn: &mut Connection, enable_wal: bool) -> Result<(), DbError> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    if enable_wal {
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn opens_fresh_database_with_wal_foreign_keys_and_initial_migration() {
        let dir = TempDir::new().expect("temp dir");
        let db_path = dir.path().join("vault.db");

        let db = Database::open(&db_path).expect("open fresh db");

        assert!(db_path.exists());
        assert_eq!(db.journal_mode().expect("journal mode").to_lowercase(), "wal");
        assert!(db.foreign_keys_enabled().expect("foreign keys"));
        assert!(db.migration_version().expect("migration version") >= 1);
        assert_eq!(
            db.stats().expect("stats"),
            VaultStats {
                theme_count: 0,
                lesson_count: 0,
                asset_count: 0,
            }
        );
    }

    #[test]
    fn reopening_database_is_idempotent_and_preserves_data() {
        let dir = TempDir::new().expect("temp dir");
        let db_path = dir.path().join("vault.db");

        let v1 = {
            let db = Database::open(&db_path).expect("first open");
            db.conn()
                .execute(
                    "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
                     VALUES ('t1', 'The Senses', 'ear', 'amber', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    [],
                )
                .expect("insert theme");
            db.migration_version().expect("version")
        };

        let db = Database::open(&db_path).expect("reopen");
        assert_eq!(db.migration_version().expect("version"), v1);
        assert!(db.foreign_keys_enabled().expect("foreign keys"));
        assert_eq!(db.stats().expect("stats").theme_count, 1);
    }

    #[test]
    fn enforces_foreign_keys_and_stateless_props_schema() {
        let db = Database::open_in_memory().expect("in memory db");

        // Foreign key enforcement: inserting a prop for a nonexistent lesson must fail
        let fk_err = db.conn().execute(
            "INSERT INTO props (id, lesson_id, label, sort_order, created_at)
             VALUES ('p1', 'nonexistent-lesson', 'Tambourine', 0, '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(fk_err.is_err(), "expected FK constraint violation");

        // Props table must not have an is_checked column
        let mut stmt = db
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
}
