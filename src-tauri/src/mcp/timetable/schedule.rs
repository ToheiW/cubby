use serde::Deserialize;
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::timetable::parsing::{
    parse_item_kind, parse_required_week_date, weekday_json_schema, WeekdayInput,
};
use crate::mcp::timetable::views::{McpTimetableWeekMutationResponse, McpTimetableWeekView};
use crate::vault::{
    ScheduleTimetableItemsBatchInput, TimetableBatchOperation, TimetablePlacementDestination,
    TimetableSlotPatch, UpdateTimetableSlotsBatchInput, Vault,
};

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        schedule_timetable_items_tool_definition(),
        update_timetable_slot_tool_definition(),
    ]
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: &Value) -> Option<ToolCallResult> {
    match name {
        "schedule_timetable_items" => {
            Some(handle_schedule_timetable_items(vault, arguments.clone()))
        }
        "update_timetable_slot" => Some(handle_update_timetable_slot(vault, arguments.clone())),
        _ => None,
    }
}

fn schedule_timetable_items_tool_definition() -> ToolDefinition {
    let weekday_schema = weekday_json_schema(
        "Target weekday when destination is 'slot': ISO integer 1–7 (Monday–Sunday) or case-insensitive day name (monday/mon..sunday/sun).",
    );

    ToolDefinition {
        name: "schedule_timetable_items".to_string(),
        description: "Atomically execute an ordered batch of Timetable scheduling operations (add, move, remove) for a single Timetable Week inside one SQLite transaction. Lazily materializes an untouched Timetable Week on first edit and seamlessly resolves Schedule Template week_row_id values across the batch. Any validation error mid-batch rolls back the entire transaction. Never deletes underlying Lessons, Assets, or Asset Groups from the Vault. Follows Cubby soft-hint semantics and returns { week, warnings } flagging any noPlanNeeded Slots, Days Off, hidden rows, or same-Slot / same-Unscheduled-Tray duplicates.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Required YYYY-MM-DD date within the target Timetable Week (normalized to that week's Monday)."
                },
                "operations": {
                    "type": "array",
                    "minItems": 1,
                    "description": "Ordered non-empty list of scheduling operations executed atomically in sequence.",
                    "items": {
                        "oneOf": [
                            {
                                "type": "object",
                                "properties": {
                                    "action": { "const": "add" },
                                    "destination": {
                                        "type": "string",
                                        "enum": ["slot", "unscheduled"],
                                        "description": "Place into a specific Slot ('slot', requires week_row_id and weekday) or the Unscheduled Tray ('unscheduled')."
                                    },
                                    "week_row_id": {
                                        "type": "string",
                                        "description": "Required when destination is 'slot': Timetable Week row ID or Schedule Template row ID."
                                    },
                                    "weekday": weekday_schema,
                                    "item_kind": {
                                        "type": "string",
                                        "enum": ["lesson", "asset", "asset_group"],
                                        "description": "Kind of Vault entity to schedule."
                                    },
                                    "item_id": {
                                        "type": "string",
                                        "description": "ID of the existing Lesson, Asset, or Asset Group to place."
                                    },
                                    "target_index": {
                                        "type": "integer",
                                        "minimum": 0,
                                        "description": "Optional zero-based insertion index within the target Slot or Unscheduled Tray (defaults to append)."
                                    }
                                },
                                "required": ["action", "destination", "item_kind", "item_id"],
                                "additionalProperties": false
                            },
                            {
                                "type": "object",
                                "properties": {
                                    "action": { "const": "move" },
                                    "placement_id": {
                                        "type": "string",
                                        "description": "Existing placement ID within this Timetable Week to relocate or reorder."
                                    },
                                    "destination": {
                                        "type": "string",
                                        "enum": ["slot", "unscheduled"],
                                        "description": "Destination: 'slot' (requires week_row_id and weekday) or 'unscheduled' (Unscheduled Tray)."
                                    },
                                    "week_row_id": {
                                        "type": "string",
                                        "description": "Required when destination is 'slot': Timetable Week row ID or Schedule Template row ID."
                                    },
                                    "weekday": weekday_schema,
                                    "target_index": {
                                        "type": "integer",
                                        "minimum": 0,
                                        "description": "Optional zero-based insertion index within the destination Slot or Unscheduled Tray (defaults to append)."
                                    }
                                },
                                "required": ["action", "placement_id", "destination"],
                                "additionalProperties": false
                            },
                            {
                                "type": "object",
                                "properties": {
                                    "action": { "const": "remove" },
                                    "placement_id": {
                                        "type": "string",
                                        "description": "Existing placement ID within this Timetable Week to unschedule (does not delete the underlying Vault item)."
                                    }
                                },
                                "required": ["action", "placement_id"],
                                "additionalProperties": false
                            }
                        ]
                    }
                }
            },
            "required": ["week_date", "operations"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleTimetableItemsArgs {
    week_date: String,
    operations: Vec<ScheduleOperationArg>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum ScheduleOperationArg {
    Add {
        destination: String,
        #[serde(default)]
        week_row_id: Option<String>,
        #[serde(default)]
        weekday: Option<WeekdayInput>,
        item_kind: String,
        item_id: String,
        #[serde(default)]
        target_index: Option<usize>,
    },
    Move {
        placement_id: String,
        destination: String,
        #[serde(default)]
        week_row_id: Option<String>,
        #[serde(default)]
        weekday: Option<WeekdayInput>,
        #[serde(default)]
        target_index: Option<usize>,
    },
    Remove {
        placement_id: String,
    },
}

fn parse_destination(
    op_index: usize,
    destination: &str,
    week_row_id: Option<String>,
    weekday: Option<WeekdayInput>,
) -> Result<TimetablePlacementDestination, String> {
    match destination.trim().to_ascii_lowercase().as_str() {
        "slot" => {
            let row_id = week_row_id
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    format!(
                        "Operation {op_index}: week_row_id is required when destination is 'slot'."
                    )
                })?;
            let day = weekday.ok_or_else(|| {
                format!("Operation {op_index}: weekday is required when destination is 'slot'.")
            })?;
            Ok(TimetablePlacementDestination::Slot {
                week_row_id: row_id,
                weekday: day.0,
            })
        }
        "unscheduled" => {
            if week_row_id.is_some() || weekday.is_some() {
                return Err(format!(
                    "Operation {op_index}: week_row_id and weekday must not be provided when destination is 'unscheduled'."
                ));
            }
            Ok(TimetablePlacementDestination::Unscheduled)
        }
        other => Err(format!(
            "Operation {op_index}: invalid destination '{other}'. Expected 'slot' or 'unscheduled'."
        )),
    }
}

