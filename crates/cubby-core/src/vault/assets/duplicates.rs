use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::vault::asset_groups::attach_assets_to_group_in_tx;
use crate::vault::assets::import::normalize_path;
use crate::vault::assets::{Asset, AssetKind};
use crate::vault::blob_store::{resolve_existing_contained_file, VaultPathScope};
use crate::vault::inbox::InboxItem;
use crate::vault::invariants::{
    ensure_themes_exist, sql_placeholders, touch_asset_groups, touch_assets, touch_lessons,
    SQLITE_IN_CHUNK_SIZE,
};
use crate::vault::lessons::dedup_ids;
use crate::vault::sync::compute_file_sha256;
use crate::vault::tags::{prune_orphan_tags, upsert_tag_in_tx};
use crate::vault::{Vault, VaultError};

/// Summarizes an existing file-backed Asset whose content hash matches an incoming file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DuplicateAssetMatch {
    pub asset_id: String,
    pub title: String,
    pub filename: String,
    pub kind: AssetKind,
    pub relative_path: String,
    pub already_made: bool,
    pub group_id: Option<String>,
    pub group_title: Option<String>,
    pub theme_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub lesson_ids: Vec<String>,
    pub lesson_titles: Vec<String>,
}

/// Duplicate-check result for one incoming file path during Direct Import.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct IncomingDuplicateCheckItem {
    pub source_path: String,
    pub filename: String,
    pub size_bytes: i64,
    pub content_sha256: Option<String>,
    pub matches: Vec<DuplicateAssetMatch>,
}

/// Parameters for atomically reusing an existing Asset instead of importing a duplicate copy.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReuseExistingAssetInput {
    pub asset_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub lesson_id: Option<String>,
    #[serde(default)]
    pub theme_ids: Vec<String>,
    #[serde(default)]
    pub tag_names: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub group_id: Option<String>,
    #[serde(default)]
    pub allow_move_from_group: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub inbox_relative_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReuseExistingAssetResult {
    pub asset: Asset,
    pub trashed_inbox_count: usize,
}

pub(super) struct FileBackedAssetIndex {
    pub(super) sizes_present: HashSet<i64>,
    pub(super) by_sha: HashMap<String, Vec<String>>,
    pub(super) unhashed_by_size: HashMap<i64, Vec<(String, String)>>,
}

