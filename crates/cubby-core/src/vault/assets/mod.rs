mod duplicates;
mod import;
mod replace;

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::str::FromStr;

use chrono::Utc;
use crate::vault::print_types::{PrintSettings, PrintSettingsPatch};
use rusqlite::{
    params, params_from_iter,
    types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, Value, ValueRef},
    OptionalExtension,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::invariants::{
    ensure_themes_exist, sql_placeholders, touch_asset_groups, touch_assets, touch_lessons,
    SQLITE_IN_CHUNK_SIZE,
};
use crate::vault::lessons::{dedup_ids, escape_like_pattern};
use crate::vault::prep::{is_printable_asset_kind, resolve_asset_prep_steps};
use crate::vault::print_profiles::{
    parse_print_overrides_json, resolve_asset_effective_print_settings,
};
use crate::vault::tags::{prune_orphan_tags, upsert_tag_in_tx};
use crate::vault::{LessonDetail, LessonSummary, NavSelection, Tag, Vault, VaultError};

pub use duplicates::{
    DuplicateAssetMatch, IncomingDuplicateCheckItem, ReuseExistingAssetInput,
    ReuseExistingAssetResult,
};
pub(crate) use import::detect_mime_and_kind;
pub(super) use import::{move_file_across_dirs, split_filename};
pub use import::{
    CreateFileAssetFromBytesInput, ImportAssetsResult, ImportFileAssetsInput,
    MAX_GENERATED_ASSET_BYTES,
};
pub use replace::{
    AffectedLessonSummary, AssetReplacementPreflight, AssetReplacementSource,
    AssetReplacementSourceInput, InspectAssetReplacementInput, ReplaceAssetFileInput,
    ReplaceAssetFileResult, ReplacementProposedFile,
};
#[cfg(test)]
pub(super) use import::import_lesson_files;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum AssetKind {
    Image,
    Pdf,
    Office,
    Audio,
    Text,
    Other,
}

impl AssetKind {
    pub const ALL: [Self; 6] = [
        Self::Image,
        Self::Pdf,
        Self::Office,
        Self::Audio,
        Self::Text,
        Self::Other,
    ];

    pub(crate) const VISUAL_SQL_IN_CLAUSE: &'static str = "'image', 'pdf', 'office'";

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Pdf => "pdf",
            Self::Office => "office",
            Self::Audio => "audio",
            Self::Text => "text",
            Self::Other => "other",
        }
    }

    pub const fn is_visual(self) -> bool {
        matches!(self, Self::Image | Self::Pdf | Self::Office)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum AssetFilterKind {
    Group,
    Image,
    Pdf,
    Office,
    Audio,
    Text,
    Other,
}

impl AssetFilterKind {
    pub const fn as_asset_kind(self) -> Option<AssetKind> {
        match self {
            Self::Group => None,
            Self::Image => Some(AssetKind::Image),
            Self::Pdf => Some(AssetKind::Pdf),
            Self::Office => Some(AssetKind::Office),
            Self::Audio => Some(AssetKind::Audio),
            Self::Text => Some(AssetKind::Text),
            Self::Other => Some(AssetKind::Other),
        }
    }
}

impl fmt::Display for AssetKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AssetKind {
    type Err = VaultError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "image" => Ok(Self::Image),
            "pdf" => Ok(Self::Pdf),
            "office" => Ok(Self::Office),
            "audio" => Ok(Self::Audio),
            "text" => Ok(Self::Text),
            "other" => Ok(Self::Other),
            other => Err(VaultError::Validation(format!("Invalid Asset kind: {other}"))),
        }
    }
}

