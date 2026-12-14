//! UniFFI Classroom Hub read models, mutations, and pure-Rust quick-capture parser exports
//! (`ADR-0016`, Phase 2 Ticket 07).

use std::collections::{HashMap, HashSet};

use chrono::{Duration, Local, NaiveDate};
use cubby_core::quick_capture::{
    apply_autocomplete_completion, detect_autocomplete_trigger, format_autocomplete_token,
    AutocompleteInsertion, AutocompleteTrigger, AutocompleteTriggerKind, QuickCaptureParseResult,
    StudentMatchSource,
};
use cubby_core::vault::sync::{validate_classroom_photo_relative_path, ClassroomMediaKind};
use cubby_core::vault::{
    Class, CreateClassInput, CreateObservationInput, CreateReportSectionInput, CreateStudentInput,
    CreateUnsortedNoteInput, LearningDomain, ListMonthlyReportsFilter, ListObservationsFilter,
    MonthlyReport, MonthlyReportStatus, Observation, Student, TriageObservationDraft, UnsortedNote,
    UnsortedNoteSource, UpdateObservationInput, Vault,
};

use crate::error::CubbyFfiError;

const STARTER_AVATAR_COLORS: &[&str] = &[
    "blue", "emerald", "amber", "rose", "violet", "teal", "orange", "sky",
];

fn u32_saturating(val: usize) -> u32 {
    u32::try_from(val).unwrap_or(u32::MAX)
}

fn parse_or_today_date(date_override: Option<&str>) -> Result<NaiveDate, CubbyFfiError> {
    match date_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
            CubbyFfiError::Validation {
                message: format!("Invalid ISO date (expected YYYY-MM-DD): '{raw}'"),
            }
        }),
        None => Ok(Local::now().date_naive()),
    }
}

fn resolve_student_avatar_local_path(vault: &Vault, student: &Student) -> Option<String> {
    let rel = student.avatar_relative_path.as_deref()?;
    let (kind, normalized_rel) = validate_classroom_photo_relative_path(rel).ok()?;
    if kind != ClassroomMediaKind::Avatar {
        return None;
    }
    let abs = vault.root().join(&normalized_rel);
    if abs.is_file() {
        Some(abs.to_string_lossy().into_owned())
    } else {
        None
    }
}

fn observed_date_prefix(observed_at: &str) -> String {
    observed_at.chars().take(10).collect()
}

