use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;

use crate::face_inference::COREML_FACE_MODEL_ID;
use crate::face_matcher::{l2_normalize, EMBEDDING_DIM};
use crate::sync_client::{
    run_peer_sync, AtomicSyncCancel, BlobDownloadSink, PeerSyncCancel, PeerSyncError,
    PeerSyncPhase, PeerSyncProgress, PeerSyncProgressSink, PeerSyncSessionConfig,
    PeerSyncTransport, SyncTrashPolicy,
};
use crate::vault::trash::FakeTrashAdapter;
use crate::vault::{
    compute_file_sha256, encode_bootstrap_frame_header, resolve_contained_file,
    resolve_week_start_iso, validate_sha256_hex, ActivityCategory,
    AddTimetableUnscheduledItemInput, AssetKind, BlobInstallOptions, BootstrapManifest,
    CreateClassInput, CreateFileAssetFromBytesInput, CreateLessonInput, CreatePhotoActivityInput,
    CreateSemesterInput, CreateStudentInput, CreateThemeInput, DetectedFaceObservation, FaceCache,
    HandshakeRequest, HandshakeResponse, ImportClassroomPhotoBytesInput, LocalFaceJobStatus,
    NormalizedFaceBox, PruneSemesterScope, RecordPhotoAnalysisInput, RemoteApplyContext,
    SetWeekAssetPrepStepInput, StagedBlobInstall, StoreEnrolmentEmbeddingInput,
    SyncOpsPullResponse, SyncOpsPushRequest, SyncOpsPushResponse, TimetableItemKind,
    UpdateAssetPrepConfigInput, UpdateLessonInput, UpdateSemesterInput, UpsertLocalFaceJobInput,
    Vault, VaultPathScope, SYNC_PROTOCOL_VERSION,
};

#[derive(Default)]
struct FaultConfig {
    cancel_after_download_chunks: Option<(usize, Arc<AtomicSyncCancel>)>,
    fail_upload_once: AtomicBool,
    tamper_download_once: AtomicBool,
}

/// Real in-memory [`PeerSyncTransport`] backed by a second real `TempDir` [`Vault`] (with optional
/// attached [`FaceCache`]), exercising the full sync protocol without sockets, TLS, or Tokio.
struct InMemoryPeerTransport {
    server_vault: Mutex<Vault>,
    server_name: String,
    chunk_size: usize,
    faults: FaultConfig,
    download_chunk_counter: AtomicUsize,
}

impl InMemoryPeerTransport {
    fn new(server_vault: Vault, server_name: impl Into<String>) -> Self {
        Self {
            server_vault: Mutex::new(server_vault),
            server_name: server_name.into(),
            chunk_size: 1024,
            faults: FaultConfig::default(),
            download_chunk_counter: AtomicUsize::new(0),
        }
    }

    fn with_chunk_size(mut self, chunk_size: usize) -> Self {
        self.chunk_size = chunk_size.max(1);
        self
    }

    fn with_server_vault<R>(&self, f: impl FnOnce(&mut Vault) -> R) -> R {
        let mut guard = self.server_vault.lock().expect("server vault lock");
        f(&mut guard)
    }
}

impl PeerSyncTransport for InMemoryPeerTransport {
    fn handshake(&self, req: &HandshakeRequest) -> Result<HandshakeResponse, PeerSyncError> {
        let mut vault = self.server_vault.lock().expect("server vault lock");
        let meta = vault.sync_meta()?;
        if let Some(ref client_vault_id) = req.vault_id {
            if client_vault_id != &meta.vault_id {
                return Err(PeerSyncError::VaultMismatch(format!(
                    "Device is paired to Vault '{}' but server is serving Vault '{}'",
                    client_vault_id, meta.vault_id
                )));
            }
        }
        let server_outbox_seq = vault.latest_outbox_seq()?;
        let mut peer_row = vault.upsert_sync_peer(&req.device_id, &req.device_name)?;
        let clamped_pushed_seq = req.last_pulled_seq.clamp(0, server_outbox_seq);
        if clamped_pushed_seq > peer_row.last_pushed_seq {
            peer_row =
                vault.update_sync_peer_cursors(&req.device_id, None, Some(clamped_pushed_seq))?;
        }
        Ok(HandshakeResponse {
            protocol_version: SYNC_PROTOCOL_VERSION,
            vault_id: meta.vault_id,
            server_device_id: meta.device_id,
            server_device_name: self.server_name.clone(),
            server_outbox_seq,
            server_last_hlc: meta.last_hlc,
            peer_last_pulled_seq: peer_row.last_pulled_seq,
            peer_last_pushed_seq: peer_row.last_pushed_seq,
            bootstrap_required: req.vault_id.is_none(),
        })
    }

