use crate::mcp::protocol::{JsonRpcError, ResourceContents, ResourceDefinition};
use crate::mcp::{overview, timetable};
use crate::vault::Vault;

pub fn list_resources() -> Vec<ResourceDefinition> {
    let mut resources = overview::resource_definitions();
    resources.extend(timetable::resource_definitions());
    resources
}

pub fn read_resource(vault: &Vault, uri: &str) -> Result<ResourceContents, JsonRpcError> {
    overview::read_resource(vault, uri)
        .or_else(|| timetable::read_resource(vault, uri))
        .unwrap_or_else(|| Err(JsonRpcError::resource_not_found(uri)))
}
