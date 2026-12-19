use std::fs;

use tempfile::TempDir;

use super::*;
use crate::vault::{
    AddToInboxInput, CreateAssetGroupInput, CreateCalendarEventInput, CreateCalendarTodoInput,
    CreateLessonInput, CreateTextAssetInput, CreateThemeInput, ImportFileAssetsInput,
    SetCalendarTodoCompletedInput, SetTimetableWeekNoteInput, UpdateAssetInput,
    UpdateAssetPrepConfigInput, UpdateLessonInput,
};

fn create_test_vault() -> (TempDir, Vault) {
    let dir = TempDir::new().expect("create temp dir");
    let vault = Vault::create(&dir.path().join("SearchVault")).expect("create vault");
    (dir, vault)
}

#[test]
fn empty_query_returns_recently_updated_lessons_and_assets_only() {
    let (_dir, mut vault) = create_test_vault();
    for i in 1..=6 {
        vault
            .create_lesson(CreateLessonInput {
                title: format!("Lesson {i}"),
                ..Default::default()
            })
            .expect("create lesson");
        vault
            .create_text_asset(CreateTextAssetInput {
                title: format!("Note Asset {i}"),
                notes_markdown: "details".to_string(),
                ..Default::default()
            })
            .expect("create asset");
    }
    vault
        .create_theme(CreateThemeInput {
            name: "Weather".to_string(),
            ..Default::default()
        })
        .expect("create theme");

    let res = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "   ".to_string(),
            limit_per_group: Some(4),
            today: Some("2026-12-12".to_string()),
        })
        .expect("empty search");

    assert!(res.is_empty_query);
    assert_eq!(res.lessons.len(), 4);
    assert_eq!(res.assets.len(), 4);
    assert!(res.lessons.iter().all(|l| l.title_match_indices.is_empty() && l.match_hint.is_none()));
    assert!(res.assets.iter().all(|a| a.title_match_indices.is_empty() && a.match_hint.is_none()));
    assert!(res.asset_groups.is_empty());
    assert!(res.themes.is_empty());
    assert!(res.tags.is_empty());
    assert!(res.calendar_events.is_empty());
    assert!(res.calendar_todos.is_empty());
    assert!(res.inbox_items.is_empty());
    assert!(res.timetable_weeks.is_empty());
}

#[test]
fn fuzzy_subsequence_cjk_and_char_indices_are_accurate() {
    let (_dir, mut vault) = create_test_vault();
    vault
        .create_text_asset(CreateTextAssetInput {
            title: "Senses Flashcards".to_string(),
            ..Default::default()
        })
        .expect("create flashcards");
    vault
        .create_lesson(CreateLessonInput {
            title: "天气预报课堂活动".to_string(),
            ..Default::default()
        })
        .expect("create cjk lesson");

    // Fuzzy subsequence matching ("snfl" -> "Senses Flashcards")
    let fuzzy = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "snfl".to_string(),
            ..Default::default()
        })
        .expect("fuzzy search");
    assert_eq!(fuzzy.assets.len(), 1);
    assert_eq!(fuzzy.assets[0].title, "Senses Flashcards");
    let chars: Vec<char> = fuzzy.assets[0].title.chars().collect();
    let matched: String = fuzzy.assets[0]
        .title_match_indices
        .iter()
        .map(|&idx| chars[idx as usize].to_ascii_lowercase())
        .collect();
    assert_eq!(matched, "snfl");
    assert_eq!(fuzzy.assets[0].match_hint, None);

    // CJK matching returns exact Unicode scalar indices matching JS Array.from()
    let cjk = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "天气".to_string(),
            ..Default::default()
        })
        .expect("cjk search");
    assert_eq!(cjk.lessons.len(), 1);
    assert_eq!(cjk.lessons[0].title, "天气预报课堂活动");
    assert_eq!(cjk.lessons[0].title_match_indices, vec![0, 1]);
    assert_eq!(cjk.lessons[0].match_hint, None);
}

