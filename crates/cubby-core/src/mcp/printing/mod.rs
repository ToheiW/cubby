mod common;
#[cfg(feature = "printing")]
mod cups;
pub mod mobile;
#[cfg(feature = "printing")]
mod plan_tokens;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::McpMode;
use crate::vault::Vault;

#[cfg(feature = "printing")]
pub use cups::{
    call_tool, ConsumedPlan, PlanTokenError, PlanTokenStore, PrintingContext,
    DEFAULT_PLAN_TOKEN_TTL, PLAN_TOKEN_STORE_SUBDIR,
};
pub use mobile::{
    mobile_tool_definitions, MobileBatchItemOutcome, MobileBatchItemStatus, MobilePlannedPrintItem,
    MobilePrintBackend, MobilePrinterStatusReport, MobilePrinterSummary, MobileSubmitBatchRequest,
    MobileSubmitBatchResult, DEFAULT_MOBILE_PLAN_TOKEN_TTL,
    EMBEDDED_MOBILE_DIRECT_PRINTING_TOOL_NAMES,
};

pub const CUPS_PRINTING_TOOL_NAMES: &[&str] = &[
    "printer_status",
    "plan_timetable_day_print",
    "plan_timetable_week_print",
    "plan_file_print_batch",
    "submit_print_batch",
];

pub const EMBEDDED_MOBILE_PRINTING_TOOL_NAMES: &[&str] = &["list_print_profiles"];

#[cfg(feature = "printing")]
pub const PRINTING_TOOL_NAMES: &[&str] = &[
    "printer_status",
    "list_print_profiles",
    "plan_timetable_day_print",
    "plan_timetable_week_print",
    "plan_file_print_batch",
    "submit_print_batch",
];

#[cfg(not(feature = "printing"))]
pub const PRINTING_TOOL_NAMES: &[&str] = EMBEDDED_MOBILE_PRINTING_TOOL_NAMES;

pub fn printing_tool_names_for_mode(mode: McpMode) -> &'static [&'static str] {
    printing_tool_names_for_mode_and_mobile(mode, false)
}

pub fn printing_tool_names_for_mode_and_mobile(
    mode: McpMode,
    has_mobile_printing: bool,
) -> &'static [&'static str] {
    match mode {
        McpMode::LocalDesktop => PRINTING_TOOL_NAMES,
        McpMode::EmbeddedMobile if has_mobile_printing => {
            EMBEDDED_MOBILE_DIRECT_PRINTING_TOOL_NAMES
        }
        McpMode::EmbeddedMobile => EMBEDDED_MOBILE_PRINTING_TOOL_NAMES,
    }
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    tool_definitions_for_mode(McpMode::LocalDesktop)
}

pub fn tool_definitions_for_mode(mode: McpMode) -> Vec<ToolDefinition> {
    tool_definitions_for_mode_and_mobile(mode, false)
}

pub fn tool_definitions_for_mode_and_mobile(
    mode: McpMode,
    has_mobile_printing: bool,
) -> Vec<ToolDefinition> {
    match mode {
        McpMode::EmbeddedMobile if has_mobile_printing => mobile::mobile_tool_definitions(),
        McpMode::EmbeddedMobile => vec![list_print_profiles_tool_definition()],
        McpMode::LocalDesktop => {
            #[cfg(feature = "printing")]
            {
                cups::tool_definitions()
            }
            #[cfg(not(feature = "printing"))]
            {
                vec![list_print_profiles_tool_definition()]
            }
        }
    }
}

pub fn list_print_profiles_tool_definition() -> ToolDefinition {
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct EmptyArgs {}

pub fn handle_list_print_profiles(vault: &Vault, arguments: Value) -> ToolCallResult {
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