impl ToSql for AssetKind {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for AssetKind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let raw = value.as_str()?;
        raw.parse::<Self>()
            .map_err(|err| FromSqlError::Other(Box::new(err)))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub group_id: Option<String>,
    pub title: String,
    pub notes_markdown: String,
    pub filename: Option<String>,
    pub relative_path: Option<String>,
    pub mime_type: String,
    pub kind: AssetKind,
    pub size_bytes: i64,
    pub is_missing: bool,
    pub theme_ids: Vec<String>,
    pub tags: Vec<Tag>,
    pub lesson_ids: Vec<String>,
    pub print_profile_id: Option<String>,
    pub print_overrides: Option<PrintSettingsPatch>,
    pub effective_print_settings: PrintSettings,
    pub prep_steps: Vec<String>,
    pub prep_no_prep_needed: bool,
    pub already_made: bool,
    pub prep_applies_by_default: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CreateAssetInput {
    pub id: Option<String>,
    pub title: String,
    pub notes_markdown: String,
    pub filename: Option<String>,
    pub relative_path: Option<String>,
    pub mime_type: String,
    pub kind: AssetKind,
    pub size_bytes: i64,
    pub content_sha256: Option<String>,
    pub theme_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub lesson_id: Option<String>,
    pub group_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ListAssetsInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub filter: NavSelection,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub kind: Option<AssetFilterKind>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub unused_only: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub search_query: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateTextAssetInput {
    pub title: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes_markdown: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_ids: Option<Vec<String>>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_names: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub lesson_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub group_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateAssetInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes_markdown: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct BulkUpdateAssetMetadataInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub asset_group_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_names: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_ids: Vec<String>,
}

pub(super) struct AssetBaseRow {
    pub id: String,
    pub group_id: Option<String>,
    pub title: String,
    pub notes_markdown: String,
    pub filename: Option<String>,
    pub relative_path: Option<String>,
    pub mime_type: String,
    pub kind: AssetKind,
    pub size_bytes: i64,
    pub print_profile_id: Option<String>,
    pub print_overrides_json: Option<String>,
    pub prep_steps_json: Option<String>,
    pub prep_no_prep_needed: bool,
    pub already_made: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl AssetBaseRow {
    pub(super) fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let prep_no_prep_needed: i64 = row.get(12)?;
        let already_made: i64 = row.get(13)?;
        Ok(Self {
            id: row.get(0)?,
            group_id: row.get(1)?,
            title: row.get(2)?,
            notes_markdown: row.get(3)?,
            filename: row.get(4)?,
            relative_path: row.get(5)?,
            mime_type: row.get(6)?,
            kind: row.get(7)?,
            size_bytes: row.get(8)?,
            print_profile_id: row.get(9)?,
            print_overrides_json: row.get(10)?,
            prep_steps_json: row.get(11)?,
            prep_no_prep_needed: prep_no_prep_needed != 0,
            already_made: already_made != 0,
            created_at: row.get(14)?,
            updated_at: row.get(15)?,
        })
    }
}

impl Vault {
    fn list_asset_lesson_ids(&self, asset_id: &str) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT la.lesson_id
             FROM lesson_assets la
             INNER JOIN lessons l ON l.id = la.lesson_id
             WHERE la.asset_id = ?1
             ORDER BY l.updated_at DESC, l.created_at DESC",
        )?;
        let rows = stmt.query_map(params![asset_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()
            .map_err(VaultError::from)
    }

    fn update_asset_relative_path(
        &self,
        asset_id: &str,
        relative_path: &str,
    ) -> Result<(), VaultError> {
        let changed = self.conn.execute(
            "UPDATE assets SET relative_path = ?1 WHERE id = ?2",
            params![relative_path, asset_id],
        )?;
        if changed == 0 {
            return Err(VaultError::NotFound(format!("Asset not found: {asset_id}")));
        }
        Ok(())
    }

    pub(super) fn hydrate_assets_batch(
        &self,
        base_rows: Vec<AssetBaseRow>,
    ) -> Result<Vec<Asset>, VaultError> {
        if base_rows.is_empty() {
            return Ok(Vec::new());
        }

        let unique_ids: Vec<&str> = {
            let mut seen = std::collections::HashSet::with_capacity(base_rows.len());
            let mut ids = Vec::with_capacity(base_rows.len());
            for row in &base_rows {
                if seen.insert(row.id.as_str()) {
                    ids.push(row.id.as_str());
                }
            }
            ids
        };

        let mut theme_ids_by_asset: HashMap<String, Vec<String>> =
            HashMap::with_capacity(unique_ids.len());
        let mut tags_by_asset: HashMap<String, Vec<Tag>> =
            HashMap::with_capacity(unique_ids.len());
        let mut lesson_ids_by_asset: HashMap<String, Vec<String>> =
            HashMap::with_capacity(unique_ids.len());

        for chunk in unique_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());

            {
                let sql = format!(
                    "SELECT at.asset_id, t.id
                     FROM asset_themes at
                     INNER JOIN themes t ON t.id = at.theme_id
                     WHERE at.asset_id IN ({placeholders})
                     ORDER BY t.sort_order ASC, t.created_at ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (asset_id, theme_id) = row?;
                    theme_ids_by_asset
                        .entry(asset_id)
                        .or_default()
                        .push(theme_id);
                }
            }

            {
                let sql = format!(
                    "SELECT atag.asset_id, t.id, t.name, t.created_at
                     FROM asset_tags atag
                     INNER JOIN tags t ON t.id = atag.tag_id
                     WHERE atag.asset_id IN ({placeholders})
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
                    let (asset_id, tag) = row?;
                    tags_by_asset.entry(asset_id).or_default().push(tag);
                }
            }

            {
                let sql = format!(
                    "SELECT la.asset_id, la.lesson_id
                     FROM lesson_assets la
                     INNER JOIN lessons l ON l.id = la.lesson_id
                     WHERE la.asset_id IN ({placeholders})
                     ORDER BY l.updated_at DESC, l.created_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (asset_id, lesson_id) = row?;
                    lesson_ids_by_asset
                        .entry(asset_id)
                        .or_default()
                        .push(lesson_id);
                }
            }
        }

        let has_profile_links = base_rows.iter().any(|row| row.print_profile_id.is_some());
        let print_profiles_by_id = if has_profile_links {
            self.load_print_profiles_map()?
        } else {
            HashMap::new()
        };

        let mut assets = Vec::with_capacity(base_rows.len());
        for base in base_rows {
            let mut size_bytes = base.size_bytes;
            let is_missing = if base.kind == AssetKind::Text {
                false
            } else if let Some(ref relative_path) = base.relative_path {
                let full_path = self.root.join(relative_path);
                match fs::metadata(&full_path) {
                    Ok(meta) if meta.is_file() => {
                        size_bytes = meta.len() as i64;
                        false
                    }
                    _ => true,
                }
            } else {
                false
            };

            let theme_ids = theme_ids_by_asset
                .get(&base.id)
                .cloned()
                .unwrap_or_default();
            let tags = tags_by_asset.get(&base.id).cloned().unwrap_or_default();
            let lesson_ids = lesson_ids_by_asset
                .get(&base.id)
                .cloned()
                .unwrap_or_default();
            let print_overrides =
                parse_print_overrides_json(base.print_overrides_json.as_deref())?;
            let linked_profile = base
                .print_profile_id
                .as_deref()
                .and_then(|pid| print_profiles_by_id.get(pid));
            let effective_print_settings = resolve_asset_effective_print_settings(
                base.kind,
                linked_profile,
                print_overrides.as_ref(),
            );
            let prep_steps = resolve_asset_prep_steps(
                base.kind,
                base.prep_steps_json.as_deref(),
                base.prep_no_prep_needed,
            )?;
            let prep_applies_by_default = is_printable_asset_kind(base.kind);

            assets.push(Asset {
                id: base.id,
                group_id: base.group_id,
                title: base.title,
                notes_markdown: base.notes_markdown,
                filename: base.filename,
                relative_path: base.relative_path,
                mime_type: base.mime_type,
                kind: base.kind,
                size_bytes,
                is_missing,
                theme_ids,
                tags,
                lesson_ids,
                print_profile_id: base.print_profile_id,
                print_overrides,
                effective_print_settings,
                prep_steps,
                prep_no_prep_needed: base.prep_no_prep_needed,
                already_made: base.already_made,
                prep_applies_by_default,
                created_at: base.created_at,
                updated_at: base.updated_at,
            });
        }

        Ok(assets)
    }

