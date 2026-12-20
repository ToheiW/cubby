use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::*;
use crate::face_inference::{
    EnrolmentInferenceResult, FaceInferenceError, FaceInferencePort, FakeFaceInferencePort,
    InferredFace, PhotoInferenceResult, UnreadableImageCode, COREML_FACE_MODEL_ID,
};
use crate::face_matcher::{
    l2_normalize, EnrolmentRejectionReason, GalleryAdmission, EMBEDDING_DIM, GALLERY_CAP,
};
use crate::vault::trash::FakeTrashAdapter;
use crate::vault::{
    ActivityCategory, AddFaceDismissalInput, AddPhotoFaceReferenceInput, CreateClassInput,
    CreatePhotoActivityInput, CreateSemesterInput, CreateStudentInput, FaceCache,
    ImportClassroomPhotoInput, LocalFaceJobStatus, NormalizedFaceBox, PhotoFaceState,
    PhotoTagSource, UpsertLocalFaceJobInput, Vault,
};

fn basis_embedding(axis: usize) -> Vec<f32> {
    let mut v = vec![0.0_f32; EMBEDDING_DIM];
    v[axis % EMBEDDING_DIM] = 1.0;
    v
}

fn blended_embedding(axis_a: usize, w_a: f32, axis_b: usize, w_b: f32) -> Vec<f32> {
    let mut v = vec![0.0_f32; EMBEDDING_DIM];
    v[axis_a % EMBEDDING_DIM] += w_a;
    v[axis_b % EMBEDDING_DIM] += w_b;
    l2_normalize(&v).expect("normalize blended")
}

fn make_face(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pixel_width: f32,
    score: f32,
    sharpness: f32,
    frontal: bool,
    embedding: Vec<f32>,
) -> InferredFace {
    InferredFace {
        face_box: NormalizedFaceBox { x, y, w, h },
        pixel_width,
        pixel_height: pixel_width,
        score,
        sharpness,
        frontal,
        landmarks: [
            [0.35, 0.45],
            [0.65, 0.45],
            [0.50, 0.60],
            [0.40, 0.78],
            [0.60, 0.78],
        ],
        embedding,
    }
}

struct TestFixture {
    _dir: TempDir,
    vault: Vault,
    cache: Arc<Mutex<FaceCache>>,
    trash: Arc<FakeTrashAdapter>,
    inference: Arc<FakeFaceInferencePort>,
    src_dir: PathBuf,
    maya_id: String,
    leo_id: String,
    activity_id: String,
}

fn setup_fixture() -> TestFixture {
    let dir = TempDir::new().expect("temp dir");
    let vault_root = dir.path().join("Vault");
    let cache_db = dir.path().join("LocalCache").join("face_cache.db");
    let src_dir = dir.path().join("Sources");
    fs::create_dir_all(&src_dir).expect("mkdir src");

    let trash = Arc::new(FakeTrashAdapter::new());
    let mut vault = Vault::create(&vault_root)
        .expect("create vault")
        .with_trash_adapter(Arc::clone(&trash) as Arc<dyn crate::vault::trash::TrashAdapter>);
    let cache = Arc::new(Mutex::new(
        FaceCache::open_for_vault(&cache_db, &vault).expect("open face cache"),
    ));
    vault
        .set_face_cache(Some(Arc::clone(&cache)))
        .expect("attach face cache");

    let cls = vault
        .create_class(CreateClassInput {
            name: "K2 Bears".to_string(),
            ..Default::default()
        })
        .expect("class");
    let sem = vault
        .create_semester(CreateSemesterInput {
            name: "2026-27 Fall".to_string(),
            ..Default::default()
        })
        .expect("sem");
    let maya = vault
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Maya Chen".to_string(),
            short_name: "Maya".to_string(),
            ..Default::default()
        })
        .expect("maya");
    let leo = vault
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Leo Park".to_string(),
            short_name: "Leo".to_string(),
            ..Default::default()
        })
        .expect("leo");
    let _zoe = vault
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Zoe Lin".to_string(),
            short_name: "Zoe".to_string(),
            ..Default::default()
        })
        .expect("zoe");
    let act = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem.id.clone(),
            name: "Leaf Rubbings".to_string(),
            activity_date: "2026-10-12".to_string(),
            category: Some(ActivityCategory::Art),
            ..Default::default()
        })
        .expect("activity");

    TestFixture {
        _dir: dir,
        vault,
        cache,
        trash,
        inference: Arc::new(FakeFaceInferencePort::new()),
        src_dir,
        maya_id: maya.id,
        leo_id: leo.id,
        activity_id: act.id,
    }
}

fn write_fixture_image(dir: &Path, name: &str, contents: &[u8]) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, contents).expect("write image");
    p
}

