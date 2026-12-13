use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::timetable::parsing::{
    parse_optional_week_date, parse_required_week_date, weekday_json_schema, WeekdayInput,
};
use crate::vault::print_types::{
    estimate_file_page_count, validate_page_range, ColorMode, DuplexMode, PaperSize, PaperSource,
    PrintSettings, PrintSettingsPatch, ScalingMode,
};
use crate::vault::{
    classify_vault_asset_for_print, Asset, MarkWeekAssetsPrintedInput, PrepPrintState,
    PrintBatchSlotContext, PrintProfile, ResolvedVaultPrintBatch, SkippedPrintBatchItem,
    SkippedVaultAssetReason, Vault,
};

/// Default TTL for in-memory mobile MCP print plan tokens (10 minutes).
pub const DEFAULT_MOBILE_PLAN_TOKEN_TTL: Duration = Duration::from_secs(600);

/// Tool names exposed in `McpMode::EmbeddedMobile` when a [`MobilePrintBackend`] is attached.
pub const EMBEDDED_MOBILE_DIRECT_PRINTING_TOOL_NAMES: &[&str] = &[
    "printer_status",
    "list_print_profiles",
    "plan_timetable_day_print",
    "plan_timetable_week_print",
    "plan_asset_print_batch",
    "submit_print_batch",
];

// ---------------------------------------------------------------------------
// Public Trait Seam & Value Types for Embedded Mobile Printing
// ---------------------------------------------------------------------------

/// Provisioned mobile printer metadata surfaced by [`MobilePrintBackend`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobilePrinterSummary {
    pub id: String,
    pub name: String,
    pub host: String,
    pub raw_port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipp_uri: Option<String>,
    pub is_default: bool,
    pub max_copies_per_item: u16,
    pub max_total_sheets_per_batch: u32,
    pub requires_km_auth: bool,
    /// `"ready"` | `"missingPreset"` | `"incompleteCredentials"` | `"notRequired"`
    pub auth_status: String,
    pub auth_summary: String,
    #[serde(default)]
    pub auth_ready: bool,
}

impl MobilePrinterSummary {
    /// Returns true if this printer's authentication is ready (or not required).
    pub fn is_auth_ready(&self) -> bool {
        !self.requires_km_auth || self.auth_ready || self.auth_status == "ready" || self.auth_status == "notRequired"
    }
}

/// Live printer telemetry returned by [`MobilePrintBackend::query_printer_status`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobilePrinterStatusReport {
    pub printer: MobilePrinterSummary,
    pub ipp_configured: bool,
    pub reachable: bool,
    /// `"idle"` | `"processing"` | `"stopped"` | `"unknown"`
    pub state: String,
    pub accepting_jobs: bool,
    pub queued_job_count: u32,
    #[serde(default)]
    pub state_reasons: Vec<String>,
    #[serde(default)]
    pub alert_descriptions: Vec<String>,
    #[serde(default)]
    pub input_trays: Vec<Value>,
    #[serde(default)]
    pub markers: Vec<Value>,
    /// Transient IPP preflight blocking errors (overrideable only with `force: true`).
    #[serde(default)]
    pub blocking_errors: Vec<String>,
    /// Non-blocking printer alerts (low paper, low toner, toner filter full, etc.).
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub fix_hints: Vec<String>,
}

/// A validated Vault Asset item in a mobile print batch plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobilePlannedPrintItem {
    pub id: String,
    pub asset_id: String,
    pub label: String,
    pub source_path: String,
    pub printable_path: String,
    pub settings: PrintSettings,
    pub estimated_pages: u32,
    pub estimated_sheets: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prep_print_state: Option<PrepPrintState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_checked: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slot_contexts: Vec<PrintBatchSlotContext>,
}

/// Per-item outcome status returned by [`MobilePrintBackend::submit_batch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MobileBatchItemStatus {
    Submitted,
    Failed,
    Unsent,
}

