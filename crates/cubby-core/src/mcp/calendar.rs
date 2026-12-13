use std::collections::HashMap;

use chrono::{Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{
    CalendarEvent, CalendarRangeFilter, CalendarTodo, CreateCalendarEventInput,
    CreateCalendarTodoInput, DeleteCalendarEventInput, ListCalendarTodosFilter,
    SetCalendarTodoCompletedInput, UpdateCalendarEventInput, UpdateCalendarTodoInput, Vault,
    VaultError, CALENDAR_EVENT_COLORS,
};

pub const OVERVIEW_UPCOMING_DAYS: i64 = 30;

pub const CALENDAR_TOOL_NAMES: &[&str] = &[
    "list_calendar_events",
    "create_calendar_event",
    "update_calendar_event",
    "delete_calendar_event",
    "list_calendar_todos",
    "create_calendar_todo",
    "update_calendar_todo",
    "set_calendar_todo_completed",
    "delete_calendar_todo",
];

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        list_calendar_events_tool_definition(),
        create_calendar_event_tool_definition(),
        update_calendar_event_tool_definition(),
        delete_calendar_event_tool_definition(),
        list_calendar_todos_tool_definition(),
        create_calendar_todo_tool_definition(),
        update_calendar_todo_tool_definition(),
        set_calendar_todo_completed_tool_definition(),
        delete_calendar_todo_tool_definition(),
    ]
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "list_calendar_events" => Some(handle_list_calendar_events(vault, arguments)),
        "create_calendar_event" => Some(handle_create_calendar_event(vault, arguments)),
        "update_calendar_event" => Some(handle_update_calendar_event(vault, arguments)),
        "delete_calendar_event" => Some(handle_delete_calendar_event(vault, arguments)),
        "list_calendar_todos" => Some(handle_list_calendar_todos(vault, arguments)),
        "create_calendar_todo" => Some(handle_create_calendar_todo(vault, arguments)),
        "update_calendar_todo" => Some(handle_update_calendar_todo(vault, arguments)),
        "set_calendar_todo_completed" => Some(handle_set_calendar_todo_completed(vault, arguments)),
        "delete_calendar_todo" => Some(handle_delete_calendar_todo(vault, arguments)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Tool Definitions & Strict JSON Schemas
// ---------------------------------------------------------------------------

fn list_calendar_events_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_calendar_events".to_string(),
        description: "List Calendar Events in the Vault with optional date-range overlap filtering (startDate/endDate) and case-insensitive title/notes search (query). Each returned event includes linkedTodoCounts ({ total, open }) for Todos attached to that event.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "startDate": {
                    "type": "string",
                    "description": "Optional inclusive range start date in YYYY-MM-DD format (returns events whose endDate >= startDate)."
                },
                "endDate": {
                    "type": "string",
                    "description": "Optional inclusive range end date in YYYY-MM-DD format (returns events whose startDate <= endDate)."
                },
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive substring search matching Calendar Event title or notes."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn create_calendar_event_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "create_calendar_event".to_string(),
        description: "Create a new non-recurring Calendar Event in the Vault (single-day or multi-day, all-day by default with optional HH:MM startTime/endTime, curated swatch color defaulting to 'sky', and optional freeform notes). Calendar Events never mutate Timetable Days Off or materialize Timetable Weeks.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Required non-empty Calendar Event title."
                },
                "startDate": {
                    "type": "string",
                    "description": "Required start date in YYYY-MM-DD format."
                },
                "endDate": {
                    "type": "string",
                    "description": "Optional inclusive end date in YYYY-MM-DD format (defaults to startDate; must be >= startDate)."
                },
                "startTime": {
                    "type": "string",
                    "description": "Optional start time in 24-hour HH:MM format (omit for an all-day event)."
                },
                "endTime": {
                    "type": "string",
                    "description": "Optional end time in 24-hour HH:MM format (requires startTime and must be >= startTime)."
                },
                "color": {
                    "type": "string",
                    "enum": CALENDAR_EVENT_COLORS,
                    "description": "Optional curated swatch color ID (defaults to 'sky')."
                },
                "notes": {
                    "type": "string",
                    "description": "Optional freeform notes for the Calendar Event."
                }
            },
            "required": ["title", "startDate"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

fn update_calendar_event_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_calendar_event".to_string(),
        description: "Partially update an existing Calendar Event in the Vault. Omitted fields remain unchanged; use clearStartTime, clearEndTime, or clearNotes to remove optional fields. Rescheduling a Calendar Event never shifts explicit due dates on linked Todos.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the existing Calendar Event to update."
                },
                "title": {
                    "type": "string",
                    "description": "Optional new non-empty Calendar Event title."
                },
                "startDate": {
                    "type": "string",
                    "description": "Optional new start date in YYYY-MM-DD format."
                },
                "endDate": {
                    "type": "string",
                    "description": "Optional new inclusive end date in YYYY-MM-DD format (must be >= startDate)."
                },
                "startTime": {
                    "type": "string",
                    "description": "Optional new start time in 24-hour HH:MM format."
                },
                "clearStartTime": {
                    "type": "boolean",
                    "description": "When true, clears startTime (also pass clearEndTime: true if the event had an endTime). Defaults to false."
                },
                "endTime": {
                    "type": "string",
                    "description": "Optional new end time in 24-hour HH:MM format."
                },
                "clearEndTime": {
                    "type": "boolean",
                    "description": "When true, clears endTime. Defaults to false."
                },
                "color": {
                    "type": "string",
                    "enum": CALENDAR_EVENT_COLORS,
                    "description": "Optional new curated swatch color ID."
                },
                "notes": {
                    "type": "string",
                    "description": "Optional replacement freeform notes."
                },
                "clearNotes": {
                    "type": "boolean",
                    "description": "When true, clears notes. Defaults to false."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

fn delete_calendar_event_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "delete_calendar_event".to_string(),
        description: "Delete a Calendar Event from the Vault. By default (deleteLinkedTodos: false), linked Todos are preserved as standalone Todos with eventId cleared; pass deleteLinkedTodos: true to also delete linked Todos atomically.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Calendar Event to delete."
                },
                "deleteLinkedTodos": {
                    "type": "boolean",
                    "description": "When true, also deletes all Todos linked to this event. Defaults to false (preserves linked Todos as standalone)."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::destructive(),
    }
}