#[test]
fn multi_token_and_matching_and_secondary_match_hints() {
    let (dir, mut vault) = create_test_vault();
    let theme = vault
        .create_theme(CreateThemeInput {
            name: "The Senses".to_string(),
            ..Default::default()
        })
        .expect("create theme");

    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Listening Walk".to_string(),
            theme_ids: vec![theme.id.clone()],
            ..Default::default()
        })
        .expect("create lesson");
    vault
        .attach_tag_to_lesson(&lesson.summary.id, "Music")
        .expect("add tag");
    vault
        .add_prop(&lesson.summary.id, "tambourine")
        .expect("add prop");

    let pdf_src = dir.path().join("senses_chart.pdf");
    fs::write(&pdf_src, b"%PDF-1.4\n%%EOF").expect("write pdf");
    let imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![pdf_src.to_string_lossy().into_owned()],
            theme_ids: vec![theme.id.clone()],
            ..Default::default()
        })
        .expect("import pdf");
    let pdf_asset_id = imported.assets[0].id.clone();
    vault
        .update_asset(UpdateAssetInput {
            id: pdf_asset_id.clone(),
            title: Some("Senses Chart".to_string()),
            notes_markdown: None,
        })
        .expect("rename pdf asset");
    vault
        .update_asset_prep_config(UpdateAssetPrepConfigInput {
            asset_id: pdf_asset_id.clone(),
            prep_steps: None,
            reset_prep_steps_to_default: false,
            prep_no_prep_needed: None,
            already_made: Some(true),
        })
        .expect("mark already made");

    let hat_src = dir.path().join("mitten.pdf");
    fs::write(&hat_src, b"%PDF-1.4\n%%EOF").expect("write mitten pdf");
    let hat_imported = vault
        .import_file_assets(ImportFileAssetsInput {
            source_paths: vec![hat_src.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .expect("import mitten");
    let hat_asset_id = hat_imported.assets[0].id.clone();
    vault
        .create_asset_group(CreateAssetGroupInput {
            title: Some("Snowman Craft".to_string()),
            asset_ids: vec![hat_asset_id.clone()],
            ..Default::default()
        })
        .expect("create group");

    // Multi-token AND across title + secondary filename/kind ("senses pdf")
    let multi = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "senses pdf".to_string(),
            ..Default::default()
        })
        .expect("multi search");
    assert_eq!(multi.assets.len(), 1);
    assert_eq!(multi.assets[0].id, pdf_asset_id);
    assert!(multi.assets[0].already_made);
    assert_eq!(
        multi.assets[0].match_hint.as_deref(),
        Some("File: senses_chart.pdf")
    );

    // Tag search returns matching Tag with highlight indices
    let tag_search = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "mus".to_string(),
            ..Default::default()
        })
        .expect("tag search");
    assert_eq!(tag_search.tags.len(), 1);
    assert_eq!(tag_search.tags[0].name, "Music");
    assert_eq!(tag_search.tags[0].title_match_indices, vec![0, 1, 2]);

    // Lesson matched via Prop produces "Prop: tambourine" hint
    let prop_search = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "tambourine".to_string(),
            ..Default::default()
        })
        .expect("prop search");
    assert_eq!(prop_search.lessons.len(), 1);
    assert_eq!(prop_search.lessons[0].title, "Listening Walk");
    assert_eq!(
        prop_search.lessons[0].match_hint.as_deref(),
        Some("Prop: tambourine")
    );
    assert!(prop_search.lessons[0].title_match_indices.is_empty());

    // Asset Group matched via member filename produces "Contains: mitten.pdf" hint
    let group_search = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "mitten.pdf".to_string(),
            ..Default::default()
        })
        .expect("group search");
    assert_eq!(group_search.asset_groups.len(), 1);
    assert_eq!(group_search.asset_groups[0].title, "Snowman Craft");
    assert_eq!(
        group_search.asset_groups[0].match_hint.as_deref(),
        Some("Contains: mitten.pdf")
    );
    // Grouped member asset is exclusive to its Asset Group (ADR-0006), not duplicated in standalone assets
    assert!(group_search.assets.is_empty());
    assert!(!group_search.assets.iter().any(|a| a.id == hat_asset_id));
}

