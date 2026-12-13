use std::collections::HashMap;

use chrono::Utc;
use crate::vault::print_types::{
    validate_page_range, ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettings,
    PrintSettingsPatch, ScalingMode,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::{Asset, AssetKind, Vault, VaultError};

const MIN_COPIES: u16 = 1;
const MAX_COPIES: u16 = 999;

fn default_copies() -> u16 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrintProfile {
    pub id: String,
    pub name: String,
    pub paper_size: PaperSize,
    pub paper_source: PaperSource,
    pub copies: u16,
    pub color_mode: ColorMode,
    pub duplex_mode: DuplexMode,
    pub scaling_mode: ScalingMode,
    pub linked_asset_count: usize,
    pub created_at: String,
    pub updated_at: String,
}

impl PrintProfile {
    pub fn to_print_settings(&self) -> PrintSettings {
        PrintSettings {
            paper_size: self.paper_size,
            paper_source: self.paper_source,
            copies: self.copies,
            color_mode: self.color_mode,
            duplex_mode: self.duplex_mode,
            page_range: None,
            scaling_mode: self.scaling_mode,
            collate: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreatePrintProfileInput {
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub paper_size: PaperSize,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub paper_source: PaperSource,
    #[serde(default = "default_copies")]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub copies: u16,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color_mode: ColorMode,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub duplex_mode: DuplexMode,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub scaling_mode: ScalingMode,
}

impl Default for CreatePrintProfileInput {
    fn default() -> Self {
        Self {
            name: String::new(),
            paper_size: PaperSize::default(),
            paper_source: PaperSource::default(),
            copies: default_copies(),
            color_mode: ColorMode::default(),
            duplex_mode: DuplexMode::default(),
            scaling_mode: ScalingMode::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdatePrintProfileInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub paper_size: Option<PaperSize>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub paper_source: Option<PaperSource>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub copies: Option<u16>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color_mode: Option<ColorMode>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub duplex_mode: Option<DuplexMode>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub scaling_mode: Option<ScalingMode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateAssetPrintSettingsInput {
    pub asset_id: String,
    pub print_profile_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub print_overrides: Option<PrintSettingsPatch>,
}

fn paper_size_to_sql(v: PaperSize) -> &'static str {
    match v {
        PaperSize::A4 => "a4",
        PaperSize::A3 => "a3",
    }
}

fn paper_size_from_sql(raw: &str) -> rusqlite::Result<PaperSize> {
    match raw {
        "a4" => Ok(PaperSize::A4),
        "a3" => Ok(PaperSize::A3),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(VaultError::Validation(format!(
                "Invalid paper_size in database: {other}"
            ))),
        )),
    }
}

fn paper_source_to_sql(v: PaperSource) -> &'static str {
    match v {
        PaperSource::Auto => "auto",
        PaperSource::BypassTray => "bypassTray",
    }
}

fn paper_source_from_sql(raw: &str) -> rusqlite::Result<PaperSource> {
    match raw {
        "auto" => Ok(PaperSource::Auto),
        "bypassTray" => Ok(PaperSource::BypassTray),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(VaultError::Validation(format!(
                "Invalid paper_source in database: {other}"
            ))),
        )),
    }
}

fn color_mode_to_sql(v: ColorMode) -> &'static str {
    match v {
        ColorMode::Grayscale => "grayscale",
        ColorMode::Color => "color",
    }
}

fn color_mode_from_sql(raw: &str) -> rusqlite::Result<ColorMode> {
    match raw {
        "grayscale" => Ok(ColorMode::Grayscale),
        "color" => Ok(ColorMode::Color),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(VaultError::Validation(format!(
                "Invalid color_mode in database: {other}"
            ))),
        )),
    }
}

fn duplex_mode_to_sql(v: DuplexMode) -> &'static str {
    match v {
        DuplexMode::OneSided => "oneSided",
        DuplexMode::TwoSidedLongEdge => "twoSidedLongEdge",
        DuplexMode::TwoSidedShortEdge => "twoSidedShortEdge",
    }
}

fn duplex_mode_from_sql(raw: &str) -> rusqlite::Result<DuplexMode> {
    match raw {
        "oneSided" => Ok(DuplexMode::OneSided),
        "twoSidedLongEdge" => Ok(DuplexMode::TwoSidedLongEdge),
        "twoSidedShortEdge" => Ok(DuplexMode::TwoSidedShortEdge),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(VaultError::Validation(format!(
                "Invalid duplex_mode in database: {other}"
            ))),
        )),
    }
}

