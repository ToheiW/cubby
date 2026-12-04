use serde_json::Value;

use crate::mcp::{inspect, overview};
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::quicklook::{MacOsQuickLookThumbnailer, QuickLookThumbnailer};
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    vec![
        overview::overview_tool_definition(),
        inspect::inspect_item_tool_definition(),
    ]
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
    match name {
        "get_vault_overview" => overview::handle_get_vault_overview(vault),
        "inspect_item" => inspect::handle_inspect_item(vault, thumbnailer, arguments),
        _ => ToolCallResult::error(format!("Unknown tool: {name}")),
    }
}
