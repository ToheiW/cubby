use std::collections::{HashMap, HashSet};

use chrono::{Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::protocol::{
    JsonRpcError, ResourceContents, ResourceDefinition, ToolAnnotations, ToolCallResult,
    ToolDefinition,
};
use crate::vault::{
    Class, CollationGroupType, CoverageRadarWindow, CreateCollationGroupInput,
    CreateObservationInput, CreateUnsortedNoteInput, LearningDomain, ListMonthlyReportsFilter,
    ListObservationsFilter, MonthlyReportStatus, Observation, OpenCoverageRadarInput,
    ReportSection, Student, TriageObservationDraft, UnsortedNoteSource, UpdateCollationGroupInput,
    UpdateMonthlyReportInput, UpdateObservationInput, Vault, VaultError,
};

pub const CLASSROOM_ROSTER_URI: &str = "vault://classroom/roster";

pub const CLASSROOM_TOOL_NAMES: &[&str] = &[
    "get_classroom_roster",
    "get_coverage_radar",
    "list_observations",
    "list_unsorted_notes",
    "list_monthly_reports",
    "get_monthly_report",
    "list_photo_activities",
    "get_semester_photo_report_summary",
    "create_observation",
    "update_observation",
    "capture_unsorted_note",
    "triage_unsorted_note",
    "upsert_collation_group",
    "save_monthly_report_draft",
    "delete_observation",
    "dismiss_unsorted_note",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClassroomOverviewSummary {
    pub active_class_id: Option<String>,
    pub active_class_name: Option<String>,
    pub active_class_count: usize,
    pub active_student_count: usize,
    pub under_target_student_count: usize,
    pub waiting_unsorted_note_count: usize,
    pub open_monthly_report_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpClassSummary {
    pub id: String,
    pub name: String,
    pub academic_year: Option<String>,
    pub coverage_radar_target: i64,
    pub archived: bool,
}

impl From<Class> for McpClassSummary {
    fn from(class: Class) -> Self {
        Self {
            id: class.id,
            name: class.name,
            academic_year: class.academic_year,
            coverage_radar_target: class.coverage_radar_target,
            archived: class.archived,
        }
    }
}

/// Sanitized Student view for MCP — strictly omits `face_consent`, `avatar_relative_path`,
/// `avatar_sha256`, and all biometric/photo-tag fields.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpStudent {
    pub id: String,
    pub class_id: String,
    pub full_name: String,
    pub short_name: String,
    pub aliases: Vec<String>,
    pub pronouns: Option<String>,
    pub avatar_color: String,
    pub active: bool,
}

impl From<Student> for McpStudent {
    fn from(student: Student) -> Self {
        Self {
            id: student.id,
            class_id: student.class_id,
            full_name: student.full_name,
            short_name: student.short_name,
            aliases: student.aliases,
            pronouns: student.pronouns,
            avatar_color: student.avatar_color,
            active: student.active,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpLearningDomain {
    pub id: String,
    pub name: String,
    pub color_token: String,
    /// Whether Observations tagged with this domain feed AI planning (`get_planning_insights`).
    pub include_in_planning: bool,
}

impl From<LearningDomain> for McpLearningDomain {
    fn from(domain: LearningDomain) -> Self {
        Self {
            id: domain.id,
            name: domain.name,
            color_token: domain.color_token,
            include_in_planning: domain.include_in_planning,
        }
    }
}

/// The active Class plus a lightweight Class Pulse summary (details via `get_planning_insights`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpActiveClassSummary {
    #[serde(flatten)]
    pub class: McpClassSummary,
    pub has_class_pulse: bool,
    pub class_pulse_age_days: Option<i64>,
    pub active_theme_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpReportSection {
    pub id: String,
    pub class_id: String,
    pub name: String,
    pub sort_order: i64,
    pub domain_ids: Vec<String>,
    pub domain_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpClassroomRosterPayload {
    pub active_class: Option<McpActiveClassSummary>,
    pub classes: Vec<McpClassSummary>,
    pub students: Vec<McpStudent>,
    pub learning_domains: Vec<McpLearningDomain>,
    pub report_sections: Vec<McpReportSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct StudentCoverageRadarItem {
    student_id: String,
    short_name: String,
    full_name: String,
    active: bool,
    window_start: String,
    window_end: String,
    observation_count: usize,
    quote_count: usize,
    target: usize,
    below_target: bool,
}

pub fn build_classroom_overview_summary(
    vault: &Vault,
) -> Result<ClassroomOverviewSummary, VaultError> {
    let active_classes = vault.list_classes(false)?;
    let active_class_count = active_classes.len();
    let Some(active_class) = active_classes.into_iter().next() else {
        return Ok(ClassroomOverviewSummary {
            active_class_id: None,
            active_class_name: None,
            active_class_count: 0,
            active_student_count: 0,
            under_target_student_count: 0,
            waiting_unsorted_note_count: 0,
            open_monthly_report_count: 0,
        });
    };

    let today_iso = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let radar = vault.get_open_coverage_radar(OpenCoverageRadarInput {
        class_id: active_class.id.clone(),
        window: CoverageRadarWindow::SinceLastReport,
        as_of_date: Some(today_iso),
        include_inactive: false,
    })?;
    let active_student_count = radar.students.len();
    let under_target_student_count = radar.students.iter().filter(|item| item.below_target).count();
    let waiting_unsorted_note_count = vault.list_unsorted_notes(&active_class.id)?.len();
    let open_monthly_report_count = vault
        .list_monthly_reports(&ListMonthlyReportsFilter {
            class_id: Some(active_class.id.clone()),
            ..Default::default()
        })?
        .into_iter()
        .filter(|report| report.status != MonthlyReportStatus::Done)
        .count();

    Ok(ClassroomOverviewSummary {
        active_class_id: Some(active_class.id),
        active_class_name: Some(active_class.name),
        active_class_count,
        active_student_count,
        under_target_student_count,
        waiting_unsorted_note_count,
        open_monthly_report_count,
    })
}

pub fn resource_definitions() -> Vec<ResourceDefinition> {
    vec![ResourceDefinition {
        uri: CLASSROOM_ROSTER_URI.to_string(),
        name: "Classroom Roster".to_string(),
        description: "Active Class roster (active Students without biometric or face_consent fields), Vault Learning Domains, and Class Report Sections.".to_string(),
        mime_type: "application/json".to_string(),
    }]
}

pub fn read_resource(vault: &Vault, uri: &str) -> Option<Result<ResourceContents, JsonRpcError>> {
    if uri != CLASSROOM_ROSTER_URI {
        return None;
    }

    let result = build_roster_payload(vault, None, false, false)
        .map_err(|err| JsonRpcError::internal_error(format!("Failed to read classroom roster: {err}")))
        .and_then(|payload| {
            serde_json::to_string_pretty(&payload).map_err(|err| {
                JsonRpcError::internal_error(format!("Failed to serialize classroom roster: {err}"))
            })
        })
        .map(|text| ResourceContents {
            uri: CLASSROOM_ROSTER_URI.to_string(),
            mime_type: "application/json".to_string(),
            text,
        });

    Some(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CoverageWindow {
    SinceLastReport,
    Last30Days,
    Last14Days,
    Custom,
}

fn compute_student_coverage_items(
    vault: &Vault,
    class: &Class,
    window: CoverageWindow,
    custom_date_from: Option<NaiveDate>,
    date_to: NaiveDate,
    include_inactive: bool,
) -> Result<Vec<StudentCoverageRadarItem>, VaultError> {
    let target = class.coverage_radar_target.max(1) as usize;
    let students = vault.list_students(&class.id, include_inactive)?;
    let date_to_iso = date_to.format("%Y-%m-%d").to_string();
    let fallback_30_start = (date_to - Duration::days(29)).format("%Y-%m-%d").to_string();
    let last_14_start = (date_to - Duration::days(13)).format("%Y-%m-%d").to_string();

    let mut items = Vec::with_capacity(students.len());
    for student in students {
        let window_start = match window {
            CoverageWindow::SinceLastReport => vault
                .latest_completed_report_window_start(&student.id)?
                .unwrap_or_else(|| fallback_30_start.clone()),
            CoverageWindow::Last30Days => fallback_30_start.clone(),
            CoverageWindow::Last14Days => last_14_start.clone(),
            CoverageWindow::Custom => custom_date_from
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_else(|| fallback_30_start.clone()),
        };

        let (observation_count, quote_count) = if window_start > date_to_iso {
            (0, 0)
        } else {
            let obs = vault.list_observations(&ListObservationsFilter {
                class_id: class.id.clone(),
                student_id: Some(student.id.clone()),
                date_from: Some(window_start.clone()),
                date_to: Some(date_to_iso.clone()),
                ..Default::default()
            })?;
            let quotes = obs.iter().filter(|o| o.is_quote).count();
            (obs.len(), quotes)
        };

        items.push(StudentCoverageRadarItem {
            student_id: student.id,
            short_name: student.short_name,
            full_name: student.full_name,
            active: student.active,
            window_start,
            window_end: date_to_iso.clone(),
            observation_count,
            quote_count,
            target,
            below_target: observation_count < target,
        });
    }

    items.sort_by(|a, b| {
        b.below_target
            .cmp(&a.below_target)
            .then_with(|| a.observation_count.cmp(&b.observation_count))
            .then_with(|| {
                a.short_name
                    .to_lowercase()
                    .cmp(&b.short_name.to_lowercase())
            })
            .then_with(|| a.student_id.cmp(&b.student_id))
    });

    Ok(items)
}

fn build_roster_payload(
    vault: &Vault,
    requested_class_id: Option<&str>,
    include_inactive: bool,
    include_archived_classes: bool,
) -> Result<McpClassroomRosterPayload, VaultError> {
    let classes = vault.list_classes(include_archived_classes)?;
    let selected_class = match requested_class_id {
        Some(class_id) => Some(vault.get_class(class_id)?),
        None => vault.list_classes(false)?.into_iter().next(),
    };

    let domains = vault.list_learning_domains()?;
    let domain_name_by_id: HashMap<String, String> = domains
        .iter()
        .map(|d| (d.id.clone(), d.name.clone()))
        .collect();

    let (students, report_sections) = if let Some(ref class) = selected_class {
        let students = vault
            .list_students(&class.id, include_inactive)?
            .into_iter()
            .map(McpStudent::from)
            .collect();
        let sections = vault
            .list_report_sections(&class.id)?
            .into_iter()
            .map(|section| map_report_section(section, &domain_name_by_id))
            .collect();
        (students, sections)
    } else {
        (Vec::new(), Vec::new())
    };

    let active_class = match selected_class {
        Some(class) => {
            let pulse = vault.get_class_pulse_at(&class.id, chrono::Utc::now())?;
            Some(McpActiveClassSummary {
                has_class_pulse: pulse
                    .as_ref()
                    .is_some_and(|p| !p.body_markdown.trim().is_empty()),
                class_pulse_age_days: pulse.as_ref().map(|p| p.age_days),
                active_theme_name: pulse
                    .as_ref()
                    .and_then(|p| p.active_theme.as_ref().map(|t| t.name.clone())),
                class: McpClassSummary::from(class),
            })
        }
        None => None,
    };

    Ok(McpClassroomRosterPayload {
        active_class,
        classes: classes.into_iter().map(McpClassSummary::from).collect(),
        students,
        learning_domains: domains.into_iter().map(McpLearningDomain::from).collect(),
        report_sections,
    })
}

fn map_report_section(
    section: ReportSection,
    domain_name_by_id: &HashMap<String, String>,
) -> McpReportSection {
    let domain_names = section
        .domain_ids
        .iter()
        .filter_map(|id| domain_name_by_id.get(id).cloned())
        .collect();
    McpReportSection {
        id: section.id,
        class_id: section.class_id,
        name: section.name,
        sort_order: section.sort_order,
        domain_ids: section.domain_ids,
        domain_names,
    }
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    let mut defs = vec![
        get_classroom_roster_tool_definition(),
        get_coverage_radar_tool_definition(),
        list_observations_tool_definition(),
        list_unsorted_notes_tool_definition(),
        list_monthly_reports_tool_definition(),
        get_monthly_report_tool_definition(),
    ];
    defs.extend(crate::mcp::photo_coverage::tool_definitions());
    defs.extend([
        create_observation_tool_definition(),
        update_observation_tool_definition(),
        capture_unsorted_note_tool_definition(),
        triage_unsorted_note_tool_definition(),
        upsert_collation_group_tool_definition(),
        save_monthly_report_draft_tool_definition(),
        delete_observation_tool_definition(),
        dismiss_unsorted_note_tool_definition(),
    ]);
    defs
}

pub fn call_tool(vault: &mut Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    if let Some(result) = crate::mcp::photo_coverage::call_tool(vault, name, arguments.clone()) {
        return Some(result);
    }
    match name {
        "get_classroom_roster" => Some(handle_get_classroom_roster(vault, arguments)),
        "get_coverage_radar" => Some(handle_get_coverage_radar(vault, arguments)),
        "list_observations" => Some(handle_list_observations(vault, arguments)),
        "list_unsorted_notes" => Some(handle_list_unsorted_notes(vault, arguments)),
        "list_monthly_reports" => Some(handle_list_monthly_reports(vault, arguments)),
        "get_monthly_report" => Some(handle_get_monthly_report(vault, arguments)),
        "create_observation" => Some(handle_create_observation(vault, arguments)),
        "update_observation" => Some(handle_update_observation(vault, arguments)),
        "capture_unsorted_note" => Some(handle_capture_unsorted_note(vault, arguments)),
        "triage_unsorted_note" => Some(handle_triage_unsorted_note(vault, arguments)),
        "upsert_collation_group" => Some(handle_upsert_collation_group(vault, arguments)),
        "save_monthly_report_draft" => Some(handle_save_monthly_report_draft(vault, arguments)),
        "delete_observation" => Some(handle_delete_observation(vault, arguments)),
        "dismiss_unsorted_note" => Some(handle_dismiss_unsorted_note(vault, arguments)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

pub(crate) fn resolve_target_class(
    vault: &Vault,
    requested_class_id: Option<&str>,
) -> Result<Class, ToolCallResult> {
    match requested_class_id {
        Some(class_id) => vault
            .get_class(class_id)
            .map_err(|err| ToolCallResult::error(format!("Failed to load Class '{class_id}': {err}"))),
        None => vault
            .list_classes(false)
            .map_err(|err| ToolCallResult::error(format!("Failed to list Classes: {err}")))?
            .into_iter()
            .next()
            .ok_or_else(|| {
                ToolCallResult::error(
                    "No active Class found in this Vault. Create a Class on Desktop or iPhone first.",
                )
            }),
    }
}

fn parse_iso_date(label: &str, value: &str) -> Result<NaiveDate, ToolCallResult> {
    let trimmed = value.trim();
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m-%d").to_string() == trimmed)
        .ok_or_else(|| {
            ToolCallResult::error(format!(
                "Invalid {label}: expected YYYY-MM-DD, got '{trimmed}'"
            ))
        })
}

fn parse_report_status(value: &str) -> Result<MonthlyReportStatus, ToolCallResult> {
    match value.trim() {
        "todo" => Ok(MonthlyReportStatus::Todo),
        "draft" => Ok(MonthlyReportStatus::Draft),
        "done" => Ok(MonthlyReportStatus::Done),
        other => Err(ToolCallResult::error(format!(
            "Invalid Monthly Report status '{other}': expected 'todo', 'draft', or 'done'."
        ))),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpObservationView {
    id: String,
    class_id: String,
    raw_text: String,
    student_ids: Vec<String>,
    student_names: Vec<String>,
    domain_ids: Vec<String>,
    domain_names: Vec<String>,
    is_quote: bool,
    is_milestone: bool,
    starred: bool,
    context_text: Option<String>,
    observed_at: String,
    created_at: String,
    updated_at: String,
}

fn hydrate_observation(
    obs: Observation,
    student_names: &HashMap<String, String>,
    domain_names: &HashMap<String, String>,
) -> McpObservationView {
    let resolved_students = obs
        .student_ids
        .iter()
        .map(|id| student_names.get(id).cloned().unwrap_or_else(|| id.clone()))
        .collect();
    let resolved_domains = obs
        .domain_ids
        .iter()
        .map(|id| domain_names.get(id).cloned().unwrap_or_else(|| id.clone()))
        .collect();
    McpObservationView {
        id: obs.id,
        class_id: obs.class_id,
        raw_text: obs.raw_text,
        student_ids: obs.student_ids,
        student_names: resolved_students,
        domain_ids: obs.domain_ids,
        domain_names: resolved_domains,
        is_quote: obs.is_quote,
        is_milestone: obs.is_milestone,
        starred: obs.starred,
        context_text: obs.context_text,
        observed_at: obs.observed_at,
        created_at: obs.created_at,
        updated_at: obs.updated_at,
    }
}

fn build_name_maps(
    vault: &Vault,
    class_id: &str,
) -> Result<(HashMap<String, String>, HashMap<String, String>), VaultError> {
    let students = vault
        .list_students(class_id, true)?
        .into_iter()
        .map(|s| {
            let name = if s.short_name.trim().is_empty() {
                s.full_name
            } else {
                s.short_name
            };
            (s.id, name)
        })
        .collect();
    let domains = vault
        .list_learning_domains()?
        .into_iter()
        .map(|d| (d.id, d.name))
        .collect();
    Ok((students, domains))
}

// ---------------------------------------------------------------------------
// Read-Only Tool Definitions & Handlers
// ---------------------------------------------------------------------------

fn get_classroom_roster_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_classroom_roster".to_string(),
        description: "Return the active Class (or a specified class_id), its Students (omitting face_consent and all biometric/photo fields), Vault Learning Domains (with includeInPlanning), and Class Report Sections. The active Class also carries a lightweight Class Pulse summary (hasClassPulse, classPulseAgeDays, activeThemeName); call get_planning_insights for the full Class Pulse.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "include_inactive": {
                    "type": "boolean",
                    "description": "When true, includes archived/inactive Students. Defaults to false."
                },
                "include_archived_classes": {
                    "type": "boolean",
                    "description": "When true, includes archived Classes in the classes list. Defaults to false."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetClassroomRosterArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    include_inactive: bool,
    #[serde(default)]
    include_archived_classes: bool,
}

fn handle_get_classroom_roster(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetClassroomRosterArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid get_classroom_roster arguments: {err}"));
        }
    };
    match build_roster_payload(
        vault,
        args.class_id.as_deref(),
        args.include_inactive,
        args.include_archived_classes,
    ) {
        Ok(payload) => ToolCallResult::json(&payload),
        Err(err) => ToolCallResult::error(format!("Failed to load classroom roster: {err}")),
    }
}

fn get_coverage_radar_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_coverage_radar".to_string(),
        description: "Return the Class Coverage Radar comparing each Student's Observation and Quote counts against the Class target. Defaults to each Student's open reporting window ('since_last_report', falling back to the last 30 days if they have no prior Monthly Report), with under-target Students sorted first.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "window": {
                    "type": "string",
                    "enum": ["since_last_report", "last_30_days", "last_14_days", "custom"],
                    "description": "Coverage window mode. Defaults to 'since_last_report'."
                },
                "date_from": {
                    "type": "string",
                    "description": "Optional inclusive start date (YYYY-MM-DD); required when window='custom'."
                },
                "date_to": {
                    "type": "string",
                    "description": "Optional inclusive end date (YYYY-MM-DD). Defaults to today."
                },
                "include_inactive": {
                    "type": "boolean",
                    "description": "When true, includes inactive/archived Students. Defaults to false."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetCoverageRadarArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    window: Option<String>,
    #[serde(default)]
    date_from: Option<String>,
    #[serde(default)]
    date_to: Option<String>,
    #[serde(default)]
    include_inactive: bool,
}

fn handle_get_coverage_radar(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetCoverageRadarArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid get_coverage_radar arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };
    let date_to = match args.date_to.as_deref() {
        Some(raw) => match parse_iso_date("date_to", raw) {
            Ok(d) => d,
            Err(err) => return err,
        },
        None => Local::now().date_naive(),
    };
    let (window, window_label) = match args.window.as_deref() {
        None if args.date_from.is_some() => (CoverageWindow::Custom, "custom"),
        None | Some("since_last_report") => (CoverageWindow::SinceLastReport, "since_last_report"),
        Some("last_30_days") => (CoverageWindow::Last30Days, "last_30_days"),
        Some("last_14_days") => (CoverageWindow::Last14Days, "last_14_days"),
        Some("custom") => (CoverageWindow::Custom, "custom"),
        Some(other) => {
            return ToolCallResult::error(format!(
                "Invalid window '{other}': expected 'since_last_report', 'last_30_days', 'last_14_days', or 'custom'."
            ));
        }
    };
    let custom_date_from = if window == CoverageWindow::Custom {
        let Some(raw) = args.date_from.as_deref() else {
            return ToolCallResult::error("window='custom' requires date_from (YYYY-MM-DD).");
        };
        let parsed = match parse_iso_date("date_from", raw) {
            Ok(d) => d,
            Err(err) => return err,
        };
        if parsed > date_to {
            return ToolCallResult::error(format!(
                "date_to ({date_to}) cannot be earlier than date_from ({parsed})."
            ));
        }
        Some(parsed)
    } else {
        None
    };

    let date_to_iso = date_to.format("%Y-%m-%d").to_string();
    let (students, whole_class_observation_count, date_from_out) = match window {
        CoverageWindow::SinceLastReport
        | CoverageWindow::Last30Days
        | CoverageWindow::Last14Days => {
            let core_window = match window {
                CoverageWindow::SinceLastReport => CoverageRadarWindow::SinceLastReport,
                CoverageWindow::Last30Days => CoverageRadarWindow::Last30Days,
                CoverageWindow::Last14Days => CoverageRadarWindow::Last14Days,
                CoverageWindow::Custom => unreachable!(),
            };
            let radar = match vault.get_open_coverage_radar(OpenCoverageRadarInput {
                class_id: class.id.clone(),
                window: core_window,
                as_of_date: Some(date_to_iso.clone()),
                include_inactive: args.include_inactive,
            }) {
                Ok(r) => r,
                Err(err) => {
                    return ToolCallResult::error(format!(
                        "Failed to compute coverage radar: {err}"
                    ));
                }
            };
            let items: Vec<StudentCoverageRadarItem> = radar
                .students
                .into_iter()
                .map(|s| StudentCoverageRadarItem {
                    student_id: s.student_id,
                    short_name: s.short_name,
                    full_name: s.full_name,
                    active: s.active,
                    window_start: s.window_start,
                    window_end: s.window_end,
                    observation_count: s.observation_count,
                    quote_count: s.quote_count,
                    target: s.target,
                    below_target: s.below_target,
                })
                .collect();
            let date_from_out = match core_window {
                CoverageRadarWindow::SinceLastReport => None,
                CoverageRadarWindow::Last30Days => {
                    Some((date_to - Duration::days(29)).format("%Y-%m-%d").to_string())
                }
                CoverageRadarWindow::Last14Days => {
                    Some((date_to - Duration::days(13)).format("%Y-%m-%d").to_string())
                }
            };
            (items, radar.whole_class_observation_count, date_from_out)
        }
        CoverageWindow::Custom => {
            let items = match compute_student_coverage_items(
                vault,
                &class,
                window,
                custom_date_from,
                date_to,
                args.include_inactive,
            ) {
                Ok(items) => items,
                Err(err) => {
                    return ToolCallResult::error(format!(
                        "Failed to compute coverage radar: {err}"
                    ));
                }
            };
            let whole_class_from = custom_date_from
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_else(|| (date_to - Duration::days(29)).format("%Y-%m-%d").to_string());
            let whole_class_count = if whole_class_from > date_to_iso {
                0
            } else {
                match vault.list_observations(&ListObservationsFilter {
                    class_id: class.id.clone(),
                    whole_class_only: true,
                    date_from: Some(whole_class_from.clone()),
                    date_to: Some(date_to_iso.clone()),
                    ..Default::default()
                }) {
                    Ok(obs) => obs.len(),
                    Err(err) => {
                        return ToolCallResult::error(format!(
                            "Failed to count whole-class observations: {err}"
                        ));
                    }
                }
            };
            (items, whole_class_count, Some(whole_class_from))
        }
    };

    let under_target_count = students.iter().filter(|s| s.below_target).count();

    ToolCallResult::json(&json!({
        "classId": class.id,
        "className": class.name,
        "window": window_label,
        "target": class.coverage_radar_target.max(1),
        "dateFrom": date_from_out,
        "dateTo": date_to_iso,
        "wholeClassObservationCount": whole_class_observation_count,
        "underTargetCount": under_target_count,
        "students": students,
    }))
}

fn list_observations_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_observations".to_string(),
        description: "List and filter Classroom Observations for a Class (defaults to the active Class) by student_id, whole_class_only, domain_id, date_from/date_to, quotes_only, milestones_only, starred_only, or text query.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "student_id": {
                    "type": "string",
                    "description": "Optional Student ID to filter Observations involving that Student."
                },
                "whole_class_only": {
                    "type": "boolean",
                    "description": "When true, returns only whole-Class Observations with no linked Students. Defaults to false."
                },
                "domain_id": {
                    "type": "string",
                    "description": "Optional Learning Domain ID filter."
                },
                "date_from": {
                    "type": "string",
                    "description": "Optional inclusive start date (YYYY-MM-DD)."
                },
                "date_to": {
                    "type": "string",
                    "description": "Optional inclusive end date (YYYY-MM-DD)."
                },
                "quotes_only": {
                    "type": "boolean",
                    "description": "When true, returns only Quote Observations. Defaults to false."
                },
                "milestones_only": {
                    "type": "boolean",
                    "description": "When true, returns only Milestone Observations. Defaults to false."
                },
                "starred_only": {
                    "type": "boolean",
                    "description": "When true, returns only starred Observations. Defaults to false."
                },
                "query": {
                    "type": "string",
                    "description": "Optional case-insensitive search query matching Observation text or context."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 200,
                    "description": "Maximum number of Observations to return (default 50, max 200)."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListObservationsArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    student_id: Option<String>,
    #[serde(default)]
    whole_class_only: bool,
    #[serde(default)]
    domain_id: Option<String>,
    #[serde(default)]
    date_from: Option<String>,
    #[serde(default)]
    date_to: Option<String>,
    #[serde(default)]
    quotes_only: bool,
    #[serde(default)]
    milestones_only: bool,
    #[serde(default)]
    starred_only: bool,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

fn handle_list_observations(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListObservationsArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_observations arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };
    let filter = ListObservationsFilter {
        class_id: class.id.clone(),
        student_id: args.student_id,
        whole_class_only: args.whole_class_only,
        domain_id: args.domain_id,
        date_from: args.date_from,
        date_to: args.date_to,
        quotes_only: args.quotes_only,
        milestones_only: args.milestones_only,
        starred_only: args.starred_only,
        search_query: args.query,
    };
    let all = match vault.list_observations(&filter) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to list observations: {err}")),
    };
    let (student_names, domain_names) = match build_name_maps(vault, &class.id) {
        Ok(maps) => maps,
        Err(err) => return ToolCallResult::error(format!("Failed to hydrate observations: {err}")),
    };

    let total_count = all.len();
    let limit = args.limit.unwrap_or(50).clamp(1, 200);
    let observations: Vec<McpObservationView> = all
        .into_iter()
        .take(limit)
        .map(|obs| hydrate_observation(obs, &student_names, &domain_names))
        .collect();

    ToolCallResult::json(&json!({
        "classId": class.id,
        "totalCount": total_count,
        "returnedCount": observations.len(),
        "observations": observations,
    }))
}

fn list_unsorted_notes_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_unsorted_notes".to_string(),
        description: "List waiting Unsorted Notes for a Class (defaults to the active Class) awaiting triage into Observations or dismissal.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListUnsortedNotesArgs {
    #[serde(default)]
    class_id: Option<String>,
}

fn handle_list_unsorted_notes(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListUnsortedNotesArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_unsorted_notes arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };
    match vault.list_unsorted_notes(&class.id) {
        Ok(notes) => ToolCallResult::json(&json!({
            "classId": class.id,
            "totalCount": notes.len(),
            "unsortedNotes": notes,
        })),
        Err(err) => ToolCallResult::error(format!("Failed to list unsorted notes: {err}")),
    }
}

fn list_monthly_reports_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_monthly_reports".to_string(),
        description: "List Monthly Reports filtered by optional class_id (defaults to active Class if neither class_id nor student_id is supplied), student_id, status ('todo', 'draft', 'done'), period_start, or period_end.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID filter."
                },
                "student_id": {
                    "type": "string",
                    "description": "Optional Student ID filter."
                },
                "status": {
                    "type": "string",
                    "enum": ["todo", "draft", "done"],
                    "description": "Optional Monthly Report status filter."
                },
                "period_start": {
                    "type": "string",
                    "description": "Optional interval-overlap lower bound (YYYY-MM-DD): returns Monthly Reports with period_end >= period_start."
                },
                "period_end": {
                    "type": "string",
                    "description": "Optional interval-overlap upper bound (YYYY-MM-DD): returns Monthly Reports with period_start <= period_end."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListMonthlyReportsArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    student_id: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    period_start: Option<String>,
    #[serde(default)]
    period_end: Option<String>,
}

fn handle_list_monthly_reports(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListMonthlyReportsArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_monthly_reports arguments: {err}"));
        }
    };
    let status = match args.status.as_deref() {
        Some(raw) => match parse_report_status(raw) {
            Ok(s) => Some(s),
            Err(err) => return err,
        },
        None => None,
    };
    let effective_class_id = if args.class_id.is_some() || args.student_id.is_some() {
        args.class_id
    } else {
        match vault.list_classes(false) {
            Ok(classes) => match classes.into_iter().next() {
                Some(active) => Some(active.id),
                None => {
                    return ToolCallResult::json(&json!({
                        "totalCount": 0,
                        "reports": [],
                    }));
                }
            },
            Err(err) => {
                return ToolCallResult::error(format!("Failed to list active classes: {err}"));
            }
        }
    };
    let filter = ListMonthlyReportsFilter {
        class_id: effective_class_id,
        student_id: args.student_id,
        status,
        period_start: args.period_start,
        period_end: args.period_end,
    };
    let reports = match vault.list_monthly_reports(&filter) {
        Ok(r) => r,
        Err(err) => return ToolCallResult::error(format!("Failed to list monthly reports: {err}")),
    };

    let mut hydrated = Vec::with_capacity(reports.len());
    for report in reports {
        let student = vault.get_student(&report.student_id).ok();
        hydrated.push(json!({
            "id": report.id,
            "classId": report.class_id,
            "studentId": report.student_id,
            "studentShortName": student.as_ref().map(|s| s.short_name.as_str()),
            "studentFullName": student.as_ref().map(|s| s.full_name.as_str()),
            "periodStart": report.period_start,
            "periodEnd": report.period_end,
            "periodLabel": report.period_label,
            "status": report.status,
            "teacherEdited": report.teacher_edited,
            "usedObservationCount": report.used_observation_ids.len(),
            "hasDraftText": !report.draft_text.trim().is_empty(),
            "createdAt": report.created_at,
            "updatedAt": report.updated_at,
        }));
    }

    ToolCallResult::json(&json!({
        "totalCount": hydrated.len(),
        "reports": hydrated,
    }))
}

fn get_monthly_report_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_monthly_report".to_string(),
        description: "Return full hydrated detail for a Monthly Report: reporting window, status, draft_text, teacher_edited flag, section-collated Observations under each Class Report Section, unmapped Observations, Collation Groups, durable teacher unfold overrides, and prior-report cited Quote IDs so Quotes are not repeated across reports.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Monthly Report to retrieve."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetMonthlyReportArgs {
    id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportObservationEntry {
    id: String,
    raw_text: String,
    student_ids: Vec<String>,
    student_names: Vec<String>,
    domain_ids: Vec<String>,
    domain_names: Vec<String>,
    is_quote: bool,
    is_milestone: bool,
    starred: bool,
    context_text: Option<String>,
    observed_at: String,
    used_in_this_report: bool,
    used_in_previous_report: bool,
    unfolded_override: bool,
    collation_group_ids: Vec<String>,
}

fn handle_get_monthly_report(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetMonthlyReportArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid get_monthly_report arguments: {err}"));
        }
    };
    let detail = match vault.get_monthly_report_detail(&args.id) {
        Ok(d) => d,
        Err(err) => return ToolCallResult::error(format!("Failed to load monthly report: {err}")),
    };
    let (student_names, domain_names) = match build_name_maps(vault, &detail.report.class_id) {
        Ok(maps) => maps,
        Err(err) => return ToolCallResult::error(format!("Failed to load classroom maps: {err}")),
    };
    let prior_report_cited_quote_ids =
        match vault.list_used_quote_observation_ids(&detail.report.student_id, Some(&detail.report.id))
        {
            Ok(ids) => ids,
            Err(err) => {
                return ToolCallResult::error(format!(
                    "Failed to load prior-report cited quote IDs: {err}"
                ));
            }
        };

    let map_item = |item: crate::vault::ReportObservationItem| -> ReportObservationEntry {
        let hydrated = hydrate_observation(item.observation, &student_names, &domain_names);
        ReportObservationEntry {
            id: hydrated.id,
            raw_text: hydrated.raw_text,
            student_ids: hydrated.student_ids,
            student_names: hydrated.student_names,
            domain_ids: hydrated.domain_ids,
            domain_names: hydrated.domain_names,
            is_quote: hydrated.is_quote,
            is_milestone: hydrated.is_milestone,
            starred: hydrated.starred,
            context_text: hydrated.context_text,
            observed_at: hydrated.observed_at,
            used_in_this_report: item.cited_in_report,
            used_in_previous_report: item.used_in_previous_report.is_some(),
            unfolded_override: item.unfolded,
            collation_group_ids: item.collation_group_ids,
        }
    };

    let section_views: Vec<Value> = detail
        .sections
        .into_iter()
        .map(|sec| {
            let mapped_domain_names: Vec<String> = sec
                .section
                .domain_ids
                .iter()
                .filter_map(|id| domain_names.get(id).cloned())
                .collect();
            let section_obs: Vec<ReportObservationEntry> =
                sec.observations.into_iter().map(&map_item).collect();
            json!({
                "id": sec.section.id,
                "name": sec.section.name,
                "sortOrder": sec.section.sort_order,
                "domainIds": sec.section.domain_ids,
                "domainNames": mapped_domain_names,
                "observations": section_obs,
            })
        })
        .collect();

    let unmapped_observations: Vec<ReportObservationEntry> = detail
        .unmapped_observations
        .into_iter()
        .map(&map_item)
        .collect();

    let report = detail.report;
    let student = detail.student;
    let collation_groups = detail.collation_groups;
    let unfolded_observation_ids = detail.unfolded_observation_ids;

    ToolCallResult::json(&json!({
        "report": {
            "id": report.id,
            "classId": report.class_id,
            "studentId": report.student_id,
            "studentShortName": student.short_name,
            "studentFullName": student.full_name,
            "periodStart": report.period_start,
            "periodEnd": report.period_end,
            "periodLabel": report.period_label,
            "status": report.status,
            "draftText": report.draft_text,
            "teacherEdited": report.teacher_edited,
            "usedObservationIds": report.used_observation_ids,
            "createdAt": report.created_at,
            "updatedAt": report.updated_at,
        },
        "sections": section_views,
        "unmappedObservations": unmapped_observations,
        "collationGroups": collation_groups,
        "unfoldedObservationIds": unfolded_observation_ids,
        "priorReportCitedQuoteIds": prior_report_cited_quote_ids,
    }))
}

// ---------------------------------------------------------------------------
// Constructive Write Tool Definitions & Handlers
// ---------------------------------------------------------------------------

fn structured_error_json(payload: &Value) -> ToolCallResult {
    let text = serde_json::to_string_pretty(payload)
        .unwrap_or_else(|_| payload.to_string());
    ToolCallResult::error(text)
}

fn parse_collation_group_type(value: &str) -> Result<CollationGroupType, ToolCallResult> {
    match value.trim() {
        "progression" => Ok(CollationGroupType::Progression),
        "duplicate_cluster" => Ok(CollationGroupType::DuplicateCluster),
        other => Err(ToolCallResult::error(format!(
            "Invalid group_type '{other}': expected 'progression' or 'duplicate_cluster'."
        ))),
    }
}

fn create_observation_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "create_observation".to_string(),
        description: "Create a Classroom Observation using either structured fields (raw_text + optional student_ids/domain_ids) or quick_text containing @Student and #domain tokens parsed by Cubby's pure-Rust quick-capture parser. If quick_text contains any ambiguous @Student mention, unmatched @Student mention, or unknown #domain, refuses to create and returns a structured JSON error with candidates rather than guessing.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "quick_text": {
                    "type": "string",
                    "description": "Optional @Student / #domain quick-capture text parsed against the Class roster and Vault Learning Domains."
                },
                "raw_text": {
                    "type": "string",
                    "description": "Observation prose text (required when quick_text is omitted)."
                },
                "student_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional Student IDs to link (omit or leave empty for a whole-Class Observation when not using @mentions in quick_text)."
                },
                "domain_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional Learning Domain IDs to link."
                },
                "is_quote": {
                    "type": "boolean",
                    "description": "Whether this Observation records a verbatim Student Quote. Defaults to false."
                },
                "is_milestone": {
                    "type": "boolean",
                    "description": "Whether this Observation marks a developmental Milestone. Defaults to false."
                },
                "starred": {
                    "type": "boolean",
                    "description": "Whether this Observation is starred. Defaults to false."
                },
                "context_text": {
                    "type": "string",
                    "description": "Optional activity/setting context (e.g. 'Block Area', 'Circle Time')."
                },
                "observed_at": {
                    "type": "string",
                    "description": "Optional ISO date (YYYY-MM-DD) or RFC 3339 timestamp. Defaults to now."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateObservationArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    quick_text: Option<String>,
    #[serde(default)]
    raw_text: Option<String>,
    #[serde(default)]
    student_ids: Vec<String>,
    #[serde(default)]
    domain_ids: Vec<String>,
    #[serde(default)]
    is_quote: bool,
    #[serde(default)]
    is_milestone: bool,
    #[serde(default)]
    starred: bool,
    #[serde(default)]
    context_text: Option<String>,
    #[serde(default)]
    observed_at: Option<String>,
}

