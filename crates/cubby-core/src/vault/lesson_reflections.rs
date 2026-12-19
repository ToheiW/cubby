//! **Lesson Reflections**: dated post-teaching notes attached to a **Lesson** and optionally
//! linked to a **Class** (`ADR-0021`). Synced domain data (`lesson_reflections`, `ADR-0015`).
//!
//! Reflections are browsable on the **Lesson** and via planning surfaces only; they are
//! deliberately excluded from exported **Bundles** and top-level **Vault** search.

use std::collections::{BTreeSet, HashMap};
use std::str::FromStr;

use chrono::{DateTime, Local, NaiveDate, Utc};
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::classroom_roster::validate_iso_date;
use crate::vault::{Vault, VaultError};

/// Latest Lesson Reflections bundled with a **Lesson** for planning (`get_lesson`, `PlanningContextSnapshot`).
pub const DEFAULT_RECENT_LESSON_REFLECTIONS: usize = 2;
const MAX_RECENT_LESSON_REFLECTIONS: usize = 20;
const MAX_LIST_LESSON_REFLECTIONS: u32 = 500;

/// Fixed quick-signal chips on a **Lesson Reflection**. Declaration order is the canonical
/// storage order inside `signals_json`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum LessonReflectionSignal {
    WorkedWell,
    TooLong,
    TooHard,
    TooEasy,
    NeedsTweak,
}

impl LessonReflectionSignal {
    pub const ALL: [LessonReflectionSignal; 5] = [
        LessonReflectionSignal::WorkedWell,
        LessonReflectionSignal::TooLong,
        LessonReflectionSignal::TooHard,
        LessonReflectionSignal::TooEasy,
        LessonReflectionSignal::NeedsTweak,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            LessonReflectionSignal::WorkedWell => "worked_well",
            LessonReflectionSignal::TooLong => "too_long",
            LessonReflectionSignal::TooHard => "too_hard",
            LessonReflectionSignal::TooEasy => "too_easy",
            LessonReflectionSignal::NeedsTweak => "needs_tweak",
        }
    }
}

impl FromStr for LessonReflectionSignal {
    type Err = VaultError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        Self::ALL
            .into_iter()
            .find(|signal| signal.as_str() == trimmed)
            .ok_or_else(|| {
                VaultError::Validation(format!(
                    "Unknown Lesson Reflection signal '{trimmed}': expected one of worked_well, too_long, too_hard, too_easy, needs_tweak."
                ))
            })
    }
}

