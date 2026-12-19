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
mod tests {
    use std::fs;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        CreateTextAssetInput, CreateThemeInput, ImportFileAssetsInput, UpdateAssetInput,
    };

    #[test]
    fn lesson_crud_filters_theme_assignment_and_validation_persist_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LessonCrudVault");

        let (listening_id, draft_id, senses_id, music_id) = {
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

            let listening = vault
                .create_lesson(CreateLessonInput {
                    title: "Listening Walk".to_string(),
                    theme_ids: vec![senses.id.clone(), music.id.clone()],
                })
                .expect("create listening");
            let draft = vault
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

            // Validation & NotFound on update
            assert!(matches!(
                vault.update_lesson(UpdateLessonInput {
                    id: listening.summary.id.clone(),
                    title: Some("   ".to_string()),
                    aims_markdown: None,
                }),
                Err(VaultError::Validation(_))
            ));
            assert!(matches!(
                vault.update_lesson(UpdateLessonInput {
                    id: "nonexistent".to_string(),
                    title: Some("Valid".to_string()),
                    aims_markdown: None,
                }),
                Err(VaultError::NotFound(_))
            ));

            let updated = vault
                .update_lesson(UpdateLessonInput {
                    id: listening.summary.id.clone(),
                    title: Some("  Sound Scavenger Hunt  ".to_string()),
                    aims_markdown: Some("## Aims\nListen carefully.".to_string()),
                })
                .expect("update lesson");
            assert_eq!(updated.summary.title, "Sound Scavenger Hunt");
            assert_eq!(updated.summary.aims_markdown, "## Aims\nListen carefully.");

            // Filter by All, Unassigned, and each Theme
            assert_eq!(
                vault
                    .list_lessons(ListLessonsInput::default())
                    .expect("list all")
                    .len(),
                2
            );
            let unassigned = vault
                .list_lessons(ListLessonsInput {
                    filter: NavSelection::Unassigned,
                    ..Default::default()
                })
                .expect("list unassigned");
            assert_eq!(unassigned.len(), 1);
            assert_eq!(unassigned[0].id, draft.summary.id);

            let in_senses = vault
                .list_lessons(ListLessonsInput {
                    filter: NavSelection::Theme {
                        theme_id: senses.id.clone(),
                    },
                    ..Default::default()
                })
                .expect("list senses");
            assert_eq!(in_senses.len(), 1);
            assert_eq!(in_senses[0].id, listening.summary.id);

            // set_lesson_themes deduplicates IDs and rejects missing lesson
            let deduped = vault
                .set_lesson_themes(
                    &listening.summary.id,
                    &[senses.id.clone(), music.id.clone(), senses.id.clone()],
                )
                .expect("set deduplicated themes");
            assert_eq!(
                deduped.summary.theme_ids,
                vec![senses.id.clone(), music.id.clone()]
            );
            assert!(matches!(
                vault.set_lesson_themes("missing-lesson", &[senses.id.clone()]),
                Err(VaultError::NotFound(_))
            ));

            (listening.summary.id, draft.summary.id, senses.id, music.id)
        };

        let mut reopened = Vault::open(&vault_root).expect("reopen vault");
        let detail = reopened.get_lesson(&listening_id).expect("get lesson");
        assert_eq!(detail.summary.title, "Sound Scavenger Hunt");
        assert_eq!(detail.summary.aims_markdown, "## Aims\nListen carefully.");
        assert_eq!(detail.summary.theme_ids, vec![senses_id, music_id.clone()]);
        assert_eq!(reopened.info().expect("info").lesson_count, 2);

        // Narrow to Music only, then delete Music -> Lesson stays intact and becomes Unassigned
        let only_music = reopened
            .set_lesson_themes(&listening_id, &[music_id.clone()])
            .expect("narrow to music");
        assert_eq!(only_music.summary.theme_ids, vec![music_id.clone()]);

        reopened.delete_theme(&music_id).expect("delete music");

        let unassigned_after = reopened
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("list unassigned after theme delete");
        assert_eq!(unassigned_after.len(), 2);
        let ids: Vec<&str> = unassigned_after.iter().map(|l| l.id.as_str()).collect();
        assert!(ids.contains(&listening_id.as_str()));
        assert!(ids.contains(&draft_id.as_str()));
    }

    #[test]
    fn aims_markdown_round_trips_preserves_partial_updates_and_clears_across_vault_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MarkdownRoundTripVault");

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

        let lesson_id = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let created = vault
                .create_lesson(CreateLessonInput {
                    title: "Rhythm Circle".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");
            assert_eq!(created.summary.aims_markdown, "");

            let updated = vault
                .update_lesson(UpdateLessonInput {
                    id: created.summary.id.clone(),
                    title: None,
                    aims_markdown: Some(rich_markdown.to_string()),
                })
                .expect("save aims_markdown");
            assert_eq!(updated.summary.title, "Rhythm Circle");
            assert_eq!(updated.summary.aims_markdown, rich_markdown);

            // Updating title only preserves existing aims_markdown
            let renamed = vault
                .update_lesson(UpdateLessonInput {
                    id: created.summary.id.clone(),
                    title: Some("Rhythm & Freeze Circle".to_string()),
                    aims_markdown: None,
                })
                .expect("update title only");
            assert_eq!(renamed.summary.title, "Rhythm & Freeze Circle");
            assert_eq!(renamed.summary.aims_markdown, rich_markdown);

            created.summary.id
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let fetched = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(fetched.summary.title, "Rhythm & Freeze Circle");
        assert_eq!(fetched.summary.aims_markdown, rich_markdown);

        let listed = reopened
            .list_lessons(ListLessonsInput::default())
            .expect("list lessons");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].aims_markdown, rich_markdown);

        // Clearing aims_markdown back to empty string round-trips cleanly
        let cleared = reopened
            .update_lesson(UpdateLessonInput {
                id: lesson_id.clone(),
                title: None,
                aims_markdown: Some(String::new()),
            })
            .expect("clear aims_markdown");
        assert_eq!(cleared.summary.aims_markdown, "");
        assert_eq!(
            reopened
                .get_lesson(&lesson_id)
                .expect("refetch cleared")
                .summary
                .aims_markdown,
            ""
        );
    }

    #[test]
    fn deleting_lesson_preserves_assets_cascades_props_prunes_orphan_tags_and_rejects_missing() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PreserveAssetVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("worksheet.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 reusable").expect("write pdf");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Craft Collage".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");

        let prop = vault
            .add_prop(&lesson.summary.id, "Glue Stick")
            .expect("add prop");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "LessonOnlyTag")
            .expect("attach lesson-only tag");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "SharedTag")
            .expect("attach shared tag to lesson");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import asset");
        let asset = &imported.assets[0];
        vault
            .attach_tag_to_asset(&asset.id, "SharedTag")
            .expect("attach shared tag to asset");

        let asset_disk_path = vault.root().join(asset.relative_path.as_deref().unwrap());
        assert!(asset_disk_path.is_file());

        // Delete Lesson -> DB lesson row removed, Props cascaded, orphan Tags pruned,
        // Trash never called, and Asset stays intact on disk & in Vault.
        vault
            .delete_lesson(&lesson.summary.id)
            .expect("delete lesson");
        assert!(fake_trash.trashed_paths().is_empty());
        assert!(asset_disk_path.is_file());
        assert!(matches!(
            vault.get_lesson(&lesson.summary.id),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.delete_lesson(&lesson.summary.id),
            Err(VaultError::NotFound(_))
        ));

        // Prop was cascaded
        assert!(matches!(
            vault.delete_prop(&prop.id),
            Err(VaultError::NotFound(_))
        ));

        // LessonOnlyTag was pruned while SharedTag survives via the Asset
        let remaining_tags: Vec<String> = vault
            .list_tags()
            .expect("list tags")
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(remaining_tags, vec!["SharedTag"]);

        let remaining_asset = vault.get_asset(&asset.id).expect("asset still in vault");
        assert!(!remaining_asset.is_missing);
        assert!(remaining_asset.lesson_ids.is_empty());
        assert_eq!(remaining_asset.theme_ids, vec![theme.id]);
        assert_eq!(vault.info().expect("info").lesson_count, 0);
        assert_eq!(vault.info().expect("info").asset_count, 1);
    }

    #[test]
    fn searches_across_all_five_fields_escapes_like_wildcards_and_composes_filters_after_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("SearchVault");
        let import_dir = dir.path().join("imports");
        fs::create_dir_all(&import_dir).expect("create import dir");

        let audio_src = import_dir.join("nature_sounds_track.mp3");
        fs::write(&audio_src, b"ID3 audio").expect("write audio");
        let pdf_src = import_dir.join("cloud_template_a4.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 template").expect("write pdf");

        let (senses_id, weather_id, songs_tag_id, l1_id, l2_id, l3_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let senses = vault
                .create_theme(CreateThemeInput {
                    name: "The Senses".to_string(),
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

            // Lesson 1 (The Senses): matches by title (with %), aims (with _), multiple props, tag, and file asset
            let l1 = vault
                .create_lesson(CreateLessonInput {
                    title: "Listening Walk 100% Quiet".to_string(),
                    theme_ids: vec![senses.id.clone()],
                })
                .expect("create l1");
            vault
                .update_lesson(UpdateLessonInput {
                    id: l1.summary.id.clone(),
                    title: None,
                    aims_markdown: Some(
                        "Practice **auditory** discrimination with rain_drops.".to_string(),
                    ),
                })
                .expect("update l1 aims");
            vault
                .add_prop(&l1.summary.id, "Wooden Tambourine")
                .expect("add prop 1");
            vault
                .add_prop(&l1.summary.id, "Mini Tambourine Set")
                .expect("add prop 2");
            let l1_tagged = vault
                .attach_tag_to_lesson(&l1.summary.id, "Songs/Tambourins")
                .expect("tag l1");
            let songs_id = l1_tagged.summary.tags[0].id.clone();
            vault
                .import_file_assets(ImportFileAssetsInput {
                    source_paths: vec![audio_src.to_string_lossy().into_owned()],
                    lesson_id: Some(l1.summary.id.clone()),
                    ..Default::default()
                })
                .expect("import l1 audio");

            // Lesson 2 (Weather): matches by aims, tag, prop, and PDF asset filename
            let l2 = vault
                .create_lesson(CreateLessonInput {
                    title: "Cloud Collage".to_string(),
                    theme_ids: vec![weather.id.clone()],
                })
                .expect("create l2");
            vault
                .update_lesson(UpdateLessonInput {
                    id: l2.summary.id.clone(),
                    title: None,
                    aims_markdown: Some(
                        "Students cut cotton balls for cumulus clouds.".to_string(),
                    ),
                })
                .expect("update l2 aims");
            vault
                .add_prop(&l2.summary.id, "Cotton Balls")
                .expect("add l2 prop");
            vault
                .attach_tag_to_lesson(&l2.summary.id, "Craft")
                .expect("tag l2");
            vault
                .import_file_assets(ImportFileAssetsInput {
                    source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                    lesson_id: Some(l2.summary.id.clone()),
                    ..Default::default()
                })
                .expect("import l2 pdf");

            // Lesson 3 (Unassigned): shares "Tambourine" prop and "Songs/Tambourins" tag, plus asset with literal '\'
            let l3 = vault
                .create_lesson(CreateLessonInput {
                    title: "Morning Circle Draft".to_string(),
                    theme_ids: vec![],
                })
                .expect("create l3");
            vault
                .add_prop(&l3.summary.id, "Silk Scarves & Tambourine")
                .expect("add l3 prop");
            vault
                .attach_tag_to_lesson(&l3.summary.id, "Songs/Tambourins")
                .expect("tag l3");
            vault
                .create_text_asset(CreateTextAssetInput {
                    title: "notes\\guide.txt".to_string(),
                    notes_markdown: String::new(),
                    theme_ids: None,
                    tag_names: vec![],
                    lesson_id: Some(l3.summary.id.clone()),
                    group_id: None,
                })
                .expect("create l3 text asset");

            (
                senses.id,
                weather.id,
                songs_id,
                l1.summary.id,
                l2.summary.id,
                l3.summary.id,
            )
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");

        // Whitespace search returns all 3 lessons
        assert_eq!(
            reopened
                .list_lessons(ListLessonsInput {
                    search_query: Some("   ".to_string()),
                    ..Default::default()
                })
                .expect("whitespace search")
                .len(),
            3
        );

        // 1. Match by title (case-insensitive)
        let by_title = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("listening walk".to_string()),
                ..Default::default()
            })
            .expect("search title");
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].id, l1_id);

        // 2. Match by aims_markdown (case-insensitive)
        let by_aims = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("CUMULUS".to_string()),
                ..Default::default()
            })
            .expect("search aims");
        assert_eq!(by_aims.len(), 1);
        assert_eq!(by_aims[0].id, l2_id);

        // 3. Match by Prop label — l1 has TWO matching props, must be deduplicated to 1 row
        let by_prop = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("tambourine".to_string()),
                ..Default::default()
            })
            .expect("search prop");
        assert_eq!(by_prop.len(), 2);
        let prop_ids: Vec<&str> = by_prop.iter().map(|l| l.id.as_str()).collect();
        assert!(prop_ids.contains(&l1_id.as_str()));
        assert!(prop_ids.contains(&l3_id.as_str()));

        // 4. Match by Tag name
        let by_tag = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("craft".to_string()),
                ..Default::default()
            })
            .expect("search tag");
        assert_eq!(by_tag.len(), 1);
        assert_eq!(by_tag[0].id, l2_id);

        // 5. Match by imported Asset filename
        let by_asset = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("template_a4.PDF".to_string()),
                ..Default::default()
            })
            .expect("search asset");
        assert_eq!(by_asset.len(), 1);
        assert_eq!(by_asset[0].id, l2_id);

        // SQL LIKE wildcard escaping: %, _, and \ must match literally
        let literal_percent = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("100%".to_string()),
                ..Default::default()
            })
            .expect("search literal %");
        assert_eq!(literal_percent.len(), 1);
        assert_eq!(literal_percent[0].id, l1_id);

        let literal_underscore = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("rain_drops".to_string()),
                ..Default::default()
            })
            .expect("search literal _");
        assert_eq!(literal_underscore.len(), 1);
        assert_eq!(literal_underscore[0].id, l1_id);

        // Underscore must NOT act as single-char wildcard matching "Cloud Collage"
        let non_matching_underscore = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("cloud_collage".to_string()),
                ..Default::default()
            })
            .expect("underscore is literal");
        assert!(non_matching_underscore.is_empty());

        let literal_backslash = reopened
            .list_lessons(ListLessonsInput {
                search_query: Some("notes\\guide".to_string()),
                ..Default::default()
            })
            .expect("search literal backslash");
        assert_eq!(literal_backslash.len(), 1);
        assert_eq!(literal_backslash[0].id, l3_id);

        // Compose search + Theme filter
        assert!(reopened
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: weather_id,
                },
                tag_id: None,
                search_query: Some("tambourine".to_string()),
            })
            .expect("search in weather")
            .is_empty());

        let in_senses_tambourine = reopened
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Theme {
                    theme_id: senses_id,
                },
                tag_id: None,
                search_query: Some("tambourine".to_string()),
            })
            .expect("search in senses");
        assert_eq!(in_senses_tambourine.len(), 1);
        assert_eq!(in_senses_tambourine[0].id, l1_id);

        // Compose search + Unassigned + Tag filter
        let unassigned_songs_scarves = reopened
            .list_lessons(ListLessonsInput {
                filter: NavSelection::Unassigned,
                tag_id: Some(songs_tag_id),
                search_query: Some("scarves".to_string()),
            })
            .expect("search unassigned + tag");
        assert_eq!(unassigned_songs_scarves.len(), 1);
        assert_eq!(unassigned_songs_scarves[0].id, l3_id);
    }

    #[test]
    fn searches_lessons_by_linked_asset_display_title_and_notes_markdown() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("AssetSearchVault");
        let source_dir = dir.path().join("imports");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("scan_99.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 origami").expect("write pdf");

        let mut vault = Vault::create(&vault_root).expect("create vault");

        let l_file = vault
            .create_lesson(CreateLessonInput {
                title: "Winter Workshop".to_string(),
                theme_ids: vec![],
            })
            .expect("create l_file");
        let l_text = vault
            .create_lesson(CreateLessonInput {
                title: "Movement Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create l_text");

        // Renamed file Asset with display title distinct from filename + usage notes
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                lesson_id: Some(l_file.summary.id.clone()),
                ..Default::default()
            })
            .expect("import file asset");
        vault
            .update_asset(UpdateAssetInput {
                id: imported.assets[0].id.clone(),
                title: Some("Origami Star 100% Template".to_string()),
                notes_markdown: Some("Pre-cut gold_foil squares before class.".to_string()),
            })
            .expect("rename file asset");

        // Text-only Asset (filename = None) linked to l_text
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Christmas Freeze Dance".to_string(),
                notes_markdown: "Kids pose like snowmen when sleigh bells stop.".to_string(),
                theme_ids: None,
                tag_names: vec![],
                lesson_id: Some(l_text.summary.id.clone()),
                group_id: None,
            })
            .expect("create text asset");

        // Match by renamed file Asset display title (with literal %)
        let by_file_title = vault
            .list_lessons(ListLessonsInput {
                search_query: Some("origami star 100%".to_string()),
                ..Default::default()
            })
            .expect("search by file asset title");
        assert_eq!(by_file_title.len(), 1);
        assert_eq!(by_file_title[0].id, l_file.summary.id);

        // Match by file Asset notes_markdown (with literal _)
        let by_file_notes = vault
            .list_lessons(ListLessonsInput {
                search_query: Some("gold_foil".to_string()),
                ..Default::default()
            })
            .expect("search by file asset notes");
        assert_eq!(by_file_notes.len(), 1);
        assert_eq!(by_file_notes[0].id, l_file.summary.id);

        // Match by text-only Asset title
        let by_text_title = vault
            .list_lessons(ListLessonsInput {
                search_query: Some("freeze dance".to_string()),
                ..Default::default()
            })
            .expect("search by text asset title");
        assert_eq!(by_text_title.len(), 1);
        assert_eq!(by_text_title[0].id, l_text.summary.id);

        // Match by text-only Asset notes_markdown
        let by_text_notes = vault
            .list_lessons(ListLessonsInput {
                search_query: Some("sleigh bells".to_string()),
                ..Default::default()
            })
            .expect("search by text asset notes");
        assert_eq!(by_text_notes.len(), 1);
        assert_eq!(by_text_notes[0].id, l_text.summary.id);
    }

    #[test]
    fn resolves_lesson_cover_auto_fallback_explicit_override_and_delete_fallback() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CoverVault");
        let source_dir = dir.path().join("imports");
        fs::create_dir_all(&source_dir).expect("source dir");

        let audio_src = source_dir.join("song.mp3");
        fs::write(&audio_src, b"ID3 song").expect("write audio");
        let pdf_src = source_dir.join("worksheet.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 sheet").expect("write pdf");
        let img_src = source_dir.join("flashcard.png");
        fs::write(&img_src, b"\x89PNG\r\n\x1a\nflashcard").expect("write png");
        let other_img_src = source_dir.join("other.png");
        fs::write(&other_img_src, b"\x89PNG\r\n\x1a\nother").expect("write other png");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash);

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Senses Collage".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        let other_lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Other Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create other lesson");

        // No assets -> no cover
        assert_eq!(lesson.summary.cover_asset_id, None);
        assert_eq!(lesson.summary.cover_asset, None);

        // Non-visual asset does not become cover
        let audio = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![audio_src.to_string_lossy().into_owned()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import audio")
            .assets
            .remove(0);
        assert_eq!(
            vault
                .get_lesson(&lesson.summary.id)
                .expect("get lesson")
                .summary
                .cover_asset,
            None
        );

        // First visual asset (pdf) auto-selected as cover
        let pdf = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import pdf")
            .assets
            .remove(0);
        let img = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![img_src.to_string_lossy().into_owned()],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import img")
            .assets
            .remove(0);
        let other_img = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![other_img_src.to_string_lossy().into_owned()],
                lesson_id: Some(other_lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import other img")
            .assets
            .remove(0);

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.summary.cover_asset_id, None);
        assert_eq!(
            detail.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        let listed = vault
            .list_lessons(ListLessonsInput::default())
            .expect("list all");
        let listed_lesson = listed
            .iter()
            .find(|l| l.id == lesson.summary.id)
            .expect("found");
        assert_eq!(
            listed_lesson.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // Validation: reject non-visual asset, foreign asset, missing lesson/asset
        assert!(matches!(
            vault.set_lesson_cover_asset(&lesson.summary.id, Some(&audio.id)),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.set_lesson_cover_asset(&lesson.summary.id, Some(&other_img.id)),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.set_lesson_cover_asset(&lesson.summary.id, Some("missing-asset")),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.set_lesson_cover_asset("missing-lesson", Some(&img.id)),
            Err(VaultError::NotFound(_))
        ));

        // Explicit cover override to image
        let overridden = vault
            .set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
            .expect("set cover to img");
        assert_eq!(
            overridden.summary.cover_asset_id.as_deref(),
            Some(img.id.as_str())
        );
        assert_eq!(
            overridden
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(img.id.as_str())
        );

        let listed_after = vault
            .list_lessons(ListLessonsInput::default())
            .expect("list all");
        let listed_lesson = listed_after
            .iter()
            .find(|l| l.id == lesson.summary.id)
            .expect("found");
        assert_eq!(
            listed_lesson.cover_asset_id.as_deref(),
            Some(img.id.as_str())
        );
        assert_eq!(
            listed_lesson.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(img.id.as_str())
        );

        // Clearing explicit cover falls back to earliest visual asset (pdf)
        let cleared = vault
            .set_lesson_cover_asset(&lesson.summary.id, None)
            .expect("clear cover");
        assert_eq!(cleared.summary.cover_asset_id, None);
        assert_eq!(
            cleared.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // Set explicit cover to img again, then delete img -> falls back to pdf
        vault
            .set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
            .expect("set cover to img again");
        vault.delete_asset(&img.id).expect("delete cover img");

        let after_delete = vault
            .get_lesson(&lesson.summary.id)
            .expect("get after delete");
        assert_eq!(after_delete.summary.cover_asset_id, None);
        assert_eq!(
            after_delete
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        // Delete remaining visual asset (pdf) -> cover becomes None
        vault.delete_asset(&pdf.id).expect("delete pdf");
        let no_visual = vault
            .get_lesson(&lesson.summary.id)
            .expect("get no visual");
        assert_eq!(no_visual.summary.cover_asset, None);
    }

    #[test]
    fn creates_lesson_from_assets_with_explicit_or_shared_themes_order_cover_and_tag_union() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("FromAssetsVault");
        let source_dir = dir.path().join("imports");
        fs::create_dir_all(&source_dir).expect("source dir");

        let pdf_src = source_dir.join("tree.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 tree").expect("write pdf");
        let img_src = source_dir.join("star.png");
        fs::write(&img_src, b"\x89PNG\r\n\x1a\nstar").expect("write png");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let winter = vault
            .create_theme(CreateThemeInput {
                name: "Winter".to_string(),
                icon: "snowflake".to_string(),
                color: "sky".to_string(),
            })
            .expect("create winter");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        let text_game = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze when music stops".to_string(),
                theme_ids: Some(vec![christmas.id.clone(), winter.id.clone()]),
                tag_names: vec!["Game".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create text game");

        let pdf_sheet = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                theme_ids: vec![christmas.id.clone(), winter.id.clone(), music.id.clone()],
                tag_names: vec!["Worksheet".to_string(), "Game".to_string()],
                ..Default::default()
            })
            .expect("import pdf sheet")
            .assets
            .remove(0);

        let img_craft = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![img_src.to_string_lossy().into_owned()],
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec!["Craft".to_string()],
                ..Default::default()
            })
            .expect("import img craft")
            .assets
            .remove(0);

        // Rejects empty asset_ids
        assert!(matches!(
            vault.create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![],
                asset_group_ids: vec![],
                theme_ids: None,
            }),
            Err(VaultError::Validation(_))
        ));

        // Rejects missing asset_id
        assert!(matches!(
            vault.create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec!["nonexistent".to_string()],
                asset_group_ids: vec![],
                theme_ids: None,
            }),
            Err(VaultError::NotFound(_))
        ));

        // 1. Explicit theme_ids: preserves selection order, auto-selects first visual Asset as cover, copies union of tags
        let explicit_lesson = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![
                    text_game.id.clone(),
                    img_craft.id.clone(),
                    pdf_sheet.id.clone(),
                ],
                asset_group_ids: vec![],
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
        let shared_lesson = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![text_game.id.clone(), pdf_sheet.id.clone()],
                asset_group_ids: vec![],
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
        let unassigned_lesson = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![text_game.id.clone()],
                asset_group_ids: vec![],
                theme_ids: Some(vec![]),
            })
            .expect("create unassigned");
        assert!(unassigned_lesson.summary.theme_ids.is_empty());
        assert_eq!(unassigned_lesson.summary.cover_asset_id, None);
        assert_eq!(unassigned_lesson.summary.cover_asset, None);
    }

    #[test]
    fn link_and_unlink_asset_groups_deduplicates_members_resolves_covers_and_live_syncs() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("GroupLessonIntegrationVault");
        let src_dir = dir.path().join("Desktop");
        fs::create_dir_all(&src_dir).expect("source dir");

        let pdf_a = src_dir.join("hat_template.pdf");
        let img_b = src_dir.join("snowman_photo.png");
        let img_standalone = src_dir.join("banner.png");
        fs::write(&pdf_a, b"%PDF-1.4 hat").expect("write pdf");
        fs::write(&img_b, b"fake-png-snowman").expect("write png b");
        fs::write(&img_standalone, b"fake-png-banner").expect("write png standalone");

        let mut vault = Vault::create(&vault_root).expect("create vault");

        let hat = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_a.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import hat")
            .assets
            .remove(0);
        let photo = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![img_b.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import photo")
            .assets
            .remove(0);
        let banner = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![img_standalone.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import banner")
            .assets
            .remove(0);

        // Lesson A has hat linked individually and explicitly set as cover BEFORE grouping
        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Winter Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        vault
            .link_assets_to_lesson(&lesson_a.summary.id, &[hat.id.clone(), banner.id.clone()])
            .expect("link hat & banner");
        let lesson_a = vault
            .set_lesson_cover_asset(&lesson_a.summary.id, Some(&hat.id))
            .expect("set hat as explicit cover");
        assert_eq!(lesson_a.summary.cover_asset_id.as_deref(), Some(hat.id.as_str()));

        // Group hat + photo into Snowman Craft
        let group = vault
            .create_asset_group(crate::vault::CreateAssetGroupInput {
                title: Some("Snowman Craft".to_string()),
                asset_ids: vec![hat.id.clone(), photo.id.clone()],
                ..Default::default()
            })
            .expect("create group");

        // Linking group to Lesson A deduplicates redundant individual hat link
        // while keeping banner and preserving Lesson A's explicit cover (hat)!
        let linked_a = vault
            .link_asset_groups_to_lesson(&lesson_a.summary.id, &[group.id.clone()])
            .expect("link group to lesson a");
        assert_eq!(linked_a.asset_groups.len(), 1);
        assert_eq!(linked_a.asset_groups[0].id, group.id);
        assert_eq!(
            linked_a.assets.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec![banner.id.as_str()],
            "redundant individual member link should be removed"
        );
        assert_eq!(
            linked_a.summary.cover_asset_id.as_deref(),
            Some(hat.id.as_str()),
            "explicit cover pointing to group member should be preserved"
        );
        assert_eq!(
            linked_a.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(hat.id.as_str())
        );

        // Can explicitly set another visual member inside the linked group (photo) as cover
        let covered_a = vault
            .set_lesson_cover_asset(&lesson_a.summary.id, Some(&photo.id))
            .expect("set group member photo as cover");
        assert_eq!(covered_a.summary.cover_asset_id.as_deref(), Some(photo.id.as_str()));
        assert_eq!(
            covered_a.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(photo.id.as_str())
        );

        // Lesson B has ONLY the linked group (no direct assets) -> auto-cover resolves from group
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Snowman Only".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");
        let linked_b = vault
            .link_asset_groups_to_lesson(&lesson_b.summary.id, &[group.id.clone()])
            .expect("link group to lesson b");
        assert_eq!(
            linked_b.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(hat.id.as_str())
        );
        // list_lessons also resolves LessonSummary.cover_asset from the linked group
        let listed = vault
            .list_lessons(ListLessonsInput::default())
            .expect("list lessons");
        let summary_b = listed
            .iter()
            .find(|l| l.id == lesson_b.summary.id)
            .expect("summary b");
        assert_eq!(
            summary_b.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(hat.id.as_str())
        );

        // Used in Lessons lists both Lesson A and Lesson B
        let used_in = vault
            .list_asset_group_lessons(&group.id)
            .expect("list group lessons");
        assert_eq!(used_in.len(), 2);

        // Live sync: editing group title & notes immediately reflects in both linked Lessons
        vault
            .update_asset_group(crate::vault::UpdateAssetGroupInput {
                id: group.id.clone(),
                title: Some("Winter Snowman Craft".to_string()),
                notes_markdown: Some("Print on heavy cardstock.".to_string()),
            })
            .expect("update group");
        let synced_a = vault.get_lesson(&lesson_a.summary.id).expect("get lesson a");
        let synced_b = vault.get_lesson(&lesson_b.summary.id).expect("get lesson b");
        assert_eq!(synced_a.asset_groups[0].title, "Winter Snowman Craft");
        assert_eq!(synced_b.asset_groups[0].title, "Winter Snowman Craft");
        assert_eq!(synced_b.asset_groups[0].notes_markdown, "Print on heavy cardstock.");

        // Unlinking group from Lesson A clears explicit cover (photo) and falls back to banner,
        // while leaving the group intact in Vault and still linked to Lesson B
        let unlinked_a = vault
            .unlink_asset_group_from_lesson(&lesson_a.summary.id, &group.id)
            .expect("unlink group from lesson a");
        assert!(unlinked_a.asset_groups.is_empty());
        assert_eq!(unlinked_a.summary.cover_asset_id, None);
        assert_eq!(
            unlinked_a.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(banner.id.as_str())
        );

        // Lesson B still has the group intact
        let still_b = vault.get_lesson(&lesson_b.summary.id).expect("get lesson b");
        assert_eq!(still_b.asset_groups.len(), 1);
        assert_eq!(vault.list_asset_group_lessons(&group.id).expect("group lessons").len(), 1);
    }

    #[test]
    fn create_lesson_from_mixed_selection_and_search_lessons_by_group_and_member_fields() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("MixedLessonSearchVault");
        let src_dir = dir.path().join("Desktop");
        fs::create_dir_all(&src_dir).expect("source dir");

        let pdf_src = src_dir.join("carrot_nose.pdf");
        let img_src = src_dir.join("finished_craft.png");
        fs::write(&pdf_src, b"%PDF-1.4 carrot").expect("write pdf");
        fs::write(&img_src, b"fake-png").expect("write png");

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

        let carrot = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                theme_ids: vec![winter.id.clone(), art.id.clone()],
                tag_names: vec!["Printable".to_string()],
                ..Default::default()
            })
            .expect("import carrot")
            .assets
            .remove(0);
        vault
            .update_asset(UpdateAssetInput {
                id: carrot.id.clone(),
                title: Some("Orange Nose Cutout".to_string()),
                notes_markdown: Some("Use safety scissors for toddlers.".to_string()),
            })
            .expect("update carrot");

        let photo = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![img_src.to_string_lossy().into_owned()],
                theme_ids: vec![winter.id.clone()],
                tag_names: vec!["Craft".to_string()],
                ..Default::default()
            })
            .expect("import photo")
            .assets
            .remove(0);

        let group = vault
            .create_asset_group(crate::vault::CreateAssetGroupInput {
                title: Some("Frosty Craft Pack".to_string()),
                asset_ids: vec![carrot.id.clone(), photo.id.clone()],
                ..Default::default()
            })
            .expect("create group");
        vault
            .update_asset_group(crate::vault::UpdateAssetGroupInput {
                id: group.id.clone(),
                title: None,
                notes_markdown: Some("Pre-cut cotton balls before circle time.".to_string()),
            })
            .expect("update group notes");

        let song = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Snowflake Song".to_string(),
                notes_markdown: "Clap along.".to_string(),
                theme_ids: Some(vec![winter.id.clone()]),
                tag_names: vec!["Music".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create song");

        // Create Lesson from mixed selection (group + standalone text asset) with shared Theme intersection
        let mixed = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![song.id.clone()],
                asset_group_ids: vec![group.id.clone()],
                theme_ids: None,
            })
            .expect("create mixed lesson");

        // Shared theme between group (Winter, Art) and song (Winter) is Winter
        assert_eq!(mixed.summary.theme_ids, vec![winter.id.clone()]);
        // Union of tags across group (Craft, Printable) and song (Music)
        assert_eq!(
            mixed
                .summary
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Craft", "Music", "Printable"]
        );
        assert_eq!(mixed.assets.len(), 1);
        assert_eq!(mixed.assets[0].id, song.id);
        assert_eq!(mixed.asset_groups.len(), 1);
        assert_eq!(mixed.asset_groups[0].id, group.id);
        // Auto-cover picked from group's first visual (carrot) since song is text
        assert_eq!(
            mixed.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(carrot.id.as_str())
        );

        // Create Lesson from Asset Group ONLY
        let group_only = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![],
                asset_group_ids: vec![group.id.clone()],
                theme_ids: Some(vec![art.id.clone()]),
            })
            .expect("create group-only lesson");
        assert_eq!(group_only.summary.theme_ids, vec![art.id.clone()]);
        assert!(group_only.assets.is_empty());
        assert_eq!(group_only.asset_groups.len(), 1);
        assert_eq!(
            group_only.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(carrot.id.as_str())
        );

        // Search Lessons by group title, group notes, member title, member filename, and member notes
        for query in [
            "Frosty Craft",
            "cotton balls",
            "Orange Nose",
            "carrot_nose.pdf",
            "safety scissors",
        ] {
            let found = vault
                .list_lessons(ListLessonsInput {
                    search_query: Some(query.to_string()),
                    ..Default::default()
                })
                .expect("search lessons");
            assert_eq!(
                found.len(),
                2,
                "expected query '{query}' to match both lessons linked to the group"
            );
        }

        // Unrelated query returns empty
        let none = vault
            .list_lessons(ListLessonsInput {
                search_query: Some("dinosaurs".to_string()),
                ..Default::default()
            })
            .expect("search unmatched");
        assert!(none.is_empty());
    }

    #[test]
    fn supports_office_assets_for_covers_filtering_and_lesson_creation() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("OfficeCoverVault");
        let source_dir = dir.path().join("Sources");
        std::fs::create_dir_all(&source_dir).expect("source dir");

        let audio_src = source_dir.join("chant.mp3");
        let pptx_src = source_dir.join("Story_Deck.pptx");
        let docx_src = source_dir.join("Worksheet.docx");
        let rtf_src = source_dir.join("Notes.rtf");
        std::fs::write(&audio_src, b"mp3-bytes").expect("write mp3");
        std::fs::write(&pptx_src, b"pptx-bytes").expect("write pptx");
        std::fs::write(&docx_src, b"docx-bytes").expect("write docx");
        std::fs::write(&rtf_src, b"rtf-bytes").expect("write rtf");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Slides Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        // Import audio, pptx, docx, and rtf into the Lesson
        let imported = vault
            .import_file_assets(crate::vault::ImportFileAssetsInput {
                source_paths: vec![
                    audio_src.to_string_lossy().into_owned(),
                    pptx_src.to_string_lossy().into_owned(),
                    docx_src.to_string_lossy().into_owned(),
                    rtf_src.to_string_lossy().into_owned(),
                ],
                lesson_id: Some(lesson.summary.id.clone()),
                ..Default::default()
            })
            .expect("import assets");
        let audio = &imported.assets[0];
        let pptx = &imported.assets[1];
        let docx = &imported.assets[2];
        let rtf = &imported.assets[3];

        // Lesson auto-fallback selects the first visual Office Asset (pptx)
        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(
            detail.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pptx.id.as_str())
        );

        // Explicit Set as Cover to docx succeeds
        let updated = vault
            .set_lesson_cover_asset(&lesson.summary.id, Some(&docx.id))
            .expect("set docx as lesson cover");
        assert_eq!(updated.summary.cover_asset_id.as_deref(), Some(docx.id.as_str()));
        assert_eq!(
            updated.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(docx.id.as_str())
        );

        // Non-visual audio/other still rejected with updated message mentioning Office
        let err = vault
            .set_lesson_cover_asset(&lesson.summary.id, Some(&audio.id))
            .expect_err("audio cannot be cover");
        assert!(
            err.to_string().to_lowercase().contains("office"),
            "expected error to mention Office, got: {err}"
        );
        let err_rtf = vault
            .set_lesson_cover_asset(&lesson.summary.id, Some(&rtf.id))
            .expect_err("rtf cannot be cover");
        assert!(err_rtf.to_string().to_lowercase().contains("office"));

        // AssetFilterKind::Office filters list_assets, list_asset_library, and query_asset_picker
        let filtered_assets = vault
            .list_assets(crate::vault::ListAssetsInput {
                kind: Some(crate::vault::AssetFilterKind::Office),
                ..Default::default()
            })
            .expect("list office assets");
        let filtered_ids: Vec<&str> = filtered_assets.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(filtered_ids.len(), 2);
        assert!(filtered_ids.contains(&pptx.id.as_str()));
        assert!(filtered_ids.contains(&docx.id.as_str()));

        let picker = vault
            .get_asset_picker_items(crate::vault::AssetPickerInput {
                kind: Some(crate::vault::AssetFilterKind::Office),
                ..Default::default()
            })
            .expect("query office picker");
        assert_eq!(picker.items.len(), 2);

        // Creating a Lesson from selected Office Asset auto-selects it as initial cover
        let from_office = vault
            .create_lesson_from_assets(CreateLessonFromAssetsInput {
                asset_ids: vec![audio.id.clone(), docx.id.clone()],
                asset_group_ids: vec![],
                theme_ids: None,
            })
            .expect("create lesson from office asset");
        assert_eq!(
            from_office.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(docx.id.as_str())
        );

        // Asset Group auto-fallback and explicit Set as Cover with Office members
        let xlsx_src = source_dir.join("Schedule.xlsx");
        let ppt_src = source_dir.join("Quiz.ppt");
        std::fs::write(&xlsx_src, b"xlsx-bytes").expect("write xlsx");
        std::fs::write(&ppt_src, b"ppt-bytes").expect("write ppt");
        let group = vault
            .create_asset_group(crate::vault::CreateAssetGroupInput {
                title: Some("Office Pack".to_string()),
                ..Default::default()
            })
            .expect("create group");
        let group_imported = vault
            .import_file_assets(crate::vault::ImportFileAssetsInput {
                source_paths: vec![
                    xlsx_src.to_string_lossy().into_owned(),
                    ppt_src.to_string_lossy().into_owned(),
                ],
                group_id: Some(group.id.clone()),
                ..Default::default()
            })
            .expect("import into group");
        let xlsx = &group_imported.assets[0];
        let ppt = &group_imported.assets[1];

        let fetched_group = vault.get_asset_group(&group.id).expect("get group");
        assert_eq!(
            fetched_group.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(xlsx.id.as_str())
        );

        let explicit_group = vault
            .set_asset_group_cover(&group.id, Some(&ppt.id))
            .expect("set ppt as group cover");
        assert_eq!(explicit_group.cover_asset_id.as_deref(), Some(ppt.id.as_str()));
        assert_eq!(
            explicit_group.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(ppt.id.as_str())
        );

        // Link Office Asset Group to a Lesson with no direct assets and verify list_lessons hydrates
        // both direct Office covers and linked Asset Group Office covers.
        let group_lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Group Office Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create group lesson");
        vault
            .link_asset_groups_to_lesson(&group_lesson.summary.id, &[group.id.clone()])
            .expect("link office group to lesson");

        let listed = vault
            .list_lessons(ListLessonsInput::default())
            .expect("list lessons with office covers");
        let listed_direct = listed
            .iter()
            .find(|l| l.id == from_office.summary.id)
            .expect("listed direct office lesson");
        assert_eq!(
            listed_direct.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(docx.id.as_str())
        );
        let listed_group = listed
            .iter()
            .find(|l| l.id == group_lesson.summary.id)
            .expect("listed group office lesson");
        assert_eq!(
            listed_group.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(ppt.id.as_str())
        );
    }
}
