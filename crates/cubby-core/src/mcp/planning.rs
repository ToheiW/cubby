//! Shared MCP surface for **Lesson Reflections**, **Class Pulse**, and planning insights
//! (`ADR-0021`). Enabled in both `McpMode::LocalDesktop` and `McpMode::EmbeddedMobile`; the
//! `vault://classroom/pulse` resource and workflow prompts are Desktop-only.

use std::collections::HashMap;

use chrono::{Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{
    JsonRpcError, ResourceContents, ResourceDefinition, ToolAnnotations, ToolCallResult,
    ToolDefinition,
};
use crate::vault::{
    format_relative_age, ClassPulse, ClassPulseEditSource, CreateLessonReflectionInput,
    LessonReflection, LessonReflectionCohortRelation, LessonReflectionSignal,
    LessonReflectionSummary, ListLessonReflectionsFilter, PlanningInsights, PlanningInsightsInput,
    PlanningInsightsMode, PlanningThemeRef, UpdateLessonReflectionInput, UpsertClassPulseInput,
    Vault, VaultError, CLASS_PULSE_STALE_AFTER_DAYS,
};

pub const CLASS_PULSE_URI: &str = "vault://classroom/pulse";

pub const PLANNING_TOOL_NAMES: &[&str] = &[
    "list_lesson_reflections",
    "add_lesson_reflection",
    "update_lesson_reflection",
    "delete_lesson_reflection",
    "get_planning_insights",
    "update_class_teaching_pulse",
];

/// Soft-hint framing embedded in every `get_planning_insights` response (spec §4.3).
pub const SOFT_HINT_GUIDANCE: &str = "Treat the Class Pulse, Lesson Reflections, and recent Observations below as lightweight, evolving soft hints — never rigid constraints or bans. Toddlers change weekly and single off-days happen, so use these signals to gently calibrate pacing, prep, or scaffolding rather than refusing activity types. A pinned Active Theme is the school's longer-running focus (7–8 weeks) and survives routine Class Pulse refreshes. Keep Class Pulse bullets and newly drafted reusable Lessons class-wide and free of individual Student names unless the teacher explicitly asks for individual differentiation (use get_classroom_roster / list_observations for that). A stale or missing Class Pulse is a prompt to offer a refresh, not a blocker.";

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        list_lesson_reflections_tool_definition(),
        add_lesson_reflection_tool_definition(),
        update_lesson_reflection_tool_definition(),
        delete_lesson_reflection_tool_definition(),
        get_planning_insights_tool_definition(),
        update_class_teaching_pulse_tool_definition(),
    ]
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "list_lesson_reflections" => Some(handle_list_lesson_reflections(vault, arguments)),
        "add_lesson_reflection" => Some(handle_add_lesson_reflection(vault, arguments)),
        "update_lesson_reflection" => Some(handle_update_lesson_reflection(vault, arguments)),
        "delete_lesson_reflection" => Some(handle_delete_lesson_reflection(vault, arguments)),
        "get_planning_insights" => Some(handle_get_planning_insights(vault, arguments)),
        "update_class_teaching_pulse" => Some(handle_update_class_teaching_pulse(vault, arguments)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Resource (Desktop only)
// ---------------------------------------------------------------------------

pub fn resource_definitions() -> Vec<ResourceDefinition> {
    vec![ResourceDefinition {
        uri: CLASS_PULSE_URI.to_string(),
        name: "Class Pulse".to_string(),
        description: "Compact JSON of the active Class's Class Pulse (short planning snapshot), pinned Active Theme with focus note, and staleness metadata. Soft planning hints only.".to_string(),
        mime_type: "application/json".to_string(),
    }]
}

pub fn read_resource(vault: &Vault, uri: &str) -> Option<Result<ResourceContents, JsonRpcError>> {
    if uri != CLASS_PULSE_URI {
        return None;
    }
    let result = build_pulse_snapshot(vault, None)
        .map_err(|err| JsonRpcError::internal_error(format!("Failed to read Class Pulse: {err}")))
        .and_then(|snapshot| {
            serde_json::to_string(&snapshot).map_err(|err| {
                JsonRpcError::internal_error(format!("Failed to serialize Class Pulse: {err}"))
            })
        })
        .map(|text| ResourceContents {
            uri: CLASS_PULSE_URI.to_string(),
            mime_type: "application/json".to_string(),
            text,
        });
    Some(result)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PulseStaleness {
    pub has_class_pulse: bool,
    pub age_days: Option<i64>,
    pub is_stale: bool,
    pub stale_after_days: i64,
    pub teacher_edited: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PulseSnapshot {
    class_id: Option<String>,
    class_name: Option<String>,
    class_pulse: Option<ClassPulse>,
    active_theme: Option<PlanningThemeRef>,
    theme_focus_note: Option<String>,
    staleness: PulseStaleness,
}

fn staleness_for(pulse: Option<&ClassPulse>) -> PulseStaleness {
    PulseStaleness {
        has_class_pulse: pulse.is_some_and(|p| !p.body_markdown.trim().is_empty()),
        age_days: pulse.map(|p| p.age_days),
        is_stale: pulse.is_some_and(|p| p.is_stale),
        stale_after_days: CLASS_PULSE_STALE_AFTER_DAYS,
        teacher_edited: pulse.is_some_and(|p| p.teacher_edited),
    }
}

fn build_pulse_snapshot(
    vault: &Vault,
    requested_class_id: Option<&str>,
) -> Result<PulseSnapshot, VaultError> {
    let class = match requested_class_id {
        Some(id) => Some(vault.get_class(id)?),
        None => vault.list_classes(false)?.into_iter().next(),
    };
    let Some(class) = class else {
        return Ok(PulseSnapshot {
            class_id: None,
            class_name: None,
            class_pulse: None,
            active_theme: None,
            theme_focus_note: None,
            staleness: staleness_for(None),
        });
    };
    let pulse = vault.get_class_pulse_at(&class.id, Utc::now())?;
    Ok(PulseSnapshot {
        class_id: Some(class.id),
        class_name: Some(class.name),
        active_theme: pulse.as_ref().and_then(|p| p.active_theme.clone()),
        theme_focus_note: pulse.as_ref().and_then(|p| p.theme_focus_note.clone()),
        staleness: staleness_for(pulse.as_ref()),
        class_pulse: pulse,
    })
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

fn signal_schema() -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "string",
            "enum": ["worked_well", "too_long", "too_hard", "too_easy", "needs_tweak"]
        },
        "description": "Quick-signal chips (duplicates are removed)."
    })
}

