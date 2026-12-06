use std::io::Cursor;

use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::vault::{
    CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, HideTimetableWeekRowInput,
    SaveScheduleTemplateInput, ScheduleTemplateRowInput, ScheduleTemplateSlotInput,
    SetTimetableDayOffInput, Vault,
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

fn parse_tool_ok(response: &Value) -> Value {
    assert!(
        response.get("error").is_none(),
        "unexpected JSON-RPC error: {response}"
    );
    assert_eq!(
        response["result"]["isError"], false,
        "expected tool success, got error: {response}"
    );
    serde_json::from_str(
        response["result"]["content"][0]["text"]
            .as_str()
            .expect("tool text"),
    )
    .expect("valid JSON tool payload")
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
fn schedule_timetable_items_batch_adds_on_untouched_week_with_template_rows_and_flexible_weekdays() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("BatchAddVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let circle_template_row_id = template.rows[0].id.clone();
    let ib_template_row_id = template.rows[1].id.clone();

    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");
    let asset = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Cloud Chant".to_string(),
            notes_markdown: "Clap to the rain.".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create text asset");
    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Weather Craft Set".to_string()),
            theme_ids: vec![],
            tag_names: vec![],
            asset_ids: vec![],
        })
        .expect("create asset group");

    let responses = run_stdio_session(
        vault,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-11",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_template_row_id,
                                "weekday": "Monday",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            },
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_template_row_id,
                                "weekday": 1,
                                "item_kind": "asset",
                                "item_id": asset.id,
                                "target_index": 0
                            },
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": ib_template_row_id,
                                "weekday": "thu",
                                "item_kind": "asset_group",
                                "item_id": group.id
                            },
                            {
                                "action": "add",
                                "destination": "unscheduled",
                                "item_kind": "asset",
                                "item_id": asset.id
                            }
                        ]
                    }
                }
            }),
        ],
    );

    // Tool is registered with readOnlyHint: false, destructiveHint: false
    let tools = responses[0]["result"]["tools"]
        .as_array()
        .expect("tools array");
    let tool = tools
        .iter()
        .find(|t| t["name"] == "schedule_timetable_items")
        .expect("schedule_timetable_items listed");
    assert_eq!(tool["annotations"]["readOnlyHint"], false);
    assert_eq!(tool["annotations"]["destructiveHint"], false);
    assert_eq!(tool["inputSchema"]["additionalProperties"], false);

    // Batch add succeeds, normalizes mid-week date to Monday, materializes week, resolves template row IDs
    let payload = parse_tool_ok(&responses[1]);
    assert_eq!(payload["warnings"], json!([]));

    let week = &payload["week"];
    assert_eq!(week["weekStartDate"], "2026-03-09");
    assert_eq!(week["isMaterialized"], true);
    assert_eq!(week["templateDiffers"], false);
    assert_eq!(week["days"][0]["dayName"], "Monday");
    assert_eq!(week["days"][0]["date"], "2026-03-09");

    // Monday Circle Time has [asset (inserted at index 0), lesson]
    let mon_circle_items = week["rows"][0]["slots"][0]["items"]
        .as_array()
        .expect("monday circle items");
    assert_eq!(mon_circle_items.len(), 2);
    assert_eq!(mon_circle_items[0]["target"]["itemKind"], "asset");
    assert_eq!(mon_circle_items[0]["target"]["asset"]["id"], asset.id);
    assert_eq!(mon_circle_items[1]["target"]["itemKind"], "lesson");
    assert_eq!(
        mon_circle_items[1]["target"]["lesson"]["id"],
        lesson.summary.id
    );

    // Thursday IB (Music) has [group]
    let thu_ib_items = week["rows"][1]["slots"][3]["items"]
        .as_array()
        .expect("thursday ib items");
    assert_eq!(thu_ib_items.len(), 1);
    assert_eq!(thu_ib_items[0]["target"]["itemKind"], "assetGroup");
    assert_eq!(thu_ib_items[0]["target"]["group"]["id"], group.id);

    // Unscheduled Tray has [asset]
    let tray_items = week["unscheduledItems"].as_array().expect("tray items");
    assert_eq!(tray_items.len(), 1);
    assert_eq!(tray_items[0]["target"]["itemKind"], "asset");
    assert_eq!(tray_items[0]["target"]["asset"]["id"], asset.id);
}