pub(super) fn load_file_backed_asset_index(
    conn: &Connection,
) -> Result<FileBackedAssetIndex, VaultError> {
    let mut stmt = conn.prepare(
        "SELECT id, size_bytes, content_sha256, relative_path
         FROM assets
         WHERE kind != 'text'
           AND relative_path IS NOT NULL
         ORDER BY updated_at DESC, created_at DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;

    let mut sizes_present = HashSet::new();
    let mut by_sha: HashMap<String, Vec<String>> = HashMap::new();
    let mut unhashed_by_size: HashMap<i64, Vec<(String, String)>> = HashMap::new();

    for row in rows {
        let (id, size_bytes, sha_opt, relative_path) = row?;
        sizes_present.insert(size_bytes);
        if let Some(sha) = sha_opt {
            if !sha.is_empty() {
                by_sha.entry(sha).or_default().push(id);
                continue;
            }
        }
        unhashed_by_size
            .entry(size_bytes)
            .or_default()
            .push((id, relative_path));
    }

    Ok(FileBackedAssetIndex {
        sizes_present,
        by_sha,
        unhashed_by_size,
    })
}

pub(super) fn find_unhashed_matches_for_size(
    vault_root: &Path,
    unhashed_by_size: &HashMap<i64, Vec<(String, String)>>,
    size_bytes: i64,
    target_sha: &str,
) -> Vec<String> {
    let Some(candidates) = unhashed_by_size.get(&size_bytes) else {
        return Vec::new();
    };
    let mut matched = Vec::new();
    for (asset_id, rel_path) in candidates {
        let Some(full_path) =
            resolve_existing_contained_file(vault_root, VaultPathScope::Asset, rel_path)
        else {
            continue;
        };
        if let Ok(digest) = compute_file_sha256(&full_path) {
            if digest == target_sha {
                matched.push(asset_id.clone());
            }
        }
    }
    matched
}

struct BaseMatchRow {
    asset_id: String,
    title: String,
    filename: String,
    kind: AssetKind,
    relative_path: String,
    already_made: bool,
    group_id: Option<String>,
    group_title: Option<String>,
    updated_at: String,
}

pub(super) fn hydrate_duplicate_matches(
    conn: &Connection,
    asset_ids: &[String],
) -> Result<HashMap<String, DuplicateAssetMatch>, VaultError> {
    let unique_ids = dedup_ids(asset_ids);
    if unique_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let mut base_rows: Vec<BaseMatchRow> = Vec::with_capacity(unique_ids.len());
    let mut group_ids: Vec<String> = Vec::new();

    for chunk in unique_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let ph = sql_placeholders(chunk.len());
        let sql = format!(
            "SELECT a.id, a.title, a.filename, a.kind, a.relative_path, a.already_made,
                    a.group_id, ag.title, a.updated_at
             FROM assets a
             LEFT JOIN asset_groups ag ON ag.id = a.group_id
             WHERE a.id IN ({ph})
               AND a.relative_path IS NOT NULL"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
            let group_id: Option<String> = row.get(6)?;
            Ok(BaseMatchRow {
                asset_id: row.get(0)?,
                title: row.get(1)?,
                filename: row.get(2)?,
                kind: row.get(3)?,
                relative_path: row.get(4)?,
                already_made: row.get::<_, i64>(5)? != 0,
                group_id,
                group_title: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;
        for row in rows {
            let base = row?;
            if let Some(ref gid) = base.group_id {
                group_ids.push(gid.clone());
            }
            base_rows.push(base);
        }
    }

    if base_rows.is_empty() {
        return Ok(HashMap::new());
    }

    let ungrouped_ids: Vec<String> = base_rows
        .iter()
        .filter(|r| r.group_id.is_none())
        .map(|r| r.asset_id.clone())
        .collect();
    let unique_group_ids = dedup_ids(&group_ids);
    let all_asset_ids: Vec<String> = base_rows.iter().map(|r| r.asset_id.clone()).collect();

    // Asset-level themes & tags (for ungrouped assets per ADR-0006)
    let mut asset_themes: HashMap<String, Vec<String>> = HashMap::new();
    let mut asset_tags: HashMap<String, Vec<String>> = HashMap::new();
    for chunk in ungrouped_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let ph = sql_placeholders(chunk.len());
        let mut stmt = conn.prepare(&format!(
            "SELECT at.asset_id, at.theme_id
             FROM asset_themes at
             INNER JOIN themes t ON t.id = at.theme_id
             WHERE at.asset_id IN ({ph})
             ORDER BY t.name COLLATE NOCASE ASC, at.theme_id ASC"
        ))?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (aid, tid) = row?;
            asset_themes.entry(aid).or_default().push(tid);
        }

        let mut stmt = conn.prepare(&format!(
            "SELECT atag.asset_id, tg.name
             FROM asset_tags atag
             INNER JOIN tags tg ON tg.id = atag.tag_id
             WHERE atag.asset_id IN ({ph})
             ORDER BY tg.name COLLATE NOCASE ASC"
        ))?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (aid, name) = row?;
            asset_tags.entry(aid).or_default().push(name);
        }
    }

    // Group-level themes, tags, and lessons (for grouped assets per ADR-0006)
    let mut group_themes: HashMap<String, Vec<String>> = HashMap::new();
    let mut group_tags: HashMap<String, Vec<String>> = HashMap::new();
    let mut group_lessons: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for chunk in unique_group_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let ph = sql_placeholders(chunk.len());
        let mut stmt = conn.prepare(&format!(
            "SELECT agt.group_id, agt.theme_id
             FROM asset_group_themes agt
             INNER JOIN themes t ON t.id = agt.theme_id
             WHERE agt.group_id IN ({ph})
             ORDER BY t.name COLLATE NOCASE ASC, agt.theme_id ASC"
        ))?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (gid, tid) = row?;
            group_themes.entry(gid).or_default().push(tid);
        }

        let mut stmt = conn.prepare(&format!(
            "SELECT agtag.group_id, tg.name
             FROM asset_group_tags agtag
             INNER JOIN tags tg ON tg.id = agtag.tag_id
             WHERE agtag.group_id IN ({ph})
             ORDER BY tg.name COLLATE NOCASE ASC"
        ))?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (gid, name) = row?;
            group_tags.entry(gid).or_default().push(name);
        }

        let mut stmt = conn.prepare(&format!(
            "SELECT lag.group_id, l.id, l.title
             FROM lesson_asset_groups lag
             INNER JOIN lessons l ON l.id = lag.lesson_id
             WHERE lag.group_id IN ({ph})
             ORDER BY l.updated_at DESC, l.title COLLATE NOCASE ASC"
        ))?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (gid, lid, ltitle) = row?;
            group_lessons.entry(gid).or_default().push((lid, ltitle));
        }
    }

    // Direct asset -> lesson links
    let mut asset_lessons: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for chunk in all_asset_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let ph = sql_placeholders(chunk.len());
        let mut stmt = conn.prepare(&format!(
            "SELECT la.asset_id, l.id, l.title
             FROM lesson_assets la
             INNER JOIN lessons l ON l.id = la.lesson_id
             WHERE la.asset_id IN ({ph})
             ORDER BY l.updated_at DESC, l.title COLLATE NOCASE ASC"
        ))?;
        let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (aid, lid, ltitle) = row?;
            asset_lessons.entry(aid).or_default().push((lid, ltitle));
        }
    }

    // Preserve deterministic newest-first order
    base_rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.asset_id.cmp(&b.asset_id)));

    let mut out = HashMap::with_capacity(base_rows.len());
    for base in base_rows {
        let (theme_ids, tag_names) = if let Some(ref gid) = base.group_id {
            (
                group_themes.get(gid).cloned().unwrap_or_default(),
                group_tags.get(gid).cloned().unwrap_or_default(),
            )
        } else {
            (
                asset_themes.remove(&base.asset_id).unwrap_or_default(),
                asset_tags.remove(&base.asset_id).unwrap_or_default(),
            )
        };

        let mut seen_lessons = HashSet::new();
        let mut lesson_ids = Vec::new();
        let mut lesson_titles = Vec::new();
        if let Some(direct) = asset_lessons.remove(&base.asset_id) {
            for (lid, ltitle) in direct {
                if seen_lessons.insert(lid.clone()) {
                    lesson_ids.push(lid);
                    lesson_titles.push(ltitle);
                }
            }
        }
        if let Some(ref gid) = base.group_id {
            if let Some(grouped) = group_lessons.get(gid) {
                for (lid, ltitle) in grouped {
                    if seen_lessons.insert(lid.clone()) {
                        lesson_ids.push(lid.clone());
                        lesson_titles.push(ltitle.clone());
                    }
                }
            }
        }

        out.insert(
            base.asset_id.clone(),
            DuplicateAssetMatch {
                asset_id: base.asset_id,
                title: base.title,
                filename: base.filename,
                kind: base.kind,
                relative_path: base.relative_path,
                already_made: base.already_made,
                group_id: base.group_id,
                group_title: base.group_title,
                theme_ids,
                tag_names,
                lesson_ids,
                lesson_titles,
            },
        );
    }

    Ok(out)
}

