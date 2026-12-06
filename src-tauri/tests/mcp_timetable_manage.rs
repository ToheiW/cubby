mod common;

use common::{parse_tool_ok, run_stdio_session, sample_three_row_template_input};
use lesson_vault_lib::vault::{
    AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateLessonInput,
    CreateTextAssetInput, SaveScheduleTemplateInput, ScheduleTemplateRowInput,
    SetTimetableDayOffInput, SetTimetableWeekNoteInput, TimetableItemKind,
    UpdateTimetableSlotInput, Vault,
};
use serde_json::json;
use tempfile::TempDir;

#[test]
fn manage_timetable_week_sets_notes_days_off_and_extra_days_without_mutating_template() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&temp.path().join("ManageDaysVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let circle_tid = template.rows[0].id.clone();

    let rain_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-03-09".to_string(),
            week_row_id: circle_tid.clone(),
            weekday: 3,
            item_kind: TimetableItemKind::Lesson,
            item_id: rain_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("seed wednesday item");

    let responses = run_stdio_session(
        vault,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            // 2. set_note using mid-week date (normalizes to Monday 2026-03-09)
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-11",
                        "action": "set_note",
                        "note": "Weather & Seasons Week"
                    }
                }
            }),
            // 3. Clear note explicitly with empty string
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "set_note",
                        "note": "   "
                    }
                }
            }),
            // 4. set_day_off using named weekday ("Wednesday"), preserving Wednesday placement
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-11",
                        "action": "set_day_off",
                        "weekday": "Wednesday",
                        "is_day_off": true,
                        "reason": "Staff Training"
                    }
                }
            }),
            // 5. Clear Day Off using integer weekday (3)
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "set_day_off",
                        "weekday": 3,
                        "is_day_off": false
                    }
                }
            }),
            // 6. set_day_off on inactive Saturday -> structured isError: true
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "set_day_off",
                        "weekday": "sat",
                        "is_day_off": true
                    }
                }
            }),
            // 7. toggle_extra_day enables Saturday ("SAT") for this week only
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "toggle_extra_day",
                        "weekday": "SAT",
                        "enabled": true
                    }
                }
            }),
            // 8. Verify global Schedule Template was NOT mutated
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "get_schedule_template",
                    "arguments": {}
                }
            }),
            // 9. toggle_extra_day disables Saturday using integer weekday (6)
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "toggle_extra_day",
                        "weekday": 6,
                        "enabled": false
                    }
                }
            }),
            // 10. Attempting to disable a template weekday (Monday) returns isError: true
            json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "toggle_extra_day",
                        "weekday": "mon",
                        "enabled": false
                    }
                }
            }),
        ],
    );

    // 1. Tool registration and safety annotations
    let tools = responses[0]["result"]["tools"]
        .as_array()
        .expect("tools array");
    let manage_tool = tools
        .iter()
        .find(|t| t["name"] == "manage_timetable_week")
        .expect("manage_timetable_week registered");
    assert_eq!(manage_tool["annotations"]["readOnlyHint"], false);
    assert_eq!(manage_tool["annotations"]["destructiveHint"], false);
    assert_eq!(manage_tool["inputSchema"]["type"], "object");
    assert_eq!(manage_tool["inputSchema"]["additionalProperties"], false);

    // 2. set_note
    let noted = parse_tool_ok(&responses[1]);
    assert_eq!(noted["weekStartDate"], "2026-03-09");
    assert_eq!(noted["isMaterialized"], true);
    assert_eq!(noted["templateDiffers"], false);
    assert_eq!(noted["note"], "Weather & Seasons Week");
    assert_eq!(noted["days"][0]["dayName"], "Monday");
    assert_eq!(noted["days"][0]["date"], "2026-03-09");

    // 3. Clear note
    let cleared = parse_tool_ok(&responses[2]);
    assert!(cleared["note"].is_null());

    // 4. Day Off set (placements preserved)
    let wed_off = parse_tool_ok(&responses[3]);
    let wed_day = wed_off["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["weekday"] == 3)
        .expect("wednesday");
    assert_eq!(wed_day["dayName"], "Wednesday");
    assert_eq!(wed_day["date"], "2026-03-11");
    assert_eq!(wed_day["isDayOff"], true);
    assert_eq!(wed_day["dayOffReason"], "Staff Training");
    let wed_slot = wed_off["rows"][0]["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 3)
        .expect("wed slot");
    assert_eq!(wed_slot["items"].as_array().expect("items").len(), 1);
    assert_eq!(
        wed_slot["items"][0]["target"]["lesson"]["title"],
        "Raindrop Rhythm"
    );

    // 5. Day Off cleared
    let wed_on = parse_tool_ok(&responses[4]);
    let wed_day_after = wed_on["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["weekday"] == 3)
        .expect("wednesday");
    assert_eq!(wed_day_after["isDayOff"], false);
    assert!(wed_day_after["dayOffReason"].is_null());

    // 6. Inactive weekday Day Off -> isError: true
    assert_eq!(responses[5]["result"]["isError"], true);

    // 7. Extra Saturday enabled
    let with_sat = parse_tool_ok(&responses[6]);
    let sat_day = with_sat["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["weekday"] == 6)
        .expect("saturday added");
    assert_eq!(sat_day["dayName"], "Saturday");
    assert_eq!(sat_day["date"], "2026-03-14");
    assert_eq!(sat_day["isExtraDay"], true);

    // 8. Global Schedule Template untouched
    let tpl = parse_tool_ok(&responses[7]);
    assert_eq!(tpl["activeWeekdays"], json!([1, 2, 3, 4, 5]));

    // 9. Extra Saturday disabled
    let without_sat = parse_tool_ok(&responses[8]);
    assert!(without_sat["days"]
        .as_array()
        .expect("days")
        .iter()
        .all(|d| d["weekday"] != 6));

    // 10. Disabling template weekday -> isError: true
    assert_eq!(responses[9]["result"]["isError"], true);
}

#[test]
fn manage_timetable_week_upserts_hides_restores_and_reorders_rows_for_week_only() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&temp.path().join("ManageRowsVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let circle_tid = template.rows[0].id.clone();
    let ib_tid = template.rows[1].id.clone();
    let music_tid = template.rows[2].id.clone();

    let music_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Rhythm Clapping".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");
    // Pre-schedule a Lesson on the Music row so we can verify hide_row/restore_row keep it intact
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-03-16".to_string(),
            week_row_id: music_tid.clone(),
            weekday: 4,
            item_kind: TimetableItemKind::Lesson,
            item_id: music_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("seed music item");

    let responses = run_stdio_session(
        vault,
        &[
            // 1. Add a new week-only row
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-18",
                        "action": "upsert_row",
                        "start_time": "15:30",
                        "end_time": "16:00",
                        "default_label": "Afternoon Assembly"
                    }
                }
            }),
            // 2. Update an existing row (by its source template row ID) for this week only
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "upsert_row",
                        "row_id": circle_tid,
                        "start_time": "08:45",
                        "end_time": "09:15",
                        "default_label": "Extended Circle Time"
                    }
                }
            }),
            // 3. Hide Music row (by template row ID) — placement must remain intact
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "hide_row",
                        "row_id": music_tid
                    }
                }
            }),
            // 4. Restore Music row — placement still intact
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "restore_row",
                        "row_id": music_tid
                    }
                }
            }),
            // 5. Reorder rows (put Music first, then IB, then Circle Time)
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "reorder_rows",
                        "ordered_row_ids": [music_tid, ib_tid, circle_tid]
                    }
                }
            }),
            // 6. Verify global Schedule Template was NOT mutated
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "get_schedule_template",
                    "arguments": {}
                }
            }),
            // 7. Error cases: invalid start_time, unknown row_id, empty ordered_row_ids
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "upsert_row",
                        "start_time": "25:99"
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "hide_row",
                        "row_id": "missing-row-id"
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "reorder_rows",
                        "ordered_row_ids": []
                    }
                }
            }),
        ],
    );

    // 1. Added week-only row
    let added = parse_tool_ok(&responses[0]);
    assert_eq!(added["weekStartDate"], "2026-03-16");
    let rows_after_add = added["rows"].as_array().expect("rows");
    assert_eq!(rows_after_add.len(), 4);
    assert!(rows_after_add[3]["sourceTemplateRowId"].is_null());
    assert_eq!(rows_after_add[3]["startTime"], "15:30");
    assert_eq!(rows_after_add[3]["endTime"], "16:00");
    assert_eq!(rows_after_add[3]["defaultLabel"], "Afternoon Assembly");

    // 2. Updated Circle Time row for this week only
    let updated = parse_tool_ok(&responses[1]);
    let circle_row = updated["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["sourceTemplateRowId"] == circle_tid)
        .expect("circle row");
    assert_eq!(circle_row["startTime"], "08:45");
    assert_eq!(circle_row["endTime"], "09:15");
    assert_eq!(circle_row["defaultLabel"], "Extended Circle Time");

    // 3. Hidden Music row keeps placement intact
    let hidden = parse_tool_ok(&responses[2]);
    let hidden_music = hidden["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["sourceTemplateRowId"] == music_tid)
        .expect("music row");
    assert_eq!(hidden_music["isHidden"], true);
    let thu_slot = hidden_music["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 4)
        .expect("thu slot");
    assert_eq!(thu_slot["items"].as_array().expect("items").len(), 1);
    assert_eq!(
        thu_slot["items"][0]["target"]["lesson"]["title"],
        "Rhythm Clapping"
    );

    // 4. Restored Music row keeps placement intact
    let restored = parse_tool_ok(&responses[3]);
    let restored_music = restored["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["sourceTemplateRowId"] == music_tid)
        .expect("music row");
    assert_eq!(restored_music["isHidden"], false);
    let thu_slot_after = restored_music["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 4)
        .expect("thu slot");
    assert_eq!(thu_slot_after["items"].as_array().expect("items").len(), 1);

    // 5. Reordered rows
    let reordered = parse_tool_ok(&responses[4]);
    let ordered_labels: Vec<&str> = reordered["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|r| r["defaultLabel"].as_str().expect("label"))
        .collect();
    assert_eq!(
        ordered_labels,
        vec![
            "Music",
            "IB",
            "Extended Circle Time",
            "Afternoon Assembly"
        ]
    );

    // 6. Global Schedule Template unchanged
    let tpl = parse_tool_ok(&responses[5]);
    let tpl_rows = tpl["rows"].as_array().expect("template rows");
    assert_eq!(tpl_rows.len(), 3);
    assert_eq!(tpl_rows[0]["startTime"], "08:30");
    assert_eq!(tpl_rows[0]["defaultLabel"], "Circle Time");

    // 7. Validation errors -> isError: true
    assert_eq!(responses[6]["result"]["isError"], true);
    assert_eq!(responses[7]["result"]["isError"], true);
    assert_eq!(responses[8]["result"]["isError"], true);
}

#[test]
fn manage_timetable_week_apply_schedule_template_syncs_and_moves_removed_row_items_to_tray() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&temp.path().join("ApplyTemplateVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save initial template");
    let circle_tid = template.rows[0].id.clone();
    let ib_tid = template.rows[1].id.clone();
    let music_tid = template.rows[2].id.clone();

    let circle_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Morning Greeting".to_string(),
            theme_ids: vec![],
        })
        .expect("circle lesson");
    let music_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Tambourine Parade".to_string(),
            theme_ids: vec![],
        })
        .expect("music lesson");

    // Materialize week 2026-03-09 with items on Circle Time and Music + Friday Day Off
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-03-09".to_string(),
            week_row_id: circle_tid.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: circle_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("seed circle item");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-03-09".to_string(),
            week_row_id: music_tid,
            weekday: 2,
            item_kind: TimetableItemKind::Lesson,
            item_id: music_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("seed music item");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2026-03-09".to_string(),
            weekday: 5,
            is_day_off: true,
            reason: Some("Holiday".to_string()),
        })
        .expect("seed friday day off");

    // Update global Schedule Template: keep Circle Time (updated) and IB, remove Music, add Storytime
    vault
        .save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2, 3, 4, 5],
            rows: vec![
                ScheduleTemplateRowInput {
                    id: Some(circle_tid.clone()),
                    start_time: "08:40".to_string(),
                    end_time: Some("09:10".to_string()),
                    default_label: Some("Morning Circle".to_string()),
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: Some(ib_tid),
                    start_time: "10:30".to_string(),
                    end_time: Some("11:15".to_string()),
                    default_label: Some("IB".to_string()),
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "13:30".to_string(),
                    end_time: Some("14:00".to_string()),
                    default_label: Some("Storytime".to_string()),
                    slots: vec![],
                },
            ],
        })
        .expect("update global template");

    let responses = run_stdio_session(
        vault,
        &[
            // 1. Confirm templateDiffers is true before sync
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "get_timetable_week",
                    "arguments": { "week_date": "2026-03-09" }
                }
            }),
            // 2. apply_schedule_template using mid-week date
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-11",
                        "action": "apply_schedule_template"
                    }
                }
            }),
            // 3. apply_schedule_template on an untouched week stays unmaterialized
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-04-06",
                        "action": "apply_schedule_template"
                    }
                }
            }),
        ],
    );

    let before_sync = parse_tool_ok(&responses[0]);
    assert_eq!(before_sync["templateDiffers"], true);

    let synced = parse_tool_ok(&responses[1]);
    assert_eq!(synced["weekStartDate"], "2026-03-09");
    assert_eq!(synced["isMaterialized"], true);
    assert_eq!(synced["templateDiffers"], false);

    // Rows synced to updated Schedule Template
    let labels: Vec<&str> = synced["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|r| r["defaultLabel"].as_str().expect("label"))
        .collect();
    assert_eq!(labels, vec!["Morning Circle", "IB", "Storytime"]);
    assert_eq!(synced["rows"][0]["startTime"], "08:40");

    // Existing Circle Time placement and Friday Day Off preserved
    let mon_slot = synced["rows"][0]["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 1)
        .expect("mon slot");
    assert_eq!(
        mon_slot["items"][0]["target"]["lesson"]["title"],
        "Morning Greeting"
    );
    let fri_day = synced["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["weekday"] == 5)
        .expect("friday");
    assert_eq!(fri_day["dayName"], "Friday");
    assert_eq!(fri_day["isDayOff"], true);
    assert_eq!(fri_day["dayOffReason"], "Holiday");

    // Removed Music row's Lesson safely moved to Unscheduled Tray (ADR-0009)
    let tray = synced["unscheduledItems"].as_array().expect("tray");
    assert_eq!(tray.len(), 1);
    assert_eq!(tray[0]["target"]["lesson"]["title"], "Tambourine Parade");

    // Untouched week stays unmaterialized
    let untouched = parse_tool_ok(&responses[2]);
    assert_eq!(untouched["weekStartDate"], "2026-04-06");
    assert_eq!(untouched["isMaterialized"], false);
    assert_eq!(untouched["templateDiffers"], false);
}

#[test]
fn manage_timetable_week_copy_week_supports_previous_week_historical_source_and_errors() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&temp.path().join("CopyWeekMcpVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let circle_tid = template.rows[0].id.clone();
    let ib_tid = template.rows[1].id.clone();

    let nov_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Autumn Leaves Inquiry".to_string(),
            theme_ids: vec![],
        })
        .expect("nov lesson");
    let nov_asset = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Leaf Sorting Prompt".to_string(),
            notes_markdown: "Sort by color and shape.".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("nov asset");
    let prev_lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Spring Seeds".to_string(),
            theme_ids: vec![],
        })
        .expect("prev lesson");

    // Historical week 2025-11-10: scheduled Lesson, Slot note, Unscheduled Tray Asset, Day Off, week note
    vault
        .set_timetable_week_note(SetTimetableWeekNoteInput {
            week_start_date: "2025-11-10".to_string(),
            note: Some("Historical Autumn Week".to_string()),
        })
        .expect("nov note");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2025-11-10".to_string(),
            weekday: 3,
            is_day_off: true,
            reason: Some("Historical Holiday".to_string()),
        })
        .expect("nov day off");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2025-11-10".to_string(),
            week_row_id: circle_tid.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: nov_lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("nov slot item");
    vault
        .update_timetable_slot(UpdateTimetableSlotInput {
            week_start_date: "2025-11-10".to_string(),
            week_row_id: circle_tid,
            weekday: 1,
            freeform_note: Some("Collect dry leaves".to_string()),
            ..Default::default()
        })
        .expect("nov slot note");
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: "2025-11-10".to_string(),
            item_kind: TimetableItemKind::Asset,
            item_id: nov_asset.id,
            target_index: None,
        })
        .expect("nov tray item");

    // Previous week 2026-03-09: scheduled Lesson on IB Tuesday + Slot note + Day Off + week note
    vault
        .set_timetable_week_note(SetTimetableWeekNoteInput {
            week_start_date: "2026-03-09".to_string(),
            note: Some("Last Week Note".to_string()),
        })
        .expect("prev note");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2026-03-09".to_string(),
            weekday: 5,
            is_day_off: true,
            reason: Some("Last Friday Off".to_string()),
        })
        .expect("prev day off");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-03-09".to_string(),
            week_row_id: ib_tid.clone(),
            weekday: 2,
            item_kind: TimetableItemKind::Lesson,
            item_id: prev_lesson.summary.id,
            target_index: None,
        })
        .expect("prev slot item");
    vault
        .update_timetable_slot(UpdateTimetableSlotInput {
            week_start_date: "2026-03-09".to_string(),
            week_row_id: ib_tid,
            weekday: 2,
            freeform_note: Some("Watering cans ready".to_string()),
            ..Default::default()
        })
        .expect("prev slot note");

    let responses = run_stdio_session(
        vault,
        &[
            // 1. copy_week omitting source_week_date defaults to target - 7 days (2026-03-09 -> 2026-03-16)
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-18",
                        "action": "copy_week"
                    }
                }
            }),
            // 2. copy_week with explicit historical source_week_date (mid-week dates normalized to Monday)
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-26",
                        "action": "copy_week",
                        "source_week_date": "2025-11-12"
                    }
                }
            }),
            // 3. Non-destructive append: copy historical week into 2026-03-16 (which already has Spring Seeds)
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "copy_week",
                        "source_week_date": "2025-11-10"
                    }
                }
            }),
            // 4. Error: empty default previous week
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-05-04",
                        "action": "copy_week"
                    }
                }
            }),
            // 5. Error: empty explicit historical source week
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-05-04",
                        "action": "copy_week",
                        "source_week_date": "2025-01-06"
                    }
                }
            }),
            // 6. Error: identical normalized source and target week
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-10",
                        "action": "copy_week",
                        "source_week_date": "2026-03-13"
                    }
                }
            }),
            // 7. Error: unknown action
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "delete_week"
                    }
                }
            }),
            // 8. Error: missing required week_date
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "action": "set_note",
                        "note": "Orphan note"
                    }
                }
            }),
            // 9. Error: unknown extra field rejected by deny_unknown_fields
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "action": "set_note",
                        "note": "Valid",
                        "unexpected": true
                    }
                }
            }),
            // 10. Session stays healthy after errors
            json!({ "jsonrpc": "2.0", "id": 10, "method": "ping" }),
        ],
    );

    // 1. Default previous week copy (2026-03-09 -> 2026-03-16)
    let from_prev = parse_tool_ok(&responses[0]);
    assert_eq!(from_prev["weekStartDate"], "2026-03-16");
    assert_eq!(from_prev["isMaterialized"], true);
    assert_eq!(from_prev["templateDiffers"], false);
    assert!(from_prev["note"].is_null());
    assert!(from_prev["days"]
        .as_array()
        .expect("days")
        .iter()
        .all(|d| d["isDayOff"] == false));
    assert_eq!(from_prev["days"][1]["dayName"], "Tuesday");
    assert_eq!(from_prev["days"][1]["date"], "2026-03-17");
    let ib_tue = from_prev["rows"][1]["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 2)
        .expect("ib tue");
    assert_eq!(
        ib_tue["items"][0]["target"]["lesson"]["title"],
        "Spring Seeds"
    );
    assert_eq!(ib_tue["freeformNote"], "Watering cans ready");

    // 2. Explicit historical week copy (2025-11-10 -> 2026-03-23)
    let from_hist = parse_tool_ok(&responses[1]);
    assert_eq!(from_hist["weekStartDate"], "2026-03-23");
    assert_eq!(from_hist["isMaterialized"], true);
    assert!(from_hist["note"].is_null());
    assert!(from_hist["days"]
        .as_array()
        .expect("days")
        .iter()
        .all(|d| d["isDayOff"] == false));
    let circle_mon = from_hist["rows"][0]["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 1)
        .expect("circle mon");
    assert_eq!(
        circle_mon["items"][0]["target"]["lesson"]["title"],
        "Autumn Leaves Inquiry"
    );
    assert_eq!(circle_mon["freeformNote"], "Collect dry leaves");
    assert_eq!(
        from_hist["unscheduledItems"][0]["target"]["asset"]["title"],
        "Leaf Sorting Prompt"
    );

    // 3. Non-destructive append preserved existing Spring Seeds and added historical items
    let appended = parse_tool_ok(&responses[2]);
    assert_eq!(appended["weekStartDate"], "2026-03-16");
    let appended_ib_tue = appended["rows"][1]["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 2)
        .expect("ib tue");
    assert_eq!(
        appended_ib_tue["items"][0]["target"]["lesson"]["title"],
        "Spring Seeds"
    );
    let appended_circle_mon = appended["rows"][0]["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["weekday"] == 1)
        .expect("circle mon");
    assert_eq!(
        appended_circle_mon["items"][0]["target"]["lesson"]["title"],
        "Autumn Leaves Inquiry"
    );
    assert_eq!(
        appended["unscheduledItems"][0]["target"]["asset"]["title"],
        "Leaf Sorting Prompt"
    );

    // 4..9. All errors return structured isError: true
    for idx in 3..=8 {
        assert!(
            responses[idx].get("error").is_none(),
            "tool error at index {idx} must be structured tool isError, not JSON-RPC error: {}",
            responses[idx]
        );
        assert_eq!(
            responses[idx]["result"]["isError"], true,
            "expected isError: true at index {idx}, got: {}",
            responses[idx]
        );
    }

    // 10. Ping succeeds
    assert_eq!(responses[9]["result"], json!({}));
}

#[test]
fn manage_timetable_week_allows_null_unused_schema_fields_and_rejects_cross_action_or_unknown_fields()
{
    let temp = TempDir::new().expect("tempdir");
    let mut vault =
        Vault::create(&temp.path().join("ManageNullSchemaFieldsVault")).expect("create vault");
    vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");

    let responses = run_stdio_session(
        vault,
        &[
            // 1. Unused schema-advertised fields explicitly set to null -> succeeds
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "set_day_off",
                        "weekday": "wed",
                        "is_day_off": true,
                        "reason": "Field Trip",
                        "note": null,
                        "row_id": null,
                        "end_time": null,
                        "default_label": null,
                        "source_week_date": null
                    }
                }
            }),
            // 2. Non-null cross-action field -> rejected with isError: true
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "set_day_off",
                        "weekday": "thu",
                        "is_day_off": true,
                        "note": "oops"
                    }
                }
            }),
            // 3. Unknown field even when null -> rejected with isError: true
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "set_day_off",
                        "weekday": "thu",
                        "is_day_off": true,
                        "unknown_field": null
                    }
                }
            }),
            // 4. Required field owned by the selected action set to null -> rejected with isError: true
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "manage_timetable_week",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "action": "hide_row",
                        "row_id": null
                    }
                }
            }),
            // 5. Session stays healthy
            json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }),
        ],
    );

    let week = parse_tool_ok(&responses[0]);
    let wed = week["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["weekday"] == 3)
        .expect("wednesday");
    assert_eq!(wed["isDayOff"], true);
    assert_eq!(wed["dayOffReason"], "Field Trip");

    for idx in 1..=3 {
        assert!(
            responses[idx].get("error").is_none(),
            "tool error at index {idx} must be structured isError, not JSON-RPC error: {}",
            responses[idx]
        );
        assert_eq!(
            responses[idx]["result"]["isError"], true,
            "expected isError: true at index {idx}, got: {}",
            responses[idx]
        );
    }

    assert_eq!(responses[4]["result"], json!({}));
}

