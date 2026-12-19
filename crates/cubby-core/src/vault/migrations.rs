use chrono::Utc;
use rusqlite::Connection;

use super::VaultError;

struct Migration {
    version: i64,
    sql: &'static str,
    disable_foreign_keys: bool,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("migrations/0001_initial.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 2,
        sql: include_str!("migrations/0002_reusable_assets.sql"),
        disable_foreign_keys: true,
    },
    Migration {
        version: 3,
        sql: include_str!("migrations/0003_asset_groups.sql"),
        disable_foreign_keys: true,
    },
    Migration {
        version: 4,
        sql: include_str!("migrations/0004_office_asset_kind.sql"),
        disable_foreign_keys: true,
    },
    Migration {
        version: 5,
        sql: include_str!("migrations/0005_weekly_timetable.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 6,
        sql: include_str!("migrations/0006_print_profiles.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 7,
        sql: include_str!("migrations/0007_prep_checklist.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 8,
        sql: include_str!("migrations/0008_school_calendar.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 9,
        sql: include_str!("migrations/0009_peer_sync.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 10,
        sql: include_str!("migrations/0010_classroom_hub.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 11,
        sql: include_str!("migrations/0011_classroom_photo_pruning.sql"),
        disable_foreign_keys: false,
    },
    Migration {
        version: 12,
        sql: include_str!("migrations/0012_lesson_reflections_and_class_pulse.sql"),
        disable_foreign_keys: false,
    },
];

fn verify_foreign_keys(conn: &Connection) -> Result<(), VaultError> {
    let mut stmt = conn.prepare("PRAGMA foreign_key_check")?;
    let mut rows = stmt.query([])?;
    if let Some(row) = rows.next()? {
        let table: String = row.get(0)?;
        let rowid: Option<i64> = row.get(1)?;
        let parent: String = row.get(2)?;
        return Err(VaultError::Validation(format!(
            "Foreign key violation after migration in table '{table}' (rowid {rowid:?}, parent '{parent}')."
        )));
    }
    Ok(())
}

pub(super) fn run_migrations(conn: &mut Connection) -> Result<(), VaultError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
        );",
    )?;

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    for migration in MIGRATIONS {
        if migration.version > current {
            if migration.disable_foreign_keys {
                conn.pragma_update(None, "foreign_keys", "OFF")?;
            }

            let apply_result: Result<(), VaultError> = (|| {
                let tx = conn.transaction()?;
                tx.execute_batch(migration.sql)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                    (migration.version, Utc::now().to_rfc3339()),
                )?;
                tx.commit()?;
                Ok(())
            })();

            if migration.disable_foreign_keys {
                let restore_result = conn.pragma_update(None, "foreign_keys", "ON");
                apply_result?;
                restore_result?;
                verify_foreign_keys(conn)?;
            } else {
                apply_result?;
            }
        }
    }

    Ok(())
}
