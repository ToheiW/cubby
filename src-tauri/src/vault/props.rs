use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use super::invariants::{sql_placeholders, touch_lessons, SQLITE_IN_CHUNK_SIZE};
use super::{Vault, VaultError};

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

fn ensure_lesson_exists(conn: &Connection, lesson_id: &str) -> Result<(), VaultError> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM lessons WHERE id = ?1",
            params![lesson_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(VaultError::NotFound(format!(
            "Lesson not found: {lesson_id}"
        )));
    }
    Ok(())
}

impl Vault {
    pub(super) fn list_props(&self, lesson_id: &str) -> Result<Vec<PropItem>, VaultError> {
        let mut stmt = self.conn.prepare(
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

    pub(super) fn list_lessons_props_batch(
        &self,
        lesson_ids: &[&str],
    ) -> Result<HashMap<String, Vec<PropItem>>, VaultError> {
        if lesson_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut by_lesson: HashMap<String, Vec<PropItem>> =
            HashMap::with_capacity(lesson_ids.len());
        for chunk in lesson_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let sql = format!(
                "SELECT id, lesson_id, label, sort_order, created_at
                 FROM props
                 WHERE lesson_id IN ({placeholders})
                 ORDER BY sort_order ASC, created_at ASC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                Ok(PropItem {
                    id: row.get(0)?,
                    lesson_id: row.get(1)?,
                    label: row.get(2)?,
                    sort_order: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })?;
            for row in rows {
                let prop = row?;
                by_lesson
                    .entry(prop.lesson_id.clone())
                    .or_default()
                    .push(prop);
            }
        }
        Ok(by_lesson)
    }

    pub(super) fn list_lessons_prop_counts_batch(
        &self,
        lesson_ids: &[&str],
    ) -> Result<HashMap<String, usize>, VaultError> {
        if lesson_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut counts: HashMap<String, usize> = HashMap::with_capacity(lesson_ids.len());
        for chunk in lesson_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let sql = format!(
                "SELECT lesson_id, COUNT(*)
                 FROM props
                 WHERE lesson_id IN ({placeholders})
                 GROUP BY lesson_id"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                let lesson_id: String = row.get(0)?;
                let count: i64 = row.get(1)?;
                Ok((lesson_id, usize::try_from(count).unwrap_or(0)))
            })?;
            for row in rows {
                let (lesson_id, count) = row?;
                counts.insert(lesson_id, count);
            }
        }
        Ok(counts)
    }

    pub fn add_prop(&self, lesson_id: &str, label: &str) -> Result<PropItem, VaultError> {
        let label = normalize_label(label)?;
        ensure_lesson_exists(&self.conn, lesson_id)?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let next_order: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM props WHERE lesson_id = ?1",
            params![lesson_id],
            |row| row.get(0),
        )?;

        self.conn.execute(
            "INSERT INTO props (id, lesson_id, label, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, lesson_id, label, next_order, now],
        )?;
        touch_lessons(&self.conn, &[&lesson_id], &now)?;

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
            .conn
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
        self.conn.execute(
            "UPDATE props SET label = ?1 WHERE id = ?2",
            params![label, id],
        )?;
        touch_lessons(&self.conn, &[&lesson_id], &now)?;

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
        ensure_lesson_exists(&self.conn, lesson_id)?;

        let existing_ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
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
        let tx = self.conn.transaction()?;
        for (idx, id) in final_order.iter().enumerate() {
            tx.execute(
                "UPDATE props SET sort_order = ?1 WHERE id = ?2 AND lesson_id = ?3",
                params![idx as i64, id, lesson_id],
            )?;
        }
        touch_lessons(&tx, &[lesson_id], &now)?;
        tx.commit()?;

