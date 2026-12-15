use std::collections::HashMap;

use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::mcp::classroom::resolve_target_class;
use crate::mcp::protocol::{ToolAnnotations, ToolCallResult, ToolDefinition};
use crate::vault::{
    ActivityCategory, ListPhotoActivitiesFilter, PhotoReportStatus, Semester, Vault, VaultError,
};

pub const PHOTO_COVERAGE_TOOL_NAMES: &[&str] = &[
    "list_photo_activities",
    "get_semester_photo_report_summary",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PhotoCoverageOverviewSummary {
    pub active_semester_id: Option<String>,
    pub active_semester_name: Option<String>,
    pub photo_activity_count: usize,
    pub unassigned_photo_count: usize,
    pub ready_report_count: usize,
    pub done_report_count: usize,
}

fn resolve_active_semester(vault: &Vault) -> Result<Option<Semester>, VaultError> {
    let semesters = vault.list_semesters(false)?;
    if semesters.is_empty() {
        return Ok(None);
    }
    let today_iso = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let by_date = semesters.iter().find(|sem| {
        if sem.start_date.is_none() && sem.end_date.is_none() {
            return false;
        }
        let after_start = sem
            .start_date
            .as_deref()
            .is_none_or(|start| start <= today_iso.as_str());
        let before_end = sem
            .end_date
            .as_deref()
            .is_none_or(|end| end >= today_iso.as_str());
        after_start && before_end
    });
    Ok(Some(
        by_date
            .cloned()
            .unwrap_or_else(|| semesters.into_iter().next().expect("non-empty")),
    ))
}

fn resolve_target_semester(
    vault: &Vault,
    requested_semester_id: Option<&str>,
) -> Result<Option<Semester>, ToolCallResult> {
    match requested_semester_id {
        Some(semester_id) => vault
            .get_semester(semester_id)
            .map(Some)
            .map_err(|err| ToolCallResult::error(format!("Failed to load Semester '{semester_id}': {err}"))),
        None => resolve_active_semester(vault)
            .map_err(|err| ToolCallResult::error(format!("Failed to resolve active Semester: {err}"))),
    }
}

fn parse_activity_category(raw: &str) -> Result<ActivityCategory, ToolCallResult> {
    let normalized = raw.trim().to_ascii_lowercase();
    ActivityCategory::from_db(&normalized).map_err(|_| {
        ToolCallResult::error(format!(
            "Invalid category '{raw}': expected 'english', 'ib', or 'art'."
        ))
    })
}

fn build_student_display_names(vault: &Vault, class_id: &str) -> Result<HashMap<String, String>, VaultError> {
    let students = vault.list_students(class_id, true)?;
    Ok(students
        .into_iter()
        .map(|s| {
            let display = if s.short_name.trim().is_empty() {
                s.full_name
            } else {
                s.short_name
            };
            (s.id, display)
        })
        .collect())
}

pub fn build_photo_coverage_overview_summary(
    vault: &Vault,
) -> Result<PhotoCoverageOverviewSummary, VaultError> {
    let active_class = vault.list_classes(false)?.into_iter().next();
    let active_semester = resolve_active_semester(vault)?;
    let unassigned_photo_count = vault.list_unassigned_classroom_photos()?.len();

    let (Some(class), Some(semester)) = (active_class, active_semester.as_ref()) else {
        return Ok(PhotoCoverageOverviewSummary {
            active_semester_id: active_semester.as_ref().map(|s| s.id.clone()),
            active_semester_name: active_semester.map(|s| s.name),
            photo_activity_count: 0,
            unassigned_photo_count,
            ready_report_count: 0,
            done_report_count: 0,
        });
    };

    let photo_activity_count = vault
        .list_photo_activities(ListPhotoActivitiesFilter {
            class_id: class.id.clone(),
            semester_id: semester.id.clone(),
            category: None,
        })?
        .len();
    let reports = vault.list_class_semester_photo_reports(&class.id, &semester.id)?;
    let ready_report_count = reports.iter().filter(|r| r.is_ready).count();
    let done_report_count = reports.iter().filter(|r| r.is_done).count();

    Ok(PhotoCoverageOverviewSummary {
        active_semester_id: Some(semester.id.clone()),
        active_semester_name: Some(semester.name.clone()),
        photo_activity_count,
        unassigned_photo_count,
        ready_report_count,
        done_report_count,
    })
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        list_photo_activities_tool_definition(),
        get_semester_photo_report_summary_tool_definition(),
    ]
}

