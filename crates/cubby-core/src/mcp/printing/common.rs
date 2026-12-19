use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::timetable::parsing::{
    parse_optional_week_date, parse_required_week_date, WeekdayInput,
};
use crate::vault::print_types::{
    ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettingsPatch, ScalingMode,
};
use crate::vault::{
    MarkWeekAssetsPrintedInput, PrepPrintState, PrintBatchSlotContext, PrintProfile,
    ResolvedVaultPrintBatch, SkippedVaultAssetReason, Vault,
};

// ---------------------------------------------------------------------------
// Shared JSON Schema Builders
// ---------------------------------------------------------------------------

pub(super) fn print_settings_patch_json_schema(
    page_range_description: &str,
    collate_description: &str,
) -> Value {
    json!({
        "type": "object",
        "properties": {
            "paper_size": {
                "type": "string",
                "enum": ["a4", "a3"],
                "description": "Paper size: 'a4' or 'a3'."
            },
            "paper_source": {
                "type": "string",
                "enum": ["auto", "bypassTray"],
                "description": "Paper source / input tray: 'auto' or 'bypassTray'."
            },
            "copies": {
                "type": "integer",
                "minimum": 1,
                "maximum": 999,
                "description": "Number of copies to print (1–999)."
            },
            "color_mode": {
                "type": "string",
                "enum": ["grayscale", "color"],
                "description": "Color output mode: 'grayscale' or 'color'."
            },
            "duplex_mode": {
                "type": "string",
                "enum": ["oneSided", "twoSidedLongEdge", "twoSidedShortEdge"],
                "description": "Duplex mode: 'oneSided', 'twoSidedLongEdge', or 'twoSidedShortEdge'."
            },
            "page_range": {
                "type": "string",
                "description": page_range_description
            },
            "scaling_mode": {
                "type": "string",
                "enum": ["fitToPage", "actualSize"],
                "description": "Scaling mode: 'fitToPage' or 'actualSize'."
            },
            "collate": {
                "type": "boolean",
                "description": collate_description
            }
        },
        "additionalProperties": false
    })
}

pub(super) fn asset_overrides_json_schema(
    asset_id_description: &str,
    print_profile_description: &str,
    settings_schema: Value,
) -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "asset_id": {
                    "type": "string",
                    "description": asset_id_description
                },
                "print_profile": {
                    "type": "string",
                    "description": print_profile_description
                },
                "settings": settings_schema
            },
            "required": ["asset_id"],
            "additionalProperties": false
        },
        "description": "Optional per-Asset setting overrides or Print Profile swaps for this run only."
    })
}

// ---------------------------------------------------------------------------
// Shared Argument & Response Types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) struct PrinterStatusArgs {
    #[serde(default)]
    pub(super) printer: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) struct PrintSettingsPatchArgs {
    #[serde(default)]
    pub(super) paper_size: Option<PaperSize>,
    #[serde(default)]
    pub(super) paper_source: Option<PaperSource>,
    #[serde(default)]
    pub(super) copies: Option<u16>,
    #[serde(default)]
    pub(super) color_mode: Option<ColorMode>,
    #[serde(default)]
    pub(super) duplex_mode: Option<DuplexMode>,
    #[serde(default)]
    pub(super) page_range: Option<String>,
    #[serde(default)]
    pub(super) scaling_mode: Option<ScalingMode>,
    #[serde(default)]
    pub(super) collate: Option<bool>,
}

impl PrintSettingsPatchArgs {
    pub(super) fn into_patch(self) -> Result<PrintSettingsPatch, String> {
        if let Some(copies) = self.copies {
            if copies == 0 || copies > 999 {
                return Err(format!(
                    "Invalid copies value {copies}: must be between 1 and 999."
                ));
            }
        }
        Ok(PrintSettingsPatch {
            paper_size: self.paper_size,
            paper_source: self.paper_source,
            copies: self.copies,
            color_mode: self.color_mode,
            duplex_mode: self.duplex_mode,
            page_range: self
                .page_range
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            scaling_mode: self.scaling_mode,
            collate: self.collate,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) struct TimetableAssetOverrideArgs {
    pub(super) asset_id: String,
    #[serde(default)]
    pub(super) print_profile: Option<String>,
    #[serde(default)]
    pub(super) settings: Option<PrintSettingsPatchArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) struct PlanTimetableDayPrintArgs {
    #[serde(default)]
    pub(super) date: Option<String>,
    #[serde(default)]
    pub(super) week_start_date: Option<String>,
    #[serde(default)]
    pub(super) weekday: Option<WeekdayInput>,
    #[serde(default)]
    pub(super) printer: Option<String>,
    #[serde(default)]
    pub(super) include_already_prepped: bool,
    #[serde(default)]
    pub(super) exclude_asset_ids: Vec<String>,
    #[serde(default)]
    pub(super) asset_overrides: Vec<TimetableAssetOverrideArgs>,
}

pub(super) fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) struct PlanTimetableWeekPrintArgs {
    #[serde(default)]
    pub(super) week_date: Option<String>,
    #[serde(default = "default_true")]
    pub(super) include_unscheduled: bool,
    #[serde(default)]
    pub(super) include_already_prepped: bool,
    #[serde(default)]
    pub(super) printer: Option<String>,
    #[serde(default)]
    pub(super) exclude_asset_ids: Vec<String>,
    #[serde(default)]
    pub(super) asset_overrides: Vec<TimetableAssetOverrideArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) struct SubmitPrintBatchArgs {
    pub(super) plan_token: String,
    #[serde(default)]
    pub(super) force: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct McpAlreadyPreppedItem {
    pub(super) asset_id: String,
    pub(super) label: String,
    pub(super) prep_print_state: PrepPrintState,
    pub(super) default_checked: bool,
    pub(super) reason: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) slot_contexts: Vec<PrintBatchSlotContext>,
}

// ---------------------------------------------------------------------------
// Shared Helpers
// ---------------------------------------------------------------------------

pub(super) fn find_print_profile(vault: &Vault, selector: &str) -> Result<PrintProfile, String> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
        return Err("print_profile cannot be empty.".to_string());
    }
    let profiles = vault
        .list_print_profiles()
        .map_err(|err| format!("Failed to list Print Profiles: {err}"))?;
    profiles
        .into_iter()
        .find(|p| p.id == trimmed || p.name.eq_ignore_ascii_case(trimmed))
        .ok_or_else(|| format!("Print Profile '{trimmed}' not found in Vault."))
}

