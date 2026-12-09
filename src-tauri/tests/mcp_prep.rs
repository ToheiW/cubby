mod common;

use std::fs;

use lesson_vault_lib::mcp::McpServer;
use lesson_vault_lib::vault::{
    AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateLessonInput,
    CreateTextAssetInput, HideTimetableWeekRowInput, ImportFileAssetsInput,
    SetTimetableDayOffInput, TimetableItemKind, Vault,
};
use serde_json::{json, Value};
use tempfile::TempDir;

use common::{parse_tool_ok, sample_three_row_template_input};

fn send_request(server: &mut McpServer, request: &Value) -> Value {
    let line = serde_json::to_string(request).expect("serialize request");
    let response = server
        .handle_line(&line)
        .expect("JSON-RPC request must produce a response");
    serde_json::to_value(response).expect("serialize response")
}

fn call_tool(server: &mut McpServer, id: u64, name: &str, arguments: Value) -> Value {
    send_request(
        server,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }),
    )
}

#[test]
fn mcp_prep_checklist_tools_and_timetable_week_enrichment_end_to_end() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("PrepMcpVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let row0_id = template.rows[0].id.clone();
    let row1_id = template.rows[1].id.clone();
    let row2_id = template.rows[2].id.clone();

    // Create sample files on disk and import them into the Vault
    let pdf1 = dir.path().join("weather-worksheet.pdf");
    let pdf2 = dir.path().join("flashcards.pdf");
    let png_ref = dir.path().join("example-photo.png");
    let pdf_unsched = dir.path().join("extra-coloring.pdf");
    let pdf_day_off = dir.path().join("holiday-sheet.pdf");
    let pdf_hidden = dir.path().join("hidden-row-sheet.pdf");
    for p in [&pdf1, &pdf2, &png_ref, &pdf_unsched, &pdf_day_off, &pdf_hidden] {
        fs::write(p, b"%PDF-1.4\n1 0 obj<<>>endobj\n%%EOF\n").expect("write fixture");
    }

    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![
                pdf1.to_string_lossy().into_owned(),
                pdf2.to_string_lossy().into_owned(),
                png_ref.to_string_lossy().into_owned(),
                pdf_unsched.to_string_lossy().into_owned(),
                pdf_day_off.to_string_lossy().into_owned(),
                pdf_hidden.to_string_lossy().into_owned(),
            ],
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
            move_originals: false,
        })
        .expect("import assets");
    assert_eq!(imported.assets.len(), 6);
    let worksheet_id = imported.assets[0].id.clone();
    let flashcards_id = imported.assets[1].id.clone();
    let ref_photo_id = imported.assets[2].id.clone();
    let unsched_id = imported.assets[3].id.clone();
    let day_off_asset_id = imported.assets[4].id.clone();
    let hidden_asset_id = imported.assets[5].id.clone();

    // Text-only Asset (non-printable, should be excluded from Prep Checklist)
    let text_asset = vault
        .create_text_asset(CreateTextAssetInput {
            title: "Circle Song Lyrics".to_string(),
            notes_markdown: "Rain, rain, go away.".to_string(),
            theme_ids: None,
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
        })
        .expect("create text asset");

    // Lesson with Prop + linked worksheet + flashcards
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Weather Circle".to_string(),
            theme_ids: vec![],
        })
        .expect("create lesson");
    vault
        .add_prop(&lesson.summary.id, "Rainstick")
        .expect("add prop");
    vault
        .link_assets_to_lesson(
            &lesson.summary.id,
            &[worksheet_id.clone(), flashcards_id.clone()],
        )
        .expect("link assets");

    // Schedule on week 2026-03-09:
    // - Monday row0: Weather Circle lesson (worksheet + flashcards) + ref_photo + text_asset
    // - Wednesday row0: flashcards again (deduplicated across Mon & Wed)
    // - Thursday: Day Off with day_off_asset_id
    // - Monday row2 (hidden): hidden_asset_id
    // - Unscheduled Tray: unsched_id
    let week_start = "2026-03-09";
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("schedule lesson on Mon");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row1_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Asset,
            item_id: ref_photo_id.clone(),
            target_index: None,
        })
        .expect("schedule ref photo on Mon");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row1_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Asset,
            item_id: text_asset.id.clone(),
            target_index: None,
        })
        .expect("schedule text asset on Mon");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id.clone(),
            weekday: 3,
            item_kind: TimetableItemKind::Asset,
            item_id: flashcards_id.clone(),
            target_index: None,
        })
        .expect("schedule flashcards on Wed");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id.clone(),
            weekday: 4,
            item_kind: TimetableItemKind::Asset,
            item_id: day_off_asset_id.clone(),
            target_index: None,
        })
        .expect("schedule asset on Thu");
    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: week_start.to_string(),
            weekday: 4,
            is_day_off: true,
            reason: Some("Staff Development".to_string()),
        })
        .expect("mark Thu day off");
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row2_id.clone(),
            weekday: 1,
            item_kind: TimetableItemKind::Asset,
            item_id: hidden_asset_id.clone(),
            target_index: None,
        })
        .expect("schedule asset on hidden row");
    vault
        .hide_timetable_week_row(HideTimetableWeekRowInput {
            week_start_date: week_start.to_string(),
            row_id: row2_id.clone(),
        })
        .expect("hide row2");
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: week_start.to_string(),
            item_kind: TimetableItemKind::Asset,
            item_id: unsched_id.clone(),
            target_index: None,
        })
        .expect("add unscheduled asset");

    let mut server = McpServer::new(vault);

    // 1. Configure reusable Prep Steps on flashcards (Print, Laminate, Cut, custom) and no_prep_needed on ref_photo
    let cfg_flash = parse_tool_ok(&call_tool(
        &mut server,
        1,
        "update_asset_prep_config",
        json!({
            "asset_id": flashcards_id,
            "steps": ["print", "laminate", "cut", "Put in ziplock"]
        }),
    ));
    assert_eq!(
        cfg_flash["prepSteps"],
        json!(["print", "laminate", "cut", "Put in ziplock"])
    );
    assert_eq!(cfg_flash["alreadyMade"], false);

    let cfg_ref = parse_tool_ok(&call_tool(
        &mut server,
        2,
        "update_asset_prep_config",
        json!({
            "asset_id": ref_photo_id,
            "no_prep_needed": true
        }),
    ));
    assert_eq!(cfg_ref["prepNoPrepNeeded"], true);
    assert_eq!(cfg_ref["prepSteps"], json!([]));

    // 2. Read full Weekly Prep Checklist (using mid-week date 2026-03-11 -> normalized to 2026-03-09)
    let checklist = parse_tool_ok(&call_tool(
        &mut server,
        3,
        "get_weekly_prep_checklist",
        json!({ "week_date": "2026-03-11" }),
    ));
    assert_eq!(checklist["weekStartDate"], "2026-03-09");
    // 4 printable assets: worksheet, flashcards, ref_photo, unsched (day_off, hidden, text excluded)
    assert_eq!(checklist["totalAssets"], 4);
    assert_eq!(checklist["readyAssets"], 1); // ref_photo is no_prep_needed -> ready
    assert_eq!(checklist["remainingPrintCount"], 3); // worksheet, flashcards, unsched
    assert_eq!(checklist["remainingOtherPrepCount"], 3); // laminate, cut, Put in ziplock
    assert_eq!(checklist["isWeekReady"], false);

    // 3. Filter get_weekly_prep_checklist by weekday + only_remaining
    let wed_remaining = parse_tool_ok(&call_tool(
        &mut server,
        4,
        "get_weekly_prep_checklist",
        json!({
            "week_date": "2026-03-09",
            "weekday": "wednesday",
            "only_remaining": true
        }),
    ));
    assert_eq!(wed_remaining["filteredWeekday"], 3);
    assert_eq!(wed_remaining["onlyRemaining"], true);
    let wed_items = wed_remaining["items"].as_array().unwrap();
    assert_eq!(wed_items.len(), 1);
    assert_eq!(wed_items[0]["assetId"], flashcards_id);
    assert_eq!(wed_items[0]["scheduledWeekdays"], json!([1, 3]));

    // 4. Mark steps completed via set_weekly_prep_step (single + batch)
    let single_set = parse_tool_ok(&call_tool(
        &mut server,
        5,
        "set_weekly_prep_step",
        json!({
            "week_date": "2026-03-09",
            "asset_id": worksheet_id,
            "step_key": "print",
            "done": true
        }),
    ));
    assert_eq!(single_set["updatedCount"], 1);
    assert_eq!(single_set["remainingPrintCount"], 2);
    assert_eq!(single_set["readyAssets"], 2);

    let batch_set = parse_tool_ok(&call_tool(
        &mut server,
        6,
        "set_weekly_prep_step",
        json!({
            "week_date": "2026-03-09",
            "updates": [
                { "asset_id": flashcards_id, "step_key": "print", "done": true },
                { "asset_id": flashcards_id, "step_key": "laminate", "done": true }
            ]
        }),
    ));
    assert_eq!(batch_set["updatedCount"], 2);
    assert_eq!(batch_set["remainingPrintCount"], 1);
    assert_eq!(batch_set["remainingOtherPrepCount"], 2); // cut + Put in ziplock

    // 5. Add a one-off week-only step and remove a default step for this week only
    let week_adj = parse_tool_ok(&call_tool(
        &mut server,
        7,
        "update_weekly_prep_steps",
        json!({
            "week_date": "2026-03-09",
            "asset_id": worksheet_id,
            "extra_steps": ["Staple packets"],
            "removed_step_keys": []
        }),
    ));
    assert_eq!(week_adj["assetId"], worksheet_id);
    assert_eq!(week_adj["assetItem"]["isReady"], false);
    assert_eq!(week_adj["assetItem"]["remainingStepCount"], 1);

    // 6. Toggle Already Made on flashcards -> satisfies all its remaining steps
    let already_made_on = parse_tool_ok(&call_tool(
        &mut server,
        8,
        "update_asset_prep_config",
        json!({
            "asset_id": flashcards_id,
            "already_made": true
        }),
    ));
    assert_eq!(already_made_on["alreadyMade"], true);

    // 7. Verify get_timetable_week includes compact prepReadiness on active days & week,
    //    omits prepReadiness on Day Off, and includes full prepChecklist + Prop prepSummary when requested
    let week_view = parse_tool_ok(&call_tool(
        &mut server,
        9,
        "get_timetable_week",
        json!({
            "week_date": "2026-03-09",
            "include_prep_summary": true
        }),
    ));
    assert!(week_view["prepReadiness"].is_object());
    assert_eq!(week_view["prepReadiness"]["totalAssets"], 4);
    assert_eq!(week_view["prepReadiness"]["remainingPrintCount"], 1); // only unsched_id left to print
    assert_eq!(week_view["prepReadiness"]["remainingOtherPrepCount"], 1); // Staple packets on worksheet
    // Active Monday has prepReadiness; Day Off Thursday omits prepReadiness
    let days = week_view["days"].as_array().unwrap();
    let mon = days.iter().find(|d| d["weekday"] == 1).unwrap();
    let thu = days.iter().find(|d| d["weekday"] == 4).unwrap();
    assert!(mon["prepReadiness"].is_object());
    assert_eq!(thu["isDayOff"], true);
    assert!(thu.get("prepReadiness").is_none());
    // Existing Prop prepSummary preserved alongside new prepChecklist
    assert_eq!(
        week_view["prepSummary"]["deduplicatedProps"][0]["label"],
        "Rainstick"
    );
    assert_eq!(week_view["prepChecklist"]["weekStartDate"], "2026-03-09");
    assert_eq!(
        week_view["prepChecklist"]["items"].as_array().unwrap().len(),
        4
    );

    // 8. Clear Already Made on flashcards -> previous checkmarks (print, laminate) remain, cut + Put in ziplock resurface
    let already_made_off = parse_tool_ok(&call_tool(
        &mut server,
        10,
        "update_asset_prep_config",
        json!({
            "asset_id": flashcards_id,
            "already_made": false
        }),
    ));
    assert_eq!(already_made_off["alreadyMade"], false);

    let after_clear = parse_tool_ok(&call_tool(
        &mut server,
        11,
        "get_weekly_prep_checklist",
        json!({ "week_date": "2026-03-09", "weekday": 3 }),
    ));
    let flash_item = &after_clear["items"][0];
    assert_eq!(flash_item["assetId"], flashcards_id);
    assert_eq!(flash_item["needsPrint"], false); // print checkmark preserved
    assert_eq!(flash_item["remainingStepCount"], 2); // cut + Put in ziplock resurfaced
}

