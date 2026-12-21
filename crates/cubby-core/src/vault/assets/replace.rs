use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::vault::assets::duplicates::{
    find_unhashed_matches_for_size, has_missing_asset_sha256, hydrate_duplicate_matches,
    load_file_backed_asset_index, DuplicateAssetMatch,
};
use crate::vault::assets::import::{detect_mime_and_kind, MAX_GENERATED_ASSET_BYTES};
use crate::vault::assets::{Asset, AssetKind};
use crate::vault::blob_store::{
    hex_lower, prepare_contained_destination, resolve_existing_contained_file, TempFileGuard,
    VaultPathScope,
};
use crate::vault::inbox::prune_empty_inbox_ancestors;
use crate::vault::invariants::{sql_placeholders, SQLITE_IN_CHUNK_SIZE};
use crate::vault::lessons::dedup_ids;
use crate::vault::prep::{parse_steps_json, resolve_week_start_iso};
use crate::vault::sync::{compute_bytes_sha256, compute_file_sha256};
use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME};

fn default_true() -> bool {
    true
}

/// Source payload for inspecting or replacing a file-backed **Asset**'s file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetReplacementSource {
    /// Copy bytes from an external local file path without modifying or removing the original.
    ExternalPath {
        path: PathBuf,
        filename_override: Option<String>,
    },
    /// Move/consume a staged file inside `vault/inbox/<relative_path>` after committing.
    InboxRelativePath(String),
    /// Replace from in-memory bytes (enforces `MAX_GENERATED_ASSET_BYTES`).
    Bytes { filename: String, bytes: Vec<u8> },
}

/// Wire-serializable replacement source for Desktop session queries & mutations (`Specta`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AssetReplacementSourceInput {
    #[serde(rename_all = "camelCase")]
    ExternalPath { path: String },
    #[serde(rename_all = "camelCase")]
    InboxRelativePath { relative_path: String },
}

impl From<AssetReplacementSourceInput> for AssetReplacementSource {
    fn from(input: AssetReplacementSourceInput) -> Self {
        match input {
            AssetReplacementSourceInput::ExternalPath { path } => Self::ExternalPath {
                path: PathBuf::from(path),
                filename_override: None,
            },
            AssetReplacementSourceInput::InboxRelativePath { relative_path } => {
                Self::InboxRelativePath(relative_path)
            }
        }
    }
}

/// Input for `VaultQuery::InspectAssetReplacement`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct InspectAssetReplacementInput {
    pub asset_id: String,
    pub source: AssetReplacementSourceInput,
}

/// Input for `VaultMutation::ReplaceAssetFile`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceAssetFileInput {
    pub asset_id: String,
    pub source: AssetReplacementSourceInput,
    #[serde(default = "default_true")]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub reset_prep_progress: bool,
}

/// Summary of a **Lesson** affected by replacing an **Asset**'s backing file (either directly via
/// `lesson_assets` or indirectly via `lesson_asset_groups` through `asset.group_id`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AffectedLessonSummary {
    pub lesson_id: String,
    pub title: String,
    pub linked_directly: bool,
    pub linked_via_group: bool,
}

/// Metadata detected for the candidate replacement file prior to committing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReplacementProposedFile {
    pub filename: String,
    pub mime_type: String,
    pub kind: AssetKind,
    pub size_bytes: i64,
    pub content_sha256: String,
}

/// Preflight inspection returned by [`Vault::inspect_asset_replacement`] so Desktop, iOS, and MCP
/// can present accurate multi-**Lesson** warnings, **Timetable Week** impact, **Prep Checklist**
/// reset prompts, self-identical no-op detection, and other-**Asset** duplicate heads-ups.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AssetReplacementPreflight {
    pub asset_id: String,
    pub title: String,
    pub current_filename: Option<String>,
    pub current_relative_path: Option<String>,
    pub current_mime_type: String,
    pub current_kind: AssetKind,
    pub current_size_bytes: i64,
    pub current_content_sha256: Option<String>,
    pub current_is_missing: bool,
    pub already_made: bool,
    pub group_id: Option<String>,
    pub group_title: Option<String>,
    pub proposed: ReplacementProposedFile,
    pub is_identical_to_current: bool,
    pub affected_lessons: Vec<AffectedLessonSummary>,
    pub active_timetable_week_starts: Vec<String>,
    pub completed_prep_week_starts: Vec<String>,
    pub matching_other_assets: Vec<DuplicateAssetMatch>,
}

/// Result returned by [`Vault::replace_asset_file`] and its typed source helpers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceAssetFileResult {
    pub asset: Asset,
    pub unchanged: bool,
    pub previous_filename: Option<String>,
    pub previous_relative_path: Option<String>,
    pub cleared_already_made: bool,
    pub reset_prep_week_starts: Vec<String>,
    pub affected_lessons: Vec<AffectedLessonSummary>,
}

struct TargetAssetRow {
    id: String,
    title: String,
    filename: Option<String>,
    relative_path: Option<String>,
    mime_type: String,
    kind: AssetKind,
    size_bytes: i64,
    content_sha256: Option<String>,
    already_made: bool,
    group_id: Option<String>,
    group_title: Option<String>,
}

fn sanitize_replacement_filename(raw: &str) -> Result<String, VaultError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Replacement filename cannot be empty.".to_string(),
        ));
    }
    if trimmed.starts_with('.') {
        return Err(VaultError::Validation(
            "Hidden or dot-prefixed filenames are not allowed.".to_string(),
        ));
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err(VaultError::Validation(
            "Replacement filename must not contain path separators or control characters."
                .to_string(),
        ));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(VaultError::Validation(
            "Replacement filename must not be a path traversal segment.".to_string(),
        ));
    }
    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(trimmed.to_string()),
        _ => Err(VaultError::Validation(
            "Replacement filename must be a single valid file name.".to_string(),
        )),
    }
}

