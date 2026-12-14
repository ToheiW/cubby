mod import;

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

pub(crate) use import::detect_mime_and_kind;
pub(super) use import::{move_file_across_dirs, split_filename};
pub use import::{
    CreateFileAssetFromBytesInput, ImportAssetsResult, ImportFileAssetsInput,
    MAX_GENERATED_ASSET_BYTES,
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
mod tests {
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        CreateLessonFromAssetsInput, CreateLessonInput, CreateThemeInput, ListLessonsInput,
    };

    #[test]
    fn deletes_asset_to_trash_and_detects_missing_files_and_refreshes_size() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("DeleteAndMissingVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let a_src = source_dir.join("sheet-a.pdf");
        let b_src = source_dir.join("sheet-b.png");
        fs::write(&a_src, b"aaa").expect("write a");
        fs::write(&b_src, b"bbbb").expect("write b");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Weather".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let imported = import_lesson_files(&mut vault, &lesson.summary.id, &[a_src, b_src])
            .expect("import");
        let asset_a = &imported.assets[0];
        let asset_b = &imported.assets[1];

        // Externally remove asset_a from disk and edit asset_b size on disk
        let path_a = vault.root().join(asset_a.relative_path.as_deref().unwrap());
        let path_b = vault.root().join(asset_b.relative_path.as_deref().unwrap());
        fs::remove_file(&path_a).expect("remove a externally");
        fs::write(&path_b, b"bbbb-edited-size").expect("edit b externally");

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert!(detail.assets[0].is_missing);
        assert!(!detail.assets[1].is_missing);
        assert_eq!(detail.assets[1].size_bytes, 16);

        // Read-only hydration reflects live disk size without mutating SQLite
        let persisted_size: i64 = vault
            .conn()
            .query_row(
                "SELECT size_bytes FROM assets WHERE id = ?1",
                rusqlite::params![asset_b.id],
                |row| row.get(0),
            )
            .expect("persisted size_bytes");
        assert_eq!(persisted_size, asset_b.size_bytes);

        // Resolving missing asset path returns AssetFileMissing
        assert!(matches!(
            vault.resolve_asset_path(&asset_a.id),
            Err(VaultError::AssetFileMissing(_))
        ));
        assert_eq!(
            vault.resolve_asset_path(&asset_b.id).expect("resolve b"),
            path_b
        );

        // Deleting existing asset_b moves Vault file to Trash, cleans empty folder, and removes DB row
        let b_dir = vault.asset_dir(&asset_b.id);
        let (): () = vault.delete_asset(&asset_b.id).expect("delete asset b");
        assert!(!path_b.exists());
        assert!(!b_dir.exists());
        assert_eq!(fake_trash.trashed_paths(), vec![path_b]);

        // Deleting an already-deleted asset returns NotFound
        assert!(matches!(
            vault.delete_asset(&asset_b.id),
            Err(VaultError::NotFound(_))
        ));

        // Deleting already-missing asset_a removes DB row cleanly without crashing
        let (): () = vault.delete_asset(&asset_a.id).expect("delete missing a");
        assert!(vault
            .get_lesson(&lesson.summary.id)
            .expect("get lesson")
            .assets
            .is_empty());
    }

    #[test]
    fn sets_clears_and_falls_back_lesson_cover_and_hydrates_missing_cover_state() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CoverVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");

        let audio_src = source_dir.join("song.mp3");
        let pdf_src = source_dir.join("worksheet.pdf");
        let img_src = source_dir.join("flashcard.png");
        fs::write(&audio_src, b"audio-bytes").expect("write audio");
        fs::write(&pdf_src, b"%PDF-1.4").expect("write pdf");
        fs::write(&img_src, b"png-bytes").expect("write img");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let (lesson_id, pdf_id, img_id) = {
            let mut vault = Vault::create(&vault_root)
                .expect("create vault")
                .with_trash_adapter(fake_trash.clone());
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Cover Lesson".to_string(),
                    theme_ids: vec![],
                })
                .expect("create lesson");

            let imported = import_lesson_files(
                &mut vault,
                &lesson.summary.id,
                &[audio_src, pdf_src, img_src],
            )
            .expect("import");
            let pdf = &imported.assets[1];
            let img = &imported.assets[2];

            // Auto-selected cover should be earliest visual asset (pdf)
            let listed = vault
                .list_lessons(ListLessonsInput::default())
                .expect("list lessons");
            assert_eq!(
                listed[0].cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(pdf.id.as_str())
            );
            assert_eq!(
                listed[0].cover_asset.as_ref().map(|a| a.is_missing),
                Some(false)
            );

            // Explicitly set cover to image
            let updated = vault
                .set_lesson_cover_asset(&lesson.summary.id, Some(&img.id))
                .expect("set cover to img");
            assert_eq!(
                updated.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(img.id.as_str())
            );

            (lesson.summary.id, pdf.id.clone(), img.id.clone())
        };

        // Reopen vault: explicit cover persists
        let mut reopened = Vault::open(&vault_root)
            .expect("reopen")
            .with_trash_adapter(fake_trash.clone());
        let detail = reopened.get_lesson(&lesson_id).expect("get lesson");
        assert_eq!(
            detail.summary.cover_asset_id.as_deref(),
            Some(img_id.as_str())
        );
        assert_eq!(
            detail.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(img_id.as_str())
        );

        // Unlinking explicit cover falls back to pdf AND keeps img file intact in Vault
        let img_path = reopened
            .root()
            .join(reopened.get_asset(&img_id).unwrap().relative_path.unwrap());
        let after_unlink = reopened
            .unlink_asset_from_lesson(&lesson_id, &img_id)
            .expect("unlink cover img");
        assert_eq!(after_unlink.summary.cover_asset_id, None);
        assert_eq!(
            after_unlink
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(pdf_id.as_str())
        );
        assert!(img_path.is_file(), "unlinking must not touch file on disk");
        assert!(fake_trash.trashed_paths().is_empty());
        let still_in_vault = reopened.get_asset(&img_id).expect("img still in vault");
        assert!(still_in_vault.lesson_ids.is_empty());
        assert!(!still_in_vault.is_missing);

        // Externally remove pdf from disk -> cover_asset.is_missing is hydrated to true on both get & list
        let pdf_path = reopened.root().join(
            after_unlink
                .summary
                .cover_asset
                .as_ref()
                .unwrap()
                .relative_path
                .as_deref()
                .unwrap(),
        );
        fs::remove_file(&pdf_path).expect("remove pdf externally");

        let detail_missing = reopened.get_lesson(&lesson_id).expect("get missing");
        assert_eq!(
            detail_missing
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.is_missing),
            Some(true)
        );
        let listed_missing = reopened
            .list_lessons(ListLessonsInput::default())
            .expect("list missing");
        assert_eq!(
            listed_missing[0]
                .cover_asset
                .as_ref()
                .map(|a| a.is_missing),
            Some(true)
        );
    }

    #[test]
    fn vault_bulk_tags_themes_create_lesson_from_assets_and_link_persist_across_reopen() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkWorkflowVault");
        let src_dir = dir.path().join("Downloads");
        fs::create_dir_all(&src_dir).expect("src dir");
        let pdf_src = src_dir.join("bingo.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 bingo").expect("write pdf");

        let (created_lesson_id, existing_lesson_id, pdf_id, text_id, christmas_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let christmas = vault
                .create_theme(CreateThemeInput {
                    name: "Christmas".to_string(),
                    icon: "sparkles".to_string(),
                    color: "rose".to_string(),
                })
                .expect("create christmas");
            let seed_lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Existing Holiday Plan".to_string(),
                    theme_ids: vec![christmas.id.clone()],
                })
                .expect("create seed lesson");

            let imported = import_lesson_files(&mut vault, &seed_lesson.summary.id, &[pdf_src])
                .expect("import pdf");
            let pdf_asset = imported.assets[0].clone();

            let text_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Freeze Dance".to_string(),
                    notes_markdown: "Freeze when bells stop.".to_string(),
                    theme_ids: Some(vec![]),
                    tag_names: vec![],
                    lesson_id: None,
                    group_id: None,
                })
                .expect("create text asset");

            // Bulk add Tags and Themes atomically to both Assets
            let updated = vault
                .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                    asset_ids: vec![pdf_asset.id.clone(), text_asset.id.clone()],
                    tag_names: vec!["Worksheet".to_string(), "Game".to_string()],
                    theme_ids: vec![christmas.id.clone()],
                    ..Default::default()
                })
                .expect("bulk update asset metadata");
            assert_eq!(updated.len(), 2);
            assert!(!updated[0].is_missing);
            assert_eq!(updated[1].theme_ids, vec![christmas.id.clone()]);

            // Create new Lesson from both Assets in [text, pdf] order with shared themes (None)
            let created = vault
                .create_lesson_from_assets(CreateLessonFromAssetsInput {
                    asset_ids: vec![text_asset.id.clone(), pdf_asset.id.clone()],
                    asset_group_ids: vec![],
                    theme_ids: None,
                })
                .expect("create lesson from assets");
            assert_eq!(created.summary.theme_ids, vec![christmas.id.clone()]);
            assert_eq!(
                created.assets.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
                vec![text_asset.id.as_str(), pdf_asset.id.as_str()]
            );
            assert_eq!(
                created.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
                Some(pdf_asset.id.as_str())
            );
            assert!(!created.summary.cover_asset.as_ref().unwrap().is_missing);

            // Link both Assets to seed_lesson idempotently (pdf_asset is already linked!)
            let linked = vault
                .link_assets_to_lesson(
                    &seed_lesson.summary.id,
                    &[pdf_asset.id.clone(), text_asset.id.clone()],
                )
                .expect("link to existing lesson");
            assert_eq!(linked.assets.len(), 2);

            (
                created.summary.id,
                seed_lesson.summary.id,
                pdf_asset.id,
                text_asset.id,
                christmas.id,
            )
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let created_detail = reopened.get_lesson(&created_lesson_id).expect("get created");
        assert_eq!(created_detail.summary.theme_ids, vec![christmas_id]);
        assert_eq!(
            created_detail
                .assets
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            vec![text_id.as_str(), pdf_id.as_str()]
        );
        assert_eq!(
            created_detail
                .summary
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Game", "Worksheet"]
        );

        let existing_detail = reopened
            .get_lesson(&existing_lesson_id)
            .expect("get existing");
        assert_eq!(existing_detail.assets.len(), 2);
    }

    #[test]
    fn links_existing_assets_to_another_lesson_hydrates_disk_state_and_updates_bundle_estimate() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LinkVault");
        let source_dir = dir.path().join("Downloads");
        fs::create_dir_all(&source_dir).expect("source dir");

        let pdf_src = source_dir.join("bingo.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 bingo-bytes-1234567890").expect("write pdf");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson A".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Lesson B".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        let imported = import_lesson_files(&mut vault, &lesson_a.summary.id, &[pdf_src])
            .expect("import to lesson a");
        let pdf = &imported.assets[0];

        let before_estimate = vault
            .estimate_bundle_size(&[lesson_b.summary.id.clone()])
            .expect("before estimate");
        assert_eq!(before_estimate.asset_count, 0);

        let updated_b = vault
            .link_assets_to_lesson(&lesson_b.summary.id, &[pdf.id.clone()])
            .expect("link existing pdf to lesson b");
        assert_eq!(updated_b.assets.len(), 1);
        assert_eq!(updated_b.assets[0].id, pdf.id);
        assert!(!updated_b.assets[0].is_missing);
        assert_eq!(
            updated_b.summary.cover_asset.as_ref().map(|a| a.id.as_str()),
            Some(pdf.id.as_str())
        );

        let after_estimate = vault
            .estimate_bundle_size(&[lesson_b.summary.id.clone()])
            .expect("after estimate");
        assert_eq!(after_estimate.asset_count, 1);
        assert!(after_estimate.total_bytes > before_estimate.total_bytes);
    }

    #[test]
    fn creates_text_assets_standalone_and_inside_lesson_with_theme_snapshot_and_tags() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("TextAssetVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music");

        // Blank title rejected
        let blank_err = vault.create_text_asset(CreateTextAssetInput {
            title: "   ".to_string(),
            notes_markdown: "Some notes".to_string(),
            theme_ids: Some(vec![]),
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        });
        assert!(matches!(blank_err, Err(VaultError::Validation(_))));

        // Standalone text Asset with Theme and Tags
        let standalone = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Christmas Freeze Dance".to_string(),
                notes_markdown: "Play jingle bells.\n\n- Freeze when music stops!".to_string(),
                theme_ids: Some(vec![christmas.id.clone()]),
                tag_names: vec![
                    "Game".to_string(),
                    "  Movement  ".to_string(),
                    "game".to_string(),
                ],
                lesson_id: None,
                group_id: None,
            })
            .expect("create standalone text asset");

        assert_eq!(standalone.kind, AssetKind::Text);
        assert_eq!(standalone.title, "Christmas Freeze Dance");
        assert_eq!(
            standalone.notes_markdown,
            "Play jingle bells.\n\n- Freeze when music stops!"
        );
        assert_eq!(standalone.filename, None);
        assert_eq!(standalone.relative_path, None);
        assert_eq!(standalone.mime_type, "text/markdown");
        assert_eq!(standalone.size_bytes, 0);
        assert!(!standalone.is_missing);
        assert_eq!(standalone.theme_ids, vec![christmas.id.clone()]);
        assert!(standalone.lesson_ids.is_empty());
        assert_eq!(
            standalone.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Game", "Movement"]
        );

        // Text Asset created inside a Lesson snapshots the Lesson's Themes when theme_ids is None
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Holiday Rhythm".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");

        let linked_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Sleigh Bell Echo".to_string(),
                notes_markdown: "Teacher shakes rhythm; class echoes.".to_string(),
                theme_ids: None,
                tag_names: vec!["GAME".to_string(), "Warmup".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("create lesson text asset");

        assert_eq!(linked_text.theme_ids, vec![christmas.id.clone()]);
        assert_eq!(linked_text.lesson_ids, vec![lesson.summary.id.clone()]);
        assert_eq!(
            linked_text.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["Game", "Warmup"]
        );

        // Explicit theme_ids inside a Lesson respects user removal of pre-populated Lesson Themes
        let explicit_empty = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Theme-Free Rhythm".to_string(),
                notes_markdown: "Clap on beats 1 and 3.".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
            })
            .expect("create explicit-empty-themes text asset");
        assert!(explicit_empty.theme_ids.is_empty());
        assert_eq!(explicit_empty.lesson_ids, vec![lesson.summary.id.clone()]);

        // Changing Lesson Themes later does NOT change the snapshotted Asset Themes
        vault
            .set_lesson_themes(&lesson.summary.id, &[music.id.clone()])
            .expect("change lesson themes");
        let refreshed = vault.get_asset(&linked_text.id).expect("get asset");
        assert_eq!(refreshed.theme_ids, vec![christmas.id]);

        let detail = vault.get_lesson(&lesson.summary.id).expect("get lesson");
        assert_eq!(detail.assets.len(), 2);
        assert_eq!(detail.assets[0].id, linked_text.id);
        assert_eq!(detail.assets[1].id, explicit_empty.id);
    }

    #[test]
    fn updates_asset_title_notes_and_themes_without_renaming_disk_file() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("UpdateAssetVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("scan_04_final_v2.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 craft template").expect("write pdf");

        let (file_asset_id, text_asset_id, music_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let christmas = vault
                .create_theme(CreateThemeInput {
                    name: "Christmas".to_string(),
                    icon: "sparkles".to_string(),
                    color: "rose".to_string(),
                })
                .expect("create christmas");
            let music = vault
                .create_theme(CreateThemeInput {
                    name: "Music".to_string(),
                    icon: "music".to_string(),
                    color: "violet".to_string(),
                })
                .expect("create music");
            let lesson = vault
                .create_lesson(CreateLessonInput {
                    title: "Paper Tree".to_string(),
                    theme_ids: vec![christmas.id.clone()],
                })
                .expect("create lesson");

            let imported = import_lesson_files(&mut vault, &lesson.summary.id, &[pdf_src])
                .expect("import pdf");
            let file_asset = &imported.assets[0];
            let original_disk_path = vault
                .root()
                .join(file_asset.relative_path.as_deref().unwrap());

            // Update display title and notes on file Asset
            let updated_file = vault
                .update_asset(UpdateAssetInput {
                    id: file_asset.id.clone(),
                    title: Some("Folded Paper Tree Template".to_string()),
                    notes_markdown: Some("Print on **green** cardstock and pre-fold.".to_string()),
                })
                .expect("update file asset");

            assert_eq!(updated_file.title, "Folded Paper Tree Template");
            assert_eq!(
                updated_file.notes_markdown,
                "Print on **green** cardstock and pre-fold."
            );
            assert_eq!(
                updated_file.filename.as_deref(),
                Some("scan_04_final_v2.pdf")
            );
            assert_eq!(
                updated_file.relative_path, file_asset.relative_path,
                "disk path must never change when editing display title"
            );
            assert!(original_disk_path.is_file());

            // Blank title must fail validation
            let blank_err = vault.update_asset(UpdateAssetInput {
                id: file_asset.id.clone(),
                title: Some("   ".to_string()),
                notes_markdown: None,
            });
            assert!(matches!(blank_err, Err(VaultError::Validation(_))));

            // Update Themes on file Asset to Music only
            let rethemed = vault
                .set_asset_themes(&file_asset.id, &[music.id.clone()])
                .expect("set asset themes");
            assert_eq!(rethemed.theme_ids, vec![music.id.clone()]);

            // Create text Asset and clear its Themes -> lands in Unassigned
            let text_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Snowball Toss".to_string(),
                    notes_markdown: "Use crumpled paper.".to_string(),
                    theme_ids: Some(vec![christmas.id.clone()]),
                    tag_names: vec![],
                    lesson_id: None,
                    group_id: None,
                })
                .expect("create text asset");
            let updated_text = vault
                .update_asset(UpdateAssetInput {
                    id: text_asset.id.clone(),
                    title: Some("Indoor Snowball Toss".to_string()),
                    notes_markdown: Some("Use soft **cotton balls**.".to_string()),
                })
                .expect("update text asset");
            assert_eq!(updated_text.title, "Indoor Snowball Toss");
            assert_eq!(updated_text.notes_markdown, "Use soft **cotton balls**.");

            let unassigned_text = vault
                .set_asset_themes(&text_asset.id, &[])
                .expect("clear themes");
            assert!(unassigned_text.theme_ids.is_empty());

            (file_asset.id.clone(), text_asset.id, music.id)
        };

        let reopened = Vault::open(&vault_root).expect("reopen vault");
        let fetched_file = reopened.get_asset(&file_asset_id).expect("get file");
        assert_eq!(fetched_file.title, "Folded Paper Tree Template");
        assert_eq!(
            fetched_file.notes_markdown,
            "Print on **green** cardstock and pre-fold."
        );
        assert_eq!(
            fetched_file.filename.as_deref(),
            Some("scan_04_final_v2.pdf")
        );
        assert_eq!(fetched_file.theme_ids, vec![music_id]);

        let unassigned = reopened
            .list_assets(ListAssetsInput {
                filter: NavSelection::Unassigned,
                ..Default::default()
            })
            .expect("list unassigned");
        assert_eq!(unassigned.len(), 1);
        assert_eq!(unassigned[0].id, text_asset_id);
    }

    #[test]
    fn manages_asset_tags_lists_asset_lessons_and_deletes_shared_and_text_assets_cleanly() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("AssetTagsAndDeleteVault");
        let source_dir = dir.path().join("Desktop");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("bingo.pdf");
        let img_src = source_dir.join("cover.png");
        fs::write(&pdf_src, b"%PDF-1.4 bingo").expect("write pdf");
        fs::write(&img_src, b"png-bytes").expect("write png");

        let fake_trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(fake_trash.clone());

        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Class".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson a");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Afternoon Class".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson b");

        // Attach "SharedTag" to lesson_a
        vault
            .attach_tag_to_lesson(&lesson_a.summary.id, "SharedTag")
            .expect("attach shared tag to lesson");

        // Import pdf and img into lesson_a, and link img to lesson_b as well
        let imported = import_lesson_files(&mut vault, &lesson_a.summary.id, &[pdf_src, img_src])
            .expect("import");
        let pdf_id = imported.assets[0].id.clone();
        let img_id = imported.assets[1].id.clone();
        let img_path = vault
            .root()
            .join(imported.assets[1].relative_path.as_deref().unwrap());
        let img_dir = vault.asset_dir(&img_id);

        // Link img to lesson_b
        vault
            .link_assets_to_lesson(&lesson_b.summary.id, &[img_id.clone()])
            .expect("link img to lesson b");

        // Set img as explicit cover on lesson_a
        vault
            .set_lesson_cover_asset(&lesson_a.summary.id, Some(&img_id))
            .expect("set explicit cover");

        // Attach shared tag (case-insensitive) + asset-only tag to img
        let tagged = vault
            .attach_tag_to_asset(&img_id, "sharedtag")
            .expect("attach shared tag");
        assert_eq!(tagged.tags.len(), 1);
        assert_eq!(tagged.tags[0].name, "SharedTag");

        let tagged2 = vault
            .attach_tag_to_asset(&img_id, "AssetOnlyTag")
            .expect("attach asset only tag");
        let asset_only_tag_id = tagged2
            .tags
            .iter()
            .find(|t| t.name == "AssetOnlyTag")
            .expect("asset only tag")
            .id
            .clone();

        // Detach AssetOnlyTag -> immediately pruned because zero Lessons and zero Assets use it
        let after_detach = vault
            .detach_tag_from_asset(&img_id, &asset_only_tag_id)
            .expect("detach asset only tag");
        assert_eq!(after_detach.tags.len(), 1);
        assert_eq!(
            vault
                .list_tags()
                .expect("tags")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );

        // Re-attach an asset-only tag to verify delete_asset also prunes orphaned tags
        vault
            .attach_tag_to_asset(&img_id, "PruneOnDelete")
            .expect("attach prune tag");

        // list_asset_lessons returns both Morning Class and Afternoon Class
        let used_in = vault
            .list_asset_lessons(&img_id)
            .expect("list asset lessons");
        assert_eq!(used_in.len(), 2);
        let used_ids: Vec<&str> = used_in.iter().map(|l| l.id.as_str()).collect();
        assert!(used_ids.contains(&lesson_a.summary.id.as_str()));
        assert!(used_ids.contains(&lesson_b.summary.id.as_str()));

        // Delete img -> trashes file, removes empty asset dir, falls back lesson_a cover to pdf,
        // unlinks from lesson_b, prunes PruneOnDelete while keeping SharedTag
        vault.delete_asset(&img_id).expect("delete img");
        assert!(!img_path.exists());
        assert!(!img_dir.exists());
        assert_eq!(fake_trash.trashed_paths(), vec![img_path]);

        let refreshed_a = vault.get_lesson(&lesson_a.summary.id).expect("get a");
        assert_eq!(refreshed_a.summary.cover_asset_id, None);
        assert_eq!(
            refreshed_a
                .summary
                .cover_asset
                .as_ref()
                .map(|a| a.id.as_str()),
            Some(pdf_id.as_str())
        );
        assert_eq!(refreshed_a.assets.len(), 1);

        let refreshed_b = vault.get_lesson(&lesson_b.summary.id).expect("get b");
        assert!(refreshed_b.assets.is_empty());

        assert_eq!(
            vault
                .list_tags()
                .expect("tags after delete")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );

        // Create and delete a Text Asset -> never calls Trash, unlinks from Lesson, prunes orphan tag
        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Game".to_string(),
                notes_markdown: "Freeze!".to_string(),
                theme_ids: None,
                tag_names: vec!["TextOnlyTag".to_string()],
                lesson_id: Some(lesson_b.summary.id.clone()),
                group_id: None,
            })
            .expect("create text asset");
        let trash_count_before = fake_trash.trashed_paths().len();
        vault.delete_asset(&text_asset.id).expect("delete text asset");
        assert_eq!(fake_trash.trashed_paths().len(), trash_count_before);
        assert!(vault.get_asset(&text_asset.id).is_err());
        assert!(vault
            .get_lesson(&lesson_b.summary.id)
            .expect("get b after text delete")
            .assets
            .is_empty());
        assert_eq!(
            vault
                .list_tags()
                .expect("tags after text delete")
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["SharedTag"]
        );
    }

    #[test]
    fn vault_bulk_update_asset_metadata_hydrates_disk_state_rolls_back_and_persists_across_reopen()
    {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkMetadataVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");

        let present_src = source_dir.join("present.pdf");
        let deleted_src = source_dir.join("missing.png");
        fs::write(&present_src, b"pdf-content").expect("write present");
        fs::write(&deleted_src, b"png-content").expect("write missing");

        let (present_id, missing_id, text_id, theme_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let theme = vault
                .create_theme(CreateThemeInput {
                    name: "Winter".to_string(),
                    icon: "snowflake".to_string(),
                    color: "sky".to_string(),
                })
                .expect("create theme");

            let imported = vault
                .import_file_assets(ImportFileAssetsInput {
                    source_paths: vec![
                        present_src.to_string_lossy().into_owned(),
                        deleted_src.to_string_lossy().into_owned(),
                    ],
                    theme_ids: vec![],
                    tag_names: vec![],
                    lesson_id: None,
                    group_id: None,
                    move_originals: false,
                })
                .expect("import files");
            let present = imported.assets[0].clone();
            let missing = imported.assets[1].clone();
            let text_asset = vault
                .create_text_asset(CreateTextAssetInput {
                    title: "Snowman Game".to_string(),
                    notes_markdown: "Build a snowman".to_string(),
                    theme_ids: None,
                    tag_names: vec![],
                    lesson_id: None,
                    group_id: None,
                })
                .expect("create text asset");

            // Externally remove one file before bulk metadata update to verify disk hydration
            fs::remove_file(
                vault
                    .root()
                    .join(missing.relative_path.as_deref().expect("relative path")),
            )
            .expect("unlink missing asset");

            // Invalid theme rolls back completely (zero partial tags/themes)
            let err = vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![present.id.clone(), missing.id.clone()],
                tag_names: vec!["RolledBack".to_string()],
                theme_ids: vec![theme.id.clone(), "nonexistent-theme".to_string()],
                ..Default::default()
            });
            assert!(matches!(err, Err(VaultError::NotFound(_))));
            assert!(vault.list_tags().expect("tags").is_empty());

            // Valid atomic update applies Tags + Themes and returns disk-hydrated Assets
            let updated = vault
                .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                    asset_ids: vec![present.id.clone(), missing.id.clone(), text_asset.id.clone()],
                    tag_names: vec![
                        "Holiday".to_string(),
                        "  holiday ".to_string(),
                        "Craft".to_string(),
                    ],
                    theme_ids: vec![theme.id.clone()],
                    ..Default::default()
                })
                .expect("bulk update");
            assert_eq!(updated.len(), 3);
            assert!(!updated[0].is_missing);
            assert!(updated[1].is_missing);
            assert!(!updated[2].is_missing);
            for asset in &updated {
                assert_eq!(asset.theme_ids, vec![theme.id.clone()]);
                assert_eq!(
                    asset.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                    vec!["Craft", "Holiday"]
                );
            }

            (present.id, missing.id, text_asset.id, theme.id)
        };

        // Reopen Vault from disk and verify persistence + hydration
        let reopened = Vault::open(&vault_root).expect("reopen vault");
        for (asset_id, expect_missing) in [
            (&present_id, false),
            (&missing_id, true),
            (&text_id, false),
        ] {
            let asset = reopened.get_asset(asset_id).expect("get asset");
            assert_eq!(asset.is_missing, expect_missing);
            assert_eq!(asset.theme_ids, vec![theme_id.clone()]);
            assert_eq!(
                asset.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                vec!["Craft", "Holiday"]
            );
        }
    }

    #[test]
    fn asset_kind_round_trips_lowercase_json_parses_strictly_and_identifies_visual_kinds() {
        let cases = [
            (AssetKind::Image, "image", true),
            (AssetKind::Pdf, "pdf", true),
            (AssetKind::Office, "office", true),
            (AssetKind::Audio, "audio", false),
            (AssetKind::Text, "text", false),
            (AssetKind::Other, "other", false),
        ];

        assert_eq!(AssetFilterKind::Office.as_asset_kind(), Some(AssetKind::Office));
        assert_eq!(
            serde_json::to_value(AssetFilterKind::Office).expect("serialize filter"),
            serde_json::Value::String("office".to_string())
        );

        for (kind, wire, visual) in cases {
            assert_eq!(kind.as_str(), wire);
            assert_eq!(kind.to_string(), wire);
            assert_eq!(kind.is_visual(), visual);
            assert_eq!(AssetKind::from_str(wire).expect("from_str"), kind);
            assert_eq!(
                serde_json::to_value(kind).expect("serialize"),
                serde_json::Value::String(wire.to_string())
            );
            let parsed: AssetKind =
                serde_json::from_str(&format!("\"{wire}\"")).expect("deserialize");
            assert_eq!(parsed, kind);
        }

        assert!(matches!(
            AssetKind::from_str("video"),
            Err(VaultError::Validation(_))
        ));
        assert!(serde_json::from_str::<AssetKind>("\"video\"").is_err());
        assert!(serde_json::from_str::<AssetKind>("\"PDF\"").is_err());

        // Verify Asset DTO serializes kind as a lowercase string identically on wire
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("KindJsonVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("sheet.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 sheet").expect("write pdf");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import pdf");
        let serialized = serde_json::to_value(&imported.assets[0]).expect("serialize asset");
        assert_eq!(serialized["kind"], serde_json::json!("pdf"));
    }

    #[test]
    fn rejects_invalid_asset_inputs_and_missing_lesson_fk() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("InvalidAssetVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Music".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let blank_name = vault.insert_asset(CreateAssetInput {
            id: None,
            title: "a.pdf".to_string(),
            notes_markdown: String::new(),
            filename: Some("   ".to_string()),
            relative_path: Some("assets/x/a.pdf".to_string()),
            mime_type: "application/pdf".to_string(),
            kind: AssetKind::Pdf,
            size_bytes: 10,
            content_sha256: None,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(lesson.summary.id.clone()),
            group_id: None,
        });
        assert!(matches!(blank_name, Err(VaultError::Validation(_))));

        let text_with_file = vault.insert_asset(CreateAssetInput {
            id: None,
            title: "Note".to_string(),
            notes_markdown: String::new(),
            filename: Some("note.md".to_string()),
            relative_path: None,
            mime_type: "text/markdown".to_string(),
            kind: AssetKind::Text,
            size_bytes: 0,
            content_sha256: None,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        });
        assert!(matches!(text_with_file, Err(VaultError::Validation(_))));

        let missing_lesson = vault.insert_asset(CreateAssetInput {
            id: None,
            title: "song.mp3".to_string(),
            notes_markdown: String::new(),
            filename: Some("song.mp3".to_string()),
            relative_path: Some("assets/x/song.mp3".to_string()),
            mime_type: "audio/mpeg".to_string(),
            kind: AssetKind::Audio,
            size_bytes: 10,
            content_sha256: None,
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some("nonexistent-lesson".to_string()),
            group_id: None,
        });
        assert!(matches!(missing_lesson, Err(VaultError::Sqlite(_))));
    }

    #[test]
    fn lists_scoped_asset_tags_for_all_unassigned_and_theme_scopes() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("ScopedAssetTagsVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");
        let tree_src = source_dir.join("tree.pdf");
        let rain_src = source_dir.join("rain.mp3");
        fs::write(&tree_src, b"%PDF-1.4 tree").expect("write tree");
        fs::write(&rain_src, b"id3 rain").expect("write rain");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");

        // Lesson-only tag should NOT appear in scoped asset tags
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Holiday Circle".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "LessonOnly")
            .expect("attach lesson-only tag");

        vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![tree_src.to_string_lossy().into_owned()],
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec!["Worksheet".to_string(), "craft".to_string()],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import xmas pdf");
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze when music stops".to_string(),
                theme_ids: Some(vec![christmas.id.clone()]),
                tag_names: vec!["Game".to_string(), "craft".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create xmas text");
        vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![rain_src.to_string_lossy().into_owned()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec!["Song".to_string()],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import weather audio");
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Loose Idea".to_string(),
                notes_markdown: "Quick warm-up".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec!["Draft".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create unassigned text");

        // All scope: all 5 asset tags, deduplicated, sorted case-insensitively, excluding LessonOnly
        let all_tags = vault
            .list_scoped_asset_tags(NavSelection::All)
            .expect("scoped all tags");
        assert_eq!(
            all_tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["craft", "Draft", "Game", "Song", "Worksheet"]
        );

        // Theme(Christmas): only craft, Game, Worksheet (deduplicated)
        let xmas_tags = vault
            .list_scoped_asset_tags(NavSelection::Theme {
                theme_id: christmas.id.clone(),
            })
            .expect("scoped xmas tags");
        assert_eq!(
            xmas_tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            vec!["craft", "Game", "Worksheet"]
        );

        // Unassigned scope: only Draft
        let unassigned_tags = vault
            .list_scoped_asset_tags(NavSelection::Unassigned)
            .expect("scoped unassigned tags");
        assert_eq!(
            unassigned_tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Draft"]
        );
    }

    #[test]
    fn filters_assets_by_multi_tag_and_kind_unused_scope_and_escaped_like_search() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("FilterAssetsVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("scan_04_final.pdf");
        let img_src = source_dir.join("snow_01.png");
        fs::write(&pdf_src, b"%PDF-1.4 tree").expect("write pdf");
        fs::write(&img_src, b"png-snow").expect("write img");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Christmas Week".to_string(),
                theme_ids: vec![christmas.id.clone()],
            })
            .expect("create lesson");

        // Linked PDF in Christmas with Craft + Preschool
        let pdf_linked = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec!["Craft".to_string(), "Preschool".to_string()],
                lesson_id: Some(lesson.summary.id.clone()),
                group_id: None,
                move_originals: false,
            })
            .expect("import pdf_linked")
            .assets
            .remove(0);
        let pdf_linked = vault
            .update_asset(UpdateAssetInput {
                id: pdf_linked.id,
                title: Some("100% Paper Tree".to_string()),
                notes_markdown: Some("Fold along the dotted line.".to_string()),
            })
            .expect("update pdf_linked");

        // Standalone (unused) text Asset in Christmas with Craft + Game_Indoor
        let text_unused = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Christmas Freeze Dance".to_string(),
                notes_markdown: "Play jingle bells; kids freeze on pause\\stop.".to_string(),
                theme_ids: Some(vec![christmas.id.clone()]),
                tag_names: vec!["Craft".to_string(), "Game_Indoor".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create text_unused");

        // Standalone (unused) image in Weather with Preschool only
        let img_weather = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![img_src.to_string_lossy().into_owned()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec!["Preschool".to_string()],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import img_weather")
            .assets
            .remove(0);
        let _img_weather = vault
            .update_asset(UpdateAssetInput {
                id: img_weather.id,
                title: Some("Snowflake Photo".to_string()),
                notes_markdown: Some("Print on glossy cardstock.".to_string()),
            })
            .expect("update img_weather");

        let tags = vault.list_tags().expect("list tags");
        let craft_id = tags
            .iter()
            .find(|t| t.name == "Craft")
            .expect("craft tag")
            .id
            .clone();
        let preschool_id = tags
            .iter()
            .find(|t| t.name == "Preschool")
            .expect("preschool tag")
            .id
            .clone();

        // Single tag Craft -> pdf_linked and text_unused
        let craft_assets = vault
            .list_assets(ListAssetsInput {
                tag_ids: vec![craft_id.clone()],
                ..Default::default()
            })
            .expect("craft assets");
        assert_eq!(craft_assets.len(), 2);

        // Multi-tag AND: Craft + Preschool -> ONLY pdf_linked
        let craft_and_preschool = vault
            .list_assets(ListAssetsInput {
                tag_ids: vec![craft_id, preschool_id],
                ..Default::default()
            })
            .expect("craft and preschool");
        assert_eq!(craft_and_preschool.len(), 1);
        assert_eq!(craft_and_preschool[0].id, pdf_linked.id);
        assert!(!craft_and_preschool[0].is_missing);

        // Kind filter: text -> ONLY text_unused
        let text_only = vault
            .list_assets(ListAssetsInput {
                kind: Some(AssetFilterKind::Text),
                ..Default::default()
            })
            .expect("text only");
        assert_eq!(text_only.len(), 1);
        assert_eq!(text_only[0].id, text_unused.id);

        // Unused only in Christmas -> ONLY text_unused (excludes pdf_linked)
        let xmas_unused = vault
            .list_assets(ListAssetsInput {
                filter: NavSelection::Theme {
                    theme_id: christmas.id.clone(),
                },
                unused_only: true,
                ..Default::default()
            })
            .expect("xmas unused");
        assert_eq!(xmas_unused.len(), 1);
        assert_eq!(xmas_unused[0].id, text_unused.id);

        // Escaped LIKE search across title (literal '%'), filename (literal '_'), notes (literal '\'), and Tag name
        let by_title_percent = vault
            .list_assets(ListAssetsInput {
                search_query: Some("100%".to_string()),
                ..Default::default()
            })
            .expect("search 100%");
        assert_eq!(by_title_percent.len(), 1);
        assert_eq!(by_title_percent[0].id, pdf_linked.id);

        let by_filename_underscore = vault
            .list_assets(ListAssetsInput {
                search_query: Some("scan_04".to_string()),
                ..Default::default()
            })
            .expect("search scan_04");
        assert_eq!(by_filename_underscore.len(), 1);
        assert_eq!(by_filename_underscore[0].id, pdf_linked.id);

        let by_notes_backslash = vault
            .list_assets(ListAssetsInput {
                search_query: Some("pause\\stop".to_string()),
                ..Default::default()
            })
            .expect("search pause\\stop");
        assert_eq!(by_notes_backslash.len(), 1);
        assert_eq!(by_notes_backslash[0].id, text_unused.id);

        let by_tag_name = vault
            .list_assets(ListAssetsInput {
                search_query: Some("game_indoor".to_string()),
                ..Default::default()
            })
            .expect("search tag game_indoor");
        assert_eq!(by_tag_name.len(), 1);
        assert_eq!(by_tag_name[0].id, text_unused.id);

        // Literal '_' should NOT act as a wildcard matching 'snowX01'
        let no_wildcard_match = vault
            .list_assets(ListAssetsInput {
                search_query: Some("snowX01".to_string()),
                ..Default::default()
            })
            .expect("no wildcard match");
        assert!(no_wildcard_match.is_empty());
    }

    #[test]
    fn links_assets_to_lesson_idempotently_in_order_and_sets_cover_when_none() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LinkOrderVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("sheet.pdf");
        let img_src = source_dir.join("photo.png");
        fs::write(&pdf_src, b"%PDF-1.4 sheet").expect("write pdf");
        fs::write(&img_src, b"png-photo").expect("write img");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Holiday Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");

        let text_game = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze!".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create text");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    pdf_src.to_string_lossy().into_owned(),
                    img_src.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .expect("import files");
        let pdf_sheet = &imported.assets[0];
        let img_photo = &imported.assets[1];

        // Missing Lesson or missing Asset returns NotFound
        assert!(matches!(
            vault.link_assets_to_lesson("nonexistent-lesson", &[text_game.id.clone()]),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.link_assets_to_lesson(&lesson.summary.id, &["nonexistent-asset".to_string()]),
            Err(VaultError::NotFound(_))
        ));

        // Link text_game first -> no visual cover yet
        let step1 = vault
            .link_assets_to_lesson(&lesson.summary.id, &[text_game.id.clone()])
            .expect("link text");
        assert_eq!(step1.assets.len(), 1);
        assert_eq!(step1.summary.cover_asset_id, None);
        assert_eq!(step1.summary.cover_asset, None);

        // Link [text_game (already linked), pdf_sheet, pdf_sheet (dup in slice), img_photo]
        // -> idempotent, deduped, preserves existing order, sets cover to pdf_sheet
        let step2 = vault
            .link_assets_to_lesson(
                &lesson.summary.id,
                &[
                    text_game.id.clone(),
                    pdf_sheet.id.clone(),
                    pdf_sheet.id.clone(),
                    img_photo.id.clone(),
                ],
            )
            .expect("link mixed with duplicates");
        assert_eq!(
            step2.assets.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec![
                text_game.id.as_str(),
                pdf_sheet.id.as_str(),
                img_photo.id.as_str()
            ]
        );
        assert_eq!(
            step2.summary.cover_asset_id.as_deref(),
            Some(pdf_sheet.id.as_str())
        );

        // Re-linking img_photo does not duplicate or overwrite existing cover
        let step3 = vault
            .link_assets_to_lesson(&lesson.summary.id, &[img_photo.id.clone()])
            .expect("relink img");
        assert_eq!(step3.assets.len(), 3);
        assert_eq!(
            step3.summary.cover_asset_id.as_deref(),
            Some(pdf_sheet.id.as_str())
        );
    }

    #[test]
    fn bulk_update_asset_metadata_commits_tags_and_themes_idempotently_with_deduplication() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkDedupVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("tree.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 tree").expect("write pdf");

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

        let a1 = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                theme_ids: vec![christmas.id.clone()],
                tag_names: vec!["Craft".to_string()],
                lesson_id: None,
                group_id: None,
                move_originals: false,
            })
            .expect("import a1")
            .assets
            .remove(0);
        let a2 = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: "Freeze!".to_string(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create a2");

        // Apply both Tags (case-variant of existing "Craft", duplicate "Holiday"/"holiday", whitespace)
        // and Themes (duplicate christmas + winter, with a1 already linked to christmas) in one call
        let updated = vault
            .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![a1.id.clone(), a2.id.clone(), a1.id.clone()],
                tag_names: vec![
                    "  craft ".to_string(),
                    "Holiday".to_string(),
                    "holiday".to_string(),
                    "   ".to_string(),
                ],
                theme_ids: vec![christmas.id.clone(), winter.id.clone(), christmas.id.clone()],
                ..Default::default()
            })
            .expect("bulk update both tags and themes");

        assert_eq!(updated.len(), 2);
        assert_eq!(updated[0].id, a1.id);
        assert_eq!(updated[1].id, a2.id);

        for asset in &updated {
            assert_eq!(
                asset.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                vec!["Craft", "Holiday"]
            );
            assert_eq!(
                asset.theme_ids,
                vec![christmas.id.clone(), winter.id.clone()]
            );
        }
        assert_eq!(vault.list_tags().expect("tags").len(), 2);

        let themes = vault.list_themes().expect("themes");
        assert_eq!(themes[0].asset_count, 2);
        assert_eq!(themes[1].asset_count, 2);

        // Tags-only update succeeds
        let tags_only = vault
            .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![a2.id.clone()],
                tag_names: vec!["Games".to_string()],
                theme_ids: vec![],
                ..Default::default()
            })
            .expect("tags-only bulk update");
        assert_eq!(
            tags_only[0]
                .tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Craft", "Games", "Holiday"]
        );

        // Themes-only update succeeds
        let spring = vault
            .create_theme(CreateThemeInput {
                name: "Spring".to_string(),
                icon: "leaf".to_string(),
                color: "emerald".to_string(),
            })
            .expect("create spring");
        let themes_only = vault
            .bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![a1.id.clone()],
                tag_names: vec![],
                theme_ids: vec![spring.id.clone()],
                ..Default::default()
            })
            .expect("themes-only bulk update");
        assert_eq!(
            themes_only[0].theme_ids,
            vec![christmas.id.clone(), winter.id.clone(), spring.id.clone()]
        );
    }

    #[test]
    fn bulk_update_asset_metadata_rejects_empty_payloads() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkValidationVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create theme");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Freeze Dance".to_string(),
                notes_markdown: String::new(),
                theme_ids: Some(vec![]),
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("create asset");

        // Empty asset_ids and asset_group_ids
        assert!(matches!(
            vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![],
                tag_names: vec!["Songs".to_string()],
                theme_ids: vec![theme.id.clone()],
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Neither Tags nor Themes
        assert!(matches!(
            vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![asset.id.clone()],
                tag_names: vec![],
                theme_ids: vec![],
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Whitespace-only Tag names and no Themes
        assert!(matches!(
            vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![asset.id.clone()],
                tag_names: vec!["   ".to_string(), "\t".to_string()],
                theme_ids: vec![],
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Blank-only Theme IDs and no Tags -> Validation (not NotFound)
        assert!(matches!(
            vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![asset.id.clone()],
                tag_names: vec![],
                theme_ids: vec!["   ".to_string()],
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Blank-only Tags and blank-only Theme IDs -> Validation
        assert!(matches!(
            vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
                asset_ids: vec![asset.id.clone()],
                tag_names: vec!["  ".to_string()],
                theme_ids: vec!["   ".to_string(), "\t".to_string()],
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
    }

    #[test]
    fn bulk_update_asset_metadata_rolls_back_atomically_on_invalid_asset_theme_or_mid_tx_error() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("BulkRollbackVault");
        let source_dir = dir.path().join("Sources");
        fs::create_dir_all(&source_dir).expect("source dir");
        let pdf_src = source_dir.join("tree.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 tree").expect("write pdf");

        let mut vault = Vault::create(&vault_root).expect("create vault");
        let christmas = vault
            .create_theme(CreateThemeInput {
                name: "Christmas".to_string(),
                icon: "sparkles".to_string(),
                color: "rose".to_string(),
            })
            .expect("create christmas");
        let asset = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import asset")
            .assets
            .remove(0);

        let original_updated_at = asset.updated_at.clone();

        // 1. Invalid Theme ID alongside a valid Theme ID and a brand-new Tag -> NotFound + zero partial writes
        let bad_theme_err = vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
            asset_ids: vec![asset.id.clone()],
            tag_names: vec!["NeverCommittedTag".to_string()],
            theme_ids: vec![christmas.id.clone(), "missing-theme".to_string()],
            ..Default::default()
        });
        assert!(matches!(bad_theme_err, Err(VaultError::NotFound(_))));
        assert!(vault.list_tags().expect("tags").is_empty());
        let after_bad_theme = vault.get_asset(&asset.id).expect("get asset");
        assert!(after_bad_theme.tags.is_empty());
        assert!(after_bad_theme.theme_ids.is_empty());
        assert_eq!(after_bad_theme.updated_at, original_updated_at);

        // 2. Invalid Asset ID (second in list) alongside valid Asset, valid Theme, and brand-new Tag -> NotFound + zero partial writes
        let bad_asset_err = vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
            asset_ids: vec![asset.id.clone(), "missing-asset".to_string()],
            tag_names: vec!["NeverCommittedTag2".to_string()],
            theme_ids: vec![christmas.id.clone()],
            ..Default::default()
        });
        assert!(matches!(bad_asset_err, Err(VaultError::NotFound(_))));
        assert!(vault.list_tags().expect("tags").is_empty());
        let after_bad_asset = vault.get_asset(&asset.id).expect("get asset");
        assert!(after_bad_asset.tags.is_empty());
        assert!(after_bad_asset.theme_ids.is_empty());
        assert_eq!(after_bad_asset.updated_at, original_updated_at);

        // 3. Mid-transaction SQLite failure on asset_themes AFTER tags and asset_tags were written
        //    proves both Tag upsert/attach and Theme attach share one atomic SQLite transaction
        vault
            .conn()
            .execute(
                "CREATE TRIGGER fail_asset_theme_insert
                 BEFORE INSERT ON asset_themes
                 BEGIN
                     SELECT RAISE(ABORT, 'simulated theme write failure');
                 END;",
                [],
            )
            .expect("create trigger");

        let mid_tx_err = vault.bulk_update_asset_metadata(BulkUpdateAssetMetadataInput {
            asset_ids: vec![asset.id.clone()],
            tag_names: vec!["RolledBackMidTx".to_string()],
            theme_ids: vec![christmas.id.clone()],
            ..Default::default()
        });
        assert!(matches!(mid_tx_err, Err(VaultError::Sqlite(_))));
        assert!(
            vault.list_tags().expect("tags after rollback").is_empty(),
            "Tag upserted before asset_themes failure must roll back"
        );
        let after_mid_tx = vault.get_asset(&asset.id).expect("get asset");
        assert!(after_mid_tx.tags.is_empty());
        assert!(after_mid_tx.theme_ids.is_empty());
        assert_eq!(after_mid_tx.updated_at, original_updated_at);
    }

    #[test]
    fn visual_sql_in_clause_matches_is_visual_predicate() {
        let expected = AssetKind::ALL
            .into_iter()
            .filter(|kind| kind.is_visual())
            .map(|kind| format!("'{}'", kind.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        assert_eq!(AssetKind::VISUAL_SQL_IN_CLAUSE, expected);
    }
}
