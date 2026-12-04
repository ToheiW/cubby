use serde_json::Value;

use crate::mcp::lessons;
use crate::mcp::overview;
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    let mut tools = vec![overview::overview_tool_definition()];
    tools.extend(lessons::tool_definitions());
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> ToolCallResult {
    match name {
        "get_vault_overview" => overview::handle_get_vault_overview(vault),
        "create_lesson" => lessons::handle_create_lesson(vault, arguments),
        "update_lesson" => lessons::handle_update_lesson(vault, arguments),
        _ => ToolCallResult::error(format!("Unknown tool: {name}")),
    }
}