#[test]
fn schedule_timetable_items_supports_move_reorder_remove_preserves_vault_items_and_rejects_cross_week()
{
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("BatchMoveRemoveVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let circle_row_id = template.rows[0].id.clone();
    let ib_row_id = template.rows[1].id.clone();

    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");
    let asset = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Cloud Chant".to_string(),
            notes_markdown: "Clap to the rain.".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create asset");
    let group = vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Weather Craft Set".to_string()),
            theme_ids: vec![],
            tag_names: vec![],
            asset_ids: vec![],
        })
        .expect("create asset group");

    // Seed week 2026-03-09 and a second week 2026-03-16 via schedule_timetable_items
    let setup_responses = run_stdio_session(
        vault,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "mon",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            },
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "mon",
                                "item_kind": "asset",
                                "item_id": asset.id
                            },
                            {
                                "action": "add",
                                "destination": "unscheduled",
                                "item_kind": "asset_group",
                                "item_id": group.id
                            }
                        ]
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-16",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": 1,
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            }
                        ]
                    }
                }
            }),
        ],
    );

    let week1 = parse_tool_ok(&setup_responses[0])["week"].clone();
    let mon_items = week1["rows"][0]["slots"][0]["items"]
        .as_array()
        .expect("mon items");
    let lesson_placement_id = mon_items[0]["id"].as_str().expect("lesson placement id").to_string();
    let asset_placement_id = mon_items[1]["id"].as_str().expect("asset placement id").to_string();
    let tray_group_placement_id = week1["unscheduledItems"][0]["id"]
        .as_str()
        .expect("group placement id")
        .to_string();

    let week2 = parse_tool_ok(&setup_responses[1])["week"].clone();
    let other_week_placement_id = week2["rows"][0]["slots"][0]["items"][0]["id"]
        .as_str()
        .expect("other week placement id")
        .to_string();

    // Execute a single batch that:
    // 1) Moves asset from Monday Circle Time to Unscheduled Tray at index 0
    // 2) Moves group from Unscheduled Tray to Monday Circle Time at index 0 (ahead of lesson)
    // 3) Moves lesson from Monday Circle Time to Wednesday IB
    // 4) Removes asset from Unscheduled Tray
    // Plus verify attempting to remove a placement from another week fails cleanly.
    let vault = Vault::open(&vault_root).expect("reopen vault");
    let responses = run_stdio_session(
        vault,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "move",
                                "placement_id": asset_placement_id,
                                "destination": "unscheduled",
                                "target_index": 0
                            },
                            {
                                "action": "move",
                                "placement_id": tray_group_placement_id,
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "monday",
                                "target_index": 0
                            },
                            {
                                "action": "move",
                                "placement_id": lesson_placement_id,
                                "destination": "slot",
                                "week_row_id": ib_row_id,
                                "weekday": "wed"
                            },
                            {
                                "action": "remove",
                                "placement_id": asset_placement_id
                            }
                        ]
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "remove",
                                "placement_id": other_week_placement_id
                            }
                        ]
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "get_asset",
                    "arguments": { "id": asset.id }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "get_lesson",
                    "arguments": { "lesson_id": lesson.summary.id }
                }
            }),
        ],
    );

    let payload = parse_tool_ok(&responses[0]);
    assert_eq!(payload["warnings"], json!([]));
    let updated_week = &payload["week"];

    // Monday Circle Time now has only [group]
    let mon_circle = updated_week["rows"][0]["slots"][0]["items"]
        .as_array()
        .expect("mon circle");
    assert_eq!(mon_circle.len(), 1);
    assert_eq!(mon_circle[0]["id"], tray_group_placement_id);

    // Wednesday IB now has [lesson]
    let wed_ib = updated_week["rows"][1]["slots"][2]["items"]
        .as_array()
        .expect("wed ib");
    assert_eq!(wed_ib.len(), 1);
    assert_eq!(wed_ib[0]["id"], lesson_placement_id);

    // Unscheduled Tray is now empty (group moved out, asset removed)
    assert_eq!(
        updated_week["unscheduledItems"]
            .as_array()
            .expect("tray")
            .len(),
        0
    );

    // Cross-week placement removal rejected with isError: true
    assert_eq!(responses[1]["result"]["isError"], true);

    // Underlying Vault entities were NOT deleted
    let fetched_asset = parse_tool_ok(&responses[2]);
    assert_eq!(fetched_asset["id"], asset.id);
    let fetched_lesson = parse_tool_ok(&responses[3]);
    assert_eq!(fetched_lesson["id"], lesson.summary.id);
}

