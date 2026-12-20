use std::fs;
use std::sync::Arc;

use rusqlite::{Connection, OpenFlags};
use tempfile::TempDir;

use crate::face_matcher::{DEFAULT_MODEL_ID, EMBEDDING_DIM};
use crate::vault::trash::FakeTrashAdapter;
use crate::vault::{
    ActivityCategory, AddPhotoFaceReferenceInput, CreateClassInput, CreatePhotoActivityInput,
    CreateSemesterInput, CreateStudentInput, DetectedFaceObservation, FaceCache,
    ImportClassroomPhotoBytesInput, LocalFaceJobStatus, NormalizedFaceBox, PhotoFaceState,
    RecordPhotoAnalysisInput, StoreEnrolmentEmbeddingInput, UpsertLocalFaceJobInput, Vault,
    VaultError, VAULT_DB_FILENAME,
};

fn basis_embedding(axis: usize) -> Vec<f32> {
    let mut v = vec![0.0_f32; EMBEDDING_DIM];
    v[axis] = 1.0;
    v
}

fn blended_embedding(axis_a: usize, weight_a: f32, axis_b: usize, weight_b: f32) -> Vec<f32> {
    let mut v = vec![0.0_f32; EMBEDDING_DIM];
    v[axis_a] = weight_a;
    v[axis_b] = weight_b;
    v
}

fn assert_no_biometric_tables_or_columns(db_path: &std::path::Path) {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .expect("open db for inspection");

    let mut tbl_stmt = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table'")
        .expect("prepare tables");
    let tables: Vec<String> = tbl_stmt
        .query_map([], |row| row.get(0))
        .expect("query tables")
        .collect::<Result<_, _>>()
        .expect("collect tables");

    for table in &tables {
        let lower = table.to_lowercase();
        assert!(
            !lower.contains("embedding")
                && !lower.contains("cached_photo_faces")
                && !lower.contains("cached_enrolment")
                && !lower.contains("cached_photo_state")
                && !lower.contains("local_face_jobs")
                && !lower.contains("face_cache"),
            "Vault or bootstrap DB unexpectedly contains biometric table '{table}'"
        );

        let mut col_stmt = conn
            .prepare(&format!("PRAGMA table_info(\"{table}\")"))
            .expect("pragma table_info");
        let cols: Vec<String> = col_stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("query cols")
            .collect::<Result<_, _>>()
            .expect("collect cols");
        for col in cols {
            let col_lower = col.to_lowercase();
            assert!(
                !col_lower.contains("embedding") && !col_lower.contains("vector"),
                "Vault or bootstrap DB table '{table}' unexpectedly contains biometric column '{col}'"
            );
        }
    }
}

#[test]
fn face_cache_rejects_paths_inside_vault_opens_outside_and_vault_and_bootstrap_hold_zero_embeddings() {
    let vault_dir = TempDir::new().expect("vault temp dir");
    let cache_dir = TempDir::new().expect("cache temp dir");
    let vault_root = vault_dir.path().join("Vault");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_root)
        .expect("create vault")
        .with_trash_adapter(trash);

    // Paths strictly inside or equal to Vault root must be refused.
    assert!(matches!(
        FaceCache::open_for_vault(&vault_root.join("face_cache.db"), &vault),
        Err(VaultError::Validation(_))
    ));
    assert!(matches!(
        FaceCache::open_for_vault(&vault_root.join("nested").join("face_cache.db"), &vault),
        Err(VaultError::Validation(_))
    ));
    assert!(matches!(
        FaceCache::open_for_vault(&vault_root, &vault),
        Err(VaultError::Validation(_))
    ));
    // Traversal back into Vault root must also be refused.
    assert!(matches!(
        FaceCache::open_for_vault(&vault_root.join("..").join("Vault").join("cache.db"), &vault),
        Err(VaultError::Validation(_))
    ));

    // Symlink in outside directory pointing inside Vault root must also be refused.
    #[cfg(unix)]
    {
        let symlink_in_cache = cache_dir.path().join("sneaky_link");
        std::os::unix::fs::symlink(&vault_root, &symlink_in_cache).expect("create symlink");
        assert!(matches!(
            FaceCache::open_for_vault(&symlink_in_cache.join("face_cache.db"), &vault),
            Err(VaultError::Validation(_))
        ));
    }

    // Opening in a dedicated directory outside the Vault succeeds and migrates cleanly.
    let cache_db_path = cache_dir.path().join("cubby-cache").join("face_cache.db");
    let cache = FaceCache::open_for_vault(&cache_db_path, &vault).expect("open outside cache");
    assert_eq!(cache.vault_id(), vault.sync_meta().expect("meta").vault_id);
    assert_eq!(cache.migration_version().expect("version"), 2);
    assert!(cache_db_path.is_file());

    // Reopening is idempotent.
    drop(cache);
    let reopened = FaceCache::open_for_vault(&cache_db_path, &vault).expect("reopen cache");
    assert_eq!(reopened.migration_version().expect("version"), 2);

    // Neither vault.db nor a VACUUM INTO bootstrap snapshot contains any embedding tables/columns.
    let snap_dir = TempDir::new().expect("snap dir");
    let snap_path = snap_dir.path().join("bootstrap.db");
    let _snap_meta = vault
        .create_bootstrap_snapshot(&snap_path)
        .expect("bootstrap snapshot");
    assert_no_biometric_tables_or_columns(&vault.root().join(VAULT_DB_FILENAME));
    assert_no_biometric_tables_or_columns(&snap_path);

    // Ensure no cache files were created inside Vault root.
    assert!(!vault_root.join("face_cache.db").exists());
    assert!(!vault_root.join("nested").exists());
    let _ = fs::metadata(&cache_db_path).expect("cache exists outside vault");
}

#[test]
fn consent_scoped_retention_discards_non_matching_faces_and_derives_resumable_job_progress() {
    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(trash);

    let class = vault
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
    let mia = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".to_string(),
            short_name: "Mia".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("mia");
    let leo = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Leo Park".to_string(),
            short_name: "Leo".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("leo");
    let _no_consent = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Sam Wu".to_string(),
            short_name: "Sam".to_string(),
            face_consent: Some(false),
            ..Default::default()
        })
        .expect("sam");

    let activity = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Painting".to_string(),
            activity_date: "2026-10-10".to_string(),
            category: Some(ActivityCategory::Art),
            ..Default::default()
        })
        .expect("activity");

    let p1 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "p1.jpg".to_string(),
            bytes: b"photo-1".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: Some("2026-10-10T09:00:00Z".to_string()),
        })
        .expect("p1");
    let p2 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "p2.jpg".to_string(),
            bytes: b"photo-2".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: Some("2026-10-10T09:01:00Z".to_string()),
        })
        .expect("p2");
    let p3 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "p3.jpg".to_string(),
            bytes: b"photo-3".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: Some("2026-10-10T09:02:00Z".to_string()),
        })
        .expect("p3");

    // Enrol Mia with an enrolment reference; give Leo a photo-backed reference on p1.
    let mia_enrol = vault
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia.jpg",
            b"mia-face",
            NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
        )
        .expect("mia enrol");
    let leo_box = NormalizedFaceBox::new(0.5, 0.1, 0.2, 0.2);
    let _leo_photo_ref = vault
        .add_photo_face_reference(AddPhotoFaceReferenceInput {
            student_id: leo.id.clone(),
            photo_id: p1.id.clone(),
            face_box: leo_box,
        })
        .expect("leo photo ref");

    let cache_db = cache_dir.path().join("face_cache.db");
    let mut cache = FaceCache::open_for_vault(&cache_db, &vault).expect("open cache");

    // Store Mia's 128-d enrolment embedding (axis 0).
    let stored = cache
        .store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_enrol.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                embedding: basis_embedding(0),
            },
        )
        .expect("store mia enrol");
    assert_eq!(stored.cached.student_id, mia.id);
    assert_eq!(stored.cached.embedding.len(), EMBEDDING_DIM);

    // Analyse p1 with 3 detected faces:
    // - Face 1 matches Mia above FLOOR (cosine ~0.95) -> MUST be retained.
    // - Face 2 backs Leo's accepted photo-backed Reference Gallery entry -> MUST be retained.
    // - Face 3 (axis 5, cosine 0.0 vs Mia, not a reference) -> MUST be discarded immediately.
    let analysis = cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p1.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![
                    DetectedFaceObservation {
                        face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
                        pixel_width: 120.0,
                        score: 0.95,
                        sharpness: 80.0,
                        frontal: true,
                        embedding: blended_embedding(0, 0.95, 1, 0.31),
                    },
                    DetectedFaceObservation {
                        face_box: leo_box,
                        pixel_width: 120.0,
                        score: 0.92,
                        sharpness: 75.0,
                        frontal: true,
                        embedding: basis_embedding(2),
                    },
                    DetectedFaceObservation {
                        face_box: NormalizedFaceBox::new(0.75, 0.5, 0.15, 0.15),
                        pixel_width: 120.0,
                        score: 0.88,
                        sharpness: 60.0,
                        frontal: true,
                        embedding: basis_embedding(5),
                    },
                ],
            },
        )
        .expect("record analysis");

    assert_eq!(analysis.detected_face_count, 3);
    assert_eq!(analysis.retained_face_count, 2);
    assert_eq!(analysis.discarded_face_count, 1);

    let cached_faces = cache.list_cached_photo_faces(&p1.id).expect("list cached");
    assert_eq!(cached_faces.len(), 2);
    assert!(cached_faces.iter().any(|f| f.retained_student_ids == vec![mia.id.clone()]));
    assert!(cached_faces.iter().any(|f| f.retained_student_ids == vec![leo.id.clone()]));

    let p1_state = cache
        .get_cached_photo_state(&p1.id)
        .expect("state")
        .expect("p1 state exists");
    assert_eq!(p1_state.face_state, PhotoFaceState::Analysed);
    assert_eq!(p1_state.analysed_model.as_deref(), Some(DEFAULT_MODEL_ID));

    // Mark p2 unreadable with a reason.
    let p2_state = cache
        .mark_photo_unreadable(&vault, &p2.id, Some(DEFAULT_MODEL_ID), "Corrupt JPEG header")
        .expect("mark unreadable");
    assert_eq!(p2_state.face_state, PhotoFaceState::Unreadable);
    assert_eq!(
        p2_state.unreadable_reason.as_deref(),
        Some("Corrupt JPEG header")
    );

    // Record resumable job cursor at p2; derived progress must report 1 analysed, 1 unreadable, 1 pending (p3).
    let job = cache
        .upsert_local_face_job(UpsertLocalFaceJobInput {
            activity_id: activity.id.clone(),
            status: LocalFaceJobStatus::Paused,
            cursor_photo_id: Some(p2.id.clone()),
            message: Some("Paused by user".to_string()),
        })
        .expect("upsert job");
    assert_eq!(job.cursor_photo_id.as_deref(), Some(p2.id.as_str()));

    let progress = cache
        .derive_activity_job_progress(&vault, &activity.id, DEFAULT_MODEL_ID)
        .expect("progress");
    assert_eq!(progress.total_photos, 3);
    assert_eq!(progress.analysed_photos, 1);
    assert_eq!(progress.unreadable_photos, 1);
    assert_eq!(progress.completed_photos, 2);
    assert_eq!(progress.pending_photos, 1);
    assert_eq!(progress.next_photo_id.as_deref(), Some(p3.id.as_str()));

    // Adding another photo automatically updates derived progress without mutating job counters.
    let _p4 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "p4.jpg".to_string(),
            bytes: b"photo-4".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: Some("2026-10-10T09:03:00Z".to_string()),
        })
        .expect("p4");
    let updated_progress = cache
        .derive_activity_job_progress(&vault, &activity.id, DEFAULT_MODEL_ID)
        .expect("updated progress");
    assert_eq!(updated_progress.total_photos, 4);
    assert_eq!(updated_progress.pending_photos, 2);
    assert_eq!(updated_progress.next_photo_id.as_deref(), Some(p3.id.as_str()));

    // Opening the same face_cache.db for a second vault_id keeps all cached rows isolated.
    let other_vault_dir = TempDir::new().expect("other vault dir");
    let other_vault = Vault::create(&other_vault_dir.path().join("Vault2")).expect("vault 2");
    let other_cache = FaceCache::open_for_vault(&cache_db, &other_vault).expect("other cache");
    assert!(other_cache
        .list_cached_photo_faces(&p1.id)
        .expect("other list")
        .is_empty());
    assert!(other_cache
        .list_cached_enrolment_embeddings_for_student(&mia.id)
        .expect("other enrol")
        .is_empty());
}

