pub mod assets;
pub mod base64;
pub mod calendar;
pub mod classroom;
pub mod cli;
pub mod inbox_triage;
pub mod inspect;
pub mod lessons;
pub mod overview;
pub mod photo_coverage;
pub mod planning;
pub mod prep;
pub mod printing;
pub mod prompts;
pub mod protocol;
pub mod resources;
pub mod search;
pub mod taxonomy;
pub mod timetable;
pub mod tools;

use std::io::{self, BufRead, Write};
#[cfg(feature = "printing")]
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[cfg(feature = "printing")]
use cubby_print::{LocalPrinterConfigStore, OfficePdfCache, PrintRuntime};
use serde_json::{json, Value};

use crate::mcp::printing::mobile::MobilePrintingContext;
pub use crate::mcp::printing::MobilePrintBackend;
#[cfg(feature = "printing")]
use crate::mcp::printing::PrintingContext;
use crate::mcp::protocol::{
    JsonRpcError, JsonRpcRequest, JsonRpcResponse, ToolCallResult, ToolDefinition,
    DEFAULT_PROTOCOL_VERSION, JSONRPC_VERSION, SUPPORTED_PROTOCOL_VERSIONS,
};
use crate::quicklook::{NoopQuickLookThumbnailer, QuickLookThumbnailer};
use crate::vault::Vault;

pub const SERVER_NAME: &str = "lesson-vault-mcp";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Runtime mode controlling which MCP tools and system instructions are exposed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum McpMode {
    /// Full desktop macOS stdio MCP surface (including local disk imports and CUPS printing when enabled).
    #[default]
    LocalDesktop,
    /// In-process iOS companion MCP surface omitting Mac-only local-path and CUPS tools.
    EmbeddedMobile,
}

#[cfg(feature = "printing")]
pub const DESKTOP_SERVER_INSTRUCTIONS: &str = "Connected to a single Lesson Asset & Prep Vault. Read vault://overview (or call get_vault_overview) first to see existing Themes, Tags, counts, a lightweight Timetable summary, a Calendar summary (upcoming Calendar Events in the next 30 days plus open/overdue/due-today non-prep Todo counts), a Classroom summary (active Class, Student count, under-target count, waiting Unsorted Notes, open Monthly Reports), and a non-biometric Photo Coverage summary (active Semester, Photo Activity count, Unassigned photo count, Ready/Done report counts) before searching, organizing, saving Lessons, Assets, Asset Groups, or Inbox items, or inspecting and planning Timetable Weeks (via vault://schedule-template, get_schedule_template, list_timetable_weeks, get_timetable_week, schedule_timetable_items, update_timetable_slot, and manage_timetable_week). For school-wide Calendar Events and non-prep Todos (separate from Timetable Days Off and Asset Prep Checklists), use list_calendar_events, create_calendar_event, update_calendar_event, delete_calendar_event (unlinks Todos by default unless deleteLinkedTodos=true), list_calendar_todos, create_calendar_todo, update_calendar_todo, set_calendar_todo_completed, and delete_calendar_todo. For Classroom (Observations, Coverage Radar, Unsorted Notes, Monthly Reports, and read-only Photo Coverage), read vault://classroom/roster (or call get_classroom_roster), inspect get_coverage_radar, list_observations, list_unsorted_notes, list_monthly_reports, get_monthly_report, list_photo_activities, and get_semester_photo_report_summary, capture notes with create_observation (using structured IDs or @Student/#domain quick_text—never guess ambiguous mentions) or capture_unsorted_note, update with update_observation, atomically split raw notes with triage_unsorted_note, group evidence with upsert_collation_group (honoring durable teacher unfold overrides), and draft reports with save_monthly_report_draft (never pass overwrite_teacher_edited=true without explicit teacher confirmation). Ask before calling delete_observation or dismiss_unsorted_note; Class/Student/Learning Domain/Report Section/Monthly Report deletions, all Photo Coverage writes/deletes, photo file paths/images, and biometric/face-matching fields are intentionally excluded from MCP. For weekly preparation readiness, use get_weekly_prep_checklist to inspect remaining Prep Steps (Print, Laminate, Cut, or custom steps) and Already Made status across active days and the Unscheduled Tray, set_weekly_prep_step to check off steps for a Timetable Week, update_weekly_prep_steps for week-only step adjustments, and update_asset_prep_config to configure an Asset's reusable default Prep Steps, no_prep_needed opt-out, or explicit Already Made flag. For printing, check printer readiness with printer_status and inspect Vault Print Profiles with list_print_profiles, then always plan first with plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch (read-only; alreadyPrinted, Already Made, and noPrintNeeded Assets are excluded by default unless include_already_prepped=true), present the resolved files, settings, estimated sheet count, excluded prepped items, skipped items, and any printer warnings to the user, and only call submit_print_batch with the single-use plan_token after explicit user confirmation (passing force=true only if the user explicitly agrees to override a blocking IPP preflight error). When submit_print_batch succeeds for a plan bound to a Timetable Week, the Vault automatically marks the 'print' Prep Step completed for submitted Assets without auto-flipping Already Made. For Lesson Reflections and the Class Pulse, read recentReflections/reflectionCount from get_lesson or call list_lesson_reflections, record post-teaching notes with add_lesson_reflection/update_lesson_reflection (ask before delete_lesson_reflection), and call get_planning_insights (or read vault://classroom/pulse) before planning for a Class. Treat the Class Pulse, Lesson Reflections, and recent Observations as lightweight, evolving soft hints, never rigid constraints or bans: toddlers change weekly and single off-days happen, so use them to gently calibrate pacing, prep, or scaffolding rather than refusing activity types. Keep Class Pulse bullets and newly drafted reusable Lessons class-wide and free of individual Student names unless the teacher explicitly asks for individual differentiation (then use get_classroom_roster / list_observations). Refresh the Class Pulse with update_class_teaching_pulse, which preserves the pinned Active Theme; never pass overwrite_teacher_edited=true without explicit teacher confirmation.";

