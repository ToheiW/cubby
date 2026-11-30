use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::{Database, DbError, PropItem, Tag};

const DEFAULT_LESSON_TITLE: &str = "Untitled Lesson";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub id: String,
    pub lesson_id: String,
    pub filename: String,
    pub relative_path: String,
    pub mime_type: String,
    pub kind: String,
    pub size_bytes: i64,
    #[serde(default)]
    pub is_missing: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LessonSummary {
    pub id: String,
    pub title: String,
    pub aims_markdown: String,
    pub cover_asset_id: Option<String>,
    pub theme_ids: Vec<String>,
    pub tags: Vec<Tag>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LessonDetail {
    #[serde(flatten)]
    pub summary: LessonSummary,
    pub props: Vec<PropItem>,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LessonFilter {
    All,
    Unassigned,
    Theme { theme_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateLessonInput {
    pub title: String,
    pub theme_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateLessonInput {
    pub id: String,
    pub title: Option<String>,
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

fn normalize_update_title(title: &str) -> Result<String, DbError> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err(DbError::Validation(
            "Lesson title cannot be empty.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn dedup_ids(ids: &[String]) -> Vec<String> {
    let mut unique = Vec::with_capacity(ids.len());
    for id in ids {
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    unique
}

impl Database {
    fn list_lesson_theme_ids(&self, lesson_id: &str) -> Result<Vec<String>, DbError> {
        let mut stmt = self.conn().prepare(
            "SELECT t.id
             FROM lesson_themes lt
             INNER JOIN themes t ON t.id = lt.theme_id
             WHERE lt.lesson_id = ?1
             ORDER BY t.sort_order ASC, t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![lesson_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(DbError::from)
    }

    pub fn create_lesson(&mut self, input: CreateLessonInput) -> Result<LessonDetail, DbError> {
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

    pub fn get_lesson(&self, id: &str) -> Result<LessonDetail, DbError> {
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
            return Err(DbError::NotFound(format!("Lesson not found: {id}")));
        };

        let theme_ids = self.list_lesson_theme_ids(&id)?;
        let tags = self.list_lesson_tags(&id)?;
        let props = self.list_props(&id)?;
        let assets = self.list_lesson_assets(&id)?;

        Ok(LessonDetail {
            summary: LessonSummary {
                id,
                title,
                aims_markdown,
                cover_asset_id,
                theme_ids,
                tags,
                created_at,
                updated_at,
            },
            props,
            assets,
        })
    }

    pub fn list_lessons(
        &self,
        filter: LessonFilter,
        tag_id: Option<&str>,
    ) -> Result<Vec<LessonSummary>, DbError> {
        let base_rows: Vec<(String, String, String, Option<String>, String, String)> = match (filter, tag_id) {
            (LessonFilter::All, None) => {
                let mut stmt = self.conn().prepare(
                    "SELECT id, title, aims_markdown, cover_asset_id, created_at, updated_at
                     FROM lessons
                     ORDER BY updated_at DESC, created_at DESC",
                )?;
                let rows = stmt.query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            (LessonFilter::All, Some(tid)) => {
                let mut stmt = self.conn().prepare(
                    "SELECT l.id, l.title, l.aims_markdown, l.cover_asset_id, l.created_at, l.updated_at
                     FROM lessons l
                     INNER JOIN lesson_tags ltag ON ltag.lesson_id = l.id
                     WHERE ltag.tag_id = ?1
                     ORDER BY l.updated_at DESC, l.created_at DESC",
                )?;
                let rows = stmt.query_map(params![tid], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            (LessonFilter::Unassigned, None) => {
                let mut stmt = self.conn().prepare(
                    "SELECT l.id, l.title, l.aims_markdown, l.cover_asset_id, l.created_at, l.updated_at
                     FROM lessons l
                     WHERE NOT EXISTS (
                         SELECT 1 FROM lesson_themes lt WHERE lt.lesson_id = l.id
                     )
                     ORDER BY l.updated_at DESC, l.created_at DESC",
                )?;
                let rows = stmt.query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            (LessonFilter::Unassigned, Some(tid)) => {
                let mut stmt = self.conn().prepare(
                    "SELECT l.id, l.title, l.aims_markdown, l.cover_asset_id, l.created_at, l.updated_at
                     FROM lessons l
                     INNER JOIN lesson_tags ltag ON ltag.lesson_id = l.id
                     WHERE ltag.tag_id = ?1
                       AND NOT EXISTS (
                           SELECT 1 FROM lesson_themes lt WHERE lt.lesson_id = l.id
                       )
                     ORDER BY l.updated_at DESC, l.created_at DESC",
                )?;
                let rows = stmt.query_map(params![tid], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            (LessonFilter::Theme { theme_id }, None) => {
                let mut stmt = self.conn().prepare(
                    "SELECT l.id, l.title, l.aims_markdown, l.cover_asset_id, l.created_at, l.updated_at
                     FROM lessons l
                     INNER JOIN lesson_themes lt ON lt.lesson_id = l.id
                     WHERE lt.theme_id = ?1
                     ORDER BY l.updated_at DESC, l.created_at DESC",
                )?;
                let rows = stmt.query_map(params![theme_id], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            (LessonFilter::Theme { theme_id }, Some(tid)) => {
                let mut stmt = self.conn().prepare(
                    "SELECT l.id, l.title, l.aims_markdown, l.cover_asset_id, l.created_at, l.updated_at
                     FROM lessons l
                     INNER JOIN lesson_themes lt ON lt.lesson_id = l.id
                     INNER JOIN lesson_tags ltag ON ltag.lesson_id = l.id
                     WHERE lt.theme_id = ?1 AND ltag.tag_id = ?2
                     ORDER BY l.updated_at DESC, l.created_at DESC",
                )?;
                let rows = stmt.query_map(params![theme_id, tid], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };

        let mut summaries = Vec::with_capacity(base_rows.len());
        for (id, title, aims_markdown, cover_asset_id, created_at, updated_at) in base_rows {
            let theme_ids = self.list_lesson_theme_ids(&id)?;
            let tags = self.list_lesson_tags(&id)?;
            summaries.push(LessonSummary {
                id,
                title,
                aims_markdown,
                cover_asset_id,
                theme_ids,
                tags,
                created_at,
                updated_at,
            });
        }
        Ok(summaries)
    }

    pub fn update_lesson(&self, input: UpdateLessonInput) -> Result<LessonDetail, DbError> {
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
    ) -> Result<LessonDetail, DbError> {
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

    pub fn delete_lesson(&self, id: &str) -> Result<(), DbError> {
        let changed = self
            .conn()
            .execute("DELETE FROM lessons WHERE id = ?1", params![id])?;

        if changed == 0 {
            return Err(DbError::NotFound(format!("Lesson not found: {id}")));
        }

        // Automatically prune any Tags orphaned by removing this Lesson
        self.conn().execute(
            "DELETE FROM tags
             WHERE NOT EXISTS (SELECT 1 FROM lesson_tags WHERE tag_id = tags.id)",
            [],
        )?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::CreateThemeInput;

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

        let all = db.list_lessons(LessonFilter::All, None).expect("list all");
        assert_eq!(all.len(), 2);

        let unassigned = db
            .list_lessons(LessonFilter::Unassigned, None)
            .expect("list unassigned");
        assert_eq!(unassigned.len(), 1);
        assert_eq!(unassigned[0].id, draft.summary.id);

        let in_senses = db
            .list_lessons(
                LessonFilter::Theme {
                    theme_id: senses.id.clone(),
                },
                None,
            )
            .expect("list senses");
        assert_eq!(in_senses.len(), 1);
        assert_eq!(in_senses[0].id, listening.summary.id);

        let in_music = db
            .list_lessons(
                LessonFilter::Theme {
                    theme_id: music.id.clone(),
                },
                None,
            )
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
        assert!(matches!(blank_err, Err(DbError::Validation(_))));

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
        assert!(matches!(missing, Err(DbError::NotFound(_))));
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

        let all = db.list_lessons(LessonFilter::All, None).expect("list all");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, lesson.summary.id);
        assert!(all[0].theme_ids.is_empty());

        let unassigned = db
            .list_lessons(LessonFilter::Unassigned, None)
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
            .list_lessons(LessonFilter::All, None)
            .expect("list all")
            .is_empty());
        assert!(matches!(
            db.get_lesson(&lesson.summary.id),
            Err(DbError::NotFound(_))
        ));
        assert!(matches!(
            db.delete_lesson(&lesson.summary.id),
            Err(DbError::NotFound(_))
        ));
    }
}
