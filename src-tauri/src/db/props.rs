use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::db::Database;
use crate::vault::VaultError;

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PropItem {
    pub id: String,
    pub lesson_id: String,
    pub label: String,
    pub sort_order: i64,
    pub created_at: String,
}

fn normalize_label(label: &str) -> Result<String, VaultError> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Prop label cannot be empty.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

impl Database {
    fn ensure_lesson_exists(&self, lesson_id: &str) -> Result<(), VaultError> {
        let exists: Option<i64> = self
            .conn()
            .query_row(
                "SELECT 1 FROM lessons WHERE id = ?1",
                params![lesson_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(VaultError::NotFound(format!("Lesson not found: {lesson_id}")));
        }
        Ok(())
    }

    pub fn list_props(&self, lesson_id: &str) -> Result<Vec<PropItem>, VaultError> {
        let mut stmt = self.conn().prepare(
            "SELECT id, lesson_id, label, sort_order, created_at
             FROM props
             WHERE lesson_id = ?1
             ORDER BY sort_order ASC, created_at ASC",
        )?;

        let rows = stmt.query_map(params![lesson_id], |row| {
            Ok(PropItem {
                id: row.get(0)?,
                lesson_id: row.get(1)?,
                label: row.get(2)?,
                sort_order: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;

        rows.collect::<Result<Vec<PropItem>, _>>()
            .map_err(VaultError::from)
    }

    pub fn add_prop(&self, lesson_id: &str, label: &str) -> Result<PropItem, VaultError> {
        let label = normalize_label(label)?;
        self.ensure_lesson_exists(lesson_id)?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let next_order: i64 = self.conn().query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM props WHERE lesson_id = ?1",
            params![lesson_id],
            |row| row.get(0),
        )?;

        self.conn().execute(
            "INSERT INTO props (id, lesson_id, label, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, lesson_id, label, next_order, now],
        )?;
        self.conn().execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, lesson_id],
        )?;

        Ok(PropItem {
            id,
            lesson_id: lesson_id.to_string(),
            label,
            sort_order: next_order,
            created_at: now,
        })
    }

    pub fn update_prop(&self, id: &str, label: &str) -> Result<PropItem, VaultError> {
        let label = normalize_label(label)?;
        let existing = self
            .conn()
            .query_row(
                "SELECT id, lesson_id, sort_order, created_at FROM props WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;

        let Some((id, lesson_id, sort_order, created_at)) = existing else {
            return Err(VaultError::NotFound(format!("Prop not found: {id}")));
        };

        let now = Utc::now().to_rfc3339();
        self.conn().execute(
            "UPDATE props SET label = ?1 WHERE id = ?2",
            params![label, id],
        )?;
        self.conn().execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, lesson_id],
        )?;

        Ok(PropItem {
            id,
            lesson_id,
            label,
            sort_order,
            created_at,
        })
    }

    pub fn reorder_props(
        &mut self,
        lesson_id: &str,
        ordered_ids: &[String],
    ) -> Result<Vec<PropItem>, VaultError> {
        self.ensure_lesson_exists(lesson_id)?;

        let existing_ids: Vec<String> = {
            let mut stmt = self.conn().prepare(
                "SELECT id FROM props WHERE lesson_id = ?1 ORDER BY sort_order ASC, created_at ASC",
            )?;
            let rows = stmt.query_map(params![lesson_id], |row| row.get(0))?;
            rows.collect::<Result<Vec<String>, _>>()?
        };

        let mut final_order: Vec<String> = Vec::with_capacity(existing_ids.len());
        for id in ordered_ids {
            if existing_ids.contains(id) && !final_order.contains(id) {
                final_order.push(id.clone());
            }
        }
        for id in existing_ids {
            if !final_order.contains(&id) {
                final_order.push(id);
            }
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn_mut().transaction()?;
        for (idx, id) in final_order.iter().enumerate() {
            tx.execute(
                "UPDATE props SET sort_order = ?1 WHERE id = ?2 AND lesson_id = ?3",
                params![idx as i64, id, lesson_id],
            )?;
        }
        tx.execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, lesson_id],
        )?;
        tx.commit()?;

        self.list_props(lesson_id)
    }

    pub fn delete_prop(&self, id: &str) -> Result<(), VaultError> {
        let lesson_id: Option<String> = self
            .conn()
            .query_row(
                "SELECT lesson_id FROM props WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;

        let Some(lesson_id) = lesson_id else {
            return Err(VaultError::NotFound(format!("Prop not found: {id}")));
        };

        self.conn()
            .execute("DELETE FROM props WHERE id = ?1", params![id])?;

        let now = Utc::now().to_rfc3339();
        self.conn().execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, lesson_id],
        )?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::CreateLessonInput;