fn handle_create_observation(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: CreateObservationArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid create_observation arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };

    let mut student_ids = args.student_ids;
    let mut domain_ids = args.domain_ids;

    let final_raw_text = if let Some(quick_text) = args.quick_text.as_deref() {
        let trimmed = quick_text.trim();
        if trimmed.is_empty() {
            return ToolCallResult::error("quick_text cannot be empty.");
        }
        let parse = match vault.parse_quick_capture_for_class(&class.id, quick_text) {
            Ok(p) => p,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to parse quick_text: {err}"));
            }
        };
        let domains = match vault.list_learning_domains() {
            Ok(d) => d,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to load learning domains: {err}"));
            }
        };
        let domain_by_lower: HashMap<String, String> = domains
            .into_iter()
            .map(|d| (d.name.trim().to_lowercase(), d.id))
            .collect();

        let mut parsed_domain_ids = Vec::new();
        let mut unmatched_domain_names = Vec::new();
        for name in &parse.domain_names {
            if let Some(id) = domain_by_lower.get(&name.trim().to_lowercase()) {
                if !parsed_domain_ids.contains(id) {
                    parsed_domain_ids.push(id.clone());
                }
            } else {
                unmatched_domain_names.push(name.clone());
            }
        }

        if !parse.ambiguous_mentions.is_empty()
            || !parse.unmatched_mentions.is_empty()
            || !unmatched_domain_names.is_empty()
        {
            return structured_error_json(&json!({
                "error": "quick_capture_resolution_failed",
                "message": "Could not unambiguously resolve all @Student or #domain mentions in quick_text. Ask the teacher to clarify or pass explicit student_ids/domain_ids.",
                "ambiguousMentions": parse.ambiguous_mentions,
                "unmatchedMentions": parse.unmatched_mentions,
                "unmatchedDomainNames": unmatched_domain_names,
                "matchedStudentIds": parse.student_ids,
            }));
        }

        for sid in parse.student_ids {
            if !student_ids.contains(&sid) {
                student_ids.push(sid);
            }
        }
        for did in parsed_domain_ids {
            if !domain_ids.contains(&did) {
                domain_ids.push(did);
            }
        }

        if let Some(explicit_raw) = args.raw_text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            explicit_raw.to_string()
        } else if !parse.body.trim().is_empty() {
            parse.body
        } else {
            trimmed.to_string()
        }
    } else if let Some(raw_text) = args.raw_text {
        raw_text
    } else {
        return ToolCallResult::error(
            "create_observation requires either 'quick_text' or 'raw_text'.",
        );
    };

    let created = match vault.create_observation(CreateObservationInput {
        class_id: class.id.clone(),
        raw_text: final_raw_text,
        student_ids,
        domain_ids,
        is_quote: args.is_quote,
        is_milestone: args.is_milestone,
        starred: args.starred,
        context_text: args.context_text,
        observed_at: args.observed_at,
    }) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to create observation: {err}")),
    };

    let (student_names, domain_names) = match build_name_maps(vault, &class.id) {
        Ok(maps) => maps,
        Err(err) => return ToolCallResult::error(format!("Failed to hydrate observation: {err}")),
    };
    ToolCallResult::json(&hydrate_observation(created, &student_names, &domain_names))
}