#[test]
fn analysis_is_strictly_gated_on_consent_and_references_and_handles_pause_resume_and_unreadable_skip() {
    let mut fx = setup_fixture();

    let p1_src = write_fixture_image(&fx.src_dir, "p1.jpg", b"photo-1");
    let p2_src = write_fixture_image(&fx.src_dir, "p2_corrupt.jpg", b"bad-bytes");
    let p3_src = write_fixture_image(&fx.src_dir, "p3.jpg", b"photo-3");
    let p1 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p1_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("p1");
    let p2 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p2_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("p2");
    let p3 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p3_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("p3");

    // 1. Gate: 0 consented students -> Ineligible, zero FaceInferencePort calls.
    {
        let mut cache = fx.cache.lock().unwrap();
        let outcome = step_activity_face_analysis(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("step 0");
        assert_eq!(outcome, ActivityAnalysisStepOutcome::Ineligible);
    }
    assert!(fx.inference.recorded_calls().is_empty());

    // 2. Gate: consent ON for Maya, but 0 references -> still Ineligible!
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");
    {
        let mut cache = fx.cache.lock().unwrap();
        let outcome = step_activity_face_analysis(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("step consent only");
        assert_eq!(outcome, ActivityAnalysisStepOutcome::Ineligible);
    }
    assert!(fx.inference.recorded_calls().is_empty());

    // 3. Enrol Maya with a high-quality portrait -> now eligible!
    let maya_enrol = write_fixture_image(&fx.src_dir, "maya_portrait.jpg", b"maya-enrol");
    fx.inference.set_enrolment_result(
        &maya_enrol,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.15,
                0.4,
                0.5,
                160.0,
                0.96,
                95.0,
                true,
                basis_embedding(0),
            )],
        }),
    );
    {
        let mut cache = fx.cache.lock().unwrap();
        commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: maya_enrol.to_string_lossy().into_owned(),
                face_index: None,
            },
        )
        .expect("commit maya enrolment");
    }

    // Configure photo inference responses (p1 clear match Maya, p2 corrupt, p3 clear match Maya).
    let p1_path = fx.vault.resolve_classroom_photo_path(&p1.id).unwrap().unwrap();
    let p2_path = fx.vault.resolve_classroom_photo_path(&p2.id).unwrap().unwrap();
    let p3_path = fx.vault.resolve_classroom_photo_path(&p3.id).unwrap().unwrap();

    fx.inference.set_photo_result(
        &p1_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![make_face(
                0.1,
                0.1,
                0.2,
                0.25,
                120.0,
                0.94,
                80.0,
                true,
                basis_embedding(0),
            )],
        }),
    );
    fx.inference.set_photo_result(
        &p2_path,
        Err(FaceInferenceError::UnreadableImage {
            code: UnreadableImageCode::CorruptImage,
            message: "Truncated JPEG stream".to_string(),
        }),
    );
    fx.inference.set_photo_result(
        &p3_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![make_face(
                0.5,
                0.2,
                0.2,
                0.25,
                130.0,
                0.95,
                85.0,
                true,
                basis_embedding(0),
            )],
        }),
    );

    // Step 1: analyses p1 and checkpoints cursor_photo_id = p1.id.
    {
        let mut cache = fx.cache.lock().unwrap();
        let s1 = step_activity_face_analysis(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("step 1");
        assert!(matches!(
            s1,
            ActivityAnalysisStepOutcome::AnalysedPhoto { ref photo_id, detected_faces: 1, retained_faces: 1 }
            if photo_id == &p1.id
        ));
        let job = cache.get_local_face_job(&fx.activity_id).unwrap().unwrap();
        assert_eq!(job.status, LocalFaceJobStatus::Running);
        assert_eq!(job.cursor_photo_id.as_deref(), Some(p1.id.as_str()));

        // Pause -> further step returns Paused without processing p2.
        let _ = pause_activity_face_job(&mut cache, &fx.activity_id).expect("pause");
        let paused = step_activity_face_analysis(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("paused step");
        assert_eq!(paused, ActivityAnalysisStepOutcome::Paused);
        assert!(cache.get_cached_photo_state(&p2.id).unwrap().is_none());

        // Resume -> sets Running preserving cursor, steps p2 (unreadable skip) then p3 (analysed) -> Completed!
        let _ = cache
            .upsert_local_face_job(UpsertLocalFaceJobInput {
                activity_id: fx.activity_id.clone(),
                status: LocalFaceJobStatus::Running,
                cursor_photo_id: Some(p1.id.clone()),
                message: None,
            })
            .expect("resume");

        let s2 = step_activity_face_analysis(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("step 2");
        assert!(matches!(
            s2,
            ActivityAnalysisStepOutcome::SkippedUnreadablePhoto { ref photo_id, ref reason }
            if photo_id == &p2.id && reason.contains("corrupt_image")
        ));
        let p2_state = cache.get_cached_photo_state(&p2.id).unwrap().unwrap();
        assert_eq!(p2_state.face_state, PhotoFaceState::Unreadable);
        assert!(p2_state
            .unreadable_reason
            .as_deref()
            .unwrap()
            .contains("Truncated JPEG"));

        let s3 = step_activity_face_analysis(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("step 3");
        assert!(matches!(
            s3,
            ActivityAnalysisStepOutcome::AnalysedPhoto { ref photo_id, .. }
            if photo_id == &p3.id
        ));

        let state = evaluate_activity_face_state(
            &fx.vault,
            &cache,
            &fx.activity_id,
            COREML_FACE_MODEL_ID,
        )
        .expect("activity state");
        assert!(state.eligible_for_analysis);
        assert_eq!(state.evaluation.suggestions.len(), 2);
        assert_eq!(state.evaluation.job_progress.analysed_photos, 2);
        assert_eq!(state.evaluation.job_progress.unreadable_photos, 1);
        assert_eq!(state.evaluation.job_progress.pending_photos, 0);
        assert_eq!(state.unreadable_photos.len(), 1);
        assert_eq!(state.unreadable_photos[0].photo_id, p2.id);
        assert_eq!(
            state.evaluation.job_progress.job.as_ref().unwrap().status,
            LocalFaceJobStatus::Completed
        );
    }
}

#[test]
fn enrolment_quality_gates_multi_face_picker_auto_gallery_growth_iou_suppression_and_forget_bypass_trash() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");
    fx.vault
        .set_student_face_consent(&fx.leo_id, true)
        .expect("consent leo");

    // 1. Multi-face enrolment portrait: face 0 fails blurry/small gate, face 1 passes!
    let multi_portrait = write_fixture_image(&fx.src_dir, "two_kids.jpg", b"two-kids");
    fx.inference.set_enrolment_result(
        &multi_portrait,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 1000,
            image_height: 800,
            faces: vec![
                make_face(0.05, 0.1, 0.06, 0.08, 60.0, 0.92, 80.0, true, basis_embedding(0)),
                make_face(0.55, 0.15, 0.25, 0.35, 220.0, 0.95, 88.0, true, basis_embedding(0)),
            ],
        }),
    );

    let inspection =
        inspect_enrolment_image(fx.inference.as_ref(), &multi_portrait).expect("inspect");
    assert_eq!(inspection.candidates.len(), 2);
    assert!(!inspection.candidates[0].passes_quality_gate);
    assert_eq!(
        inspection.candidates[0].rejection_reason,
        Some(EnrolmentRejectionReason::TooSmall)
    );
    assert!(inspection.candidates[0]
        .feedback_message
        .as_deref()
        .unwrap()
        .contains("80px"));
    assert!(inspection.candidates[1].passes_quality_gate);
    assert_eq!(inspection.recommended_face_index, Some(1));

    // Picking the failing face index 0 is rejected with clear feedback
    {
        let mut cache = fx.cache.lock().unwrap();
        let err = commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: multi_portrait.to_string_lossy().into_owned(),
                face_index: Some(0),
            },
        )
        .expect_err("too small rejected");
        assert!(err.to_string().contains("80px"));

        // Picking valid face index 1 succeeds and caches embedding!
        let committed = commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: multi_portrait.to_string_lossy().into_owned(),
                face_index: Some(1),
            },
        )
        .expect("commit face 1");
        assert_eq!(committed.gallery_admission, GalleryAdmission::Admit);

        // Near-duplicate enrolment (>= 0.97) is rejected cleanly
        let dup_err = commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: multi_portrait.to_string_lossy().into_owned(),
                face_index: Some(1),
            },
        )
        .expect_err("duplicate rejected");
        assert!(dup_err.to_string().to_lowercase().contains("identical"));
    }

    // Enrol Leo on orthogonal axis 1
    let leo_portrait = write_fixture_image(&fx.src_dir, "leo.jpg", b"leo");
    fx.inference.set_enrolment_result(
        &leo_portrait,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.2,
                0.4,
                0.4,
                160.0,
                0.96,
                90.0,
                true,
                basis_embedding(1),
            )],
        }),
    );
    {
        let mut cache = fx.cache.lock().unwrap();
        commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.leo_id.clone(),
                source_path: leo_portrait.to_string_lossy().into_owned(),
                face_index: None,
            },
        )
        .expect("enrol leo");
    }

    // Import classroom photo with:
    // - Face A: clear match for Maya (blended 0.85 axis 0 + 0.52 axis 2 -> sim 0.85 >= 0.60, < 0.97 non-dup!)
    // - Face B: borderline review face between Maya & Leo (0.72 axis 0 + 0.69 axis 1)
    let group_src = write_fixture_image(&fx.src_dir, "group.jpg", b"group-photo");
    let group_photo = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: group_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("group photo");
    let group_path = fx
        .vault
        .resolve_classroom_photo_path(&group_photo.id)
        .unwrap()
        .unwrap();
    let face_a_box = NormalizedFaceBox {
        x: 0.1,
        y: 0.1,
        w: 0.25,
        h: 0.3,
    };
    let face_b_box = NormalizedFaceBox {
        x: 0.55,
        y: 0.1,
        w: 0.25,
        h: 0.3,
    };
    fx.inference.set_photo_result(
        &group_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 1000,
            image_height: 800,
            faces: vec![
                make_face(
                    face_a_box.x,
                    face_a_box.y,
                    face_a_box.w,
                    face_a_box.h,
                    180.0,
                    0.93,
                    75.0,
                    true,
                    blended_embedding(0, 0.85, 2, 0.52),
                ),
                make_face(
                    face_b_box.x,
                    face_b_box.y,
                    face_b_box.w,
                    face_b_box.h,
                    170.0,
                    0.91,
                    70.0,
                    true,
                    blended_embedding(0, 0.72, 1, 0.69),
                ),
            ],
        }),
    );

    {
        let mut cache = fx.cache.lock().unwrap();
        let _ = run_activity_face_analysis_sync(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("run analysis");

        let state = evaluate_activity_face_state(
            &fx.vault,
            &cache,
            &fx.activity_id,
            COREML_FACE_MODEL_ID,
        )
        .expect("state");
        assert_eq!(state.evaluation.suggestions.len(), 1);
        assert_eq!(state.evaluation.suggestions[0].student_id, fx.maya_id);
        assert_eq!(state.evaluation.review_queue.len(), 1);
        assert_eq!(state.evaluation.review_queue[0].candidates.len(), 2);

        // Accept Maya's clear chip -> records face chip provenance, auto-appends non-dup photo ref,
        // and NEVER raises manual photo_count!
        let accepted = accept_face_match(
            &mut fx.vault,
            &mut cache,
            AcceptFaceMatchInput {
                photo_id: group_photo.id.clone(),
                student_id: fx.maya_id.clone(),
                face_id: None,
                face_box: face_a_box,
                source: PhotoTagSource::FaceChip,
                rejected_candidate_student_ids: Vec::new(),
            },
        )
        .expect("accept maya chip");
        assert_eq!(accepted.tag.source, PhotoTagSource::FaceChip);
        assert!(accepted.added_reference.is_some());
        assert_eq!(accepted.gallery_admission, Some(GalleryAdmission::Admit));

        let roster = fx.vault.list_activity_roster(&fx.activity_id).unwrap();
        let maya_roster = roster.iter().find(|r| r.student_id == fx.maya_id).unwrap();
        assert_eq!(maya_roster.photo_count, 0, "manual photo_count must remain 0");
        assert_eq!(maya_roster.tagged_photo_count, 1);

        // Dismiss Face B via IoU-keyed dismissal -> disappears from review queue
        fx.vault
            .add_face_dismissal(AddFaceDismissalInput {
                photo_id: group_photo.id.clone(),
                face_box: face_b_box,
            })
            .expect("dismiss face b");
        let state_after_dismiss = evaluate_activity_face_state(
            &fx.vault,
            &cache,
            &fx.activity_id,
            COREML_FACE_MODEL_ID,
        )
        .expect("state after dismiss");
        assert!(state_after_dismiss.evaluation.suggestions.is_empty());
        assert!(state_after_dismiss.evaluation.review_queue.is_empty());
    }

    // Verify Maya now has 2 references (1 enrolment + 1 auto-appended From photo)
    let maya_refs = fx.vault.list_face_references_for_student(&fx.maya_id).unwrap();
    assert_eq!(maya_refs.len(), 2);
    let enrol_disk_path = fx
        .vault
        .resolve_face_enrolment_path(&maya_refs[0].id)
        .unwrap()
        .expect("enrolment file exists on disk");
    assert!(enrol_disk_path.is_file());

    // Set Maya's manual photo_count to 2 to verify Forget face data keeps manual coverage untouched.
    fx.vault
        .set_photo_count(&fx.activity_id, &fx.maya_id, 2)
        .expect("set manual count");

    // Forget face data for Maya -> permanently unlinks enrolment file (bypassing FakeTrashAdapter!),
    // clears references, demotes tag to `was a face tag`, purges FaceCache, keeps manual count = 2!
    let forgotten = fx
        .vault
        .forget_student_face_data(&fx.maya_id)
        .expect("forget maya");
    assert_eq!(forgotten.deleted_reference_ids.len(), 2);
    assert_eq!(forgotten.permanently_unlinked_enrolment_count, 1);
    assert_eq!(forgotten.demoted_tag_count, 1);
    assert!(!enrol_disk_path.exists(), "enrolment file must be unlinked");
    assert!(
        fx.trash.trashed_paths().is_empty(),
        "enrolment unlink must NEVER touch TrashAdapter"
    );

    let maya_tags = fx.vault.list_photo_tags_for_photo(&group_photo.id).unwrap();
    assert_eq!(maya_tags.len(), 1);
    assert_eq!(maya_tags[0].source, PhotoTagSource::WasAFaceTag);
    assert!(maya_tags[0].face_box.is_none());

    let roster_after = fx.vault.list_activity_roster(&fx.activity_id).unwrap();
    let maya_after = roster_after
        .iter()
        .find(|r| r.student_id == fx.maya_id)
        .unwrap();
    assert_eq!(maya_after.photo_count, 2);

    let cache = fx.cache.lock().unwrap();
    assert!(cache
        .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
        .unwrap()
        .is_empty());
    // Leo's cached enrolment embedding remains intact!
    assert_eq!(
        cache
            .list_cached_enrolment_embeddings_for_student(&fx.leo_id)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn post_sync_reconcile_purges_remotely_revoked_student_and_deleted_photos() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");

    let maya_enrol = write_fixture_image(&fx.src_dir, "maya_sync.jpg", b"maya-sync");
    fx.inference.set_enrolment_result(
        &maya_enrol,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.2,
                0.4,
                0.4,
                160.0,
                0.96,
                90.0,
                true,
                basis_embedding(0),
            )],
        }),
    );
    {
        let mut cache = fx.cache.lock().unwrap();
        commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: maya_enrol.to_string_lossy().into_owned(),
                face_index: None,
            },
        )
        .expect("enrol maya");
    }

    // Simulate external peer sync writing directly to vault.db (without attached FaceCache)
    let mut external_vault = Vault::open(fx.vault.root()).expect("open external vault");
    external_vault
        .set_student_face_consent(&fx.maya_id, false)
        .expect("remote revoke consent");

    // Post-sync reconcile purges Maya's local FaceCache embeddings!
    let mut cache = fx.cache.lock().unwrap();
    assert_eq!(
        cache
            .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
            .unwrap()
            .len(),
        1
    );
    let reconciled =
        reconcile_face_cache(&fx.vault, &mut cache, Some(COREML_FACE_MODEL_ID))
            .expect("reconcile post sync");
    assert_eq!(reconciled.purge.purged_student_ids, vec![fx.maya_id.clone()]);
    assert_eq!(reconciled.purge.deleted_enrolment_embedding_count, 1);
    assert!(cache
        .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
        .unwrap()
        .is_empty());
}