fn active_class_id(vault: &Vault) -> Result<Option<String>, VaultError> {
    Ok(vault.list_classes(false)?.into_iter().next().map(|c| c.id))
}

/// Builds the planning-oriented view of one reflection (relative age, class name, cohort relation).
fn summarize(
    reflection: LessonReflection,
    classes: &HashMap<String, (String, bool)>,
    active_class_id: Option<&str>,
    today: chrono::NaiveDate,
) -> LessonReflectionSummary {
    let class = reflection
        .class_id
        .as_deref()
        .and_then(|id| classes.get(id));
    let cohort_relation = match (reflection.class_id.as_deref(), class) {
        (None, _) | (Some(_), None) => LessonReflectionCohortRelation::Unlinked,
        (Some(id), Some((_, archived))) => {
            if *archived {
                LessonReflectionCohortRelation::ArchivedClass
            } else if active_class_id == Some(id) {
                LessonReflectionCohortRelation::ActiveClass
            } else {
                LessonReflectionCohortRelation::OtherActiveClass
            }
        }
    };
    let relative_age = chrono::NaiveDate::parse_from_str(
        reflection.taught_on.get(..10).unwrap_or(&reflection.taught_on),
        "%Y-%m-%d",
    )
    .map(|d| format_relative_age(d, today))
    .unwrap_or_default();
    LessonReflectionSummary {
        id: reflection.id,
        lesson_id: reflection.lesson_id,
        class_name: class.map(|(name, _)| name.clone()),
        class_id: reflection.class_id,
        taught_on: reflection.taught_on,
        relative_age,
        cohort_relation,
        signals: reflection.signals,
        notes: reflection.notes,
        created_at: reflection.created_at,
        updated_at: reflection.updated_at,
    }
}

fn summarize_one(vault: &Vault, reflection: LessonReflection) -> Result<LessonReflectionSummary, VaultError> {
    let classes: HashMap<String, (String, bool)> = vault
        .list_classes(true)?
        .into_iter()
        .map(|c| (c.id, (c.name, c.archived)))
        .collect();
    let active = active_class_id(vault)?;
    Ok(summarize(
        reflection,
        &classes,
        active.as_deref(),
        Local::now().date_naive(),
    ))
}

fn structured_error_json(payload: &Value) -> ToolCallResult {
    let text = serde_json::to_string_pretty(payload).unwrap_or_else(|_| payload.to_string());
    ToolCallResult::error(text)
}

fn non_empty(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// list_lesson_reflections
// ---------------------------------------------------------------------------

fn list_lesson_reflections_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_lesson_reflections".to_string(),
        description: "List dated post-teaching Lesson Reflections (newest first) by lesson_id and/or class_id, each with relativeAge, className, and cohortRelation (active_class, other_active_class, archived_class, unlinked). Optional recency (since_days / taught_on_from) and limit filters. Treat reflections as soft hints, not rules.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "lesson_id": { "type": "string", "description": "Lesson ID to list reflections for." },
                "class_id": { "type": "string", "description": "Class ID to list reflections for. At least one of lesson_id or class_id is required." },
                "since_days": { "type": "integer", "minimum": 1, "maximum": 3650, "description": "Only reflections taught within the last N days." },
                "taught_on_from": { "type": "string", "description": "Inclusive lower bound on taught_on (YYYY-MM-DD)." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Maximum reflections to return. Defaults to 50." }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListLessonReflectionsArgs {
    #[serde(default)]
    lesson_id: Option<String>,
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    since_days: Option<u32>,
    #[serde(default)]
    taught_on_from: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
}

fn handle_list_lesson_reflections(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListLessonReflectionsArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid list_lesson_reflections arguments: {err}"
            ))
        }
    };
    let today = Local::now().date_naive();
    let since_days_from = args.since_days.map(|days| {
        (today - Duration::days(days.clamp(1, 3650) as i64))
            .format("%Y-%m-%d")
            .to_string()
    });
    // When both lower bounds are given the later (stricter) one wins; ISO dates sort lexically.
    let taught_on_from = match (since_days_from, non_empty(args.taught_on_from)) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    let filter = ListLessonReflectionsFilter {
        lesson_id: non_empty(args.lesson_id),
        class_id: non_empty(args.class_id),
        taught_on_from,
        limit: Some(args.limit.unwrap_or(50)),
    };
    let reflections = match vault.list_lesson_reflections(&filter) {
        Ok(rows) => rows,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to list Lesson Reflections: {err}"))
        }
    };
    let classes: HashMap<String, (String, bool)> = match vault.list_classes(true) {
        Ok(rows) => rows.into_iter().map(|c| (c.id, (c.name, c.archived))).collect(),
        Err(err) => return ToolCallResult::error(format!("Failed to list Classes: {err}")),
    };
    let active = match active_class_id(vault) {
        Ok(id) => id,
        Err(err) => return ToolCallResult::error(format!("Failed to resolve active Class: {err}")),
    };
    let items: Vec<LessonReflectionSummary> = reflections
        .into_iter()
        .map(|r| summarize(r, &classes, active.as_deref(), today))
        .collect();
    ToolCallResult::json(&json!({
        "activeClassId": active,
        "totalReturned": items.len(),
        "reflections": items,
    }))
}