#[cfg(not(feature = "printing"))]
const DESKTOP_SERVER_INSTRUCTIONS: &str = "Connected to a single Lesson Asset & Prep Vault. Read vault://overview (or call get_vault_overview) first to see existing Themes, Tags, counts, a lightweight Timetable summary, a Calendar summary (upcoming Calendar Events in the next 30 days plus open/overdue/due-today non-prep Todo counts), a Classroom summary (active Class, Student count, under-target count, waiting Unsorted Notes, open Monthly Reports), and a non-biometric Photo Coverage summary (active Semester, Photo Activity count, Unassigned photo count, Ready/Done report counts) before searching, organizing, saving Lessons, Assets, Asset Groups, or Inbox items, or inspecting and planning Timetable Weeks (via vault://schedule-template, get_schedule_template, list_timetable_weeks, get_timetable_week, schedule_timetable_items, update_timetable_slot, and manage_timetable_week). For school-wide Calendar Events and non-prep Todos (separate from Timetable Days Off and Asset Prep Checklists), use list_calendar_events, create_calendar_event, update_calendar_event, delete_calendar_event (unlinks Todos by default unless deleteLinkedTodos=true), list_calendar_todos, create_calendar_todo, update_calendar_todo, set_calendar_todo_completed, and delete_calendar_todo. For Classroom (Observations, Coverage Radar, Unsorted Notes, Monthly Reports, and read-only Photo Coverage), read vault://classroom/roster (or call get_classroom_roster), inspect get_coverage_radar, list_observations, list_unsorted_notes, list_monthly_reports, get_monthly_report, list_photo_activities, and get_semester_photo_report_summary, capture notes with create_observation (using structured IDs or @Student/#domain quick_text—never guess ambiguous mentions) or capture_unsorted_note, update with update_observation, atomically split raw notes with triage_unsorted_note, group evidence with upsert_collation_group (honoring durable teacher unfold overrides), and draft reports with save_monthly_report_draft (never pass overwrite_teacher_edited=true without explicit teacher confirmation). Ask before calling delete_observation or dismiss_unsorted_note; Class/Student/Learning Domain/Report Section/Monthly Report deletions, all Photo Coverage writes/deletes, photo file paths/images, and biometric/face-matching fields are intentionally excluded from MCP. For weekly preparation readiness, use get_weekly_prep_checklist to inspect remaining Prep Steps (Print, Laminate, Cut, or custom steps) and Already Made status across active days and the Unscheduled Tray, set_weekly_prep_step to check off steps for a Timetable Week, update_weekly_prep_steps for week-only step adjustments, and update_asset_prep_config to configure an Asset's reusable default Prep Steps, no_prep_needed opt-out, or explicit Already Made flag. Inspect Vault Print Profiles with list_print_profiles. For Lesson Reflections and the Class Pulse, read recentReflections/reflectionCount from get_lesson or call list_lesson_reflections, record post-teaching notes with add_lesson_reflection/update_lesson_reflection (ask before delete_lesson_reflection), and call get_planning_insights (or read vault://classroom/pulse) before planning for a Class. Treat the Class Pulse, Lesson Reflections, and recent Observations as lightweight, evolving soft hints, never rigid constraints or bans: toddlers change weekly and single off-days happen, so use them to gently calibrate pacing, prep, or scaffolding rather than refusing activity types. Keep Class Pulse bullets and newly drafted reusable Lessons class-wide and free of individual Student names unless the teacher explicitly asks for individual differentiation (then use get_classroom_roster / list_observations). Refresh the Class Pulse with update_class_teaching_pulse, which preserves the pinned Active Theme; never pass overwrite_teacher_edited=true without explicit teacher confirmation.";

const EMBEDDED_MOBILE_SERVER_INSTRUCTIONS: &str = "Connected in-process to the teacher's local Lesson Asset & Prep Vault on iPhone. Call get_vault_overview first only when you need Vault taxonomy, timetable, calendar, or classroom data (skip it for standalone Temporary Preview PDFs). Generated materials default to Temporary Previews: call save_generated_file_asset only when asked to save/attach, and pass allow_new_tags=true only when asked to create new Tags. Classroom tools (get_classroom_roster, get_coverage_radar, triage_unsorted_note, save_monthly_report_draft, etc.) exclude biometric/photo-file fields and deletions; never guess ambiguous @Student mentions or pass overwrite_teacher_edited=true without explicit confirmation. Lesson Reflections and the Class Pulse: read recentReflections/reflectionCount from get_lesson or list_lesson_reflections, record post-teaching notes with add_lesson_reflection/update_lesson_reflection, and call get_planning_insights before planning for a Class. Treat the Class Pulse, Lesson Reflections, and recent Observations as lightweight, evolving soft hints, never rigid constraints or bans (toddlers change weekly and single off-days happen; use them to gently calibrate pacing, prep, or scaffolding rather than refusing activity types), and keep Class Pulse bullets and newly drafted reusable Lessons class-wide and free of individual Student names unless the teacher explicitly asks for individual differentiation. Refresh the Class Pulse with update_class_teaching_pulse (it preserves the pinned Active Theme). Destructive tools (trash_inbox_items, delete_calendar_event, delete_calendar_todo, delete_observation, dismiss_unsorted_note, delete_lesson_reflection), overwriting a teacher_edited report, and overwriting a teacher-edited Class Pulse (overwrite_teacher_edited=true) require user confirmation.";

