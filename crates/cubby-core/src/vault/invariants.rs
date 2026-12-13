use std::collections::HashSet;

use rusqlite::{params_from_iter, Connection};

use crate::vault::VaultError;

/// Maximum number of bound IDs per SQLite `IN (?, ?, ...)` clause so large
/// Vaults stay well below `SQLITE_MAX_VARIABLE_NUMBER` (default 999 / 32766).
pub(in crate::vault) const SQLITE_IN_CHUNK_SIZE: usize = 500;

pub(in crate::vault) fn sql_placeholders(count: usize) -> String {
    if count == 0 {
        return String::new();
    }
    let mut out = String::with_capacity(count * 2 - 1);
    for i in 0..count {
        if i > 0 {
            out.push(',');
        }
        out.push('?');
    }
    out
}

pub(in crate::vault) fn ensure_themes_exist(
    conn: &Connection,
    theme_ids: &[String],
) -> Result<(), VaultError> {
    if theme_ids.is_empty() {
        return Ok(());
    }

    let mut existing = HashSet::with_capacity(theme_ids.len());
    for chunk in theme_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let placeholders = sql_placeholders(chunk.len());
        let sql = format!("SELECT id FROM themes WHERE id IN ({placeholders})");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| row.get::<_, String>(0))?;
        for row in rows {
            existing.insert(row?);
        }
    }

    for theme_id in theme_ids {
        if !existing.contains(theme_id) {
            return Err(VaultError::NotFound(format!("Theme not found: {theme_id}")));
        }
    }

    Ok(())
}

fn touch_table<S: AsRef<str>>(
    conn: &Connection,
    table: &str,
    ids: &[S],
    now: &str,
) -> Result<(), VaultError> {
    if ids.is_empty() {
        return Ok(());
    }

    for chunk in ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let placeholders = sql_placeholders(chunk.len());
        let sql = format!("UPDATE {table} SET updated_at = ? WHERE id IN ({placeholders})");
        let mut params_vec: Vec<&str> = Vec::with_capacity(chunk.len() + 1);
        params_vec.push(now);
        for id in chunk {
            params_vec.push(id.as_ref());
        }
        conn.execute(&sql, params_from_iter(params_vec))?;
    }

    Ok(())
}

pub(in crate::vault) fn touch_lessons<S: AsRef<str>>(
    conn: &Connection,
    lesson_ids: &[S],
    now: &str,
) -> Result<(), VaultError> {
    touch_table(conn, "lessons", lesson_ids, now)
}

pub(in crate::vault) fn touch_assets<S: AsRef<str>>(
    conn: &Connection,
    asset_ids: &[S],
    now: &str,
) -> Result<(), VaultError> {
    touch_table(conn, "assets", asset_ids, now)
}

pub(in crate::vault) fn touch_asset_groups<S: AsRef<str>>(
    conn: &Connection,
    group_ids: &[S],
    now: &str,
) -> Result<(), VaultError> {
    touch_table(conn, "asset_groups", group_ids, now)
}