pub fn call_tool(vault: &Vault, name: &str, arguments: Value) -> Option<ToolCallResult> {
    match name {
        "list_photo_activities" => Some(handle_list_photo_activities(vault, arguments)),
        "get_semester_photo_report_summary" => {
            Some(handle_get_semester_photo_report_summary(vault, arguments))
        }
        _ => None,
    }
}

fn list_photo_activities_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "list_photo_activities".to_string(),
        description: "List Photo Activities for the active or requested Semester (optionally filtered by category), returning activity IDs, names, dates, categories, manual photo_count coverage summaries, and names of missing (photo_count == 0) Students. Strictly non-biometric and excludes all photo file paths and image data.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "semester_id": {
                    "type": "string",
                    "description": "Optional Semester ID. Defaults to the active unarchived Semester when omitted."
                },
                "category": {
                    "type": "string",
                    "enum": ["english", "ib", "art"],
                    "description": "Optional Activity category filter ('english', 'ib', or 'art')."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListPhotoActivitiesArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    semester_id: Option<String>,
    #[serde(default)]
    category: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpPhotoActivityItem {
    id: String,
    name: String,
    activity_date: String,
    category: Option<String>,
    rostered_count: usize,
    photographed_count: usize,
    missing_count: usize,
    total_photo_count: i64,
    missing_student_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpListPhotoActivitiesPayload {
    class_id: String,
    class_name: String,
    semester_id: Option<String>,
    semester_name: Option<String>,
    activities: Vec<McpPhotoActivityItem>,
}

fn handle_list_photo_activities(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: ListPhotoActivitiesArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!("Invalid list_photo_activities arguments: {err}"));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(class) => class,
        Err(err_result) => return err_result,
    };
    let semester = match resolve_target_semester(vault, args.semester_id.as_deref()) {
        Ok(Some(sem)) => sem,
        Ok(None) => {
            return ToolCallResult::json(&McpListPhotoActivitiesPayload {
                class_id: class.id,
                class_name: class.name,
                semester_id: None,
                semester_name: None,
                activities: Vec::new(),
            });
        }
        Err(err_result) => return err_result,
    };
    let category = match args.category.as_deref() {
        Some(raw) => match parse_activity_category(raw) {
            Ok(cat) => Some(cat),
            Err(err_result) => return err_result,
        },
        None => None,
    };

    let activities = match vault.list_photo_activities(ListPhotoActivitiesFilter {
        class_id: class.id.clone(),
        semester_id: semester.id.clone(),
        category,
    }) {
        Ok(list) => list,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to list Photo Activities: {err}"));
        }
    };
    let student_names = match build_student_display_names(vault, &class.id) {
        Ok(names) => names,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to load Student names: {err}"));
        }
    };

    let mut items = Vec::with_capacity(activities.len());
    for activity in activities {
        let coverage = match vault.get_activity_coverage(&activity.id) {
            Ok(cov) => cov,
            Err(err) => {
                return ToolCallResult::error(format!(
                    "Failed to load Activity coverage for '{}': {err}",
                    activity.id
                ));
            }
        };
        let missing_student_names = coverage
            .unphotographed_student_ids
            .iter()
            .map(|id| student_names.get(id).cloned().unwrap_or_else(|| id.clone()))
            .collect::<Vec<_>>();
        let missing_count = coverage.rostered_count.saturating_sub(coverage.photographed_count);
        items.push(McpPhotoActivityItem {
            id: activity.id,
            name: activity.name,
            activity_date: activity.activity_date,
            category: activity.category.map(|c| c.as_str().to_string()),
            rostered_count: coverage.rostered_count,
            photographed_count: coverage.photographed_count,
            missing_count,
            total_photo_count: coverage.total_photo_count,
            missing_student_names,
        });
    }

    ToolCallResult::json(&McpListPhotoActivitiesPayload {
        class_id: class.id,
        class_name: class.name,
        semester_id: Some(semester.id),
        semester_name: Some(semester.name),
        activities: items,
    })
}

