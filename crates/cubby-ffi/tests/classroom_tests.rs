use cubby_core::vault::{
    CreateClassInput, CreateMonthlyReportInput, CreateObservationInput, CreateStudentInput,
    MonthlyReportStatus, Vault,
};
use cubby_ffi::{
    apply_quick_capture_completion, format_quick_capture_token, open_or_create_mobile_engine,
    resolve_ambiguous_mention_in_text, CaptureMobileQuickNoteInput, CreateMobileClassInput,
    CubbyFfiError, MobileAutocompleteTriggerKind, MobileMonthlyReportStatus,
    MobileQuickCaptureOutcome, PromoteMobileUnsortedNoteInput, UpdateMobileObservationInput,
};
use tempfile::TempDir;

#[tokio::test]
async fn class_notes_resolves_active_class_silently_and_orders_coverage_radar_by_open_window() {
    let dir = TempDir::new().expect("temp dir");
    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("open engine");

    // 1. Fresh unpaired Vault with zero Classes
    let empty_view = engine
        .get_class_notes(None, Some("2026-04-20".to_string()))
        .await
        .expect("empty class notes");
    assert!(empty_view.active_classes.is_empty());
    assert!(empty_view.selected_class.is_none());
    assert!(empty_view.coverage_radar.is_empty());
    assert_eq!(empty_view.unsorted_count, 0);

    // 2. Minimal first-run Class creation with initial Students
    let created_class = engine
        .create_class(CreateMobileClassInput {
            name: "K2 Bears".to_string(),
            academic_year: Some("2025-2026".to_string()),
            coverage_radar_target: Some(2),
            initial_student_names: vec![
                "Maya Chen".to_string(),
                "Leo Park".to_string(),
                "Zoe Lin".to_string(),
            ],
        })
        .await
        .expect("create first class");
    assert_eq!(created_class.name, "K2 Bears");
    assert_eq!(created_class.active_student_count, 3);

    // Verify starter Report Sections were seeded & seed observations + a prior Monthly Report
    let (maya_id, leo_id, zoe_id) = {
        let mut vault = Vault::open(dir.path()).expect("open vault");
        let sections = vault
            .list_report_sections(&created_class.id)
            .expect("sections");
        assert!(!sections.is_empty());

        let students = vault
            .list_students(&created_class.id, false)
            .expect("students");
        let maya = students.iter().find(|s| s.full_name == "Maya Chen").unwrap().id.clone();
        let leo = students.iter().find(|s| s.full_name == "Leo Park").unwrap().id.clone();
        let zoe = students.iter().find(|s| s.full_name == "Zoe Lin").unwrap().id.clone();

        // Maya has a prior Monthly Report ending 2026-04-10, so her open window starts 2026-04-11.
        // An older observation on 2026-04-05 must NOT count in her open window; only 2026-04-12 counts (1/2 -> below target).
        vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: created_class.id.clone(),
                student_id: maya.clone(),
                period_start: "2026-03-11".to_string(),
                period_end: "2026-04-10".to_string(),
                period_label: Some("March".to_string()),
                status: Some(MonthlyReportStatus::Done),
                draft_text: Some("### Overview\nMaya had a wonderful March.".to_string()),
                teacher_edited: Some(true),
                used_observation_ids: vec![],
            })
            .expect("maya report");
        vault
            .create_observation(CreateObservationInput {
                class_id: created_class.id.clone(),
                raw_text: "Old note before Maya's last report.".to_string(),
                student_ids: vec![maya.clone()],
                observed_at: Some("2026-04-05T09:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("maya old obs");
        vault
            .create_observation(CreateObservationInput {
                class_id: created_class.id.clone(),
                raw_text: "Maya built a bridge with blocks.".to_string(),
                student_ids: vec![maya.clone()],
                observed_at: Some("2026-04-12T09:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("maya new obs");

        // Leo has 0 observations in the last 30 days (0/2 -> most under-target, must be first!)
        // Zoe has 2 observations in the last 30 days (2/2 -> on target, must be after under-target!)
        for day in ["2026-04-14T10:00:00Z", "2026-04-18T11:00:00Z"] {
            vault
                .create_observation(CreateObservationInput {
                    class_id: created_class.id.clone(),
                    raw_text: format!("Zoe read independently on {day}."),
                    student_ids: vec![zoe.clone()],
                    observed_at: Some(day.to_string()),
                    ..Default::default()
                })
                .expect("zoe obs");
        }

        // Also seed a second archived class (must NOT appear in active_classes)
        let archived = vault
            .create_class(CreateClassInput {
                name: "Old 2024 Class".to_string(),
                academic_year: Some("2024".to_string()),
                coverage_radar_target: Some(3),
            })
            .expect("archived class");
        vault
            .set_class_archived(&archived.id, true)
            .expect("archive");

        (maya, leo, zoe)
    };

    // Reload engine & verify silent resolution and Coverage Radar ordering
    let view = engine
        .get_class_notes(None, Some("2026-04-20".to_string()))
        .await
        .expect("class notes view");
    assert_eq!(view.active_classes.len(), 1);
    assert_eq!(view.selected_class.as_ref().unwrap().id, created_class.id);

    // Ordering: Leo (0/2, below), Maya (1/2, below, window start 2026-04-11), Zoe (2/2, on target)
    assert_eq!(view.coverage_radar.len(), 3);
    assert_eq!(view.coverage_radar[0].student_id, leo_id);
    assert_eq!(view.coverage_radar[0].observation_count, 0);
    assert!(view.coverage_radar[0].below_target);

    assert_eq!(view.coverage_radar[1].student_id, maya_id);
    assert_eq!(view.coverage_radar[1].observation_count, 1);
    assert!(view.coverage_radar[1].below_target);
    assert_eq!(view.coverage_radar[1].window_start_date, "2026-04-11");

    assert_eq!(view.coverage_radar[2].student_id, zoe_id);
    assert_eq!(view.coverage_radar[2].observation_count, 2);
    assert!(!view.coverage_radar[2].below_target);
}

#[tokio::test]
async fn quick_capture_parser_autocomplete_disambiguation_and_unsorted_triage_round_trip() {
    let dir = TempDir::new().expect("temp dir");
    let (class_id, maya_id, mason_id, social_domain_id) = {
        let mut vault = Vault::create(dir.path()).expect("create vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K1 Sunbeams".to_string(),
                academic_year: None,
                coverage_radar_target: Some(3),
            })
            .expect("class");
        let maya = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Maya Chen".to_string(),
                short_name: "Maya".to_string(),
                aliases: vec!["小美".to_string()],
                pronouns: Some("she/her".to_string()),
                avatar_color: Some("rose".to_string()),
                face_consent: Some(true),
            })
            .expect("maya");
        let mason = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mason Lee".to_string(),
                short_name: "Mason".to_string(),
                aliases: vec![],
                pronouns: Some("he/him".to_string()),
                avatar_color: Some("sky".to_string()),
                face_consent: Some(false),
            })
            .expect("mason");
        let social = vault
            .list_learning_domains()
            .expect("domains")
            .into_iter()
            .find(|d| d.name.eq_ignore_ascii_case("Social"))
            .expect("seeded Social domain");
        (class.id, maya.id, mason.id, social.id)
    };

    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("engine");

    // 1. Autocomplete trigger & completion via pure-Rust helpers
    let ac_state = engine
        .get_quick_capture_autocomplete(class_id.clone(), "@Ma".to_string(), 3)
        .await
        .expect("autocomplete");
    let trigger = ac_state.trigger.expect("student trigger");
    assert_eq!(trigger.kind, MobileAutocompleteTriggerKind::Student);
    assert_eq!(ac_state.suggestions.len(), 2);

    let inserted = apply_quick_capture_completion(
        "@Ma".to_string(),
        trigger,
        "Maya".to_string(),
    );
    assert_eq!(inserted.text, "@Maya ");
    assert_eq!(
        format_quick_capture_token(MobileAutocompleteTriggerKind::Domain, "Fine Motor".to_string()),
        "#\"Fine Motor\""
    );

    // 2. Ambiguous `@Ma` parse blocks direct capture (no silent misattribution!)
    let ambiguous_parse = engine
        .parse_quick_capture(
            class_id.clone(),
            "@Ma shared crayons #Social".to_string(),
        )
        .await
        .expect("parse");
    assert_eq!(ambiguous_parse.ambiguous_mentions.len(), 1);
    assert_eq!(ambiguous_parse.ambiguous_mentions[0].candidates.len(), 2);

    let blocked = engine
        .capture_quick_note(CaptureMobileQuickNoteInput {
            class_id: class_id.clone(),
            raw_text: "@Ma shared crayons #Social".to_string(),
            force_unsorted: false,
            is_quote: false,
            is_milestone: false,
            starred: false,
            context_text: None,
            observed_at: Some("2026-04-20T09:15:00Z".to_string()),
        })
        .await;
    assert!(matches!(blocked, Err(CubbyFfiError::Validation { .. })));

    // 3. Resolve ambiguity inline and capture cleanly as Observation
    let resolved_text = resolve_ambiguous_mention_in_text(
        "@Ma shared crayons #Social".to_string(),
        ambiguous_parse.ambiguous_mentions[0].raw_token.clone(),
        "Maya".to_string(),
    );
    assert_eq!(resolved_text, "@Maya shared crayons #Social");

    let outcome = engine
        .capture_quick_note(CaptureMobileQuickNoteInput {
            class_id: class_id.clone(),
            raw_text: resolved_text,
            force_unsorted: false,
            is_quote: true,
            is_milestone: false,
            starred: true,
            context_text: Some("Art table".to_string()),
            observed_at: Some("2026-04-20T09:15:00Z".to_string()),
        })
        .await
        .expect("clean observation capture");
    let obs = match outcome {
        MobileQuickCaptureOutcome::CreatedObservation { observation, .. } => observation,
        other => panic!("expected CreatedObservation, got {other:?}"),
    };
    assert_eq!(obs.raw_text, "shared crayons");
    assert_eq!(obs.student_ids, vec![maya_id.clone()]);
    assert_eq!(obs.domain_ids, vec![social_domain_id.clone()]);
    assert!(obs.is_quote);
    assert!(obs.starred);

    // 4. Edit & delete observation
    let updated = engine
        .update_observation(UpdateMobileObservationInput {
            id: obs.id.clone(),
            raw_text: Some("Shared crayons generously with Mason".to_string()),
            student_ids: Some(vec![maya_id.clone(), mason_id.clone()]),
            domain_ids: None,
            is_quote: Some(false),
            is_milestone: Some(true),
            starred: None,
            context_text: None,
            clear_context_text: false,
            observed_at: None,
        })
        .await
        .expect("update obs");
    assert_eq!(updated.raw_text, "Shared crayons generously with Mason");
    assert!(updated.is_milestone);
    assert!(!updated.is_quote);
    assert_eq!(updated.student_ids.len(), 2);

    // 5. 1-tap Unsorted mode brain-dump, then Promote atomically and Dismiss another
    let unsorted_1 = engine
        .capture_quick_note(CaptureMobileQuickNoteInput {
            class_id: class_id.clone(),
            raw_text: "Voice dump: Mason counted to 20 during snack".to_string(),
            force_unsorted: true,
            is_quote: false,
            is_milestone: false,
            starred: false,
            context_text: None,
            observed_at: Some("2026-04-20T10:30:00Z".to_string()),
        })
        .await
        .expect("unsorted 1");
    let note_1_id = match unsorted_1 {
        MobileQuickCaptureOutcome::CreatedUnsortedNote { unsorted_note, .. } => unsorted_note.id,
        other => panic!("expected CreatedUnsortedNote, got {other:?}"),
    };

    let unsorted_2 = engine
        .capture_quick_note(CaptureMobileQuickNoteInput {
            class_id: class_id.clone(),
            raw_text: "Scratch reminder to check blocks".to_string(),
            force_unsorted: true,
            is_quote: false,
            is_milestone: false,
            starred: false,
            context_text: None,
            observed_at: Some("2026-04-20T10:35:00Z".to_string()),
        })
        .await
        .expect("unsorted 2");
    let note_2_id = match unsorted_2 {
        MobileQuickCaptureOutcome::CreatedUnsortedNote { unsorted_note, .. } => unsorted_note.id,
        other => panic!("expected CreatedUnsortedNote, got {other:?}"),
    };

    let promoted = engine
        .promote_unsorted_note(PromoteMobileUnsortedNoteInput {
            note_id: note_1_id,
            raw_text: "Counted to 20 independently during snack.".to_string(),
            student_ids: vec![mason_id.clone()],
            domain_ids: vec![social_domain_id],
            is_quote: false,
            is_milestone: true,
            starred: false,
            context_text: Some("Snack".to_string()),
            observed_at: None,
        })
        .await
        .expect("promote");
    assert_eq!(promoted.student_ids, vec![mason_id.clone()]);

    engine
        .dismiss_unsorted_note(note_2_id)
        .await
        .expect("dismiss");

    let after_triage = engine
        .get_class_notes(Some(class_id), Some("2026-04-20".to_string()))
        .await
        .expect("after triage");
    assert_eq!(after_triage.unsorted_count, 0);

    engine
        .delete_observation(obs.id)
        .await
        .expect("delete obs");
}