#[test]
fn ranking_prefers_exact_then_prefix_then_substring_then_secondary() {
    let (_dir, mut vault) = create_test_vault();
    let secondary = vault
        .create_lesson(CreateLessonInput {
            title: "Outdoor Walk".to_string(),
            ..Default::default()
        })
        .expect("create secondary");
    vault
        .update_lesson(UpdateLessonInput {
            id: secondary.summary.id,
            aims_markdown: Some("Explore weather patterns outside".to_string()),
            ..Default::default()
        })
        .expect("update aims");

    vault
        .create_lesson(CreateLessonInput {
            title: "Autumn Weather Songs".to_string(),
            ..Default::default()
        })
        .expect("create substring");
    vault
        .create_lesson(CreateLessonInput {
            title: "Weather Flashcards".to_string(),
            ..Default::default()
        })
        .expect("create prefix");
    vault
        .create_lesson(CreateLessonInput {
            title: "Weather".to_string(),
            ..Default::default()
        })
        .expect("create exact");

    let res = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "weather".to_string(),
            ..Default::default()
        })
        .expect("rank search");
    let titles: Vec<&str> = res.lessons.iter().map(|l| l.title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            "Weather",
            "Weather Flashcards",
            "Autumn Weather Songs",
            "Outdoor Walk"
        ]
    );
    assert_eq!(res.lessons[3].match_hint.as_deref(), Some("Aims"));
}

#[test]
fn todos_prioritize_open_ahead_of_completed_and_link_events() {
    let (_dir, vault) = create_test_vault();
    let event = vault
        .create_calendar_event(CreateCalendarEventInput {
            title: "Christmas Performance".to_string(),
            start_date: "2026-12-18".to_string(),
            end_date: Some("2026-12-18".to_string()),
            ..Default::default()
        })
        .expect("create event");

    let completed = vault
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Costumes".to_string(),
            event_id: Some(event.id.clone()),
            ..Default::default()
        })
        .expect("create completed todo");
    vault
        .set_calendar_todo_completed(SetCalendarTodoCompletedInput {
            id: completed.id.clone(),
            completed: true,
        })
        .expect("complete todo");

    vault
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Order Costumes for Class".to_string(),
            due_date: Some("2026-12-14".to_string()),
            event_id: Some(event.id.clone()),
            ..Default::default()
        })
        .expect("create open todo");

    // Even though "Costumes" is an exact title match, it is completed so the open Todo ranks first!
    let res = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "Costumes".to_string(),
            ..Default::default()
        })
        .expect("search todos");
    assert_eq!(res.calendar_todos.len(), 2);
    assert_eq!(res.calendar_todos[0].title, "Order Costumes for Class");
    assert!(res.calendar_todos[0].completed_at.is_none());
    assert_eq!(
        res.calendar_todos[0].event_title.as_deref(),
        Some("Christmas Performance")
    );
    assert_eq!(res.calendar_todos[1].title, "Costumes");
    assert!(res.calendar_todos[1].completed_at.is_some());

    // Matching by linked Calendar Event title surfaces the Todo with Event hint
    let by_event = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "Christmas".to_string(),
            ..Default::default()
        })
        .expect("search event");
    assert_eq!(by_event.calendar_events.len(), 1);
    assert_eq!(by_event.calendar_todos.len(), 2);
    assert_eq!(
        by_event.calendar_todos[0].match_hint.as_deref(),
        Some("Event: Christmas Performance")
    );
}

