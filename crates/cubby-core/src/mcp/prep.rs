use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::mcp::timetable::parsing::{
    parse_optional_week_date, weekday_json_schema, WeekdayInput,
};
use crate::mcp::McpMode;
use crate::vault::{
    resolve_week_start_iso, PrepChecklistAssetItem, PrepChecklistDaySummary,
    PrepChecklistPlacedItemSummary, TimetableWeekPrepChecklist, UpdateAssetPrepConfigInput,
    UpdateWeekAssetPrepStepsInput, Vault, WeekAssetPrepStepUpdate, MAX_PREP_BATCH_UPDATES,
};

pub const PREP_TOOL_NAMES: &[&str] = &[
    "get_weekly_prep_checklist",
    "set_weekly_prep_step",
    "update_weekly_prep_steps",
    "update_asset_prep_config",
];

pub fn tool_definitions() -> Vec<ToolDefinition> {
    tool_definitions_for_mode(McpMode::LocalDesktop)
}

pub fn tool_definitions_for_mode(mode: McpMode) -> Vec<ToolDefinition> {
    vec![
        get_weekly_prep_checklist_tool_definition(mode),
        set_weekly_prep_step_tool_definition(),
        update_weekly_prep_steps_tool_definition(),
        update_asset_prep_config_tool_definition(),
    ]
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "get_weekly_prep_checklist" => Some(handle_get_weekly_prep_checklist(vault, arguments)),
        "set_weekly_prep_step" => Some(handle_set_weekly_prep_step(vault, arguments)),
        "update_weekly_prep_steps" => Some(handle_update_weekly_prep_steps(vault, arguments)),
        "update_asset_prep_config" => Some(handle_update_asset_prep_config(vault, arguments)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Tool Definitions & Strict JSON Schemas
// ---------------------------------------------------------------------------

fn get_weekly_prep_checklist_tool_definition(mode: McpMode) -> ToolDefinition {
    let include_print_hint = cfg!(feature = "printing") && mode == McpMode::LocalDesktop;
    let description = if include_print_hint {
        "Read the Weekly Prep Checklist for a Timetable Week. Deduplicates printable Assets (PDF, Office, Image) across active non-Day-Off Slots (expanding Lessons and Asset Groups) and the Unscheduled Tray, showing per-Asset Prep Steps (Print, Laminate, Cut, or custom steps), Already Made status, per-day readiness summaries, and week-wide remaining print/prep counts. Defaults to the current local week when week_date is omitted. To physically print remaining items from this checklist, use plan_timetable_week_print or plan_timetable_day_print followed by submit_print_batch.".to_string()
    } else {
        "Read the Weekly Prep Checklist for a Timetable Week. Deduplicates printable Assets (PDF, Office, Image) across active non-Day-Off Slots (expanding Lessons and Asset Groups) and the Unscheduled Tray, showing per-Asset Prep Steps (Print, Laminate, Cut, or custom steps), Already Made status, per-day readiness summaries, and week-wide remaining print/prep counts. Defaults to the current local week when week_date is omitted.".to_string()
    };
    ToolDefinition {
        name: "get_weekly_prep_checklist".to_string(),
        description,
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within the target Timetable Week (normalized to Monday). Defaults to the current local week when omitted."
                },
                "weekday": weekday_json_schema(
                    "Optional weekday filter (monday..sunday; ISO integers 1–7 are also accepted) to return only Assets scheduled on that day."
                ),
                "only_remaining": {
                    "type": "boolean",
                    "description": "When true, filter returned items to Assets that still have remaining Prep Steps. Defaults to false."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn set_weekly_prep_step_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "set_weekly_prep_step".to_string(),
        description: "Mark one or more Prep Steps as done or undone for specific Assets in a Timetable Week (persisted once per (Timetable Week, Asset) pair). Provide either a single (asset_id, step_key, done) update OR an 'updates' array for batch toggling. Built-in step keys are 'print', 'laminate', and 'cut'; custom step labels are also supported. Never auto-flips Already Made.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within the target Timetable Week (normalized to Monday). Defaults to the current local week when omitted."
                },
                "asset_id": {
                    "type": "string",
                    "description": "Single-update mode: Vault Asset ID to update. Must be paired with step_key and done (mutually exclusive with updates)."
                },
                "step_key": {
                    "type": "string",
                    "description": "Single-update mode: Prep Step key or label (e.g. 'print', 'laminate', 'cut', or a custom step label). Mutually exclusive with updates."
                },
                "done": {
                    "type": "boolean",
                    "description": "Single-update mode: true to mark the Prep Step completed, false to mark it remaining. Mutually exclusive with updates."
                },
                "updates": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_PREP_BATCH_UPDATES,
                    "items": {
                        "type": "object",
                        "properties": {
                            "asset_id": {
                                "type": "string",
                                "description": "Vault Asset ID to update."
                            },
                            "step_key": {
                                "type": "string",
                                "description": "Prep Step key or label (e.g. 'print', 'laminate', 'cut', or a custom step label)."
                            },
                            "done": {
                                "type": "boolean",
                                "description": "true to mark the Prep Step completed, false to mark it remaining."
                            }
                        },
                        "required": ["asset_id", "step_key", "done"],
                        "additionalProperties": false
                    },
                    "description": "Batch-update mode: one or more (asset_id, step_key, done) updates to apply to the Timetable Week. Mutually exclusive with top-level asset_id/step_key/done."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

fn update_weekly_prep_steps_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_weekly_prep_steps".to_string(),
        description: "Add or remove one-off per-Timetable Week Prep Steps for an Asset without changing its reusable default Prep Steps for future weeks. Use extra_steps to add a week-only step (or restore a previously skipped default step) and removed_step_keys to skip a default or week-only step for this week.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "week_date": {
                    "type": "string",
                    "description": "Optional YYYY-MM-DD date within the target Timetable Week (normalized to Monday). Defaults to the current local week when omitted."
                },
                "asset_id": {
                    "type": "string",
                    "description": "Vault Asset ID to adjust for this Timetable Week."
                },
                "extra_steps": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of one-off Prep Step keys/labels to add (or restore if previously removed) for this Timetable Week."
                },
                "removed_step_keys": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional list of Prep Step keys/labels to skip/remove for this Timetable Week only."
                }
            },
            "required": ["asset_id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

fn update_asset_prep_config_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_asset_prep_config".to_string(),
        description: "Update an Asset's reusable Prep Steps configuration ('print', 'laminate', 'cut', and/or custom step labels), its explicit no_prep_needed opt-out (for slides or reference photos), reset_to_default, and/or its explicit Already Made flag (for durable physical copies kept ready in the classroom across future Timetable Weeks). Already Made is never auto-flipped by other fields.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "asset_id": {
                    "type": "string",
                    "description": "Vault Asset ID to update."
                },
                "steps": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional replacement list of reusable default Prep Steps (e.g. ['print', 'laminate', 'cut', 'Hole punch'])."
                },
                "no_prep_needed": {
                    "type": "boolean",
                    "description": "Optional explicit opt-out flag: true marks this Asset as requiring no prep (e.g. reference slides or example photos)."
                },
                "reset_to_default": {
                    "type": "boolean",
                    "description": "When true, resets the Asset's reusable Prep Steps back to the kind default (['print'] for printable Assets, [] for non-printable) and clears no_prep_needed unless explicitly set."
                },
                "already_made": {
                    "type": "boolean",
                    "description": "Optional explicit Already Made flag: true marks a durable physical copy as ready in the classroom (satisfying all Prep Steps across current and future Timetable Weeks until cleared)."
                }
            },
            "required": ["asset_id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

// ---------------------------------------------------------------------------
// Argument & Response Types
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct GetWeeklyPrepChecklistArgs {
    #[serde(default)]
    week_date: Option<String>,
    #[serde(default)]
    weekday: Option<WeekdayInput>,
    #[serde(default)]
    only_remaining: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct PrepStepUpdateItemArgs {
    asset_id: String,
    step_key: String,
    done: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct SetWeeklyPrepStepArgs {
    #[serde(default)]
    week_date: Option<String>,
    #[serde(default)]
    asset_id: Option<String>,
    #[serde(default)]
    step_key: Option<String>,
    #[serde(default)]
    done: Option<bool>,
    #[serde(default)]
    updates: Option<Vec<PrepStepUpdateItemArgs>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct UpdateWeeklyPrepStepsArgs {
    #[serde(default)]
    week_date: Option<String>,
    asset_id: String,
    #[serde(default)]
    extra_steps: Vec<String>,
    #[serde(default)]
    removed_step_keys: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
struct UpdateAssetPrepConfigArgs {
    asset_id: String,
    #[serde(default)]
    steps: Option<Vec<String>>,
    #[serde(default)]
    no_prep_needed: Option<bool>,
    #[serde(default)]
    reset_to_default: bool,
    #[serde(default)]
    already_made: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpWeeklyPrepChecklistResponse {
    week_start_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    filtered_weekday: Option<u8>,
    only_remaining: bool,
    items: Vec<PrepChecklistAssetItem>,
    scheduled_asset_ids: Vec<String>,
    unscheduled_asset_ids: Vec<String>,
    days: Vec<PrepChecklistDaySummary>,
    placed_items: Vec<PrepChecklistPlacedItemSummary>,
    total_scheduled_assets: usize,
    ready_scheduled_assets: usize,
    remaining_scheduled_print_count: usize,
    remaining_scheduled_other_prep_count: usize,
    remaining_scheduled_total_count: usize,
    total_unscheduled_assets: usize,
    ready_unscheduled_assets: usize,
    remaining_unscheduled_print_count: usize,
    remaining_unscheduled_other_prep_count: usize,
    remaining_unscheduled_total_count: usize,
    total_assets: usize,
    ready_assets: usize,
    remaining_print_count: usize,
    remaining_other_prep_count: usize,
    remaining_total_count: usize,
    is_week_ready: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpPrepStepMutationResponse {
    week_start_date: String,
    updated_count: usize,
    updated_items: Vec<PrepChecklistAssetItem>,
    total_assets: usize,
    ready_assets: usize,
    remaining_print_count: usize,
    remaining_other_prep_count: usize,
    remaining_total_count: usize,
    is_week_ready: bool,
    days: Vec<PrepChecklistDaySummary>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpWeeklyPrepStepsMutationResponse {
    week_start_date: String,
    asset_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    asset_item: Option<PrepChecklistAssetItem>,
    total_assets: usize,
    ready_assets: usize,
    remaining_print_count: usize,
    remaining_other_prep_count: usize,
    remaining_total_count: usize,
    is_week_ready: bool,
    days: Vec<PrepChecklistDaySummary>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn resolve_target_week_start(raw_week_date: Option<&str>) -> Result<String, String> {
    if let Some(normalized) = parse_optional_week_date(raw_week_date, "week_date")? {
        return Ok(normalized);
    }
    resolve_week_start_iso(None)
        .map_err(|err| format!("Failed to resolve current Timetable Week: {err}"))
}

fn build_filtered_checklist_response(
    checklist: TimetableWeekPrepChecklist,
    weekday_filter: Option<u8>,
    only_remaining: bool,
) -> McpWeeklyPrepChecklistResponse {
    let items: Vec<PrepChecklistAssetItem> = checklist
        .items
        .into_iter()
        .filter(|item| {
            if let Some(wd) = weekday_filter {
                if !item.scheduled_weekdays.contains(&wd) {
                    return false;
                }
            }
            if only_remaining && item.is_ready {
                return false;
            }
            true
        })
        .collect();

    let kept_ids: HashSet<&str> = items.iter().map(|i| i.asset_id.as_str()).collect();

    let scheduled_asset_ids: Vec<String> = checklist
        .scheduled_asset_ids
        .into_iter()
        .filter(|id| kept_ids.contains(id.as_str()))
        .collect();

    let unscheduled_asset_ids: Vec<String> = if weekday_filter.is_some() {
        Vec::new()
    } else {
        checklist
            .unscheduled_asset_ids
            .into_iter()
            .filter(|id| kept_ids.contains(id.as_str()))
            .collect()
    };

    let days: Vec<PrepChecklistDaySummary> = checklist
        .days
        .into_iter()
        .filter(|day| weekday_filter.is_none_or(|wd| day.weekday == wd))
        .map(|mut day| {
            if only_remaining {
                day.asset_ids.retain(|id| kept_ids.contains(id.as_str()));
            }
            day
        })
        .collect();

    let placed_items: Vec<PrepChecklistPlacedItemSummary> = checklist
        .placed_items
        .into_iter()
        .filter(|placed| {
            if let Some(wd) = weekday_filter {
                if placed.weekday != Some(wd) {
                    return false;
                }
            }
            if only_remaining && placed.is_ready {
                return false;
            }
            true
        })
        .collect();

    McpWeeklyPrepChecklistResponse {
        week_start_date: checklist.week_start_date,
        filtered_weekday: weekday_filter,
        only_remaining,
        items,
        scheduled_asset_ids,
        unscheduled_asset_ids,
        days,
        placed_items,
        total_scheduled_assets: checklist.total_scheduled_assets,
        ready_scheduled_assets: checklist.ready_scheduled_assets,
        remaining_scheduled_print_count: checklist.remaining_scheduled_print_count,
        remaining_scheduled_other_prep_count: checklist.remaining_scheduled_other_prep_count,
        remaining_scheduled_total_count: checklist.remaining_scheduled_total_count,
        total_unscheduled_assets: checklist.total_unscheduled_assets,
        ready_unscheduled_assets: checklist.ready_unscheduled_assets,
        remaining_unscheduled_print_count: checklist.remaining_unscheduled_print_count,
        remaining_unscheduled_other_prep_count: checklist.remaining_unscheduled_other_prep_count,
        remaining_unscheduled_total_count: checklist.remaining_unscheduled_total_count,
        total_assets: checklist.total_assets,
        ready_assets: checklist.ready_assets,
        remaining_print_count: checklist.remaining_print_count,
        remaining_other_prep_count: checklist.remaining_other_prep_count,
        remaining_total_count: checklist.remaining_total_count,
        is_week_ready: checklist.is_week_ready,
    }
}

// ---------------------------------------------------------------------------
// Tool Handlers
// ---------------------------------------------------------------------------

fn handle_get_weekly_prep_checklist(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetWeeklyPrepChecklistArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid get_weekly_prep_checklist arguments: {err}"
            ));
        }
    };

    let normalized_week_date = match parse_optional_week_date(args.week_date.as_deref(), "week_date")
    {
        Ok(date) => date,
        Err(err) => return ToolCallResult::error(err),
    };

    let checklist = match vault.get_timetable_week_prep_checklist(normalized_week_date.as_deref()) {
        Ok(c) => c,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to load Weekly Prep Checklist: {err}"));
        }
    };

    let response = build_filtered_checklist_response(
        checklist,
        args.weekday.map(|w| w.0),
        args.only_remaining,
    );
    ToolCallResult::json(&response)
}

fn handle_set_weekly_prep_step(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: SetWeeklyPrepStepArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid set_weekly_prep_step arguments: {err}"));
        }
    };

    let has_single = args.asset_id.is_some() || args.step_key.is_some() || args.done.is_some();
    let updates: Vec<PrepStepUpdateItemArgs> = match (args.updates, has_single) {
        (Some(_), true) => {
            return ToolCallResult::error(
                "Provide either 'updates' OR top-level ('asset_id', 'step_key', 'done'), not both.",
            );
        }
        (Some(list), false) => {
            if list.is_empty() {
                return ToolCallResult::error("'updates' must contain at least one entry.");
            }
            list
        }
        (None, true) => match (args.asset_id, args.step_key, args.done) {
            (Some(asset_id), Some(step_key), Some(done)) => vec![PrepStepUpdateItemArgs {
                asset_id,
                step_key,
                done,
            }],
            _ => {
                return ToolCallResult::error(
                    "Single-update mode requires all three fields: 'asset_id', 'step_key', and 'done'.",
                );
            }
        },
        (None, false) => {
            return ToolCallResult::error(
                "Provide either ('asset_id', 'step_key', 'done') or a non-empty 'updates' array.",
            );
        }
    };

    if updates.len() > MAX_PREP_BATCH_UPDATES {
        return ToolCallResult::error(format!(
            "Too many updates ({}): maximum {MAX_PREP_BATCH_UPDATES} updates per call.",
            updates.len()
        ));
    }

    let week_start_date = match resolve_target_week_start(args.week_date.as_deref()) {
        Ok(w) => w,
        Err(err) => return ToolCallResult::error(err),
    };

    let mut touched_asset_ids: Vec<String> = Vec::new();
    let mut seen_touched: HashSet<String> = HashSet::new();
    let mut batch_updates: Vec<WeekAssetPrepStepUpdate> = Vec::with_capacity(updates.len());

    for (idx, update) in updates.into_iter().enumerate() {
        let asset_id = update.asset_id.trim().to_string();
        if asset_id.is_empty() {
            return ToolCallResult::error(format!("updates[{idx}].asset_id cannot be empty."));
        }
        let step = update.step_key.trim().to_string();
        if step.is_empty() {
            return ToolCallResult::error(format!("updates[{idx}].step_key cannot be empty."));
        }
        if seen_touched.insert(asset_id.clone()) {
            touched_asset_ids.push(asset_id.clone());
        }
        batch_updates.push(WeekAssetPrepStepUpdate {
            asset_id,
            step,
            completed: update.done,
        });
    }

    let updated_count = batch_updates.len();
    let checklist = match vault.set_week_asset_prep_steps_batch(&week_start_date, &batch_updates) {
        Ok(c) => c,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to update Prep Steps: {err}"));
        }
    };

    let touched_set: HashSet<&str> = touched_asset_ids.iter().map(String::as_str).collect();
    let updated_items: Vec<PrepChecklistAssetItem> = checklist
        .items
        .into_iter()
        .filter(|item| touched_set.contains(item.asset_id.as_str()))
        .collect();

    ToolCallResult::json(&McpPrepStepMutationResponse {
        week_start_date: checklist.week_start_date,
        updated_count,
        updated_items,
        total_assets: checklist.total_assets,
        ready_assets: checklist.ready_assets,
        remaining_print_count: checklist.remaining_print_count,
        remaining_other_prep_count: checklist.remaining_other_prep_count,
        remaining_total_count: checklist.remaining_total_count,
        is_week_ready: checklist.is_week_ready,
        days: checklist.days,
    })
}

fn handle_update_weekly_prep_steps(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateWeeklyPrepStepsArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid update_weekly_prep_steps arguments: {err}"
            ));
        }
    };

    let asset_id = args.asset_id.trim().to_string();
    if asset_id.is_empty() {
        return ToolCallResult::error("asset_id cannot be empty.");
    }
    if args.extra_steps.is_empty() && args.removed_step_keys.is_empty() {
        return ToolCallResult::error(
            "Provide at least one step in 'extra_steps' or 'removed_step_keys'.",
        );
    }

    let week_start_date = match resolve_target_week_start(args.week_date.as_deref()) {
        Ok(w) => w,
        Err(err) => return ToolCallResult::error(err),
    };

    let checklist = match vault.update_week_asset_prep_steps(UpdateWeekAssetPrepStepsInput {
        week_start_date,
        asset_id: asset_id.clone(),
        add_steps: args.extra_steps,
        remove_steps: args.removed_step_keys,
    }) {
        Ok(c) => c,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Failed to update per-week Prep Steps: {err}"
            ));
        }
    };

    let asset_item = checklist
        .items
        .into_iter()
        .find(|item| item.asset_id == asset_id);

    ToolCallResult::json(&McpWeeklyPrepStepsMutationResponse {
        week_start_date: checklist.week_start_date,
        asset_id,
        asset_item,
        total_assets: checklist.total_assets,
        ready_assets: checklist.ready_assets,
        remaining_print_count: checklist.remaining_print_count,
        remaining_other_prep_count: checklist.remaining_other_prep_count,
        remaining_total_count: checklist.remaining_total_count,
        is_week_ready: checklist.is_week_ready,
        days: checklist.days,
    })
}

fn handle_update_asset_prep_config(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateAssetPrepConfigArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid update_asset_prep_config arguments: {err}"
            ));
        }
    };

    let asset_id = args.asset_id.trim().to_string();
    if asset_id.is_empty() {
        return ToolCallResult::error("asset_id cannot be empty.");
    }

    if args.steps.is_none()
        && args.no_prep_needed.is_none()
        && !args.reset_to_default
        && args.already_made.is_none()
    {
        return ToolCallResult::error(
            "Provide at least one of 'steps', 'no_prep_needed', 'reset_to_default: true', or 'already_made'.",
        );
    }

    match vault.update_asset_prep_config(UpdateAssetPrepConfigInput {
        asset_id,
        prep_steps: args.steps,
        reset_prep_steps_to_default: args.reset_to_default,
        prep_no_prep_needed: args.no_prep_needed,
        already_made: args.already_made,
    }) {
        Ok(asset) => ToolCallResult::json(&asset),
        Err(err) => ToolCallResult::error(format!("Failed to update Asset prep config: {err}")),
    }
}