fn update_observation_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "update_observation".to_string(),
        description: "Partially update an existing Classroom Observation. Omitted fields remain unchanged; pass clear_context_text=true to clear context_text.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Observation to update."
                },
                "raw_text": {
                    "type": "string",
                    "description": "Optional replacement Observation prose text."
                },
                "student_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional full replacement list of linked Student IDs (empty array makes it a whole-Class Observation)."
                },
                "domain_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional full replacement list of linked Learning Domain IDs."
                },
                "is_quote": {
                    "type": "boolean",
                    "description": "Optional new Quote flag."
                },
                "is_milestone": {
                    "type": "boolean",
                    "description": "Optional new Milestone flag."
                },
                "starred": {
                    "type": "boolean",
                    "description": "Optional new starred flag."
                },
                "context_text": {
                    "type": "string",
                    "description": "Optional replacement context text."
                },
                "clear_context_text": {
                    "type": "boolean",
                    "description": "When true, clears context_text. Defaults to false."
                },
                "observed_at": {
                    "type": "string",
                    "description": "Optional new ISO date (YYYY-MM-DD) or RFC 3339 timestamp."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateObservationArgs {
    id: String,
    #[serde(default)]
    raw_text: Option<String>,
    #[serde(default)]
    student_ids: Option<Vec<String>>,
    #[serde(default)]
    domain_ids: Option<Vec<String>>,
    #[serde(default)]
    is_quote: Option<bool>,
    #[serde(default)]
    is_milestone: Option<bool>,
    #[serde(default)]
    starred: Option<bool>,
    #[serde(default)]
    context_text: Option<String>,
    #[serde(default)]
    clear_context_text: bool,
    #[serde(default)]
    observed_at: Option<String>,
}

fn handle_update_observation(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpdateObservationArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid update_observation arguments: {err}"));
        }
    };
    let updated = match vault.update_observation(UpdateObservationInput {
        id: args.id,
        raw_text: args.raw_text,
        student_ids: args.student_ids,
        domain_ids: args.domain_ids,
        is_quote: args.is_quote,
        is_milestone: args.is_milestone,
        starred: args.starred,
        context_text: args.context_text,
        clear_context_text: args.clear_context_text,
        observed_at: args.observed_at,
    }) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to update observation: {err}")),
    };
    let (student_names, domain_names) = match build_name_maps(vault, &updated.class_id) {
        Ok(maps) => maps,
        Err(err) => return ToolCallResult::error(format!("Failed to hydrate observation: {err}")),
    };
    ToolCallResult::json(&hydrate_observation(updated, &student_names, &domain_names))
}