fn list_calendar_todos_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_calendar_todos".to_string(),
        description: "List non-prep Todos in the Vault (separate from weekly Asset Prep Checklists) with optional filtering by completion status, linked Calendar Event ID, due-date bounds, undated-only status, and case-insensitive title/notes search.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "includeCompleted": {
                    "type": "boolean",
                    "description": "When false, returns only open (uncompleted) Todos. Defaults to true."
                },
                "eventId": {
                    "type": "string",
                    "description": "Optional Calendar Event ID to return only Todos linked to that event."
                },
                "dueBefore": {
                    "type": "string",
                    "description": "Optional inclusive upper due-date bound in YYYY-MM-DD format (matches dated Todos with dueDate <= dueBefore)."
                },
                "dueAfter": {
                    "type": "string",
                    "description": "Optional inclusive lower due-date bound in YYYY-MM-DD format (matches dated Todos with dueDate >= dueAfter)."
                },
                "undatedOnly": {
                    "type": "boolean",
                    "description": "When true, returns only Todos with no dueDate. Defaults to false."
                },
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive substring search matching Todo title or notes."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

fn create_calendar_todo_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "create_calendar_todo".to_string(),
        description: "Create a new non-prep Todo in the Vault with a required title, optional notes, optional explicit dueDate (YYYY-MM-DD), and optional eventId linking it to an existing Calendar Event. An undated Todo linked to an event stays undated and never auto-inherits the event's date.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Required non-empty Todo title."
                },
                "notes": {
                    "type": "string",
                    "description": "Optional freeform notes for the Todo."
                },
                "dueDate": {
                    "type": "string",
                    "description": "Optional explicit due date in YYYY-MM-DD format (omit for an undated Todo)."
                },
                "eventId": {
                    "type": "string",
                    "description": "Optional ID of an existing Calendar Event to link this Todo to."
                }
            },
            "required": ["title"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

fn update_calendar_todo_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_calendar_todo".to_string(),
        description: "Partially update an existing non-prep Todo in the Vault. Omitted fields remain unchanged; use clearNotes, clearDueDate, or clearEventId to remove optional fields.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the existing Todo to update."
                },
                "title": {
                    "type": "string",
                    "description": "Optional new non-empty Todo title."
                },
                "notes": {
                    "type": "string",
                    "description": "Optional replacement freeform notes."
                },
                "clearNotes": {
                    "type": "boolean",
                    "description": "When true, clears notes. Defaults to false."
                },
                "dueDate": {
                    "type": "string",
                    "description": "Optional new explicit due date in YYYY-MM-DD format."
                },
                "clearDueDate": {
                    "type": "boolean",
                    "description": "When true, clears dueDate so the Todo becomes undated. Defaults to false."
                },
                "eventId": {
                    "type": "string",
                    "description": "Optional ID of an existing Calendar Event to link this Todo to."
                },
                "clearEventId": {
                    "type": "boolean",
                    "description": "When true, unlinks this Todo from its Calendar Event. Defaults to false."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

fn set_calendar_todo_completed_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "set_calendar_todo_completed".to_string(),
        description: "Mark a non-prep Todo as completed or reopen it as open.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Todo to update."
                },
                "completed": {
                    "type": "boolean",
                    "description": "true to mark the Todo completed, false to mark it open."
                }
            },
            "required": ["id", "completed"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

fn delete_calendar_todo_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "delete_calendar_todo".to_string(),
        description: "Delete a non-prep Todo from the Vault.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Todo to delete."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::destructive(),
    }
}