#[tokio::test]
async fn student_timeline_exposes_local_avatar_and_read_only_monthly_reports() {
    let dir = TempDir::new().expect("temp dir");
    let (student_id, report_id) = {
        let mut vault = Vault::create(dir.path()).expect("vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Owls".to_string(),
                academic_year: None,
                coverage_radar_target: Some(3),
            })
            .expect("class");
        let student = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Hana Sato".to_string(),
                short_name: "Hana".to_string(),
                aliases: vec![],
                pronouns: Some("she/her".to_string()),
                avatar_color: Some("teal".to_string()),
                face_consent: Some(true),
            })
            .expect("student");
        vault
            .set_student_avatar_from_bytes(&student.id, "hana.png", b"\x89PNG\r\n\x1a\nfake-png")
            .expect("avatar");
        vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "\"Look, a rainbow!\"".to_string(),
                student_ids: vec![student.id.clone()],
                is_quote: true,
                observed_at: Some("2026-04-19T14:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("quote obs");
        let report = vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id,
                student_id: student.id.clone(),
                period_start: "2026-03-01".to_string(),
                period_end: "2026-03-31".to_string(),
                period_label: Some("March 2026".to_string()),
                status: Some(MonthlyReportStatus::Done),
                draft_text: Some("### Overview\nHana blossomed this month.".to_string()),
                teacher_edited: Some(true),
                used_observation_ids: vec![],
            })
            .expect("report");
        (student.id, report.id)
    };

    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("engine");
    let timeline = engine
        .get_student_timeline(student_id.clone(), Some("2026-04-20".to_string()))
        .await
        .expect("timeline");

    assert_eq!(timeline.student.id, student_id);
    assert_eq!(timeline.student.short_name, "Hana");
    let avatar_path = timeline
        .student
        .avatar_local_path
        .expect("synced local avatar path");
    assert!(std::path::Path::new(&avatar_path).is_file());
    assert_eq!(timeline.observations.len(), 1);
    assert!(timeline.observations[0].is_quote);
    assert_eq!(timeline.monthly_reports.len(), 1);
    assert_eq!(timeline.monthly_reports[0].id, report_id);
    assert_eq!(
        timeline.monthly_reports[0].status,
        MobileMonthlyReportStatus::Done
    );
    assert!(timeline.monthly_reports[0]
        .draft_text
        .contains("Hana blossomed"));
}

