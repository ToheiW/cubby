use chrono::Utc;
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::lessons::{dedup_ids, escape_like_pattern};
use crate::db::tags::{prune_orphan_tags, upsert_tag_in_tx};
use crate::db::{Database, DbError, LessonDetail, LessonSummary, Tag};

const VALID_KINDS: [&str; 5] = ["image", "pdf", "audio", "text", "other"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub id: String,
    pub title: String,
    pub notes_markdown: String,
    pub filename: Option<String>,
    pub relative_path: Option<String>,
    pub mime_type: String,
    pub kind: String,
    pub size_bytes: i64,
    #[serde(default)]
    pub is_missing: bool,
    pub theme_ids: Vec<String>,
    pub tags: Vec<Tag>,
    pub lesson_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AssetFilter {
    All,
    Unassigned,
    Theme { theme_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateAssetInput {
    pub id: Option<String>,
    pub title: String,
    pub notes_markdown: String,
    pub filename: Option<String>,
    pub relative_path: Option<String>,
    pub mime_type: String,
    pub kind: String,
    pub size_bytes: i64,
    pub theme_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub lesson_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTextAssetInput {
    pub title: String,
    pub notes_markdown: String,
    pub theme_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub lesson_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAssetInput {
    pub id: String,
    pub title: Option<String>,
    pub notes_markdown: Option<String>,
}

struct AssetBaseRow {
    id: String,
    title: String,
    notes_markdown: String,
    filename: Option<String>,
    relative_path: Option<String>,
    mime_type: String,
    kind: String,
    size_bytes: i64,
    created_at: String,
    updated_at: String,
}

impl Database {
    pub(crate) fn list_asset_theme_ids(&self, asset_id: &str) -> Result<Vec<String>, DbError> {
        let mut stmt = self.conn().prepare(
            "SELECT t.id
             FROM asset_themes at
             INNER JOIN themes t ON t.id = at.theme_id
             WHERE at.asset_id = ?1
             ORDER BY t.sort_order ASC, t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![asset_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(DbError::from)
    }

    pub(crate) fn list_asset_lesson_ids(&self, asset_id: &str) -> Result<Vec<String>, DbError> {
        let mut stmt = self.conn().prepare(
            "SELECT la.lesson_id
             FROM lesson_assets la
             INNER JOIN lessons l ON l.id = la.lesson_id
             WHERE la.asset_id = ?1
             ORDER BY l.updated_at DESC, l.created_at DESC",
        )?;
        let rows = stmt.query_map(params![asset_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(DbError::from)
    }

    fn hydrate_asset_row(&self, base: AssetBaseRow) -> Result<Asset, DbError> {
        let theme_ids = self.list_asset_theme_ids(&base.id)?;
        let tags = self.list_asset_tags(&base.id)?;
        let lesson_ids = self.list_asset_lesson_ids(&base.id)?;
        Ok(Asset {
            id: base.id,
            title: base.title,
            notes_markdown: base.notes_markdown,
            filename: base.filename,
            relative_path: base.relative_path,
            mime_type: base.mime_type,
            kind: base.kind,
            size_bytes: base.size_bytes,
            is_missing: false,
            theme_ids,
            tags,
            lesson_ids,
            created_at: base.created_at,
            updated_at: base.updated_at,
        })
    }

    pub fn insert_asset(&mut self, input: CreateAssetInput) -> Result<Asset, DbError> {
        if !VALID_KINDS.contains(&input.kind.as_str()) {
            return Err(DbError::Validation(format!(
                "Invalid Asset kind: {}",
                input.kind
            )));
        }

        let is_text = input.kind == "text";
        let (filename, relative_path) = if is_text {
            if input.filename.is_some() || input.relative_path.is_some() {
                return Err(DbError::Validation(
                    "Text Assets cannot have a filename or relative_path.".to_string(),
                ));
            }
            (None, None)
        } else {
            let fname = input
                .filename
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    DbError::Validation("Asset filename cannot be empty.".to_string())
                })?
                .to_string();
            let rpath = input
                .relative_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    DbError::Validation("Asset relative_path cannot be empty.".to_string())
                })?
                .to_string();
            (Some(fname), Some(rpath))
        };

        let trimmed_title = input.title.trim();
        let title = if trimmed_title.is_empty() {
            if let Some(ref fname) = filename {
                fname.clone()
            } else {
                return Err(DbError::Validation(
                    "Asset title cannot be empty.".to_string(),
                ));
            }
        } else {
            trimmed_title.to_string()
        };

        let id = input
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let now = Utc::now().to_rfc3339();
        let mime_type = if input.mime_type.trim().is_empty() {
            if is_text {
                "text/markdown".to_string()
            } else {
                "application/octet-stream".to_string()
            }
        } else {
            input.mime_type.trim().to_string()
        };

        let unique_theme_ids = dedup_ids(&input.theme_ids);

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO assets (
                id, title, notes_markdown, filename, relative_path,
                mime_type, kind, size_bytes, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                title,
                input.notes_markdown,
                filename,
                relative_path,
                mime_type,
                input.kind,
                input.size_bytes,
                now,
                now
            ],
        )?;

        for theme_id in &unique_theme_ids {
            tx.execute(
                "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                params![id, theme_id],
            )?;
        }

        for raw_tag_name in &input.tag_names {
            let trimmed_tag = raw_tag_name.trim();
            if trimmed_tag.is_empty() {
                continue;
            }
            let existing_tag_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
                    params![trimmed_tag],
                    |row| row.get(0),
                )
                .optional()?;

            let tag_id = match existing_tag_id {
                Some(existing_id) => existing_id,
                None => {
                    let new_tag_id = Uuid::new_v4().to_string();
                    tx.execute(
                        "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, ?3)",
                        params![new_tag_id, trimmed_tag, now],
                    )?;
                    new_tag_id
                }
            };

            tx.execute(
                "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
                params![id, tag_id],
            )?;
        }

        if let Some(ref lesson_id) = input.lesson_id {
            let next_sort: i64 = tx.query_row(
                "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
                params![lesson_id],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, id, next_sort, now],
            )?;
            tx.execute(
                "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
                params![now, lesson_id],
            )?;
        }

        tx.commit()?;

        self.get_asset(&id)
    }

    pub fn create_text_asset(&mut self, input: CreateTextAssetInput) -> Result<Asset, DbError> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(DbError::Validation(
                "Asset title cannot be empty.".to_string(),
            ));
        }

        let mut merged_theme_ids = input.theme_ids;
        if let Some(ref lesson_id) = input.lesson_id {
            let lesson = self.get_lesson(lesson_id)?;
            merged_theme_ids.extend(lesson.summary.theme_ids);
        }
        let unique_theme_ids = dedup_ids(&merged_theme_ids);

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO assets (
                id, title, notes_markdown, filename, relative_path,
                mime_type, kind, size_bytes, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, NULL, NULL, 'text/markdown', 'text', 0, ?4, ?5)",
            params![id, title, input.notes_markdown, now, now],
        )?;

        for theme_id in &unique_theme_ids {
            tx.execute(
                "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                params![id, theme_id],
            )?;
        }

        for raw_tag in &input.tag_names {
            let trimmed = raw_tag.trim();
            if trimmed.is_empty() {
                continue;
            }
            let tag_id = upsert_tag_in_tx(&tx, trimmed, &now)?;
            tx.execute(
                "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
                params![id, tag_id],
            )?;
        }

        if let Some(ref lesson_id) = input.lesson_id {
            let next_sort: i64 = tx.query_row(
                "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
                params![lesson_id],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, id, next_sort, now],
            )?;
            tx.execute(
                "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
                params![now, lesson_id],
            )?;
        }

        tx.commit()?;

        self.get_asset(&id)
    }

    pub fn list_assets(
        &self,
        filter: AssetFilter,
        tag_ids: &[String],
        kind: Option<&str>,
        unused_only: bool,
        search_query: Option<&str>,
    ) -> Result<Vec<Asset>, DbError> {
        let mut sql = String::from(
            "SELECT a.id, a.title, a.notes_markdown, a.filename, a.relative_path,
                    a.mime_type, a.kind, a.size_bytes, a.created_at, a.updated_at
             FROM assets a",
        );
        let mut conditions: Vec<String> = Vec::new();
        let mut bind_values: Vec<Value> = Vec::new();

        match filter {
            AssetFilter::All => {}
            AssetFilter::Unassigned => {
                conditions.push(
                    "NOT EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id)"
                        .to_string(),
                );
            }
            AssetFilter::Theme { theme_id } => {
                bind_values.push(Value::Text(theme_id));
                let idx = bind_values.len();
                conditions.push(format!(
                    "EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id AND at.theme_id = ?{idx})"
                ));
            }
        }

        for tag_id in dedup_ids(tag_ids) {
            bind_values.push(Value::Text(tag_id));
            let idx = bind_values.len();
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM asset_tags atag WHERE atag.asset_id = a.id AND atag.tag_id = ?{idx})"
            ));
        }

        if let Some(k) = kind.map(str::trim).filter(|k| !k.is_empty()) {
            bind_values.push(Value::Text(k.to_string()));
            let idx = bind_values.len();
            conditions.push(format!("a.kind = ?{idx}"));
        }

        if unused_only {
            conditions.push(
                "NOT EXISTS (SELECT 1 FROM lesson_assets la WHERE la.asset_id = a.id)".to_string(),
            );
        }

        if let Some(trimmed) = search_query.map(str::trim).filter(|q| !q.is_empty()) {
            let pattern = escape_like_pattern(&trimmed.to_lowercase());
            bind_values.push(Value::Text(pattern));
            let idx = bind_values.len();
            conditions.push(format!(
                "(
                    LOWER(a.title) LIKE ?{idx} ESCAPE '\\'
                    OR LOWER(COALESCE(a.filename, '')) LIKE ?{idx} ESCAPE '\\'
                    OR LOWER(a.notes_markdown) LIKE ?{idx} ESCAPE '\\'
                    OR EXISTS (
                        SELECT 1 FROM asset_tags atag
                        INNER JOIN tags t ON t.id = atag.tag_id
                        WHERE atag.asset_id = a.id AND LOWER(t.name) LIKE ?{idx} ESCAPE '\\'
                    )
                )"
            ));
        }

        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" ORDER BY a.updated_at DESC, a.created_at DESC");

        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), |row| {
            Ok(AssetBaseRow {
                id: row.get(0)?,
                title: row.get(1)?,
                notes_markdown: row.get(2)?,
                filename: row.get(3)?,
                relative_path: row.get(4)?,
                mime_type: row.get(5)?,
                kind: row.get(6)?,
                size_bytes: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        let mut assets = Vec::with_capacity(base_rows.len());
        for base in base_rows {
            assets.push(self.hydrate_asset_row(base)?);
        }
        Ok(assets)
    }

    pub fn list_scoped_asset_tags(&self, filter: AssetFilter) -> Result<Vec<Tag>, DbError> {
        let mut sql = String::from(
            "SELECT DISTINCT t.id, t.name, t.created_at
             FROM tags t
             INNER JOIN asset_tags atag ON atag.tag_id = t.id
             INNER JOIN assets a ON a.id = atag.asset_id",
        );
        let mut bind_values: Vec<Value> = Vec::new();

        match filter {
            AssetFilter::All => {}
            AssetFilter::Unassigned => {
                sql.push_str(
                    " WHERE NOT EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id)",
                );
            }
            AssetFilter::Theme { theme_id } => {
                bind_values.push(Value::Text(theme_id));
                sql.push_str(
                    " WHERE EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id AND at.theme_id = ?1)",
                );
            }
        }

        sql.push_str(" ORDER BY t.name COLLATE NOCASE ASC, t.created_at ASC");

        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<Tag>, _>>().map_err(DbError::from)
    }

    pub fn list_lesson_assets(&self, lesson_id: &str) -> Result<Vec<Asset>, DbError> {
        let mut stmt = self.conn().prepare(
            "SELECT a.id, a.title, a.notes_markdown, a.filename, a.relative_path,
                    a.mime_type, a.kind, a.size_bytes, a.created_at, a.updated_at
             FROM lesson_assets la
             INNER JOIN assets a ON a.id = la.asset_id
             WHERE la.lesson_id = ?1
             ORDER BY la.sort_order ASC, la.created_at ASC, la.rowid ASC",
        )?;

        let rows = stmt.query_map(params![lesson_id], |row| {
            Ok(AssetBaseRow {
                id: row.get(0)?,
                title: row.get(1)?,
                notes_markdown: row.get(2)?,
                filename: row.get(3)?,
                relative_path: row.get(4)?,
                mime_type: row.get(5)?,
                kind: row.get(6)?,
                size_bytes: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        })?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        let mut assets = Vec::with_capacity(base_rows.len());
        for base in base_rows {
            assets.push(self.hydrate_asset_row(base)?);
        }
        Ok(assets)
    }

    pub fn get_asset(&self, asset_id: &str) -> Result<Asset, DbError> {
        let base = self
            .conn()
            .query_row(
                "SELECT id, title, notes_markdown, filename, relative_path,
                        mime_type, kind, size_bytes, created_at, updated_at
                 FROM assets
                 WHERE id = ?1",
                params![asset_id],
                |row| {
                    Ok(AssetBaseRow {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        notes_markdown: row.get(2)?,
                        filename: row.get(3)?,
                        relative_path: row.get(4)?,
                        mime_type: row.get(5)?,
                        kind: row.get(6)?,
                        size_bytes: row.get(7)?,
                        created_at: row.get(8)?,
                        updated_at: row.get(9)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| DbError::NotFound(format!("Asset not found: {asset_id}")))?;

        self.hydrate_asset_row(base)
    }

    pub fn update_asset(&self, input: UpdateAssetInput) -> Result<Asset, DbError> {
        let existing = self.get_asset(&input.id)?;
        let next_title = match input.title {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(DbError::Validation(
                        "Asset title cannot be empty.".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => existing.title,
        };
        let next_notes = input.notes_markdown.unwrap_or(existing.notes_markdown);
        let now = Utc::now().to_rfc3339();

        self.conn().execute(
            "UPDATE assets SET title = ?1, notes_markdown = ?2, updated_at = ?3 WHERE id = ?4",
            params![next_title, next_notes, now, input.id],
        )?;

        self.get_asset(&input.id)
    }

    pub fn set_asset_themes(
        &mut self,
        asset_id: &str,
        theme_ids: &[String],
    ) -> Result<Asset, DbError> {
        let _ = self.get_asset(asset_id)?;
        let unique_theme_ids = dedup_ids(theme_ids);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "DELETE FROM asset_themes WHERE asset_id = ?1",
            params![asset_id],
        )?;
        for theme_id in &unique_theme_ids {
            tx.execute(
                "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                params![asset_id, theme_id],
            )?;
        }
        tx.execute(
            "UPDATE assets SET updated_at = ?1 WHERE id = ?2",
            params![now, asset_id],
        )?;
        tx.commit()?;

        self.get_asset(asset_id)
    }

    pub fn list_asset_lessons(&self, asset_id: &str) -> Result<Vec<LessonSummary>, DbError> {
        let _ = self.get_asset(asset_id)?;
        let lesson_ids = self.list_asset_lesson_ids(asset_id)?;
        let mut lessons = Vec::with_capacity(lesson_ids.len());
        for lesson_id in lesson_ids {
            let detail = self.get_lesson(&lesson_id)?;
            lessons.push(detail.summary);
        }
        Ok(lessons)
    }

    pub fn update_asset_size(&self, asset_id: &str, size_bytes: i64) -> Result<(), DbError> {
        let changed = self.conn().execute(
            "UPDATE assets SET size_bytes = ?1 WHERE id = ?2",
            params![size_bytes, asset_id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound(format!("Asset not found: {asset_id}")));
        }
        Ok(())
    }

    pub fn update_asset_relative_path(
        &self,
        asset_id: &str,
        relative_path: &str,
    ) -> Result<(), DbError> {
        let changed = self.conn().execute(
            "UPDATE assets SET relative_path = ?1 WHERE id = ?2",
            params![relative_path, asset_id],
        )?;
        if changed == 0 {
            return Err(DbError::NotFound(format!("Asset not found: {asset_id}")));
        }
        Ok(())
    }

    pub fn link_assets_to_lesson(
        &mut self,
        lesson_id: &str,
        asset_ids: &[String],
    ) -> Result<LessonDetail, DbError> {
        let _existing_lesson = self.get_lesson(lesson_id)?;
        let unique_asset_ids = dedup_ids(asset_ids);
        if unique_asset_ids.is_empty() {
            return self.get_lesson(lesson_id);
        }

        for asset_id in &unique_asset_ids {
            let _ = self.get_asset(asset_id)?;
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn_mut().transaction()?;
        let mut next_sort: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
            params![lesson_id],
            |row| row.get(0),
        )?;

        let mut linked_any = false;
        for asset_id in &unique_asset_ids {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, asset_id, next_sort, now],
            )?;
            if inserted > 0 {
                next_sort += 1;
                linked_any = true;
            }
        }

        if linked_any {
            tx.execute(
                "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
                params![now, lesson_id],
            )?;
        }
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn unlink_asset_from_lesson(
        &mut self,
        lesson_id: &str,
        asset_id: &str,
    ) -> Result<LessonDetail, DbError> {
        let existing_lesson = self.get_lesson(lesson_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "DELETE FROM lesson_assets WHERE lesson_id = ?1 AND asset_id = ?2",
            params![lesson_id, asset_id],
        )?;
        if existing_lesson.summary.cover_asset_id.as_deref() == Some(asset_id) {
            tx.execute(
                "UPDATE lessons SET cover_asset_id = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, lesson_id],
            )?;
        } else {
            tx.execute(
                "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
                params![now, lesson_id],
            )?;
        }
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn delete_asset(&mut self, asset_id: &str) -> Result<Asset, DbError> {
        let existing = self.get_asset(asset_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute("DELETE FROM assets WHERE id = ?1", params![asset_id])?;
        prune_orphan_tags(&tx)?;
        for lesson_id in &existing.lesson_ids {
            tx.execute(
                "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
                params![now, lesson_id],
            )?;
        }
        tx.commit()?;

        Ok(existing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{CreateLessonInput, CreateThemeInput};

    #[test]
    fn inserts_lists_gets_updates_size_and_deletes_assets_and_populates_lesson_detail() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Senses Worksheet".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let pdf = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "worksheet.pdf".to_string(),
                notes_markdown: String::new(),
                filename: Some("worksheet.pdf".to_string()),
                relative_path: Some("assets/a1/worksheet.pdf".to_string()),
                mime_type: "application/pdf".to_string(),
                kind: "pdf".to_string(),
                size_bytes: 2048,
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("insert pdf");

        let img = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "flashcard.png".to_string(),
                notes_markdown: String::new(),
                filename: Some("flashcard.png".to_string()),
                relative_path: Some("assets/a2/flashcard.png".to_string()),
                mime_type: "image/png".to_string(),
                kind: "image".to_string(),
                size_bytes: 4096,
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("insert img");

        assert!(!pdf.is_missing);
        assert_eq!(pdf.lesson_ids, vec![lesson.summary.id.clone()]);
        assert_eq!(db.stats().expect("stats").asset_count, 2);

        let detail = db.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].filename.as_deref(), Some("worksheet.pdf"));
        assert_eq!(detail.assets[1].filename.as_deref(), Some("flashcard.png"));

        db.update_asset_size(&pdf.id, 3072)
            .expect("update asset size");
        let fetched = db.get_asset(&pdf.id).expect("get asset");
        assert_eq!(fetched.size_bytes, 3072);

        let deleted = db.delete_asset(&pdf.id).expect("delete asset");
        assert_eq!(deleted.id, pdf.id);
        assert_eq!(
            db.list_lesson_assets(&lesson.summary.id)
                .expect("list")
                .len(),
            1
        );
        assert_eq!(
            db.list_lesson_assets(&lesson.summary.id).expect("list")[0].id,
            img.id
        );

        assert!(matches!(
            db.delete_asset(&pdf.id),
            Err(DbError::NotFound(_))
        ));
    }

    #[test]
    fn rejects_invalid_asset_inputs_and_missing_lesson_fk() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Music".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let blank_name = db.insert_asset(CreateAssetInput {
            id: None,
            title: "a.pdf".to_string(),
            notes_markdown: String::new(),
            filename: Some("   ".to_string()),
            relative_path: Some("assets/x/a.pdf".to_string()),
            mime_type: "application/pdf".to_string(),
            kind: "pdf".to_string(),
            size_bytes: 10,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(lesson.summary.id.clone()),
        });
        assert!(matches!(blank_name, Err(DbError::Validation(_))));

        let bad_kind = db.insert_asset(CreateAssetInput {
            id: None,
            title: "song.mp3".to_string(),
            notes_markdown: String::new(),
            filename: Some("song.mp3".to_string()),
            relative_path: Some("assets/x/song.mp3".to_string()),
            mime_type: "audio/mpeg".to_string(),
            kind: "video".to_string(),
            size_bytes: 10,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(lesson.summary.id),
        });
        assert!(matches!(bad_kind, Err(DbError::Validation(_))));

        let missing_lesson = db.insert_asset(CreateAssetInput {
            id: None,
            title: "song.mp3".to_string(),
            notes_markdown: String::new(),
            filename: Some("song.mp3".to_string()),
            relative_path: Some("assets/x/song.mp3".to_string()),
            mime_type: "audio/mpeg".to_string(),
            kind: "audio".to_string(),
            size_bytes: 10,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some("nonexistent-lesson".to_string()),
        });
        assert!(matches!(missing_lesson, Err(DbError::Sqlite(_))));
    }

    #[test]
    fn unlink_clears_matching_cover_falls_back_and_keeps_asset_in_vault() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let christmas = db
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create theme");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Holiday Craft".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");

        let pdf = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Tree Template".to_string(),
                notes_markdown: String::new(),
                filename: Some("tree.pdf".to_string()),
                relative_path: Some("assets/p1/tree.pdf".to_string()),
                mime_type: "application/pdf".to_string(),
                kind: "pdf".to_string(),
                size_bytes: 500,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("insert pdf");
        let img = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Star Photo".to_string(),
                notes_markdown: String::new(),
                filename: Some("star.png".to_string()),
                relative_path: Some("assets/p2/star.png".to_string()),
                mime_type: "image/png".to_string(),
                kind: "image".to_string(),
                size_bytes: 800,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("insert img");

        db.set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
            .expect("set explicit cover");

        // Unlink cover image -> cover clears and falls back to pdf, while img remains in Vault
        let updated = db
            .unlink_asset_from_lesson(&lesson.summary.id, &img.id)
            .expect("unlink cover");
        assert_eq!(updated.summary.cover_asset_id, None);
        assert_eq!(
            updated.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );
        assert_eq!(updated.assets.len(), 1);

        let still_in_vault = db.get_asset(&img.id).expect("img still exists");
        assert!(still_in_vault.lesson_ids.is_empty());
        assert_eq!(still_in_vault.theme_ids, vec![christmas.id]);
    }

    #[test]
    fn lists_scoped_asset_tags_for_all_unassigned_and_theme_scopes() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let christmas = db
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let weather = db
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");

        // Lesson-only tag should NOT appear in scoped asset tags
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Holiday Circle".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");
        db.attach_tag_to_lesson(&lesson.summary.id, "LessonOnly")
            .expect("attach lesson-only tag");

        // Seed tags via SQL / tags table (or attach to lesson + asset)
        db.conn()
            .execute_batch(
                "INSERT INTO tags (id, name, created_at) VALUES
                    ('tag-worksheet', 'Worksheet', '2026-01-01T00:00:00Z'),
                    ('tag-craft', 'craft', '2026-01-01T00:00:01Z'),
                    ('tag-game', 'Game', '2026-01-01T00:00:02Z'),
                    ('tag-song', 'Song', '2026-01-01T00:00:03Z'),
                    ('tag-draft', 'Draft', '2026-01-01T00:00:04Z');",
            )
            .expect("seed tags");

        let a_xmas_1 = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Tree Craft".to_string(),
                notes_markdown: String::new(),
                filename: Some("tree.pdf".to_string()),
                relative_path: Some("assets/a1/tree.pdf".to_string()),
                mime_type: "application/pdf".to_string(),
                kind: "pdf".to_string(),
                size_bytes: 100,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert xmas 1");
        let a_xmas_2 = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze when music stops".to_string(),
                filename: None,
                relative_path: None,
                mime_type: "text/markdown".to_string(),
                kind: "text".to_string(),
                size_bytes: 0,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert xmas 2");
        let a_weather = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Rain Song".to_string(),
                notes_markdown: String::new(),
                filename: Some("rain.mp3".to_string()),
                relative_path: Some("assets/a3/rain.mp3".to_string()),
                mime_type: "audio/mpeg".to_string(),
                kind: "audio".to_string(),
                size_bytes: 200,
                theme_ids: vec![weather.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert weather");
        let a_unassigned = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Loose Idea".to_string(),
                notes_markdown: "Quick warm-up".to_string(),
                filename: None,
                relative_path: None,
                mime_type: "text/markdown".to_string(),
                kind: "text".to_string(),
                size_bytes: 0,
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert unassigned");

        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-worksheet'), (?1, 'tag-craft')",
                params![a_xmas_1.id],
            )
            .expect("tag xmas 1");
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-game'), (?1, 'tag-craft')",
                params![a_xmas_2.id],
            )
            .expect("tag xmas 2");
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-song')",
                params![a_weather.id],
            )
            .expect("tag weather");
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-draft')",
                params![a_unassigned.id],
            )
            .expect("tag unassigned");

        // All scope: all 5 asset tags, deduplicated, sorted case-insensitively, excluding LessonOnly
        let all_tags = db
            .list_scoped_asset_tags(AssetFilter::All)
            .expect("scoped all tags");
        assert_eq!(
            all_tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["craft", "Draft", "Game", "Song", "Worksheet"]
        );

        // Theme(Christmas): only craft, Game, Worksheet (deduplicated)
        let xmas_tags = db
            .list_scoped_asset_tags(AssetFilter::Theme {
                theme_id: christmas.id.clone(),
            })
            .expect("scoped xmas tags");
        assert_eq!(
            xmas_tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["craft", "Game", "Worksheet"]
        );

        // Unassigned scope: only Draft
        let unassigned_tags = db
            .list_scoped_asset_tags(AssetFilter::Unassigned)
            .expect("scoped unassigned tags");
        assert_eq!(
            unassigned_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Draft"]
        );
    }

    #[test]
    fn filters_assets_by_multi_tag_and_kind_unused_scope_and_escaped_like_search() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let christmas = db
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let weather = db
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Christmas Week".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");

        db.conn()
            .execute_batch(
                "INSERT INTO tags (id, name, created_at) VALUES
                    ('tag-craft', 'Craft', '2026-01-01T00:00:00Z'),
                    ('tag-preschool', 'Preschool', '2026-01-01T00:00:01Z'),
                    ('tag-game', 'Game_Indoor', '2026-01-01T00:00:02Z');",
            )
            .expect("seed tags");

        // Linked PDF in Christmas with Craft + Preschool
        let pdf_linked = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "100% Paper Tree".to_string(),
                notes_markdown: "Fold along the dotted line.".to_string(),
                filename: Some("scan_04_final.pdf".to_string()),
                relative_path: Some("assets/a1/scan_04_final.pdf".to_string()),
                mime_type: "application/pdf".to_string(),
                kind: "pdf".to_string(),
                size_bytes: 1024,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("insert pdf_linked");

        // Standalone (unused) text Asset in Christmas with Craft + Game_Indoor
        let text_unused = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Christmas Freeze Dance".to_string(),
                notes_markdown: "Play jingle bells; kids freeze on pause\\stop.".to_string(),
                filename: None,
                relative_path: None,
                mime_type: "text/markdown".to_string(),
                kind: "text".to_string(),
                size_bytes: 0,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert text_unused");

        // Standalone (unused) image in Weather with Preschool only
        let img_weather = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Snowflake Photo".to_string(),
                notes_markdown: "Print on glossy cardstock.".to_string(),
                filename: Some("snow_01.png".to_string()),
                relative_path: Some("assets/a3/snow_01.png".to_string()),
                mime_type: "image/png".to_string(),
                kind: "image".to_string(),
                size_bytes: 2048,
                theme_ids: vec![weather.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert img_weather");

        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-craft'), (?1, 'tag-preschool')",
                params![pdf_linked.id],
            )
            .expect("tag pdf_linked");
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-craft'), (?1, 'tag-game')",
                params![text_unused.id],
            )
            .expect("tag text_unused");
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-preschool')",
                params![img_weather.id],
            )
            .expect("tag img_weather");

        // Single tag Craft -> pdf_linked and text_unused
        let craft_assets = db
            .list_assets(
                AssetFilter::All,
                &["tag-craft".to_string()],
                None,
                false,
                None,
            )
            .expect("craft assets");
        assert_eq!(craft_assets.len(), 2);

        // Multi-tag AND: Craft + Preschool -> ONLY pdf_linked
        let craft_and_preschool = db
            .list_assets(
                AssetFilter::All,
                &["tag-craft".to_string(), "tag-preschool".to_string()],
                None,
                false,
                None,
            )
            .expect("craft and preschool");
        assert_eq!(craft_and_preschool.len(), 1);
        assert_eq!(craft_and_preschool[0].id, pdf_linked.id);

        // Kind filter: text -> ONLY text_unused
        let text_only = db
            .list_assets(AssetFilter::All, &[], Some("text"), false, None)
            .expect("text only");
        assert_eq!(text_only.len(), 1);
        assert_eq!(text_only[0].id, text_unused.id);

        // Unused only in Christmas -> ONLY text_unused (excludes pdf_linked)
        let xmas_unused = db
            .list_assets(
                AssetFilter::Theme {
                    theme_id: christmas.id.clone(),
                },
                &[],
                None,
                true,
                None,
            )
            .expect("xmas unused");
        assert_eq!(xmas_unused.len(), 1);
        assert_eq!(xmas_unused[0].id, text_unused.id);

        // Escaped LIKE search across title (literal '%'), filename (literal '_'), notes (literal '\'), and Tag name
        let by_title_percent = db
            .list_assets(AssetFilter::All, &[], None, false, Some("100%"))
            .expect("search 100%");
        assert_eq!(by_title_percent.len(), 1);
        assert_eq!(by_title_percent[0].id, pdf_linked.id);

        let by_filename_underscore = db
            .list_assets(AssetFilter::All, &[], None, false, Some("scan_04"))
            .expect("search scan_04");
        assert_eq!(by_filename_underscore.len(), 1);
        assert_eq!(by_filename_underscore[0].id, pdf_linked.id);

        let by_notes_backslash = db
            .list_assets(AssetFilter::All, &[], None, false, Some("pause\\stop"))
            .expect("search pause\\stop");
        assert_eq!(by_notes_backslash.len(), 1);
        assert_eq!(by_notes_backslash[0].id, text_unused.id);

        let by_tag_name = db
            .list_assets(AssetFilter::All, &[], None, false, Some("game_indoor"))
            .expect("search tag game_indoor");
        assert_eq!(by_tag_name.len(), 1);
        assert_eq!(by_tag_name[0].id, text_unused.id);

        // Literal '_' should NOT act as a wildcard matching 'snowX01'
        let no_wildcard_match = db
            .list_assets(AssetFilter::All, &[], None, false, Some("snowX01"))
            .expect("no wildcard match");
        assert!(no_wildcard_match.is_empty());
    }

    #[test]
    fn links_existing_assets_to_lesson_without_duplicates_and_auto_selects_cover() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let theme = db
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create theme");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Holiday Songs".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");

        let audio = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Jingle Bells".to_string(),
                notes_markdown: String::new(),
                filename: Some("jingle.mp3".to_string()),
                relative_path: Some("assets/a1/jingle.mp3".to_string()),
                mime_type: "audio/mpeg".to_string(),
                kind: "audio".to_string(),
                size_bytes: 1024,
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert audio");
        let pdf = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Tree Craft".to_string(),
                notes_markdown: String::new(),
                filename: Some("tree.pdf".to_string()),
                relative_path: Some("assets/a2/tree.pdf".to_string()),
                mime_type: "application/pdf".to_string(),
                kind: "pdf".to_string(),
                size_bytes: 2048,
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert pdf");
        let text = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Freeze Dance".to_string(),
                notes_markdown: "Pause the music".to_string(),
                filename: None,
                relative_path: None,
                mime_type: "text/markdown".to_string(),
                kind: "text".to_string(),
                size_bytes: 0,
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert text");

        assert!(lesson.summary.cover_asset.is_none());

        // Link audio + pdf (with duplicate pdf id in request) -> deduped, auto-picks pdf as cover
        let linked = db
            .link_assets_to_lesson(
                &lesson.summary.id,
                &[audio.id.clone(), pdf.id.clone(), pdf.id.clone()],
            )
            .expect("link audio and pdf");
        assert_eq!(linked.assets.len(), 2);
        assert_eq!(linked.assets[0].id, audio.id);
        assert_eq!(linked.assets[1].id, pdf.id);
        assert_eq!(
            linked.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // Linking an already-linked asset alongside a new one does not duplicate
        let linked_again = db
            .link_assets_to_lesson(&lesson.summary.id, &[pdf.id.clone(), text.id.clone()])
            .expect("link pdf again and text");
        assert_eq!(linked_again.assets.len(), 3);
        assert_eq!(linked_again.assets[0].id, audio.id);
        assert_eq!(linked_again.assets[1].id, pdf.id);
        assert_eq!(linked_again.assets[2].id, text.id);
        assert_eq!(
            linked_again.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // Missing lesson or missing asset returns NotFound
        assert!(matches!(
            db.link_assets_to_lesson("missing-lesson", &[audio.id.clone()]),
            Err(DbError::NotFound(_))
        ));
        assert!(matches!(
            db.link_assets_to_lesson(&lesson.summary.id, &["missing-asset".to_string()]),
            Err(DbError::NotFound(_))
        ));
    }
}
