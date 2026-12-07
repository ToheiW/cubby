use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{
    JsonRpcError, ResourceContents, ResourceDefinition, ToolAnnotations, ToolCallResult,
    ToolDefinition,
};
use crate::mcp::timetable::read::TIMETABLE_READ_TOOL_NAMES;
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
    pub timetable_read_tools: Vec<String>,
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
        timetable_read_tools: TIMETABLE_READ_TOOL_NAMES
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
    })
}

pub fn resource_definitions() -> Vec<ResourceDefinition> {
    vec![ResourceDefinition {
        uri: VAULT_OVERVIEW_URI.to_string(),
        name: "Vault Overview".to_string(),
        description: "Summary of the active Vault including name, Theme/Lesson/Asset/Inbox counts, all Themes, all Tags, and a lightweight Timetable summary.".to_string(),
        mime_type: "application/json".to_string(),
    }]
}

pub fn read_resource(vault: &Vault, uri: &str) -> Option<Result<ResourceContents, JsonRpcError>> {
    if uri != VAULT_OVERVIEW_URI {
        return None;
    }

    let result = build_vault_overview(vault)
        .map_err(|err| JsonRpcError::internal_error(format!("Failed to read Vault overview: {err}")))
        .and_then(|overview| {
            serde_json::to_string_pretty(&overview).map_err(|err| {
                JsonRpcError::internal_error(format!("Failed to serialize Vault overview: {err}"))
            })
        })
        .map(|text| ResourceContents {
            uri: VAULT_OVERVIEW_URI.to_string(),
            mime_type: "application/json".to_string(),
            text,
        });

    Some(result)
}

pub fn overview_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_vault_overview".to_string(),
        description: "Return the active Vault overview: Vault name, item counts (Themes, Lessons, Assets, Inbox), all Themes (id, name, icon, color), all Tags (id, name), and a lightweight Timetable summary (currentWeekStartDate, plannedWeekCount, hasScheduleTemplate). This overview does NOT include individual Timetable Slots—call get_timetable_week to read a week's daily Slots, times, labels, notes, and scheduled Lessons/Assets/Asset Groups, get_schedule_template to read the default weekly Slot template, or list_timetable_weeks to browse planned weeks.".to_string(),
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