fn get_semester_photo_report_summary_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: "get_semester_photo_report_summary".to_string(),
        description: "Return per-Student Semester photo report coverage and selection counts across English, IB, and Art, along with ready/done flags and missing categories for the active or requested Semester. Strictly non-biometric and excludes all photo file paths, filenames, and image data.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "class_id": {
                    "type": "string",
                    "description": "Optional Class ID. Defaults to the active Class when omitted."
                },
                "semester_id": {
                    "type": "string",
                    "description": "Optional Semester ID. Defaults to the active unarchived Semester when omitted."
                }
            },
            "additionalProperties": false
        }),
        annotations: ToolAnnotations::read_only(),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GetSemesterPhotoReportSummaryArgs {
    #[serde(default)]
    class_id: Option<String>,
    #[serde(default)]
    semester_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpCategoryCounts {
    english: usize,
    ib: usize,
    art: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpStudentSemesterPhotoReportSummary {
    student_id: String,
    student_name: String,
    available_activities_by_category: McpCategoryCounts,
    selected_photos_by_category: McpCategoryCounts,
    ready: bool,
    done: bool,
    status: String,
    missing_categories: Vec<String>,
    missing_available_categories: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct McpSemesterPhotoReportSummaryPayload {
    class_id: String,
    class_name: String,
    semester_id: Option<String>,
    semester_name: Option<String>,
    total_students: usize,
    ready_count: usize,
    done_count: usize,
    not_ready_count: usize,
    students: Vec<McpStudentSemesterPhotoReportSummary>,
}

fn missing_category_labels(counts: &McpCategoryCounts) -> Vec<String> {
    let mut missing = Vec::new();
    if counts.english == 0 {
        missing.push("english".to_string());
    }
    if counts.ib == 0 {
        missing.push("ib".to_string());
    }
    if counts.art == 0 {
        missing.push("art".to_string());
    }
    missing
}

fn handle_get_semester_photo_report_summary(vault: &Vault, arguments: Value) -> ToolCallResult {
    let args: GetSemesterPhotoReportSummaryArgs = match serde_json::from_value(arguments) {
        Ok(args) => args,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Invalid get_semester_photo_report_summary arguments: {err}"
            ));
        }
    };
    let class = match resolve_target_class(vault, args.class_id.as_deref()) {
        Ok(class) => class,
        Err(err_result) => return err_result,
    };
    let semester = match resolve_target_semester(vault, args.semester_id.as_deref()) {
        Ok(Some(sem)) => sem,
        Ok(None) => {
            return ToolCallResult::json(&McpSemesterPhotoReportSummaryPayload {
                class_id: class.id,
                class_name: class.name,
                semester_id: None,
                semester_name: None,
                total_students: 0,
                ready_count: 0,
                done_count: 0,
                not_ready_count: 0,
                students: Vec::new(),
            });
        }
        Err(err_result) => return err_result,
    };

    let coverage_entries = match vault.get_semester_coverage(&class.id, &semester.id) {
        Ok(entries) => entries,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to load Semester coverage: {err}"));
        }
    };
    let coverage_by_student: HashMap<_, _> = coverage_entries
        .into_iter()
        .map(|entry| (entry.student_id.clone(), entry))
        .collect();

    let reports = match vault.list_class_semester_photo_reports(&class.id, &semester.id) {
        Ok(reports) => reports,
        Err(err) => {
            return ToolCallResult::error(format!(
                "Failed to load Semester photo reports: {err}"
            ));
        }
    };
    let student_names = match build_student_display_names(vault, &class.id) {
        Ok(names) => names,
        Err(err) => {
            return ToolCallResult::error(format!("Failed to load Student names: {err}"));
        }
    };

    let mut ready_count = 0usize;
    let mut done_count = 0usize;
    let mut not_ready_count = 0usize;
    let mut students = Vec::with_capacity(reports.len());

    for report in reports {
        if report.is_done {
            done_count += 1;
        }
        if report.is_ready {
            ready_count += 1;
        } else {
            not_ready_count += 1;
        }

        let available = coverage_by_student
            .get(&report.student_id)
            .map(|entry| McpCategoryCounts {
                english: entry.english_photographed_count,
                ib: entry.ib_photographed_count,
                art: entry.art_photographed_count,
            })
            .unwrap_or_default();

        let mut selected = McpCategoryCounts::default();
        for group in &report.activities {
            match group.category {
                ActivityCategory::English => selected.english += group.photo_ids.len(),
                ActivityCategory::Ib => selected.ib += group.photo_ids.len(),
                ActivityCategory::Art => selected.art += group.photo_ids.len(),
            }
        }

        let status = match report.status {
            PhotoReportStatus::NotReady => "notReady",
            PhotoReportStatus::Ready => "ready",
            PhotoReportStatus::Done => "done",
        }
        .to_string();

        let missing_categories = missing_category_labels(&selected);
        let missing_available_categories = missing_category_labels(&available);
        let student_name = student_names
            .get(&report.student_id)
            .cloned()
            .unwrap_or_else(|| report.student_id.clone());

        students.push(McpStudentSemesterPhotoReportSummary {
            student_id: report.student_id,
            student_name,
            available_activities_by_category: available,
            selected_photos_by_category: selected,
            ready: report.is_ready,
            done: report.is_done,
            status,
            missing_categories,
            missing_available_categories,
        });
    }

    ToolCallResult::json(&McpSemesterPhotoReportSummaryPayload {
        class_id: class.id,
        class_name: class.name,
        semester_id: Some(semester.id),
        semester_name: Some(semester.name),
        total_students: students.len(),
        ready_count,
        done_count,
        not_ready_count,
        students,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use tempfile::TempDir;

    use crate::mcp::protocol::ToolContent;
    use crate::mcp::{McpMode, McpServer};
    use crate::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        CreateStudentInput, ImportClassroomPhotoBytesInput, SelectPhotoForReportInput, Vault,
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
    fn overview_includes_photo_coverage_summary_without_biometric_or_media_fields() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("PhotoCoverageOverviewVault")).expect("vault");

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
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("create Mia");

        // Older semester vs active semester covering today (or wide range)
        let _old_sem = vault
            .create_semester(CreateSemesterInput {
                name: "2020-21 Fall".to_string(),
                start_date: Some("2020-09-01".to_string()),
                end_date: Some("2020-12-31".to_string()),
            })
            .expect("create old semester");
        let active_sem = vault
            .create_semester(CreateSemesterInput {
                name: "2025-28 Active".to_string(),
                start_date: Some("2025-01-01".to_string()),
                end_date: Some("2028-12-31".to_string()),
            })
            .expect("create active semester");

        let act_eng = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: active_sem.id.clone(),
                name: "Story Circle".to_string(),
                activity_date: "2026-10-10".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("create english activity");
        let act_art = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: active_sem.id.clone(),
                name: "Leaf Rubbings".to_string(),
                activity_date: "2026-10-12".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("create art activity");

        // 1 unassigned photo
        vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "secret-unassigned-filename.jpg".to_string(),
                bytes: b"fake-jpeg-unassigned".to_vec(),
                activity_id: None,
                captured_at: None,
            })
            .expect("import unassigned");

        // 2 photos in English + 2 photos in Art selected for Mia's report => Ready + Done
        for idx in 0..2 {
            let p_eng = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: format!("eng_{idx}.jpg"),
                    bytes: format!("eng-bytes-{idx}").into_bytes(),
                    activity_id: Some(act_eng.id.clone()),
                    captured_at: None,
                })
                .expect("import eng");
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: p_eng.id,
                    confirm_fourth_photo: false,
                })
                .expect("select eng");

            let p_art = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: format!("art_{idx}.jpg"),
                    bytes: format!("art-bytes-{idx}").into_bytes(),
                    activity_id: Some(act_art.id.clone()),
                    captured_at: None,
                })
                .expect("import art");
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: p_art.id,
                    confirm_fourth_photo: false,
                })
                .expect("select art");
        }
        vault
            .set_photo_report_done(&mia.id, &active_sem.id, true)
            .expect("mark done");

        for mode in [McpMode::LocalDesktop, McpMode::EmbeddedMobile] {
            let mut server = McpServer::new_with_mode(
                Vault::open(&temp.path().join("PhotoCoverageOverviewVault")).expect("reopen"),
                mode,
            );

            let overview = extract_tool_json(&server.call_tool("get_vault_overview", json!({})));
            assert_eq!(overview["photoCoverage"]["activeSemesterId"], active_sem.id);
            assert_eq!(overview["photoCoverage"]["activeSemesterName"], "2025-28 Active");
            assert_eq!(overview["photoCoverage"]["photoActivityCount"], 2);
            assert_eq!(overview["photoCoverage"]["unassignedPhotoCount"], 1);
            assert_eq!(overview["photoCoverage"]["readyReportCount"], 1);
            assert_eq!(overview["photoCoverage"]["doneReportCount"], 1);

            let resource_resp = server
                .handle_line(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": 42,
                        "method": "resources/read",
                        "params": { "uri": "vault://overview" }
                    })
                    .to_string(),
                )
                .expect("resources/read");
            let text = resource_resp.result.expect("result")["contents"][0]["text"]
                .as_str()
                .expect("overview text")
                .to_string();
            assert!(!text.contains("secret-unassigned-filename"));
            assert!(!text.contains("faceConsent"));
            assert!(!text.contains("classroom_photos"));
            let parsed: Value = serde_json::from_str(&text).expect("parse resource json");
            assert_eq!(parsed["photoCoverage"]["activeSemesterName"], "2025-28 Active");
        }
    }

    #[test]
    fn list_photo_activities_returns_manual_coverage_and_missing_students_in_both_modes() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("ListPhotoActivitiesVault")).expect("vault");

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
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("create Mia");
        let _leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Park".to_string(),
                short_name: "Leo".to_string(),
                face_consent: Some(false),
                ..Default::default()
            })
            .expect("create Leo");

        let fall = vault
            .create_semester(CreateSemesterInput {
                name: "2025-28 Active".to_string(),
                start_date: Some("2025-01-01".to_string()),
                end_date: Some("2028-12-31".to_string()),
            })
            .expect("create active semester");
        let spring = vault
            .create_semester(CreateSemesterInput {
                name: "2020 Spring".to_string(),
                start_date: Some("2020-02-01".to_string()),
                end_date: Some("2020-06-30".to_string()),
            })
            .expect("create spring semester");

        let leaf = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: fall.id.clone(),
                name: "Leaf Rubbings".to_string(),
                activity_date: "2026-10-12".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("create leaf");
        vault
            .set_photo_activity_cover_from_bytes(&leaf.id, "secret-cover.jpg", b"cover-bytes")
            .expect("set cover");
        // Set manual photo_count = 2 for Mia; Leo remains 0 (missing)
        vault
            .set_photo_count(&leaf.id, &mia.id, 2)
            .expect("set mia count");

        let _story = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: fall.id.clone(),
                name: "Story Time".to_string(),
                activity_date: "2026-10-11".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("create story");

        let _old_act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: spring.id.clone(),
                name: "Old Picnic".to_string(),
                activity_date: "2020-04-01".to_string(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("create old activity");

        for mode in [McpMode::LocalDesktop, McpMode::EmbeddedMobile] {
            let mut server = McpServer::new_with_mode(
                Vault::open(&temp.path().join("ListPhotoActivitiesVault")).expect("reopen"),
                mode,
            );

            // Filter by active semester (default) and category="art"
            let res = server.call_tool("list_photo_activities", json!({ "category": "art" }));
            let payload = extract_tool_json(&res);
            assert_eq!(payload["semesterId"], fall.id);
            assert_eq!(payload["semesterName"], "2025-28 Active");
            let activities = payload["activities"].as_array().expect("activities");
            assert_eq!(activities.len(), 1);
            assert_eq!(activities[0]["id"], leaf.id);
            assert_eq!(activities[0]["name"], "Leaf Rubbings");
            assert_eq!(activities[0]["activityDate"], "2026-10-12");
            assert_eq!(activities[0]["category"], "art");
            assert_eq!(activities[0]["rosteredCount"], 2);
            assert_eq!(activities[0]["photographedCount"], 1);
            assert_eq!(activities[0]["missingCount"], 1);
            assert_eq!(activities[0]["totalPhotoCount"], 2);
            assert_eq!(activities[0]["missingStudentNames"], json!(["Leo"]));

            let serialized = serde_json::to_string(&payload).expect("serialize");
            assert!(!serialized.contains("secret-cover.jpg"));
            assert!(!serialized.contains("coverRelativePath"));
            assert!(!serialized.contains("faceConsent"));

            // Explicit semester_id override
            let spring_payload = extract_tool_json(
                &server.call_tool("list_photo_activities", json!({ "semester_id": spring.id })),
            );
            let spring_acts = spring_payload["activities"].as_array().expect("spring");
            assert_eq!(spring_acts.len(), 1);
            assert_eq!(spring_acts[0]["name"], "Old Picnic");
        }
    }

    #[test]
    fn get_semester_photo_report_summary_returns_category_counts_and_gaps_in_both_modes() {
        let temp = TempDir::new().expect("tempdir");
        let mut vault =
            Vault::create(&temp.path().join("SemesterPhotoReportSummaryVault")).expect("vault");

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
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Park".to_string(),
                short_name: "Leo".to_string(),
                ..Default::default()
            })
            .expect("create Leo");

        let active_sem = vault
            .create_semester(CreateSemesterInput {
                name: "2025-28 Active".to_string(),
                start_date: Some("2025-01-01".to_string()),
                end_date: Some("2028-12-31".to_string()),
            })
            .expect("create active semester");

        let eng = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: active_sem.id.clone(),
                name: "Story Circle".to_string(),
                activity_date: "2026-10-10".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("create english");
        let art = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: active_sem.id.clone(),
                name: "Leaf Rubbings".to_string(),
                activity_date: "2026-10-12".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("create art");

        // Mia has English (2) and Art (2) available & selected, marked Done.
        vault.set_photo_count(&eng.id, &mia.id, 2).expect("mia eng");
        vault.set_photo_count(&art.id, &mia.id, 2).expect("mia art");
        // Leo has English (1) available, 0 selected, 0 IB, 0 Art.
        vault.set_photo_count(&eng.id, &leo.id, 1).expect("leo eng");

        for idx in 0..2 {
            let p_eng = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: format!("mia_eng_{idx}.jpg"),
                    bytes: format!("mia-eng-{idx}").into_bytes(),
                    activity_id: Some(eng.id.clone()),
                    captured_at: None,
                })
                .expect("import eng");
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: p_eng.id,
                    confirm_fourth_photo: false,
                })
                .expect("select eng");

            let p_art = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: format!("mia_art_{idx}.jpg"),
                    bytes: format!("mia-art-{idx}").into_bytes(),
                    activity_id: Some(art.id.clone()),
                    captured_at: None,
                })
                .expect("import art");
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: p_art.id,
                    confirm_fourth_photo: false,
                })
                .expect("select art");
        }
        vault
            .set_photo_report_done(&mia.id, &active_sem.id, true)
            .expect("mark mia done");

        for mode in [McpMode::LocalDesktop, McpMode::EmbeddedMobile] {
            let mut server = McpServer::new_with_mode(
                Vault::open(&temp.path().join("SemesterPhotoReportSummaryVault")).expect("reopen"),
                mode,
            );

            let payload = extract_tool_json(
                &server.call_tool("get_semester_photo_report_summary", json!({})),
            );
            assert_eq!(payload["semesterId"], active_sem.id);
            assert_eq!(payload["semesterName"], "2025-28 Active");
            assert_eq!(payload["totalStudents"], 2);
            assert_eq!(payload["readyCount"], 1);
            assert_eq!(payload["doneCount"], 1);
            assert_eq!(payload["notReadyCount"], 1);

            let students = payload["students"].as_array().expect("students");
            assert_eq!(students.len(), 2);

            let mia_row = students
                .iter()
                .find(|s| s["studentId"] == mia.id)
                .expect("mia row");
            assert_eq!(mia_row["studentName"], "Mia");
            assert_eq!(mia_row["ready"], true);
            assert_eq!(mia_row["done"], true);
            assert_eq!(mia_row["status"], "done");
            assert_eq!(mia_row["availableActivitiesByCategory"]["english"], 1);
            assert_eq!(mia_row["availableActivitiesByCategory"]["ib"], 0);
            assert_eq!(mia_row["availableActivitiesByCategory"]["art"], 1);
            assert_eq!(mia_row["selectedPhotosByCategory"]["english"], 2);
            assert_eq!(mia_row["selectedPhotosByCategory"]["ib"], 0);
            assert_eq!(mia_row["selectedPhotosByCategory"]["art"], 2);
            assert_eq!(mia_row["missingCategories"], json!(["ib"]));

            let leo_row = students
                .iter()
                .find(|s| s["studentId"] == leo.id)
                .expect("leo row");
            assert_eq!(leo_row["studentName"], "Leo");
            assert_eq!(leo_row["ready"], false);
            assert_eq!(leo_row["done"], false);
            assert_eq!(leo_row["status"], "notReady");
            assert_eq!(leo_row["availableActivitiesByCategory"]["english"], 1);
            assert_eq!(leo_row["availableActivitiesByCategory"]["ib"], 0);
            assert_eq!(leo_row["availableActivitiesByCategory"]["art"], 0);
            assert_eq!(leo_row["selectedPhotosByCategory"]["english"], 0);
            assert_eq!(
                leo_row["missingCategories"],
                json!(["english", "ib", "art"])
            );
            assert_eq!(leo_row["missingAvailableCategories"], json!(["ib", "art"]));
        }
    }

    #[test]
    fn mcp_strictly_excludes_biometrics_media_paths_and_photo_coverage_mutations() {
        use crate::vault::{
            AddFaceDismissalInput, AddFaceRejectionInput, NormalizedFaceBox, PhotoTagSource,
            UpsertPhotoTagInput,
        };

        let temp = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&temp.path().join("BiometricGuardrailVault")).expect("vault");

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
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("create Mia");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "2026 Fall".to_string(),
                ..Default::default()
            })
            .expect("create semester");
        let act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Painting".to_string(),
                activity_date: "2026-10-15".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("create activity");
        vault
            .set_photo_activity_cover_from_bytes(&act.id, "secret-cover-img.png", b"cover-data")
            .expect("set cover");
        let photo = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "secret-child-photo.jpg".to_string(),
                bytes: b"photo-data".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("import photo");
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: photo.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::FaceChip,
                face_box: Some(NormalizedFaceBox {
                    x: 0.1,
                    y: 0.2,
                    w: 0.3,
                    h: 0.3,
                }),
            })
            .expect("tag photo");
        vault
            .add_enrolment_face_reference_from_bytes(
                &mia.id,
                "secret-enrolment-portrait.jpg",
                b"enrolment-bytes",
                NormalizedFaceBox {
                    x: 0.1,
                    y: 0.1,
                    w: 0.4,
                    h: 0.4,
                },
            )
            .expect("add enrolment");
        vault
            .add_face_rejection(AddFaceRejectionInput {
                photo_id: photo.id.clone(),
                student_id: mia.id.clone(),
                face_box: NormalizedFaceBox {
                    x: 0.5,
                    y: 0.5,
                    w: 0.2,
                    h: 0.2,
                },
            })
            .expect("add rejection");
        vault
            .add_face_dismissal(AddFaceDismissalInput {
                photo_id: photo.id.clone(),
                face_box: NormalizedFaceBox {
                    x: 0.7,
                    y: 0.1,
                    w: 0.1,
                    h: 0.1,
                },
            })
            .expect("add dismissal");

        for mode in [McpMode::LocalDesktop, McpMode::EmbeddedMobile] {
            let mut server = McpServer::new_with_mode(
                Vault::open(&temp.path().join("BiometricGuardrailVault")).expect("reopen"),
                mode,
            );

            // 1. tools/list: both photo coverage tools are readOnlyHint=true, destructiveHint=false
            //    and zero Photo Coverage mutation tools exist.
            let tools_resp = server
                .handle_line(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string())
                .expect("tools/list");
            let tools = tools_resp.result.expect("result")["tools"]
                .as_array()
                .expect("tools")
                .clone();

            for tool_name in ["list_photo_activities", "get_semester_photo_report_summary"] {
                let tool = tools
                    .iter()
                    .find(|t| t["name"] == tool_name)
                    .unwrap_or_else(|| panic!("missing {tool_name} in {mode:?}"));
                assert_eq!(tool["annotations"]["readOnlyHint"], true);
                assert_eq!(tool["annotations"]["destructiveHint"], false);
            }

            let forbidden_tools = [
                "create_photo_activity",
                "update_photo_activity",
                "delete_photo_activity",
                "import_classroom_photo",
                "delete_classroom_photo",
                "move_classroom_photo",
                "upsert_photo_tag",
                "remove_photo_tag",
                "set_student_face_consent",
                "add_face_reference",
                "delete_face_reference",
                "forget_student_face_data",
                "select_photo_for_report",
                "set_photo_report_done",
                "export_photo_reports",
            ];
            for forbidden in forbidden_tools {
                assert!(
                    !tools.iter().any(|t| t["name"] == forbidden),
                    "forbidden mutation tool {forbidden} exposed in {mode:?}"
                );
            }

            // 2. Call overview, list_photo_activities, get_semester_photo_report_summary
            //    and assert no biometric or media path/filename/URL/base64 leaks.
            let responses = [
                serde_json::to_string(&extract_tool_json(
                    &server.call_tool("get_vault_overview", json!({})),
                ))
                .expect("serialize overview"),
                serde_json::to_string(&extract_tool_json(
                    &server.call_tool("list_photo_activities", json!({})),
                ))
                .expect("serialize activities"),
                serde_json::to_string(&extract_tool_json(
                    &server.call_tool("get_semester_photo_report_summary", json!({})),
                ))
                .expect("serialize report summary"),
            ];
            let forbidden_substrings = [
                "secret-cover-img",
                "secret-child-photo",
                "secret-enrolment-portrait",
                "classroom_photos",
                "enrolments",
                "faceConsent",
                "face_consent",
                "faceBox",
                "face_box",
                "photoTags",
                "photo_tags",
                "referenceGallery",
                "faceRejections",
                "faceDismissals",
                "faceCache",
                "coverRelativePath",
                "coverSha256",
                "relativePath",
                "base64",
            ];
            for body in responses {
                for needle in forbidden_substrings {
                    assert!(
                        !body.contains(needle),
                        "forbidden biometric/media string '{needle}' leaked in {mode:?}: {body}"
                    );
                }
            }
        }
    }

    #[test]
    fn phase4_legacy_import_archiving_pruning_offload_and_face_cache_are_strictly_excluded_from_mcp() {
        use crate::mcp::tools::list_tools_for_mode_with_mobile;

        let temp = TempDir::new().expect("temp dir");
        let vault_root = temp.path().join("Phase4McpGuardrailVault");
        let _vault = Vault::create(&vault_root).expect("create vault");

        let forbidden_tool_names = [
            "preview_legacy_import",
            "execute_legacy_import",
            "import_legacy_data",
            "import_fieldnotes",
            "import_photo_vault",
            "set_semester_archived",
            "archive_semester",
            "unarchive_semester",
            "get_classroom_storage_summary",
            "classroom_storage_summary",
            "export_semester_archive",
            "prune_semester_photos",
            "offload_archived_semester_photos",
            "offload_semester_photos",
            "clear_local_face_cache",
            "clear_face_cache",
        ];
        let forbidden_name_substrings = [
            "legacy",
            "prune",
            "offload",
            "archive_semester",
            "semester_archived",
            "semester_archive",
            "classroom_storage",
            "face_cache",
        ];

        for (mode, has_mobile_printing) in [
            (McpMode::LocalDesktop, false),
            (McpMode::EmbeddedMobile, false),
            (McpMode::EmbeddedMobile, true),
        ] {
            let tools = list_tools_for_mode_with_mobile(mode, has_mobile_printing);
            for tool in &tools {
                let lower = tool.name.to_ascii_lowercase();
                for forbidden in forbidden_tool_names {
                    assert_ne!(
                        lower, forbidden,
                        "forbidden Phase 4 tool '{forbidden}' exposed in {mode:?} (mobile_print={has_mobile_printing})"
                    );
                }
                for needle in forbidden_name_substrings {
                    assert!(
                        !lower.contains(needle),
                        "tool '{}' matches forbidden Phase 4 pattern '{needle}' in {mode:?} (mobile_print={has_mobile_printing})",
                        tool.name
                    );
                }
            }
        }

        // Also verify via full JSON-RPC server (tools/list, tools/call, resources/list, prompts/list).
        for mode in [McpMode::LocalDesktop, McpMode::EmbeddedMobile] {
            let mut server =
                McpServer::new_with_mode(Vault::open(&vault_root).expect("open"), mode);

            let tools_resp = server
                .handle_line(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string())
                .expect("tools/list");
            let tools = tools_resp.result.expect("tools result")["tools"]
                .as_array()
                .expect("tools array")
                .clone();
            for forbidden in forbidden_tool_names {
                assert!(
                    !tools.iter().any(|t| t["name"] == forbidden),
                    "forbidden Phase 4 tool '{forbidden}' appeared in tools/list for {mode:?}"
                );
                let call_res = server.call_tool(forbidden, json!({}));
                assert!(
                    call_res.is_error,
                    "calling forbidden Phase 4 tool '{forbidden}' must fail in {mode:?}"
                );
            }

            let resources_resp = server
                .handle_line(
                    &json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/list" }).to_string(),
                )
                .expect("resources/list");
            let resources_json = serde_json::to_string(&resources_resp.result.expect("resources"))
                .expect("serialize resources")
                .to_ascii_lowercase();
            for needle in forbidden_name_substrings {
                assert!(
                    !resources_json.contains(needle),
                    "forbidden Phase 4 keyword '{needle}' exposed in resources/list for {mode:?}: {resources_json}"
                );
            }

            let prompts_resp = server
                .handle_line(
                    &json!({ "jsonrpc": "2.0", "id": 3, "method": "prompts/list" }).to_string(),
                )
                .expect("prompts/list");
            let prompts_json = serde_json::to_string(&prompts_resp.result.expect("prompts"))
                .expect("serialize prompts")
                .to_ascii_lowercase();
            for needle in forbidden_name_substrings {
                assert!(
                    !prompts_json.contains(needle),
                    "forbidden Phase 4 keyword '{needle}' exposed in prompts/list for {mode:?}: {prompts_json}"
                );
            }
        }
    }
}
