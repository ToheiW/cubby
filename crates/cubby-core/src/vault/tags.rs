use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::invariants::{touch_assets, touch_lessons};
use super::{Asset, LessonDetail, Vault, VaultError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

fn normalize_tag_name(name: &str) -> Result<String, VaultError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Tag name cannot be empty.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub(super) fn upsert_tag_in_tx(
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

pub(super) fn prune_orphan_tags(conn: &Connection) -> Result<(), VaultError> {
    conn.execute(
        "DELETE FROM tags
         WHERE NOT EXISTS (SELECT 1 FROM lesson_tags WHERE tag_id = tags.id)
           AND NOT EXISTS (SELECT 1 FROM asset_tags WHERE tag_id = tags.id)
           AND NOT EXISTS (SELECT 1 FROM asset_group_tags WHERE tag_id = tags.id)",
        [],
    )?;
    Ok(())
}

impl Vault {
    pub fn list_tags(&self) -> Result<Vec<Tag>, VaultError> {
        let mut stmt = self.conn.prepare(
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
        rows.collect::<Result<Vec<Tag>, _>>()
            .map_err(VaultError::from)
    }

    /// Resolves candidate tag names case-insensitively against existing Vault Tags only.
    ///
    /// Unknown tag names are dropped rather than created. Returned names preserve their
    /// canonical stored casing in the Vault and are deduplicated in first-seen order.
    pub fn resolve_existing_tag_names(&self, tag_names: &[String]) -> Result<Vec<String>, VaultError> {
        if tag_names.is_empty() {
            return Ok(Vec::new());
        }
        let existing = self.list_tags()?;
        let mut canonical_by_lower = std::collections::HashMap::with_capacity(existing.len());
        for tag in existing {
            canonical_by_lower.insert(tag.name.to_lowercase(), tag.name);
        }

        let mut seen = std::collections::HashSet::new();
        let mut resolved = Vec::new();
        for raw in tag_names {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lower = trimmed.to_lowercase();
            if let Some(canonical) = canonical_by_lower.get(&lower) {
                if seen.insert(lower) {
                    resolved.push(canonical.clone());
                }
            }
        }
        Ok(resolved)
    }

    pub fn attach_tag_to_lesson(
        &mut self,
        lesson_id: &str,
        name: &str,
    ) -> Result<LessonDetail, VaultError> {
        let _ = self.get_lesson(lesson_id)?;
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        let tag_id = upsert_tag_in_tx(&tx, name, &now)?;
        tx.execute(
            "INSERT OR IGNORE INTO lesson_tags (lesson_id, tag_id) VALUES (?1, ?2)",
            params![lesson_id, tag_id],
        )?;
        touch_lessons(&tx, &[lesson_id], &now)?;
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

        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM lesson_tags WHERE lesson_id = ?1 AND tag_id = ?2",
            params![lesson_id, tag_id],
        )?;
        prune_orphan_tags(&tx)?;
        touch_lessons(&tx, &[lesson_id], &now)?;
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn attach_tag_to_asset(&mut self, asset_id: &str, name: &str) -> Result<Asset, VaultError> {
        let asset = self.get_asset(asset_id)?;
        if asset.group_id.is_some() {
            return Err(VaultError::Validation(
                "Cannot modify Tags on a grouped Asset; update its Asset Group instead."
                    .to_string(),
            ));
        }
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        let tag_id = upsert_tag_in_tx(&tx, name, &now)?;
        tx.execute(
            "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
            params![asset_id, tag_id],
        )?;
        touch_assets(&tx, &[asset_id], &now)?;
        tx.commit()?;

        self.get_asset(asset_id)
    }

    pub fn detach_tag_from_asset(
        &mut self,
        asset_id: &str,
        tag_id: &str,
    ) -> Result<Asset, VaultError> {
        let asset = self.get_asset(asset_id)?;
        if asset.group_id.is_some() {
            return Err(VaultError::Validation(
                "Cannot modify Tags on a grouped Asset; update its Asset Group instead."
                    .to_string(),
            ));
        }
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM asset_tags WHERE asset_id = ?1 AND tag_id = ?2",
            params![asset_id, tag_id],
        )?;
        prune_orphan_tags(&tx)?;
        touch_assets(&tx, &[asset_id], &now)?;
        tx.commit()?;

        self.get_asset(asset_id)
    }

    pub fn rename_tag(&mut self, tag_id: &str, new_name: &str) -> Result<Tag, VaultError> {
        let normalized = normalize_tag_name(new_name)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

        let existing: Option<Tag> = tx
            .query_row(
                "SELECT id, name, created_at FROM tags WHERE id = ?1",
                params![tag_id],
                |row| {
                    Ok(Tag {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        created_at: row.get(2)?,
                    })
                },
            )
            .optional()?;
        let Some(existing) = existing else {
            return Err(VaultError::NotFound(format!("Tag not found: {tag_id}")));
        };

        let collision: Option<String> = tx
            .query_row(
                "SELECT name FROM tags WHERE name = ?1 COLLATE NOCASE AND id != ?2",
                params![normalized, tag_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(conflicting_name) = collision {
            return Err(VaultError::Validation(format!(
                "A Tag named '{conflicting_name}' already exists."
            )));
        }

        tx.execute(
            "UPDATE tags SET name = ?1 WHERE id = ?2",
            params![normalized, tag_id],
        )?;
        tx.commit()?;

        Ok(Tag {
            id: existing.id,
            name: normalized,
            created_at: existing.created_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{
        CreateLessonInput, CreateTextAssetInput, CreateThemeInput, ListLessonsInput, NavSelection,
    };
    use tempfile::TempDir;

    #[test]
    fn attaches_deduplicates_case_insensitively_validates_and_persists_tags_across_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TagAttachVault");

        let (lesson_a_id, lesson_b_id, asset_id, songs_tag_id, craft_tag_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");

            let lesson_a = vault
                .create_lesson(CreateLessonInput {
                    title: "Tambourine Circle".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson a");
            let lesson_b = vault
                .create_lesson(CreateLessonInput {
                    title: "Rainstick Craft".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson b");
            let asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Freeze Dance".to_string(),
                    notes_markdown: "Stop when the music stops".to_string(),
                    theme_ids: None,
                    tag_names: vec![],
                    lesson_id: None,
                    group_id: None,
                })
                .expect("create text asset");

            // Blank Tag name must be rejected for both Lessons and Assets
            assert!(matches!(
                vault.attach_tag_to_lesson(&lesson_a.summary.id, "   "),
                Err(VaultError::Validation(_))
            ));
            assert!(matches!(
                vault.attach_tag_to_asset(&asset.id, "   "),
                Err(VaultError::Validation(_))
            ));

            // Missing Lesson / Asset must return NotFound
            assert!(matches!(
                vault.attach_tag_to_lesson("nonexistent-lesson", "Craft"),
                Err(VaultError::NotFound(_))
            ));
            assert!(matches!(
                vault.attach_tag_to_asset("nonexistent-asset", "Craft"),
                Err(VaultError::NotFound(_))
            ));

            // Attach new Tag to Lesson A (trimmed)
            let after_first = vault
                .attach_tag_to_lesson(&lesson_a.summary.id, "  Songs/Tambourins  ")
                .expect("attach songs tag");
            assert_eq!(after_first.summary.tags.len(), 1);
            assert_eq!(after_first.summary.tags[0].name, "Songs/Tambourins");
            let songs_id = after_first.summary.tags[0].id.clone();

            // Case-variant on same Lesson does not duplicate Tag or link
            let after_dup_same = vault
                .attach_tag_to_lesson(&lesson_a.summary.id, "songs/tambourins")
                .expect("attach case-variant on same lesson");
            assert_eq!(after_dup_same.summary.tags.len(), 1);
            assert_eq!(after_dup_same.summary.tags[0].id, songs_id);
            assert_eq!(after_dup_same.summary.tags[0].name, "Songs/Tambourins");

            // Case-variant on Lesson B and Asset reuses the same Tag ID
            let b_with_songs = vault
                .attach_tag_to_lesson(&lesson_b.summary.id, "SONGS/TAMBOURINS")
                .expect("attach case-variant on lesson b");
            assert_eq!(b_with_songs.summary.tags.len(), 1);
            assert_eq!(b_with_songs.summary.tags[0].id, songs_id);

            let asset_with_songs = vault
                .attach_tag_to_asset(&asset.id, "songs/tambourins")
                .expect("attach case-variant on asset");
            assert_eq!(asset_with_songs.tags.len(), 1);
            assert_eq!(asset_with_songs.tags[0].id, songs_id);

            // Attach a second Tag to Lesson B -> sorted case-insensitively
            let b_with_two = vault
                .attach_tag_to_lesson(&lesson_b.summary.id, "Craft")
                .expect("attach craft tag");
            let craft_id = b_with_two
                .summary
                .tags
                .iter()
                .find(|t| t.name == "Craft")
                .expect("craft tag")
                .id
                .clone();
            assert_eq!(
                b_with_two
                    .summary
                    .tags
                    .iter()
                    .map(|t| t.name.as_str())
                    .collect::<Vec<_>>(),
                vec!["Craft", "Songs/Tambourins"]
            );

            (
                lesson_a.summary.id,
                lesson_b.summary.id,
                asset.id,
                songs_id,
                craft_id,
            )
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let persisted_tags = reopened.list_tags().expect("list persisted tags");
        assert_eq!(
            persisted_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Craft", "Songs/Tambourins"]
        );
        assert_eq!(persisted_tags[0].id, craft_tag_id);
        assert_eq!(persisted_tags[1].id, songs_tag_id);

        assert_eq!(
            reopened.get_asset(&asset_id).expect("asset").tags[0].id,
            songs_tag_id
        );
        let songs_lessons = reopened
            .list_lessons(ListLessonsInput {
                tag_id: Some(songs_tag_id),
                ..Default::default()
            })
            .expect("list songs lessons");
        let ids: Vec<&str> = songs_lessons.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(songs_lessons.len(), 2);
        assert!(ids.contains(&lesson_a_id.as_str()));
        assert!(ids.contains(&lesson_b_id.as_str()));
    }

    #[test]
    fn lists_lessons_filtered_by_tag_composed_with_theme_all_and_unassigned() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("TagFilterVault")).expect("create vault");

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

        let l1 = vault
            .create_lesson(CreateLessonInput {
                title: "Senses Craft".to_string(),
                theme_ids: vec![senses.id.clone()],
            })
            .expect("create l1");
        let l2 = vault
            .create_lesson(CreateLessonInput {
                title: "Music Craft".to_string(),
                theme_ids: vec![music.id.clone()],
            })
            .expect("create l2");
        let l3 = vault
            .create_lesson(CreateLessonInput {
                title: "Unassigned Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("create l3");
        let l4 = vault
            .create_lesson(CreateLessonInput {
                title: "Senses Song".to_string(),
                theme_ids: vec![senses.id.clone()],
            })
            .expect("create l4");

        let l1_tagged = vault
            .attach_tag_to_lesson(&l1.summary.id, "Craft")
            .expect("tag l1");
        let craft_id = l1_tagged.summary.tags[0].id.clone();
        vault
            .attach_tag_to_lesson(&l2.summary.id, "Craft")
            .expect("tag l2");
        vault
            .attach_tag_to_lesson(&l3.summary.id, "Craft")
            .expect("tag l3");
        let l4_tagged = vault
            .attach_tag_to_lesson(&l4.summary.id, "Songs")
            .expect("tag l4");
        let songs_id = l4_tagged.summary.tags[0].id.clone();

        // All Lessons + Craft -> l1, l2, l3 (each summary includes its tags)
        let all_craft = vault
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
        let senses_craft = vault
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
        let unassigned_craft = vault
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                tag_id: Some(craft_id),
                search_query: None,
            })
            .expect("unassigned craft");
        assert_eq!(unassigned_craft.len(), 1);
        assert_eq!(unassigned_craft[0].id, l3.summary.id);

        // Unassigned + Songs -> empty
        let unassigned_songs = vault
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
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("TagPruneVault")).expect("create vault");

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Circle Song".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Holiday Game".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze when music stops".to_string(),
                theme_ids: None,
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create text asset");

        // Shared tag "Game" attached to lesson_a, lesson_b, and asset
        let a_tagged = vault
            .attach_tag_to_lesson(&lesson_a.summary.id, "Game")
            .expect("attach game to a");
        let game_tag_id = a_tagged.summary.tags[0].id.clone();
        vault
            .attach_tag_to_lesson(&lesson_b.summary.id, "game")
            .expect("attach game to b");
        vault
            .attach_tag_to_asset(&asset.id, "GAME")
            .expect("attach game to asset");

        // Lesson-only tag "Craft" on lesson_b
        let b_with_craft = vault
            .attach_tag_to_lesson(&lesson_b.summary.id, "Craft")
            .expect("attach craft to b");
        let craft_tag_id = b_with_craft
            .summary
            .tags
            .iter()
            .find(|t| t.name == "Craft")
            .expect("craft tag")
            .id
            .clone();

        // Detach Craft from lesson_b -> zero references remain, so Craft is pruned immediately
        vault
            .detach_tag_from_lesson(&lesson_b.summary.id, &craft_tag_id)
            .expect("detach craft");
        assert_eq!(vault.list_tags().expect("tags").len(), 1);

        // Detach Game from lesson_a -> still referenced by lesson_b and asset, NOT pruned
        let a_after = vault
            .detach_tag_from_lesson(&lesson_a.summary.id, &game_tag_id)
            .expect("detach game from a");
        assert!(a_after.summary.tags.is_empty());
        assert_eq!(vault.list_tags().expect("tags").len(), 1);

        // Deleting lesson_b -> Game still referenced by asset, STILL NOT pruned
        vault
            .delete_lesson(&lesson_b.summary.id)
            .expect("delete lesson b");
        assert_eq!(vault.list_tags().expect("tags").len(), 1);

        // Detaching from nonexistent lesson or asset returns NotFound
        assert!(matches!(
            vault.detach_tag_from_lesson("nonexistent-lesson", &game_tag_id),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.detach_tag_from_asset("nonexistent-asset", &game_tag_id),
            Err(VaultError::NotFound(_))
        ));

        // Detaching Game from the Asset (last reference) MUST prune Game
        let asset_after = vault
            .detach_tag_from_asset(&asset.id, &game_tag_id)
            .expect("detach game from asset");
        assert!(asset_after.tags.is_empty());
        assert!(vault.list_tags().expect("tags after asset detach").is_empty());

        // Re-attach and verify deleting the Asset (last reference) also prunes the Tag
        vault
            .attach_tag_to_asset(&asset.id, "PruneOnDelete")
            .expect("re-attach");
        assert_eq!(vault.list_tags().expect("tags").len(), 1);
        vault.delete_asset(&asset.id).expect("delete asset");
        assert!(vault.list_tags().expect("tags after asset delete").is_empty());
    }

    #[test]
    fn renames_tag_with_validation_case_collision_checks_and_persistence() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("RenameTagVault");

        let (songs_id, craft_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Circle Time".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");
            let l1 = vault
                .attach_tag_to_lesson(&lesson.summary.id, "songs")
                .expect("attach songs");
            let songs_id = l1.summary.tags[0].id.clone();
            let l2 = vault
                .attach_tag_to_lesson(&lesson.summary.id, "Craft")
                .expect("attach craft");
            let craft_id = l2
                .summary
                .tags
                .iter()
                .find(|t| t.name == "Craft")
                .expect("craft tag")
                .id
                .clone();

            // Blank name rejected
            assert!(matches!(
                vault.rename_tag(&songs_id, "   "),
                Err(VaultError::Validation(_))
            ));

            // Unknown tag ID rejected
            assert!(matches!(
                vault.rename_tag("nonexistent-tag", "Music"),
                Err(VaultError::NotFound(_))
            ));

            // Case-insensitive collision with another tag rejected
            assert!(matches!(
                vault.rename_tag(&songs_id, "craft"),
                Err(VaultError::Validation(_))
            ));

            // Case-only rename on the same tag succeeds
            let recased = vault
                .rename_tag(&songs_id, "  Songs  ")
                .expect("recase same tag");
            assert_eq!(recased.id, songs_id);
            assert_eq!(recased.name, "Songs");

            // Rename to a genuinely new name succeeds
            let renamed = vault
                .rename_tag(&songs_id, "Circle Songs")
                .expect("rename tag");
            assert_eq!(renamed.id, songs_id);
            assert_eq!(renamed.name, "Circle Songs");

            (songs_id, craft_id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let tags = reopened.list_tags().expect("list tags");
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].id, songs_id);
        assert_eq!(tags[0].name, "Circle Songs");
        assert_eq!(tags[1].id, craft_id);
        assert_eq!(tags[1].name, "Craft");
    }

    #[test]
    fn resolve_existing_tag_names_matches_case_insensitively_and_drops_unknowns() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ResolveTagsVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Weather Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Worksheet")
            .expect("attach Worksheet");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Fine Motor")
            .expect("attach Fine Motor");

        let resolved = vault
            .resolve_existing_tag_names(&[
                "  worksheet  ".to_string(),
                "BrandNewTag".to_string(),
                "FINE MOTOR".to_string(),
                "WORKSHEET".to_string(),
                "   ".to_string(),
            ])
            .expect("resolve tags");

        assert_eq!(resolved, vec!["Worksheet", "Fine Motor"]);
        // Must not have created BrandNewTag.
        let all_tags: Vec<String> = vault
            .list_tags()
            .expect("list tags")
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(all_tags, vec!["Fine Motor", "Worksheet"]);
    }
}
