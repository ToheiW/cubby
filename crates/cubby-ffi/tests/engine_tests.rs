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
    assert_eq!(prep_before.items[0].placements.len(), 1);
    assert_eq!(prep_before.items[0].placements[0].weekday, Some(1));
    assert_eq!(
        prep_before.items[0].placements[0].source_title,
        "Raindrop Rhythm 雨滴节奏"
    );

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
            allow_new_tags: true,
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

#[tokio::test]
async fn generated_pdf_tag_policy_and_link_asset_to_lesson_inherit_themes_without_duplicating() {
    let dir = TempDir::new().expect("tempdir");
    let vault_root = dir.path().join("ContextGeminiVault");

    // Seed Themes, existing Tag, and two Lessons via real Vault.
    let (theme_weather_id, theme_music_id, lesson_a_id, lesson_b_id) = {
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "cloud".to_string(),
                color: "#38bdf8".to_string(),
            })
            .expect("weather theme");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "#a855f7".to_string(),
            })
            .expect("music theme");
        let lesson_a = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Day Circle".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("lesson A");
        let lesson_b = vault
            .create_lesson(CreateLessonInput {
                title: "Rhythm & Rain".to_string(),
                theme_ids: vec![music.id.clone()],
            })
            .expect("lesson B");
        vault
            .attach_tag_to_lesson(&lesson_a.summary.id, "Worksheet")
            .expect("seed existing Worksheet tag");
        (weather.id, music.id, lesson_a.summary.id, lesson_b.summary.id)
    };

    let engine = open_or_create_mobile_engine(vault_root.to_string_lossy().into_owned())
        .await
        .expect("open engine");

    // 1. Save generated PDF with allow_new_tags=false: existing tag resolves case-insensitively,
    // unknown tag is dropped, no lesson linked yet.
    let saved = engine
        .save_generated_pdf_asset(SaveGeneratedPdfAssetInput {
            filename: "rain-tracing".to_string(),
            pdf_bytes: b"%PDF-1.4\nrain tracing\n%%EOF\n".to_vec(),
            title: Some("Rain Tracing Sheet".to_string()),
            notes_markdown: "Teacher notes stay intact.".to_string(),
            theme_ids: vec![theme_weather_id.clone()],
            tag_names: vec!["worksheet".to_string(), "UnknownSuggestedTag".to_string()],
            lesson_id: None,
            group_id: None,
            allow_new_tags: false,
        })
        .await
        .expect("save generated pdf");

    assert_eq!(saved.title, "Rain Tracing Sheet");
    assert_eq!(saved.notes_markdown, "Teacher notes stay intact.");
    assert_eq!(saved.theme_ids, vec![theme_weather_id.clone()]);
    assert_eq!(
        saved.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        vec!["Worksheet"]
    );
    assert!(saved.lesson_ids.is_empty());

    // 2. Link the existing saved Asset to Lesson B with inherit_lesson_themes=true:
    // links without duplicating, unions Music theme while preserving Weather theme, title, notes, Tags.
    let linked = engine
        .link_asset_to_lesson(saved.id.clone(), lesson_b_id.clone(), true)
        .await
        .expect("link asset to lesson B");
    assert_eq!(linked.id, saved.id);
    assert_eq!(linked.title, "Rain Tracing Sheet");
    assert_eq!(linked.notes_markdown, "Teacher notes stay intact.");
    assert_eq!(
        linked.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        vec!["Worksheet"]
    );
    assert_eq!(linked.lesson_ids, vec![lesson_b_id.clone()]);
    assert!(linked.theme_ids.contains(&theme_weather_id));
    assert!(linked.theme_ids.contains(&theme_music_id));

    // 3. Re-linking the same Asset to Lesson B is idempotent and creates zero duplicate Assets.
    let linked_again = engine
        .link_asset_to_lesson(saved.id.clone(), lesson_b_id.clone(), true)
        .await
        .expect("idempotent relink");
    assert_eq!(linked_again.lesson_ids, vec![lesson_b_id.clone()]);

    let library = engine.get_library().await.expect("library");
    assert_eq!(library.assets.len(), 1);
    assert!(!library.tags.iter().any(|t| t.name == "UnknownSuggestedTag"));

    // 4. Saving with allow_new_tags=true creates the explicitly requested Tag and inherits Lesson A's Theme.
    let explicit_tag_asset = engine
        .save_generated_pdf_asset(SaveGeneratedPdfAssetInput {
            filename: "rain-flashcards.pdf".to_string(),
            pdf_bytes: b"%PDF-1.4\nflashcards\n%%EOF\n".to_vec(),
            title: Some("Rain Flashcards".to_string()),
            notes_markdown: String::new(),
            theme_ids: vec![],
            tag_names: vec!["worksheet".to_string(), "Cutouts".to_string()],
            lesson_id: Some(lesson_a_id.clone()),
            group_id: None,
            allow_new_tags: true,
        })
        .await
        .expect("save with explicit new tag");
    assert!(explicit_tag_asset.theme_ids.contains(&theme_weather_id));
    assert!(explicit_tag_asset.lesson_ids.contains(&lesson_a_id));
    let explicit_tags: Vec<&str> = explicit_tag_asset
        .tags
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    assert!(explicit_tags.contains(&"Worksheet"));
    assert!(explicit_tags.contains(&"Cutouts"));
}