    fn download_bootstrap(
        &self,
        on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), PeerSyncError>,
    ) -> Result<(), PeerSyncError> {
        let tmp_dir = TempDir::new().map_err(|e| PeerSyncError::Io(e.to_string()))?;
        let snap_path = tmp_dir.path().join("bootstrap.db");
        let (header, snap_bytes) = {
            let mut vault = self.server_vault.lock().expect("server vault lock");
            let meta = vault.create_bootstrap_snapshot(&snap_path)?;
            let snap_bytes =
                fs::read(&snap_path).map_err(|e| PeerSyncError::Io(e.to_string()))?;
            let db_sha256 =
                compute_file_sha256(&snap_path).map_err(|e| PeerSyncError::Io(e.to_string()))?;
            let manifest = BootstrapManifest {
                protocol_version: SYNC_PROTOCOL_VERSION,
                vault_id: meta.vault_id,
                source_device_id: meta.source_device_id,
                outbox_seq: meta.outbox_seq,
                last_hlc: meta.last_hlc,
                db_size_bytes: snap_bytes.len() as u64,
                db_sha256,
                blobs: meta.blobs,
                oversized_inbox_warnings: meta.oversized_inbox_warnings,
            };
            let header = encode_bootstrap_frame_header(&manifest)?;
            (header, snap_bytes)
        };

        // Stream combined header + snapshot in small chunks to exercise split-header framing.
        let mut combined = Vec::with_capacity(header.len() + snap_bytes.len());
        combined.extend_from_slice(&header);
        combined.extend_from_slice(&snap_bytes);
        for chunk in combined.chunks(self.chunk_size) {
            on_chunk(chunk)?;
        }
        Ok(())
    }

    fn push_ops(&self, req: &SyncOpsPushRequest) -> Result<SyncOpsPushResponse, PeerSyncError> {
        let mut vault = self.server_vault.lock().expect("server vault lock");
        vault.upsert_sync_peer(&req.device_id, &req.device_name)?;
        let ctx = RemoteApplyContext {
            peer_device_id: req.device_id.clone(),
            peer_device_name: req.device_name.clone(),
            local_device_name: self.server_name.clone(),
            local_pushed_seq_watermark: None,
        };
        let apply_result = vault.apply_remote_ops(&ctx, &req.ops)?;
        let inbox_result = vault.reconcile_remote_inbox_manifest(&req.inbox_entries)?;
        let pulled_seq = req.max_pushed_seq.max(apply_result.max_applied_seq);
        if pulled_seq > 0 {
            vault.update_sync_peer_cursors(&req.device_id, Some(pulled_seq), None)?;
        } else {
            vault.update_sync_peer_cursors(&req.device_id, None, None)?;
        }
        let server_outbox_seq = vault.latest_outbox_seq()?;
        let server_last_hlc = vault.sync_meta()?.last_hlc;
        Ok(SyncOpsPushResponse {
            apply_result,
            inbox_result,
            server_outbox_seq,
            server_last_hlc,
        })
    }

    fn pull_ops(&self, since_seq: i64) -> Result<SyncOpsPullResponse, PeerSyncError> {
        let mut vault = self.server_vault.lock().expect("server vault lock");
        let refresh = vault.refresh_local_inbox_manifest()?;
        let ops = vault.list_sync_outbox_since(since_seq.max(0))?;
        let inbox_entries = vault.list_inbox_manifest_entries()?;
        let server_outbox_seq = vault.latest_outbox_seq()?;
        let server_last_hlc = vault.sync_meta()?.last_hlc;
        Ok(SyncOpsPullResponse {
            ops,
            inbox_entries,
            server_outbox_seq,
            server_last_hlc,
            oversized_inbox_warnings: refresh.oversized_warnings,
        })
    }

    fn head_blob(&self, sha256: &str, vault_relative_path: &str) -> Result<bool, PeerSyncError> {
        validate_sha256_hex(sha256)?;
        let vault = self.server_vault.lock().expect("server vault lock");
        let Some(canon) =
            resolve_contained_file(vault.root(), VaultPathScope::AnyBlob, vault_relative_path)?
        else {
            return Ok(false);
        };
        let actual_sha =
            compute_file_sha256(&canon).map_err(|e| PeerSyncError::Io(e.to_string()))?;
        Ok(actual_sha == sha256)
    }

    fn upload_blob(
        &self,
        sha256: &str,
        vault_relative_path: &str,
        local_abs_path: &Path,
    ) -> Result<u64, PeerSyncError> {
        if self.faults.fail_upload_once.swap(false, Ordering::SeqCst) {
            return Err(PeerSyncError::Network(
                "injected transient upload failure".to_string(),
            ));
        }
        let bytes = fs::read(local_abs_path).map_err(|e| PeerSyncError::Io(e.to_string()))?;
        let vault = self.server_vault.lock().expect("server vault lock");
        let mut staged = StagedBlobInstall::begin(
            vault.root(),
            vault_relative_path,
            sha256,
            BlobInstallOptions {
                max_bytes: None,
                expected_bytes: Some(bytes.len() as u64),
            },
        )?;
        for chunk in bytes.chunks(self.chunk_size) {
            staged.write_chunk(chunk)?;
        }
        let installed = staged.finish(Some(&vault))?;
        Ok(installed.bytes_written)
    }

    fn download_blob(
        &self,
        sha256: &str,
        sink: &mut dyn BlobDownloadSink,
    ) -> Result<(), PeerSyncError> {
        validate_sha256_hex(sha256)?;
        let path = {
            let vault = self.server_vault.lock().expect("server vault lock");
            vault
                .find_blob_path_by_sha256(sha256)?
                .ok_or_else(|| PeerSyncError::NotFound(format!("Blob not found: {sha256}")))?
        };
        let mut file = File::open(&path).map_err(|e| PeerSyncError::Io(e.to_string()))?;
        let len = file
            .metadata()
            .map_err(|e| PeerSyncError::Io(e.to_string()))?
            .len();
        sink.on_headers(Some(len))?;

        let tamper = self
            .faults
            .tamper_download_once
            .swap(false, Ordering::SeqCst);
        let mut buf = vec![0u8; self.chunk_size];
        let mut first_chunk = true;
        loop {
            let n = file
                .read(&mut buf)
                .map_err(|e| PeerSyncError::Io(e.to_string()))?;
            if n == 0 {
                break;
            }
            if tamper && first_chunk {
                buf[0] ^= 0xff;
            }
            first_chunk = false;
            sink.on_chunk(&buf[..n])?;

            let count = self.download_chunk_counter.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some((trigger_at, ref token)) = self.faults.cancel_after_download_chunks {
                if count >= trigger_at {
                    token.cancel();
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct RecordingProgress {
    events: Mutex<Vec<PeerSyncProgress>>,
}

impl RecordingProgress {
    fn snapshot(&self) -> Vec<PeerSyncProgress> {
        self.events.lock().expect("progress lock").clone()
    }
}

impl PeerSyncProgressSink for RecordingProgress {
    fn on_progress(&self, progress: PeerSyncProgress) {
        self.events.lock().expect("progress lock").push(progress);
    }
}

fn default_config(device_id: &str, expected_vault_id: Option<String>) -> PeerSyncSessionConfig {
    PeerSyncSessionConfig {
        device_id: device_id.to_string(),
        device_name: "Test iPhone".to_string(),
        expected_vault_id,
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
        trash_policy: SyncTrashPolicy::SoftDelete,
    }
}

fn unit_vec(primary_idx: usize) -> Vec<f32> {
    let mut v = vec![0.0_f32; EMBEDDING_DIM];
    v[primary_idx] = 1.0;
    l2_normalize(&v).expect("unit vector")
}

#[test]
fn in_memory_virgin_bootstrap_and_vault_mismatch_guard() {
    let dir = TempDir::new().expect("tempdir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let foreign_root = dir.path().join("ForeignVault");

    let mut mac = Vault::create(&mac_root)
        .expect("mac vault")
        .with_trash_adapter(Arc::new(FakeTrashAdapter::new()));
    let mac_vault_id = mac.sync_meta().expect("meta").vault_id;
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Weather".into(),
            icon: "cloud".into(),
            color: "sky".into(),
        })
        .expect("theme");
    let asset = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "rain.pdf".into(),
            bytes: b"%PDF-1.4 rain chart".to_vec(),
            theme_ids: vec![theme.id],
            ..Default::default()
        })
        .expect("asset");
    fs::write(mac.inbox_dir().join("huge.bin"), vec![0x77u8; 256]).expect("inbox file");

    // Use small chunk size (13 bytes) to prove split-prefix/header streaming parser handles arbitrary chunking.
    let transport = InMemoryPeerTransport::new(mac, "Teacher MacBook").with_chunk_size(13);

    // 1. Pre-existing virgin empty local Vault bootstraps cleanly.
    let _empty = Vault::create(&ios_root).expect("virgin ios vault");
    let progress = RecordingProgress::default();
    let mut cfg = default_config("ios-boot", None);
    cfg.oversized_inbox_threshold_bytes = Some(128);
    let summary = run_peer_sync(&ios_root, &cfg, &transport, Some(&progress), None)
        .expect("bootstrap succeeds");
    assert!(summary.did_bootstrap);
    assert_eq!(summary.vault_id, mac_vault_id);
    assert_eq!(summary.downloaded_blobs, 2);
    assert_eq!(summary.oversized_inbox_warnings.len(), 1);
    assert_eq!(summary.oversized_inbox_warnings[0].relative_path, "huge.bin");

    let events = progress.snapshot();
    assert!(events.iter().any(|e| e.phase == PeerSyncPhase::Handshaking));
    assert!(events
        .iter()
        .any(|e| e.phase == PeerSyncPhase::BootstrappingDatabase));
    assert!(events
        .iter()
        .any(|e| e.phase == PeerSyncPhase::DownloadingBlobs));
    assert_eq!(events.last().unwrap().phase, PeerSyncPhase::Completed);

    let ios = Vault::open(&ios_root).expect("open ios");
    assert_eq!(ios.sync_meta().unwrap().vault_id, mac_vault_id);
    assert_eq!(ios.sync_meta().unwrap().device_id, "ios-boot");
    assert_eq!(
        fs::read(ios_root.join(asset.relative_path.unwrap())).unwrap(),
        b"%PDF-1.4 rain chart"
    );
    assert_eq!(
        fs::read(ios_root.join("inbox/huge.bin")).unwrap(),
        vec![0x77u8; 256]
    );

    // 2. Non-empty foreign Vault MUST be rejected with VaultMismatch even when expected_vault_id is None!
    {
        let foreign = Vault::create(&foreign_root).expect("foreign");
        foreign
            .create_theme(CreateThemeInput {
                name: "Do Not Overwrite".into(),
                icon: "star".into(),
                color: "amber".into(),
            })
            .expect("foreign theme");
    }
    let err = run_peer_sync(&foreign_root, &default_config("ios-2", None), &transport, None, None)
        .expect_err("foreign vault must fail with VaultMismatch");
    assert!(
        matches!(err, PeerSyncError::VaultMismatch(_)),
        "expected VaultMismatch, got {err:?}"
    );
    let intact = Vault::open(&foreign_root).expect("foreign intact");
    assert!(intact
        .list_themes()
        .unwrap()
        .iter()
        .any(|t| t.name == "Do Not Overwrite"));
}

#[test]
fn in_memory_incremental_push_pull_conflict_convergence_and_duplicate_blob_upload() {
    let dir = TempDir::new().expect("tempdir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mut mac = Vault::create(&mac_root)
        .expect("mac")
        .with_trash_adapter(Arc::new(FakeTrashAdapter::new()));
    let mac_vault_id = mac.sync_meta().unwrap().vault_id;
    let lesson = mac
        .create_lesson(CreateLessonInput {
            title: "Circle Time".into(),
            theme_ids: vec![],
        })
        .expect("lesson");
    let shared_bytes = b"identical-pdf-bytes-for-two-assets".to_vec();
    let _mac_asset = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "mac-copy.pdf".into(),
            bytes: shared_bytes.clone(),
            ..Default::default()
        })
        .expect("mac asset");

    let transport = InMemoryPeerTransport::new(mac, "MacBook");
    let cfg = default_config("ios-inc", Some(mac_vault_id.clone()));

    // Initial bootstrap.
    let boot = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("bootstrap");
    assert!(boot.did_bootstrap);

    // Concurrent Markdown edits on the same Lesson + iOS uploads an Asset with IDENTICAL bytes at a distinct path!
    transport.with_server_vault(|mac_v| {
        mac_v
            .update_lesson(UpdateLessonInput {
                id: lesson.summary.id.clone(),
                title: None,
                aims_markdown: Some("Mac aims line".into()),
            })
            .expect("mac edit");
    });

    let ios_dup_rel = {
        let mut ios = Vault::open(&ios_root).expect("ios");
        ios.update_lesson(UpdateLessonInput {
            id: lesson.summary.id.clone(),
            title: None,
            aims_markdown: Some("iPhone aims line".into()),
        })
        .expect("ios edit");
        let a = ios
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "ios-dup-copy.pdf".into(),
                bytes: shared_bytes.clone(),
                ..Default::default()
            })
            .expect("ios dup asset");
        a.relative_path.unwrap()
    };

    let inc = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("incremental sync");
    assert!(!inc.did_bootstrap);
    assert_eq!(inc.uploaded_blobs, 1, "distinct path with same SHA must still upload");
    assert!(inc.pushed_ops >= 2, "initial push + convergence push");
    assert!(inc.note_conflicts_merged >= 1 || transport.with_server_vault(|m| m.get_lesson(&lesson.summary.id).unwrap().summary.aims_markdown.contains("Sync Conflict")));

    // Both devices must converge to the exact same merged aims_markdown in a single sync round!
    let ios_aims = Vault::open(&ios_root)
        .unwrap()
        .get_lesson(&lesson.summary.id)
        .unwrap()
        .summary
        .aims_markdown;
    let mac_aims = transport.with_server_vault(|m| {
        m.get_lesson(&lesson.summary.id)
            .unwrap()
            .summary
            .aims_markdown
    });
    assert_eq!(ios_aims, mac_aims, "both peers must converge after single sync");
    assert!(ios_aims.contains("Mac aims line"));
    assert!(ios_aims.contains("iPhone aims line"));
    assert!(ios_aims.contains("Sync Conflict"));

    // Duplicate-content iOS asset file must exist on Mac at its distinct relative path!
    assert_eq!(fs::read(mac_root.join(&ios_dup_rel)).unwrap(), shared_bytes);
}