#[test]
fn background_coordinator_runs_off_thread_notifies_and_enforces_gallery_cap() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");

    // Enrol 20 orthogonal portraits -> all 20 succeed; 21st hits GALLERY_CAP = 20!
    {
        let mut cache = fx.cache.lock().unwrap();
        for i in 0..GALLERY_CAP {
            let p = write_fixture_image(
                &fx.src_dir,
                &format!("maya_cap_{i}.jpg"),
                format!("maya-cap-{i}").as_bytes(),
            );
            fx.inference.set_enrolment_result(
                &p,
                Ok(EnrolmentInferenceResult {
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    image_width: 400,
                    image_height: 400,
                    faces: vec![make_face(
                        0.2,
                        0.2,
                        0.4,
                        0.4,
                        140.0,
                        0.95,
                        80.0,
                        true,
                        basis_embedding(i),
                    )],
                }),
            );
            commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: p.to_string_lossy().into_owned(),
                    face_index: None,
                },
            )
            .expect("commit within 20 cap");
        }

        let p21 = write_fixture_image(&fx.src_dir, "maya_cap_21.jpg", b"maya-cap-21");
        fx.inference.set_enrolment_result(
            &p21,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 400,
                image_height: 400,
                faces: vec![make_face(
                    0.2,
                    0.2,
                    0.4,
                    0.4,
                    140.0,
                    0.95,
                    80.0,
                    true,
                    basis_embedding(25),
                )],
            }),
        );
        let cap_err = commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: p21.to_string_lossy().into_owned(),
                face_index: None,
            },
        )
        .expect_err("21st enrolment must fail cap");
        assert!(cap_err.to_string().contains("20"));
    }

    // Import 2 photos and run FaceAnalysisCoordinator asynchronously!
    let ph1 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: write_fixture_image(&fx.src_dir, "bg1.jpg", b"bg-1"),
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("bg1");
    let ph2 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: write_fixture_image(&fx.src_dir, "bg2.jpg", b"bg-2"),
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("bg2");

    for pid in [&ph1.id, &ph2.id] {
        let p = fx.vault.resolve_classroom_photo_path(pid).unwrap().unwrap();
        fx.inference.set_photo_result(
            &p,
            Ok(PhotoInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 800,
                image_height: 600,
                faces: vec![make_face(
                    0.2,
                    0.2,
                    0.2,
                    0.2,
                    120.0,
                    0.95,
                    85.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );
    }

    let vault_mutex = Arc::new(Mutex::new(Some(fx.vault)));
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let coordinator = FaceAnalysisCoordinator::new();
    coordinator.set_progress_callback(Some(Arc::new(move |act_id| {
        let _ = tx.send(act_id);
    })));

    let started = coordinator
        .start_or_resume(
            Arc::clone(&vault_mutex),
            Arc::clone(&fx.inference) as Arc<dyn FaceInferencePort>,
            &fx.activity_id,
        )
        .expect("start coordinator");
    assert!(started.eligible_for_analysis);

    // Wait for progress callback signaling completion
    let notified_act = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("background progress notification");
    assert_eq!(notified_act, fx.activity_id);

    // Poll briefly for completion if throttled notification arrived mid-job
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let guard = vault_mutex.lock().unwrap();
        let vault = guard.as_ref().unwrap();
        let cache = fx.cache.lock().unwrap();
        let state = evaluate_activity_face_state(
            vault,
            &cache,
            &fx.activity_id,
            COREML_FACE_MODEL_ID,
        )
        .expect("state");
        if state
            .evaluation
            .job_progress
            .job
            .as_ref()
            .is_some_and(|j| j.status == LocalFaceJobStatus::Completed)
        {
            assert_eq!(state.evaluation.suggestions.len(), 2);
            assert_eq!(state.evaluation.job_progress.analysed_photos, 2);
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for background worker");
        drop(cache);
        drop(guard);
        thread::sleep(Duration::from_millis(20));
    }

    coordinator.stop_all();
}

#[test]
fn hydrate_photo_backed_reference_attaches_link_on_already_cached_face_preventing_repeated_post_sync_resets() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");

    let enrol_src = write_fixture_image(&fx.src_dir, "maya_enrol.jpg", b"maya-enrol-img");
    fx.inference.set_enrolment_result(
        &enrol_src,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.2,
                0.4,
                0.4,
                160.0,
                0.96,
                90.0,
                true,
                basis_embedding(0),
            )],
        }),
    );
    {
        let mut cache = fx.cache.lock().unwrap();
        commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: enrol_src.to_string_lossy().into_owned(),
                face_index: None,
            },
        )
        .expect("commit enrolment");
    }

    // Import Photo P and run analysis on Device A so Maya's face is cached with reference_id = NULL.
    let p_src = write_fixture_image(&fx.src_dir, "group_p.jpg", b"group-photo-p");
    let photo = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("import photo");
    let photo_path = fx
        .vault
        .resolve_classroom_photo_path(&photo.id)
        .unwrap()
        .unwrap();
    let face_box = NormalizedFaceBox {
        x: 0.15,
        y: 0.2,
        w: 0.25,
        h: 0.25,
    };
    fx.inference.set_photo_result(
        &photo_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![make_face(
                face_box.x,
                face_box.y,
                face_box.w,
                face_box.h,
                140.0,
                0.95,
                85.0,
                true,
                basis_embedding(0),
            )],
        }),
    );

    {
        let mut cache = fx.cache.lock().unwrap();
        loop {
            let outcome = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("step 1");
            if matches!(outcome, ActivityAnalysisStepOutcome::Completed { .. }) {
                break;
            }
        }
    }

    // Simulate a photo-backed face_references row arriving via sync from Device B.
    let synced_ref = fx
        .vault
        .add_photo_face_reference(AddPhotoFaceReferenceInput {
            student_id: fx.maya_id.clone(),
            photo_id: photo.id.clone(),
            face_box,
        })
        .expect("add synced photo reference");

    {
        let mut cache = fx.cache.lock().unwrap();
        assert!(
            !cache.has_photo_reference_link(&synced_ref.id).expect("check link before"),
            "precondition: newly synced photo reference is not yet linked in local FaceCache"
        );

        // First post-sync reconcile resets the activity because the new reference isn't linked yet.
        let _ = reconcile_face_cache(&fx.vault, &mut cache, Some(COREML_FACE_MODEL_ID))
            .expect("first reconcile");
        assert_eq!(
            cache
                .get_local_face_job(&fx.activity_id)
                .expect("job after first reconcile")
                .map(|j| j.status),
            Some(LocalFaceJobStatus::Pending),
            "first reconcile should reset job to Pending for unlinked synced photo reference"
        );

        // Hydrate reference embeddings while the photo face is already cached locally.
        let _ = hydrate_activity_reference_embeddings(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
            COREML_FACE_MODEL_ID,
        )
        .expect("hydrate");

        assert!(
            cache.has_photo_reference_link(&synced_ref.id).expect("check link after"),
            "hydration must attach photo reference link to already-cached matching face"
        );

        // Re-run analysis to completion, then verify a subsequent post-sync reconcile does NOT reset again.
        loop {
            let outcome = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("step 2");
            if matches!(outcome, ActivityAnalysisStepOutcome::Completed { .. }) {
                break;
            }
        }

        let _ = reconcile_face_cache(&fx.vault, &mut cache, Some(COREML_FACE_MODEL_ID))
            .expect("second reconcile");
        assert_eq!(
            cache
                .get_local_face_job(&fx.activity_id)
                .expect("job after second reconcile")
                .map(|j| j.status),
            Some(LocalFaceJobStatus::Completed),
            "subsequent post-sync reconcile must not repeatedly reset already-linked photo reference"
        );
    }
}

