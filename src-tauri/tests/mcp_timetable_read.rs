use std::fs;
use std::io::Cursor;

use chrono::{Datelike, Duration, Local};
use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::vault::{
    AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
    CreateFileAssetFromBytesInput, CreateLessonInput, CreateTextAssetInput,
    HideTimetableWeekRowInput, SaveScheduleTemplateInput, ScheduleTemplateRowInput,
    ScheduleTemplateSlotInput, SetTimetableDayOffInput, SetTimetableWeekNoteInput,
    TimetableItemKind, UpdateTimetableSlotInput, Vault,
};
use serde_json::{json, Value};
use tempfile::TempDir;

fn run_stdio_session(vault: Vault, messages: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for msg in messages {
        input.push_str(&serde_json::to_string(msg).expect("serialize request"));
        input.push('\n');
    }

    let mut output = Vec::new();
    let mut server = McpServer::new(vault);
    server
        .serve(Cursor::new(input.as_bytes()), &mut output)
        .expect("serve stdio");

    String::from_utf8(output)
        .expect("utf8 stdout")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<Value>(line).expect("parse response json"))
        .collect()
}

fn current_local_monday_iso() -> String {
    let today = Local::now().date_naive();
    let offset = i64::from(today.weekday().num_days_from_monday());
    (today - Duration::days(offset))
        .format("%Y-%m-%d")
        .to_string()
}

fn sample_template_input() -> SaveScheduleTemplateInput {
    SaveScheduleTemplateInput {
        active_weekdays: vec![1, 2, 3, 4, 5],
        rows: vec![
            ScheduleTemplateRowInput {
                id: None,
                start_time: "08:30".to_string(),
                end_time: Some("09:00".to_string()),
                default_label: Some("Circle Time".to_string()),
                slots: vec![],
            },
            ScheduleTemplateRowInput {
                id: None,
                start_time: "10:30".to_string(),
                end_time: Some("11:15".to_string()),
                default_label: Some("IB".to_string()),
                slots: vec![
                    ScheduleTemplateSlotInput {
                        weekday: 2,
                        label_override: Some("P.E.".to_string()),
                        no_plan_needed: true,
                    },
                    ScheduleTemplateSlotInput {
                        weekday: 4,
                        label_override: Some("Music".to_string()),
                        no_plan_needed: false,
                    },
                ],
            },
        ],
    }
}

#[test]
fn overview_resource_and_tool_include_timetable_summary() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("OverviewTimetableVault");
    let vault = Vault::create(&vault_root).expect("create vault");
    let expected_monday = current_local_monday_iso();

    // Brand-new Vault: no Schedule Template, 0 planned weeks
    let initial_responses = run_stdio_session(
        vault,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "resources/read",
                "params": { "uri": "vault://overview" }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "get_vault_overview", "arguments": {} }
            }),
        ],
    );

    let resource_overview: Value = serde_json::from_str(
        initial_responses[0]["result"]["contents"][0]["text"]
            .as_str()
            .expect("overview resource text"),
    )
    .expect("overview resource json");
    let tool_overview: Value = serde_json::from_str(
        initial_responses[1]["result"]["content"][0]["text"]
            .as_str()
            .expect("overview tool text"),
    )
    .expect("overview tool json");
    assert_eq!(initial_responses[1]["result"]["isError"], false);
    assert_eq!(resource_overview, tool_overview);
    assert_eq!(
        resource_overview["timetable"],
        json!({
            "currentWeekStartDate": expected_monday,
            "plannedWeekCount": 0,
            "hasScheduleTemplate": false
        })
    );

    // Save a Schedule Template, materialize two weeks, and read one untouched week
    let mut vault = Vault::open(&vault_root).expect("reopen vault");
    vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    vault
        .set_timetable_week_note(SetTimetableWeekNoteInput {
            week_start_date: "2026-03-09".to_string(),
            note: Some("Weather Week".to_string()),
        })
        .expect("materialize week 1");
    vault
        .set_timetable_week_note(SetTimetableWeekNoteInput {
            week_start_date: "2026-03-16".to_string(),
            note: Some("Spring Crafts".to_string()),
        })
        .expect("materialize week 2");
    let untouched = vault
        .get_timetable_week("2026-03-23")
        .expect("read untouched week");
    assert!(!untouched.is_materialized);

    let updated_responses = run_stdio_session(
        vault,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "resources/read",
                "params": { "uri": "vault://overview" }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "get_vault_overview", "arguments": {} }
            }),
        ],
    );

    let updated_resource: Value = serde_json::from_str(
        updated_responses[0]["result"]["contents"][0]["text"]
            .as_str()
            .expect("updated overview resource text"),
    )
    .expect("updated overview resource json");
    let updated_tool: Value = serde_json::from_str(
        updated_responses[1]["result"]["content"][0]["text"]
            .as_str()
            .expect("updated overview tool text"),
    )
    .expect("updated overview tool json");
    assert_eq!(updated_resource, updated_tool);
    assert_eq!(
        updated_resource["timetable"],
        json!({
            "currentWeekStartDate": expected_monday,
            "plannedWeekCount": 2,
            "hasScheduleTemplate": true
        })
    );
}

