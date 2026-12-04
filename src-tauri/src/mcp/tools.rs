use serde_json::Value;

use crate::mcp::overview;
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    vec![overview::overview_tool_definition()]
}

pub fn call_tool(vault: &mut Vault, name: &str, _arguments: Value) -> ToolCallResult {
    match name {
        "get_vault_overview" => overview::handle_get_vault_overview(vault),
        _ => ToolCallResult::error(format!("Unknown tool: {name}")),
    }
}