pub(super) fn has_missing_asset_sha256(conn: &Connection) -> Result<bool, VaultError> {
    let exists: i64 = conn.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM assets
             WHERE kind != 'text'
               AND relative_path IS NOT NULL
               AND content_sha256 IS NULL
         )",
        [],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

fn dedup_trimmed_tags(tag_names: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in tag_names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out
}

impl Vault {
    /// Checks incoming external file paths for exact byte-for-byte duplicates in the Vault.
    ///
    /// Lazily backfills any missing `assets.content_sha256` values before matching, then
    /// pre-filters by `size_bytes` so non-matching files are never read from disk.
    pub fn check_file_duplicates(
        &mut self,
        source_paths: &[String],
    ) -> Result<Vec<IncomingDuplicateCheckItem>, VaultError> {
        if source_paths.is_empty() {
            return Ok(Vec::new());
        }

        if has_missing_asset_sha256(&self.conn)? {
            self.backfill_missing_asset_sha256()?;
        }

        let index = load_file_backed_asset_index(&self.conn)?;

        let mut pending: Vec<(String, String, i64, Option<String>, Vec<String>)> =
            Vec::with_capacity(source_paths.len());
        let mut all_matched_ids: Vec<String> = Vec::new();

        for source_path in source_paths {
            let path = Path::new(source_path);
            let filename = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(source_path)
                .to_string();

            let meta = match fs::metadata(path) {
                Ok(m) if m.is_file() => m,
                _ => {
                    pending.push((source_path.clone(), filename, 0, None, Vec::new()));
                    continue;
                }
            };

            let size_bytes = meta.len() as i64;
            if !index.sizes_present.contains(&size_bytes) {
                pending.push((source_path.clone(), filename, size_bytes, None, Vec::new()));
                continue;
            }

            let sha = match compute_file_sha256(path) {
                Ok(digest) => digest,
                Err(_) => {
                    pending.push((source_path.clone(), filename, size_bytes, None, Vec::new()));
                    continue;
                }
            };

            let mut matched_ids = index.by_sha.get(&sha).cloned().unwrap_or_default();
            if !index.unhashed_by_size.is_empty() {
                matched_ids.extend(find_unhashed_matches_for_size(
                    &self.root,
                    &index.unhashed_by_size,
                    size_bytes,
                    &sha,
                ));
            }
            let matched_ids = dedup_ids(&matched_ids);
            all_matched_ids.extend(matched_ids.iter().cloned());

            pending.push((
                source_path.clone(),
                filename,
                size_bytes,
                Some(sha),
                matched_ids,
            ));
        }

        let hydrated = hydrate_duplicate_matches(&self.conn, &all_matched_ids)?;

        let mut results = Vec::with_capacity(pending.len());
        for (source_path, filename, size_bytes, content_sha256, matched_ids) in pending {
            let matches: Vec<DuplicateAssetMatch> = matched_ids
                .into_iter()
                .filter_map(|id| hydrated.get(&id).cloned())
                .collect();

            if !matches.is_empty() {
                let source = Path::new(&source_path);
                if let Ok(meta) = fs::metadata(source) {
                    if meta.is_file() {
                        let normalized = normalize_path(source);
                        if !normalized.starts_with(&self.root) {
                            if let Ok(mut guard) = self.verified_import_originals.lock() {
                                guard.insert(normalized);
                            }
                        }
                    }
                }
            }

            results.push(IncomingDuplicateCheckItem {
                source_path,
                filename,
                size_bytes,
                content_sha256,
                matches,
            });
        }

        Ok(results)
    }