#[tokio::test]
async fn inspect_and_replace_asset_file_from_bytes_and_file_path_via_ffi() {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("ReplaceFfiVault");

    let (asset_id, lesson_a_id, lesson_b_id) = {
        let mut vault = Vault::create(&vault_root).expect("create vault");
        let l1 = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Phonics".to_string(),
                theme_ids: vec![],
            })
            .expect("l1");
        let l2 = vault
            .create_lesson(CreateLessonInput {
                title: "Afternoon Review".to_string(),
                theme_ids: vec![],
            })
            .expect("l2");
        let asset = vault
            .create_file_asset_from_bytes(cubby_core::vault::CreateFileAssetFromBytesInput {
                filename: "phonics-v1.pdf".to_string(),
                bytes: b"%PDF-1.4 phonics v1".to_vec(),
                title: Some("Phonics Chart".to_string()),
                notes_markdown: "Keep these notes".to_string(),
                lesson_id: Some(l1.summary.id.clone()),
                ..Default::default()
            })
            .expect("asset");
        vault
            .link_assets_to_lesson(&l2.summary.id, &[asset.id.clone()])
            .expect("link l2");
        vault
            .update_asset_prep_config(cubby_core::vault::UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                already_made: Some(true),
                ..Default::default()
            })
            .expect("already made");
        (asset.id, l1.summary.id, l2.summary.id)
    };

    let engine = CubbyMobileEngine::open_existing(vault_root.to_string_lossy().into_owned())
        .expect("open engine");

    // 1. Inspect bytes replacement
    let preflight = engine
        .inspect_asset_replacement(
            asset_id.clone(),
            cubby_ffi::MobileAssetReplacementSource::Bytes {
                filename: "phonics-v2.pdf".to_string(),
                bytes: b"%PDF-1.7 phonics v2 revised".to_vec(),
            },
        )
        .await
        .expect("inspect bytes");
    assert_eq!(preflight.asset_id, asset_id);
    assert_eq!(preflight.current_filename.as_deref(), Some("phonics-v1.pdf"));
    assert_eq!(preflight.proposed.filename, "phonics-v2.pdf");
    assert_eq!(preflight.proposed.kind, cubby_ffi::MobileAssetKind::Pdf);
    assert!(!preflight.is_identical_to_current);
    assert!(preflight.already_made);
    assert_eq!(preflight.affected_lessons.len(), 2);
    let affected_ids: Vec<&str> = preflight
        .affected_lessons
        .iter()
        .map(|l| l.lesson_id.as_str())
        .collect();
    assert!(affected_ids.contains(&lesson_a_id.as_str()));
    assert!(affected_ids.contains(&lesson_b_id.as_str()));

    // 2. Replace from bytes with reset_prep_progress = true
    let replaced = engine
        .replace_asset_file(
            asset_id.clone(),
            cubby_ffi::MobileAssetReplacementSource::Bytes {
                filename: "phonics-v2.pdf".to_string(),
                bytes: b"%PDF-1.7 phonics v2 revised".to_vec(),
            },
            true,
        )
        .await
        .expect("replace bytes");
    assert!(!replaced.unchanged);
    assert!(replaced.cleared_already_made);
    assert!(!replaced.asset.already_made);
    assert_eq!(replaced.asset.filename.as_deref(), Some("phonics-v2.pdf"));
    assert_eq!(replaced.asset.title, "Phonics Chart");
    assert_eq!(replaced.asset.notes_markdown, "Keep these notes");
    assert!(
        vault_root.join(".trash").is_dir(),
        "iOS SoftDeleteTrashAdapter routed old file into .trash/"
    );

    // 3. Replace from local file path (Files/Photos picker flow)
    let picked_path = dir.path().join("phonics-photo.png");
    std::fs::write(&picked_path, b"png-photo-v3").expect("write picked file");
    let replaced_from_path = engine
        .replace_asset_file(
            asset_id.clone(),
            cubby_ffi::MobileAssetReplacementSource::FilePath {
                path: picked_path.to_string_lossy().into_owned(),
            },
            false,
        )
        .await
        .expect("replace from path");
    assert!(!replaced_from_path.unchanged);
    assert_eq!(
        replaced_from_path.asset.filename.as_deref(),
        Some("phonics-photo.png")
    );
    assert_eq!(
        replaced_from_path.asset.kind,
        cubby_ffi::MobileAssetKind::Image
    );
    assert!(picked_path.is_file(), "external picked file stays copy-only");

    // 4. Re-replacing with identical bytes is a clean no-op
    let noop = engine
        .replace_asset_file(
            asset_id,
            cubby_ffi::MobileAssetReplacementSource::Bytes {
                filename: "same.png".to_string(),
                bytes: b"png-photo-v3".to_vec(),
            },
            true,
        )
        .await
        .expect("noop replace");
    assert!(noop.unchanged);
}
