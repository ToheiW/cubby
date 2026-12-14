use crate::mcp::protocol::{JsonRpcError, ResourceContents, ResourceDefinition};
use crate::mcp::{classroom, overview, timetable, McpMode};
use crate::vault::Vault;

pub fn list_resources() -> Vec<ResourceDefinition> {
    let mut resources = overview::resource_definitions();
    resources.extend(timetable::resource_definitions());
    resources.extend(classroom::resource_definitions());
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
        .unwrap_or_else(|| Err(JsonRpcError::resource_not_found(uri)))
}