#[test]
fn activity_evaluation_computes_clear_matches_top3_review_queue_respects_rejections_dismissals_tags_and_zero_consent() {
    use crate::vault::{
        AddFaceDismissalInput, AddFaceRejectionInput, PhotoTagSource, UpsertPhotoTagInput,
    };

    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(trash);

    let class = vault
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

    // Create 4 opted-in students to test ClearMatch AND top-3 ReviewQueue cap.
    let s1 = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Alice A".to_string(),
            short_name: "Alice".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("s1");
    let s2 = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Bob B".to_string(),
            short_name: "Bob".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("s2");
    let s3 = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Cara C".to_string(),
            short_name: "Cara".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("s3");
    let s4 = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Dan D".to_string(),
            short_name: "Dan".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("s4");

    // Also create a second class with zero consented students.
    let no_consent_class = vault
        .create_class(CreateClassInput {
            name: "K1 Cubs".to_string(),
            ..Default::default()
        })
        .expect("no consent class");
    let _u1 = vault
        .create_student(CreateStudentInput {
            class_id: no_consent_class.id.clone(),
            full_name: "Zoe Z".to_string(),
            short_name: "Zoe".to_string(),
            face_consent: Some(false),
            ..Default::default()
        })
        .expect("zoe");
    let empty_consent_activity = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: no_consent_class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Zero Consent".to_string(),
            activity_date: "2026-10-12".to_string(),
            category: Some(ActivityCategory::Ib),
            ..Default::default()
        })
        .expect("zero consent act");

    let activity = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Science Fair".to_string(),
            activity_date: "2026-10-12".to_string(),
            category: Some(ActivityCategory::Ib),
            ..Default::default()
        })
        .expect("activity");

    let p1 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "group.jpg".to_string(),
            bytes: b"group-photo".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: Some("2026-10-12T10:00:00Z".to_string()),
        })
        .expect("p1");

    let cache_db = cache_dir.path().join("face_cache.db");
    let mut cache = FaceCache::open_for_vault(&cache_db, &vault).expect("cache");

    // Zero rostered consented students -> empty suggestions and review queue immediately.
    let zero_eval = cache
        .evaluate_activity_faces(&vault, &empty_consent_activity.id, DEFAULT_MODEL_ID)
        .expect("zero consent eval");
    assert_eq!(zero_eval.consented_student_count, 0);
    assert!(zero_eval.suggestions.is_empty());
    assert!(zero_eval.review_queue.is_empty());

    // Enrol all 4 students with distinct gallery vectors:
    // Alice: axis 0
    // Bob:   blended(0: 0.72, 1: 0.69)
    // Cara:  blended(0: 0.70, 2: 0.71)
    // Dan:   blended(0: 0.68, 3: 0.73)
    // And Alice has a pure axis 10 vector too? No, let's keep Alice = axis 0,
    // and let's give Alice a second gallery vector at axis 10 so Face 1 at axis 10 is a ClearMatch
    // for Alice (sim 1.0 vs rival 0.0 -> margin 1.0 >= 0.30)!
    // Meanwhile Face 2 at axis 0 scores: Alice=1.0, Bob=0.72 (margin 0.28 < 0.30), Cara=0.70, Dan=0.68
    // -> ReviewQueue capped at top 3: [Alice, Bob, Cara]!
    let r_s1 = vault
        .add_enrolment_face_reference_from_bytes(
            &s1.id,
            "s1.jpg",
            b"s1-a",
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("r_s1");
    let r_s1_b = vault
        .add_enrolment_face_reference_from_bytes(
            &s1.id,
            "s1b.jpg",
            b"s1-b",
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("r_s1_b");
    let r_s2 = vault
        .add_enrolment_face_reference_from_bytes(
            &s2.id,
            "s2.jpg",
            b"s2",
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("r_s2");
    let r_s3 = vault
        .add_enrolment_face_reference_from_bytes(
            &s3.id,
            "s3.jpg",
            b"s3",
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("r_s3");
    let r_s4 = vault
        .add_enrolment_face_reference_from_bytes(
            &s4.id,
            "s4.jpg",
            b"s4",
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("r_s4");

    for (ref_id, emb) in [
        (&r_s1.id, basis_embedding(0)),
        (&r_s1_b.id, basis_embedding(10)),
        (&r_s2.id, blended_embedding(0, 0.72, 1, 0.69)),
        (&r_s3.id, blended_embedding(0, 0.70, 2, 0.71)),
        (&r_s4.id, blended_embedding(0, 0.68, 3, 0.73)),
    ] {
        cache
            .store_enrolment_embedding(
                &vault,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: ref_id.clone(),
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    embedding: emb,
                },
            )
            .expect("store enrol");
    }

    let clear_box = NormalizedFaceBox::new(0.05, 0.10, 0.20, 0.20);
    let ambiguous_box = NormalizedFaceBox::new(0.55, 0.10, 0.20, 0.20);

    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p1.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![
                    DetectedFaceObservation {
                        face_box: clear_box,
                        pixel_width: 120.0,
                        score: 0.96,
                        sharpness: 90.0,
                        frontal: true,
                        embedding: basis_embedding(10),
                    },
                    DetectedFaceObservation {
                        face_box: ambiguous_box,
                        pixel_width: 120.0,
                        score: 0.94,
                        sharpness: 85.0,
                        frontal: true,
                        embedding: basis_embedding(0),
                    },
                ],
            },
        )
        .expect("record analysis");

    let eval = cache
        .evaluate_activity_faces(&vault, &activity.id, DEFAULT_MODEL_ID)
        .expect("eval");
    assert_eq!(eval.consented_student_count, 4);
    assert_eq!(eval.suggestions.len(), 1);
    assert_eq!(eval.suggestions[0].student_id, s1.id);
    assert_eq!(eval.suggestions[0].photo_id, p1.id);
    assert!(eval.suggestions[0].margin >= 0.30);

    assert_eq!(eval.review_queue.len(), 1);
    assert_eq!(eval.review_queue[0].candidates.len(), 3);
    assert_eq!(eval.review_queue[0].candidates[0].student_id, s1.id);
    assert_eq!(eval.review_queue[0].candidates[1].student_id, s2.id);
    assert_eq!(eval.review_queue[0].candidates[2].student_id, s3.id);

    // Rejecting Alice on ambiguous_box (with a slightly shifted IoU >= 0.5 box) removes Alice from
    // that face's review candidates and pulls Dan into #3!
    let shifted_ambiguous = NormalizedFaceBox::new(0.56, 0.11, 0.20, 0.20);
    vault
        .add_face_rejection(AddFaceRejectionInput {
            photo_id: p1.id.clone(),
            student_id: s1.id.clone(),
            face_box: shifted_ambiguous,
        })
        .expect("add rejection");

    let eval_after_reject = cache
        .evaluate_activity_faces(&vault, &activity.id, DEFAULT_MODEL_ID)
        .expect("eval after reject");
    assert_eq!(eval_after_reject.suggestions.len(), 1);
    assert_eq!(eval_after_reject.review_queue.len(), 1);
    let cand_ids: Vec<&str> = eval_after_reject.review_queue[0]
        .candidates
        .iter()
        .map(|c| c.student_id.as_str())
        .collect();
    assert_eq!(cand_ids, vec![s2.id.as_str(), s3.id.as_str(), s4.id.as_str()]);

    // Dismissing ambiguous_box suppresses it from the review queue completely.
    vault
        .add_face_dismissal(AddFaceDismissalInput {
            photo_id: p1.id.clone(),
            face_box: shifted_ambiguous,
        })
        .expect("add dismissal");
    let eval_after_dismiss = cache
        .evaluate_activity_faces(&vault, &activity.id, DEFAULT_MODEL_ID)
        .expect("eval after dismiss");
    assert!(eval_after_dismiss.review_queue.is_empty());
    assert_eq!(eval_after_dismiss.suggestions.len(), 1);

    // Accepting the suggestion chip as a face-bound PhotoTag removes it from suggestions too.
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p1.id.clone(),
            student_id: s1.id.clone(),
            source: PhotoTagSource::FaceChip,
            face_box: Some(clear_box),
        })
        .expect("tag alice");
    let eval_after_tag = cache
        .evaluate_activity_faces(&vault, &activity.id, DEFAULT_MODEL_ID)
        .expect("eval after tag");
    assert!(eval_after_tag.suggestions.is_empty());
    assert!(eval_after_tag.review_queue.is_empty());
}

