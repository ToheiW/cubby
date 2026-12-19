use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::observations::{build_name_maps, hydrate_observation};
use super::structured_error_json;
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{
    CollationGroupType, CreateCollationGroupInput, ListMonthlyReportsFilter, MonthlyReportStatus,
    UpdateCollationGroupInput, UpdateMonthlyReportInput, Vault,
};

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

fn parse_collation_group_type(value: &str) -> Result<CollationGroupType, ToolCallResult> {
    match value.trim() {
        "progression" => Ok(CollationGroupType::Progression),
        "duplicate_cluster" => Ok(CollationGroupType::DuplicateCluster),
        other => Err(ToolCallResult::error(format!(
            "Invalid group_type '{other}': expected 'progression' or 'duplicate_cluster'."
        ))),
    }
}

pub(super) fn list_monthly_reports_tool_definition() -> ToolDefinition {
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

pub(super) fn handle_list_monthly_reports(vault: &Vault, arguments: Value) -> ToolCallResult {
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

pub(super) fn get_monthly_report_tool_definition() -> ToolDefinition {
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

pub(super) fn handle_get_monthly_report(vault: &Vault, arguments: Value) -> ToolCallResult {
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

pub(super) fn upsert_collation_group_tool_definition() -> ToolDefinition {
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

pub(super) fn handle_upsert_collation_group(vault: &mut Vault, arguments: Value) -> ToolCallResult {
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

pub(super) fn save_monthly_report_draft_tool_definition() -> ToolDefinition {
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

pub(super) fn handle_save_monthly_report_draft(
    vault: &mut Vault,
    arguments: Value,
) -> ToolCallResult {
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