/// Deduplicates signals and returns them in canonical declaration order.
pub fn canonicalize_lesson_reflection_signals(
    signals: &[LessonReflectionSignal],
) -> Vec<LessonReflectionSignal> {
    signals
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// How a reflection's linked **Class** relates to the **Class** currently being planned for.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum LessonReflectionCohortRelation {
    ActiveClass,
    OtherActiveClass,
    ArchivedClass,
    Unlinked,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LessonReflection {
    pub id: String,
    pub lesson_id: String,
    pub class_id: Option<String>,
    pub taught_on: String,
    pub signals: Vec<LessonReflectionSignal>,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateLessonReflectionInput {
    pub lesson_id: String,
    /// Optional linked **Class**; `None` stores an unlinked reflection (callers such as MCP
    /// default this to the active **Class** before calling).
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub class_id: Option<String>,
    /// `YYYY-MM-DD`; defaults to today's local date.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub taught_on: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub signals: Vec<LessonReflectionSignal>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateLessonReflectionInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub class_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_class_id: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub taught_on: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub signals: Option<Vec<LessonReflectionSignal>>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ListLessonReflectionsFilter {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub lesson_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub class_id: Option<String>,
    /// Inclusive lower bound on `taught_on` (`YYYY-MM-DD`).
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub taught_on_from: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub limit: Option<u32>,
}

/// A planning-oriented view of one **Lesson Reflection** with relative age and cohort label.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LessonReflectionSummary {
    pub id: String,
    pub lesson_id: String,
    pub class_id: Option<String>,
    pub class_name: Option<String>,
    pub taught_on: String,
    pub relative_age: String,
    pub cohort_relation: LessonReflectionCohortRelation,
    pub signals: Vec<LessonReflectionSignal>,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LessonRecentReflectionsInput {
    pub lesson_id: String,
    /// The **Class** being planned for; defaults to the first active (non-archived) **Class**.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub active_class_id: Option<String>,
    /// Defaults to 2 (capped at 20).
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub limit: Option<u32>,
    /// Optional `YYYY-MM-DD` override for deterministic relative ages.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub as_of_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LessonRecentReflections {
    pub lesson_id: String,
    pub recent_reflections: Vec<LessonReflectionSummary>,
    pub total_reflection_count: i64,
}

// ---------------------------------------------------------------------------
// Shared helpers (also used by the planning insights engine)
// ---------------------------------------------------------------------------

/// Parses a stored RFC 3339 timestamp or `YYYY-MM-DD` date (midnight UTC) into an instant.
pub(crate) fn parse_planning_instant(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if let Ok(parsed) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(parsed.with_timezone(&Utc));
    }
    let date_part = trimmed.get(..10).unwrap_or(trimmed);
    NaiveDate::parse_from_str(date_part, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|naive| naive.and_utc())
}

/// Parses the calendar date part of a stored timestamp or date.
pub(crate) fn parse_planning_date(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    let date_part = trimmed.get(..10).unwrap_or(trimmed);
    NaiveDate::parse_from_str(date_part, "%Y-%m-%d").ok()
}

fn plural(count: i64, unit: &str) -> String {
    if count == 1 {
        format!("1 {unit} ago")
    } else {
        format!("{count} {unit}s ago")
    }
}

/// Human-friendly age of `date` relative to `today` (e.g. `"3 days ago"`, `"11 months ago"`).
pub fn format_relative_age(date: NaiveDate, today: NaiveDate) -> String {
    let days = (today - date).num_days();
    match days {
        d if d < -1 => format!("in {} days", -d),
        -1 => "tomorrow".to_string(),
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        2..=13 => plural(days, "day"),
        14..=59 => plural(days / 7, "week"),
        60..=364 => plural(days / 30, "month"),
        _ => plural(days / 365, "year"),
    }
}

pub(crate) fn resolve_as_of_date(as_of: Option<&str>) -> Result<NaiveDate, VaultError> {
    match as_of.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let iso = validate_iso_date("as_of_date", raw)?;
            NaiveDate::parse_from_str(&iso, "%Y-%m-%d")
                .map_err(|_| VaultError::Validation(format!("Invalid ISO date: '{raw}'.")))
        }
        None => Ok(Local::now().date_naive()),
    }
}

fn normalize_notes(raw: Option<String>) -> String {
    raw.map(|s| s.trim().to_string()).unwrap_or_default()
}

fn validate_reflection_content(
    signals: &[LessonReflectionSignal],
    notes: &str,
) -> Result<(), VaultError> {
    if signals.is_empty() && notes.trim().is_empty() {
        return Err(VaultError::Validation(
            "A Lesson Reflection needs at least one signal or a non-empty note.".to_string(),
        ));
    }
    Ok(())
}

fn encode_signals(signals: &[LessonReflectionSignal]) -> Result<String, VaultError> {
    let tokens: Vec<&str> = signals.iter().map(LessonReflectionSignal::as_str).collect();
    Ok(serde_json::to_string(&tokens)?)
}

/// Decodes stored `signals_json`, tolerating unknown tokens (e.g. from a newer peer) by skipping them.
fn decode_signals(raw: &str) -> Vec<LessonReflectionSignal> {
    let tokens: Vec<String> = serde_json::from_str(raw).unwrap_or_default();
    let parsed: Vec<LessonReflectionSignal> = tokens
        .iter()
        .filter_map(|token| LessonReflectionSignal::from_str(token).ok())
        .collect();
    canonicalize_lesson_reflection_signals(&parsed)
}

const REFLECTION_COLUMNS: &str =
    "id, lesson_id, class_id, taught_on, signals_json, notes, created_at, updated_at";

