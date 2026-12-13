use std::fs;
use std::path::Path;

use cubby_core::vault::{
    AddTimetableSlotItemInput, CreateFileAssetFromBytesInput, CreateLessonInput, CreateThemeInput,
    SaveScheduleTemplateInput, ScheduleTemplateRowInput, ScheduleTemplateSlotInput,
    SetTimetableDayOffInput, TimetableItemKind, Vault,
};
use cubby_ffi::{
    cubby_ffi_init, open_or_create_mobile_engine, CreateMobileEventInput, CreateMobileTodoInput,
    CubbyFfiError, CubbyMobileEngine, MobileAssetKind, MobileFileInboxInput,
    SaveGeneratedPdfAssetInput, UpdateMobileEventInput, UpdateMobileTodoInput,
};
use serde_json::{json, Value};
use tempfile::TempDir;

fn seed_rich_vault(root: &Path) -> (String, String, String, String) {
    let mut vault = Vault::create(root).expect("create vault");
    let theme = vault
        .create_theme(CreateThemeInput {
            name: "Weather 天气".to_string(),
            icon: "cloud".to_string(),
            color: "emerald".to_string(),
        })
        .expect("create theme");
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Raindrop Rhythm 雨滴节奏".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("create lesson");
    vault
        .add_prop(&lesson.summary.id, "Shaker Eggs")
        .expect("prop 1");
    vault
        .add_prop(&lesson.summary.id, "Blue Scarf")
        .expect("prop 2");

    let pdf_asset = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "raindrops.pdf".to_string(),
            bytes: b"%PDF-1.4 raindrop worksheet".to_vec(),
            title: Some("Raindrop Worksheet 雨滴练习".to_string()),
            notes_markdown: "Print double-sided".to_string(),
            theme_ids: vec![theme.id.clone()],
            tag_names: vec!["Printable".to_string()],
            lesson_id: Some(lesson.summary.id.clone()),
            group_id: None,
        })
        .expect("pdf asset");

    let audio_asset = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "raindrop-song.mp3".to_string(),
            bytes: b"ID3-fake-mp3-audio".to_vec(),
            title: Some("Raindrop Song".to_string()),
            notes_markdown: "Play during circle time".to_string(),
            theme_ids: vec![theme.id.clone()],
            tag_names: vec!["Audio".to_string()],
            lesson_id: Some(lesson.summary.id.clone()),
            group_id: None,
        })
        .expect("audio asset");

    // Configure Mon-Fri schedule template and schedule the lesson on Monday 2026-09-07.
    let template = vault
        .save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2, 3, 4, 5],
            rows: vec![ScheduleTemplateRowInput {
                id: None,
                start_time: "09:00".to_string(),
                end_time: Some("09:45".to_string()),
                default_label: Some("Circle Time".to_string()),
                slots: vec![ScheduleTemplateSlotInput {
                    weekday: 1,
                    label_override: None,
                    no_plan_needed: false,
                }],
            }],
        })
        .expect("save template");
    assert_eq!(template.rows.len(), 1);

    let week = vault
        .get_timetable_week("2026-09-07")
        .expect("get week");
    let row_id = week.rows[0].id.clone();
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-09-07".to_string(),
            week_row_id: row_id,
            weekday: 1,
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("schedule lesson");

    vault
        .set_timetable_day_off(SetTimetableDayOffInput {
            week_start_date: "2026-09-07".to_string(),
            weekday: 3,
            is_day_off: true,
            reason: Some("Mid-Autumn Festival".to_string()),
        })
        .expect("set day off");

    (theme.id, lesson.summary.id, pdf_asset.id, audio_asset.id)
}

