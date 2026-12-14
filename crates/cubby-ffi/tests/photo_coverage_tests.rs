use std::fs;

use cubby_core::vault::{
    AddPhotoFaceReferenceInput, NormalizedFaceBox, Vault,
};
use cubby_ffi::{
    open_or_create_mobile_engine, CreateMobileClassInput, CreateMobilePhotoActivityInput,
    CreateMobileSemesterInput, CubbyFfiError, ImportMobileClassroomPhotoBytesInput,
    ImportMobileClassroomPhotoInput, MobileActivityCategory, MobilePhotoReportStatus,
    MobilePhotoTagSource, MobileSelectPhotoForReportOutcome, UpdateMobilePhotoActivityInput,
};
use tempfile::TempDir;

#[tokio::test]
async fn class_photos_active_semester_resolution_activity_crud_and_set_as_cover() {
    let dir = TempDir::new().expect("temp dir");
    let src_dir = TempDir::new().expect("src dir");
    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("open engine");

    // 1. Fresh Vault: 0 classes, 0 semesters, smart default semester name for 2026-10-15 -> "2026–27 Fall"
    let empty_view = engine
        .get_class_photos(None, None, Some("2026-10-15".to_string()))
        .await
        .expect("empty class photos");
    assert!(empty_view.selected_class.is_none());
    assert!(empty_view.semesters.is_empty());
    assert!(empty_view.selected_semester.is_none());
    assert_eq!(empty_view.suggested_semester_name, "2026–27 Fall");
    assert_eq!(empty_view.unassigned_count, 0);

    // Smart default for Spring date
    let spring_view = engine
        .get_class_photos(None, None, Some("2026-04-20".to_string()))
        .await
        .expect("spring suggestion");
    assert_eq!(spring_view.suggested_semester_name, "2025–26 Spring");

    // 2. Create class + two semesters, verify silent active-semester resolution by date
    let cls = engine
        .create_class(CreateMobileClassInput {
            name: "K2 Bears".to_string(),
            academic_year: Some("2026-2027".to_string()),
            coverage_radar_target: Some(3),
            initial_student_names: vec!["Maya Chen".to_string(), "Leo Park".to_string()],
        })
        .await
        .expect("create class");

    let fall = engine
        .create_semester(CreateMobileSemesterInput {
            name: "2026–27 Fall".to_string(),
            start_date: Some("2026-09-01".to_string()),
            end_date: Some("2027-01-20".to_string()),
        })
        .await
        .expect("create fall");
    let spring = engine
        .create_semester(CreateMobileSemesterInput {
            name: "2026–27 Spring".to_string(),
            start_date: Some("2027-02-01".to_string()),
            end_date: Some("2027-06-30".to_string()),
        })
        .await
        .expect("create spring");

    let fall_date_view = engine
        .get_class_photos(Some(cls.id.clone()), None, Some("2026-10-15".to_string()))
        .await
        .expect("fall auto-select");
    assert_eq!(fall_date_view.semesters.len(), 2);
    assert_eq!(
        fall_date_view.selected_semester.as_ref().map(|s| s.id.as_str()),
        Some(fall.id.as_str())
    );

    let spring_date_view = engine
        .get_class_photos(Some(cls.id.clone()), None, Some("2027-03-10".to_string()))
        .await
        .expect("spring auto-select");
    assert_eq!(
        spring_date_view.selected_semester.as_ref().map(|s| s.id.as_str()),
        Some(spring.id.as_str())
    );

    // 3. Create Photo Activity, edit name/date/category, set cover from photo & from bytes, clear cover
    let activity = engine
        .create_photo_activity(CreateMobilePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: fall.id.clone(),
            name: "Leaf Rubbings".to_string(),
            activity_date: "2026-10-15".to_string(),
            description: None,
            category: Some(MobileActivityCategory::Art),
        })
        .await
        .expect("create activity");
    assert_eq!(activity.rostered_count, 2);
    assert_eq!(activity.photographed_count, 0);
    assert_eq!(activity.missing_count, 2);
    assert!(activity.cover_local_path.is_none());

    let updated = engine
        .update_photo_activity(UpdateMobilePhotoActivityInput {
            id: activity.id.clone(),
            name: Some("Autumn Leaf Rubbings".to_string()),
            activity_date: Some("2026-10-16".to_string()),
            category: Some(MobileActivityCategory::Ib),
            clear_category: false,
        })
        .await
        .expect("update activity");
    assert_eq!(updated.name, "Autumn Leaf Rubbings");
    assert_eq!(updated.activity_date, "2026-10-16");
    assert_eq!(updated.category, Some(MobileActivityCategory::Ib));

    // Import a photo from file and set it as cover
    let photo_src = src_dir.path().join("leaf_01.jpg");
    fs::write(&photo_src, b"fake-jpeg-bytes-leaf-01").expect("write photo");
    let imported = engine
        .import_classroom_photos_from_files(
            Some(activity.id.clone()),
            vec![ImportMobileClassroomPhotoInput {
                source_path: photo_src.to_string_lossy().into_owned(),
                captured_at: Some("2026-10-16T09:30:00Z".to_string()),
            }],
        )
        .await
        .expect("import photo");
    assert_eq!(imported.len(), 1);
    assert!(!imported[0].is_missing);

    let covered = engine
        .set_photo_activity_cover_from_photo(activity.id.clone(), imported[0].id.clone())
        .await
        .expect("set cover from photo");
    let cover_path = covered.cover_local_path.expect("cover path");
    assert!(cover_path.contains("classroom_photos/covers/"));
    assert!(std::path::Path::new(&cover_path).is_file());

    // Replace cover from bytes (e.g. PhotosPicker)
    let replaced = engine
        .set_photo_activity_cover_from_bytes(
            activity.id.clone(),
            "custom_cover.jpg".to_string(),
            b"custom-cover-bytes".to_vec(),
        )
        .await
        .expect("set cover from bytes");
    let replaced_path = replaced.cover_local_path.expect("replaced cover path");
    assert_ne!(replaced_path, cover_path);
    assert!(std::path::Path::new(&replaced_path).is_file());

    let cleared = engine
        .clear_photo_activity_cover(activity.id.clone())
        .await
        .expect("clear cover");
    assert!(cleared.cover_local_path.is_none());
}