fn load_target_asset_row(conn: &Connection, asset_id: &str) -> Result<TargetAssetRow, VaultError> {
    let trimmed = asset_id.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Asset ID cannot be empty.".to_string(),
        ));
    }
    let row = conn
        .query_row(
            "SELECT a.id, a.title, a.filename, a.relative_path, a.mime_type, a.kind,
                    a.size_bytes, a.content_sha256, a.already_made, a.group_id, ag.title
             FROM assets a
             LEFT JOIN asset_groups ag ON ag.id = a.group_id
             WHERE a.id = ?1",
            params![trimmed],
            |row| {
                Ok(TargetAssetRow {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    filename: row.get(2)?,
                    relative_path: row.get(3)?,
                    mime_type: row.get(4)?,
                    kind: row.get(5)?,
                    size_bytes: row.get(6)?,
                    content_sha256: row.get(7)?,
                    already_made: row.get::<_, i64>(8)? != 0,
                    group_id: row.get(9)?,
                    group_title: row.get(10)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| VaultError::NotFound(format!("Asset not found: {trimmed}")))?;

    if row.kind == AssetKind::Text {
        return Err(VaultError::Validation(
            "Text-only Assets cannot have their backing file replaced.".to_string(),
        ));
    }

    Ok(row)
}

fn query_affected_lessons(
    conn: &Connection,
    asset_id: &str,
    group_id: Option<&str>,
) -> Result<Vec<AffectedLessonSummary>, VaultError> {
    let mut by_id: HashMap<String, AffectedLessonSummary> = HashMap::new();

    {
        let mut stmt = conn.prepare(
            "SELECT l.id, l.title
             FROM lesson_assets la
             INNER JOIN lessons l ON l.id = la.lesson_id
             WHERE la.asset_id = ?1",
        )?;
        let rows = stmt.query_map(params![asset_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (lesson_id, title) = row?;
            by_id
                .entry(lesson_id.clone())
                .and_modify(|entry| entry.linked_directly = true)
                .or_insert(AffectedLessonSummary {
                    lesson_id,
                    title,
                    linked_directly: true,
                    linked_via_group: false,
                });
        }
    }

    if let Some(gid) = group_id {
        let mut stmt = conn.prepare(
            "SELECT l.id, l.title
             FROM lesson_asset_groups lag
             INNER JOIN lessons l ON l.id = lag.lesson_id
             WHERE lag.group_id = ?1",
        )?;
        let rows = stmt.query_map(params![gid], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (lesson_id, title) = row?;
            by_id
                .entry(lesson_id.clone())
                .and_modify(|entry| entry.linked_via_group = true)
                .or_insert(AffectedLessonSummary {
                    lesson_id,
                    title,
                    linked_directly: false,
                    linked_via_group: true,
                });
        }
    }

    let mut out: Vec<AffectedLessonSummary> = by_id.into_values().collect();
    out.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.lesson_id.cmp(&b.lesson_id))
    });
    Ok(out)
}

fn query_active_timetable_week_starts(
    conn: &Connection,
    asset_id: &str,
    group_id: Option<&str>,
    affected_lesson_ids: &[String],
    current_monday: &str,
) -> Result<Vec<String>, VaultError> {
    let mut weeks: BTreeSet<String> = BTreeSet::new();

    // Direct Asset placements in non-hidden Timetable Slots and Unscheduled Tray
    {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT tsi.week_start_date
             FROM timetable_slot_items tsi
             INNER JOIN timetable_week_rows r ON r.id = tsi.week_row_id
             WHERE tsi.week_start_date >= ?1
               AND r.is_hidden = 0
               AND tsi.item_kind = 'asset'
               AND tsi.asset_id = ?2
             UNION
             SELECT DISTINCT week_start_date
             FROM timetable_unscheduled_items
             WHERE week_start_date >= ?1
               AND item_kind = 'asset'
               AND asset_id = ?2",
        )?;
        let rows = stmt.query_map(params![current_monday, asset_id], |row| {
            row.get::<_, String>(0)
        })?;
        for row in rows {
            weeks.insert(row?);
        }
    }

    // Asset Group placements in non-hidden Timetable Slots and Unscheduled Tray
    if let Some(gid) = group_id {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT tsi.week_start_date
             FROM timetable_slot_items tsi
             INNER JOIN timetable_week_rows r ON r.id = tsi.week_row_id
             WHERE tsi.week_start_date >= ?1
               AND r.is_hidden = 0
               AND tsi.item_kind = 'asset_group'
               AND tsi.asset_group_id = ?2
             UNION
             SELECT DISTINCT week_start_date
             FROM timetable_unscheduled_items
             WHERE week_start_date >= ?1
               AND item_kind = 'asset_group'
               AND asset_group_id = ?2",
        )?;
        let rows = stmt.query_map(params![current_monday, gid], |row| row.get::<_, String>(0))?;
        for row in rows {
            weeks.insert(row?);
        }
    }

    // Affected Lesson placements in non-hidden Timetable Slots and Unscheduled Tray
    for chunk in affected_lesson_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
        let ph = sql_placeholders(chunk.len());
        let mut bind_vals: Vec<&str> = Vec::with_capacity(chunk.len() + 1);
        bind_vals.push(current_monday);
        bind_vals.extend(chunk.iter().map(String::as_str));

        let slot_sql = format!(
            "SELECT DISTINCT tsi.week_start_date
             FROM timetable_slot_items tsi
             INNER JOIN timetable_week_rows r ON r.id = tsi.week_row_id
             WHERE tsi.week_start_date >= ?
               AND r.is_hidden = 0
               AND tsi.item_kind = 'lesson'
               AND tsi.lesson_id IN ({ph})"
        );
        {
            let mut stmt = conn.prepare(&slot_sql)?;
            let rows = stmt.query_map(params_from_iter(bind_vals.iter()), |row| {
                row.get::<_, String>(0)
            })?;
            for row in rows {
                weeks.insert(row?);
            }
        }

        let unsched_sql = format!(
            "SELECT DISTINCT week_start_date
             FROM timetable_unscheduled_items
             WHERE week_start_date >= ?
               AND item_kind = 'lesson'
               AND lesson_id IN ({ph})"
        );
        {
            let mut stmt = conn.prepare(&unsched_sql)?;
            let rows = stmt.query_map(params_from_iter(bind_vals.iter()), |row| {
                row.get::<_, String>(0)
            })?;
            for row in rows {
                weeks.insert(row?);
            }
        }
    }

    Ok(weeks.into_iter().collect())
}