// ---------------------------------------------------------------------------
// UniFFI Value DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileClassSummary {
    pub id: String,
    pub name: String,
    pub academic_year: Option<String>,
    pub coverage_radar_target: u32,
    pub archived: bool,
    pub active_student_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileLearningDomain {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileStudentSummary {
    pub id: String,
    pub class_id: String,
    pub full_name: String,
    pub short_name: String,
    pub aliases: Vec<String>,
    pub pronouns: Option<String>,
    pub avatar_color: String,
    /// Absolute local filesystem path under `<vault>/classroom_photos/avatars/` when synced and present on disk.
    pub avatar_local_path: Option<String>,
    pub active: bool,
    pub window_observation_count: u32,
    pub window_quote_count: u32,
    pub window_target: u32,
    pub below_target: bool,
    pub window_start_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileCoverageRadarItem {
    pub student_id: String,
    pub short_name: String,
    pub full_name: String,
    pub avatar_color: String,
    pub avatar_local_path: Option<String>,
    pub observation_count: u32,
    pub quote_count: u32,
    pub target: u32,
    pub below_target: bool,
    pub window_start_date: String,
    pub window_end_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileObservation {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub context_text: Option<String>,
    pub observed_at: String,
    pub observed_date: String,
    pub student_ids: Vec<String>,
    pub student_names: Vec<String>,
    pub domain_ids: Vec<String>,
    pub domains: Vec<MobileLearningDomain>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileUnsortedNoteSource {
    QuickCapture,
    ManualPaste,
    Mcp,
}

impl From<UnsortedNoteSource> for MobileUnsortedNoteSource {
    fn from(value: UnsortedNoteSource) -> Self {
        match value {
            UnsortedNoteSource::QuickCapture => Self::QuickCapture,
            UnsortedNoteSource::ManualPaste => Self::ManualPaste,
            UnsortedNoteSource::Mcp => Self::Mcp,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileUnsortedNote {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub source: MobileUnsortedNoteSource,
    pub captured_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileMonthlyReportStatus {
    Todo,
    Draft,
    Done,
}

impl From<MonthlyReportStatus> for MobileMonthlyReportStatus {
    fn from(value: MonthlyReportStatus) -> Self {
        match value {
            MonthlyReportStatus::Todo => Self::Todo,
            MonthlyReportStatus::Draft => Self::Draft,
            MonthlyReportStatus::Done => Self::Done,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileMonthlyReport {
    pub id: String,
    pub class_id: String,
    pub student_id: String,
    pub period_start: String,
    pub period_end: String,
    pub period_label: Option<String>,
    pub status: MobileMonthlyReportStatus,
    pub draft_text: String,
    pub teacher_edited: bool,
    pub used_observation_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClassNotesView {
    pub active_classes: Vec<MobileClassSummary>,
    pub selected_class: Option<MobileClassSummary>,
    pub today: String,
    pub coverage_radar: Vec<MobileCoverageRadarItem>,
    pub unsorted_notes: Vec<MobileUnsortedNote>,
    pub unsorted_count: u32,
    pub observations: Vec<MobileObservation>,
    pub students: Vec<MobileStudentSummary>,
    pub domains: Vec<MobileLearningDomain>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StudentTimelineView {
    pub student: MobileStudentSummary,
    pub observations: Vec<MobileObservation>,
    pub monthly_reports: Vec<MobileMonthlyReport>,
    pub domains: Vec<MobileLearningDomain>,
}

// ---------------------------------------------------------------------------
// Quick-Capture Parser & Autocomplete DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileStudentMatchSource {
    ShortName,
    FullName,
    Alias,
}

impl From<StudentMatchSource> for MobileStudentMatchSource {
    fn from(value: StudentMatchSource) -> Self {
        match value {
            StudentMatchSource::ShortName => Self::ShortName,
            StudentMatchSource::FullName => Self::FullName,
            StudentMatchSource::Alias => Self::Alias,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileMatchedStudentMention {
    pub raw_token: String,
    pub student_id: String,
    pub readable_name: String,
    pub matched_text: String,
    pub match_source: MobileStudentMatchSource,
    pub is_prefix: bool,
    pub is_leading: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAmbiguousStudentCandidate {
    pub student_id: String,
    pub short_name: String,
    pub full_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAmbiguousMention {
    pub raw_token: String,
    pub query: String,
    pub candidates: Vec<MobileAmbiguousStudentCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileUnmatchedMention {
    pub raw_token: String,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileQuickCaptureParseResult {
    pub raw_text: String,
    pub body: String,
    pub student_ids: Vec<String>,
    pub matched_mentions: Vec<MobileMatchedStudentMention>,
    pub ambiguous_mentions: Vec<MobileAmbiguousMention>,
    pub unmatched_mentions: Vec<MobileUnmatchedMention>,
    pub domain_names: Vec<String>,
    pub resolved_domain_ids: Vec<String>,
    pub unmatched_domain_names: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileAutocompleteTriggerKind {
    Student,
    Domain,
}

impl From<AutocompleteTriggerKind> for MobileAutocompleteTriggerKind {
    fn from(value: AutocompleteTriggerKind) -> Self {
        match value {
            AutocompleteTriggerKind::Student => Self::Student,
            AutocompleteTriggerKind::Domain => Self::Domain,
        }
    }
}

impl From<MobileAutocompleteTriggerKind> for AutocompleteTriggerKind {
    fn from(value: MobileAutocompleteTriggerKind) -> Self {
        match value {
            MobileAutocompleteTriggerKind::Student => Self::Student,
            MobileAutocompleteTriggerKind::Domain => Self::Domain,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAutocompleteTrigger {
    pub kind: MobileAutocompleteTriggerKind,
    pub query: String,
    pub trigger_start_utf8: u32,
    pub trigger_end_utf8: u32,
    pub is_quoted: bool,
}

impl From<AutocompleteTrigger> for MobileAutocompleteTrigger {
    fn from(value: AutocompleteTrigger) -> Self {
        Self {
            kind: value.kind.into(),
            query: value.query,
            trigger_start_utf8: u32_saturating(value.trigger_start),
            trigger_end_utf8: u32_saturating(value.trigger_end),
            is_quoted: value.is_quoted,
        }
    }
}

impl From<MobileAutocompleteTrigger> for AutocompleteTrigger {
    fn from(value: MobileAutocompleteTrigger) -> Self {
        Self {
            kind: value.kind.into(),
            query: value.query,
            trigger_start: value.trigger_start_utf8 as usize,
            trigger_end: value.trigger_end_utf8 as usize,
            is_quoted: value.is_quoted,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAutocompleteSuggestion {
    pub id: String,
    pub label: String,
    pub subtitle: Option<String>,
    pub completion_value: String,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAutocompleteState {
    pub trigger: Option<MobileAutocompleteTrigger>,
    pub suggestions: Vec<MobileAutocompleteSuggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileAutocompleteInsertion {
    pub text: String,
    pub cursor_byte: u32,
}

impl From<AutocompleteInsertion> for MobileAutocompleteInsertion {
    fn from(value: AutocompleteInsertion) -> Self {
        Self {
            text: value.text,
            cursor_byte: u32_saturating(value.cursor_byte),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MobileQuickCaptureOutcome {
    CreatedObservation {
        observation: MobileObservation,
        parse: MobileQuickCaptureParseResult,
        unmatched_domain_names: Vec<String>,
    },
    CreatedUnsortedNote {
        unsorted_note: MobileUnsortedNote,
        parse: MobileQuickCaptureParseResult,
        unmatched_domain_names: Vec<String>,
    },
}

// ---------------------------------------------------------------------------
// Mutation Inputs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CreateMobileClassInput {
    pub name: String,
    pub academic_year: Option<String>,
    pub coverage_radar_target: Option<u32>,
    pub initial_student_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CreateMobileObservationInput {
    pub class_id: String,
    pub raw_text: String,
    pub student_ids: Vec<String>,
    pub domain_ids: Vec<String>,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub context_text: Option<String>,
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateMobileObservationInput {
    pub id: String,
    pub raw_text: Option<String>,
    pub student_ids: Option<Vec<String>>,
    pub domain_ids: Option<Vec<String>>,
    pub is_quote: Option<bool>,
    pub is_milestone: Option<bool>,
    pub starred: Option<bool>,
    pub context_text: Option<String>,
    pub clear_context_text: bool,
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CaptureMobileQuickNoteInput {
    pub class_id: String,
    pub raw_text: String,
    pub force_unsorted: bool,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub context_text: Option<String>,
    pub observed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PromoteMobileUnsortedNoteInput {
    pub note_id: String,
    pub raw_text: String,
    pub student_ids: Vec<String>,
    pub domain_ids: Vec<String>,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub context_text: Option<String>,
    pub observed_at: Option<String>,
}

// ---------------------------------------------------------------------------
// Pure-Rust Quick-Capture Helpers (zero I/O, safe anywhere)
// ---------------------------------------------------------------------------

#[uniffi::export]
pub fn format_quick_capture_token(kind: MobileAutocompleteTriggerKind, label: String) -> String {
    format_autocomplete_token(kind.into(), &label)
}

#[uniffi::export]
pub fn apply_quick_capture_completion(
    text: String,
    trigger: MobileAutocompleteTrigger,
    completion_value: String,
) -> MobileAutocompleteInsertion {
    apply_autocomplete_completion(&text, &trigger.into(), &completion_value).into()
}

#[uniffi::export]
pub fn resolve_ambiguous_mention_in_text(
    text: String,
    raw_token: String,
    student_short_name: String,
) -> String {
    if raw_token.is_empty() {
        return text;
    }
    let replacement = format_autocomplete_token(AutocompleteTriggerKind::Student, &student_short_name);
    if let Some(pos) = text.find(&raw_token) {
        let mut out = String::with_capacity(text.len() + replacement.len());
        out.push_str(&text[..pos]);
        out.push_str(&replacement);
        out.push_str(&text[pos + raw_token.len()..]);
        out
    } else {
        text
    }
}

// ---------------------------------------------------------------------------
// Mapping Helpers
// ---------------------------------------------------------------------------

fn map_domain(domain: LearningDomain) -> MobileLearningDomain {
    MobileLearningDomain {
        id: domain.id,
        name: domain.name,
        color: domain.color_token,
    }
}

fn map_class_summary(vault: &Vault, class: Class) -> Result<MobileClassSummary, CubbyFfiError> {
    let active_students = vault.list_students(&class.id, false)?;
    Ok(MobileClassSummary {
        id: class.id,
        name: class.name,
        academic_year: class.academic_year,
        coverage_radar_target: u32::try_from(class.coverage_radar_target.max(1)).unwrap_or(3),
        archived: class.archived,
        active_student_count: u32_saturating(active_students.len()),
    })
}

fn map_unsorted_note(note: UnsortedNote) -> MobileUnsortedNote {
    MobileUnsortedNote {
        id: note.id,
        class_id: note.class_id,
        raw_text: note.raw_text,
        source: note.source.into(),
        captured_at: note.captured_at,
        created_at: note.created_at,
        updated_at: note.updated_at,
    }
}

fn map_monthly_report(report: MonthlyReport) -> MobileMonthlyReport {
    MobileMonthlyReport {
        id: report.id,
        class_id: report.class_id,
        student_id: report.student_id,
        period_start: report.period_start,
        period_end: report.period_end,
        period_label: report.period_label,
        status: report.status.into(),
        draft_text: report.draft_text,
        teacher_edited: report.teacher_edited,
        used_observation_ids: report.used_observation_ids,
        created_at: report.created_at,
        updated_at: report.updated_at,
    }
}

fn map_observation(
    obs: Observation,
    student_names_by_id: &HashMap<String, String>,
    domains_by_id: &HashMap<String, MobileLearningDomain>,
) -> MobileObservation {
    let student_names = obs
        .student_ids
        .iter()
        .filter_map(|id| student_names_by_id.get(id).cloned())
        .collect();
    let domains = obs
        .domain_ids
        .iter()
        .filter_map(|id| domains_by_id.get(id).cloned())
        .collect();
    let observed_date = observed_date_prefix(&obs.observed_at);
    MobileObservation {
        id: obs.id,
        class_id: obs.class_id,
        raw_text: obs.raw_text,
        is_quote: obs.is_quote,
        is_milestone: obs.is_milestone,
        starred: obs.starred,
        context_text: obs.context_text,
        observed_at: obs.observed_at,
        observed_date,
        student_ids: obs.student_ids,
        student_names,
        domain_ids: obs.domain_ids,
        domains,
        created_at: obs.created_at,
        updated_at: obs.updated_at,
    }
}

fn build_lookup_maps(
    vault: &Vault,
    class_id: &str,
) -> Result<(HashMap<String, String>, HashMap<String, MobileLearningDomain>, Vec<MobileLearningDomain>), CubbyFfiError> {
    let all_students = vault.list_students(class_id, true)?;
    let student_names_by_id: HashMap<String, String> = all_students
        .into_iter()
        .map(|s| {
            let readable = if s.short_name.trim().is_empty() {
                s.full_name
            } else {
                s.short_name
            };
            (s.id, readable)
        })
        .collect();
    let domains: Vec<MobileLearningDomain> = vault
        .list_learning_domains()?
        .into_iter()
        .map(map_domain)
        .collect();
    let domains_by_id: HashMap<String, MobileLearningDomain> = domains
        .iter()
        .cloned()
        .map(|d| (d.id.clone(), d))
        .collect();
    Ok((student_names_by_id, domains_by_id, domains))
}

fn map_parse_result(
    parse: QuickCaptureParseResult,
    domains: &[MobileLearningDomain],
) -> MobileQuickCaptureParseResult {
    let domain_by_lower: HashMap<String, String> = domains
        .iter()
        .map(|d| (d.name.trim().to_lowercase(), d.id.clone()))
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

    MobileQuickCaptureParseResult {
        raw_text: parse.raw_text,
        body: parse.body,
        student_ids: parse.student_ids,
        matched_mentions: parse
            .matched_mentions
            .into_iter()
            .map(|m| MobileMatchedStudentMention {
                raw_token: m.raw_token,
                student_id: m.student_id,
                readable_name: m.readable_name,
                matched_text: m.matched_text,
                match_source: m.match_source.into(),
                is_prefix: m.is_prefix,
                is_leading: m.is_leading,
            })
            .collect(),
        ambiguous_mentions: parse
            .ambiguous_mentions
            .into_iter()
            .map(|a| MobileAmbiguousMention {
                raw_token: a.raw_token,
                query: a.query,
                candidates: a
                    .candidates
                    .into_iter()
                    .map(|c| MobileAmbiguousStudentCandidate {
                        student_id: c.student_id,
                        short_name: c.short_name,
                        full_name: c.full_name,
                    })
                    .collect(),
            })
            .collect(),
        unmatched_mentions: parse
            .unmatched_mentions
            .into_iter()
            .map(|u| MobileUnmatchedMention {
                raw_token: u.raw_token,
                query: u.query,
            })
            .collect(),
        domain_names: parse.domain_names,
        resolved_domain_ids,
        unmatched_domain_names,
    }
}

struct OpenWindowStats {
    window_start_date: String,
    observation_count: u32,
    quote_count: u32,
}

fn compute_student_open_window_stats(
    vault: &Vault,
    student_id: &str,
    all_student_observations: &[Observation],
    today_date: NaiveDate,
    today_iso: &str,
) -> Result<OpenWindowStats, CubbyFfiError> {
    let fallback_start = (today_date - Duration::days(29))
        .format("%Y-%m-%d")
        .to_string();
    let window_start_date = vault
        .suggest_next_report_period_start(student_id)?
        .unwrap_or(fallback_start);

    let mut observation_count = 0usize;
    let mut quote_count = 0usize;
    for obs in all_student_observations {
        let obs_date = observed_date_prefix(&obs.observed_at);
        if obs_date.as_str() >= window_start_date.as_str() && obs_date.as_str() <= today_iso {
            observation_count += 1;
            if obs.is_quote {
                quote_count += 1;
            }
        }
    }

    Ok(OpenWindowStats {
        window_start_date,
        observation_count: u32_saturating(observation_count),
        quote_count: u32_saturating(quote_count),
    })
}

// ---------------------------------------------------------------------------
// Coarse Read Models
// ---------------------------------------------------------------------------

pub fn build_class_notes_view(
    vault: &Vault,
    requested_class_id: Option<&str>,
    today_override: Option<&str>,
) -> Result<ClassNotesView, CubbyFfiError> {
    let today_date = parse_or_today_date(today_override)?;
    let today_iso = today_date.format("%Y-%m-%d").to_string();

    let raw_active_classes = vault.list_classes(false)?;
    let mut active_classes = Vec::with_capacity(raw_active_classes.len());
    for class in raw_active_classes {
        active_classes.push(map_class_summary(vault, class)?);
    }

    let domains: Vec<MobileLearningDomain> = vault
        .list_learning_domains()?
        .into_iter()
        .map(map_domain)
        .collect();

    let selected_class = requested_class_id
        .and_then(|req| active_classes.iter().find(|c| c.id == req).cloned())
        .or_else(|| active_classes.first().cloned());

    let Some(selected) = selected_class else {
        return Ok(ClassNotesView {
            active_classes,
            selected_class: None,
            today: today_iso,
            coverage_radar: vec![],
            unsorted_notes: vec![],
            unsorted_count: 0,
            observations: vec![],
            students: vec![],
            domains,
        });
    };

    let (student_names_by_id, domains_by_id, _) = build_lookup_maps(vault, &selected.id)?;
    let active_students = vault.list_students(&selected.id, false)?;
    let raw_observations = vault.list_observations(&ListObservationsFilter {
        class_id: selected.id.clone(),
        ..Default::default()
    })?;

    // Group observations by student_id for fast per-student open-window stats
    let mut obs_by_student: HashMap<String, Vec<Observation>> = HashMap::new();
    for obs in &raw_observations {
        for sid in &obs.student_ids {
            obs_by_student
                .entry(sid.clone())
                .or_default()
                .push(obs.clone());
        }
    }

    let target = selected.coverage_radar_target.max(1);
    let mut students = Vec::with_capacity(active_students.len());
    let mut coverage_radar = Vec::with_capacity(active_students.len());

    for student in active_students {
        let student_obs = obs_by_student
            .get(&student.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let stats = compute_student_open_window_stats(
            vault,
            &student.id,
            student_obs,
            today_date,
            &today_iso,
        )?;
        let avatar_local_path = resolve_student_avatar_local_path(vault, &student);
        let below_target = stats.observation_count < target;

        coverage_radar.push(MobileCoverageRadarItem {
            student_id: student.id.clone(),
            short_name: student.short_name.clone(),
            full_name: student.full_name.clone(),
            avatar_color: student.avatar_color.clone(),
            avatar_local_path: avatar_local_path.clone(),
            observation_count: stats.observation_count,
            quote_count: stats.quote_count,
            target,
            below_target,
            window_start_date: stats.window_start_date.clone(),
            window_end_date: today_iso.clone(),
        });

        students.push(MobileStudentSummary {
            id: student.id,
            class_id: student.class_id,
            full_name: student.full_name,
            short_name: student.short_name,
            aliases: student.aliases,
            pronouns: student.pronouns,
            avatar_color: student.avatar_color,
            avatar_local_path,
            active: student.active,
            window_observation_count: stats.observation_count,
            window_quote_count: stats.quote_count,
            window_target: target,
            below_target,
            window_start_date: stats.window_start_date,
        });
    }

    // Surface under-target students first, then lowest count ascending, then short_name ascending.
    coverage_radar.sort_by(|a, b| {
        b.below_target
            .cmp(&a.below_target)
            .then_with(|| a.observation_count.cmp(&b.observation_count))
            .then_with(|| a.short_name.to_lowercase().cmp(&b.short_name.to_lowercase()))
            .then_with(|| a.student_id.cmp(&b.student_id))
    });

    let unsorted_notes: Vec<MobileUnsortedNote> = vault
        .list_unsorted_notes(&selected.id)?
        .into_iter()
        .map(map_unsorted_note)
        .collect();
    let unsorted_count = u32_saturating(unsorted_notes.len());

    let observations: Vec<MobileObservation> = raw_observations
        .into_iter()
        .map(|obs| map_observation(obs, &student_names_by_id, &domains_by_id))
        .collect();

    Ok(ClassNotesView {
        active_classes,
        selected_class: Some(selected),
        today: today_iso,
        coverage_radar,
        unsorted_notes,
        unsorted_count,
        observations,
        students,
        domains,
    })
}

pub fn build_student_timeline_view(
    vault: &Vault,
    student_id: &str,
    today_override: Option<&str>,
) -> Result<StudentTimelineView, CubbyFfiError> {
    let today_date = parse_or_today_date(today_override)?;
    let today_iso = today_date.format("%Y-%m-%d").to_string();

    let student = vault.get_student(student_id)?;
    let class = vault.get_class(&student.class_id)?;
    let target = u32::try_from(class.coverage_radar_target.max(1)).unwrap_or(3);
    let (student_names_by_id, domains_by_id, domains) =
        build_lookup_maps(vault, &student.class_id)?;

    let raw_observations = vault.list_observations(&ListObservationsFilter {
        class_id: student.class_id.clone(),
        student_id: Some(student.id.clone()),
        ..Default::default()
    })?;

    let stats = compute_student_open_window_stats(
        vault,
        &student.id,
        &raw_observations,
        today_date,
        &today_iso,
    )?;
    let avatar_local_path = resolve_student_avatar_local_path(vault, &student);

    let student_summary = MobileStudentSummary {
        id: student.id.clone(),
        class_id: student.class_id.clone(),
        full_name: student.full_name,
        short_name: student.short_name,
        aliases: student.aliases,
        pronouns: student.pronouns,
        avatar_color: student.avatar_color,
        avatar_local_path,
        active: student.active,
        window_observation_count: stats.observation_count,
        window_quote_count: stats.quote_count,
        window_target: target,
        below_target: stats.observation_count < target,
        window_start_date: stats.window_start_date,
    };

    let observations = raw_observations
        .into_iter()
        .map(|obs| map_observation(obs, &student_names_by_id, &domains_by_id))
        .collect();

    let monthly_reports = vault
        .list_monthly_reports(&ListMonthlyReportsFilter {
            student_id: Some(student.id),
            ..Default::default()
        })?
        .into_iter()
        .map(map_monthly_report)
        .collect();

    Ok(StudentTimelineView {
        student: student_summary,
        observations,
        monthly_reports,
        domains,
    })
}

// ---------------------------------------------------------------------------
// Quick-Capture Parser & Autocomplete Queries
// ---------------------------------------------------------------------------

pub fn parse_quick_capture_view(
    vault: &Vault,
    class_id: &str,
    raw_text: &str,
) -> Result<MobileQuickCaptureParseResult, CubbyFfiError> {
    let parse = vault.parse_quick_capture_for_class(class_id, raw_text)?;
    let domains: Vec<MobileLearningDomain> = vault
        .list_learning_domains()?
        .into_iter()
        .map(map_domain)
        .collect();
    Ok(map_parse_result(parse, &domains))
}

pub fn build_quick_capture_autocomplete(
    vault: &Vault,
    class_id: &str,
    text: &str,
    cursor_byte: u32,
) -> Result<MobileAutocompleteState, CubbyFfiError> {
    let Some(trigger) = detect_autocomplete_trigger(text, cursor_byte as usize) else {
        return Ok(MobileAutocompleteState {
            trigger: None,
            suggestions: vec![],
        });
    };

    let needle = trigger.query.trim().to_lowercase();
    let suggestions = match trigger.kind {
        AutocompleteTriggerKind::Student => {
            let students = vault.list_students(class_id, false)?;
            let mut scored: Vec<(u8, String, MobileAutocompleteSuggestion)> = Vec::new();
            for s in students {
                let short_lower = s.short_name.to_lowercase();
                let full_lower = s.full_name.to_lowercase();
                let alias_match = s.aliases.iter().find_map(|a| {
                    let al = a.to_lowercase();
                    if needle.is_empty() || al.starts_with(&needle) {
                        Some((1u8, a.clone()))
                    } else if al.contains(&needle) {
                        Some((2u8, a.clone()))
                    } else {
                        None
                    }
                });

                let rank = if needle.is_empty() {
                    0u8
                } else if short_lower.starts_with(&needle) || full_lower.starts_with(&needle) {
                    0u8
                } else if let Some((r, _)) = &alias_match {
                    *r
                } else if short_lower.contains(&needle) || full_lower.contains(&needle) {
                    2u8
                } else {
                    continue;
                };

                let subtitle = if s.full_name.eq_ignore_ascii_case(&s.short_name) {
                    None
                } else {
                    Some(s.full_name.clone())
                };
                scored.push((
                    rank,
                    short_lower,
                    MobileAutocompleteSuggestion {
                        id: s.id,
                        label: s.short_name.clone(),
                        subtitle,
                        completion_value: s.short_name,
                        color: Some(s.avatar_color),
                    },
                ));
            }
            scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            scored.into_iter().map(|(_, _, item)| item).collect()
        }
        AutocompleteTriggerKind::Domain => {
            let domains = vault.list_learning_domains()?;
            let mut scored: Vec<(u8, String, MobileAutocompleteSuggestion)> = Vec::new();
            for d in domains {
                let lower = d.name.to_lowercase();
                let rank = if needle.is_empty() || lower.starts_with(&needle) {
                    0u8
                } else if lower.contains(&needle) {
                    1u8
                } else {
                    continue;
                };
                scored.push((
                    rank,
                    lower,
                    MobileAutocompleteSuggestion {
                        id: d.id,
                        label: d.name.clone(),
                        subtitle: None,
                        completion_value: d.name,
                        color: Some(d.color_token),
                    },
                ));
            }
            scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            scored.into_iter().map(|(_, _, item)| item).collect()
        }
    };

    Ok(MobileAutocompleteState {
        trigger: Some(trigger.into()),
        suggestions,
    })
}

// ---------------------------------------------------------------------------
// Mutations
// ---------------------------------------------------------------------------

fn derive_unique_short_name(full_name: &str, used_lower: &mut HashSet<String>) -> String {
    let parts: Vec<&str> = full_name.split_whitespace().collect();
    let first = parts.first().copied().unwrap_or(full_name);
    if used_lower.insert(first.to_lowercase()) {
        return first.to_string();
    }
    if parts.len() >= 2 {
        if let Some(last_initial) = parts.last().and_then(|p| p.chars().next()) {
            let with_initial = format!("{first} {last_initial}.");
            if used_lower.insert(with_initial.to_lowercase()) {
                return with_initial;
            }
        }
    }
    if used_lower.insert(full_name.to_lowercase()) {
        return full_name.to_string();
    }
    for n in 2usize.. {
        let candidate = format!("{first} {n}");
        if used_lower.insert(candidate.to_lowercase()) {
            return candidate;
        }
    }
    unreachable!("unbounded disambiguation counter")
}

fn seed_starter_report_sections(vault: &mut Vault, class_id: &str) -> Result<(), CubbyFfiError> {
    let domains = vault.list_learning_domains()?;
    let matching_ids = |keywords: &[&str]| -> Vec<String> {
        domains
            .iter()
            .filter(|d| {
                let lower = d.name.to_lowercase();
                keywords.iter().any(|kw| lower.contains(kw))
            })
            .map(|d| d.id.clone())
            .collect()
    };

    let starters: [(&str, &[&str]); 4] = [
        ("Overview", &[]),
        ("Social & Self-Help", &["social", "self-help", "self help"]),
        ("Motor Skills", &["motor"]),
        (
            "Language & Inquiry",
            &["language", "inquiry", "numeracy", "reading", "phonics"],
        ),
    ];

    for (idx, (name, keywords)) in starters.iter().enumerate() {
        let domain_ids = if keywords.is_empty() {
            vec![]
        } else {
            matching_ids(keywords)
        };
        vault.create_report_section(CreateReportSectionInput {
            class_id: class_id.to_string(),
            name: (*name).to_string(),
            sort_order: Some(idx as i64),
            domain_ids,
        })?;
    }
    Ok(())
}

pub fn create_class(
    vault: &mut Vault,
    input: CreateMobileClassInput,
) -> Result<MobileClassSummary, CubbyFfiError> {
    let class = vault.create_class(CreateClassInput {
        name: input.name,
        academic_year: input.academic_year,
        coverage_radar_target: input.coverage_radar_target.map(i64::from),
    })?;

    seed_starter_report_sections(vault, &class.id)?;

    let mut used_short_names = HashSet::new();
    for (idx, raw_name) in input.initial_student_names.into_iter().enumerate() {
        let trimmed = raw_name.trim();
        if trimmed.is_empty() {
            continue;
        }
        let short_name = derive_unique_short_name(trimmed, &mut used_short_names);
        let color = STARTER_AVATAR_COLORS[idx % STARTER_AVATAR_COLORS.len()].to_string();
        vault.create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: trimmed.to_string(),
            short_name,
            aliases: vec![],
            pronouns: None,
            avatar_color: Some(color),
            face_consent: Some(false),
        })?;
    }

    map_class_summary(vault, class)
}

pub fn create_observation(
    vault: &mut Vault,
    input: CreateMobileObservationInput,
) -> Result<MobileObservation, CubbyFfiError> {
    let obs = vault.create_observation(CreateObservationInput {
        class_id: input.class_id.clone(),
        raw_text: input.raw_text,
        student_ids: input.student_ids,
        domain_ids: input.domain_ids,
        is_quote: input.is_quote,
        is_milestone: input.is_milestone,
        starred: input.starred,
        context_text: input.context_text,
        observed_at: input.observed_at,
    })?;
    let (student_names_by_id, domains_by_id, _) = build_lookup_maps(vault, &obs.class_id)?;
    Ok(map_observation(obs, &student_names_by_id, &domains_by_id))
}

pub fn update_observation(
    vault: &mut Vault,
    input: UpdateMobileObservationInput,
) -> Result<MobileObservation, CubbyFfiError> {
    let obs = vault.update_observation(UpdateObservationInput {
        id: input.id,
        raw_text: input.raw_text,
        student_ids: input.student_ids,
        domain_ids: input.domain_ids,
        is_quote: input.is_quote,
        is_milestone: input.is_milestone,
        starred: input.starred,
        context_text: input.context_text,
        clear_context_text: input.clear_context_text,
        observed_at: input.observed_at,
    })?;
    let (student_names_by_id, domains_by_id, _) = build_lookup_maps(vault, &obs.class_id)?;
    Ok(map_observation(obs, &student_names_by_id, &domains_by_id))
}

pub fn delete_observation(
    vault: &mut Vault,
    observation_id: String,
) -> Result<(), CubbyFfiError> {
    vault.delete_observation(&observation_id)?;
    Ok(())
}

pub fn capture_quick_note(
    vault: &mut Vault,
    input: CaptureMobileQuickNoteInput,
) -> Result<MobileQuickCaptureOutcome, CubbyFfiError> {
    let trimmed = input.raw_text.trim();
    if trimmed.is_empty() {
        return Err(CubbyFfiError::Validation {
            message: "Quick-capture note cannot be empty.".to_string(),
        });
    }

    let parse = parse_quick_capture_view(vault, &input.class_id, &input.raw_text)?;
    let unmatched_domain_names = parse.unmatched_domain_names.clone();

    if input.force_unsorted {
        let note = vault.create_unsorted_note(CreateUnsortedNoteInput {
            class_id: input.class_id,
            raw_text: trimmed.to_string(),
            source: UnsortedNoteSource::QuickCapture,
            captured_at: input.observed_at,
        })?;
        return Ok(MobileQuickCaptureOutcome::CreatedUnsortedNote {
            unsorted_note: map_unsorted_note(note),
            parse,
            unmatched_domain_names,
        });
    }

    if !parse.ambiguous_mentions.is_empty() {
        let tokens: Vec<String> = parse
            .ambiguous_mentions
            .iter()
            .map(|m| m.raw_token.clone())
            .collect();
        return Err(CubbyFfiError::Validation {
            message: format!(
                "Resolve ambiguous student mention(s) ({}) before saving, or switch to Unsorted mode.",
                tokens.join(", ")
            ),
        });
    }

    if !parse.unmatched_mentions.is_empty() {
        let tokens: Vec<String> = parse
            .unmatched_mentions
            .iter()
            .map(|m| m.raw_token.clone())
            .collect();
        return Err(CubbyFfiError::Validation {
            message: format!(
                "Unrecognized student mention(s) ({}). Pick a student or switch to Unsorted mode.",
                tokens.join(", ")
            ),
        });
    }

    let body = if parse.body.trim().is_empty() {
        trimmed.to_string()
    } else {
        parse.body.clone()
    };

    let obs = vault.create_observation(CreateObservationInput {
        class_id: input.class_id.clone(),
        raw_text: body,
        student_ids: parse.student_ids.clone(),
        domain_ids: parse.resolved_domain_ids.clone(),
        is_quote: input.is_quote,
        is_milestone: input.is_milestone,
        starred: input.starred,
        context_text: input.context_text,
        observed_at: input.observed_at,
    })?;
    let (student_names_by_id, domains_by_id, _) = build_lookup_maps(vault, &obs.class_id)?;
    let observation = map_observation(obs, &student_names_by_id, &domains_by_id);

    Ok(MobileQuickCaptureOutcome::CreatedObservation {
        observation,
        parse,
        unmatched_domain_names,
    })
}

pub fn promote_unsorted_note(
    vault: &mut Vault,
    input: PromoteMobileUnsortedNoteInput,
) -> Result<MobileObservation, CubbyFfiError> {
    let created = vault.triage_unsorted_note(
        &input.note_id,
        vec![TriageObservationDraft {
            raw_text: input.raw_text,
            student_ids: input.student_ids,
            domain_ids: input.domain_ids,
            is_quote: input.is_quote,
            is_milestone: input.is_milestone,
            starred: input.starred,
            context_text: input.context_text,
            observed_at: input.observed_at,
        }],
    )?;
    let first = created.into_iter().next().ok_or_else(|| CubbyFfiError::Internal {
        message: "Triaging unsorted note produced zero observations.".to_string(),
    })?;
    let (student_names_by_id, domains_by_id, _) = build_lookup_maps(vault, &first.class_id)?;
    Ok(map_observation(first, &student_names_by_id, &domains_by_id))
}

pub fn dismiss_unsorted_note(vault: &mut Vault, note_id: String) -> Result<(), CubbyFfiError> {
    vault.dismiss_unsorted_note(&note_id)?;
    Ok(())
}