    #[test]
    fn adds_props_in_order_validates_label_and_returns_them_on_get_lesson() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Sound Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let blank_err = db.add_prop(&lesson.summary.id, "   ");
        assert!(matches!(blank_err, Err(VaultError::Validation(_))));

        let missing_lesson_err = db.add_prop("nonexistent-lesson", "Tambourine");
        assert!(matches!(missing_lesson_err, Err(VaultError::NotFound(_))));

        let p1 = db
            .add_prop(&lesson.summary.id, "  Tambourine  ")
            .expect("add p1");
        let p2 = db
            .add_prop(&lesson.summary.id, "Bongo Drums")
            .expect("add p2");
        let p3 = db
            .add_prop(&lesson.summary.id, "Blindfolds")
            .expect("add p3");

        assert_eq!(p1.label, "Tambourine");
        assert_eq!(p1.sort_order, 0);
        assert_eq!(p2.sort_order, 1);
        assert_eq!(p3.sort_order, 2);

        let detail = db.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.props, vec![p1, p2, p3]);
    }

    #[test]
    fn updates_prop_label_and_rejects_blank_or_missing() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Music Time".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let created = db
            .add_prop(&lesson.summary.id, "Tambourine")
            .expect("add prop");

        let blank_err = db.update_prop(&created.id, "   ");
        assert!(matches!(blank_err, Err(VaultError::Validation(_))));

        let missing_err = db.update_prop("nonexistent-prop", "Shakers");
        assert!(matches!(missing_err, Err(VaultError::NotFound(_))));

        let updated = db
            .update_prop(&created.id, "  Wooden Tambourine  ")
            .expect("update prop");
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.lesson_id, lesson.summary.id);
        assert_eq!(updated.label, "Wooden Tambourine");
        assert_eq!(updated.sort_order, 0);

        let detail = db.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.props, vec![updated]);
    }

    #[test]
    fn reorders_props_for_lesson_and_persists_sort_order() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson_a = db
            .create_lesson(CreateLessonInput {
                title: "Lesson A".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = db
            .create_lesson(CreateLessonInput {
                title: "Lesson B".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        let p1 = db
            .add_prop(&lesson_a.summary.id, "Tambourine")
            .expect("add p1");
        let p2 = db
            .add_prop(&lesson_a.summary.id, "Bongo Drums")
            .expect("add p2");
        let p3 = db
            .add_prop(&lesson_a.summary.id, "Blindfolds")
            .expect("add p3");
        let other = db
            .add_prop(&lesson_b.summary.id, "Crayons")
            .expect("add other");

        let reordered = db
            .reorder_props(
                &lesson_a.summary.id,
                &[p3.id.clone(), p1.id.clone(), p2.id.clone(), other.id.clone()],
            )
            .expect("reorder props");

        let labels: Vec<&str> = reordered.iter().map(|p| p.label.as_str()).collect();
        let orders: Vec<i64> = reordered.iter().map(|p| p.sort_order).collect();
        assert_eq!(labels, vec!["Blindfolds", "Tambourine", "Bongo Drums"]);
        assert_eq!(orders, vec![0, 1, 2]);

        let detail_a = db.get_lesson(&lesson_a.summary.id).expect("get lesson a");
        assert_eq!(detail_a.props, reordered);

        // Other lesson's props untouched
        let detail_b = db.get_lesson(&lesson_b.summary.id).expect("get lesson b");
        assert_eq!(detail_b.props, vec![other]);
    }

    #[test]
    fn deletes_single_prop_and_cascades_all_props_when_lesson_is_deleted() {
        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson_a = db
            .create_lesson(CreateLessonInput {
                title: "Lesson A".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = db
            .create_lesson(CreateLessonInput {
                title: "Lesson B".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        let p1 = db
            .add_prop(&lesson_a.summary.id, "Tambourine")
            .expect("add p1");
        let p2 = db
            .add_prop(&lesson_a.summary.id, "Blindfolds")
            .expect("add p2");
        let pb = db
            .add_prop(&lesson_b.summary.id, "Rainstick")
            .expect("add pb");

        db.delete_prop(&p1.id).expect("delete p1");
        assert!(matches!(db.delete_prop(&p1.id), Err(VaultError::NotFound(_))));
        assert_eq!(
            db.get_lesson(&lesson_a.summary.id)
                .expect("get lesson a")
                .props,
            vec![p2]
        );

        // Deleting lesson_a must cascade delete its remaining props
        db.delete_lesson(&lesson_a.summary.id)
            .expect("delete lesson a");

        let remaining_for_a: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM props WHERE lesson_id = ?1",
                [&lesson_a.summary.id],
                |row| row.get(0),
            )
            .expect("count props for a");
        assert_eq!(remaining_for_a, 0);

        // Lesson B's props remain intact
        assert_eq!(
            db.get_lesson(&lesson_b.summary.id)
                .expect("get lesson b")
                .props,
            vec![pb]
        );
    }
}
