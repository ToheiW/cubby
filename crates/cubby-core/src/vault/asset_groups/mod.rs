use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;

use chrono::Utc;
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::assets::AssetBaseRow;
use crate::vault::invariants::{
    ensure_themes_exist, sql_placeholders, touch_asset_groups, touch_lessons, SQLITE_IN_CHUNK_SIZE,
};
use crate::vault::lessons::{dedup_ids, escape_like_pattern};
use crate::vault::tags::{prune_orphan_tags, upsert_tag_in_tx};
use crate::vault::{
    Asset, LessonDetail, LessonSummary, ListAssetsInput, NavSelection, Tag, Vault, VaultError,
};

const DEFAULT_GROUP_TITLE: &str = "Untitled Group";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateAssetGroupInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_names: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateAssetGroupInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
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

fn validate_ungrouped_assets_in_tx(
    tx: &rusqlite::Transaction<'_>,
    asset_ids: &[String],
) -> Result<(), VaultError> {
    for asset_id in asset_ids {
        let existing_group_id: Option<Option<String>> = tx
            .query_row(
                "SELECT group_id FROM assets WHERE id = ?1",
                params![asset_id],
                |row| row.get(0),
            )
            .optional()?;
        match existing_group_id {
            None => {
                return Err(VaultError::NotFound(format!("Asset not found: {asset_id}")));
            }
            Some(Some(_)) => {
                return Err(VaultError::Validation(format!(
                    "Asset '{asset_id}' already belongs to an Asset Group."
                )));
            }
            Some(None) => {}
        }
    }
    Ok(())
}