    pub(super) fn get_assets_by_ids(
        &self,
        asset_ids: &[String],
    ) -> Result<HashMap<String, Asset>, VaultError> {
        let unique_ids = dedup_ids(asset_ids);
        if unique_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut base_rows = Vec::with_capacity(unique_ids.len());
        for chunk in unique_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let sql = format!(
                "SELECT id, group_id, title, notes_markdown, filename, relative_path,
                        mime_type, kind, size_bytes, print_profile_id, print_overrides_json,
                        prep_steps_json, prep_no_prep_needed, already_made,
                        created_at, updated_at
                 FROM assets
                 WHERE id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), AssetBaseRow::from_row)?;
            for row in rows {
                base_rows.push(row?);
            }
        }

        let hydrated = self.hydrate_assets_batch(base_rows)?;
        Ok(hydrated
            .into_iter()
            .map(|asset| (asset.id.clone(), asset))
            .collect())
    }

    fn insert_asset(&mut self, input: CreateAssetInput) -> Result<Asset, VaultError> {
        let is_text = input.kind == AssetKind::Text;
        let (filename, relative_path) = if is_text {
            if input.filename.is_some() || input.relative_path.is_some() {
                return Err(VaultError::Validation(
                    "Text Assets cannot have a filename or relative_path.".to_string(),
                ));
            }
            (None, None)
        } else {
            let fname = input
                .filename
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    VaultError::Validation("Asset filename cannot be empty.".to_string())
                })?
                .to_string();
            let rpath = input
                .relative_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    VaultError::Validation("Asset relative_path cannot be empty.".to_string())
                })?
                .to_string();
            (Some(fname), Some(rpath))
        };

        let trimmed_title = input.title.trim();
        let title = if trimmed_title.is_empty() {
            if let Some(ref fname) = filename {
                fname.clone()
            } else {
                return Err(VaultError::Validation(
                    "Asset title cannot be empty.".to_string(),
                ));
            }
        } else {
            trimmed_title.to_string()
        };

        let id = input
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let now = Utc::now().to_rfc3339();
        let mime_type = if input.mime_type.trim().is_empty() {
            if is_text {
                "text/markdown".to_string()
            } else {
                "application/octet-stream".to_string()
            }
        } else {
            input.mime_type.trim().to_string()
        };

        let unique_theme_ids = dedup_ids(&input.theme_ids);

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if input.group_id.is_none() {
            ensure_themes_exist(&tx, &unique_theme_ids)?;
        }
        let group_sort_order: i64 = if let Some(ref group_id) = input.group_id {
            tx.query_row(
                "SELECT COALESCE(MAX(group_sort_order) + 1, 0) FROM assets WHERE group_id = ?1",
                params![group_id],
                |row| row.get(0),
            )?
        } else {
            0
        };

        tx.execute(
            "INSERT INTO assets (
                id, group_id, group_sort_order, title, notes_markdown, filename, relative_path,
                mime_type, kind, size_bytes, content_sha256, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id,
                input.group_id,
                group_sort_order,
                title,
                input.notes_markdown,
                filename,
                relative_path,
                mime_type,
                input.kind,
                input.size_bytes,
                input.content_sha256,
                now,
                now
            ],
        )?;

        if let Some(ref group_id) = input.group_id {
            touch_asset_groups(&tx, &[group_id], &now)?;
        } else {
            for theme_id in &unique_theme_ids {
                tx.execute(
                    "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                    params![id, theme_id],
                )?;
            }

            for raw_tag_name in &input.tag_names {
                let trimmed_tag = raw_tag_name.trim();
                if trimmed_tag.is_empty() {
                    continue;
                }
                let tag_id = upsert_tag_in_tx(&tx, trimmed_tag, &now)?;
                tx.execute(
                    "INSERT OR IGNORE INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)",
                    params![id, tag_id],
                )?;
            }
        }

        if let Some(ref lesson_id) = input.lesson_id {
            let next_sort: i64 = tx.query_row(
                "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
                params![lesson_id],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, id, next_sort, now],
            )?;
            touch_lessons(&tx, &[lesson_id], &now)?;
        }

        tx.commit()?;

        self.get_asset(&id)
    }

    pub fn create_text_asset(
        &mut self,
        input: CreateTextAssetInput,
    ) -> Result<Asset, VaultError> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(VaultError::Validation(
                "Asset title cannot be empty.".to_string(),
            ));
        }
        if input.group_id.is_some() && input.lesson_id.is_some() {
            return Err(VaultError::Validation(
                "Cannot create a Text Asset in both a Lesson and an Asset Group at the same time."
                    .to_string(),
            ));
        }

        let (resolved_theme_ids, resolved_tag_names) = if let Some(ref group_id) = input.group_id {
            let _ = self.get_asset_group(group_id)?;
            (Vec::new(), Vec::new())
        } else if let Some(ref lesson_id) = input.lesson_id {
            let lesson = self.get_lesson(lesson_id)?;
            (
                input.theme_ids.unwrap_or(lesson.summary.theme_ids),
                input.tag_names,
            )
        } else {
            (input.theme_ids.unwrap_or_default(), input.tag_names)
        };

        self.insert_asset(CreateAssetInput {
            id: None,
            title: title.to_string(),
            notes_markdown: input.notes_markdown,
            filename: None,
            relative_path: None,
            mime_type: "text/markdown".to_string(),
            kind: AssetKind::Text,
            size_bytes: 0,
            content_sha256: None,
            theme_ids: resolved_theme_ids,
            tag_names: resolved_tag_names,
            lesson_id: input.lesson_id,
            group_id: input.group_id,
        })
    }

    pub fn list_assets(&self, input: ListAssetsInput) -> Result<Vec<Asset>, VaultError> {
        let mut sql = String::from(
            "SELECT a.id, a.group_id, a.title, a.notes_markdown, a.filename, a.relative_path,
                    a.mime_type, a.kind, a.size_bytes, a.print_profile_id, a.print_overrides_json,
                    a.prep_steps_json, a.prep_no_prep_needed, a.already_made,
                    a.created_at, a.updated_at
             FROM assets a",
        );
        let mut conditions: Vec<String> = vec!["a.group_id IS NULL".to_string()];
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
                    "NOT EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id)"
                        .to_string(),
                );
            }
            NavSelection::Theme { theme_id } => {
                bind_values.push(Value::Text(theme_id));
                let idx = bind_values.len();
                conditions.push(format!(
                    "EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id AND at.theme_id = ?{idx})"
                ));
            }
        }

        for tag_id in dedup_ids(&input.tag_ids) {
            bind_values.push(Value::Text(tag_id));
            let idx = bind_values.len();
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM asset_tags atag WHERE atag.asset_id = a.id AND atag.tag_id = ?{idx})"
            ));
        }

        if let Some(filter_kind) = input.kind {
            match filter_kind.as_asset_kind() {
                Some(k) => {
                    bind_values.push(Value::Text(k.as_str().to_string()));
                    let idx = bind_values.len();
                    conditions.push(format!("a.kind = ?{idx}"));
                }
                None => {
                    return Ok(Vec::new());
                }
            }
        }

        if input.unused_only {
            conditions.push(
                "NOT EXISTS (SELECT 1 FROM lesson_assets la WHERE la.asset_id = a.id)".to_string(),
            );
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
                    LOWER(a.title) LIKE ?{idx} ESCAPE '\\'
                    OR LOWER(COALESCE(a.filename, '')) LIKE ?{idx} ESCAPE '\\'
                    OR LOWER(a.notes_markdown) LIKE ?{idx} ESCAPE '\\'
                    OR EXISTS (
                        SELECT 1 FROM asset_tags atag
                        INNER JOIN tags t ON t.id = atag.tag_id
                        WHERE atag.asset_id = a.id AND LOWER(t.name) LIKE ?{idx} ESCAPE '\\'
                    )
                )"
            ));
        }

        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" ORDER BY a.updated_at DESC, a.created_at DESC");

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), AssetBaseRow::from_row)?;
        let base_rows = rows.collect::<Result<Vec<_>, _>>()?;

        self.hydrate_assets_batch(base_rows)
    }

    pub fn list_scoped_asset_tags(&self, filter: NavSelection) -> Result<Vec<Tag>, VaultError> {
        self.list_scoped_asset_tags_with_groups(filter, true)
    }

    pub(super) fn list_scoped_asset_tags_with_groups(
        &self,
        filter: NavSelection,
        include_groups: bool,
    ) -> Result<Vec<Tag>, VaultError> {
        let (standalone_sql, group_sql, bind_values): (&str, &str, Vec<Value>) = match filter {
            NavSelection::Inbox
            | NavSelection::Timetable
            | NavSelection::Calendar
            | NavSelection::Classroom => {
                return Ok(Vec::new())
            }
            NavSelection::All => (
                "SELECT t.id, t.name, t.created_at
                 FROM tags t
                 INNER JOIN asset_tags atag ON atag.tag_id = t.id
                 INNER JOIN assets a ON a.id = atag.asset_id
                 WHERE a.group_id IS NULL",
                "SELECT t.id, t.name, t.created_at
                 FROM tags t
                 INNER JOIN asset_group_tags agtag ON agtag.tag_id = t.id",
                vec![],
            ),
            NavSelection::Unassigned => (
                "SELECT t.id, t.name, t.created_at
                 FROM tags t
                 INNER JOIN asset_tags atag ON atag.tag_id = t.id
                 INNER JOIN assets a ON a.id = atag.asset_id
                 WHERE a.group_id IS NULL
                   AND NOT EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id)",
                "SELECT t.id, t.name, t.created_at
                 FROM tags t
                 INNER JOIN asset_group_tags agtag ON agtag.tag_id = t.id
                 INNER JOIN asset_groups ag ON ag.id = agtag.group_id
                 WHERE NOT EXISTS (SELECT 1 FROM asset_group_themes agt WHERE agt.group_id = ag.id)",
                vec![],
            ),
            NavSelection::Theme { theme_id } => (
                "SELECT t.id, t.name, t.created_at
                 FROM tags t
                 INNER JOIN asset_tags atag ON atag.tag_id = t.id
                 INNER JOIN assets a ON a.id = atag.asset_id
                 WHERE a.group_id IS NULL
                   AND EXISTS (SELECT 1 FROM asset_themes at WHERE at.asset_id = a.id AND at.theme_id = ?1)",
                "SELECT t.id, t.name, t.created_at
                 FROM tags t
                 INNER JOIN asset_group_tags agtag ON agtag.tag_id = t.id
                 INNER JOIN asset_groups ag ON ag.id = agtag.group_id
                 WHERE EXISTS (SELECT 1 FROM asset_group_themes agt WHERE agt.group_id = ag.id AND agt.theme_id = ?1)",
                vec![Value::Text(theme_id)],
            ),
        };

        let sql = if include_groups {
            format!(
                "SELECT id, name, created_at FROM (
                    {standalone_sql}
                    UNION
                    {group_sql}
                 )
                 ORDER BY name COLLATE NOCASE ASC, created_at ASC"
            )
        } else {
            format!(
                "SELECT DISTINCT id, name, created_at FROM (
                    {standalone_sql}
                 )
                 ORDER BY name COLLATE NOCASE ASC, created_at ASC"
            )
        };

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<Tag>, _>>().map_err(VaultError::from)
    }

    pub(super) fn list_lessons_assets_batch(
        &self,
        lesson_ids: &[&str],
    ) -> Result<HashMap<String, Vec<Asset>>, VaultError> {
        if lesson_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let mut pairs: Vec<(String, AssetBaseRow)> = Vec::new();
        for chunk in lesson_ids.chunks(SQLITE_IN_CHUNK_SIZE) {
            let placeholders = sql_placeholders(chunk.len());
            let sql = format!(
                "SELECT la.lesson_id,
                        a.id, a.group_id, a.title, a.notes_markdown, a.filename, a.relative_path,
                        a.mime_type, a.kind, a.size_bytes, a.print_profile_id, a.print_overrides_json,
                        a.prep_steps_json, a.prep_no_prep_needed, a.already_made,
                        a.created_at, a.updated_at
                 FROM lesson_assets la
                 INNER JOIN assets a ON a.id = la.asset_id
                 WHERE la.lesson_id IN ({placeholders})
                 ORDER BY la.sort_order ASC, la.created_at ASC, la.rowid ASC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                let lesson_id: String = row.get(0)?;
                let prep_no_prep_needed: i64 = row.get(13)?;
                let already_made: i64 = row.get(14)?;
                let base = AssetBaseRow {
                    id: row.get(1)?,
                    group_id: row.get(2)?,
                    title: row.get(3)?,
                    notes_markdown: row.get(4)?,
                    filename: row.get(5)?,
                    relative_path: row.get(6)?,
                    mime_type: row.get(7)?,
                    kind: row.get(8)?,
                    size_bytes: row.get(9)?,
                    print_profile_id: row.get(10)?,
                    print_overrides_json: row.get(11)?,
                    prep_steps_json: row.get(12)?,
                    prep_no_prep_needed: prep_no_prep_needed != 0,
                    already_made: already_made != 0,
                    created_at: row.get(15)?,
                    updated_at: row.get(16)?,
                };
                Ok((lesson_id, base))
            })?;
            for row in rows {
                pairs.push(row?);
            }
        }

        let (owner_lesson_ids, base_rows): (Vec<String>, Vec<AssetBaseRow>) =
            pairs.into_iter().unzip();
        let hydrated = self.hydrate_assets_batch(base_rows)?;

        let mut by_lesson: HashMap<String, Vec<Asset>> = HashMap::with_capacity(lesson_ids.len());
        for (lesson_id, asset) in owner_lesson_ids.into_iter().zip(hydrated) {
            by_lesson.entry(lesson_id).or_default().push(asset);
        }
        Ok(by_lesson)
    }

    pub fn get_asset(&self, asset_id: &str) -> Result<Asset, VaultError> {
        let base = self
            .conn
            .query_row(
                "SELECT id, group_id, title, notes_markdown, filename, relative_path,
                        mime_type, kind, size_bytes, print_profile_id, print_overrides_json,
                        prep_steps_json, prep_no_prep_needed, already_made,
                        created_at, updated_at
                 FROM assets
                 WHERE id = ?1",
                params![asset_id],
                AssetBaseRow::from_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Asset not found: {asset_id}")))?;

        Ok(self
            .hydrate_assets_batch(vec![base])?
            .into_iter()
            .next()
            .expect("single AssetBaseRow hydrates to one Asset"))
    }

    pub fn update_asset(&self, input: UpdateAssetInput) -> Result<Asset, VaultError> {
        let existing = self.get_asset(&input.id)?;
        let next_title = match input.title {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(VaultError::Validation(
                        "Asset title cannot be empty.".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => existing.title,
        };
        let next_notes = input.notes_markdown.unwrap_or(existing.notes_markdown);
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE assets SET title = ?1, notes_markdown = ?2, updated_at = ?3 WHERE id = ?4",
            params![next_title, next_notes, now, input.id],
        )?;
        if let Some(ref group_id) = existing.group_id {
            touch_asset_groups(&tx, &[group_id], &now)?;
        }
        tx.commit()?;

        self.get_asset(&input.id)
    }

    pub fn set_asset_themes(
        &mut self,
        asset_id: &str,
        theme_ids: &[String],
    ) -> Result<Asset, VaultError> {
        let asset = self.get_asset(asset_id)?;
        if asset.group_id.is_some() {
            return Err(VaultError::Validation(
                "Cannot modify Themes on a grouped Asset; update its Asset Group instead."
                    .to_string(),
            ));
        }
        let unique_theme_ids = dedup_ids(theme_ids);
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        ensure_themes_exist(&tx, &unique_theme_ids)?;
        tx.execute(
            "DELETE FROM asset_themes WHERE asset_id = ?1",
            params![asset_id],
        )?;
        for theme_id in &unique_theme_ids {
            tx.execute(
                "INSERT INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                params![asset_id, theme_id],
            )?;
        }
        touch_assets(&tx, &[asset_id], &now)?;
        tx.commit()?;

        self.get_asset(asset_id)
    }

    pub fn list_asset_lessons(&self, asset_id: &str) -> Result<Vec<LessonSummary>, VaultError> {
        let _ = self.get_asset(asset_id)?;
        let lesson_ids = self.list_asset_lesson_ids(asset_id)?;
        self.get_lesson_summaries_by_ids(&lesson_ids)
    }

    pub fn bulk_update_asset_metadata(
        &mut self,
        input: BulkUpdateAssetMetadataInput,
    ) -> Result<Vec<Asset>, VaultError> {
        let unique_asset_ids = dedup_ids(&input.asset_ids);
        let unique_group_ids = dedup_ids(&input.asset_group_ids);
        if unique_asset_ids.is_empty() && unique_group_ids.is_empty() {
            return Err(VaultError::Validation(
                "Select at least one Asset or Asset Group to update.".to_string(),
            ));
        }

        let mut normalized_tags: Vec<String> = Vec::new();
        for raw in &input.tag_names {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !normalized_tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
            {
                normalized_tags.push(trimmed.to_string());
            }
        }

        let normalized_theme_ids: Vec<String> = input
            .theme_ids
            .iter()
            .map(|id| id.trim())
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let unique_theme_ids = dedup_ids(&normalized_theme_ids);
        if normalized_tags.is_empty() && unique_theme_ids.is_empty() {
            return Err(VaultError::Validation(
                "Provide at least one Tag name or Theme.".to_string(),
            ));
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;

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
                    return Err(VaultError::NotFound(format!("Asset not found: {asset_id}")));
                }
                Some(Some(_)) => {
                    return Err(VaultError::Validation(format!(
                        "Cannot modify Themes or Tags on grouped Asset '{asset_id}'; update its Asset Group instead."
                    )));
                }
                Some(None) => {}
            }
        }

        for group_id in &unique_group_ids {
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM asset_groups WHERE id = ?1",
                    params![group_id],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                return Err(VaultError::NotFound(format!(
                    "Asset Group not found: {group_id}"
                )));
            }
        }

        ensure_themes_exist(&tx, &unique_theme_ids)?;

        let mut resolved_tag_ids = Vec::with_capacity(normalized_tags.len());
        for name in &normalized_tags {
            let tag_id = upsert_tag_in_tx(&tx, name, &now)?;
            resolved_tag_ids.push(tag_id);
        }

        for asset_id in &unique_asset_ids {
            for tag_id in &resolved_tag_ids {
                tx.execute(
                    "INSERT INTO asset_tags (asset_id, tag_id) VALUES (?1, ?2)
                     ON CONFLICT(asset_id, tag_id) DO NOTHING",
                    params![asset_id, tag_id],
                )?;
            }
            for theme_id in &unique_theme_ids {
                tx.execute(
                    "INSERT INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)
                     ON CONFLICT(asset_id, theme_id) DO NOTHING",
                    params![asset_id, theme_id],
                )?;
            }
        }
        touch_assets(&tx, &unique_asset_ids, &now)?;

        for group_id in &unique_group_ids {
            for tag_id in &resolved_tag_ids {
                tx.execute(
                    "INSERT INTO asset_group_tags (group_id, tag_id) VALUES (?1, ?2)
                     ON CONFLICT(group_id, tag_id) DO NOTHING",
                    params![group_id, tag_id],
                )?;
            }
            for theme_id in &unique_theme_ids {
                tx.execute(
                    "INSERT INTO asset_group_themes (group_id, theme_id) VALUES (?1, ?2)
                     ON CONFLICT(group_id, theme_id) DO NOTHING",
                    params![group_id, theme_id],
                )?;
            }
        }
        touch_asset_groups(&tx, &unique_group_ids, &now)?;

        tx.commit()?;

        let by_id = self.get_assets_by_ids(&unique_asset_ids)?;
        let mut updated = Vec::with_capacity(unique_asset_ids.len());
        for asset_id in &unique_asset_ids {
            let asset = by_id
                .get(asset_id)
                .cloned()
                .ok_or_else(|| VaultError::NotFound(format!("Asset not found: {asset_id}")))?;
            updated.push(asset);
        }
        Ok(updated)
    }

    pub fn link_assets_to_lesson(
        &mut self,
        lesson_id: &str,
        asset_ids: &[String],
    ) -> Result<LessonDetail, VaultError> {
        self.link_assets_to_lesson_with_theme_inheritance(lesson_id, asset_ids, false)
    }

    /// Links existing Assets to `lesson_id` idempotently (never duplicating existing links).
    ///
    /// When `inherit_lesson_themes` is `true`, ungrouped Assets (`group_id.is_none()`, per
    /// `ADR-0006`) also union the Lesson's Themes into `asset_themes` while preserving all
    /// existing Asset metadata (title, notes, Tags, existing Themes, print defaults, prep
    /// config, and other Lesson links).
    pub fn link_assets_to_lesson_with_theme_inheritance(
        &mut self,
        lesson_id: &str,
        asset_ids: &[String],
        inherit_lesson_themes: bool,
    ) -> Result<LessonDetail, VaultError> {
        let existing_lesson = self.get_lesson(lesson_id)?;
        let unique_asset_ids = dedup_ids(asset_ids);
        if unique_asset_ids.is_empty() {
            return Ok(existing_lesson);
        }

        let mut selected_assets = Vec::with_capacity(unique_asset_ids.len());
        for asset_id in &unique_asset_ids {
            let asset = self.get_asset(asset_id)?;
            let covered_by_linked_group = asset.group_id.as_deref().is_some_and(|gid| {
                existing_lesson.asset_groups.iter().any(|g| g.id == gid)
            });
            if !covered_by_linked_group {
                selected_assets.push(asset);
            }
        }
        if selected_assets.is_empty() {
            return Ok(existing_lesson);
        }

        let new_cover_asset_id = if existing_lesson.summary.cover_asset.is_none() {
            selected_assets
                .iter()
                .find(|a| a.kind.is_visual())
                .map(|a| a.id.clone())
        } else {
            None
        };

        let lesson_theme_ids = &existing_lesson.summary.theme_ids;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut next_sort: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM lesson_assets WHERE lesson_id = ?1",
            params![lesson_id],
            |row| row.get(0),
        )?;

        let mut linked_any = false;
        let mut touched_asset_ids: Vec<String> = Vec::new();
        for asset in &selected_assets {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![lesson_id, asset.id, next_sort, now],
            )?;
            if inserted > 0 {
                next_sort += 1;
                linked_any = true;
            }

            if inherit_lesson_themes && asset.group_id.is_none() && !lesson_theme_ids.is_empty() {
                let mut added_theme = false;
                for theme_id in lesson_theme_ids {
                    let theme_inserted = tx.execute(
                        "INSERT OR IGNORE INTO asset_themes (asset_id, theme_id) VALUES (?1, ?2)",
                        params![asset.id, theme_id],
                    )?;
                    if theme_inserted > 0 {
                        added_theme = true;
                    }
                }
                if added_theme {
                    touched_asset_ids.push(asset.id.clone());
                }
            }
        }

        if !touched_asset_ids.is_empty() {
            let refs: Vec<&str> = touched_asset_ids.iter().map(String::as_str).collect();
            touch_assets(&tx, &refs, &now)?;
        }

        if let Some(ref cover_id) = new_cover_asset_id {
            tx.execute(
                "UPDATE lessons SET cover_asset_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![cover_id, now, lesson_id],
            )?;
        } else if linked_any {
            touch_lessons(&tx, &[lesson_id], &now)?;
        }
        tx.commit()?;

        self.get_lesson(lesson_id)
    }

    pub fn unlink_asset_from_lesson(
        &mut self,
        lesson_id: &str,
        asset_id: &str,
    ) -> Result<LessonDetail, VaultError> {
        let existing_lesson = self.get_lesson(lesson_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM lesson_assets WHERE lesson_id = ?1 AND asset_id = ?2",
            params![lesson_id, asset_id],
        )?;
        if existing_lesson.summary.cover_asset_id.as_deref() == Some(asset_id) {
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

    pub fn delete_asset(&mut self, asset_id: &str) -> Result<(), VaultError> {
        let existing = self.get_asset(asset_id)?;
        if let Some(ref relative_path) = existing.relative_path {
            let full_path = self.root.join(relative_path);
            if full_path.exists() {
                self.trash.trash_path(&full_path)?;
            }
            let asset_dir = self.asset_dir(&existing.id);
            if asset_dir.is_dir() {
                if let Ok(mut entries) = fs::read_dir(&asset_dir) {
                    if entries.next().is_none() {
                        let _ = fs::remove_dir(&asset_dir);
                    }
                }
            }
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM assets WHERE id = ?1", params![asset_id])?;
        prune_orphan_tags(&tx)?;
        touch_lessons(&tx, &existing.lesson_ids, &now)?;
        if let Some(ref group_id) = existing.group_id {
            touch_asset_groups(&tx, &[group_id], &now)?;
        }
        tx.commit()?;

        Ok(())
    }

    fn verify_asset_file_path(&self, asset: &Asset) -> Result<PathBuf, VaultError> {
        let Some(ref relative_path) = asset.relative_path else {
            return Err(VaultError::AssetFileMissing(PathBuf::from(&asset.title)));
        };
        let full_path = self.root.join(relative_path);
        if !full_path.is_file() {
            return Err(VaultError::AssetFileMissing(full_path));
        }
        Ok(full_path)
    }

    pub fn resolve_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        let existing = self.get_asset(asset_id)?;
        self.verify_asset_file_path(&existing)
    }

    pub fn resolve_office_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        let existing = self.get_asset(asset_id)?;
        if existing.kind != AssetKind::Office {
            return Err(VaultError::Validation(format!(
                "Asset is not an Office document: {}",
                existing.title
            )));
        }
        self.verify_asset_file_path(&existing)
    }

    pub fn resolve_pdf_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError> {
        let existing = self.get_asset(asset_id)?;
        if existing.kind != AssetKind::Pdf {
            return Err(VaultError::Validation(format!(
                "Asset is not a PDF document: {}",
                existing.title
            )));
        }
        self.verify_asset_file_path(&existing)
    }
}

#[cfg(test)]
mod tests;