#[test]
fn model_version_rebuild_invalidation_opt_in_and_reference_resets_and_iou_reattachment() {
    use crate::face_matcher::GalleryAdmission;
    use crate::vault::{PhotoTagSource, UpsertPhotoTagInput};

    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(trash);

    let class = vault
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
    let mia = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".to_string(),
            short_name: "Mia".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("mia");
    let leo = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Leo Park".to_string(),
            short_name: "Leo".to_string(),
            face_consent: Some(false),
            ..Default::default()
        })
        .expect("leo");
    let sam = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Sam Wu".to_string(),
            short_name: "Sam".to_string(),
            face_consent: Some(false),
            ..Default::default()
        })
        .expect("sam");

    let activity = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Blocks".to_string(),
            activity_date: "2026-10-15".to_string(),
            category: Some(ActivityCategory::English),
            ..Default::default()
        })
        .expect("activity");

    let p1 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "blocks.jpg".to_string(),
            bytes: b"blocks-photo".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: None,
        })
        .expect("p1");

    let mut cache = FaceCache::open_for_vault(&cache_dir.path().join("face_cache.db"), &vault)
        .expect("cache");

    // 1. Enrol Mia under model v1 and analyse p1.
    let model_v1 = DEFAULT_MODEL_ID;
    let model_v2 = "yunet_2025+sface_v2";

    let mia_ref1 = vault
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia1.jpg",
            b"mia-1",
            NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
        )
        .expect("mia ref1");
    let res1 = cache
        .store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_ref1.id.clone(),
                model_id: model_v1.to_string(),
                embedding: basis_embedding(0),
            },
        )
        .expect("store mia ref1");
    assert_eq!(res1.gallery_admission, GalleryAdmission::Admit);

    let mia_box = NormalizedFaceBox::new(0.10, 0.10, 0.20, 0.20);
    let leo_old_box = NormalizedFaceBox::new(0.60, 0.10, 0.20, 0.20);
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p1.id.clone(),
                model_id: model_v1.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: mia_box,
                    pixel_width: 120.0,
                    score: 0.95,
                    sharpness: 85.0,
                    frontal: true,
                    embedding: basis_embedding(0),
                }],
            },
        )
        .expect("analyse v1");

    // 2. Adding a near-duplicate enrolment embedding (cosine >= 0.97) must NOT reset analysis.
    let mia_dup_ref = vault
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia_dup.jpg",
            b"mia-dup",
            NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
        )
        .expect("mia dup ref");
    let dup_res = cache
        .store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_dup_ref.id.clone(),
                model_id: model_v1.to_string(),
                embedding: blended_embedding(0, 0.99, 1, 0.10),
            },
        )
        .expect("store dup");
    assert_eq!(dup_res.gallery_admission, GalleryAdmission::SkipDuplicate);
    assert!(!dup_res.triggered_analysis_reset);
    assert_eq!(
        cache
            .get_cached_photo_state(&p1.id)
            .expect("state")
            .expect("exists")
            .face_state,
        PhotoFaceState::Analysed
    );

    // 3. Adding a genuinely distinct non-duplicate reference MUST reset activity analysis to pending.
    let mia_distinct_ref = vault
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia_side.jpg",
            b"mia-side",
            NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
        )
        .expect("mia distinct ref");
    let distinct_res = cache
        .store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_distinct_ref.id.clone(),
                model_id: model_v1.to_string(),
                embedding: basis_embedding(4),
            },
        )
        .expect("store distinct");
    assert_eq!(distinct_res.gallery_admission, GalleryAdmission::Admit);
    assert!(distinct_res.triggered_analysis_reset);
    assert_eq!(distinct_res.reset_activity_ids, vec![activity.id.clone()]);
    assert_eq!(distinct_res.reset_photo_count, 1);
    assert_eq!(
        cache
            .get_cached_photo_state(&p1.id)
            .expect("state")
            .expect("exists")
            .face_state,
        PhotoFaceState::Pending
    );

    // 4. Re-analyse under v1, then opt Leo in and confirm opt-in resets analysis again.
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p1.id.clone(),
                model_id: model_v1.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: mia_box,
                    pixel_width: 120.0,
                    score: 0.95,
                    sharpness: 85.0,
                    frontal: true,
                    embedding: basis_embedding(0),
                }],
            },
        )
        .expect("re-analyse v1");
    vault
        .set_student_face_consent(&leo.id, true)
        .expect("opt leo in");
    let opt_in_reset = cache
        .on_student_opt_in(&vault, &leo.id)
        .expect("opt in reset");
    assert_eq!(opt_in_reset.reset_activity_ids, vec![activity.id.clone()]);
    assert_eq!(opt_in_reset.reset_photo_count, 1);

    // 5. Scoring under model_v2 while model_v1 embeddings remain MUST be refused!
    assert!(cache
        .has_incompatible_model_embeddings(model_v2)
        .expect("incompatible check"));
    assert!(matches!(
        cache.evaluate_activity_faces(&vault, &activity.id, model_v2),
        Err(VaultError::Validation(_))
    ));
    assert!(matches!(
        cache.record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p1.id.clone(),
                model_id: model_v2.to_string(),
                faces: vec![],
            }
        ),
        Err(VaultError::Validation(_))
    ));

    // 6. Model rebuild reset clears incompatible embeddings, resets states/jobs, and unlocks v2.
    let rebuild = cache
        .reset_for_model_version(model_v2)
        .expect("reset for v2");
    assert_eq!(rebuild.active_model_id, model_v2);
    assert!(rebuild.deleted_photo_face_count >= 1);
    assert!(rebuild.deleted_enrolment_embedding_count >= 3);
    assert_eq!(cache.active_model_id().expect("meta").as_deref(), Some(model_v2));
    assert!(!cache
        .has_incompatible_model_embeddings(model_v2)
        .expect("clean after rebuild"));

    // Re-enrol Mia under v2.
    cache
        .store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_ref1.id.clone(),
                model_id: model_v2.to_string(),
                embedding: basis_embedding(7),
            },
        )
        .expect("re-enrol v2");

    // 7. IoU-based face re-attachment (IOU_MATCH = 0.5) during re-analysis:
    // - Mia has a FaceChip tag at mia_box -> shifted box has IoU > 0.5 -> re-attached & updated.
    // - Leo has a ReviewQueue tag at leo_old_box -> no matching face -> demoted to WasAFaceTag.
    // - Sam has a Manual tag without a face box -> untouched.
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p1.id.clone(),
            student_id: mia.id.clone(),
            source: PhotoTagSource::FaceChip,
            face_box: Some(mia_box),
        })
        .expect("tag mia");
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p1.id.clone(),
            student_id: leo.id.clone(),
            source: PhotoTagSource::ReviewQueue,
            face_box: Some(leo_old_box),
        })
        .expect("tag leo");
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p1.id.clone(),
            student_id: sam.id.clone(),
            source: PhotoTagSource::Manual,
            face_box: None,
        })
        .expect("tag sam");

    let shifted_mia_box = NormalizedFaceBox::new(0.11, 0.11, 0.20, 0.20);
    let reanalysis = cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p1.id.clone(),
                model_id: model_v2.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: shifted_mia_box,
                    pixel_width: 120.0,
                    score: 0.97,
                    sharpness: 92.0,
                    frontal: true,
                    embedding: basis_embedding(7),
                }],
            },
        )
        .expect("re-analyse v2");

    assert_eq!(reanalysis.reattached_tag_student_ids, vec![mia.id.clone()]);
    assert_eq!(reanalysis.demoted_tag_student_ids, vec![leo.id.clone()]);

    let tags = vault.list_photo_tags_for_photo(&p1.id).expect("tags");
    let mia_tag = tags.iter().find(|t| t.student_id == mia.id).expect("mia tag");
    assert_eq!(mia_tag.source, PhotoTagSource::FaceChip);
    assert_eq!(mia_tag.face_box, Some(shifted_mia_box));

    let leo_tag = tags.iter().find(|t| t.student_id == leo.id).expect("leo tag");
    assert_eq!(leo_tag.source, PhotoTagSource::WasAFaceTag);
    assert_eq!(leo_tag.face_box, None);

    let sam_tag = tags.iter().find(|t| t.student_id == sam.id).expect("sam tag");
    assert_eq!(sam_tag.source, PhotoTagSource::Manual);
    assert_eq!(sam_tag.face_box, None);

    // Evaluation under v2 succeeds cleanly now.
    let eval_v2 = cache
        .evaluate_activity_faces(&vault, &activity.id, model_v2)
        .expect("eval v2");
    assert_eq!(eval_v2.model_id, model_v2);
    assert!(eval_v2.suggestions.is_empty());
}

