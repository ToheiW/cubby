use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::db::Database;
use crate::vault::VaultError;

const DEFAULT_ICON: &str = "folder";
const DEFAULT_COLOR: &str = "blue";

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub sort_order: i64,
    pub lesson_count: usize,
    pub asset_count: usize,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateThemeInput {
    pub name: String,
    #[serde(default)]
    #[specta(optional)]
    pub icon: String,
    #[serde(default)]
    #[specta(optional)]
    pub color: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateThemeInput {
    pub id: String,
    pub name: String,
    #[serde(default)]
    #[specta(optional)]
    pub icon: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub color: Option<String>,
}

fn normalize_name(name: &str) -> Result<String, VaultError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation("Theme name cannot be empty.".to_string()));
    }
    Ok(trimmed.to_string())
}

fn normalize_or_default(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

impl Database {
    pub fn list_themes(&self) -> Result<Vec<Theme>, VaultError> {
        let mut stmt = self.conn().prepare(
            "SELECT t.id, t.name, t.icon, t.color, t.sort_order,
                    (SELECT COUNT(*) FROM lesson_themes lt WHERE lt.theme_id = t.id) AS lesson_count,
                    (SELECT COUNT(*) FROM asset_themes at WHERE at.theme_id = t.id) AS asset_count,
                    t.created_at, t.updated_at
             FROM themes t
             ORDER BY t.sort_order ASC, t.created_at ASC",
        )?;

        let rows = stmt.query_map([], |row| {
            let lesson_count: i64 = row.get(5)?;
            let asset_count: i64 = row.get(6)?;
            Ok(Theme {
                id: row.get(0)?,
                name: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
                sort_order: row.get(4)?,
                lesson_count: lesson_count as usize,
                asset_count: asset_count as usize,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;

        let mut themes = Vec::new();
        for row in rows {
            themes.push(row?);
        }
        Ok(themes)
    }

    pub fn get_theme(&self, id: &str) -> Result<Option<Theme>, VaultError> {
        self.conn()
            .query_row(
                "SELECT t.id, t.name, t.icon, t.color, t.sort_order,
                        (SELECT COUNT(*) FROM lesson_themes lt WHERE lt.theme_id = t.id) AS lesson_count,
                        (SELECT COUNT(*) FROM asset_themes at WHERE at.theme_id = t.id) AS asset_count,
                        t.created_at, t.updated_at
                 FROM themes t
                 WHERE t.id = ?1",
                params![id],
                |row| {
                    let lesson_count: i64 = row.get(5)?;
                    let asset_count: i64 = row.get(6)?;
                    Ok(Theme {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        icon: row.get(2)?,
                        color: row.get(3)?,
                        sort_order: row.get(4)?,
                        lesson_count: lesson_count as usize,
                        asset_count: asset_count as usize,
                        created_at: row.get(7)?,
                        updated_at: row.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(VaultError::from)
    }

    pub fn create_theme(&self, input: CreateThemeInput) -> Result<Theme, VaultError> {
        let name = normalize_name(&input.name)?;
        let icon = normalize_or_default(&input.icon, DEFAULT_ICON);
        let color = normalize_or_default(&input.color, DEFAULT_COLOR);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let next_order: i64 = self.conn().query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM themes",
            [],
            |row| row.get(0),
        )?;

        self.conn().execute(
            "INSERT INTO themes (id, name, icon, color, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, name, icon, color, next_order, now, now],
        )?;

        Ok(Theme {
            id,
            name,
            icon,
            color,
            sort_order: next_order,
            lesson_count: 0,
            asset_count: 0,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn update_theme(&self, input: UpdateThemeInput) -> Result<Theme, VaultError> {
        let name = normalize_name(&input.name)?;
        let existing = self
            .get_theme(&input.id)?
            .ok_or_else(|| VaultError::NotFound(format!("Theme not found: {}", input.id)))?;
        let icon = match input.icon {
            Some(ref raw) => normalize_or_default(raw, DEFAULT_ICON),
            None => existing.icon,
        };
        let color = match input.color {
            Some(ref raw) => normalize_or_default(raw, DEFAULT_COLOR),
            None => existing.color,
        };
        let now = Utc::now().to_rfc3339();

        self.conn().execute(
            "UPDATE themes
             SET name = ?1, icon = ?2, color = ?3, updated_at = ?4
             WHERE id = ?5",
            params![name, icon, color, now, input.id],
        )?;

        self.get_theme(&input.id)?
            .ok_or_else(|| VaultError::NotFound(format!("Theme not found: {}", input.id)))
    }

    pub fn reorder_themes(&mut self, ordered_ids: &[String]) -> Result<Vec<Theme>, VaultError> {
        let existing_ids: Vec<String> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT id FROM themes ORDER BY sort_order ASC, created_at ASC")?;
            let rows = stmt.query_map([], |row| row.get(0))?;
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
                "UPDATE themes SET sort_order = ?1, updated_at = ?2 WHERE id = ?3",
                params![idx as i64, now, id],
            )?;
        }
        tx.commit()?;

        self.list_themes()
    }

    pub fn delete_theme(&self, id: &str) -> Result<(), VaultError> {
        let changed = self
            .conn()
            .execute("DELETE FROM themes WHERE id = ?1", params![id])?;

        if changed == 0 {
            return Err(VaultError::NotFound(format!("Theme not found: {id}")));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_lists_themes_in_sort_order_and_rejects_blank_name() {
        let db = Database::open_in_memory().expect("in memory db");

        assert!(db.list_themes().expect("empty list").is_empty());

        let blank_err = db.create_theme(CreateThemeInput {
            name: "   ".to_string(),
            icon: "ear".to_string(),
            color: "amber".to_string(),
        });
        assert!(matches!(blank_err, Err(VaultError::Validation(_))));

        let first = db
            .create_theme(CreateThemeInput {
                name: "  The Senses  ".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create first theme");
        let second = db
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create second theme");

        assert_eq!(first.name, "The Senses");
        assert_eq!(first.icon, "ear");
        assert_eq!(first.color, "amber");
        assert_eq!(first.sort_order, 0);
        assert_eq!(first.lesson_count, 0);

        assert_eq!(second.sort_order, 1);

        let listed = db.list_themes().expect("list themes");
        assert_eq!(listed, vec![first, second]);
    }

    #[test]
    fn updates_theme_name_icon_and_color_and_errors_when_missing() {
        let db = Database::open_in_memory().expect("in memory db");

        let created = db
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create theme");

        let updated = db
            .update_theme(UpdateThemeInput {
                id: created.id.clone(),
                name: "Music & Rhythm".to_string(),
                icon: Some("sparkles".to_string()),
                color: Some("rose".to_string()),
            })
            .expect("update theme");

        assert_eq!(updated.id, created.id);
        assert_eq!(updated.name, "Music & Rhythm");
        assert_eq!(updated.icon, "sparkles");
        assert_eq!(updated.color, "rose");
        assert_eq!(updated.sort_order, created.sort_order);

        let missing = db.update_theme(UpdateThemeInput {
            id: "nonexistent".to_string(),
            name: "Other".to_string(),
            icon: Some("folder".to_string()),
            color: Some("blue".to_string()),
        });
        assert!(matches!(missing, Err(VaultError::NotFound(_))));
    }

    #[test]
    fn updating_theme_without_icon_or_color_preserves_existing_values() {
        let db = Database::open_in_memory().expect("in memory db");

        let created = db
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create theme");

        let rename_only_input: UpdateThemeInput = serde_json::from_value(serde_json::json!({
            "id": created.id,
            "name": "Music & Rhythm"
        }))
        .expect("deserialize rename-only UpdateThemeInput");

        let renamed = db
            .update_theme(rename_only_input)
            .expect("rename theme without icon/color");
        assert_eq!(renamed.name, "Music & Rhythm");
        assert_eq!(renamed.icon, "music");
        assert_eq!(renamed.color, "violet");

        let icon_only_input: UpdateThemeInput = serde_json::from_value(serde_json::json!({
            "id": created.id,
            "name": "Music & Rhythm",
            "icon": "  sparkles  "
        }))
        .expect("deserialize icon-only UpdateThemeInput");
        let icon_updated = db
            .update_theme(icon_only_input)
            .expect("update icon only");
        assert_eq!(icon_updated.icon, "sparkles");
        assert_eq!(icon_updated.color, "violet");

        let color_only_input: UpdateThemeInput = serde_json::from_value(serde_json::json!({
            "id": created.id,
            "name": "Music & Rhythm",
            "color": "  rose  "
        }))
        .expect("deserialize color-only UpdateThemeInput");
        let color_updated = db
            .update_theme(color_only_input)
            .expect("update color only");
        assert_eq!(color_updated.icon, "sparkles");
        assert_eq!(color_updated.color, "rose");
    }

    #[test]
    fn reorders_themes_and_persists_sort_order() {
        let mut db = Database::open_in_memory().expect("in memory db");

        let a = db
            .create_theme(CreateThemeInput {
                name: "Alpha".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create a");
        let b = db
            .create_theme(CreateThemeInput {
                name: "Beta".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create b");
        let c = db
            .create_theme(CreateThemeInput {
                name: "Gamma".to_string(),
                icon: "leaf".to_string(),
                color: "emerald".to_string(),
            })
            .expect("create c");

        let reordered = db
            .reorder_themes(&[c.id.clone(), a.id.clone(), b.id.clone()])
            .expect("reorder");

        let names: Vec<&str> = reordered.iter().map(|t| t.name.as_str()).collect();
        let orders: Vec<i64> = reordered.iter().map(|t| t.sort_order).collect();
        assert_eq!(names, vec!["Gamma", "Alpha", "Beta"]);
        assert_eq!(orders, vec![0, 1, 2]);

        let listed = db.list_themes().expect("list after reorder");
        assert_eq!(listed, reordered);
    }

    #[test]
    fn deleting_theme_removes_only_theme_and_links_never_lessons() {
        let db = Database::open_in_memory().expect("in memory db");

        let senses = db
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create senses");
        let music = db
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        // Insert a Lesson linked to both Themes, and a Lesson linked only to The Senses
        db.conn()
            .execute(
                "INSERT INTO lessons (id, title, aims_markdown, created_at, updated_at)
                 VALUES ('l1', 'Listening Walk', 'Explore sounds', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert l1");
        db.conn()
            .execute(
                "INSERT INTO lessons (id, title, aims_markdown, created_at, updated_at)
                 VALUES ('l2', 'Texture Box', 'Touch objects', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("insert l2");
        db.conn()
            .execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES ('l1', ?1), ('l1', ?2), ('l2', ?1)",
                [&senses.id, &music.id],
            )
            .expect("link lessons");

        let before = db.list_themes().expect("list before delete");
        assert_eq!(before[0].lesson_count, 2);
        assert_eq!(before[1].lesson_count, 1);

        db.delete_theme(&senses.id).expect("delete senses");

        // Only Music remains
        let after = db.list_themes().expect("list after delete");
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, music.id);
        assert_eq!(after[0].lesson_count, 1);

        // Both Lessons still exist in lessons table
        let lesson_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM lessons", [], |row| row.get(0))
            .expect("count lessons");
        assert_eq!(lesson_count, 2);

        // Only l1 -> music link remains in lesson_themes
        let link_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM lesson_themes", [], |row| row.get(0))
            .expect("count links");
        assert_eq!(link_count, 1);

        // Deleting a nonexistent theme returns NotFound
        let missing = db.delete_theme("nonexistent");
        assert!(matches!(missing, Err(VaultError::NotFound(_))));
    }

    #[test]
    fn theme_counts_expose_accurate_lesson_and_asset_counts_without_cartesian_duplication() {
        use crate::db::{
            AssetKind, CreateAssetInput, CreateLessonInput, ListAssetsInput, NavSelection,
        };

        let mut db = Database::open_in_memory().expect("in memory db");
        let christmas = db
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");

        // 2 Lessons and 3 Assets in Christmas -> must report 2 and 3 (not 6!)
        db.create_lesson(CreateLessonInput {
            title: "L1".to_string(),
            theme_ids: vec![christmas.id.clone()],
        })
        .expect("l1");
        db.create_lesson(CreateLessonInput {
            title: "L2".to_string(),
            theme_ids: vec![christmas.id.clone()],
        })
        .expect("l2");

        for i in 1..=3 {
            db.insert_asset(CreateAssetInput {
                id: None,
                title: format!("Idea {i}"),
                notes_markdown: "Fun activity".to_string(),
                filename: None,
                relative_path: None,
                mime_type: "text/markdown".to_string(),
                kind: AssetKind::Text,
                size_bytes: 0,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert asset");
        }

        let listed = db.list_themes().expect("list themes");
        assert_eq!(listed[0].lesson_count, 2);
        assert_eq!(listed[0].asset_count, 3);

        let fetched = db.get_theme(&christmas.id).expect("get").expect("found");
        assert_eq!(fetched.lesson_count, 2);
        assert_eq!(fetched.asset_count, 3);

        // Deleting Theme preserves all 3 Assets and moves them to Unassigned
        db.delete_theme(&christmas.id).expect("delete christmas");
        let unassigned_assets = db
            .list_assets(ListAssetsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("unassigned assets");
        assert_eq!(unassigned_assets.len(), 3);
    }
}