fn map_reflection_row(row: &Row<'_>) -> rusqlite::Result<LessonReflection> {
    let signals_json: String = row.get(4)?;
    Ok(LessonReflection {
        id: row.get(0)?,
        lesson_id: row.get(1)?,
        class_id: row.get(2)?,
        taught_on: row.get(3)?,
        signals: decode_signals(&signals_json),
        notes: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn ensure_lesson_exists(conn: &rusqlite::Connection, lesson_id: &str) -> Result<(), VaultError> {
    let exists = conn
        .query_row(
            "SELECT 1 FROM lessons WHERE id = ?1",
            params![lesson_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !exists {
        return Err(VaultError::NotFound(format!("Lesson not found: {lesson_id}")));
    }
    Ok(())
}

fn ensure_class_exists(conn: &rusqlite::Connection, class_id: &str) -> Result<(), VaultError> {
    let exists = conn
        .query_row(
            "SELECT 1 FROM classes WHERE id = ?1",
            params![class_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !exists {
        return Err(VaultError::NotFound(format!("Class not found: {class_id}")));
    }
    Ok(())
}

fn normalize_class_id(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub(crate) fn cohort_relation_for(
    class: Option<&(String, bool)>,
    class_id: Option<&str>,
    active_class_id: Option<&str>,
) -> LessonReflectionCohortRelation {
    match (class_id, class) {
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
    }
}

impl Vault {
    pub(crate) fn load_class_name_archived_map(
        &self,
    ) -> Result<HashMap<String, (String, bool)>, VaultError> {
        let mut stmt = self.conn.prepare("SELECT id, name, archived FROM classes")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (row.get::<_, String>(1)?, row.get::<_, i64>(2)? != 0),
            ))
        })?;
        rows.collect::<Result<HashMap<_, _>, _>>()
            .map_err(VaultError::from)
    }

    /// Resolves the target **Class** for planning: an explicit id (archived allowed) or the
    /// first active (non-archived) **Class** by name.
    pub(crate) fn resolve_planning_class_id(
        &self,
        requested: Option<&str>,
    ) -> Result<Option<String>, VaultError> {
        match requested.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => Ok(Some(self.get_class(id)?.id)),
            None => Ok(self.list_classes(false)?.into_iter().next().map(|c| c.id)),
        }
    }

    pub fn create_lesson_reflection(
        &mut self,
        input: CreateLessonReflectionInput,
    ) -> Result<LessonReflection, VaultError> {
        let lesson_id = input.lesson_id.trim().to_string();
        let class_id = normalize_class_id(input.class_id);
        let taught_on = match input.taught_on.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => validate_iso_date("taught_on", raw)?,
            None => Local::now().date_naive().format("%Y-%m-%d").to_string(),
        };
        let signals = canonicalize_lesson_reflection_signals(&input.signals);
        let notes = normalize_notes(input.notes);
        validate_reflection_content(&signals, &notes)?;
        let signals_json = encode_signals(&signals)?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_lesson_exists(&tx, &lesson_id)?;
        if let Some(ref cid) = class_id {
            ensure_class_exists(&tx, cid)?;
        }
        tx.execute(
            "INSERT INTO lesson_reflections (id, lesson_id, class_id, taught_on, signals_json, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![id, lesson_id, class_id, taught_on, signals_json, notes, now],
        )?;
        tx.commit()?;

        self.get_lesson_reflection(&id)
    }

    pub fn get_lesson_reflection(&self, reflection_id: &str) -> Result<LessonReflection, VaultError> {
        self.conn
            .query_row(
                &format!("SELECT {REFLECTION_COLUMNS} FROM lesson_reflections WHERE id = ?1"),
                params![reflection_id],
                map_reflection_row,
            )
            .optional()?
            .ok_or_else(|| {
                VaultError::NotFound(format!("Lesson Reflection not found: {reflection_id}"))
            })
    }

    pub fn update_lesson_reflection(
        &mut self,
        input: UpdateLessonReflectionInput,
    ) -> Result<LessonReflection, VaultError> {
        let existing = self.get_lesson_reflection(input.id.trim())?;
        let class_id = if input.clear_class_id {
            None
        } else {
            match normalize_class_id(input.class_id) {
                Some(cid) => Some(cid),
                None => existing.class_id.clone(),
            }
        };
        let taught_on = match input.taught_on.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => validate_iso_date("taught_on", raw)?,
            None => existing.taught_on.clone(),
        };
        let signals = match input.signals {
            Some(ref raw) => canonicalize_lesson_reflection_signals(raw),
            None => existing.signals.clone(),
        };
        let notes = match input.notes {
            Some(raw) => normalize_notes(Some(raw)),
            None => existing.notes.clone(),
        };
        validate_reflection_content(&signals, &notes)?;
        let signals_json = encode_signals(&signals)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(ref cid) = class_id {
            if existing.class_id.as_deref() != Some(cid.as_str()) {
                ensure_class_exists(&tx, cid)?;
            }
        }
        tx.execute(
            "UPDATE lesson_reflections
             SET class_id = ?2, taught_on = ?3, signals_json = ?4, notes = ?5, updated_at = ?6
             WHERE id = ?1",
            params![existing.id, class_id, taught_on, signals_json, notes, now],
        )?;
        tx.commit()?;

        self.get_lesson_reflection(&existing.id)
    }

    pub fn delete_lesson_reflection(&mut self, reflection_id: &str) -> Result<(), VaultError> {
        let existing = self.get_lesson_reflection(reflection_id.trim())?;
        self.conn.execute(
            "DELETE FROM lesson_reflections WHERE id = ?1",
            params![existing.id],
        )?;
        Ok(())
    }

    /// Lists reflections by **Lesson** and/or **Class**, newest first
    /// (`taught_on DESC, created_at DESC`).
    pub fn list_lesson_reflections(
        &self,
        filter: &ListLessonReflectionsFilter,
    ) -> Result<Vec<LessonReflection>, VaultError> {
        let lesson_id = normalize_class_id(filter.lesson_id.clone());
        let class_id = normalize_class_id(filter.class_id.clone());
        if lesson_id.is_none() && class_id.is_none() {
            return Err(VaultError::Validation(
                "Listing Lesson Reflections requires a lesson_id and/or class_id.".to_string(),
            ));
        }
        let mut sql = format!("SELECT {REFLECTION_COLUMNS} FROM lesson_reflections WHERE 1 = 1");
        let mut bound: Vec<Value> = Vec::new();
        if let Some(lid) = lesson_id {
            ensure_lesson_exists(&self.conn, &lid)?;
            sql.push_str(" AND lesson_id = ?");
            bound.push(Value::from(lid));
        }
        if let Some(cid) = class_id {
            ensure_class_exists(&self.conn, &cid)?;
            sql.push_str(" AND class_id = ?");
            bound.push(Value::from(cid));
        }
        if let Some(from) = filter
            .taught_on_from
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            sql.push_str(" AND taught_on >= ?");
            bound.push(Value::from(validate_iso_date("taught_on_from", from)?));
        }
        sql.push_str(" ORDER BY taught_on DESC, created_at DESC, id DESC");
        if let Some(limit) = filter.limit {
            let clamped = limit.clamp(1, MAX_LIST_LESSON_REFLECTIONS);
            sql.push_str(&format!(" LIMIT {clamped}"));
        }
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bound), map_reflection_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    /// Counts reflections per **Lesson** for cheap Vault snapshot badges.
    pub(crate) fn count_lesson_reflections_batch(
        &self,
        lesson_ids: &[&str],
    ) -> Result<HashMap<String, i64>, VaultError> {
        let mut counts = HashMap::new();
        for chunk in lesson_ids.chunks(500) {
            if chunk.is_empty() {
                continue;
            }
            let placeholders = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT lesson_id, COUNT(*) FROM lesson_reflections
                 WHERE lesson_id IN ({placeholders})
                 GROUP BY lesson_id"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(chunk.iter()), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (lesson_id, count) = row?;
                counts.insert(lesson_id, count);
            }
        }
        Ok(counts)
    }

    /// Latest reflections for one **Lesson** (default 2) plus the total count, annotated with
    /// relative age, linked **Class** name, and cohort relation to the planning **Class**.
    pub fn get_lesson_recent_reflections(
        &self,
        input: LessonRecentReflectionsInput,
    ) -> Result<LessonRecentReflections, VaultError> {
        let lesson_id = input.lesson_id.trim().to_string();
        ensure_lesson_exists(&self.conn, &lesson_id)?;
        let today = resolve_as_of_date(input.as_of_date.as_deref())?;
        let limit = input
            .limit
            .map(|l| (l as usize).clamp(1, MAX_RECENT_LESSON_REFLECTIONS))
            .unwrap_or(DEFAULT_RECENT_LESSON_REFLECTIONS);
        let active_class_id = match input
            .active_class_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(id) => Some(id.to_string()),
            None => self.resolve_planning_class_id(None)?,
        };

        let total_reflection_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM lesson_reflections WHERE lesson_id = ?1",
            params![lesson_id],
            |row| row.get(0),
        )?;
        let reflections = self.list_lesson_reflections(&ListLessonReflectionsFilter {
            lesson_id: Some(lesson_id.clone()),
            limit: Some(limit as u32),
            ..Default::default()
        })?;
        let classes = self.load_class_name_archived_map()?;
        let recent_reflections = reflections
            .into_iter()
            .map(|r| summarize_reflection(r, &classes, active_class_id.as_deref(), today))
            .collect();

        Ok(LessonRecentReflections {
            lesson_id,
            recent_reflections,
            total_reflection_count,
        })
    }
}