/// Per-item submission outcome returned by [`MobilePrintBackend::submit_batch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileBatchItemOutcome {
    pub id: String,
    pub asset_id: String,
    pub label: String,
    pub status: MobileBatchItemStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Request passed to [`MobilePrintBackend::submit_batch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileSubmitBatchRequest {
    pub printer: MobilePrinterSummary,
    pub items: Vec<MobilePlannedPrintItem>,
    pub force: bool,
}

/// Result returned by [`MobilePrintBackend::submit_batch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileSubmitBatchResult {
    pub printer_id: String,
    pub printer_name: String,
    pub halted_on_error: bool,
    pub outcomes: Vec<MobileBatchItemOutcome>,
}

/// Clean trait seam implemented by the iOS companion host (or test doubles) to power
/// direct Vault-Asset and Timetable printing inside `McpMode::EmbeddedMobile` with zero
/// macOS CUPS dependencies.
pub trait MobilePrintBackend: Send + Sync {
    /// Lists all provisioned mobile printers (default printer marked `is_default: true`).
    fn list_printers(&self) -> Result<Vec<MobilePrinterSummary>, String>;

    /// Queries live IPP telemetry for `printer_id`.
    fn query_printer_status(&self, printer_id: &str) -> Result<MobilePrinterStatusReport, String>;

    /// Resolves a cached converted PDF path for an Office Asset (`asset_id`), if present
    /// in the out-of-Vault iPhone Office PDF cache. Returns `Ok(None)` if not cached.
    fn resolve_cached_office_pdf(&self, _asset_id: &str) -> Result<Option<PathBuf>, String> {
        Ok(None)
    }

    /// Submits the planned items sequentially to the printer, halting on the first error
    /// and marking all remaining items `Unsent`.
    fn submit_batch(
        &self,
        request: &MobileSubmitBatchRequest,
    ) -> Result<MobileSubmitBatchResult, String>;
}

// ---------------------------------------------------------------------------
// In-Memory Single-Use Mobile Plan Token Store
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct StoredMobilePlan {
    printer: MobilePrinterSummary,
    items: Vec<MobilePlannedPrintItem>,
    hard_blocks: Vec<String>,
    preflight_fix_hints: Vec<String>,
    vault_root: String,
    week_start_date: Option<String>,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum MobilePlanTokenError {
    Unknown,
    AlreadyConsumed,
    Expired,
    VaultMismatch,
}

pub(crate) struct MobilePrintingContext {
    pub backend: Arc<dyn MobilePrintBackend>,
    ttl: Duration,
    plans: HashMap<String, StoredMobilePlan>,
    consumed: HashSet<String>,
}

impl MobilePrintingContext {
    pub(crate) fn new(backend: Arc<dyn MobilePrintBackend>) -> Self {
        Self {
            backend,
            ttl: DEFAULT_MOBILE_PLAN_TOKEN_TTL,
            plans: HashMap::new(),
            consumed: HashSet::new(),
        }
    }

    pub(crate) fn set_ttl(&mut self, ttl: Duration) {
        self.ttl = ttl;
    }

    fn prune_expired(&mut self, now: DateTime<Utc>) {
        self.plans.retain(|_, plan| now < plan.expires_at);
    }

    fn issue(&mut self, plan: StoredMobilePlan) -> (String, String) {
        let now = Utc::now();
        self.prune_expired(now);
        let token = format!("mobile-print-plan-{}", Uuid::new_v4());
        let expires_at = plan.expires_at.to_rfc3339();
        self.plans.insert(token.clone(), plan);
        (token, expires_at)
    }

    fn inspect(
        &self,
        token: &str,
        vault_root: &Path,
    ) -> Result<&StoredMobilePlan, MobilePlanTokenError> {
        if self.consumed.contains(token) {
            return Err(MobilePlanTokenError::AlreadyConsumed);
        }
        let Some(plan) = self.plans.get(token) else {
            return Err(MobilePlanTokenError::Unknown);
        };
        if plan.vault_root != canonical_vault_root(vault_root) {
            return Err(MobilePlanTokenError::VaultMismatch);
        }
        if Utc::now() >= plan.expires_at {
            return Err(MobilePlanTokenError::Expired);
        }
        Ok(plan)
    }

    fn consume(
        &mut self,
        token: &str,
        vault_root: &Path,
    ) -> Result<StoredMobilePlan, MobilePlanTokenError> {
        let _ = self.inspect(token, vault_root)?;
        let plan = self
            .plans
            .remove(token)
            .ok_or(MobilePlanTokenError::Unknown)?;
        self.consumed.insert(token.to_string());
        Ok(plan)
    }
}

fn canonical_vault_root(vault_root: &Path) -> String {
    fs::canonicalize(vault_root)
        .unwrap_or_else(|_| vault_root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

// ---------------------------------------------------------------------------
// Tool Definitions
// ---------------------------------------------------------------------------

pub fn mobile_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        mobile_printer_status_tool_definition(),
        super::list_print_profiles_tool_definition(),
        mobile_plan_timetable_day_print_tool_definition(),
        mobile_plan_timetable_week_print_tool_definition(),
        plan_asset_print_batch_tool_definition(),
        mobile_submit_print_batch_tool_definition(),
    ]
}

fn mobile_print_settings_patch_schema() -> Value {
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
                "description": "Optional page range syntax (e.g. '1-3,5')."
            },
            "scaling_mode": {
                "type": "string",
                "enum": ["fitToPage", "actualSize"],
                "description": "Scaling mode: 'fitToPage' or 'actualSize'."
            },
            "collate": {
                "type": "boolean",
                "description": "Whether to collate multi-copy jobs."
            }
        },
        "additionalProperties": false
    })
}

fn mobile_asset_overrides_schema() -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "asset_id": {
                    "type": "string",
                    "description": "Vault Asset ID to override for this print run."
                },
                "print_profile": {
                    "type": "string",
                    "description": "Optional Vault Print Profile ID or name to use as base settings."
                },
                "settings": mobile_print_settings_patch_schema()
            },
            "required": ["asset_id"],
            "additionalProperties": false
        },
        "description": "Optional per-Asset setting overrides or Print Profile swaps for this run only."
    })
}

fn mobile_printer_status_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "printer_status".to_string(),
        description: "Query live IPP printer telemetry (state, alerts, paper tray levels, toner levels, queued job count, auth provisioning status, blocking errors, and non-blocking warnings) for the default or a named provisioned mobile printer.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "printer": {
                    "type": "string",
                    "description": "Optional provisioned printer ID, display name, or host. Omit to query the default printer."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn mobile_plan_timetable_day_print_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "plan_timetable_day_print".to_string(),
        description: "Plan a Timetable day's scheduled printable Vault Assets for direct mobile printing (read-only step 1 of 2 before submit_print_batch). Resolves active Slots, excludes alreadyPrinted / Already Made / noPrintNeeded Assets by default (unless include_already_prepped=true), checks cached Office PDFs, estimates sheets, runs live IPP preflight, and returns a single-use plan_token. Never prints directly.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "date": {
                    "type": "string",
                    "description": "ISO date (YYYY-MM-DD) of the Timetable day to print. Provide either 'date' OR ('week_start_date' + 'weekday')."
                },
                "week_start_date": {
                    "type": "string",
                    "description": "Any ISO date (YYYY-MM-DD) in the target Timetable Week (normalized to Monday). Must be paired with 'weekday'."
                },
                "weekday": weekday_json_schema(
                    "Target weekday (monday..sunday; ISO integers 1–7 are also accepted). Must be paired with 'week_start_date'."
                ),
                "printer": {
                    "type": "string",
                    "description": "Optional provisioned printer ID, display name, or host."
                },
                "include_already_prepped": {
                    "type": "boolean",
                    "description": "When false (default), excludes alreadyPrinted, Already Made, and noPrintNeeded Assets."
                },
                "exclude_asset_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of Asset IDs to exclude from this batch."
                },
                "asset_overrides": mobile_asset_overrides_schema()
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn mobile_plan_timetable_week_print_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "plan_timetable_week_print".to_string(),
        description: "Plan a Timetable Week's scheduled printable Vault Assets for direct mobile printing (read-only step 1 of 2 before submit_print_batch) across active non-Day-Off weekdays (and optionally the Unscheduled Tray, included by default). Returns a single-use plan_token bound to that Timetable Week so submit_print_batch auto-marks Print Prep Steps completed. Never prints directly.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within the target Timetable Week (normalized to Monday). Defaults to the current local week."
                },
                "include_unscheduled": {
                    "type": "boolean",
                    "description": "Whether to include printable Assets from the week's Unscheduled Tray. Defaults to true."
                },
                "include_already_prepped": {
                    "type": "boolean",
                    "description": "When false (default), excludes alreadyPrinted, Already Made, and noPrintNeeded Assets."
                },
                "printer": {
                    "type": "string",
                    "description": "Optional provisioned printer ID, display name, or host."
                },
                "exclude_asset_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of Asset IDs to exclude from this batch."
                },
                "asset_overrides": mobile_asset_overrides_schema()
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn plan_asset_print_batch_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "plan_asset_print_batch".to_string(),
        description: "Plan one or more specific Vault Assets (by asset_id ONLY — arbitrary disk file paths are not allowed on mobile) for direct mobile printing (read-only step 1 of 2 before submit_print_batch). Supports per-item Print Profile and settings overrides (paper_size, paper_source, copies, color_mode, duplex_mode, page_range, scaling_mode, collate) and optional week_date for automatic weekly Print Prep Step completion. Never prints directly.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "type": "object",
                        "properties": {
                            "asset_id": {
                                "type": "string",
                                "description": "Vault Asset ID to print."
                            },
                            "label": {
                                "type": "string",
                                "description": "Optional display label override."
                            },
                            "print_profile": {
                                "type": "string",
                                "description": "Optional Vault Print Profile ID or name to use as base settings."
                            },
                            "paper_size": {
                                "type": "string",
                                "enum": ["a4", "a3"]
                            },
                            "paper_source": {
                                "type": "string",
                                "enum": ["auto", "bypassTray"]
                            },
                            "copies": {
                                "type": "integer",
                                "minimum": 1,
                                "maximum": 999
                            },
                            "color_mode": {
                                "type": "string",
                                "enum": ["grayscale", "color"]
                            },
                            "duplex_mode": {
                                "type": "string",
                                "enum": ["oneSided", "twoSidedLongEdge", "twoSidedShortEdge"]
                            },
                            "page_range": {
                                "type": "string"
                            },
                            "scaling_mode": {
                                "type": "string",
                                "enum": ["fitToPage", "actualSize"]
                            },
                            "collate": {
                                "type": "boolean"
                            },
                            "settings": mobile_print_settings_patch_schema()
                        },
                        "required": ["asset_id"],
                        "additionalProperties": false
                    },
                    "description": "One or more Vault Asset IDs to prepare for direct printing."
                },
                "printer": {
                    "type": "string",
                    "description": "Optional provisioned printer ID, display name, or host."
                },
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within a Timetable Week (normalized to Monday) so submit_print_batch automatically marks Print Prep Steps completed."
                }
            },
            "required": ["items"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn mobile_submit_print_batch_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "submit_print_batch".to_string(),
        description: "Send a planned print batch directly to the provisioned network printer (step 2 of 2 after plan_timetable_day_print, plan_timetable_week_print, or plan_asset_print_batch) using its single-use unexpired plan_token. Requires explicit user confirmation in the mobile host before execution. Enforces non-overrideable hard blocks (missing/invalid Konica Minolta auth, invalid page ranges, copy/sheet safety caps), blocks on unreachable/stopped IPP status unless force=true, auto-marks weekly 'print' Prep Steps on success, and returns a fresh retry_plan_token on mid-batch halt.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "plan_token": {
                    "type": "string",
                    "description": "Single-use unexpired plan_token returned by plan_timetable_day_print, plan_timetable_week_print, plan_asset_print_batch, or a previous submit_print_batch retry_plan_token."
                },
                "force": {
                    "type": "boolean",
                    "description": "When true, overrides transient IPP preflight errors (unreachable/stopped/not accepting jobs). NEVER bypasses missing/invalid auth, invalid page ranges, or copy/sheet safety caps."
                }
            },
            "required": ["plan_token"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations {
            read_only_hint: false,
            destructive_hint: false,
            idempotent_hint: false,
            open_world_hint: true,
        },
    }
}