#[test]
fn schedule_timetable_items_rolls_back_atomically_on_mid_batch_errors_and_validates_arguments() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("BatchRollbackVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let circle_row_id = template.rows[0].id.clone();

    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");

    // On an untouched week (2026-03-09), mid-batch failure on unknown item_id, unknown week_row_id,
    // inactive weekday (Saturday), or unknown placement_id must roll back EVERYTHING including materialization.
    let responses = run_stdio_session(
        vault,
        &[
            // 0. Unknown item_id on op 1
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "mon",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            },
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "tue",
                                "item_kind": "lesson",
                                "item_id": "missing-lesson-id"
                            }
                        ]
                    }
                }
            }),
            // 1. Unknown week_row_id on op 1
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "unscheduled",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            },
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": "nonexistent-row",
                                "weekday": 1,
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            }
                        ]
                    }
                }
            }),
            // 2. Inactive weekday (Saturday) on op 1
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "mon",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            },
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "saturday",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            }
                        ]
                    }
                }
            }),
            // 3. Invalid placement_id on op 1
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": circle_row_id,
                                "weekday": "mon",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            },
                            {
                                "action": "move",
                                "placement_id": "missing-placement",
                                "destination": "unscheduled"
                            }
                        ]
                    }
                }
            }),
            // 4. Empty operations array -> structured error
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": []
                    }
                }
            }),
            // 5. Missing week_date -> structured error
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "operations": [
                            {
                                "action": "add",
                                "destination": "unscheduled",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            }
                        ]
                    }
                }
            }),
            // 6. Verify untouched week stayed completely unmaterialized and empty
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "get_timetable_week",
                    "arguments": { "week_date": "2026-03-09" }
                }
            }),
            // 7. Connection stays healthy
            json!({ "jsonrpc": "2.0", "id": 8, "method": "ping" }),
        ],
    );

    for idx in 0..=5 {
        assert_eq!(
            responses[idx]["result"]["isError"], true,
            "expected error for case {idx}: {}",
            responses[idx]
        );
    }

    let week = parse_tool_ok(&responses[6]);
    assert_eq!(week["isMaterialized"], false);
    assert_eq!(
        week["rows"][0]["slots"][0]["items"]
            .as_array()
            .expect("items")
            .len(),
        0
    );
    assert_eq!(week["unscheduledItems"].as_array().expect("tray").len(), 0);
    assert_eq!(responses[7]["result"], json!({}));
}

