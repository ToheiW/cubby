use std::collections::HashMap;

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::quick_capture::{
    apply_autocomplete_completion, detect_autocomplete_trigger, dismiss_domain_token_as_plain_text,
    format_autocomplete_token, parse_quick_capture, replace_mention_token,
    utf16_offset_to_utf8_byte, utf8_byte_to_utf16_offset, AutocompleteTrigger,
    AutocompleteTriggerKind, QuickCaptureParseResult, QuickCaptureStudent,
};
use crate::vault::classroom_roster::{normalize_optional_text, validate_iso_date, Student};
use crate::vault::fieldnotes::domains::{dedupe_ids, validate_domain_ids_exist, LearningDomain};
use crate::vault::fieldnotes::reports::{ListMonthlyReportsFilter, MonthlyReport};
use crate::vault::lessons::escape_like_pattern;
use crate::vault::{Vault, VaultError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub context_text: Option<String>,
    pub observed_at: String,
    pub student_ids: Vec<String>,
    pub domain_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateObservationInput {
    pub class_id: String,
    pub raw_text: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub student_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub domain_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_quote: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_milestone: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub starred: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub context_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateObservationInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub raw_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub student_ids: Option<Vec<String>>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub domain_ids: Option<Vec<String>>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_quote: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_milestone: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub starred: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub context_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_context_text: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ListObservationsFilter {
    pub class_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub student_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub whole_class_only: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub domain_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub date_from: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub date_to: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub quotes_only: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub milestones_only: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub starred_only: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub search_query: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentCoverageEntry {
    pub student_id: String,
    pub short_name: String,
    pub full_name: String,
    pub active: bool,
    pub observation_count: usize,
    pub target: usize,
    pub below_target: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClassCoverageRadar {
    pub class_id: String,
    pub target: usize,
    pub date_from: String,
    pub date_to: String,
    pub students: Vec<StudentCoverageEntry>,
    pub whole_class_observation_count: usize,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CoverageRadarWindow {
    #[default]
    #[serde(rename = "since_last_report")]
    SinceLastReport,
    #[serde(rename = "last_30_days")]
    Last30Days,
    #[serde(rename = "last_14_days")]
    Last14Days,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct OpenCoverageRadarInput {
    pub class_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub window: CoverageRadarWindow,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub include_inactive: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub as_of_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct OpenStudentCoverageEntry {
    pub student_id: String,
    pub short_name: String,
    pub full_name: String,
    pub avatar_color: String,
    pub avatar_relative_path: Option<String>,
    pub active: bool,
    pub observation_count: usize,
    pub quote_count: usize,
    pub target: usize,
    pub below_target: bool,
    pub window_start: String,
    pub window_end: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct OpenClassCoverageRadar {
    pub class_id: String,
    pub window: CoverageRadarWindow,
    pub target: usize,
    pub as_of_date: String,
    pub students: Vec<OpenStudentCoverageEntry>,
    pub whole_class_observation_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentPeekInput {
    pub student_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub window: CoverageRadarWindow,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub as_of_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentPeekQuote {
    pub observation: Observation,
    pub used_in_report_id: Option<String>,
    pub used_in_period_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentPeekDetail {
    pub student: Student,
    pub target: usize,
    pub window: CoverageRadarWindow,
    pub window_start: String,
    pub window_end: String,
    pub window_observation_count: usize,
    pub window_quote_count: usize,
    pub quotes: Vec<StudentPeekQuote>,
    pub recent_observations: Vec<Observation>,
    pub latest_report: Option<MonthlyReport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureAnalyzeInput {
    pub class_id: String,
    pub raw_text: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub cursor_utf16: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureAutocompleteSuggestion {
    pub kind: AutocompleteTriggerKind,
    pub id: String,
    pub label: String,
    pub secondary_label: Option<String>,
    pub color: String,
    pub completion_value: String,
    pub inserted_text: String,
    pub inserted_cursor_utf16: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureDisambiguationOption {
    pub student_id: String,
    pub short_name: String,
    pub full_name: String,
    pub resolved_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureAmbiguousItem {
    pub raw_token: String,
    pub query: String,
    pub candidates: Vec<QuickCaptureDisambiguationOption>,
    pub plain_text_resolved_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureUnmatchedMentionItem {
    pub raw_token: String,
    pub query: String,
    pub plain_text_resolved_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureUnknownDomainItem {
    pub name: String,
    pub plain_text_resolved_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureAnalysis {
    pub parse: QuickCaptureParseResult,
    pub resolved_domain_ids: Vec<String>,
    pub resolved_domains: Vec<LearningDomain>,
    pub ambiguous_items: Vec<QuickCaptureAmbiguousItem>,
    pub unmatched_mentions: Vec<QuickCaptureUnmatchedMentionItem>,
    pub unknown_domains: Vec<QuickCaptureUnknownDomainItem>,
    pub autocomplete_trigger: Option<AutocompleteTrigger>,
    pub autocomplete_suggestions: Vec<QuickCaptureAutocompleteSuggestion>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum UnsortedNoteSource {
    #[default]
    QuickCapture,
    ManualPaste,
    Mcp,
}

impl UnsortedNoteSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::QuickCapture => "quick_capture",
            Self::ManualPaste => "manual_paste",
            Self::Mcp => "mcp",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, VaultError> {
        match value {
            "quick_capture" => Ok(Self::QuickCapture),
            "manual_paste" => Ok(Self::ManualPaste),
            "mcp" => Ok(Self::Mcp),
            other => Err(VaultError::Validation(format!(
                "Invalid unsorted note source: '{other}'."
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UnsortedNote {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub source: UnsortedNoteSource,
    pub captured_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateUnsortedNoteInput {
    pub class_id: String,
    pub raw_text: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub source: UnsortedNoteSource,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub captured_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateUnsortedNoteInput {
    pub id: String,
    pub raw_text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TriageObservationDraft {
    pub raw_text: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub student_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub domain_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_quote: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_milestone: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub starred: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub context_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureInput {
    pub class_id: String,
    pub raw_text: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub source: UnsortedNoteSource,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_quote: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub is_milestone: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub starred: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub context_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum QuickCaptureOutcome {
    CreatedObservation {
        observation: Observation,
        parse: QuickCaptureParseResult,
        unmatched_domain_names: Vec<String>,
    },
    CreatedUnsortedNote {
        unsorted_note: UnsortedNote,
        parse: QuickCaptureParseResult,
        unmatched_domain_names: Vec<String>,
    },
}

/// Resolves the shortest unambiguous `@Student` mention label for a student against the
/// class roster by verifying via `parse_quick_capture` that `@short_name` resolves uniquely
/// to `student_id`; falls back to `full_name` when `short_name` collides with another
/// student's short name, full name, or alias.
pub fn resolve_unambiguous_student_mention_label(
    student_id: &str,
    short_name: &str,
    full_name: &str,
    qc_students: &[QuickCaptureStudent],
) -> String {
    let short_trimmed = short_name.trim();
    if !short_trimmed.is_empty() {
        let candidate_token =
            format_autocomplete_token(AutocompleteTriggerKind::Student, short_trimmed);
        let probe = parse_quick_capture(&candidate_token, qc_students);
        if probe.ambiguous_mentions.is_empty()
            && probe.unmatched_mentions.is_empty()
            && probe.student_ids.len() == 1
            && probe.student_ids[0] == student_id
        {
            return short_trimmed.to_string();
        }
    }
    full_name.trim().to_string()
}

pub(super) fn validate_timestamp_or_date(
    label: &str,
    value: &str,
) -> Result<String, VaultError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(format!("{label} cannot be empty.")));
    }
    if DateTime::parse_from_rfc3339(trimmed).is_ok() {
        return Ok(trimmed.to_string());
    }
    if let Ok(parsed) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        if parsed.format("%Y-%m-%d").to_string() == trimmed {
            return Ok(trimmed.to_string());
        }
    }
    Err(VaultError::Validation(format!(
        "{label} must be a canonical ISO date (YYYY-MM-DD) or RFC 3339 timestamp, got '{trimmed}'."
    )))
}

fn validate_students_belong_to_class(
    conn: &rusqlite::Connection,
    class_id: &str,
    student_ids: &[String],
) -> Result<(), VaultError> {
    for student_id in student_ids {
        let student_class: Option<String> = conn
            .query_row(
                "SELECT class_id FROM students WHERE id = ?1",
                params![student_id],
                |row| row.get(0),
            )
            .optional()?;
        match student_class {
            None => {
                return Err(VaultError::NotFound(format!(
                    "Student not found: {student_id}"
                )));
            }
            Some(ref cid) if cid != class_id => {
                return Err(VaultError::Validation(format!(
                    "Student '{student_id}' does not belong to class '{class_id}'."
                )));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

pub(super) fn load_observation_by_id(
    conn: &rusqlite::Connection,
    observation_id: &str,
) -> Result<Observation, VaultError> {
    let base = conn
        .query_row(
            "SELECT id, class_id, raw_text, is_quote, is_milestone, starred, context_text,
                    observed_at, created_at, updated_at
             FROM observations
             WHERE id = ?1",
            params![observation_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)? != 0,
                    row.get::<_, i64>(4)? != 0,
                    row.get::<_, i64>(5)? != 0,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, String>(9)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| VaultError::NotFound(format!("Observation not found: {observation_id}")))?;

    let student_ids = {
        let mut stmt = conn.prepare(
            "SELECT os.student_id
             FROM observation_students os
             INNER JOIN students s ON s.id = os.student_id
             WHERE os.observation_id = ?1
             ORDER BY s.short_name COLLATE NOCASE ASC, s.id ASC",
        )?;
        let rows = stmt.query_map(params![observation_id], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    let domain_ids = {
        let mut stmt = conn.prepare(
            "SELECT od.domain_id
             FROM observation_domains od
             INNER JOIN learning_domains ld ON ld.id = od.domain_id
             WHERE od.observation_id = ?1
             ORDER BY ld.name COLLATE NOCASE ASC, ld.id ASC",
        )?;
        let rows = stmt.query_map(params![observation_id], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    Ok(Observation {
        id: base.0,
        class_id: base.1,
        raw_text: base.2,
        is_quote: base.3,
        is_milestone: base.4,
        starred: base.5,
        context_text: base.6,
        observed_at: base.7,
        student_ids,
        domain_ids,
        created_at: base.8,
        updated_at: base.9,
    })
}

fn insert_observation_in_tx(
    tx: &rusqlite::Transaction<'_>,
    class_id: &str,
    raw_text: &str,
    student_ids: &[String],
    domain_ids: &[String],
    is_quote: bool,
    is_milestone: bool,
    starred: bool,
    context_text: Option<String>,
    observed_at: Option<String>,
    now: &str,
) -> Result<String, VaultError> {
    let trimmed_text = raw_text.trim();
    if trimmed_text.is_empty() {
        return Err(VaultError::Validation(
            "Observation text cannot be empty.".to_string(),
        ));
    }
    let student_ids = dedupe_ids(student_ids);
    let domain_ids = dedupe_ids(domain_ids);
    validate_students_belong_to_class(tx, class_id, &student_ids)?;
    validate_domain_ids_exist(tx, &domain_ids)?;

    let observed_at = match normalize_optional_text(observed_at) {
        Some(ts) => validate_timestamp_or_date("observed_at", &ts)?,
        None => Local::now().to_rfc3339(),
    };
    let context_text = normalize_optional_text(context_text);
    let id = Uuid::new_v4().to_string();

    tx.execute(
        "INSERT INTO observations (
            id, class_id, raw_text, is_quote, is_milestone, starred,
            context_text, observed_at, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            class_id,
            trimmed_text,
            if is_quote { 1 } else { 0 },
            if is_milestone { 1 } else { 0 },
            if starred { 1 } else { 0 },
            context_text,
            observed_at,
            now,
            now
        ],
    )?;

    for student_id in &student_ids {
        tx.execute(
            "INSERT INTO observation_students (observation_id, student_id) VALUES (?1, ?2)",
            params![id, student_id],
        )?;
    }
    for domain_id in &domain_ids {
        tx.execute(
            "INSERT INTO observation_domains (observation_id, domain_id) VALUES (?1, ?2)",
            params![id, domain_id],
        )?;
    }

    Ok(id)
}

fn map_unsorted_note_row(row: &Row<'_>) -> Result<UnsortedNote, VaultError> {
    let source_str: String = row.get(3)?;
    let source = UnsortedNoteSource::from_db(&source_str)?;
    Ok(UnsortedNote {
        id: row.get(0)?,
        class_id: row.get(1)?,
        raw_text: row.get(2)?,
        source,
        captured_at: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

impl Vault {
    // ========================================================================
    // Observations
    // ========================================================================

    pub fn create_observation(
        &mut self,
        input: CreateObservationInput,
    ) -> Result<Observation, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = insert_observation_in_tx(
            &tx,
            &input.class_id,
            &input.raw_text,
            &input.student_ids,
            &input.domain_ids,
            input.is_quote,
            input.is_milestone,
            input.starred,
            input.context_text,
            input.observed_at,
            &now,
        )?;
        tx.commit()?;
        load_observation_by_id(&self.conn, &id)
    }

    pub fn get_observation(&self, observation_id: &str) -> Result<Observation, VaultError> {
        load_observation_by_id(&self.conn, observation_id)
    }

    pub fn list_observations(
        &self,
        filter: &ListObservationsFilter,
    ) -> Result<Vec<Observation>, VaultError> {
        let _ = self.get_class(&filter.class_id)?;

        let mut sql = String::from("SELECT o.id FROM observations o WHERE o.class_id = ?");
        let mut bound: Vec<Value> = vec![Value::from(filter.class_id.clone())];

        if filter.whole_class_only {
            sql.push_str(
                " AND NOT EXISTS (SELECT 1 FROM observation_students os WHERE os.observation_id = o.id)",
            );
        } else if let Some(ref student_id) = filter.student_id {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM observation_students os WHERE os.observation_id = o.id AND os.student_id = ?)",
            );
            bound.push(Value::from(student_id.clone()));
        }

        if let Some(ref domain_id) = filter.domain_id {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM observation_domains od WHERE od.observation_id = o.id AND od.domain_id = ?)",
            );
            bound.push(Value::from(domain_id.clone()));
        }

        let date_from = match &filter.date_from {
            Some(raw) if !raw.trim().is_empty() => Some(validate_iso_date("date_from", raw)?),
            _ => None,
        };
        let date_to = match &filter.date_to {
            Some(raw) if !raw.trim().is_empty() => Some(validate_iso_date("date_to", raw)?),
            _ => None,
        };
        if let (Some(ref from), Some(ref to)) = (&date_from, &date_to) {
            if to < from {
                return Err(VaultError::Validation(format!(
                    "date_to ({to}) cannot be earlier than date_from ({from})."
                )));
            }
        }
        if let Some(from) = date_from {
            sql.push_str(" AND substr(o.observed_at, 1, 10) >= ?");
            bound.push(Value::from(from));
        }
        if let Some(to) = date_to {
            sql.push_str(" AND substr(o.observed_at, 1, 10) <= ?");
            bound.push(Value::from(to));
        }

        if filter.quotes_only {
            sql.push_str(" AND o.is_quote = 1");
        }
        if filter.milestones_only {
            sql.push_str(" AND o.is_milestone = 1");
        }
        if filter.starred_only {
            sql.push_str(" AND o.starred = 1");
        }
        if let Some(ref query) = filter.search_query {
            let trimmed = query.trim();
            if !trimmed.is_empty() {
                let pattern = format!("%{}%", escape_like_pattern(trimmed));
                sql.push_str(
                    " AND (o.raw_text LIKE ? ESCAPE '\\' OR COALESCE(o.context_text, '') LIKE ? ESCAPE '\\')",
                );
                bound.push(Value::from(pattern.clone()));
                bound.push(Value::from(pattern));
            }
        }

        sql.push_str(" ORDER BY o.observed_at DESC, o.created_at DESC, o.id DESC");

        let mut stmt = self.conn.prepare(&sql)?;
        let ids = stmt
            .query_map(params_from_iter(bound), |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;

        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            results.push(load_observation_by_id(&self.conn, &id)?);
        }
        Ok(results)
    }

    pub fn update_observation(
        &mut self,
        input: UpdateObservationInput,
    ) -> Result<Observation, VaultError> {
        let existing = self.get_observation(&input.id)?;
        let raw_text = match input.raw_text {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err(VaultError::Validation(
                        "Observation text cannot be empty.".to_string(),
                    ));
                }
                trimmed.to_string()
            }
            None => existing.raw_text,
        };
        let is_quote = input.is_quote.unwrap_or(existing.is_quote);
        let is_milestone = input.is_milestone.unwrap_or(existing.is_milestone);
        let starred = input.starred.unwrap_or(existing.starred);
        let context_text = if input.clear_context_text {
            None
        } else if input.context_text.is_some() {
            normalize_optional_text(input.context_text)
        } else {
            existing.context_text
        };
        let observed_at = match input.observed_at {
            Some(raw) => validate_timestamp_or_date("observed_at", &raw)?,
            None => existing.observed_at,
        };
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        if let Some(ref new_students) = input.student_ids {
            let deduped = dedupe_ids(new_students);
            validate_students_belong_to_class(&tx, &existing.class_id, &deduped)?;
            tx.execute(
                "DELETE FROM observation_students WHERE observation_id = ?1",
                params![existing.id],
            )?;
            for student_id in &deduped {
                tx.execute(
                    "INSERT INTO observation_students (observation_id, student_id) VALUES (?1, ?2)",
                    params![existing.id, student_id],
                )?;
            }
        }

        if let Some(ref new_domains) = input.domain_ids {
            let deduped = dedupe_ids(new_domains);
            validate_domain_ids_exist(&tx, &deduped)?;
            tx.execute(
                "DELETE FROM observation_domains WHERE observation_id = ?1",
                params![existing.id],
            )?;
            for domain_id in &deduped {
                tx.execute(
                    "INSERT INTO observation_domains (observation_id, domain_id) VALUES (?1, ?2)",
                    params![existing.id, domain_id],
                )?;
            }
        }

        tx.execute(
            "UPDATE observations
             SET raw_text = ?2, is_quote = ?3, is_milestone = ?4, starred = ?5,
                 context_text = ?6, observed_at = ?7, updated_at = ?8
             WHERE id = ?1",
            params![
                existing.id,
                raw_text,
                if is_quote { 1 } else { 0 },
                if is_milestone { 1 } else { 0 },
                if starred { 1 } else { 0 },
                context_text,
                observed_at,
                now
            ],
        )?;
        tx.commit()?;

        load_observation_by_id(&self.conn, &existing.id)
    }

    pub fn delete_observation(&mut self, observation_id: &str) -> Result<(), VaultError> {
        let _ = self.get_observation(observation_id)?;
        self.conn.execute(
            "DELETE FROM observations WHERE id = ?1",
            params![observation_id],
        )?;
        Ok(())
    }

    // ========================================================================
    // Coverage Radar
    // ========================================================================

    /// Computes per-student observation counts against the class's `coverage_radar_target`
    /// over an inclusive `(date_from, date_to)` ISO date window (`YYYY-MM-DD`).
    pub fn get_class_coverage_radar(
        &self,
        class_id: &str,
        date_from: &str,
        date_to: &str,
        include_inactive: bool,
    ) -> Result<ClassCoverageRadar, VaultError> {
        let class = self.get_class(class_id)?;
        let from = validate_iso_date("date_from", date_from)?;
        let to = validate_iso_date("date_to", date_to)?;
        if to < from {
            return Err(VaultError::Validation(format!(
                "date_to ({to}) cannot be earlier than date_from ({from})."
            )));
        }
        let target = class.coverage_radar_target.max(1) as usize;
        let students = self.list_students(class_id, include_inactive)?;

        let mut counts_by_student: HashMap<String, usize> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT os.student_id, COUNT(DISTINCT o.id)
                 FROM observations o
                 INNER JOIN observation_students os ON os.observation_id = o.id
                 WHERE o.class_id = ?1
                   AND substr(o.observed_at, 1, 10) >= ?2
                   AND substr(o.observed_at, 1, 10) <= ?3
                 GROUP BY os.student_id",
            )?;
            let rows = stmt.query_map(params![class_id, from, to], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as usize))
            })?;
            for row in rows {
                let (sid, count) = row?;
                counts_by_student.insert(sid, count);
            }
        }

        let whole_class_observation_count: usize = self.conn.query_row(
            "SELECT COUNT(*)
             FROM observations o
             WHERE o.class_id = ?1
               AND substr(o.observed_at, 1, 10) >= ?2
               AND substr(o.observed_at, 1, 10) <= ?3
               AND NOT EXISTS (SELECT 1 FROM observation_students os WHERE os.observation_id = o.id)",
            params![class_id, from, to],
            |row| Ok(row.get::<_, i64>(0)? as usize),
        )?;

        let entries = students
            .into_iter()
            .map(|student| {
                let count = counts_by_student.get(&student.id).copied().unwrap_or(0);
                StudentCoverageEntry {
                    student_id: student.id,
                    short_name: student.short_name,
                    full_name: student.full_name,
                    active: student.active,
                    observation_count: count,
                    target,
                    below_target: count < target,
                }
            })
            .collect();

        Ok(ClassCoverageRadar {
            class_id: class.id,
            target,
            date_from: from,
            date_to: to,
            students: entries,
            whole_class_observation_count,
        })
    }

    // ========================================================================
    // Unsorted Notes & Quick Capture Wiring
    // ========================================================================

    /// Parses a quick-capture string against the class's roster using `cubby_core::quick_capture`.
    pub fn parse_quick_capture_for_class(
        &self,
        class_id: &str,
        raw_text: &str,
    ) -> Result<QuickCaptureParseResult, VaultError> {
        let students: Vec<QuickCaptureStudent> = self
            .list_students(class_id, true)?
            .into_iter()
            .map(|s| s.to_quick_capture_student())
            .collect();
        Ok(parse_quick_capture(raw_text, &students))
    }

    /// Captures a quick note for a class using `cubby_core::quick_capture`:
    /// - If at least one active student matched cleanly with zero ambiguous or unmatched `@mentions`,
    ///   creates an **Observation** directly with the cleaned prose body, matched students, and
    ///   case-insensitively resolved **Learning Domains**.
    /// - Otherwise (unattributed, ambiguous, or unmatched `@mention`), stores it as an
    ///   **Unsorted Note** for later triage without silently misattributing.
    pub fn capture_quick_note(
        &mut self,
        input: QuickCaptureInput,
    ) -> Result<QuickCaptureOutcome, VaultError> {
        let trimmed = input.raw_text.trim();
        if trimmed.is_empty() {
            return Err(VaultError::Validation(
                "Quick-capture note cannot be empty.".to_string(),
            ));
        }

        let parse = self.parse_quick_capture_for_class(&input.class_id, &input.raw_text)?;
        let domains = self.list_learning_domains()?;
        let domain_by_lower: HashMap<String, String> = domains
            .into_iter()
            .map(|d| (d.name.trim().to_lowercase(), d.id))
            .collect();

        let mut resolved_domain_ids = Vec::new();
        let mut unmatched_domain_names = Vec::new();
        for name in &parse.domain_names {
            if let Some(id) = domain_by_lower.get(&name.trim().to_lowercase()) {
                if !resolved_domain_ids.contains(id) {
                    resolved_domain_ids.push(id.clone());
                }
            } else {
                unmatched_domain_names.push(name.clone());
            }
        }

        let cleanly_attributed = !parse.student_ids.is_empty()
            && parse.ambiguous_mentions.is_empty()
            && parse.unmatched_mentions.is_empty();

        if cleanly_attributed {
            let body = if parse.body.trim().is_empty() {
                trimmed.to_string()
            } else {
                parse.body.clone()
            };
            let observation = self.create_observation(CreateObservationInput {
                class_id: input.class_id,
                raw_text: body,
                student_ids: parse.student_ids.clone(),
                domain_ids: resolved_domain_ids,
                is_quote: input.is_quote,
                is_milestone: input.is_milestone,
                starred: input.starred,
                context_text: input.context_text,
                observed_at: input.observed_at,
            })?;
            Ok(QuickCaptureOutcome::CreatedObservation {
                observation,
                parse,
                unmatched_domain_names,
            })
        } else {
            let unsorted_note = self.create_unsorted_note(CreateUnsortedNoteInput {
                class_id: input.class_id,
                raw_text: input.raw_text,
                source: input.source,
                captured_at: input.observed_at,
            })?;
            Ok(QuickCaptureOutcome::CreatedUnsortedNote {
                unsorted_note,
                parse,
                unmatched_domain_names,
            })
        }
    }

    pub fn create_unsorted_note(
        &mut self,
        input: CreateUnsortedNoteInput,
    ) -> Result<UnsortedNote, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let trimmed = input.raw_text.trim();
        if trimmed.is_empty() {
            return Err(VaultError::Validation(
                "Unsorted note text cannot be empty.".to_string(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let captured_at = match normalize_optional_text(input.captured_at) {
            Some(ts) => validate_timestamp_or_date("captured_at", &ts)?,
            None => Local::now().to_rfc3339(),
        };
        let id = Uuid::new_v4().to_string();

        self.conn.execute(
            "INSERT INTO unsorted_notes (id, class_id, raw_text, source, captured_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                input.class_id,
                trimmed,
                input.source.as_str(),
                captured_at,
                now,
                now
            ],
        )?;

        self.get_unsorted_note(&id)
    }

    pub fn get_unsorted_note(&self, note_id: &str) -> Result<UnsortedNote, VaultError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, class_id, raw_text, source, captured_at, created_at, updated_at
                 FROM unsorted_notes
                 WHERE id = ?1",
                params![note_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Unsorted note not found: {note_id}")))?;
        Ok(UnsortedNote {
            id: row.0,
            class_id: row.1,
            raw_text: row.2,
            source: UnsortedNoteSource::from_db(&row.3)?,
            captured_at: row.4,
            created_at: row.5,
            updated_at: row.6,
        })
    }

    pub fn list_unsorted_notes(&self, class_id: &str) -> Result<Vec<UnsortedNote>, VaultError> {
        let _ = self.get_class(class_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, class_id, raw_text, source, captured_at, created_at, updated_at
             FROM unsorted_notes
             WHERE class_id = ?1
             ORDER BY captured_at DESC, created_at DESC, id DESC",
        )?;
        let mut rows = stmt.query(params![class_id])?;
        let mut notes = Vec::new();
        while let Some(row) = rows.next()? {
            notes.push(map_unsorted_note_row(row)?);
        }
        Ok(notes)
    }

    pub fn update_unsorted_note(
        &mut self,
        input: UpdateUnsortedNoteInput,
    ) -> Result<UnsortedNote, VaultError> {
        let existing = self.get_unsorted_note(&input.id)?;
        let trimmed = input.raw_text.trim();
        if trimmed.is_empty() {
            return Err(VaultError::Validation(
                "Unsorted note text cannot be empty.".to_string(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE unsorted_notes SET raw_text = ?2, updated_at = ?3 WHERE id = ?1",
            params![existing.id, trimmed, now],
        )?;
        self.get_unsorted_note(&existing.id)
    }

    /// Transactionally triages an **Unsorted Note** into one or more **Observations**,
    /// deleting the **Unsorted Note** in the same SQLite transaction.
    pub fn triage_unsorted_note(
        &mut self,
        note_id: &str,
        drafts: Vec<TriageObservationDraft>,
    ) -> Result<Vec<Observation>, VaultError> {
        if drafts.is_empty() {
            return Err(VaultError::Validation(
                "Triaging an unsorted note requires at least one observation draft.".to_string(),
            ));
        }
        let note = self.get_unsorted_note(note_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut created_ids = Vec::with_capacity(drafts.len());
        for draft in drafts {
            let observed_at = normalize_optional_text(draft.observed_at)
                .or_else(|| Some(note.captured_at.clone()));
            let obs_id = insert_observation_in_tx(
                &tx,
                &note.class_id,
                &draft.raw_text,
                &draft.student_ids,
                &draft.domain_ids,
                draft.is_quote,
                draft.is_milestone,
                draft.starred,
                draft.context_text,
                observed_at,
                &now,
            )?;
            created_ids.push(obs_id);
        }

        let deleted = tx.execute("DELETE FROM unsorted_notes WHERE id = ?1", params![note.id])?;
        if deleted == 0 {
            return Err(VaultError::NotFound(format!(
                "Unsorted note not found: {}",
                note.id
            )));
        }
        tx.commit()?;

        let mut observations = Vec::with_capacity(created_ids.len());
        for id in created_ids {
            observations.push(load_observation_by_id(&self.conn, &id)?);
        }
        Ok(observations)
    }

    /// Transactionally dismisses (deletes) an **Unsorted Note**.
    pub fn dismiss_unsorted_note(&mut self, note_id: &str) -> Result<(), VaultError> {
        let _ = self.get_unsorted_note(note_id)?;
        self.conn.execute(
            "DELETE FROM unsorted_notes WHERE id = ?1",
            params![note_id],
        )?;
        Ok(())
    }

    // ========================================================================
    // Open-Window Coverage Radar, Student Peek & Quick-Capture Analysis
    // ========================================================================

    fn resolve_radar_as_of_date(as_of_date: Option<&str>) -> Result<NaiveDate, VaultError> {
        match as_of_date.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => {
                let iso = validate_iso_date("as_of_date", raw)?;
                NaiveDate::parse_from_str(&iso, "%Y-%m-%d")
                    .map_err(|_| VaultError::Validation(format!("Invalid ISO date: '{raw}'.")))
            }
            None => Ok(Local::now().date_naive()),
        }
    }

    pub(crate) fn open_window_fallback_30_start(today: NaiveDate) -> String {
        (today - Duration::days(29)).format("%Y-%m-%d").to_string()
    }

    pub(crate) fn open_window_last_14_start(today: NaiveDate) -> String {
        (today - Duration::days(13)).format("%Y-%m-%d").to_string()
    }

    pub(crate) fn resolve_student_window_start(
        &self,
        student_id: &str,
        window: CoverageRadarWindow,
        today: NaiveDate,
    ) -> Result<String, VaultError> {
        match window {
            CoverageRadarWindow::SinceLastReport => {
                let fallback = Self::open_window_fallback_30_start(today);
                Ok(self
                    .latest_completed_report_window_start(student_id)?
                    .unwrap_or(fallback))
            }
            CoverageRadarWindow::Last30Days => Ok(Self::open_window_fallback_30_start(today)),
            CoverageRadarWindow::Last14Days => Ok(Self::open_window_last_14_start(today)),
        }
    }

    fn count_student_observations_and_quotes_in_window(
        &self,
        class_id: &str,
        student_id: &str,
        window_start: &str,
        window_end: &str,
    ) -> Result<(usize, usize), VaultError> {
        let (obs_count, quote_count): (i64, i64) = self.conn.query_row(
            "SELECT
                COUNT(DISTINCT o.id),
                COUNT(DISTINCT CASE WHEN o.is_quote = 1 THEN o.id END)
             FROM observations o
             INNER JOIN observation_students os ON os.observation_id = o.id
             WHERE o.class_id = ?1
               AND os.student_id = ?2
               AND substr(o.observed_at, 1, 10) >= ?3
               AND substr(o.observed_at, 1, 10) <= ?4",
            params![class_id, student_id, window_start, window_end],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((obs_count.max(0) as usize, quote_count.max(0) as usize))
    }

    /// Computes the open-window **Coverage Radar** for a **Class** (`since_last_report` with
    /// 30-day fallback per student, `last_30_days`, or `last_14_days`), returning per-student
    /// observation counts, quote counts, and target status sorted with under-target students first.
    pub fn get_open_coverage_radar(
        &self,
        input: OpenCoverageRadarInput,
    ) -> Result<OpenClassCoverageRadar, VaultError> {
        let class = self.get_class(&input.class_id)?;
        let today = Self::resolve_radar_as_of_date(input.as_of_date.as_deref())?;
        let window_end = today.format("%Y-%m-%d").to_string();
        let target = class.coverage_radar_target.max(1) as usize;
        let students = self.list_students(&class.id, input.include_inactive)?;

        let mut entries = Vec::with_capacity(students.len());
        for student in students {
            let window_start =
                self.resolve_student_window_start(&student.id, input.window, today)?;
            let (observation_count, quote_count) = self
                .count_student_observations_and_quotes_in_window(
                    &class.id,
                    &student.id,
                    &window_start,
                    &window_end,
                )?;
            entries.push(OpenStudentCoverageEntry {
                student_id: student.id,
                short_name: student.short_name,
                full_name: student.full_name,
                avatar_color: student.avatar_color,
                avatar_relative_path: student.avatar_relative_path,
                active: student.active,
                observation_count,
                quote_count,
                target,
                below_target: observation_count < target,
                window_start,
                window_end: window_end.clone(),
            });
        }

        entries.sort_by(|a, b| {
            b.below_target
                .cmp(&a.below_target)
                .then_with(|| a.observation_count.cmp(&b.observation_count))
                .then_with(|| a.short_name.to_lowercase().cmp(&b.short_name.to_lowercase()))
                .then_with(|| a.student_id.cmp(&b.student_id))
        });

        let whole_class_start = match input.window {
            CoverageRadarWindow::SinceLastReport => self
                .latest_class_completed_report_window_start(&class.id)?
                .unwrap_or_else(|| Self::open_window_fallback_30_start(today)),
            CoverageRadarWindow::Last30Days => Self::open_window_fallback_30_start(today),
            CoverageRadarWindow::Last14Days => Self::open_window_last_14_start(today),
        };

        let whole_class_observation_count: usize = self.conn.query_row(
            "SELECT COUNT(*)
             FROM observations o
             WHERE o.class_id = ?1
               AND substr(o.observed_at, 1, 10) >= ?2
               AND substr(o.observed_at, 1, 10) <= ?3
               AND NOT EXISTS (SELECT 1 FROM observation_students os WHERE os.observation_id = o.id)",
            params![class.id, whole_class_start, window_end],
            |row| Ok(row.get::<_, i64>(0)?.max(0) as usize),
        )?;

        Ok(OpenClassCoverageRadar {
            class_id: class.id,
            window: input.window,
            target,
            as_of_date: window_end,
            students: entries,
            whole_class_observation_count,
        })
    }

    /// Loads live **Student Peek** drawer state for **Daily Log**: window counts vs target,
    /// verbatim **Quotes** tagged with prior **Monthly Report** usage, recent **Observations**,
    /// and the latest **Monthly Report**.
    pub fn get_student_peek_detail(
        &self,
        input: StudentPeekInput,
    ) -> Result<StudentPeekDetail, VaultError> {
        let student = self.get_student(&input.student_id)?;
        let class = self.get_class(&student.class_id)?;
        let target = class.coverage_radar_target.max(1) as usize;
        let today = Self::resolve_radar_as_of_date(input.as_of_date.as_deref())?;
        let window_end = today.format("%Y-%m-%d").to_string();
        let window_start = self.resolve_student_window_start(&student.id, input.window, today)?;
        let (window_observation_count, window_quote_count) = self
            .count_student_observations_and_quotes_in_window(
                &class.id,
                &student.id,
                &window_start,
                &window_end,
            )?;

        let all_observations = self.list_observations(&ListObservationsFilter {
            class_id: class.id.clone(),
            student_id: Some(student.id.clone()),
            ..Default::default()
        })?;

        // Map each cited quote observation ID to the most recent Monthly Report citing it.
        let mut quote_usage: HashMap<String, (String, String)> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT ro.observation_id, mr.id, mr.period_label, mr.period_start, mr.period_end
                 FROM report_observations ro
                 INNER JOIN monthly_reports mr ON mr.id = ro.report_id
                 INNER JOIN observations o ON o.id = ro.observation_id
                 WHERE mr.student_id = ?1
                   AND o.is_quote = 1
                 ORDER BY mr.period_end DESC, mr.created_at DESC",
            )?;
            let rows = stmt.query_map(params![student.id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?;
            for row in rows {
                let (obs_id, report_id, period_label, period_start, period_end) = row?;
                quote_usage.entry(obs_id).or_insert_with(|| {
                    let label = period_label
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| format!("{period_start} – {period_end}"));
                    (report_id, label)
                });
            }
        }

        let quotes = all_observations
            .iter()
            .filter(|obs| obs.is_quote)
            .map(|obs| {
                let (used_in_report_id, used_in_period_label) = quote_usage
                    .get(&obs.id)
                    .map(|(rid, label)| (Some(rid.clone()), Some(label.clone())))
                    .unwrap_or((None, None));
                StudentPeekQuote {
                    observation: obs.clone(),
                    used_in_report_id,
                    used_in_period_label,
                }
            })
            .collect();

        let recent_observations = all_observations.into_iter().take(50).collect();

        let latest_report = self
            .list_monthly_reports(&ListMonthlyReportsFilter {
                student_id: Some(student.id.clone()),
                ..Default::default()
            })?
            .into_iter()
            .next();

        Ok(StudentPeekDetail {
            student,
            target,
            window: input.window,
            window_start,
            window_end,
            window_observation_count,
            window_quote_count,
            quotes,
            recent_observations,
            latest_report,
        })
    }

    /// Runs Phase 1's pure-Rust `@Student`/`#domain` parser and inline autocomplete against
    /// a **Class**'s active roster and **Vault** **Learning Domains**, returning clean-prose
    /// preview, disambiguation options, unknown `#` domain resolution paths, and ranked
    /// autocomplete insertions with JS-compatible UTF-16 cursor positions.
    pub fn analyze_quick_capture(
        &self,
        input: QuickCaptureAnalyzeInput,
    ) -> Result<QuickCaptureAnalysis, VaultError> {
        let students = self.list_students(&input.class_id, true)?;
        let qc_students: Vec<QuickCaptureStudent> =
            students.iter().map(Student::to_quick_capture_student).collect();
        let active_students: Vec<&Student> = students.iter().filter(|s| s.active).collect();

        let parse = parse_quick_capture(&input.raw_text, &qc_students);
        let domains = self.list_learning_domains()?;
        let domain_by_lower: HashMap<String, &LearningDomain> = domains
            .iter()
            .map(|d| (d.name.trim().to_lowercase(), d))
            .collect();

        let mut resolved_domain_ids = Vec::new();
        let mut resolved_domains = Vec::new();
        let mut unknown_domains = Vec::new();

        for name in &parse.domain_names {
            if let Some(domain) = domain_by_lower.get(&name.trim().to_lowercase()) {
                if !resolved_domain_ids.contains(&domain.id) {
                    resolved_domain_ids.push(domain.id.clone());
                    resolved_domains.push((*domain).clone());
                }
            } else {
                let plain_text_resolved_text =
                    dismiss_domain_token_as_plain_text(&input.raw_text, &qc_students, name);
                unknown_domains.push(QuickCaptureUnknownDomainItem {
                    name: name.clone(),
                    plain_text_resolved_text,
                });
            }
        }

        let ambiguous_items = parse
            .ambiguous_mentions
            .iter()
            .map(|ambig| {
                let candidates = ambig
                    .candidates
                    .iter()
                    .map(|cand| {
                        let label = resolve_unambiguous_student_mention_label(
                            &cand.student_id,
                            &cand.short_name,
                            &cand.full_name,
                            &qc_students,
                        );
                        let token = format_autocomplete_token(AutocompleteTriggerKind::Student, &label);
                        let resolved_text = replace_mention_token(
                            &input.raw_text,
                            &qc_students,
                            &ambig.raw_token,
                            &token,
                        );
                        QuickCaptureDisambiguationOption {
                            student_id: cand.student_id.clone(),
                            short_name: cand.short_name.clone(),
                            full_name: cand.full_name.clone(),
                            resolved_text,
                        }
                    })
                    .collect();
                let plain_text_resolved_text = replace_mention_token(
                    &input.raw_text,
                    &qc_students,
                    &ambig.raw_token,
                    &ambig.query,
                );
                QuickCaptureAmbiguousItem {
                    raw_token: ambig.raw_token.clone(),
                    query: ambig.query.clone(),
                    candidates,
                    plain_text_resolved_text,
                }
            })
            .collect();

        let unmatched_mentions = parse
            .unmatched_mentions
            .iter()
            .map(|unmatched| {
                let plain_text_resolved_text = replace_mention_token(
                    &input.raw_text,
                    &qc_students,
                    &unmatched.raw_token,
                    &unmatched.query,
                );
                QuickCaptureUnmatchedMentionItem {
                    raw_token: unmatched.raw_token.clone(),
                    query: unmatched.query.clone(),
                    plain_text_resolved_text,
                }
            })
            .collect();

        let cursor_byte = match input.cursor_utf16 {
            Some(offset) => utf16_offset_to_utf8_byte(&input.raw_text, offset),
            None => input.raw_text.len(),
        };
        let autocomplete_trigger = detect_autocomplete_trigger(&input.raw_text, cursor_byte);
        let mut autocomplete_suggestions = Vec::new();

        if let Some(ref trigger) = autocomplete_trigger {
            let query_lower = trigger.query.trim().to_lowercase();
            match trigger.kind {
                AutocompleteTriggerKind::Student => {
                    let mut ranked: Vec<(u8, &Student)> = Vec::new();
                    for student in &active_students {
                        let short_lower = student.short_name.to_lowercase();
                        let full_lower = student.full_name.to_lowercase();
                        let tier = if query_lower.is_empty() {
                            Some(0)
                        } else if short_lower.starts_with(&query_lower) {
                            Some(0)
                        } else if full_lower.starts_with(&query_lower) {
                            Some(1)
                        } else if student
                            .aliases
                            .iter()
                            .any(|a| a.to_lowercase().starts_with(&query_lower))
                        {
                            Some(2)
                        } else if short_lower.contains(&query_lower)
                            || full_lower.contains(&query_lower)
                            || student
                                .aliases
                                .iter()
                                .any(|a| a.to_lowercase().contains(&query_lower))
                        {
                            Some(3)
                        } else {
                            None
                        };
                        if let Some(t) = tier {
                            ranked.push((t, student));
                        }
                    }
                    ranked.sort_by(|a, b| {
                        a.0.cmp(&b.0)
                            .then_with(|| {
                                a.1.short_name
                                    .to_lowercase()
                                    .cmp(&b.1.short_name.to_lowercase())
                            })
                            .then_with(|| a.1.id.cmp(&b.1.id))
                    });
                    for (_, student) in ranked.into_iter().take(8) {
                        let completion_value = resolve_unambiguous_student_mention_label(
                            &student.id,
                            &student.short_name,
                            &student.full_name,
                            &qc_students,
                        );
                        let insertion = apply_autocomplete_completion(
                            &input.raw_text,
                            trigger,
                            &completion_value,
                        );
                        let inserted_cursor_utf16 =
                            utf8_byte_to_utf16_offset(&insertion.text, insertion.cursor_byte);
                        let secondary_label = if student.full_name.trim()
                            != student.short_name.trim()
                        {
                            Some(student.full_name.clone())
                        } else {
                            None
                        };
                        autocomplete_suggestions.push(QuickCaptureAutocompleteSuggestion {
                            kind: AutocompleteTriggerKind::Student,
                            id: student.id.clone(),
                            label: student.short_name.clone(),
                            secondary_label,
                            color: student.avatar_color.clone(),
                            completion_value,
                            inserted_text: insertion.text,
                            inserted_cursor_utf16,
                        });
                    }
                }
                AutocompleteTriggerKind::Domain => {
                    let mut ranked: Vec<(u8, &LearningDomain)> = Vec::new();
                    for domain in &domains {
                        let name_lower = domain.name.to_lowercase();
                        let tier = if query_lower.is_empty() || name_lower.starts_with(&query_lower)
                        {
                            Some(0)
                        } else if name_lower.contains(&query_lower) {
                            Some(1)
                        } else {
                            None
                        };
                        if let Some(t) = tier {
                            ranked.push((t, domain));
                        }
                    }
                    ranked.sort_by(|a, b| {
                        a.0.cmp(&b.0)
                            .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
                            .then_with(|| a.1.id.cmp(&b.1.id))
                    });
                    for (_, domain) in ranked.into_iter().take(8) {
                        let insertion = apply_autocomplete_completion(
                            &input.raw_text,
                            trigger,
                            &domain.name,
                        );
                        let inserted_cursor_utf16 =
                            utf8_byte_to_utf16_offset(&insertion.text, insertion.cursor_byte);
                        autocomplete_suggestions.push(QuickCaptureAutocompleteSuggestion {
                            kind: AutocompleteTriggerKind::Domain,
                            id: domain.id.clone(),
                            label: domain.name.clone(),
                            secondary_label: None,
                            color: domain.color_token.clone(),
                            completion_value: domain.name.clone(),
                            inserted_text: insertion.text,
                            inserted_cursor_utf16,
                        });
                    }
                }
            }
        }

        Ok(QuickCaptureAnalysis {
            parse,
            resolved_domain_ids,
            resolved_domains,
            ambiguous_items,
            unmatched_mentions,
            unknown_domains,
            autocomplete_trigger,
            autocomplete_suggestions,
        })
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{CreateClassInput, CreateStudentInput};

    #[test]
    fn observations_multi_student_whole_class_filters_and_coverage_radar() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                coverage_radar_target: Some(2),
                ..Default::default()
            })
            .expect("create class");
        let other_class = vault
            .create_class(CreateClassInput {
                name: "K1 Cubs".to_string(),
                ..Default::default()
            })
            .expect("create other class");

        let andy = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Andy Wu".to_string(),
                short_name: "Andy".to_string(),
                ..Default::default()
            })
            .expect("create Andy");
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Lin".to_string(),
                short_name: "Leo".to_string(),
                ..Default::default()
            })
            .expect("create Leo");
        let outsider = vault
            .create_student(CreateStudentInput {
                class_id: other_class.id.clone(),
                full_name: "Sam Kim".to_string(),
                short_name: "Sam".to_string(),
                ..Default::default()
            })
            .expect("create Sam");

        let domains = vault.list_learning_domains().expect("domains");
        let social = domains.iter().find(|d| d.name == "Social").unwrap().clone();
        let language = domains.iter().find(|d| d.name == "Language").unwrap().clone();

        // Cross-class student attribution must fail
        assert!(matches!(
            vault.create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Wrong class".to_string(),
                student_ids: vec![outsider.id.clone()],
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Multi-student moment
        let shared = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Andy and Leo shared trains calmly.".to_string(),
                student_ids: vec![andy.id.clone(), leo.id.clone()],
                domain_ids: vec![social.id.clone()],
                is_quote: false,
                is_milestone: true,
                starred: true,
                context_text: Some("Morning free play".to_string()),
                observed_at: Some("2026-10-05T09:15:00Z".to_string()),
            })
            .expect("create shared obs");
        assert_eq!(shared.student_ids.len(), 2);
        assert!(shared.is_milestone && shared.starred);

        // Second observation for Andy only (Quote)
        let quote = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "\"Look, my bridge is taller than me!\"".to_string(),
                student_ids: vec![andy.id.clone()],
                domain_ids: vec![language.id.clone()],
                is_quote: true,
                observed_at: Some("2026-10-10".to_string()),
                ..Default::default()
            })
            .expect("create quote obs");
        assert!(quote.is_quote);

        // Whole-class note (0 students)
        let whole = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Class practiced fire drill quietly.".to_string(),
                observed_at: Some("2026-10-12T10:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("create whole-class obs");
        assert!(whole.student_ids.is_empty());

        // Outside-window observation for Leo
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "November note for Leo".to_string(),
                student_ids: vec![leo.id.clone()],
                observed_at: Some("2026-11-02T09:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("create nov obs");

        // Filter queries
        let quotes = vault
            .list_observations(&ListObservationsFilter {
                class_id: class.id.clone(),
                quotes_only: true,
                ..Default::default()
            })
            .expect("filter quotes");
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].id, quote.id);

        let whole_only = vault
            .list_observations(&ListObservationsFilter {
                class_id: class.id.clone(),
                whole_class_only: true,
                ..Default::default()
            })
            .expect("filter whole-class");
        assert_eq!(whole_only.len(), 1);
        assert_eq!(whole_only[0].id, whole.id);

        // Coverage Radar over October window (target = 2)
        let radar = vault
            .get_class_coverage_radar(&class.id, "2026-10-01", "2026-10-31", false)
            .expect("coverage radar");
        assert_eq!(radar.target, 2);
        assert_eq!(radar.whole_class_observation_count, 1);
        let andy_cov = radar.students.iter().find(|s| s.student_id == andy.id).unwrap();
        let leo_cov = radar.students.iter().find(|s| s.student_id == leo.id).unwrap();
        assert_eq!(andy_cov.observation_count, 2);
        assert!(!andy_cov.below_target);
        assert_eq!(leo_cov.observation_count, 1);
        assert!(leo_cov.below_target);
    }

    #[test]
    fn quick_capture_and_transactional_unsorted_note_triage_and_dismiss() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("create class");
        let mia_c = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia C".to_string(),
                aliases: vec!["Mimi".to_string()],
                ..Default::default()
            })
            .expect("create Mia C");
        let mia_p = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Park".to_string(),
                short_name: "Mia P".to_string(),
                ..Default::default()
            })
            .expect("create Mia P");

        // 1. Clean quick-capture -> directly creates Observation with cleaned prose & resolved #domain
        let outcome = vault
            .capture_quick_note(QuickCaptureInput {
                class_id: class.id.clone(),
                raw_text: "@Mimi built a tall tower #social #unknown_tag".to_string(),
                source: UnsortedNoteSource::QuickCapture,
                observed_at: Some("2026-10-15T10:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("clean quick capture");
        match outcome {
            QuickCaptureOutcome::CreatedObservation {
                observation,
                unmatched_domain_names,
                ..
            } => {
                assert_eq!(observation.student_ids, vec![mia_c.id.clone()]);
                assert_eq!(observation.domain_ids.len(), 1);
                assert_eq!(observation.raw_text, "built a tall tower");
                assert_eq!(unmatched_domain_names, vec!["unknown_tag".to_string()]);
            }
            other => panic!("expected CreatedObservation, got {other:?}"),
        }

        // 2. Ambiguous @Mia -> lands in Unsorted Notes instead of silently guessing
        let ambig = vault
            .capture_quick_note(QuickCaptureInput {
                class_id: class.id.clone(),
                raw_text: "@Mia helped clean up blocks".to_string(),
                source: UnsortedNoteSource::ManualPaste,
                ..Default::default()
            })
            .expect("ambiguous capture");
        let unsorted = match ambig {
            QuickCaptureOutcome::CreatedUnsortedNote {
                unsorted_note,
                parse,
                ..
            } => {
                assert_eq!(unsorted_note.source, UnsortedNoteSource::ManualPaste);
                assert_eq!(parse.ambiguous_mentions.len(), 1);
                assert_eq!(parse.ambiguous_mentions[0].candidates.len(), 2);
                unsorted_note
            }
            other => panic!("expected CreatedUnsortedNote, got {other:?}"),
        };

        // Edit unsorted note
        let edited = vault
            .update_unsorted_note(UpdateUnsortedNoteInput {
                id: unsorted.id.clone(),
                raw_text: "Mia C and Mia P helped clean up blocks".to_string(),
            })
            .expect("update unsorted note");
        assert_eq!(edited.raw_text, "Mia C and Mia P helped clean up blocks");

        // Transactional rollback check: invalid second draft must NOT create first obs or delete note
        let bad_triage = vault.triage_unsorted_note(
            &edited.id,
            vec![
                TriageObservationDraft {
                    raw_text: "Valid first split".to_string(),
                    student_ids: vec![mia_c.id.clone()],
                    ..Default::default()
                },
                TriageObservationDraft {
                    raw_text: "Invalid second split".to_string(),
                    student_ids: vec!["missing-student".to_string()],
                    ..Default::default()
                },
            ],
        );
        assert!(bad_triage.is_err());
        assert_eq!(vault.list_unsorted_notes(&class.id).expect("still pending").len(), 1);
        assert_eq!(
            vault
                .list_observations(&ListObservationsFilter {
                    class_id: class.id.clone(),
                    ..Default::default()
                })
                .expect("obs unchanged")
                .len(),
            1
        );

        // Valid transactional triage into 2 Observations deletes the Unsorted Note atomically
        let triaged = vault
            .triage_unsorted_note(
                &edited.id,
                vec![
                    TriageObservationDraft {
                        raw_text: "Mia C organized the wooden blocks.".to_string(),
                        student_ids: vec![mia_c.id.clone()],
                        ..Default::default()
                    },
                    TriageObservationDraft {
                        raw_text: "Mia P put away the trains.".to_string(),
                        student_ids: vec![mia_p.id.clone()],
                        ..Default::default()
                    },
                ],
            )
            .expect("triage into 2 observations");
        assert_eq!(triaged.len(), 2);
        assert!(vault.list_unsorted_notes(&class.id).expect("queue empty").is_empty());

        // MCP capture + dismiss
        let mcp_note = vault
            .create_unsorted_note(CreateUnsortedNoteInput {
                class_id: class.id.clone(),
                raw_text: "Rough voice transcript".to_string(),
                source: UnsortedNoteSource::Mcp,
                captured_at: None,
            })
            .expect("create mcp unsorted note");
        assert_eq!(mcp_note.source, UnsortedNoteSource::Mcp);
        vault
            .dismiss_unsorted_note(&mcp_note.id)
            .expect("dismiss unsorted note");
        assert!(vault.list_unsorted_notes(&class.id).expect("queue empty").is_empty());
    }

    #[test]
    fn rejects_unpadded_iso_dates_and_falls_back_on_blank_triage_observed_at() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut vault = Vault::create(dir.path()).expect("create vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "Room C".into(),
                academic_year: None,
                coverage_radar_target: None,
            })
            .expect("create class");
        let student = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Wong".into(),
                short_name: "Mia".into(),
                aliases: vec![],
                pronouns: None,
                avatar_color: None,
                face_consent: None,
            })
            .expect("create student");

        // Unpadded ISO dates must be rejected on semesters and observations
        assert!(matches!(
            vault.create_semester(crate::vault::CreateSemesterInput {
                name: "Fall".into(),
                start_date: Some("2026-9-1".into()),
                end_date: Some("2026-12-15".into()),
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Counted blocks".into(),
                student_ids: vec![student.id.clone()],
                domain_ids: vec![],
                is_quote: false,
                is_milestone: false,
                starred: false,
                context_text: None,
                observed_at: Some("2026-9-1".into()),
            }),
            Err(VaultError::Validation(_))
        ));

        // Whitespace-only draft.observed_at must fall back to note.captured_at
        let note = vault
            .create_unsorted_note(CreateUnsortedNoteInput {
                class_id: class.id.clone(),
                raw_text: "Mia painted a sun.".into(),
                source: UnsortedNoteSource::QuickCapture,
                captured_at: Some("2026-09-05T10:15:00Z".into()),
            })
            .expect("create unsorted note");
        let triaged = vault
            .triage_unsorted_note(
                &note.id,
                vec![TriageObservationDraft {
                    raw_text: "Mia painted a sun.".into(),
                    student_ids: vec![student.id.clone()],
                    observed_at: Some("   ".into()),
                    ..Default::default()
                }],
            )
            .expect("triage note");
        assert_eq!(triaged[0].observed_at, "2026-09-05T10:15:00Z");

        // Duplicate section IDs in reorder_report_sections must be rejected
        let s1 = vault
            .create_report_section(crate::vault::CreateReportSectionInput {
                class_id: class.id.clone(),
                name: "Literacy".into(),
                sort_order: None,
                domain_ids: vec![],
            })
            .expect("s1");
        let s2 = vault
            .create_report_section(crate::vault::CreateReportSectionInput {
                class_id: class.id.clone(),
                name: "Math".into(),
                sort_order: None,
                domain_ids: vec![],
            })
            .expect("s2");
        assert!(matches!(
            vault.reorder_report_sections(&class.id, &[s1.id.clone(), s1.id.clone(), s2.id.clone()]),
            Err(VaultError::Validation(_))
        ));
    }

    #[test]
    fn review_fixes_local_timestamp_canonical_radar_and_alias_disambiguation() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".into(),
                academic_year: Some("2026-27".into()),
                coverage_radar_target: Some(3),
            })
            .expect("create class");
        let leo_a = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Anderson".into(),
                short_name: "Leo".into(),
                aliases: vec![],
                pronouns: None,
                avatar_color: None,
                face_consent: None,
            })
            .expect("create leo_a");
        let leo_b = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leonard Brooks".into(),
                short_name: "Lenny".into(),
                aliases: vec!["Leo".into()],
                pronouns: None,
                avatar_color: None,
                face_consent: None,
            })
            .expect("create leo_b");

        // S1: default observed_at & captured_at use local date prefix so today's radar includes them
        let local_today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        let obs = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Built a tall tower".into(),
                student_ids: vec![leo_a.id.clone()],
                ..Default::default()
            })
            .expect("create default-timestamp obs");
        assert!(obs.observed_at.starts_with(&local_today));
        let note = vault
            .create_unsorted_note(CreateUnsortedNoteInput {
                class_id: class.id.clone(),
                raw_text: "Quick evening note".into(),
                source: UnsortedNoteSource::QuickCapture,
                captured_at: None,
            })
            .expect("create default-timestamp unsorted note");
        assert!(note.captured_at.starts_with(&local_today));

        // Finding 4: canonical 30-inclusive-day (today - 29) and 14-inclusive-day (today - 13)
        let radar_30 = vault
            .get_open_coverage_radar(OpenCoverageRadarInput {
                class_id: class.id.clone(),
                window: CoverageRadarWindow::Last30Days,
                as_of_date: Some("2026-03-30".into()),
                include_inactive: false,
            })
            .expect("radar 30d");
        assert_eq!(radar_30.students[0].window_start, "2026-03-01");
        let radar_14 = vault
            .get_open_coverage_radar(OpenCoverageRadarInput {
                class_id: class.id.clone(),
                window: CoverageRadarWindow::Last14Days,
                as_of_date: Some("2026-03-30".into()),
                include_inactive: false,
            })
            .expect("radar 14d");
        assert_eq!(radar_14.students[0].window_start, "2026-03-17");

        // S4: short_name "Leo" collides with leo_b's alias "Leo", so disambiguation falls back to full_name
        let analysis = vault
            .analyze_quick_capture(QuickCaptureAnalyzeInput {
                class_id: class.id.clone(),
                raw_text: "@Leo shared blocks".into(),
                cursor_utf16: None,
            })
            .expect("analyze ambiguous alias collision");
        assert_eq!(analysis.ambiguous_items.len(), 1);
        let leo_a_opt = analysis.ambiguous_items[0]
            .candidates
            .iter()
            .find(|c| c.student_id == leo_a.id)
            .expect("leo_a candidate");
        assert_eq!(leo_a_opt.resolved_text, "@\"Leo Anderson\" shared blocks");
        let reparsed = vault
            .analyze_quick_capture(QuickCaptureAnalyzeInput {
                class_id: class.id.clone(),
                raw_text: leo_a_opt.resolved_text.clone(),
                cursor_utf16: None,
            })
            .expect("reparse resolved text");
        assert!(reparsed.ambiguous_items.is_empty());
        assert_eq!(reparsed.parse.student_ids, vec![leo_a.id.clone()]);
        assert_ne!(leo_a.id, leo_b.id);
    }

    #[test]
    fn open_coverage_radar_ignores_in_progress_todo_and_draft_monthly_reports() {
        use crate::vault::{CreateMonthlyReportInput, MonthlyReportStatus};
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".into(),
                academic_year: Some("2026-27".into()),
                coverage_radar_target: Some(3),
            })
            .expect("create class");
        let maya = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Maya Lin".into(),
                short_name: "Maya".into(),
                aliases: vec![],
                pronouns: None,
                avatar_color: None,
                face_consent: None,
            })
            .expect("create maya");
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Park".into(),
                short_name: "Leo".into(),
                aliases: vec![],
                pronouns: None,
                avatar_color: None,
                face_consent: None,
            })
            .expect("create leo");

        // Maya has a completed Feb report AND an in-progress March draft report ending 2026-03-31.
        vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: maya.id.clone(),
                period_start: "2026-02-01".into(),
                period_end: "2026-02-28".into(),
                period_label: Some("Feb 2026".into()),
                status: Some(MonthlyReportStatus::Done),
                ..Default::default()
            })
            .expect("maya feb done");
        vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: maya.id.clone(),
                period_start: "2026-03-01".into(),
                period_end: "2026-03-31".into(),
                period_label: Some("Mar 2026".into()),
                status: Some(MonthlyReportStatus::Draft),
                ..Default::default()
            })
            .expect("maya mar draft");

        // Leo has NO completed report yet, only an in-progress March todo report ending 2026-03-31.
        vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: leo.id.clone(),
                period_start: "2026-03-01".into(),
                period_end: "2026-03-31".into(),
                period_label: Some("Mar 2026".into()),
                status: Some(MonthlyReportStatus::Todo),
                ..Default::default()
            })
            .expect("leo mar todo");

        // Feb observation for Maya (should be excluded because Feb report is done)
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Old Feb note".into(),
                student_ids: vec![maya.id.clone()],
                observed_at: Some("2026-02-20T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("maya feb obs");

        // Two March observations for Maya, one for Leo, one whole-class
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Maya built a bridge".into(),
                student_ids: vec![maya.id.clone()],
                observed_at: Some("2026-03-05T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("maya mar obs 1");
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Maya counted to twenty".into(),
                student_ids: vec![maya.id.clone()],
                is_quote: true,
                observed_at: Some("2026-03-10T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("maya mar obs 2");
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Leo shared crayons".into(),
                student_ids: vec![leo.id.clone()],
                observed_at: Some("2026-03-12T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("leo mar obs");
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Whole class circle time".into(),
                student_ids: vec![],
                observed_at: Some("2026-03-14T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("whole class obs");

        let radar = vault
            .get_open_coverage_radar(OpenCoverageRadarInput {
                class_id: class.id.clone(),
                window: CoverageRadarWindow::SinceLastReport,
                as_of_date: Some("2026-03-15".into()),
                include_inactive: false,
            })
            .expect("radar since last report");

        let maya_entry = radar
            .students
            .iter()
            .find(|s| s.student_id == maya.id)
            .expect("maya entry");
        assert_eq!(maya_entry.window_start, "2026-03-01");
        assert_eq!(maya_entry.observation_count, 2);
        assert_eq!(maya_entry.quote_count, 1);

        let leo_entry = radar
            .students
            .iter()
            .find(|s| s.student_id == leo.id)
            .expect("leo entry");
        assert_eq!(leo_entry.window_start, "2026-02-14");
        assert_eq!(leo_entry.observation_count, 1);

        assert_eq!(radar.whole_class_observation_count, 1);

        let peek = vault
            .get_student_peek_detail(StudentPeekInput {
                student_id: maya.id.clone(),
                window: CoverageRadarWindow::SinceLastReport,
                as_of_date: Some("2026-03-15".into()),
            })
            .expect("maya peek");
        assert_eq!(peek.window_start, "2026-03-01");
        assert_eq!(peek.window_observation_count, 2);
    }
}
