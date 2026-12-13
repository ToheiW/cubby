use std::collections::HashSet;

use chrono::{NaiveDate, Utc};
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::lessons::escape_like_pattern;

use super::{validate_time_hhmm, Vault, VaultError};

pub const DEFAULT_CALENDAR_EVENT_COLOR: &str = "sky";

pub const CALENDAR_EVENT_COLORS: &[&str] = &[
    "amber", "emerald", "sky", "rose", "violet", "orange", "teal", "pink", "blue", "lime",
];

const CALENDAR_EVENTS_ORDER_BY: &str = "
    ORDER BY
        start_date ASC,
        CAST(julianday(end_date) - julianday(start_date) AS INTEGER) DESC,
        CASE WHEN start_time IS NULL THEN 0 ELSE 1 END ASC,
        start_time ASC,
        LOWER(title) ASC,
        title ASC,
        id ASC
";

const CALENDAR_TODOS_ORDER_BY: &str = "
    ORDER BY
        CASE WHEN completed_at IS NULL THEN 0 ELSE 1 END ASC,
        CASE WHEN completed_at IS NULL AND due_date IS NOT NULL THEN 0 ELSE 1 END ASC,
        CASE WHEN completed_at IS NULL THEN due_date ELSE NULL END ASC,
        CASE WHEN completed_at IS NULL THEN sort_order ELSE 0 END ASC,
        CASE WHEN completed_at IS NOT NULL THEN completed_at ELSE NULL END DESC,
        created_at ASC,
        id ASC
";

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub color: String,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CalendarTodo {
    pub id: String,
    pub title: String,
    pub notes: Option<String>,
    pub due_date: Option<String>,
    pub event_id: Option<String>,
    pub completed_at: Option<String>,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateCalendarEventInput {
    pub title: String,
    pub start_date: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub start_time: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_time: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateCalendarEventInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub start_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub start_time: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_start_time: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_time: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_end_time: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub color: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_notes: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DeleteCalendarEventInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub delete_linked_todos: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CalendarRangeFilter {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub start_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub query: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateCalendarTodoInput {
    pub title: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub due_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub event_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateCalendarTodoInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_notes: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub due_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_due_date: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub event_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_event_id: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SetCalendarTodoCompletedInput {
    pub id: String,
    pub completed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReorderCalendarTodosInput {
    pub ordered_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ListCalendarTodosFilter {
    #[serde(default = "default_true")]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub include_completed: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub event_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub due_before: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub due_after: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub undated_only: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub query: Option<String>,
}

impl Default for ListCalendarTodosFilter {
    fn default() -> Self {
        Self {
            include_completed: true,
            event_id: None,
            due_before: None,
            due_after: None,
            undated_only: false,
            query: None,
        }
    }
}

fn normalize_required_title(raw: &str, entity_label: &str) -> Result<String, VaultError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(format!(
            "{entity_label} title cannot be empty."
        )));
    }
    Ok(trimmed.to_string())
}

fn normalize_optional_trimmed(raw: Option<String>) -> Option<String> {
    raw.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

pub(crate) fn validate_iso_date(raw: &str, field_name: &str) -> Result<String, VaultError> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(VaultError::Validation(format!(
            "{field_name} must be a valid YYYY-MM-DD date, got '{trimmed}'."
        )));
    }
    let parsed = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        VaultError::Validation(format!(
            "{field_name} must be a valid YYYY-MM-DD date, got '{trimmed}'."
        ))
    })?;
    let formatted = parsed.format("%Y-%m-%d").to_string();
    if formatted != trimmed {
        return Err(VaultError::Validation(format!(
            "{field_name} must be a valid YYYY-MM-DD date, got '{trimmed}'."
        )));
    }
    Ok(formatted)
}

fn validate_date_span(start_date: &str, end_date: &str) -> Result<(String, String), VaultError> {
    let start = validate_iso_date(start_date, "Start date")?;
    let end = validate_iso_date(end_date, "End date")?;
    if end < start {
        return Err(VaultError::Validation(format!(
            "End date ({end}) cannot be before start date ({start})."
        )));
    }
    Ok((start, end))
}

fn validate_optional_time_range(
    start_time: Option<String>,
    end_time: Option<String>,
) -> Result<(Option<String>, Option<String>), VaultError> {
    let start = match normalize_optional_trimmed(start_time) {
        Some(raw) => Some(validate_time_hhmm(&raw, "Start time")?),
        None => None,
    };
    let end = match normalize_optional_trimmed(end_time) {
        Some(raw) => Some(validate_time_hhmm(&raw, "End time")?),
        None => None,
    };

    if let Some(end_val) = end.as_deref() {
        let Some(start_val) = start.as_deref() else {
            return Err(VaultError::Validation(
                "End time requires a start time.".to_string(),
            ));
        };
        if end_val < start_val {
            return Err(VaultError::Validation(format!(
                "End time ({end_val}) cannot be before start time ({start_val})."
            )));
        }
    }

    Ok((start, end))
}