pub(crate) fn summarize_reflection(
    reflection: LessonReflection,
    classes: &HashMap<String, (String, bool)>,
    active_class_id: Option<&str>,
    today: NaiveDate,
) -> LessonReflectionSummary {
    let class = reflection
        .class_id
        .as_deref()
        .and_then(|cid| classes.get(cid));
    let cohort_relation =
        cohort_relation_for(class, reflection.class_id.as_deref(), active_class_id);
    let relative_age = parse_planning_date(&reflection.taught_on)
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

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{CreateClassInput, CreateLessonInput, UpdateClassInput};

    fn seed(vault: &mut Vault) -> (String, String) {
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Bug Hunt".to_string(),
                ..Default::default()
            })
            .expect("lesson");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        (lesson.summary.id, class.id)
    }

    #[test]
    fn signals_parse_dedupe_and_canonical_order() {
        use LessonReflectionSignal::*;
        assert_eq!(
            canonicalize_lesson_reflection_signals(&[NeedsTweak, WorkedWell, NeedsTweak, TooLong]),
            vec![WorkedWell, TooLong, NeedsTweak]
        );
        assert_eq!("too_easy".parse::<LessonReflectionSignal>().unwrap(), TooEasy);
        assert!(matches!(
            "boring".parse::<LessonReflectionSignal>(),
            Err(VaultError::Validation(_))
        ));
        let json = serde_json::to_string(&TooHard).unwrap();
        assert_eq!(json, "\"too_hard\"");
        assert!(serde_json::from_str::<LessonReflectionSignal>("\"nope\"").is_err());
        assert_eq!(decode_signals(r#"["needs_tweak","future_token","worked_well"]"#), vec![WorkedWell, NeedsTweak]);
    }

    #[test]
    fn relative_age_formatting() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let ago = |days: i64| format_relative_age(today - chrono::Duration::days(days), today);
        assert_eq!(ago(0), "today");
        assert_eq!(ago(1), "yesterday");
        assert_eq!(ago(3), "3 days ago");
        assert_eq!(ago(6), "6 days ago");
        assert_eq!(ago(14), "2 weeks ago");
        assert_eq!(ago(40), "5 weeks ago");
        assert_eq!(ago(65), "2 months ago");
        assert_eq!(ago(335), "11 months ago");
        assert_eq!(ago(365), "1 year ago");
        assert_eq!(ago(800), "2 years ago");
        assert_eq!(ago(-1), "tomorrow");
        assert_eq!(ago(-3), "in 3 days");
    }

    #[test]
    fn lesson_reflection_crud_validation_and_reopen() {
        use LessonReflectionSignal::*;
        let dir = TempDir::new().expect("temp dir");
        let root = dir.path().join("Vault");
        let mut vault = Vault::create(&root).expect("vault");
        let (lesson_id, class_id) = seed(&mut vault);

        // Empty: no signals and whitespace-only notes is rejected.
        assert!(matches!(
            vault.create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: lesson_id.clone(),
                notes: Some("   ".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        // Invalid dates rejected.
        for bad in ["2026-02-30", "2026/03/01", "yesterday", "2026-3-1"] {
            assert!(
                matches!(
                    vault.create_lesson_reflection(CreateLessonReflectionInput {
                        lesson_id: lesson_id.clone(),
                        taught_on: Some(bad.to_string()),
                        signals: vec![WorkedWell],
                        ..Default::default()
                    }),
                    Err(VaultError::Validation(_))
                ),
                "{bad} must be rejected"
            );
        }
        // Unknown parents rejected.
        assert!(matches!(
            vault.create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: "missing".to_string(),
                signals: vec![WorkedWell],
                ..Default::default()
            }),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: lesson_id.clone(),
                class_id: Some("missing".to_string()),
                signals: vec![WorkedWell],
                ..Default::default()
            }),
            Err(VaultError::NotFound(_))
        ));

        // Signals-only reflection defaults taught_on to today and canonicalizes signals.
        let signals_only = vault
            .create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: lesson_id.clone(),
                class_id: Some(class_id.clone()),
                signals: vec![NeedsTweak, TooLong, NeedsTweak],
                ..Default::default()
            })
            .expect("signals only");
        assert_eq!(signals_only.signals, vec![TooLong, NeedsTweak]);
        assert_eq!(
            signals_only.taught_on,
            Local::now().date_naive().format("%Y-%m-%d").to_string()
        );
        assert_eq!(signals_only.notes, "");
        let stored_json: String = vault
            .conn
            .query_row(
                "SELECT signals_json FROM lesson_reflections WHERE id = ?1",
                params![signals_only.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored_json, r#"["too_long","needs_tweak"]"#);

        // Notes-only reflection (unlinked) is valid and trimmed.
        let notes_only = vault
            .create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: lesson_id.clone(),
                taught_on: Some("2026-03-02".to_string()),
                notes: Some("  Shorter circle next time  ".to_string()),
                ..Default::default()
            })
            .expect("notes only");
        assert_eq!(notes_only.notes, "Shorter circle next time");
        assert_eq!(notes_only.class_id, None);

        // Update: clearing signals while notes stay is fine; clearing both is rejected.
        let updated = vault
            .update_lesson_reflection(UpdateLessonReflectionInput {
                id: notes_only.id.clone(),
                signals: Some(vec![TooEasy]),
                class_id: Some(class_id.clone()),
                ..Default::default()
            })
            .expect("update");
        assert_eq!(updated.signals, vec![TooEasy]);
        assert_eq!(updated.class_id.as_deref(), Some(class_id.as_str()));
        assert!(matches!(
            vault.update_lesson_reflection(UpdateLessonReflectionInput {
                id: notes_only.id.clone(),
                signals: Some(vec![]),
                notes: Some(" ".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        let unlinked = vault
            .update_lesson_reflection(UpdateLessonReflectionInput {
                id: notes_only.id.clone(),
                clear_class_id: true,
                ..Default::default()
            })
            .expect("clear class");
        assert_eq!(unlinked.class_id, None);

        // Listing requires a scope and orders newest-first.
        assert!(matches!(
            vault.list_lesson_reflections(&ListLessonReflectionsFilter::default()),
            Err(VaultError::Validation(_))
        ));
        let listed = vault
            .list_lesson_reflections(&ListLessonReflectionsFilter {
                lesson_id: Some(lesson_id.clone()),
                ..Default::default()
            })
            .expect("list");
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, signals_only.id);
        let by_class = vault
            .list_lesson_reflections(&ListLessonReflectionsFilter {
                class_id: Some(class_id.clone()),
                ..Default::default()
            })
            .expect("list by class");
        assert_eq!(by_class.len(), 1);

        // Reopen: data persists.
        drop(vault);
        let mut vault = Vault::open(&root).expect("reopen");
        assert_eq!(
            vault.get_lesson_reflection(&signals_only.id).expect("persisted").signals,
            vec![TooLong, NeedsTweak]
        );
        vault
            .delete_lesson_reflection(&signals_only.id)
            .expect("delete");
        assert!(matches!(
            vault.get_lesson_reflection(&signals_only.id),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.delete_lesson_reflection(&signals_only.id),
            Err(VaultError::NotFound(_))
        ));

        // Archiving the Class keeps reflections; deleting the Class cascades linked ones.
        let linked = vault
            .create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: lesson_id.clone(),
                class_id: Some(class_id.clone()),
                signals: vec![WorkedWell],
                ..Default::default()
            })
            .expect("linked");
        vault
            .update_class(UpdateClassInput {
                id: class_id.clone(),
                archived: Some(true),
                ..Default::default()
            })
            .expect("archive");
        assert!(vault.get_lesson_reflection(&linked.id).is_ok());
        vault.delete_class(&class_id).expect("delete class");
        assert!(matches!(
            vault.get_lesson_reflection(&linked.id),
            Err(VaultError::NotFound(_))
        ));
        assert!(vault.get_lesson_reflection(&notes_only.id).is_ok(), "unlinked survives");

        // Deleting the Lesson cascades the remaining reflections.
        vault.delete_lesson(&lesson_id).expect("delete lesson");
        let remaining: i64 = vault
            .conn
            .query_row("SELECT COUNT(*) FROM lesson_reflections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn reflections_are_excluded_from_command_palette_search() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");
        let (lesson_id, class_id) = seed(&mut vault);
        vault
            .create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id,
                class_id: Some(class_id),
                notes: Some("Zyzzyva puppets landed well".to_string()),
                ..Default::default()
            })
            .expect("reflection");
        let result = vault
            .search_command_palette(crate::vault::CommandPaletteSearchInput {
                query: "zyzzyva".to_string(),
                ..Default::default()
            })
            .expect("search");
        assert!(result.lessons.is_empty());
        assert!(result.observations.is_empty());
        let json = serde_json::to_string(&result).unwrap().to_lowercase();
        assert!(!json.contains("puppets"));
    }

    #[test]
    fn recent_reflections_annotate_relative_age_and_cohort_relation() {
        use LessonReflectionSignal::*;
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");
        let (lesson_id, active_id) = seed(&mut vault);
        let other = vault
            .create_class(CreateClassInput {
                name: "K3 Owls".to_string(),
                ..Default::default()
            })
            .expect("other");
        let archived = vault
            .create_class(CreateClassInput {
                name: "Alumni 2025".to_string(),
                ..Default::default()
            })
            .expect("archived");
        vault
            .update_class(UpdateClassInput {
                id: archived.id.clone(),
                archived: Some(true),
                ..Default::default()
            })
            .expect("archive");

        for (class_id, taught_on) in [
            (Some(archived.id.clone()), "2026-01-20"),
            (Some(other.id.clone()), "2026-12-01"),
            (Some(active_id.clone()), "2026-12-12"),
            (None, "2026-12-15"),
        ] {
            vault
                .create_lesson_reflection(CreateLessonReflectionInput {
                    lesson_id: lesson_id.clone(),
                    class_id,
                    taught_on: Some(taught_on.to_string()),
                    signals: vec![WorkedWell],
                    ..Default::default()
                })
                .expect("reflection");
        }

        let recent = vault
            .get_lesson_recent_reflections(LessonRecentReflectionsInput {
                lesson_id: lesson_id.clone(),
                as_of_date: Some("2026-12-18".to_string()),
                ..Default::default()
            })
            .expect("recent");
        assert_eq!(recent.total_reflection_count, 4);
        assert_eq!(recent.recent_reflections.len(), 2);
        assert_eq!(recent.recent_reflections[0].taught_on, "2026-12-15");
        assert_eq!(recent.recent_reflections[0].relative_age, "3 days ago");
        assert_eq!(
            recent.recent_reflections[0].cohort_relation,
            LessonReflectionCohortRelation::Unlinked
        );
        // Default active Class is the first non-archived Class by name ("K2 Bears").
        assert_eq!(
            recent.recent_reflections[1].cohort_relation,
            LessonReflectionCohortRelation::ActiveClass
        );
        assert_eq!(recent.recent_reflections[1].class_name.as_deref(), Some("K2 Bears"));
        assert_eq!(recent.recent_reflections[1].relative_age, "6 days ago");

        let all = vault
            .get_lesson_recent_reflections(LessonRecentReflectionsInput {
                lesson_id,
                active_class_id: Some(other.id.clone()),
                limit: Some(10),
                as_of_date: Some("2026-12-18".to_string()),
            })
            .expect("all");
        let relations: Vec<_> = all
            .recent_reflections
            .iter()
            .map(|r| (r.relative_age.as_str(), r.cohort_relation))
            .collect();
        assert_eq!(
            relations,
            vec![
                ("3 days ago", LessonReflectionCohortRelation::Unlinked),
                ("6 days ago", LessonReflectionCohortRelation::OtherActiveClass),
                ("2 weeks ago", LessonReflectionCohortRelation::ActiveClass),
                ("11 months ago", LessonReflectionCohortRelation::ArchivedClass),
            ]
        );
    }
}