fn capture_unsorted_note_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "capture_unsorted_note".to_string(),
        description: "Capture a raw, unattributed classroom note as an Unsorted Note (with source='mcp') for later triage into Observations.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "raw_text": {
                    "type": "string",
                    "description": "Required non-empty raw classroom note text."
                },
                "captured_at": {
                    "type": "string",
                    "description": "Optional ISO date (YYYY-MM-DD) or RFC 3339 timestamp. Defaults to now."
                }
            },
            "required": ["raw_text"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureUnsortedNoteArgs {
    #[serde(default)]
    class_id: Option<String>,
    raw_text: String,
    #[serde(default)]
    captured_at: Option<String>,
}

fn handle_capture_unsorted_note(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: CaptureUnsortedNoteArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid capture_unsorted_note arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(c) => c,
        Err(err) => return err,
    };
    match vault.create_unsorted_note(CreateUnsortedNoteInput {
        class_id: class.id,
        raw_text: args.raw_text,
        source: UnsortedNoteSource::Mcp,
        captured_at: args.captured_at,
    }) {
        Ok(note) => ToolCallResult::json(&note),
        Err(err) => ToolCallResult::error(format!("Failed to capture unsorted note: {err}")),
    }
}

fn triage_unsorted_note_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "triage_unsorted_note".to_string(),
        description: "Atomically triage one Unsorted Note into 1..N structured Observations and remove the source Unsorted Note in a single transaction.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "note_id": {
                    "type": "string",
                    "description": "ID of the Unsorted Note to triage."
                },
                "observations": {
                    "type": "array",
                    "minItems": 1,
                    "description": "One or more structured Observation drafts to create from this Unsorted Note.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "raw_text": { "type": "string" },
                            "student_ids": {
                                "type": "array",
                                "items": { "type": "string" }
                            },
                            "domain_ids": {
                                "type": "array",
                                "items": { "type": "string" }
                            },
                            "is_quote": { "type": "boolean" },
                            "is_milestone": { "type": "boolean" },
                            "starred": { "type": "boolean" },
                            "context_text": { "type": "string" },
                            "observed_at": { "type": "string" }
                        },
                        "required": ["raw_text"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["note_id", "observations"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TriageObservationDraftArg {
    raw_text: String,
    #[serde(default)]
    student_ids: Vec<String>,
    #[serde(default)]
    domain_ids: Vec<String>,
    #[serde(default)]
    is_quote: bool,
    #[serde(default)]
    is_milestone: bool,
    #[serde(default)]
    starred: bool,
    #[serde(default)]
    context_text: Option<String>,
    #[serde(default)]
    observed_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TriageUnsortedNoteArgs {
    note_id: String,
    observations: Vec<TriageObservationDraftArg>,
}

fn handle_triage_unsorted_note(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: TriageUnsortedNoteArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid triage_unsorted_note arguments: {err}"));
        }
    };
    let drafts: Vec<TriageObservationDraft> = args
        .observations
        .into_iter()
        .map(|draft| TriageObservationDraft {
            raw_text: draft.raw_text,
            student_ids: draft.student_ids,
            domain_ids: draft.domain_ids,
            is_quote: draft.is_quote,
            is_milestone: draft.is_milestone,
            starred: draft.starred,
            context_text: draft.context_text,
            observed_at: draft.observed_at,
        })
        .collect();

    let created = match vault.triage_unsorted_note(&args.note_id, drafts) {
        Ok(obs) => obs,
        Err(err) => return ToolCallResult::error(format!("Failed to triage unsorted note: {err}")),
    };
    let class_id = created
        .first()
        .map(|o| o.class_id.clone())
        .unwrap_or_default();
    let (student_names, domain_names) = if class_id.is_empty() {
        (HashMap::new(), HashMap::new())
    } else {
        match build_name_maps(vault, &class_id) {
            Ok(maps) => maps,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to hydrate observations: {err}"));
            }
        }
    };
    let hydrated: Vec<McpObservationView> = created
        .into_iter()
        .map(|obs| hydrate_observation(obs, &student_names, &domain_names))
        .collect();

    ToolCallResult::json(&json!({
        "triagedNoteId": args.note_id,
        "createdCount": hydrated.len(),
        "observations": hydrated,
    }))
}