#[test]
fn in_memory_mid_sync_cancellation_and_upload_failure_never_advance_cursors() {
    let dir = TempDir::new().expect("tempdir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mac = Vault::create(&mac_root)
        .expect("mac")
        .with_trash_adapter(Arc::new(FakeTrashAdapter::new()));
    let mac_meta = mac.sync_meta().unwrap();
    let mut transport = InMemoryPeerTransport::new(mac, "MacBook").with_chunk_size(512);
    let cfg = default_config("ios-cancel", Some(mac_meta.vault_id.clone()));

    // Bootstrap empty pair.
    run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("bootstrap");

    // 1. Mid-download cancellation: server adds a 4096-byte PDF, cancel triggers after chunk 2.
    let mac_asset_rel = transport.with_server_vault(|m| {
        m.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "large.pdf".into(),
            bytes: vec![0x33u8; 4096],
            ..Default::default()
        })
        .unwrap()
        .relative_path
        .unwrap()
    });
    let cancel = Arc::new(AtomicSyncCancel::new());
    transport.faults.cancel_after_download_chunks = Some((2, Arc::clone(&cancel)));

    let before_cursor = Vault::open(&ios_root)
        .unwrap()
        .get_sync_peer(&mac_meta.device_id)
        .unwrap()
        .unwrap()
        .last_pulled_seq;

    let err = run_peer_sync(&ios_root, &cfg, &transport, None, Some(cancel.as_ref()))
        .expect_err("mid-download cancellation must return Cancelled");
    assert!(matches!(err, PeerSyncError::Cancelled(_)));
    assert!(cancel.is_cancelled());
    assert!(!ios_root.join(&mac_asset_rel).exists());

    let after_cancel_cursor = Vault::open(&ios_root)
        .unwrap()
        .get_sync_peer(&mac_meta.device_id)
        .unwrap()
        .unwrap()
        .last_pulled_seq;
    assert_eq!(
        after_cancel_cursor, before_cursor,
        "last_pulled_seq must NOT advance when blob download is cancelled"
    );

    // Zero stray `.tmp` files left in the asset directory.
    let asset_dir = ios_root.join(&mac_asset_rel).parent().unwrap().to_path_buf();
    if asset_dir.is_dir() {
        for entry in fs::read_dir(&asset_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(!name.ends_with(".tmp"), "stray temp file: {name}");
        }
    }

    // Clear cancel fault & also inject a transient upload failure on an iOS asset to verify
    // `last_pushed_seq` does NOT advance when upload fails.
    transport.faults.cancel_after_download_chunks = None;
    transport
        .faults
        .fail_upload_once
        .store(true, Ordering::SeqCst);

    let ios_asset_rel = {
        let mut ios = Vault::open(&ios_root).unwrap();
        ios.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "ios-new.pdf".into(),
            bytes: b"ios-upload-bytes".to_vec(),
            ..Default::default()
        })
        .unwrap()
        .relative_path
        .unwrap()
    };
    let pushed_before = Vault::open(&ios_root)
        .unwrap()
        .get_sync_peer(&mac_meta.device_id)
        .unwrap()
        .unwrap()
        .last_pushed_seq;

    let upload_err = run_peer_sync(&ios_root, &cfg, &transport, None, None)
        .expect_err("injected upload failure must fail sync");
    assert!(matches!(upload_err, PeerSyncError::Network(_)));
    let pushed_after_fail = Vault::open(&ios_root)
        .unwrap()
        .get_sync_peer(&mac_meta.device_id)
        .unwrap()
        .unwrap()
        .last_pushed_seq;
    assert_eq!(
        pushed_after_fail, pushed_before,
        "last_pushed_seq must NOT advance when blob upload fails"
    );

    // Retry succeeds cleanly: both the iOS upload and Mac download complete and cursors advance!
    let recovered = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("retry ok");
    assert_eq!(recovered.uploaded_blobs, 1);
    assert_eq!(recovered.downloaded_blobs, 1);
    assert_eq!(fs::read(ios_root.join(&mac_asset_rel)).unwrap(), vec![0x33u8; 4096]);
    assert_eq!(fs::read(mac_root.join(&ios_asset_rel)).unwrap(), b"ios-upload-bytes");
    let final_peer = Vault::open(&ios_root)
        .unwrap()
        .get_sync_peer(&mac_meta.device_id)
        .unwrap()
        .unwrap();
    assert!(final_peer.last_pulled_seq > before_cursor);
    assert!(final_peer.last_pushed_seq > pushed_before);
}