#[test]
fn accept_face_match_rejects_narrow_background_face_below_min_ref_width() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");

    let enrol_src = write_fixture_image(&fx.src_dir, "maya_enrol_w.jpg", b"maya-enrol-w");
    fx.inference.set_enrolment_result(
        &enrol_src,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.2,
                0.4,
                0.4,
                160.0,
                0.96,
                90.0,
                true,
                basis_embedding(0),
            )],
        }),
    );
    {
        let mut cache = fx.cache.lock().unwrap();
        commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: enrol_src.to_string_lossy().into_owned(),
                face_index: None,
            },
        )
        .expect("commit enrolment");
    }

    // Photo has a frontal, sharp, high-score face that is ONLY 64px wide (< MIN_REF_WIDTH = 80px),
    // with a non-duplicate embedding (cosine ~ 0.85 with basis_embedding(0)).
    let p_src = write_fixture_image(&fx.src_dir, "narrow_bg.jpg", b"narrow-bg-photo");
    let photo = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("import photo");
    let photo_path = fx
        .vault
        .resolve_classroom_photo_path(&photo.id)
        .unwrap()
        .unwrap();
    let small_box = NormalizedFaceBox {
        x: 0.7,
        y: 0.1,
        w: 0.08,
        h: 0.1,
    };
    let mut distinct_maya = basis_embedding(0);
    distinct_maya[1] = 0.55; // distinct enough (< 0.97) while matching Maya (> 0.60)
    fx.inference.set_photo_result(
        &photo_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![make_face(
                small_box.x,
                small_box.y,
                small_box.w,
                small_box.h,
                64.0, // < MIN_REF_WIDTH (80.0)
                0.95,
                90.0,
                true,
                distinct_maya,
            )],
        }),
    );

    let mut cache = fx.cache.lock().unwrap();
    let _ = step_activity_face_analysis(
        &mut fx.vault,
        &mut cache,
        fx.inference.as_ref(),
        &fx.activity_id,
    )
    .expect("analyse photo");

    let accepted = accept_face_match(
        &mut fx.vault,
        &mut cache,
        AcceptFaceMatchInput {
            photo_id: photo.id.clone(),
            student_id: fx.maya_id.clone(),
            face_id: None,
            face_box: small_box,
            source: PhotoTagSource::FaceChip,
            rejected_candidate_student_ids: vec![],
        },
    )
    .expect("accept face match");

    assert!(
        accepted.added_reference.is_none(),
        "tiny face (< 80px wide) must NOT be auto-appended into Reference Gallery"
    );
}