#[test]
fn local_and_post_sync_privacy_purge_removes_student_embeddings_and_preserves_other_students() {
    use std::sync::Mutex;

    use crate::vault::{
        install_bootstrap_snapshot_with_trash, AddFaceDismissalInput, AddFaceRejectionInput,
        PhotoTagSource, RemoteApplyContext, UpsertPhotoTagInput,
    };

    let mac_vault_dir = TempDir::new().expect("mac vault dir");
    let mac_cache_dir = TempDir::new().expect("mac cache dir");
    let ios_vault_dir = TempDir::new().expect("ios vault dir");
    let ios_cache_dir = TempDir::new().expect("ios cache dir");
    let snap_dir = TempDir::new().expect("snap dir");

    let mac_trash = Arc::new(FakeTrashAdapter::default());
    let mut mac = Vault::create(&mac_vault_dir.path().join("Vault"))
        .expect("create mac vault")
        .with_trash_adapter(mac_trash.clone());
    let mac_cache = Arc::new(Mutex::new(
        FaceCache::open_for_vault(&mac_cache_dir.path().join("mac_face_cache.db"), &mac)
            .expect("mac cache"),
    ));
    mac.set_face_cache(Some(mac_cache.clone()))
        .expect("attach mac cache");

    let class = mac
        .create_class(CreateClassInput {
            name: "K2 Bears".to_string(),
            ..Default::default()
        })
        .expect("class");
    let sem = mac
        .create_semester(CreateSemesterInput {
            name: "2026-27 Fall".to_string(),
            ..Default::default()
        })
        .expect("sem");
    let mia = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".to_string(),
            short_name: "Mia".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("mia");
    let leo = mac
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Leo Park".to_string(),
            short_name: "Leo".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("leo");
    let activity = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Garden Walk".to_string(),
            activity_date: "2026-10-20".to_string(),
            category: Some(ActivityCategory::Ib),
            ..Default::default()
        })
        .expect("activity");
    let photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "garden.jpg".to_string(),
            bytes: b"garden-photo".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: None,
        })
        .expect("photo");

    let mia_enrol = mac
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia.jpg",
            b"mia-enrol",
            NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
        )
        .expect("mia enrol");
    let leo_enrol = mac
        .add_enrolment_face_reference_from_bytes(
            &leo.id,
            "leo.jpg",
            b"leo-enrol",
            NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
        )
        .expect("leo enrol");

    let mia_box = NormalizedFaceBox::new(0.10, 0.10, 0.20, 0.20);
    let leo_box = NormalizedFaceBox::new(0.55, 0.10, 0.20, 0.20);
    let dismissed_box = NormalizedFaceBox::new(0.80, 0.10, 0.15, 0.15);

    // Record synced rejection + dismissal on Mac before bootstrapping iOS.
    mac.add_face_rejection(AddFaceRejectionInput {
        photo_id: photo.id.clone(),
        student_id: leo.id.clone(),
        face_box: mia_box,
    })
    .expect("rejection");
    mac.add_face_dismissal(AddFaceDismissalInput {
        photo_id: photo.id.clone(),
        face_box: dismissed_box,
    })
    .expect("dismissal");
    mac.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: photo.id.clone(),
        student_id: mia.id.clone(),
        source: PhotoTagSource::FaceChip,
        face_box: Some(mia_box),
    })
    .expect("mia tag");

    // Populate Mac's local FaceCache.
    {
        let mut cache = mac_cache.lock().expect("lock mac cache");
        cache
            .store_enrolment_embedding(
                &mac,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: mia_enrol.id.clone(),
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    embedding: basis_embedding(0),
                },
            )
            .expect("mac mia enrol");
        cache
            .store_enrolment_embedding(
                &mac,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: leo_enrol.id.clone(),
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    embedding: basis_embedding(1),
                },
            )
            .expect("mac leo enrol");
        cache
            .record_photo_analysis(
                &mut mac,
                RecordPhotoAnalysisInput {
                    photo_id: photo.id.clone(),
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    faces: vec![
                        DetectedFaceObservation {
                            face_box: mia_box,
                            pixel_width: 120.0,
                            score: 0.95,
                            sharpness: 80.0,
                            frontal: true,
                            embedding: basis_embedding(0),
                        },
                        DetectedFaceObservation {
                            face_box: leo_box,
                            pixel_width: 120.0,
                            score: 0.94,
                            sharpness: 82.0,
                            frontal: true,
                            embedding: basis_embedding(1),
                        },
                        DetectedFaceObservation {
                            face_box: dismissed_box,
                            pixel_width: 120.0,
                            score: 0.90,
                            sharpness: 70.0,
                            frontal: true,
                            embedding: basis_embedding(1),
                        },
                    ],
                },
            )
            .expect("mac analyse");
    }

    // Bootstrap iOS from Mac's VACUUM INTO snapshot and verify ZERO embeddings in snapshot/vault.
    let snap_path = snap_dir.path().join("bootstrap.db");
    let snap_meta = mac
        .create_bootstrap_snapshot(&snap_path)
        .expect("bootstrap snap");
    assert_no_biometric_tables_or_columns(&mac.root().join(VAULT_DB_FILENAME));
    assert_no_biometric_tables_or_columns(&snap_path);

    let ios_trash = Arc::new(FakeTrashAdapter::default());
    let mut ios = install_bootstrap_snapshot_with_trash(
        &ios_vault_dir.path().join("Vault"),
        &snap_path,
        &snap_meta.source_device_id,
        "MacBook",
        snap_meta.outbox_seq,
        ios_trash.clone(),
    )
    .expect("install ios");
    assert_no_biometric_tables_or_columns(&ios.root().join(VAULT_DB_FILENAME));

    let ios_cache = Arc::new(Mutex::new(
        FaceCache::open_for_vault(&ios_cache_dir.path().join("ios_face_cache.db"), &ios)
            .expect("ios cache"),
    ));
    ios.set_face_cache(Some(ios_cache.clone()))
        .expect("attach ios cache");

    // Populate iOS's independent local FaceCache for Mia and Leo.
    {
        let mut cache = ios_cache.lock().expect("lock ios cache");
        cache
            .store_enrolment_embedding(
                &ios,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: mia_enrol.id.clone(),
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    embedding: basis_embedding(0),
                },
            )
            .expect("ios mia enrol");
        cache
            .store_enrolment_embedding(
                &ios,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: leo_enrol.id.clone(),
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    embedding: basis_embedding(1),
                },
            )
            .expect("ios leo enrol");
        cache
            .record_photo_analysis(
                &mut ios,
                RecordPhotoAnalysisInput {
                    photo_id: photo.id.clone(),
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    faces: vec![
                        DetectedFaceObservation {
                            face_box: mia_box,
                            pixel_width: 120.0,
                            score: 0.95,
                            sharpness: 80.0,
                            frontal: true,
                            embedding: basis_embedding(0),
                        },
                        DetectedFaceObservation {
                            face_box: leo_box,
                            pixel_width: 120.0,
                            score: 0.94,
                            sharpness: 82.0,
                            frontal: true,
                            embedding: basis_embedding(1),
                        },
                        DetectedFaceObservation {
                            face_box: dismissed_box,
                            pixel_width: 120.0,
                            score: 0.90,
                            sharpness: 70.0,
                            frontal: true,
                            embedding: basis_embedding(1),
                        },
                    ],
                },
            )
            .expect("ios analyse");

        // Synced dismissal & Mia's face tag must be respected on iOS: only leo_box suggests Leo.
        let ios_eval = cache
            .evaluate_activity_faces(&ios, &activity.id, DEFAULT_MODEL_ID)
            .expect("ios eval");
        assert_eq!(ios_eval.suggestions.len(), 1);
        assert_eq!(ios_eval.suggestions[0].student_id, leo.id);
        assert_eq!(ios_eval.suggestions[0].face_box, leo_box);
        assert!(ios_eval.review_queue.is_empty());
    }

    // 1. Mac runs local Forget face data for Mia (leaving face_consent = true).
    //    Mac's attached FaceCache must AUTOMATICALLY purge Mia while keeping Leo intact!
    let forget_out = mac
        .forget_student_face_data(&mia.id)
        .expect("mac forget mia");
    assert_eq!(forget_out.deleted_reference_ids, vec![mia_enrol.id.clone()]);
    assert_eq!(forget_out.demoted_tag_count, 1);
    assert!(mac_trash.trashed_paths().is_empty());
    {
        let cache = mac_cache.lock().expect("lock mac cache");
        assert!(cache
            .list_cached_enrolment_embeddings_for_student(&mia.id)
            .expect("mac mia enrols")
            .is_empty());
        assert_eq!(
            cache
                .list_cached_enrolment_embeddings_for_student(&leo.id)
                .expect("mac leo enrols")
                .len(),
            1
        );
        let mac_faces = cache.list_cached_photo_faces(&photo.id).expect("mac faces");
        assert!(mac_faces
            .iter()
            .all(|f| !f.retained_student_ids.contains(&mia.id)));
        assert!(mac_faces
            .iter()
            .any(|f| f.retained_student_ids.contains(&leo.id)));
    }

    // Sync Mac -> iOS: iOS's attached FaceCache must AUTOMATICALLY purge Mia post-sync while keeping Leo!
    let ops_after_forget = mac
        .list_sync_outbox_since(snap_meta.outbox_seq)
        .expect("ops");
    let last_seq_1 = ops_after_forget.last().map(|o| o.seq).unwrap_or(snap_meta.outbox_seq);
    let apply_1 = ios
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: snap_meta.source_device_id.clone(),
                peer_device_name: "MacBook".to_string(),
                local_device_name: "iPhone".to_string(),
                local_pushed_seq_watermark: Some(0),
            },
            &ops_after_forget,
        )
        .expect("apply forget ops on ios");
    assert!(apply_1.face_purge_student_ids.contains(&mia.id));
    assert!(apply_1.deleted_face_reference_ids.contains(&mia_enrol.id));
    assert!(ios_trash.trashed_paths().is_empty());
    {
        let cache = ios_cache.lock().expect("lock ios cache");
        assert!(cache
            .list_cached_enrolment_embeddings_for_student(&mia.id)
            .expect("ios mia enrols")
            .is_empty());
        assert_eq!(
            cache
                .list_cached_enrolment_embeddings_for_student(&leo.id)
                .expect("ios leo enrols")
                .len(),
            1
        );
        let ios_faces = cache.list_cached_photo_faces(&photo.id).expect("ios faces");
        assert!(ios_faces
            .iter()
            .all(|f| !f.retained_student_ids.contains(&mia.id)));
        assert!(ios_faces
            .iter()
            .any(|f| f.retained_student_ids.contains(&leo.id)));
    }

    // 2. Mac revokes face_consent = false for Leo (and Mia) -> local purge + remote sync purge!
    mac.set_student_face_consent(&leo.id, false)
        .expect("revoke leo consent");
    mac.set_student_face_consent(&mia.id, false)
        .expect("revoke mia consent");
    {
        let cache = mac_cache.lock().expect("lock mac cache");
        assert!(cache
            .list_cached_enrolment_embeddings_for_student(&leo.id)
            .expect("mac leo enrols")
            .is_empty());
        assert!(cache
            .list_cached_photo_faces(&photo.id)
            .expect("mac faces")
            .is_empty());
    }

    let ops_after_revoke = mac.list_sync_outbox_since(last_seq_1).expect("revoke ops");
    let apply_2 = ios
        .apply_remote_ops(
            &RemoteApplyContext {
                peer_device_id: snap_meta.source_device_id.clone(),
                peer_device_name: "MacBook".to_string(),
                local_device_name: "iPhone".to_string(),
                local_pushed_seq_watermark: Some(0),
            },
            &ops_after_revoke,
        )
        .expect("apply revoke ops on ios");
    assert!(apply_2.face_purge_student_ids.contains(&leo.id));
    {
        let cache = ios_cache.lock().expect("lock ios cache");
        assert!(cache
            .list_cached_enrolment_embeddings_for_student(&leo.id)
            .expect("ios leo enrols")
            .is_empty());
        assert!(cache
            .list_cached_photo_faces(&photo.id)
            .expect("ios faces")
            .is_empty());
        let eval_after_revoke = cache
            .evaluate_activity_faces(&ios, &activity.id, DEFAULT_MODEL_ID)
            .expect("eval after revoke");
        assert_eq!(eval_after_revoke.consented_student_count, 0);
        assert!(eval_after_revoke.suggestions.is_empty());
        assert!(eval_after_revoke.review_queue.is_empty());
    }
}

