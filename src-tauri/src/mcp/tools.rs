use serde_json::Value;

use crate::mcp::inbox_triage;
use crate::mcp::overview;
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    let mut tools = vec![overview::overview_tool_definition()];
    tools.extend(inbox_triage::tool_definitions());
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> ToolCallResult {
    if let Some(result) = inbox_triage::try_call_tool(vault, name, &arguments) {
        return result;
    }

    match name {
        "get_vault_overview" => overview::handle_get_vault_overview(vault),
        _ => ToolCallResult::error(format!("Unknown tool: {name}")),
    }
}
