use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use cubby_print::{
    default_app_cache_dir, inspect_printer_preflight, prepare_batch, query_printer_status,
    submit_batch, BatchItemInput, BatchItemOutcome, BatchItemStatus, BatchPlan, ColorMode,
    CupsQueueState, DuplexMode, LocalPrinterConfigStore, MacOsPrintRuntime, OfficePdfCache,
    PaperSize, PaperSource, PrepareBatchOptions, PresetAuthInspection, PrintRuntime, PrintSettings,
    PrintSettingsPatch, PrinterConfig, PrinterStatus, ScalingMode, SkippedBatchItem,
    SkippedItemKind, SubmitBatchOptions, DEFAULT_IPP_TIMEOUT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::timetable::parsing::{
    parse_optional_week_date, parse_required_week_date, weekday_json_schema, WeekdayInput,
};
use crate::vault::{
    classify_vault_asset_for_print, Asset, MarkWeekAssetsPrintedInput, PrepPrintState,
    PrintBatchSlotContext, PrintProfile, ResolvedVaultPrintBatch, SkippedPrintBatchItem,
    SkippedVaultAssetReason, Vault,
};

pub const DEFAULT_PLAN_TOKEN_TTL: Duration = Duration::from_secs(600);

/// Subdirectory under the shared out-of-Vault macOS app cache directory
/// (`~/Library/Caches/com.lessonvault.app/mcp-print-plans`) used to persist short-lived
/// single-use MCP print batch plans across stateless/restarted stdio server processes.
pub const PLAN_TOKEN_STORE_SUBDIR: &str = "mcp-print-plans";

/// How long `.consumed` marker files are retained after expiry so duplicate submissions
/// return `AlreadyConsumed` rather than `Unknown` before being pruned.
const CONSUMED_MARKER_RETENTION_SECS: i64 = 3600;
const STALE_TEMP_FILE_AGE: Duration = Duration::from_secs(3600);
const PLAN_RECORD_VERSION: u32 = 1;

pub const PRINTING_TOOL_NAMES: &[&str] = &[
    "printer_status",
    "list_print_profiles",
    "plan_timetable_day_print",
    "plan_timetable_week_print",
    "plan_file_print_batch",
    "submit_print_batch",
];

/// Disk-backed store for short-lived, single-use print batch plan tokens.
///
/// Persists pending plans outside any Vault under the shared OS app cache directory so
/// `plan_*` and `submit_print_batch` work reliably even when an MCP client spawns a fresh
/// `lesson-vault-mcp` process per tool call or restarts the server between turns.
/// Single-use consumption is enforced atomically across processes via exclusive creation
/// (`O_CREAT | O_EXCL`) of a `<token>.consumed` marker file.
#[derive(Debug, Clone)]
pub struct PlanTokenStore {
    dir: PathBuf,
    ttl: Duration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPlanRecord {
    #[serde(default = "default_plan_record_version")]
    version: u32,
    plan: BatchPlan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vault_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    week_start_date: Option<String>,
    #[serde(default)]
    item_asset_ids: HashMap<String, String>,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConsumedPlanMarker {
    #[serde(default = "default_plan_record_version")]
    version: u32,
    consumed_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

fn default_plan_record_version() -> u32 {
    PLAN_RECORD_VERSION
}

#[derive(Debug, Clone)]
pub struct ConsumedPlan {
    pub plan: BatchPlan,
    pub week_start_date: Option<String>,
    pub item_asset_ids: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanTokenError {
    Unknown,
    AlreadyConsumed,
    Expired,
    VaultMismatch,
    Storage(String),
}

fn is_valid_plan_token(token: &str) -> bool {
    token
        .strip_prefix("print-plan-")
        .and_then(|suffix| Uuid::parse_str(suffix).ok())
        .is_some()
}

fn canonical_vault_root_string(vault_root: &Path) -> String {
    fs::canonicalize(vault_root)
        .unwrap_or_else(|_| vault_root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn open_private_new_file(path: &Path) -> io::Result<fs::File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

impl PlanTokenStore {
    pub fn default_location(ttl: Duration) -> Self {
        Self::new_in_dir(default_app_cache_dir().join(PLAN_TOKEN_STORE_SUBDIR), ttl)
    }

    pub fn new(ttl: Duration) -> Self {
        Self::default_location(ttl)
    }

    pub fn new_in_dir(dir: impl Into<PathBuf>, ttl: Duration) -> Self {
        Self {
            dir: dir.into(),
            ttl,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn set_dir(&mut self, dir: impl Into<PathBuf>) {
        self.dir = dir.into();
    }

    pub fn set_ttl(&mut self, ttl: Duration) {
        self.ttl = ttl;
    }

    fn plan_path(&self, token: &str) -> PathBuf {
        self.dir.join(format!("{token}.json"))
    }

    fn consumed_path(&self, token: &str) -> PathBuf {
        self.dir.join(format!("{token}.consumed"))
    }

    fn prune_stale_files(&self, now: DateTime<Utc>) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };

        let retention = chrono::Duration::seconds(CONSUMED_MARKER_RETENTION_SECS);
        let sys_now = SystemTime::now();

        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };

            if name.starts_with('.') && name.contains(".tmp.") {
                let is_stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|mtime| sys_now.duration_since(mtime).ok())
                    .is_some_and(|age| age >= STALE_TEMP_FILE_AGE);
                if is_stale {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }

            if name.ends_with(".json") {
                match fs::read_to_string(&path)
                    .ok()
                    .and_then(|raw| serde_json::from_str::<StoredPlanRecord>(&raw).ok())
                {
                    Some(record) if now >= record.expires_at => {
                        let _ = fs::remove_file(&path);
                    }
                    None => {
                        let is_stale = entry
                            .metadata()
                            .and_then(|m| m.modified())
                            .ok()
                            .and_then(|mtime| sys_now.duration_since(mtime).ok())
                            .is_some_and(|age| age >= STALE_TEMP_FILE_AGE);
                        if is_stale {
                            let _ = fs::remove_file(&path);
                        }
                    }
                    _ => {}
                }
                continue;
            }

            if name.ends_with(".consumed") {
                let expired_marker = match fs::read_to_string(&path)
                    .ok()
                    .and_then(|raw| serde_json::from_str::<ConsumedPlanMarker>(&raw).ok())
                {
                    Some(marker) => now >= marker.expires_at + retention,
                    None => entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|mtime| sys_now.duration_since(mtime).ok())
                        .is_some_and(|age| age >= STALE_TEMP_FILE_AGE),
                };
                if expired_marker {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }

    fn load_record(
        &self,
        token: &str,
        expected_vault_root: Option<&Path>,
    ) -> Result<StoredPlanRecord, PlanTokenError> {
        if !is_valid_plan_token(token) {
            return Err(PlanTokenError::Unknown);
        }

        let consumed_path = self.consumed_path(token);
        if consumed_path.exists() {
            return Err(PlanTokenError::AlreadyConsumed);
        }

        let plan_path = self.plan_path(token);
        let raw = match fs::read_to_string(&plan_path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if consumed_path.exists() {
                    return Err(PlanTokenError::AlreadyConsumed);
                }
                return Err(PlanTokenError::Unknown);
            }
            Err(err) => {
                return Err(PlanTokenError::Storage(format!(
                    "Failed to read stored print plan '{token}': {err}"
                )));
            }
        };

        let record: StoredPlanRecord = serde_json::from_str(&raw).map_err(|err| {
            PlanTokenError::Storage(format!(
                "Stored print plan '{token}' is corrupted: {err}"
            ))
        })?;

        if let (Some(stored_root), Some(expected_root)) =
            (record.vault_root.as_deref(), expected_vault_root)
        {
            if stored_root != canonical_vault_root_string(expected_root) {
                return Err(PlanTokenError::VaultMismatch);
            }
        }

        if Utc::now() >= record.expires_at {
            return Err(PlanTokenError::Expired);
        }

        Ok(record)
    }

    pub fn issue(&mut self, plan: BatchPlan) -> Result<(String, String), String> {
        self.issue_with_prep_context(plan, None, None, HashMap::new())
    }

    pub fn issue_with_prep_context(
        &mut self,
        plan: BatchPlan,
        vault_root: Option<&Path>,
        week_start_date: Option<String>,
        item_asset_ids: HashMap<String, String>,
    ) -> Result<(String, String), String> {
        fs::create_dir_all(&self.dir).map_err(|err| {
            format!(
                "Failed to create MCP print plan cache directory {}: {err}",
                self.dir.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700));
        }

        let now = Utc::now();
        self.prune_stale_files(now);

        let token = format!("print-plan-{}", Uuid::new_v4());
        let ttl_chrono =
            chrono::Duration::from_std(self.ttl).unwrap_or_else(|_| chrono::Duration::seconds(600));
        let expires_at = now + ttl_chrono;
        let expires_at_rfc3339 = expires_at.to_rfc3339();

        let record = StoredPlanRecord {
            version: PLAN_RECORD_VERSION,
            plan,
            vault_root: vault_root.map(canonical_vault_root_string),
            week_start_date,
            item_asset_ids,
            expires_at,
        };
        let bytes = serde_json::to_vec(&record)
            .map_err(|err| format!("Failed to serialize print plan '{token}': {err}"))?;

        let tmp_path = self.dir.join(format!(".{token}.tmp.{}", Uuid::new_v4()));
        {
            let mut file = open_private_new_file(&tmp_path).map_err(|err| {
                format!(
                    "Failed to create temporary print plan file {}: {err}",
                    tmp_path.display()
                )
            })?;
            if let Err(err) = file.write_all(&bytes) {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!(
                    "Failed to write temporary print plan file {}: {err}",
                    tmp_path.display()
                ));
            }
        }

        let plan_path = self.plan_path(&token);
        if let Err(err) = fs::rename(&tmp_path, &plan_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "Failed to persist print plan '{}': {err}",
                plan_path.display()
            ));
        }

        Ok((token, expires_at_rfc3339))
    }

    pub fn inspect(
        &self,
        token: &str,
        expected_vault_root: Option<&Path>,
    ) -> Result<BatchPlan, PlanTokenError> {
        self.load_record(token, expected_vault_root)
            .map(|record| record.plan)
    }

    pub fn consume(
        &mut self,
        token: &str,
        expected_vault_root: Option<&Path>,
    ) -> Result<ConsumedPlan, PlanTokenError> {
        let record = self.load_record(token, expected_vault_root)?;

        // Atomically claim the token across processes via O_CREAT | O_EXCL before removing the
        // plan file so concurrent `submit_print_batch` calls can never double-print.
        let consumed_path = self.consumed_path(token);
        let mut marker_file = match open_private_new_file(&consumed_path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                return Err(PlanTokenError::AlreadyConsumed);
            }
            Err(err) => {
                return Err(PlanTokenError::Storage(format!(
                    "Failed to lock single-use print plan '{token}': {err}"
                )));
            }
        };

        let marker = ConsumedPlanMarker {
            version: PLAN_RECORD_VERSION,
            consumed_at: Utc::now(),
            expires_at: record.expires_at,
        };
        if let Ok(bytes) = serde_json::to_vec(&marker) {
            let _ = marker_file.write_all(&bytes);
        }
        drop(marker_file);

        let _ = fs::remove_file(self.plan_path(token));

        Ok(ConsumedPlan {
            plan: record.plan,
            week_start_date: record.week_start_date,
            item_asset_ids: record.item_asset_ids,
        })
    }
}

/// Runtime dependencies and session state for MCP printing tools.
pub struct PrintingContext {
    pub runtime: Arc<dyn PrintRuntime>,
    pub printer_store: LocalPrinterConfigStore,
    pub office_cache: Option<OfficePdfCache>,
    pub plan_store: PlanTokenStore,
}

impl Default for PrintingContext {
    fn default() -> Self {
        Self {
            runtime: Arc::new(MacOsPrintRuntime),
            printer_store: LocalPrinterConfigStore::default_location(),
            office_cache: None,
            plan_store: PlanTokenStore::default_location(DEFAULT_PLAN_TOKEN_TTL),
        }
    }
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        printer_status_tool_definition(),
        list_print_profiles_tool_definition(),
        plan_timetable_day_print_tool_definition(),
        plan_timetable_week_print_tool_definition(),
        plan_file_print_batch_tool_definition(),
        submit_print_batch_tool_definition(),
    ]
}

pub fn call_tool(
    vault: &mut Vault,
    ctx: &mut PrintingContext,
    name: &str,
    arguments: Value,
) -> Option<ToolCallResult> {
    match name {
        "printer_status" => Some(handle_printer_status(ctx, arguments)),
        "list_print_profiles" => Some(handle_list_print_profiles(vault, arguments)),
        "plan_timetable_day_print" => Some(handle_plan_timetable_day_print(vault, ctx, arguments)),
        "plan_timetable_week_print" => Some(handle_plan_timetable_week_print(vault, ctx, arguments)),
        "plan_file_print_batch" => Some(handle_plan_file_print_batch(vault, ctx, arguments)),
        "submit_print_batch" => Some(handle_submit_print_batch(vault, ctx, arguments)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Tool Definitions & Strict JSON Schemas
// ---------------------------------------------------------------------------

fn print_settings_patch_json_schema() -> Value {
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
                "description": "Optional CUPS page range syntax (e.g. '1-3,5')."
            },
            "scaling_mode": {
                "type": "string",
                "enum": ["fitToPage", "actualSize"],
                "description": "Scaling mode: 'fitToPage' or 'actualSize'."
            },
            "collate": {
                "type": "boolean",
                "description": "Whether to collate multi-copy jobs (also enables C458 jog-offset when copies > 1)."
            }
        },
        "additionalProperties": false
    })
}