fn handle_schedule_timetable_items(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: ScheduleTimetableItemsArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid schedule_timetable_items arguments: {err}"
            ))
        }
    };

    let week_start_date = match parse_required_week_date(&args.week_date, "week_date") {
        Ok(date) => date,
        Err(err) => return ToolCallResult::error(err),
    };

    if args.operations.is_empty() {
        return ToolCallResult::error(
            "Invalid schedule_timetable_items arguments: operations must contain at least one item.",
        );
    }

    let mut operations = Vec::with_capacity(args.operations.len());
    for (idx, op) in args.operations.into_iter().enumerate() {
        let converted = match op {
            ScheduleOperationArg::Add {
                destination,
                week_row_id,
                weekday,
                item_kind,
                item_id,
                target_index,
            } => {
                let dest = match parse_destination(idx, &destination, week_row_id, weekday) {
                    Ok(d) => d,
                    Err(err) => return ToolCallResult::error(err),
                };
                let kind = match parse_item_kind(&item_kind) {
                    Ok(k) => k,
                    Err(err) => return ToolCallResult::error(format!("Operation {idx}: {err}")),
                };
                TimetableBatchOperation::Add {
                    destination: dest,
                    item_kind: kind,
                    item_id,
                    target_index,
                }
            }
            ScheduleOperationArg::Move {
                placement_id,
                destination,
                week_row_id,
                weekday,
                target_index,
            } => {
                let dest = match parse_destination(idx, &destination, week_row_id, weekday) {
                    Ok(d) => d,
                    Err(err) => return ToolCallResult::error(err),
                };
                TimetableBatchOperation::Move {
                    placement_id,
                    destination: dest,
                    target_index,
                }
            }
            ScheduleOperationArg::Remove { placement_id } => {
                TimetableBatchOperation::Remove { placement_id }
            }
        };
        operations.push(converted);
    }

    match vault.schedule_timetable_items_batch(ScheduleTimetableItemsBatchInput {
        week_start_date,
        operations,
    }) {
        Ok(result) => {
            let response = McpTimetableWeekMutationResponse {
                week: McpTimetableWeekView::from_week(result.week, result.template_differs, None),
                warnings: result.warnings,
            };
            ToolCallResult::json(&response)
        }
        Err(err) => ToolCallResult::error(format!("Failed to schedule Timetable items: {err}")),
    }
}