#[test]
fn schedule_timetable_items_allows_soft_targets_and_returns_structured_warnings() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("SoftWarningsVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let circle_row_id = template.rows[0].id.clone();
    let ib_row_id = template.rows[1].id.clone();

    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");
    let asset = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Backup Song".to_string(),
            notes_markdown: "Sing along".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create asset");

    // Materialize 2026-03-09 with Wednesday marked Day Off and Circle Time row hidden
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2026-03-09".to_string(),
            weekday: 3,
            is_day_off: true,
            reason: Some("Staff Training".to_string()),
        })
        .expect("set day off");
    vault
        .hide_timetable_week_row(HideTimetableWeekRowInput {
            week_start_date: "2026-03-09".to_string(),
            row_id: circle_row_id.clone(),
        })
        .expect("hide row");

    let responses = run_stdio_session(
        vault,
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "schedule_timetable_items",
                "arguments": {
                    "week_date": "2026-03-09",
                    "operations": [
                        // op 0: Tuesday IB -> noPlanNeeded Slot (P.E.)
                        {
                            "action": "add",
                            "destination": "slot",
                            "week_row_id": ib_row_id,
                            "weekday": "tue",
                            "item_kind": "lesson",
                            "item_id": lesson.summary.id
                        },
                        // op 1: Wednesday Circle Time -> BOTH Day Off AND hidden row
                        {
                            "action": "add",
                            "destination": "slot",
                            "week_row_id": circle_row_id,
                            "weekday": "wednesday",
                            "item_kind": "asset",
                            "item_id": asset.id
                        },
                        // op 2: Duplicate of lesson in Tuesday IB -> no_plan_needed_slot AND duplicate_in_slot
                        {
                            "action": "add",
                            "destination": "slot",
                            "week_row_id": ib_row_id,
                            "weekday": 2,
                            "item_kind": "lesson",
                            "item_id": lesson.summary.id
                        },
                        // op 3: First add of asset to Unscheduled Tray (no warning)
                        {
                            "action": "add",
                            "destination": "unscheduled",
                            "item_kind": "asset",
                            "item_id": asset.id
                        },
                        // op 4: Duplicate add of asset to Unscheduled Tray -> duplicate_in_unscheduled_tray
                        {
                            "action": "add",
                            "destination": "unscheduled",
                            "item_kind": "asset",
                            "item_id": asset.id
                        }
                    ]
                }
            }
        })],
    );

    let payload = parse_tool_ok(&responses[0]);

    // All 5 writes succeeded (soft warnings never hard-block)
    let week = &payload["week"];
    assert_eq!(
        week["rows"][1]["slots"][1]["items"]
            .as_array()
            .expect("tue ib")
            .len(),
        2
    );
    assert_eq!(
        week["rows"][0]["slots"][2]["items"]
            .as_array()
            .expect("wed circle")
            .len(),
        1
    );
    assert_eq!(week["unscheduledItems"].as_array().expect("tray").len(), 2);

    let warnings = payload["warnings"].as_array().expect("warnings array");
    let warning_pairs: Vec<(usize, &str)> = warnings
        .iter()
        .map(|w| {
            (
                w["operationIndex"].as_u64().expect("operationIndex") as usize,
                w["code"].as_str().expect("code"),
            )
        })
        .collect();

    assert!(warning_pairs.contains(&(0, "no_plan_needed_slot")), "got: {warnings:?}");
    assert!(warning_pairs.contains(&(1, "day_off")), "got: {warnings:?}");
    assert!(warning_pairs.contains(&(1, "hidden_row")), "got: {warnings:?}");
    assert!(warning_pairs.contains(&(2, "no_plan_needed_slot")), "got: {warnings:?}");
    assert!(warning_pairs.contains(&(2, "duplicate_in_slot")), "got: {warnings:?}");
    assert!(
        warning_pairs.contains(&(4, "duplicate_in_unscheduled_tray")),
        "got: {warnings:?}"
    );

    // Same-slot reorder of an existing item must NOT emit a false duplicate_in_slot warning
    let mon_setup_vault = Vault::open(&vault_root).expect("reopen vault");
    let reorder_responses = run_stdio_session(
        mon_setup_vault,
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "schedule_timetable_items",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "operations": [
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": ib_row_id,
                                "weekday": "mon",
                                "item_kind": "lesson",
                                "item_id": lesson.summary.id
                            },
                            {
                                "action": "add",
                                "destination": "slot",
                                "week_row_id": ib_row_id,
                                "weekday": "mon",
                                "item_kind": "asset",
                                "item_id": asset.id
                            }
                        ]
                    }
                }
            }),
        ],
    );
    let mon_week = parse_tool_ok(&reorder_responses[0])["week"].clone();
    let asset_pid = mon_week["rows"][1]["slots"][0]["items"][1]["id"]
        .as_str()
        .expect("asset pid")
        .to_string();

    let reorder_vault = Vault::open(&vault_root).expect("reopen vault");
    let reorder_res = run_stdio_session(
        reorder_vault,
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "schedule_timetable_items",
                "arguments": {
                    "week_date": "2026-03-09",
                    "operations": [
                        {
                            "action": "move",
                            "placement_id": asset_pid,
                            "destination": "slot",
                            "week_row_id": ib_row_id,
                            "weekday": "mon",
                            "target_index": 0
                        }
                    ]
                }
            }
        })],
    );
    let reorder_payload = parse_tool_ok(&reorder_res[0]);
    assert_eq!(reorder_payload["warnings"], json!([]));
    assert_eq!(
        reorder_payload["week"]["rows"][1]["slots"][0]["items"][0]["id"],
        asset_pid
    );
}