    /// Computes duplicate matches for a batch of scanned Inbox items using a fast
    /// `size_bytes` pre-filter so non-matching Inbox files are never read from disk.
    pub(in crate::vault) fn find_duplicate_matches_for_inbox_items(
        &self,
        items: &[InboxItem],
    ) -> Result<HashMap<String, Vec<DuplicateAssetMatch>>, VaultError> {
        if items.is_empty() {
            return Ok(HashMap::new());
        }

        let index = load_file_backed_asset_index(&self.conn)?;
        if index.sizes_present.is_empty() {
            return Ok(HashMap::new());
        }

        let mut matches_by_rel_path: Vec<(String, Vec<String>)> = Vec::new();
        let mut all_matched_ids: Vec<String> = Vec::new();

        for item in items {
            if !index.sizes_present.contains(&item.size_bytes) {
                continue;
            }
            let Ok(full_path) = self.resolve_inbox_file_path(&item.relative_path) else {
                continue;
            };
            let Ok(sha) = compute_file_sha256(&full_path) else {
                continue;
            };
            let mut matched_ids = index.by_sha.get(&sha).cloned().unwrap_or_default();
            if !index.unhashed_by_size.is_empty() {
                matched_ids.extend(find_unhashed_matches_for_size(
                    &self.root,
                    &index.unhashed_by_size,
                    item.size_bytes,
                    &sha,
                ));
            }
            let matched_ids = dedup_ids(&matched_ids);
            if !matched_ids.is_empty() {
                all_matched_ids.extend(matched_ids.iter().cloned());
                matches_by_rel_path.push((item.relative_path.clone(), matched_ids));
            }
        }

        if all_matched_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let hydrated = hydrate_duplicate_matches(&self.conn, &all_matched_ids)?;
        let mut out = HashMap::with_capacity(matches_by_rel_path.len());
        for (rel_path, ids) in matches_by_rel_path {
            let matches: Vec<DuplicateAssetMatch> = ids
                .into_iter()
                .filter_map(|id| hydrated.get(&id).cloned())
                .collect();
            if !matches.is_empty() {
                out.insert(rel_path, matches);
            }
        }

        Ok(out)
    }