#[test]
fn standalone_reconcile_photo_ref_admission_and_validation_guards() {
    use std::sync::Mutex;

    use crate::face_matcher::GalleryAdmission;
    use crate::vault::ApplySyncOpsResult;

    let vault_dir = TempDir::new().expect("vault dir");
    let other_vault_dir = TempDir::new().expect("other vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(trash);
    let other_vault = Vault::create(&other_vault_dir.path().join("Other")).expect("other vault");

    let other_cache = Arc::new(Mutex::new(
        FaceCache::open_for_vault(&cache_dir.path().join("other.db"), &other_vault)
            .expect("other cache"),
    ));
    // Attaching a FaceCache belonging to a different vault_id must be refused.
    assert!(matches!(
        vault.set_face_cache(Some(other_cache)),
        Err(VaultError::Validation(_))
    ));

    let class = vault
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
    let mia = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".to_string(),
            short_name: "Mia".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("mia");
    let activity = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Music".to_string(),
            activity_date: "2026-10-21".to_string(),
            category: Some(ActivityCategory::English),
            ..Default::default()
        })
        .expect("activity");
    let p1 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "m1.jpg".to_string(),
            bytes: b"music-1".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: None,
        })
        .expect("p1");

    // Standalone (unattached) FaceCache.
    let mut cache = FaceCache::open_for_vault(&cache_dir.path().join("standalone.db"), &vault)
        .expect("standalone cache");

    // Invalid embedding lengths / NaN / zero-norm must be refused.
    let mia_enrol = vault
        .add_enrolment_face_reference_from_bytes(
            &mia.id,
            "mia.jpg",
            b"mia-bytes",
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("enrol");
    assert!(matches!(
        cache.store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_enrol.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                embedding: vec![1.0; 64],
            }
        ),
        Err(VaultError::Validation(_))
    ));
    assert!(matches!(
        cache.store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_enrol.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                embedding: vec![0.0; EMBEDDING_DIM],
            }
        ),
        Err(VaultError::Validation(_))
    ));

    // Store valid enrolment embedding and analyse p1.
    cache
        .store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: mia_enrol.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                embedding: basis_embedding(0),
            },
        )
        .expect("valid enrol");
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p1.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
                    pixel_width: 120.0,
                    score: 0.95,
                    sharpness: 88.0,
                    frontal: true,
                    embedding: basis_embedding(0),
                }],
            },
        )
        .expect("analyse p1");

    // Photo-backed reference admission: near-duplicate does NOT reset, distinct DOES reset.
    let dup_photo_ref = vault
        .add_photo_face_reference(AddPhotoFaceReferenceInput {
            student_id: mia.id.clone(),
            photo_id: p1.id.clone(),
            face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
        })
        .expect("photo ref");
    let dup_admission = cache
        .on_photo_reference_added(
            &vault,
            &mia.id,
            &dup_photo_ref.id,
            &blended_embedding(0, 0.99, 1, 0.05),
            DEFAULT_MODEL_ID,
        )
        .expect("dup photo admission");
    assert_eq!(dup_admission.gallery_admission, GalleryAdmission::SkipDuplicate);
    assert!(!dup_admission.triggered_analysis_reset);
    assert_eq!(
        cache
            .get_cached_photo_state(&p1.id)
            .expect("state")
            .expect("exists")
            .face_state,
        PhotoFaceState::Analysed
    );

    let distinct_admission = cache
        .on_photo_reference_added(
            &vault,
            &mia.id,
            &dup_photo_ref.id,
            &basis_embedding(9),
            DEFAULT_MODEL_ID,
        )
        .expect("distinct photo admission");
    assert_eq!(distinct_admission.gallery_admission, GalleryAdmission::Admit);
    assert!(distinct_admission.triggered_analysis_reset);
    assert_eq!(
        cache
            .get_cached_photo_state(&p1.id)
            .expect("state")
            .expect("exists")
            .face_state,
        PhotoFaceState::Pending
    );

    // Run Forget face data without an attached FaceCache, then verify standalone reconcile_after_sync
    // / reconcile_privacy_with_vault purges every cached embedding for Mia.
    vault.forget_student_face_data(&mia.id).expect("forget mia");
    let purge = cache
        .reconcile_after_sync(&vault, &ApplySyncOpsResult::default())
        .expect("standalone reconcile");
    assert_eq!(purge.purged_student_ids, vec![mia.id.clone()]);
    assert_eq!(purge.deleted_photo_face_count, 1);
    assert_eq!(purge.deleted_enrolment_embedding_count, 1);
    assert!(cache.list_cached_photo_faces(&p1.id).expect("faces").is_empty());
    assert!(cache
        .list_cached_enrolment_embeddings_for_student(&mia.id)
        .expect("enrols")
        .is_empty());

    // Delete photo without attached FaceCache -> reconcile_privacy_with_vault cleans orphaned state.
    vault.delete_classroom_photo(&p1.id).expect("delete p1");
    let orphan_cleanup = cache
        .reconcile_privacy_with_vault(&vault)
        .expect("orphan cleanup");
    assert_eq!(orphan_cleanup.deleted_orphaned_photo_state_count, 1);
    assert!(cache.get_cached_photo_state(&p1.id).expect("state").is_none());
}