#[test]
fn manage_timetable_week_copy_week_preserves_and_merges_non_empty_target_slot_notes() {
    let temp = TempDir::new().expect("tempdir");
    let mut vault =
        Vault::create(&temp.path().join("CopyWeekMergeNotesVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let circle_tid = template.rows[0].id.clone();
    let ib_tid = template.rows[1].id.clone();

    // Source week 2025-11-10: distinct note on Monday Circle Time, matching note on Tuesday IB
    vault
        .update_timetable_slot(UpdateTimetableSlotInput {
            week_start_date: "2025-11-10".to_string(),
            week_row_id: circle_tid.clone(),
            weekday: 1,
            freeform_note: Some("Collect dry leaves".to_string()),
            ..Default::default()
        })
        .expect("source mon note");
    vault
        .update_timetable_slot(UpdateTimetableSlotInput {
            week_start_date: "2025-11-10".to_string(),
            week_row_id: ib_tid.clone(),
            weekday: 2,
            freeform_note: Some("Shared reminder".to_string()),
            ..Default::default()
        })
        .expect("source tue note");

    // Target week 2026-03-16: existing non-empty note on Monday Circle Time and identical note on Tuesday IB
    vault
        .update_timetable_slot(UpdateTimetableSlotInput {
            week_start_date: "2026-03-16".to_string(),
            week_row_id: circle_tid,
            weekday: 1,
            freeform_note: Some("Existing target note".to_string()),
            ..Default::default()
        })
        .expect("target mon note");
    vault
        .update_timetable_slot(UpdateTimetableSlotInput {
            week_start_date: "2026-03-16".to_string(),
            week_row_id: ib_tid,
            weekday: 2,
            freeform_note: Some("Shared reminder".to_string()),
            ..Default::default()
        })
        .expect("target tue note");

    let responses = run_stdio_session(
        vault,
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "manage_timetable_week",
                "arguments": {
                    "week_date": "2026-03-16",
                    "action": "copy_week",
                    "source_week_date": "2025-11-10"
                }
            }
        })],
    );

    let copied = parse_tool_ok(&responses[0]);
    let mon_circle = copied["rows"][0]["slots"]
        .as_array()
        .expect("circle slots")
        .iter()
        .find(|s| s["weekday"] == 1)
        .expect("mon circle");
    assert_eq!(
        mon_circle["freeformNote"],
        "Existing target note\nCollect dry leaves"
    );

    let tue_ib = copied["rows"][1]["slots"]
        .as_array()
        .expect("ib slots")
        .iter()
        .find(|s| s["weekday"] == 2)
        .expect("tue ib");
    assert_eq!(tue_ib["freeformNote"], "Shared reminder");
}
