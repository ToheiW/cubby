use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::calendar::{
    build_calendar_overview_summary, CalendarOverviewSummary, CALENDAR_TOOL_NAMES,
};
use crate::mcp::classroom::{
    build_classroom_overview_summary, ClassroomOverviewSummary, CLASSROOM_TOOL_NAMES,
};
use crate::mcp::photo_coverage::{
    build_photo_coverage_overview_summary, PhotoCoverageOverviewSummary,
};
use crate::mcp::printing::printing_tool_names_for_mode_and_mobile;
use crate::mcp::protocol::{
    JsonRpcError, ResourceContents, ResourceDefinition, ToolAnnotations, ToolCallResult,
    ToolDefinition,
};
use crate::mcp::timetable::read::TIMETABLE_READ_TOOL_NAMES;
use crate::mcp::McpMode;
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
    pub print_profile_count: usize,
    pub themes: Vec<OverviewTheme>,
    pub tags: Vec<OverviewTag>,
    pub timetable: TimetableOverviewSummary,
    pub timetable_read_tools: Vec<String>,
    pub calendar: CalendarOverviewSummary,
    pub calendar_tools: Vec<String>,
    pub classroom: ClassroomOverviewSummary,
    pub classroom_tools: Vec<String>,
    pub photo_coverage: PhotoCoverageOverviewSummary,
    pub printing_tools: Vec<String>,
}

pub fn build_vault_overview(vault: &Vault) -> Result<VaultOverview, VaultError> {
    build_vault_overview_for_mode(vault, McpMode::LocalDesktop)
}

pub fn build_vault_overview_for_mode(
    vault: &Vault,
    mode: McpMode,
) -> Result<VaultOverview, VaultError> {
    build_vault_overview_for_mode_and_mobile(vault, mode, false)
}

pub fn build_vault_overview_for_mode_and_mobile(
    vault: &Vault,
    mode: McpMode,
    has_mobile_printing: bool,
) -> Result<VaultOverview, VaultError> {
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
    let calendar = build_calendar_overview_summary(vault)?;
    let classroom = build_classroom_overview_summary(vault)?;
    let photo_coverage = build_photo_coverage_overview_summary(vault)?;
    let print_profile_count = vault.list_print_profiles()?.len();

    Ok(VaultOverview {
        name: info.name,
        theme_count: info.theme_count,
        lesson_count: info.lesson_count,
        asset_count: info.asset_count,
        inbox_count: info.inbox_count,
        print_profile_count,
        themes,
        tags,
        timetable,
        timetable_read_tools: TIMETABLE_READ_TOOL_NAMES
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        calendar,
        calendar_tools: CALENDAR_TOOL_NAMES
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        classroom,
        classroom_tools: CLASSROOM_TOOL_NAMES
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
        photo_coverage,
        printing_tools: printing_tool_names_for_mode_and_mobile(mode, has_mobile_printing)
            .iter()
            .map(|name| (*name).to_string())
            .collect(),
    })
}

pub fn resource_definitions() -> Vec<ResourceDefinition> {
    vec![ResourceDefinition {
        uri: VAULT_OVERVIEW_URI.to_string(),
        name: "Vault Overview".to_string(),
        description: "Summary of the active Vault including name, Theme/Lesson/Asset/Inbox/Print Profile counts, all Themes, all Tags, a lightweight Timetable summary, a Calendar summary (upcoming Calendar Events in the next 30 days plus open/overdue/due-today Todo counts), a Classroom summary (active Class ID/name, active Student count, under-target count, waiting Unsorted Notes count, open/draft Monthly Reports count), a non-biometric Photo Coverage summary (active Semester, Photo Activity count, Unassigned photo count, Ready/Done report counts), and available Timetable, Calendar, Classroom, and Printing tool names.".to_string(),
        mime_type: "application/json".to_string(),
    }]
}

pub fn read_resource(vault: &Vault, uri: &str) -> Option<Result<ResourceContents, JsonRpcError>> {
    read_resource_for_mode(vault, McpMode::LocalDesktop, uri)
}