    /// Atomically reuses an existing Asset instead of creating a duplicate copy:
    /// - Optionally adds or moves the Asset into `group_id` (enforcing ADR-0006
    ///   exclusivity: moving out of another group requires `allow_move_from_group = true`).
    /// - When ungrouped after the group check, merges `theme_ids` and `tag_names`
    ///   without removing existing Themes or Tags.
    /// - Optionally links the Asset to `lesson_id` idempotently.
    /// - Optionally moves a redundant Inbox file (`inbox_relative_path`) to Trash.
    pub fn reuse_existing_asset(
        &mut self,
        input: ReuseExistingAssetInput,
    ) -> Result<ReuseExistingAssetResult, VaultError> {
        let existing = self.get_asset(&input.asset_id)?;

        // Validate Inbox path upfront before mutating DB.
        let inbox_rel_opt = input
            .inbox_relative_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(ref rel) = inbox_rel_opt {
            let _ = self.resolve_inbox_file_path(rel)?;
        }

        // Validate target group and exclusivity rule (ADR-0006).
        let target_group_id = input
            .group_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut old_group_to_leave: Option<(String, Option<String>)> = None;
        let mut attach_to_group: Option<String> = None;

        if let Some(ref gid) = target_group_id {
            let _ = self.get_asset_group(gid)?;
            match existing.group_id.as_deref() {
                Some(current_gid) if current_gid == gid => {
                    // Already in target group: no-op for group membership.
                }
                Some(current_gid) => {
                    if !input.allow_move_from_group {
                        let current_group = self.get_asset_group(current_gid)?;
                        return Err(VaultError::Validation(format!(
                            "Asset '{}' already belongs to Asset Group '{}'. Confirm moving it before reassigning.",
                            existing.title, current_group.title
                        )));
                    }
                    let current_group = self.get_asset_group(current_gid)?;
                    old_group_to_leave =
                        Some((current_gid.to_string(), current_group.cover_asset_id));
                    attach_to_group = Some(gid.clone());
                }
                None => {
                    attach_to_group = Some(gid.clone());
                }
            }
        }

        // Validate lesson exists upfront if provided.
        let lesson_id_opt = input
            .lesson_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let lesson_cover_empty = if let Some(ref lid) = lesson_id_opt {
            let lesson = self.get_lesson(lid)?;
            lesson.summary.cover_asset.is_none()
        } else {
            false
        };

        let resulting_group_id = attach_to_group
            .as_deref()
            .or(existing.group_id.as_deref());

        let dedup_themes = dedup_ids(&input.theme_ids);
        let dedup_tags = dedup_trimmed_tags(&input.tag_names);

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;

        if let Some(ref new_gid) = attach_to_group {
            if let Some((ref old_gid, ref old_cover)) = old_group_to_leave {
                if old_cover.as_deref() == Some(existing.id.as_str()) {
                    tx.execute(
                        "UPDATE asset_groups SET cover_asset_id = NULL, updated_at = ?1 WHERE id = ?2",
                        params![now, old_gid],
                    )?;
                } else {
                    touch_asset_groups(&tx, &[old_gid], &now)?;
                }
                tx.execute(
                    "UPDATE lessons
                     SET cover_asset_id = NULL, updated_at = ?1
                     WHERE cover_asset_id = ?2
                       AND NOT EXISTS (
                           SELECT 1 FROM lesson_assets
                           WHERE lesson_id = lessons.id AND asset_id = ?2
                       )",
                    params![now, existing.id],
                )?;
            }

            let next_sort: i64 = tx.query_row(
                "SELECT COALESCE(MAX(group_sort_order) + 1, 0) FROM assets WHERE group_id = ?1",
                params![new_gid],
                |row| row.get(0),
            )?;
            attach_assets_to_group_in_tx(&tx, new_gid, &[existing.id.clone()], next_sort, &now)?;
            prune_orphan_tags(&tx)?;
            touch_asset_groups(&tx, &[new_gid], &now)?;
        } else if resulting_group_id.is_none() {
            let mut touched_asset = false;
            if !dedup_themes.is_empty() {
                ensure_themes_exist(&tx, &dedup_themes)?;
                for theme_id in &dedup_themes {
                    let changed = tx.execute(
                        "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                        params![existing.id, theme_id],
                    )?;
                    if changed > 0 {
                        touched_asset = true;
                    }
                }
            }
            if !dedup_tags.is_empty() {
                for tag_name in &dedup_tags {
                    let tag_id = upsert_tag_in_tx(&tx, tag_name, &now)?;
                    let changed = tx.execute(
                        "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
                        params![existing.id, tag_id],
                    )?;
                    if changed > 0 {
                        touched_asset = true;
                    }
                }
            }
            if touched_asset {
                touch_assets(&tx, &[&existing.id], &now)?;
            }
        }

        if let Some(ref lid) = lesson_id_opt {
            if let Some(gid) = resulting_group_id {
                let next_sort: i64 = tx.query_row(
                    "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_asset_groups WHERE lesson_id = ?1",
                    params![lid],
                    |row| row.get(0),
                )?;
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO lesson_asset_groups (lesson_id, group_id, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![lid, gid, next_sort, now],
                )?;
                let removed_redundant = tx.execute(
                    "DELETE FROM lesson_assets
                     WHERE lesson_id = ?1
                       AND asset_id IN (SELECT id FROM assets WHERE group_id = ?2)",
                    params![lid, gid],
                )?;
                if inserted > 0 || removed_redundant > 0 {
                    if lesson_cover_empty {
                        let cover_id: Option<String> = tx
                            .query_row(
                                "SELECT COALESCE(
                                     (SELECT ag.cover_asset_id
                                      FROM asset_groups ag
                                      INNER JOIN assets a ON a.id = ag.cover_asset_id
                                      WHERE ag.id = ?1 AND a.group_id = ?1 AND a.kind IN ('image', 'pdf', 'office')),
                                     (SELECT a.id
                                      FROM assets a
                                      WHERE a.group_id = ?1 AND a.kind IN ('image', 'pdf', 'office')
                                      ORDER BY a.group_sort_order ASC, a.created_at ASC, a.rowid ASC
                                      LIMIT 1)
                                 )",
                                params![gid],
                                |row| row.get(0),
                            )
                            .optional()?
                            .flatten();
                        if let Some(cover_id) = cover_id {
                            tx.execute(
                                "UPDATE lessons SET cover_asset_id = ?1, updated_at = ?2
                                 WHERE id = ?3 AND cover_asset_id IS NULL",
                                params![cover_id, now, lid],
                            )?;
                        } else {
                            touch_lessons(&tx, &[lid], &now)?;
                        }
                    } else {
                        touch_lessons(&tx, &[lid], &now)?;
                    }
                }
            } else {
                let already_linked: Option<i64> = tx
                    .query_row(
                        "SELECT 1 FROM lesson_assets WHERE lesson_id = ?1 AND asset_id = ?2",
                        params![lid, existing.id],
                        |row| row.get(0),
                    )
                    .optional()?;
                if already_linked.is_none() {
                    let next_sort: i64 = tx.query_row(
                        "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
                        params![lid],
                        |row| row.get(0),
                    )?;
                    tx.execute(
                        "INSERT OR IGNORE INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![lid, existing.id, next_sort, now],
                    )?;
                    if lesson_cover_empty && existing.kind.is_visual() {
                        tx.execute(
                            "UPDATE lessons SET cover_asset_id = ?1, updated_at = ?2
                             WHERE id = ?3 AND cover_asset_id IS NULL",
                            params![existing.id, now, lid],
                        )?;
                    } else {
                        touch_lessons(&tx, &[lid], &now)?;
                    }
                }
            }
        }

        tx.commit()?;

        let trashed_inbox_count = if let Some(rel) = inbox_rel_opt {
            self.trash_inbox_items(&[rel])?
        } else {
            0
        };