#[tokio::test]
async fn review_fixes_symlink_avatar_alias_disambiguation_and_direct_by_id_lookups() {
    let dir = TempDir::new().expect("temp dir");
    let (class_b_id, obs_b_id, note_b_id, leo_a_id, symlink_student_id) = {
        let mut vault = Vault::create(dir.path()).expect("create vault");
        let class_a = vault
            .create_class_with_starter_sections(CreateClassInput {
                name: "K1 Cubs".to_string(),
                academic_year: Some("2025-2026".to_string()),
                coverage_radar_target: Some(3),
            })
            .expect("class_a");
        let class_b = vault
            .create_class_with_starter_sections(CreateClassInput {
                name: "K2 Bears".to_string(),
                academic_year: Some("2025-2026".to_string()),
                coverage_radar_target: Some(3),
            })
            .expect("class_b");
        let leo_a = vault
            .create_student(CreateStudentInput {
                class_id: class_b.id.clone(),
                full_name: "Leo Anderson".to_string(),
                short_name: "Leo".to_string(),
                ..Default::default()
            })
            .expect("leo_a");
        let _leo_b = vault
            .create_student(CreateStudentInput {
                class_id: class_b.id.clone(),
                full_name: "Leonard Brooks".to_string(),
                short_name: "Lenny".to_string(),
                aliases: vec!["Leo".to_string()],
                ..Default::default()
            })
            .expect("leo_b");

        // Finding 3: symlink avatar inside classroom_photos/avatars/ must be rejected
        let secret = dir.path().join("outside-secret.png");
        std::fs::write(&secret, b"\x89PNG\r\n\x1a\nsecret").expect("write secret");
        let symlink_student = vault
            .create_student(CreateStudentInput {
                class_id: class_a.id.clone(),
                full_name: "Symlink Test".to_string(),
                short_name: "Sym".to_string(),
                ..Default::default()
            })
            .expect("symlink student");
        let updated_symlink_student = vault
            .set_student_avatar_from_bytes(
                &symlink_student.id,
                "sym.png",
                b"\x89PNG\r\n\x1a\nlegit",
            )
            .expect("set legit avatar");
        let managed_avatar_rel = updated_symlink_student
            .avatar_relative_path
            .expect("avatar rel path");
        let managed_avatar_abs = dir.path().join(&managed_avatar_rel);
        std::fs::remove_file(&managed_avatar_abs).expect("remove real avatar");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, &managed_avatar_abs).expect("replace with symlink");

        let obs_b = vault
            .create_observation(CreateObservationInput {
                class_id: class_b.id.clone(),
                raw_text: "Second-class observation".to_string(),
                student_ids: vec![leo_a.id.clone()],
                ..Default::default()
            })
            .expect("obs_b");
        let note_b = vault
            .create_unsorted_note(cubby_core::vault::CreateUnsortedNoteInput {
                class_id: class_b.id.clone(),
                raw_text: "Second-class unsorted note".to_string(),
                source: cubby_core::vault::UnsortedNoteSource::QuickCapture,
                captured_at: None,
            })
            .expect("note_b");
        (class_b.id, obs_b.id, note_b.id, leo_a.id, symlink_student.id)
    };

    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("engine");

    // Finding 3: symlink avatar path is never exposed
    let timeline = engine
        .get_student_timeline(symlink_student_id, None)
        .await
        .expect("timeline");
    assert_eq!(timeline.student.avatar_local_path, None);

    // Finding 6: resolve_ambiguous_mention_in_text does not corrupt longer mention prefixes
    let safe_replaced = resolve_ambiguous_mention_in_text(
        "@LeoM helped @Leo clean up".to_string(),
        "@Leo".to_string(),
        "Leo Anderson".to_string(),
    );
    assert_eq!(safe_replaced, "@LeoM helped @\"Leo Anderson\" clean up");

    // Finding 6 + S4: parse_quick_capture provides alias-aware resolved_text
    let parsed = engine
        .parse_quick_capture(class_b_id.clone(), "@Leo shared blocks".to_string())
        .await
        .expect("parse");
    assert_eq!(parsed.ambiguous_mentions.len(), 1);
    let cand = parsed.ambiguous_mentions[0]
        .candidates
        .iter()
        .find(|c| c.student_id == leo_a_id)
        .expect("leo_a candidate");
    assert_eq!(cand.resolved_text, "@\"Leo Anderson\" shared blocks");

    // Finding 33: direct by-ID lookup resolves non-first active Class items & returns None for unknown
    let fetched_obs = engine
        .get_observation(obs_b_id)
        .await
        .expect("get_observation")
        .expect("some observation");
    assert_eq!(fetched_obs.raw_text, "Second-class observation");
    assert_eq!(fetched_obs.student_names, vec!["Leo".to_string()]);
    assert_eq!(
        engine.get_observation("missing-id".to_string()).await.expect("none"),
        None
    );

    let fetched_note = engine
        .get_unsorted_note(note_b_id)
        .await
        .expect("get_unsorted_note")
        .expect("some unsorted note");
    assert_eq!(fetched_note.raw_text, "Second-class unsorted note");
    assert_eq!(
        engine.get_unsorted_note("missing-id".to_string()).await.expect("none"),
        None
    );
}
