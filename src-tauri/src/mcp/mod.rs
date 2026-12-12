pub mod assets;
pub mod base64;
pub mod calendar;
pub mod cli;
pub mod inbox_triage;
pub mod inspect;
pub mod lessons;
pub mod overview;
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
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cubby_print::{LocalPrinterConfigStore, OfficePdfCache, PrintRuntime};
use serde_json::{json, Value};

use crate::mcp::printing::PrintingContext;

use crate::mcp::protocol::{
    JsonRpcError, JsonRpcRequest, JsonRpcResponse, DEFAULT_PROTOCOL_VERSION, JSONRPC_VERSION,
    SUPPORTED_PROTOCOL_VERSIONS,
};
use crate::quicklook::{MacOsQuickLookThumbnailer, QuickLookThumbnailer};
use crate::vault::Vault;

pub const SERVER_NAME: &str = "lesson-vault-mcp";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

const SERVER_INSTRUCTIONS: &str = "Connected to a single Lesson Asset & Prep Vault. Read vault://overview (or call get_vault_overview) first to see existing Themes, Tags, counts, a lightweight Timetable summary, and a Calendar summary (upcoming Calendar Events in the next 30 days plus open/overdue/due-today non-prep Todo counts) before searching, organizing, saving Lessons, Assets, Asset Groups, or Inbox items, or inspecting and planning Timetable Weeks (via vault://schedule-template, get_schedule_template, list_timetable_weeks, get_timetable_week, schedule_timetable_items, update_timetable_slot, and manage_timetable_week). For school-wide Calendar Events and non-prep Todos (separate from Timetable Days Off and Asset Prep Checklists), use list_calendar_events, create_calendar_event, update_calendar_event, delete_calendar_event (unlinks Todos by default unless deleteLinkedTodos=true), list_calendar_todos, create_calendar_todo, update_calendar_todo, set_calendar_todo_completed, and delete_calendar_todo. For weekly preparation readiness, use get_weekly_prep_checklist to inspect remaining Prep Steps (Print, Laminate, Cut, or custom steps) and Already Made status across active days and the Unscheduled Tray, set_weekly_prep_step to check off steps for a Timetable Week, update_weekly_prep_steps for week-only step adjustments, and update_asset_prep_config to configure an Asset's reusable default Prep Steps, no_prep_needed opt-out, or explicit Already Made flag. For printing, check printer readiness with printer_status and inspect Vault Print Profiles with list_print_profiles, then always plan first with plan_timetable_day_print, plan_timetable_week_print, or plan_file_print_batch (read-only; alreadyPrinted, Already Made, and noPrintNeeded Assets are excluded by default unless include_already_prepped=true), present the resolved files, settings, estimated sheet count, excluded prepped items, skipped items, and any printer warnings to the user, and only call submit_print_batch with the single-use plan_token after explicit user confirmation (passing force=true only if the user explicitly agrees to override a blocking IPP preflight error). When submit_print_batch succeeds for a plan bound to a Timetable Week, the Vault automatically marks the 'print' Prep Step completed for submitted Assets without auto-flipping Already Made.";

pub struct McpServer {
    vault: Vault,
    thumbnailer: Arc<dyn QuickLookThumbnailer>,
    printing: PrintingContext,
}

impl McpServer {
    pub fn new(vault: Vault) -> Self {
        Self {
            vault,
            thumbnailer: Arc::new(MacOsQuickLookThumbnailer),
            printing: PrintingContext::default(),
        }
    }

    pub fn with_thumbnailer(mut self, thumbnailer: Arc<dyn QuickLookThumbnailer>) -> Self {
        self.thumbnailer = thumbnailer;
        self
    }

    pub fn with_print_runtime(mut self, runtime: Arc<dyn PrintRuntime>) -> Self {
        self.printing.runtime = runtime;
        self
    }

    pub fn with_printer_config_store(mut self, store: LocalPrinterConfigStore) -> Self {
        self.printing.printer_store = store;
        self
    }

    pub fn with_office_pdf_cache(mut self, cache: OfficePdfCache) -> Self {
        self.printing.office_cache = Some(cache);
        self
    }

    pub fn with_plan_token_ttl(mut self, ttl: Duration) -> Self {
        self.printing.plan_store.set_ttl(ttl);
        self
    }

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
            "initialize" => Ok(handle_initialize(params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools::list_tools() })),
            "tools/call" => self.handle_tools_call(params),
            "resources/list" => Ok(json!({ "resources": resources::list_resources() })),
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

        let arguments = match params.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(value @ Value::Object(_)) => value.clone(),
            Some(_) => {
                let err_result = protocol::ToolCallResult::error(
                    "Invalid arguments: 'arguments' must be a JSON object",
                );
                return serde_json::to_value(err_result)
                    .map_err(|e| JsonRpcError::internal_error(e.to_string()));
            }
        };

        let result = tools::call_tool_with_context(
            &mut self.vault,
            self.thumbnailer.as_ref(),
            &mut self.printing,
            name,
            arguments,
        );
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

        let contents = resources::read_resource(&self.vault, uri)?;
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

fn handle_initialize(params: Option<Value>) -> Value {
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
        "instructions": SERVER_INSTRUCTIONS
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::{json, Value};
    use tempfile::TempDir;

    use super::McpServer;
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
        assert_eq!(
            resource_overview["printingTools"],
            json!([
                "printer_status",
                "list_print_profiles",
                "plan_timetable_day_print",
                "plan_timetable_week_print",
                "plan_file_print_batch",
                "submit_print_batch"
            ])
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
}
