use serde_json::Value;

use crate::mcp::inbox_triage;
use crate::mcp::overview;
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::mcp::search;
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    let mut tools = vec![overview::overview_tool_definition()];
    tools.extend(search::tool_definitions());
    tools.extend(inbox_triage::tool_definitions());
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> ToolCallResult {
    if name == "get_vault_overview" {
        return overview::handle_get_vault_overview(vault);
    }
    if let Some(result) = inbox_triage::try_call_tool(vault, name, &arguments) {
        return result;
    }
    if let Some(result) = search::call_tool(vault, name, arguments) {
        return result;
    }
    ToolCallResult::error(format!("Unknown tool: {name}"))
}