fn scaling_mode_to_sql(v: ScalingMode) -> &'static str {
    match v {
        ScalingMode::FitToPage => "fitToPage",
        ScalingMode::ActualSize => "actualSize",
    }
}

fn scaling_mode_from_sql(raw: &str) -> rusqlite::Result<ScalingMode> {
    match raw {
        "fitToPage" => Ok(ScalingMode::FitToPage),
        "actualSize" => Ok(ScalingMode::ActualSize),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(VaultError::Validation(format!(
                "Invalid scaling_mode in database: {other}"
            ))),
        )),
    }
}

fn validate_copies(copies: u16) -> Result<(), VaultError> {
    if !(MIN_COPIES..=MAX_COPIES).contains(&copies) {
        return Err(VaultError::Validation(format!(
            "Copies must be between {MIN_COPIES} and {MAX_COPIES}."
        )));
    }
    Ok(())
}

fn normalize_profile_name(raw: &str) -> Result<String, VaultError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Print Profile name cannot be empty.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_overrides(
    overrides: Option<PrintSettingsPatch>,
) -> Result<Option<PrintSettingsPatch>, VaultError> {
    let Some(mut patch) = overrides else {
        return Ok(None);
    };
    if let Some(copies) = patch.copies {
        validate_copies(copies)?;
    }
    if let Some(ref range) = patch.page_range {
        let trimmed = range.trim();
        if trimmed.is_empty() {
            patch.page_range = None;
        } else {
            validate_page_range(trimmed)
                .map_err(|e| VaultError::Validation(e.to_string()))?;
            patch.page_range = Some(trimmed.to_string());
        }
    }
    if patch.is_empty() {
        Ok(None)
    } else {
        Ok(Some(patch))
    }
}

/// Computes an Asset's resolved effective print settings using precedence:
/// global defaults (with FitToPage for images) -> linked Print Profile -> explicit per-Asset overrides.
pub fn resolve_asset_effective_print_settings(
    kind: AssetKind,
    profile: Option<&PrintProfile>,
    overrides: Option<&PrintSettingsPatch>,
) -> PrintSettings {
    let base = match profile {
        Some(p) => p.to_print_settings(),
        None => {
            let mut defaults = PrintSettings::default();
            if kind == AssetKind::Image {
                defaults.scaling_mode = ScalingMode::FitToPage;
            }
            defaults
        }
    };
    match overrides {
        Some(patch) => patch.apply_to(&base),
        None => base,
    }
}

pub(super) fn parse_print_overrides_json(
    raw: Option<&str>,
) -> Result<Option<PrintSettingsPatch>, VaultError> {
    let Some(json) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let patch: PrintSettingsPatch = serde_json::from_str(json)?;
    if patch.is_empty() {
        Ok(None)
    } else {
        Ok(Some(patch))
    }
}