#[test]
fn review_regressions_purge_shared_face_removed_roster_model_consistency_and_lifecycle() {
    use crate::vault::{PhotoFaceState, PhotoTagSource, UpsertPhotoTagInput};
    use std::sync::Mutex;

    let dir = tempfile::tempdir().expect("tempdir");
    let vault_root = dir.path().join("vault");
    let mut vault = Vault::create(&vault_root)
        .expect("create vault")
        .with_trash_adapter(Arc::new(crate::vault::trash::FakeTrashAdapter::new()));
    let cache_path = dir.path().join("face_cache_regressions.db");
    let cache_arc = Arc::new(Mutex::new(
        FaceCache::open_for_vault(&cache_path, &vault).expect("open face cache"),
    ));
    vault = vault
        .with_face_cache(cache_arc.clone())
        .expect("attach face cache");

    // Spec #9: Dangling symlink leaf pointing inside vault_root must be rejected by FaceCache::open.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let dangling_link = dir.path().join("dangling_face_cache.db");
        symlink(vault_root.join("leaked_cache.db"), &dangling_link).expect("create dangling symlink");
        assert!(matches!(
            FaceCache::open_for_vault(&dangling_link, &vault),
            Err(VaultError::Validation(_))
        ));
    }

    let class = vault
        .create_class(CreateClassInput {
            name: "Sunbeam".into(),
            academic_year: None,
            coverage_radar_target: None,
        })
        .expect("class");
    let sem = vault
        .create_semester(CreateSemesterInput {
            name: "Fall".into(),
            start_date: Some("2026-09-01".into()),
            end_date: Some("2026-12-15".into()),
        })
        .expect("sem");
    let leo = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Leo Chen".into(),
            short_name: "Leo".into(),
            aliases: vec![],
            pronouns: None,
            avatar_color: None,
            face_consent: Some(true),
        })
        .expect("leo");
    let mia = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Wong".into(),
            short_name: "Mia".into(),
            aliases: vec![],
            pronouns: None,
            avatar_color: None,
            face_consent: Some(true),
        })
        .expect("mia");

    let act1 = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Painting".into(),
            activity_date: "2026-09-10".into(),
            ..Default::default()
        })
        .expect("act1");
    let act2 = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Blocks".into(),
            activity_date: "2026-09-11".into(),
            ..Default::default()
        })
        .expect("act2");
    vault
        .update_activity_roster(&act2.id, &[leo.id.clone()])
        .expect("set act2 roster");

    let p1 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act1.id.clone()),
            filename: "p1.jpg".into(),
            bytes: b"photo-one".to_vec(),
            captured_at: None,
        })
        .expect("p1");

    let box1 = NormalizedFaceBox {
        x: 0.1,
        y: 0.1,
        w: 0.2,
        h: 0.2,
    };
    let leo_ref = vault
        .add_photo_face_reference(AddPhotoFaceReferenceInput {
            student_id: leo.id.clone(),
            photo_id: p1.id.clone(),
            face_box: box1,
        })
        .expect("leo photo ref");
    let mia_enrol = vault
        .add_enrolment_face_reference_from_bytes(&mia.id, "mia.jpg", b"mia-face", box1)
        .expect("mia enrol");

    // Store Mia's enrolment embedding under model_v1 (sets active_model_id = model_v1).
    let mut shared_vec = vec![0.0_f32; 128];
    shared_vec[0] = 1.0;
    let mut mia_vec = vec![0.0_f32; 128];
    mia_vec[0] = 0.8;
    mia_vec[1] = 0.6; // cosine 0.8 >= FLOOR (0.60) with shared_vec

    // Pre-create extra fixtures before locking cache_arc (Vault methods lock attached face_cache).
    let leo_enrol = vault
        .add_enrolment_face_reference_from_bytes(&leo.id, "leo.jpg", b"leo-face", box1)
        .expect("leo enrol");
    let p_unassigned = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: None,
            filename: "unassigned.jpg".into(),
            bytes: b"unassigned".to_vec(),
            captured_at: None,
        })
        .expect("p_unassigned");

    {
        let mut cache = cache_arc.lock().unwrap();
        cache
            .store_enrolment_embedding(
                &vault,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: mia_enrol.id.clone(),
                    model_id: "cubby-face-v1".into(),
                    embedding: mia_vec.clone(),
                },
            )
            .expect("store mia enrol v1");

        // Spec #3: Storing another student's enrolment under a different model_id must fail.
        let mismatch = cache.store_enrolment_embedding(
            &vault,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: leo_enrol.id.clone(),
                model_id: "cubby-face-v2".into(),
                embedding: shared_vec.clone(),
            },
        );
        assert!(matches!(mismatch, Err(VaultError::Validation(_))));

        // Spec #3: record_photo_analysis with empty galleries and mismatched model_id must fail.
        let empty_gal_mismatch = cache.record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p_unassigned.id.clone(),
                model_id: "cubby-face-v2".into(),
                faces: vec![],
            },
        );
        assert!(matches!(empty_gal_mismatch, Err(VaultError::Validation(_))));

        // Analyse p1: face 0 backs Leo's photo_ref AND tentatively matches Mia (>= 0.60).
        cache
            .record_photo_analysis(
                &mut vault,
                RecordPhotoAnalysisInput {
                    photo_id: p1.id.clone(),
                    model_id: "cubby-face-v1".into(),
                    faces: vec![DetectedFaceObservation {
                        face_box: NormalizedFaceBox {
                            x: 0.1,
                            y: 0.1,
                            w: 0.2,
                            h: 0.2,
                        },
                        pixel_width: 120.0,
                        score: 0.95,
                        sharpness: 60.0,
                        frontal: true,
                        embedding: shared_vec.clone(),
                    }],
                },
            )
            .expect("analyse p1");

        // Spec #1: Purging Mia must NOT delete Leo's photo-backed Reference Gallery face!
        let mia_purge = cache.purge_student(&mia.id).expect("purge mia");
        assert_eq!(mia_purge.purged_student_ids, vec![mia.id.clone()]);
        let remaining_faces = cache.list_cached_photo_faces(&p1.id).expect("p1 faces");
        assert_eq!(remaining_faces.len(), 1);
        assert_eq!(remaining_faces[0].retained_student_ids, vec![leo.id.clone()]);
    }
    vault.delete_face_reference(&leo_enrol.id).expect("clean leo enrol");
    vault.delete_classroom_photo(&p_unassigned.id).expect("del unassigned");

    // Standards #1 & Spec #2: Tag Mia on p1, remove Mia from act1's roster (preserving her tag),
    // then re-run record_photo_analysis -> must re-attach atomically without Validation error.
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p1.id.clone(),
            student_id: mia.id.clone(),
            source: PhotoTagSource::FaceChip,
            face_box: Some(NormalizedFaceBox {
                x: 0.1,
                y: 0.1,
                w: 0.2,
                h: 0.2,
            }),
        })
        .expect("tag mia");
    vault
        .update_activity_roster(&act1.id, &[leo.id.clone()])
        .expect("remove mia from roster");
    {
        let mut cache = cache_arc.lock().unwrap();
        let reanalysed = cache
            .record_photo_analysis(
                &mut vault,
                RecordPhotoAnalysisInput {
                    photo_id: p1.id.clone(),
                    model_id: "cubby-face-v1".into(),
                    faces: vec![DetectedFaceObservation {
                        face_box: NormalizedFaceBox {
                            x: 0.11,
                            y: 0.11,
                            w: 0.2,
                            h: 0.2,
                        },
                        pixel_width: 120.0,
                        score: 0.96,
                        sharpness: 65.0,
                        frontal: true,
                        embedding: shared_vec.clone(),
                    }],
                },
            )
            .expect("re-analyse p1 after roster removal");
        assert_eq!(reanalysed.reattached_tag_student_ids, vec![mia.id.clone()]);

        // Spec #15: reset_for_model_version with the SAME model_id must NOT reset photos
        // already analysed under that model_id.
        let noop_reset = cache
            .reset_for_model_version("cubby-face-v1")
            .expect("noop model reset");
        assert_eq!(noop_reset.reset_photo_state_count, 0);
    }

    // Spec #10: Moving p1 to act2 must preserve Leo's photo-backed Reference Gallery face!
    vault
        .move_classroom_photo(&p1.id, Some(&act2.id))
        .expect("move p1 to act2");
    {
        let mut cache = cache_arc.lock().unwrap();
        let faces_after_move = cache.list_cached_photo_faces(&p1.id).expect("faces after move");
        assert_eq!(faces_after_move.len(), 1);
        assert_eq!(
            cache.get_cached_photo_state(&p1.id).expect("state").unwrap().face_state,
            PhotoFaceState::Pending
        );

        // Create a local_face_job for act2, then delete act2 -> job must be deleted!
        cache
            .upsert_local_face_job(UpsertLocalFaceJobInput {
                activity_id: act2.id.clone(),
                status: LocalFaceJobStatus::Running,
                cursor_photo_id: Some(p1.id.clone()),
                message: None,
            })
            .expect("upsert job");
    }
    vault.delete_photo_activity(&act2.id).expect("delete act2");
    {
        let cache = cache_arc.lock().unwrap();
        assert!(cache.get_local_face_job(&act2.id).expect("job gone").is_none());
        // Leo's photo-backed ref face is still preserved on unassigned p1!
        assert_eq!(cache.list_cached_photo_faces(&p1.id).expect("faces").len(), 1);
    }

    // Spec #17: Deleting Leo's photo-backed face_reference cleans up its cached link & orphaned face.
    let leo_ref2 = vault
        .add_enrolment_face_reference_from_bytes(&leo.id, "leo2.jpg", b"leo-face-2", box1)
        .expect("leo enrol 2");
    vault
        .delete_face_reference(&leo_ref.id)
        .expect("delete leo photo ref");
    {
        let cache = cache_arc.lock().unwrap();
        assert!(
            cache.list_cached_photo_faces(&p1.id).expect("faces").is_empty(),
            "deleting photo-backed reference must prune its orphaned cached_photo_faces row"
        );
    }
    vault.delete_face_reference(&leo_ref2.id).expect("cleanup leo ref2");

    // Standards #3: Deleting a photo that holds a student's last face_reference purges student.
    let p2 = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act1.id.clone()),
            filename: "p2.jpg".into(),
            bytes: b"photo-two".to_vec(),
            captured_at: None,
        })
        .expect("p2");
    let _leo_last_ref = vault
        .add_photo_face_reference(AddPhotoFaceReferenceInput {
            student_id: leo.id.clone(),
            photo_id: p2.id.clone(),
            face_box: NormalizedFaceBox {
                x: 0.2,
                y: 0.2,
                w: 0.2,
                h: 0.2,
            },
        })
        .expect("leo last ref");
    vault.delete_classroom_photo(&p2.id).expect("delete p2");
    assert!(vault
        .list_face_references_for_student(&leo.id)
        .expect("refs")
        .is_empty());
}

#[test]
fn face_cache_migrates_v1_table_to_v2_with_pixel_width_default() {
    let vault_dir = TempDir::new().expect("vault temp dir");
    let cache_dir = TempDir::new().expect("cache temp dir");
    let vault_root = vault_dir.path().join("Vault");
    let vault = Vault::create(&vault_root).expect("create vault");
    let vault_id = vault.sync_meta().expect("meta").vault_id;
    let cache_db = cache_dir.path().join("legacy_v1_face_cache.db");

    // Create a legacy v1 FaceCache database without the `pixel_width` column.
    {
        let conn = Connection::open(&cache_db).expect("open raw sqlite");
        conn.execute_batch(
            "CREATE TABLE face_cache_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);
             INSERT INTO face_cache_migrations (version, applied_at) VALUES (1, '2026-01-01T00:00:00Z');",
        )
        .expect("seed migrations table");
        conn.execute_batch(super::FACE_CACHE_SCHEMA_V1_SQL)
            .expect("seed v1 schema");
        let emb_blob = vec![0u8; super::EMBEDDING_BLOB_BYTES];
        conn.execute(
            "INSERT INTO cached_photo_faces (
                 id, vault_id, photo_id, content_sha256,
                 box_x, box_y, box_w, box_h,
                 score, sharpness, frontal, model_id, embedding, created_at
             ) VALUES ('f1', ?1, 'p1', 'sha1', 0.1, 0.1, 0.2, 0.2, 0.95, 80.0, 1, 'm1', ?2, '2026-01-01T00:00:00Z')",
            rusqlite::params![vault_id, emb_blob],
        )
        .expect("insert legacy row");
    }

    let cache = FaceCache::open_for_vault(&cache_db, &vault).expect("migrate v1 -> v2");
    assert_eq!(cache.migration_version().expect("version"), 2);
    let faces = cache.list_cached_photo_faces("p1").expect("read migrated row");
    assert_eq!(faces.len(), 1);
    assert_eq!(faces[0].pixel_width, 0.0);
}