// ---------------------------------------------------------------------------
// Argument & Response Types
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListCalendarEventsArgs {
    #[serde(default)]
    start_date: Option<String>,
    #[serde(default)]
    end_date: Option<String>,
    #[serde(default)]
    query: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateCalendarEventArgs {
    title: String,
    start_date: String,
    #[serde(default)]
    end_date: Option<String>,
    #[serde(default)]
    start_time: Option<String>,
    #[serde(default)]
    end_time: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateCalendarEventArgs {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    start_date: Option<String>,
    #[serde(default)]
    end_date: Option<String>,
    #[serde(default)]
    start_time: Option<String>,
    #[serde(default)]
    clear_start_time: bool,
    #[serde(default)]
    end_time: Option<String>,
    #[serde(default)]
    clear_end_time: bool,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    clear_notes: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteCalendarEventArgs {
    id: String,
    #[serde(default)]
    delete_linked_todos: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListCalendarTodosArgs {
    #[serde(default = "default_true")]
    include_completed: bool,
    #[serde(default)]
    event_id: Option<String>,
    #[serde(default)]
    due_before: Option<String>,
    #[serde(default)]
    due_after: Option<String>,
    #[serde(default)]
    undated_only: bool,
    #[serde(default)]
    query: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateCalendarTodoArgs {
    title: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    due_date: Option<String>,
    #[serde(default)]
    event_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateCalendarTodoArgs {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    clear_notes: bool,
    #[serde(default)]
    due_date: Option<String>,
    #[serde(default)]
    clear_due_date: bool,
    #[serde(default)]
    event_id: Option<String>,
    #[serde(default)]
    clear_event_id: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetCalendarTodoCompletedArgs {
    id: String,
    completed: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteCalendarTodoArgs {
    id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkedTodoCounts {
    pub total: usize,
    pub open: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OverviewCalendarEvent {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<String>,
    pub color: String,
    pub open_linked_todo_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarOverviewSummary {
    pub as_of_date: String,
    pub window_end_date: String,
    pub upcoming_event_count: usize,
    pub upcoming_events: Vec<OverviewCalendarEvent>,
    pub open_todo_count: usize,
    pub overdue_todo_count: usize,
    pub due_today_todo_count: usize,
}

pub fn build_calendar_overview_summary(vault: &Vault) -> Result<CalendarOverviewSummary, VaultError> {
    build_calendar_overview_summary_for_date(vault, Local::now().date_naive())
}

pub fn build_calendar_overview_summary_for_date(
    vault: &Vault,
    today: NaiveDate,
) -> Result<CalendarOverviewSummary, VaultError> {
    let as_of_date = today.format("%Y-%m-%d").to_string();
    let window_end_date = (today + Duration::days(OVERVIEW_UPCOMING_DAYS))
        .format("%Y-%m-%d")
        .to_string();

    let upcoming_raw = vault.list_calendar_events_overlapping(&as_of_date, &window_end_date)?;
    let todos = vault.list_calendar_todos()?;

    let mut open_todo_count = 0usize;
    let mut overdue_todo_count = 0usize;
    let mut due_today_todo_count = 0usize;
    let mut open_by_event: HashMap<String, usize> = HashMap::new();

    for todo in todos {
        if todo.completed_at.is_some() {
            continue;
        }
        open_todo_count += 1;
        if let Some(due_date) = todo.due_date.as_deref() {
            if due_date < as_of_date.as_str() {
                overdue_todo_count += 1;
            } else if due_date == as_of_date.as_str() {
                due_today_todo_count += 1;
            }
        }
        if let Some(event_id) = todo.event_id {
            *open_by_event.entry(event_id).or_insert(0) += 1;
        }
    }

    let upcoming_events: Vec<OverviewCalendarEvent> = upcoming_raw
        .into_iter()
        .map(|event| {
            let open_linked_todo_count = open_by_event.get(&event.id).copied().unwrap_or(0);
            OverviewCalendarEvent {
                id: event.id,
                title: event.title,
                start_date: event.start_date,
                end_date: event.end_date,
                start_time: event.start_time,
                end_time: event.end_time,
                color: event.color,
                open_linked_todo_count,
            }
        })
        .collect();
    let upcoming_event_count = upcoming_events.len();

    Ok(CalendarOverviewSummary {
        as_of_date,
        window_end_date,
        upcoming_event_count,
        upcoming_events,
        open_todo_count,
        overdue_todo_count,
        due_today_todo_count,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpCalendarEventItem {
    #[serde(flatten)]
    event: CalendarEvent,
    linked_todo_counts: LinkedTodoCounts,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListCalendarEventsResponse {
    events: Vec<McpCalendarEventItem>,
    total_count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeleteCalendarEventResponse {
    deleted_event_id: String,
    delete_linked_todos: bool,
    unlinked_todo_count: usize,
    deleted_linked_todo_count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ListCalendarTodosResponse {
    todos: Vec<CalendarTodo>,
    total_count: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeleteCalendarTodoResponse {
    deleted_todo_id: String,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn compute_linked_todo_counts(vault: &Vault) -> Result<HashMap<String, LinkedTodoCounts>, String> {
    let todos = vault
        .list_calendar_todos()
        .map_err(|err| format!("Failed to read linked Todos: {err}"))?;
    let mut counts: HashMap<String, LinkedTodoCounts> = HashMap::new();
    for todo in todos {
        if let Some(event_id) = todo.event_id {
            let entry = counts.entry(event_id).or_default();
            entry.total += 1;
            if todo.completed_at.is_none() {
                entry.open += 1;
            }
        }
    }
    Ok(counts)
}

fn normalize_non_empty_id(raw: &str, label: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} cannot be empty."));
    }
    Ok(trimmed.to_string())
}

// ---------------------------------------------------------------------------
// Tool Handlers
// ---------------------------------------------------------------------------

fn handle_list_calendar_events(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListCalendarEventsArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid list_calendar_events arguments: {err}"
            ));
        }
    };

    let events = match vault.list_calendar_events_filtered(CalendarRangeFilter {
        start_date: args.start_date,
        end_date: args.end_date,
        query: args.query,
    }) {
        Ok(events) => events,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to list Calendar Events: {err}"));
        }
    };

    let mut counts = match compute_linked_todo_counts(vault) {
        Ok(map) => map,
        Err(err) => return ToolCallResult::error(err),
    };

    let items: Vec<McpCalendarEventItem> = events
        .into_iter()
        .map(|event| {
            let linked_todo_counts = counts.remove(&event.id).unwrap_or_default();
            McpCalendarEventItem {
                event,
                linked_todo_counts,
            }
        })
        .collect();
    let total_count = items.len();

    ToolCallResult::json(&ListCalendarEventsResponse {
        events: items,
        total_count,
    })
}

fn handle_create_calendar_event(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: CreateCalendarEventArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid create_calendar_event arguments: {err}"
            ));
        }
    };

    match vault.create_calendar_event(CreateCalendarEventInput {
        title: args.title,
        start_date: args.start_date,
        end_date: args.end_date,
        start_time: args.start_time,
        end_time: args.end_time,
        color: args.color,
        notes: args.notes,
    }) {
        Ok(event) => ToolCallResult::json(&event),
        Err(err) => ToolCallResult::error(format!("Failed to create Calendar Event: {err}")),
    }
}

fn handle_update_calendar_event(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateCalendarEventArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid update_calendar_event arguments: {err}"
            ));
        }
    };

    let id = match normalize_non_empty_id(&args.id, "id") {
        Ok(id) => id,
        Err(err) => return ToolCallResult::error(err),
    };

    if args.clear_start_time && args.start_time.is_some() {
        return ToolCallResult::error(
            "Cannot provide both 'startTime' and 'clearStartTime: true'.",
        );
    }
    if args.clear_end_time && args.end_time.is_some() {
        return ToolCallResult::error("Cannot provide both 'endTime' and 'clearEndTime: true'.");
    }
    if args.clear_notes && args.notes.is_some() {
        return ToolCallResult::error("Cannot provide both 'notes' and 'clearNotes: true'.");
    }

    match vault.update_calendar_event(UpdateCalendarEventInput {
        id,
        title: args.title,
        start_date: args.start_date,
        end_date: args.end_date,
        start_time: args.start_time,
        clear_start_time: args.clear_start_time,
        end_time: args.end_time,
        clear_end_time: args.clear_end_time,
        color: args.color,
        notes: args.notes,
        clear_notes: args.clear_notes,
    }) {
        Ok(event) => ToolCallResult::json(&event),
        Err(err) => ToolCallResult::error(format!("Failed to update Calendar Event: {err}")),
    }
}

fn handle_delete_calendar_event(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: DeleteCalendarEventArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid delete_calendar_event arguments: {err}"
            ));
        }
    };

    let id = match normalize_non_empty_id(&args.id, "id") {
        Ok(id) => id,
        Err(err) => return ToolCallResult::error(err),
    };

    let linked_count = match vault.list_calendar_todos_filtered(ListCalendarTodosFilter {
        include_completed: true,
        event_id: Some(id.clone()),
        ..Default::default()
    }) {
        Ok(todos) => todos.len(),
        Err(err) => {
            return ToolCallResult::error(format!("Failed to inspect linked Todos: {err}"));
        }
    };

    if let Err(err) = vault.delete_calendar_event(DeleteCalendarEventInput {
        id: id.clone(),
        delete_linked_todos: args.delete_linked_todos,
    }) {
        return ToolCallResult::error(format!("Failed to delete Calendar Event: {err}"));
    }

    let (unlinked_todo_count, deleted_linked_todo_count) = if args.delete_linked_todos {
        (0, linked_count)
    } else {
        (linked_count, 0)
    };

    ToolCallResult::json(&DeleteCalendarEventResponse {
        deleted_event_id: id,
        delete_linked_todos: args.delete_linked_todos,
        unlinked_todo_count,
        deleted_linked_todo_count,
    })
}

