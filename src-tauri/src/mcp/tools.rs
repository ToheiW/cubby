use serde_json::Value;

use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::mcp::{assets, inbox_triage, inspect, lessons, overview, search, taxonomy};
use crate::quicklook::{MacOsQuickLookThumbnailer, QuickLookThumbnailer};
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    let mut tools = vec![
        overview::overview_tool_definition(),
        inspect::inspect_item_tool_definition(),
    ];
    tools.extend(search::tool_definitions());
    tools.extend(inbox_triage::tool_definitions());
    tools.extend(lessons::tool_definitions());
    tools.extend(taxonomy::tool_definitions());
    tools.extend(assets::tool_definitions());
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> ToolCallResult {
    call_tool_with_thumbnailer(vault, &MacOsQuickLookThumbnailer, name, arguments)
}

pub fn call_tool_with_thumbnailer(
    vault: &mut Vault,
    thumbnailer: &dyn QuickLookThumbnailer,
    name: &str,
    arguments: Value,
) -> ToolCallResult {
    if name == "get_vault_overview" {
        return overview::handle_get_vault_overview(vault);
    }
    if name == "inspect_item" {
        return inspect::handle_inspect_item(vault, thumbnailer, arguments);
    }
    if let Some(result) = inbox_triage::try_call_tool(vault, name, &arguments) {
        return result;
    }
    if name == "create_lesson" {
        return lessons::handle_create_lesson(vault, arguments);
    }
    if name == "update_lesson" {
        return lessons::handle_update_lesson(vault, arguments);
    }
    if let Some(result) = taxonomy::call_tool(vault, name, arguments.clone()) {
        return result;
    }
    if let Some(result) = assets::call_tool(vault, name, arguments.clone()) {
        return result;
    }
    if let Some(result) = search::call_tool(vault, name, arguments) {
        return result;
    }
    ToolCallResult::error(format!("Unknown tool: {name}"))
}