#[test]
fn accept_face_match_matches_by_face_id_first_falls_back_to_iou_and_deduplicates_rejections() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");
    fx.vault
        .set_student_face_consent(&fx.leo_id, true)
        .expect("consent leo");

    let maya_enrol = write_fixture_image(&fx.src_dir, "maya_fid.jpg", b"maya-fid");
    fx.inference.set_enrolment_result(
        &maya_enrol,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.2,
                0.4,
                0.4,
                160.0,
                0.96,
                90.0,
                true,
                basis_embedding(0),
            )],
        }),
    );
    {
        let mut cache = fx.cache.lock().unwrap();
        commit_enrolment_face_reference(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            CommitEnrolmentFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                source_path: maya_enrol.to_string_lossy().into_owned(),
                face_index: None,
            },
        )
        .expect("enrol maya");
    }

    let p_src = write_fixture_image(&fx.src_dir, "pair_fid.jpg", b"pair-fid-photo");
    let photo = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("import photo");
    let photo_path = fx
        .vault
        .resolve_classroom_photo_path(&photo.id)
        .unwrap()
        .unwrap();

    let box_left = NormalizedFaceBox {
        x: 0.1,
        y: 0.1,
        w: 0.25,
        h: 0.25,
    };
    let box_disjoint = NormalizedFaceBox {
        x: 0.7,
        y: 0.7,
        w: 0.2,
        h: 0.2,
    };
    let mut distinct_maya = basis_embedding(0);
    distinct_maya[2] = 0.45; // distinct (< 0.97) while matching Maya (> 0.60)
    fx.inference.set_photo_result(
        &photo_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![make_face(
                box_left.x,
                box_left.y,
                box_left.w,
                box_left.h,
                150.0,
                0.95,
                85.0,
                true,
                distinct_maya,
            )],
        }),
    );

    let mut cache = fx.cache.lock().unwrap();
    let _ = step_activity_face_analysis(
        &mut fx.vault,
        &mut cache,
        fx.inference.as_ref(),
        &fx.activity_id,
    )
    .expect("analyse photo");

    let cached_faces = cache.list_cached_photo_faces(&photo.id).expect("cached faces");
    assert_eq!(cached_faces.len(), 1);
    let cached_face_id = cached_faces[0].id.clone();

    // Pass a disjoint face_box alongside the exact cached `face_id`: `face_id` match wins,
    // admits the photo-backed reference, triggers analysis reset, and deduplicates rival rejections
    // while ignoring the accepted student's own ID.
    let accepted = accept_face_match(
        &mut fx.vault,
        &mut cache,
        AcceptFaceMatchInput {
            photo_id: photo.id.clone(),
            student_id: fx.maya_id.clone(),
            face_id: Some(cached_face_id),
            face_box: box_disjoint,
            source: PhotoTagSource::ReviewQueue,
            rejected_candidate_student_ids: vec![
                fx.maya_id.clone(),
                fx.leo_id.clone(),
                fx.leo_id.clone(),
            ],
        },
    )
    .expect("accept by face_id");

    assert_eq!(accepted.rejected_count, 1, "self-id ignored and duplicates deduplicated");
    assert_eq!(accepted.gallery_admission, Some(GalleryAdmission::Admit));
    assert!(accepted.added_reference.is_some());
    assert!(
        accepted.triggered_analysis_reset,
        "admitting a distinct photo reference should report triggered_analysis_reset"
    );
    let rejections = fx
        .vault
        .list_face_rejections_for_photo(&photo.id)
        .expect("list rejections");
    assert_eq!(rejections.len(), 1);
    assert_eq!(rejections[0].student_id, fx.leo_id);
}