#[test]
fn face_cache_disk_size_bytes_and_clear_local_face_cache_compacts_without_touching_vault() {
    let vault_dir = TempDir::new().expect("vault temp dir");
    let cache_dir = TempDir::new().expect("cache temp dir");
    let vault_root = vault_dir.path().join("Vault");
    let mut vault = Vault::create(&vault_root).expect("create vault");
    let cache_db = cache_dir.path().join("face_cache.db");
    let cache_arc =
        std::sync::Arc::new(std::sync::Mutex::new(FaceCache::open_for_vault(&cache_db, &vault).expect("open cache")));
    vault
        .set_face_cache(Some(cache_arc.clone()))
        .expect("attach cache");

    let class = vault
        .create_class(CreateClassInput {
            name: "Sunflowers".into(),
            academic_year: Some("2026".into()),
            coverage_radar_target: None,
        })
        .expect("create class");
    let sem = vault
        .create_semester(CreateSemesterInput {
            name: "Spring 2026".into(),
            start_date: Some("2026-02-01".into()),
            end_date: Some("2026-06-30".into()),
        })
        .expect("create semester");
    let mut mia = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Mia Chen".into(),
            short_name: "Mia".into(),
            ..Default::default()
        })
        .expect("create mia");
    mia = vault
        .update_student(crate::vault::UpdateStudentInput {
            id: mia.id.clone(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("opt in mia");
    let act = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Painting".into(),
            activity_date: "2026-03-10".into(),
            ..Default::default()
        })
        .expect("create activity");
    let box1 = NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2);
    let enrol = vault
        .add_enrolment_face_reference_from_bytes(&mia.id, "mia.jpg", b"mia-enrolment", box1)
        .expect("add enrolment ref");

    let mut photo_ids = Vec::new();
    for idx in 0..40 {
        let p = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: format!("img-{idx:02}.jpg"),
                bytes: format!("photo-payload-{idx}").into_bytes(),
                captured_at: None,
            })
            .expect("import photo");
        photo_ids.push(p.id);
    }

    let mut vec_a = vec![0.0_f32; 128];
    vec_a[0] = 1.0;

    let size_before = {
        let mut cache = cache_arc.lock().unwrap();
        cache
            .store_enrolment_embedding(
                &vault,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: enrol.id.clone(),
                    model_id: "cubby-face-v1".into(),
                    embedding: vec_a.clone(),
                },
            )
            .expect("store enrolment embedding");
        for photo_id in &photo_ids {
            cache
                .record_photo_analysis(
                    &mut vault,
                    RecordPhotoAnalysisInput {
                        photo_id: photo_id.clone(),
                        model_id: "cubby-face-v1".into(),
                        faces: vec![
                            DetectedFaceObservation {
                                face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
                                score: 0.98,
                                sharpness: 90.0,
                                frontal: true,
                                pixel_width: 120.0,
                                embedding: vec_a.clone(),
                            },
                            DetectedFaceObservation {
                                face_box: NormalizedFaceBox::new(0.5, 0.2, 0.2, 0.2),
                                score: 0.95,
                                sharpness: 85.0,
                                frontal: true,
                                pixel_width: 110.0,
                                embedding: vec_a.clone(),
                            },
                        ],
                    },
                )
                .expect("record analysis");
        }
        cache
            .upsert_local_face_job(UpsertLocalFaceJobInput {
                activity_id: act.id.clone(),
                status: LocalFaceJobStatus::Completed,
                cursor_photo_id: photo_ids.last().cloned(),
                message: Some("done".into()),
            })
            .expect("upsert job");

        let disk_bytes = cache.disk_size_bytes().expect("disk_size_bytes");
        // Must match .db + -wal + -shm on disk and be meaningfully populated.
        let manual_bytes = [
            cache_db.clone(),
            {
                let mut s = cache_db.as_os_str().to_os_string();
                s.push("-wal");
                std::path::PathBuf::from(s)
            },
            {
                let mut s = cache_db.as_os_str().to_os_string();
                s.push("-shm");
                std::path::PathBuf::from(s)
            },
        ]
        .iter()
        .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .sum::<u64>();
        assert_eq!(disk_bytes, manual_bytes);
        assert!(disk_bytes > 50_000, "expected populated cache > 50KB, got {disk_bytes}");
        disk_bytes
    };

    let outbox_before = vault.latest_outbox_seq().expect("outbox before");

    let cleared = vault
        .clear_local_face_cache()
        .expect("clear_local_face_cache");
    assert_eq!(cleared.deleted_photo_face_count, 80);
    assert_eq!(cleared.deleted_enrolment_embedding_count, 1);
    assert_eq!(cleared.deleted_photo_state_count, 40);
    assert_eq!(cleared.deleted_job_count, 1);
    assert_eq!(cleared.bytes_before, size_before);
    assert!(
        cleared.bytes_after < cleared.bytes_before,
        "VACUUM should compact face_cache.db: before={}, after={}",
        cleared.bytes_before,
        cleared.bytes_after
    );
    assert_eq!(
        cleared.bytes_reclaimed,
        cleared.bytes_before - cleared.bytes_after
    );

    // Zero impact on vault.db, sync_outbox, face_consent, or Reference Galleries.
    assert_eq!(vault.latest_outbox_seq().expect("outbox after"), outbox_before);
    assert!(vault.get_student(&mia.id).expect("mia").face_consent);
    assert_eq!(
        vault
            .list_face_references_for_student(&mia.id)
            .expect("refs")
            .len(),
        1
    );

    // Cache tables for this vault must all be empty.
    let cache = cache_arc.lock().unwrap();
    assert!(cache.list_cached_photo_faces(&photo_ids[0]).expect("faces").is_empty());
    assert!(cache.get_cached_enrolment_embedding(&enrol.id).expect("enrol").is_none());
    assert!(cache.get_cached_photo_state(&photo_ids[0]).expect("state").is_none());
    assert!(cache.get_local_face_job(&act.id).expect("job").is_none());
}

#[test]
fn derive_activity_job_progress_skips_offloaded_and_pruned_photos() {
    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(trash);

    let cls = vault
        .create_class(CreateClassInput {
            name: "K2 Bears".to_string(),
            ..Default::default()
        })
        .expect("class");
    let sem = vault
        .create_semester(CreateSemesterInput {
            name: "2025-26 Fall".to_string(),
            ..Default::default()
        })
        .expect("sem");
    let act = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem.id.clone(),
            name: "Autumn Leaves".to_string(),
            activity_date: "2025-10-12".to_string(),
            ..Default::default()
        })
        .expect("activity");

    let p_avail = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "avail.jpg".to_string(),
            bytes: b"available-photo-bytes".to_vec(),
            activity_id: Some(act.id.clone()),
            captured_at: Some("2025-10-12T09:00:00Z".to_string()),
        })
        .expect("p_avail");
    let p_offloaded = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "offloaded.jpg".to_string(),
            bytes: b"offloaded-photo-bytes".to_vec(),
            activity_id: Some(act.id.clone()),
            captured_at: Some("2025-10-12T09:01:00Z".to_string()),
        })
        .expect("p_offloaded");
    let p_pruned = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "pruned.jpg".to_string(),
            bytes: b"pruned-photo-bytes".to_vec(),
            activity_id: Some(act.id.clone()),
            captured_at: Some("2025-10-12T09:02:00Z".to_string()),
        })
        .expect("p_pruned");

    // Simulate mobile offload on p_offloaded (file removed locally, DB unchanged)
    // and Vault-wide pruning on p_pruned (`file_pruned = 1` + file removed).
    std::fs::remove_file(vault.root().join(&p_offloaded.relative_path)).expect("unlink offloaded");
    std::fs::remove_file(vault.root().join(&p_pruned.relative_path)).expect("unlink pruned");
    vault
        .conn
        .execute(
            "UPDATE classroom_photos SET file_pruned = 1 WHERE id = ?1",
            rusqlite::params![p_pruned.id],
        )
        .expect("mark pruned");

    let cache_db = cache_dir.path().join("face_cache.db");
    let mut cache = FaceCache::open_for_vault(&cache_db, &vault).expect("open cache");
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p_avail.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![],
            },
        )
        .expect("analyse p_avail");

    let progress = cache
        .derive_activity_job_progress(&vault, &act.id, DEFAULT_MODEL_ID)
        .expect("derive progress");
    assert_eq!(progress.total_photos, 1);
    assert_eq!(progress.analysed_photos, 1);
    assert_eq!(progress.completed_photos, 1);
    assert_eq!(progress.pending_photos, 0);
    assert!(progress.next_photo_id.is_none());

    // Adding a newly available photo makes ONLY that available photo pending.
    let p_new = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "new.jpg".to_string(),
            bytes: b"new-photo-bytes".to_vec(),
            activity_id: Some(act.id.clone()),
            captured_at: Some("2025-10-12T09:03:00Z".to_string()),
        })
        .expect("p_new");
    let progress2 = cache
        .derive_activity_job_progress(&vault, &act.id, DEFAULT_MODEL_ID)
        .expect("derive progress 2");
    assert_eq!(progress2.total_photos, 2);
    assert_eq!(progress2.analysed_photos, 1);
    assert_eq!(progress2.pending_photos, 1);
    assert_eq!(progress2.next_photo_id.as_deref(), Some(p_new.id.as_str()));
}

