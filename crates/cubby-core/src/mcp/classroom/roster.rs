use std::collections::HashMap;

use chrono::{Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{parse_iso_date, resolve_target_class, CLASSROOM_ROSTER_URI};
use crate::mcp::protocol::{
    JsonRpcError, ResourceContents, ResourceDefinition, ToolAnnotations, ToolCallResult,
    ToolDefinition,
};
use crate::vault::{
    Class, CoverageRadarWindow, LearningDomain, ListMonthlyReportsFilter, ListObservationsFilter,
    MonthlyReportStatus, OpenCoverageRadarInput, ReportSection, Student, Vault, VaultError,
};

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

pub(super) fn get_classroom_roster_tool_definition() -> ToolDefinition {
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

pub(super) fn handle_get_classroom_roster(vault: &Vault, arguments: Value) -> ToolCallResult {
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

pub(super) fn get_coverage_radar_tool_definition() -> ToolDefinition {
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

pub(super) fn handle_get_coverage_radar(vault: &Vault, arguments: Value) -> ToolCallResult {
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