#[tokio::test]
async fn coarse_read_models_cover_today_weekend_day_off_prep_calendar_search_and_details() {
    cubby_ffi_init();
    let dir = TempDir::new().expect("tempdir");
    let vault_root = dir.path().join("MobileVault");
    let (theme_id, lesson_id, pdf_id, audio_id) = seed_rich_vault(&vault_root);

    let engine = open_or_create_mobile_engine(vault_root.to_string_lossy().into_owned())
        .await
        .expect("open engine");

    // 1. Today on Monday 2026-09-07: slots, morning props, readiness strip, audio/preview paths.
    let monday = engine
        .get_today(Some("2026-09-07".to_string()))
        .await
        .expect("today monday");
    assert_eq!(monday.date, "2026-09-07");
    assert_eq!(monday.weekday, 1);
    assert_eq!(monday.day_name, "Monday");
    assert!(!monday.is_weekend);
    assert!(!monday.is_day_off);
    assert_eq!(monday.next_monday_date, "2026-09-14");
    assert_eq!(monday.week_readiness_strip.len(), 5);
    assert!(monday.week_readiness_strip[0].is_today);
    assert_eq!(monday.morning_props.len(), 2);
    assert_eq!(monday.morning_props[0].label, "Shaker Eggs");
    assert_eq!(monday.slots.len(), 1);
    assert_eq!(monday.slots[0].items.len(), 1);
    let placed = &monday.slots[0].items[0];
    assert_eq!(placed.target_id, lesson_id);
    assert_eq!(placed.lesson_audio_assets.len(), 1);
    assert_eq!(placed.lesson_audio_assets[0].id, audio_id);
    assert!(placed.lesson_audio_assets[0].local_file_path.is_some());
    assert_eq!(placed.lesson_preview_assets.len(), 1);
    assert_eq!(placed.lesson_preview_assets[0].id, pdf_id);
    assert!(placed.lesson_preview_assets[0].local_file_path.is_some());

    // 2. Day Off on Wednesday 2026-09-09.
    let wednesday = engine
        .get_today(Some("2026-09-09".to_string()))
        .await
        .expect("today wednesday");
    assert!(wednesday.is_day_off);
    assert_eq!(
        wednesday.day_off_reason.as_deref(),
        Some("Mid-Autumn Festival")
    );

    // 3. Weekend on Saturday 2026-09-12 -> next Monday preview points to 2026-09-14.
    let saturday = engine
        .get_today(Some("2026-09-12".to_string()))
        .await
        .expect("today saturday");
    assert!(saturday.is_weekend);
    assert_eq!(saturday.next_monday_date, "2026-09-14");

    // 4. TimetableWeek + PrepChecklist + toggle prep step & alreadyMade.
    let week_view = engine
        .get_timetable_week(Some("2026-09-07".to_string()))
        .await
        .expect("week view");
    assert!(week_view.has_schedule_template);
    assert_eq!(week_view.days.len(), 5);
    assert_eq!(week_view.total_assets, 1);
    assert_eq!(week_view.remaining_total_count, 1);

    let prep_before = engine
        .get_prep_checklist(
            Some("2026-09-07".to_string()),
            Some("2026-09-07".to_string()),
        )
        .await
        .expect("prep before");
    assert_eq!(prep_before.items.len(), 1);
    assert_eq!(prep_before.items[0].asset_id, pdf_id);
    assert!(!prep_before.items[0].is_ready);
    assert!(prep_before.items[0].local_file_path.is_some());

    let prep_after = engine
        .toggle_prep_step(
            "2026-09-07".to_string(),
            pdf_id.clone(),
            "print".to_string(),
        )
        .await
        .expect("toggle prep");
    assert!(prep_after.items[0].is_ready);
    assert_eq!(prep_after.remaining_total_count, 0);

    let asset_after_made = engine
        .set_asset_already_made(pdf_id.clone(), true)
        .await
        .expect("already made");
    assert!(asset_after_made.asset.already_made);
    assert_eq!(asset_after_made.themes.len(), 1);
    assert_eq!(asset_after_made.themes[0].id, theme_id);
    assert_eq!(asset_after_made.linked_lessons.len(), 1);

    // 5. Calendar Events + Todos (including overdue + linked event title + month markers).
    let event = engine
        .create_calendar_event(CreateMobileEventInput {
            title: "Parent Open House".to_string(),
            start_date: "2026-09-10".to_string(),
            end_date: None,
            start_time: Some("10:00".to_string()),
            end_time: Some("11:30".to_string()),
            color: Some("emerald".to_string()),
            notes: Some("Set up hallway display".to_string()),
        })
        .await
        .expect("create event");
    let updated_event = engine
        .update_calendar_event(UpdateMobileEventInput {
            id: event.id.clone(),
            title: Some("Autumn Open House".to_string()),
            start_date: None,
            end_date: None,
            start_time: None,
            clear_start_time: false,
            end_time: None,
            clear_end_time: false,
            color: None,
            notes: None,
            clear_notes: false,
        })
        .await
        .expect("update event");
    assert_eq!(updated_event.title, "Autumn Open House");

    let overdue_todo = engine
        .create_calendar_todo(CreateMobileTodoInput {
            title: "Order blue scarves".to_string(),
            notes: None,
            due_date: Some("2026-09-05".to_string()),
            event_id: Some(event.id.clone()),
        })
        .await
        .expect("create todo");
    assert_eq!(
        overdue_todo.event_title.as_deref(),
        Some("Autumn Open House")
    );

    let cal = engine
        .get_calendar_month(2026, 9, Some("2026-09-07".to_string()))
        .await
        .expect("calendar month");
    assert_eq!(cal.events.len(), 1);
    assert_eq!(cal.todos.len(), 1);
    assert!(cal.todos[0].is_overdue);
    assert_eq!(cal.day_markers.len(), 2);
    assert!(cal
        .day_markers
        .iter()
        .any(|m| m.date == "2026-09-05" && m.has_overdue_todo));
    assert!(cal
        .day_markers
        .iter()
        .any(|m| m.date == "2026-09-10" && m.event_count == 1));

    let completed = engine
        .toggle_calendar_todo(overdue_todo.id.clone(), true)
        .await
        .expect("complete todo");
    assert!(completed.is_completed);
    assert!(!completed.is_overdue);

    let renamed_todo = engine
        .update_calendar_todo(UpdateMobileTodoInput {
            id: overdue_todo.id.clone(),
            title: Some("Order scarves for circle time".to_string()),
            notes: Some("12 packs".to_string()),
            clear_notes: false,
            due_date: None,
            clear_due_date: false,
            event_id: None,
            clear_event_id: false,
        })
        .await
        .expect("update todo");
    assert_eq!(renamed_todo.title, "Order scarves for circle time");

    // 6. Fuzzy English + CJK search via `search_vault`.
    let cjk_hits = engine
        .search_vault("雨滴".to_string(), Some(10), Some("2026-09-07".to_string()))
        .await
        .expect("cjk search");
    assert!(!cjk_hits.lessons.is_empty());
    assert!(!cjk_hits.assets.is_empty());
    assert!(cjk_hits.assets[0].local_file_path.is_some());

    // 7. Library, LessonDetail, and note editing.
    let lib = engine.get_library().await.expect("library");
    assert_eq!(lib.themes.len(), 1);
    assert_eq!(lib.lessons.len(), 1);
    assert_eq!(lib.assets.len(), 2);

    let updated_lesson = engine
        .update_lesson(
            lesson_id.clone(),
            None,
            Some("Updated aims for rainy day".to_string()),
        )
        .await
        .expect("update lesson");
    assert_eq!(
        updated_lesson.summary.aims_markdown,
        "Updated aims for rainy day"
    );
    assert_eq!(updated_lesson.props.len(), 2);
    assert_eq!(updated_lesson.assets.len(), 2);

    let updated_asset = engine
        .update_asset(pdf_id.clone(), None, Some("Print in color".to_string()))
        .await
        .expect("update asset");
    assert_eq!(updated_asset.asset.notes_markdown, "Print in color");
}