fn print_profile_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PrintProfile> {
    let paper_size_str: String = row.get(2)?;
    let paper_source_str: String = row.get(3)?;
    let copies_raw: i64 = row.get(4)?;
    let color_mode_str: String = row.get(5)?;
    let duplex_mode_str: String = row.get(6)?;
    let scaling_mode_str: String = row.get(7)?;
    let linked_count_raw: i64 = row.get(8)?;

    Ok(PrintProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        paper_size: paper_size_from_sql(&paper_size_str)?,
        paper_source: paper_source_from_sql(&paper_source_str)?,
        copies: copies_raw.clamp(MIN_COPIES as i64, MAX_COPIES as i64) as u16,
        color_mode: color_mode_from_sql(&color_mode_str)?,
        duplex_mode: duplex_mode_from_sql(&duplex_mode_str)?,
        scaling_mode: scaling_mode_from_sql(&scaling_mode_str)?,
        linked_asset_count: linked_count_raw.max(0) as usize,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn map_unique_name_error(err: rusqlite::Error) -> VaultError {
    if let rusqlite::Error::SqliteFailure(sqlite_err, _) = &err {
        if sqlite_err.code == rusqlite::ErrorCode::ConstraintViolation
            && sqlite_err.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
        {
            return VaultError::Validation(
                "A Print Profile with that name already exists.".to_string(),
            );
        }
    }
    VaultError::from(err)
}

impl Vault {
    pub fn list_print_profiles(&self) -> Result<Vec<PrintProfile>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT pp.id, pp.name, pp.paper_size, pp.paper_source, pp.copies,
                    pp.color_mode, pp.duplex_mode, pp.scaling_mode,
                    COUNT(a.id) AS linked_asset_count,
                    pp.created_at, pp.updated_at
             FROM print_profiles pp
             LEFT JOIN assets a ON a.print_profile_id = pp.id
             GROUP BY pp.id
             ORDER BY pp.name COLLATE NOCASE ASC, pp.created_at ASC",
        )?;
        let rows = stmt.query_map([], print_profile_from_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn get_print_profile(&self, id: &str) -> Result<PrintProfile, VaultError> {
        self.conn
            .query_row(
                "SELECT pp.id, pp.name, pp.paper_size, pp.paper_source, pp.copies,
                        pp.color_mode, pp.duplex_mode, pp.scaling_mode,
                        COUNT(a.id) AS linked_asset_count,
                        pp.created_at, pp.updated_at
                 FROM print_profiles pp
                 LEFT JOIN assets a ON a.print_profile_id = pp.id
                 WHERE pp.id = ?1
                 GROUP BY pp.id",
                params![id],
                print_profile_from_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Print Profile not found: {id}")))
    }

    pub(super) fn load_print_profiles_map(&self) -> Result<HashMap<String, PrintProfile>, VaultError> {
        let profiles = self.list_print_profiles()?;
        Ok(profiles
            .into_iter()
            .map(|profile| (profile.id.clone(), profile))
            .collect())
    }

    pub fn create_print_profile(
        &self,
        input: CreatePrintProfileInput,
    ) -> Result<PrintProfile, VaultError> {
        let name = normalize_profile_name(&input.name)?;
        validate_copies(input.copies)?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        self.conn
            .execute(
                "INSERT INTO print_profiles (
                    id, name, paper_size, paper_source, copies,
                    color_mode, duplex_mode, scaling_mode, created_at, updated_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    name,
                    paper_size_to_sql(input.paper_size),
                    paper_source_to_sql(input.paper_source),
                    input.copies as i64,
                    color_mode_to_sql(input.color_mode),
                    duplex_mode_to_sql(input.duplex_mode),
                    scaling_mode_to_sql(input.scaling_mode),
                    now,
                    now,
                ],
            )
            .map_err(map_unique_name_error)?;

        self.get_print_profile(&id)
    }

    pub fn update_print_profile(
        &self,
        input: UpdatePrintProfileInput,
    ) -> Result<PrintProfile, VaultError> {
        let existing = self.get_print_profile(&input.id)?;

        let next_name = match input.name {
            Some(raw) => normalize_profile_name(&raw)?,
            None => existing.name,
        };
        let next_paper_size = input.paper_size.unwrap_or(existing.paper_size);
        let next_paper_source = input.paper_source.unwrap_or(existing.paper_source);
        let next_copies = input.copies.unwrap_or(existing.copies);
        validate_copies(next_copies)?;
        let next_color_mode = input.color_mode.unwrap_or(existing.color_mode);
        let next_duplex_mode = input.duplex_mode.unwrap_or(existing.duplex_mode);
        let next_scaling_mode = input.scaling_mode.unwrap_or(existing.scaling_mode);
        let now = Utc::now().to_rfc3339();

        self.conn
            .execute(
                "UPDATE print_profiles
                 SET name = ?1,
                     paper_size = ?2,
                     paper_source = ?3,
                     copies = ?4,
                     color_mode = ?5,
                     duplex_mode = ?6,
                     scaling_mode = ?7,
                     updated_at = ?8
                 WHERE id = ?9",
                params![
                    next_name,
                    paper_size_to_sql(next_paper_size),
                    paper_source_to_sql(next_paper_source),
                    next_copies as i64,
                    color_mode_to_sql(next_color_mode),
                    duplex_mode_to_sql(next_duplex_mode),
                    scaling_mode_to_sql(next_scaling_mode),
                    now,
                    input.id,
                ],
            )
            .map_err(map_unique_name_error)?;

        self.get_print_profile(&input.id)
    }

    pub fn delete_print_profile(&self, id: &str) -> Result<(), VaultError> {
        let changed = self
            .conn
            .execute("DELETE FROM print_profiles WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(VaultError::NotFound(format!(
                "Print Profile not found: {id}"
            )));
        }
        Ok(())
    }

    pub fn update_asset_print_settings(
        &self,
        input: UpdateAssetPrintSettingsInput,
    ) -> Result<Asset, VaultError> {
        // Ensure Asset exists
        let _ = self.get_asset(&input.asset_id)?;

        // Ensure referenced Print Profile exists when provided
        let profile_id = input
            .print_profile_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(ref pid) = profile_id {
            let _ = self.get_print_profile(pid)?;
        }

        let normalized_overrides = normalize_overrides(input.print_overrides)?;
        let overrides_json = match normalized_overrides {
            Some(ref patch) => Some(serde_json::to_string(patch)?),
            None => None,
        };
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "UPDATE assets
             SET print_profile_id = ?1,
                 print_overrides_json = ?2,
                 updated_at = ?3
             WHERE id = ?4",
            params![profile_id, overrides_json, now, input.asset_id],
        )?;

        self.get_asset(&input.asset_id)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::vault::print_types::{
        ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettings, PrintSettingsPatch,
        ScalingMode,
    };
    use rusqlite::Connection;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        CreateTextAssetInput, ImportFileAssetsInput, VaultSnapshotInput, VAULT_ASSETS_DIRNAME,
        VAULT_DB_FILENAME,
    };

    #[test]
    fn migrates_v5_vault_to_v6_print_profiles_idempotently_preserving_existing_assets() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV5Vault");
        fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME).join("a1")).expect("asset dir");
        fs::write(
            vault_root
                .join(VAULT_ASSETS_DIRNAME)
                .join("a1")
                .join("sheet.pdf"),
            b"%PDF-1.4 sheet",
        )
        .expect("write pdf");
        let db_path = vault_root.join(VAULT_DB_FILENAME);

        // Construct a genuine v5 database
        {
            let conn = Connection::open(&db_path).expect("open raw v5");
            conn.pragma_update(None, "foreign_keys", "OFF")
                .expect("fk off");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql"))
                .expect("v1");
            conn.execute_batch(include_str!("migrations/0002_reusable_assets.sql"))
                .expect("v2");
            conn.execute_batch(include_str!("migrations/0003_asset_groups.sql"))
                .expect("v3");
            conn.execute_batch(include_str!("migrations/0004_office_asset_kind.sql"))
                .expect("v4");
            conn.execute_batch(include_str!("migrations/0005_weekly_timetable.sql"))
                .expect("v5");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at)
                 VALUES (1, '2026-01-01T00:00:00Z'),
                        (2, '2026-01-02T00:00:00Z'),
                        (3, '2026-01-03T00:00:00Z'),
                        (4, '2026-01-04T00:00:00Z'),
                        (5, '2026-01-05T00:00:00Z')",
                [],
            )
            .expect("record v1..v5");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("fk on");

            conn.execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
                 VALUES ('a1', 'Weather Sheet', '', 'sheet.pdf', 'assets/a1/sheet.pdf', 'application/pdf', 'pdf', 14, '2026-01-05T00:00:00Z', '2026-01-05T00:00:00Z')",
                [],
            )
            .expect("insert existing v5 asset");
        }

        // Open migrates v5 -> v6+ cleanly
        let vault = Vault::open(&vault_root).expect("open and migrate v5 -> v6+");
        let migrated_version = vault.migration_version().expect("version");
        assert!(migrated_version >= 6);
        assert!(vault.foreign_keys_enabled().expect("fk enabled"));

        let asset = vault.get_asset("a1").expect("existing asset survives");
        assert_eq!(asset.print_profile_id, None);
        assert_eq!(asset.print_overrides, None);
        assert_eq!(asset.effective_print_settings, PrintSettings::default());

        // Reopening is idempotent
        drop(vault);
        let reopened = Vault::open(&vault_root).expect("reopen migrated vault");
        assert_eq!(reopened.migration_version().expect("version"), migrated_version);
        assert_eq!(reopened.list_print_profiles().expect("list").len(), 0);
    }

    #[test]
    fn print_profile_crud_validates_case_insensitive_uniqueness_and_copies() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("ProfileCrudVault")).expect("create vault");

        let worksheet = vault
            .create_print_profile(CreatePrintProfileInput {
                name: "  Class Worksheet  ".to_string(),
                paper_size: PaperSize::A4,
                paper_source: PaperSource::Auto,
                copies: 18,
                color_mode: ColorMode::Grayscale,
                duplex_mode: DuplexMode::TwoSidedLongEdge,
                scaling_mode: ScalingMode::ActualSize,
            })
            .expect("create worksheet profile");
        assert_eq!(worksheet.name, "Class Worksheet");
        assert_eq!(worksheet.copies, 18);
        assert_eq!(worksheet.linked_asset_count, 0);

        let poster = vault
            .create_print_profile(CreatePrintProfileInput {
                name: "A3 Poster".to_string(),
                paper_size: PaperSize::A3,
                paper_source: PaperSource::Auto,
                copies: 1,
                color_mode: ColorMode::Color,
                duplex_mode: DuplexMode::OneSided,
                scaling_mode: ScalingMode::FitToPage,
            })
            .expect("create poster profile");

        // Duplicate name case-insensitively is rejected
        let dup_err = vault
            .create_print_profile(CreatePrintProfileInput {
                name: "class worksheet".to_string(),
                ..Default::default()
            })
            .expect_err("duplicate profile name must fail");
        assert!(matches!(dup_err, VaultError::Validation(_)));

        // Empty name and out-of-range copies are rejected
        assert!(matches!(
            vault.create_print_profile(CreatePrintProfileInput {
                name: "   ".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_print_profile(CreatePrintProfileInput {
                name: "Zero Copies".to_string(),
                copies: 0,
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_print_profile(CreatePrintProfileInput {
                name: "Too Many Copies".to_string(),
                copies: 1000,
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Sorted case-insensitively
        let profiles = vault.list_print_profiles().expect("list profiles");
        assert_eq!(
            profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            vec!["A3 Poster", "Class Worksheet"]
        );

        // Update profile
        let updated = vault
            .update_print_profile(UpdatePrintProfileInput {
                id: poster.id.clone(),
                copies: Some(2),
                paper_source: Some(PaperSource::BypassTray),
                ..Default::default()
            })
            .expect("update poster");
        assert_eq!(updated.copies, 2);
        assert_eq!(updated.paper_source, PaperSource::BypassTray);
        assert_eq!(updated.paper_size, PaperSize::A3);

        // Delete profile
        vault.delete_print_profile(&poster.id).expect("delete poster");
        assert!(matches!(
            vault.delete_print_profile(&poster.id),
            Err(VaultError::NotFound(_))
        ));
        assert_eq!(vault.list_print_profiles().expect("list").len(), 1);
    }

    #[test]
    fn live_profile_updates_propagate_override_precedence_and_delete_detaches_cleanly() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("LivePrintVault")).expect("create vault");

        let pdf_src = dir.path().join("worksheet.pdf");
        fs::write(&pdf_src, b"%PDF-1.4 worksheet").expect("write pdf");
        let img_src = dir.path().join("poster.png");
        fs::write(&img_src, b"png-bytes").expect("write png");

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    pdf_src.to_string_lossy().into_owned(),
                    img_src.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .expect("import assets");
        let pdf_asset = &imported.assets[0];
        let img_asset = &imported.assets[1];

        // Global defaults: PDF gets ActualSize, Image gets FitToPage
        assert_eq!(pdf_asset.effective_print_settings.scaling_mode, ScalingMode::ActualSize);
        assert_eq!(img_asset.effective_print_settings.scaling_mode, ScalingMode::FitToPage);

        let worksheet_profile = vault
            .create_print_profile(CreatePrintProfileInput {
                name: "Class Worksheet".to_string(),
                paper_size: PaperSize::A4,
                paper_source: PaperSource::Auto,
                copies: 18,
                color_mode: ColorMode::Grayscale,
                duplex_mode: DuplexMode::TwoSidedLongEdge,
                scaling_mode: ScalingMode::ActualSize,
            })
            .expect("create profile");

        // Link pdf_asset to worksheet_profile with BypassTray override only
        let linked_pdf = vault
            .update_asset_print_settings(UpdateAssetPrintSettingsInput {
                asset_id: pdf_asset.id.clone(),
                print_profile_id: Some(worksheet_profile.id.clone()),
                print_overrides: Some(PrintSettingsPatch {
                    paper_source: Some(PaperSource::BypassTray),
                    ..Default::default()
                }),
            })
            .expect("link pdf with override");
        assert_eq!(
            linked_pdf.print_profile_id.as_deref(),
            Some(worksheet_profile.id.as_str())
        );
        assert_eq!(linked_pdf.effective_print_settings.copies, 18);
        assert_eq!(
            linked_pdf.effective_print_settings.paper_source,
            PaperSource::BypassTray
        );
        assert_eq!(
            linked_pdf.effective_print_settings.duplex_mode,
            DuplexMode::TwoSidedLongEdge
        );

        // Link img_asset to worksheet_profile with explicit copies=5 override
        let linked_img = vault
            .update_asset_print_settings(UpdateAssetPrintSettingsInput {
                asset_id: img_asset.id.clone(),
                print_profile_id: Some(worksheet_profile.id.clone()),
                print_overrides: Some(PrintSettingsPatch {
                    copies: Some(5),
                    ..Default::default()
                }),
            })
            .expect("link img with copies override");
        assert_eq!(linked_img.effective_print_settings.copies, 5);

        // Linked asset count in VaultSnapshot is 2
        let snapshot = vault
            .get_vault_snapshot(VaultSnapshotInput::default())
            .expect("snapshot");
        assert_eq!(snapshot.print_profiles.len(), 1);
        assert_eq!(snapshot.print_profiles[0].linked_asset_count, 2);

        // Live propagation: update Class Worksheet copies 18 -> 22
        vault
            .update_print_profile(UpdatePrintProfileInput {
                id: worksheet_profile.id.clone(),
                copies: Some(22),
                ..Default::default()
            })
            .expect("update copies to 22");

        // pdf_asset did NOT override copies -> immediately becomes 22 while keeping BypassTray
        let pdf_after_update = vault.get_asset(&pdf_asset.id).expect("get pdf");
        assert_eq!(pdf_after_update.effective_print_settings.copies, 22);
        assert_eq!(
            pdf_after_update.effective_print_settings.paper_source,
            PaperSource::BypassTray
        );

        // img_asset DID override copies=5 -> stays 5
        let img_after_update = vault.get_asset(&img_asset.id).expect("get img");
        assert_eq!(img_after_update.effective_print_settings.copies, 5);

        // Deleting the Print Profile detaches both Assets cleanly, preserving explicit overrides
        // and falling back to global defaults for non-overridden fields
        vault
            .delete_print_profile(&worksheet_profile.id)
            .expect("delete profile");

        let pdf_after_delete = vault.get_asset(&pdf_asset.id).expect("get pdf after delete");
        assert_eq!(pdf_after_delete.print_profile_id, None);
        assert_eq!(
            pdf_after_delete.print_overrides,
            Some(PrintSettingsPatch {
                paper_source: Some(PaperSource::BypassTray),
                ..Default::default()
            })
        );
        assert_eq!(pdf_after_delete.effective_print_settings.copies, 1);
        assert_eq!(
            pdf_after_delete.effective_print_settings.duplex_mode,
            DuplexMode::OneSided
        );
        assert_eq!(
            pdf_after_delete.effective_print_settings.paper_source,
            PaperSource::BypassTray
        );

        let img_after_delete = vault.get_asset(&img_asset.id).expect("get img after delete");
        assert_eq!(img_after_delete.print_profile_id, None);
        assert_eq!(img_after_delete.effective_print_settings.copies, 5);
        assert_eq!(
            img_after_delete.effective_print_settings.scaling_mode,
            ScalingMode::FitToPage
        );

        // Standalone custom settings on a text/new asset with no profile, then clearing overrides
        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Circle Notes".to_string(),
                ..Default::default()
            })
            .expect("create text asset");
        let custom_only = vault
            .update_asset_print_settings(UpdateAssetPrintSettingsInput {
                asset_id: text_asset.id.clone(),
                print_profile_id: None,
                print_overrides: Some(PrintSettingsPatch {
                    paper_size: Some(PaperSize::A3),
                    color_mode: Some(ColorMode::Color),
                    ..Default::default()
                }),
            })
            .expect("set standalone custom");
        assert_eq!(custom_only.print_profile_id, None);
        assert_eq!(custom_only.effective_print_settings.paper_size, PaperSize::A3);
        assert_eq!(custom_only.effective_print_settings.color_mode, ColorMode::Color);

        // Clearing overrides with empty patch normalizes to None
        let cleared = vault
            .update_asset_print_settings(UpdateAssetPrintSettingsInput {
                asset_id: text_asset.id.clone(),
                print_profile_id: None,
                print_overrides: Some(PrintSettingsPatch::default()),
            })
            .expect("clear overrides");
        assert_eq!(cleared.print_overrides, None);
        assert_eq!(cleared.effective_print_settings, PrintSettings::default());

        // Invalid page_range syntax is rejected before persisting to Vault
        let bad_range = vault.update_asset_print_settings(UpdateAssetPrintSettingsInput {
            asset_id: text_asset.id.clone(),
            print_profile_id: None,
            print_overrides: Some(PrintSettingsPatch {
                page_range: Some("5-2".to_string()),
                ..Default::default()
            }),
        });
        assert!(matches!(bad_range, Err(VaultError::Validation(_))));
    }
}