pub(in crate::vault) fn attach_assets_to_group_in_tx(
    tx: &rusqlite::Transaction<'_>,
    group_id: &str,
    asset_ids: &[String],
    start_sort_order: i64,
    now: &str,
) -> Result<(), VaultError> {
    for (offset, asset_id) in asset_ids.iter().enumerate() {
        tx.execute(
            "UPDATE assets
             SET group_id = ?1, group_sort_order = ?2, updated_at = ?3
             WHERE id = ?4",
            params![group_id, start_sort_order + offset as i64, now, asset_id],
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
    Ok(())
}

fn release_assets_from_group_in_tx(
    tx: &rusqlite::Transaction<'_>,
    asset_ids: &[&str],
    theme_ids: &[String],
    tags: &[Tag],
    now: &str,
) -> Result<(), VaultError> {
    for asset_id in asset_ids {
        for theme_id in theme_ids {
            tx.execute(
                "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                params![asset_id, theme_id],
            )?;
        }
        for tag in tags {
            tx.execute(
                "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
                params![asset_id, tag.id],
            )?;
        }
        tx.execute(
            "UPDATE assets SET group_id = NULL, group_sort_order = 0, updated_at = ?1 WHERE id = ?2",
            params![now, asset_id],
        )?;
    }
    Ok(())
}

impl Vault {
    fn list_asset_group_lesson_ids(&self, group_id: &str) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT l.id
             FROM lessons l
             WHERE EXISTS (
                 SELECT 1 FROM lesson_asset_groups lag
                 WHERE lag.lesson_id = l.id AND lag.group_id = ?1
             )
             OR EXISTS (
                 SELECT 1 FROM lesson_assets la
                 INNER JOIN assets a ON a.id = la.asset_id
                 WHERE la.lesson_id = l.id AND a.group_id = ?1
             )
             ORDER BY l.updated_at DESC, l.created_at DESC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(VaultError::from)
    }

    fn hydrate_asset_groups_batch(
        &self,
        base_rows: Vec<AssetGroupBaseRow>,
        search_query: Option<&str>,
    ) -> Result<Vec<AssetGroup>, VaultError> {
        if base_rows.is_empty() {
            return Ok(Vec::new());
        }

        let unique_ids: Vec<&str> = {
            let mut seen = HashSet::with_capacity(base_rows.len());
            let mut ids = Vec::with_capacity(base_rows.len());
            for row in &base_rows {
                if seen.insert(row.id.as_str()) {
                    ids.push(row.id.as_str());
                }
            }
            ids
        };

        let mut member_base_rows: Vec<AssetBaseRow> = Vec::new();
        let mut theme_ids_by_group: HashMap<String, Vec<String>> =
            HashMap::with_capacity(unique_ids.len());
        let mut tags_by_group: HashMap<String, Vec<Tag>> =
            HashMap::with_capacity(unique_ids.len());
        let mut lesson_ids_by_group: HashMap<String, Vec<String>> =
            HashMap::with_capacity(unique_ids.len());

        for chunk in unique_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());

            {
                let sql = format!(
                    "SELECT id, group_id, title, notes_markdown, filename, relative_path,
                            mime_type, kind, size_bytes, print_profile_id, print_overrides_json,
                            prep_steps_json, prep_no_prep_needed, already_made,
                            created_at, updated_at
                     FROM assets
                     WHERE group_id IN ({placeholders})
                     ORDER BY group_sort_order ASC, created_at ASC, rowid ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows =
                    stmt.query_map(params_from_iter(chunk.iter()), AssetBaseRow::from_row)?;
                for row in rows {
                    member_base_rows.push(row?);
                }
            }

            {
                let sql = format!(
                    "SELECT agt.group_id, t.id
                     FROM asset_group_themes agt
                     INNER JOIN themes t ON t.id = agt.theme_id
                     WHERE agt.group_id IN ({placeholders})
                     ORDER BY t.sort_order ASC, t.created_at ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (group_id, theme_id) = row?;
                    theme_ids_by_group
                        .entry(group_id)
                        .or_default()
                        .push(theme_id);
                }
            }

            {
                let sql = format!(
                    "SELECT agt.group_id, t.id, t.name, t.created_at
                     FROM asset_group_tags agt
                     INNER JOIN tags t ON t.id = agt.tag_id
                     WHERE agt.group_id IN ({placeholders})
                     ORDER BY t.name COLLATE NOCASE ASC, t.created_at ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        Tag {
                            id: row.get(1)?,
                            name: row.get(2)?,
                            created_at: row.get(3)?,
                        },
                    ))
                })?;
                for row in rows {
                    let (group_id, tag) = row?;
                    tags_by_group.entry(group_id).or_default().push(tag);
                }
            }

            {
                let sql = format!(
                    "SELECT g_l.group_id, l.id
                     FROM (
                         SELECT lag.group_id AS group_id, lag.lesson_id AS lesson_id
                         FROM lesson_asset_groups lag
                         WHERE lag.group_id IN ({placeholders})
                         UNION
                         SELECT a.group_id AS group_id, la.lesson_id AS lesson_id
                         FROM lesson_assets la
                         INNER JOIN assets a ON a.id = la.asset_id
                         WHERE a.group_id IN ({placeholders})
                     ) g_l
                     INNER JOIN lessons l ON l.id = g_l.lesson_id
                     ORDER BY l.updated_at DESC, l.created_at DESC"
                );
                let double_params = chunk.iter().chain(chunk.iter());
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(double_params), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (group_id, lesson_id) = row?;
                    lesson_ids_by_group
                        .entry(group_id)
                        .or_default()
                        .push(lesson_id);
                }
            }
        }

        let hydrated_members = self.hydrate_assets_batch(member_base_rows)?;
        let mut members_by_group: HashMap<String, Vec<Asset>> =
            HashMap::with_capacity(unique_ids.len());
        for member in hydrated_members {
            if let Some(ref gid) = member.group_id {
                members_by_group
                    .entry(gid.clone())
                    .or_default()
                    .push(member);
            }
        }

        let mut groups = Vec::with_capacity(base_rows.len());
        for base in base_rows {
            let assets = members_by_group
                .get(&base.id)
                .cloned()
                .unwrap_or_default();
            let theme_ids = theme_ids_by_group
                .get(&base.id)
                .cloned()
                .unwrap_or_default();
            let tags = tags_by_group.get(&base.id).cloned().unwrap_or_default();
            let lesson_ids = lesson_ids_by_group
                .get(&base.id)
                .cloned()
                .unwrap_or_default();
            let has_missing_files = assets.iter().any(|a| a.is_missing);
            let cover_asset = pick_group_cover_asset(base.cover_asset_id.as_deref(), &assets);
            let search_match_hint = compute_search_match_hint(
                &base.title,
                &base.notes_markdown,
                &tags,
                &assets,
                search_query,
            );

            groups.push(AssetGroup {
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
            });
        }

        Ok(groups)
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

        Ok(self
            .hydrate_asset_groups_batch(vec![base], None)?
            .into_iter()
            .next()
            .expect("single AssetGroupBaseRow hydrates to one AssetGroup"))
    }

    pub(super) fn get_asset_groups_by_ids(
        &self,
        group_ids: &[String],
    ) -> Result<HashMap<String, AssetGroup>, VaultError> {
        let unique_ids = dedup_ids(group_ids);
        if unique_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut base_rows = Vec::with_capacity(unique_ids.len());
        for chunk in unique_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let sql = format!(
                "SELECT id, title, notes_markdown, cover_asset_id, created_at, updated_at
                 FROM asset_groups
                 WHERE id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows =
                stmt.query_map(params_from_iter(chunk.iter()), AssetGroupBaseRow::from_row)?;
            for row in rows {
                base_rows.push(row?);
            }
        }

        let hydrated = self.hydrate_asset_groups_batch(base_rows, None)?;
        Ok(hydrated.into_iter().map(|g| (g.id.clone(), g)).collect())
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
        ensure_themes_exist(&tx, &unique_input_theme_ids)?;

        validate_ungrouped_assets_in_tx(&tx, &unique_asset_ids)?;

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

        attach_assets_to_group_in_tx(&tx, &id, &unique_asset_ids, 0, &now)?;

        tx.commit()?;

        self.get_asset_group(&id)
    }

    pub fn list_asset_group_member_ids(&self, group_id: &str) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM assets
             WHERE group_id = ?1
             ORDER BY group_sort_order ASC, created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<String>, _>>()?)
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
        ensure_themes_exist(&tx, &unique_theme_ids)?;
        tx.execute(
            "DELETE FROM asset_group_themes WHERE group_id = ?1",
            params![group_id],
        )?;
        for theme_id in &unique_theme_ids {
            tx.execute(
                "INSERT INTO asset_group_themes (group_id, theme_id) VALUES (?1, ?2)",
                params![group_id, theme_id],
            )?;
        }
        touch_asset_groups(&tx, &[group_id], &now)?;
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
        touch_asset_groups(&tx, &[group_id], &now)?;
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
        touch_asset_groups(&tx, &[group_id], &now)?;
        tx.commit()?;

        self.get_asset_group(group_id)
    }

    pub fn add_assets_to_group(
        &mut self,
        group_id: &str,
        asset_ids: &[String],
    ) -> Result<AssetGroup, VaultError> {
        let _ = self.get_asset_group(group_id)?;
        let unique_asset_ids = dedup_ids(asset_ids);
        if unique_asset_ids.is_empty() {
            return self.get_asset_group(group_id);
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;

        validate_ungrouped_assets_in_tx(&tx, &unique_asset_ids)?;

        let next_sort: i64 = tx.query_row(
            "SELECT COALESCE(MAX(group_sort_order) + 1, 0) FROM assets WHERE group_id = ?1",
            params![group_id],
            |row| row.get(0),
        )?;

        attach_assets_to_group_in_tx(&tx, group_id, &unique_asset_ids, next_sort, &now)?;

        prune_orphan_tags(&tx)?;
        touch_asset_groups(&tx, &[group_id], &now)?;
        tx.commit()?;

        self.get_asset_group(group_id)
    }

    pub fn reorder_asset_group_members(
        &mut self,
        group_id: &str,
        ordered_ids: &[String],
    ) -> Result<AssetGroup, VaultError> {
        let _ = self.get_asset_group(group_id)?;

        let existing_ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM assets
                 WHERE group_id = ?1
                 ORDER BY group_sort_order ASC, created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map(params![group_id], |row| row.get(0))?;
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
                "UPDATE assets SET group_sort_order = ?1 WHERE id = ?2 AND group_id = ?3",
                params![idx as i64, id, group_id],
            )?;
        }
        touch_asset_groups(&tx, &[group_id], &now)?;
        tx.commit()?;

        self.get_asset_group(group_id)
    }

    pub fn set_asset_group_cover(
        &self,
        group_id: &str,
        asset_id: Option<&str>,
    ) -> Result<AssetGroup, VaultError> {
        let _ = self.get_asset_group(group_id)?;
        let target_asset = match asset_id {
            Some(target_id) => Some(self.get_asset(target_id)?),
            None => None,
        };
        if let Some(ref target_asset) = target_asset {
            if target_asset.group_id.as_deref() != Some(group_id) {
                return Err(VaultError::Validation(
                    "Cover Asset must belong to this Asset Group.".to_string(),
                ));
            }
            if !target_asset.kind.is_visual() {
                return Err(VaultError::Validation(
                    "Only image, PDF, and Office Assets can be set as an Asset Group cover."
                        .to_string(),
                ));
            }
            if target_asset.is_missing {
                return Err(VaultError::Validation(
                    "Missing Assets cannot be set as an Asset Group cover.".to_string(),
                ));
            }
        }

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE asset_groups SET cover_asset_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![target_asset.as_ref().map(|a| a.id.as_str()), now, group_id],
        )?;

        self.get_asset_group(group_id)
    }

    pub fn remove_asset_from_group(
        &mut self,
        group_id: &str,
        asset_id: &str,
    ) -> Result<AssetGroup, VaultError> {
        let group = self.get_asset_group(group_id)?;
        let asset = self.get_asset(asset_id)?;
        if asset.group_id.as_deref() != Some(group_id) {
            return Err(VaultError::Validation(format!(
                "Asset '{asset_id}' does not belong to Asset Group '{group_id}'."
            )));
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        release_assets_from_group_in_tx(&tx, &[asset_id], &group.theme_ids, &group.tags, &now)?;
        if group.cover_asset_id.as_deref() == Some(asset_id) {
            tx.execute(
                "UPDATE asset_groups SET cover_asset_id = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, group_id],
            )?;
        } else {
            touch_asset_groups(&tx, &[group_id], &now)?;
        }
        tx.execute(
            "UPDATE lessons
             SET cover_asset_id = NULL, updated_at = ?1
             WHERE cover_asset_id = ?2
               AND NOT EXISTS (
                   SELECT 1 FROM lesson_assets
                   WHERE lesson_id = lessons.id AND asset_id = ?2
               )",
            params![now, asset_id],
        )?;
        tx.commit()?;

        self.get_asset_group(group_id)
    }

    pub fn ungroup_asset_group(&mut self, group_id: &str) -> Result<(), VaultError> {
        let group = self.get_asset_group(group_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;

        let member_ids: Vec<&str> = group.assets.iter().map(|m| m.id.as_str()).collect();
        release_assets_from_group_in_tx(&tx, &member_ids, &group.theme_ids, &group.tags, &now)?;

        let direct_lesson_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT lesson_id FROM lesson_asset_groups WHERE group_id = ?1",
            )?;
            let rows = stmt.query_map(params![group_id], |row| row.get(0))?;
            rows.collect::<Result<Vec<String>, _>>()?
        };

        for lesson_id in &direct_lesson_ids {
            let mut next_sort: i64 = tx.query_row(
                "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
                params![lesson_id],
                |row| row.get(0),
            )?;
            for member in &group.assets {
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![lesson_id, member.id, next_sort, now],
                )?;
                if inserted > 0 {
                    next_sort += 1;
                }
            }
        }
        touch_lessons(&tx, &direct_lesson_ids, &now)?;

        tx.execute("DELETE FROM asset_groups WHERE id = ?1", params![group_id])?;
        prune_orphan_tags(&tx)?;
        tx.commit()?;

        Ok(())
    }

    pub fn delete_asset_group(
        &mut self,
        group_id: &str,
        delete_assets: bool,
    ) -> Result<(), VaultError> {
        if !delete_assets {
            return self.ungroup_asset_group(group_id);
        }

        let group = self.get_asset_group(group_id)?;
        let mut paths_to_trash = Vec::new();
        let mut asset_dirs = Vec::new();
        for member in &group.assets {
            if let Some(ref relative_path) = member.relative_path {
                let full_path = self.root.join(relative_path);
                if full_path.exists() {
                    paths_to_trash.push(full_path);
                }
                asset_dirs.push(self.root.join("assets").join(&member.id));
            }
        }

        if !paths_to_trash.is_empty() {
            self.trash.trash_paths(&paths_to_trash)?;
        }

        for asset_dir in asset_dirs {
            if asset_dir.is_dir() {
                if let Ok(mut entries) = fs::read_dir(&asset_dir) {
                    if entries.next().is_none() {
                        let _ = fs::remove_dir(&asset_dir);
                    }
                }
            }
        }

        let affected_lesson_ids: Vec<String> = dedup_ids(&group.lesson_ids);

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM assets WHERE group_id = ?1", params![group_id])?;
        tx.execute("DELETE FROM asset_groups WHERE id = ?1", params![group_id])?;
        prune_orphan_tags(&tx)?;
        touch_lessons(&tx, &affected_lesson_ids, &now)?;
        tx.commit()?;

        Ok(())
    }

    pub fn list_asset_group_lessons(
        &self,
        group_id: &str,
    ) -> Result<Vec<LessonSummary>, VaultError> {
        let _ = self.get_asset_group(group_id)?;
        let lesson_ids = self.list_asset_group_lesson_ids(group_id)?;
        self.get_lesson_summaries_by_ids(&lesson_ids)
    }

    pub(super) fn list_lessons_asset_groups_batch(
        &self,
        lesson_ids: &[&str],
    ) -> Result<HashMap<String, Vec<AssetGroup>>, VaultError> {
        if lesson_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut pairs: Vec<(String, AssetGroupBaseRow)> = Vec::new();
        for chunk in lesson_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let sql = format!(
                "SELECT lag.lesson_id,
                        ag.id, ag.title, ag.notes_markdown, ag.cover_asset_id, ag.created_at, ag.updated_at
                 FROM lesson_asset_groups lag
                 INNER JOIN asset_groups ag ON ag.id = lag.group_id
                 WHERE lag.lesson_id IN ({placeholders})
                 ORDER BY lag.sort_order ASC, lag.created_at ASC, lag.rowid ASC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                let lesson_id: String = row.get(0)?;
                let base = AssetGroupBaseRow {
                    id: row.get(1)?,
                    title: row.get(2)?,
                    notes_markdown: row.get(3)?,
                    cover_asset_id: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                };
                Ok((lesson_id, base))
            })?;
            for row in rows {
                pairs.push(row?);
            }
        }

        let (owner_lesson_ids, base_rows): (Vec<String>, Vec<AssetGroupBaseRow>) =
            pairs.into_iter().unzip();
        let hydrated = self.hydrate_asset_groups_batch(base_rows, None)?;

        let mut by_lesson: HashMap<String, Vec<AssetGroup>> =
            HashMap::with_capacity(lesson_ids.len());
        for (lesson_id, group) in owner_lesson_ids.into_iter().zip(hydrated) {
            by_lesson.entry(lesson_id).or_default().push(group);
        }
        Ok(by_lesson)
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
            touch_lessons(&tx, &[lesson_id], &now)?;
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
            touch_lessons(&tx, &[lesson_id], &now)?;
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
            NavSelection::Inbox
            | NavSelection::Timetable
            | NavSelection::Calendar
            | NavSelection::Classroom => {
                return Ok(Vec::new())
            }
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

        if let Some(k) = input.kind.and_then(crate::vault::AssetFilterKind::as_asset_kind) {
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

        self.hydrate_asset_groups_batch(base_rows, trimmed_query)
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
mod tests;