// ---------------------------------------------------------------------------
// add_lesson_reflection
// ---------------------------------------------------------------------------

fn add_lesson_reflection_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "add_lesson_reflection".to_string(),
        description: "Record a dated post-teaching Lesson Reflection: optional quick signals (worked_well, too_long, too_hard, too_easy, needs_tweak) and/or a short freeform note about what landed or what to tweak next time. At least one signal or a non-empty note is required. class_id defaults to the active Class (pass unlinked=true to store it without a Class); taught_on defaults to today. Keep notes class-level and avoid naming individual Students.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "lesson_id": { "type": "string", "description": "ID of the Lesson that was taught." },
                "class_id": { "type": "string", "description": "Optional Class ID. Defaults to the active Class." },
                "unlinked": { "type": "boolean", "description": "When true, store the reflection without linking it to any Class. Defaults to false." },
                "taught_on": { "type": "string", "description": "Optional YYYY-MM-DD date the Lesson was taught. Defaults to today." },
                "signals": signal_schema(),
                "notes": { "type": "string", "description": "Optional freeform reflection: what landed, or what to tweak next time." }
            },
            "required": ["lesson_id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddLessonReflectionArgs {
    lesson_id: String,
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    unlinked: bool,
    #[serde(default)]
    taught_on: Option<String>,
    #[serde(default)]
    signals: Vec<LessonReflectionSignal>,
    #[serde(default)]
    notes: Option<String>,
}

fn handle_add_lesson_reflection(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: AddLessonReflectionArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid add_lesson_reflection arguments: {err}"
            ))
        }
    };
    let class_id = if args.unlinked {
        None
    } else {
        match non_empty(args.class_id) {
            Some(id) => Some(id),
            None => match active_class_id(vault) {
                Ok(id) => id,
                Err(err) => {
                    return ToolCallResult::error(format!("Failed to resolve active Class: {err}"))
                }
            },
        }
    };
    let created = match vault.create_lesson_reflection(CreateLessonReflectionInput {
        lesson_id: args.lesson_id,
        class_id,
        taught_on: non_empty(args.taught_on),
        signals: args.signals,
        notes: args.notes,
    }) {
        Ok(created) => created,
        Err(err) => return ToolCallResult::error(format!("Failed to add Lesson Reflection: {err}")),
    };
    match summarize_one(vault, created) {
        Ok(summary) => ToolCallResult::json(&summary),
        Err(err) => ToolCallResult::error(format!("Failed to load Lesson Reflection: {err}")),
    }
}

// ---------------------------------------------------------------------------
// update_lesson_reflection
// ---------------------------------------------------------------------------

fn update_lesson_reflection_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_lesson_reflection".to_string(),
        description: "Edit an existing Lesson Reflection by ID. Omitted fields are preserved; passing signals or notes replaces them. The reflection must keep at least one signal or a non-empty note. Use clear_class_id to unlink it from its Class.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "ID of the Lesson Reflection to update." },
                "class_id": { "type": "string", "description": "Optional new Class ID." },
                "clear_class_id": { "type": "boolean", "description": "When true, unlink the reflection from its Class." },
                "taught_on": { "type": "string", "description": "Optional new YYYY-MM-DD taught date." },
                "signals": signal_schema(),
                "notes": { "type": "string", "description": "Optional replacement note." }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateLessonReflectionArgs {
    id: String,
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    clear_class_id: bool,
    #[serde(default)]
    taught_on: Option<String>,
    #[serde(default)]
    signals: Option<Vec<LessonReflectionSignal>>,
    #[serde(default)]
    notes: Option<String>,
}

fn handle_update_lesson_reflection(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateLessonReflectionArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid update_lesson_reflection arguments: {err}"
            ))
        }
    };
    let updated = match vault.update_lesson_reflection(UpdateLessonReflectionInput {
        id: args.id,
        class_id: non_empty(args.class_id),
        clear_class_id: args.clear_class_id,
        taught_on: non_empty(args.taught_on),
        signals: args.signals,
        notes: args.notes,
    }) {
        Ok(updated) => updated,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to update Lesson Reflection: {err}"))
        }
    };
    match summarize_one(vault, updated) {
        Ok(summary) => ToolCallResult::json(&summary),
        Err(err) => ToolCallResult::error(format!("Failed to load Lesson Reflection: {err}")),
    }
}

// ---------------------------------------------------------------------------
// delete_lesson_reflection
// ---------------------------------------------------------------------------

fn delete_lesson_reflection_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "delete_lesson_reflection".to_string(),
        description: "Permanently delete a Lesson Reflection by ID. Ask for explicit teacher confirmation before calling.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "description": "ID of the Lesson Reflection to delete." }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::destructive(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteLessonReflectionArgs {
    id: String,
}

fn handle_delete_lesson_reflection(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: DeleteLessonReflectionArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid delete_lesson_reflection arguments: {err}"
            ))
        }
    };
    match vault.delete_lesson_reflection(&args.id) {
        Ok(()) => ToolCallResult::json(&json!({ "deleted": true, "id": args.id })),
        Err(err) => ToolCallResult::error(format!("Failed to delete Lesson Reflection: {err}")),
    }
}

// ---------------------------------------------------------------------------
// get_planning_insights
// ---------------------------------------------------------------------------