#[test]
fn in_memory_archived_semester_offload_policy_and_pruned_photo_unlink() {
    let dir = TempDir::new().expect("tempdir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mut mac = Vault::create(&mac_root)
        .expect("mac")
        .with_trash_adapter(Arc::new(FakeTrashAdapter::new()));
    let mac_vault_id = mac.sync_meta().unwrap().vault_id;
    let cls = mac
        .create_class(CreateClassInput {
            name: "K2 Bears".into(),
            ..Default::default()
        })
        .unwrap();
    let sem_active = mac
        .create_semester(CreateSemesterInput {
            name: "2026-27 Fall".into(),
            ..Default::default()
        })
        .unwrap();
    let sem_archived = mac
        .create_semester(CreateSemesterInput {
            name: "2025-26 Spring".into(),
            ..Default::default()
        })
        .unwrap();
    let act_active = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_active.id.clone(),
            name: "Art Day".into(),
            activity_date: "2026-10-01".into(),
            category: Some(ActivityCategory::Art),
            description: None,
        })
        .unwrap();
    let act_archived = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_archived.id.clone(),
            name: "Old Picnic".into(),
            activity_date: "2026-04-01".into(),
            category: Some(ActivityCategory::Ib),
            description: None,
        })
        .unwrap();
    let active_photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act_active.id.clone()),
            filename: "active.jpg".into(),
            bytes: b"active-photo-bytes".to_vec(),
            captured_at: None,
        })
        .unwrap();
    let archived_photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act_archived.id.clone()),
            filename: "archived.jpg".into(),
            bytes: b"archived-photo-bytes".to_vec(),
            captured_at: None,
        })
        .unwrap();
    mac.update_semester(UpdateSemesterInput {
        id: sem_archived.id.clone(),
        archived: Some(true),
        ..Default::default()
    })
    .unwrap();

    let transport = InMemoryPeerTransport::new(mac, "MacBook");
    let cfg = default_config("ios-offload", Some(mac_vault_id));

    // 1. Bootstrap with `auto_offload_archived_semesters = true` downloads ONLY the active photo!
    let boot = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("bootstrap");
    assert_eq!(boot.downloaded_blobs, 1);
    assert!(ios_root.join(&active_photo.relative_path).is_file());
    assert!(!ios_root.join(&archived_photo.relative_path).exists());

    // 2. Mac archives `sem_active`: incremental sync auto-offloads `active_photo`!
    transport.with_server_vault(|m| {
        m.update_semester(UpdateSemesterInput {
            id: sem_active.id.clone(),
            archived: Some(true),
            ..Default::default()
        })
        .unwrap();
    });
    let inc_offload = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("offload sync");
    assert_eq!(inc_offload.offloaded_photos, 1);
    assert_eq!(inc_offload.offloaded_bytes, b"active-photo-bytes".len() as u64);
    assert!(!ios_root.join(&active_photo.relative_path).exists());

    // 3. Mac unarchives `sem_active`: next sync re-downloads `active_photo`!
    transport.with_server_vault(|m| {
        m.update_semester(UpdateSemesterInput {
            id: sem_active.id.clone(),
            archived: Some(false),
            ..Default::default()
        })
        .unwrap();
    });
    let inc_rehydrate =
        run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("rehydrate sync");
    assert_eq!(inc_rehydrate.downloaded_blobs, 1);
    assert!(ios_root.join(&active_photo.relative_path).is_file());

    // 4. Mac archives & prunes `sem_active`: even with auto-offload disabled, remote prune unlinks
    //    `active_photo` directly on mobile without routing into `.trash/` (while the non-pruned
    //    photo in `sem_archived` now hydrates because `auto_offload_archived_semesters` is `false`).
    transport.with_server_vault(|m| {
        m.update_semester(UpdateSemesterInput {
            id: sem_active.id.clone(),
            archived: Some(true),
            ..Default::default()
        })
        .unwrap();
        m.prune_semester_photos(&sem_active.id, PruneSemesterScope::AllPhotos)
            .unwrap();
    });
    let mut no_offload_cfg = cfg.clone();
    no_offload_cfg.auto_offload_archived_semesters = false;
    let inc_prune = run_peer_sync(&ios_root, &no_offload_cfg, &transport, None, None)
        .expect("prune sync");
    assert_eq!(inc_prune.downloaded_blobs, 1, "only non-pruned archived_photo downloads");
    assert!(ios_root.join(&archived_photo.relative_path).is_file());
    assert!(!ios_root.join(&active_photo.relative_path).exists());
    assert!(!ios_root.join(".trash").exists());
}