const EMBEDDED_MOBILE_DIRECT_PRINTING_SERVER_INSTRUCTIONS: &str = "Connected in-process to the teacher's local Lesson Asset & Prep Vault on iPhone with direct network printing enabled. Call get_vault_overview first only when you need Vault taxonomy, timetable, calendar, or classroom data (skip it for standalone Temporary Preview PDFs). Generated materials default to Temporary Previews: call save_generated_file_asset only when asked to save/attach, and pass allow_new_tags=true only when asked to create new Tags. Classroom tools (get_classroom_roster, get_coverage_radar, triage_unsorted_note, save_monthly_report_draft, etc.) exclude biometric/photo-file fields; never guess ambiguous @Student mentions or pass overwrite_teacher_edited=true without confirmation. Lesson Reflections and the Class Pulse: read recentReflections/reflectionCount from get_lesson or list_lesson_reflections, record post-teaching notes with add_lesson_reflection/update_lesson_reflection, and call get_planning_insights before planning for a Class. Treat the Class Pulse, Lesson Reflections, and recent Observations as lightweight, evolving soft hints, never rigid constraints or bans (toddlers change weekly and single off-days happen; use them to gently calibrate pacing, prep, or scaffolding rather than refusing activity types), and keep Class Pulse bullets and newly drafted reusable Lessons class-wide and free of individual Student names unless the teacher explicitly asks for individual differentiation. Refresh the Class Pulse with update_class_teaching_pulse (it preserves the pinned Active Theme). For printing, plan first (plan_timetable_day_print, plan_timetable_week_print, or plan_asset_print_batch), present summary/warnings, and call submit_print_batch only after confirmation. Destructive tools (trash_inbox_items, delete_calendar_event, delete_calendar_todo, delete_observation, dismiss_unsorted_note, delete_lesson_reflection), overwriting a teacher_edited report, overwriting a teacher-edited Class Pulse (overwrite_teacher_edited=true), and submit_print_batch require confirmation.";

/// Returns the system instructions matching the requested [`McpMode`].
pub fn instructions_for_mode(mode: McpMode) -> &'static str {
    instructions_for_mode_and_mobile(mode, false)
}

/// Returns the system instructions matching the requested [`McpMode`] and whether direct mobile printing is attached.
pub fn instructions_for_mode_and_mobile(mode: McpMode, has_mobile_printing: bool) -> &'static str {
    match mode {
        McpMode::LocalDesktop => DESKTOP_SERVER_INSTRUCTIONS,
        McpMode::EmbeddedMobile if has_mobile_printing => {
            EMBEDDED_MOBILE_DIRECT_PRINTING_SERVER_INSTRUCTIONS
        }
        McpMode::EmbeddedMobile => EMBEDDED_MOBILE_SERVER_INSTRUCTIONS,
    }
}

/// Tools that require explicit user confirmation in the embedded mobile host before execution.
pub const MOBILE_CONFIRMATION_REQUIRED_TOOLS: &[&str] = &[
    "trash_inbox_items",
    "delete_calendar_event",
    "delete_calendar_todo",
    "delete_observation",
    "dismiss_unsorted_note",
    "delete_lesson_reflection",
    "submit_print_batch",
];

pub struct McpServer {
    vault: Vault,
    mode: McpMode,
    thumbnailer: Arc<dyn QuickLookThumbnailer>,
    #[cfg(feature = "printing")]
    printing: PrintingContext,
    mobile_printing: Option<MobilePrintingContext>,
}

impl McpServer {
    pub fn new(vault: Vault) -> Self {
        Self::new_with_mode(vault, McpMode::LocalDesktop)
    }

    pub fn new_with_mode(vault: Vault, mode: McpMode) -> Self {
        Self {
            vault,
            mode,
            thumbnailer: Arc::new(NoopQuickLookThumbnailer),
            #[cfg(feature = "printing")]
            printing: PrintingContext::default(),
            mobile_printing: None,
        }
    }

    pub fn with_mode(mut self, mode: McpMode) -> Self {
        self.mode = mode;
        self
    }

    /// Attaches a [`MobilePrintBackend`] so `McpMode::EmbeddedMobile` exposes direct
    /// Vault-Asset and Timetable printing tools (`printer_status`, `plan_timetable_day_print`,
    /// `plan_timetable_week_print`, `plan_asset_print_batch`, `submit_print_batch`).
    pub fn with_mobile_print_backend(mut self, backend: Arc<dyn MobilePrintBackend>) -> Self {
        self.mobile_printing = Some(MobilePrintingContext::new(backend));
        self
    }

    /// Configures the TTL for in-memory mobile print plan tokens (when a mobile print backend is attached).
    pub fn with_mobile_plan_token_ttl(mut self, ttl: Duration) -> Self {
        if let Some(ref mut ctx) = self.mobile_printing {
            ctx.set_ttl(ttl);
        }
        self
    }

    pub fn has_mobile_print_backend(&self) -> bool {
        self.mode == McpMode::EmbeddedMobile && self.mobile_printing.is_some()
    }