#[test]
fn reconcile_face_cache_is_model_aware_and_reopens_completed_jobs_for_newly_synced_photos() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");

    let maya_enrol = write_fixture_image(&fx.src_dir, "maya_rec.jpg", b"maya-rec");
    fx.inference.set_enrolment_result(
        &maya_enrol,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.2,
                0.4,
                0.4,
                160.0,
                0.96,
                90.0,
                true,
                basis_embedding(0),
            )],
        }),
    );

    let p1_src = write_fixture_image(&fx.src_dir, "rec_p1.jpg", b"rec-p1");
    let p1 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p1_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("p1");
    let p1_path = fx.vault.resolve_classroom_photo_path(&p1.id).unwrap().unwrap();
    fx.inference.set_photo_result(
        &p1_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![],
        }),
    );

    let mut cache = fx.cache.lock().unwrap();
    commit_enrolment_face_reference(
        &mut fx.vault,
        &mut cache,
        fx.inference.as_ref(),
        CommitEnrolmentFaceReferenceInput {
            student_id: fx.maya_id.clone(),
            source_path: maya_enrol.to_string_lossy().into_owned(),
            face_index: None,
        },
    )
    .expect("enrol maya");

    let progress = run_activity_face_analysis_sync(
        &mut fx.vault,
        &mut cache,
        fx.inference.as_ref(),
        &fx.activity_id,
    )
    .expect("run sync");
    assert_eq!(
        progress.job.as_ref().map(|j| j.status),
        Some(LocalFaceJobStatus::Completed)
    );

    // 1. Reconcile with the SAME model and no new photos is a no-op.
    let noop = reconcile_face_cache(&fx.vault, &mut cache, Some(COREML_FACE_MODEL_ID))
        .expect("reconcile same model");
    assert!(noop.reset_activity_ids.is_empty());
    assert_eq!(noop.reset_photo_count, 0);

    // 2. Simulate a newly synced Available photo arriving for this Completed activity ->
    //    reconcile_face_cache MUST reopen the Completed job to Pending!
    let p2_src = write_fixture_image(&fx.src_dir, "rec_p2.jpg", b"rec-p2");
    let p2 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p2_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("p2");
    let p2_path = fx.vault.resolve_classroom_photo_path(&p2.id).unwrap().unwrap();
    fx.inference.set_photo_result(
        &p2_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![],
        }),
    );

    let reopened = reconcile_face_cache(&fx.vault, &mut cache, Some(COREML_FACE_MODEL_ID))
        .expect("reconcile new photo");
    assert_eq!(reopened.reset_activity_ids, vec![fx.activity_id.clone()]);
    assert_eq!(
        cache
            .get_local_face_job(&fx.activity_id)
            .unwrap()
            .map(|j| j.status),
        Some(LocalFaceJobStatus::Pending)
    );

    // Finish analysing p2 so the job returns to Completed.
    let progress2 = run_activity_face_analysis_sync(
        &mut fx.vault,
        &mut cache,
        fx.inference.as_ref(),
        &fx.activity_id,
    )
    .expect("run sync 2");
    assert_eq!(
        progress2.job.as_ref().map(|j| j.status),
        Some(LocalFaceJobStatus::Completed)
    );

    // 3. Reconcile with a NEW model_id detects unhydrated enrolment refs under the new model
    //    and resets the analysed photos + Completed job!
    let model_upgrade = reconcile_face_cache(&fx.vault, &mut cache, Some("coreml-sface-v2"))
        .expect("reconcile upgraded model");
    assert_eq!(model_upgrade.reset_activity_ids, vec![fx.activity_id.clone()]);
    assert_eq!(model_upgrade.reset_photo_count, 2);
    assert_eq!(
        cache
            .get_local_face_job(&fx.activity_id)
            .unwrap()
            .map(|j| j.status),
        Some(LocalFaceJobStatus::Pending)
    );
}

