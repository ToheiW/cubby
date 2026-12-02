use std::cmp::Ordering;
use std::collections::HashSet;

use chrono::Utc;
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use uuid::Uuid;

use crate::vault::assets::AssetBaseRow;
use crate::vault::lessons::{dedup_ids, escape_like_pattern};
use crate::vault::tags::{prune_orphan_tags, upsert_tag_in_tx};
use crate::vault::{
    Asset, LessonDetail, LessonSummary, ListAssetsInput, NavSelection, Tag, Vault, VaultError,
};

const DEFAULT_GROUP_TITLE: &str = "Untitled Group";

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AssetGroup {
    pub id: String,
    pub title: String,
    pub notes_markdown: String,
    pub cover_asset_id: Option<String>,
    pub cover_asset: Option<Asset>,
    pub assets: Vec<Asset>,
    pub theme_ids: Vec<String>,
    pub tags: Vec<Tag>,
    pub lesson_ids: Vec<String>,
    pub has_missing_files: bool,
    pub search_match_hint: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(
    tag = "itemKind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AssetLibraryItem {
    #[serde(rename_all = "camelCase")]
    Asset { asset: Asset },
    #[serde(rename_all = "camelCase")]
    Group { group: AssetGroup },
}

impl AssetLibraryItem {
    fn sort_key(&self) -> (&str, &str) {
        match self {
            Self::Asset { asset } => (&asset.updated_at, &asset.created_at),
            Self::Group { group } => (&group.updated_at, &group.created_at),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateAssetGroupInput {
    #[serde(default)]
    #[specta(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub asset_ids: Vec<String>,
    #[serde(default)]
    #[specta(optional)]
    pub theme_ids: Vec<String>,
    #[serde(default)]
    #[specta(optional)]
    pub tag_names: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAssetGroupInput {
    pub id: String,
    #[serde(default)]
    #[specta(optional)]
    pub title: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub notes_markdown: Option<String>,
}

struct AssetGroupBaseRow {
    id: String,
    title: String,
    notes_markdown: String,
    cover_asset_id: Option<String>,
    created_at: String,
    updated_at: String,
}

impl AssetGroupBaseRow {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            title: row.get(1)?,
            notes_markdown: row.get(2)?,
            cover_asset_id: row.get(3)?,
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
        })
    }
}

fn pick_group_cover_asset(cover_asset_id: Option<&str>, assets: &[Asset]) -> Option<Asset> {
    if let Some(explicit_id) = cover_asset_id {
        if let Some(found) = assets
            .iter()
            .find(|a| a.id == explicit_id && a.kind.is_visual())
        {
            return Some(found.clone());
        }
    }
    assets.iter().find(|a| a.kind.is_visual()).cloned()
}

fn compute_search_match_hint(
    group_title: &str,
    group_notes: &str,
    group_tags: &[Tag],
    members: &[Asset],
    search_query: Option<&str>,
) -> Option<String> {
    let query = search_query.map(str::trim).filter(|q| !q.is_empty())?;
    let needle = query.to_lowercase();

    let matches_group_own = group_title.to_lowercase().contains(&needle)
        || group_notes.to_lowercase().contains(&needle)
        || group_tags
            .iter()
            .any(|t| t.name.to_lowercase().contains(&needle));
    if matches_group_own {
        return None;
    }

    for member in members {
        if let Some(ref filename) = member.filename {
            if filename.to_lowercase().contains(&needle) {
                return Some(filename.clone());
            }
        }
        if member.title.to_lowercase().contains(&needle)
            || member.notes_markdown.to_lowercase().contains(&needle)
        {
            return Some(member.title.clone());
        }
    }

    None
}

impl Vault {
    fn list_asset_group_theme_ids(&self, group_id: &str) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT t.id
             FROM asset_group_themes agt
             INNER JOIN themes t ON t.id = agt.theme_id
             WHERE agt.group_id = ?1
             ORDER BY t.sort_order ASC, t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(VaultError::from)
    }

    fn list_asset_group_tags(&self, group_id: &str) -> Result<Vec<Tag>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT t.id, t.name, t.created_at
             FROM asset_group_tags agt
             INNER JOIN tags t ON t.id = agt.tag_id
             WHERE agt.group_id = ?1
             ORDER BY t.name COLLATE NOCASE ASC, t.created_at ASC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<Tag>, _>>()
            .map_err(VaultError::from)
    }

    fn list_asset_group_lesson_ids(&self, group_id: &str) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT lag.lesson_id
             FROM lesson_asset_groups lag
             INNER JOIN lessons l ON l.id = lag.lesson_id
             WHERE lag.group_id = ?1
             ORDER BY l.updated_at DESC, l.created_at DESC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(VaultError::from)
    }

    fn list_asset_group_members(&self, group_id: &str) -> Result<Vec<Asset>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, group_id, title, notes_markdown, filename, relative_path,
                    mime_type, kind, size_bytes, created_at, updated_at
             FROM assets
             WHERE group_id = ?1
             ORDER BY group_sort_order ASC, created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![group_id], AssetBaseRow::from_row)?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        let mut members = Vec::with_capacity(base_rows.len());
        for base in base_rows {
            members.push(self.hydrate_asset_row(base)?);
        }
        Ok(members)
    }

    fn hydrate_asset_group_row(
        &self,
        base: AssetGroupBaseRow,
        search_query: Option<&str>,
    ) -> Result<AssetGroup, VaultError> {
        let assets = self.list_asset_group_members(&base.id)?;
        let theme_ids = self.list_asset_group_theme_ids(&base.id)?;
        let tags = self.list_asset_group_tags(&base.id)?;
        let lesson_ids = self.list_asset_group_lesson_ids(&base.id)?;
        let has_missing_files = assets.iter().any(|a| a.is_missing);
        let cover_asset = pick_group_cover_asset(base.cover_asset_id.as_deref(), &assets);
        let search_match_hint = compute_search_match_hint(
            &base.title,
            &base.notes_markdown,
            &tags,
            &assets,
            search_query,
        );

        Ok(AssetGroup {
            id: base.id,
            title: base.title,
            notes_markdown: base.notes_markdown,
            cover_asset_id: base.cover_asset_id,
            cover_asset,
            assets,
            theme_ids,
            tags,
            lesson_ids,
            has_missing_files,
            search_match_hint,
            created_at: base.created_at,
            updated_at: base.updated_at,
        })
    }

    pub fn get_asset_group(&self, group_id: &str) -> Result<AssetGroup, VaultError> {
        let base = self
            .conn
            .query_row(
                "SELECT id, title, notes_markdown, cover_asset_id, created_at, updated_at
                 FROM asset_groups
                 WHERE id = ?1",
                params![group_id],
                AssetGroupBaseRow::from_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Asset Group not found: {group_id}")))?;

        self.hydrate_asset_group_row(base, None)
    }

    pub fn create_asset_group(
        &mut self,
        input: CreateAssetGroupInput,
    ) -> Result<AssetGroup, VaultError> {
        let title = match input.title {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(VaultError::Validation(
                        "Asset Group title cannot be empty.".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => DEFAULT_GROUP_TITLE.to_string(),
        };

        let unique_asset_ids = dedup_ids(&input.asset_ids);
        let unique_input_theme_ids = dedup_ids(&input.theme_ids);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;

        // Validate every explicit theme_id exists
        for theme_id in &unique_input_theme_ids {
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM themes WHERE id = ?1",
                    params![theme_id],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(VaultError::NotFound(format!("Theme not found: {theme_id}")));
            }
        }

        // Validate every member asset exists and is currently ungrouped
        let mut union_theme_ids: Vec<String> = Vec::new();
        let mut seen_themes: HashSet<String> = HashSet::new();
        let mut union_tag_ids: Vec<String> = Vec::new();
        let mut seen_tags: HashSet<String> = HashSet::new();

        for theme_id in &unique_input_theme_ids {
            if seen_themes.insert(theme_id.clone()) {
                union_theme_ids.push(theme_id.clone());
            }
        }

        for asset_id in &unique_asset_ids {
            let existing_group_id: Option<Option<String>> = tx
                .query_row(
                    "SELECT group_id FROM assets WHERE id = ?1",
                    params![asset_id],
                    |row| row.get(0),
                )
                .optional()?;
            match existing_group_id {
                None => {
                    return Err(VaultError::NotFound(format!(
                        "Asset not found: {asset_id}"
                    )));
                }
                Some(Some(_)) => {
                    return Err(VaultError::Validation(format!(
                        "Asset '{asset_id}' already belongs to an Asset Group."
                    )));
                }
                Some(None) => {}
            }

            {
                let mut stmt =
                    tx.prepare("SELECT theme_id FROM asset_themes WHERE asset_id = ?1")?;
                let rows = stmt.query_map(params![asset_id], |row| row.get::<_, String>(0))?;
                for theme_id in rows {
                    let theme_id = theme_id?;
                    if seen_themes.insert(theme_id.clone()) {
                        union_theme_ids.push(theme_id);
                    }
                }
            }

            {
                let mut stmt =
                    tx.prepare("SELECT tag_id FROM asset_tags WHERE asset_id = ?1")?;
                let rows = stmt.query_map(params![asset_id], |row| row.get::<_, String>(0))?;
                for tag_id in rows {
                    let tag_id = tag_id?;
                    if seen_tags.insert(tag_id.clone()) {
                        union_tag_ids.push(tag_id);
                    }
                }
            }
        }

        tx.execute(
            "INSERT INTO asset_groups (id, title, notes_markdown, cover_asset_id, created_at, updated_at)
             VALUES (?1, ?2, '', NULL, ?3, ?4)",
            params![id, title, now, now],
        )?;

        for theme_id in &union_theme_ids {
            tx.execute(
                "INSERT OR IGNORE INTO asset_group_themes (group_id, theme_id) VALUES (?1, ?2)",
                params![id, theme_id],
            )?;
        }

        for raw_tag_name in &input.tag_names {
            let trimmed = raw_tag_name.trim();
            if trimmed.is_empty() {
                continue;
            }
            let tag_id = upsert_tag_in_tx(&tx, trimmed, &now)?;
            if seen_tags.insert(tag_id.clone()) {
                union_tag_ids.push(tag_id);
            }
        }

        for tag_id in &union_tag_ids {
            tx.execute(
                "INSERT OR IGNORE INTO asset_group_tags (group_id, tag_id) VALUES (?1, ?2)",
                params![id, tag_id],
            )?;
        }

        for (idx, asset_id) in unique_asset_ids.iter().enumerate() {
            tx.execute(
                "UPDATE assets
                 SET group_id = ?1, group_sort_order = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![id, idx as i64, now, asset_id],
            )?;
            tx.execute(
                "DELETE FROM asset_themes WHERE asset_id = ?1",
                params![asset_id],
            )?;
            tx.execute(
                "DELETE FROM asset_tags WHERE asset_id = ?1",
                params![asset_id],
            )?;
        }

        tx.commit()?;

        self.get_asset_group(&id)
    }

    pub fn update_asset_group(
        &self,
        input: UpdateAssetGroupInput,
    ) -> Result<AssetGroup, VaultError> {
        let existing = self.get_asset_group(&input.id)?;
        let next_title = match input.title {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(VaultError::Validation(
                        "Asset Group title cannot be empty.".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => existing.title,
        };
        let next_notes = input.notes_markdown.unwrap_or(existing.notes_markdown);
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "UPDATE asset_groups SET title = ?1, notes_markdown = ?2, updated_at = ?3 WHERE id = ?4",
            params![next_title, next_notes, now, input.id],
        )?;

        self.get_asset_group(&input.id)
    }

    pub fn set_asset_group_themes(
        &mut self,
        group_id: &str,
        theme_ids: &[String],
    ) -> Result<AssetGroup, VaultError> {
        let _ = self.get_asset_group(group_id)?;
        let unique_theme_ids = dedup_ids(theme_ids);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM asset_group_themes WHERE group_id = ?1",
            params![group_id],
        )?;
        for theme_id in &unique_theme_ids {
            tx.execute(
                "INSERT OR IGNORE INTO asset_group_themes (group_id, theme_id) VALUES (?1, ?2)",
                params![group_id, theme_id],
            )?;
        }
        tx.execute(
            "UPDATE asset_groups SET updated_at = ?1 WHERE id = ?2",
            params![now, group_id],
        )?;
        tx.commit()?;

        self.get_asset_group(group_id)
    }

    pub fn attach_tag_to_asset_group(
        &mut self,
        group_id: &str,
        name: &str,
    ) -> Result<AssetGroup, VaultError> {
        let _ = self.get_asset_group(group_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        let tag_id = upsert_tag_in_tx(&tx, name, &now)?;
        tx.execute(
            "INSERT OR IGNORE INTO asset_group_tags (group_id, tag_id) VALUES (?1, ?2)",
            params![group_id, tag_id],
        )?;
        tx.execute(
            "UPDATE asset_groups SET updated_at = ?1 WHERE id = ?2",
            params![now, group_id],
        )?;
        tx.commit()?;

        self.get_asset_group(group_id)
    }

    pub fn detach_tag_from_asset_group(
        &mut self,
        group_id: &str,
        tag_id: &str,
    ) -> Result<AssetGroup, VaultError> {
        let _ = self.get_asset_group(group_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM asset_group_tags WHERE group_id = ?1 AND tag_id = ?2",
            params![group_id, tag_id],
        )?;
        prune_orphan_tags(&tx)?;
        tx.execute(
            "UPDATE asset_groups SET updated_at = ?1 WHERE id = ?2",
            params![now, group_id],
        )?;
        tx.commit()?;

        self.get_asset_group(group_id)
    }

    pub fn list_asset_group_lessons(
        &self,
        group_id: &str,
    ) -> Result<Vec<LessonSummary>, VaultError> {
        let _ = self.get_asset_group(group_id)?;
        let lesson_ids = self.list_asset_group_lesson_ids(group_id)?;
        let mut lessons = Vec::with_capacity(lesson_ids.len());
        for lesson_id in lesson_ids {
            let detail = self.get_lesson(&lesson_id)?;
            lessons.push(detail.summary);
        }
        Ok(lessons)
    }

    pub(super) fn list_lesson_asset_groups(
        &self,
        lesson_id: &str,
    ) -> Result<Vec<AssetGroup>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT ag.id, ag.title, ag.notes_markdown, ag.cover_asset_id, ag.created_at, ag.updated_at
             FROM lesson_asset_groups lag
             INNER JOIN asset_groups ag ON ag.id = lag.group_id
             WHERE lag.lesson_id = ?1
             ORDER BY lag.sort_order ASC, lag.created_at ASC, lag.rowid ASC",
        )?;
        let rows = stmt.query_map(params![lesson_id], AssetGroupBaseRow::from_row)?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        let mut groups = Vec::with_capacity(base_rows.len());
        for base in base_rows {
            groups.push(self.hydrate_asset_group_row(base, None)?);
        }
        Ok(groups)
    }

    pub fn link_asset_groups_to_lesson(
        &mut self,
        lesson_id: &str,
        group_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        let existing_lesson = self.get_lesson(lesson_id)?;
        let unique_group_ids = dedup_ids(group_ids);
        if unique_group_ids.is_empty() {
            return Ok(existing_lesson);
        }

        let mut selected_groups = Vec::with_capacity(unique_group_ids.len());
        for group_id in &unique_group_ids {
            selected_groups.push(self.get_asset_group(group_id)?);
        }

        let new_cover_asset_id = if existing_lesson.summary.cover_asset.is_none() {
            selected_groups
                .iter()
                .find_map(|g| g.cover_asset.as_ref().map(|a| a.id.clone()))
        } else {
            None
        };

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        let mut next_sort: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_asset_groups WHERE lesson_id = ?1",
            params![lesson_id],
            |row| row.get(0),
        )?;

        let mut changed = false;
        for group_id in &unique_group_ids {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, group_id, next_sort, now],
            )?;
            if inserted > 0 {
                next_sort += 1;
                changed = true;
            }

            // Replace any redundant individual member links in this Lesson with the single group link
            // while leaving lessons.cover_asset_id intact if it points to a visual member of this group.
            let removed_redundant = tx.execute(
                "DELETE FROM lesson_assets
                 WHERE lesson_id = ?1
                   AND asset_id IN (SELECT id FROM assets WHERE group_id = ?2)",
                params![lesson_id, group_id],
            )?;
            if removed_redundant > 0 {
                changed = true;
            }
        }

        if let Some(ref cover_id) = new_cover_asset_id {
            tx.execute(
                "UPDATE lessons SET cover_asset_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![cover_id, now, lesson_id],
            )?;
        } else if changed {
            tx.execute(
                "UPDATE lessons SET updated_at = ?1 WHERE id = ?2",
                params![now, lesson_id],
            )?;
        }

        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn unlink_asset_group_from_lesson(
        &mut self,
        lesson_id: &str,
        group_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        let existing_lesson = self.get_lesson(lesson_id)?;
        let should_clear_cover = match existing_lesson.summary.cover_asset_id.as_deref() {
            Some(cover_id) => {
                let belongs_to_group = existing_lesson
                    .asset_groups
                    .iter()
                    .find(|g| g.id == group_id)
                    .is_some_and(|g| g.assets.iter().any(|a| a.id == cover_id));
                let is_directly_linked = existing_lesson.assets.iter().any(|a| a.id == cover_id);
                belongs_to_group && !is_directly_linked
            }
            None => false,
        };

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM lesson_asset_groups WHERE lesson_id = ?1 AND group_id = ?2",
            params![lesson_id, group_id],
        )?;
        if should_clear_cover {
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

    pub fn list_asset_groups(&self, input: ListAssetsInput) -> Result<Vec<AssetGroup>, VaultError> {
        let mut sql = String::from(
            "SELECT ag.id, ag.title, ag.notes_markdown, ag.cover_asset_id, ag.created_at, ag.updated_at
             FROM asset_groups ag",
        );
        let mut conditions: Vec<String> = Vec::new();
        let mut bind_values: Vec<Value> = Vec::new();

        match input.filter {
            NavSelection::All => {}
            NavSelection::Unassigned => {
                conditions.push(
                    "NOT EXISTS (SELECT 1 FROM asset_group_themes agt WHERE agt.group_id = ag.id)"
                        .to_string(),
                );
            }
            NavSelection::Theme { theme_id } => {
                bind_values.push(Value::Text(theme_id));
                let idx = bind_values.len();
                conditions.push(format!(
                    "EXISTS (SELECT 1 FROM asset_group_themes agt WHERE agt.group_id = ag.id AND agt.theme_id = ?{idx})"
                ));
            }
        }

        for tag_id in dedup_ids(&input.tag_ids) {
            bind_values.push(Value::Text(tag_id));
            let idx = bind_values.len();
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM asset_group_tags agtag WHERE agtag.group_id = ag.id AND agtag.tag_id = ?{idx})"
            ));
        }

        if let Some(k) = input.kind {
            bind_values.push(Value::Text(k.as_str().to_string()));
            let idx = bind_values.len();
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM assets m WHERE m.group_id = ag.id AND m.kind = ?{idx})"
            ));
        }

        if input.unused_only {
            conditions.push(
                "(
                    NOT EXISTS (SELECT 1 FROM lesson_asset_groups lag WHERE lag.group_id = ag.id)
                    AND NOT EXISTS (
                        SELECT 1 FROM assets m
                        INNER JOIN lesson_assets la ON la.asset_id = m.id
                        WHERE m.group_id = ag.id
                    )
                )"
                .to_string(),
            );
        }

        let trimmed_query = input
            .search_query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty());

        if let Some(trimmed) = trimmed_query {
            let pattern = escape_like_pattern(&trimmed.to_lowercase());
            bind_values.push(Value::Text(pattern));
            let idx = bind_values.len();
            conditions.push(format!(
                "(
                    LOWER(ag.title) LIKE ?{idx} ESCAPE '\\'
                    OR LOWER(ag.notes_markdown) LIKE ?{idx} ESCAPE '\\'
                    OR EXISTS (
                        SELECT 1 FROM asset_group_tags agtag
                        INNER JOIN tags t ON t.id = agtag.tag_id
                        WHERE agtag.group_id = ag.id AND LOWER(t.name) LIKE ?{idx} ESCAPE '\\'
                    )
                    OR EXISTS (
                        SELECT 1 FROM assets m
                        WHERE m.group_id = ag.id
                          AND (
                              LOWER(m.title) LIKE ?{idx} ESCAPE '\\'
                              OR LOWER(COALESCE(m.filename, '')) LIKE ?{idx} ESCAPE '\\'
                              OR LOWER(m.notes_markdown) LIKE ?{idx} ESCAPE '\\'
                          )
                    )
                )"
            ));
        }

        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" ORDER BY ag.updated_at DESC, ag.created_at DESC");

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), AssetGroupBaseRow::from_row)?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        let mut groups = Vec::with_capacity(base_rows.len());
        for base in base_rows {
            groups.push(self.hydrate_asset_group_row(base, trimmed_query)?);
        }
        Ok(groups)
    }

    pub fn list_asset_library_items(
        &self,
        input: ListAssetsInput,
    ) -> Result<Vec<AssetLibraryItem>, VaultError> {
        let standalone_assets = self.list_assets(input.clone())?;
        let groups = self.list_asset_groups(input)?;

        let mut items: Vec<AssetLibraryItem> =
            Vec::with_capacity(standalone_assets.len() + groups.len());
        for asset in standalone_assets {
            items.push(AssetLibraryItem::Asset { asset });
        }
        for group in groups {
            items.push(AssetLibraryItem::Group { group });
        }

        items.sort_by(|a, b| {
            let (a_upd, a_cre) = a.sort_key();
            let (b_upd, b_cre) = b.sort_key();
            b_upd.cmp(a_upd).then_with(|| match b_cre.cmp(a_cre) {
                Ordering::Equal => Ordering::Equal,
                ord => ord,
            })
        });

        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        CreateTextAssetInput, CreateThemeInput, ImportFileAssetsInput, ListAssetsInput,
        NavSelection,
    };

    #[test]
    fn creates_empty_group_inheriting_theme_and_tags_and_stays_alive() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("EmptyGroupVault")).expect("create vault");

        let winter = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("create theme");

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: None,
                asset_ids: vec![],
                theme_ids: vec![winter.id.clone()],
                tag_names: vec!["Craft".to_string(), "  ".to_string()],
            })
            .expect("create empty group");

        assert_eq!(group.title, "Untitled Group");
        assert!(group.assets.is_empty());
        assert_eq!(group.theme_ids, vec![winter.id.clone()]);
        assert_eq!(group.tags.len(), 1);
        assert_eq!(group.tags[0].name, "Craft");
        assert!(!group.has_missing_files);
        assert_eq!(group.cover_asset, None);

        // Top-level counts include the empty group
        assert_eq!(vault.info().expect("info").asset_count, 1);
        assert_eq!(vault.list_themes().expect("themes")[0].asset_count, 1);
    }

    #[test]
    fn groups_standalone_assets_atomically_unions_themes_and_tags_and_hides_members_from_top_level() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("GroupingVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let winter = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("create winter");
        let art = vault
            .create_theme(CreateThemeInput {
                name: "Art".to_string(),
                icon: "palette".to_string(),
                color: "rose".to_string(),
            })
            .expect("create art");

        let src_pdf = dir.path().join("template.pdf");
        let src_png = dir.path().join("example.png");
        fs::write(&src_pdf, b"%PDF-1.4 template").expect("write pdf");
        fs::write(&src_png, b"fake-png").expect("write png");

        let pdf = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![src_pdf.to_string_lossy().into_owned()],
                theme_ids: vec![winter.id.clone()],
                tag_names: vec!["Craft".to_string()],
                ..Default::default()
            })
            .expect("import pdf")
            .assets
            .remove(0);

        let png = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![src_png.to_string_lossy().into_owned()],
                theme_ids: vec![art.id.clone()],
                tag_names: vec!["Printable".to_string()],
                ..Default::default()
            })
            .expect("import png")
            .assets
            .remove(0);

        let standalone = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Snow Song".to_string(),
                notes_markdown: "Sing along".to_string(),
                theme_ids: Some(vec![winter.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                lesson_id: None,
            })
            .expect("create standalone");

        let pdf_rel_before = pdf.relative_path.clone().expect("pdf rel path");
        let png_rel_before = png.relative_path.clone().expect("png rel path");

        // Before grouping: 3 top-level items (2 in Winter, 1 in Art)
        assert_eq!(vault.info().expect("info").asset_count, 3);

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Snowman Craft".to_string()),
                asset_ids: vec![pdf.id.clone(), png.id.clone()],
                ..Default::default()
            })
            .expect("create group");

        assert_eq!(group.title, "Snowman Craft");
        assert_eq!(group.assets.len(), 2);
        assert_eq!(group.assets[0].id, pdf.id);
        assert_eq!(group.assets[1].id, png.id);
        assert_eq!(group.assets[0].group_id.as_deref(), Some(group.id.as_str()));
        assert_eq!(group.assets[1].group_id.as_deref(), Some(group.id.as_str()));

        // Group inherits union of member Themes & Tags
        assert_eq!(group.theme_ids, vec![winter.id.clone(), art.id.clone()]);
        let tag_names: Vec<&str> = group.tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(tag_names, vec!["Craft", "Printable"]);

        // Member-level Themes & Tags were cleared while grouped
        assert!(group.assets[0].theme_ids.is_empty());
        assert!(group.assets[0].tags.is_empty());
        assert!(group.assets[1].theme_ids.is_empty());
        assert!(group.assets[1].tags.is_empty());

        // Cover defaults to first visual member in order
        assert_eq!(
            group.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // On-disk paths unchanged (ADR-0003)
        assert_eq!(
            group.assets[0].relative_path.as_deref(),
            Some(pdf_rel_before.as_str())
        );
        assert_eq!(
            group.assets[1].relative_path.as_deref(),
            Some(png_rel_before.as_str())
        );
        assert!(vault_root.join(&pdf_rel_before).is_file());
        assert!(vault_root.join(&png_rel_before).is_file());

        // Members are hidden from top-level list_assets; library items has 1 standalone + 1 group
        let top_assets = vault
            .list_assets(ListAssetsInput::default())
            .expect("list assets");
        assert_eq!(top_assets.len(), 1);
        assert_eq!(top_assets[0].id, standalone.id);

        let library_items = vault
            .list_asset_library_items(ListAssetsInput::default())
            .expect("list library items");
        assert_eq!(library_items.len(), 2);

        // Top-level Vault & Theme counts reflect standalone Assets + Asset Groups cleanly
        assert_eq!(vault.info().expect("info").asset_count, 2);
        let themes = vault.list_themes().expect("themes");
        assert_eq!(themes[0].id, winter.id);
        assert_eq!(themes[0].asset_count, 2); // standalone + group
        assert_eq!(themes[1].id, art.id);
        assert_eq!(themes[1].asset_count, 1); // group

        // Exclusive membership: cannot group an Asset already in a group
        let dup_err = vault.create_asset_group(CreateAssetGroupInput {
            title: Some("Another Group".to_string()),
            asset_ids: vec![pdf.id.clone()],
            ..Default::default()
        });
        assert!(matches!(dup_err, Err(VaultError::Validation(_))));

        // Missing file detection on group
        fs::remove_file(vault_root.join(&pdf_rel_before)).expect("unlink pdf");
        let refreshed_group = vault.get_asset_group(&group.id).expect("refetch group");
        assert!(refreshed_group.has_missing_files);
    }

    #[test]
    fn updates_group_metadata_scopes_tags_and_retains_group_only_tags_during_orphan_pruning() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("GroupMetaVault");
        let (group_id, winter_id, craft_tag_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let winter = vault
                .create_theme(CreateThemeInput {
                    name: "Winter".to_string(),
                    icon: "snowflake".to_string(),
                    color: "sky".to_string(),
                })
                .expect("create winter");

            let group = vault
                .create_asset_group(CreateAssetGroupInput::default())
                .expect("create empty group");

            // Blank title rejected
            assert!(matches!(
                vault.update_asset_group(UpdateAssetGroupInput {
                    id: group.id.clone(),
                    title: Some("   ".to_string()),
                    notes_markdown: None,
                }),
                Err(VaultError::Validation(_))
            ));

            let updated = vault
                .update_asset_group(UpdateAssetGroupInput {
                    id: group.id.clone(),
                    title: Some("Snowman Craft".to_string()),
                    notes_markdown: Some("Print on heavy cardstock.".to_string()),
                })
                .expect("update group");
            assert_eq!(updated.title, "Snowman Craft");
            assert_eq!(updated.notes_markdown, "Print on heavy cardstock.");

            let themed = vault
                .set_asset_group_themes(&group.id, &[winter.id.clone()])
                .expect("set group themes");
            assert_eq!(themed.theme_ids, vec![winter.id.clone()]);

            let tagged = vault
                .attach_tag_to_asset_group(&group.id, "Craft")
                .expect("attach tag to group");
            assert_eq!(tagged.tags.len(), 1);
            let craft_id = tagged.tags[0].id.clone();

            // Scoped asset tags include group-only tags in both All and Theme scopes
            let all_scoped = vault
                .list_scoped_asset_tags(NavSelection::All)
                .expect("all scoped");
            assert_eq!(all_scoped.len(), 1);
            assert_eq!(all_scoped[0].id, craft_id);

            let winter_scoped = vault
                .list_scoped_asset_tags(NavSelection::Theme {
                    theme_id: winter.id.clone(),
                })
                .expect("winter scoped");
            assert_eq!(winter_scoped.len(), 1);
            assert_eq!(winter_scoped[0].id, craft_id);

            let unassigned_scoped = vault
                .list_scoped_asset_tags(NavSelection::Unassigned)
                .expect("unassigned scoped");
            assert!(unassigned_scoped.is_empty());

            // Orphan tag pruning must retain Craft while attached to the Asset Group
            let temp_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Temp".to_string(),
                    notes_markdown: String::new(),
                    theme_ids: None,
                    tag_names: vec!["Craft".to_string()],
                    lesson_id: None,
                })
                .expect("create temp asset");
            vault.delete_asset(&temp_asset.id).expect("delete temp asset");
            assert_eq!(vault.list_tags().expect("tags after asset delete").len(), 1);

            (group.id, winter.id, craft_id)
        };

        // Reopen and verify persistence + detach prunes orphan tag
        let mut reopened = Vault::open(&vault_root).expect("reopen");
        let loaded = reopened.get_asset_group(&group_id).expect("get group");
        assert_eq!(loaded.title, "Snowman Craft");
        assert_eq!(loaded.notes_markdown, "Print on heavy cardstock.");
        assert_eq!(loaded.theme_ids, vec![winter_id]);
        assert_eq!(loaded.tags.len(), 1);

        let detached = reopened
            .detach_tag_from_asset_group(&group_id, &craft_tag_id)
            .expect("detach tag");
        assert!(detached.tags.is_empty());
        assert!(reopened.list_tags().expect("tags pruned").is_empty());
    }
}