    /// Returns true if executing `tool_name` requires explicit user confirmation in mobile mode.
    pub fn tool_requires_confirmation(&self, tool_name: &str) -> bool {
        MOBILE_CONFIRMATION_REQUIRED_TOOLS.contains(&tool_name)
    }

    pub fn mode(&self) -> McpMode {
        self.mode
    }

    pub fn instructions_for_mode(mode: McpMode) -> &'static str {
        instructions_for_mode(mode)
    }

    pub fn instructions(&self) -> &'static str {
        instructions_for_mode_and_mobile(self.mode, self.has_mobile_print_backend())
    }

    /// Direct programmatic in-process tool listing filtered for the server's [`McpMode`].
    pub fn list_tools(&self) -> Vec<ToolDefinition> {
        tools::list_tools_for_mode_with_mobile(self.mode, self.has_mobile_print_backend())
    }

    /// Direct programmatic in-process tool execution without JSON-RPC / stdio framing.
    /// Enforces [`McpMode`] tool exclusions identically to stdio `tools/call`.
    pub fn call_tool(&mut self, name: &str, arguments: Value) -> ToolCallResult {
        let normalized_args = match arguments {
            Value::Null => json!({}),
            value @ Value::Object(_) => value,
            _ => {
                return ToolCallResult::error(
                    "Invalid arguments: 'arguments' must be a JSON object",
                );
            }
        };

        #[cfg(feature = "printing")]
        {
            tools::call_tool_with_context_and_mobile(
                &mut self.vault,
                self.thumbnailer.as_ref(),
                &mut self.printing,
                self.mobile_printing.as_mut(),
                self.mode,
                name,
                normalized_args,
            )
        }
        #[cfg(not(feature = "printing"))]
        {
            tools::call_tool_without_printing(
                &mut self.vault,
                self.thumbnailer.as_ref(),
                self.mobile_printing.as_mut(),
                self.mode,
                name,
                normalized_args,
            )
        }
    }

    pub fn with_thumbnailer(mut self, thumbnailer: Arc<dyn QuickLookThumbnailer>) -> Self {
        self.thumbnailer = thumbnailer;
        self
    }

    #[cfg(feature = "printing")]
    pub fn with_print_runtime(mut self, runtime: Arc<dyn PrintRuntime>) -> Self {
        self.printing.runtime = runtime;
        self
    }

    #[cfg(feature = "printing")]
    pub fn with_printer_config_store(mut self, store: LocalPrinterConfigStore) -> Self {
        self.printing.printer_store = store;
        self
    }

    #[cfg(feature = "printing")]
    pub fn with_office_pdf_cache(mut self, cache: OfficePdfCache) -> Self {
        self.printing.office_cache = Some(cache);
        self
    }

    #[cfg(feature = "printing")]
    pub fn with_plan_token_ttl(mut self, ttl: Duration) -> Self {
        self.printing.plan_store.set_ttl(ttl);
        self
    }

    #[cfg(feature = "printing")]
    pub fn with_plan_token_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.printing.plan_store.set_dir(dir);
        self
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    pub fn vault_mut(&mut self) -> &mut Vault {
        &mut self.vault
    }

    pub fn serve<R: BufRead, W: Write>(&mut self, mut reader: R, mut writer: W) -> io::Result<()> {
        let mut line = String::new();
        loop {
            line.clear();
            let bytes_read = reader.read_line(&mut line)?;
            if bytes_read == 0 {
                break;
            }

            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            if let Some(response) = self.handle_line(trimmed) {
                serde_json::to_writer(&mut writer, &response).map_err(io::Error::other)?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    pub fn handle_line(&mut self, line: &str) -> Option<JsonRpcResponse> {
        let req: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(req) => req,
            Err(err) => {
                return Some(JsonRpcResponse::err(
                    Value::Null,
                    JsonRpcError::parse_error(format!("Invalid JSON-RPC payload: {err}")),
                ));
            }
        };

        if req.jsonrpc != JSONRPC_VERSION {
            let id = req.id.unwrap_or(Value::Null);
            return Some(JsonRpcResponse::err(
                id,
                JsonRpcError::invalid_request(format!(
                    "Unsupported jsonrpc version: {}",
                    req.jsonrpc
                )),
            ));
        }

        // JSON-RPC notifications omit `id` and must not receive a response.
        let Some(id) = req.id else {
            return None;
        };

        match self.dispatch_request(&req.method, req.params) {
            Ok(result) => Some(JsonRpcResponse::ok(id, result)),
            Err(error) => Some(JsonRpcResponse::err(id, error)),
        }
    }

    fn dispatch_request(
        &mut self,
        method: &str,
        params: Option<Value>,
    ) -> Result<Value, JsonRpcError> {
        match method {
            "initialize" => Ok(handle_initialize(
                self.mode,
                self.has_mobile_print_backend(),
                params,
            )),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": self.list_tools() })),
            "tools/call" => self.handle_tools_call(params),
            "resources/list" => Ok(json!({ "resources": resources::list_resources_for_mode(self.mode) })),
            "resources/read" => self.handle_resources_read(params),
            "prompts/list" => Ok(json!({ "prompts": prompts::list_prompts() })),
            "prompts/get" => self.handle_prompts_get(params),
            _ => Err(JsonRpcError::method_not_found(method)),
        }
    }

    fn handle_tools_call(&mut self, params: Option<Value>) -> Result<Value, JsonRpcError> {
        let params = params
            .and_then(|value| value.as_object().cloned())
            .ok_or_else(|| {
                JsonRpcError::invalid_params("tools/call requires an object params payload")
            })?;

        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| JsonRpcError::invalid_params("tools/call requires a string 'name'"))?;

        let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let result = self.call_tool(name, arguments);
        serde_json::to_value(result).map_err(|e| JsonRpcError::internal_error(e.to_string()))
    }

    fn handle_resources_read(&self, params: Option<Value>) -> Result<Value, JsonRpcError> {
        let uri = params
            .as_ref()
            .and_then(|value| value.get("uri"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                JsonRpcError::invalid_params("resources/read requires a string 'uri'")
            })?;

        let contents = resources::read_resource_for_mode_and_mobile(
            &self.vault,
            self.mode,
            self.has_mobile_print_backend(),
            uri,
        )?;
        Ok(json!({ "contents": [contents] }))
    }

    fn handle_prompts_get(&self, params: Option<Value>) -> Result<Value, JsonRpcError> {
        let params = params
            .and_then(|value| value.as_object().cloned())
            .ok_or_else(|| {
                JsonRpcError::invalid_params("prompts/get requires an object params payload")
            })?;

        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| JsonRpcError::invalid_params("prompts/get requires a string 'name'"))?;

        let arguments = params.get("arguments").cloned();
        let prompt = prompts::get_prompt(&self.vault, name, arguments)?;
        serde_json::to_value(prompt).map_err(|e| JsonRpcError::internal_error(e.to_string()))
    }
}

