mod observations;
mod reports;
mod roster;
#[cfg(test)]
mod tests;

use chrono::NaiveDate;
use serde_json::Value;

use crate::mcp::protocol::{ToolCallResult, ToolDefinition};
use crate::vault::{Class, Vault};

pub const CLASSROOM_ROSTER_URI: &str = "vault://classroom/roster";

pub const CLASSROOM_TOOL_NAMES: &[&str] = &[
    "get_classroom_roster",
    "get_coverage_radar",
    "list_observations",
    "list_unsorted_notes",
    "list_monthly_reports",
    "get_monthly_report",
    "list_photo_activities",
    "get_semester_photo_report_summary",
    "create_observation",
    "update_observation",
    "capture_unsorted_note",
    "triage_unsorted_note",
    "upsert_collation_group",
    "save_monthly_report_draft",
    "delete_observation",
    "dismiss_unsorted_note",
];

pub use roster::{
    build_classroom_overview_summary, read_resource, resource_definitions,
    ClassroomOverviewSummary, McpActiveClassSummary, McpClassSummary, McpClassroomRosterPayload,
    McpLearningDomain, McpReportSection, McpStudent,
};

pub fn tool_definitions() -> Vec<ToolDefinition> {
    let mut defs = vec![
        roster::get_classroom_roster_tool_definition(),
        roster::get_coverage_radar_tool_definition(),
        observations::list_observations_tool_definition(),
        observations::list_unsorted_notes_tool_definition(),
        reports::list_monthly_reports_tool_definition(),
        reports::get_monthly_report_tool_definition(),
    ];
    defs.extend(crate::mcp::photo_coverage::tool_definitions());
    defs.extend([
        observations::create_observation_tool_definition(),
        observations::update_observation_tool_definition(),
        observations::capture_unsorted_note_tool_definition(),
        observations::triage_unsorted_note_tool_definition(),
        reports::upsert_collation_group_tool_definition(),
        reports::save_monthly_report_draft_tool_definition(),
        observations::delete_observation_tool_definition(),
        observations::dismiss_unsorted_note_tool_definition(),
    ]);
    defs
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    if let Some(result) = crate::mcp::photo_coverage::call_tool(vault, name, arguments.clone()) {
        return Some(result);
    }
    match name {
        "get_classroom_roster" => Some(roster::handle_get_classroom_roster(vault, arguments)),
        "get_coverage_radar" => Some(roster::handle_get_coverage_radar(vault, arguments)),
        "list_observations" => Some(observations::handle_list_observations(vault, arguments)),
        "list_unsorted_notes" => Some(observations::handle_list_unsorted_notes(vault, arguments)),
        "list_monthly_reports" => Some(reports::handle_list_monthly_reports(vault, arguments)),
        "get_monthly_report" => Some(reports::handle_get_monthly_report(vault, arguments)),
        "create_observation" => Some(observations::handle_create_observation(vault, arguments)),
        "update_observation" => Some(observations::handle_update_observation(vault, arguments)),
        "capture_unsorted_note" => {
            Some(observations::handle_capture_unsorted_note(vault, arguments))
        }
        "triage_unsorted_note" => Some(observations::handle_triage_unsorted_note(vault, arguments)),
        "upsert_collation_group" => Some(reports::handle_upsert_collation_group(vault, arguments)),
        "save_monthly_report_draft" => {
            Some(reports::handle_save_monthly_report_draft(vault, arguments))
        }
        "delete_observation" => Some(observations::handle_delete_observation(vault, arguments)),
        "dismiss_unsorted_note" => {
            Some(observations::handle_dismiss_unsorted_note(vault, arguments))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Shared Helpers
// ---------------------------------------------------------------------------

pub(crate) fn resolve_target_class(
    vault: &Vault,
    requested_class_id: Option<&str>,
) -> Result<Class, ToolCallResult> {
    match requested_class_id {
        Some(class_id) => vault
            .get_class(class_id)
            .map_err(|err| ToolCallResult::error(format!("Failed to load Class '{class_id}': {err}"))),
        None => vault
            .list_classes(false)
            .map_err(|err| ToolCallResult::error(format!("Failed to list Classes: {err}")))?
            .into_iter()
            .next()
            .ok_or_else(|| {
                ToolCallResult::error(
                    "No active Class found in this Vault. Create a Class on Desktop or iPhone first.",
                )
            }),
    }
}

fn parse_iso_date(label: &str, value: &str) -> Result<NaiveDate, ToolCallResult> {
    let trimmed = value.trim();
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m-%d").to_string() == trimmed)
        .ok_or_else(|| {
            ToolCallResult::error(format!(
                "Invalid {label}: expected YYYY-MM-DD, got '{trimmed}'"
            ))
        })
}

fn structured_error_json(payload: &Value) -> ToolCallResult {
    let text = serde_json::to_string_pretty(payload).unwrap_or_else(|_| payload.to_string());
    ToolCallResult::error(text)
}
