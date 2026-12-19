use cubby_core::vault::{CreateLessonInput, CreateThemeInput, Vault};
use cubby_ffi::{
    open_or_create_mobile_engine, CreateMobileClassInput, CreateMobileLessonReflectionInput,
    CubbyFfiError, MobileClassPulseEditSource, MobileLessonReflectionSignal,
    MobilePlanningInsightsInput, MobilePlanningInsightsMode, MobileReflectionCohortRelation,
    UpdateMobileLessonReflectionInput, UpsertMobileClassPulseInput,
};
use tempfile::TempDir;

const SELF_HELP_DOMAIN_ID: &str = "5f537db0-0c29-5563-8456-6cda29b3ed8a";

fn pulse_input(class_id: &str, body: &str, source: MobileClassPulseEditSource) -> UpsertMobileClassPulseInput {
    UpsertMobileClassPulseInput {
        class_id: class_id.to_string(),
        body_markdown: Some(body.to_string()),
        current_theme_id: None,
        clear_current_theme: false,
        theme_focus_note: None,
        clear_theme_focus_note: false,
        source,
        overwrite_teacher_edited: false,
    }
}

#[tokio::test]
async fn lesson_reflections_round_trip_with_cohort_labels_counts_and_delete() {
    let dir = TempDir::new().expect("temp dir");
    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("open engine");
    let class = engine
        .create_class(CreateMobileClassInput {
            name: "K2 Bears".to_string(),
            academic_year: None,
            coverage_radar_target: None,
            initial_student_names: vec![],
        })
        .await
        .expect("class");
    let lesson_id = {
        let mut vault = Vault::open(dir.path()).expect("vault");
        vault
            .create_lesson(CreateLessonInput {
                title: "Bug Hunt".to_string(),
                ..Default::default()
            })
            .expect("lesson")
            .summary
            .id
    };

    // No reflections yet.
    let library = engine.get_library().await.expect("library");
    assert_eq!(library.lessons[0].reflection_count, 0);
    assert!(engine
        .list_lesson_reflections(None, None, None, None)
        .await
        .is_err());

    let linked = engine
        .create_lesson_reflection(CreateMobileLessonReflectionInput {
            lesson_id: lesson_id.clone(),
            class_id: Some(class.id.clone()),
            taught_on: Some("2026-03-02".to_string()),
            signals: vec![
                MobileLessonReflectionSignal::NeedsTweak,
                MobileLessonReflectionSignal::TooLong,
                MobileLessonReflectionSignal::NeedsTweak,
            ],
            notes: Some("  Shorter circle  ".to_string()),
        })
        .await
        .expect("linked reflection");
    assert_eq!(
        linked.signals,
        vec![
            MobileLessonReflectionSignal::TooLong,
            MobileLessonReflectionSignal::NeedsTweak
        ]
    );
    assert_eq!(linked.notes, "Shorter circle");
    assert_eq!(linked.class_name.as_deref(), Some("K2 Bears"));
    assert_eq!(linked.cohort_relation, MobileReflectionCohortRelation::ActiveClass);

    let unlinked = engine
        .create_lesson_reflection(CreateMobileLessonReflectionInput {
            lesson_id: lesson_id.clone(),
            class_id: None,
            taught_on: Some("2026-03-05".to_string()),
            signals: vec![MobileLessonReflectionSignal::WorkedWell],
            notes: None,
        })
        .await
        .expect("unlinked reflection");
    assert_eq!(unlinked.cohort_relation, MobileReflectionCohortRelation::Unlinked);

    // Validation errors surface as typed FFI errors.
    let empty = engine
        .create_lesson_reflection(CreateMobileLessonReflectionInput {
            lesson_id: lesson_id.clone(),
            class_id: None,
            taught_on: None,
            signals: vec![],
            notes: Some("   ".to_string()),
        })
        .await;
    assert!(matches!(empty, Err(CubbyFfiError::Validation { .. })));

    let recent = engine
        .get_lesson_recent_reflections(
            lesson_id.clone(),
            None,
            None,
            Some("2026-03-12".to_string()),
        )
        .await
        .expect("recent");
    assert_eq!(recent.total_reflection_count, 2);
    assert_eq!(recent.recent_reflections.len(), 2);
    assert_eq!(recent.recent_reflections[0].id, unlinked.id);
    assert_eq!(recent.recent_reflections[0].relative_age, "7 days ago");
    assert_eq!(recent.recent_reflections[1].relative_age, "10 days ago");

    let library = engine.get_library().await.expect("library");
    assert_eq!(library.lessons[0].reflection_count, 2);
    let detail = engine.get_lesson_detail(lesson_id.clone()).await.expect("detail");
    assert_eq!(detail.summary.reflection_count, 2);

    let by_class = engine
        .list_lesson_reflections(None, Some(class.id.clone()), None, None)
        .await
        .expect("by class");
    assert_eq!(by_class.len(), 1);

    let updated = engine
        .update_lesson_reflection(UpdateMobileLessonReflectionInput {
            id: linked.id.clone(),
            class_id: None,
            clear_class_id: true,
            taught_on: None,
            signals: None,
            notes: Some("Shorter circle, more movement".to_string()),
        })
        .await
        .expect("update");
    assert_eq!(updated.cohort_relation, MobileReflectionCohortRelation::Unlinked);
    assert_eq!(updated.signals.len(), 2, "omitted signals preserved");

    engine
        .delete_lesson_reflection(linked.id.clone())
        .await
        .expect("delete");
    assert!(engine.delete_lesson_reflection(linked.id).await.is_err());
    let library = engine.get_library().await.expect("library");
    assert_eq!(library.lessons[0].reflection_count, 1);
}