#[test]
fn update_timetable_slot_supports_batch_patches_clearing_template_rows_and_flexible_weekdays() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("BatchSlotUpdateVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let circle_row_id = template.rows[0].id.clone();
    let ib_row_id = template.rows[1].id.clone();

    let responses = run_stdio_session(
        vault,
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            // 1. Batch patch on untouched week using mid-week date, template row IDs, string & int weekdays
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "update_timetable_slot",
                    "arguments": {
                        "week_date": "2026-03-12",
                        "updates": [
                            {
                                "week_row_id": circle_row_id,
                                "weekday": "Monday",
                                "freeform_note": "Bring rain boots",
                                "label_override": "Weather Circle",
                                "time_override": "08:35-09:05",
                                "no_plan_needed_override": true
                            },
                            {
                                "week_row_id": ib_row_id,
                                "weekday": 2,
                                "freeform_note": "Indoor gym day",
                                "no_plan_needed_override": false
                            }
                        ]
                    }
                }
            }),
            // 2. Patch semantics: omit fields to preserve them; pass "" to clear text fields; clear_no_plan_needed_override to reset hint
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "update_timetable_slot",
                    "arguments": {
                        "week_date": "2026-03-09",
                        "updates": [
                            {
                                "week_row_id": circle_row_id,
                                "weekday": "mon",
                                "label_override": "",
                                "time_override": "   ",
                                "clear_no_plan_needed_override": true
                            },
                            {
                                "week_row_id": ib_row_id,
                                "weekday": "tue",
                                "freeform_note": "",
                                "clear_no_plan_needed_override": true
                            }
                        ]
                    }
                }
            }),
        ],
    );

    // Registered with readOnlyHint: false, destructiveHint: false
    let tools = responses[0]["result"]["tools"]
        .as_array()
        .expect("tools array");
    let tool = tools
        .iter()
        .find(|t| t["name"] == "update_timetable_slot")
        .expect("update_timetable_slot listed");
    assert_eq!(tool["annotations"]["readOnlyHint"], false);
    assert_eq!(tool["annotations"]["destructiveHint"], false);
    assert_eq!(tool["inputSchema"]["additionalProperties"], false);

    // First patch result
    let first = parse_tool_ok(&responses[1]);
    assert_eq!(first["warnings"], json!([]));
    let week1 = &first["week"];
    assert_eq!(week1["weekStartDate"], "2026-03-09");
    assert_eq!(week1["isMaterialized"], true);
    let mon_circle = &week1["rows"][0]["slots"][0];
    assert_eq!(mon_circle["freeformNote"], "Bring rain boots");
    assert_eq!(mon_circle["labelOverride"], "Weather Circle");
    assert_eq!(mon_circle["effectiveLabel"], "Weather Circle");
    assert_eq!(mon_circle["timeOverride"], "08:35–09:05");
    assert_eq!(mon_circle["noPlanNeededOverride"], true);
    assert_eq!(mon_circle["effectiveNoPlanNeeded"], true);

    let tue_ib = &week1["rows"][1]["slots"][1];
    assert_eq!(tue_ib["freeformNote"], "Indoor gym day");
    assert_eq!(tue_ib["baseNoPlanNeeded"], true);
    assert_eq!(tue_ib["noPlanNeededOverride"], false);
    assert_eq!(tue_ib["effectiveNoPlanNeeded"], false);

    // Second patch result: omitted freeform_note preserved on Monday, empty strings cleared, override reset to template base
    let second = parse_tool_ok(&responses[2]);
    assert_eq!(second["warnings"], json!([]));
    let week2 = &second["week"];
    let mon_circle_after = &week2["rows"][0]["slots"][0];
    assert_eq!(mon_circle_after["freeformNote"], "Bring rain boots");
    assert_eq!(mon_circle_after["labelOverride"], Value::Null);
    assert_eq!(mon_circle_after["effectiveLabel"], "Circle Time");
    assert_eq!(mon_circle_after["timeOverride"], Value::Null);
    assert_eq!(mon_circle_after["noPlanNeededOverride"], Value::Null);
    assert_eq!(mon_circle_after["effectiveNoPlanNeeded"], false);

    let tue_ib_after = &week2["rows"][1]["slots"][1];
    assert_eq!(tue_ib_after["freeformNote"], Value::Null);
    assert_eq!(tue_ib_after["noPlanNeededOverride"], Value::Null);
    assert_eq!(tue_ib_after["effectiveNoPlanNeeded"], true);
}