fn validate_calendar_color(raw: Option<String>) -> Result<String, VaultError> {
    let Some(trimmed) = normalize_optional_trimmed(raw) else {
        return Ok(DEFAULT_CALENDAR_EVENT_COLOR.to_string());
    };
    let normalized = trimmed.to_lowercase();
    if CALENDAR_EVENT_COLORS.contains(&normalized.as_str()) {
        Ok(normalized)
    } else {
        Err(VaultError::Validation(format!(
            "Invalid Calendar Event color '{trimmed}'. Allowed colors: {}.",
            CALENDAR_EVENT_COLORS.join(", ")
        )))
    }
}

fn map_calendar_event_row(row: &Row<'_>) -> rusqlite::Result<CalendarEvent> {
    Ok(CalendarEvent {
        id: row.get(0)?,
        title: row.get(1)?,
        start_date: row.get(2)?,
        end_date: row.get(3)?,
        start_time: row.get(4)?,
        end_time: row.get(5)?,
        color: row.get(6)?,
        notes: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn map_calendar_todo_row(row: &Row<'_>) -> rusqlite::Result<CalendarTodo> {
    Ok(CalendarTodo {
        id: row.get(0)?,
        title: row.get(1)?,
        notes: row.get(2)?,
        due_date: row.get(3)?,
        event_id: row.get(4)?,
        completed_at: row.get(5)?,
        sort_order: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

impl Vault {
    fn ensure_calendar_event_exists(&self, event_id: &str) -> Result<(), VaultError> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM calendar_events WHERE id = ?1",
                params![event_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(VaultError::NotFound(format!(
                "Calendar Event not found: {event_id}"
            )));
        }
        Ok(())
    }

    pub fn get_calendar_event(&self, id: &str) -> Result<CalendarEvent, VaultError> {
        self.conn
            .query_row(
                "SELECT id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at
                 FROM calendar_events
                 WHERE id = ?1",
                params![id],
                map_calendar_event_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Calendar Event not found: {id}")))
    }

    pub fn list_calendar_events(&self) -> Result<Vec<CalendarEvent>, VaultError> {
        let sql = format!(
            "SELECT id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at
             FROM calendar_events
             {CALENDAR_EVENTS_ORDER_BY}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_calendar_event_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(VaultError::from)
    }

    pub fn list_calendar_events_overlapping(
        &self,
        start_date: &str,
        end_date: &str,
    ) -> Result<Vec<CalendarEvent>, VaultError> {
        let (range_start, range_end) = validate_date_span(start_date, end_date)?;
        let sql = format!(
            "SELECT id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at
             FROM calendar_events
             WHERE start_date <= ?2 AND end_date >= ?1
             {CALENDAR_EVENTS_ORDER_BY}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![range_start, range_end], map_calendar_event_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(VaultError::from)
    }

    pub fn list_calendar_events_filtered(
        &self,
        filter: CalendarRangeFilter,
    ) -> Result<Vec<CalendarEvent>, VaultError> {
        let start_date = match normalize_optional_trimmed(filter.start_date) {
            Some(raw) => Some(validate_iso_date(&raw, "Start date")?),
            None => None,
        };
        let end_date = match normalize_optional_trimmed(filter.end_date) {
            Some(raw) => Some(validate_iso_date(&raw, "End date")?),
            None => None,
        };
        if let (Some(s), Some(e)) = (start_date.as_deref(), end_date.as_deref()) {
            if e < s {
                return Err(VaultError::Validation(format!(
                    "End date ({e}) cannot be before start date ({s})."
                )));
            }
        }

        let mut conditions: Vec<String> = Vec::new();
        let mut bind_values: Vec<Value> = Vec::new();

        if let Some(s) = start_date {
            bind_values.push(Value::Text(s));
            let idx = bind_values.len();
            conditions.push(format!("end_date >= ?{idx}"));
        }
        if let Some(e) = end_date {
            bind_values.push(Value::Text(e));
            let idx = bind_values.len();
            conditions.push(format!("start_date <= ?{idx}"));
        }
        if let Some(q) = normalize_optional_trimmed(filter.query) {
            bind_values.push(Value::Text(escape_like_pattern(&q.to_lowercase())));
            let idx = bind_values.len();
            conditions.push(format!(
                "(LOWER(title) LIKE ?{idx} ESCAPE '\\' OR LOWER(COALESCE(notes, '')) LIKE ?{idx} ESCAPE '\\')"
            ));
        }

        let mut sql = String::from(
            "SELECT id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at
             FROM calendar_events",
        );
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(CALENDAR_EVENTS_ORDER_BY);

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), map_calendar_event_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(VaultError::from)
    }

    pub fn create_calendar_event(
        &self,
        input: CreateCalendarEventInput,
    ) -> Result<CalendarEvent, VaultError> {
        let title = normalize_required_title(&input.title, "Calendar Event")?;
        let start_date_raw = input.start_date;
        let end_date_raw = normalize_optional_trimmed(input.end_date)
            .unwrap_or_else(|| start_date_raw.clone());
        let (start_date, end_date) = validate_date_span(&start_date_raw, &end_date_raw)?;
        let (start_time, end_time) =
            validate_optional_time_range(input.start_time, input.end_time)?;
        let color = validate_calendar_color(input.color)?;
        let notes = normalize_optional_trimmed(input.notes);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO calendar_events
                (id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                &id,
                &title,
                &start_date,
                &end_date,
                &start_time,
                &end_time,
                &color,
                &notes,
                &now,
                &now
            ],
        )?;

        self.get_calendar_event(&id)
    }

    pub fn update_calendar_event(
        &self,
        input: UpdateCalendarEventInput,
    ) -> Result<CalendarEvent, VaultError> {
        let existing = self.get_calendar_event(&input.id)?;

        let title = match input.title {
            Some(raw) => normalize_required_title(&raw, "Calendar Event")?,
            None => existing.title,
        };
        let start_date_raw = input.start_date.unwrap_or(existing.start_date);
        let end_date_raw = input.end_date.unwrap_or(existing.end_date);
        let (start_date, end_date) = validate_date_span(&start_date_raw, &end_date_raw)?;

        let next_start_time = if input.clear_start_time {
            None
        } else {
            match input.start_time {
                Some(raw) => normalize_optional_trimmed(Some(raw)),
                None => existing.start_time,
            }
        };
        let next_end_time = if input.clear_end_time {
            None
        } else {
            match input.end_time {
                Some(raw) => normalize_optional_trimmed(Some(raw)),
                None => existing.end_time,
            }
        };
        let (start_time, end_time) = validate_optional_time_range(next_start_time, next_end_time)?;

        let color = match input.color {
            Some(raw) => {
                if raw.trim().is_empty() {
                    return Err(VaultError::Validation(format!(
                        "Invalid Calendar Event color ''. Allowed colors: {}.",
                        CALENDAR_EVENT_COLORS.join(", ")
                    )));
                }
                validate_calendar_color(Some(raw))?
            }
            None => existing.color,
        };

        let notes = if input.clear_notes {
            None
        } else {
            match input.notes {
                Some(raw) => normalize_optional_trimmed(Some(raw)),
                None => existing.notes,
            }
        };

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE calendar_events
             SET title = ?1,
                 start_date = ?2,
                 end_date = ?3,
                 start_time = ?4,
                 end_time = ?5,
                 color = ?6,
                 notes = ?7,
                 updated_at = ?8
             WHERE id = ?9",
            params![
                &title,
                &start_date,
                &end_date,
                &start_time,
                &end_time,
                &color,
                &notes,
                &now,
                &input.id
            ],
        )?;

        self.get_calendar_event(&input.id)
    }

    pub fn delete_calendar_event(
        &mut self,
        input: DeleteCalendarEventInput,
    ) -> Result<(), VaultError> {
        let tx = self.conn.transaction()?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM calendar_events WHERE id = ?1",
                params![&input.id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(VaultError::NotFound(format!(
                "Calendar Event not found: {}",
                input.id
            )));
        }

        if input.delete_linked_todos {
            tx.execute(
                "DELETE FROM calendar_todos WHERE event_id = ?1",
                params![&input.id],
            )?;
        }

        tx.execute(
            "DELETE FROM calendar_events WHERE id = ?1",
            params![&input.id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn duplicate_calendar_event(&self, id: &str) -> Result<CalendarEvent, VaultError> {
        let source = self.get_calendar_event(id)?;
        let new_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO calendar_events
                (id, title, start_date, end_date, start_time, end_time, color, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                &new_id,
                &source.title,
                &source.start_date,
                &source.end_date,
                &source.start_time,
                &source.end_time,
                &source.color,
                &source.notes,
                &now,
                &now
            ],
        )?;

        self.get_calendar_event(&new_id)
    }

    pub fn get_calendar_todo(&self, id: &str) -> Result<CalendarTodo, VaultError> {
        self.conn
            .query_row(
                "SELECT id, title, notes, due_date, event_id, completed_at, sort_order, created_at, updated_at
                 FROM calendar_todos
                 WHERE id = ?1",
                params![id],
                map_calendar_todo_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Todo not found: {id}")))
    }

    pub fn list_calendar_todos(&self) -> Result<Vec<CalendarTodo>, VaultError> {
        let sql = format!(
            "SELECT id, title, notes, due_date, event_id, completed_at, sort_order, created_at, updated_at
             FROM calendar_todos
             {CALENDAR_TODOS_ORDER_BY}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_calendar_todo_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(VaultError::from)
    }

    pub fn list_calendar_todos_filtered(
        &self,
        filter: ListCalendarTodosFilter,
    ) -> Result<Vec<CalendarTodo>, VaultError> {
        let due_before = match normalize_optional_trimmed(filter.due_before) {
            Some(raw) => Some(validate_iso_date(&raw, "Due before")?),
            None => None,
        };
        let due_after = match normalize_optional_trimmed(filter.due_after) {
            Some(raw) => Some(validate_iso_date(&raw, "Due after")?),
            None => None,
        };
        if let (Some(after), Some(before)) = (due_after.as_deref(), due_before.as_deref()) {
            if before < after {
                return Err(VaultError::Validation(format!(
                    "Due before ({before}) cannot be earlier than due after ({after})."
                )));
            }
        }
        if filter.undated_only && (due_before.is_some() || due_after.is_some()) {
            return Err(VaultError::Validation(
                "Cannot combine undatedOnly with dueBefore or dueAfter.".to_string(),
            ));
        }

        let mut conditions: Vec<String> = Vec::new();
        let mut bind_values: Vec<Value> = Vec::new();

        if !filter.include_completed {
            conditions.push("completed_at IS NULL".to_string());
        }
        if let Some(event_id) = normalize_optional_trimmed(filter.event_id) {
            bind_values.push(Value::Text(event_id));
            let idx = bind_values.len();
            conditions.push(format!("event_id = ?{idx}"));
        }
        if filter.undated_only {
            conditions.push("due_date IS NULL".to_string());
        } else {
            if let Some(before) = due_before {
                bind_values.push(Value::Text(before));
                let idx = bind_values.len();
                conditions.push(format!("due_date IS NOT NULL AND due_date <= ?{idx}"));
            }
            if let Some(after) = due_after {
                bind_values.push(Value::Text(after));
                let idx = bind_values.len();
                conditions.push(format!("due_date IS NOT NULL AND due_date >= ?{idx}"));
            }
        }
        if let Some(q) = normalize_optional_trimmed(filter.query) {
            bind_values.push(Value::Text(escape_like_pattern(&q.to_lowercase())));
            let idx = bind_values.len();
            conditions.push(format!(
                "(LOWER(title) LIKE ?{idx} ESCAPE '\\' OR LOWER(COALESCE(notes, '')) LIKE ?{idx} ESCAPE '\\')"
            ));
        }

        let mut sql = String::from(
            "SELECT id, title, notes, due_date, event_id, completed_at, sort_order, created_at, updated_at
             FROM calendar_todos",
        );
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(CALENDAR_TODOS_ORDER_BY);

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values), map_calendar_todo_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(VaultError::from)
    }

    pub fn create_calendar_todo(
        &self,
        input: CreateCalendarTodoInput,
    ) -> Result<CalendarTodo, VaultError> {
        let title = normalize_required_title(&input.title, "Todo")?;
        let notes = normalize_optional_trimmed(input.notes);
        let due_date = match normalize_optional_trimmed(input.due_date) {
            Some(raw) => Some(validate_iso_date(&raw, "Due date")?),
            None => None,
        };
        let event_id = match normalize_optional_trimmed(input.event_id) {
            Some(eid) => {
                self.ensure_calendar_event_exists(&eid)?;
                Some(eid)
            }
            None => None,
        };

        let next_sort_order: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM calendar_todos",
            [],
            |row| row.get(0),
        )?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO calendar_todos
                (id, title, notes, due_date, event_id, completed_at, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8)",
            params![
                &id,
                &title,
                &notes,
                &due_date,
                &event_id,
                next_sort_order,
                &now,
                &now
            ],
        )?;

        self.get_calendar_todo(&id)
    }

    pub fn update_calendar_todo(
        &self,
        input: UpdateCalendarTodoInput,
    ) -> Result<CalendarTodo, VaultError> {
        let existing = self.get_calendar_todo(&input.id)?;

        let title = match input.title {
            Some(raw) => normalize_required_title(&raw, "Todo")?,
            None => existing.title,
        };

        let notes = if input.clear_notes {
            None
        } else {
            match input.notes {
                Some(raw) => normalize_optional_trimmed(Some(raw)),
                None => existing.notes,
            }
        };

        let due_date = if input.clear_due_date {
            None
        } else {
            match input.due_date {
                Some(raw) => match normalize_optional_trimmed(Some(raw)) {
                    Some(date_str) => Some(validate_iso_date(&date_str, "Due date")?),
                    None => None,
                },
                None => existing.due_date,
            }
        };

        let event_id = if input.clear_event_id {
            None
        } else {
            match input.event_id {
                Some(raw) => match normalize_optional_trimmed(Some(raw)) {
                    Some(eid) => {
                        self.ensure_calendar_event_exists(&eid)?;
                        Some(eid)
                    }
                    None => None,
                },
                None => existing.event_id,
            }
        };

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE calendar_todos
             SET title = ?1,
                 notes = ?2,
                 due_date = ?3,
                 event_id = ?4,
                 updated_at = ?5
             WHERE id = ?6",
            params![&title, &notes, &due_date, &event_id, &now, &input.id],
        )?;

        self.get_calendar_todo(&input.id)
    }

    pub fn set_calendar_todo_completed(
        &self,
        input: SetCalendarTodoCompletedInput,
    ) -> Result<CalendarTodo, VaultError> {
        let existing = self.get_calendar_todo(&input.id)?;
        let now = Utc::now().to_rfc3339();
        let completed_at = if input.completed {
            Some(existing.completed_at.unwrap_or_else(|| now.clone()))
        } else {
            None
        };

        self.conn.execute(
            "UPDATE calendar_todos
             SET completed_at = ?1,
                 updated_at = ?2
             WHERE id = ?3",
            params![&completed_at, &now, &input.id],
        )?;

        self.get_calendar_todo(&input.id)
    }

    pub fn reorder_calendar_todos(
        &mut self,
        input: ReorderCalendarTodosInput,
    ) -> Result<Vec<CalendarTodo>, VaultError> {
        if input.ordered_ids.is_empty() {
            return self.list_calendar_todos();
        }

        let mut seen = HashSet::with_capacity(input.ordered_ids.len());
        for id in &input.ordered_ids {
            if !seen.insert(id.as_str()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate Todo ID in reorder list: {id}"
                )));
            }
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        for (idx, id) in input.ordered_ids.iter().enumerate() {
            let changed = tx.execute(
                "UPDATE calendar_todos
                 SET sort_order = ?1,
                     updated_at = ?2
                 WHERE id = ?3",
                params![idx as i64, &now, id],
            )?;
            if changed == 0 {
                return Err(VaultError::NotFound(format!("Todo not found: {id}")));
            }
        }
        tx.commit()?;

        self.list_calendar_todos()
    }

    pub fn delete_calendar_todo(&self, id: &str) -> Result<(), VaultError> {
        let changed = self
            .conn
            .execute("DELETE FROM calendar_todos WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(VaultError::NotFound(format!("Todo not found: {id}")));
        }
        Ok(())
    }

    pub fn clear_completed_calendar_todos(&self) -> Result<usize, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM calendar_todos WHERE completed_at IS NOT NULL",
            [],
        )?;
        Ok(deleted)
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{Vault, VaultError, VAULT_ASSETS_DIRNAME, VAULT_DB_FILENAME};

    #[test]
    fn migration_8_creates_calendar_tables_on_fresh_and_v7_vaults_with_fk_enforcement() {
        let fresh_dir = TempDir::new().expect("temp dir");
        let fresh_vault = Vault::create(&fresh_dir.path().join("FreshCalendarVault"))
            .expect("create fresh vault");
        assert!(fresh_vault.migration_version().expect("version") >= 8);
        assert!(fresh_vault.foreign_keys_enabled().expect("fk enabled"));

        let legacy_dir = TempDir::new().expect("temp dir");
        let vault_root = legacy_dir.path().join("LegacyV7Vault");
        std::fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME)).expect("assets dir");
        let db_path = vault_root.join(VAULT_DB_FILENAME);

        {
            let conn = Connection::open(&db_path).expect("open raw v7");
            conn.pragma_update(None, "foreign_keys", "OFF")
                .expect("fk off");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql"))
                .expect("v1");
            conn.execute_batch(include_str!("migrations/0002_reusable_assets.sql"))
                .expect("v2");
            conn.execute_batch(include_str!("migrations/0003_asset_groups.sql"))
                .expect("v3");
            conn.execute_batch(include_str!("migrations/0004_office_asset_kind.sql"))
                .expect("v4");
            conn.execute_batch(include_str!("migrations/0005_weekly_timetable.sql"))
                .expect("v5");
            conn.execute_batch(include_str!("migrations/0006_print_profiles.sql"))
                .expect("v6");
            conn.execute_batch(include_str!("migrations/0007_prep_checklist.sql"))
                .expect("v7");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at)
                 VALUES (1, '2026-01-01T00:00:00Z'),
                        (2, '2026-01-02T00:00:00Z'),
                        (3, '2026-01-03T00:00:00Z'),
                        (4, '2026-01-04T00:00:00Z'),
                        (5, '2026-01-05T00:00:00Z'),
                        (6, '2026-01-06T00:00:00Z'),
                        (7, '2026-01-07T00:00:00Z')",
                [],
            )
            .expect("record v1..v7");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("fk on");
        }

        let upgraded = Vault::open(&vault_root).expect("upgrade v7 -> v8");
        assert!(upgraded.migration_version().expect("version") >= 8);
        assert!(upgraded.foreign_keys_enabled().expect("fk enabled"));

        let fk_err = upgraded.conn().execute(
            "INSERT INTO calendar_todos (id, title, event_id, sort_order, created_at, updated_at)
             VALUES ('todo-bad', 'Bad link', 'missing-event', 0, '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')",
            [],
        );
        assert!(fk_err.is_err(), "expected FK violation for missing event_id");

        drop(upgraded);
        let reopened = Vault::open(&vault_root).expect("reopen upgraded vault");
        assert!(reopened.migration_version().expect("version") >= 8);
        assert!(reopened.foreign_keys_enabled().expect("fk enabled"));
    }

    #[test]
    fn calendar_event_crud_defaults_validation_and_duplicate() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("EventVault")).expect("create vault");

        // Create single-day all-day event with default color and trimmed title/notes
        let created = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "  Christmas Performance  ".to_string(),
                start_date: "2026-12-18".to_string(),
                notes: Some("   ".to_string()),
                ..Default::default()
            })
            .expect("create event");

        assert_eq!(created.title, "Christmas Performance");
        assert_eq!(created.start_date, "2026-12-18");
        assert_eq!(created.end_date, "2026-12-18");
        assert_eq!(created.start_time, None);
        assert_eq!(created.end_time, None);
        assert_eq!(created.color, DEFAULT_CALENDAR_EVENT_COLOR);
        assert_eq!(created.notes, None);

        // Update to multi-day timed event with custom swatch and notes
        let updated = vault
            .update_calendar_event(UpdateCalendarEventInput {
                id: created.id.clone(),
                title: Some("Parent-Teacher Conferences".to_string()),
                start_date: Some("2026-12-09".to_string()),
                end_date: Some("2026-12-10".to_string()),
                start_time: Some("15:00".to_string()),
                end_time: Some("18:00".to_string()),
                color: Some("Amber".to_string()),
                notes: Some("  Room 204  ".to_string()),
                ..Default::default()
            })
            .expect("update event");

        assert_eq!(updated.title, "Parent-Teacher Conferences");
        assert_eq!(updated.start_date, "2026-12-09");
        assert_eq!(updated.end_date, "2026-12-10");
        assert_eq!(updated.start_time.as_deref(), Some("15:00"));
        assert_eq!(updated.end_time.as_deref(), Some("18:00"));
        assert_eq!(updated.color, "amber");
        assert_eq!(updated.notes.as_deref(), Some("Room 204"));

        // Attach a linked todo and duplicate event -> linked todos must NOT be duplicated
        vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Prepare sign-in sheet".to_string(),
                event_id: Some(updated.id.clone()),
                ..Default::default()
            })
            .expect("create linked todo");

        let copy = vault
            .duplicate_calendar_event(&updated.id)
            .expect("duplicate event");
        assert_ne!(copy.id, updated.id);
        assert_eq!(copy.title, updated.title);
        assert_eq!(copy.start_date, updated.start_date);
        assert_eq!(copy.end_date, updated.end_date);
        assert_eq!(copy.start_time, updated.start_time);
        assert_eq!(copy.end_time, updated.end_time);
        assert_eq!(copy.color, updated.color);
        assert_eq!(copy.notes, updated.notes);

        let copy_todos = vault
            .list_calendar_todos_filtered(ListCalendarTodosFilter {
                event_id: Some(copy.id.clone()),
                ..Default::default()
            })
            .expect("list copy todos");
        assert!(copy_todos.is_empty(), "duplicating event must not duplicate linked todos");

        // Clearing times & notes back to all-day
        let cleared = vault
            .update_calendar_event(UpdateCalendarEventInput {
                id: copy.id.clone(),
                clear_start_time: true,
                clear_end_time: true,
                clear_notes: true,
                ..Default::default()
            })
            .expect("clear times and notes");
        assert_eq!(cleared.start_time, None);
        assert_eq!(cleared.end_time, None);
        assert_eq!(cleared.notes, None);

        // Validation errors
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "   ".to_string(),
                start_date: "2026-12-18".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "Bad Date".to_string(),
                start_date: "2026-02-30".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "Unpadded Date".to_string(),
                start_date: "2026-12-5".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "Inverted Span".to_string(),
                start_date: "2026-12-18".to_string(),
                end_date: Some("2026-12-17".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "End Without Start".to_string(),
                start_date: "2026-12-18".to_string(),
                end_time: Some("16:00".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "End Before Start".to_string(),
                start_date: "2026-12-18".to_string(),
                start_time: Some("16:00".to_string()),
                end_time: Some("15:30".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "Invalid Time".to_string(),
                start_date: "2026-12-18".to_string(),
                start_time: Some("25:00".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_event(CreateCalendarEventInput {
                title: "Invalid Color".to_string(),
                start_date: "2026-12-18".to_string(),
                color: Some("magenta".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.update_calendar_event(UpdateCalendarEventInput {
                id: updated.id.clone(),
                clear_start_time: true,
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.duplicate_calendar_event("nonexistent-event"),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn calendar_event_overlap_query_sorts_deterministically_by_start_span_time_title() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("OverlapVault")).expect("create vault");

        // Outside November range
        vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "October Parade".to_string(),
                start_date: "2026-10-31".to_string(),
                ..Default::default()
            })
            .expect("oct");

        // Starts before December, ends inside December -> overlaps Dec 1..31
        let cross_month = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Winter Food Drive".to_string(),
                start_date: "2026-11-28".to_string(),
                end_date: Some("2026-12-04".to_string()),
                ..Default::default()
            })
            .expect("cross month");

        // Same start date 2026-12-08: multi-day span > single-day all-day > timed earlier > timed later
        let timed_late = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "B Choir Rehearsal".to_string(),
                start_date: "2026-12-08".to_string(),
                start_time: Some("14:00".to_string()),
                ..Default::default()
            })
            .expect("timed late");
        let timed_early_b = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Music Setup".to_string(),
                start_date: "2026-12-08".to_string(),
                start_time: Some("09:00".to_string()),
                ..Default::default()
            })
            .expect("timed early b");
        let timed_early_a = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Assembly".to_string(),
                start_date: "2026-12-08".to_string(),
                start_time: Some("09:00".to_string()),
                ..Default::default()
            })
            .expect("timed early a");
        let single_all_day = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Pajama Day".to_string(),
                start_date: "2026-12-08".to_string(),
                ..Default::default()
            })
            .expect("single all day");
        let multi_day = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Spirit Week".to_string(),
                start_date: "2026-12-08".to_string(),
                end_date: Some("2026-12-12".to_string()),
                color: Some("rose".to_string()),
                ..Default::default()
            })
            .expect("spirit week");

        // Outside December range (January)
        vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "New Term".to_string(),
                start_date: "2027-01-04".to_string(),
                ..Default::default()
            })
            .expect("jan");

        let december = vault
            .list_calendar_events_overlapping("2026-12-01", "2026-12-31")
            .expect("overlap december");
        let ordered_ids: Vec<&str> = december.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ordered_ids,
            vec![
                cross_month.id.as_str(),
                multi_day.id.as_str(),
                single_all_day.id.as_str(),
                timed_early_a.id.as_str(),
                timed_early_b.id.as_str(),
                timed_late.id.as_str(),
            ]
        );

        // Query filtering matches title or notes case-insensitively
        let searched = vault
            .list_calendar_events_filtered(CalendarRangeFilter {
                start_date: Some("2026-12-01".to_string()),
                end_date: Some("2026-12-31".to_string()),
                query: Some("spirit".to_string()),
            })
            .expect("filtered search");
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].id, multi_day.id);
    }

    #[test]
    fn calendar_todo_lifecycle_and_event_linking_invariants() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("TodoVault")).expect("create vault");

        let performance = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Christmas Performance".to_string(),
                start_date: "2026-12-18".to_string(),
                color: Some("amber".to_string()),
                ..Default::default()
            })
            .expect("create performance");

        // 1. Undated Todo linked to an event MUST remain undated (never auto-inherits event date)
        let tinsel = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "  Buy stage tinsel  ".to_string(),
                notes: Some("Gold + silver".to_string()),
                due_date: None,
                event_id: Some(performance.id.clone()),
            })
            .expect("create undated linked todo");
        assert_eq!(tinsel.title, "Buy stage tinsel");
        assert_eq!(tinsel.due_date, None);
        assert_eq!(tinsel.event_id.as_deref(), Some(performance.id.as_str()));
        assert_eq!(tinsel.completed_at, None);

        // 2. Dated Todo linked to an event keeps explicit dueDate untouched when event is rescheduled
        let costume_note = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Send costume note".to_string(),
                due_date: Some("2026-12-10".to_string()),
                event_id: Some(performance.id.clone()),
                ..Default::default()
            })
            .expect("create dated linked todo");
        assert_eq!(costume_note.due_date.as_deref(), Some("2026-12-10"));

        vault
            .update_calendar_event(UpdateCalendarEventInput {
                id: performance.id.clone(),
                start_date: Some("2026-12-20".to_string()),
                end_date: Some("2026-12-20".to_string()),
                ..Default::default()
            })
            .expect("reschedule performance");

        let costume_after_reschedule = vault
            .get_calendar_todo(&costume_note.id)
            .expect("refetch costume note");
        assert_eq!(
            costume_after_reschedule.due_date.as_deref(),
            Some("2026-12-10"),
            "rescheduling an event must never auto-shift linked Todo due dates"
        );
        let tinsel_after_reschedule = vault
            .get_calendar_todo(&tinsel.id)
            .expect("refetch tinsel");
        assert_eq!(tinsel_after_reschedule.due_date, None);

        // 3. Standalone undated Todo + reorder persistence
        let easel = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Fix broken easel".to_string(),
                ..Default::default()
            })
            .expect("create easel");

        let reordered = vault
            .reorder_calendar_todos(ReorderCalendarTodosInput {
                ordered_ids: vec![easel.id.clone(), tinsel.id.clone()],
            })
            .expect("reorder undated todos");
        let undated_ids: Vec<&str> = reordered
            .iter()
            .filter(|t| t.due_date.is_none() && t.completed_at.is_none())
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(undated_ids, vec![easel.id.as_str(), tinsel.id.as_str()]);

        // Duplicate or unknown IDs in reorder fail cleanly
        assert!(matches!(
            vault.reorder_calendar_todos(ReorderCalendarTodosInput {
                ordered_ids: vec![easel.id.clone(), easel.id.clone()],
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.reorder_calendar_todos(ReorderCalendarTodosInput {
                ordered_ids: vec!["missing-todo".to_string()],
            }),
            Err(VaultError::NotFound(_))
        ));

        // 4. Completion toggle + clear completed
        let done_easel = vault
            .set_calendar_todo_completed(SetCalendarTodoCompletedInput {
                id: easel.id.clone(),
                completed: true,
            })
            .expect("complete easel");
        assert!(done_easel.completed_at.is_some());

        let uncompleted_easel = vault
            .set_calendar_todo_completed(SetCalendarTodoCompletedInput {
                id: easel.id.clone(),
                completed: false,
            })
            .expect("uncomplete easel");
        assert_eq!(uncompleted_easel.completed_at, None);

        vault
            .set_calendar_todo_completed(SetCalendarTodoCompletedInput {
                id: easel.id.clone(),
                completed: true,
            })
            .expect("re-complete easel");
        let cleared_count = vault
            .clear_completed_calendar_todos()
            .expect("clear completed");
        assert_eq!(cleared_count, 1);
        assert!(matches!(
            vault.get_calendar_todo(&easel.id),
            Err(VaultError::NotFound(_))
        ));

        // 5. Deleting Calendar Event with delete_linked_todos: false unlinks todos cleanly
        vault
            .delete_calendar_event(DeleteCalendarEventInput {
                id: performance.id.clone(),
                delete_linked_todos: false,
            })
            .expect("delete event keeping todos");

        let unlinked_tinsel = vault
            .get_calendar_todo(&tinsel.id)
            .expect("tinsel preserved as standalone");
        assert_eq!(unlinked_tinsel.event_id, None);
        let unlinked_costume = vault
            .get_calendar_todo(&costume_note.id)
            .expect("costume note preserved as standalone");
        assert_eq!(unlinked_costume.event_id, None);
        assert_eq!(unlinked_costume.due_date.as_deref(), Some("2026-12-10"));

        // 6. Deleting Calendar Event with delete_linked_todos: true removes linked todos only
        let field_trip = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Zoo Field Trip".to_string(),
                start_date: "2026-12-15".to_string(),
                ..Default::default()
            })
            .expect("create field trip");
        let permission_slips = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Collect permission slips".to_string(),
                due_date: Some("2026-12-12".to_string()),
                event_id: Some(field_trip.id.clone()),
                ..Default::default()
            })
            .expect("create permission slips");

        vault
            .delete_calendar_event(DeleteCalendarEventInput {
                id: field_trip.id.clone(),
                delete_linked_todos: true,
            })
            .expect("delete event with linked todos");

        assert!(matches!(
            vault.get_calendar_todo(&permission_slips.id),
            Err(VaultError::NotFound(_))
        ));
        // Unrelated standalone todos survive
        assert!(vault.get_calendar_todo(&tinsel.id).is_ok());

        // 7. Validation & update clear flags
        assert!(matches!(
            vault.create_calendar_todo(CreateCalendarTodoInput {
                title: "   ".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_calendar_todo(CreateCalendarTodoInput {
                title: "Bad link".to_string(),
                event_id: Some("missing-event".to_string()),
                ..Default::default()
            }),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.create_calendar_todo(CreateCalendarTodoInput {
                title: "Bad due".to_string(),
                due_date: Some("2026-13-01".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        let cleared_due = vault
            .update_calendar_todo(UpdateCalendarTodoInput {
                id: costume_note.id.clone(),
                clear_due_date: true,
                notes: Some("Updated note".to_string()),
                ..Default::default()
            })
            .expect("clear due date");
        assert_eq!(cleared_due.due_date, None);
        assert_eq!(cleared_due.notes.as_deref(), Some("Updated note"));

        vault
            .delete_calendar_todo(&costume_note.id)
            .expect("delete todo");
        assert!(matches!(
            vault.delete_calendar_todo(&costume_note.id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn list_calendar_todos_filtered_supports_all_filter_dimensions() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("FilterTodoVault")).expect("create vault");

        let ev = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Science Fair".to_string(),
                start_date: "2026-12-18".to_string(),
                ..Default::default()
            })
            .expect("event");

        let early = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Order display boards".to_string(),
                due_date: Some("2026-12-05".to_string()),
                event_id: Some(ev.id.clone()),
                ..Default::default()
            })
            .expect("early");
        let late = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Print judging sheets".to_string(),
                due_date: Some("2026-12-16".to_string()),
                event_id: Some(ev.id.clone()),
                ..Default::default()
            })
            .expect("late");
        let undated = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Find extra extension cords".to_string(),
                notes: Some("Check storage closet".to_string()),
                ..Default::default()
            })
            .expect("undated");

        vault
            .set_calendar_todo_completed(SetCalendarTodoCompletedInput {
                id: early.id.clone(),
                completed: true,
            })
            .expect("complete early");

        let open_only = vault
            .list_calendar_todos_filtered(ListCalendarTodosFilter {
                include_completed: false,
                ..Default::default()
            })
            .expect("open only");
        assert_eq!(open_only.len(), 2);

        let for_event = vault
            .list_calendar_todos_filtered(ListCalendarTodosFilter {
                event_id: Some(ev.id.clone()),
                ..Default::default()
            })
            .expect("for event");
        assert_eq!(for_event.len(), 2);

        let undated_only = vault
            .list_calendar_todos_filtered(ListCalendarTodosFilter {
                undated_only: true,
                ..Default::default()
            })
            .expect("undated only");
        assert_eq!(undated_only.len(), 1);
        assert_eq!(undated_only[0].id, undated.id);

        let range = vault
            .list_calendar_todos_filtered(ListCalendarTodosFilter {
                due_after: Some("2026-12-10".to_string()),
                due_before: Some("2026-12-20".to_string()),
                ..Default::default()
            })
            .expect("due range");
        assert_eq!(range.len(), 1);
        assert_eq!(range[0].id, late.id);

        let query_notes = vault
            .list_calendar_todos_filtered(ListCalendarTodosFilter {
                query: Some("closet".to_string()),
                ..Default::default()
            })
            .expect("query notes");
        assert_eq!(query_notes.len(), 1);
        assert_eq!(query_notes[0].id, undated.id);

        // Combining undated_only with due_before or due_after must fail validation
        assert!(matches!(
            vault.list_calendar_todos_filtered(ListCalendarTodosFilter {
                undated_only: true,
                due_before: Some("2026-12-20".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.list_calendar_todos_filtered(ListCalendarTodosFilter {
                undated_only: true,
                due_after: Some("2026-12-01".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.list_calendar_todos_filtered(ListCalendarTodosFilter {
                undated_only: true,
                due_after: Some("2026-12-01".to_string()),
                due_before: Some("2026-12-20".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
    }
}