fn get_planning_insights_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_planning_insights".to_string(),
        description: "Return planning context for a Class: its Class Pulse (short class-level snapshot), pinned Active Theme with focus note, staleness (stale after 21 days), and a tightly capped, class-level recent delta of Observations (max 15, no Student names or IDs) and Lesson Reflections (max 8). mode='delta' (default) returns only items newer than the Class Pulse's last refresh; mode='refresh' returns the full 21-day/30-day windows for refreshing the Class Pulse. Routine-care Learning Domains with include_in_planning=false are filtered out. Everything returned is a soft hint (see softHintGuidance), never a rigid constraint.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": { "type": "string", "description": "Optional Class ID. Defaults to the active Class." },
                "mode": { "type": "string", "enum": ["delta", "refresh"], "description": "'delta' (default) or 'refresh' (full windows)." },
                "observation_window_days": { "type": "integer", "minimum": 1, "maximum": 60, "description": "Observation look-back window. Defaults to 21, capped at 60." },
                "reflection_window_days": { "type": "integer", "minimum": 1, "maximum": 90, "description": "Lesson Reflection look-back window. Defaults to 30, capped at 90." },
                "include_excluded_domains": { "type": "boolean", "description": "When true, skip the include_in_planning / untagged-noise filter. Defaults to false." }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetPlanningInsightsArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    mode: PlanningInsightsMode,
    #[serde(default)]
    observation_window_days: Option<u32>,
    #[serde(default)]
    reflection_window_days: Option<u32>,
    #[serde(default)]
    include_excluded_domains: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanningInsightsResponse {
    #[serde(flatten)]
    insights: PlanningInsights,
    active_theme: Option<PlanningThemeRef>,
    theme_focus_note: Option<String>,
    staleness: PulseStaleness,
    soft_hint_guidance: &'static str,
}

fn handle_get_planning_insights(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetPlanningInsightsArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid get_planning_insights arguments: {err}"
            ))
        }
    };
    let insights = match vault.get_planning_insights(PlanningInsightsInput {
        class_id: non_empty(args.class_id),
        mode: args.mode,
        observation_window_days: args.observation_window_days,
        reflection_window_days: args.reflection_window_days,
        include_excluded_domains: args.include_excluded_domains,
        as_of: None,
    }) {
        Ok(insights) => insights,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to load planning insights: {err}"))
        }
    };
    let pulse = insights.class_pulse.as_ref();
    let response = PlanningInsightsResponse {
        active_theme: pulse.and_then(|p| p.active_theme.clone()),
        theme_focus_note: pulse.and_then(|p| p.theme_focus_note.clone()),
        staleness: staleness_for(pulse),
        soft_hint_guidance: SOFT_HINT_GUIDANCE,
        insights,
    };
    ToolCallResult::json(&response)
}

// ---------------------------------------------------------------------------
// update_class_teaching_pulse
// ---------------------------------------------------------------------------

