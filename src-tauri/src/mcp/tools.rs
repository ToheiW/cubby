use serde_json::Value;

use crate::mcp::{assets, overview, taxonomy};
use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::vault::Vault;

pub fn list_tools() -> Vec<ToolDefinition> {
    let mut tools = vec![overview::overview_tool_definition()];
    tools.extend(taxonomy::tool_definitions());
    tools.extend(assets::tool_definitions());
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> ToolCallResult {
    if name == "get_vault_overview" {
        return overview::handle_get_vault_overview(vault);
    }
    if let Some(result) = taxonomy::call_tool(vault, name, arguments.clone()) {
        return result;
    }
    if let Some(result) = assets::call_tool(vault, name, arguments) {
        return result;
    }
    ToolCallResult::error(format!("Unknown tool: {name}"))
}