fn printer_status_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "printer_status".to_string(),
        description: "Query live IPP printer telemetry (state, alerts, paper tray levels, toner levels, queued job count, blocking errors, and non-blocking warnings) for the default or a named printer from the shared local printer configuration.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "printer": {
                    "type": "string",
                    "description": "Optional printer ID, display name, or CUPS queue name. Omit to query the default configured printer."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn list_print_profiles_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_print_profiles".to_string(),
        description: "List all Print Profiles stored in the Vault with their IDs, names, print settings (paper size, tray, copies, color, duplex, scaling), and linked Asset counts so they can be referenced by ID or name when planning print batches.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn asset_overrides_json_schema() -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "asset_id": {
                    "type": "string",
                    "description": "Asset ID to override for this print run."
                },
                "print_profile": {
                    "type": "string",
                    "description": "Optional Vault Print Profile ID or name to use as base settings for this Asset."
                },
                "settings": print_settings_patch_json_schema()
            },
            "required": ["asset_id"],
            "additionalProperties": false
        },
        "description": "Optional per-Asset setting overrides or Print Profile swaps for this run only."
    })
}

fn plan_timetable_day_print_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "plan_timetable_day_print".to_string(),
        description: "Print a Timetable day's scheduled Assets (read-only planning step 1 of 2 before submit_print_batch). Resolves active Slots chronologically (respecting Days Off and hidden rows, excluding the Unscheduled Tray), expands Lessons and Asset Groups, deduplicates Assets with Slot badges, annotates each Asset's prepPrintState (needsPrint, alreadyPrinted, alreadyMade, noPrintNeeded), excludes already-prepped/no-print Assets by default (unless include_already_prepped=true, reporting excluded items in alreadyPreppedExcluded), applies each Asset's Print Profile and optional per-run overrides/exclusions, validates/converts Office files, estimates total sheets, checks live IPP preflight, lists skipped items, and returns a short-lived single-use plan_token bound to that Timetable Week for submit_print_batch. Never prints directly.".to_string(),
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
                    "description": "Optional target printer ID, display name, or CUPS queue name (defaults to default configured printer)."
                },
                "include_already_prepped": {
                    "type": "boolean",
                    "description": "When false (default), excludes Assets that are alreadyPrinted for this week, Already Made, or noPrintNeeded (listing them in alreadyPreppedExcluded). Set true to include them for intentional reprinting."
                },
                "exclude_asset_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of Asset IDs to exclude from this print batch."
                },
                "asset_overrides": asset_overrides_json_schema()
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn plan_timetable_week_print_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "plan_timetable_week_print".to_string(),
        description: "Print a Timetable Week's printable Assets (read-only planning step 1 of 2 before submit_print_batch) across active non-Day-Off weekdays (and optionally the Unscheduled Tray, included by default). Deduplicates Assets chronologically with Slot badges, annotates each Asset's prepPrintState, excludes alreadyPrinted / Already Made / noPrintNeeded Assets by default (reporting them in alreadyPreppedExcluded unless include_already_prepped=true), checks live IPP preflight, and returns a short-lived single-use plan_token bound to that Timetable Week so submit_print_batch automatically marks Print completed for submitted Assets. Never prints directly.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within the target Timetable Week (normalized to Monday). Defaults to the current local week when omitted."
                },
                "include_unscheduled": {
                    "type": "boolean",
                    "description": "Whether to include printable Assets from the week's Unscheduled Tray. Defaults to true."
                },
                "include_already_prepped": {
                    "type": "boolean",
                    "description": "When false (default), excludes Assets that are alreadyPrinted for this week, Already Made, or noPrintNeeded (listing them in alreadyPreppedExcluded). Set true to include them for intentional reprinting."
                },
                "printer": {
                    "type": "string",
                    "description": "Optional target printer ID, display name, or CUPS queue name (defaults to default configured printer)."
                },
                "exclude_asset_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of Asset IDs to exclude from this print batch."
                },
                "asset_overrides": asset_overrides_json_schema()
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn plan_file_print_batch_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "plan_file_print_batch".to_string(),
        description: "Print specific Vault Assets (by asset_id) and/or local file paths (read-only planning step 1 of 2 before submit_print_batch). Resolves Print Profiles and per-item settings, optionally evaluates prepPrintState against a Timetable Week (via week_date) so submit_print_batch auto-marks Print done for submitted Vault Assets, validates/converts Office files, estimates total sheets, checks live IPP preflight, lists skipped items, and returns a short-lived single-use plan_token for submit_print_batch. Never prints directly.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "type": "object",
                        "properties": {
                            "file_path": {
                                "type": "string",
                                "description": "Absolute path to a local PDF, image, or Office file. Mutually exclusive with 'asset_id'."
                            },
                            "asset_id": {
                                "type": "string",
                                "description": "Vault Asset ID to print. Mutually exclusive with 'file_path'."
                            },
                            "label": {
                                "type": "string",
                                "description": "Optional display label for this item."
                            },
                            "print_profile": {
                                "type": "string",
                                "description": "Optional Vault Print Profile ID or name to apply as base settings."
                            },
                            "settings": print_settings_patch_json_schema()
                        },
                        "additionalProperties": false
                    },
                    "description": "One or more local files and/or Vault Asset IDs to prepare for printing."
                },
                "printer": {
                    "type": "string",
                    "description": "Optional target printer ID, display name, or CUPS queue name (defaults to default configured printer)."
                },
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within a Timetable Week (normalized to Monday). When provided, Vault Asset items are annotated with their weekly prepPrintState and submit_print_batch will automatically mark their Print Prep Step completed for that week."
                }
            },
            "required": ["items"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn submit_print_batch_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "submit_print_batch".to_string(),
        description: "Send/submit a planned print batch to the physical printer via CUPS (step 2 of 2 after plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch) using its short-lived single-use plan_token. Always show the resolved plan (files, settings, total sheets, warnings) to the user and get confirmation before calling this tool. Enforces per-item copy and per-batch sheet safety caps, refuses submission when IPP preflight is blocking unless force=true is explicitly passed, halts on the first CUPS error, automatically marks the 'print' Prep Step completed in the Vault for any submitted Vault Assets when the plan is bound to a Timetable Week (never auto-flipping Already Made), and returns a fresh retry_plan_token for any failed/unsent items.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "plan_token": {
                    "type": "string",
                    "description": "Single-use unexpired plan_token returned by plan_timetable_day_print, plan_timetable_week_print, plan_file_print_batch, or a previous submit_print_batch retry_plan_token."
                },
                "force": {
                    "type": "boolean",
                    "description": "When true, overrides blocking IPP preflight errors (such as printer offline or stopped) and spools jobs to CUPS anyway. Does not bypass copy/sheet safety caps."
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
// Argument & Response Types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct PrinterStatusArgs {
    #[serde(default)]
    printer: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct EmptyArgs {}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct PrintSettingsPatchArgs {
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

impl PrintSettingsPatchArgs {
    fn into_patch(self) -> Result<PrintSettingsPatch, String> {
        if let Some(copies) = self.copies {
            if copies == 0 || copies > 999 {
                return Err(format!("Invalid copies value {copies}: must be between 1 and 999."));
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
struct TimetableAssetOverrideArgs {
    asset_id: String,
    #[serde(default)]
    print_profile: Option<String>,
    #[serde(default)]
    settings: Option<PrintSettingsPatchArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct PlanTimetableDayPrintArgs {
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
    asset_overrides: Vec<TimetableAssetOverrideArgs>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct PlanTimetableWeekPrintArgs {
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
    asset_overrides: Vec<TimetableAssetOverrideArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct FilePrintItemArgs {
    #[serde(default)]
    file_path: Option<String>,
    #[serde(default)]
    asset_id: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    print_profile: Option<String>,
    #[serde(default)]
    settings: Option<PrintSettingsPatchArgs>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct PlanFilePrintBatchArgs {
    items: Vec<FilePrintItemArgs>,
    #[serde(default)]
    printer: Option<String>,
    #[serde(default)]
    week_date: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct SubmitPrintBatchArgs {
    plan_token: String,
    #[serde(default)]
    force: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpPrinterSummary {
    id: String,
    name: String,
    cups_queue: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ipp_uri: Option<String>,
    is_default: bool,
    max_copies_per_item: u16,
    max_total_sheets_per_batch: u32,
}

impl From<&PrinterConfig> for McpPrinterSummary {
    fn from(p: &PrinterConfig) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            cups_queue: p.cups_queue.clone(),
            ipp_uri: p.ipp_uri.clone(),
            is_default: p.is_default,
            max_copies_per_item: p.max_copies_per_item,
            max_total_sheets_per_batch: p.max_total_sheets_per_batch,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpPlannedItem {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    asset_id: Option<String>,
    label: String,
    source_path: String,
    printable_path: String,
    settings: PrintSettings,
    estimated_pages: u32,
    estimated_sheets: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    prep_print_state: Option<PrepPrintState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default_checked: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    slot_contexts: Vec<PrintBatchSlotContext>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpAlreadyPreppedItem {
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
struct McpSkippedItem {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    asset_id: Option<String>,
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
struct McpPlanResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<String>,
    printer: McpPrinterSummary,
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
    items: Vec<McpPlannedItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    already_prepped_excluded: Vec<McpAlreadyPreppedItem>,
    skipped_items: Vec<McpSkippedItem>,
    total_estimated_sheets: u32,
    safety_cap_exceeded: bool,
    safety_cap_violations: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    printer_status: Option<PrinterStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    auth_inspection: Option<PresetAuthInspection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cups_queue_state: Option<CupsQueueState>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    preflight_fix_hints: Vec<String>,
    preflight_blocked: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpSubmitResponse {
    printer_id: String,
    printer_name: String,
    halted_on_error: bool,
    submitted_count: usize,
    failed_count: usize,
    unsent_count: usize,
    outcomes: Vec<BatchItemOutcome>,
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

fn resolve_printer(
    store: &LocalPrinterConfigStore,
    selector: Option<&str>,
) -> Result<PrinterConfig, String> {
    let printers = store
        .load()
        .map_err(|err| format!("Failed to load local printer configuration: {err}"))?;

    if let Some(raw) = selector.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = printers.iter().find(|p| {
            p.id == raw
                || p.name.eq_ignore_ascii_case(raw)
                || p.cups_queue.eq_ignore_ascii_case(raw)
        }) {
            return Ok(found.clone());
        }
        let available: Vec<&str> = printers.iter().map(|p| p.name.as_str()).collect();
        return Err(if available.is_empty() {
            format!("Printer '{raw}' not found: no printers are configured.")
        } else {
            format!(
                "Printer '{raw}' not found. Configured printers: {}.",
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
            "No printers are configured in local printer settings. Configure a printer in Cubby or cubby-print-app first.".to_string()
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

fn check_safety_caps(plan: &BatchPlan) -> Vec<String> {
    let mut violations = Vec::new();
    for item in &plan.items {
        if item.settings.copies > plan.printer.max_copies_per_item {
            violations.push(format!(
                "Item '{}' requests {} copies, exceeding maxCopiesPerItem ({}).",
                item.label, item.settings.copies, plan.printer.max_copies_per_item
            ));
        }
    }
    if plan.total_estimated_sheets > plan.printer.max_total_sheets_per_batch {
        violations.push(format!(
            "Batch estimates {} total sheets, exceeding maxTotalSheetsPerBatch ({}).",
            plan.total_estimated_sheets, plan.printer.max_total_sheets_per_batch
        ));
    }
    violations
}

fn skipped_from_vault_item(item: SkippedPrintBatchItem) -> McpSkippedItem {
    let kind = match item.reason_kind {
        SkippedVaultAssetReason::MissingFile => "missingFile",
        SkippedVaultAssetReason::NonPrintableKind => "nonPrintableKind",
    };
    McpSkippedItem {
        id: item.asset_id.clone(),
        asset_id: Some(item.asset_id),
        label: item.title,
        source_path: item.absolute_path,
        kind: kind.to_string(),
        reason: item.reason,
        file_exists: item.file_exists,
        slot_contexts: item.slot_contexts,
    }
}

fn skipped_from_batch_item(
    item: SkippedBatchItem,
    asset_id: Option<String>,
    slot_contexts: Vec<PrintBatchSlotContext>,
) -> McpSkippedItem {
    let kind = match item.kind {
        SkippedItemKind::MissingFile => "missingFile",
        SkippedItemKind::UnsupportedFormat => "unsupportedFormat",
        SkippedItemKind::ConversionFailed => "conversionFailed",
    };
    McpSkippedItem {
        id: item.id,
        asset_id,
        label: item.label,
        source_path: Some(item.source_path),
        kind: kind.to_string(),
        reason: item.reason,
        file_exists: item.file_exists,
        slot_contexts,
    }
}

// ---------------------------------------------------------------------------
// Tool Handlers
// ---------------------------------------------------------------------------

fn handle_printer_status(ctx: &PrintingContext, arguments: Value) -> ToolCallResult {
    let args: PrinterStatusArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    let printer = match resolve_printer(&ctx.printer_store, args.printer.as_deref()) {
        Ok(p) => p,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let local_preflight = inspect_printer_preflight(ctx.runtime.as_ref(), &printer).ok();
    let auth_inspection = local_preflight.as_ref().map(|d| d.auth.clone());
    let cups_queue_state = local_preflight.as_ref().and_then(|d| d.cups_queue.clone());
    let local_blocked = local_preflight
        .as_ref()
        .is_some_and(cubby_print::PrinterPreflightDiagnostics::is_blocked);
    let mut fix_hints = Vec::new();
    if let Some(ref queue) = cups_queue_state {
        fix_hints.extend(queue.fix_hints.iter().cloned());
    }
    if let Some(ref auth) = auth_inspection {
        if auth.has_problem() {
            fix_hints.extend(auth.fix_hints.iter().cloned());
        }
    }

    if printer.ipp_uri.is_none() {
        return ToolCallResult::json(&json!({
            "printer": McpPrinterSummary::from(&printer),
            "ippConfigured": false,
            "preflightBlocked": local_blocked,
            "hasWarnings": false,
            "status": Value::Null,
            "authInspection": auth_inspection,
            "cupsQueueState": cups_queue_state,
            "fixHints": fix_hints,
            "message": "No IPP URI configured for this printer; live telemetry is unavailable."
        }));
    }

    match query_printer_status(ctx.runtime.as_ref(), &printer, DEFAULT_IPP_TIMEOUT) {
        Ok(status) => ToolCallResult::json(&json!({
            "printer": McpPrinterSummary::from(&printer),
            "ippConfigured": true,
            "preflightBlocked": status.is_blocked() || local_blocked,
            "hasWarnings": !status.warnings.is_empty(),
            "status": status,
            "authInspection": auth_inspection,
            "cupsQueueState": cups_queue_state,
            "fixHints": fix_hints
        })),
        Err(err) => ToolCallResult::error(format!("Failed to query printer status: {err}")),
    }
}

fn handle_list_print_profiles(vault: &Vault, arguments: Value) -> ToolCallResult {
    if let Err(err) = serde_json::from_value::<EmptyArgs>(arguments) {
        return ToolCallResult::error(format!("Invalid arguments: {err}"));
    }

    match vault.list_print_profiles() {
        Ok(profiles) => ToolCallResult::json(&json!({
            "profiles": profiles,
            "totalCount": profiles.len()
        })),
        Err(err) => ToolCallResult::error(format!("Failed to list Print Profiles: {err}")),
    }
}

fn prep_excluded_reason(state: PrepPrintState) -> &'static str {
    match state {
        PrepPrintState::AlreadyPrinted => "Already marked printed for this Timetable Week.",
        PrepPrintState::AlreadyMade => "Marked Already Made in the Vault (durable classroom copy).",
        PrepPrintState::NoPrintNeeded => "Print Prep Step is disabled or marked no prep needed.",
        PrepPrintState::NeedsPrint => "Needs print.",
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_vault_timetable_plan(
    vault: &Vault,
    ctx: &mut PrintingContext,
    resolved: ResolvedVaultPrintBatch,
    printer_selector: Option<&str>,
    exclude_asset_ids: Vec<String>,
    asset_overrides: Vec<TimetableAssetOverrideArgs>,
    include_already_prepped: bool,
    include_day_off_fields: bool,
) -> ToolCallResult {
    let printer = match resolve_printer(&ctx.printer_store, printer_selector) {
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
            Some(selector) => match find_print_profile(vault, selector) {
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

    let mut batch_inputs = Vec::new();
    let mut contexts_by_id: HashMap<String, Vec<PrintBatchSlotContext>> = HashMap::new();
    let mut prep_state_by_id: HashMap<String, (PrepPrintState, bool)> = HashMap::new();
    let mut item_asset_ids: HashMap<String, String> = HashMap::new();
    let mut already_prepped_excluded: Vec<McpAlreadyPreppedItem> = Vec::new();

    for item in resolved.printable_items {
        if excluded.contains(&item.asset_id) {
            continue;
        }
        if !include_already_prepped && !item.default_checked {
            already_prepped_excluded.push(McpAlreadyPreppedItem {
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
        contexts_by_id.insert(item.asset_id.clone(), item.slot_contexts);
        prep_state_by_id.insert(
            item.asset_id.clone(),
            (item.prep_print_state, item.default_checked),
        );
        item_asset_ids.insert(item.asset_id.clone(), item.asset_id.clone());
        batch_inputs.push(BatchItemInput {
            id: item.asset_id,
            label: item.title,
            file_path: item.absolute_path,
            settings,
        });
    }

    let mut skipped_items: Vec<McpSkippedItem> = resolved
        .skipped_items
        .into_iter()
        .filter(|item| !excluded.contains(&item.asset_id))
        .map(skipped_from_vault_item)
        .collect();

    let prep_opts = PrepareBatchOptions {
        ipp_timeout: DEFAULT_IPP_TIMEOUT,
        override_safety_caps: true,
        skip_preflight: false,
        office_cache: ctx.office_cache.clone(),
    };

    let plan = match prepare_batch(ctx.runtime.as_ref(), &printer, &batch_inputs, &prep_opts) {
        Ok(plan) => plan,
        Err(err) => return ToolCallResult::error(format!("Failed to prepare print batch: {err}")),
    };

    let safety_cap_violations = check_safety_caps(&plan);
    let safety_cap_exceeded = !safety_cap_violations.is_empty();

    for skipped in &plan.skipped_items {
        let contexts = contexts_by_id.get(&skipped.id).cloned().unwrap_or_default();
        skipped_items.push(skipped_from_batch_item(
            skipped.clone(),
            Some(skipped.id.clone()),
            contexts,
        ));
    }

    let planned_items: Vec<McpPlannedItem> = plan
        .items
        .iter()
        .map(|item| {
            let (prep_print_state, default_checked) = prep_state_by_id
                .get(&item.id)
                .map(|(state, checked)| (Some(*state), Some(*checked)))
                .unwrap_or((None, None));
            McpPlannedItem {
                id: item.id.clone(),
                asset_id: Some(item.id.clone()),
                label: item.label.clone(),
                source_path: item.source_path.clone(),
                printable_path: item.printable_path.clone(),
                settings: item.settings.clone(),
                estimated_pages: item.estimated_pages,
                estimated_sheets: item.estimated_sheets,
                prep_print_state,
                default_checked,
                slot_contexts: contexts_by_id.get(&item.id).cloned().unwrap_or_default(),
            }
        })
        .collect();

    let (plan_token, expires_at) = if plan.items.is_empty() {
        (None, None)
    } else {
        match ctx.plan_store.issue_with_prep_context(
            plan.clone(),
            Some(vault.root()),
            resolved.week_start_date.clone(),
            item_asset_ids,
        ) {
            Ok((tok, exp)) => (Some(tok), Some(exp)),
            Err(err) => {
                return ToolCallResult::error(format!("Failed to persist print batch plan: {err}"));
            }
        }
    };

    let preflight_fix_hints = plan.preflight_fix_hints();

    ToolCallResult::json(&McpPlanResponse {
        plan_token,
        expires_at,
        printer: McpPrinterSummary::from(&plan.printer),
        date: resolved.date,
        week_start_date: resolved.week_start_date,
        weekday: resolved.weekday,
        day_name: resolved.day_name,
        is_day_off: if include_day_off_fields {
            Some(resolved.is_day_off)
        } else {
            None
        },
        day_off_reason: if include_day_off_fields {
            resolved.day_off_reason
        } else {
            None
        },
        items: planned_items,
        already_prepped_excluded,
        skipped_items,
        total_estimated_sheets: plan.total_estimated_sheets,
        safety_cap_exceeded,
        safety_cap_violations,
        printer_status: plan.printer_status,
        auth_inspection: plan.auth_inspection,
        cups_queue_state: plan.cups_queue_state,
        preflight_fix_hints,
        preflight_blocked: plan.preflight_blocked,
    })
}

fn handle_plan_timetable_day_print(
    vault: &Vault,
    ctx: &mut PrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: PlanTimetableDayPrintArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    let resolved = match (args.date.as_deref(), args.week_start_date.as_deref(), args.weekday) {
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

    finalize_vault_timetable_plan(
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

fn handle_plan_timetable_week_print(
    vault: &Vault,
    ctx: &mut PrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: PlanTimetableWeekPrintArgs = match serde_json::from_value(arguments) {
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

    finalize_vault_timetable_plan(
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

fn handle_plan_file_print_batch(
    vault: &Vault,
    ctx: &mut PrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: PlanFilePrintBatchArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    if args.items.is_empty() {
        return ToolCallResult::error("items must contain at least one file_path or asset_id.");
    }

    let normalized_week_date = match parse_optional_week_date(args.week_date.as_deref(), "week_date")
    {
        Ok(date) => date,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let printer = match resolve_printer(&ctx.printer_store, args.printer.as_deref()) {
        Ok(p) => p,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let mut batch_inputs = Vec::new();
    let mut asset_id_by_item_id: HashMap<String, String> = HashMap::new();
    let mut prep_state_by_item_id: HashMap<String, (PrepPrintState, bool)> = HashMap::new();
    let mut skipped_items: Vec<McpSkippedItem> = Vec::new();

    // Pre-validate and load all referenced Vault Assets + batch-load their weekly PrepPrintStates
    // in a single query to avoid N+1 week prep map lookups.
    enum PreparedFileOrAsset {
        File {
            idx: usize,
            file_path: String,
            label: String,
            settings: PrintSettings,
        },
        VaultAsset {
            idx: usize,
            asset: Asset,
            label_override: Option<String>,
            profile: Option<PrintProfile>,
            patch: Option<PrintSettingsPatch>,
        },
    }

    let mut parsed_items: Vec<PreparedFileOrAsset> = Vec::with_capacity(args.items.len());
    for (idx, item) in args.items.into_iter().enumerate() {
        let profile = match item.print_profile.as_deref() {
            Some(selector) => match find_print_profile(vault, selector) {
                Ok(p) => Some(p),
                Err(msg) => return ToolCallResult::error(msg),
            },
            None => None,
        };
        let patch = match item.settings {
            Some(raw) => match raw.into_patch() {
                Ok(p) => Some(p),
                Err(msg) => return ToolCallResult::error(msg),
            },
            None => None,
        };

        match (item.file_path, item.asset_id) {
            (Some(file_path), None) => {
                let trimmed = file_path.trim().to_string();
                if trimmed.is_empty() {
                    return ToolCallResult::error(format!(
                        "items[{idx}].file_path cannot be empty."
                    ));
                }
                let path = Path::new(&trimmed);
                if !path.is_absolute() {
                    return ToolCallResult::error(format!(
                        "items[{idx}].file_path must be an absolute path: '{trimmed}'"
                    ));
                }
                let label = item
                    .label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&trimmed)
                            .to_string()
                    });
                let base = match profile {
                    Some(p) => p.to_print_settings(),
                    None => PrintSettings::default_for_path(path),
                };
                let settings = match patch {
                    Some(ref p) => p.apply_to(&base),
                    None => base,
                };
                parsed_items.push(PreparedFileOrAsset::File {
                    idx,
                    file_path: trimmed,
                    label,
                    settings,
                });
            }
            (None, Some(asset_id)) => {
                let trimmed = asset_id.trim().to_string();
                if trimmed.is_empty() {
                    return ToolCallResult::error(format!(
                        "items[{idx}].asset_id cannot be empty."
                    ));
                }
                let asset = match vault.get_asset(&trimmed) {
                    Ok(a) => a,
                    Err(err) => {
                        return ToolCallResult::error(format!(
                            "Failed to load Asset '{trimmed}': {err}"
                        ));
                    }
                };
                let label_override = item
                    .label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                parsed_items.push(PreparedFileOrAsset::VaultAsset {
                    idx,
                    asset,
                    label_override,
                    profile,
                    patch,
                });
            }
            (Some(_), Some(_)) => {
                return ToolCallResult::error(format!(
                    "items[{idx}] must specify either 'file_path' OR 'asset_id', not both."
                ));
            }
            (None, None) => {
                return ToolCallResult::error(format!(
                    "items[{idx}] must specify either 'file_path' or 'asset_id'."
                ));
            }
        }
    }

    let asset_refs: Vec<&Asset> = parsed_items
        .iter()
        .filter_map(|entry| match entry {
            PreparedFileOrAsset::VaultAsset { asset, .. } => Some(asset),
            PreparedFileOrAsset::File { .. } => None,
        })
        .collect();
    let prep_states_by_asset = if asset_refs.is_empty() {
        HashMap::new()
    } else {
        match vault.load_week_prep_print_states(&asset_refs, normalized_week_date.as_deref()) {
            Ok(map) => map,
            Err(err) => {
                return ToolCallResult::error(format!(
                    "Failed to load weekly Prep Checklist print states: {err}"
                ));
            }
        }
    };

    for entry in parsed_items {
        match entry {
            PreparedFileOrAsset::File {
                idx,
                file_path,
                label,
                settings,
            } => {
                batch_inputs.push(BatchItemInput {
                    id: format!("file-{}", idx + 1),
                    label,
                    file_path,
                    settings,
                });
            }
            PreparedFileOrAsset::VaultAsset {
                idx,
                asset,
                label_override,
                profile,
                patch,
            } => match classify_vault_asset_for_print(vault, &asset, Vec::new()) {
                Ok(resolved) => {
                    let base = match profile {
                        Some(p) => p.to_print_settings(),
                        None => resolved.effective_print_settings,
                    };
                    let settings = match patch {
                        Some(ref p) => p.apply_to(&base),
                        None => base,
                    };
                    let item_id = format!("asset-{}-{}", idx + 1, resolved.asset_id);
                    let label = label_override.unwrap_or(resolved.title);
                    let prep_state = prep_states_by_asset
                        .get(&resolved.asset_id)
                        .copied()
                        .unwrap_or(resolved.prep_print_state);
                    let default_checked = prep_state == PrepPrintState::NeedsPrint;
                    asset_id_by_item_id.insert(item_id.clone(), resolved.asset_id);
                    prep_state_by_item_id.insert(item_id.clone(), (prep_state, default_checked));
                    batch_inputs.push(BatchItemInput {
                        id: item_id,
                        label,
                        file_path: resolved.absolute_path,
                        settings,
                    });
                }
                Err(skipped) => {
                    skipped_items.push(skipped_from_vault_item(skipped));
                }
            },
        }
    }

    let prep_opts = PrepareBatchOptions {
        ipp_timeout: DEFAULT_IPP_TIMEOUT,
        override_safety_caps: true,
        skip_preflight: false,
        office_cache: ctx.office_cache.clone(),
    };

    let plan = match prepare_batch(ctx.runtime.as_ref(), &printer, &batch_inputs, &prep_opts) {
        Ok(plan) => plan,
        Err(err) => return ToolCallResult::error(format!("Failed to prepare print batch: {err}")),
    };

    let safety_cap_violations = check_safety_caps(&plan);
    let safety_cap_exceeded = !safety_cap_violations.is_empty();

    for skipped in &plan.skipped_items {
        let asset_id = asset_id_by_item_id.get(&skipped.id).cloned();
        skipped_items.push(skipped_from_batch_item(skipped.clone(), asset_id, Vec::new()));
    }

    let planned_items: Vec<McpPlannedItem> = plan
        .items
        .iter()
        .map(|item| {
            let (prep_print_state, default_checked) = prep_state_by_item_id
                .get(&item.id)
                .map(|(state, checked)| (Some(*state), Some(*checked)))
                .unwrap_or((None, None));
            McpPlannedItem {
                id: item.id.clone(),
                asset_id: asset_id_by_item_id.get(&item.id).cloned(),
                label: item.label.clone(),
                source_path: item.source_path.clone(),
                printable_path: item.printable_path.clone(),
                settings: item.settings.clone(),
                estimated_pages: item.estimated_pages,
                estimated_sheets: item.estimated_sheets,
                prep_print_state,
                default_checked,
                slot_contexts: Vec::new(),
            }
        })
        .collect();

    let (plan_token, expires_at) = if plan.items.is_empty() {
        (None, None)
    } else {
        match ctx.plan_store.issue_with_prep_context(
            plan.clone(),
            Some(vault.root()),
            normalized_week_date.clone(),
            asset_id_by_item_id,
        ) {
            Ok((tok, exp)) => (Some(tok), Some(exp)),
            Err(err) => {
                return ToolCallResult::error(format!("Failed to persist print batch plan: {err}"));
            }
        }
    };

    let preflight_fix_hints = plan.preflight_fix_hints();

    ToolCallResult::json(&McpPlanResponse {
        plan_token,
        expires_at,
        printer: McpPrinterSummary::from(&plan.printer),
        date: None,
        week_start_date: normalized_week_date,
        weekday: None,
        day_name: None,
        is_day_off: None,
        day_off_reason: None,
        items: planned_items,
        already_prepped_excluded: Vec::new(),
        skipped_items,
        total_estimated_sheets: plan.total_estimated_sheets,
        safety_cap_exceeded,
        safety_cap_violations,
        printer_status: plan.printer_status,
        auth_inspection: plan.auth_inspection,
        cups_queue_state: plan.cups_queue_state,
        preflight_fix_hints,
        preflight_blocked: plan.preflight_blocked,
    })
}

fn handle_submit_print_batch(
    vault: &mut Vault,
    ctx: &mut PrintingContext,
    arguments: Value,
) -> ToolCallResult {
    let args: SubmitPrintBatchArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => return ToolCallResult::error(format!("Invalid arguments: {err}")),
    };

    let token = args.plan_token.trim();
    if token.is_empty() {
        return ToolCallResult::error("plan_token is required and cannot be empty.");
    }

    // Validate token, safety caps, and IPP preflight BEFORE consuming the token on preflight block,
    // so the user can review and re-call with force=true if desired.
    let plan_ref = match ctx.plan_store.inspect(token, Some(vault.root())) {
        Ok(plan) => plan,
        Err(PlanTokenError::Unknown) => {
            return ToolCallResult::error(format!(
                "Unknown plan_token '{token}'. Run plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch first."
            ));
        }
        Err(PlanTokenError::AlreadyConsumed) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' has already been consumed. Create a new plan or use the retry_plan_token if a previous submission halted."
            ));
        }
        Err(PlanTokenError::Expired) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' has expired. Re-run plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch to get a fresh token."
            ));
        }
        Err(PlanTokenError::VaultMismatch) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' belongs to a different Vault. Re-run plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch against the active Vault."
            ));
        }
        Err(PlanTokenError::Storage(msg)) => {
            return ToolCallResult::error(format!("Failed to load plan_token '{token}': {msg}"));
        }
    };

    if plan_ref.items.is_empty() {
        return ToolCallResult::error("Cannot submit print batch: plan contains no printable items.");
    }

    let cap_violations = check_safety_caps(&plan_ref);
    if !cap_violations.is_empty() {
        return ToolCallResult::error(format!(
            "Safety cap exceeded: {} Adjust copies/batch size or raise the printer's safety caps before printing.",
            cap_violations.join(" ")
        ));
    }

    if plan_ref.preflight_blocked && !args.force {
        let reasons = plan_ref.preflight_blocking_reasons();
        let reason = if reasons.is_empty() {
            "printer preflight failed".to_string()
        } else {
            reasons.join("; ")
        };
        let hints = plan_ref.preflight_fix_hints();
        let hints_suffix = if hints.is_empty() {
            String::new()
        } else {
            format!(" How to fix: {}", hints.join(" "))
        };
        let reason_trimmed = reason.trim_end_matches('.');
        return ToolCallResult::error(format!(
            "Printer preflight blocked: {reason_trimmed}.{hints_suffix} Resolve the printer issue or re-call submit_print_batch with force=true to spool anyway."
        ));
    }

    // Consume the token immediately before invoking CUPS so duplicate calls cannot double-print.
    let consumed = match ctx.plan_store.consume(token, Some(vault.root())) {
        Ok(plan) => plan,
        Err(PlanTokenError::AlreadyConsumed) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' has already been consumed. Create a new plan or use the retry_plan_token if a previous submission halted."
            ));
        }
        Err(PlanTokenError::Expired) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' has expired. Re-run plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch to get a fresh token."
            ));
        }
        Err(PlanTokenError::VaultMismatch) => {
            return ToolCallResult::error(format!(
                "plan_token '{token}' belongs to a different Vault. Re-run plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch against the active Vault."
            ));
        }
        Err(PlanTokenError::Unknown) => {
            return ToolCallResult::error(format!(
                "Unknown plan_token '{token}'. Run plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch first."
            ));
        }
        Err(PlanTokenError::Storage(msg)) => {
            return ToolCallResult::error(format!("Failed to consume plan_token '{token}': {msg}"));
        }
    };
    let plan = consumed.plan;

    let submit_opts = SubmitBatchOptions {
        override_preflight: args.force,
    };

    let report = match submit_batch(ctx.runtime.as_ref(), &plan, &submit_opts) {
        Ok(report) => report,
        Err(err) => return ToolCallResult::error(format!("Failed to submit print batch: {err}")),
    };

    // Auto-mark `print` Prep Step completed for any Vault Assets that actually submitted
    // successfully when the batch was planned in a Timetable Week context.
    let mut submitted_asset_ids: Vec<String> = Vec::new();
    let mut seen_submitted_assets: HashSet<String> = HashSet::new();
    for outcome in &report.outcomes {
        if outcome.status == BatchItemStatus::Submitted {
            if let Some(asset_id) = consumed.item_asset_ids.get(&outcome.id) {
                if seen_submitted_assets.insert(asset_id.clone()) {
                    submitted_asset_ids.push(asset_id.clone());
                }
            }
        }
    }

    let mut prep_marked_printed_asset_ids: Vec<String> = Vec::new();
    let mut prep_sync_warning: Option<String> = None;
    if let Some(ref week_start) = consumed.week_start_date {
        if !submitted_asset_ids.is_empty() {
            match vault.mark_week_assets_printed_with_report(MarkWeekAssetsPrintedInput {
                week_start_date: week_start.clone(),
                asset_ids: submitted_asset_ids.clone(),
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

    let (retry_plan_token, retry_expires_at) = if report.halted_on_error {
        match report.retry_plan(&plan) {
            Some(retry_plan) => {
                let retry_item_ids: HashSet<&str> =
                    retry_plan.items.iter().map(|i| i.id.as_str()).collect();
                let retry_asset_ids: HashMap<String, String> = consumed
                    .item_asset_ids
                    .iter()
                    .filter(|(item_id, _)| retry_item_ids.contains(item_id.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                match ctx.plan_store.issue_with_prep_context(
                    retry_plan,
                    Some(vault.root()),
                    consumed.week_start_date.clone(),
                    retry_asset_ids,
                ) {
                    Ok((tok, exp)) => (Some(tok), Some(exp)),
                    Err(err) => {
                        let warning = format!("Failed to persist retry_plan_token: {err}");
                        prep_sync_warning = Some(match prep_sync_warning {
                            Some(existing) => format!("{existing}; {warning}"),
                            None => warning,
                        });
                        (None, None)
                    }
                }
            }
            None => (None, None),
        }
    } else {
        (None, None)
    };

    let submitted_count = report
        .outcomes
        .iter()
        .filter(|o| o.status == BatchItemStatus::Submitted)
        .count();
    let failed_count = report
        .outcomes
        .iter()
        .filter(|o| o.status == BatchItemStatus::Failed)
        .count();
    let unsent_count = report
        .outcomes
        .iter()
        .filter(|o| o.status == BatchItemStatus::Unsent)
        .count();

    ToolCallResult::json(&McpSubmitResponse {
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