// ---------------------------------------------------------------------------
// Dispatch
// ---------------------------------------------------------------------------

pub(crate) fn call_mobile_tool(
    vault: &mut Vault,
    ctx: &mut MobilePrintingContext,
    name: &str,
    arguments: Value,
) -> Option<ToolCallResult> {
    match name {
        "printer_status" => Some(handle_mobile_printer_status(ctx, arguments)),
        "list_print_profiles" => Some(super::handle_list_print_profiles(vault, arguments)),
        "plan_timetable_day_print" => {
            Some(handle_mobile_plan_timetable_day_print(vault, ctx, arguments))
        }
        "plan_timetable_week_print" => {
            Some(handle_mobile_plan_timetable_week_print(vault, ctx, arguments))
        }
        "plan_asset_print_batch" => {
            Some(handle_mobile_plan_asset_print_batch(vault, ctx, arguments))
        }
        "submit_print_batch" => Some(handle_mobile_submit_print_batch(vault, ctx, arguments)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Argument & Response Structs
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct MobilePrinterStatusArgs {
    #[serde(default)]
    printer: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct MobilePrintSettingsPatchArgs {
    #[serde(default)]
    paper_size: Option<PaperSize>,
    #[serde(default)]
    paper_source: Option<PaperSource>,
    #[serde(default)]
    copies: Option<u16>,
    #[serde(default)]
    color_mode: Option<ColorMode>,
    #[serde(default)]
    duplex_mode: Option<DuplexMode>,
    #[serde(default)]
    page_range: Option<String>,
    #[serde(default)]
    scaling_mode: Option<ScalingMode>,
    #[serde(default)]
    collate: Option<bool>,
}

impl MobilePrintSettingsPatchArgs {
    fn into_patch(self) -> Result<PrintSettingsPatch, String> {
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
struct MobileTimetableAssetOverrideArgs {
    asset_id: String,
    #[serde(default)]
    print_profile: Option<String>,
    #[serde(default)]
    settings: Option<MobilePrintSettingsPatchArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct MobilePlanTimetableDayPrintArgs {
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    week_start_date: Option<String>,
    #[serde(default)]
    weekday: Option<WeekdayInput>,
    #[serde(default)]
    printer: Option<String>,
    #[serde(default)]
    include_already_prepped: bool,
    #[serde(default)]
    exclude_asset_ids: Vec<String>,
    #[serde(default)]
    asset_overrides: Vec<MobileTimetableAssetOverrideArgs>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct MobilePlanTimetableWeekPrintArgs {
    #[serde(default)]
    week_date: Option<String>,
    #[serde(default = "default_true")]
    include_unscheduled: bool,
    #[serde(default)]
    include_already_prepped: bool,
    #[serde(default)]
    printer: Option<String>,
    #[serde(default)]
    exclude_asset_ids: Vec<String>,
    #[serde(default)]
    asset_overrides: Vec<MobileTimetableAssetOverrideArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct MobileAssetPrintItemArgs {
    asset_id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    print_profile: Option<String>,
    #[serde(default)]
    paper_size: Option<PaperSize>,
    #[serde(default)]
    paper_source: Option<PaperSource>,
    #[serde(default)]
    copies: Option<u16>,
    #[serde(default)]
    color_mode: Option<ColorMode>,
    #[serde(default)]
    duplex_mode: Option<DuplexMode>,
    #[serde(default)]
    page_range: Option<String>,
    #[serde(default)]
    scaling_mode: Option<ScalingMode>,
    #[serde(default)]
    collate: Option<bool>,
    #[serde(default)]
    settings: Option<MobilePrintSettingsPatchArgs>,
}

impl MobileAssetPrintItemArgs {
    fn merged_patch(&self) -> Result<PrintSettingsPatch, String> {
        let mut base = match &self.settings {
            Some(s) => MobilePrintSettingsPatchArgs {
                paper_size: s.paper_size,
                paper_source: s.paper_source,
                copies: s.copies,
                color_mode: s.color_mode,
                duplex_mode: s.duplex_mode,
                page_range: s.page_range.clone(),
                scaling_mode: s.scaling_mode,
                collate: s.collate,
            }
            .into_patch()?,
            None => PrintSettingsPatch::default(),
        };
        if let Some(copies) = self.copies {
            if copies == 0 || copies > 999 {
                return Err(format!(
                    "Invalid copies value {copies}: must be between 1 and 999."
                ));
            }
            base.copies = Some(copies);
        }
        if let Some(v) = self.paper_size {
            base.paper_size = Some(v);
        }
        if let Some(v) = self.paper_source {
            base.paper_source = Some(v);
        }
        if let Some(v) = self.color_mode {
            base.color_mode = Some(v);
        }
        if let Some(v) = self.duplex_mode {
            base.duplex_mode = Some(v);
        }
        if let Some(ref v) = self.page_range {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                base.page_range = Some(trimmed.to_string());
            }
        }
        if let Some(v) = self.scaling_mode {
            base.scaling_mode = Some(v);
        }
        if let Some(v) = self.collate {
            base.collate = Some(v);
        }
        Ok(base)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct PlanAssetPrintBatchArgs {
    items: Vec<MobileAssetPrintItemArgs>,
    #[serde(default)]
    printer: Option<String>,
    #[serde(default)]
    week_date: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct MobileSubmitPrintBatchArgs {
    plan_token: String,
    #[serde(default)]
    force: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MobileAlreadyPreppedItem {
    asset_id: String,
    label: String,
    prep_print_state: PrepPrintState,
    default_checked: bool,
    reason: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    slot_contexts: Vec<PrintBatchSlotContext>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MobileSkippedItem {
    id: String,
    asset_id: String,
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_path: Option<String>,
    kind: String,
    reason: String,
    file_exists: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    slot_contexts: Vec<PrintBatchSlotContext>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MobilePlanResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<String>,
    requires_confirmation: bool,
    printer: MobilePrinterSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    week_start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weekday: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    day_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_day_off: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    day_off_reason: Option<String>,
    items: Vec<MobilePlannedPrintItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    already_prepped_excluded: Vec<MobileAlreadyPreppedItem>,
    skipped_items: Vec<MobileSkippedItem>,
    total_estimated_sheets: u32,
    safety_cap_exceeded: bool,
    safety_cap_violations: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    printer_status: Option<MobilePrinterStatusReport>,
    hard_blocks: Vec<String>,
    overrideable_blocks: Vec<String>,
    warnings: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    preflight_fix_hints: Vec<String>,
    preflight_blocked: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MobileSubmitResponse {
    printer_id: String,
    printer_name: String,
    halted_on_error: bool,
    submitted_count: usize,
    failed_count: usize,
    unsent_count: usize,
    outcomes: Vec<MobileBatchItemOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    week_start_date: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    prep_marked_printed_asset_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prep_sync_warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_plan_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_expires_at: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn resolve_mobile_printer(
    backend: &dyn MobilePrintBackend,
    selector: Option<&str>,
) -> Result<MobilePrinterSummary, String> {
    let printers = backend.list_printers()?;

    if let Some(raw) = selector.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = printers.iter().find(|p| {
            p.id == raw
                || p.name.eq_ignore_ascii_case(raw)
                || p.host.eq_ignore_ascii_case(raw)
        }) {
            return Ok(found.clone());
        }
        let available: Vec<&str> = printers.iter().map(|p| p.name.as_str()).collect();
        return Err(if available.is_empty() {
            format!("Printer '{raw}' not found: no mobile printers are provisioned. Sync with your MacBook first.")
        } else {
            format!(
                "Printer '{raw}' not found. Provisioned printers: {}.",
                available.join(", ")
            )
        });
    }

    printers
        .iter()
        .find(|p| p.is_default)
        .or_else(|| printers.first())
        .cloned()
        .ok_or_else(|| {
            "No mobile printers are provisioned. Sync with your paired MacBook to provision printers first.".to_string()
        })
}

fn find_print_profile(vault: &Vault, selector: &str) -> Result<PrintProfile, String> {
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

fn is_office_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("docx" | "doc" | "pptx" | "ppt" | "xlsx" | "xls")
    )
}

fn prep_excluded_reason(state: PrepPrintState) -> &'static str {
    match state {
        PrepPrintState::AlreadyPrinted => "Already marked printed for this Timetable Week.",
        PrepPrintState::AlreadyMade => {
            "Marked Already Made in the Vault (durable classroom copy)."
        }
        PrepPrintState::NoPrintNeeded => "Print Prep Step is disabled or marked no prep needed.",
        PrepPrintState::NeedsPrint => "Needs print.",
    }
}

fn skipped_from_vault_item(item: SkippedPrintBatchItem) -> MobileSkippedItem {
    let kind = match item.reason_kind {
        SkippedVaultAssetReason::MissingFile => "missingFile",
        SkippedVaultAssetReason::NonPrintableKind => "nonPrintableKind",
    };
    MobileSkippedItem {
        id: item.asset_id.clone(),
        asset_id: item.asset_id,
        label: item.title,
        source_path: item.absolute_path,
        kind: kind.to_string(),
        reason: item.reason,
        file_exists: item.file_exists,
        slot_contexts: item.slot_contexts,
    }
}

fn estimate_selected_pages(raw_page_range: Option<&str>, doc_pages: u32) -> Result<u32, String> {
    let Some(raw) = raw_page_range.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(doc_pages.max(1));
    };
    let segments = validate_page_range(raw).map_err(|e| e.to_string())?;
    let mut intervals: Vec<(u32, u32)> = segments
        .iter()
        .filter_map(|seg| {
            let end = seg.end.min(doc_pages.max(seg.end));
            (seg.start <= end).then_some((seg.start, end))
        })
        .collect();
    if intervals.is_empty() {
        return Ok(1);
    }
    intervals.sort_unstable();
    let mut total = 0u32;
    let (mut cur_s, mut cur_e) = intervals[0];
    for (s, e) in intervals.into_iter().skip(1) {
        if s <= cur_e.saturating_add(1) {
            cur_e = cur_e.max(e);
        } else {
            total = total.saturating_add(cur_e.saturating_sub(cur_s).saturating_add(1));
            cur_s = s;
            cur_e = e;
        }
    }
    total = total.saturating_add(cur_e.saturating_sub(cur_s).saturating_add(1));
    Ok(total.max(1))
}

fn estimate_sheets(selected_pages: u32, settings: &PrintSettings) -> u32 {
    let sheets_per_copy = match settings.duplex_mode {
        DuplexMode::OneSided => selected_pages,
        DuplexMode::TwoSidedLongEdge | DuplexMode::TwoSidedShortEdge => selected_pages.div_ceil(2),
    };
    sheets_per_copy.saturating_mul(u32::from(settings.copies))
}

struct PreparedMobileCandidate {
    id: String,
    asset_id: String,
    label: String,
    source_path: String,
    settings: PrintSettings,
    prep_print_state: Option<PrepPrintState>,
    default_checked: Option<bool>,
    slot_contexts: Vec<PrintBatchSlotContext>,
}

#[allow(clippy::too_many_arguments)]
fn build_and_issue_mobile_plan(
    vault: &Vault,
    ctx: &mut MobilePrintingContext,
    printer: MobilePrinterSummary,
    candidates: Vec<PreparedMobileCandidate>,
    already_prepped_excluded: Vec<MobileAlreadyPreppedItem>,
    mut skipped_items: Vec<MobileSkippedItem>,
    date: Option<String>,
    week_start_date: Option<String>,
    weekday: Option<u8>,
    day_name: Option<String>,
    is_day_off: Option<bool>,
    day_off_reason: Option<String>,
) -> ToolCallResult {
    let mut planned_items = Vec::new();
    let mut total_estimated_sheets: u32 = 0;
    let mut safety_cap_violations = Vec::new();
    let mut hard_blocks = Vec::new();

    if !printer.is_auth_ready() {
        hard_blocks.push(if printer.auth_summary.trim().is_empty() {
            format!(
                "Printer '{}' is missing provisioned Konica Minolta authentication. Re-sync with your MacBook.",
                printer.name
            )
        } else {
            printer.auth_summary.clone()
        });
    }

    for candidate in candidates {
        let source = Path::new(&candidate.source_path);
        if !source.is_file() {
            skipped_items.push(MobileSkippedItem {
                id: candidate.id,
                asset_id: candidate.asset_id,
                label: candidate.label,
                source_path: Some(candidate.source_path),
                kind: "missingFile".to_string(),
                reason: "Asset file is missing on device.".to_string(),
                file_exists: false,
                slot_contexts: candidate.slot_contexts,
            });
            continue;
        }

        let printable_path = if is_office_file(source) {
            match ctx.backend.resolve_cached_office_pdf(&candidate.asset_id) {
                Ok(Some(cached)) if cached.is_file() => cached,
                Ok(_) => {
                    skipped_items.push(MobileSkippedItem {
                        id: candidate.id,
                        asset_id: candidate.asset_id,
                        label: candidate.label,
                        source_path: Some(candidate.source_path),
                        kind: "uncachedOfficeAsset".to_string(),
                        reason: "Office file — schedule & sync with Mac to cache PDF".to_string(),
                        file_exists: true,
                        slot_contexts: candidate.slot_contexts,
                    });
                    continue;
                }
                Err(err) => {
                    skipped_items.push(MobileSkippedItem {
                        id: candidate.id,
                        asset_id: candidate.asset_id,
                        label: candidate.label,
                        source_path: Some(candidate.source_path),
                        kind: "conversionFailed".to_string(),
                        reason: err,
                        file_exists: true,
                        slot_contexts: candidate.slot_contexts,
                    });
                    continue;
                }
            }
        } else {
            source.to_path_buf()
        };

        if candidate.settings.copies == 0 || candidate.settings.copies > 999 {
            return ToolCallResult::error(format!(
                "Invalid copies value {} for '{}': must be between 1 and 999.",
                candidate.settings.copies, candidate.label
            ));
        }

        let doc_pages = estimate_file_page_count(&printable_path);
        let selected_pages =
            match estimate_selected_pages(candidate.settings.page_range.as_deref(), doc_pages) {
                Ok(p) => p,
                Err(err) => {
                    return ToolCallResult::error(format!(
                        "Invalid page range for '{}': {err}",
                        candidate.label
                    ));
                }
            };

        let estimated_sheets = estimate_sheets(selected_pages, &candidate.settings);
        total_estimated_sheets = total_estimated_sheets.saturating_add(estimated_sheets);

        if candidate.settings.copies > printer.max_copies_per_item {
            let msg = format!(
                "Item '{}' requests {} copies, exceeding maxCopiesPerItem ({}).",
                candidate.label, candidate.settings.copies, printer.max_copies_per_item
            );
            safety_cap_violations.push(msg.clone());
            hard_blocks.push(msg);
        }

        planned_items.push(MobilePlannedPrintItem {
            id: candidate.id,
            asset_id: candidate.asset_id,
            label: candidate.label,
            source_path: candidate.source_path,
            printable_path: printable_path.to_string_lossy().into_owned(),
            settings: candidate.settings,
            estimated_pages: selected_pages,
            estimated_sheets,
            prep_print_state: candidate.prep_print_state,
            default_checked: candidate.default_checked,
            slot_contexts: candidate.slot_contexts,
        });
    }

    if total_estimated_sheets > printer.max_total_sheets_per_batch {
        let msg = format!(
            "Batch estimates {} total sheets, exceeding maxTotalSheetsPerBatch ({}).",
            total_estimated_sheets, printer.max_total_sheets_per_batch
        );
        safety_cap_violations.push(msg.clone());
        hard_blocks.push(msg);
    }

    let printer_status = match ctx.backend.query_printer_status(&printer.id) {
        Ok(report) => Some(report),
        Err(err) => Some(MobilePrinterStatusReport {
            printer: printer.clone(),
            ipp_configured: printer.ipp_uri.is_some(),
            reachable: false,
            state: "unknown".to_string(),
            accepting_jobs: false,
            queued_job_count: 0,
            state_reasons: Vec::new(),
            alert_descriptions: Vec::new(),
            input_trays: Vec::new(),
            markers: Vec::new(),
            blocking_errors: vec![format!("Printer unreachable: {err}")],
            warnings: Vec::new(),
            fix_hints: Vec::new(),
        }),
    };

    let mut overrideable_blocks = Vec::new();
    let mut warnings = Vec::new();
    let mut preflight_fix_hints = Vec::new();
    if let Some(ref status) = printer_status {
        overrideable_blocks.extend(status.blocking_errors.iter().cloned());
        warnings.extend(status.warnings.iter().cloned());
        preflight_fix_hints.extend(status.fix_hints.iter().cloned());
    }

    let preflight_blocked = !hard_blocks.is_empty() || !overrideable_blocks.is_empty();
    let safety_cap_exceeded = !safety_cap_violations.is_empty();

    let (plan_token, expires_at) = if planned_items.is_empty() {
        (None, None)
    } else {
        let ttl_chrono = chrono::Duration::from_std(ctx.ttl)
            .unwrap_or_else(|_| chrono::Duration::seconds(600));
        let stored = StoredMobilePlan {
            printer: printer.clone(),
            items: planned_items.clone(),
            hard_blocks: hard_blocks.clone(),
            preflight_fix_hints: preflight_fix_hints.clone(),
            vault_root: canonical_vault_root(vault.root()),
            week_start_date: week_start_date.clone(),
            expires_at: Utc::now() + ttl_chrono,
        };
        let (tok, exp) = ctx.issue(stored);
        (Some(tok), Some(exp))
    };

    ToolCallResult::json(&MobilePlanResponse {
        plan_token,
        expires_at,
        requires_confirmation: true,
        printer,
        date,
        week_start_date,
        weekday,
        day_name,
        is_day_off,
        day_off_reason,
        items: planned_items,
        already_prepped_excluded,
        skipped_items,
        total_estimated_sheets,
        safety_cap_exceeded,
        safety_cap_violations,
        printer_status,
        hard_blocks,
        overrideable_blocks,
        warnings,
        preflight_fix_hints,
        preflight_blocked,
    })
}

// ---------------------------------------------------------------------------
// Tool Handlers
// ---------------------------------------------------------------------------

fn handle_mobile_printer_status(
    ctx: &MobilePrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: MobilePrinterStatusArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    let printer = match resolve_mobile_printer(ctx.backend.as_ref(), args.printer.as_deref()) {
        Ok(p) => p,
        Err(msg) => return ToolCallResult::error(msg),
    };

    match ctx.backend.query_printer_status(&printer.id) {
        Ok(report) => {
            let auth_blocked = !report.printer.is_auth_ready();
            let preflight_blocked = auth_blocked || !report.blocking_errors.is_empty();
            ToolCallResult::json(&json!({
                "printer": report.printer,
                "ippConfigured": report.ipp_configured,
                "preflightBlocked": preflight_blocked,
                "hasWarnings": !report.warnings.is_empty(),
                "authBlocked": auth_blocked,
                "status": {
                    "reachable": report.reachable,
                    "state": report.state,
                    "acceptingJobs": report.accepting_jobs,
                    "queuedJobCount": report.queued_job_count,
                    "stateReasons": report.state_reasons,
                    "alertDescriptions": report.alert_descriptions,
                    "inputTrays": report.input_trays,
                    "markers": report.markers,
                    "blockingErrors": report.blocking_errors,
                    "warnings": report.warnings,
                },
                "fixHints": report.fix_hints,
            }))
        }
        Err(err) => ToolCallResult::error(format!("Failed to query printer status: {err}")),
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_mobile_timetable_plan(
    vault: &Vault,
    ctx: &mut MobilePrintingContext,
    resolved: ResolvedVaultPrintBatch,
    printer_selector: Option<&str>,
    exclude_asset_ids: Vec<String>,
    asset_overrides: Vec<MobileTimetableAssetOverrideArgs>,
    include_already_prepped: bool,
    include_day_off_fields: bool,
) -> ToolCallResult {
    let printer = match resolve_mobile_printer(ctx.backend.as_ref(), printer_selector) {
        Ok(p) => p,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let excluded: HashSet<String> = exclude_asset_ids
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let mut overrides_by_asset: HashMap<String, (Option<PrintProfile>, Option<PrintSettingsPatch>)> =
        HashMap::new();
    for entry in asset_overrides {
        let asset_id = entry.asset_id.trim().to_string();
        if asset_id.is_empty() {
            return ToolCallResult::error("asset_overrides[].asset_id cannot be empty.");
        }
        let profile = match entry.print_profile.as_deref() {
            Some(sel) => match find_print_profile(vault, sel) {
                Ok(p) => Some(p),
                Err(msg) => return ToolCallResult::error(msg),
            },
            None => None,
        };
        let patch = match entry.settings {
            Some(raw) => match raw.into_patch() {
                Ok(p) => Some(p),
                Err(msg) => return ToolCallResult::error(msg),
            },
            None => None,
        };
        overrides_by_asset.insert(asset_id, (profile, patch));
    }

    let mut candidates = Vec::new();
    let mut already_prepped_excluded = Vec::new();

    for item in resolved.printable_items {
        if excluded.contains(&item.asset_id) {
            continue;
        }
        if !include_already_prepped && !item.default_checked {
            already_prepped_excluded.push(MobileAlreadyPreppedItem {
                asset_id: item.asset_id,
                label: item.title,
                prep_print_state: item.prep_print_state,
                default_checked: item.default_checked,
                reason: prep_excluded_reason(item.prep_print_state).to_string(),
                slot_contexts: item.slot_contexts,
            });
            continue;
        }
        let mut settings = item.effective_print_settings;
        if let Some((profile_override, patch_override)) = overrides_by_asset.get(&item.asset_id) {
            if let Some(profile) = profile_override {
                settings = profile.to_print_settings();
            }
            if let Some(patch) = patch_override {
                settings = patch.apply_to(&settings);
            }
        }
        candidates.push(PreparedMobileCandidate {
            id: item.asset_id.clone(),
            asset_id: item.asset_id,
            label: item.title,
            source_path: item.absolute_path,
            settings,
            prep_print_state: Some(item.prep_print_state),
            default_checked: Some(item.default_checked),
            slot_contexts: item.slot_contexts,
        });
    }

    let skipped_items: Vec<MobileSkippedItem> = resolved
        .skipped_items
        .into_iter()
        .filter(|item| !excluded.contains(&item.asset_id))
        .map(skipped_from_vault_item)
        .collect();

    build_and_issue_mobile_plan(
        vault,
        ctx,
        printer,
        candidates,
        already_prepped_excluded,
        skipped_items,
        resolved.date,
        resolved.week_start_date,
        resolved.weekday,
        resolved.day_name,
        include_day_off_fields.then_some(resolved.is_day_off),
        if include_day_off_fields {
            resolved.day_off_reason
        } else {
            None
        },
    )
}

fn handle_mobile_plan_timetable_day_print(
    vault: &Vault,
    ctx: &mut MobilePrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: MobilePlanTimetableDayPrintArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    let resolved = match (
        args.date.as_deref(),
        args.week_start_date.as_deref(),
        args.weekday,
    ) {
        (Some(date), None, None) => vault.resolve_timetable_date_print_batch(date),
        (None, Some(week_raw), Some(WeekdayInput(weekday))) => {
            let week_start = match parse_required_week_date(week_raw, "week_start_date") {
                Ok(w) => w,
                Err(msg) => return ToolCallResult::error(msg),
            };
            vault.resolve_timetable_day_print_batch(&week_start, weekday)
        }
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
            return ToolCallResult::error(
                "Provide either 'date' OR ('week_start_date' and 'weekday'), not both.",
            );
        }
        _ => {
            return ToolCallResult::error(
                "Provide either 'date' (YYYY-MM-DD) OR both 'week_start_date' and 'weekday'.",
            );
        }
    };

    let resolved = match resolved {
        Ok(batch) => batch,
        Err(err) => return ToolCallResult::error(format!("Failed to resolve Timetable day: {err}")),
    };

    finalize_mobile_timetable_plan(
        vault,
        ctx,
        resolved,
        args.printer.as_deref(),
        args.exclude_asset_ids,
        args.asset_overrides,
        args.include_already_prepped,
        true,
    )
}

fn handle_mobile_plan_timetable_week_print(
    vault: &Vault,
    ctx: &mut MobilePrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: MobilePlanTimetableWeekPrintArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    let normalized_week_date = match parse_optional_week_date(args.week_date.as_deref(), "week_date")
    {
        Ok(date) => date,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let resolved = match vault
        .resolve_timetable_week_print_batch(normalized_week_date.as_deref(), args.include_unscheduled)
    {
        Ok(batch) => batch,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to resolve Timetable Week: {err}"))
        }
    };

    finalize_mobile_timetable_plan(
        vault,
        ctx,
        resolved,
        args.printer.as_deref(),
        args.exclude_asset_ids,
        args.asset_overrides,
        args.include_already_prepped,
        false,
    )
}

fn handle_mobile_plan_asset_print_batch(
    vault: &Vault,
    ctx: &mut MobilePrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: PlanAssetPrintBatchArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    if args.items.is_empty() {
        return ToolCallResult::error("items must contain at least one asset_id.");
    }

    let normalized_week_date = match parse_optional_week_date(args.week_date.as_deref(), "week_date")
    {
        Ok(date) => date,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let printer = match resolve_mobile_printer(ctx.backend.as_ref(), args.printer.as_deref()) {
        Ok(p) => p,
        Err(msg) => return ToolCallResult::error(msg),
    };

    struct LoadedAssetEntry {
        idx: usize,
        asset: Asset,
        label_override: Option<String>,
        profile: Option<PrintProfile>,
        patch: PrintSettingsPatch,
    }

    let mut loaded = Vec::with_capacity(args.items.len());
    for (idx, item) in args.items.into_iter().enumerate() {
        let trimmed_id = item.asset_id.trim().to_string();
        if trimmed_id.is_empty() {
            return ToolCallResult::error(format!("items[{idx}].asset_id cannot be empty."));
        }
        let asset = match vault.get_asset(&trimmed_id) {
            Ok(a) => a,
            Err(err) => {
                return ToolCallResult::error(format!(
                    "Failed to load Asset '{trimmed_id}': {err}"
                ));
            }
        };
        let profile = match item.print_profile.as_deref() {
            Some(sel) => match find_print_profile(vault, sel) {
                Ok(p) => Some(p),
                Err(msg) => return ToolCallResult::error(msg),
            },
            None => None,
        };
        let patch = match item.merged_patch() {
            Ok(p) => p,
            Err(msg) => return ToolCallResult::error(msg),
        };
        let label_override = item
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        loaded.push(LoadedAssetEntry {
            idx,
            asset,
            label_override,
            profile,
            patch,
        });
    }

    let asset_refs: Vec<&Asset> = loaded.iter().map(|e| &e.asset).collect();
    let prep_states_by_asset =
        match vault.load_week_prep_print_states(&asset_refs, normalized_week_date.as_deref()) {
            Ok(map) => map,
            Err(err) => {
                return ToolCallResult::error(format!(
                    "Failed to load weekly Prep Checklist print states: {err}"
                ));
            }
        };

    let mut candidates = Vec::new();
    let mut skipped_items = Vec::new();

    for entry in loaded {
        match classify_vault_asset_for_print(vault, &entry.asset, Vec::new()) {
            Ok(resolved) => {
                let base = match entry.profile {
                    Some(p) => p.to_print_settings(),
                    None => resolved.effective_print_settings,
                };
                let settings = entry.patch.apply_to(&base);
                let prep_state = prep_states_by_asset
                    .get(&resolved.asset_id)
                    .copied()
                    .unwrap_or(resolved.prep_print_state);
                let default_checked = prep_state == PrepPrintState::NeedsPrint;
                candidates.push(PreparedMobileCandidate {
                    id: format!("asset-{}-{}", entry.idx + 1, resolved.asset_id),
                    asset_id: resolved.asset_id,
                    label: entry.label_override.unwrap_or(resolved.title),
                    source_path: resolved.absolute_path,
                    settings,
                    prep_print_state: Some(prep_state),
                    default_checked: Some(default_checked),
                    slot_contexts: Vec::new(),
                });
            }
            Err(skipped) => {
                skipped_items.push(skipped_from_vault_item(skipped));
            }
        }
    }

    build_and_issue_mobile_plan(
        vault,
        ctx,
        printer,
        candidates,
        Vec::new(),
        skipped_items,
        None,
        normalized_week_date,
        None,
        None,
        None,
        None,
    )
}

fn handle_mobile_submit_print_batch(
    vault: &mut Vault,
    ctx: &mut MobilePrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: MobileSubmitPrintBatchArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    let token = args.plan_token.trim();
    if token.is_empty() {
        return ToolCallResult::error("plan_token is required and cannot be empty.");
    }

    // Validate token, hard blocks, and overrideable preflight BEFORE consuming the token.
    let plan_ref = match ctx.inspect(token, vault.root()) {
        Ok(plan) => plan,
        Err(MobilePlanTokenError::Unknown) => {
            return ToolCallResult::error(format!(
                "Unknown plan_token '{token}'. Run plan_timetable_day_print, plan_timetable_week_print, or plan_asset_print_batch first."
            ));
        }
        Err(MobilePlanTokenError::AlreadyConsumed) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' has already been consumed. Create a new plan or use the retry_plan_token if a previous submission halted."
            ));
        }
        Err(MobilePlanTokenError::Expired) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' has expired. Re-run plan_timetable_day_print, plan_timetable_week_print, or plan_asset_print_batch to get a fresh token."
            ));
        }
        Err(MobilePlanTokenError::VaultMismatch) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' belongs to a different Vault."
            ));
        }
    };

    if plan_ref.items.is_empty() {
        return ToolCallResult::error("Cannot submit print batch: plan contains no printable items.");
    }

    // Hard blocks (missing/invalid KM auth, invalid page ranges, safety caps) can NEVER be overridden.
    if !plan_ref.hard_blocks.is_empty() {
        return ToolCallResult::error(format!(
            "Hard preflight block (cannot be overridden with force=true): {}",
            plan_ref.hard_blocks.join("; ")
        ));
    }

    // Re-run live printer status & auth preflight BEFORE consuming the token so a copier that
    // went offline/stopped or lost auth after planning (or before a retry_plan_token) is caught.
    let mut live_fix_hints = plan_ref.preflight_fix_hints.clone();
    let live_overrideable_blocks = match ctx.backend.query_printer_status(&plan_ref.printer.id) {
        Ok(live_status) => {
            if !live_status.printer.is_auth_ready() {
                let auth_msg = if live_status.printer.auth_summary.trim().is_empty() {
                    format!(
                        "Printer '{}' is missing provisioned Konica Minolta authentication. Re-sync with your MacBook.",
                        live_status.printer.name
                    )
                } else {
                    live_status.printer.auth_summary.clone()
                };
                return ToolCallResult::error(format!(
                    "Hard preflight block (cannot be overridden with force=true): {auth_msg}"
                ));
            }
            if !live_status.fix_hints.is_empty() {
                live_fix_hints = live_status.fix_hints;
            }
            live_status.blocking_errors
        }
        Err(err) => vec![format!("Printer unreachable: {err}")],
    };

    if !live_overrideable_blocks.is_empty() && !args.force {
        let reason = live_overrideable_blocks.join("; ");
        let hints_suffix = if live_fix_hints.is_empty() {
            String::new()
        } else {
            format!(" How to fix: {}", live_fix_hints.join(" "))
        };
        return ToolCallResult::error(format!(
            "Printer preflight blocked: {}.{hints_suffix} Resolve the printer issue or re-call submit_print_batch with force=true.",
            reason.trim_end_matches('.')
        ));
    }

    let consumed = match ctx.consume(token, vault.root()) {
        Ok(plan) => plan,
        Err(MobilePlanTokenError::AlreadyConsumed) => {
            return ToolCallResult::error(format!("plan_token '{token}' has already been consumed."));
        }
        Err(MobilePlanTokenError::Expired) => {
            return ToolCallResult::error(format!("plan_token '{token}' has expired."));
        }
        Err(MobilePlanTokenError::VaultMismatch) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' belongs to a different Vault."
            ));
        }
        Err(MobilePlanTokenError::Unknown) => {
            return ToolCallResult::error(format!("Unknown plan_token '{token}'."));
        }
    };

    let request = MobileSubmitBatchRequest {
        printer: consumed.printer.clone(),
        items: consumed.items.clone(),
        force: args.force,
    };

    let report = match ctx.backend.submit_batch(&request) {
        Ok(r) => r,
        Err(err) => return ToolCallResult::error(format!("Failed to submit print batch: {err}")),
    };

    // Auto-mark `print` Prep Step completed for submitted Vault Assets when bound to a Timetable Week.
    let mut submitted_asset_ids = Vec::new();
    let mut seen_submitted = HashSet::new();
    for outcome in &report.outcomes {
        if outcome.status == MobileBatchItemStatus::Submitted
            && seen_submitted.insert(outcome.asset_id.clone())
        {
            submitted_asset_ids.push(outcome.asset_id.clone());
        }
    }

    let mut prep_marked_printed_asset_ids = Vec::new();
    let mut prep_sync_warning = None;
    if let Some(ref week_start) = consumed.week_start_date {
        if !submitted_asset_ids.is_empty() {
            match vault.mark_week_assets_printed_with_report(MarkWeekAssetsPrintedInput {
                week_start_date: week_start.clone(),
                asset_ids: submitted_asset_ids.clone(),
            }) {
                Ok(res) => {
                    prep_marked_printed_asset_ids = res.marked_asset_ids;
                }
                Err(err) => {
                    prep_sync_warning = Some(format!(
                        "Print jobs were submitted, but syncing Prep Checklist completion failed: {err}"
                    ));
                }
            }
        }
    }

    // Issue a fresh retry_plan_token containing ONLY Failed + Unsent items on mid-batch halt.
    let (retry_plan_token, retry_expires_at) = if report.halted_on_error {
        let remaining_ids: HashSet<&str> = report
            .outcomes
            .iter()
            .filter(|o| {
                matches!(
                    o.status,
                    MobileBatchItemStatus::Failed | MobileBatchItemStatus::Unsent
                )
            })
            .map(|o| o.id.as_str())
            .collect();
        let remaining_items: Vec<MobilePlannedPrintItem> = consumed
            .items
            .iter()
            .filter(|item| remaining_ids.contains(item.id.as_str()))
            .cloned()
            .collect();
        if remaining_items.is_empty() {
            (None, None)
        } else {
            let ttl_chrono = chrono::Duration::from_std(ctx.ttl)
                .unwrap_or_else(|_| chrono::Duration::seconds(600));
            let retry_plan = StoredMobilePlan {
                printer: consumed.printer,
                items: remaining_items,
                hard_blocks: Vec::new(),
                preflight_fix_hints: Vec::new(),
                vault_root: consumed.vault_root,
                week_start_date: consumed.week_start_date.clone(),
                expires_at: Utc::now() + ttl_chrono,
            };
            let (tok, exp) = ctx.issue(retry_plan);
            (Some(tok), Some(exp))
        }
    } else {
        (None, None)
    };

    let submitted_count = report
        .outcomes
        .iter()
        .filter(|o| o.status == MobileBatchItemStatus::Submitted)
        .count();
    let failed_count = report
        .outcomes
        .iter()
        .filter(|o| o.status == MobileBatchItemStatus::Failed)
        .count();
    let unsent_count = report
        .outcomes
        .iter()
        .filter(|o| o.status == MobileBatchItemStatus::Unsent)
        .count();

    ToolCallResult::json(&MobileSubmitResponse {
        printer_id: report.printer_id,
        printer_name: report.printer_name,
        halted_on_error: report.halted_on_error,
        submitted_count,
        failed_count,
        unsent_count,
        outcomes: report.outcomes,
        week_start_date: consumed.week_start_date,
        prep_marked_printed_asset_ids,
        prep_sync_warning,
        retry_plan_token,
        retry_expires_at,
    })
}