#[test]
fn schedule_template_resource_and_tool_return_identical_payload_and_validate_args() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&temp.path().join("TemplateMcpVault")).expect("create vault");
    let saved = vault
        .save_schedule_template(sample_template_input())
        .expect("save schedule template");

    let responses = run_stdio_session(
        vault,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "resources/read",
                "params": { "uri": "vault://schedule-template" }
            }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "get_schedule_template", "arguments": {} }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": "get_schedule_template", "arguments": { "unexpected": true } }
            }),
            json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" }),
        ],
    );

    assert_eq!(responses.len(), 6);

    // resources/list exposes vault://schedule-template with application/json
    let resources = responses[0]["result"]["resources"]
        .as_array()
        .expect("resources array");
    let tpl_resource = resources
        .iter()
        .find(|r| r["uri"] == "vault://schedule-template")
        .expect("vault://schedule-template listed");
    assert_eq!(tpl_resource["mimeType"], "application/json");

    // resources/read returns Schedule Template JSON
    let resource_entry = &responses[1]["result"]["contents"][0];
    assert_eq!(resource_entry["uri"], "vault://schedule-template");
    assert_eq!(resource_entry["mimeType"], "application/json");
    let resource_payload: Value =
        serde_json::from_str(resource_entry["text"].as_str().expect("resource text"))
            .expect("valid template json");
    assert_eq!(resource_payload["activeWeekdays"], json!([1, 2, 3, 4, 5]));
    assert_eq!(resource_payload["rows"].as_array().expect("rows").len(), 2);
    assert_eq!(resource_payload["rows"][0]["id"], saved.rows[0].id);
    assert_eq!(resource_payload["rows"][0]["defaultLabel"], "Circle Time");
    let tue_slot = resource_payload["rows"][1]["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 2)
        .expect("tuesday slot");
    assert_eq!(tue_slot["labelOverride"], "P.E.");
    assert_eq!(tue_slot["noPlanNeeded"], true);

    // tools/list advertises get_schedule_template as read-only & non-destructive
    let tools = responses[2]["result"]["tools"]
        .as_array()
        .expect("tools array");
    let tool = tools
        .iter()
        .find(|t| t["name"] == "get_schedule_template")
        .expect("get_schedule_template listed");
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    assert_eq!(tool["annotations"]["destructiveHint"], false);
    assert_eq!(tool["inputSchema"]["additionalProperties"], false);

    // tools/call get_schedule_template matches vault://schedule-template
    assert_eq!(responses[3]["result"]["isError"], false);
    let tool_payload: Value = serde_json::from_str(
        responses[3]["result"]["content"][0]["text"]
            .as_str()
            .expect("tool text"),
    )
    .expect("valid tool json");
    assert_eq!(tool_payload, resource_payload);

    // unknown arg produces structured isError: true without dropping stdio connection
    assert_eq!(responses[4]["result"]["isError"], true);
    assert_eq!(responses[5]["result"], json!({}));
}