#[test]
fn mcp_prep_tools_validate_arguments_strictly() {
    let dir = TempDir::new().expect("tempdir");
    let vault = Vault::create(&dir.path().join("PrepValidationVault")).expect("create vault");
    let mut server = McpServer::new(vault);

    // Unknown field rejected
    let unknown_field = call_tool(
        &mut server,
        1,
        "get_weekly_prep_checklist",
        json!({ "bogus_field": true }),
    );
    assert_eq!(unknown_field["result"]["isError"], true);

    // Mixing single and batch modes rejected
    let mixed = call_tool(
        &mut server,
        2,
        "set_weekly_prep_step",
        json!({
            "asset_id": "a1",
            "step_key": "print",
            "done": true,
            "updates": [{ "asset_id": "a1", "step_key": "print", "done": true }]
        }),
    );
    assert_eq!(mixed["result"]["isError"], true);

    // Empty update_weekly_prep_steps rejected
    let empty_adj = call_tool(
        &mut server,
        3,
        "update_weekly_prep_steps",
        json!({ "asset_id": "a1" }),
    );
    assert_eq!(empty_adj["result"]["isError"], true);

    // Empty update_asset_prep_config rejected
    let empty_cfg = call_tool(
        &mut server,
        4,
        "update_asset_prep_config",
        json!({ "asset_id": "a1" }),
    );
    assert_eq!(empty_cfg["result"]["isError"], true);

    // Undocumented aliases are strictly rejected (S5)
    for (id, tool, args) in [
        (
            5,
            "set_weekly_prep_step",
            json!({ "asset_id": "a1", "step": "print", "done": true }),
        ),
        (
            6,
            "set_weekly_prep_step",
            json!({ "asset_id": "a1", "step_key": "print", "completed": true }),
        ),
        (
            7,
            "set_weekly_prep_step",
            json!({ "updates": [{ "asset_id": "a1", "step": "print", "done": true }] }),
        ),
        (
            8,
            "update_weekly_prep_steps",
            json!({ "asset_id": "a1", "add_steps": ["Staple"] }),
        ),
        (
            9,
            "update_weekly_prep_steps",
            json!({ "asset_id": "a1", "remove_steps": ["print"] }),
        ),
        (
            10,
            "update_asset_prep_config",
            json!({ "asset_id": "a1", "prep_steps": ["print"] }),
        ),
        (
            11,
            "update_asset_prep_config",
            json!({ "asset_id": "a1", "prep_no_prep_needed": true }),
        ),
        (
            12,
            "update_asset_prep_config",
            json!({ "asset_id": "a1", "reset_prep_steps_to_default": true }),
        ),
    ] {
        let resp = call_tool(&mut server, id, tool, args);
        assert_eq!(
            resp["result"]["isError"], true,
            "undocumented alias on {tool} (id={id}) must be rejected"
        );
    }

    // Batch exceeding MAX_PREP_BATCH_UPDATES (200) is rejected
    let oversized: Vec<Value> = (0..201)
        .map(|i| json!({ "asset_id": format!("a{i}"), "step_key": "print", "done": true }))
        .collect();
    let too_big = call_tool(
        &mut server,
        13,
        "set_weekly_prep_step",
        json!({ "updates": oversized }),
    );
    assert_eq!(too_big["result"]["isError"], true);
}