        let asset = self.get_asset(&input.asset_id)?;
        Ok(ReuseExistingAssetResult {
            asset,
            trashed_inbox_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tempfile::tempdir;

    use super::*;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        AddToInboxInput, CreateAssetGroupInput, CreateLessonInput, CreateThemeInput,
        ImportFileAssetsInput,
    };

    fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> String {
        let path = dir.join(name);
        fs::write(&path, bytes).expect("write test file");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn check_file_duplicates_prefilters_matches_and_backfills_null_sha() {
        let vault_dir = tempdir().expect("vault dir");
        let src_dir = tempdir().expect("src dir");
        let mut vault = Vault::create(vault_dir.path()).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: String::new(),
                color: String::new(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Cloud Circle".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");

        let original_bytes = b"exact-pdf-bytes-12345";
        let orig_path = write_file(src_dir.path(), "cloud.pdf", original_bytes);
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![orig_path.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Worksheet".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
                move_originals: false,
            })
            .expect("import asset");
        let asset_id = imported.assets[0].id.clone();

        // Simulate an already-made asset and a legacy Vault row with NULL content_sha256.
        vault
            .conn
            .execute(
                "UPDATE assets SET already_made = 1, content_sha256 = NULL WHERE id = ?1",
                params![asset_id],
            )
            .expect("mark already made and clear sha");

        let same_bytes_path = write_file(src_dir.path(), "cloud-copy.pdf", original_bytes);
        let same_size_diff_path = write_file(src_dir.path(), "other.pdf", b"exact-pdf-bytes-99999");
        let diff_size_path = write_file(src_dir.path(), "tiny.pdf", b"hi");
        let missing_path = src_dir.path().join("missing.pdf").to_string_lossy().into_owned();

        let results = vault
            .check_file_duplicates(&[
                same_bytes_path,
                same_size_diff_path,
                diff_size_path,
                missing_path,
            ])
            .expect("check duplicates");

        assert_eq!(results.len(), 4);

        // 1. Exact duplicate matched and legacy hash backfilled.
        assert!(results[0].content_sha256.is_some());
        assert_eq!(results[0].matches.len(), 1);
        let m = &results[0].matches[0];
        assert_eq!(m.asset_id, asset_id);
        assert!(m.already_made);
        assert_eq!(m.theme_ids, vec![theme.id]);
        assert_eq!(m.tag_names, vec!["Worksheet".to_string()]);
        assert_eq!(m.lesson_ids, vec![lesson.summary.id]);
        assert_eq!(m.lesson_titles, vec!["Cloud Circle".to_string()]);
        assert!(
            vault
                .asset_content_sha256(&asset_id)
                .expect("read sha")
                .is_some(),
            "missing content_sha256 should be lazily backfilled"
        );

        // 2. Same size, different content: hashed, no match.
        assert!(results[1].content_sha256.is_some());
        assert!(results[1].matches.is_empty());

        // 3. Different size: skipped hashing completely.
        assert!(results[2].content_sha256.is_none());
        assert!(results[2].matches.is_empty());

        // 4. Missing file: empty match, does not fail batch.
        assert!(results[3].content_sha256.is_none());
        assert!(results[3].matches.is_empty());
    }

    #[test]
    fn scan_inbox_stays_lightweight_while_scan_inbox_with_duplicates_enriches_even_with_null_sha() {
        let vault_dir = tempdir().expect("vault dir");
        let src_dir = tempdir().expect("src dir");
        let mut vault = Vault::create(vault_dir.path()).expect("create vault");

        let dup_path = write_file(src_dir.path(), "song.mp3", b"audio-bytes-abcdef");
        let unique_path = write_file(src_dir.path(), "unique.pdf", b"totally-unique-pdf");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![dup_path.clone()],
                theme_ids: vec![],
                tag_names: vec!["Song".to_string()],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import asset");
        let existing_id = imported.assets[0].id.clone();

        // Force NULL sha to verify read-only fallback inside scan_inbox_with_duplicates(&self).
        vault
            .conn
            .execute(
                "UPDATE assets SET content_sha256 = NULL WHERE id = ?1",
                params![existing_id],
            )
            .expect("clear sha");

        let intake = vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![dup_path, unique_path],
            })
            .expect("add to inbox");
        assert_eq!(intake.added_count, 2);

        // Fast filesystem-only scan leaves duplicate_matches empty.
        let fast_scanned = vault.scan_inbox().expect("fast scan inbox");
        assert_eq!(fast_scanned.len(), 2);
        assert!(fast_scanned.iter().all(|i| i.duplicate_matches.is_empty()));

        // Duplicate-enriched scan populates duplicate_matches even with NULL content_sha256.
        let scanned = vault
            .scan_inbox_with_duplicates()
            .expect("scan inbox with duplicates");
        let dup_item = scanned
            .iter()
            .find(|i| i.filename == "song.mp3")
            .expect("dup item");
        let uniq_item = scanned
            .iter()
            .find(|i| i.filename == "unique.pdf")
            .expect("unique item");