fn query_completed_prep_week_starts(
    conn: &Connection,
    asset_id: &str,
    current_monday: &str,
) -> Result<Vec<String>, VaultError> {
    let mut stmt = conn.prepare(
        "SELECT week_start_date, completed_steps_json
         FROM timetable_week_asset_prep
         WHERE asset_id = ?1
           AND week_start_date >= ?2
         ORDER BY week_start_date ASC",
    )?;
    let rows = stmt.query_map(params![asset_id, current_monday], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut weeks = Vec::new();
    for row in rows {
        let (week_start_date, completed_json) = row?;
        let steps = parse_steps_json(Some(&completed_json))?.unwrap_or_default();
        if !steps.is_empty() {
            weeks.push(week_start_date);
        }
    }
    Ok(weeks)
}

enum ResolvedSource {
    ExternalFile {
        full_path: PathBuf,
        filename: String,
    },
    InboxFile {
        full_path: PathBuf,
        filename: String,
    },
    Bytes {
        filename: String,
        bytes: Vec<u8>,
    },
}

fn resolve_replacement_source(
    vault: &Vault,
    source: AssetReplacementSource,
) -> Result<ResolvedSource, VaultError> {
    match source {
        AssetReplacementSource::ExternalPath {
            path,
            filename_override,
        } => {
            let meta =
                fs::metadata(&path).map_err(|_| VaultError::InvalidSourceFile(path.clone()))?;
            if !meta.is_file() {
                return Err(VaultError::InvalidSourceFile(path));
            }
            let raw_name = match filename_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(override_name) => override_name.to_string(),
                None => path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| !n.trim().is_empty())
                    .ok_or_else(|| VaultError::InvalidSourceFile(path.clone()))?
                    .to_string(),
            };
            let filename = sanitize_replacement_filename(&raw_name)?;
            Ok(ResolvedSource::ExternalFile {
                full_path: path,
                filename,
            })
        }
        AssetReplacementSource::InboxRelativePath(rel) => {
            let full_path = vault.resolve_inbox_file_path(&rel)?;
            let raw_name = full_path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.trim().is_empty())
                .ok_or_else(|| VaultError::Validation(format!("Invalid Inbox filename: {rel}")))?
                .to_string();
            let filename = sanitize_replacement_filename(&raw_name)?;
            Ok(ResolvedSource::InboxFile {
                full_path,
                filename,
            })
        }
        AssetReplacementSource::Bytes { filename, bytes } => {
            let clean_name = sanitize_replacement_filename(&filename)?;
            if bytes.is_empty() {
                return Err(VaultError::Validation(
                    "Replacement file content cannot be empty.".to_string(),
                ));
            }
            if bytes.len() > MAX_GENERATED_ASSET_BYTES {
                return Err(VaultError::Validation(format!(
                    "Replacement file exceeds the maximum allowed size of {} bytes.",
                    MAX_GENERATED_ASSET_BYTES
                )));
            }
            Ok(ResolvedSource::Bytes {
                filename: clean_name,
                bytes,
            })
        }
    }
}

fn stream_file_to_staged_temp(
    source_path: &Path,
    tmp_path: &Path,
) -> Result<(i64, String), VaultError> {
    let expected_len = fs::metadata(source_path)?.len();
    let mut reader = File::open(source_path)?;
    let mut writer = File::create(tmp_path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total_written = 0u64;

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
        total_written = total_written.saturating_add(n as u64);
    }
    writer.flush()?;
    writer.sync_all()?;

    if total_written != expected_len {
        return Err(VaultError::Io(io::Error::other(format!(
            "Staged replacement file size mismatch (expected {expected_len} bytes, wrote {total_written})"
        ))));
    }

    let size_bytes = i64::try_from(total_written)
        .map_err(|_| VaultError::Validation("Replacement file is too large.".to_string()))?;
    let sha = hex_lower(&hasher.finalize());
    Ok((size_bytes, sha))
}

fn write_bytes_to_staged_temp(bytes: &[u8], tmp_path: &Path) -> Result<(i64, String), VaultError> {
    let mut writer = File::create(tmp_path)?;
    writer.write_all(bytes)?;
    writer.flush()?;
    writer.sync_all()?;
    let size_bytes = i64::try_from(bytes.len())
        .map_err(|_| VaultError::Validation("Replacement file is too large.".to_string()))?;
    let sha = compute_bytes_sha256(bytes);
    Ok((size_bytes, sha))
}