#[test]
fn set_weekly_prep_step_batch_rolls_back_atomically_on_invalid_entry() {
    let dir = TempDir::new().expect("tempdir");
    let mut vault = Vault::create(&dir.path().join("PrepAtomicVault")).expect("create vault");
    let template = vault
        .save_schedule_template(sample_three_row_template_input())
        .expect("save template");
    let row0_id = template.rows[0].id.clone();

    let pdf = dir.path().join("atomic-sheet.pdf");
    fs::write(&pdf, b"%PDF-1.4\n1 0 obj<<>>endobj\n%%EOF\n").expect("write fixture");
    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![pdf.to_string_lossy().into_owned()],
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
            move_originals: false,
        })
        .expect("import");
    let valid_asset_id = imported.assets[0].id.clone();

    let week_start = "2026-03-09";
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: week_start.to_string(),
            week_row_id: row0_id,
            weekday: 1,
            item_kind: TimetableItemKind::Asset,
            item_id: valid_asset_id.clone(),
            target_index: None,
        })
        .expect("schedule");

    let mut server = McpServer::new(vault);

    // 1. Valid updates[0] + nonexistent updates[1] must fail AND leave updates[0] uncommitted
    let failed_unknown = call_tool(
        &mut server,
        1,
        "set_weekly_prep_step",
        json!({
            "week_date": week_start,
            "updates": [
                { "asset_id": valid_asset_id, "step_key": "print", "done": true },
                { "asset_id": "nonexistent-asset-id", "step_key": "print", "done": true }
            ]
        }),
    );
    assert_eq!(failed_unknown["result"]["isError"], true);

    // 2. Valid updates[0] + empty step_key updates[1] must also fail without committing updates[0]
    let failed_empty = call_tool(
        &mut server,
        2,
        "set_weekly_prep_step",
        json!({
            "week_date": week_start,
            "updates": [
                { "asset_id": valid_asset_id, "step_key": "print", "done": true },
                { "asset_id": valid_asset_id, "step_key": "   ", "done": true }
            ]
        }),
    );
    assert_eq!(failed_empty["result"]["isError"], true);

    // Verify valid_asset_id is STILL unprinted
    let checklist = parse_tool_ok(&call_tool(
        &mut server,
        3,
        "get_weekly_prep_checklist",
        json!({ "week_date": week_start }),
    ));
    assert_eq!(checklist["remainingPrintCount"], 1);
    assert_eq!(checklist["items"][0]["needsPrint"], true);
}