#[test]
fn evaluate_activity_face_state_is_non_mutating_on_model_mismatch_and_plan_performs_explicit_reset() {
    let mut fx = setup_fixture();
    fx.vault
        .set_student_face_consent(&fx.maya_id, true)
        .expect("consent maya");

    // Consented student with 0 references is NOT eligible.
    {
        let cache = fx.cache.lock().unwrap();
        let state_no_refs = evaluate_activity_face_state(
            &fx.vault,
            &cache,
            &fx.activity_id,
            COREML_FACE_MODEL_ID,
        )
        .expect("state no refs");
        assert!(!state_no_refs.eligible_for_analysis);
        assert_eq!(state_no_refs.consented_student_count, 1);
        assert_eq!(state_no_refs.consented_with_references_count, 0);
    }

    let maya_enrol = write_fixture_image(&fx.src_dir, "maya_eval.jpg", b"maya-eval");
    fx.inference.set_enrolment_result(
        &maya_enrol,
        Ok(EnrolmentInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 400,
            image_height: 400,
            faces: vec![make_face(
                0.2,
                0.2,
                0.4,
                0.4,
                160.0,
                0.96,
                90.0,
                true,
                basis_embedding(0),
            )],
        }),
    );

    let p1_src = write_fixture_image(&fx.src_dir, "eval_p1.jpg", b"eval-p1");
    let p1 = fx
        .vault
        .import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: p1_src,
            activity_id: Some(fx.activity_id.clone()),
            captured_at: None,
        })
        .expect("p1");
    let p1_path = fx.vault.resolve_classroom_photo_path(&p1.id).unwrap().unwrap();
    fx.inference.set_photo_result(
        &p1_path,
        Ok(PhotoInferenceResult {
            model_id: COREML_FACE_MODEL_ID.to_string(),
            image_width: 800,
            image_height: 600,
            faces: vec![make_face(
                0.15,
                0.15,
                0.3,
                0.3,
                150.0,
                0.95,
                85.0,
                true,
                basis_embedding(0),
            )],
        }),
    );

    let mut cache = fx.cache.lock().unwrap();
    commit_enrolment_face_reference(
        &mut fx.vault,
        &mut cache,
        fx.inference.as_ref(),
        CommitEnrolmentFaceReferenceInput {
            student_id: fx.maya_id.clone(),
            source_path: maya_enrol.to_string_lossy().into_owned(),
            face_index: None,
        },
    )
    .expect("enrol maya");
    let _ = run_activity_face_analysis_sync(
        &mut fx.vault,
        &mut cache,
        fx.inference.as_ref(),
        &fx.activity_id,
    )
    .expect("run analysis");

    // Read-only evaluation under a newer model MUST NOT wipe cached v1 embeddings or mutate cache.
    let v2_state =
        evaluate_activity_face_state(&fx.vault, &cache, &fx.activity_id, "coreml-sface-v2")
            .expect("eval v2");
    assert!(v2_state.eligible_for_analysis);
    assert!(v2_state.evaluation.suggestions.is_empty());
    assert!(v2_state.evaluation.review_queue.is_empty());
    assert_eq!(v2_state.evaluation.job_progress.stale_model_photos, 1);
    assert_eq!(v2_state.evaluation.job_progress.pending_photos, 1);
    assert_eq!(
        cache
            .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
            .unwrap()
            .len(),
        1,
        "read-only evaluate_activity_face_state must not wipe cached embeddings on model mismatch"
    );

    // Explicit planning step performs the model rebuild reset and surfaces missing refs + pending photos.
    let plan = plan_activity_face_analysis(&fx.vault, &mut cache, &fx.activity_id, "coreml-sface-v2")
        .expect("plan v2");
    assert!(plan.is_eligible);
    assert!(plan.did_reset_incompatible_model);
    assert_eq!(plan.missing_references.len(), 1);
    assert_eq!(plan.pending_photos.len(), 1);
    assert_eq!(plan.pending_photos[0].photo_id, p1.id);
    assert!(plan.pending_photos[0].local_file_path.is_some());
    assert!(
        cache
            .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
            .unwrap()
            .is_empty(),
        "plan_activity_face_analysis resets incompatible embeddings for rebuild"
    );
}
