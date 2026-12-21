use std::collections::{HashMap, HashSet};

use chrono::Utc;
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::invariants::{
    ensure_themes_exist, sql_placeholders, touch_lessons, SQLITE_IN_CHUNK_SIZE,
};
use super::tags::prune_orphan_tags;
use super::{Asset, AssetGroup, AssetKind, NavSelection, PropItem, Tag, Vault, VaultError};

const DEFAULT_LESSON_TITLE: &str = "Untitled Lesson";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LessonSummary {
    pub id: String,
    pub title: String,
    pub aims_markdown: String,
    pub cover_asset_id: Option<String>,
    pub cover_asset: Option<Asset>,
    pub theme_ids: Vec<String>,
    pub tags: Vec<Tag>,
    /// Number of **Lesson Reflections** on this Lesson (for cheap badges; `ADR-0021`).
    pub reflection_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LessonDetail {
    #[serde(flatten)]
    pub summary: LessonSummary,
    pub props: Vec<PropItem>,
    pub assets: Vec<Asset>,
    pub asset_groups: Vec<AssetGroup>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ListLessonsInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub filter: NavSelection,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub search_query: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateLessonInput {
    pub title: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateLessonFromAssetsInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_group_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateLessonInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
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

struct LessonBaseRow {
    id: String,
    title: String,
    aims_markdown: String,
    cover_asset_id: Option<String>,
    created_at: String,
    updated_at: String,
}

impl LessonBaseRow {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            title: row.get(1)?,
            aims_markdown: row.get(2)?,
            cover_asset_id: row.get(3)?,
            created_at: row.get(4)?,
            updated_at: row.get(5)?,
        })
    }
}

/// Single canonical Lesson cover rule shared by both LessonDetail and LessonSummary hydration:
/// 1. Explicit `cover_asset_id` if it is a visual Asset linked directly or via a linked Asset Group.
/// 2. First directly linked visual Asset (in lesson_assets order).
/// 3. First linked Asset Group's cover visual Asset (in lesson_asset_groups order).
fn pick_lesson_cover_asset_id<'a>(
    explicit_cover_id: Option<&'a str>,
    direct_visual_ids: &'a [String],
    group_covers: &'a [(Option<&'a str>, &'a [String])],
) -> Option<&'a str> {
    if let Some(explicit_id) = explicit_cover_id {
        if direct_visual_ids.iter().any(|id| id == explicit_id) {
            return Some(explicit_id);
        }
        if group_covers
            .iter()
            .any(|(_, member_visual_ids)| member_visual_ids.iter().any(|id| id == explicit_id))
        {
            return Some(explicit_id);
        }
    }

    if let Some(first_direct) = direct_visual_ids.first() {
        return Some(first_direct.as_str());
    }

    for (group_explicit_cover_id, member_visual_ids) in group_covers {
        if let Some(group_cover_id) = group_explicit_cover_id {
            if member_visual_ids.iter().any(|id| id == group_cover_id) {
                return Some(group_cover_id);
            }
        }
        if let Some(first_member) = member_visual_ids.first() {
            return Some(first_member.as_str());
        }
    }

    None
}

fn pick_cover_asset(
    assets: &[Asset],
    asset_groups: &[AssetGroup],
    cover_asset_id: Option<&str>,
) -> Option<Asset> {
    let direct_visual_ids: Vec<String> = assets
        .iter()
        .filter(|asset| asset.kind.is_visual())
        .map(|asset| asset.id.clone())
        .collect();
    let group_visual_lists: Vec<(Option<&str>, Vec<String>)> = asset_groups
        .iter()
        .map(|group| {
            let ids = group
                .assets
                .iter()
                .filter(|asset| asset.kind.is_visual())
                .map(|asset| asset.id.clone())
                .collect();
            (group.cover_asset_id.as_deref(), ids)
        })
        .collect();
    let group_cover_slices: Vec<(Option<&str>, &[String])> = group_visual_lists
        .iter()
        .map(|(explicit, ids)| (*explicit, ids.as_slice()))
        .collect();

    let chosen_id =
        pick_lesson_cover_asset_id(cover_asset_id, &direct_visual_ids, &group_cover_slices)?;

    assets
        .iter()
        .find(|asset| asset.id == chosen_id)
        .or_else(|| {
            asset_groups
                .iter()
                .flat_map(|group| group.assets.iter())
                .find(|asset| asset.id == chosen_id)
        })
        .cloned()
}