#[test]
fn inbox_timetable_weeks_themes_tags_and_limit_capping() {
    let (dir, mut vault) = create_test_vault();

    // Inbox file inside a subfolder
    let folder = dir.path().join("SpringWeek");
    fs::create_dir_all(&folder).expect("create subfolder");
    let inbox_file = folder.join("butterfly_craft.pdf");
    fs::write(&inbox_file, b"%PDF-1.4\n%%EOF").expect("write inbox pdf");
    vault
        .add_to_inbox(AddToInboxInput {
            source_paths: vec![folder.to_string_lossy().into_owned()],
        })
        .expect("add to inbox");

    let inbox_res = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "SpringWeek".to_string(),
            today: Some("2026-12-12".to_string()),
            ..Default::default()
        })
        .expect("search inbox");
    assert_eq!(inbox_res.inbox_items.len(), 1);
    assert_eq!(inbox_res.inbox_items[0].filename, "butterfly_craft.pdf");
    assert_eq!(
        inbox_res.inbox_items[0].match_hint.as_deref(),
        Some("Folder: SpringWeek")
    );

    // Timetable Week: materialized week note + relative "next week" + direct ISO date
    vault
        .set_timetable_week_note(SetTimetableWeekNoteInput {
            week_start_date: "2025-10-13".to_string(),
            note: Some("Spirit Week costumes and parade".to_string()),
        })
        .expect("set week note");

    let next_week = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "next week".to_string(),
            today: Some("2026-12-12".to_string()),
            ..Default::default()
        })
        .expect("search next week");
    assert!(!next_week.timetable_weeks.is_empty());
    assert_eq!(next_week.timetable_weeks[0].week_start_date, "2026-12-14");
    assert!(next_week.timetable_weeks[0].is_relative_jump);

    let by_note = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "Spirit Week".to_string(),
            today: Some("2026-12-12".to_string()),
            ..Default::default()
        })
        .expect("search week note");
    assert_eq!(by_note.timetable_weeks.len(), 1);
    assert_eq!(by_note.timetable_weeks[0].week_start_date, "2025-10-13");
    assert!(by_note.timetable_weeks[0].is_materialized);
    assert_eq!(
        by_note.timetable_weeks[0].match_hint.as_deref(),
        Some("Note: Spirit Week costumes and parade")
    );

    let by_month = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "Oct 2025".to_string(),
            today: Some("2026-12-12".to_string()),
            ..Default::default()
        })
        .expect("search week month");
    assert_eq!(by_month.timetable_weeks.len(), 1);
    assert_eq!(by_month.timetable_weeks[0].week_start_date, "2025-10-13");

    let by_iso = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "2026-03-18".to_string(),
            today: Some("2026-12-12".to_string()),
            ..Default::default()
        })
        .expect("search exact iso date");
    assert_eq!(by_iso.timetable_weeks.len(), 1);
    assert_eq!(by_iso.timetable_weeks[0].week_start_date, "2026-03-16");
    assert!(!by_iso.timetable_weeks[0].is_materialized);

    // Limit capping + Themes & Tags
    for i in 1..=8 {
        vault
            .create_theme(CreateThemeInput {
                name: format!("Art Unit {i}"),
                ..Default::default()
            })
            .expect("create theme");
    }
    let capped = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "Art".to_string(),
            limit_per_group: Some(3),
            today: Some("2026-12-12".to_string()),
        })
        .expect("capped search");
    assert_eq!(capped.themes.len(), 3);

    // Invalid limit returns validation error
    assert!(vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "Art".to_string(),
            limit_per_group: Some(0),
            today: None,
        })
        .is_err());
}

#[test]
fn internal_whitespace_preserves_exact_prefix_and_substring_tiers() {
    let (_dir, mut vault) = create_test_vault();
    vault
        .create_lesson(CreateLessonInput {
            title: "Song of Weather".to_string(),
            ..Default::default()
        })
        .expect("create reordered");
    vault
        .create_lesson(CreateLessonInput {
            title: "Autumn Weather Song".to_string(),
            ..Default::default()
        })
        .expect("create substring");
    vault
        .create_lesson(CreateLessonInput {
            title: "Weather Songbook".to_string(),
            ..Default::default()
        })
        .expect("create prefix");
    vault
        .create_lesson(CreateLessonInput {
            title: "Weather Song".to_string(),
            ..Default::default()
        })
        .expect("create exact");

    let res = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "  weather   song  ".to_string(),
            ..Default::default()
        })
        .expect("search with extra internal spaces");

    let titles: Vec<&str> = res.lessons.iter().map(|l| l.title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            "Weather Song",
            "Weather Songbook",
            "Autumn Weather Song",
            "Song of Weather",
        ]
    );
}

#[test]
fn todos_tie_break_by_earliest_due_date_before_undated() {
    let (_dir, vault) = create_test_vault();
    let later = vault
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Permission Slips".to_string(),
            due_date: Some("2026-12-20".to_string()),
            ..Default::default()
        })
        .expect("create later due todo");
    let earliest = vault
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Permission Slips".to_string(),
            due_date: Some("2026-12-10".to_string()),
            ..Default::default()
        })
        .expect("create earliest due todo");
    let undated = vault
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Permission Slips".to_string(),
            due_date: None,
            ..Default::default()
        })
        .expect("create undated todo");

    let res = vault
        .search_command_palette(CommandPaletteSearchInput {
            query: "Permission Slips".to_string(),
            ..Default::default()
        })
        .expect("search tied todos");

    let ordered_ids: Vec<&str> = res.calendar_todos.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        ordered_ids,
        vec![earliest.id.as_str(), later.id.as_str(), undated.id.as_str()]
    );
}