#[test]
fn in_memory_phase7_face_cache_biometric_purge_and_job_reopen_execute_atomically_during_sync() {
    let dir = TempDir::new().expect("tempdir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let mac_face_cache_path = dir.path().join("MacLocal").join("face_cache.db");
    let ios_face_cache_path = dir.path().join("IosLocal").join("face_cache.db");

    let mut mac = Vault::create(&mac_root)
        .expect("mac")
        .with_trash_adapter(Arc::new(FakeTrashAdapter::new()));
    let mac_cache = FaceCache::open_for_vault(&mac_face_cache_path, &mac).expect("mac face cache");
    let mac_cache_arc = Arc::new(Mutex::new(mac_cache));
    mac.set_face_cache(Some(Arc::clone(&mac_cache_arc)))
        .expect("attach mac face cache");

    let mac_vault_id = mac.sync_meta().unwrap().vault_id;
    let cls = mac
        .create_class(CreateClassInput {
            name: "K2 Bears".into(),
            ..Default::default()
        })
        .unwrap();
    let sem = mac
        .create_semester(CreateSemesterInput {
            name: "2026-27 Fall".into(),
            ..Default::default()
        })
        .unwrap();
    let maya = mac
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Maya Chen".into(),
            short_name: "Maya".into(),
            face_consent: Some(true),
            ..Default::default()
        })
        .unwrap();
    let leo = mac
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Leo Park".into(),
            short_name: "Leo".into(),
            face_consent: Some(true),
            ..Default::default()
        })
        .unwrap();
    let act = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem.id.clone(),
            name: "Painting".into(),
            activity_date: "2026-10-10".into(),
            category: Some(ActivityCategory::Art),
            description: None,
        })
        .unwrap();
    let box_a = NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3);
    let maya_ref = mac
        .add_enrolment_face_reference_from_bytes(&maya.id, "maya.jpg", b"maya-bytes", box_a)
        .unwrap();
    let leo_ref = mac
        .add_enrolment_face_reference_from_bytes(&leo.id, "leo.jpg", b"leo-bytes", box_a)
        .unwrap();
    let photo1 = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act.id.clone()),
            filename: "p1.jpg".into(),
            bytes: b"photo-1-bytes".to_vec(),
            captured_at: None,
        })
        .unwrap();

    // Seed biometric embeddings in Mac's FaceCache for BOTH Maya and Leo.
    {
        let mut cache = mac_cache_arc.lock().unwrap();
        cache
            .store_enrolment_embedding(
                &mac,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: maya_ref.id.clone(),
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    embedding: unit_vec(0),
                },
            )
            .unwrap();
        cache
            .store_enrolment_embedding(
                &mac,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: leo_ref.id.clone(),
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    embedding: unit_vec(1),
                },
            )
            .unwrap();
    }

    let transport = InMemoryPeerTransport::new(mac, "MacBook");
    let mut cfg = default_config("ios-face", Some(mac_vault_id.clone()));
    cfg.face_cache_path = Some(ios_face_cache_path.clone());
    cfg.active_face_model_id = Some(COREML_FACE_MODEL_ID.to_string());

    // 1. Bootstrap iPhone Vault.
    run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("bootstrap");

    // Seed biometric embeddings + a Completed activity job in iPhone's local FaceCache.
    {
        let mut ios = Vault::open(&ios_root).unwrap();
        let mut ios_cache = FaceCache::open_for_vault(&ios_face_cache_path, &ios).unwrap();
        ios_cache
            .store_enrolment_embedding(
                &ios,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: maya_ref.id.clone(),
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    embedding: unit_vec(0),
                },
            )
            .unwrap();
        ios_cache
            .store_enrolment_embedding(
                &ios,
                StoreEnrolmentEmbeddingInput {
                    face_reference_id: leo_ref.id.clone(),
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    embedding: unit_vec(1),
                },
            )
            .unwrap();
        let rec = ios_cache
            .record_photo_analysis(
                &mut ios,
                RecordPhotoAnalysisInput {
                    photo_id: photo1.id.clone(),
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    faces: vec![
                        DetectedFaceObservation {
                            face_box: box_a,
                            pixel_width: 120.0,
                            score: 0.96,
                            sharpness: 90.0,
                            frontal: true,
                            embedding: unit_vec(0),
                        },
                        DetectedFaceObservation {
                            face_box: NormalizedFaceBox::new(0.5, 0.1, 0.3, 0.3),
                            pixel_width: 120.0,
                            score: 0.96,
                            sharpness: 90.0,
                            frontal: true,
                            embedding: unit_vec(1),
                        },
                    ],
                },
            )
            .unwrap();
        assert_eq!(rec.retained_face_count, 2);
        ios_cache
            .upsert_local_face_job(UpsertLocalFaceJobInput {
                activity_id: act.id.clone(),
                status: LocalFaceJobStatus::Completed,
                cursor_photo_id: None,
                message: None,
            })
            .unwrap();
    }

    // 2. Server runs `forget_face_data` for Maya AND adds a brand-new photo `p2.jpg` to the activity.
    //    Client runs `forget_face_data` for Leo locally (will push to server!).
    transport.with_server_vault(|m| {
        m.forget_student_face_data(&maya.id).unwrap();
        m.import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act.id.clone()),
            filename: "p2.jpg".into(),
            bytes: b"photo-2-bytes".to_vec(),
            captured_at: None,
        })
        .unwrap();
    });
    {
        let mut ios = Vault::open(&ios_root).unwrap();
        ios.forget_student_face_data(&leo.id).unwrap();
    }

    // 3. Run ONE incremental sync with `face_cache_path` configured (NO manual reconcile_face_cache call!).
    let sync_res = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("sync ok");
    assert_eq!(sync_res.downloaded_blobs, 1, "p2.jpg downloaded");

    // 4. Verify Phase 7 purged Maya AND Leo's biometric vectors on iPhone IMMEDIATELY during sync,
    //    AND post-download reconcile reopened the Completed job to Pending because p2.jpg arrived!
    {
        let ios = Vault::open(&ios_root).unwrap();
        let ios_cache = FaceCache::open_for_vault(&ios_face_cache_path, &ios).unwrap();
        assert!(
            ios_cache
                .list_cached_enrolment_embeddings_for_student(&maya.id)
                .unwrap()
                .is_empty(),
            "Phase 7 must purge Maya's cached enrolment embeddings atomically during sync"
        );
        assert!(
            ios_cache
                .list_cached_photo_faces(&photo1.id)
                .unwrap()
                .is_empty(),
            "Phase 7 must purge cached photo faces for revoked/forgotten students atomically"
        );
        let job = ios_cache
            .get_local_face_job(&act.id)
            .unwrap()
            .expect("activity job exists");
        assert_eq!(
            job.status,
            LocalFaceJobStatus::Pending,
            "post-download reconcile must reopen Completed job when newly synced photo arrives"
        );
    }

    // 5. Verify Phase 7 ALSO purged Leo's cached biometric vectors on the Mac server IMMEDIATELY during push_ops!
    {
        let mac_cache = mac_cache_arc.lock().unwrap();
        assert!(
            mac_cache
                .list_cached_enrolment_embeddings_for_student(&leo.id)
                .unwrap()
                .is_empty(),
            "Phase 7 on server must purge Leo's cached enrolment embeddings atomically during push_ops"
        );
    }
}