#[tokio::test]
async fn unassigned_filing_manual_coverage_upward_sync_tags_report_star_and_student_summary() {
    let dir = TempDir::new().expect("temp dir");
    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("open engine");

    let cls = engine
        .create_class(CreateMobileClassInput {
            name: "K2 Owls".to_string(),
            academic_year: None,
            coverage_radar_target: Some(3),
            initial_student_names: vec!["Maya Chen".to_string(), "Leo Park".to_string()],
        })
        .await
        .expect("create class");
    let fall = engine
        .create_semester(CreateMobileSemesterInput {
            name: "2026–27 Fall".to_string(),
            start_date: Some("2026-09-01".to_string()),
            end_date: Some("2027-01-20".to_string()),
        })
        .await
        .expect("create semester");

    let art_act = engine
        .create_photo_activity(CreateMobilePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: fall.id.clone(),
            name: "Clay Bowls".to_string(),
            activity_date: "2026-10-10".to_string(),
            description: None,
            category: Some(MobileActivityCategory::Art),
        })
        .await
        .expect("create art activity");

    let eng_act = engine
        .create_photo_activity(CreateMobilePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: fall.id.clone(),
            name: "Story Circle".to_string(),
            activity_date: "2026-10-12".to_string(),
            description: None,
            category: Some(MobileActivityCategory::English),
        })
        .await
        .expect("create eng activity");

    // 1. Import 4 photos to Unassigned, verify Unassigned list, delete 1, move 3 into Art activity
    let unassigned = engine
        .import_classroom_photos_from_bytes(
            None,
            vec![
                ImportMobileClassroomPhotoBytesInput {
                    filename: "p1.jpg".to_string(),
                    bytes: b"photo-1".to_vec(),
                    captured_at: None,
                },
                ImportMobileClassroomPhotoBytesInput {
                    filename: "p2.jpg".to_string(),
                    bytes: b"photo-2".to_vec(),
                    captured_at: None,
                },
                ImportMobileClassroomPhotoBytesInput {
                    filename: "p3.jpg".to_string(),
                    bytes: b"photo-3".to_vec(),
                    captured_at: None,
                },
                ImportMobileClassroomPhotoBytesInput {
                    filename: "p4.jpg".to_string(),
                    bytes: b"photo-4".to_vec(),
                    captured_at: None,
                },
                ImportMobileClassroomPhotoBytesInput {
                    filename: "trash_me.jpg".to_string(),
                    bytes: b"photo-trash".to_vec(),
                    captured_at: None,
                },
            ],
        )
        .await
        .expect("import unassigned");
    assert_eq!(unassigned.len(), 5);
    assert_eq!(
        engine.get_unassigned_classroom_photos().await.expect("list unassigned").len(),
        5
    );

    let deleted_count = engine
        .delete_classroom_photos(vec![unassigned[4].id.clone()])
        .await
        .expect("delete photo");
    assert_eq!(deleted_count, 1);

    let moved = engine
        .move_classroom_photos(
            vec![
                unassigned[0].id.clone(),
                unassigned[1].id.clone(),
                unassigned[2].id.clone(),
                unassigned[3].id.clone(),
            ],
            Some(art_act.id.clone()),
        )
        .await
        .expect("move to art");
    assert_eq!(moved.moved_count, 4);
    assert!(engine.get_unassigned_classroom_photos().await.expect("empty unassigned").is_empty());

    // 2. Fetch detail, verify missing-first roster, manual tags do NOT bump photo_count, upward-only Sync count ↑
    let detail = engine
        .get_photo_activity_detail(art_act.id.clone())
        .await
        .expect("activity detail");
    assert_eq!(detail.photos.len(), 4);
    let maya = detail.roster.iter().find(|s| s.short_name == "Maya").unwrap().clone();
    let leo = detail.roster.iter().find(|s| s.short_name == "Leo").unwrap().clone();

    // Tag Maya in 2 photos, Leo in 1 photo (manual tags MUST NOT bump photo_count)
    let tagged_p1 = engine
        .set_classroom_photo_tag(unassigned[0].id.clone(), maya.student_id.clone(), true)
        .await
        .expect("tag maya p1");
    assert_eq!(tagged_p1.tags.len(), 1);
    assert_eq!(tagged_p1.tags[0].source, MobilePhotoTagSource::Manual);

    let _ = engine
        .set_classroom_photo_tag(unassigned[1].id.clone(), maya.student_id.clone(), true)
        .await
        .expect("tag maya p2");
    let _ = engine
        .set_classroom_photo_tag(unassigned[0].id.clone(), leo.student_id.clone(), true)
        .await
        .expect("tag leo p1");

    // Set Leo's manual count to 3 (higher than tagged count of 1)
    let after_manual = engine
        .set_activity_student_photo_count(art_act.id.clone(), leo.student_id.clone(), 3)
        .await
        .expect("set leo manual count");
    // Missing-first ordering puts Maya (0) before Leo (3)!
    assert_eq!(after_manual.roster[0].student_id, maya.student_id);
    assert_eq!(after_manual.roster[0].photo_count, 0);
    assert_eq!(after_manual.roster[0].tagged_photo_count, 2);
    assert_eq!(after_manual.roster[1].student_id, leo.student_id);
    assert_eq!(after_manual.roster[1].photo_count, 3);
    assert_eq!(after_manual.roster[1].tagged_photo_count, 1);

    // Upward-only Sync count ↑ raises Maya 0 -> 2 and leaves Leo at 3!
    let synced = engine
        .sync_activity_tag_counts(art_act.id.clone())
        .await
        .expect("sync tag counts");
    assert_eq!(synced.updated_student_count, 1);
    let maya_after = synced.detail.roster.iter().find(|s| s.student_id == maya.student_id).unwrap();
    let leo_after = synced.detail.roster.iter().find(|s| s.student_id == leo.student_id).unwrap();
    assert_eq!(maya_after.photo_count, 2);
    assert_eq!(leo_after.photo_count, 3);

    // Untag Maya from p2
    let untagged = engine
        .set_classroom_photo_tag(unassigned[1].id.clone(), maya.student_id.clone(), false)
        .await
        .expect("untag maya p2");
    assert!(untagged.tags.is_empty());

    // 3. Optional ★ Report selection toggle + 4th photo confirmation + Student Timeline photo summary
    for photo_id in [&unassigned[0].id, &unassigned[1].id, &unassigned[2].id] {
        let out = engine
            .select_photo_for_report(maya.student_id.clone(), photo_id.clone(), false)
            .await
            .expect("select report photo");
        assert!(matches!(out, MobileSelectPhotoForReportOutcome::Selected { .. }));
    }
    // 4th photo requires confirmation
    let fourth = engine
        .select_photo_for_report(maya.student_id.clone(), unassigned[3].id.clone(), false)
        .await
        .expect("4th needs confirm");
    assert!(matches!(
        fourth,
        MobileSelectPhotoForReportOutcome::NeedsFourthPhotoConfirmation { current_count: 3, .. }
    ));
    let fourth_confirmed = engine
        .select_photo_for_report(maya.student_id.clone(), unassigned[3].id.clone(), true)
        .await
        .expect("4th confirmed");
    assert!(matches!(
        fourth_confirmed,
        MobileSelectPhotoForReportOutcome::Selected { .. }
    ));

    // Deselect 4th photo
    let desel = engine
        .deselect_photo_for_report(maya.student_id.clone(), unassigned[3].id.clone())
        .await
        .expect("deselect 4th");
    assert!(desel.removed);

    // Seed face_consent + 1 reference for Maya via Vault to test read-only Student Detail enrolment status
    {
        let mut vault = Vault::open(dir.path()).expect("open vault");
        vault
            .set_student_face_consent(&maya.student_id, true)
            .expect("enable consent");
        vault
            .add_photo_face_reference(AddPhotoFaceReferenceInput {
                student_id: maya.student_id.clone(),
                photo_id: unassigned[0].id.clone(),
                face_box: NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
            })
            .expect("add ref");
    }
    engine.reload_vault().await.expect("reload vault");

    // Also bump Maya's count in English activity so English count = 1, Art count = 1, IB = 0
    let _ = engine
        .set_activity_student_photo_count(eng_act.id.clone(), maya.student_id.clone(), 1)
        .await
        .expect("set eng count");

    let maya_timeline = engine
        .get_student_timeline(maya.student_id.clone(), Some("2026-10-15".to_string()))
        .await
        .expect("maya timeline");
    assert!(maya_timeline.photo_summary.face_consent);
    assert_eq!(maya_timeline.photo_summary.face_reference_count, 1);
    assert_eq!(
        maya_timeline.photo_summary.semester_name.as_deref(),
        Some("2026–27 Fall")
    );
    assert_eq!(maya_timeline.photo_summary.english_photographed_count, 1);
    assert_eq!(maya_timeline.photo_summary.ib_photographed_count, 0);
    assert_eq!(maya_timeline.photo_summary.art_photographed_count, 1);
    assert_eq!(maya_timeline.photo_summary.art_report_selected_count, 3);
    assert_eq!(
        maya_timeline.photo_summary.report_status,
        Some(MobilePhotoReportStatus::NotReady)
    );

    let leo_timeline = engine
        .get_student_timeline(leo.student_id.clone(), Some("2026-10-15".to_string()))
        .await
        .expect("leo timeline");
    assert!(!leo_timeline.photo_summary.face_consent);
    assert_eq!(leo_timeline.photo_summary.face_reference_count, 0);
    assert_eq!(leo_timeline.photo_summary.art_photographed_count, 1);

    // Ensure non-existent activity returns NotFound error
    let err = engine
        .get_photo_activity_detail("missing-act".to_string())
        .await
        .unwrap_err();
    assert!(matches!(err, CubbyFfiError::NotFound { .. }));
}
