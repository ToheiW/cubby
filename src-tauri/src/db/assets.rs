use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use crate::db::{Asset, Database, DbError};

const VALID_KINDS: [&str; 4] = ["image", "pdf", "audio", "other"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateAssetInput {
    pub lesson_id: String,
    pub filename: String,
    pub relative_path: String,
    pub mime_type: String,
    pub kind: String,
    pub size_bytes: i64,
}

impl Database {
    pub fn insert_asset(&self, input: CreateAssetInput) -> Result<Asset, DbError> {
        let filename = input.filename.trim();
        if filename.is_empty() {
            return Err(DbError::Validation(
                "Asset filename cannot be empty.".to_string(),
            ));
        }

        let relative_path = input.relative_path.trim();
        if relative_path.is_empty() {
            return Err(DbError::Validation(
                "Asset relative_path cannot be empty.".to_string(),
            ));
        }

        if !VALID_KINDS.contains(&input.kind.as_str()) {
            return Err(DbError::Validation(format!(
                "Invalid Asset kind: {}",
                input.kind
            )));
        }

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let mime_type = if input.mime_type.trim().is_empty() {
            "application/octet-stream".to_string()
        } else {
            input.mime_type.trim().to_string()
        };

        self.conn().execute(
            "INSERT INTO assets (id, lesson_id, filename, relative_path, mime_type, kind, size_bytes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                input.lesson_id,
                filename,
                relative_path,
                mime_type,
                input.kind,
                input.size_bytes,
                now
            ],
        )?;

        self.conn().execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, input.lesson_id],
        )?;

        Ok(Asset {
            id,
            lesson_id: input.lesson_id,
            filename: filename.to_string(),
            relative_path: relative_path.to_string(),
            mime_type,
            kind: input.kind,
            size_bytes: input.size_bytes,
            is_missing: false,
            created_at: now,
        })
    }

    pub fn list_lesson_assets(&self, lesson_id: &str) -> Result<Vec<Asset>, DbError> {
        let mut stmt = self.conn().prepare(
            "SELECT id, lesson_id, filename, relative_path, mime_type, kind, size_bytes, created_at
             FROM assets
             WHERE lesson_id = ?1
             ORDER BY created_at ASC, rowid ASC",
        )?;

        let rows = stmt.query_map(params![lesson_id], |row| {
            Ok(Asset {
                id: row.get(0)?,
                lesson_id: row.get(1)?,
                filename: row.get(2)?,
                relative_path: row.get(3)?,
                mime_type: row.get(4)?,
                kind: row.get(5)?,
                size_bytes: row.get(6)?,
                is_missing: false,
                created_at: row.get(7)?,
            })
        })?;

        rows.collect::<Result<Vec<Asset>, _>>()
            .map_err(DbError::from)
    }

    pub fn get_asset(&self, asset_id: &str) -> Result<Asset, DbError> {
        let row = self
            .conn()
            .query_row(
                "SELECT id, lesson_id, filename, relative_path, mime_type, kind, size_bytes, created_at
                 FROM assets
                 WHERE id = ?1",
                params![asset_id],
                |row| {
                    Ok(Asset {
                        id: row.get(0)?,
                        lesson_id: row.get(1)?,
                        filename: row.get(2)?,
                        relative_path: row.get(3)?,
                        mime_type: row.get(4)?,
                        kind: row.get(5)?,
                        size_bytes: row.get(6)?,
                        is_missing: false,
                        created_at: row.get(7)?,
                    })
                },
            )
            .optional()?;

        row.ok_or_else(|| DbError::NotFound(format!("Asset not found: {asset_id}")))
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

    pub fn delete_asset(&self, asset_id: &str) -> Result<Asset, DbError> {
        let existing = self.get_asset(asset_id)?;
        let now = Utc::now().to_rfc3339();

        self.conn()
            .execute("DELETE FROM assets WHERE id = ?1", params![asset_id])?;
        self.conn().execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, existing.lesson_id],
        )?;

        Ok(existing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::CreateLessonInput;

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
                lesson_id: lesson.summary.id.clone(),
                filename: "worksheet.pdf".to_string(),
                relative_path: format!("assets/{}/worksheet.pdf", lesson.summary.id),
                mime_type: "application/pdf".to_string(),
                kind: "pdf".to_string(),
                size_bytes: 2048,
            })
            .expect("insert pdf");

        let img = db
            .insert_asset(CreateAssetInput {
                lesson_id: lesson.summary.id.clone(),
                filename: "flashcard.png".to_string(),
                relative_path: format!("assets/{}/flashcard.png", lesson.summary.id),
                mime_type: "image/png".to_string(),
                kind: "image".to_string(),
                size_bytes: 4096,
            })
            .expect("insert img");

        assert_eq!(pdf.is_missing, false);
        assert_eq!(db.stats().expect("stats").asset_count, 2);

        let detail = db.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].filename, "worksheet.pdf");
        assert_eq!(detail.assets[1].filename, "flashcard.png");

        db.update_asset_size(&pdf.id, 3072)
            .expect("update asset size");
        let fetched = db.get_asset(&pdf.id).expect("get asset");
        assert_eq!(fetched.size_bytes, 3072);

        let deleted = db.delete_asset(&pdf.id).expect("delete asset");
        assert_eq!(deleted.id, pdf.id);
        assert_eq!(db.list_lesson_assets(&lesson.summary.id).expect("list").len(), 1);
        assert_eq!(db.list_lesson_assets(&lesson.summary.id).expect("list")[0].id, img.id);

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
            lesson_id: lesson.summary.id.clone(),
            filename: "   ".to_string(),
            relative_path: "assets/x/a.pdf".to_string(),
            mime_type: "application/pdf".to_string(),
            kind: "pdf".to_string(),
            size_bytes: 10,
        });
        assert!(matches!(blank_name, Err(DbError::Validation(_))));

        let bad_kind = db.insert_asset(CreateAssetInput {
            lesson_id: lesson.summary.id,
            filename: "song.mp3".to_string(),
            relative_path: "assets/x/song.mp3".to_string(),
            mime_type: "audio/mpeg".to_string(),
            kind: "video".to_string(),
            size_bytes: 10,
        });
        assert!(matches!(bad_kind, Err(DbError::Validation(_))));

        let missing_lesson = db.insert_asset(CreateAssetInput {
            lesson_id: "nonexistent-lesson".to_string(),
            filename: "song.mp3".to_string(),
            relative_path: "assets/x/song.mp3".to_string(),
            mime_type: "audio/mpeg".to_string(),
            kind: "audio".to_string(),
            size_bytes: 10,
        });
        assert!(matches!(missing_lesson, Err(DbError::Sqlite(_))));
    }
}