#[test]
fn update_timetable_slot_rolls_back_atomically_and_returns_day_off_and_hidden_row_warnings() {
    let temp = TempDir::new().expect("tempdir");
    let vault_root = temp.path().join("SlotRollbackWarningsVault");
    let mut vault = Vault::create(&vault_root).expect("create vault");
    let template = vault
        .save_schedule_template(sample_template_input())
        .expect("save template");
    let circle_row_id = template.rows[0].id.clone();
    let ib_row_id = template.rows[1].id.clone();

    // 1. Mid-batch malformed time_override, unknown row, inactive weekday, and conflicting flags on untouched week -> full rollback
    {
        let responses = run_stdio_session(
            vault,
            &[
                // 0. Malformed time_override on update 1
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "update_timetable_slot",
                        "arguments": {
                            "week_date": "2026-03-09",
                            "updates": [
                                {
                                    "week_row_id": circle_row_id,
                                    "weekday": "mon",
                                    "freeform_note": "Should roll back"
                                },
                                {
                                    "week_row_id": ib_row_id,
                                    "weekday": "tue",
                                    "time_override": "25:99"
                                }
                            ]
                        }
                    }
                }),
                // 1. Inactive weekday (Sunday) on update 1
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "update_timetable_slot",
                        "arguments": {
                            "week_date": "2026-03-09",
                            "updates": [
                                {
                                    "week_row_id": circle_row_id,
                                    "weekday": "mon",
                                    "freeform_note": "Should roll back"
                                },
                                {
                                    "week_row_id": circle_row_id,
                                    "weekday": "sun",
                                    "freeform_note": "Inactive day"
                                }
                            ]
                        }
                    }
                }),
                // 2. Empty updates array -> error
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "update_timetable_slot",
                        "arguments": {
                            "week_date": "2026-03-09",
                            "updates": []
                        }
                    }
                }),
                // 3. Conflicting no_plan_needed_override + clear_no_plan_needed_override -> error
                json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "update_timetable_slot",
                        "arguments": {
                            "week_date": "2026-03-09",
                            "updates": [
                                {
                                    "week_row_id": circle_row_id,
                                    "weekday": 1,
                                    "no_plan_needed_override": true,
                                    "clear_no_plan_needed_override": true
                                }
                            ]
                        }
                    }
                }),
                // 4. Confirm week stayed completely unmaterialized
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "get_timetable_week",
                        "arguments": { "week_date": "2026-03-09" }
                    }
                }),
            ],
        );

        for idx in 0..=3 {
            assert_eq!(
                responses[idx]["result"]["isError"], true,
                "expected error for case {idx}: {}",
                responses[idx]
            );
        }
        let week = parse_tool_ok(&responses[4]);
        assert_eq!(week["isMaterialized"], false);
        assert_eq!(week["rows"][0]["slots"][0]["freeformNote"], Value::Null);
    }

    // 2. Day Off and hidden row targets succeed and return structured warnings
    let mut vault = Vault::open(&vault_root).expect("reopen vault");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2026-03-09".to_string(),
            weekday: 3,
            is_day_off: true,
            reason: Some("Public Holiday".to_string()),
        })
        .expect("day off");
    vault
        .hide_timetable_week_row(HideTimetableWeekRowInput {
            week_start_date: "2026-03-09".to_string(),
            row_id: circle_row_id.clone(),
        })
        .expect("hide row");

    let responses = run_stdio_session(
        vault,
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "update_timetable_slot",
                "arguments": {
                    "week_date": "2026-03-09",
                    "updates": [
                        {
                            "week_row_id": circle_row_id,
                            "weekday": "wed",
                            "freeform_note": "Tentative holiday note"
                        }
                    ]
                }
            }
        })],
    );

    let payload = parse_tool_ok(&responses[0]);
    assert_eq!(
        payload["week"]["rows"][0]["slots"][2]["freeformNote"],
        "Tentative holiday note"
    );
    let warnings = payload["warnings"].as_array().expect("warnings");
    let codes: Vec<&str> = warnings
        .iter()
        .map(|w| w["code"].as_str().expect("code"))
        .collect();
    assert!(codes.contains(&"day_off"), "got: {warnings:?}");
    assert!(codes.contains(&"hidden_row"), "got: {warnings:?}");
    assert!(!codes.contains(&"no_plan_needed_slot"), "got: {warnings:?}");
}