#[test]
fn list_timetable_weeks_supports_ordering_filters_item_lookup_limits_and_validation() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&temp.path().join("ListWeeksVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let circle_row_id = template.rows[0].id.clone();

    let raindrop_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");
    let chant_asset = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Cloud Chant".to_string(),
            notes_markdown: "Clap to the rain.".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create text asset");
    let craft_group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Weather Craft Set".to_string()),
            theme_ids: vec![],
            tag_names: vec![],
            asset_ids: vec![],
        })
        .expect("create asset group");

    // Week 1 (2026-03-09): note, 1 scheduled Lesson, 1 unscheduled Asset, Wednesday Day Off
    vault
        .set_timetable_week_note(SetTimetableWeekNoteInput {
            week_start_date: "2026-03-09".to_string(),
            note: Some("Weather Week".to_string()),
        })
        .expect("note w1");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-03-09".to_string(),
            week_row_id: circle_row_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: raindrop_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("add lesson w1");
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: "2026-03-09".to_string(),
            item_kind: TimetableItemKind::Asset,
            item_id: chant_asset.id.clone(),
            target_index: None,
        })
        .expect("add unscheduled asset w1");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2026-03-09".to_string(),
            weekday: 3,
            is_day_off: true,
            reason: Some("Staff Training".to_string()),
        })
        .expect("day off w1");

    // Week 2 (2026-03-16): Asset Group in Slot
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-03-16".to_string(),
            week_row_id: circle_row_id.clone(),
            weekday: 2,
            item_kind: TimetableItemKind::AssetGroup,
            item_id: craft_group.id.clone(),
            target_index: None,
        })
        .expect("add group w2");

    // Week 3 (2026-03-23): Raindrop Rhythm in Unscheduled Tray only
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: "2026-03-23".to_string(),
            item_kind: TimetableItemKind::Lesson,
            item_id: raindrop_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("add unscheduled lesson w3");

    // Week 4 (2026-03-30): untouched (read only, must NOT appear in list_timetable_weeks)
    let untouched = vault
        .get_timetable_week("2026-03-30")
        .expect("read untouched");
    assert!(!untouched.is_materialized);

    let responses = run_stdio_session(
        vault,
        &[
            // 1. All materialized weeks ordered newest-first
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": { "name": "list_timetable_weeks", "arguments": {} }
            }),
            // 2. Date-range filter using mid-week dates (normalized to Monday)
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "list_timetable_weeks",
                    "arguments": { "from_date": "2026-03-11", "to_date": "2026-03-19" }
                }
            }),
            // 3. Item lookup across Slots AND Unscheduled Trays
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "list_timetable_weeks",
                    "arguments": {
                        "item_kind": "lesson",
                        "item_id": raindrop_lesson.summary.id
                    }
                }
            }),
            // 4. Asset Group lookup
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "list_timetable_weeks",
                    "arguments": {
                        "item_kind": "asset_group",
                        "item_id": craft_group.id
                    }
                }
            }),
            // 5. Limit pagination preserves totalCount
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "list_timetable_weeks",
                    "arguments": { "limit": 2 }
                }
            }),
            // 6. Partial item filter (item_kind only) -> structured error
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "list_timetable_weeks",
                    "arguments": { "item_kind": "lesson" }
                }
            }),
            // 7. Partial item filter (item_id only) -> structured error
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "list_timetable_weeks",
                    "arguments": { "item_id": raindrop_lesson.summary.id }
                }
            }),
            // 8. Invalid date -> structured error
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "list_timetable_weeks",
                    "arguments": { "from_date": "not-a-date" }
                }
            }),
            // 9. Connection stays alive
            json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" }),
        ],
    );

    assert_eq!(responses.len(), 9);

    let parse_ok = |idx: usize| -> Value {
        assert_eq!(
            responses[idx]["result"]["isError"], false,
            "response {idx} failed: {}",
            responses[idx]
        );
        serde_json::from_str(
            responses[idx]["result"]["content"][0]["text"]
                .as_str()
                .expect("tool text"),
        )
        .expect("json")
    };

    // 1. Newest-first ordering & summary fields
    let all = parse_ok(0);
    assert_eq!(all["totalCount"], 3);
    let weeks = all["weeks"].as_array().expect("weeks array");
    let starts: Vec<&str> = weeks
        .iter()
        .map(|w| w["weekStartDate"].as_str().expect("weekStartDate"))
        .collect();
    assert_eq!(starts, vec!["2026-03-23", "2026-03-16", "2026-03-09"]);

    let w1 = &weeks[2];
    assert_eq!(w1["note"], "Weather Week");
    assert_eq!(w1["scheduledItemCount"], 1);
    assert_eq!(w1["unscheduledItemCount"], 1);
    assert_eq!(
        w1["daysOff"],
        json!([{
            "weekday": 3,
            "dayName": "Wednesday",
            "date": "2026-03-11",
            "reason": "Staff Training"
        }])
    );
    assert!(w1["updatedAt"].as_str().is_some_and(|s| !s.is_empty()));

    // 2. Date-range filter
    let ranged = parse_ok(1);
    assert_eq!(ranged["totalCount"], 2);
    let ranged_starts: Vec<&str> = ranged["weeks"]
        .as_array()
        .expect("ranged weeks")
        .iter()
        .map(|w| w["weekStartDate"].as_str().expect("start"))
        .collect();
    assert_eq!(ranged_starts, vec!["2026-03-16", "2026-03-09"]);

    // 3. Lesson found in both Slot (2026-03-09) and Unscheduled Tray (2026-03-23)
    let by_lesson = parse_ok(2);
    assert_eq!(by_lesson["totalCount"], 2);
    let lesson_starts: Vec<&str> = by_lesson["weeks"]
        .as_array()
        .expect("lesson weeks")
        .iter()
        .map(|w| w["weekStartDate"].as_str().expect("start"))
        .collect();
    assert_eq!(lesson_starts, vec!["2026-03-23", "2026-03-09"]);

    // 4. Asset Group found in 2026-03-16
    let by_group = parse_ok(3);
    assert_eq!(by_group["totalCount"], 1);
    assert_eq!(by_group["weeks"][0]["weekStartDate"], "2026-03-16");

    // 5. Limit pagination
    let limited = parse_ok(4);
    assert_eq!(limited["totalCount"], 3);
    assert_eq!(limited["weeks"].as_array().expect("limited weeks").len(), 2);
    assert_eq!(limited["weeks"][0]["weekStartDate"], "2026-03-23");
    assert_eq!(limited["weeks"][1]["weekStartDate"], "2026-03-16");

    // 6-8. Structured errors without dropping connection
    assert_eq!(responses[5]["result"]["isError"], true);
    assert_eq!(responses[6]["result"]["isError"], true);
    assert_eq!(responses[7]["result"]["isError"], true);
    assert_eq!(responses[8]["result"], json!({}));
}