fn update_class_teaching_pulse_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_class_teaching_pulse".to_string(),
        description: "Refresh a Class's Class Pulse with a concise Markdown snapshot (~150 words / 5–8 class-level bullets: interests and hooks, attention and pacing sweet spot, emerging skills, recent teaching takeaways; no individual Student names). Omitted current_theme_id and theme_focus_note preserve the pinned Active Theme. Refuses to overwrite a Class Pulse the teacher edited (teacher_edited=true) unless overwrite_teacher_edited=true is passed after explicit teacher confirmation.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": { "type": "string", "description": "Optional Class ID. Defaults to the active Class." },
                "body_markdown": { "type": "string", "description": "Replacement Class Pulse Markdown (max 4000 characters)." },
                "current_theme_id": { "type": "string", "description": "Optional Theme ID to pin as the Active Theme. Omit to preserve the current pin." },
                "theme_focus_note": { "type": "string", "description": "Optional one-line focus (e.g. 'Week 3 of 8 — insects & garden habitats'). Omit to preserve the current note." },
                "overwrite_teacher_edited": { "type": "boolean", "description": "Must be true to overwrite a teacher-edited Class Pulse. Only pass after explicit teacher confirmation. Defaults to false." }
            },
            "required": ["body_markdown"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateClassTeachingPulseArgs {
    #[serde(default)]
    class_id: Option<String>,
    body_markdown: String,
    #[serde(default)]
    current_theme_id: Option<String>,
    #[serde(default)]
    theme_focus_note: Option<String>,
    #[serde(default)]
    overwrite_teacher_edited: bool,
}

fn handle_update_class_teaching_pulse(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateClassTeachingPulseArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid update_class_teaching_pulse arguments: {err}"
            ))
        }
    };
    let class_id = match non_empty(args.class_id) {
        Some(id) => match vault.get_class(&id) {
            Ok(class) => class.id,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to load Class '{id}': {err}"))
            }
        },
        None => match active_class_id(vault) {
            Ok(Some(id)) => id,
            Ok(None) => {
                return ToolCallResult::error(
                    "No active Class found in this Vault. Create a Class on Desktop or iPhone first.",
                )
            }
            Err(err) => {
                return ToolCallResult::error(format!("Failed to resolve active Class: {err}"))
            }
        },
    };

    if !args.overwrite_teacher_edited {
        if let Ok(Some(existing)) = vault.get_class_pulse_at(&class_id, Utc::now()) {
            if existing.teacher_edited {
                return structured_error_json(&json!({
                    "error": "teacher_edited_overwrite_refused",
                    "classId": class_id,
                    "teacherEdited": true,
                    "message": "This Class Pulse has manual teacher edits (teacher_edited=true). Show the teacher your suggested refresh, ask for explicit confirmation, and pass overwrite_teacher_edited=true to replace it.",
                }));
            }
        }
    }

    match vault.upsert_class_pulse(UpsertClassPulseInput {
        class_id,
        body_markdown: Some(args.body_markdown),
        current_theme_id: non_empty(args.current_theme_id),
        theme_focus_note: args.theme_focus_note,
        source: ClassPulseEditSource::AiRefresh,
        overwrite_teacher_edited: args.overwrite_teacher_edited,
        ..Default::default()
    }) {
        Ok(pulse) => ToolCallResult::json(&pulse),
        Err(err) => ToolCallResult::error(format!("Failed to update Class Pulse: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use tempfile::TempDir;

    use super::*;
    use crate::mcp::protocol::ToolContent;
    use crate::mcp::{
        instructions_for_mode, McpMode, McpServer, MOBILE_CONFIRMATION_REQUIRED_TOOLS,
    };
    use crate::vault::{
        CreateClassInput, CreateLessonInput, CreateObservationInput, CreateThemeInput,
        UpdateClassInput,
    };

    const MODES: [McpMode; 2] = [McpMode::LocalDesktop, McpMode::EmbeddedMobile];

    fn tool_json(result: &ToolCallResult) -> Value {
        assert!(!result.is_error, "expected success, got: {result:?}");
        match result.content.first() {
            Some(ToolContent::Text { text }) => serde_json::from_str(text).expect("json payload"),
            other => panic!("expected text content, got {other:?}"),
        }
    }

    fn error_text(result: &ToolCallResult) -> String {
        assert!(result.is_error, "expected error, got: {result:?}");
        match result.content.first() {
            Some(ToolContent::Text { text }) => text.clone(),
            other => panic!("expected text content, got {other:?}"),
        }
    }

    struct Fixture {
        _dir: TempDir,
        server: McpServer,
        class_id: String,
        lesson_id: String,
    }

    fn fixture(mode: McpMode) -> Fixture {
        let dir = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&dir.path().join("PlanningVault")).expect("vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Bug Hunt".to_string(),
                ..Default::default()
            })
            .expect("lesson");
        Fixture {
            _dir: dir,
            server: McpServer::new_with_mode(vault, mode),
            class_id: class.id,
            lesson_id: lesson.summary.id,
        }
    }

    #[test]
    fn reflection_tools_registered_with_annotations_in_both_modes() {
        for mode in MODES {
            let f = fixture(mode);
            let tools = f.server.list_tools();
            for name in PLANNING_TOOL_NAMES {
                assert!(
                    tools.iter().any(|t| t.name == *name),
                    "{mode:?} must expose {name}"
                );
            }
            let find = |name: &str| tools.iter().find(|t| t.name == name).unwrap();
            for read_only in ["list_lesson_reflections", "get_planning_insights"] {
                assert!(find(read_only).annotations.read_only_hint, "{read_only}");
            }
            for write in [
                "add_lesson_reflection",
                "update_lesson_reflection",
                "update_class_teaching_pulse",
            ] {
                assert!(!find(write).annotations.read_only_hint, "{write}");
                assert!(!find(write).annotations.destructive_hint, "{write}");
            }
            let delete = find("delete_lesson_reflection");
            assert!(delete.annotations.destructive_hint);
            assert!(!delete.annotations.read_only_hint);
            assert!(f.server.tool_requires_confirmation("delete_lesson_reflection"));
            assert!(MOBILE_CONFIRMATION_REQUIRED_TOOLS.contains(&"delete_lesson_reflection"));
            for no_confirm in [
                "add_lesson_reflection",
                "update_lesson_reflection",
                "get_planning_insights",
                "update_class_teaching_pulse",
            ] {
                assert!(!f.server.tool_requires_confirmation(no_confirm));
            }
        }
    }

    #[test]
    fn lesson_reflection_crud_and_get_lesson_in_both_modes() {
        for mode in MODES {
            let mut f = fixture(mode);

            // Add defaults to the active Class and today's date; signals are canonicalized.
            let first = tool_json(&f.server.call_tool(
                "add_lesson_reflection",
                json!({
                    "lesson_id": f.lesson_id,
                    "taught_on": "2026-03-02",
                    "signals": ["needs_tweak", "too_long", "needs_tweak"],
                    "notes": "Shorter circle next time"
                }),
            ));
            assert_eq!(first["classId"], f.class_id.as_str());
            assert_eq!(first["className"], "K2 Bears");
            assert_eq!(first["cohortRelation"], "active_class");
            assert_eq!(first["signals"], json!(["too_long", "needs_tweak"]));
            assert!(first["relativeAge"].as_str().is_some_and(|s| !s.is_empty()));
            let first_id = first["id"].as_str().unwrap().to_string();

            // Unlinked reflection.
            let unlinked = tool_json(&f.server.call_tool(
                "add_lesson_reflection",
                json!({
                    "lesson_id": f.lesson_id,
                    "taught_on": "2026-03-05",
                    "signals": ["worked_well"],
                    "unlinked": true
                }),
            ));
            assert_eq!(unlinked["classId"], Value::Null);
            assert_eq!(unlinked["cohortRelation"], "unlinked");

            // Third reflection so get_lesson caps at the latest 2.
            tool_json(&f.server.call_tool(
                "add_lesson_reflection",
                json!({
                    "lesson_id": f.lesson_id,
                    "taught_on": "2026-03-08",
                    "notes": "Kids loved the magnifying glasses"
                }),
            ));

            // Validation: empty reflection, unknown signal, unknown lesson, extra args.
            assert!(error_text(&f.server.call_tool(
                "add_lesson_reflection",
                json!({ "lesson_id": f.lesson_id, "notes": "  " }),
            ))
            .contains("signal or a non-empty note"));
            assert!(f
                .server
                .call_tool(
                    "add_lesson_reflection",
                    json!({ "lesson_id": f.lesson_id, "signals": ["boring"] }),
                )
                .is_error);
            assert!(f
                .server
                .call_tool(
                    "add_lesson_reflection",
                    json!({ "lesson_id": "missing", "signals": ["worked_well"] }),
                )
                .is_error);
            assert!(f
                .server
                .call_tool(
                    "add_lesson_reflection",
                    json!({ "lesson_id": f.lesson_id, "signals": ["worked_well"], "bogus": 1 }),
                )
                .is_error);

            // get_lesson: latest 2 (newest first) + total count.
            let lesson = tool_json(
                &f.server
                    .call_tool("get_lesson", json!({ "lesson_id": f.lesson_id })),
            );
            assert_eq!(lesson["reflectionCount"], 3);
            let recent = lesson["recentReflections"].as_array().unwrap();
            assert_eq!(recent.len(), 2);
            assert_eq!(recent[0]["taughtOn"], "2026-03-08");
            assert_eq!(recent[1]["taughtOn"], "2026-03-05");
            assert_eq!(recent[1]["cohortRelation"], "unlinked");

            // list_lesson_reflections: requires a filter; filters by lesson, class, recency.
            assert!(f
                .server
                .call_tool("list_lesson_reflections", json!({}))
                .is_error);
            let by_lesson = tool_json(&f.server.call_tool(
                "list_lesson_reflections",
                json!({ "lesson_id": f.lesson_id }),
            ));
            assert_eq!(by_lesson["totalReturned"], 3);
            assert_eq!(by_lesson["activeClassId"], f.class_id.as_str());
            let by_class = tool_json(&f.server.call_tool(
                "list_lesson_reflections",
                json!({ "class_id": f.class_id }),
            ));
            assert_eq!(by_class["totalReturned"], 2, "unlinked reflection excluded");
            let limited = tool_json(&f.server.call_tool(
                "list_lesson_reflections",
                json!({ "lesson_id": f.lesson_id, "limit": 1 }),
            ));
            assert_eq!(limited["reflections"][0]["taughtOn"], "2026-03-08");
            assert_eq!(limited["totalReturned"], 1);
            let recent_only = tool_json(&f.server.call_tool(
                "list_lesson_reflections",
                json!({ "lesson_id": f.lesson_id, "taught_on_from": "2026-03-05" }),
            ));
            assert_eq!(recent_only["totalReturned"], 2);
            let none_recent = tool_json(&f.server.call_tool(
                "list_lesson_reflections",
                json!({ "lesson_id": f.lesson_id, "since_days": 1 }),
            ));
            assert_eq!(none_recent["totalReturned"], 0);

            // update: omitted fields preserved, clear_class_id unlinks.
            let updated = tool_json(&f.server.call_tool(
                "update_lesson_reflection",
                json!({ "id": first_id, "notes": "Shorter circle, more movement" }),
            ));
            assert_eq!(updated["notes"], "Shorter circle, more movement");
            assert_eq!(updated["signals"], json!(["too_long", "needs_tweak"]));
            assert_eq!(updated["cohortRelation"], "active_class");
            let unlinked_now = tool_json(&f.server.call_tool(
                "update_lesson_reflection",
                json!({ "id": first_id, "clear_class_id": true }),
            ));
            assert_eq!(unlinked_now["cohortRelation"], "unlinked");
            assert!(f
                .server
                .call_tool(
                    "update_lesson_reflection",
                    json!({ "id": first_id, "signals": [], "notes": "" }),
                )
                .is_error);

            // Archiving the Class yields archived_class cohort relation.
            let linked = tool_json(&f.server.call_tool(
                "update_lesson_reflection",
                json!({ "id": first_id, "class_id": f.class_id }),
            ));
            assert_eq!(linked["cohortRelation"], "active_class");
            f.server
                .vault_mut()
                .update_class(UpdateClassInput {
                    id: f.class_id.clone(),
                    archived: Some(true),
                    ..Default::default()
                })
                .expect("archive class");
            let archived = tool_json(&f.server.call_tool(
                "list_lesson_reflections",
                json!({ "class_id": f.class_id }),
            ));
            assert!(archived["reflections"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["cohortRelation"] == "archived_class"));

            // delete.
            let deleted = tool_json(
                &f.server
                    .call_tool("delete_lesson_reflection", json!({ "id": first_id })),
            );
            assert_eq!(deleted["deleted"], true);
            assert!(f
                .server
                .call_tool("delete_lesson_reflection", json!({ "id": first_id }))
                .is_error);
            let lesson = tool_json(
                &f.server
                    .call_tool("get_lesson", json!({ "lesson_id": f.lesson_id })),
            );
            assert_eq!(lesson["reflectionCount"], 2);
        }
    }

    #[test]
    fn planning_insights_pulse_update_and_teacher_edited_guard_in_both_modes() {
        for mode in MODES {
            let mut f = fixture(mode);
            let insects = f
                .server
                .vault_mut()
                .create_theme(CreateThemeInput {
                    name: "Insects".to_string(),
                    icon: "bug".to_string(),
                    color: "emerald".to_string(),
                })
                .expect("theme");
            let weather = f
                .server
                .vault_mut()
                .create_theme(CreateThemeInput {
                    name: "Weather".to_string(),
                    ..Default::default()
                })
                .expect("theme");
            f.server
                .vault_mut()
                .create_observation(CreateObservationInput {
                    class_id: f.class_id.clone(),
                    raw_text: "Whole class loved the garden walk".to_string(),
                    ..Default::default()
                })
                .expect("observation");
            tool_json(&f.server.call_tool(
                "add_lesson_reflection",
                json!({ "lesson_id": f.lesson_id, "signals": ["too_hard"] }),
            ));

            // No pulse yet: delta == full window, staleness reports no pulse.
            let before = tool_json(&f.server.call_tool("get_planning_insights", json!({})));
            assert_eq!(before["className"], "K2 Bears");
            assert_eq!(before["mode"], "delta");
            assert_eq!(before["classPulse"], Value::Null);
            assert_eq!(before["staleness"]["hasClassPulse"], false);
            assert_eq!(before["staleness"]["staleAfterDays"], 21);
            assert_eq!(before["observations"].as_array().unwrap().len(), 1);
            assert_eq!(before["observations"][0]["scope"], "whole_class");
            assert_eq!(before["reflections"].as_array().unwrap().len(), 1);
            let guidance = before["softHintGuidance"].as_str().unwrap();
            assert!(guidance.contains("soft hints"));
            assert!(guidance.contains("never rigid constraints or bans"));
            assert!(guidance.contains("individual Student names"));
            assert!(!before.to_string().contains("studentIds"));

            // Roster summary before any pulse.
            let roster = tool_json(&f.server.call_tool("get_classroom_roster", json!({})));
            assert_eq!(roster["activeClass"]["hasClassPulse"], false);
            assert_eq!(roster["activeClass"]["classPulseAgeDays"], Value::Null);
            assert_eq!(roster["activeClass"]["activeThemeName"], Value::Null);
            assert_eq!(roster["activeClass"]["name"], "K2 Bears");
            let domains = roster["learningDomains"].as_array().unwrap();
            let self_help = domains.iter().find(|d| d["name"] == "Self-Help").unwrap();
            assert_eq!(self_help["includeInPlanning"], false);
            assert!(domains
                .iter()
                .filter(|d| d["name"] != "Self-Help")
                .all(|d| d["includeInPlanning"] == true));

            // Teacher pins a Theme via the Vault (UI path) without touching the body.
            f.server
                .vault_mut()
                .upsert_class_pulse(UpsertClassPulseInput {
                    class_id: f.class_id.clone(),
                    current_theme_id: Some(insects.id.clone()),
                    theme_focus_note: Some("Week 3 of 8 — insects".to_string()),
                    ..Default::default()
                })
                .expect("pin theme");

            // AI refresh preserves the pinned Theme + focus note.
            let refreshed = tool_json(&f.server.call_tool(
                "update_class_teaching_pulse",
                json!({ "body_markdown": "- Loves bugs\n- 10-minute sweet spot" }),
            ));
            assert_eq!(refreshed["teacherEdited"], false);
            assert_eq!(refreshed["currentThemeId"], insects.id.as_str());
            assert_eq!(refreshed["activeTheme"]["name"], "Insects");
            assert_eq!(refreshed["themeFocusNote"], "Week 3 of 8 — insects");
            assert!(refreshed["lastRefreshedAt"].is_string());

            let roster = tool_json(&f.server.call_tool("get_classroom_roster", json!({})));
            assert_eq!(roster["activeClass"]["hasClassPulse"], true);
            assert_eq!(roster["activeClass"]["classPulseAgeDays"], 0);
            assert_eq!(roster["activeClass"]["activeThemeName"], "Insects");

            // Delta now excludes items older than the refresh; refresh mode keeps full windows.
            let after = tool_json(&f.server.call_tool("get_planning_insights", json!({})));
            assert_eq!(after["classPulse"]["bodyMarkdown"], "- Loves bugs\n- 10-minute sweet spot");
            assert_eq!(after["activeTheme"]["name"], "Insects");
            assert_eq!(after["themeFocusNote"], "Week 3 of 8 — insects");
            assert_eq!(after["staleness"]["hasClassPulse"], true);
            assert_eq!(after["staleness"]["isStale"], false);
            let full = tool_json(&f.server.call_tool(
                "get_planning_insights",
                json!({ "mode": "refresh", "class_id": f.class_id }),
            ));
            assert_eq!(full["mode"], "refresh");
            assert_eq!(full["deltaSince"], Value::Null);
            assert_eq!(full["observations"].as_array().unwrap().len(), 1);
            assert_eq!(full["reflections"].as_array().unwrap().len(), 1);
            assert!(f
                .server
                .call_tool("get_planning_insights", json!({ "mode": "weekly" }))
                .is_error);

            // Teacher edits the pulse: AI overwrite is refused until confirmed.
            f.server
                .vault_mut()
                .upsert_class_pulse(UpsertClassPulseInput {
                    class_id: f.class_id.clone(),
                    body_markdown: Some("- Teacher wording".to_string()),
                    ..Default::default()
                })
                .expect("teacher edit");
            let refused = error_text(&f.server.call_tool(
                "update_class_teaching_pulse",
                json!({ "body_markdown": "- AI rewrite" }),
            ));
            let refused_json: Value = serde_json::from_str(&refused).expect("structured error");
            assert_eq!(refused_json["error"], "teacher_edited_overwrite_refused");
            assert_eq!(refused_json["teacherEdited"], true);
            let current = tool_json(&f.server.call_tool("get_planning_insights", json!({})));
            assert_eq!(current["classPulse"]["bodyMarkdown"], "- Teacher wording");
            assert_eq!(current["staleness"]["teacherEdited"], true);

            let overwritten = tool_json(&f.server.call_tool(
                "update_class_teaching_pulse",
                json!({
                    "body_markdown": "- AI rewrite",
                    "current_theme_id": weather.id,
                    "overwrite_teacher_edited": true
                }),
            ));
            assert_eq!(overwritten["teacherEdited"], false);
            assert_eq!(overwritten["bodyMarkdown"], "- AI rewrite");
            assert_eq!(overwritten["activeTheme"]["name"], "Weather");
            assert_eq!(
                overwritten["themeFocusNote"], "Week 3 of 8 — insects",
                "focus note preserved when omitted"
            );

            // Validation: missing body, unknown theme/class, too long.
            assert!(f
                .server
                .call_tool("update_class_teaching_pulse", json!({}))
                .is_error);
            assert!(f
                .server
                .call_tool(
                    "update_class_teaching_pulse",
                    json!({ "body_markdown": "x", "current_theme_id": "missing" }),
                )
                .is_error);
            assert!(f
                .server
                .call_tool(
                    "update_class_teaching_pulse",
                    json!({ "body_markdown": "x", "class_id": "missing" }),
                )
                .is_error);
            assert!(f
                .server
                .call_tool(
                    "update_class_teaching_pulse",
                    json!({ "body_markdown": "x".repeat(4001) }),
                )
                .is_error);
        }
    }

    #[test]
    fn planning_tools_report_missing_active_class() {
        let dir = TempDir::new().expect("tempdir");
        let vault = Vault::create(&dir.path().join("NoClassVault")).expect("vault");
        let mut server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);
        assert!(error_text(&server.call_tool("get_planning_insights", json!({})))
            .contains("No active Class"));
        assert!(error_text(&server.call_tool(
            "update_class_teaching_pulse",
            json!({ "body_markdown": "- x" })
        ))
        .contains("No active Class"));
    }

    #[test]
    fn pulse_resource_is_desktop_only_and_reports_snapshot() {
        let mut f = fixture(McpMode::LocalDesktop);
        let initial = f
            .server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0", "id": 1, "method": "resources/read",
                    "params": { "uri": CLASS_PULSE_URI }
                })
                .to_string(),
            )
            .expect("response");
        let text = initial.result.expect("result")["contents"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        let snapshot: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(snapshot["className"], "K2 Bears");
        assert_eq!(snapshot["classPulse"], Value::Null);
        assert_eq!(snapshot["staleness"]["hasClassPulse"], false);

        tool_json(&f.server.call_tool(
            "update_class_teaching_pulse",
            json!({ "body_markdown": "- Loves bugs", "theme_focus_note": "Week 1" }),
        ));
        let updated = f
            .server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0", "id": 2, "method": "resources/read",
                    "params": { "uri": CLASS_PULSE_URI }
                })
                .to_string(),
            )
            .expect("response");
        let snapshot: Value = serde_json::from_str(
            updated.result.expect("result")["contents"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(snapshot["classPulse"]["bodyMarkdown"], "- Loves bugs");
        assert_eq!(snapshot["themeFocusNote"], "Week 1");
        assert_eq!(snapshot["staleness"]["hasClassPulse"], true);
        assert_eq!(snapshot["staleness"]["ageDays"], 0);

        let listed = f
            .server
            .handle_line(&json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }).to_string())
            .expect("response");
        assert!(listed.result.unwrap()["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["uri"] == CLASS_PULSE_URI));

        // EmbeddedMobile neither lists nor serves the resource.
        let mut mobile = fixture(McpMode::EmbeddedMobile);
        let listed = mobile
            .server
            .handle_line(&json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }).to_string())
            .expect("response");
        assert!(!listed.result.unwrap()["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["uri"] == CLASS_PULSE_URI));
        let read = mobile
            .server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0", "id": 5, "method": "resources/read",
                    "params": { "uri": CLASS_PULSE_URI }
                })
                .to_string(),
            )
            .expect("response");
        assert_eq!(read.error.expect("not found").code, -32002);
    }

    #[test]
    fn prompts_plan_week_and_refresh_class_pulse_guide_soft_hint_workflow() {
        let mut f = fixture(McpMode::LocalDesktop);
        let mut get = |name: &str, args: Value| -> String {
            let resp = f
                .server
                .handle_line(
                    &json!({
                        "jsonrpc": "2.0", "id": 1, "method": "prompts/get",
                        "params": { "name": name, "arguments": args }
                    })
                    .to_string(),
                )
                .expect("response");
            assert!(resp.error.is_none(), "{:?}", resp.error);
            resp.result.unwrap()["messages"][0]["content"]["text"]
                .as_str()
                .unwrap()
                .to_string()
        };

        let plan_week = get("plan-week", json!({}));
        assert!(plan_week.contains("get_planning_insights"));
        assert!(plan_week.contains("soft guidance"));
        assert!(plan_week.contains("Active Theme"));
        assert!(plan_week.contains("never rigid constraints or bans"));
        assert!(plan_week.contains("refresh-class-pulse"));
        // Existing workflow steps are still numbered sequentially up to the final summary.
        assert!(plan_week.contains("\n8. Finish by calling `get_timetable_week`"));

        let refresh = get("refresh-class-pulse", json!({ "class_id": "class-123" }));
        for needle in [
            "get_planning_insights",
            "\"refresh\"",
            "update_class_teaching_pulse",
            "5–8",
            "Never name individual Students",
            "Active Theme",
            "overwrite_teacher_edited",
            "class-123",
        ] {
            assert!(refresh.contains(needle), "refresh prompt missing {needle}");
        }
        let registered_resources: Vec<String> = crate::mcp::resources::list_resources()
            .into_iter()
            .map(|r| r.uri)
            .collect();
        for token in refresh.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, ':' | '/' | '-' | '_')) {
            if token.starts_with("vault://") {
                assert!(registered_resources.iter().any(|r| r == token), "{token}");
            }
        }
        let tools: Vec<String> = f.server.list_tools().into_iter().map(|t| t.name).collect();
        assert!(tools.iter().any(|t| t == "get_planning_insights"));
        assert!(tools.iter().any(|t| t == "update_class_teaching_pulse"));
    }

    #[test]
    fn instructions_in_every_mode_carry_soft_hint_framing() {
        let mut variants = vec![
            instructions_for_mode(McpMode::LocalDesktop),
            instructions_for_mode(McpMode::EmbeddedMobile),
            crate::mcp::instructions_for_mode_and_mobile(McpMode::EmbeddedMobile, true),
        ];
        variants.dedup();
        assert_eq!(variants.len(), 3);
        for instructions in variants {
            for needle in [
                "get_planning_insights",
                "list_lesson_reflections",
                "add_lesson_reflection",
                "update_class_teaching_pulse",
                "soft hints",
                "never rigid constraints or bans",
                "individual Student names",
                "Active Theme",
                "delete_lesson_reflection",
                "overwrite_teacher_edited",
            ] {
                assert!(instructions.contains(needle), "instructions missing {needle}");
            }
        }
        // Desktop alone advertises the Desktop-only resource.
        assert!(instructions_for_mode(McpMode::LocalDesktop).contains("vault://classroom/pulse"));
        assert!(!instructions_for_mode(McpMode::EmbeddedMobile).contains("vault://classroom/pulse"));
    }
}