fn shift_monday_iso(monday_iso: &str, delta_weeks: i64) -> String {
    let base = chrono::NaiveDate::parse_from_str(monday_iso, "%Y-%m-%d").expect("parse monday");
    (base + chrono::Duration::days(delta_weeks * 7))
        .format("%Y-%m-%d")
        .to_string()
}

fn list_dir_filenames(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn peer_sync_replaces_asset_files_same_and_changed_extension_and_syncs_prep_reset() {
    let dir = TempDir::new().expect("temp dir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let mac_trash = Arc::new(FakeTrashAdapter::new());
    let ios_trash = Arc::new(FakeTrashAdapter::new());

    let mut mac_vault = Vault::create(&mac_root)
        .expect("create mac vault")
        .with_trash_adapter(mac_trash.clone());
    let asset = mac_vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "story.docx".to_string(),
            bytes: b"docx-v1-content".to_vec(),
            title: Some("Story Worksheet".to_string()),
            ..Default::default()
        })
        .expect("create asset");
    mac_vault
        .update_asset_prep_config(UpdateAssetPrepConfigInput {
            asset_id: asset.id.clone(),
            already_made: Some(true),
            ..Default::default()
        })
        .expect("already made");

    let current_monday = resolve_week_start_iso(None).expect("current monday");
    let past_monday = shift_monday_iso(&current_monday, -1);
    let next_monday = shift_monday_iso(&current_monday, 1);

    for week in [&past_monday, &current_monday, &next_monday] {
        mac_vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: week.clone(),
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .expect("schedule");
        mac_vault
            .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                week_start_date: week.clone(),
                asset_id: asset.id.clone(),
                step: "print".to_string(),
                completed: true,
            })
            .expect("complete print");
    }

    let transport = InMemoryPeerTransport::new(mac_vault, "MacBook Pro").with_chunk_size(64);
    let cfg = PeerSyncSessionConfig {
        device_id: "iphone-replace-1".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: None,
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: false,
        face_cache_path: None,
        active_face_model_id: None,
        trash_policy: SyncTrashPolicy::Custom(ios_trash.clone()),
    };

    // 1. Initial bootstrap Mac -> iPhone.
    let boot = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("bootstrap");
    assert!(boot.did_bootstrap);

    // 2. Replace on iPhone with CHANGED filename/extension (story.docx -> story-v2.pdf) + reset prep.
    {
        let mut ios = Vault::open(&ios_root)
            .expect("open ios")
            .with_trash_adapter(ios_trash.clone());
        let res = ios
            .replace_asset_file_from_bytes(
                &asset.id,
                "story-v2.pdf",
                b"%PDF-1.7 ios-revised-v2",
                true,
            )
            .expect("ios replace");
        assert!(res.cleared_already_made);
        assert_eq!(
            res.reset_prep_week_starts,
            vec![current_monday.clone(), next_monday.clone()]
        );
    }

    let sync1 = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("sync1");
    assert!(!sync1.did_bootstrap);
    assert_eq!(sync1.uploaded_blobs, 1);

    // Verify MacBook received story-v2.pdf, trashed old story.docx (zero orphan files!), and synced prep reset.
    transport.with_server_vault(|mac| {
        let mac_asset = mac.get_asset(&asset.id).expect("mac asset");
        assert_eq!(mac_asset.filename.as_deref(), Some("story-v2.pdf"));
        assert_eq!(mac_asset.kind, AssetKind::Pdf);
        assert!(!mac_asset.already_made);
        assert_eq!(
            list_dir_filenames(&mac.asset_dir(&asset.id)),
            vec!["story-v2.pdf".to_string()],
            "no orphan story.docx left on Mac"
        );
        assert_eq!(
            fs::read(mac.asset_dir(&asset.id).join("story-v2.pdf")).expect("read mac pdf"),
            b"%PDF-1.7 ios-revised-v2"
        );
        assert_eq!(mac_trash.trashed_paths().len(), 1);
        assert!(mac_trash.trashed_paths()[0].ends_with("story.docx"));

        let past_completed = mac
            .get_timetable_week_prep_checklist(Some(&past_monday))
            .expect("past checklist")
            .items
            .into_iter()
            .find(|a| a.asset_id == asset.id)
            .expect("past asset")
            .steps
            .into_iter()
            .find(|s| s.step == "print")
            .expect("print step")
            .is_completed;
        assert!(past_completed, "past week prep completion preserved on Mac");

        for week in [&current_monday, &next_monday] {
            let completed = mac
                .get_timetable_week_prep_checklist(Some(week))
                .expect("checklist")
                .items
                .into_iter()
                .find(|a| a.asset_id == asset.id)
                .expect("asset")
                .steps
                .into_iter()
                .find(|s| s.step == "print")
                .expect("print step")
                .is_completed;
            assert!(!completed, "current/future week prep reset synced to Mac");
        }
    });

    // 3. Replace on iPhone with SAME filename (story-v2.pdf -> story-v2.pdf, new bytes) and sync to Mac.
    {
        let mut ios = Vault::open(&ios_root)
            .expect("open ios")
            .with_trash_adapter(ios_trash.clone());
        ios.replace_asset_file_from_bytes(
            &asset.id,
            "story-v2.pdf",
            b"%PDF-1.7 ios-same-name-v3",
            false,
        )
        .expect("ios same-name replace");
    }

    let sync2 = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("sync2");
    assert_eq!(sync2.uploaded_blobs, 1);

    // Verify MacBook trashed the previous story-v2.pdf BEFORE overwriting with v3!
    transport.with_server_vault(|mac| {
        assert_eq!(
            fs::read(mac.asset_dir(&asset.id).join("story-v2.pdf")).expect("read mac v3"),
            b"%PDF-1.7 ios-same-name-v3"
        );
        assert_eq!(mac_trash.trashed_paths().len(), 2);
        assert!(mac_trash.trashed_paths()[1].ends_with("story-v2.pdf"));
    });

    // 4. Replace on Mac with SAME filename (story-v2.pdf -> story-v2.pdf, v4) and sync to iPhone.
    transport.with_server_vault(|mac| {
        mac.replace_asset_file_from_bytes(
            &asset.id,
            "story-v2.pdf",
            b"%PDF-1.7 mac-same-name-v4",
            false,
        )
        .expect("mac replace v4");
    });

    let ios_trashed_before = ios_trash.trashed_paths().len();
    let sync3 = run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("sync3");
    assert_eq!(sync3.downloaded_blobs, 1);

    let ios = Vault::open(&ios_root).expect("open ios");
    assert_eq!(
        fs::read(ios.asset_dir(&asset.id).join("story-v2.pdf")).expect("read ios v4"),
        b"%PDF-1.7 mac-same-name-v4"
    );
    assert_eq!(
        ios_trash.trashed_paths().len(),
        ios_trashed_before + 1,
        "iPhone routed overwritten same-filename asset through its TrashAdapter"
    );
}

