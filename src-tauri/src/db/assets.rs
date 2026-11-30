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
}
