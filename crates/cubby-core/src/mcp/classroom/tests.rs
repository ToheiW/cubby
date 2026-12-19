use serde_json::{json, Value};
use tempfile::TempDir;

use crate::mcp::protocol::ToolContent;
use crate::mcp::{McpMode, McpServer};
use crate::vault::{
    CreateClassInput, CreateMonthlyReportInput, CreateObservationInput, CreateReportSectionInput,
    CreateStudentInput, CreateUnsortedNoteInput, MonthlyReportStatus, UnsortedNoteSource, Vault,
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