fn handle_list_calendar_todos(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListCalendarTodosArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_calendar_todos arguments: {err}"));
        }
    };

    match vault.list_calendar_todos_filtered(ListCalendarTodosFilter {
        include_completed: args.include_completed,
        event_id: args.event_id,
        due_before: args.due_before,
        due_after: args.due_after,
        undated_only: args.undated_only,
        query: args.query,
    }) {
        Ok(todos) => {
            let total_count = todos.len();
            ToolCallResult::json(&ListCalendarTodosResponse { todos, total_count })
        }
        Err(err) => ToolCallResult::error(format!("Failed to list Todos: {err}")),
    }
}

fn handle_create_calendar_todo(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: CreateCalendarTodoArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid create_calendar_todo arguments: {err}"
            ));
        }
    };

    match vault.create_calendar_todo(CreateCalendarTodoInput {
        title: args.title,
        notes: args.notes,
        due_date: args.due_date,
        event_id: args.event_id,
    }) {
        Ok(todo) => ToolCallResult::json(&todo),
        Err(err) => ToolCallResult::error(format!("Failed to create Todo: {err}")),
    }
}

fn handle_update_calendar_todo(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateCalendarTodoArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid update_calendar_todo arguments: {err}"
            ));
        }
    };

    let id = match normalize_non_empty_id(&args.id, "id") {
        Ok(id) => id,
        Err(err) => return ToolCallResult::error(err),
    };

    if args.clear_notes && args.notes.is_some() {
        return ToolCallResult::error("Cannot provide both 'notes' and 'clearNotes: true'.");
    }
    if args.clear_due_date && args.due_date.is_some() {
        return ToolCallResult::error("Cannot provide both 'dueDate' and 'clearDueDate: true'.");
    }
    if args.clear_event_id && args.event_id.is_some() {
        return ToolCallResult::error("Cannot provide both 'eventId' and 'clearEventId: true'.");
    }

    match vault.update_calendar_todo(UpdateCalendarTodoInput {
        id,
        title: args.title,
        notes: args.notes,
        clear_notes: args.clear_notes,
        due_date: args.due_date,
        clear_due_date: args.clear_due_date,
        event_id: args.event_id,
        clear_event_id: args.clear_event_id,
    }) {
        Ok(todo) => ToolCallResult::json(&todo),
        Err(err) => ToolCallResult::error(format!("Failed to update Todo: {err}")),
    }
}

fn handle_set_calendar_todo_completed(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: SetCalendarTodoCompletedArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid set_calendar_todo_completed arguments: {err}"
            ));
        }
    };

    let id = match normalize_non_empty_id(&args.id, "id") {
        Ok(id) => id,
        Err(err) => return ToolCallResult::error(err),
    };

    match vault.set_calendar_todo_completed(SetCalendarTodoCompletedInput {
        id,
        completed: args.completed,
    }) {
        Ok(todo) => ToolCallResult::json(&todo),
        Err(err) => ToolCallResult::error(format!("Failed to update Todo completion: {err}")),
    }
}

fn handle_delete_calendar_todo(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: DeleteCalendarTodoArgs = match serde_json::from_value(arguments) {
        Ok(parsed) => parsed,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid delete_calendar_todo arguments: {err}"
            ));
        }
    };

    let id = match normalize_non_empty_id(&args.id, "id") {
        Ok(id) => id,
        Err(err) => return ToolCallResult::error(err),
    };

    if let Err(err) = vault.delete_calendar_todo(&id) {
        return ToolCallResult::error(format!("Failed to delete Todo: {err}"));
    }

    ToolCallResult::json(&DeleteCalendarTodoResponse {
        deleted_todo_id: id,
    })
}