pub(super) fn dedup_ids(ids: &[String]) -> Vec<String> {
    let mut unique = Vec::with_capacity(ids.len());
    for id in ids {
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    unique
}

pub(super) fn escape_like_pattern(raw: &str) -> String {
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

impl Vault {
    fn list_lessons_themes_and_tags_batch(
        &self,
        lesson_ids: &[&str],
    ) -> Result<(HashMap<String, Vec<String>>, HashMap<String, Vec<Tag>>), VaultError> {
        let mut theme_ids_by_lesson: HashMap<String, Vec<String>> =
            HashMap::with_capacity(lesson_ids.len());
        let mut tags_by_lesson: HashMap<String, Vec<Tag>> =
            HashMap::with_capacity(lesson_ids.len());

        for chunk in lesson_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());

            {
                let sql = format!(
                    "SELECT lt.lesson_id, t.id
                     FROM lesson_themes lt
                     INNER JOIN themes t ON t.id = lt.theme_id
                     WHERE lt.lesson_id IN ({placeholders})
                     ORDER BY t.sort_order ASC, t.created_at ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (lesson_id, theme_id) = row?;
                    theme_ids_by_lesson
                        .entry(lesson_id)
                        .or_default()
                        .push(theme_id);
                }
            }

            {
                let sql = format!(
                    "SELECT lt.lesson_id, t.id, t.name, t.created_at
                     FROM lesson_tags lt
                     INNER JOIN tags t ON t.id = lt.tag_id
                     WHERE lt.lesson_id IN ({placeholders})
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
                    let (lesson_id, tag) = row?;
                    tags_by_lesson.entry(lesson_id).or_default().push(tag);
                }
            }
        }

        Ok((theme_ids_by_lesson, tags_by_lesson))
    }

    pub fn create_lesson(&mut self, input: CreateLessonInput) -> Result<LessonDetail, VaultError> {
        let title = normalize_create_title(&input.title);
        let theme_ids = dedup_ids(&input.theme_ids);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_themes_exist(&tx, &theme_ids)?;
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
        let unique_group_ids = dedup_ids(&input.asset_group_ids);
        if unique_asset_ids.is_empty() && unique_group_ids.is_empty() {
            return Err(VaultError::Validation(
                "Select at least one Asset or Asset Group to create a Lesson.".to_string(),
            ));
        }

        let mut selected_groups = Vec::with_capacity(unique_group_ids.len());
        for group_id in &unique_group_ids {
            selected_groups.push(self.get_asset_group(group_id)?);
        }

        let mut selected_assets = Vec::with_capacity(unique_asset_ids.len());
        for asset_id in &unique_asset_ids {
            let asset = self.get_asset(asset_id)?;
            let covered_by_selected_group = asset
                .group_id
                .as_deref()
                .is_some_and(|gid| unique_group_ids.iter().any(|id| id == gid));
            if !covered_by_selected_group {
                selected_assets.push(asset);
            }
        }

        let resolved_theme_ids = match input.theme_ids {
            Some(ref explicit) => dedup_ids(explicit),
            None => {
                // Compute shared Themes (intersection) across all selected Assets & Asset Groups,
                // preserving the first item's Theme sort order.
                let mut theme_lists: Vec<&[String]> =
                    Vec::with_capacity(selected_assets.len() + selected_groups.len());
                for asset in &selected_assets {
                    theme_lists.push(&asset.theme_ids);
                }
                for group in &selected_groups {
                    theme_lists.push(&group.theme_ids);
                }
                if let Some((first, rest)) = theme_lists.split_first() {
                    first
                        .iter()
                        .filter(|tid| {
                            rest.iter()
                                .all(|list| list.iter().any(|other| other == *tid))
                        })
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                }
            }
        };

        let cover_asset_id = selected_assets
            .iter()
            .find(|asset| asset.kind.is_visual())
            .map(|asset| asset.id.clone())
            .or_else(|| {
                selected_groups
                    .iter()
                    .find_map(|group| group.cover_asset.as_ref().map(|asset| asset.id.clone()))
            });

        let mut union_tag_ids: Vec<String> = Vec::new();
        for asset in &selected_assets {
            for tag in &asset.tags {
                if !union_tag_ids.contains(&tag.id) {
                    union_tag_ids.push(tag.id.clone());
                }
            }
        }
        for group in &selected_groups {
            for tag in &group.tags {
                if !union_tag_ids.contains(&tag.id) {
                    union_tag_ids.push(tag.id.clone());
                }
            }
        }

        let lesson_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_themes_exist(&tx, &resolved_theme_ids)?;
        tx.execute(
            "INSERT INTO lessons (id, title, aims_markdown, cover_asset_id, created_at, updated_at)
             VALUES (?1, ?2, '', ?3, ?4, ?5)",
            params![lesson_id, DEFAULT_LESSON_TITLE, cover_asset_id, now, now],
        )?;

        for theme_id in &resolved_theme_ids {
            tx.execute(
                "INSERT INTO lesson_themes (lesson_id, theme_id) VALUES (?1, ?2)",
                params![lesson_id, theme_id],
            )?;
        }

        for (idx, asset) in selected_assets.iter().enumerate() {
            tx.execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, asset.id, idx as i64, now],
            )?;
        }

        for (idx, group) in selected_groups.iter().enumerate() {
            tx.execute(
                "INSERT INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, group.id, idx as i64, now],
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
        self.get_lessons_batch(&[id.to_string()], false)?
            .into_iter()
            .next()
            .ok_or_else(|| VaultError::NotFound(format!("Lesson not found: {id}")))
    }

    /// Batch-loads hydrated [`LessonDetail`] records (including all linked Assets,
    /// Asset Groups, Props, Themes, and Tags) in first-seen input order, deduplicating
    /// repeated IDs and silently skipping any missing IDs.
    pub fn get_lesson_details(&self, lesson_ids: &[String]) -> Result<Vec<LessonDetail>, VaultError> {
        self.get_lessons_batch(lesson_ids, true)
    }

    fn fetch_lesson_base_rows_by_ids(
        &self,
        unique_ids: &[String],
    ) -> Result<HashMap<String, LessonBaseRow>, VaultError> {
        let mut base_by_id: HashMap<String, LessonBaseRow> =
            HashMap::with_capacity(unique_ids.len());
        for chunk in unique_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let sql = format!(
                "SELECT id, title, aims_markdown, cover_asset_id, created_at, updated_at
                 FROM lessons
                 WHERE id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), LessonBaseRow::from_row)?;
            for row in rows {
                let base = row?;
                base_by_id.insert(base.id.clone(), base);
            }
        }
        Ok(base_by_id)
    }

    pub(super) fn get_lessons_batch(
        &self,
        lesson_ids: &[String],
        ignore_missing: bool,
    ) -> Result<Vec<LessonDetail>, VaultError> {
        let unique_ids = dedup_ids(lesson_ids);
        if unique_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut base_by_id = self.fetch_lesson_base_rows_by_ids(&unique_ids)?;

        let mut ordered_bases = Vec::with_capacity(unique_ids.len());
        for id in &unique_ids {
            match base_by_id.remove(id) {
                Some(base) => ordered_bases.push(base),
                None if ignore_missing => continue,
                None => return Err(VaultError::NotFound(format!("Lesson not found: {id}"))),
            }
        }

        if ordered_bases.is_empty() {
            return Ok(Vec::new());
        }

        let surviving_ids: Vec<&str> = ordered_bases.iter().map(|b| b.id.as_str()).collect();
        let (mut theme_ids_by_lesson, mut tags_by_lesson) =
            self.list_lessons_themes_and_tags_batch(&surviving_ids)?;
        let mut props_by_lesson = self.list_lessons_props_batch(&surviving_ids)?;
        let mut assets_by_lesson = self.list_lessons_assets_batch(&surviving_ids)?;
        let mut groups_by_lesson = self.list_lessons_asset_groups_batch(&surviving_ids)?;
        let reflection_counts = self.count_lesson_reflections_batch(&surviving_ids)?;

        let mut details = Vec::with_capacity(ordered_bases.len());
        for base in ordered_bases {
            let theme_ids = theme_ids_by_lesson.remove(&base.id).unwrap_or_default();
            let tags = tags_by_lesson.remove(&base.id).unwrap_or_default();
            let props = props_by_lesson.remove(&base.id).unwrap_or_default();
            let assets = assets_by_lesson.remove(&base.id).unwrap_or_default();
            let asset_groups = groups_by_lesson.remove(&base.id).unwrap_or_default();
            let cover_asset =
                pick_cover_asset(&assets, &asset_groups, base.cover_asset_id.as_deref());
            let reflection_count = reflection_counts.get(&base.id).copied().unwrap_or(0);

            details.push(LessonDetail {
                summary: LessonSummary {
                    id: base.id,
                    title: base.title,
                    aims_markdown: base.aims_markdown,
                    cover_asset_id: base.cover_asset_id,
                    cover_asset,
                    theme_ids,
                    tags,
                    reflection_count,
                    created_at: base.created_at,
                    updated_at: base.updated_at,
                },
                props,
                assets,
                asset_groups,
            });
        }

        Ok(details)
    }

    pub(super) fn get_lesson_summaries_by_ids(
        &self,
        lesson_ids: &[String],
    ) -> Result<Vec<LessonSummary>, VaultError> {
        let unique_ids = dedup_ids(lesson_ids);
        if unique_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut base_by_id = self.fetch_lesson_base_rows_by_ids(&unique_ids)?;

        let mut ordered_bases = Vec::with_capacity(unique_ids.len());
        for id in &unique_ids {
            if let Some(base) = base_by_id.remove(id) {
                ordered_bases.push(base);
            }
        }

        self.hydrate_lesson_summaries_batch(ordered_bases)
    }

    fn hydrate_lesson_summaries_batch(
        &self,
        base_rows: Vec<LessonBaseRow>,
    ) -> Result<Vec<LessonSummary>, VaultError> {
        if base_rows.is_empty() {
            return Ok(Vec::new());
        }

        let lesson_ids: Vec<&str> = base_rows.iter().map(|b| b.id.as_str()).collect();
        let (mut theme_ids_by_lesson, mut tags_by_lesson) =
            self.list_lessons_themes_and_tags_batch(&lesson_ids)?;

        let mut direct_visual_ids_by_lesson: HashMap<String, Vec<String>> =
            HashMap::with_capacity(lesson_ids.len());
        let mut linked_groups_by_lesson: HashMap<String, Vec<(String, Option<String>)>> =
            HashMap::with_capacity(lesson_ids.len());
        let mut all_group_ids: Vec<String> = Vec::new();
        let mut seen_group_ids: HashSet<String> = HashSet::new();

        for chunk in lesson_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());

            {
                let visual_kinds = AssetKind::VISUAL_SQL_IN_CLAUSE;
                let sql = format!(
                    "SELECT la.lesson_id, a.id
                     FROM lesson_assets la
                     INNER JOIN assets a ON a.id = la.asset_id
                     WHERE la.lesson_id IN ({placeholders}) AND a.kind IN ({visual_kinds})
                     ORDER BY la.sort_order ASC, la.created_at ASC, la.rowid ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (lesson_id, asset_id) = row?;
                    direct_visual_ids_by_lesson
                        .entry(lesson_id)
                        .or_default()
                        .push(asset_id);
                }
            }

            {
                let sql = format!(
                    "SELECT lag.lesson_id, ag.id, ag.cover_asset_id
                     FROM lesson_asset_groups lag
                     INNER JOIN asset_groups ag ON ag.id = lag.group_id
                     WHERE lag.lesson_id IN ({placeholders})
                     ORDER BY lag.sort_order ASC, lag.created_at ASC, lag.rowid ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                })?;
                for row in rows {
                    let (lesson_id, group_id, group_cover_id) = row?;
                    if seen_group_ids.insert(group_id.clone()) {
                        all_group_ids.push(group_id.clone());
                    }
                    linked_groups_by_lesson
                        .entry(lesson_id)
                        .or_default()
                        .push((group_id, group_cover_id));
                }
            }
        }

        let mut visual_members_by_group: HashMap<String, Vec<String>> =
            HashMap::with_capacity(all_group_ids.len());
        for chunk in all_group_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let visual_kinds = AssetKind::VISUAL_SQL_IN_CLAUSE;
            let sql = format!(
                "SELECT a.group_id, a.id
                 FROM assets a
                 WHERE a.group_id IN ({placeholders}) AND a.kind IN ({visual_kinds})
                 ORDER BY a.group_sort_order ASC, a.created_at ASC, a.rowid ASC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (group_id, asset_id) = row?;
                visual_members_by_group
                    .entry(group_id)
                    .or_default()
                    .push(asset_id);
            }
        }

        let empty_ids: Vec<String> = Vec::new();
        let mut chosen_cover_ids: Vec<Option<String>> = Vec::with_capacity(base_rows.len());
        let mut unique_cover_asset_ids: Vec<String> = Vec::new();
        let mut seen_cover_asset_ids: HashSet<String> = HashSet::new();

        for base in &base_rows {
            let direct_visuals = direct_visual_ids_by_lesson
                .get(&base.id)
                .map(Vec::as_slice)
                .unwrap_or(&empty_ids);
            let group_covers: Vec<(Option<&str>, &[String])> = linked_groups_by_lesson
                .get(&base.id)
                .map(|groups| {
                    groups
                        .iter()
                        .map(|(gid, explicit_cover)| {
                            let members = visual_members_by_group
                                .get(gid)
                                .map(Vec::as_slice)
                                .unwrap_or(&empty_ids);
                            (explicit_cover.as_deref(), members)
                        })
                        .collect()
                })
                .unwrap_or_default();

            let chosen = pick_lesson_cover_asset_id(
                base.cover_asset_id.as_deref(),
                direct_visuals,
                &group_covers,
            )
            .map(str::to_string);

            if let Some(ref cid) = chosen {
                if seen_cover_asset_ids.insert(cid.clone()) {
                    unique_cover_asset_ids.push(cid.clone());
                }
            }
            chosen_cover_ids.push(chosen);
        }

        let cover_assets_by_id = self.get_assets_by_ids(&unique_cover_asset_ids)?;
        let reflection_counts = self.count_lesson_reflections_batch(&lesson_ids)?;

        let mut summaries = Vec::with_capacity(base_rows.len());
        for (base, chosen_cover_id) in base_rows.into_iter().zip(chosen_cover_ids) {
            let theme_ids = theme_ids_by_lesson.remove(&base.id).unwrap_or_default();
            let tags = tags_by_lesson.remove(&base.id).unwrap_or_default();
            let cover_asset = chosen_cover_id.and_then(|cid| cover_assets_by_id.get(&cid).cloned());
            let reflection_count = reflection_counts.get(&base.id).copied().unwrap_or(0);

            summaries.push(LessonSummary {
                id: base.id,
                title: base.title,
                aims_markdown: base.aims_markdown,
                cover_asset_id: base.cover_asset_id,
                cover_asset,
                theme_ids,
                tags,
                reflection_count,
                created_at: base.created_at,
                updated_at: base.updated_at,
            });
        }

        Ok(summaries)
    }

    fn is_asset_linked_to_lesson(
        &self,
        lesson_id: &str,
        asset: &Asset,
    ) -> Result<bool, VaultError> {
        if asset.lesson_ids.iter().any(|id| id == lesson_id) {
            return Ok(true);
        }
        if let Some(ref group_id) = asset.group_id {
            let linked_via_group: Option<i64> = self
                .conn
                .query_row(
                    "SELECT 1 FROM lesson_asset_groups WHERE lesson_id = ?1 AND group_id = ?2",
                    params![lesson_id, group_id],
                    |row| row.get(0),
                )
                .optional()?;
            if linked_via_group.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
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
            NavSelection::Inbox
            | NavSelection::Timetable
            | NavSelection::Calendar
            | NavSelection::Classroom => {
                return Ok(Vec::new())
            }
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
                    OR EXISTS (
                        SELECT 1 FROM lesson_asset_groups lag
                        INNER JOIN asset_groups ag ON ag.id = lag.group_id
                        WHERE lag.lesson_id = l.id
                          AND (
                              LOWER(ag.title) LIKE ?{idx} ESCAPE '\\'
                              OR LOWER(ag.notes_markdown) LIKE ?{idx} ESCAPE '\\'
                              OR EXISTS (
                                  SELECT 1 FROM assets m
                                  WHERE m.group_id = ag.id
                                    AND (
                                        LOWER(m.title) LIKE ?{idx} ESCAPE '\\'
                                        OR LOWER(COALESCE(m.filename, '')) LIKE ?{idx} ESCAPE '\\'
                                        OR LOWER(m.notes_markdown) LIKE ?{idx} ESCAPE '\\'
                                    )
                              )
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

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), LessonBaseRow::from_row)?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        self.hydrate_lesson_summaries_batch(base_rows)
    }

    pub fn update_lesson(&self, input: UpdateLessonInput) -> Result<LessonDetail, VaultError> {
        let existing = self.get_lesson(&input.id)?;
        let next_title = match input.title {
            Some(ref t) => normalize_update_title(t)?,
            None => existing.summary.title,
        };
        let next_aims = input.aims_markdown.unwrap_or(existing.summary.aims_markdown);
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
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

        let tx = self.conn.transaction()?;
        ensure_themes_exist(&tx, &unique_theme_ids)?;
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
        touch_lessons(&tx, &[lesson_id], &now)?;
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn set_lesson_cover_asset(
        &self,
        lesson_id: &str,
        asset_id: Option<&str>,
    ) -> Result<LessonDetail, VaultError> {
        let _ = self.get_lesson(lesson_id)?;
        let target_asset = match asset_id {
            Some(target_id) => Some(self.get_asset(target_id)?),
            None => None,
        };
        if let Some(ref target_asset) = target_asset {
            if !self.is_asset_linked_to_lesson(lesson_id, target_asset)? {
                return Err(VaultError::Validation(
                    "Cover Asset must be linked to the same Lesson.".to_string(),
                ));
            }
            if !target_asset.kind.is_visual() {
                return Err(VaultError::Validation(
                    "Only image, PDF, and Office Assets can be set as a Lesson cover.".to_string(),
                ));
            }
            if target_asset.is_missing {
                return Err(VaultError::Validation(
                    "Missing Assets cannot be set as a Lesson cover.".to_string(),
                ));
            }
        }

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE lessons SET cover_asset_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![target_asset.as_ref().map(|a| a.id.as_str()), now, lesson_id],
        )?;
        self.get_lesson(lesson_id)
    }

    pub fn delete_lesson(&self, id: &str) -> Result<(), VaultError> {
        // Per ADR-0003, deleting a Lesson NEVER touches Asset files on disk.
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute("DELETE FROM lessons WHERE id = ?1", params![id])?;

        if changed == 0 {
            return Err(VaultError::NotFound(format!("Lesson not found: {id}")));
        }

        // Automatically prune any Tags orphaned across Lessons, Assets, and Asset Groups
        prune_orphan_tags(&tx)?;
        tx.commit()?;

        Ok(())
    }
}

#[cfg(test)]
mod tests;