#[tokio::test]
async fn staged_inbox_ingestion_triage_generated_pdf_asset_and_sync_status() {
    let dir = TempDir::new().expect("tempdir");
    let vault_root = dir.path().join("InboxVault");
    let staging_dir = dir.path().join("ShareStaging");
    fs::create_dir_all(&staging_dir).expect("staging dir");

    let engine = CubbyMobileEngine::open_or_create(vault_root.to_string_lossy().into_owned())
        .expect("create engine");

    // Stage two files with the same suggested filename -> collision-safe naming in inbox/.
    let staged1 = staging_dir.join("payload1.pdf");
    let staged2 = staging_dir.join("payload2.pdf");
    fs::write(&staged1, b"%PDF-1.4 handout one").expect("staged1");
    fs::write(&staged2, b"%PDF-1.4 handout two").expect("staged2");

    let item1 = engine
        .ingest_staged_inbox_file(
            staged1.to_string_lossy().into_owned(),
            Some("Handout.pdf".to_string()),
        )
        .await
        .expect("ingest 1");
    let item2 = engine
        .ingest_staged_inbox_file(
            staged2.to_string_lossy().into_owned(),
            Some("Handout.pdf".to_string()),
        )
        .await
        .expect("ingest 2");

    assert_eq!(item1.filename, "Handout.pdf");
    assert_eq!(item2.filename, "Handout-2.pdf");
    assert!(Path::new(&item1.local_file_path).is_file());
    assert!(Path::new(&item2.local_file_path).is_file());
    // Staged originals remain intact for ShareStagingStore idempotent cleanup.
    assert!(staged1.is_file());

    let inbox = engine.get_inbox().await.expect("get inbox");
    assert_eq!(inbox.total_count, 2);

    // Triage first item into an Asset and trash second item.
    let filed = engine
        .file_inbox_items(MobileFileInboxInput {
            relative_paths: vec![item1.relative_path.clone()],
            title: Some("Filed Handout".to_string()),
            notes_markdown: Some("From WeChat".to_string()),
            theme_ids: vec![],
            tag_names: vec!["Shared".to_string()],
            lesson_id: None,
            group_id: None,
            create_group_title: None,
            allow_unassigned: true,
        })
        .await
        .expect("file inbox");
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].title, "Filed Handout");
    assert_eq!(filed[0].kind, MobileAssetKind::Pdf);

    let trashed = engine
        .trash_inbox_items(vec![item2.relative_path.clone()])
        .await
        .expect("trash inbox");
    assert_eq!(trashed, 1);
    assert_eq!(engine.get_inbox().await.expect("empty inbox").total_count, 0);
    // SoftDeleteTrashAdapter routes mobile deletions into `<vault>/.trash/` (never macOS Trash).
    assert!(
        vault_root.join(".trash").is_dir(),
        "mobile trash must use SoftDeleteTrashAdapter inside vault/.trash/"
    );

    // Inbox-ignored filenames (Office lock files, partial downloads) are rejected with Validation
    // and leave zero orphan files inside `vault/inbox/`.
    let ignored_src = staging_dir.join("office_lock.docx");
    fs::write(&ignored_src, b"lock-file").expect("ignored src");
    for bad_name in ["~$Worksheet.docx", "download.tmp", "partial.crdownload"] {
        let err = engine
            .ingest_staged_inbox_file(
                ignored_src.to_string_lossy().into_owned(),
                Some(bad_name.to_string()),
            )
            .await
            .expect_err("ignored inbox filename must be rejected");
        assert!(
            matches!(err, CubbyFfiError::Validation { .. }),
            "expected Validation for '{bad_name}', got {err:?}"
        );
        assert!(
            !vault_root.join("inbox").join(bad_name).exists(),
            "rejected filename '{bad_name}' must not leave orphan file in inbox/"
        );
    }

    // Save generated A4 PDF Asset (auto-appends `.pdf`).
    let generated = engine
        .save_generated_pdf_asset(SaveGeneratedPdfAssetInput {
            filename: "phonics-cards".to_string(),
            pdf_bytes: b"%PDF-1.7 generated A4 phonics worksheet".to_vec(),
            title: Some("Phonics Cards".to_string()),
            notes_markdown: "Generated by Gemini".to_string(),
            theme_ids: vec![],
            tag_names: vec!["Worksheet".to_string()],
            lesson_id: None,
            group_id: None,
        })
        .await
        .expect("save generated pdf");
    assert_eq!(generated.kind, MobileAssetKind::Pdf);
    assert_eq!(generated.filename.as_deref(), Some("phonics-cards.pdf"));
    assert!(Path::new(generated.local_file_path.as_deref().unwrap()).is_file());

    // SyncStatus reports non-zero pending unsynced edits and valid vault/device IDs.
    let status = engine.get_sync_status(None).await.expect("sync status");
    assert!(!status.vault_id.is_empty());
    assert!(!status.device_id.is_empty());
    assert!(status.pending_unsynced_edit_count > 0);
}

