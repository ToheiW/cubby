use chrono::Utc;
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::db::tags::prune_orphan_tags;
use crate::db::{Asset, Database, NavSelection, PropItem, Tag};
use crate::vault::VaultError;

const DEFAULT_LESSON_TITLE: &str = "Untitled Lesson";

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LessonSummary {
    pub id: String,
    pub title: String,
    pub aims_markdown: String,
    pub cover_asset_id: Option<String>,
    pub cover_asset: Option<Asset>,
    pub theme_ids: Vec<String>,
    pub tags: Vec<Tag>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LessonDetail {
    #[serde(flatten)]
    pub summary: LessonSummary,
    pub props: Vec<PropItem>,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ListLessonsInput {
    #[serde(default)]
    #[specta(optional)]
    pub filter: NavSelection,
    #[serde(default)]
    #[specta(optional)]
    pub tag_id: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub search_query: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateLessonInput {
    pub title: String,
    #[serde(default)]
    #[specta(optional)]
    pub theme_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateLessonFromAssetsInput {
    pub asset_ids: Vec<String>,
    #[serde(default)]
    #[specta(optional)]
    pub theme_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLessonInput {
    pub id: String,
    #[serde(default)]
    #[specta(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub aims_markdown: Option<String>,
}

fn normalize_create_title(title: &str) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        DEFAULT_LESSON_TITLE.to_string()
    } else {
        trimmed.to_string()
    }
}

fn normalize_update_title(title: &str) -> Result<String, VaultError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Lesson title cannot be empty.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn pick_cover_asset(assets: &[Asset], cover_asset_id: Option<&str>) -> Option<Asset> {
    if let Some(explicit_id) = cover_asset_id {
        if let Some(found) = assets
            .iter()
            .find(|asset| asset.id == explicit_id && asset.kind.is_visual())
        {
            return Some(found.clone());
        }
    }
    assets
        .iter()
        .find(|asset| asset.kind.is_visual())
        .cloned()
}

pub(crate) fn dedup_ids(ids: &[String]) -> Vec<String> {
    let mut unique = Vec::with_capacity(ids.len());
    for id in ids {
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    unique
}

pub(crate) fn escape_like_pattern(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len() + 2);
    escaped.push('%');
    for ch in raw.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '%' => escaped.push_str("\\%"),
            '_' => escaped.push_str("\\_"),
            other => escaped.push(other),
        }
    }
    escaped.push('%');
    escaped
}

impl Database {
    fn list_lesson_theme_ids(&self, lesson_id: &str) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn().prepare(
            "SELECT t.id
             FROM lesson_themes lt
             INNER JOIN themes t ON t.id = lt.theme_id
             WHERE lt.lesson_id = ?1
             ORDER BY t.sort_order ASC, t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![lesson_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(VaultError::from)
    }

    pub fn create_lesson(&mut self, input: CreateLessonInput) -> Result<LessonDetail, VaultError> {
        let title = normalize_create_title(&input.title);
        let theme_ids = dedup_ids(&input.theme_ids);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
             VALUES (?1, ?2, '', NULL, ?3, ?4)",
            params![id, title, now, now],
        )?;

        for theme_id in &theme_ids {
            tx.execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES (?1, ?2)",
                params![id, theme_id],
            )?;
        }
        tx.commit()?;

        self.get_lesson(&id)
    }

    pub fn create_lesson_from_assets(
        &mut self,
        input: CreateLessonFromAssetsInput,
    ) -> Result<LessonDetail, VaultError> {
        let unique_asset_ids = dedup_ids(&input.asset_ids);
        if unique_asset_ids.is_empty() {
            return Err(VaultError::Validation(
                "Select at least one Asset to create a Lesson.".to_string(),
            ));
        }

        let mut selected_assets = Vec::with_capacity(unique_asset_ids.len());
        for asset_id in &unique_asset_ids {
            selected_assets.push(self.get_asset(asset_id)?);
        }

        let resolved_theme_ids = match input.theme_ids {
            Some(ref explicit) => dedup_ids(explicit),
            None => {
                // Compute shared Themes (intersection) across all selected Assets,
                // preserving the first Asset's Theme sort order.
                let first_themes = &selected_assets[0].theme_ids;
                first_themes
                    .iter()
                    .filter(|tid| {
                        selected_assets[1..]
                            .iter()
                            .all(|asset| asset.theme_ids.iter().any(|other| other == *tid))
                    })
                    .cloned()
                    .collect()
            }
        };

        let cover_asset_id = selected_assets
            .iter()
            .find(|asset| asset.kind.is_visual())
            .map(|asset| asset.id.clone());

        let mut union_tag_ids: Vec<String> = Vec::new();
        for asset in &selected_assets {
            for tag in &asset.tags {
                if !union_tag_ids.contains(&tag.id) {
                    union_tag_ids.push(tag.id.clone());
                }
            }
        }

        let lesson_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
             VALUES (?1, ?2, '', ?3, ?4, ?5)",
            params![lesson_id, DEFAULT_LESSON_TITLE, cover_asset_id, now, now],
        )?;

        for theme_id in &resolved_theme_ids {
            tx.execute(
                "INSERT OR IGNORE INTO lesson_themes (lesson_id, theme_id) VALUES (?1, ?2)",
                params![lesson_id, theme_id],
            )?;
        }

        for (idx, asset_id) in unique_asset_ids.iter().enumerate() {
            tx.execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, asset_id, idx as i64, now],
            )?;
        }

        for tag_id in &union_tag_ids {
            tx.execute(
                "INSERT OR IGNORE INTO lesson_tags (lesson_id, tag_id) VALUES (?1, ?2)",
                params![lesson_id, tag_id],
            )?;
        }

        tx.commit()?;

        self.get_lesson(&lesson_id)
    }

    pub fn get_lesson(&self, id: &str) -> Result<LessonDetail, VaultError> {
        let row = self
            .conn()
            .query_row(
                "SELECT id, title, aims_markdown, cover_asset_id, created_at, updated_at
                 FROM lessons
                 WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?;

        let Some((id, title, aims_markdown, cover_asset_id, created_at, updated_at)) = row else {
            return Err(VaultError::NotFound(format!("Lesson not found: {id}")));
        };

        let theme_ids = self.list_lesson_theme_ids(&id)?;
        let tags = self.list_lesson_tags(&id)?;
        let props = self.list_props(&id)?;
        let assets = self.list_lesson_assets(&id)?;
        let cover_asset = pick_cover_asset(&assets, cover_asset_id.as_deref());

        Ok(LessonDetail {
            summary: LessonSummary {
                id,
                title,
                aims_markdown,
                cover_asset_id,
                cover_asset,
                theme_ids,
                tags,
                created_at,
                updated_at,
            },
            props,
            assets,
        })
    }

    fn resolve_lesson_cover_asset(
        &self,
        lesson_id: &str,
        cover_asset_id: Option<&str>,
    ) -> Result<Option<Asset>, VaultError> {
        if let Some(explicit_id) = cover_asset_id {
            if let Ok(asset) = self.get_asset(explicit_id) {
                if asset.lesson_ids.iter().any(|id| id == lesson_id) && asset.kind.is_visual()
                {
                    return Ok(Some(asset));
                }
            }
        }

        let fallback_id: Option<String> = self
            .conn()
            .query_row(
                "SELECT a.id
                 FROM lesson_assets la
                 INNER JOIN assets a ON a.id = la.asset_id
                 WHERE la.lesson_id = ?1 AND a.kind IN ('image', 'pdf')
                 ORDER BY la.sort_order ASC, la.created_at ASC, la.rowid ASC
                 LIMIT 1",
                params![lesson_id],
                |row| row.get(0),
            )
            .optional()?;

        match fallback_id {
            Some(id) => Ok(Some(self.get_asset(&id)?)),
            None => Ok(None),
        }
    }

    pub fn list_lessons(&self, input: ListLessonsInput) -> Result<Vec<LessonSummary>, VaultError> {
        let mut sql = String::from(
            "SELECT l.id, l.title, l.aims_markdown, l.cover_asset_id, l.created_at, l.updated_at
             FROM lessons l",
        );
        let mut conditions: Vec<String> = Vec::new();
        let mut bind_values: Vec<Value> = Vec::new();

        match input.filter {
            NavSelection::All => {}
            NavSelection::Unassigned => {
                conditions.push(
                    "NOT EXISTS (SELECT 1 FROM lesson_themes lt WHERE lt.lesson_id = l.id)"
                        .to_string(),
                );
            }
            NavSelection::Theme { theme_id } => {
                bind_values.push(Value::Text(theme_id));
                let idx = bind_values.len();
                conditions.push(format!(
                    "EXISTS (SELECT 1 FROM lesson_themes lt WHERE lt.lesson_id = l.id AND lt.theme_id = ?{idx})"
                ));
            }
        }

        if let Some(tid) = input.tag_id.as_deref() {
            bind_values.push(Value::Text(tid.to_string()));
            let idx = bind_values.len();
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM lesson_tags ltag WHERE ltag.lesson_id = l.id AND ltag.tag_id = ?{idx})"
            ));
        }

        if let Some(trimmed) = input
            .search_query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            let pattern = escape_like_pattern(&trimmed.to_lowercase());
            bind_values.push(Value::Text(pattern));
            let idx = bind_values.len();
            conditions.push(format!(
                "(
                    LOWER(l.title) LIKE ?{idx} ESCAPE '\\'
                    OR LOWER(l.aims_markdown) LIKE ?{idx} ESCAPE '\\'
                    OR EXISTS (
                        SELECT 1 FROM props p
                        WHERE p.lesson_id = l.id AND LOWER(p.label) LIKE ?{idx} ESCAPE '\\'
                    )
                    OR EXISTS (
                        SELECT 1 FROM lesson_tags st
                        INNER JOIN tags t ON t.id = st.tag_id
                        WHERE st.lesson_id = l.id AND LOWER(t.name) LIKE ?{idx} ESCAPE '\\'
                    )
                    OR EXISTS (
                        SELECT 1 FROM lesson_assets la
                        INNER JOIN assets a ON a.id = la.asset_id
                        WHERE la.lesson_id = l.id
                          AND (
                              LOWER(a.title) LIKE ?{idx} ESCAPE '\\'
                              OR LOWER(COALESCE(a.filename, '')) LIKE ?{idx} ESCAPE '\\'
                              OR LOWER(a.notes_markdown) LIKE ?{idx} ESCAPE '\\'
                          )
                    )
                )"
            ));
        }

        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" ORDER BY l.updated_at DESC, l.created_at DESC");

        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        let mut summaries = Vec::with_capacity(base_rows.len());
        for (id, title, aims_markdown, cover_asset_id, created_at, updated_at) in base_rows {
            let theme_ids = self.list_lesson_theme_ids(&id)?;
            let cover_asset = self.resolve_lesson_cover_asset(&id, cover_asset_id.as_deref())?;
            let tags = self.list_lesson_tags(&id)?;
            summaries.push(LessonSummary {
                id,
                title,
                aims_markdown,
                cover_asset_id,
                cover_asset,
                theme_ids,
                tags,
                created_at,
                updated_at,
            });
        }
        Ok(summaries)
    }

    pub fn update_lesson(&self, input: UpdateLessonInput) -> Result<LessonDetail, VaultError> {
        let existing = self.get_lesson(&input.id)?;
        let next_title = match input.title {
            Some(ref t) => normalize_update_title(t)?,
            None => existing.summary.title,
        };
        let next_aims = input.aims_markdown.unwrap_or(existing.summary.aims_markdown);
        let now = Utc::now().to_rfc3339();

        self.conn().execute(
            "UPDATE lessons
             SET title = ?1, aims_markdown = ?2, updated_at = ?3
             WHERE id = ?4",
            params![next_title, next_aims, now, input.id],
        )?;

        self.get_lesson(&input.id)
    }

    pub fn set_lesson_themes(
        &mut self,
        lesson_id: &str,
        theme_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        // Ensure lesson exists first
        let _ = self.get_lesson(lesson_id)?;
        let unique_theme_ids = dedup_ids(theme_ids);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "DELETE FROM lesson_themes WHERE lesson_id = ?1",
            params![lesson_id],
        )?;
        for theme_id in &unique_theme_ids {
            tx.execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES (?1, ?2)",
                params![lesson_id, theme_id],
            )?;
        }
        tx.execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, lesson_id],
        )?;
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn set_lesson_cover_asset(
        &self,
        lesson_id: &str,
        asset_id: Option<&str>,
    ) -> Result<LessonDetail, VaultError> {
        let _ = self.get_lesson(lesson_id)?;

        if let Some(target_asset_id) = asset_id {
            let asset = self.get_asset(target_asset_id)?;
            if !asset.lesson_ids.iter().any(|id| id == lesson_id) {
                return Err(VaultError::Validation(
                    "Cover Asset must be linked to the same Lesson.".to_string(),
                ));
            }
            if !asset.kind.is_visual() {
                return Err(VaultError::Validation(
                    "Only image and PDF Assets can be set as a Lesson cover.".to_string(),
                ));
            }
        }

        let now = Utc::now().to_rfc3339();
        self.conn().execute(
            "UPDATE lessons SET cover_asset_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![asset_id, now, lesson_id],
        )?;

        self.get_lesson(lesson_id)
    }

    pub fn delete_lesson(&self, id: &str) -> Result<(), VaultError> {
        let changed = self
            .conn()
            .execute("DELETE FROM lessons WHERE id = ?1", params![id])?;

        if changed == 0 {
            return Err(VaultError::NotFound(format!("Lesson not found: {id}")));
        }

        // Automatically prune any Tags orphaned across both Lessons and Assets
        prune_orphan_tags(self.conn())?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{AssetKind, CreateThemeInput};

    #[test]
    fn creates_lesson_prelinked_to_themes_or_unassigned_and_lists_by_filter() {
        let mut db = Database::open_in_memory().expect("in memory db");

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

        let listening = db
            .create_lesson(CreateLessonInput {
                title: "Listening Walk".to_string(),
                theme_ids: vec![senses.id.clone(), music.id.clone()],
            })
            .expect("create listening");
        let draft = db
            .create_lesson(CreateLessonInput {
                title: "   ".to_string(),
                theme_ids: vec![],
            })
            .expect("create draft");

        assert_eq!(listening.summary.title, "Listening Walk");
        assert_eq!(
            listening.summary.theme_ids,
            vec![senses.id.clone(), music.id.clone()]
        );
        assert_eq!(draft.summary.title, DEFAULT_LESSON_TITLE);
        assert!(draft.summary.theme_ids.is_empty());

        let all = db
            .list_lessons(ListLessonsInput::default())
            .expect("list all");
        assert_eq!(all.len(), 2);

        let unassigned = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("list unassigned");
        assert_eq!(unassigned.len(), 1);
        assert_eq!(unassigned[0].id, draft.summary.id);

        let in_senses = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: senses.id.clone(),
                },
                ..Default::default()
            })
            .expect("list senses");
        assert_eq!(in_senses.len(), 1);
        assert_eq!(in_senses[0].id, listening.summary.id);

        let in_music = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: music.id.clone(),
                },
                ..Default::default()
            })
            .expect("list music");
        assert_eq!(in_music.len(), 1);
        assert_eq!(in_music[0].id, listening.summary.id);
    }

    #[test]
    fn updates_lesson_title_and_aims_and_rejects_blank_title() {
        let mut db = Database::open_in_memory().expect("in memory db");

        let created = db
            .create_lesson(CreateLessonInput {
                title: "Untitled Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let blank_err = db.update_lesson(UpdateLessonInput {
            id: created.summary.id.clone(),
            title: Some("   ".to_string()),
            aims_markdown: None,
        });
        assert!(matches!(blank_err, Err(VaultError::Validation(_))));

        let updated = db
            .update_lesson(UpdateLessonInput {
                id: created.summary.id.clone(),
                title: Some("  Sound Scavenger Hunt  ".to_string()),
                aims_markdown: Some("## Aims\nListen carefully.".to_string()),
            })
            .expect("update lesson");

        assert_eq!(updated.summary.title, "Sound Scavenger Hunt");
        assert_eq!(updated.summary.aims_markdown, "## Aims\nListen carefully.");

        let fetched = db.get_lesson(&created.summary.id).expect("get lesson");
        assert_eq!(fetched.summary.title, "Sound Scavenger Hunt");
        assert_eq!(fetched.summary.aims_markdown, "## Aims\nListen carefully.");

        let missing = db.update_lesson(UpdateLessonInput {
            id: "nonexistent".to_string(),
            title: Some("Valid".to_string()),
            aims_markdown: None,
        });
        assert!(matches!(missing, Err(VaultError::NotFound(_))));
    }

    #[test]
    fn round_trips_rich_aims_markdown_without_altering_title_or_formatting() {
        let mut db = Database::open_in_memory().expect("in memory db");

        let created = db
            .create_lesson(CreateLessonInput {
                title: "Rhythm Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        assert_eq!(created.summary.aims_markdown, "");

        let rich_markdown = concat!(
            "## Learning Aims\n\n",
            "Students will practice **steady beat** and *dynamic contrast*.\n\n",
            "### Warm-up\n\n",
            "- Clap on counts 1 and 3\n",
            "- Whisper on counts 2 and 4\n\n",
            "### Activity Steps\n\n",
            "1. Pass the tambourine around the circle\n",
            "2. Freeze when the music stops\n"
        );

        let updated = db
            .update_lesson(UpdateLessonInput {
                id: created.summary.id.clone(),
                title: None,
                aims_markdown: Some(rich_markdown.to_string()),
            })
            .expect("update aims_markdown");

        assert_eq!(updated.summary.title, "Rhythm Circle");
        assert_eq!(updated.summary.aims_markdown, rich_markdown);

        let fetched = db.get_lesson(&created.summary.id).expect("get lesson");
        assert_eq!(fetched.summary.title, "Rhythm Circle");
        assert_eq!(fetched.summary.aims_markdown, rich_markdown);

        // Updating title only should preserve existing aims_markdown
        let renamed = db
            .update_lesson(UpdateLessonInput {
                id: created.summary.id.clone(),
                title: Some("Rhythm & Freeze Circle".to_string()),
                aims_markdown: None,
            })
            .expect("update title only");
        assert_eq!(renamed.summary.title, "Rhythm & Freeze Circle");
        assert_eq!(renamed.summary.aims_markdown, rich_markdown);

        // Clearing aims_markdown back to empty string should round-trip cleanly
        let cleared = db
            .update_lesson(UpdateLessonInput {
                id: created.summary.id.clone(),
                title: None,
                aims_markdown: Some(String::new()),
            })
            .expect("clear aims_markdown");
        assert_eq!(cleared.summary.aims_markdown, "");
    }

    #[test]
    fn sets_many_to_many_themes_and_keeps_lesson_unassigned_after_deleting_only_theme() {
        let mut db = Database::open_in_memory().expect("in memory db");

        let senses = db
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create senses");
        let weather = db
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");

        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Rainy Day Sounds".to_string(),
                theme_ids: vec![senses.id.clone()],
            })
            .expect("create lesson");

        // Assign to both Themes (with duplicate id to verify deduplication)
        let both = db
            .set_lesson_themes(
                &lesson.summary.id,
                &[senses.id.clone(), weather.id.clone(), senses.id.clone()],
            )
            .expect("set two themes");
        assert_eq!(
            both.summary.theme_ids,
            vec![senses.id.clone(), weather.id.clone()]
        );

        // Narrow down to only Weather
        let only_weather = db
            .set_lesson_themes(&lesson.summary.id, &[weather.id.clone()])
            .expect("set one theme");
        assert_eq!(only_weather.summary.theme_ids, vec![weather.id.clone()]);

        // Delete Weather -> Lesson remains intact and appears under All Lessons & Unassigned
        db.delete_theme(&weather.id).expect("delete weather");

        let all = db
            .list_lessons(ListLessonsInput::default())
            .expect("list all");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, lesson.summary.id);
        assert!(all[0].theme_ids.is_empty());

        let unassigned = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("list unassigned");
        assert_eq!(unassigned.len(), 1);
        assert_eq!(unassigned[0].id, lesson.summary.id);
    }

    #[test]
    fn deletes_lesson_and_returns_not_found_for_missing_lesson() {
        let mut db = Database::open_in_memory().expect("in memory db");

        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Temporary Activity".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        db.delete_lesson(&lesson.summary.id)
            .expect("delete lesson");

        assert!(db
            .list_lessons(ListLessonsInput::default())
            .expect("list all")
            .is_empty());
        assert!(matches!(
            db.get_lesson(&lesson.summary.id),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            db.delete_lesson(&lesson.summary.id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn searches_lessons_across_all_five_fields_deduplicates_escapes_like_and_composes_filters() {
        use crate::db::CreateAssetInput;

        let mut db = Database::open_in_memory().expect("in memory db");

        let senses = db
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                icon: "ear".to_string(),
                color: "amber".to_string(),
            })
            .expect("create senses");
        let weather = db
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");

        // Lesson 1 (The Senses): matches by title, aims, multiple props, tag, and asset
        let l1 = db
            .create_lesson(CreateLessonInput {
                title: "Listening Walk 100% Quiet".to_string(),
                theme_ids: vec![senses.id.clone()],
            })
            .expect("create l1");
        db.update_lesson(UpdateLessonInput {
            id: l1.summary.id.clone(),
            title: None,
            aims_markdown: Some("Practice **auditory** discrimination with rain_drops.".to_string()),
        })
        .expect("update l1 aims");
        db.add_prop(&l1.summary.id, "Wooden Tambourine")
            .expect("add prop 1");
        db.add_prop(&l1.summary.id, "Mini Tambourine Set")
            .expect("add prop 2");
        let l1_tagged = db
            .attach_tag_to_lesson(&l1.summary.id, "Songs/Tambourins")
            .expect("tag l1");
        let songs_tag_id = l1_tagged.summary.tags[0].id.clone();
        db.insert_asset(CreateAssetInput {
            id: None,
            title: "nature_sounds_track.mp3".to_string(),
            notes_markdown: String::new(),
            filename: Some("nature_sounds_track.mp3".to_string()),
            relative_path: Some("assets/a-l1/nature_sounds_track.mp3".to_string()),
            mime_type: "audio/mpeg".to_string(),
            kind: AssetKind::Audio,
            size_bytes: 2048,
            theme_ids: vec![senses.id.clone()],
            tag_names: vec![],
            lesson_id: Some(l1.summary.id.clone()),
        })
        .expect("insert l1 asset");

        // Lesson 2 (Weather): matches by aims, tag, asset, prop
        let l2 = db
            .create_lesson(CreateLessonInput {
                title: "Cloud Collage".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("create l2");
        db.update_lesson(UpdateLessonInput {
            id: l2.summary.id.clone(),
            title: None,
            aims_markdown: Some("Students cut cotton balls for cumulus clouds.".to_string()),
        })
        .expect("update l2 aims");
        db.add_prop(&l2.summary.id, "Cotton Balls")
            .expect("add l2 prop");
        db.attach_tag_to_lesson(&l2.summary.id, "Craft")
            .expect("tag l2");
        db.insert_asset(CreateAssetInput {
            id: None,
            title: "cloud_template_a4.pdf".to_string(),
            notes_markdown: String::new(),
            filename: Some("cloud_template_a4.pdf".to_string()),
            relative_path: Some("assets/a-l2/cloud_template_a4.pdf".to_string()),
            mime_type: "application/pdf".to_string(),
            kind: AssetKind::Pdf,
            size_bytes: 4096,
            theme_ids: vec![weather.id.clone()],
            tag_names: vec![],
            lesson_id: Some(l2.summary.id.clone()),
        })
        .expect("insert l2 asset");

        // Lesson 3 (Unassigned): shares "Tambourine" prop and "Songs/Tambourins" tag
        let l3 = db
            .create_lesson(CreateLessonInput {
                title: "Morning Circle Draft".to_string(),
                theme_ids: vec![],
            })
            .expect("create l3");
        db.add_prop(&l3.summary.id, "Silk Scarves & Tambourine")
            .expect("add l3 prop");
        db.attach_tag_to_lesson(&l3.summary.id, "Songs/Tambourins")
            .expect("tag l3");
        db.insert_asset(CreateAssetInput {
            id: None,
            title: "notes\\guide.txt".to_string(),
            notes_markdown: String::new(),
            filename: Some("notes\\guide.txt".to_string()),
            relative_path: Some("assets/a-l3/notes_guide.txt".to_string()),
            mime_type: "text/plain".to_string(),
            kind: AssetKind::Other,
            size_bytes: 128,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(l3.summary.id.clone()),
        })
        .expect("insert l3 asset");

        // Empty or whitespace search returns all lessons
        assert_eq!(
            db.list_lessons(ListLessonsInput {
                search_query: Some("   ".to_string()),
                ..Default::default()
            })
            .expect("whitespace search")
            .len(),
            3
        );

        // 1. Match by title (case-insensitive)
        let by_title = db
            .list_lessons(ListLessonsInput {
                search_query: Some("listening walk".to_string()),
                ..Default::default()
            })
            .expect("search title");
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].id, l1.summary.id);

        // 2. Match by aims_markdown (case-insensitive)
        let by_aims = db
            .list_lessons(ListLessonsInput {
                search_query: Some("CUMULUS".to_string()),
                ..Default::default()
            })
            .expect("search aims");
        assert_eq!(by_aims.len(), 1);
        assert_eq!(by_aims[0].id, l2.summary.id);

        // 3. Match by Prop label — l1 has TWO matching props, must be deduplicated to 1 row
        let by_prop = db
            .list_lessons(ListLessonsInput {
                search_query: Some("tambourine".to_string()),
                ..Default::default()
            })
            .expect("search prop");
        assert_eq!(by_prop.len(), 2);
        let prop_ids: Vec<&str> = by_prop.iter().map(|l| l.id.as_str()).collect();
        assert!(prop_ids.contains(&l1.summary.id.as_str()));
        assert!(prop_ids.contains(&l3.summary.id.as_str()));

        // 4. Match by Tag name
        let by_tag = db
            .list_lessons(ListLessonsInput {
                search_query: Some("craft".to_string()),
                ..Default::default()
            })
            .expect("search tag");
        assert_eq!(by_tag.len(), 1);
        assert_eq!(by_tag[0].id, l2.summary.id);

        // 5. Match by Asset filename
        let by_asset = db
            .list_lessons(ListLessonsInput {
                search_query: Some("template_a4.PDF".to_string()),
                ..Default::default()
            })
            .expect("search asset");
        assert_eq!(by_asset.len(), 1);
        assert_eq!(by_asset[0].id, l2.summary.id);

        // SQL LIKE wildcard escaping: %, _, and \ must match literally
        let literal_percent = db
            .list_lessons(ListLessonsInput {
                search_query: Some("100%".to_string()),
                ..Default::default()
            })
            .expect("search literal %");
        assert_eq!(literal_percent.len(), 1);
        assert_eq!(literal_percent[0].id, l1.summary.id);

        let literal_underscore = db
            .list_lessons(ListLessonsInput {
                search_query: Some("rain_drops".to_string()),
                ..Default::default()
            })
            .expect("search literal _");
        assert_eq!(literal_underscore.len(), 1);
        assert_eq!(literal_underscore[0].id, l1.summary.id);

        // Underscore should NOT act as single-char wildcard matching "rainXdrops"
        let non_matching_underscore = db
            .list_lessons(ListLessonsInput {
                search_query: Some("cloud_collage".to_string()),
                ..Default::default()
            })
            .expect("underscore is literal");
        assert!(non_matching_underscore.is_empty());

        let literal_backslash = db
            .list_lessons(ListLessonsInput {
                search_query: Some("notes\\guide".to_string()),
                ..Default::default()
            })
            .expect("search literal backslash");
        assert_eq!(literal_backslash.len(), 1);
        assert_eq!(literal_backslash[0].id, l3.summary.id);

        // Compose search + Theme filter
        let in_weather_tambourine = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: weather.id.clone(),
                },
                tag_id: None,
                search_query: Some("tambourine".to_string()),
            })
            .expect("search in weather");
        assert!(in_weather_tambourine.is_empty());

        let in_senses_tambourine = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: senses.id.clone(),
                },
                tag_id: None,
                search_query: Some("tambourine".to_string()),
            })
            .expect("search in senses");
        assert_eq!(in_senses_tambourine.len(), 1);
        assert_eq!(in_senses_tambourine[0].id, l1.summary.id);

        // Compose search + Unassigned + Tag filter
        let unassigned_songs_scarves = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                tag_id: Some(songs_tag_id),
                search_query: Some("scarves".to_string()),
            })
            .expect("search unassigned + tag");
        assert_eq!(unassigned_songs_scarves.len(), 1);
        assert_eq!(unassigned_songs_scarves[0].id, l3.summary.id);
    }

    #[test]
    fn resolves_lesson_cover_auto_fallback_explicit_override_and_delete_fallback() {
        use crate::db::CreateAssetInput;

        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Senses Collage".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        let other_lesson = db
            .create_lesson(CreateLessonInput {
                title: "Other Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create other lesson");

        // No assets -> no cover
        assert_eq!(lesson.summary.cover_asset_id, None);
        assert_eq!(lesson.summary.cover_asset, None);

        // Non-visual assets do not become cover
        let audio = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "song.mp3".to_string(),
                notes_markdown: String::new(),
                filename: Some("song.mp3".to_string()),
                relative_path: Some("assets/a-audio/song.mp3".to_string()),
                mime_type: "audio/mpeg".to_string(),
                kind: AssetKind::Audio,
                size_bytes: 1000,
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("insert audio");
        assert_eq!(
            db.get_lesson(&lesson.summary.id)
                .expect("get lesson")
                .summary
                .cover_asset,
            None
        );

        // First visual asset (pdf) auto-selected as cover
        let pdf = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "worksheet.pdf".to_string(),
                notes_markdown: String::new(),
                filename: Some("worksheet.pdf".to_string()),
                relative_path: Some("assets/a-pdf/worksheet.pdf".to_string()),
                mime_type: "application/pdf".to_string(),
                kind: AssetKind::Pdf,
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
                relative_path: Some("assets/a-img/flashcard.png".to_string()),
                mime_type: "image/png".to_string(),
                kind: AssetKind::Image,
                size_bytes: 4096,
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
            })
            .expect("insert img");
        let other_img = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "other.png".to_string(),
                notes_markdown: String::new(),
                filename: Some("other.png".to_string()),
                relative_path: Some("assets/a-other/other.png".to_string()),
                mime_type: "image/png".to_string(),
                kind: AssetKind::Image,
                size_bytes: 512,
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: Some(other_lesson.summary.id.clone()),
            })
            .expect("insert other img");

        let detail = db.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.summary.cover_asset_id, None);
        assert_eq!(detail.summary.cover_asset.as_ref().map(|a| a.id.as_str()), Some(pdf.id.as_str()));

        let listed = db.list_lessons(ListLessonsInput::default()).expect("list all");
        let listed_lesson = listed.iter().find(|l| l.id == lesson.summary.id).expect("found");
        assert_eq!(listed_lesson.cover_asset.as_ref().map(|a| a.id.as_str()), Some(pdf.id.as_str()));

        // Validation: reject non-visual asset, foreign asset, missing lesson/asset
        assert!(matches!(
            db.set_lesson_cover_asset(&lesson.summary.id, Some(&audio.id)),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            db.set_lesson_cover_asset(&lesson.summary.id, Some(&other_img.id)),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            db.set_lesson_cover_asset(&lesson.summary.id, Some("missing-asset")),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            db.set_lesson_cover_asset("missing-lesson", Some(&img.id)),
            Err(VaultError::NotFound(_))
        ));

        // Explicit cover override to image
        let overridden = db
            .set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
            .expect("set cover to img");
        assert_eq!(overridden.summary.cover_asset_id.as_deref(), Some(img.id.as_str()));
        assert_eq!(
            overridden.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(img.id.as_str())
        );

        let listed_after = db.list_lessons(ListLessonsInput::default()).expect("list all");
        let listed_lesson = listed_after.iter().find(|l| l.id == lesson.summary.id).expect("found");
        assert_eq!(listed_lesson.cover_asset_id.as_deref(), Some(img.id.as_str()));
        assert_eq!(listed_lesson.cover_asset.as_ref().map(|a| a.id.as_str()), Some(img.id.as_str()));

        // Clearing explicit cover falls back to earliest visual asset (pdf)
        let cleared = db
            .set_lesson_cover_asset(&lesson.summary.id, None)
            .expect("clear cover");
        assert_eq!(cleared.summary.cover_asset_id, None);
        assert_eq!(
            cleared.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // Set explicit cover to img again, then delete img -> falls back to pdf
        db.set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
            .expect("set cover to img again");
        db.delete_asset(&img.id).expect("delete cover img");

        let after_delete = db.get_lesson(&lesson.summary.id).expect("get after delete");
        assert_eq!(after_delete.summary.cover_asset_id, None);
        assert_eq!(
            after_delete.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // Delete remaining visual asset (pdf) -> cover becomes None
        db.delete_asset(&pdf.id).expect("delete pdf");
        let no_visual = db.get_lesson(&lesson.summary.id).expect("get no visual");
        assert_eq!(no_visual.summary.cover_asset, None);
    }

    #[test]
    fn searches_lessons_by_linked_asset_display_title_and_notes_markdown() {
        use crate::db::CreateAssetInput;

        let mut db = Database::open_in_memory().expect("in memory db");

        let l_file = db
            .create_lesson(CreateLessonInput {
                title: "Winter Workshop".to_string(),
                theme_ids: vec![],
            })
            .expect("create l_file");
        let l_text = db
            .create_lesson(CreateLessonInput {
                title: "Movement Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create l_text");

        // Renamed file Asset with display title distinct from filename + usage notes
        db.insert_asset(CreateAssetInput {
            id: None,
            title: "Origami Star 100% Template".to_string(),
            notes_markdown: "Pre-cut gold_foil squares before class.".to_string(),
            filename: Some("scan_99.pdf".to_string()),
            relative_path: Some("assets/a-file/scan_99.pdf".to_string()),
            mime_type: "application/pdf".to_string(),
            kind: AssetKind::Pdf,
            size_bytes: 512,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(l_file.summary.id.clone()),
        })
        .expect("insert file asset");

        // Text-only Asset (filename = None) linked to l_text
        db.insert_asset(CreateAssetInput {
            id: None,
            title: "Christmas Freeze Dance".to_string(),
            notes_markdown: "Kids pose like snowmen when sleigh bells stop.".to_string(),
            filename: None,
            relative_path: None,
            mime_type: "text/markdown".to_string(),
            kind: AssetKind::Text,
            size_bytes: 0,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(l_text.summary.id.clone()),
        })
        .expect("insert text asset");

        // Match by renamed file Asset display title (with literal %)
        let by_file_title = db
            .list_lessons(ListLessonsInput {
                search_query: Some("origami star 100%".to_string()),
                ..Default::default()
            })
            .expect("search by file asset title");
        assert_eq!(by_file_title.len(), 1);
        assert_eq!(by_file_title[0].id, l_file.summary.id);

        // Match by file Asset notes_markdown (with literal _)
        let by_file_notes = db
            .list_lessons(ListLessonsInput {
                search_query: Some("gold_foil".to_string()),
                ..Default::default()
            })
            .expect("search by file asset notes");
        assert_eq!(by_file_notes.len(), 1);
        assert_eq!(by_file_notes[0].id, l_file.summary.id);

        // Match by text-only Asset title
        let by_text_title = db
            .list_lessons(ListLessonsInput {
                search_query: Some("freeze dance".to_string()),
                ..Default::default()
            })
            .expect("search by text asset title");
        assert_eq!(by_text_title.len(), 1);
        assert_eq!(by_text_title[0].id, l_text.summary.id);

        // Match by text-only Asset notes_markdown
        let by_text_notes = db
            .list_lessons(ListLessonsInput {
                search_query: Some("sleigh bells".to_string()),
                ..Default::default()
            })
            .expect("search by text asset notes");
        assert_eq!(by_text_notes.len(), 1);
        assert_eq!(by_text_notes[0].id, l_text.summary.id);
    }

    #[test]
    fn creates_lesson_from_assets_with_explicit_or_shared_themes_order_cover_and_tag_union() {
        use crate::db::CreateAssetInput;

        let mut db = Database::open_in_memory().expect("in memory db");
        let christmas = db
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let winter = db
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("create winter");
        let music = db
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        // Seed tags
        db.conn()
            .execute_batch(
                "INSERT INTO tags (id, name, created_at) VALUES
                    ('tag-game', 'Game', '2026-01-01T00:00:00Z'),
                    ('tag-worksheet', 'Worksheet', '2026-01-01T00:00:01Z'),
                    ('tag-craft', 'Craft', '2026-01-01T00:00:02Z');",
            )
            .expect("seed tags");

        let text_game = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze when music stops".to_string(),
                filename: None,
                relative_path: None,
                mime_type: "text/markdown".to_string(),
                kind: AssetKind::Text,
                size_bytes: 0,
                theme_ids: vec![christmas.id.clone(), winter.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert text game");
        let pdf_sheet = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Tree Worksheet".to_string(),
                notes_markdown: String::new(),
                filename: Some("tree.pdf".to_string()),
                relative_path: Some("assets/a-pdf/tree.pdf".to_string()),
                mime_type: "application/pdf".to_string(),
                kind: AssetKind::Pdf,
                size_bytes: 500,
                theme_ids: vec![christmas.id.clone(), winter.id.clone(), music.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert pdf sheet");
        let img_craft = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Star Craft".to_string(),
                notes_markdown: String::new(),
                filename: Some("star.png".to_string()),
                relative_path: Some("assets/a-img/star.png".to_string()),
                mime_type: "image/png".to_string(),
                kind: AssetKind::Image,
                size_bytes: 800,
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("insert img craft");

        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-game')",
                params![text_game.id],
            )
            .expect("tag text game");
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-worksheet'), (?1, 'tag-game')",
                params![pdf_sheet.id],
            )
            .expect("tag pdf sheet");
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, 'tag-craft')",
                params![img_craft.id],
            )
            .expect("tag img craft");

        // Rejects empty asset_ids
        assert!(matches!(
            db.create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![],
                theme_ids: None,
            }),
            Err(VaultError::Validation(_))
        ));

        // Rejects missing asset_id
        assert!(matches!(
            db.create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec!["nonexistent".to_string()],
                theme_ids: None,
            }),
            Err(VaultError::NotFound(_))
        ));

        // 1. Explicit theme_ids: preserves selection order, auto-selects first visual Asset as cover, copies union of tags
        let explicit_lesson = db
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![
                    text_game.id.clone(),
                    img_craft.id.clone(),
                    pdf_sheet.id.clone(),
                ],
                theme_ids: Some(vec![winter.id.clone()]),
            })
            .expect("create with explicit theme");

        assert_eq!(explicit_lesson.summary.title, DEFAULT_LESSON_TITLE);
        assert_eq!(explicit_lesson.summary.theme_ids, vec![winter.id.clone()]);
        assert_eq!(
            explicit_lesson
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                text_game.id.as_str(),
                img_craft.id.as_str(),
                pdf_sheet.id.as_str()
            ]
        );
        // First visual asset in selection order is img_craft
        assert_eq!(
            explicit_lesson.summary.cover_asset_id.as_deref(),
            Some(img_craft.id.as_str())
        );
        assert_eq!(
            explicit_lesson
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(img_craft.id.as_str())
        );
        assert_eq!(
            explicit_lesson
                .summary
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Craft", "Game", "Worksheet"]
        );

        // 2. Unspecified theme_ids (None -> "All" scope): computes intersection of Themes across selected Assets
        let shared_lesson = db
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![text_game.id.clone(), pdf_sheet.id.clone()],
                theme_ids: None,
            })
            .expect("create with shared themes");
        assert_eq!(
            shared_lesson.summary.theme_ids,
            vec![christmas.id.clone(), winter.id.clone()]
        );
        assert_eq!(
            shared_lesson.summary.cover_asset_id.as_deref(),
            Some(pdf_sheet.id.as_str())
        );

        // 3. Explicit empty theme_ids (Some(vec![]) -> "Unassigned" scope): stays Unassigned
        let unassigned_lesson = db
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![text_game.id.clone()],
                theme_ids: Some(vec![]),
            })
            .expect("create unassigned");
        assert!(unassigned_lesson.summary.theme_ids.is_empty());
        assert_eq!(unassigned_lesson.summary.cover_asset_id, None);
        assert_eq!(unassigned_lesson.summary.cover_asset, None);
    }
}
