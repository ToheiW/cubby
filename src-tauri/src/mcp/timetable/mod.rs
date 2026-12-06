pub mod manage;
pub mod parsing;
pub mod read;
pub mod schedule;
pub mod views;

use serde_json::Value;

use crate::mcp::protocol::{
    JsonRpcError, ResourceContents, ResourceDefinition, ToolCallResult, ToolDefinition,
};
use crate::vault::Vault;

pub const SCHEDULE_TEMPLATE_URI: &str = "vault://schedule-template";

pub fn resource_definitions() -> Vec<ResourceDefinition> {
    vec![ResourceDefinition {
        uri: SCHEDULE_TEMPLATE_URI.to_string(),
        name: "Schedule Template".to_string(),
        description: "Read-only global Schedule Template defining default active weekdays, shared daily time rows, per-weekday Slot labels, and soft noPlanNeeded planning hints inherited by untouched Timetable Weeks.".to_string(),
        mime_type: "application/json".to_string(),
    }]
}

pub fn read_resource(vault: &Vault, uri: &str) -> Option<Result<ResourceContents, JsonRpcError>> {
    if uri != SCHEDULE_TEMPLATE_URI {
        return None;
    }

    let result = vault
        .get_schedule_template()
        .map_err(|err| {
            JsonRpcError::internal_error(format!("Failed to read Schedule Template: {err}"))
        })
        .and_then(|template| {
            serde_json::to_string_pretty(&template).map_err(|err| {
                JsonRpcError::internal_error(format!("Failed to serialize Schedule Template: {err}"))
            })
        })
        .map(|text| ResourceContents {
            uri: SCHEDULE_TEMPLATE_URI.to_string(),
            mime_type: "application/json".to_string(),
            text,
        });

    Some(result)
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    let mut tools = read::tool_definitions();
    tools.extend(schedule::tool_definitions());
    tools.extend(manage::tool_definitions());
    tools
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "get_schedule_template" | "list_timetable_weeks" | "get_timetable_week" => {
            read::call_tool(vault, name, arguments)
        }
        "schedule_timetable_items" | "update_timetable_slot" => {
            schedule::call_tool(vault, name, arguments)
        }
        "manage_timetable_week" => manage::call_tool(vault, name, arguments),
        _ => None,
    }
}
