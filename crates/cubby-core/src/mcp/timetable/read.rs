use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::timetable::parsing::{parse_item_kind, parse_optional_week_date};
use crate::mcp::timetable::views::McpTimetableWeekView;
use crate::vault::{ListTimetableWeeksInput, Vault};

pub const TIMETABLE_READ_TOOL_NAMES: &[&str] = &[
    "get_timetable_week",
    "get_schedule_template",
    "list_timetable_weeks",
];

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        get_schedule_template_tool_definition(),
        list_timetable_weeks_tool_definition(),
        get_timetable_week_tool_definition(),
    ]
}

pub fn call_tool(vault: &Vault, name: &str, arguments: &Value) -> Option<ToolCallResult> {
    match name {
        "get_schedule_template" => Some(handle_get_schedule_template(vault, arguments.clone())),
        "list_timetable_weeks" => Some(handle_list_timetable_weeks(vault, arguments.clone())),
        "get_timetable_week" => Some(handle_get_timetable_week(vault, arguments.clone())),
        _ => None,
    }
}

fn get_schedule_template_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_schedule_template".to_string(),
        description: "Read the global Schedule Template defining the default weekly Timetable structure: active weekdays, daily time rows, per-weekday Slot label overrides, and soft noPlanNeeded planning hints. Mirrors vault://schedule-template.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn list_timetable_weeks_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_timetable_weeks".to_string(),
        description: "Read and browse planned Timetable Weeks ordered newest-first, showing scheduled Slot item counts, Unscheduled Tray counts, Days Off, week notes, and total matching count. Supports optional date-range filters (normalized to Monday), scheduled Lesson/Asset/Asset Group lookup across Slots and Unscheduled Trays, and limit pagination.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "from_date": {
                    "type": "string",
                    "description": "Optional inclusive lower-bound date (YYYY-MM-DD, normalized to that week's Monday)."
                },
                "to_date": {
                    "type": "string",
                    "description": "Optional inclusive upper-bound date (YYYY-MM-DD, normalized to that week's Monday)."
                },
                "item_kind": {
                    "type": "string",
                    "enum": ["lesson", "asset", "asset_group"],
                    "description": "Optional item kind to filter Timetable Weeks containing a specific scheduled item. Must be paired with item_id."
                },
                "item_id": {
                    "type": "string",
                    "description": "Optional Lesson, Asset, or Asset Group ID to find every Timetable Week where it appears in a Slot or Unscheduled Tray. Must be paired with item_kind."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 100,
                    "description": "Maximum number of Timetable Weeks to return (default 25, max 100). totalCount always reports all matching weeks."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn get_timetable_week_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_timetable_week".to_string(),
        description: "Read a Timetable Week's full weekly schedule grid and individual Slots (days with weekday/dayName/date/Day Off flags and compact prepReadiness counts on active days, daily time rows, Slots with effective labels/times/noPlanNeeded hints/notes and scheduled Lessons, Assets, and Asset Groups, plus Unscheduled Tray items, week-level prepReadiness, isMaterialized, and templateDiffers). Use this tool whenever you need to read what is scheduled on Monday–Sunday or inspect Timetable Slots. Defaults to the current week when week_date is omitted, normalizes any YYYY-MM-DD date to Monday, and projects untouched weeks read-only from the live Schedule Template without writing to vault.db. Pass include_prep_summary: true to also include weekly Prop checklists (propsByLesson, deduplicatedProps), missing-file warnings, excluded inactive item count, Bundle size estimate, and the full weekly prepChecklist.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within the target week (normalized to that week's Monday). Defaults to the current local week when omitted."
                },
                "include_prep_summary": {
                    "type": "boolean",
                    "description": "When true, include prepSummary (propsByLesson, deduplicatedProps, missingAssets, excludedInactiveItemCount, and bundleEstimate) and the full weekly prepChecklist. Defaults to false."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetScheduleTemplateArgs {}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListTimetableWeeksArgs {
    #[serde(default)]
    from_date: Option<String>,
    #[serde(default)]
    to_date: Option<String>,
    #[serde(default)]
    item_kind: Option<String>,
    #[serde(default)]
    item_id: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetTimetableWeekArgs {
    #[serde(default)]
    week_date: Option<String>,
    #[serde(default)]
    include_prep_summary: bool,
}

fn handle_get_schedule_template(vault: &Vault, arguments: Value) -> ToolCallResult {
    if let Err(err) = serde_json::from_value::<GetScheduleTemplateArgs>(arguments) {
        return ToolCallResult::error(format!("Invalid get_schedule_template arguments: {err}"));
    }

    match vault.get_schedule_template() {
        Ok(template) => ToolCallResult::json(&template),
        Err(err) => ToolCallResult::error(format!("Failed to load Schedule Template: {err}")),
    }
}

fn handle_list_timetable_weeks(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListTimetableWeeksArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_timetable_weeks arguments: {err}"))
        }
    };

    let from_date = match parse_optional_week_date(args.from_date.as_deref(), "from_date") {
        Ok(date) => date,
        Err(err) => return ToolCallResult::error(err),
    };
    let to_date = match parse_optional_week_date(args.to_date.as_deref(), "to_date") {
        Ok(date) => date,
        Err(err) => return ToolCallResult::error(err),
    };
    let item_kind = match args.item_kind.as_deref() {
        Some(raw) => match parse_item_kind(raw) {
            Ok(kind) => Some(kind),
            Err(err) => return ToolCallResult::error(err),
        },
        None => None,
    };

    match vault.list_timetable_weeks(ListTimetableWeeksInput {
        from_date,
        to_date,
        item_kind,
        item_id: args.item_id,
        limit: args.limit,
    }) {
        Ok(result) => ToolCallResult::json(&result),
        Err(err) => ToolCallResult::error(format!("Failed to list Timetable Weeks: {err}")),
    }
}

fn handle_get_timetable_week(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetTimetableWeekArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid get_timetable_week arguments: {err}"))
        }
    };

    let normalized_week_date = match parse_optional_week_date(args.week_date.as_deref(), "week_date")
    {
        Ok(date) => date,
        Err(err) => return ToolCallResult::error(err),
    };

    let (week, template_differs) = match vault
        .get_timetable_week_with_template_differs(normalized_week_date.as_deref())
    {
        Ok(loaded) => loaded,
        Err(err) => return ToolCallResult::error(format!("Failed to load Timetable Week: {err}")),
    };

    let prep_checklist = match vault.build_timetable_week_prep_checklist(&week) {
        Ok(checklist) => checklist,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Failed to build Timetable Week Prep Checklist: {err}"
            ))
        }
    };

    let prep_summary = if args.include_prep_summary {
        match vault.get_timetable_week_prep_summary_for_week(&week) {
            Ok(summary) => Some(summary),
            Err(err) => {
                return ToolCallResult::error(format!(
                    "Failed to build Timetable Week prep summary: {err}"
                ))
            }
        }
    } else {
        None
    };

    let view = McpTimetableWeekView::from_week_with_prep(
        week,
        template_differs,
        prep_summary,
        prep_checklist,
        args.include_prep_summary,
    );
    ToolCallResult::json(&view)
}