fn upsert_collation_group_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "upsert_collation_group".to_string(),
        description: "Create (when id is omitted) or update (when id is provided) a Collation Group ('progression' or 'duplicate_cluster') on a Monthly Report. Automatically honors durable teacher unfold overrides by skipping unfolded observations unless clear_unfold_overrides=true is explicitly passed.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Optional existing Collation Group ID to update. Omit to create a new Collation Group."
                },
                "monthly_report_id": {
                    "type": "string",
                    "description": "Monthly Report ID (required when creating a new Collation Group)."
                },
                "group_type": {
                    "type": "string",
                    "enum": ["progression", "duplicate_cluster"],
                    "description": "Collation Group type (required when creating; optional when updating)."
                },
                "summary_text": {
                    "type": "string",
                    "description": "Optional brief growth summary (primarily for 'progression' groups)."
                },
                "clear_summary_text": {
                    "type": "boolean",
                    "description": "When true on update, clears summary_text. Defaults to false."
                },
                "observation_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Observation IDs belonging to this Collation Group (required non-empty when creating)."
                },
                "clear_unfold_overrides": {
                    "type": "boolean",
                    "description": "When true, clears durable teacher unfold overrides for the supplied observation_ids so they can be grouped. Defaults to false (unfolded observations are respected and skipped)."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpsertCollationGroupArgs {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    monthly_report_id: Option<String>,
    #[serde(default)]
    group_type: Option<String>,
    #[serde(default)]
    summary_text: Option<String>,
    #[serde(default)]
    clear_summary_text: bool,
    #[serde(default)]
    observation_ids: Option<Vec<String>>,
    #[serde(default)]
    clear_unfold_overrides: bool,
}

fn handle_upsert_collation_group(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: UpsertCollationGroupArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid upsert_collation_group arguments: {err}"));
        }
    };

    let parsed_type = match args.group_type.as_deref() {
        Some(raw) => match parse_collation_group_type(raw) {
            Ok(gt) => Some(gt),
            Err(err) => return err,
        },
        None => None,
    };

    let report_id = if let Some(ref group_id) = args.id {
        match vault.get_collation_group(group_id) {
            Ok(existing) => existing.monthly_report_id,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to load collation group: {err}"));
            }
        }
    } else if let Some(ref rid) = args.monthly_report_id {
        rid.clone()
    } else {
        return ToolCallResult::error(
            "upsert_collation_group requires 'monthly_report_id' when creating a new group.",
        );
    };

    let unfolded_ids: HashSet<String> = match vault.list_collation_observation_overrides(&report_id)
    {
        Ok(ids) => ids.into_iter().collect(),
        Err(err) => {
            return ToolCallResult::error(format!("Failed to load unfold overrides: {err}"));
        }
    };

    let mut skipped_unfolded: Vec<String> = Vec::new();
    let mut overrides_to_clear: Vec<String> = Vec::new();
    let effective_observation_ids = if let Some(obs_ids) = args.observation_ids {
        let mut seen = HashSet::new();
        let mut kept = Vec::new();
        for raw_obs_id in obs_ids {
            let obs_id = raw_obs_id.trim().to_string();
            if obs_id.is_empty() || !seen.insert(obs_id.clone()) {
                continue;
            }
            if unfolded_ids.contains(&obs_id) {
                if args.clear_unfold_overrides {
                    overrides_to_clear.push(obs_id.clone());
                    kept.push(obs_id);
                } else {
                    skipped_unfolded.push(obs_id);
                }
            } else {
                kept.push(obs_id);
            }
        }
        Some(kept)
    } else {
        None
    };

    let group = if let Some(group_id) = args.id {
        if let Some(ref obs_ids) = effective_observation_ids {
            if obs_ids.is_empty() && !skipped_unfolded.is_empty() {
                return structured_error_json(&json!({
                    "error": "unfold_override_protected",
                    "message": "All supplied observations have durable teacher unfold overrides. Pass clear_unfold_overrides=true to explicitly re-group them.",
                    "skippedUnfoldedObservationIds": skipped_unfolded,
                }));
            }
        }
        match vault.update_collation_group_clearing_overrides(
            UpdateCollationGroupInput {
                id: group_id,
                group_type: parsed_type,
                summary_text: args.summary_text,
                clear_summary_text: args.clear_summary_text,
                teacher_edited: None,
                observation_ids: effective_observation_ids,
            },
            &overrides_to_clear,
        ) {
            Ok(g) => g,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to update collation group: {err}"));
            }
        }
    } else {
        let Some(group_type) = parsed_type else {
            return ToolCallResult::error(
                "upsert_collation_group requires 'group_type' when creating a new group.",
            );
        };
        let obs_ids = effective_observation_ids.unwrap_or_default();
        if obs_ids.is_empty() {
            if !skipped_unfolded.is_empty() {
                return structured_error_json(&json!({
                    "error": "unfold_override_protected",
                    "message": "All supplied observations have durable teacher unfold overrides. Pass clear_unfold_overrides=true to explicitly re-group them.",
                    "skippedUnfoldedObservationIds": skipped_unfolded,
                }));
            }
            return ToolCallResult::error(
                "upsert_collation_group requires at least one observation_id when creating a new group.",
            );
        }
        match vault.create_collation_group_clearing_overrides(
            CreateCollationGroupInput {
                monthly_report_id: report_id,
                group_type,
                summary_text: args.summary_text,
                teacher_edited: Some(false),
                observation_ids: obs_ids,
            },
            &overrides_to_clear,
        ) {
            Ok(g) => g,
            Err(err) => {
                return ToolCallResult::error(format!("Failed to create collation group: {err}"));
            }
        }
    };

    ToolCallResult::json(&json!({
        "collationGroup": group,
        "skippedUnfoldedObservationIds": skipped_unfolded,
        "clearedUnfoldedObservationIds": overrides_to_clear,
    }))
}

