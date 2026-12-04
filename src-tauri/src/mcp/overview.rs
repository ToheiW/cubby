use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{
    JsonRpcError, ResourceContents, ResourceDefinition, ToolAnnotations, ToolCallResult,
    ToolDefinition,
};
use crate::vault::{TimetableOverviewSummary, Vault, VaultError};

pub const VAULT_OVERVIEW_URI: &str = "vault://overview";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OverviewTheme {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OverviewTag {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VaultOverview {
    pub name: String,
    pub theme_count: usize,
    pub lesson_count: usize,
    pub asset_count: usize,
    pub inbox_count: usize,
    pub themes: Vec<OverviewTheme>,
    pub tags: Vec<OverviewTag>,
    pub timetable: TimetableOverviewSummary,
}

pub fn build_vault_overview(vault: &Vault) -> Result<VaultOverview, VaultError> {
    let info = vault.info()?;
    let themes = vault
        .list_themes()?
        .into_iter()
        .map(|theme| OverviewTheme {
            id: theme.id,
            name: theme.name,
            icon: theme.icon,
            color: theme.color,
        })
        .collect();
    let tags = vault
        .list_tags()?
        .into_iter()
        .map(|tag| OverviewTag {
            id: tag.id,
            name: tag.name,
        })
        .collect();
    let timetable = vault.get_timetable_overview_summary()?;

    Ok(VaultOverview {
        name: info.name,
        theme_count: info.theme_count,
        lesson_count: info.lesson_count,
        asset_count: info.asset_count,
        inbox_count: info.inbox_count,
        themes,
        tags,
        timetable,
    })
}

pub fn list_resources() -> Vec<ResourceDefinition> {
    let mut resources = vec![ResourceDefinition {
        uri: VAULT_OVERVIEW_URI.to_string(),
        name: "Vault Overview".to_string(),
        description: "Summary of the active Vault including name, Theme/Lesson/Asset/Inbox counts, all Themes, all Tags, and a lightweight Timetable summary.".to_string(),
        mime_type: "application/json".to_string(),
    }];
    resources.extend(crate::mcp::timetable::resource_definitions());
    resources
}

pub fn read_resource(vault: &Vault, uri: &str) -> Result<ResourceContents, JsonRpcError> {
    if let Some(result) = crate::mcp::timetable::read_resource(vault, uri) {
        return result;
    }

    if uri != VAULT_OVERVIEW_URI {
        return Err(JsonRpcError::resource_not_found(uri));
    }

    let overview = build_vault_overview(vault)
        .map_err(|err| JsonRpcError::internal_error(format!("Failed to read Vault overview: {err}")))?;
    let text = serde_json::to_string_pretty(&overview)
        .map_err(|err| JsonRpcError::internal_error(format!("Failed to serialize Vault overview: {err}")))?;

    Ok(ResourceContents {
        uri: VAULT_OVERVIEW_URI.to_string(),
        mime_type: "application/json".to_string(),
        text,
    })
}

pub fn overview_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_vault_overview".to_string(),
        description: "Return the active Vault overview: Vault name, item counts (Themes, Lessons, Assets, Inbox), all Themes (id, name, icon, color), all Tags (id, name), and a lightweight Timetable summary (currentWeekStartDate, plannedWeekCount, hasScheduleTemplate). Call this first to learn the curriculum taxonomy and Timetable state before searching, planning, or saving.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetVaultOverviewArgs {}

pub fn handle_get_vault_overview(vault: &Vault, arguments: Value) -> ToolCallResult {
    if let Err(err) = serde_json::from_value::<GetVaultOverviewArgs>(arguments) {
        return ToolCallResult::error(format!("Invalid get_vault_overview arguments: {err}"));
    }
    match build_vault_overview(vault) {
        Ok(overview) => ToolCallResult::json(&overview),
        Err(err) => ToolCallResult::error(format!("Failed to load Vault overview: {err}")),
    }
}