fn handle_initialize(mode: McpMode, has_mobile_printing: bool, params: Option<Value>) -> Value {
    let requested = params
        .as_ref()
        .and_then(|value| value.get("protocolVersion"))
        .and_then(Value::as_str);

    let negotiated = requested
        .filter(|version| SUPPORTED_PROTOCOL_VERSIONS.contains(version))
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);

    json!({
        "protocolVersion": negotiated,
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": { "subscribe": false, "listChanged": false },
            "prompts": { "listChanged": false }
        },
        "serverInfo": {
            "name": SERVER_NAME,
            "version": SERVER_VERSION
        },
        "instructions": instructions_for_mode_and_mobile(mode, has_mobile_printing)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io::Cursor;

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use super::{instructions_for_mode, McpMode, McpServer};
    use crate::mcp::printing::PRINTING_TOOL_NAMES;
    use crate::mcp::protocol::ToolContent;
    use crate::mcp::tools::DESKTOP_ONLY_TOOL_NAMES;
    use crate::vault::Vault;

    fn run_session(vault: Vault, messages: &[Value]) -> Vec<Value> {
        let mut input = String::new();
        for msg in messages {
            input.push_str(&serde_json::to_string(msg).expect("serialize request"));
            input.push('\n');
        }

        let mut output = Vec::new();
        let mut server = McpServer::new(vault);
        server
            .serve(Cursor::new(input.as_bytes()), &mut output)
            .expect("serve stdio");

        String::from_utf8(output)
            .expect("utf8 stdout")
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).expect("parse response json"))
            .collect()
    }

    fn extract_tool_json(result: &crate::mcp::protocol::ToolCallResult) -> Value {
        assert!(!result.is_error, "expected success, got: {result:?}");
        match result.content.first() {
            Some(ToolContent::Text { text }) => {
                serde_json::from_str(text).expect("valid tool JSON payload")
            }
            other => panic!("expected text content, got {other:?}"),
        }
    }

    #[test]
    fn handles_initialize_notification_and_ping_over_stdio() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("MyVault")).expect("create vault");

        let responses = run_session(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": {
                        "protocolVersion": "2025-03-26",
                        "capabilities": {},
                        "clientInfo": { "name": "test-client", "version": "1.0.0" }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/initialized"
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "ping"
                }),
            ],
        );

        assert_eq!(responses.len(), 2, "notification must not emit a response");
        assert_eq!(responses[0]["jsonrpc"], "2.0");
        assert_eq!(responses[0]["id"], 1);
        assert_eq!(responses[0]["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(responses[0]["result"]["serverInfo"]["name"], "lesson-vault-mcp");
        assert!(responses[0]["result"]["capabilities"]["tools"].is_object());
        assert!(responses[0]["result"]["capabilities"]["resources"].is_object());
        assert!(responses[0]["result"]["capabilities"]["prompts"].is_object());
        let instructions = responses[0]["result"]["instructions"]
            .as_str()
            .expect("initialize instructions");
        assert!(instructions.contains("vault://overview"));
        assert!(instructions.contains("Timetable"));
        assert!(instructions.contains("Calendar"));
        assert!(instructions.contains("Inbox"));

        assert_eq!(responses[1]["jsonrpc"], "2.0");
        assert_eq!(responses[1]["id"], 2);
        assert_eq!(responses[1]["result"], json!({}));
    }

    #[test]
    fn serves_vault_overview_resource_and_tool_with_real_counts_themes_and_tags() {
        use std::fs;
        use crate::vault::{CreateLessonInput, CreateTextAssetInput, CreateThemeInput};

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("PreschoolVault")).expect("create vault");

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Weather & Seasons".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("create theme");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Raindrop Rhythm".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Songs")
            .expect("attach tag");
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Circle Time Chant".to_string(),
                notes_markdown: "Clap along with raindrops.".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                tag_names: vec!["Game".to_string()],
                lesson_id: None,
                group_id: None,
            })
            .expect("create text asset");
        fs::write(vault.inbox_dir().join("cloud-cutout.txt"), "template")
            .expect("write inbox file");

        let responses = run_session(
            vault,
            &[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "resources/read",
                    "params": { "uri": "vault://overview" }
                }),
                json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": { "name": "get_vault_overview", "arguments": {} }
                }),
            ],
        );

        assert_eq!(responses.len(), 4);

        // resources/list
        let resources = responses[0]["result"]["resources"]
            .as_array()
            .expect("resources array");
        assert!(resources.iter().any(|r| r["uri"] == "vault://overview"));

        // resources/read
        let resource_text = responses[1]["result"]["contents"][0]["text"]
            .as_str()
            .expect("resource text");
        let resource_overview: Value =
            serde_json::from_str(resource_text).expect("valid overview json");
        assert_eq!(resource_overview["name"], "PreschoolVault");
        assert_eq!(resource_overview["themeCount"], 1);
        assert_eq!(resource_overview["lessonCount"], 1);
        assert_eq!(resource_overview["assetCount"], 1);
        assert_eq!(resource_overview["inboxCount"], 1);
        assert_eq!(resource_overview["printProfileCount"], 0);
        let expected_printing_tools: Vec<Value> = PRINTING_TOOL_NAMES
            .iter()
            .map(|name| Value::String((*name).to_string()))
            .collect();
        assert_eq!(
            resource_overview["printingTools"],
            Value::Array(expected_printing_tools)
        );
        assert_eq!(
            resource_overview["themes"],
            json!([{
                "id": theme.id,
                "name": "Weather & Seasons",
                "icon": "cloud",
                "color": "#38bdf8"
            }])
        );
        let tags = resource_overview["tags"].as_array().expect("tags array");
        let tag_names: Vec<&str> = tags
            .iter()
            .map(|t| t["name"].as_str().expect("tag name"))
            .collect();
        assert_eq!(tag_names.len(), 2);
        assert!(tag_names.contains(&"Songs"));
        assert!(tag_names.contains(&"Game"));
        assert!(tags.iter().all(|t| t["id"].as_str().is_some()));

        // tools/list annotations & safety exclusions
        let tools = responses[2]["result"]["tools"]
            .as_array()
            .expect("tools array");
        let overview_tool = tools
            .iter()
            .find(|t| t["name"] == "get_vault_overview")
            .expect("get_vault_overview tool listed");
        assert_eq!(overview_tool["annotations"]["readOnlyHint"], true);
        assert_eq!(overview_tool["annotations"]["destructiveHint"], false);

        for forbidden in [
            "switch_vault",
            "create_vault",
            "delete_asset",
            "delete_asset_group",
            "delete_lesson",
            "delete_theme",
            "trash_original_files",
            "save_schedule_template",
            "export_timetable_week_bundle_to_dir",
            "export_bundle",
        ] {
            assert!(
                !tools.iter().any(|t| t["name"] == forbidden),
                "forbidden tool {forbidden} must not be exposed"
            );
        }

        // tools/call get_vault_overview matches vault://overview
        assert_eq!(responses[3]["result"]["isError"], false);
        let tool_text = responses[3]["result"]["content"][0]["text"]
            .as_str()
            .expect("tool text");
        let tool_overview: Value = serde_json::from_str(tool_text).expect("valid tool overview");
        assert_eq!(tool_overview, resource_overview);
    }

    #[test]
    fn returns_structured_errors_without_dropping_connection() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("ErrorVault")).expect("create vault");

        let input = [
            "not-valid-json",
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "nonexistent_tool", "arguments": {} }
            })
            .to_string(),
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "resources/read",
                "params": { "uri": "vault://does-not-exist" }
            })
            .to_string(),
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "prompts/list"
            })
            .to_string(),
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "prompts/get",
                "params": { "name": "unknown-prompt" }
            })
            .to_string(),
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "ping"
            })
            .to_string(),
        ]
        .join("\n")
            + "\n";

        let mut output = Vec::new();
        let mut server = McpServer::new(vault);
        server
            .serve(Cursor::new(input.as_bytes()), &mut output)
            .expect("server stays alive after errors");

        let responses: Vec<Value> = String::from_utf8(output)
            .expect("utf8")
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).expect("json"))
            .collect();

        assert_eq!(responses.len(), 6);
        assert_eq!(responses[0]["error"]["code"], -32700);
        assert_eq!(responses[1]["id"], 1);
        assert_eq!(responses[1]["result"]["isError"], true);
        assert_eq!(responses[2]["id"], 2);
        assert_eq!(responses[2]["error"]["code"], -32002);
        assert_eq!(responses[3]["id"], 3);
        assert!(responses[3]["result"]["prompts"].is_array());
        assert_eq!(responses[4]["id"], 4);
        assert_eq!(responses[4]["error"]["code"], -32602);
        assert_eq!(responses[5]["id"], 5);
        assert_eq!(responses[5]["result"], json!({}));
    }

    #[test]
    fn embedded_mobile_filters_desktop_only_tools_and_rejects_direct_calls() {
        let temp = TempDir::new().expect("tempdir");
        let desktop_vault = Vault::create(&temp.path().join("DesktopVault")).expect("desktop vault");
        let mobile_vault = Vault::create(&temp.path().join("MobileVault")).expect("mobile vault");

        let desktop_server = McpServer::new(desktop_vault);
        let mut mobile_server = McpServer::new_with_mode(mobile_vault, McpMode::EmbeddedMobile);

        assert_eq!(desktop_server.mode(), McpMode::LocalDesktop);
        assert_eq!(mobile_server.mode(), McpMode::EmbeddedMobile);

        let desktop_tools: HashSet<String> = desktop_server
            .list_tools()
            .into_iter()
            .map(|t| t.name)
            .collect();
        let mobile_tools: HashSet<String> = mobile_server
            .list_tools()
            .into_iter()
            .map(|t| t.name)
            .collect();

        // Desktop-only local-path tools exist in LocalDesktop, absent in EmbeddedMobile.
        assert!(desktop_tools.contains("import_files_to_vault"));
        assert!(desktop_tools.contains("add_to_inbox"));
        #[cfg(feature = "printing")]
        for cups_tool in [
            "printer_status",
            "plan_timetable_day_print",
            "plan_timetable_week_print",
            "plan_file_print_batch",
            "submit_print_batch",
        ] {
            assert!(
                desktop_tools.contains(cups_tool),
                "desktop build with printing feature must expose {cups_tool}"
            );
        }

        // Every desktop-only tool is absent from list_tools() AND rejected by both direct
        // call_tool() and JSON-RPC tools/call in EmbeddedMobile.
        for excluded in DESKTOP_ONLY_TOOL_NAMES {
            assert!(
                !mobile_tools.contains(*excluded),
                "EmbeddedMobile list_tools must exclude {excluded}"
            );
            let res = mobile_server.call_tool(excluded, json!({}));
            assert!(
                res.is_error,
                "EmbeddedMobile call_tool must reject excluded tool {excluded}"
            );
            let msg = match res.content.first() {
                Some(ToolContent::Text { text }) => text.as_str(),
                _ => "",
            };
            assert!(
                msg.contains("embedded mobile mode"),
                "expected clear mode-exclusion error for {excluded}, got: {msg}"
            );

            let rpc_resp = mobile_server
                .handle_line(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 99,
                        "method": "tools/call",
                        "params": { "name": excluded, "arguments": {} }
                    })
                    .to_string(),
                )
                .expect("rpc response");
            assert_eq!(
                rpc_resp.result.expect("result")["isError"],
                true,
                "JSON-RPC tools/call must also reject {excluded} in EmbeddedMobile"
            );
        }

        // Core planning, search, inspection, taxonomy, Lesson, Asset, Inbox triage, Timetable,
        // Prep Checklist, Calendar, Todo, and Print Profile read tools remain active in EmbeddedMobile.
        for required in [
            "get_vault_overview",
            "inspect_item",
            "search_vault",
            "get_lesson",
            "get_asset",
            "list_inbox",
            "file_inbox_items",
            "trash_inbox_items",
            "create_lesson",
            "update_lesson",
            "create_theme",
            "update_theme",
            "rename_tag",
            "save_generated_file_asset",
            "create_text_asset",
            "update_asset",
            "manage_asset_group",
            "get_schedule_template",
            "list_timetable_weeks",
            "get_timetable_week",
            "schedule_timetable_items",
            "update_timetable_slot",
            "manage_timetable_week",
            "get_weekly_prep_checklist",
            "set_weekly_prep_step",
            "update_weekly_prep_steps",
            "update_asset_prep_config",
            "list_calendar_events",
            "create_calendar_event",
            "update_calendar_event",
            "delete_calendar_event",
            "list_calendar_todos",
            "create_calendar_todo",
            "update_calendar_todo",
            "set_calendar_todo_completed",
            "delete_calendar_todo",
            "list_print_profiles",
        ] {
            assert!(
                mobile_tools.contains(required),
                "EmbeddedMobile must keep {required} active"
            );
        }

        // Instructions accurately reflect each mode and never advertise excluded desktop tools in mobile mode.
        let desktop_instructions = instructions_for_mode(McpMode::LocalDesktop);
        let mobile_instructions = McpServer::instructions_for_mode(McpMode::EmbeddedMobile);
        assert_eq!(mobile_server.instructions(), mobile_instructions);
        assert_ne!(desktop_instructions, mobile_instructions);
        assert!(mobile_instructions.contains("get_vault_overview"));
        assert!(mobile_instructions.contains("save_generated_file_asset"));
        assert!(mobile_instructions.contains("trash_inbox_items"));
        for excluded in DESKTOP_ONLY_TOOL_NAMES {
            assert!(
                !mobile_instructions.contains(excluded),
                "EmbeddedMobile instructions must not advertise excluded tool {excluded}"
            );
        }
    }

    #[test]
    fn programmatic_in_process_mcp_round_trip_mutates_and_reads_real_vault() {
        let temp = TempDir::new().expect("tempdir");
        let vault = Vault::create(&temp.path().join("MobileRoundTripVault")).expect("create vault");
        let mut server = McpServer::new(vault).with_mode(McpMode::EmbeddedMobile);

        // 1. Create a Theme programmatically without stdio framing.
        let theme = extract_tool_json(&server.call_tool(
            "create_theme",
            json!({
                "name": "Phonics",
                "icon": "book",
                "color": "emerald"
            }),
        ));
        let theme_id = theme["id"].as_str().expect("theme id").to_string();

        // 2. Create a Lesson and a Text Asset linked to that Theme.
        let lesson = extract_tool_json(&server.call_tool(
            "create_lesson",
            json!({
                "title": "Short Vowel A",
                "theme_ids": [theme_id],
                "props": ["Letter tiles", "Mini whiteboards"]
            }),
        ));
        let lesson_id = lesson["id"].as_str().expect("lesson id").to_string();

        let text_asset = extract_tool_json(&server.call_tool(
            "create_text_asset",
            json!({
                "title": "Blending Chant",
                "notes_markdown": "c-a-t -> cat!",
                "theme_ids": [theme_id],
                "lesson_id": lesson_id,
                "tag_names": ["Warmup"]
            }),
        ));
        let asset_id = text_asset["id"].as_str().expect("asset id").to_string();

        // 3. Create a Calendar Todo and inspect overview in EmbeddedMobile mode.
        let todo = extract_tool_json(&server.call_tool(
            "create_calendar_todo",
            json!({
                "title": "Print phonics cards on MacBook"
            }),
        ));
        assert_eq!(todo["title"], "Print phonics cards on MacBook");

        let overview = extract_tool_json(&server.call_tool("get_vault_overview", json!({})));
        assert_eq!(overview["name"], "MobileRoundTripVault");
        assert_eq!(overview["themeCount"], 1);
        assert_eq!(overview["lessonCount"], 1);
        assert_eq!(overview["assetCount"], 1);
        assert_eq!(overview["printingTools"], json!(["list_print_profiles"]));

        // 4. Verify search_vault and get_asset see the newly created items.
        let found = extract_tool_json(&server.call_tool(
            "search_vault",
            json!({ "query": "Blending" }),
        ));
        assert!(found["assets"]["items"]
            .as_array()
            .expect("assets items")
            .iter()
            .any(|a| a["id"] == asset_id));

        let fetched_asset = extract_tool_json(&server.call_tool(
            "get_asset",
            json!({ "id": asset_id }),
        ));
        assert_eq!(fetched_asset["title"], "Blending Chant");

        // 5. Save a generated file Asset, query Print Profiles, and triage/trash an Inbox item
        // using SoftDeleteTrashAdapter into `<vault>/.trash/`.
        let generated = extract_tool_json(&server.call_tool(
            "save_generated_file_asset",
            json!({
                "filename": "phonics-sheet.txt",
                "title": "Phonics Worksheet",
                "text_content": "Trace the letter A",
                "theme_ids": [theme_id]
            }),
        ));
        assert_eq!(generated["title"], "Phonics Worksheet");

        let profiles = extract_tool_json(&server.call_tool("list_print_profiles", json!({})));
        assert_eq!(profiles["totalCount"], 0);

        // 6. Non-object arguments return a clean tool error without panicking.
        let bad_args = server.call_tool("get_vault_overview", json!("not-an-object"));
        assert!(bad_args.is_error);
    }

    #[test]
    fn embedded_mobile_trash_inbox_items_uses_soft_delete_vault_trash_adapter() {
        use std::fs;
        use std::sync::Arc;
        use crate::vault::trash::SoftDeleteTrashAdapter;

        let temp = TempDir::new().expect("tempdir");
        let vault_root = temp.path().join("MobileSoftTrashVault");
        let soft_trash = Arc::new(SoftDeleteTrashAdapter::for_vault(&vault_root));
        let vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(soft_trash.clone());

        fs::write(vault.inbox_dir().join("scratch.txt"), b"junk-1").expect("write inbox file");
        let mut server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);

        let trashed = extract_tool_json(&server.call_tool(
            "trash_inbox_items",
            json!({ "relative_paths": ["scratch.txt"] }),
        ));
        assert_eq!(trashed["trashedCount"], 1);
        assert!(!vault_root.join("inbox").join("scratch.txt").exists());
        assert_eq!(
            fs::read(soft_trash.trash_dir().join("scratch.txt")).expect("read soft-trashed file"),
            b"junk-1"
        );
    }

    #[test]
    fn embedded_mobile_save_generated_file_asset_restricts_unknown_tags_unless_explicit() {
        let temp = TempDir::new().expect("tempdir");
        let vault_root = temp.path().join("MobileTagPolicyVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let lesson = vault
            .create_lesson(crate::vault::CreateLessonInput {
                title: "Pattern Play".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Worksheet")
            .expect("seed existing tag");

        let mut mobile_server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);

        // Instructions and tool schema document preview-by-default & allow_new_tags.
        assert!(mobile_server.instructions().contains("Temporary Previews"));
        let save_tool = mobile_server
            .list_tools()
            .into_iter()
            .find(|t| t.name == "save_generated_file_asset")
            .expect("save_generated_file_asset present");
        assert!(save_tool.description.contains("Temporary Previews"));
        assert!(save_tool.input_schema["properties"]["allow_new_tags"].is_object());

        // 1. Default in EmbeddedMobile drops unknown tags and reuses existing canonical casing.
        let saved_default = extract_tool_json(&mobile_server.call_tool(
            "save_generated_file_asset",
            json!({
                "filename": "pattern-sheet.txt",
                "title": "Pattern Sheet",
                "text_content": "ABAB pattern",
                "tag_names": ["worksheet", "InventedTag"]
            }),
        ));
        let default_tags: Vec<&str> = saved_default["tags"]
            .as_array()
            .expect("tags array")
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(default_tags, vec!["Worksheet"]);

        // 2. Explicit allow_new_tags=true creates new tags on request.
        let saved_explicit = extract_tool_json(&mobile_server.call_tool(
            "save_generated_file_asset",
            json!({
                "filename": "pattern-sheet-2.txt",
                "title": "Pattern Sheet 2",
                "text_content": "AABB pattern",
                "tag_names": ["worksheet", "CustomTeacherTag"],
                "allow_new_tags": true
            }),
        ));
        let explicit_tags: Vec<&str> = saved_explicit["tags"]
            .as_array()
            .expect("tags array")
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(explicit_tags.contains(&"Worksheet"));
        assert!(explicit_tags.contains(&"CustomTeacherTag"));
    }
}