fn save_monthly_report_draft_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "save_monthly_report_draft".to_string(),
        description: "Save a Markdown narrative draft (organized under '### <Report Section>' headings) and optional cited observation IDs to a Monthly Report. Refuses to overwrite a report with teacher_edited=true unless overwrite_teacher_edited=true is explicitly passed after teacher confirmation.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Monthly Report to update."
                },
                "draft_text": {
                    "type": "string",
                    "description": "Replacement Markdown draft text organized under the Class's Report Sections."
                },
                "status": {
                    "type": "string",
                    "enum": ["todo", "draft", "done"],
                    "description": "Optional new status. Defaults to 'draft' when currently 'todo', otherwise preserves existing status."
                },
                "used_observation_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional full list of Observation IDs cited in this Monthly Report."
                },
                "overwrite_teacher_edited": {
                    "type": "boolean",
                    "description": "Must be set to true to overwrite a report that has teacher_edited=true. Defaults to false."
                }
            },
            "required": ["id", "draft_text"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::write(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveMonthlyReportDraftArgs {
    id: String,
    draft_text: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    used_observation_ids: Option<Vec<String>>,
    #[serde(default)]
    overwrite_teacher_edited: bool,
}

fn handle_save_monthly_report_draft(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: SaveMonthlyReportDraftArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid save_monthly_report_draft arguments: {err}"
            ));
        }
    };
    let existing = match vault.get_monthly_report(&args.id) {
        Ok(r) => r,
        Err(err) => return ToolCallResult::error(format!("Failed to load monthly report: {err}")),
    };
    if existing.teacher_edited && !args.overwrite_teacher_edited {
        return structured_error_json(&json!({
            "error": "teacher_edited_overwrite_refused",
            "reportId": existing.id,
            "teacherEdited": true,
            "message": "This Monthly Report has manual teacher edits (teacher_edited=true). Ask the teacher for explicit confirmation and pass overwrite_teacher_edited=true to overwrite it.",
        }));
    }

    let next_status = match args.status.as_deref() {
        Some(raw) => match parse_report_status(raw) {
            Ok(s) => Some(s),
            Err(err) => return err,
        },
        None if existing.status == MonthlyReportStatus::Todo => Some(MonthlyReportStatus::Draft),
        None => None,
    };

    match vault.update_monthly_report(UpdateMonthlyReportInput {
        id: existing.id,
        period_start: None,
        period_end: None,
        period_label: None,
        clear_period_label: false,
        status: next_status,
        draft_text: Some(args.draft_text),
        teacher_edited: Some(false),
        used_observation_ids: args.used_observation_ids,
    }) {
        Ok(updated) => ToolCallResult::json(&updated),
        Err(err) => ToolCallResult::error(format!("Failed to save monthly report draft: {err}")),
    }
}

// ---------------------------------------------------------------------------
// Destructive Tool Definitions & Handlers
// ---------------------------------------------------------------------------

fn delete_observation_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "delete_observation".to_string(),
        description: "Permanently delete a Classroom Observation by ID. Ask for explicit teacher confirmation before calling.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Observation to delete."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::destructive(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteObservationArgs {
    id: String,
}

fn handle_delete_observation(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: DeleteObservationArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid delete_observation arguments: {err}"));
        }
    };
    match vault.delete_observation(&args.id) {
        Ok(()) => ToolCallResult::json(&json!({
            "deleted": true,
            "id": args.id,
        })),
        Err(err) => ToolCallResult::error(format!("Failed to delete observation: {err}")),
    }
}

