use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::timetable::parsing::{
    parse_optional_week_date, parse_required_week_date, weekday_json_schema, WeekdayInput,
};
use crate::mcp::timetable::views::McpTimetableWeekView;
use crate::vault::{
    HideTimetableWeekRowInput, ReorderTimetableWeekRowsInput, RestoreTimetableWeekRowInput,
    SetTimetableDayOffInput, SetTimetableWeekNoteInput, ToggleTimetableExtraDayInput,
    UpsertTimetableWeekRowInput, Vault,
};

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![manage_timetable_week_tool_definition()]
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "manage_timetable_week" => Some(handle_manage_timetable_week(vault, arguments)),
        _ => None,
    }
}

fn manage_timetable_week_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "manage_timetable_week".to_string(),
        description: "Manage week-level Timetable Week notes, structure overrides, Schedule Template syncing, and copying from another Timetable Week without altering the global Schedule Template. Requires an explicit week_date (YYYY-MM-DD, normalized to Monday) and a discriminated action: set_note, set_day_off, toggle_extra_day, upsert_row, hide_row, restore_row, reorder_rows, apply_schedule_template, or copy_week (optional source_week_date defaults to target - 7 days). Returns the updated enriched Timetable Week (with dayName, date, and templateDiffers).".to_string(),
        input_schema: json!({
            "type": "object",
            "required": ["week_date", "action"],
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Required YYYY-MM-DD date within the target Timetable Week (normalized to that week's Monday)."
                },
                "action": {
                    "type": "string",
                    "enum": [
                        "set_note",
                        "set_day_off",
                        "toggle_extra_day",
                        "upsert_row",
                        "hide_row",
                        "restore_row",
                        "reorder_rows",
                        "apply_schedule_template",
                        "copy_week"
                    ],
                    "description": "Week management action to execute."
                },
                "note": {
                    "type": ["string", "null"],
                    "description": "For set_note: optional week note text. Pass null, omit, or pass an empty string to clear."
                },
                "weekday": weekday_json_schema(
                    "For set_day_off and toggle_extra_day: ISO weekday integer (1=Monday..7=Sunday) or case-insensitive day name (monday/mon..sunday/sun)."
                ),
                "is_day_off": {
                    "type": "boolean",
                    "description": "For set_day_off: true to mark the day as a Day Off (preserving existing placements), false to clear."
                },
                "reason": {
                    "type": ["string", "null"],
                    "description": "For set_day_off: optional Day Off reason (e.g. 'Holiday', 'Field Trip'). Ignored when is_day_off is false."
                },
                "enabled": {
                    "type": "boolean",
                    "description": "For toggle_extra_day: true to enable an extra weekday (such as Saturday or Sunday) for this week only; false to remove an extra weekday (moving any items on that day to the Unscheduled Tray)."
                },
                "row_id": {
                    "type": ["string", "null"],
                    "description": "For upsert_row (optional; omit/null to add a week-only row, or pass a Timetable Week row ID / Schedule Template row ID to update an existing row), and required for hide_row and restore_row."
                },
                "start_time": {
                    "type": "string",
                    "description": "For upsert_row: required 24-hour HH:MM start time (e.g. '09:00')."
                },
                "end_time": {
                    "type": ["string", "null"],
                    "description": "For upsert_row: optional 24-hour HH:MM end time (pass null or empty string to clear)."
                },
                "default_label": {
                    "type": ["string", "null"],
                    "description": "For upsert_row: optional default row label (pass null or empty string to clear)."
                },
                "ordered_row_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "description": "For reorder_rows: ordered list of Timetable Week row IDs (or Schedule Template row IDs). Any omitted hidden rows retain their relative anchor positions."
                },
                "source_week_date": {
                    "type": ["string", "null"],
                    "description": "For copy_week: optional YYYY-MM-DD date within the source Timetable Week to copy from (normalized to Monday). Defaults to the previous week (target - 7 days) when omitted or null."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum ManageTimetableWeekArgs {
    SetNote {
        week_date: String,
        #[serde(default)]
        note: Option<String>,
    },
    SetDayOff {
        week_date: String,
        weekday: WeekdayInput,
        is_day_off: bool,
        #[serde(default)]
        reason: Option<String>,
    },
    ToggleExtraDay {
        week_date: String,
        weekday: WeekdayInput,
        enabled: bool,
    },
    UpsertRow {
        week_date: String,
        #[serde(default)]
        row_id: Option<String>,
        start_time: String,
        #[serde(default)]
        end_time: Option<String>,
        #[serde(default)]
        default_label: Option<String>,
    },
    HideRow {
        week_date: String,
        row_id: String,
    },
    RestoreRow {
        week_date: String,
        row_id: String,
    },
    ReorderRows {
        week_date: String,
        ordered_row_ids: Vec<String>,
    },
    ApplyScheduleTemplate {
        week_date: String,
    },
    CopyWeek {
        week_date: String,
        #[serde(default)]
        source_week_date: Option<String>,
    },
}

fn handle_manage_timetable_week(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: ManageTimetableWeekArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid manage_timetable_week arguments: {err}"
            ))
        }
    };

    let normalized_week_date = match args {
        ManageTimetableWeekArgs::SetNote { week_date, note } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if let Err(err) = vault.set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: normalized.clone(),
                note,
            }) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::SetDayOff {
            week_date,
            weekday,
            is_day_off,
            reason,
        } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if let Err(err) = vault.set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: normalized.clone(),
                weekday: weekday.0,
                is_day_off,
                reason,
            }) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::ToggleExtraDay {
            week_date,
            weekday,
            enabled,
        } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if let Err(err) = vault.toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: normalized.clone(),
                weekday: weekday.0,
                enabled,
            }) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::UpsertRow {
            week_date,
            row_id,
            start_time,
            end_time,
            default_label,
        } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if let Err(err) = vault.upsert_timetable_week_row(UpsertTimetableWeekRowInput {
                week_start_date: normalized.clone(),
                row_id,
                start_time,
                end_time,
                default_label,
            }) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::HideRow { week_date, row_id } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if let Err(err) = vault.hide_timetable_week_row(HideTimetableWeekRowInput {
                week_start_date: normalized.clone(),
                row_id,
            }) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::RestoreRow { week_date, row_id } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if let Err(err) = vault.restore_timetable_week_row(RestoreTimetableWeekRowInput {
                week_start_date: normalized.clone(),
                row_id,
            }) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::ReorderRows {
            week_date,
            ordered_row_ids,
        } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if ordered_row_ids.is_empty() {
                return ToolCallResult::error(
                    "ordered_row_ids must contain at least one Timetable Week row ID.",
                );
            }
            if let Err(err) = vault.reorder_timetable_week_rows(ReorderTimetableWeekRowsInput {
                week_start_date: normalized.clone(),
                ordered_row_ids,
            }) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::ApplyScheduleTemplate { week_date } => {
            let normalized = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            if let Err(err) = vault.apply_schedule_template_to_week(&normalized) {
                return ToolCallResult::error(err.to_string());
            }
            normalized
        }
        ManageTimetableWeekArgs::CopyWeek {
            week_date,
            source_week_date,
        } => {
            let normalized_target = match parse_required_week_date(&week_date, "week_date") {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            let normalized_source = match parse_optional_week_date(
                source_week_date.as_deref(),
                "source_week_date",
            ) {
                Ok(date) => date,
                Err(err) => return ToolCallResult::error(err),
            };
            let copy_result = match normalized_source {
                Some(source) => vault.copy_timetable_week(&source, &normalized_target),
                None => vault.copy_previous_timetable_week(&normalized_target),
            };
            if let Err(err) = copy_result {
                return ToolCallResult::error(err.to_string());
            }
            normalized_target
        }
    };

    match vault.get_timetable_week_with_template_differs(Some(&normalized_week_date)) {
        Ok((week, template_differs)) => {
            let view = McpTimetableWeekView::from_week(week, template_differs, None);
            ToolCallResult::json(&view)
        }
        Err(err) => ToolCallResult::error(format!("Failed to load updated Timetable Week: {err}")),
    }
}