#[test]
fn reconcile_post_sync_skips_unhydrated_photo_references_for_offloaded_or_pruned_photos() {
    use crate::vault::AddPhotoFaceReferenceInput;

    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(trash);

    let cls = vault
        .create_class(CreateClassInput {
            name: "K2 Bears".to_string(),
            ..Default::default()
        })
        .expect("class");
    let mia = vault
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Maya Chen".to_string(),
            short_name: "Maya".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("student");
    let sem_old = vault
        .create_semester(CreateSemesterInput {
            name: "2025-26 Fall".to_string(),
            ..Default::default()
        })
        .expect("sem old");
    let sem_cur = vault
        .create_semester(CreateSemesterInput {
            name: "2026-27 Fall".to_string(),
            ..Default::default()
        })
        .expect("sem cur");
    let act_old = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_old.id.clone(),
            name: "Old Activity".to_string(),
            activity_date: "2025-10-12".to_string(),
            ..Default::default()
        })
        .expect("act old");
    let act_cur = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_cur.id.clone(),
            name: "Current Activity".to_string(),
            activity_date: "2026-10-12".to_string(),
            ..Default::default()
        })
        .expect("act cur");

    let p_old = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "old-ref.jpg".to_string(),
            bytes: b"old-ref-bytes".to_vec(),
            activity_id: Some(act_old.id.clone()),
            captured_at: None,
        })
        .expect("p_old");
    let p_cur = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "cur.jpg".to_string(),
            bytes: b"cur-bytes".to_vec(),
            activity_id: Some(act_cur.id.clone()),
            captured_at: None,
        })
        .expect("p_cur");

    // Add a photo-backed face_reference pointing to p_old, then offload p_old from disk.
    let _fref = vault
        .add_photo_face_reference(AddPhotoFaceReferenceInput {
            student_id: mia.id.clone(),
            photo_id: p_old.id.clone(),
            face_box: NormalizedFaceBox {
                x: 0.2,
                y: 0.2,
                w: 0.3,
                h: 0.3,
            },
        })
        .expect("add photo face ref");
    std::fs::remove_file(vault.root().join(&p_old.relative_path)).expect("offload p_old");

    let cache_db = cache_dir.path().join("face_cache.db");
    let mut cache = FaceCache::open_for_vault(&cache_db, &vault).expect("open cache");
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p_cur.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![],
            },
        )
        .expect("analyse p_cur");
    cache
        .upsert_local_face_job(UpsertLocalFaceJobInput {
            activity_id: act_cur.id.clone(),
            status: LocalFaceJobStatus::Completed,
            cursor_photo_id: None,
            message: None,
        })
        .expect("complete job");

    // Reconcile must NOT reset act_cur because the unhydrated photo reference points to an offloaded photo.
    let _ = crate::face_analysis::reconcile_face_cache(&vault, &mut cache, None).expect("reconcile");
    let cur_state = cache
        .get_cached_photo_state(&p_cur.id)
        .expect("state")
        .expect("some state");
    assert_eq!(cur_state.face_state, PhotoFaceState::Analysed);
    assert_eq!(
        cache
            .get_local_face_job(&act_cur.id)
            .expect("job")
            .expect("some job")
            .status,
        LocalFaceJobStatus::Completed
    );
}

#[test]
fn activity_evaluation_suppresses_faces_accounted_for_by_unbound_manual_tags() {
    use crate::vault::{PhotoTagSource, UpsertPhotoTagInput};

    let vault_dir = TempDir::new().expect("vault dir");
    let cache_dir = TempDir::new().expect("cache dir");
    let trash = Arc::new(FakeTrashAdapter::default());
    let mut vault = Vault::create(&vault_dir.path().join("Vault"))
        .expect("create vault")
        .with_trash_adapter(trash);

    let class = vault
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

    // Four consented students with distinct reference directions.
    let taylen = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Taylen Xu".to_string(),
            short_name: "Taylen".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("taylen");
    let isaac = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Isaac I".to_string(),
            short_name: "Isaac".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("isaac");
    let ryan = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Ryan R".to_string(),
            short_name: "Ryan".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("ryan");
    let maya = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Maya M".to_string(),
            short_name: "Maya".to_string(),
            face_consent: Some(true),
            ..Default::default()
        })
        .expect("maya");
    // Unconsented student (no embeddings) for single-face portrait test.
    let unconsented = vault
        .create_student(CreateStudentInput {
            class_id: class.id.clone(),
            full_name: "Unconsented U".to_string(),
            short_name: "Unconsented".to_string(),
            face_consent: Some(false),
            ..Default::default()
        })
        .expect("unconsented");

    let activity = vault
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            name: "Decorate Santa Letters".to_string(),
            activity_date: "2026-12-16".to_string(),
            category: Some(ActivityCategory::Art),
            ..Default::default()
        })
        .expect("activity");

    let mut cache = FaceCache::open_for_vault(&cache_dir.path().join("face_cache.db"), &vault)
        .expect("open cache");

    for (student, axis) in [(&taylen, 0usize), (&isaac, 1), (&ryan, 2), (&maya, 3)] {
        let fref = vault
            .add_enrolment_face_reference_from_bytes(
                &student.id,
                &format!("{}.jpg", student.short_name),
                format!("enrol-{}", student.short_name).as_bytes(),
                NormalizedFaceBox::new(0.1, 0.1, 0.4, 0.4),
            )
            .expect("enrol");
        cache
            .store_enrolment_embedding(
                &vault,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: fref.id,
                    model_id: DEFAULT_MODEL_ID.to_string(),
                    embedding: basis_embedding(axis),
                },
            )
            .expect("store enrol");
    }

    // Embedding that looks like Taylen (~0.756) with borderline leakage to Isaac (~0.655, >= FLOOR)
    // when Taylen is excluded by already_tagged_student_ids.
    let taylen_hat_emb = blended_embedding(0, 0.75, 1, 0.65);

    // 1. Single-face portrait manually tagged as Taylen (face_box = None).
    // Even though Isaac clears FLOOR (0.655), the sole face is accounted for by Taylen's manual tag.
    let p_single = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "IMG_4180.jpeg".to_string(),
            bytes: b"single-portrait-taylen".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: None,
        })
        .expect("p_single");
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p_single.id.clone(),
            student_id: taylen.id.clone(),
            source: PhotoTagSource::Manual,
            face_box: None,
        })
        .expect("manual tag taylen");
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p_single.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: NormalizedFaceBox::new(0.3, 0.2, 0.3, 0.3),
                    score: 0.95,
                    sharpness: 120.0,
                    frontal: true,
                    pixel_width: 140.0,
                    embedding: taylen_hat_emb.clone(),
                }],
            },
        )
        .expect("analyse p_single");

    // 2. Single-face portrait manually tagged as an unconsented student (no embeddings at all).
    // Even though the face resembles Isaac, the sole face is already accounted for by the manual tag.
    let p_unconsented = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "IMG_4181.jpeg".to_string(),
            bytes: b"single-portrait-unconsented".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: None,
        })
        .expect("p_unconsented");
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p_unconsented.id.clone(),
            student_id: unconsented.id.clone(),
            source: PhotoTagSource::Manual,
            face_box: None,
        })
        .expect("manual tag unconsented");
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p_unconsented.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: NormalizedFaceBox::new(0.3, 0.2, 0.3, 0.3),
                    score: 0.95,
                    sharpness: 120.0,
                    frontal: true,
                    pixel_width: 140.0,
                    embedding: taylen_hat_emb.clone(),
                }],
            },
        )
        .expect("analyse p_unconsented");

    // 3. Two-face group photo (Taylen + Maya) where ONLY Taylen is manually tagged (face_box = None).
    // Taylen's face must be suppressed (NOT suggested as Isaac), while Maya's face MUST still get a ClearMatch!
    let p_group = vault
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: "IMG_4182.jpeg".to_string(),
            bytes: b"group-photo-taylen-maya".to_vec(),
            activity_id: Some(activity.id.clone()),
            captured_at: None,
        })
        .expect("p_group");
    vault
        .upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: p_group.id.clone(),
            student_id: taylen.id.clone(),
            source: PhotoTagSource::Manual,
            face_box: None,
        })
        .expect("manual tag taylen on group");
    cache
        .record_photo_analysis(
            &mut vault,
            RecordPhotoAnalysisInput {
                photo_id: p_group.id.clone(),
                model_id: DEFAULT_MODEL_ID.to_string(),
                faces: vec![
                    DetectedFaceObservation {
                        face_box: NormalizedFaceBox::new(0.1, 0.2, 0.25, 0.25),
                        score: 0.95,
                        sharpness: 120.0,
                        frontal: true,
                        pixel_width: 140.0,
                        embedding: taylen_hat_emb,
                    },
                    DetectedFaceObservation {
                        face_box: NormalizedFaceBox::new(0.6, 0.2, 0.25, 0.25),
                        score: 0.95,
                        sharpness: 120.0,
                        frontal: true,
                        pixel_width: 140.0,
                        embedding: basis_embedding(3), // Maya
                    },
                ],
            },
        )
        .expect("analyse p_group");

    let eval = cache
        .evaluate_activity_faces(&vault, &activity.id, DEFAULT_MODEL_ID)
        .expect("evaluate");

    // Neither single-face portrait should produce suggestions or review items,
    // and Taylen's face in the group photo must not leak as an Isaac match.
    assert!(
        eval.review_queue.is_empty(),
        "expected empty review queue, got {:?}",
        eval.review_queue
    );
    assert_eq!(
        eval.suggestions.len(),
        1,
        "expected only Maya's suggestion on the group photo, got {:?}",
        eval.suggestions
    );
    assert_eq!(eval.suggestions[0].photo_id, p_group.id);
    assert_eq!(eval.suggestions[0].student_id, maya.id);
}