impl Vault {
    /// Inspects replacing a file-backed **Asset**'s backing file without mutating disk or SQLite.
    ///
    /// Lazily backfills any missing `assets.content_sha256` digests before computing self-identity
    /// and other-**Asset** duplicate matches.
    pub fn inspect_asset_replacement(
        &mut self,
        asset_id: &str,
        source: AssetReplacementSource,
    ) -> Result<AssetReplacementPreflight, VaultError> {
        let target = load_target_asset_row(&self.conn, asset_id)?;
        let resolved = resolve_replacement_source(self, source)?;

        if has_missing_asset_sha256(&self.conn)? {
            self.backfill_missing_asset_sha256()?;
        }

        // Reload current SHA-256 after backfill and check on-disk file presence.
        let mut current_sha256: Option<String> = self
            .conn
            .query_row(
                "SELECT content_sha256 FROM assets WHERE id = ?1",
                params![target.id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .filter(|s| !s.is_empty());

        let existing_on_disk = target.relative_path.as_deref().and_then(|rel| {
            resolve_existing_contained_file(&self.root, VaultPathScope::Asset, rel)
        });
        let (current_is_missing, current_size_bytes) = match &existing_on_disk {
            Some(path) => match fs::metadata(path) {
                Ok(meta) if meta.is_file() => {
                    if current_sha256.is_none() {
                        current_sha256 = compute_file_sha256(path).ok();
                    }
                    (false, meta.len() as i64)
                }
                _ => (true, target.size_bytes),
            },
            None => (true, target.size_bytes),
        };

        let proposed = match resolved {
            ResolvedSource::ExternalFile {
                full_path,
                filename,
            }
            | ResolvedSource::InboxFile {
                full_path,
                filename,
            } => {
                let meta = fs::metadata(&full_path)?;
                let size_bytes = meta.len() as i64;
                let content_sha256 = compute_file_sha256(&full_path)?;
                let (mime_type, kind) = detect_mime_and_kind(&filename);
                ReplacementProposedFile {
                    filename,
                    mime_type: mime_type.to_string(),
                    kind,
                    size_bytes,
                    content_sha256,
                }
            }
            ResolvedSource::Bytes { filename, bytes } => {
                let size_bytes = bytes.len() as i64;
                let content_sha256 = compute_bytes_sha256(&bytes);
                let (mime_type, kind) = detect_mime_and_kind(&filename);
                ReplacementProposedFile {
                    filename,
                    mime_type: mime_type.to_string(),
                    kind,
                    size_bytes,
                    content_sha256,
                }
            }
        };

        let is_identical_to_current = !current_is_missing
            && current_sha256.as_deref() == Some(proposed.content_sha256.as_str());

        let affected_lessons =
            query_affected_lessons(&self.conn, &target.id, target.group_id.as_deref())?;
        let affected_lesson_ids: Vec<String> = affected_lessons
            .iter()
            .map(|l| l.lesson_id.clone())
            .collect();

        let current_monday = resolve_week_start_iso(None)?;
        let active_timetable_week_starts = query_active_timetable_week_starts(
            &self.conn,
            &target.id,
            target.group_id.as_deref(),
            &affected_lesson_ids,
            &current_monday,
        )?;
        let completed_prep_week_starts =
            query_completed_prep_week_starts(&self.conn, &target.id, &current_monday)?;

        // Match other file-backed Assets with the same SHA-256 (excluding `target.id`).
        let index = load_file_backed_asset_index(&self.conn)?;
        let mut matched_ids: Vec<String> = index
            .by_sha
            .get(&proposed.content_sha256)
            .cloned()
            .unwrap_or_default();
        if !index.unhashed_by_size.is_empty() {
            matched_ids.extend(find_unhashed_matches_for_size(
                &self.root,
                &index.unhashed_by_size,
                proposed.size_bytes,
                &proposed.content_sha256,
            ));
        }
        matched_ids.retain(|id| id != &target.id);
        let matched_ids = dedup_ids(&matched_ids);

        let matching_other_assets = if matched_ids.is_empty() {
            Vec::new()
        } else {
            let hydrated = hydrate_duplicate_matches(&self.conn, &matched_ids)?;
            // Deterministic newest-first order matching `load_file_backed_asset_index` ordering.
            matched_ids
                .into_iter()
                .filter_map(|id| hydrated.get(&id).cloned())
                .collect()
        };

        Ok(AssetReplacementPreflight {
            asset_id: target.id,
            title: target.title,
            current_filename: target.filename,
            current_relative_path: target.relative_path,
            current_mime_type: target.mime_type,
            current_kind: target.kind,
            current_size_bytes,
            current_content_sha256: current_sha256,
            current_is_missing,
            already_made: target.already_made,
            group_id: target.group_id,
            group_title: target.group_title,
            proposed,
            is_identical_to_current,
            affected_lessons,
            active_timetable_week_starts,
            completed_prep_week_starts,
            matching_other_assets,
        })
    }

    /// Replaces a file-backed **Asset**'s backing file in place under the same `asset_id`.
    ///
    /// - Rejects `AssetKind::Text`.
    /// - Returns `unchanged: true` without touching disk, DB, Trash, Inbox, or prep state when the
    ///   existing on-disk file already matches the replacement file's SHA-256.
    /// - Stages the new file in `assets/<asset_id>/.cubby-replace-<uuid>.tmp`, updates `assets`
    ///   (and optionally resets `already_made` + current/future `timetable_week_asset_prep`
    ///   completions inside one `BEGIN IMMEDIATE` transaction), routes the replaced file through
    ///   [`TrashAdapter`] (even when `new_filename == old_filename`), atomically renames the staged
    ///   file into place, commits, and consumes the **Inbox** file when sourced from **Inbox**.
    pub fn replace_asset_file(
        &mut self,
        asset_id: &str,
        source: AssetReplacementSource,
        reset_prep_progress: bool,
    ) -> Result<ReplaceAssetFileResult, VaultError> {
        let target = load_target_asset_row(&self.conn, asset_id)?;
        let resolved = resolve_replacement_source(self, source)?;
        let affected_lessons =
            query_affected_lessons(&self.conn, &target.id, target.group_id.as_deref())?;

        let existing_on_disk = target.relative_path.as_deref().and_then(|rel| {
            resolve_existing_contained_file(&self.root, VaultPathScope::Asset, rel)
        });
        let current_is_missing = existing_on_disk.is_none();

        let current_sha256 = match target.content_sha256.as_deref().filter(|s| !s.is_empty()) {
            Some(sha) => Some(sha.to_string()),
            None => existing_on_disk
                .as_deref()
                .and_then(|path| compute_file_sha256(path).ok()),
        };

        let new_filename = match &resolved {
            ResolvedSource::ExternalFile { filename, .. }
            | ResolvedSource::InboxFile { filename, .. }
            | ResolvedSource::Bytes { filename, .. } => filename.clone(),
        };
        let new_relative_path = format!("{VAULT_ASSETS_DIRNAME}/{}/{new_filename}", target.id);
        let dest =
            prepare_contained_destination(&self.root, VaultPathScope::Asset, &new_relative_path)?;

        let tmp_path = dest
            .parent_dir()
            .join(format!(".cubby-replace-{}.tmp", Uuid::new_v4()));
        let mut tmp_guard = TempFileGuard::new(tmp_path.clone());

        let (new_size_bytes, new_sha256, inbox_path_to_consume) = match resolved {
            ResolvedSource::ExternalFile { full_path, .. } => {
                let (size, sha) = stream_file_to_staged_temp(&full_path, &tmp_path)?;
                (size, sha, None)
            }
            ResolvedSource::InboxFile { full_path, .. } => {
                let (size, sha) = stream_file_to_staged_temp(&full_path, &tmp_path)?;
                (size, sha, Some(full_path))
            }
            ResolvedSource::Bytes { bytes, .. } => {
                let (size, sha) = write_bytes_to_staged_temp(&bytes, &tmp_path)?;
                (size, sha, None)
            }
        };

        // Self-identical SHA-256 no-op when the current backing file is present on disk.
        if !current_is_missing && current_sha256.as_deref() == Some(new_sha256.as_str()) {
            drop(tmp_guard);
            let current_asset = self.get_asset(&target.id)?;
            return Ok(ReplaceAssetFileResult {
                asset: current_asset,
                unchanged: true,
                previous_filename: target.filename,
                previous_relative_path: target.relative_path,
                cleared_already_made: false,
                reset_prep_week_starts: Vec::new(),
                affected_lessons,
            });
        }

        let (new_mime_type, new_kind) = detect_mime_and_kind(&new_filename);
        let current_monday = resolve_week_start_iso(None)?;
        let now = Utc::now().to_rfc3339();
        let cleared_already_made = reset_prep_progress && target.already_made;

        let mut reset_prep_week_starts: Vec<String> = Vec::new();
        {
            let tx = self
                .conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

            let next_already_made = if reset_prep_progress {
                false
            } else {
                target.already_made
            };

            let updated_rows = tx.execute(
                "UPDATE assets
                 SET filename = ?1,
                     relative_path = ?2,
                     mime_type = ?3,
                     kind = ?4,
                     size_bytes = ?5,
                     content_sha256 = ?6,
                     already_made = ?7,
                     updated_at = ?8
                 WHERE id = ?9",
                params![
                    new_filename,
                    new_relative_path,
                    new_mime_type,
                    new_kind,
                    new_size_bytes,
                    new_sha256,
                    i64::from(next_already_made),
                    now,
                    target.id
                ],
            )?;
            if updated_rows == 0 {
                return Err(VaultError::NotFound(format!(
                    "Asset not found: {}",
                    target.id
                )));
            }

            if reset_prep_progress {
                let weeks_to_reset =
                    query_completed_prep_week_starts(&tx, &target.id, &current_monday)?;
                for week_start_date in weeks_to_reset {
                    tx.execute(
                        "UPDATE timetable_week_asset_prep
                         SET completed_steps_json = '[]',
                             updated_at = ?1
                         WHERE asset_id = ?2
                           AND week_start_date = ?3",
                        params![now, target.id, week_start_date],
                    )?;
                    reset_prep_week_starts.push(week_start_date);
                }
            }

            // Route the replaced file to Trash BEFORE moving the staged file into place so both
            // changed-filename and same-filename swaps preserve a recoverable copy in Trash.
            if let Some(ref old_full_path) = existing_on_disk {
                if old_full_path.exists() {
                    self.trash.trash_path(old_full_path)?;
                }
            }

            // Atomically move the verified staged file into `assets/<asset_id>/<new_filename>`.
            fs::rename(&tmp_path, dest.final_path())?;
            tmp_guard.disarm();

            tx.commit()?;
        }

        // Consume Inbox file only after both disk swap and SQLite commit succeeded.
        if let Some(inbox_full_path) = inbox_path_to_consume {
            if let Err(err) = fs::remove_file(&inbox_full_path) {
                if err.kind() != io::ErrorKind::NotFound {
                    return Err(VaultError::Io(err));
                }
            }
            if let Some(parent) = inbox_full_path.parent() {
                prune_empty_inbox_ancestors(&self.inbox_dir(), parent);
            }
        }

        let updated_asset = self.get_asset(&target.id)?;
        Ok(ReplaceAssetFileResult {
            asset: updated_asset,
            unchanged: false,
            previous_filename: target.filename,
            previous_relative_path: target.relative_path,
            cleared_already_made,
            reset_prep_week_starts,
            affected_lessons,
        })
    }

    /// Replaces a file-backed **Asset**'s file by copying from an external local file path.
    pub fn replace_asset_file_from_path(
        &mut self,
        asset_id: &str,
        source_path: &Path,
        reset_prep_progress: bool,
    ) -> Result<ReplaceAssetFileResult, VaultError> {
        self.replace_asset_file(
            asset_id,
            AssetReplacementSource::ExternalPath {
                path: source_path.to_path_buf(),
                filename_override: None,
            },
            reset_prep_progress,
        )
    }

    /// Replaces a file-backed **Asset**'s file from in-memory bytes (enforcing
    /// `MAX_GENERATED_ASSET_BYTES`).
    pub fn replace_asset_file_from_bytes(
        &mut self,
        asset_id: &str,
        filename: &str,
        bytes: &[u8],
        reset_prep_progress: bool,
    ) -> Result<ReplaceAssetFileResult, VaultError> {
        self.replace_asset_file(
            asset_id,
            AssetReplacementSource::Bytes {
                filename: filename.to_string(),
                bytes: bytes.to_vec(),
            },
            reset_prep_progress,
        )
    }

    /// Replaces a file-backed **Asset**'s file by moving/consuming a staged **Inbox** file.
    pub fn replace_asset_file_from_inbox(
        &mut self,
        asset_id: &str,
        inbox_relative_path: &str,
        reset_prep_progress: bool,
    ) -> Result<ReplaceAssetFileResult, VaultError> {
        self.replace_asset_file(
            asset_id,
            AssetReplacementSource::InboxRelativePath(inbox_relative_path.to_string()),
            reset_prep_progress,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::{Duration, NaiveDate};
    use tempfile::TempDir;

    use super::*;
    use crate::vault::print_types::{ColorMode, PaperSize, PrintSettingsPatch};
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
        CreateFileAssetFromBytesInput, CreateLessonInput, CreatePrintProfileInput,
        CreateTextAssetInput, CreateThemeInput, SetWeekAssetPrepStepInput, TimetableItemKind,
        UpdateAssetInput, UpdateAssetPrepConfigInput, UpdateAssetPrintSettingsInput,
        UpdateWeekAssetPrepStepsInput,
    };

    fn shift_monday(monday_iso: &str, delta_weeks: i64) -> String {
        let base = NaiveDate::parse_from_str(monday_iso, "%Y-%m-%d").expect("parse monday");
        (base + Duration::days(delta_weeks * 7))
            .format("%Y-%m-%d")
            .to_string()
    }

    #[test]
    fn inspect_and_replace_same_and_changed_filename_trashes_old_and_preserves_metadata() {
        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&dir.path().join("Vault"))
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "sky".to_string(),
            })
            .expect("theme");
        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Day".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Cloud Spotting".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("lesson b");
        let profile = vault
            .create_print_profile(CreatePrintProfileInput {
                name: "Color Duplex".to_string(),
                ..Default::default()
            })
            .expect("profile");

        let asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "worksheet.docx".to_string(),
                bytes: b"docx-v1-bytes".to_vec(),
                title: Some("Weather Matching Sheet".to_string()),
                notes_markdown: "Teacher notes stay intact.".to_string(),
                theme_ids: vec![theme.id.clone()],
                tag_names: vec!["Worksheet".to_string()],
                lesson_id: Some(lesson_a.summary.id.clone()),
                group_id: None,
            })
            .expect("create asset");
        vault
            .link_assets_to_lesson(&lesson_b.summary.id, &[asset.id.clone()])
            .expect("link b");
        vault
            .update_asset_print_settings(UpdateAssetPrintSettingsInput {
                asset_id: asset.id.clone(),
                print_profile_id: Some(profile.id.clone()),
                print_overrides: Some(PrintSettingsPatch {
                    paper_size: Some(PaperSize::A4),
                    color_mode: Some(ColorMode::Color),
                    ..Default::default()
                }),
            })
            .expect("print settings");
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                prep_steps: Some(vec!["print".to_string(), "laminate".to_string()]),
                already_made: Some(true),
                ..Default::default()
            })
            .expect("prep config");

        let current_monday = resolve_week_start_iso(None).expect("current monday");
        let past_monday = shift_monday(&current_monday, -2);
        let next_monday = shift_monday(&current_monday, 1);

        // Schedule lesson_a on past, current, and next weeks + complete prep steps in each.
        for week in [&past_monday, &current_monday, &next_monday] {
            vault
                .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                    week_start_date: week.clone(),
                    item_kind: TimetableItemKind::Lesson,
                    item_id: lesson_a.summary.id.clone(),
                    target_index: None,
                })
                .expect("schedule week");
            vault
                .update_week_asset_prep_steps(UpdateWeekAssetPrepStepsInput {
                    week_start_date: week.clone(),
                    asset_id: asset.id.clone(),
                    add_steps: vec!["Staple".to_string()],
                    remove_steps: vec!["laminate".to_string()],
                })
                .expect("week adjustments");
            vault
                .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                    week_start_date: week.clone(),
                    asset_id: asset.id.clone(),
                    step: "print".to_string(),
                    completed: true,
                })
                .expect("complete print");
        }

        // Write external PDF replacement file.
        let external_dir = dir.path().join("External");
        fs::create_dir_all(&external_dir).expect("external dir");
        let new_pdf = external_dir.join("worksheet-v2.pdf");
        fs::write(&new_pdf, b"%PDF-1.7 revised weather worksheet").expect("write pdf");

        let preflight = vault
            .inspect_asset_replacement(
                &asset.id,
                AssetReplacementSource::ExternalPath {
                    path: new_pdf.clone(),
                    filename_override: None,
                },
            )
            .expect("inspect replacement");

        assert_eq!(preflight.asset_id, asset.id);
        assert_eq!(
            preflight.current_filename.as_deref(),
            Some("worksheet.docx")
        );
        assert_eq!(preflight.current_kind, AssetKind::Office);
        assert_eq!(preflight.proposed.filename, "worksheet-v2.pdf");
        assert_eq!(preflight.proposed.kind, AssetKind::Pdf);
        assert_eq!(preflight.proposed.mime_type, "application/pdf");
        assert!(!preflight.is_identical_to_current);
        assert!(preflight.already_made);
        assert_eq!(preflight.affected_lessons.len(), 2);
        assert_eq!(preflight.affected_lessons[0].title, "Cloud Spotting");
        assert_eq!(preflight.affected_lessons[1].title, "Rainy Day");
        assert_eq!(
            preflight.active_timetable_week_starts,
            vec![current_monday.clone(), next_monday.clone()]
        );
        assert_eq!(
            preflight.completed_prep_week_starts,
            vec![current_monday.clone(), next_monday.clone()]
        );
        assert!(preflight.matching_other_assets.is_empty());

        // Replace with changed filename/extension (docx -> pdf) and reset_prep_progress = true.
        let replaced = vault
            .replace_asset_file_from_path(&asset.id, &new_pdf, true)
            .expect("replace from path");

        assert!(!replaced.unchanged);
        assert_eq!(replaced.asset.id, asset.id);
        assert_eq!(replaced.asset.title, "Weather Matching Sheet");
        assert_eq!(replaced.asset.notes_markdown, "Teacher notes stay intact.");
        assert_eq!(replaced.asset.filename.as_deref(), Some("worksheet-v2.pdf"));
        assert_eq!(
            replaced.asset.relative_path.as_deref(),
            Some(format!("assets/{}/worksheet-v2.pdf", asset.id).as_str())
        );
        assert_eq!(replaced.asset.kind, AssetKind::Pdf);
        assert_eq!(replaced.asset.mime_type, "application/pdf");
        assert_eq!(replaced.asset.theme_ids, vec![theme.id.clone()]);
        assert_eq!(replaced.asset.tags.len(), 1);
        assert_eq!(replaced.asset.tags[0].name, "Worksheet");
        assert_eq!(
            replaced.asset.print_profile_id.as_deref(),
            Some(profile.id.as_str())
        );
        assert!(replaced.asset.print_overrides.is_some());
        assert_eq!(replaced.asset.prep_steps, vec!["print", "laminate"]);
        assert!(!replaced.asset.prep_no_prep_needed);
        assert!(!replaced.asset.already_made);
        assert!(replaced.cleared_already_made);
        assert_eq!(
            replaced.reset_prep_week_starts,
            vec![current_monday.clone(), next_monday.clone()]
        );
        assert_eq!(
            replaced.previous_filename.as_deref(),
            Some("worksheet.docx")
        );

        // External original untouched (copy-only).
        assert!(new_pdf.is_file());

        // Old .docx was trashed and removed from assets/<id>/; only new .pdf remains.
        let asset_dir = vault.asset_dir(&asset.id);
        let dir_entries: Vec<String> = fs::read_dir(&asset_dir)
            .expect("read asset dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(dir_entries, vec!["worksheet-v2.pdf"]);
        assert_eq!(trash.trashed_paths().len(), 1);
        assert!(trash.trashed_paths()[0].ends_with("worksheet.docx"));

        // Past week kept its completed step; current & next weeks cleared completed_steps_json
        // while preserving extra_steps_json and removed_steps_json.
        let load_prep_row = |week: &str| -> (String, String, String) {
            vault
                .conn()
                .query_row(
                    "SELECT completed_steps_json, extra_steps_json, removed_steps_json
                     FROM timetable_week_asset_prep
                     WHERE asset_id = ?1 AND week_start_date = ?2",
                    params![asset.id, week],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .expect("prep row")
        };
        assert_eq!(
            load_prep_row(&past_monday),
            (
                "[\"print\"]".to_string(),
                "[\"Staple\"]".to_string(),
                "[\"laminate\"]".to_string()
            )
        );
        assert_eq!(
            load_prep_row(&current_monday),
            (
                "[]".to_string(),
                "[\"Staple\"]".to_string(),
                "[\"laminate\"]".to_string()
            )
        );
        assert_eq!(
            load_prep_row(&next_monday),
            (
                "[]".to_string(),
                "[\"Staple\"]".to_string(),
                "[\"laminate\"]".to_string()
            )
        );

        // Now perform a SAME-filename replacement (worksheet-v2.pdf -> worksheet-v2.pdf) and verify
        // the prior version is ALSO routed to Trash and the new bytes are in place.
        let same_name_res = vault
            .replace_asset_file_from_bytes(
                &asset.id,
                "worksheet-v2.pdf",
                b"%PDF-1.7 version 3 same filename",
                false,
            )
            .expect("same filename replace");
        assert!(!same_name_res.unchanged);
        assert_eq!(trash.trashed_paths().len(), 2);
        assert!(trash.trashed_paths()[1].ends_with("worksheet-v2.pdf"));
        assert_eq!(
            fs::read(asset_dir.join("worksheet-v2.pdf")).expect("read v3"),
            b"%PDF-1.7 version 3 same filename"
        );
    }

    #[test]
    fn opt_out_reset_prep_progress_preserves_already_made_and_week_completions() {
        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&dir.path().join("Vault"))
            .expect("create vault")
            .with_trash_adapter(trash);

        let asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "cards.pdf".to_string(),
                bytes: b"%PDF-1.4 cards v1".to_vec(),
                ..Default::default()
            })
            .expect("asset");
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                already_made: Some(true),
                ..Default::default()
            })
            .expect("already made");

        let current_monday = resolve_week_start_iso(None).expect("monday");
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: current_monday.clone(),
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .expect("schedule");
        vault
            .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                week_start_date: current_monday.clone(),
                asset_id: asset.id.clone(),
                step: "print".to_string(),
                completed: true,
            })
            .expect("complete print");

        let res = vault
            .replace_asset_file_from_bytes(&asset.id, "cards.pdf", b"%PDF-1.4 cards v2", false)
            .expect("replace opt-out");
        assert!(!res.unchanged);
        assert!(!res.cleared_already_made);
        assert!(res.reset_prep_week_starts.is_empty());
        assert!(res.asset.already_made);

        let completed: String = vault
            .conn()
            .query_row(
                "SELECT completed_steps_json FROM timetable_week_asset_prep
                 WHERE asset_id = ?1 AND week_start_date = ?2",
                params![asset.id, current_monday],
                |row| row.get(0),
            )
            .expect("completed");
        assert_eq!(completed, "[\"print\"]");
    }

    #[test]
    fn rejects_text_assets_and_handles_self_identical_noop_and_other_asset_duplicates() {
        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&dir.path().join("Vault"))
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Circle Time Song".to_string(),
                notes_markdown: "La la la".to_string(),
                ..Default::default()
            })
            .expect("text asset");

        let err = vault
            .inspect_asset_replacement(
                &text_asset.id,
                AssetReplacementSource::Bytes {
                    filename: "song.pdf".to_string(),
                    bytes: b"%PDF-1.4 song".to_vec(),
                },
            )
            .expect_err("text asset rejected on inspect");
        assert!(matches!(err, VaultError::Validation(_)));

        let err2 = vault
            .replace_asset_file_from_bytes(&text_asset.id, "song.pdf", b"%PDF-1.4 song", true)
            .expect_err("text asset rejected on replace");
        assert!(matches!(err2, VaultError::Validation(_)));

        let target = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "target.pdf".to_string(),
                bytes: b"%PDF-1.4 target-v1".to_vec(),
                ..Default::default()
            })
            .expect("target");
        let other = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "other.pdf".to_string(),
                bytes: b"%PDF-1.4 duplicate-body".to_vec(),
                title: Some("Other Duplicate".to_string()),
                ..Default::default()
            })
            .expect("other");
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: target.id.clone(),
                already_made: Some(true),
                ..Default::default()
            })
            .expect("already made");

        // Self-identical SHA-256 -> preflight flags identical and replace is a no-op.
        let preflight_same = vault
            .inspect_asset_replacement(
                &target.id,
                AssetReplacementSource::Bytes {
                    filename: "renamed-same-bytes.pdf".to_string(),
                    bytes: b"%PDF-1.4 target-v1".to_vec(),
                },
            )
            .expect("inspect identical");
        assert!(preflight_same.is_identical_to_current);
        assert!(preflight_same.matching_other_assets.is_empty());

        let noop = vault
            .replace_asset_file_from_bytes(
                &target.id,
                "renamed-same-bytes.pdf",
                b"%PDF-1.4 target-v1",
                true,
            )
            .expect("noop replace");
        assert!(noop.unchanged);
        assert!(!noop.cleared_already_made);
        assert!(noop.asset.already_made);
        assert_eq!(noop.asset.filename.as_deref(), Some("target.pdf"));
        assert!(trash.trashed_paths().is_empty());

        // Matching a DIFFERENT Asset's SHA-256 -> surfaced as non-blocking matching_other_assets.
        let preflight_dup = vault
            .inspect_asset_replacement(
                &target.id,
                AssetReplacementSource::Bytes {
                    filename: "incoming.pdf".to_string(),
                    bytes: b"%PDF-1.4 duplicate-body".to_vec(),
                },
            )
            .expect("inspect dup");
        assert!(!preflight_dup.is_identical_to_current);
        assert_eq!(preflight_dup.matching_other_assets.len(), 1);
        assert_eq!(preflight_dup.matching_other_assets[0].asset_id, other.id);
        assert_eq!(
            preflight_dup.matching_other_assets[0].title,
            "Other Duplicate"
        );
    }

    #[test]
    fn affected_lessons_deduplicates_direct_and_asset_group_links_and_inbox_source_is_consumed() {
        let dir = TempDir::new().expect("temp dir");
        let trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&dir.path().join("Vault"))
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        let lesson_shared = vault
            .create_lesson(CreateLessonInput {
                title: "Shared Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("shared lesson");
        let lesson_group_only = vault
            .create_lesson(CreateLessonInput {
                title: "Group-Only Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("group lesson");

        let asset = vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "craft.png".to_string(),
                bytes: b"png-v1".to_vec(),
                ..Default::default()
            })
            .expect("asset");

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Autumn Craft Pack".to_string()),
                asset_ids: vec![asset.id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("group");

        // Link group to both lessons, and also insert a direct lesson_assets row for lesson_shared
        // to verify deduplication marks both linked_directly and linked_via_group.
        vault
            .link_asset_groups_to_lesson(&lesson_shared.summary.id, &[group.id.clone()])
            .expect("link group to shared");
        vault
            .link_asset_groups_to_lesson(&lesson_group_only.summary.id, &[group.id.clone()])
            .expect("link group to group_only");
        vault
            .conn()
            .execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, 0, '2026-01-01T00:00:00Z')",
                params![lesson_shared.summary.id, asset.id],
            )
            .expect("insert direct link");

        // Schedule the Asset Group on current week's Timetable Slot.
        let current_monday = resolve_week_start_iso(None).expect("monday");
        let week = vault
            .upsert_timetable_week_row(crate::vault::UpsertTimetableWeekRowInput {
                week_start_date: current_monday.clone(),
                row_id: None,
                start_time: "09:00".to_string(),
                end_time: Some("09:45".to_string()),
                default_label: Some("Art".to_string()),
            })
            .expect("create week row");
        let row_id = week.rows[0].id.clone();
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: current_monday.clone(),
                week_row_id: row_id,
                weekday: 1,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: group.id.clone(),
                target_index: None,
            })
            .expect("schedule group");

        // Place a replacement file inside a nested Inbox subfolder.
        let inbox_sub = vault.inbox_dir().join("Revisions").join("Week2");
        fs::create_dir_all(&inbox_sub).expect("inbox sub");
        let inbox_file = inbox_sub.join("craft-updated.pdf");
        fs::write(&inbox_file, b"%PDF-1.7 craft v2").expect("write inbox file");

        let preflight = vault
            .inspect_asset_replacement(
                &asset.id,
                AssetReplacementSource::InboxRelativePath(
                    "Revisions/Week2/craft-updated.pdf".to_string(),
                ),
            )
            .expect("inspect inbox replacement");
        assert_eq!(preflight.group_id.as_deref(), Some(group.id.as_str()));
        assert_eq!(preflight.group_title.as_deref(), Some("Autumn Craft Pack"));
        assert_eq!(preflight.affected_lessons.len(), 2);
        assert_eq!(preflight.affected_lessons[0].title, "Group-Only Lesson");
        assert!(!preflight.affected_lessons[0].linked_directly);
        assert!(preflight.affected_lessons[0].linked_via_group);
        assert_eq!(preflight.affected_lessons[1].title, "Shared Lesson");
        assert!(preflight.affected_lessons[1].linked_directly);
        assert!(preflight.affected_lessons[1].linked_via_group);
        assert_eq!(preflight.active_timetable_week_starts, vec![current_monday]);

        // Replace from Inbox -> consumes Inbox file and prunes empty Inbox subfolders!
        let res = vault
            .replace_asset_file_from_inbox(&asset.id, "Revisions/Week2/craft-updated.pdf", true)
            .expect("replace from inbox");
        assert!(!res.unchanged);
        assert_eq!(res.asset.filename.as_deref(), Some("craft-updated.pdf"));
        assert_eq!(res.asset.group_id.as_deref(), Some(group.id.as_str()));
        assert!(!inbox_file.exists(), "consumed Inbox file removed");
        assert!(
            !vault.inbox_dir().join("Revisions").exists(),
            "empty Inbox subfolders pruned"
        );
        assert_eq!(trash.trashed_paths().len(), 1);
        assert!(trash.trashed_paths()[0].ends_with("craft.png"));

        // Verify metadata update still works cleanly after replacement.
        let renamed = vault
            .update_asset(UpdateAssetInput {
                id: asset.id.clone(),
                title: Some("Autumn Craft Final".to_string()),
                notes_markdown: None,
            })
            .expect("update asset");
        assert_eq!(renamed.title, "Autumn Craft Final");
    }
}