        assert_eq!(dup_item.duplicate_matches.len(), 1);
        assert_eq!(dup_item.duplicate_matches[0].asset_id, existing_id);
        assert!(uniq_item.duplicate_matches.is_empty());
    }

    #[test]
    fn check_file_duplicates_registers_matched_external_originals_for_trash() {
        let vault_dir = tempdir().expect("vault dir");
        let src_dir = tempdir().expect("src dir");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(vault_dir.path())
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let payload = b"%PDF-1.4 duplicate-original-trash-test";
        let orig_path = write_file(src_dir.path(), "orig.pdf", payload);
        let dup_path = write_file(src_dir.path(), "dup.pdf", payload);
        let unmatched_path = write_file(src_dir.path(), "fresh.pdf", b"%PDF-1.4 fresh");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![orig_path],
                ..Default::default()
            })
            .expect("import");
        let in_vault_path = vault
            .root()
            .join(imported.assets[0].relative_path.as_deref().unwrap())
            .to_string_lossy()
            .into_owned();

        let results = vault
            .check_file_duplicates(&[
                dup_path.clone(),
                unmatched_path.clone(),
                in_vault_path.clone(),
            ])
            .expect("check duplicates");
        assert_eq!(results[0].matches.len(), 1);
        assert!(results[1].matches.is_empty());
        assert_eq!(results[2].matches.len(), 1);

        // Matched external original is verified and accepted by trash_original_files.
        let trashed = vault
            .trash_original_files(&[PathBuf::from(&dup_path)])
            .expect("matched duplicate original should be trashable");
        assert_eq!(trashed, 1);
        assert!(!Path::new(&dup_path).exists());

        // Unmatched external file and in-vault file must still be rejected.
        assert!(matches!(
            vault.trash_original_files(&[PathBuf::from(&unmatched_path)]),
            Err(VaultError::UnverifiedTrashPath(_))
        ));
        assert!(matches!(
            vault.trash_original_files(&[PathBuf::from(&in_vault_path)]),
            Err(VaultError::UnverifiedTrashPath(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn find_unhashed_matches_for_size_refuses_symlinks_and_path_traversal() {
        let vault_dir = tempdir().expect("vault dir");
        let outside_dir = tempdir().expect("outside dir");
        let vault = Vault::create(vault_dir.path()).expect("create vault");

        let payload = b"secret-outside-payload-bytes";
        let outside_file = outside_dir.path().join("secret.pdf");
        fs::write(&outside_file, payload).expect("write outside");
        let target_sha = compute_file_sha256(&outside_file).expect("sha");

        let link_dir = vault.root().join("assets").join("a-symlink");
        fs::create_dir_all(&link_dir).expect("create asset dir");
        symlink(&outside_file, link_dir.join("escape.pdf")).expect("create symlink");

        let mut unhashed = HashMap::new();
        unhashed.insert(
            payload.len() as i64,
            vec![
                (
                    "a-symlink".to_string(),
                    "assets/a-symlink/escape.pdf".to_string(),
                ),
                (
                    "a-traversal".to_string(),
                    format!("assets/../../{}", outside_file.display()),
                ),
                ("a-inbox".to_string(), "inbox/secret.pdf".to_string()),
            ],
        );

        let matched = find_unhashed_matches_for_size(
            vault.root(),
            &unhashed,
            payload.len() as i64,
            &target_sha,
        );
        assert!(matched.is_empty(), "symlinks and traversal paths must be skipped");
    }

    #[test]
    fn reuse_existing_asset_with_grouped_asset_and_lesson_links_group_only_and_prunes_orphan_tags() {
        let vault_dir = tempdir().expect("vault dir");
        let src_dir = tempdir().expect("src dir");
        let mut vault = Vault::create(vault_dir.path()).expect("create vault");

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson A".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson B".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson b");
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Autumn Pack".to_string()),
                ..Default::default()
            })
            .expect("group");

        let file_path = write_file(src_dir.path(), "leaf.pdf", b"%PDF-1.4 leaf-group-test");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![file_path],
                tag_names: vec!["OrphanOnlyTag".to_string()],
                ..Default::default()
            })
            .expect("import");
        let asset_id = imported.assets[0].id.clone();

        // 1. Attach ungrouped Asset to Group + link Lesson A in one reuse call:
        //    - links lesson_asset_groups (NOT lesson_assets)
        //    - prunes now-orphan "OrphanOnlyTag" from tags table
        vault
            .reuse_existing_asset(ReuseExistingAssetInput {
                asset_id: asset_id.clone(),
                lesson_id: Some(lesson_a.summary.id.clone()),
                group_id: Some(group.id.clone()),
                ..Default::default()
            })
            .expect("attach to group and link lesson a");

        let direct_links_a: i64 = vault
            .conn
            .query_row(
                "SELECT COUNT(*) FROM lesson_assets WHERE lesson_id = ?1 AND asset_id = ?2",
                params![lesson_a.summary.id, asset_id],
                |row| row.get(0),
            )
            .expect("count lesson_assets a");
        let group_links_a: i64 = vault
            .conn
            .query_row(
                "SELECT COUNT(*) FROM lesson_asset_groups WHERE lesson_id = ?1 AND group_id = ?2",
                params![lesson_a.summary.id, group.id],
                |row| row.get(0),
            )
            .expect("count lesson_asset_groups a");
        assert_eq!(direct_links_a, 0, "grouped asset must not be inserted into lesson_assets");
        assert_eq!(group_links_a, 1, "asset group must be linked in lesson_asset_groups");

        let remaining_tags = vault.list_tags().expect("list tags");
        assert!(
            remaining_tags.iter().all(|t| t.name != "OrphanOnlyTag"),
            "orphan tag deleted from asset_tags should be pruned"
        );

        // 2. Reuse already-grouped Asset with Lesson B (no group_id passed):
        //    still links lesson_asset_groups and does NOT insert into lesson_assets.
        vault
            .reuse_existing_asset(ReuseExistingAssetInput {
                asset_id: asset_id.clone(),
                lesson_id: Some(lesson_b.summary.id.clone()),
                ..Default::default()
            })
            .expect("reuse grouped asset with lesson b");

        let direct_links_b: i64 = vault
            .conn
            .query_row(
                "SELECT COUNT(*) FROM lesson_assets WHERE lesson_id = ?1 AND asset_id = ?2",
                params![lesson_b.summary.id, asset_id],
                |row| row.get(0),
            )
            .expect("count lesson_assets b");
        let group_links_b: i64 = vault
            .conn
            .query_row(
                "SELECT COUNT(*) FROM lesson_asset_groups WHERE lesson_id = ?1 AND group_id = ?2",
                params![lesson_b.summary.id, group.id],
                |row| row.get(0),
            )
            .expect("count lesson_asset_groups b");
        assert_eq!(direct_links_b, 0, "grouped asset must not be inserted into lesson_assets");
        assert_eq!(group_links_b, 1, "existing asset group must be linked in lesson_asset_groups");
    }

    #[test]
    fn reuse_existing_asset_merges_metadata_guards_group_exclusivity_and_trashes_inbox() {
        let vault_dir = tempdir().expect("vault dir");
        let src_dir = tempdir().expect("src dir");
        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(vault_dir.path())
            .expect("create vault")
            .with_trash_adapter(fake_trash);

        let t1 = vault
            .create_theme(CreateThemeInput {
                name: "Senses".to_string(),
                icon: String::new(),
                color: String::new(),
            })
            .expect("t1");
        let t2 = vault
            .create_theme(CreateThemeInput {
                name: "Spring".to_string(),
                icon: String::new(),
                color: String::new(),
            })
            .expect("t2");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Smell Game".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson");
        let group_a = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Group A".to_string()),
                theme_ids: vec![t1.id.clone()],
                ..Default::default()
            })
            .expect("group a");
        let group_b = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Group B".to_string()),
                theme_ids: vec![t2.id.clone()],
                ..Default::default()
            })
            .expect("group b");

        let file_path = write_file(src_dir.path(), "cards.pdf", b"flashcard-payload-xyz");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![file_path.clone()],
                theme_ids: vec![t1.id.clone()],
                tag_names: vec!["Cards".to_string()],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import");
        let asset_id = imported.assets[0].id.clone();

        // Add duplicate to Inbox so reuse can trash it.
        vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![file_path],
            })
            .expect("add to inbox");

        // 1. Reuse ungrouped asset: link lesson, merge theme+tag (preserving existing), trash Inbox copy.
        let reused = vault
            .reuse_existing_asset(ReuseExistingAssetInput {
                asset_id: asset_id.clone(),
                lesson_id: Some(lesson.summary.id.clone()),
                theme_ids: vec![t2.id.clone()],
                tag_names: vec!["Laminated".to_string()],
                group_id: None,
                allow_move_from_group: false,
                inbox_relative_path: Some("cards.pdf".to_string()),
            })
            .expect("reuse ungrouped");
        assert_eq!(reused.trashed_inbox_count, 1);
        assert!(vault.scan_inbox().expect("scan").is_empty());
        assert!(reused.asset.theme_ids.contains(&t1.id));
        assert!(reused.asset.theme_ids.contains(&t2.id));
        let tag_names: Vec<&str> = reused.asset.tags.iter().map(|t| t.name.as_str()).collect();
        assert!(tag_names.contains(&"Cards"));
        assert!(tag_names.contains(&"Laminated"));
        assert_eq!(
            vault
                .get_lesson(&lesson.summary.id)
                .expect("lesson")
                .assets
                .len(),
            1
        );

        // 2. Add ungrouped asset to Group A normally (clears asset-level themes/tags per ADR-0006).
        let added = vault
            .reuse_existing_asset(ReuseExistingAssetInput {
                asset_id: asset_id.clone(),
                group_id: Some(group_a.id.clone()),
                allow_move_from_group: false,
                ..Default::default()
            })
            .expect("add to group a");
        assert_eq!(added.asset.group_id.as_deref(), Some(group_a.id.as_str()));
        assert!(added.asset.theme_ids.is_empty());
        assert!(added.asset.tags.is_empty());

        // 3. Cross-group conflict guard: fails without allow_move_from_group.
        let err = vault
            .reuse_existing_asset(ReuseExistingAssetInput {
                asset_id: asset_id.clone(),
                group_id: Some(group_b.id.clone()),
                allow_move_from_group: false,
                ..Default::default()
            })
            .expect_err("should reject silent move across groups");
        assert!(err.to_string().contains("Group A"));
        assert_eq!(
            vault.get_asset(&asset_id).expect("asset").group_id.as_deref(),
            Some(group_a.id.as_str())
        );

        // 4. Explicit move succeeds when allow_move_from_group = true.
        let moved = vault
            .reuse_existing_asset(ReuseExistingAssetInput {
                asset_id: asset_id.clone(),
                group_id: Some(group_b.id.clone()),
                allow_move_from_group: true,
                ..Default::default()
            })
            .expect("explicit move to group b");
        assert_eq!(moved.asset.group_id.as_deref(), Some(group_b.id.as_str()));
    }
}
