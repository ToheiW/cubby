use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::db::{Asset, Database, LessonDetail};
use crate::vault::VaultError;

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

pub(crate) fn normalize_tag_name(name: &str) -> Result<String, VaultError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation("Tag name cannot be empty.".to_string()));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn upsert_tag_in_tx(
    tx: &rusqlite::Transaction<'_>,
    name: &str,
    now: &str,
) -> Result<String, VaultError> {
    let normalized = normalize_tag_name(name)?;
    let existing_tag_id: Option<String> = tx
        .query_row(
            "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
            params![normalized],
            |row| row.get(0),
        )
        .optional()?;

    match existing_tag_id {
        Some(id) => Ok(id),
        None => {
            let new_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, ?3)",
                params![new_id, normalized, now],
            )?;
            Ok(new_id)
        }
    }
}

pub(crate) fn prune_orphan_tags(conn: &rusqlite::Connection) -> Result<(), VaultError> {
    conn.execute(
        "DELETE FROM tags
         WHERE NOT EXISTS (SELECT 1 FROM lesson_tags WHERE tag_id = tags.id)
           AND NOT EXISTS (SELECT 1 FROM asset_tags WHERE tag_id = tags.id)",
        [],
    )?;
    Ok(())
}

impl Database {
    pub(crate) fn list_lesson_tags(&self, lesson_id: &str) -> Result<Vec<Tag>, VaultError> {
        let mut stmt = self.conn().prepare(
            "SELECT t.id, t.name, t.created_at
             FROM lesson_tags lt
             INNER JOIN tags t ON t.id = lt.tag_id
             WHERE lt.lesson_id = ?1
             ORDER BY t.name COLLATE NOCASE ASC, t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![lesson_id], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<Tag>, _>>().map_err(VaultError::from)
    }

    pub(crate) fn list_asset_tags(&self, asset_id: &str) -> Result<Vec<Tag>, VaultError> {
        let mut stmt = self.conn().prepare(
            "SELECT t.id, t.name, t.created_at
             FROM asset_tags at
             INNER JOIN tags t ON t.id = at.tag_id
             WHERE at.asset_id = ?1
             ORDER BY t.name COLLATE NOCASE ASC, t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![asset_id], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<Tag>, _>>().map_err(VaultError::from)
    }

    pub fn list_tags(&self) -> Result<Vec<Tag>, VaultError> {
        let mut stmt = self.conn().prepare(
            "SELECT id, name, created_at
             FROM tags
             ORDER BY name COLLATE NOCASE ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<Tag>, _>>().map_err(VaultError::from)
    }

    pub fn attach_tag_to_lesson(
        &mut self,
        lesson_id: &str,
        name: &str,
    ) -> Result<LessonDetail, VaultError> {
        let _ = self.get_lesson(lesson_id)?;
        let normalized = normalize_tag_name(name)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        let existing_tag_id: Option<String> = tx
            .query_row(
                "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
                params![normalized],
                |row| row.get(0),
            )
            .optional()?;

        let tag_id = match existing_tag_id {
            Some(id) => id,
            None => {
                let new_id = Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, ?3)",
                    params![new_id, normalized, now],
                )?;
                new_id
            }
        };

        tx.execute(
            "INSERT OR IGNORE INTO lesson_tags (lesson_id, tag_id) VALUES (?1, ?2)",
            params![lesson_id, tag_id],
        )?;
        tx.execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, lesson_id],
        )?;
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn detach_tag_from_lesson(
        &mut self,
        lesson_id: &str,
        tag_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        let _ = self.get_lesson(lesson_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "DELETE FROM lesson_tags WHERE lesson_id = ?1 AND tag_id = ?2",
            params![lesson_id, tag_id],
        )?;
        prune_orphan_tags(&tx)?;
        tx.execute(
            "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
            params![now, lesson_id],
        )?;
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn attach_tag_to_asset(&mut self, asset_id: &str, name: &str) -> Result<Asset, VaultError> {
        let _ = self.get_asset(asset_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        let tag_id = upsert_tag_in_tx(&tx, name, &now)?;
        tx.execute(
            "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
            params![asset_id, tag_id],
        )?;
        tx.execute(
            "UPDATE assets SET updated_at = ?1 WHERE id = ?2",
            params![now, asset_id],
        )?;
        tx.commit()?;

        self.get_asset(asset_id)
    }

    pub fn detach_tag_from_asset(
        &mut self,
        asset_id: &str,
        tag_id: &str,
    ) -> Result<Asset, VaultError> {
        let _ = self.get_asset(asset_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn_mut().transaction()?;
        tx.execute(
            "DELETE FROM asset_tags WHERE asset_id = ?1 AND tag_id = ?2",
            params![asset_id, tag_id],
        )?;
        prune_orphan_tags(&tx)?;
        tx.execute(
            "UPDATE assets SET updated_at = ?1 WHERE id = ?2",
            params![now, asset_id],
        )?;
        tx.commit()?;

        self.get_asset(asset_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{CreateLessonInput, CreateThemeInput, ListLessonsInput, NavSelection};

    #[test]
    fn attaches_tags_many_to_many_deduplicates_case_insensitively_and_rejects_blank() {
        let mut db = Database::open_in_memory().expect("in memory db");

        let lesson_a = db
            .create_lesson(CreateLessonInput {
                title: "Tambourine Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = db
            .create_lesson(CreateLessonInput {
                title: "Rainstick Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        // Blank Tag name must be rejected
        let blank_err = db.attach_tag_to_lesson(&lesson_a.summary.id, "   ");
        assert!(matches!(blank_err, Err(VaultError::Validation(_))));

        // Missing Lesson must return NotFound
        let missing_err = db.attach_tag_to_lesson("nonexistent-lesson", "Craft");
        assert!(matches!(missing_err, Err(VaultError::NotFound(_))));

        // Attach new Tags to lesson A
        let after_first = db
            .attach_tag_to_lesson(&lesson_a.summary.id, "  Songs/Tambourins  ")
            .expect("attach songs tag");
        assert_eq!(after_first.summary.tags.len(), 1);
        assert_eq!(after_first.summary.tags[0].name, "Songs/Tambourins");
        let songs_tag_id = after_first.summary.tags[0].id.clone();

        // Attaching case-variant on same Lesson does not duplicate Tag or link
        let after_dup_same = db
            .attach_tag_to_lesson(&lesson_a.summary.id, "songs/tambourins")
            .expect("attach case-variant on same lesson");
        assert_eq!(after_dup_same.summary.tags.len(), 1);
        assert_eq!(after_dup_same.summary.tags[0].id, songs_tag_id);
        assert_eq!(after_dup_same.summary.tags[0].name, "Songs/Tambourins");

        // Attaching case-variant on Lesson B reuses the same Tag ID
        let b_with_songs = db
            .attach_tag_to_lesson(&lesson_b.summary.id, "SONGS/TAMBOURINS")
            .expect("attach case-variant on lesson b");
        assert_eq!(b_with_songs.summary.tags.len(), 1);
        assert_eq!(b_with_songs.summary.tags[0].id, songs_tag_id);

        // Attach a second Tag to Lesson B
        let b_with_two = db
            .attach_tag_to_lesson(&lesson_b.summary.id, "Craft")
            .expect("attach craft tag");
        assert_eq!(
            b_with_two
                .summary
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Craft", "Songs/Tambourins"]
        );

        // list_tags returns both deduplicated Tags sorted case-insensitively
        let all_tags = db.list_tags().expect("list tags");
        assert_eq!(
            all_tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Craft", "Songs/Tambourins"]
        );
    }

    #[test]
    fn detaching_or_deleting_last_lesson_prunes_orphaned_tags() {
        let mut db = Database::open_in_memory().expect("in memory db");

        let lesson_a = db
            .create_lesson(CreateLessonInput {
                title: "Circle Song".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = db
            .create_lesson(CreateLessonInput {
                title: "Paper Collage".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        let a_tagged = db
            .attach_tag_to_lesson(&lesson_a.summary.id, "Songs")
            .expect("attach songs to a");
        let songs_id = a_tagged.summary.tags[0].id.clone();

        db.attach_tag_to_lesson(&lesson_b.summary.id, "songs")
            .expect("attach songs to b");
        let b_tagged = db
            .attach_tag_to_lesson(&lesson_b.summary.id, "Craft")
            .expect("attach craft to b");
        let craft_id = b_tagged
            .summary
            .tags
            .iter()
            .find(|t| t.name == "Craft")
            .expect("craft tag")
            .id
            .clone();

        // Detach Songs from Lesson A -> Songs still attached to Lesson B, so NOT pruned
        let a_after_detach = db
            .detach_tag_from_lesson(&lesson_a.summary.id, &songs_id)
            .expect("detach songs from a");
        assert!(a_after_detach.summary.tags.is_empty());
        assert_eq!(db.list_tags().expect("list tags").len(), 2);

        // Detach Craft from Lesson B -> zero Lessons carry Craft, so Craft is pruned
        let b_after_detach = db
            .detach_tag_from_lesson(&lesson_b.summary.id, &craft_id)
            .expect("detach craft from b");
        assert_eq!(b_after_detach.summary.tags.len(), 1);
        assert_eq!(b_after_detach.summary.tags[0].id, songs_id);
        let remaining_tags = db.list_tags().expect("list tags");
        assert_eq!(remaining_tags.len(), 1);
        assert_eq!(remaining_tags[0].id, songs_id);

        // Deleting Lesson B (the last Lesson with Songs) also prunes Songs
        db.delete_lesson(&lesson_b.summary.id)
            .expect("delete lesson b");
        assert!(db.list_tags().expect("list tags after delete").is_empty());
    }

    #[test]
    fn lists_lessons_filtered_by_tag_composed_with_theme_all_and_unassigned() {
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

        let l1 = db
            .create_lesson(CreateLessonInput {
                title: "Senses Craft".to_string(),
                theme_ids: vec![senses.id.clone()],
            })
            .expect("create l1");
        let l2 = db
            .create_lesson(CreateLessonInput {
                title: "Music Craft".to_string(),
                theme_ids: vec![music.id.clone()],
            })
            .expect("create l2");
        let l3 = db
            .create_lesson(CreateLessonInput {
                title: "Unassigned Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("create l3");
        let l4 = db
            .create_lesson(CreateLessonInput {
                title: "Senses Song".to_string(),
                theme_ids: vec![senses.id.clone()],
            })
            .expect("create l4");

        let l1_tagged = db
            .attach_tag_to_lesson(&l1.summary.id, "Craft")
            .expect("tag l1");
        let craft_id = l1_tagged.summary.tags[0].id.clone();
        db.attach_tag_to_lesson(&l2.summary.id, "Craft")
            .expect("tag l2");
        db.attach_tag_to_lesson(&l3.summary.id, "Craft")
            .expect("tag l3");
        let l4_tagged = db
            .attach_tag_to_lesson(&l4.summary.id, "Songs")
            .expect("tag l4");
        let songs_id = l4_tagged.summary.tags[0].id.clone();

        // All Lessons + Craft -> l1, l2, l3 (each summary includes its tags)
        let all_craft = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::All,
                tag_id: Some(craft_id.clone()),
                search_query: None,
            })
            .expect("all craft");
        let all_craft_ids: Vec<&str> = all_craft.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(all_craft.len(), 3);
        assert!(all_craft_ids.contains(&l1.summary.id.as_str()));
        assert!(all_craft_ids.contains(&l2.summary.id.as_str()));
        assert!(all_craft_ids.contains(&l3.summary.id.as_str()));
        assert!(all_craft
            .iter()
            .all(|l| l.tags.iter().any(|t| t.id == craft_id)));

        // Theme(The Senses) + Craft -> only l1
        let senses_craft = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: senses.id.clone(),
                },
                tag_id: Some(craft_id.clone()),
                search_query: None,
            })
            .expect("senses craft");
        assert_eq!(senses_craft.len(), 1);
        assert_eq!(senses_craft[0].id, l1.summary.id);

        // Unassigned + Craft -> only l3
        let unassigned_craft = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                tag_id: Some(craft_id),
                search_query: None,
            })
            .expect("unassigned craft");
        assert_eq!(unassigned_craft.len(), 1);
        assert_eq!(unassigned_craft[0].id, l3.summary.id);

        // Unassigned + Songs -> empty
        let unassigned_songs = db
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                tag_id: Some(songs_id),
                search_query: None,
            })
            .expect("unassigned songs");
        assert!(unassigned_songs.is_empty());
    }

    #[test]
    fn shared_tag_orphan_pruning_checks_both_lesson_tags_and_asset_tags() {
        use crate::db::{AssetKind, CreateAssetInput};

        let mut db = Database::open_in_memory().expect("in memory db");
        let lesson = db
            .create_lesson(CreateLessonInput {
                title: "Holiday Game".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        let asset = db
            .insert_asset(CreateAssetInput {
                id: None,
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze when music stops".to_string(),
                filename: None,
                relative_path: None,
                mime_type: "text/markdown".to_string(),
                kind: AssetKind::Text,
                size_bytes: 0,
                theme_ids: vec![],
                tag_names: vec![],
                lesson_id: None,
            })
            .expect("create text asset");

        // Attach "Game" to lesson and also link it to asset in asset_tags
        let tagged = db
            .attach_tag_to_lesson(&lesson.summary.id, "Game")
            .expect("attach game");
        let game_tag_id = tagged.summary.tags[0].id.clone();
        db.conn()
            .execute(
                "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
                params![asset.id, game_tag_id],
            )
            .expect("attach tag to asset");

        // Detaching from Lesson must NOT prune "Game" because Asset still references it
        db.detach_tag_from_lesson(&lesson.summary.id, &game_tag_id)
            .expect("detach from lesson");
        assert_eq!(db.list_tags().expect("tags").len(), 1);

        // Deleting Lesson must still NOT prune "Game"
        db.delete_lesson(&lesson.summary.id).expect("delete lesson");
        assert_eq!(db.list_tags().expect("tags").len(), 1);

        // Deleting the Asset (last reference) MUST prune "Game"
        db.delete_asset(&asset.id).expect("delete asset");
        assert!(db.list_tags().expect("tags after asset delete").is_empty());
    }
}