        self.list_props(lesson_id)
    }

    pub fn delete_prop(&self, id: &str) -> Result<(), VaultError> {
        let lesson_id: Option<String> = self
            .conn
            .query_row(
                "SELECT lesson_id FROM props WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;

        let Some(lesson_id) = lesson_id else {
            return Err(VaultError::NotFound(format!("Prop not found: {id}")));
        };

        self.conn
            .execute("DELETE FROM props WHERE id = ?1", params![id])?;

        let now = Utc::now().to_rfc3339();
        touch_lessons(&self.conn, &[&lesson_id], &now)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::CreateLessonInput;
    use tempfile::TempDir;

    #[test]
    fn props_crud_validation_and_persistence_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PropsCrudVault");

        let (lesson_id, expected_props) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Sound Circle".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");

            assert!(matches!(
                vault.add_prop(&lesson.summary.id, "   "),
                Err(VaultError::Validation(_))
            ));
            assert!(matches!(
                vault.add_prop("nonexistent-lesson", "Tambourine"),
                Err(VaultError::NotFound(_))
            ));

            let p1 = vault
                .add_prop(&lesson.summary.id, "  Tambourine  ")
                .expect("add p1");
            let p2 = vault
                .add_prop(&lesson.summary.id, "Bongo Drums")
                .expect("add p2");
            let p3 = vault
                .add_prop(&lesson.summary.id, "Blindfolds")
                .expect("add p3");

            assert_eq!(p1.label, "Tambourine");
            assert_eq!(p1.sort_order, 0);
            assert_eq!(p2.sort_order, 1);
            assert_eq!(p3.sort_order, 2);

            let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
            assert_eq!(detail.props, vec![p1.clone(), p2.clone(), p3.clone()]);

            assert!(matches!(
                vault.update_prop(&p2.id, "   "),
                Err(VaultError::Validation(_))
            ));
            assert!(matches!(
                vault.update_prop("nonexistent-prop", "Shakers"),
                Err(VaultError::NotFound(_))
            ));

            let updated_p2 = vault
                .update_prop(&p2.id, "  Hand Bongo Drums  ")
                .expect("update p2");
            assert_eq!(updated_p2.id, p2.id);
            assert_eq!(updated_p2.lesson_id, lesson.summary.id);
            assert_eq!(updated_p2.label, "Hand Bongo Drums");
            assert_eq!(updated_p2.sort_order, 1);

            vault.delete_prop(&p1.id).expect("delete p1");
            assert!(matches!(
                vault.delete_prop(&p1.id),
                Err(VaultError::NotFound(_))
            ));

            (lesson.summary.id, vec![updated_p2, p3])
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let detail = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(detail.props, expected_props);
    }

    #[test]
    fn reorders_props_ignoring_foreign_lesson_ids_and_persists_across_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PropsReorderVault");

        let (lesson_a_id, lesson_b_id, other_prop) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let lesson_a = vault
                .create_lesson(CreateLessonInput {
                    title: "Lesson A".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson a");
            let lesson_b = vault
                .create_lesson(CreateLessonInput {
                    title: "Lesson B".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson b");

            assert!(matches!(
                vault.reorder_props("nonexistent-lesson", &[]),
                Err(VaultError::NotFound(_))
            ));

            let p1 = vault
                .add_prop(&lesson_a.summary.id, "Tambourine")
                .expect("add p1");
            let p2 = vault
                .add_prop(&lesson_a.summary.id, "Bongo Drums")
                .expect("add p2");
            let p3 = vault
                .add_prop(&lesson_a.summary.id, "Blindfolds")
                .expect("add p3");
            let other = vault
                .add_prop(&lesson_b.summary.id, "Crayons")
                .expect("add other");

            let reordered = vault
                .reorder_props(
                    &lesson_a.summary.id,
                    &[p3.id.clone(), p1.id.clone(), p2.id.clone(), other.id.clone()],
                )
                .expect("reorder props");

            let labels: Vec<&str> = reordered.iter().map(|p| p.label.as_str()).collect();
            let orders: Vec<i64> = reordered.iter().map(|p| p.sort_order).collect();
            assert_eq!(labels, vec!["Blindfolds", "Tambourine", "Bongo Drums"]);
            assert_eq!(orders, vec![0, 1, 2]);

            (lesson_a.summary.id, lesson_b.summary.id, other)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let detail_a = reopened.get_lesson(&lesson_a_id).expect("get lesson a");
        let labels_a: Vec<&str> = detail_a.props.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels_a, vec!["Blindfolds", "Tambourine", "Bongo Drums"]);

        let detail_b = reopened.get_lesson(&lesson_b_id).expect("get lesson b");
        assert_eq!(detail_b.props, vec![other_prop]);
    }

    #[test]
    fn deleting_lesson_cascades_its_props_without_affecting_other_lessons() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CascadePropsVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Listening Walk".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Rain Song".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        vault
            .add_prop(&lesson_a.summary.id, "Tambourine")
            .expect("add p1");
        vault
            .add_prop(&lesson_a.summary.id, "Blindfolds")
            .expect("add p2");
        let pb = vault
            .add_prop(&lesson_b.summary.id, "Rainstick")
            .expect("add pb");

        vault
            .delete_lesson(&lesson_a.summary.id)
            .expect("delete lesson a");

        let remaining_for_a: i64 = vault
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM props WHERE lesson_id = ?1",
                [&lesson_a.summary.id],
                |row| row.get(0),
            )
            .expect("count remaining props for a");
        assert_eq!(remaining_for_a, 0);

        assert_eq!(
            vault
                .get_lesson(&lesson_b.summary.id)
                .expect("get lesson b")
                .props,
            vec![pb]
        );
    }
}