pub fn read_resource_for_mode(
    vault: &Vault,
    mode: McpMode,
    uri: &str,
) -> Option<Result<ResourceContents, JsonRpcError>> {
    read_resource_for_mode_and_mobile(vault, mode, false, uri)
}

pub fn read_resource_for_mode_and_mobile(
    vault: &Vault,
    mode: McpMode,
    has_mobile_printing: bool,
    uri: &str,
) -> Option<Result<ResourceContents, JsonRpcError>> {
    if uri != VAULT_OVERVIEW_URI {
        return None;
    }

    let result = build_vault_overview_for_mode_and_mobile(vault, mode, has_mobile_printing)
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
    overview_tool_definition_for_mode(McpMode::LocalDesktop)
}

pub fn overview_tool_definition_for_mode(mode: McpMode) -> ToolDefinition {
    overview_tool_definition_for_mode_and_mobile(mode, false)
}

pub fn overview_tool_definition_for_mode_and_mobile(
    mode: McpMode,
    has_mobile_printing: bool,
) -> ToolDefinition {
    let printing_tools_clause = {
        let names = printing_tool_names_for_mode_and_mobile(mode, has_mobile_printing);
        if names.len() > 1 {
            format!(
                "and available Timetable, Calendar, Classroom, and Printing tool names ({})",
                names.join(", ")
            )
        } else {
            format!(
                "and available Timetable, Calendar, Classroom, and Print Profile tool names ({})",
                names.join(", ")
            )
        }
    };
    ToolDefinition {
        name: "get_vault_overview".to_string(),
        description: format!(
            "Return the active Vault overview: Vault name, item counts (Themes, Lessons, Assets, Inbox, Print Profiles), all Themes (id, name, icon, color), all Tags (id, name), a lightweight Timetable summary (currentWeekStartDate, plannedWeekCount, hasScheduleTemplate), a Calendar summary (upcoming Calendar Events in the next 30 days plus open, overdue, and due-today non-prep Todo counts), a Classroom summary (activeClassId, activeClassName, activeClassCount, activeStudentCount, underTargetStudentCount, waitingUnsortedNoteCount, openMonthlyReportCount), a non-biometric Photo Coverage summary (activeSemesterId, activeSemesterName, photoActivityCount, unassignedPhotoCount, readyReportCount, doneReportCount), {printing_tools_clause}. This overview does NOT include individual Timetable Slots—call get_timetable_week to read a week's daily Slots, times, labels, notes, and scheduled Lessons/Assets/Asset Groups, get_schedule_template to read the default weekly Slot template, list_timetable_weeks to browse planned weeks, list_calendar_events / list_calendar_todos to inspect full School Calendar Events and Todos, or vault://classroom/roster / get_classroom_roster / get_coverage_radar / list_observations / list_unsorted_notes / list_monthly_reports / list_photo_activities / get_semester_photo_report_summary to inspect Classroom Observations, Coverage Radar, Unsorted Notes, Monthly Reports, and non-biometric Photo Coverage."
        ),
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
    handle_get_vault_overview_for_mode(vault, McpMode::LocalDesktop, arguments)
}

pub fn handle_get_vault_overview_for_mode(
    vault: &Vault,
    mode: McpMode,
    arguments: Value,
) -> ToolCallResult {
    handle_get_vault_overview_for_mode_and_mobile(vault, mode, false, arguments)
}

pub fn handle_get_vault_overview_for_mode_and_mobile(
    vault: &Vault,
    mode: McpMode,
    has_mobile_printing: bool,
    arguments: Value,
) -> ToolCallResult {
    if let Err(err) = serde_json::from_value::<GetVaultOverviewArgs>(arguments) {
        return ToolCallResult::error(format!("Invalid get_vault_overview arguments: {err}"));
    }
    match build_vault_overview_for_mode_and_mobile(vault, mode, has_mobile_printing) {
        Ok(overview) => ToolCallResult::json(&overview),
        Err(err) => ToolCallResult::error(format!("Failed to load Vault overview: {err}")),
    }
}