pub(super) fn prep_excluded_reason(state: PrepPrintState) -> &'static str {
    match state {
        PrepPrintState::AlreadyPrinted => "Already marked printed for this Timetable Week.",
        PrepPrintState::AlreadyMade => {
            "Marked Already Made in the Vault (durable classroom copy)."
        }
        PrepPrintState::NoPrintNeeded => "Print Prep Step is disabled or marked no prep needed.",
        PrepPrintState::NeedsPrint => "Needs print.",
    }
}

pub(super) fn skipped_vault_reason_kind(reason_kind: SkippedVaultAssetReason) -> &'static str {
    match reason_kind {
        SkippedVaultAssetReason::MissingFile => "missingFile",
        SkippedVaultAssetReason::NonPrintableKind => "nonPrintableKind",
    }
}

pub(super) fn parse_excluded_asset_ids(exclude_asset_ids: Vec<String>) -> HashSet<String> {
    exclude_asset_ids
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub(super) fn resolve_asset_overrides(
    vault: &Vault,
    asset_overrides: Vec<TimetableAssetOverrideArgs>,
) -> Result<HashMap<String, (Option<PrintProfile>, Option<PrintSettingsPatch>)>, String> {
    let mut overrides_by_asset = HashMap::new();
    for entry in asset_overrides {
        let asset_id = entry.asset_id.trim().to_string();
        if asset_id.is_empty() {
            return Err("asset_overrides[].asset_id cannot be empty.".to_string());
        }
        let profile = match entry.print_profile.as_deref() {
            Some(selector) => Some(find_print_profile(vault, selector)?),
            None => None,
        };
        let patch = match entry.settings {
            Some(raw) => Some(raw.into_patch()?),
            None => None,
        };
        overrides_by_asset.insert(asset_id, (profile, patch));
    }
    Ok(overrides_by_asset)
}

pub(super) fn resolve_timetable_day_batch(
    vault: &Vault,
    args: &PlanTimetableDayPrintArgs,
) -> Result<ResolvedVaultPrintBatch, String> {
    let resolved = match (
        args.date.as_deref(),
        args.week_start_date.as_deref(),
        args.weekday,
    ) {
        (Some(date), None, None) => vault.resolve_timetable_date_print_batch(date),
        (None, Some(week_raw), Some(WeekdayInput(weekday))) => {
            let week_start = parse_required_week_date(week_raw, "week_start_date")?;
            vault.resolve_timetable_day_print_batch(&week_start, weekday)
        }
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
            return Err(
                "Provide either 'date' OR ('week_start_date' and 'weekday'), not both.".to_string(),
            );
        }
        _ => {
            return Err(
                "Provide either 'date' (YYYY-MM-DD) OR both 'week_start_date' and 'weekday'."
                    .to_string(),
            );
        }
    };

    resolved.map_err(|err| format!("Failed to resolve Timetable day: {err}"))
}

pub(super) fn resolve_timetable_week_batch(
    vault: &Vault,
    week_date: Option<&str>,
    include_unscheduled: bool,
) -> Result<ResolvedVaultPrintBatch, String> {
    let normalized_week_date = parse_optional_week_date(week_date, "week_date")?;
    vault
        .resolve_timetable_week_print_batch(normalized_week_date.as_deref(), include_unscheduled)
        .map_err(|err| format!("Failed to resolve Timetable Week: {err}"))
}

pub(super) fn sync_week_prep_printed(
    vault: &mut Vault,
    week_start_date: Option<&str>,
    submitted_asset_ids: &[String],
) -> (Vec<String>, Option<String>) {
    let mut prep_marked_printed_asset_ids = Vec::new();
    let mut prep_sync_warning = None;
    if let Some(week_start) = week_start_date {
        if !submitted_asset_ids.is_empty() {
            match vault.mark_week_assets_printed_with_report(MarkWeekAssetsPrintedInput {
                week_start_date: week_start.to_string(),
                asset_ids: submitted_asset_ids.to_vec(),
            }) {
                Ok(result) => {
                    prep_marked_printed_asset_ids = result.marked_asset_ids;
                }
                Err(err) => {
                    prep_sync_warning = Some(format!(
                        "Print jobs were submitted, but syncing Prep Checklist completion failed: {err}"
                    ));
                }
            }
        }
    }
    (prep_marked_printed_asset_ids, prep_sync_warning)
}