fn update_timetable_slot_tool_definition() -> ToolDefinition {
    let weekday_schema = weekday_json_schema(
        "Target weekday: ISO integer 1–7 (Monday–Sunday) or case-insensitive day name (monday/mon..sunday/sun).",
    );

    ToolDefinition {
        name: "update_timetable_slot".to_string(),
        description: "Atomically patch one or more Slots in a single Timetable Week inside one SQLite transaction. Lazily materializes an untouched Timetable Week on first edit and resolves Schedule Template week_row_id values seamlessly across the batch. Uses patch semantics: omitted fields stay unchanged, empty strings clear optional text fields (freeform_note, label_override, time_override), and clear_no_plan_needed_override resets the Slot's soft-hint override back to its Schedule Template default. Any validation error rolls back the entire batch. Returns { week, warnings } flagging any Day Off or hidden-row targets.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Required YYYY-MM-DD date within the target Timetable Week (normalized to that week's Monday)."
                },
                "updates": {
                    "type": "array",
                    "minItems": 1,
                    "description": "Non-empty ordered list of Slot patches executed atomically in one transaction.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "week_row_id": {
                                "type": "string",
                                "description": "Timetable Week row ID or Schedule Template row ID."
                            },
                            "weekday": weekday_schema,
                            "freeform_note": {
                                "type": "string",
                                "description": "Optional Slot reminder or teaching note. Omit to keep unchanged; pass '' to clear."
                            },
                            "label_override": {
                                "type": "string",
                                "description": "Optional per-week Slot label override. Omit to keep unchanged; pass '' to clear."
                            },
                            "time_override": {
                                "type": "string",
                                "description": "Optional per-week time override in HH:MM or HH:MM-HH:MM (24-hour) format. Omit to keep unchanged; pass '' to clear."
                            },
                            "no_plan_needed_override": {
                                "type": "boolean",
                                "description": "Optional per-week override for the Slot's soft noPlanNeeded planning hint. Mutually exclusive with clear_no_plan_needed_override: true."
                            },
                            "clear_no_plan_needed_override": {
                                "type": "boolean",
                                "description": "Set true to clear any per-week noPlanNeeded override and revert to the Slot's base hint."
                            }
                        },
                        "required": ["week_row_id", "weekday"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["week_date", "updates"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateTimetableSlotArgs {
    week_date: String,
    updates: Vec<SlotPatchArg>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SlotPatchArg {
    week_row_id: String,
    weekday: WeekdayInput,
    #[serde(default)]
    freeform_note: Option<String>,
    #[serde(default)]
    label_override: Option<String>,
    #[serde(default)]
    time_override: Option<String>,
    #[serde(default)]
    no_plan_needed_override: Option<bool>,
    #[serde(default)]
    clear_no_plan_needed_override: bool,
}

fn handle_update_timetable_slot(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateTimetableSlotArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid update_timetable_slot arguments: {err}"
            ))
        }
    };

    let week_start_date = match parse_required_week_date(&args.week_date, "week_date") {
        Ok(date) => date,
        Err(err) => return ToolCallResult::error(err),
    };

    if args.updates.is_empty() {
        return ToolCallResult::error(
            "Invalid update_timetable_slot arguments: updates must contain at least one item.",
        );
    }

    let updates: Vec<TimetableSlotPatch> = args
        .updates
        .into_iter()
        .map(|patch| TimetableSlotPatch {
            week_row_id: patch.week_row_id,
            weekday: patch.weekday.0,
            freeform_note: patch.freeform_note,
            label_override: patch.label_override,
            time_override: patch.time_override,
            no_plan_needed_override: patch.no_plan_needed_override,
            clear_no_plan_needed_override: patch.clear_no_plan_needed_override,
        })
        .collect();

    match vault.update_timetable_slots_batch(UpdateTimetableSlotsBatchInput {
        week_start_date,
        updates,
    }) {
        Ok(result) => {
            let response = McpTimetableWeekMutationResponse {
                week: McpTimetableWeekView::from_week(result.week, result.template_differs, None),
                warnings: result.warnings,
            };
            ToolCallResult::json(&response)
        }
        Err(err) => ToolCallResult::error(format!("Failed to update Timetable Slot: {err}")),
    }
}
