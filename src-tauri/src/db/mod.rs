mod assets;
mod lessons;
mod migrations;
mod props;
mod tags;
mod themes;

use std::path::Path;

use rusqlite::Connection;
use thiserror::Error;

pub use assets::{Asset, AssetFilter, CreateAssetInput, CreateTextAssetInput, UpdateAssetInput};
pub use lessons::{
    CreateLessonInput, LessonDetail, LessonFilter, LessonSummary, UpdateLessonInput,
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

    #[test]
    fn migrates_v1_database_to_v2_reusable_assets_preserving_covers_links_and_themes() {
        let dir = TempDir::new().expect("temp dir");
        let db_path = dir.path().join("legacy_v1.db");

        // Build a genuine v1 database using only 0001_initial.sql
        {
            let conn = Connection::open(&db_path).expect("open raw v1");
            conn.pragma_update(None, "foreign_keys", "ON").expect("fk on");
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

        // Opening via Database::open must run v2 migration cleanly with FK intact
        let db = Database::open(&db_path).expect("open and migrate to v2");
        assert_eq!(db.migration_version().expect("version"), 2);
        assert!(db.foreign_keys_enabled().expect("fk enabled after migration"));

        let detail = db.get_lesson("l1").expect("get migrated lesson");
        assert_eq!(detail.summary.cover_asset_id.as_deref(), Some("a2"));
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].id, "a1");
        assert_eq!(detail.assets[1].id, "a2");

        // Verify v2 columns and backfilled asset_themes / lesson_assets
        let (title, notes): (String, String) = db
            .conn()
            .query_row(
                "SELECT title, notes_markdown FROM assets WHERE id = 'a1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("query migrated asset v2 cols");
        assert_eq!(title, "bells.pdf");
        assert_eq!(notes, "");

        let asset_theme_count: i64 = db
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
        let db = Database::open_in_memory().expect("in memory db");

        // Text asset with NULL filename & relative_path succeeds
        db.conn()
            .execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
                 VALUES ('txt1', 'Freeze Dance', 'Stop when music stops', NULL, NULL, 'text/markdown', 'text', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert valid text asset");

        // Text asset with non-null filename must fail CHECK
        let bad_text = db.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('txt2', 'Bad Text', '', 'bad.txt', NULL, 'text/markdown', 'text', 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(bad_text.is_err(), "text asset with filename must fail CHECK");

        // File asset with NULL relative_path must fail CHECK
        let bad_file = db.conn().execute(
            "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
             VALUES ('pdf1', 'Bad PDF', '', 'sheet.pdf', NULL, 'application/pdf', 'pdf', 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        );
        assert!(bad_file.is_err(), "file asset without relative_path must fail CHECK");
    }
}