#[tokio::test]
async fn class_pulse_workspace_planning_insights_and_domain_toggle_round_trip() {
    let dir = TempDir::new().expect("temp dir");
    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("open engine");

    // No Class: no pulse, planning insights report a clear error.
    assert!(engine.get_class_pulse(None).await.expect("none").is_none());
    assert!(engine
        .get_planning_insights(MobilePlanningInsightsInput {
            class_id: None,
            mode: MobilePlanningInsightsMode::Delta,
            observation_window_days: None,
            reflection_window_days: None,
            include_excluded_domains: false,
        })
        .await
        .is_err());

    let class = engine
        .create_class(CreateMobileClassInput {
            name: "K2 Bears".to_string(),
            academic_year: None,
            coverage_radar_target: None,
            initial_student_names: vec![],
        })
        .await
        .expect("class");
    let theme_id = {
        let vault = Vault::open(dir.path()).expect("vault");
        vault
            .create_theme(CreateThemeInput {
                name: "Insects".to_string(),
                icon: "bug".to_string(),
                color: "emerald".to_string(),
            })
            .expect("theme")
            .id
    };

    let notes = engine
        .get_class_notes(None, None)
        .await
        .expect("class notes");
    assert!(notes.class_pulse.is_none());
    let self_help = notes
        .domains
        .iter()
        .find(|d| d.id == SELF_HELP_DOMAIN_ID)
        .expect("Self-Help domain");
    assert!(!self_help.include_in_planning);
    assert!(notes
        .domains
        .iter()
        .filter(|d| d.id != SELF_HELP_DOMAIN_ID)
        .all(|d| d.include_in_planning));

    // Teacher pins the Theme (no body): pulse exists, not teacher_edited, not stale.
    let mut pin = pulse_input(&class.id, "", MobileClassPulseEditSource::Teacher);
    pin.body_markdown = None;
    pin.current_theme_id = Some(theme_id.clone());
    pin.theme_focus_note = Some("Week 3 of 8".to_string());
    let pinned = engine.upsert_class_pulse(pin).await.expect("pin");
    assert_eq!(pinned.active_theme.as_ref().map(|t| t.name.as_str()), Some("Insects"));
    assert!(!pinned.teacher_edited);

    // AI refresh preserves the pinned Theme; ClassNotesView carries the pulse.
    let refreshed = engine
        .upsert_class_pulse(pulse_input(
            &class.id,
            "- Loves bugs\n- 10-minute sweet spot",
            MobileClassPulseEditSource::AiRefresh,
        ))
        .await
        .expect("ai refresh");
    assert_eq!(refreshed.current_theme_id.as_deref(), Some(theme_id.as_str()));
    assert_eq!(refreshed.theme_focus_note.as_deref(), Some("Week 3 of 8"));
    assert_eq!(refreshed.age_days, 0);
    assert!(!refreshed.is_stale);
    let notes = engine
        .get_class_notes(Some(class.id.clone()), None)
        .await
        .expect("class notes");
    assert_eq!(
        notes.class_pulse.as_ref().map(|p| p.body_markdown.as_str()),
        Some("- Loves bugs\n- 10-minute sweet spot")
    );
    let fetched = engine
        .get_class_pulse(None)
        .await
        .expect("fetch")
        .expect("pulse present");
    assert_eq!(fetched.class_id, class.id);

    // Teacher edit then guarded AI overwrite.
    let edited = engine
        .upsert_class_pulse(pulse_input(
            &class.id,
            "- Teacher wording",
            MobileClassPulseEditSource::Teacher,
        ))
        .await
        .expect("teacher edit");
    assert!(edited.teacher_edited);
    let refused = engine
        .upsert_class_pulse(pulse_input(
            &class.id,
            "- AI rewrite",
            MobileClassPulseEditSource::AiRefresh,
        ))
        .await;
    assert!(matches!(refused, Err(CubbyFfiError::Validation { .. })));
    let mut confirmed = pulse_input(&class.id, "- AI rewrite", MobileClassPulseEditSource::AiRefresh);
    confirmed.overwrite_teacher_edited = true;
    let overwritten = engine.upsert_class_pulse(confirmed).await.expect("confirmed");
    assert!(!overwritten.teacher_edited);
    assert_eq!(overwritten.body_markdown, "- AI rewrite");

    // Planning insights.
    let insights = engine
        .get_planning_insights(MobilePlanningInsightsInput {
            class_id: None,
            mode: MobilePlanningInsightsMode::Refresh,
            observation_window_days: None,
            reflection_window_days: None,
            include_excluded_domains: false,
        })
        .await
        .expect("insights");
    assert_eq!(insights.class_name, "K2 Bears");
    assert_eq!(insights.mode, MobilePlanningInsightsMode::Refresh);
    assert_eq!(
        insights
            .class_pulse
            .as_ref()
            .and_then(|p| p.active_theme.as_ref())
            .map(|t| t.name.as_str()),
        Some("Insects")
    );
    assert_eq!(insights.observation_window_days, 21);
    assert_eq!(insights.reflection_window_days, 30);

    // Domain toggle round trips through ClassNotesView.
    let toggled = engine
        .set_learning_domain_include_in_planning(SELF_HELP_DOMAIN_ID.to_string(), true)
        .await
        .expect("toggle");
    assert!(toggled.include_in_planning);
    let notes = engine.get_class_notes(None, None).await.expect("notes");
    assert!(notes
        .domains
        .iter()
        .find(|d| d.id == SELF_HELP_DOMAIN_ID)
        .unwrap()
        .include_in_planning);

    // The embedded MCP surface exposes the same tools, including the confirmation-gated delete.
    let tools = engine.mcp_list_tools_json().await.expect("tools");
    for name in [
        "get_planning_insights",
        "list_lesson_reflections",
        "add_lesson_reflection",
        "update_lesson_reflection",
        "delete_lesson_reflection",
        "update_class_teaching_pulse",
    ] {
        assert!(tools.contains(name), "mobile MCP must expose {name}");
    }
    assert!(engine.mcp_instructions().contains("soft hints"));
}