fn dismiss_unsorted_note_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "dismiss_unsorted_note".to_string(),
        description: "Permanently dismiss (delete) a waiting Unsorted Note by ID without converting it into an Observation. Ask for explicit teacher confirmation before calling.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "ID of the Unsorted Note to dismiss."
                }
            },
            "required": ["id"],
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::destructive(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DismissUnsortedNoteArgs {
    id: String,
}

fn handle_dismiss_unsorted_note(vault: &mut Vault, arguments: Value) -> ToolCallResult {
    let args: DismissUnsortedNoteArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid dismiss_unsorted_note arguments: {err}"));
        }
    };
    match vault.dismiss_unsorted_note(&args.id) {
        Ok(()) => ToolCallResult::json(&json!({
            "dismissed": true,
            "id": args.id,
        })),
        Err(err) => ToolCallResult::error(format!("Failed to dismiss unsorted note: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::protocol::ToolContent;
    use crate::mcp::{McpMode, McpServer};
    use crate::vault::{
        CreateClassInput, CreateMonthlyReportInput, CreateObservationInput,
        CreateReportSectionInput, CreateStudentInput, CreateUnsortedNoteInput, MonthlyReportStatus,
        UnsortedNoteSource, Vault,
    };

    fn extract_tool_json(result: &crate::mcp::protocol::ToolCallResult) -> Value {
        assert!(!result.is_error, "expected success, got: {result:?}");
        match result.content.first() {
            Some(ToolContent::Text { text }) => {
                serde_json::from_str(text).expect("valid tool JSON payload")
            }
            other => panic!("expected text content, got {other:?}"),
        }
    }

    #[test]
    fn overview_and_roster_resource_expose_classroom_summary_without_biometric_fields() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("ClassroomOverviewVault")).expect("vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                academic_year: Some("2026-2027".to_string()),
                coverage_radar_target: Some(2),
            })
            .expect("create class");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                aliases: vec!["Mimi".to_string()],
                pronouns: Some("she/her".to_string()),
                avatar_color: Some("emerald".to_string()),
                face_consent: Some(true),
            })
            .expect("create Mia");
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Park".to_string(),
                short_name: "Leo".to_string(),
                face_consent: Some(false),
                ..Default::default()
            })
            .expect("create Leo");
        let archived_student = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Sam Wu".to_string(),
                short_name: "Sam".to_string(),
                ..Default::default()
            })
            .expect("create Sam");
        vault
            .set_student_active(&archived_student.id, false)
            .expect("archive Sam");

        let social = vault
            .list_learning_domains()
            .expect("list domains")
            .into_iter()
            .find(|d| d.name == "Social")
            .expect("seeded Social domain");
        vault
            .create_report_section(CreateReportSectionInput {
                class_id: class.id.clone(),
                name: "Social & Self-Help".to_string(),
                sort_order: Some(0),
                domain_ids: vec![social.id.clone()],
            })
            .expect("create section");

        // Mia has 2 observations (meets target=2), Leo has 0 (under target)
        for idx in 0..2 {
            vault
                .create_observation(CreateObservationInput {
                    class_id: class.id.clone(),
                    raw_text: format!("Mia shared blocks #{idx}"),
                    student_ids: vec![mia.id.clone()],
                    domain_ids: vec![social.id.clone()],
                    ..Default::default()
                })
                .expect("create obs");
        }

        // 1 waiting unsorted note
        vault
            .create_unsorted_note(CreateUnsortedNoteInput {
                class_id: class.id.clone(),
                raw_text: "Needs triage".to_string(),
                source: UnsortedNoteSource::QuickCapture,
                captured_at: None,
            })
            .expect("create unsorted");

        // 1 open (draft) monthly report, 1 done report
        vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: mia.id.clone(),
                period_start: "2026-09-01".to_string(),
                period_end: "2026-09-30".to_string(),
                status: Some(MonthlyReportStatus::Done),
                ..Default::default()
            })
            .expect("create done report");
        vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: leo.id.clone(),
                period_start: "2026-10-01".to_string(),
                period_end: "2026-10-31".to_string(),
                status: Some(MonthlyReportStatus::Draft),
                ..Default::default()
            })
            .expect("create draft report");

        let mut server = McpServer::new_with_mode(vault, McpMode::LocalDesktop);

        // 1. get_vault_overview includes classroom summary
        let overview = extract_tool_json(&server.call_tool("get_vault_overview", json!({})));
        assert_eq!(overview["classroom"]["activeClassId"], class.id);
        assert_eq!(overview["classroom"]["activeClassName"], "K2 Bears");
        assert_eq!(overview["classroom"]["activeClassCount"], 1);
        assert_eq!(overview["classroom"]["activeStudentCount"], 2);
        // Mia has a done report ending 2026-09-30, so her open window starts 2026-10-01;
        // her 2 observations created today count in her open window (today >= 2026-10-01 or within window).
        // Leo has 0 observations -> under target.
        assert!(
            overview["classroom"]["underTargetStudentCount"]
                .as_u64()
                .expect("underTargetStudentCount")
                >= 1
        );
        assert_eq!(overview["classroom"]["waitingUnsortedNoteCount"], 1);
        assert_eq!(overview["classroom"]["openMonthlyReportCount"], 1);
        assert!(overview["classroomTools"].is_array());

        // 2. resources/list includes vault://classroom/roster
        let list_resp = server
            .handle_line(
                &json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }).to_string(),
            )
            .expect("resources/list");
        let resources = list_resp.result.expect("result")["resources"]
            .as_array()
            .expect("resources")
            .clone();
        assert!(resources
            .iter()
            .any(|r| r["uri"] == "vault://classroom/roster"));

        // 3. resources/read vault://classroom/roster returns active students, domains, sections
        // and strictly omits face_consent / avatarRelativePath / avatarSha256
        let read_resp = server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "resources/read",
                    "params": { "uri": "vault://classroom/roster" }
                })
                .to_string(),
            )
            .expect("resources/read");
        let text = read_resp.result.expect("result")["contents"][0]["text"]
            .as_str()
            .expect("text")
            .to_string();
        assert!(!text.contains("faceConsent"));
        assert!(!text.contains("face_consent"));
        assert!(!text.contains("avatarRelativePath"));
        assert!(!text.contains("avatarSha256"));

        let roster: Value = serde_json::from_str(&text).expect("roster json");
        assert_eq!(roster["activeClass"]["id"], class.id);
        let students = roster["students"].as_array().expect("students");
        assert_eq!(students.len(), 2, "inactive student must be omitted");
        assert!(roster["learningDomains"]
            .as_array()
            .expect("domains")
            .iter()
            .any(|d| d["name"] == "Social"));
        assert!(roster["reportSections"]
            .as_array()
            .expect("sections")
            .iter()
            .any(|s| s["name"] == "Social & Self-Help"));
    }

    #[test]
    fn read_only_classroom_tools_work_in_desktop_and_embedded_mobile_modes() {
        use crate::vault::{CollationGroupType, CreateCollationGroupInput};

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("ClassroomReadVault")).expect("vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                academic_year: Some("2026-2027".to_string()),
                coverage_radar_target: Some(2),
            })
            .expect("create class");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                aliases: vec!["Mimi".to_string()],
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("create Mia");
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Park".to_string(),
                short_name: "Leo".to_string(),
                ..Default::default()
            })
            .expect("create Leo");

        let domains = vault.list_learning_domains().expect("domains");
        let social = domains
            .iter()
            .find(|d| d.name == "Social")
            .expect("Social")
            .clone();

        let section = vault
            .create_report_section(CreateReportSectionInput {
                class_id: class.id.clone(),
                name: "Social & Self-Help".to_string(),
                sort_order: Some(0),
                domain_ids: vec![social.id.clone()],
            })
            .expect("create section");

        // Prior September report citing q_old
        let q_old = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "\"Look, I built a tall tower!\"".to_string(),
                student_ids: vec![mia.id.clone()],
                domain_ids: vec![social.id.clone()],
                is_quote: true,
                observed_at: Some("2026-09-15T09:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("q_old");
        vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: mia.id.clone(),
                period_start: "2026-09-01".to_string(),
                period_end: "2026-09-30".to_string(),
                status: Some(MonthlyReportStatus::Done),
                used_observation_ids: vec![q_old.id.clone()],
                ..Default::default()
            })
            .expect("sep report");

        // October observations for Mia (1 mapped to Social, 1 unmapped quote) + 1 whole-class note
        let obs_mapped = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Mia invited Leo to build together.".to_string(),
                student_ids: vec![mia.id.clone()],
                domain_ids: vec![social.id.clone()],
                is_milestone: true,
                observed_at: Some("2026-10-10T10:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("obs_mapped");
        let obs_unmapped = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "\"My caterpillar has ten legs!\"".to_string(),
                student_ids: vec![mia.id.clone()],
                is_quote: true,
                starred: true,
                observed_at: Some("2026-10-12T11:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("obs_unmapped");
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Whole class practiced fire drill calmly.".to_string(),
                observed_at: Some("2026-10-14T09:30:00Z".to_string()),
                ..Default::default()
            })
            .expect("whole class");

        // Waiting unsorted note
        vault
            .create_unsorted_note(CreateUnsortedNoteInput {
                class_id: class.id.clone(),
                raw_text: "Leo helped tidy the art shelf".to_string(),
                source: UnsortedNoteSource::QuickCapture,
                captured_at: None,
            })
            .expect("unsorted");

        // October draft report for Mia with a Collation Group and an unfold override
        let oct_report = vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: mia.id.clone(),
                period_start: "2026-10-01".to_string(),
                period_end: "2026-10-31".to_string(),
                period_label: Some("October 2026".to_string()),
                status: Some(MonthlyReportStatus::Draft),
                draft_text: Some("### Social & Self-Help\nMia grew in cooperative play.".to_string()),
                teacher_edited: Some(true),
                used_observation_ids: vec![obs_mapped.id.clone()],
            })
            .expect("oct report");
        vault
            .create_collation_group(CreateCollationGroupInput {
                monthly_report_id: oct_report.id.clone(),
                group_type: CollationGroupType::Progression,
                summary_text: Some("Growing social leadership".to_string()),
                teacher_edited: Some(false),
                observation_ids: vec![obs_mapped.id.clone()],
            })
            .expect("collation group");
        vault
            .set_collation_observation_override(&oct_report.id, &obs_unmapped.id, true)
            .expect("unfold override");

        let mut server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);

        // Verify all 6 read tools have readOnlyHint=true, destructiveHint=false
        let tools = server.list_tools();
        for read_tool in [
            "get_classroom_roster",
            "get_coverage_radar",
            "list_observations",
            "list_unsorted_notes",
            "list_monthly_reports",
            "get_monthly_report",
        ] {
            let def = tools
                .iter()
                .find(|t| t.name == read_tool)
                .unwrap_or_else(|| panic!("expected {read_tool} to be registered"));
            assert!(def.annotations.read_only_hint, "{read_tool} must be read_only");
            assert!(
                !def.annotations.destructive_hint,
                "{read_tool} must not be destructive"
            );
        }

        // 1. get_classroom_roster
        let roster_res = server.call_tool("get_classroom_roster", json!({}));
        let roster_text = match roster_res.content.first() {
            Some(ToolContent::Text { text }) => text.clone(),
            _ => panic!("expected text"),
        };
        assert!(!roster_text.contains("faceConsent"));
        assert!(!roster_text.contains("face_consent"));
        let roster: Value = serde_json::from_str(&roster_text).expect("json");
        assert_eq!(roster["activeClass"]["name"], "K2 Bears");
        assert_eq!(roster["students"].as_array().unwrap().len(), 2);

        // 2. get_coverage_radar (custom window 2026-10-01..2026-10-31)
        let radar = extract_tool_json(&server.call_tool(
            "get_coverage_radar",
            json!({
                "window": "custom",
                "date_from": "2026-10-01",
                "date_to": "2026-10-31"
            }),
        ));
        assert_eq!(radar["wholeClassObservationCount"], 1);
        assert_eq!(radar["underTargetCount"], 1);
        let radar_students = radar["students"].as_array().unwrap();
        // Leo (0 < 2) should be sorted first before Mia (2 == 2)
        assert_eq!(radar_students[0]["studentId"], leo.id);
        assert_eq!(radar_students[0]["belowTarget"], true);
        assert_eq!(radar_students[1]["studentId"], mia.id);
        assert_eq!(radar_students[1]["observationCount"], 2);
        assert_eq!(radar_students[1]["quoteCount"], 1);
        assert_eq!(radar_students[1]["belowTarget"], false);

        // 3. list_observations with filters
        let quotes = extract_tool_json(&server.call_tool(
            "list_observations",
            json!({
                "student_id": mia.id,
                "quotes_only": true,
                "date_from": "2026-10-01",
                "date_to": "2026-10-31"
            }),
        ));
        assert_eq!(quotes["totalCount"], 1);
        assert_eq!(quotes["observations"][0]["id"], obs_unmapped.id);
        assert_eq!(quotes["observations"][0]["studentNames"], json!(["Mia"]));

        // 4. list_unsorted_notes
        let unsorted = extract_tool_json(&server.call_tool("list_unsorted_notes", json!({})));
        assert_eq!(unsorted["totalCount"], 1);
        assert_eq!(
            unsorted["unsortedNotes"][0]["rawText"],
            "Leo helped tidy the art shelf"
        );

        // 5. list_monthly_reports
        let reports = extract_tool_json(&server.call_tool(
            "list_monthly_reports",
            json!({ "status": "draft" }),
        ));
        assert_eq!(reports["totalCount"], 1);
        assert_eq!(reports["reports"][0]["id"], oct_report.id);

        // 6. get_monthly_report
        let detail = extract_tool_json(&server.call_tool(
            "get_monthly_report",
            json!({ "id": oct_report.id }),
        ));
        assert_eq!(detail["report"]["status"], "draft");
        assert_eq!(detail["report"]["teacherEdited"], true);
        assert_eq!(detail["sections"].as_array().unwrap().len(), 1);
        assert_eq!(detail["sections"][0]["id"], section.id);
        assert_eq!(
            detail["sections"][0]["observations"][0]["id"],
            obs_mapped.id
        );
        assert_eq!(
            detail["sections"][0]["observations"][0]["usedInThisReport"],
            true
        );
        assert_eq!(detail["unmappedObservations"].as_array().unwrap().len(), 1);
        assert_eq!(detail["unmappedObservations"][0]["id"], obs_unmapped.id);
        assert_eq!(
            detail["unmappedObservations"][0]["unfoldedOverride"],
            true
        );
        assert_eq!(detail["collationGroups"].as_array().unwrap().len(), 1);
        assert_eq!(
            detail["unfoldedObservationIds"],
            json!([obs_unmapped.id])
        );
        assert_eq!(detail["priorReportCitedQuoteIds"], json!([q_old.id]));
    }

    #[test]
    fn constructive_write_classroom_tools_enforce_ambiguity_unfold_and_teacher_edited_guardrails() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("ClassroomWriteVault")).expect("vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("create class");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                ..Default::default()
            })
            .expect("create Mia");
        let maya = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Maya Lin".to_string(),
                short_name: "Maya".to_string(),
                ..Default::default()
            })
            .expect("create Maya");
        let social = vault
            .list_learning_domains()
            .expect("domains")
            .into_iter()
            .find(|d| d.name == "Social")
            .expect("Social");

        let report = vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: mia.id.clone(),
                period_start: "2026-10-01".to_string(),
                period_end: "2026-10-31".to_string(),
                status: Some(MonthlyReportStatus::Draft),
                draft_text: Some("Teacher custom narrative".to_string()),
                teacher_edited: Some(true),
                ..Default::default()
            })
            .expect("create report");

        let mut server = McpServer::new_with_mode(vault, McpMode::LocalDesktop);

        // Verify constructive write annotations
        let tools = server.list_tools();
        for write_tool in [
            "create_observation",
            "update_observation",
            "capture_unsorted_note",
            "triage_unsorted_note",
            "upsert_collation_group",
            "save_monthly_report_draft",
        ] {
            let def = tools
                .iter()
                .find(|t| t.name == write_tool)
                .unwrap_or_else(|| panic!("expected {write_tool}"));
            assert!(!def.annotations.read_only_hint);
            assert!(!def.annotations.destructive_hint);
        }

        // 1. create_observation via quick_text: ambiguous @M rejected with structured candidates
        let ambiguous_res = server.call_tool(
            "create_observation",
            json!({ "quick_text": "@M shared markers #Social" }),
        );
        assert!(ambiguous_res.is_error);
        let ambiguous_json: Value = match ambiguous_res.content.first() {
            Some(ToolContent::Text { text }) => serde_json::from_str(text).expect("json error"),
            _ => panic!("expected text"),
        };
        assert_eq!(ambiguous_json["error"], "quick_capture_resolution_failed");
        assert_eq!(
            ambiguous_json["ambiguousMentions"][0]["candidates"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        // Unmatched #domain rejected without creating observation
        let unknown_domain_res = server.call_tool(
            "create_observation",
            json!({ "quick_text": "@Mia painted a rainbow #UnknownDomain" }),
        );
        assert!(unknown_domain_res.is_error);
        let unknown_domain_json: Value = match unknown_domain_res.content.first() {
            Some(ToolContent::Text { text }) => serde_json::from_str(text).expect("json error"),
            _ => panic!("expected text"),
        };
        assert_eq!(
            unknown_domain_json["unmatchedDomainNames"],
            json!(["UnknownDomain"])
        );

        // Ensure zero observations were created on rejected quick_text calls
        let after_reject = extract_tool_json(&server.call_tool("list_observations", json!({})));
        assert_eq!(after_reject["totalCount"], 0);

        // Clean quick_text succeeds
        let obs1 = extract_tool_json(&server.call_tool(
            "create_observation",
            json!({
                "quick_text": "@Mia #Social invited @Maya to share blocks",
                "observed_at": "2026-10-05T09:00:00Z"
            }),
        ));
        let obs1_id = obs1["id"].as_str().unwrap().to_string();
        assert_eq!(obs1["studentIds"].as_array().unwrap().len(), 2);
        assert_eq!(obs1["domainIds"], json!([social.id]));

        // 2. update_observation
        let updated_obs1 = extract_tool_json(&server.call_tool(
            "update_observation",
            json!({
                "id": obs1_id,
                "is_milestone": true,
                "context_text": "Block Area"
            }),
        ));
        assert_eq!(updated_obs1["isMilestone"], true);
        assert_eq!(updated_obs1["contextText"], "Block Area");

        // 3. capture_unsorted_note (source='mcp') + atomic triage_unsorted_note split
        let unsorted = extract_tool_json(&server.call_tool(
            "capture_unsorted_note",
            json!({ "raw_text": "Mia counted to 20; Maya zipped her coat independently" }),
        ));
        assert_eq!(unsorted["source"], "mcp");
        let note_id = unsorted["id"].as_str().unwrap().to_string();

        let triaged = extract_tool_json(&server.call_tool(
            "triage_unsorted_note",
            json!({
                "note_id": note_id,
                "observations": [
                    {
                        "raw_text": "Mia counted to 20 during circle time.",
                        "student_ids": [mia.id],
                        "observed_at": "2026-10-10T10:00:00Z"
                    },
                    {
                        "raw_text": "Maya zipped her coat independently.",
                        "student_ids": [maya.id],
                        "is_milestone": true,
                        "observed_at": "2026-10-10T10:05:00Z"
                    }
                ]
            }),
        ));
        assert_eq!(triaged["createdCount"], 2);
        let obs2_id = triaged["observations"][0]["id"].as_str().unwrap().to_string();

        let remaining_unsorted =
            extract_tool_json(&server.call_tool("list_unsorted_notes", json!({})));
        assert_eq!(remaining_unsorted["totalCount"], 0);

        // 4. upsert_collation_group honors durable unfold override unless clear_unfold_overrides=true
        server
            .vault_mut()
            .set_collation_observation_override(&report.id, &obs2_id, true)
            .expect("set unfold override");

        let grouped = extract_tool_json(&server.call_tool(
            "upsert_collation_group",
            json!({
                "monthly_report_id": report.id,
                "group_type": "progression",
                "summary_text": "Growing independence",
                "observation_ids": [obs1_id, obs2_id]
            }),
        ));
        assert_eq!(grouped["collationGroup"]["observationIds"], json!([obs1_id]));
        assert_eq!(grouped["skippedUnfoldedObservationIds"], json!([obs2_id]));
        let group_id = grouped["collationGroup"]["id"].as_str().unwrap().to_string();

        // Explicit clear_unfold_overrides=true includes obs2_id
        let grouped_cleared = extract_tool_json(&server.call_tool(
            "upsert_collation_group",
            json!({
                "id": group_id,
                "observation_ids": [obs1_id, obs2_id],
                "clear_unfold_overrides": true
            }),
        ));
        assert_eq!(
            grouped_cleared["collationGroup"]["observationIds"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(grouped_cleared["clearedUnfoldedObservationIds"], json!([obs2_id]));

        // 5. save_monthly_report_draft refuses overwrite when teacher_edited=true
        let refused = server.call_tool(
            "save_monthly_report_draft",
            json!({
                "id": report.id,
                "draft_text": "AI replacement draft"
            }),
        );
        assert!(refused.is_error);
        let refused_json: Value = match refused.content.first() {
            Some(ToolContent::Text { text }) => serde_json::from_str(text).expect("json"),
            _ => panic!("expected text"),
        };
        assert_eq!(refused_json["error"], "teacher_edited_overwrite_refused");
        assert_eq!(
            server
                .vault()
                .get_monthly_report(&report.id)
                .unwrap()
                .draft_text,
            "Teacher custom narrative"
        );

        // Explicit overwrite_teacher_edited=true succeeds
        let overwritten = extract_tool_json(&server.call_tool(
            "save_monthly_report_draft",
            json!({
                "id": report.id,
                "draft_text": "### Social & Self-Help\nConfirmed AI draft.",
                "used_observation_ids": [obs1_id],
                "overwrite_teacher_edited": true
            }),
        ));
        assert_eq!(
            overwritten["draftText"],
            "### Social & Self-Help\nConfirmed AI draft."
        );
        assert_eq!(overwritten["usedObservationIds"], json!([obs1_id]));
        assert_eq!(overwritten["teacherEdited"], false);
    }

    #[test]
    fn destructive_tools_confirmations_exclusions_and_instructions_match_guardrails() {
        use std::collections::HashSet;

        use crate::mcp::classroom::CLASSROOM_TOOL_NAMES;

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("ClassroomGuardrailVault")).expect("vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("create class");
        let obs = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Temporary observation".to_string(),
                ..Default::default()
            })
            .expect("create obs");
        let note = vault
            .create_unsorted_note(CreateUnsortedNoteInput {
                class_id: class.id.clone(),
                raw_text: "Duplicate scratch note".to_string(),
                source: UnsortedNoteSource::QuickCapture,
                captured_at: None,
            })
            .expect("create note");

        let mut mobile_server = McpServer::new_with_mode(vault, McpMode::EmbeddedMobile);

        let mobile_tools = mobile_server.list_tools();
        let mobile_tool_names: HashSet<&str> =
            mobile_tools.iter().map(|t| t.name.as_str()).collect();

        // All 14 Classroom tools are exposed in EmbeddedMobile
        for expected in CLASSROOM_TOOL_NAMES {
            assert!(
                mobile_tool_names.contains(expected),
                "expected Classroom tool {expected} in EmbeddedMobile"
            );
        }

        // Destructive annotations & MOBILE_CONFIRMATION_REQUIRED_TOOLS
        for destructive_tool in ["delete_observation", "dismiss_unsorted_note"] {
            let def = mobile_tools
                .iter()
                .find(|t| t.name == destructive_tool)
                .expect("destructive tool");
            assert!(def.annotations.destructive_hint);
            assert!(!def.annotations.read_only_hint);
            assert!(
                mobile_server.tool_requires_confirmation(destructive_tool),
                "{destructive_tool} must require mobile confirmation"
            );
        }

        // Non-destructive Classroom tools are not in MOBILE_CONFIRMATION_REQUIRED_TOOLS
        for non_destructive in [
            "get_classroom_roster",
            "get_coverage_radar",
            "create_observation",
            "triage_unsorted_note",
            "save_monthly_report_draft",
        ] {
            assert!(!mobile_server.tool_requires_confirmation(non_destructive));
        }

        // Forbidden destructive / biometric tools must NEVER be exposed
        for forbidden in [
            "delete_class",
            "delete_student",
            "delete_learning_domain",
            "delete_report_section",
            "delete_monthly_report",
            "set_face_consent",
            "enroll_face",
            "tag_photo_face",
        ] {
            assert!(
                !mobile_tool_names.contains(forbidden),
                "forbidden tool {forbidden} must not be exposed"
            );
        }

        // Execute delete_observation and dismiss_unsorted_note
        let deleted = extract_tool_json(&mobile_server.call_tool(
            "delete_observation",
            json!({ "id": obs.id }),
        ));
        assert_eq!(deleted["deleted"], true);
        let dismissed = extract_tool_json(&mobile_server.call_tool(
            "dismiss_unsorted_note",
            json!({ "id": note.id }),
        ));
        assert_eq!(dismissed["dismissed"], true);

        // Verify instructions document Classroom tools and guardrails in both modes
        let desktop_instructions = McpServer::instructions_for_mode(McpMode::LocalDesktop);
        let mobile_instructions = McpServer::instructions_for_mode(McpMode::EmbeddedMobile);
        for instructions in [desktop_instructions, mobile_instructions] {
            assert!(instructions.contains("get_classroom_roster"));
            assert!(instructions.contains("get_coverage_radar"));
            assert!(instructions.contains("triage_unsorted_note"));
            assert!(instructions.contains("save_monthly_report_draft"));
            assert!(instructions.contains("overwrite_teacher_edited"));
            assert!(instructions.contains("delete_observation"));
            assert!(instructions.contains("dismiss_unsorted_note"));
            assert!(!instructions.contains("Classroom FieldNotes"));
        }
    }

    #[test]
    fn review_fixes_atomic_collation_override_archived_reports_and_asc_ordering() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
        let class = vault
            .create_class_with_starter_sections(CreateClassInput {
                name: "K2 Bears".into(),
                academic_year: Some("2026-27".into()),
                coverage_radar_target: Some(3),
            })
            .expect("class");
        let maya = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Maya Chen".into(),
                short_name: "Maya".into(),
                ..Default::default()
            })
            .expect("maya");
        let social_id = vault
            .list_learning_domains()
            .expect("domains")
            .into_iter()
            .find(|d| d.name == "Social")
            .expect("Social")
            .id;

        let obs_early = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "First observation".into(),
                student_ids: vec![maya.id.clone()],
                domain_ids: vec![social_id.clone()],
                observed_at: Some("2026-04-02T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("obs_early");
        let obs_late = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Second observation".into(),
                student_ids: vec![maya.id.clone()],
                domain_ids: vec![social_id],
                observed_at: Some("2026-04-12T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("obs_late");
        let report = vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: maya.id.clone(),
                period_start: "2026-04-01".into(),
                period_end: "2026-04-30".into(),
                period_label: Some("April 2026".into()),
                ..Default::default()
            })
            .expect("report");

        // Finding 7: whitespace-padded ID cannot bypass unfold override; failed upsert rolls back override clearing
        vault
            .set_collation_observation_override(&report.id, &obs_early.id, true)
            .expect("set override");
        let mut server = McpServer::new(vault);
        let bypass_attempt = server.call_tool(
            "upsert_collation_group",
            json!({
                "monthly_report_id": report.id,
                "group_type": "progression",
                "observation_ids": [format!("  {}  ", obs_early.id)]
            }),
        );
        assert!(bypass_attempt.is_error);

        let failed_clear = server.call_tool(
            "upsert_collation_group",
            json!({
                "monthly_report_id": report.id,
                "observation_ids": [obs_early.id],
                "clear_unfold_overrides": true
            }),
        );
        assert!(failed_clear.is_error);
        assert_eq!(
            server
                .vault()
                .list_collation_observation_overrides(&report.id)
                .expect("overrides still intact"),
            vec![obs_early.id.clone()]
        );

        // Finding 25: get_monthly_report returns section observations in ASC chronological order
        let report_json = extract_tool_json(&server.call_tool(
            "get_monthly_report",
            json!({ "id": report.id }),
        ));
        let sections = report_json["sections"].as_array().expect("sections");
        let social_sec = sections
            .iter()
            .find(|s| !s["observations"].as_array().unwrap().is_empty())
            .expect("mapped section");
        let obs_arr = social_sec["observations"].as_array().expect("obs array");
        assert_eq!(obs_arr.len(), 2);
        assert_eq!(obs_arr[0]["id"], obs_early.id);
        assert_eq!(obs_arr[1]["id"], obs_late.id);

        // Finding 24: list_monthly_reports returns empty when all classes are archived
        server
            .vault_mut()
            .set_class_archived(&class.id, true)
            .expect("archive class");
        let archived_reports =
            extract_tool_json(&server.call_tool("list_monthly_reports", json!({})));
        assert_eq!(archived_reports["totalCount"], 0);
        assert!(archived_reports["reports"].as_array().unwrap().is_empty());
    }
}
