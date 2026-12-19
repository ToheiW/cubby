use crate::mcp::protocol::{JsonRpcError, ResourceContents, ResourceDefinition};
use crate::mcp::{classroom, overview, planning, timetable, McpMode};
use crate::vault::Vault;

/// Lists every Desktop MCP resource (including the Desktop-only `vault://classroom/pulse`).
pub fn list_resources() -> Vec<ResourceDefinition> {
    list_resources_for_mode(McpMode::LocalDesktop)
}

pub fn list_resources_for_mode(mode: McpMode) -> Vec<ResourceDefinition> {
    let mut resources = overview::resource_definitions();
    resources.extend(timetable::resource_definitions());
    resources.extend(classroom::resource_definitions());
    if mode == McpMode::LocalDesktop {
        resources.extend(planning::resource_definitions());
    }
    resources
}

pub fn read_resource(vault: &Vault, uri: &str) -> Result<ResourceContents, JsonRpcError> {
    read_resource_for_mode(vault, McpMode::LocalDesktop, uri)
}

pub fn read_resource_for_mode(
    vault: &Vault,
    mode: McpMode,
    uri: &str,
) -> Result<ResourceContents, JsonRpcError> {
    read_resource_for_mode_and_mobile(vault, mode, false, uri)
}

pub fn read_resource_for_mode_and_mobile(
    vault: &Vault,
    mode: McpMode,
    has_mobile_printing: bool,
    uri: &str,
) -> Result<ResourceContents, JsonRpcError> {
    overview::read_resource_for_mode_and_mobile(vault, mode, has_mobile_printing, uri)
        .or_else(|| timetable::read_resource(vault, uri))
        .or_else(|| classroom::read_resource(vault, uri))
        .or_else(|| {
            // `vault://classroom/pulse` is Desktop-only; mobile reads the same data via
            // `get_planning_insights`.
            if mode == McpMode::LocalDesktop {
                planning::read_resource(vault, uri)
            } else {
                None
            }
        })
        .unwrap_or_else(|| Err(JsonRpcError::resource_not_found(uri)))
}