#[tokio::test]
async fn embedded_mcp_bridge_exposes_destructive_hints_excludes_desktop_tools_and_mutates_vault() {
    let dir = TempDir::new().expect("tempdir");
    let vault_root = dir.path().join("McpVault");
    let engine = open_or_create_mobile_engine(vault_root.to_string_lossy().into_owned())
        .await
        .expect("open engine");

    let instructions = engine.mcp_instructions();
    assert!(instructions.contains("get_vault_overview"));
    assert!(!instructions.contains("submit_print_batch"));

    let tools_json = engine.mcp_list_tools_json().await.expect("list tools");
    let tools: Vec<Value> = serde_json::from_str(&tools_json).expect("parse tools");
    assert!(!tools.is_empty());

    // Destructive tools expose `annotations.destructiveHint == true`.
    let trash_tool = tools
        .iter()
        .find(|t| t["name"] == "trash_inbox_items")
        .expect("trash_inbox_items present");
    assert_eq!(trash_tool["annotations"]["destructiveHint"], true);

    let overview_tool = tools
        .iter()
        .find(|t| t["name"] == "get_vault_overview")
        .expect("get_vault_overview present");
    assert_eq!(overview_tool["annotations"]["destructiveHint"], false);

    // Desktop-only tools are excluded.
    assert!(!tools.iter().any(|t| t["name"] == "import_files_to_vault"));
    assert!(!tools.iter().any(|t| t["name"] == "submit_print_batch"));

    // Call MCP tool to create a Lesson in-process.
    let call_json = engine
        .mcp_call_tool_json(
            "create_lesson".to_string(),
            json!({ "title": "Color Mixing Lab" }).to_string(),
        )
        .await
        .expect("call create_lesson");
    let call_res: Value = serde_json::from_str(&call_json).expect("parse call result");
    assert_eq!(call_res["isError"], false);

    // Rejects invalid JSON arguments with Validation error.
    let err = engine
        .mcp_call_tool_json("get_vault_overview".to_string(), "{bad json".to_string())
        .await
        .expect_err("invalid json rejected");
    assert!(matches!(err, CubbyFfiError::Validation { .. }));

    // Library immediately reflects the MCP-created Lesson.
    let lib = engine.get_library().await.expect("library");
    assert!(lib.lessons.iter().any(|l| l.title == "Color Mixing Lab"));
}
