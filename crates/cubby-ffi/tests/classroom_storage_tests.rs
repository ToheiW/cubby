use std::fs;
use std::path::Path;

use cubby_core::face_matcher::{l2_normalize, EMBEDDING_DIM};
use cubby_core::vault::{
    NormalizedFaceBox, PruneSemesterScope, UpdateSemesterInput, Vault,
};
use cubby_ffi::{
    open_or_create_mobile_engine, CreateMobileClassInput, CreateMobilePhotoActivityInput,
    CreateMobileSemesterInput, CubbyFfiError, ImportMobileClassroomPhotoBytesInput,
    MobileActivityCategory, MobileDetectedFaceInput, MobileNormalizedFaceBox,
    MobileOffloadBlockReason, MobilePhotoFileState,
};
use tempfile::TempDir;

fn unit_vec(primary_idx: usize) -> Vec<f32> {
    let mut v = vec![0.0_f32; EMBEDDING_DIM];
    v[primary_idx] = 1.0;
    l2_normalize(&v).expect("unit vector")
}

#[tokio::test]
async fn classroom_storage_summary_offload_guard_and_clear_face_cache_over_ffi() {
    let dir = TempDir::new().expect("vault temp dir");
    let cache_dir = TempDir::new().expect("face cache temp dir");
    let face_cache_path = cache_dir.path().join("face_cache.db");

    let engine = open_or_create_mobile_engine(dir.path().to_string_lossy().into_owned())
        .await
        .expect("open engine");
    engine
        .configure_face_cache(face_cache_path.to_string_lossy().into_owned())
        .await
        .expect("configure face cache");

    let cls = engine
        .create_class(CreateMobileClassInput {
            name: "K2 Maple".to_string(),
            academic_year: Some("2026-2027".to_string()),
            coverage_radar_target: Some(3),
            initial_student_names: vec!["Maya Chen".to_string()],
        })
        .await
        .expect("create class");

    let sem_archived = engine
        .create_semester(CreateMobileSemesterInput {
            name: "2025–26 Spring".to_string(),
            start_date: Some("2026-02-01".to_string()),
            end_date: Some("2026-06-30".to_string()),
        })
        .await
        .expect("create archived sem");
    let sem_active = engine
        .create_semester(CreateMobileSemesterInput {
            name: "2026–27 Fall".to_string(),
            start_date: Some("2026-09-01".to_string()),
            end_date: Some("2027-01-20".to_string()),
        })
        .await
        .expect("create active sem");

    let act_archived = engine
        .create_photo_activity(CreateMobilePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_archived.id.clone(),
            name: "Spring Chalk".to_string(),
            activity_date: "2026-04-12".to_string(),
            description: None,
            category: Some(MobileActivityCategory::Art),
        })
        .await
        .expect("create archived activity");
    let act_active = engine
        .create_photo_activity(CreateMobilePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_active.id.clone(),
            name: "Autumn Leaves".to_string(),
            activity_date: "2026-10-12".to_string(),
            description: None,
            category: Some(MobileActivityCategory::Ib),
        })
        .await
        .expect("create active activity");

    let archived_photos = engine
        .import_classroom_photos_from_bytes(
            Some(act_archived.id.clone()),
            vec![
                ImportMobileClassroomPhotoBytesInput {
                    filename: "arch_1.jpg".to_string(),
                    bytes: vec![1u8; 4096],
                    captured_at: None,
                },
                ImportMobileClassroomPhotoBytesInput {
                    filename: "arch_2.jpg".to_string(),
                    bytes: vec![2u8; 8192],
                    captured_at: None,
                },
            ],
        )
        .await
        .expect("import archived photos");
    let active_photos = engine
        .import_classroom_photos_from_bytes(
            Some(act_active.id.clone()),
            vec![ImportMobileClassroomPhotoBytesInput {
                filename: "active_1.jpg".to_string(),
                bytes: vec![3u8; 2048],
                captured_at: None,
            }],
        )
        .await
        .expect("import active photo");
    let unassigned = engine
        .import_classroom_photos_from_bytes(
            None,
            vec![ImportMobileClassroomPhotoBytesInput {
                filename: "unassigned_1.jpg".to_string(),
                bytes: vec![4u8; 1024],
                captured_at: None,
            }],
        )
        .await
        .expect("import unassigned photo");

    // Set a cover on the archived activity (must NEVER be offloaded).
    let covered = engine
        .set_photo_activity_cover_from_bytes(
            act_archived.id.clone(),
            "cover.jpg".to_string(),
            vec![5u8; 512],
        )
        .await
        .expect("set cover");
    let cover_path = covered.cover_local_path.expect("cover path");

    // Opt Maya into face_consent and add an enrolment portrait so FaceCache stores real enrolment
    // + matched photo face embeddings (`ADR-0019`) without touching them when clearing cache.
    let detail_init = engine
        .get_photo_activity_detail(act_archived.id.clone())
        .await
        .expect("detail init");
    let maya_id = detail_init.roster[0].student_id.clone();
    let enrol_src = cache_dir.path().join("maya_enrol.jpg");
    fs::write(&enrol_src, vec![9u8; 256]).expect("write enrol file");
    let enrol_ref_id = {
        let mut vault = Vault::open(dir.path()).expect("open vault for consent");
        vault
            .set_student_face_consent(&maya_id, true)
            .expect("enable face consent");
        let enrol_ref = vault
            .add_enrolment_face_reference_from_file(
                &maya_id,
                &enrol_src,
                NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
            )
            .expect("add enrolment ref");
        enrol_ref.id
    };
    engine.reload_vault().await.expect("reload after enrolment");

    let _ = engine
        .store_face_enrolment_embedding(
            enrol_ref_id.clone(),
            "coreml-mobilefacenet-v1".to_string(),
            unit_vec(0),
        )
        .await
        .expect("store enrolment embedding");

    // Seed FaceCache rows on archived_photos[0] so face_cache_bytes > 0 and clear_local_face_cache
    // has real cached photo face + enrolment rows to clear.
    let analysis_res = engine
        .record_photo_face_analysis(
            archived_photos[0].id.clone(),
            "coreml-mobilefacenet-v1".to_string(),
            vec![MobileDetectedFaceInput {
                face_box: MobileNormalizedFaceBox {
                    x: 0.1,
                    y: 0.1,
                    w: 0.25,
                    h: 0.25,
                },
                pixel_width: 120.0,
                score: 0.95,
                sharpness: 80.0,
                frontal: true,
                embedding: unit_vec(0),
            }],
        )
        .await
        .expect("record face analysis");
    assert_eq!(analysis_res.retained_face_count, 1);

    // Archive sem_archived.
    {
        let mut vault = Vault::open(dir.path()).expect("open vault");
        vault
            .update_semester(UpdateSemesterInput {
                id: sem_archived.id.clone(),
                name: None,
                start_date: None,
                clear_start_date: false,
                end_date: None,
                clear_end_date: false,
                archived: Some(true),
            })
            .expect("archive semester");
    }
    engine.reload_vault().await.expect("reload vault");

    // 1. Storage summary reflects all buckets accurately.
    let summary = engine
        .classroom_storage_summary()
        .await
        .expect("storage summary");
    assert_eq!(summary.semesters.len(), 2);
    let arch_sum = summary
        .semesters
        .iter()
        .find(|s| s.semester_id == sem_archived.id)
        .expect("archived summary");
    assert!(arch_sum.archived);
    assert_eq!(arch_sum.total_photo_count, 2);
    assert_eq!(arch_sum.on_disk_photo_count, 2);
    assert_eq!(arch_sum.offloaded_photo_count, 0);
    assert_eq!(arch_sum.pruned_photo_count, 0);
    assert_eq!(arch_sum.on_disk_bytes, 4096 + 8192);
    assert_eq!(summary.unassigned_photo_count, 1);
    assert_eq!(summary.unassigned_bytes, 1024);
    assert_eq!(summary.covers_bytes, 512);
    assert_eq!(summary.enrolments_bytes, 256);
    assert!(summary.face_cache_bytes > 0);
    assert!(summary.total_vault_bytes >= 4096 + 8192 + 2048 + 1024 + 512);

    // 2. Unpaired device MUST refuse offloading (`NotPaired`).
    let elig_unpaired = engine
        .check_mobile_offload_eligibility()
        .await
        .expect("eligibility unpaired");
    assert!(!elig_unpaired.eligible);
    assert_eq!(elig_unpaired.reasons, vec![MobileOffloadBlockReason::NotPaired]);
    let offload_err = engine
        .offload_archived_semester_photos(None)
        .await
        .unwrap_err();
    assert!(matches!(offload_err, CubbyFfiError::Validation { .. }));

    // 3. Paired device with unpushed ops MUST refuse (`UnpushedSyncOps`, `UnuploadedLocalPhotos`).
    let latest_seq = {
        let mut vault = Vault::open(dir.path()).expect("open vault");
        vault
            .upsert_sync_peer("mac-peer-1", "MacBook")
            .expect("upsert peer");
        vault.latest_outbox_seq().expect("latest outbox seq")
    };
    engine.reload_vault().await.expect("reload vault");

    let elig_unsynced = engine
        .check_mobile_offload_eligibility()
        .await
        .expect("eligibility unsynced");
    assert!(!elig_unsynced.eligible);
    assert!(elig_unsynced
        .reasons
        .contains(&MobileOffloadBlockReason::UnpushedSyncOps));
    assert!(elig_unsynced
        .reasons
        .contains(&MobileOffloadBlockReason::UnuploadedLocalPhotos));
    assert!(elig_unsynced.unpushed_op_count > 0);
    assert!(elig_unsynced.unuploaded_photo_count > 0);

    // 4. Advance peer pushed cursor to match latest_outbox_seq -> eligible & offload succeeds!
    {
        let mut vault = Vault::open(dir.path()).expect("open vault");
        vault
            .update_sync_peer_cursors("mac-peer-1", None, Some(latest_seq))
            .expect("advance pushed seq");
    }
    engine.reload_vault().await.expect("reload vault");

    let elig_ok = engine
        .check_mobile_offload_eligibility()
        .await
        .expect("eligibility ok");
    assert!(elig_ok.eligible);
    assert!(elig_ok.reasons.is_empty());

    let offload_res = engine
        .offload_archived_semester_photos(Some(sem_archived.id.clone()))
        .await
        .expect("offload archived semester");
    assert_eq!(offload_res.offloaded_photo_count, 2);
    assert_eq!(offload_res.bytes_reclaimed, 4096 + 8192);
    assert_eq!(offload_res.skipped_missing_count, 0);

    // Verify archived photos are now Offloaded while active, unassigned, and cover remain on disk,
    // and outbox seq did NOT advance (zero sync writes).
    let seq_after = {
        let vault = Vault::open(dir.path()).expect("open vault");
        vault.latest_outbox_seq().expect("seq after")
    };
    assert_eq!(seq_after, latest_seq);
    assert!(Path::new(active_photos[0].local_file_path.as_deref().unwrap()).is_file());
    assert!(Path::new(unassigned[0].local_file_path.as_deref().unwrap()).is_file());
    assert!(Path::new(&cover_path).is_file());

    let detail_after = engine
        .get_photo_activity_detail(act_archived.id.clone())
        .await
        .expect("detail after offload");
    assert!(detail_after
        .photos
        .iter()
        .all(|p| p.file_state == MobilePhotoFileState::Offloaded && !p.file_pruned));

    let summary_after_offload = engine
        .classroom_storage_summary()
        .await
        .expect("summary after offload");
    let arch_sum_after = summary_after_offload
        .semesters
        .iter()
        .find(|s| s.semester_id == sem_archived.id)
        .unwrap();
    assert_eq!(arch_sum_after.on_disk_photo_count, 0);
    assert_eq!(arch_sum_after.offloaded_photo_count, 2);
    assert_eq!(arch_sum_after.on_disk_bytes, 0);

    // 5. Clear Local Face Cache clears cached faces, enrolments & states without touching vault.db.
    let clear_res = engine
        .clear_local_face_cache()
        .await
        .expect("clear local face cache");
    assert!(clear_res.deleted_photo_face_count >= 1);
    assert!(clear_res.deleted_enrolment_embedding_count >= 1);
    assert!(clear_res.deleted_photo_state_count >= 1);
    assert!(clear_res.bytes_before >= clear_res.bytes_after);

    // Re-store enrolment + face analysis so we can test remote prune cleanup in reconcile_face_cache.
    let _ = engine
        .store_face_enrolment_embedding(
            enrol_ref_id,
            "coreml-mobilefacenet-v1".to_string(),
            unit_vec(1),
        )
        .await
        .expect("re-store enrolment embedding");

    // 6. Verify reconcile_face_cache purges FaceCache entries for newly pruned photos (`file_pruned = 1`).
    let _ = engine
        .record_photo_face_analysis(
            archived_photos[0].id.clone(),
            "coreml-mobilefacenet-v1".to_string(),
            vec![MobileDetectedFaceInput {
                face_box: MobileNormalizedFaceBox {
                    x: 0.1,
                    y: 0.1,
                    w: 0.25,
                    h: 0.25,
                },
                pixel_width: 120.0,
                score: 0.95,
                sharpness: 80.0,
                frontal: true,
                embedding: unit_vec(1),
            }],
        )
        .await
        .expect("re-record face analysis");

    // Simulate remote prune (`file_pruned = 1`) in vault.db without touching attached FaceCache yet.
    {
        let mut vault = Vault::open(dir.path()).expect("open raw vault");
        vault
            .prune_semester_photos(&sem_archived.id, PruneSemesterScope::AllPhotos)
            .expect("prune archived");
    }
    engine.reload_vault().await.expect("reload vault");

    let reconcile = engine
        .reconcile_face_cache(Some("coreml-mobilefacenet-v1".to_string()))
        .await
        .expect("reconcile face cache");
    assert!(
        reconcile.deleted_photo_face_count >= 1 || reconcile.deleted_orphaned_photo_state_count >= 1,
        "reconcile_face_cache must purge cached entries for file_pruned = 1 photos; got {reconcile:?}"
    );
}
