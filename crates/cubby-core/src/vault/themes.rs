use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Vault, VaultError};

const DEFAULT_ICON: &str = "folder";
const DEFAULT_COLOR: &str = "blue";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateThemeInput {
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub icon: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateThemeInput {
    pub id: String,
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub icon: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color: Option<String>,
}

fn normalize_name(name: &str) -> Result<String, VaultError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Theme name cannot be empty.".to_string(),
        ));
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

impl Vault {
    pub fn list_themes(&self) -> Result<Vec<Theme>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT t.id, t.name, t.icon, t.color, t.sort_order,
                    (SELECT COUNT(*) FROM lesson_themes lt WHERE lt.theme_id = t.id) AS lesson_count,
                    (
                        (SELECT COUNT(*) FROM asset_themes at INNER JOIN assets a ON a.id = at.asset_id WHERE at.theme_id = t.id AND a.group_id IS NULL)
                        + (SELECT COUNT(*) FROM asset_group_themes agt WHERE agt.theme_id = t.id)
                    ) AS asset_count,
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

    fn get_theme(&self, id: &str) -> Result<Option<Theme>, VaultError> {
        self.conn
            .query_row(
                "SELECT t.id, t.name, t.icon, t.color, t.sort_order,
                        (SELECT COUNT(*) FROM lesson_themes lt WHERE lt.theme_id = t.id) AS lesson_count,
                        (
                            (SELECT COUNT(*) FROM asset_themes at INNER JOIN assets a ON a.id = at.asset_id WHERE at.theme_id = t.id AND a.group_id IS NULL)
                            + (SELECT COUNT(*) FROM asset_group_themes agt WHERE agt.theme_id = t.id)
                        ) AS asset_count,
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

        let next_order: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM themes",
            [],
            |row| row.get(0),
        )?;

        self.conn.execute(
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

        self.conn.execute(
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
                .conn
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
        let tx = self.conn.transaction()?;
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
            .conn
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
    use crate::vault::{
        CreateLessonInput, CreateTextAssetInput, ListAssetsInput, ListLessonsInput, NavSelection,
    };
    use tempfile::TempDir;

    #[test]
    fn theme_crud_validation_and_reorder_persist_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ThemeVault");

        let (senses_id, weather_id, music_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            assert!(vault.list_themes().expect("empty list").is_empty());

            let blank_err = vault.create_theme(CreateThemeInput {
                name: "   ".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            });
            assert!(matches!(blank_err, Err(VaultError::Validation(_))));

            let senses = vault
                .create_theme(CreateThemeInput {
                    name: "  The Senses  ".to_string(),
                    icon: "ear".to_string(),
                    color: "amber".to_string(),
                })
                .expect("create senses");
            let weather = vault
                .create_theme(CreateThemeInput {
                    name: "Weather".to_string(),
                    icon: "sun".to_string(),
                    color: "sky".to_string(),
                })
                .expect("create weather");
            let music = vault
                .create_theme(CreateThemeInput {
                    name: "Music".to_string(),
                    icon: "".to_string(),
                    color: "".to_string(),
                })
                .expect("create music");

            assert_eq!(senses.name, "The Senses");
            assert_eq!(senses.sort_order, 0);
            assert_eq!(senses.lesson_count, 0);
            assert_eq!(senses.asset_count, 0);
            assert_eq!(weather.sort_order, 1);
            assert_eq!(music.icon, DEFAULT_ICON);
            assert_eq!(music.color, DEFAULT_COLOR);
            assert_eq!(music.sort_order, 2);

            let blank_update = vault.update_theme(UpdateThemeInput {
                id: weather.id.clone(),
                name: "   ".to_string(),
                icon: None,
                color: None,
            });
            assert!(matches!(blank_update, Err(VaultError::Validation(_))));

            let missing_update = vault.update_theme(UpdateThemeInput {
                id: "nonexistent".to_string(),
                name: "Other".to_string(),
                icon: Some("folder".to_string()),
                color: Some("blue".to_string()),
            });
            assert!(matches!(missing_update, Err(VaultError::NotFound(_))));

            let renamed = vault
                .update_theme(UpdateThemeInput {
                    id: weather.id.clone(),
                    name: "Weather & Seasons".to_string(),
                    icon: Some("cloud-rain".to_string()),
                    color: Some("teal".to_string()),
                })
                .expect("update weather");
            assert_eq!(renamed.name, "Weather & Seasons");
            assert_eq!(renamed.icon, "cloud-rain");
            assert_eq!(renamed.color, "teal");
            assert_eq!(renamed.sort_order, weather.sort_order);

            let reordered = vault
                .reorder_themes(&[music.id.clone(), weather.id.clone(), senses.id.clone()])
                .expect("reorder themes");
            let names: Vec<&str> = reordered.iter().map(|t| t.name.as_str()).collect();
            let orders: Vec<i64> = reordered.iter().map(|t| t.sort_order).collect();
            assert_eq!(names, vec!["Music", "Weather & Seasons", "The Senses"]);
            assert_eq!(orders, vec![0, 1, 2]);

            (senses.id, weather.id, music.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let themes = reopened.list_themes().expect("list themes after reopen");
        assert_eq!(themes.len(), 3);
        assert_eq!(themes[0].id, music_id);
        assert_eq!(themes[0].sort_order, 0);
        assert_eq!(themes[1].id, weather_id);
        assert_eq!(themes[1].name, "Weather & Seasons");
        assert_eq!(themes[1].icon, "cloud-rain");
        assert_eq!(themes[1].color, "teal");
        assert_eq!(themes[1].sort_order, 1);
        assert_eq!(themes[2].id, senses_id);
        assert_eq!(themes[2].sort_order, 2);
        assert_eq!(reopened.info().expect("info").theme_count, 3);
    }

    #[test]
    fn updating_theme_without_icon_or_color_preserves_existing_values() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("PartialThemeVault")).expect("create vault");

        let created = vault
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

        let renamed = vault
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
        let icon_updated = vault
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
        let color_updated = vault
            .update_theme(color_only_input)
            .expect("update color only");
        assert_eq!(color_updated.icon, "sparkles");
        assert_eq!(color_updated.color, "rose");
    }

    #[test]
    fn theme_counts_avoid_cartesian_duplication_and_deleting_theme_moves_items_to_unassigned() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("DeleteThemeVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let senses = vault
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create senses");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        // 2 Lessons (l1 in both Themes, l2 only in The Senses) and 3 Assets in The Senses
        // -> must report lesson_count == 2 and asset_count == 3 (not 6!)
        let l1 = vault
            .create_lesson(CreateLessonInput {
                title: "Listening Walk".to_string(),
                theme_ids: vec![senses.id.clone(), music.id.clone()],
            })
            .expect("create l1");
        let l2 = vault
            .create_lesson(CreateLessonInput {
                title: "Texture Box".to_string(),
                theme_ids: vec![senses.id.clone()],
            })
            .expect("create l2");

        for i in 1..=3 {
            vault
                .create_text_asset(CreateTextAssetInput {
                    title: format!("Idea {i}"),
                    notes_markdown: "Fun activity".to_string(),
                    theme_ids: Some(vec![senses.id.clone()]),
                    tag_names: vec![],
                    lesson_id: None,
                    group_id: None,
                })
                .expect("create text asset");
        }

        let before = vault.list_themes().expect("list before delete");
        assert_eq!(before[0].lesson_count, 2);
        assert_eq!(before[0].asset_count, 3);
        assert_eq!(before[1].lesson_count, 1);
        assert_eq!(before[1].asset_count, 0);

        let fetched = vault.get_theme(&senses.id).expect("get").expect("found");
        assert_eq!(fetched.lesson_count, 2);
        assert_eq!(fetched.asset_count, 3);

        // Deleting The Senses removes only the Theme & its links, preserving Lessons & Assets
        vault.delete_theme(&senses.id).expect("delete senses");

        let after = vault.list_themes().expect("list after delete");
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, music.id);
        assert_eq!(after[0].lesson_count, 1);

        let info = vault.info().expect("vault info");
        assert_eq!(info.theme_count, 1);
        assert_eq!(info.lesson_count, 2);
        assert_eq!(info.asset_count, 3);

        // l2 moved to Unassigned, while l1 remains under Music
        let unassigned_lessons = vault
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("unassigned lessons");
        assert_eq!(unassigned_lessons.len(), 1);
        assert_eq!(unassigned_lessons[0].id, l2.summary.id);
        assert_eq!(
            vault
                .get_lesson(&l1.summary.id)
                .expect("l1")
                .summary
                .theme_ids,
            vec![music.id.clone()]
        );

        // All 3 Assets preserved and moved to Unassigned
        let unassigned_assets = vault
            .list_assets(ListAssetsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("unassigned assets");
        assert_eq!(unassigned_assets.len(), 3);

        // Deleting a nonexistent Theme returns NotFound
        let missing = vault.delete_theme("nonexistent");
        assert!(matches!(missing, Err(VaultError::NotFound(_))));
    }
}