#[test]
fn peer_sync_concurrent_offline_replacement_converges_via_lww_with_reversible_trash() {
    // Subcase A: Mac edit has strictly newer HLC -> Mac wins LWW; iPhone's stale upload MUST NOT
    // clobber Mac's winning file or leave an orphan file; iPhone converges to Mac's file & trashes its own.
    {
        let dir = TempDir::new().expect("temp dir");
        let mac_root = dir.path().join("MacVaultA");
        let ios_root = dir.path().join("IosVaultA");
        let mac_trash = Arc::new(FakeTrashAdapter::new());
        let ios_trash = Arc::new(FakeTrashAdapter::new());

        let mut mac_vault = Vault::create(&mac_root)
            .expect("create mac")
            .with_trash_adapter(mac_trash.clone());
        let asset = mac_vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "poster.pdf".to_string(),
                bytes: b"%PDF-1.4 original".to_vec(),
                ..Default::default()
            })
            .expect("asset");

        let transport = InMemoryPeerTransport::new(mac_vault, "MacBook Pro").with_chunk_size(64);
        let cfg = PeerSyncSessionConfig {
            device_id: "iphone-lww-a".to_string(),
            device_name: "Teacher iPhone".to_string(),
            expected_vault_id: None,
            oversized_inbox_threshold_bytes: None,
            auto_offload_archived_semesters: false,
            face_cache_path: None,
            active_face_model_id: None,
            trash_policy: SyncTrashPolicy::Custom(ios_trash.clone()),
        };
        run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("bootstrap");

        // iPhone replaces offline FIRST (older HLC).
        {
            let mut ios = Vault::open(&ios_root)
                .expect("open ios")
                .with_trash_adapter(ios_trash.clone());
            ios.replace_asset_file_from_bytes(
                &asset.id,
                "poster.pdf",
                b"%PDF-1.4 ios-older-offline-edit",
                false,
            )
            .expect("ios offline replace");
        }
        // Ensure Mac's wall-clock HLC is strictly newer.
        std::thread::sleep(std::time::Duration::from_millis(5));
        transport.with_server_vault(|mac| {
            mac.replace_asset_file_from_bytes(
                &asset.id,
                "poster.pdf",
                b"%PDF-1.4 mac-newer-winner",
                false,
            )
            .expect("mac offline replace");
        });
        let mac_trashed_before_sync = mac_trash.trashed_paths().len();

        run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("sync converge A");

        // Mac's winning file was NOT clobbered and NOT trashed by iPhone's stale upload.
        transport.with_server_vault(|mac| {
            assert_eq!(
                fs::read(mac.asset_dir(&asset.id).join("poster.pdf")).expect("mac winner"),
                b"%PDF-1.4 mac-newer-winner"
            );
            assert_eq!(
                mac_trash.trashed_paths().len(),
                mac_trashed_before_sync,
                "stale upload must not trash Mac's winning file"
            );
        });
        // iPhone converged to Mac's winning file and trashed its superseded offline edit.
        let ios = Vault::open(&ios_root).expect("open ios");
        assert_eq!(
            fs::read(ios.asset_dir(&asset.id).join("poster.pdf")).expect("ios converged"),
            b"%PDF-1.4 mac-newer-winner"
        );
        assert!(
            ios_trash.trashed_paths().len() >= 2,
            "iPhone trashed original on local replace and superseded offline edit on sync convergence"
        );
    }

    // Subcase B: iPhone edit has strictly newer HLC -> iPhone wins LWW; Mac trashes its superseded
    // offline replacement file to Mac Trash and converges to iPhone's file.
    {
        let dir = TempDir::new().expect("temp dir");
        let mac_root = dir.path().join("MacVaultB");
        let ios_root = dir.path().join("IosVaultB");
        let mac_trash = Arc::new(FakeTrashAdapter::new());
        let ios_trash = Arc::new(FakeTrashAdapter::new());

        let mut mac_vault = Vault::create(&mac_root)
            .expect("create mac")
            .with_trash_adapter(mac_trash.clone());
        let asset = mac_vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "poster.pdf".to_string(),
                bytes: b"%PDF-1.4 original".to_vec(),
                ..Default::default()
            })
            .expect("asset");

        let transport = InMemoryPeerTransport::new(mac_vault, "MacBook Pro").with_chunk_size(64);
        let cfg = PeerSyncSessionConfig {
            device_id: "iphone-lww-b".to_string(),
            device_name: "Teacher iPhone".to_string(),
            expected_vault_id: None,
            oversized_inbox_threshold_bytes: None,
            auto_offload_archived_semesters: false,
            face_cache_path: None,
            active_face_model_id: None,
            trash_policy: SyncTrashPolicy::Custom(ios_trash.clone()),
        };
        run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("bootstrap");

        // Mac replaces offline FIRST (older HLC).
        transport.with_server_vault(|mac| {
            mac.replace_asset_file_from_bytes(
                &asset.id,
                "poster.pdf",
                b"%PDF-1.4 mac-older-offline-edit",
                false,
            )
            .expect("mac offline replace");
        });
        let mac_trashed_before_sync = mac_trash.trashed_paths().len();

        // Ensure iPhone's wall-clock HLC is strictly newer.
        std::thread::sleep(std::time::Duration::from_millis(5));
        {
            let mut ios = Vault::open(&ios_root)
                .expect("open ios")
                .with_trash_adapter(ios_trash.clone());
            ios.replace_asset_file_from_bytes(
                &asset.id,
                "poster.pdf",
                b"%PDF-1.4 ios-newer-winner",
                false,
            )
            .expect("ios offline replace");
        }

        run_peer_sync(&ios_root, &cfg, &transport, None, None).expect("sync converge B");

        // Mac converged to iPhone's winning file AND routed its superseded offline edit to Trash!
        transport.with_server_vault(|mac| {
            assert_eq!(
                fs::read(mac.asset_dir(&asset.id).join("poster.pdf")).expect("mac converged"),
                b"%PDF-1.4 ios-newer-winner"
            );
            assert_eq!(
                mac_trash.trashed_paths().len(),
                mac_trashed_before_sync + 1,
                "Mac must trash its superseded concurrent offline file before overwriting"
            );
        });
        let ios = Vault::open(&ios_root).expect("open ios");
        assert_eq!(
            fs::read(ios.asset_dir(&asset.id).join("poster.pdf")).expect("ios winner"),
            b"%PDF-1.4 ios-newer-winner"
        );
    }
}