#[test]
fn get_timetable_week_handles_default_week_midweek_normalization_untouched_projection_and_template_differs()
{
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("GetWeekVault");
    let expected_current_monday = current_local_monday_iso();

    let (circle_row_id, lesson_id) = {
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let tpl = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Welcome".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        (tpl.rows[0].id.clone(), lesson.summary.id)
    };

    // 1. Default week_date & mid-week date on untouched Vault must NOT write to vault.db
    {
        let vault = Vault::open(&vault_root).expect("open vault");
        let responses = run_stdio_session(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": { "name": "get_timetable_week", "arguments": {} }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "get_timetable_week",
                        "arguments": { "week_date": "2026-03-11" }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "get_timetable_week",
                        "arguments": { "week_date": "bad-date" }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "get_timetable_week",
                        "arguments": { "unknown_field": 123 }
                    }
                }),
                json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }),
            ],
        );

        assert_eq!(responses[0]["result"]["isError"], false);
        let current_week: Value = serde_json::from_str(
            responses[0]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert_eq!(current_week["weekStartDate"], expected_current_monday);
        assert_eq!(current_week["isMaterialized"], false);
        assert_eq!(current_week["templateDiffers"], false);
        assert!(
            current_week.get("prepSummary").is_none(),
            "prepSummary must be omitted by default"
        );

        assert_eq!(responses[1]["result"]["isError"], false);
        let projected: Value = serde_json::from_str(
            responses[1]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert_eq!(projected["weekStartDate"], "2026-03-09");
        assert_eq!(projected["isMaterialized"], false);
        assert_eq!(projected["templateDiffers"], false);
        assert_eq!(
            projected["days"][0],
            json!({
                "weekday": 1,
                "dayName": "Monday",
                "date": "2026-03-09",
                "isExtraDay": false,
                "isDayOff": false,
                "dayOffReason": null
            })
        );
        assert_eq!(projected["days"][2]["dayName"], "Wednesday");
        assert_eq!(projected["days"][2]["date"], "2026-03-11");
        assert_eq!(projected["rows"][1]["slots"][1]["effectiveLabel"], "P.E.");
        assert_eq!(
            projected["rows"][1]["slots"][1]["effectiveNoPlanNeeded"],
            true
        );

        // Structured errors without dropping stdio connection
        assert_eq!(responses[2]["result"]["isError"], true);
        assert_eq!(responses[3]["result"]["isError"], true);
        assert_eq!(responses[4]["result"], json!({}));
    }

    // Confirm zero weeks were persisted by read-only projections (ADR-0009)
    {
        let vault = Vault::open(&vault_root).expect("reopen vault");
        let summary = vault
            .get_timetable_overview_summary()
            .expect("overview summary");
        assert_eq!(summary.planned_week_count, 0);
    }

    // 2. Materialize 2026-03-09, then mutate global Schedule Template to verify templateDiffers
    {
        let mut vault = Vault::open(&vault_root).expect("reopen vault");
        vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2026-03-09".to_string(),
                note: Some("Spring Kickoff".to_string()),
            })
            .expect("note");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: circle_row_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson_id.clone(),
                target_index: None,
            })
            .expect("add item");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: circle_row_id.clone(),
                weekday: 1,
                freeform_note: Some("Bring welcome banner".to_string()),
                ..Default::default()
            })
            .expect("update slot");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 5,
                is_day_off: true,
                reason: Some("Holiday".to_string()),
            })
            .expect("day off");

        // Update template so materialized 2026-03-09 differs while untouched 2026-03-16 inherits new template
        vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5],
                rows: vec![ScheduleTemplateRowInput {
                    id: Some(circle_row_id.clone()),
                    start_time: "08:45".to_string(),
                    end_time: Some("09:15".to_string()),
                    default_label: Some("Updated Circle".to_string()),
                    slots: vec![],
                }],
            })
            .expect("update template");

        let responses = run_stdio_session(
            vault,
            &[
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "get_timetable_week",
                        "arguments": { "week_date": "2026-03-12" }
                    }
                }),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "get_timetable_week",
                        "arguments": { "week_date": "2026-03-16" }
                    }
                }),
            ],
        );

        let mat_week: Value = serde_json::from_str(
            responses[0]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert_eq!(mat_week["weekStartDate"], "2026-03-09");
        assert_eq!(mat_week["isMaterialized"], true);
        assert_eq!(mat_week["templateDiffers"], true);
        assert_eq!(mat_week["note"], "Spring Kickoff");
        assert_eq!(mat_week["days"][4]["dayName"], "Friday");
        assert_eq!(mat_week["days"][4]["isDayOff"], true);
        assert_eq!(mat_week["days"][4]["dayOffReason"], "Holiday");
        assert_eq!(
            mat_week["rows"][0]["slots"][0]["freeformNote"],
            "Bring welcome banner"
        );
        assert_eq!(
            mat_week["rows"][0]["slots"][0]["items"][0]["target"]["itemKind"],
            "lesson"
        );
        assert_eq!(
            mat_week["rows"][0]["slots"][0]["items"][0]["target"]["lesson"]["title"],
            "Morning Welcome"
        );

        let future_week: Value = serde_json::from_str(
            responses[1]["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("json");
        assert_eq!(future_week["weekStartDate"], "2026-03-16");
        assert_eq!(future_week["isMaterialized"], false);
        assert_eq!(future_week["templateDiffers"], false);
        assert_eq!(future_week["rows"].as_array().expect("rows").len(), 1);
        assert_eq!(future_week["rows"][0]["defaultLabel"], "Updated Circle");
    }
}

#[test]
fn get_timetable_week_prep_summary_matches_bundle_exclusion_dedup_missing_assets_and_estimate() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&temp.path().join("PrepSummaryVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let row0_id = template.rows[0].id.clone();
    let row1_id = template.rows[1].id.clone();

    // Active scheduled Lesson A (Monday): Tambourine + Blue Scarves + present file Asset
    let lesson_a = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm".to_string(),
            theme_ids: vec![],
        })
        .expect("lesson A");
    vault
        .add_prop(&lesson_a.summary.id, "Tambourine")
        .expect("prop A1");
    vault
        .add_prop(&lesson_a.summary.id, "Blue Scarves")
        .expect("prop A2");
    vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "raindrop-lyrics.txt".to_string(),
            bytes: b"Drip drop goes the raindrop rhythm song!".to_vec(),
            title: Some("Raindrop Lyrics".to_string()),
            notes_markdown: String::new(),
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(lesson_a.summary.id.clone()),
            group_id: None,
        })
        .expect("present file asset");

    // Active scheduled Lesson B (Tuesday): lowercase "tambourine" (dedups with A) + Rain Sticks + missing file Asset
    let lesson_b = vault
        .create_lesson(CreateLessonInput {
            title: "Storm Orchestra".to_string(),
            theme_ids: vec![],
        })
        .expect("lesson B");
    vault
        .add_prop(&lesson_b.summary.id, "tambourine")
        .expect("prop B1");
    vault
        .add_prop(&lesson_b.summary.id, "Rain Sticks")
        .expect("prop B2");
    let missing_asset = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "storm-cards.txt".to_string(),
            bytes: b"Thunder flashcard pack".to_vec(),
            title: Some("Storm Cards".to_string()),
            notes_markdown: String::new(),
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: Some(lesson_b.summary.id.clone()),
            group_id: None,
        })
        .expect("file asset to remove");
    // Delete the backing file on disk so it surfaces in missingAssets
    let missing_disk_path = vault
        .root()
        .join(missing_asset.relative_path.as_deref().expect("rel path"));
    fs::remove_file(&missing_disk_path).expect("delete file to trigger missing warning");

    // Active Unscheduled Tray Lesson C: uppercase "BLUE SCARVES" (dedups with A) + Cotton Balls
    let lesson_c = vault
        .create_lesson(CreateLessonInput {
            title: "Cloud Collage".to_string(),
            theme_ids: vec![],
        })
        .expect("lesson C");
    vault
        .add_prop(&lesson_c.summary.id, "BLUE SCARVES")
        .expect("prop C1");
    vault
        .add_prop(&lesson_c.summary.id, "Cotton Balls")
        .expect("prop C2");

    // Excluded Lesson D on Day Off (Wednesday)
    let lesson_day_off = vault
        .create_lesson(CreateLessonInput {
            title: "Cancelled Parade".to_string(),
            theme_ids: vec![],
        })
        .expect("lesson D");
    vault
        .add_prop(&lesson_day_off.summary.id, "Parade Flags")
        .expect("prop D1");

    // Excluded Lesson E on hidden Row 1 (Monday)
    let lesson_hidden = vault
        .create_lesson(CreateLessonInput {
            title: "Hidden Activity".to_string(),
            theme_ids: vec![],
        })
        .expect("lesson E");
    vault
        .add_prop(&lesson_hidden.summary.id, "Hidden Cones")
        .expect("prop E1");

    // Populate week 2026-04-06
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-04-06".to_string(),
            week_row_id: row0_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson_a.summary.id.clone(),
            target_index: None,
        })
        .expect("schedule A");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-04-06".to_string(),
            week_row_id: row0_id.clone(),
            weekday: 2,
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson_b.summary.id.clone(),
            target_index: None,
        })
        .expect("schedule B");
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: "2026-04-06".to_string(),
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson_c.summary.id.clone(),
            target_index: None,
        })
        .expect("unscheduled C");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-04-06".to_string(),
            week_row_id: row0_id.clone(),
            weekday: 3,
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson_day_off.summary.id.clone(),
            target_index: None,
        })
        .expect("schedule D on Wed");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2026-04-06".to_string(),
            weekday: 3,
            is_day_off: true,
            reason: Some("Field Trip".to_string()),
        })
        .expect("mark Wed day off");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-04-06".to_string(),
            week_row_id: row1_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson_hidden.summary.id.clone(),
            target_index: None,
        })
        .expect("schedule E on row1");
    vault
        .hide_timetable_week_row(HideTimetableWeekRowInput {
            week_start_date: "2026-04-06".to_string(),
            row_id: row1_id.clone(),
        })
        .expect("hide row1");

    let responses = run_stdio_session(
        vault,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "get_timetable_week",
                    "arguments": {
                        "week_date": "2026-04-08",
                        "include_prep_summary": false
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "get_timetable_week",
                    "arguments": {
                        "week_date": "2026-04-08",
                        "include_prep_summary": true
                    }
                }
            }),
        ],
    );

    let without_prep: Value = serde_json::from_str(
        responses[0]["result"]["content"][0]["text"]
            .as_str()
            .expect("text"),
    )
    .expect("json");
    assert!(without_prep.get("prepSummary").is_none());

    assert_eq!(responses[1]["result"]["isError"], false);
    let with_prep: Value = serde_json::from_str(
        responses[1]["result"]["content"][0]["text"]
            .as_str()
            .expect("text"),
    )
    .expect("json");
    let prep = &with_prep["prepSummary"];

    assert_eq!(prep["excludedInactiveItemCount"], 2);

    // propsByLesson: chronological scheduled Lessons first, then Unscheduled Tray
    assert_eq!(
        prep["propsByLesson"],
        json!([
            {
                "lessonId": lesson_a.summary.id,
                "lessonTitle": "Raindrop Rhythm",
                "placementSource": "scheduled",
                "props": ["Tambourine", "Blue Scarves"]
            },
            {
                "lessonId": lesson_b.summary.id,
                "lessonTitle": "Storm Orchestra",
                "placementSource": "scheduled",
                "props": ["tambourine", "Rain Sticks"]
            },
            {
                "lessonId": lesson_c.summary.id,
                "lessonTitle": "Cloud Collage",
                "placementSource": "unscheduled",
                "props": ["BLUE SCARVES", "Cotton Balls"]
            }
        ])
    );

    // deduplicatedProps: case-insensitive dedup preserving first-seen casing & order
    assert_eq!(
        prep["deduplicatedProps"],
        json!([
            {
                "label": "Tambourine",
                "lessonTitles": ["Raindrop Rhythm", "Storm Orchestra"]
            },
            {
                "label": "Blue Scarves",
                "lessonTitles": ["Raindrop Rhythm", "Cloud Collage"]
            },
            {
                "label": "Rain Sticks",
                "lessonTitles": ["Storm Orchestra"]
            },
            {
                "label": "Cotton Balls",
                "lessonTitles": ["Cloud Collage"]
            }
        ])
    );

    // missingAssets surfaces the deleted Storm Cards file
    let missing = prep["missingAssets"].as_array().expect("missingAssets");
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0]["assetId"], missing_asset.id);
    assert_eq!(missing[0]["lessonTitle"], "Storm Orchestra");

    // bundleEstimate reflects the 1 present file asset + overhead bytes
    assert_eq!(prep["bundleEstimate"]["assetCount"], 1);
    assert!(
        prep["bundleEstimate"]["totalBytes"]
            .as_u64()
            .expect("totalBytes")
            > 0
    );
}
