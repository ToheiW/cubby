//! End-to-end loopback integration tests driving `cubby_ffi::PeerSyncClient` directly against
//! MacBook's real `SyncServerManager` (`127.0.0.1:0`, real pinned ECDSA P-256 TLS) (`ADR-0015`,
//! `ADR-0016`).

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use axum::body::Body;
use axum::extract::{Path as AxumPath, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use bytes::Bytes;
use chrono::Duration;
use cubby_core::vault::trash::{TrashAdapter, TrashError};
use cubby_core::vault::{
    CreateFileAssetFromBytesInput, CreateLessonInput, CreateThemeInput, ListLessonsInput,
    UpdateLessonInput, Vault,
};
use cubby_ffi::{
    open_or_create_mobile_engine, CreateMobileTodoInput, CubbyFfiError, PeerSyncClient,
    PeerSyncConfig, SaveGeneratedPdfAssetInput, SyncCancellationToken, SyncPhase, SyncProgress,
    SyncProgressCallback,
};
use futures_util::stream;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as HyperAutoBuilder;
use hyper_util::service::TowerToHyperService;
use lesson_vault_lib::sync_server::discovery::{LanDiscoveryAdapter, ServiceAdvertisement};
use lesson_vault_lib::sync_server::tls::{build_server_config, load_or_create_vault_tls_identity};
use lesson_vault_lib::sync_server::SyncServerManager;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

#[derive(Default)]
struct NoopDiscovery;

impl LanDiscoveryAdapter for NoopDiscovery {
    fn start(&self, _ad: &ServiceAdvertisement) -> Result<(), String> {
        Ok(())
    }

    fn stop(&self) {}
}

#[derive(Default)]
struct FakeTrashAdapter;

impl TrashAdapter for FakeTrashAdapter {
    fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
        for path in paths {
            if path.is_file() {
                fs::remove_file(path).map_err(|e| TrashError::Failed {
                    path: path.clone(),
                    message: e.to_string(),
                })?;
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct RecordingProgress {
    events: Mutex<Vec<SyncProgress>>,
}

impl RecordingProgress {
    fn snapshot(&self) -> Vec<SyncProgress> {
        self.events.lock().expect("progress lock").clone()
    }
}

impl SyncProgressCallback for RecordingProgress {
    fn on_progress(&self, progress: SyncProgress) {
        self.events.lock().expect("progress lock").push(progress);
    }
}

fn start_sync_manager(config_dir: PathBuf) -> SyncServerManager {
    SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter),
        Arc::new(NoopDiscovery),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    )
}

#[tokio::test]
async fn pairing_pinned_tls_mismatch_and_vault_mismatch_rejection() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let _mac = Vault::create(&mac_root).expect("mac vault");

    let manager = start_sync_manager(config_dir);
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.expect("qr payload");
    let port = manager.bound_addr().expect("addr").port();

    let client = PeerSyncClient::new();

    // 1. Wrong TLS fingerprint MUST be rejected deterministically as `TlsPinMismatch`.
    let wrong_fp = "0".repeat(64);
    let tls_err = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            wrong_fp,
            qr.pairing_code.clone(),
            "ios-device-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect_err("wrong TLS pin must fail");
    assert!(
        matches!(tls_err, CubbyFfiError::TlsPinMismatch { .. }),
        "expected TlsPinMismatch, got {tls_err:?}"
    );

    // 2. Wrong pairing code with valid pinned TLS returns `Unauthorized`.
    let auth_err = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            "BAD-CODE".to_string(),
            "ios-device-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect_err("bad pairing code must fail");
    assert!(
        matches!(auth_err, CubbyFfiError::Unauthorized { .. }),
        "expected Unauthorized, got {auth_err:?}"
    );

    // 3. Valid pairing succeeds and returns Bearer token + vault_id.
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code.clone(),
            "ios-device-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair ok");
    assert_eq!(paired.vault_id, qr.vault_id);
    assert_eq!(paired.bearer_token.len(), 64);

    // 4. Syncing a non-empty local Vault belonging to a different vault_id fails with `VaultMismatch`.
    let other_vault_root = dir.path().join("DifferentVault");
    {
        let other = Vault::create(&other_vault_root).expect("other vault");
        other
            .create_theme(CreateThemeInput {
                name: "Other School".to_string(),
                icon: "folder".to_string(),
                color: "amber".to_string(),
            })
            .expect("theme");
    }

    let mismatch_err = client
        .sync_with_peer(
            other_vault_root.to_string_lossy().into_owned(),
            PeerSyncConfig {
                host: "127.0.0.1".to_string(),
                port,
                cert_fingerprint: qr.cert_fingerprint.clone(),
                bearer_token: paired.bearer_token.clone(),
                device_id: "ios-device-1".to_string(),
                device_name: "Teacher iPhone".to_string(),
                expected_vault_id: Some(paired.vault_id),
                oversized_inbox_threshold_bytes: None,
                auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
            },
            None,
            None,
        )
        .await
        .expect_err("different non-empty vault must fail with VaultMismatch");
    assert!(
        matches!(mismatch_err, CubbyFfiError::VaultMismatch { .. }),
        "expected VaultMismatch, got {mismatch_err:?}"
    );

    // 5. Even when `expected_vault_id` is `None` (pre-bootstrap caller), a non-empty foreign Vault
    //    MUST still fail with `VaultMismatch` and leave local teacher data 100% intact!
    let mismatch_none_err = client
        .sync_with_peer(
            other_vault_root.to_string_lossy().into_owned(),
            PeerSyncConfig {
                host: "127.0.0.1".to_string(),
                port,
                cert_fingerprint: qr.cert_fingerprint,
                bearer_token: paired.bearer_token,
                device_id: "ios-device-1".to_string(),
                device_name: "Teacher iPhone".to_string(),
                expected_vault_id: None,
                oversized_inbox_threshold_bytes: None,
                auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
            },
            None,
            None,
        )
        .await
        .expect_err("non-empty foreign vault with expected_vault_id=None must fail with VaultMismatch");
    assert!(
        matches!(mismatch_none_err, CubbyFfiError::VaultMismatch { .. }),
        "expected VaultMismatch, got {mismatch_none_err:?}"
    );
    let intact = Vault::open(&other_vault_root).expect("foreign vault still openable");
    assert!(
        intact
            .list_themes()
            .unwrap()
            .iter()
            .any(|t| t.name == "Other School"),
        "foreign local Vault data must not be overwritten by bootstrap"
    );
}

#[tokio::test]
async fn full_bootstrap_with_determinate_progress_oversized_warning_and_live_engine_reopen() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mut mac = Vault::create(&mac_root).expect("mac vault");
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Animals".to_string(),
            icon: "paw-print".to_string(),
            color: "emerald".to_string(),
        })
        .expect("theme");
    let lesson = mac
        .create_lesson(CreateLessonInput {
            title: "Jungle Sounds".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson");
    let pdf = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "jungle-cards.pdf".to_string(),
            bytes: b"%PDF-1.4 jungle flashcards".to_vec(),
            theme_ids: vec![theme.id.clone()],
            lesson_id: Some(lesson.summary.id.clone()),
            ..Default::default()
        })
        .expect("pdf");
    let audio = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "lion-roar.mp3".to_string(),
            bytes: b"ID3-lion-roar-audio-payload".to_vec(),
            theme_ids: vec![theme.id],
            lesson_id: Some(lesson.summary.id.clone()),
            ..Default::default()
        })
        .expect("audio");
    // Drop an Inbox file > 128 bytes so a custom 128-byte threshold triggers the oversized warning.
    fs::write(mac.inbox_dir().join("large-video.bin"), vec![0x42u8; 512]).expect("inbox file");
    let mac_meta = mac.sync_meta().expect("mac meta");
    drop(mac);

    // Pre-open a live `CubbyMobileEngine` on an empty virgin iOS Vault before bootstrap to prove
    // inode auto-reopen works seamlessly after bootstrap replaces `vault.db`!
    let ios_engine = open_or_create_mobile_engine(ios_root.to_string_lossy().into_owned())
        .await
        .expect("ios engine pre-open");
    assert_eq!(ios_engine.get_library().await.expect("empty lib").lessons.len(), 0);

    let manager = start_sync_manager(config_dir);
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-boot-1".to_string(),
            "Scott's iPhone".to_string(),
        )
        .await
        .expect("pair");

    let recorder = Arc::new(RecordingProgress::default());
    let summary = client
        .sync_with_peer(
            ios_root.to_string_lossy().into_owned(),
            PeerSyncConfig {
                host: "127.0.0.1".to_string(),
                port,
                cert_fingerprint: qr.cert_fingerprint,
                bearer_token: paired.bearer_token.clone(),
                device_id: "ios-boot-1".to_string(),
                device_name: "Scott's iPhone".to_string(),
                expected_vault_id: Some(paired.vault_id.clone()),
                oversized_inbox_threshold_bytes: Some(128),
                auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
            },
            Some(recorder.clone()),
            None,
        )
        .await
        .expect("bootstrap sync");

    assert!(summary.did_bootstrap);
    assert_eq!(summary.vault_id, mac_meta.vault_id);
    assert_eq!(summary.downloaded_blobs, 3);
    assert_eq!(summary.oversized_inbox_warnings.len(), 1);
    assert_eq!(
        summary.oversized_inbox_warnings[0].relative_path,
        "large-video.bin"
    );

    // Verify determinate progress callbacks fired across Handshaking -> BootstrappingDatabase -> DownloadingBlobs -> Completed.
    let progress = recorder.snapshot();
    assert!(progress.iter().any(|p| p.phase == SyncPhase::Handshaking));
    assert!(progress
        .iter()
        .any(|p| p.phase == SyncPhase::BootstrappingDatabase));
    let dl_events: Vec<&SyncProgress> = progress
        .iter()
        .filter(|p| p.phase == SyncPhase::DownloadingBlobs)
        .collect();
    assert!(dl_events.iter().any(|p| p.total_files == 3 && p.completed_files == 1));
    assert!(dl_events.iter().any(|p| p.total_files == 3 && p.completed_files == 3));
    assert_eq!(progress.last().expect("last").phase, SyncPhase::Completed);

    // Live pre-opened `CubbyMobileEngine` automatically detects replaced `vault.db` inode!
    let lib = ios_engine.get_library().await.expect("reopened lib");
    assert_eq!(lib.lessons.len(), 1);
    assert_eq!(lib.lessons[0].title, "Jungle Sounds");
    assert_eq!(lib.assets.len(), 2);
    assert_eq!(lib.inbox_count, 1);

    let sync_status = ios_engine
        .get_sync_status(None)
        .await
        .expect("ios sync status");
    assert_eq!(sync_status.vault_id, mac_meta.vault_id);
    assert_eq!(sync_status.device_id, "ios-boot-1");
    assert_ne!(sync_status.device_id, mac_meta.device_id);
    assert_eq!(sync_status.pending_unsynced_edit_count, 0);

    // Follow-up incremental sync using `sync_status.device_id` succeeds with zero 403 mismatch!
    let follow_up = client
        .sync_with_peer(
            ios_root.to_string_lossy().into_owned(),
            PeerSyncConfig {
                host: "127.0.0.1".to_string(),
                port,
                cert_fingerprint: paired.cert_fingerprint,
                bearer_token: paired.bearer_token,
                device_id: sync_status.device_id,
                device_name: "Scott's iPhone".to_string(),
                expected_vault_id: Some(sync_status.vault_id),
                oversized_inbox_threshold_bytes: Some(128),
                auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
            },
            None,
            None,
        )
        .await
        .expect("follow-up incremental sync with sync_status.device_id");
    assert!(!follow_up.did_bootstrap);

    // Verify downloaded files exist on disk with exact bytes.
    assert_eq!(
        fs::read(ios_root.join(pdf.relative_path.unwrap())).unwrap(),
        b"%PDF-1.4 jungle flashcards"
    );
    assert_eq!(
        fs::read(ios_root.join(audio.relative_path.unwrap())).unwrap(),
        b"ID3-lion-roar-audio-payload"
    );
    assert_eq!(
        fs::read(ios_root.join("inbox").join("large-video.bin")).unwrap(),
        vec![0x42u8; 512]
    );
}

#[tokio::test]
async fn incremental_bidirectional_push_pull_conflict_merge_and_inbox_sync() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let staging_dir = dir.path().join("Staging");
    fs::create_dir_all(&staging_dir).expect("staging");

    let mut mac = Vault::create(&mac_root).expect("mac vault");
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Phonics".to_string(),
            icon: "book".to_string(),
            color: "sky".to_string(),
        })
        .expect("theme");
    let shared_lesson = mac
        .create_lesson(CreateLessonInput {
            title: "Vowel Hop".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson");
    mac.update_lesson(UpdateLessonInput {
        id: shared_lesson.summary.id.clone(),
        title: None,
        aims_markdown: Some("Base aims".to_string()),
    })
    .expect("base aims");
    drop(mac);

    let manager = start_sync_manager(config_dir);
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-inc-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");

    let sync_cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-inc-1".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
    };

    // Initial bootstrap.
    let boot = client
        .sync_with_peer(
            ios_root.to_string_lossy().into_owned(),
            sync_cfg.clone(),
            None,
            None,
        )
        .await
        .expect("bootstrap");
    assert!(boot.did_bootstrap);

    let ios_engine = open_or_create_mobile_engine(ios_root.to_string_lossy().into_owned())
        .await
        .expect("ios engine");

    // Offline iPhone edits: concurrent Lesson note edit, generated PDF Asset, Todo, staged Inbox file (with CJK + spaces!).
    ios_engine
        .update_lesson(
            shared_lesson.summary.id.clone(),
            None,
            Some("iPhone note: bring beanbags".to_string()),
        )
        .await
        .expect("ios note");
    let generated_pdf = ios_engine
        .save_generated_pdf_asset(SaveGeneratedPdfAssetInput {
            filename: "vowel worksheet 练习.pdf".to_string(),
            pdf_bytes: b"%PDF-1.7 iPhone A4 worksheet".to_vec(),
            title: Some("Vowel Worksheet".to_string()),
            notes_markdown: "Generated offline".to_string(),
            theme_ids: vec![theme.id.clone()],
            tag_names: vec!["Phonics".to_string()],
            lesson_id: Some(shared_lesson.summary.id.clone()),
            group_id: None,
            allow_new_tags: true,
        })
        .await
        .expect("ios generated pdf");
    let ios_todo = ios_engine
        .create_calendar_todo(CreateMobileTodoInput {
            title: "Laminate vowel cards".to_string(),
            notes: None,
            due_date: Some("2026-09-15".to_string()),
            event_id: None,
        })
        .await
        .expect("ios todo");
    let staged_file = staging_dir.join("wechat.txt");
    fs::write(&staged_file, b"Shared from WeChat on subway").expect("staged");
    let staged_inbox = ios_engine
        .ingest_staged_inbox_file(
            staged_file.to_string_lossy().into_owned(),
            Some("WeChat 课件.txt".to_string()),
        )
        .await
        .expect("ingest staged");

    let pending_before = ios_engine
        .get_sync_status(None)
        .await
        .expect("status before")
        .pending_unsynced_edit_count;
    assert!(pending_before > 0);

    // Concurrent offline MacBook edits on the SAME Lesson + new MacBook Asset + new MacBook Inbox file.
    let mac_pdf = {
        let mut mac = Vault::open(&mac_root).expect("reopen mac");
        mac.update_lesson(UpdateLessonInput {
            id: shared_lesson.summary.id.clone(),
            title: None,
            aims_markdown: Some("Mac note: warm up with alphabet song".to_string()),
        })
        .expect("mac note");
        let pdf = mac
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "alphabet-chart.pdf".to_string(),
                bytes: b"%PDF-1.4 Mac alphabet chart".to_vec(),
                theme_ids: vec![theme.id],
                ..Default::default()
            })
            .expect("mac pdf");
        fs::write(mac.inbox_dir().join("from-mac.txt"), b"MacBook drop").expect("mac inbox");
        pdf
    };

    // Run bidirectional incremental sync!
    let inc = client
        .sync_with_peer(
            ios_root.to_string_lossy().into_owned(),
            sync_cfg,
            None,
            None,
        )
        .await
        .expect("incremental sync");
    assert!(!inc.did_bootstrap);
    assert!(inc.pushed_ops > 0);
    assert!(inc.pulled_ops > 0);
    assert_eq!(inc.uploaded_blobs, 2); // generated PDF + WeChat staged Inbox file
    assert_eq!(inc.downloaded_blobs, 2); // Mac alphabet PDF + Mac Inbox file

    // Pending unsynced edits on iPhone dropped to 0!
    let status_after = ios_engine.get_sync_status(None).await.expect("status after");
    assert_eq!(status_after.pending_unsynced_edit_count, 0);
    assert!(status_after.last_synced_at.is_some());

    // Verify BOTH devices hold the conflict-merged note preserving BOTH edits!
    let ios_lesson = ios_engine
        .get_lesson_detail(shared_lesson.summary.id.clone())
        .await
        .expect("ios lesson");
    let mac_check = Vault::open(&mac_root).expect("mac check");
    let mac_lesson = mac_check
        .get_lesson(&shared_lesson.summary.id)
        .expect("mac lesson");
    assert!(
        mac_lesson.summary.aims_markdown.contains("Mac note: warm up")
            && mac_lesson.summary.aims_markdown.contains("iPhone note: bring beanbags")
            && mac_lesson.summary.aims_markdown.contains("--- Sync Conflict"),
        "expected merged conflict note on MacBook, got: {}",
        mac_lesson.summary.aims_markdown
    );
    assert_eq!(
        ios_lesson.summary.aims_markdown,
        mac_lesson.summary.aims_markdown
    );

    // Verify blobs & entities converged on both sides.
    assert_eq!(
        fs::read(mac_root.join(generated_pdf.relative_path.unwrap())).unwrap(),
        b"%PDF-1.7 iPhone A4 worksheet"
    );
    assert_eq!(
        fs::read(mac_check.inbox_dir().join(&staged_inbox.relative_path)).unwrap(),
        b"Shared from WeChat on subway"
    );
    assert!(mac_check
        .list_calendar_todos()
        .unwrap()
        .iter()
        .any(|t| t.id == ios_todo.id));
    assert_eq!(
        fs::read(ios_root.join(mac_pdf.relative_path.unwrap())).unwrap(),
        b"%PDF-1.4 Mac alphabet chart"
    );
    assert_eq!(
        fs::read(ios_root.join("inbox").join("from-mac.txt")).unwrap(),
        b"MacBook drop"
    );
    assert_eq!(
        mac_check
            .list_lessons(ListLessonsInput::default())
            .unwrap()
            .len(),
        1
    );
}

#[derive(Clone, Copy)]
enum FaultMode {
    TamperFirstAttempt,
    TruncateFirstAttempt,
    StallMidStream,
}

#[derive(Clone)]
struct FaultServerState {
    mode: FaultMode,
    attempts: Arc<AtomicUsize>,
    vault_root: PathBuf,
    vault_id: String,
    server_device_id: String,
}

async fn spawn_fault_tls_server(
    state: FaultServerState,
    config_dir: &std::path::Path,
) -> (SocketAddr, String, tokio::task::JoinHandle<()>) {
    let identity =
        load_or_create_vault_tls_identity(config_dir, &state.vault_id).expect("tls identity");
    let cert_fp = identity.cert_fingerprint.clone();
    let server_cfg = build_server_config(&identity).expect("server cfg");
    let acceptor = TlsAcceptor::from(server_cfg);

    let router = Router::new()
        .route("/sync/handshake", axum::routing::post(fault_handshake))
        .route("/sync/ops", axum::routing::post(fault_push_ops).get(fault_pull_ops))
        .route("/sync/blobs/{sha256}", get(fault_get_blob))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("local addr");

    let handle = tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let acceptor = acceptor.clone();
            let router = router.clone();
            tokio::spawn(async move {
                if let Ok(tls) = acceptor.accept(tcp).await {
                    let io = TokioIo::new(tls);
                    let svc = TowerToHyperService::new(router);
                    let _ = HyperAutoBuilder::new(TokioExecutor::new())
                        .serve_connection(io, svc)
                        .await;
                }
            });
        }
    });

    (addr, cert_fp, handle)
}

async fn fault_handshake(
    State(st): State<FaultServerState>,
) -> axum::Json<cubby_core::vault::HandshakeResponse> {
    let vault = Vault::open(&st.vault_root).expect("open vault");
    let seq = vault.latest_outbox_seq().expect("seq");
    let hlc = vault.sync_meta().expect("meta").last_hlc;
    axum::Json(cubby_core::vault::HandshakeResponse {
        protocol_version: 1,
        vault_id: st.vault_id,
        server_device_id: st.server_device_id,
        server_device_name: "FaultMac".to_string(),
        server_outbox_seq: seq,
        server_last_hlc: hlc,
        peer_last_pulled_seq: 0,
        peer_last_pushed_seq: 0,
        bootstrap_required: false,
    })
}

async fn fault_push_ops(
    State(st): State<FaultServerState>,
) -> axum::Json<cubby_core::vault::SyncOpsPushResponse> {
    let vault = Vault::open(&st.vault_root).expect("open vault");
    let seq = vault.latest_outbox_seq().expect("seq");
    let hlc = vault.sync_meta().expect("meta").last_hlc;
    axum::Json(cubby_core::vault::SyncOpsPushResponse {
        apply_result: Default::default(),
        inbox_result: Default::default(),
        server_outbox_seq: seq,
        server_last_hlc: hlc,
    })
}

async fn fault_pull_ops(
    State(st): State<FaultServerState>,
) -> axum::Json<cubby_core::vault::SyncOpsPullResponse> {
    let vault = Vault::open(&st.vault_root).expect("open vault");
    let ops = vault.list_sync_outbox_since(0).expect("ops");
    let seq = vault.latest_outbox_seq().expect("seq");
    let hlc = vault.sync_meta().expect("meta").last_hlc;
    axum::Json(cubby_core::vault::SyncOpsPullResponse {
        ops,
        inbox_entries: vec![],
        server_outbox_seq: seq,
        server_last_hlc: hlc,
        oversized_inbox_warnings: vec![],
    })
}

async fn fault_get_blob(
    State(st): State<FaultServerState>,
    AxumPath(sha256): AxumPath<String>,
) -> Response {
    let attempt = st.attempts.fetch_add(1, Ordering::SeqCst);
    let vault = Vault::open(&st.vault_root).expect("open vault");
    let path = vault
        .find_blob_path_by_sha256(&sha256)
        .expect("lookup")
        .expect("blob exists");
    let real_bytes = fs::read(&path).expect("read blob");

    match st.mode {
        FaultMode::TamperFirstAttempt if attempt == 0 => {
            let mut corrupted = real_bytes;
            corrupted[0] ^= 0xff;
            Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/octet-stream")
                .header(CONTENT_LENGTH, corrupted.len())
                .body(Body::from(corrupted))
                .unwrap()
        }
        FaultMode::TruncateFirstAttempt if attempt == 0 => {
            let half = real_bytes[..real_bytes.len() / 2].to_vec();
            let declared_len = real_bytes.len();
            // Send only half the bytes while declaring full Content-Length -> simulates mid-transfer EOF.
            let body_stream = stream::once(async move { Ok::<Bytes, std::io::Error>(Bytes::from(half)) });
            Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/octet-stream")
                .header(CONTENT_LENGTH, HeaderValue::from(declared_len))
                .body(Body::from_stream(body_stream))
                .unwrap()
        }
        FaultMode::StallMidStream => {
            let first_chunk = real_bytes[..8].to_vec();
            let declared_len = real_bytes.len();
            let body_stream = stream::unfold(Some(first_chunk), |state| async move {
                match state {
                    Some(chunk) => Some((Ok::<Bytes, std::io::Error>(Bytes::from(chunk)), None)),
                    None => {
                        tokio::time::sleep(StdDuration::from_secs(60)).await;
                        None
                    }
                }
            });
            Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/octet-stream")
                .header(CONTENT_LENGTH, HeaderValue::from(declared_len))
                .body(Body::from_stream(body_stream))
                .unwrap()
        }
        _ => Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_LENGTH, real_bytes.len())
            .body(Body::from(real_bytes))
            .unwrap(),
    }
}

fn setup_fault_vault_pair(
    dir: &TempDir,
) -> (PathBuf, PathBuf, String, String, String) {
    let mac_root = dir.path().join("MacFaultVault");
    let ios_root = dir.path().join("IosFaultVault");
    let mut mac = Vault::create(&mac_root).expect("mac");
    let mac_meta = mac.sync_meta().expect("mac meta");
    let snap = dir.path().join("init-snap.db");
    let snap_meta = mac.create_bootstrap_snapshot(&snap).expect("snap");
    let _ios = cubby_core::vault::install_bootstrap_snapshot(
        &ios_root,
        &snap,
        &mac_meta.device_id,
        "FaultMac",
        snap_meta.outbox_seq,
    )
    .expect("install ios snap");

    // Add a new PDF Asset on Mac AFTER bootstrap so incremental pull requests this blob.
    let asset = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "fault-test.pdf".to_string(),
            bytes: vec![0x25u8; 4096],
            ..Default::default()
        })
        .expect("mac asset");

    (
        mac_root,
        ios_root,
        mac_meta.vault_id,
        mac_meta.device_id,
        asset.relative_path.unwrap(),
    )
}

#[tokio::test]
async fn sha256_blob_tamper_rejection_and_mid_transfer_eof_recovery() {
    // Subcase A: SHA-256 tamper rejected on attempt 1, zero partial/tampered file left, succeeds on attempt 2.
    {
        let dir = TempDir::new().expect("tempdir");
        let (mac_root, ios_root, vault_id, server_device_id, asset_rel) =
            setup_fault_vault_pair(&dir);
        let config_dir = dir.path().join("cfg");
        let attempts = Arc::new(AtomicUsize::new(0));
        let state = FaultServerState {
            mode: FaultMode::TamperFirstAttempt,
            attempts: attempts.clone(),
            vault_root: mac_root.clone(),
            vault_id: vault_id.clone(),
            server_device_id,
        };
        let (addr, cert_fp, server_handle) = spawn_fault_tls_server(state, &config_dir).await;

        let client = PeerSyncClient::new();
        let cfg = PeerSyncConfig {
            host: "127.0.0.1".to_string(),
            port: addr.port(),
            cert_fingerprint: cert_fp,
            bearer_token: "test-token".to_string(),
            device_id: "ios-tamper".to_string(),
            device_name: "iPhone".to_string(),
            expected_vault_id: Some(vault_id),
            oversized_inbox_threshold_bytes: None,
            auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
        };

        let err = client
            .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
            .await
            .expect_err("tampered blob must be rejected");
        assert!(
            matches!(err, CubbyFfiError::IntegrityError { .. }),
            "expected IntegrityError, got {err:?}"
        );
        assert!(
            !ios_root.join(&asset_rel).exists(),
            "tampered blob must never be installed on disk"
        );

        // Retry against healthy attempt 2 succeeds cleanly!
        let ok = client
            .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg, None, None)
            .await
            .expect("retry after tamper succeeds");
        assert_eq!(ok.downloaded_blobs, 1);
        assert_eq!(fs::read(ios_root.join(&asset_rel)).unwrap().len(), 4096);
        server_handle.abort();
    }

    // Subcase B: Mid-transfer EOF rejected on attempt 1 with zero stray files, recovers cleanly on attempt 2.
    {
        let dir = TempDir::new().expect("tempdir");
        let (mac_root, ios_root, vault_id, server_device_id, asset_rel) =
            setup_fault_vault_pair(&dir);
        let config_dir = dir.path().join("cfg");
        let attempts = Arc::new(AtomicUsize::new(0));
        let state = FaultServerState {
            mode: FaultMode::TruncateFirstAttempt,
            attempts: attempts.clone(),
            vault_root: mac_root.clone(),
            vault_id: vault_id.clone(),
            server_device_id,
        };
        let (addr, cert_fp, server_handle) = spawn_fault_tls_server(state, &config_dir).await;

        let client = PeerSyncClient::new();
        let cfg = PeerSyncConfig {
            host: "127.0.0.1".to_string(),
            port: addr.port(),
            cert_fingerprint: cert_fp,
            bearer_token: "test-token".to_string(),
            device_id: "ios-eof".to_string(),
            device_name: "iPhone".to_string(),
            expected_vault_id: Some(vault_id),
            oversized_inbox_threshold_bytes: None,
            auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
        };

        let err = client
            .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
            .await
            .expect_err("mid-transfer EOF must fail");
        assert!(
            matches!(
                err,
                CubbyFfiError::IntegrityError { .. } | CubbyFfiError::Network { .. }
            ),
            "expected IntegrityError or Network on EOF, got {err:?}"
        );
        assert!(!ios_root.join(&asset_rel).exists());

        // Attempt 2 recovers seamlessly and downloads the full verified blob!
        let recovered = client
            .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg, None, None)
            .await
            .expect("recovery after EOF succeeds");
        assert_eq!(recovered.downloaded_blobs, 1);
        assert_eq!(fs::read(ios_root.join(&asset_rel)).unwrap().len(), 4096);
        server_handle.abort();
    }
}

#[tokio::test]
async fn tokio_cancellation_token_aborts_in_flight_blob_transfer_cleanly() {
    let dir = TempDir::new().expect("tempdir");
    let (mac_root, ios_root, vault_id, server_device_id, asset_rel) = setup_fault_vault_pair(&dir);
    let config_dir = dir.path().join("cfg");

    let state = FaultServerState {
        mode: FaultMode::StallMidStream,
        attempts: Arc::new(AtomicUsize::new(0)),
        vault_root: mac_root,
        vault_id: vault_id.clone(),
        server_device_id,
    };
    let (addr, cert_fp, server_handle) = spawn_fault_tls_server(state, &config_dir).await;

    let client = PeerSyncClient::new();
    let cancel_token = SyncCancellationToken::new();
    let cancel_trigger = cancel_token.clone();

    tokio::spawn(async move {
        tokio::time::sleep(StdDuration::from_millis(120)).await;
        cancel_trigger.cancel();
    });

    let started = std::time::Instant::now();
    let err = client
        .sync_with_peer(
            ios_root.to_string_lossy().into_owned(),
            PeerSyncConfig {
                host: "127.0.0.1".to_string(),
                port: addr.port(),
                cert_fingerprint: cert_fp,
                bearer_token: "test-token".to_string(),
                device_id: "ios-cancel".to_string(),
                device_name: "iPhone".to_string(),
                expected_vault_id: Some(vault_id),
                oversized_inbox_threshold_bytes: None,
                auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
            },
            None,
            Some(cancel_token.clone()),
        )
        .await
        .expect_err("cancelled sync must return Cancelled error");

    assert!(
        matches!(err, CubbyFfiError::Cancelled { .. }),
        "expected Cancelled, got {err:?}"
    );
    assert!(
        started.elapsed() < StdDuration::from_secs(3),
        "cancellation took too long: {:?}",
        started.elapsed()
    );
    assert!(cancel_token.is_cancelled());
    assert!(!ios_root.join(&asset_rel).exists());

    // Confirm RAII guard removed all temporary `.cubby-blob-dl-*.tmp` files inside assets/.
    let asset_dir = ios_root.join(&asset_rel).parent().unwrap().to_path_buf();
    if asset_dir.is_dir() {
        for entry in fs::read_dir(&asset_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.ends_with(".tmp"),
                "stray temp file left behind after cancel: {name}"
            );
        }
    }

    server_handle.abort();
}

#[tokio::test]
async fn duplicate_content_asset_uploads_to_distinct_path_on_macbook() {
    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacDupVault");
    let ios_root = dir.path().join("IosDupVault");

    let identical_bytes = b"%PDF-1.7 identical content shared by two distinct Assets".to_vec();
    let mac_asset_rel = {
        let mut mac = Vault::create(&mac_root).expect("mac vault");
        let a1 = mac
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "original.pdf".to_string(),
                bytes: identical_bytes.clone(),
                ..Default::default()
            })
            .expect("mac asset");
        a1.relative_path.unwrap()
    };

    let manager = start_sync_manager(config_dir);
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-dup-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");

    let cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-dup-1".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
    };

    // Bootstrap iPhone first.
    let boot = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("bootstrap");
    assert!(boot.did_bootstrap);

    // Create a second Asset on iPhone with the EXACT SAME bytes/SHA-256 as MacBook's `original.pdf`.
    let ios_engine = open_or_create_mobile_engine(ios_root.to_string_lossy().into_owned())
        .await
        .expect("ios engine");
    let duplicate_asset = ios_engine
        .save_generated_pdf_asset(SaveGeneratedPdfAssetInput {
            filename: "duplicate-copy.pdf".to_string(),
            pdf_bytes: identical_bytes.clone(),
            title: Some("Duplicate Copy".to_string()),
            notes_markdown: String::new(),
            theme_ids: vec![],
            tag_names: vec![],
            lesson_id: None,
            group_id: None,
            allow_new_tags: false,
        })
        .await
        .expect("save duplicate pdf");
    let dup_rel = duplicate_asset.relative_path.expect("dup rel");
    assert_ne!(dup_rel, mac_asset_rel);

    // Incremental sync MUST upload the duplicate-content Asset to its distinct path on MacBook!
    let inc = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg, None, None)
        .await
        .expect("incremental sync");
    assert_eq!(inc.uploaded_blobs, 1);

    // Verify BOTH files exist on MacBook's disk and neither Asset is missing!
    assert_eq!(fs::read(mac_root.join(&mac_asset_rel)).unwrap(), identical_bytes);
    assert_eq!(
        fs::read(mac_root.join(&dup_rel)).expect("duplicate Asset file must exist on MacBook disk"),
        identical_bytes
    );
    let mac_check = Vault::open(&mac_root).expect("mac reopen");
    let mac_dup = mac_check
        .get_asset(&duplicate_asset.id)
        .expect("mac has dup asset");
    assert!(!mac_dup.is_missing, "duplicate Asset must not be missing on MacBook");
}

#[tokio::test]
async fn peer_sync_client_fetches_print_provisioning_and_syncs_office_pdf_cache_over_pinned_tls() {
    use cubby_core::vault::compute_file_sha256;
    use cubby_ffi::{FfiDriverDialect, FfiPrinterAuthStatus};
    use cubby_print::DriverDialect;
    use lesson_vault_lib::sync_server::printing::{
        MobilePrintProvisioningResponse, MobilePrinterAuthStatus, OfficePrintPdfEntry,
        OfficePrintPdfManifest, ProvisionedMobilePrinter, SyncPrintProvider,
        OFFICE_PDF_MANIFEST_SCHEMA_VERSION, PRINT_PROVISIONING_SCHEMA_VERSION,
    };

    struct LoopbackPrintProvider {
        pdf_path: PathBuf,
        pdf_sha256: String,
        source_sha256: String,
        asset_id: String,
        pdf_size_bytes: u64,
    }

    impl SyncPrintProvider for LoopbackPrintProvider {
        fn provision_mobile_printers(&self) -> Result<MobilePrintProvisioningResponse, String> {
            Ok(MobilePrintProvisioningResponse {
                schema_version: PRINT_PROVISIONING_SCHEMA_VERSION,
                provisioned_at: "2026-12-14T08:00:00Z".to_string(),
                printers: vec![ProvisionedMobilePrinter {
                    id: "school-c458".to_string(),
                    name: "KONICA MINOLTA bizhub C458".to_string(),
                    host: "192.168.48.255".to_string(),
                    raw_port: 9100,
                    ipp_uri: Some("http://192.168.48.255:631/ipp".to_string()),
                    driver_dialect: DriverDialect::KonicaMinoltaC458,
                    is_default: true,
                    max_copies_per_item: 80,
                    max_total_sheets_per_batch: 400,
                    auth_status: MobilePrinterAuthStatus::Ready,
                    auth_summary: "User Auth ready".to_string(),
                    pjl_auth_lines: vec![
                        "@PJL SET KMUSERNAME=\"teacher\"".to_string(),
                        "@PJL SET KMUSERKEY2=\"OPAQUE_ENCRYPTED_KEY\"".to_string(),
                    ],
                }],
            })
        }

        fn list_scheduled_office_pdfs(
            &self,
            _vault: &Vault,
            today_iso: &str,
        ) -> Result<OfficePrintPdfManifest, String> {
            Ok(OfficePrintPdfManifest {
                schema_version: OFFICE_PDF_MANIFEST_SCHEMA_VERSION,
                today: today_iso.to_string(),
                current_week_start: "2026-12-14".to_string(),
                next_week_start: "2026-12-21".to_string(),
                entries: vec![OfficePrintPdfEntry {
                    asset_id: self.asset_id.clone(),
                    source_sha256: self.source_sha256.clone(),
                    pdf_sha256: self.pdf_sha256.clone(),
                    pdf_size_bytes: self.pdf_size_bytes,
                    converted_at: "2026-12-14T08:05:00Z".to_string(),
                }],
            })
        }

        fn open_office_print_pdf(
            &self,
            _vault: &Vault,
            asset_id: &str,
        ) -> Result<Option<(PathBuf, String)>, String> {
            if asset_id == self.asset_id {
                Ok(Some((self.pdf_path.clone(), self.pdf_sha256.clone())))
            } else {
                Ok(None)
            }
        }
    }

    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let _mac = Vault::create(&mac_root).expect("mac vault");

    let cached_pdf_path = dir.path().join("mac-office-converted.pdf");
    let pdf_bytes = b"%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n";
    fs::write(&cached_pdf_path, pdf_bytes).expect("write fake office pdf");
    let pdf_sha256 = compute_file_sha256(&cached_pdf_path).expect("hash pdf");
    let source_sha256 = "a".repeat(64);
    let asset_id = "office-asset-42".to_string();

    let provider = Arc::new(LoopbackPrintProvider {
        pdf_path: cached_pdf_path,
        pdf_sha256: pdf_sha256.clone(),
        source_sha256: source_sha256.clone(),
        asset_id: asset_id.clone(),
        pdf_size_bytes: pdf_bytes.len() as u64,
    });

    let manager = start_sync_manager(config_dir).with_print_provider(provider);
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.expect("qr payload");
    let port = manager.bound_addr().expect("addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-print-test".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");

    let cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-print-test".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
    };

    // 1. Fetch provisioned printers + verify Debug redacts opaque KM PJL auth lines.
    let prov = client
        .fetch_print_provisioning(cfg.clone(), None)
        .await
        .expect("fetch_print_provisioning")
        .expect("some provisioning payload");
    assert_eq!(prov.printers.len(), 1);
    let p = &prov.printers[0];
    assert_eq!(p.id, "school-c458");
    assert_eq!(p.driver_dialect, FfiDriverDialect::KonicaMinoltaC458);
    assert_eq!(p.auth_status, FfiPrinterAuthStatus::Ready);
    assert_eq!(p.pjl_auth_lines.len(), 2);
    let debug_str = format!("{p:?}");
    assert!(debug_str.contains("[REDACTED; 2 lines]"));
    assert!(!debug_str.contains("OPAQUE_ENCRYPTED_KEY"));

    // 2. Sync Office PDF cache into a clean dir with a stale file that must be pruned.
    let ios_cache_dir = dir.path().join("ios-office-pdf-cache");
    fs::create_dir_all(&ios_cache_dir).expect("mkdir cache");
    let stale_pdf = ios_cache_dir.join("stale-old-asset.pdf");
    fs::write(&stale_pdf, b"%PDF-1.4\nstale\n%%EOF\n").expect("write stale pdf");

    let sync_res = client
        .sync_office_print_pdfs(
            cfg.clone(),
            ios_cache_dir.to_string_lossy().into_owned(),
            Some("2026-12-14".to_string()),
            None,
        )
        .await
        .expect("sync_office_print_pdfs")
        .expect("some office pdf result");

    assert_eq!(sync_res.downloaded_count, 1);
    assert_eq!(sync_res.pruned_count, 1);
    assert_eq!(sync_res.entries.len(), 1);
    assert_eq!(sync_res.entries[0].asset_id, asset_id);
    assert_eq!(sync_res.entries[0].source_sha256, source_sha256);
    assert_eq!(sync_res.entries[0].pdf_sha256, pdf_sha256);
    assert!(!stale_pdf.exists(), "stale Office PDF must be pruned");
    assert_eq!(
        fs::read(ios_cache_dir.join(format!("{asset_id}.pdf"))).expect("cached pdf"),
        pdf_bytes
    );
    assert!(ios_cache_dir.join("manifest.json").is_file());

    // 3. Second sync reuses the already-cached verified PDF with 0 downloads.
    let second_res = client
        .sync_office_print_pdfs(
            cfg,
            ios_cache_dir.to_string_lossy().into_owned(),
            Some("2026-12-14".to_string()),
            None,
        )
        .await
        .expect("second sync_office_print_pdfs")
        .expect("some office pdf result");
    assert_eq!(second_res.downloaded_count, 0);
    assert_eq!(second_res.pruned_count, 0);
    assert_eq!(second_res.entries.len(), 1);
}

#[tokio::test]
async fn peer_sync_client_roundtrips_classroom_hub_ops_and_classroom_photos_blobs_over_pinned_tls() {
    use cubby_core::vault::trash::FakeTrashAdapter as CoreRecordingTrash;
    use cubby_core::vault::{
        compute_bytes_sha256, ClassroomMediaTarget, VAULT_DB_FILENAME,
    };

    let dir = TempDir::new().expect("temp dir");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let config_dir = dir.path().join("Config");

    let mac_trash = Arc::new(CoreRecordingTrash::new());
    let mut mac_vault = Vault::create(&mac_root)
        .expect("create mac vault")
        .with_trash_adapter(mac_trash.clone());

    let open_db = |root: &std::path::Path| -> rusqlite::Connection {
        let conn = rusqlite::Connection::open(root.join(VAULT_DB_FILENAME)).expect("open db");
        conn.pragma_update(None, "foreign_keys", "ON")
            .expect("enable fk");
        conn
    };

    // Seed baseline Classroom Hub entities + all 4 managed media types on MacBook.
    {
        let conn = open_db(&mac_root);
        conn.execute_batch(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES ('cls-loop', 'K2 Bears', '2026-27', 3, 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');
             INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
             VALUES ('sem-loop', '2026-27 Fall', '2026-09-01', '2027-01-31', 0, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z');",
        )
        .expect("seed class/semester");
    }

    let (boot_avatar, ()) = mac_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "mia_v1.png",
            b"boot-avatar-mia-v1",
            ClassroomMediaTarget::Avatar {
                student_id: "stu-mia".to_string(),
                token: "tok-mia-1".to_string(),
            },
            |_v, m| {
                let conn = open_db(&mac_root);
                conn.execute(
                    "INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
                     VALUES ('stu-mia', 'cls-loop', 'Mia Chen', 'Mia', '[]', NULL, 'blue', ?1, ?2, 1, 1, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("stage boot avatar");

    let (boot_cover, ()) = mac_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "leaf_cover.webp",
            b"boot-cover-leaf",
            ClassroomMediaTarget::Cover {
                activity_id: "act-leaf".to_string(),
                token: "tok-cov-1".to_string(),
            },
            |_v, m| {
                let conn = open_db(&mac_root);
                conn.execute(
                    "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
                     VALUES ('act-leaf', 'cls-loop', 'sem-loop', 'Leaf Prints', NULL, ?1, ?2, '2026-10-01', 'art', '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("stage boot cover");

    let (boot_photo, ()) = mac_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "leaf_photo.jpg",
            b"boot-photo-leaf-001",
            ClassroomMediaTarget::Photo {
                photo_id: "ph-boot".to_string(),
            },
            |_v, m| {
                let conn = open_db(&mac_root);
                conn.execute(
                    "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                     VALUES ('ph-boot', 'act-leaf', ?1, ?2, ?3, 'leaf_photo.jpg', NULL, '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("stage boot photo");

    let (boot_enrol, ()) = mac_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "mia_enrol.jpg",
            b"boot-enrol-mia-crop",
            ClassroomMediaTarget::Enrolment {
                face_ref_id: "fr-boot".to_string(),
            },
            |_v, m| {
                let conn = open_db(&mac_root);
                conn.execute(
                    "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
                     VALUES ('fr-boot', 'stu-mia', NULL, ?1, ?2, ?3, 0.1, 0.1, 0.25, 0.25, '2026-10-01T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("stage boot enrol");

    let manager = SyncServerManager::with_options(
        config_dir,
        mac_trash.clone(),
        Arc::new(NoopDiscovery),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager
        .enable_for_vault(&mac_root)
        .expect("start sync server");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("bound addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-classroom-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");

    let cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-classroom-1".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
    };

    // 1. First-time pinned-TLS bootstrap must hydrate all 4 classroom_photos/ blob types on iPhone!
    let boot = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("bootstrap");
    assert!(boot.did_bootstrap);
    assert_eq!(boot.downloaded_blobs, 4);

    assert_eq!(fs::read(ios_root.join(&boot_avatar.relative_path)).unwrap(), b"boot-avatar-mia-v1");
    assert_eq!(fs::read(ios_root.join(&boot_cover.relative_path)).unwrap(), b"boot-cover-leaf");
    assert_eq!(fs::read(ios_root.join(&boot_photo.relative_path)).unwrap(), b"boot-photo-leaf-001");
    assert_eq!(fs::read(ios_root.join(&boot_enrol.relative_path)).unwrap(), b"boot-enrol-mia-crop");

    // 2. Bidirectional incremental sync:
    //    - iPhone creates a new student avatar, a new classroom photo, a new enrolment face, and an observation.
    //    - MacBook creates a new activity cover AND replaces Mia's avatar (unhydrated incremental pull of covers/ & avatars/!).
    let mut ios_vault = Vault::open(&ios_root).expect("open ios vault");
    let (ios_avatar, ()) = ios_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "leo_ios.png",
            b"ios-avatar-leo",
            ClassroomMediaTarget::Avatar {
                student_id: "stu-leo".to_string(),
                token: "tok-leo-ios".to_string(),
            },
            |_v, m| {
                let conn = open_db(&ios_root);
                conn.execute(
                    "INSERT INTO students (id, class_id, full_name, short_name, aliases_json, pronouns, avatar_color, avatar_relative_path, avatar_sha256, active, face_consent, created_at, updated_at)
                     VALUES ('stu-leo', 'cls-loop', 'Leo Park', 'Leo', '[]', NULL, 'green', ?1, ?2, 1, 1, '2026-10-02T00:00:00Z', '2026-10-02T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("ios stage avatar");
    let (ios_photo, ()) = ios_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "playground 操场.jpg",
            b"ios-photo-playground",
            ClassroomMediaTarget::Photo {
                photo_id: "ph-ios-1".to_string(),
            },
            |_v, m| {
                let conn = open_db(&ios_root);
                conn.execute(
                    "INSERT INTO classroom_photos (id, activity_id, relative_path, content_sha256, size_bytes, original_filename, captured_at, created_at, updated_at)
                     VALUES ('ph-ios-1', 'act-leaf', ?1, ?2, ?3, 'playground 操场.jpg', NULL, '2026-10-02T00:00:00Z', '2026-10-02T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("ios stage photo");
    let (ios_enrol, ()) = ios_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "leo_crop.jpg",
            b"ios-enrol-leo-crop",
            ClassroomMediaTarget::Enrolment {
                face_ref_id: "fr-leo-ios".to_string(),
            },
            |_v, m| {
                let conn = open_db(&ios_root);
                conn.execute(
                    "INSERT INTO face_references (id, student_id, photo_id, enrolment_relative_path, enrolment_sha256, enrolment_size_bytes, box_x, box_y, box_w, box_h, added_at)
                     VALUES ('fr-leo-ios', 'stu-leo', NULL, ?1, ?2, ?3, 0.2, 0.2, 0.3, 0.3, '2026-10-02T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256, m.size_bytes],
                )?;
                Ok(())
            },
        )
        .expect("ios stage enrol");
    {
        let conn = open_db(&ios_root);
        conn.execute(
            "INSERT INTO observations (id, class_id, raw_text, is_quote, is_milestone, starred, context_text, observed_at, created_at, updated_at)
             VALUES ('obs-ios-1', 'cls-loop', 'Leo shared blocks with Mia.', 0, 1, 0, NULL, '2026-10-02T10:00:00Z', '2026-10-02T10:00:00Z', '2026-10-02T10:00:00Z')",
            [],
        )
        .expect("ios insert obs");
    }
    drop(ios_vault);

    let (mac_new_cover, ()) = mac_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "music_cover.webp",
            b"mac-cover-music-circle",
            ClassroomMediaTarget::Cover {
                activity_id: "act-music".to_string(),
                token: "tok-cov-music".to_string(),
            },
            |_v, m| {
                let conn = open_db(&mac_root);
                conn.execute(
                    "INSERT INTO photo_activities (id, class_id, semester_id, name, description, cover_relative_path, cover_sha256, activity_date, category, created_at, updated_at)
                     VALUES ('act-music', 'cls-loop', 'sem-loop', 'Music Circle', NULL, ?1, ?2, '2026-10-03', 'english', '2026-10-03T00:00:00Z', '2026-10-03T00:00:00Z')",
                    rusqlite::params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("mac stage new cover");
    let (mac_avatar_v2, ()) = mac_vault
        .write_and_verify_classroom_media_bytes_with_rollback(
            "mia_v2.png",
            b"mac-avatar-mia-v2-updated",
            ClassroomMediaTarget::Avatar {
                student_id: "stu-mia".to_string(),
                token: "tok-mia-2".to_string(),
            },
            |_v, m| {
                let conn = open_db(&mac_root);
                conn.execute(
                    "UPDATE students SET avatar_relative_path = ?1, avatar_sha256 = ?2, updated_at = '2026-10-03T01:00:00Z' WHERE id = 'stu-mia'",
                    rusqlite::params![m.relative_path, m.sha256],
                )?;
                Ok(())
            },
        )
        .expect("mac stage mia v2 avatar");

    let inc1 = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("incremental sync 1");
    assert!(!inc1.did_bootstrap);
    assert_eq!(inc1.uploaded_blobs, 3, "iPhone must upload avatar, photo, and enrolment");
    assert_eq!(inc1.downloaded_blobs, 2, "iPhone must download new cover and replacement avatar");

    // Verify all blobs & ops converged on both sides!
    assert_eq!(fs::read(mac_root.join(&ios_avatar.relative_path)).unwrap(), b"ios-avatar-leo");
    assert_eq!(fs::read(mac_root.join(&ios_photo.relative_path)).unwrap(), b"ios-photo-playground");
    assert_eq!(fs::read(mac_root.join(&ios_enrol.relative_path)).unwrap(), b"ios-enrol-leo-crop");
    assert_eq!(fs::read(ios_root.join(&mac_new_cover.relative_path)).unwrap(), b"mac-cover-music-circle");
    assert_eq!(fs::read(ios_root.join(&mac_avatar_v2.relative_path)).unwrap(), b"mac-avatar-mia-v2-updated");
    // Replaced Mia v1 avatar was trashed on iPhone!
    assert!(!ios_root.join(&boot_avatar.relative_path).exists());

    let mac_obs_text: String = open_db(&mac_root)
        .query_row("SELECT raw_text FROM observations WHERE id = 'obs-ios-1'", [], |r| r.get(0))
        .expect("mac has synced observation");
    assert_eq!(mac_obs_text, "Leo shared blocks with Mia.");

    // 3. Remote delete hygiene over pinned-TLS loopback:
    //    - iPhone deletes `ph-boot` (routine photo -> MacBook MUST route through FakeTrashAdapter)
    //    - iPhone deletes `fr-boot` (enrolment face -> MacBook MUST permanently unlink, NEVER Trash)
    {
        let conn = open_db(&ios_root);
        conn.execute("DELETE FROM classroom_photos WHERE id = 'ph-boot'", [])
            .expect("ios delete ph-boot");
        conn.execute("DELETE FROM face_references WHERE id = 'fr-boot'", [])
            .expect("ios delete fr-boot");
    }
    let trashed_before = mac_trash.trashed_paths().len();

    let inc2 = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("incremental sync 2 (deletes)");
    assert!(!inc2.did_bootstrap);

    assert!(!mac_root.join(&boot_photo.relative_path).exists());
    assert!(!mac_root.join(&boot_enrol.relative_path).exists());

    let mac_trashed_after = mac_trash.trashed_paths();
    let newly_trashed = &mac_trashed_after[trashed_before..];
    assert!(
        newly_trashed.iter().any(|p| p.ends_with("leaf_photo.jpg")),
        "MacBook sync_server must route remotely deleted classroom photo through TrashAdapter; got {newly_trashed:?}"
    );
    assert!(
        !mac_trashed_after
            .iter()
            .any(|p| p.to_string_lossy().contains("enrol")),
        "MacBook sync_server must NEVER route enrolment face deletes to TrashAdapter; got {mac_trashed_after:?}"
    );

    // 4. Direct HTTP check against Mac sync_server: tampered bytes and invalid classroom_photos/
    //    path shapes are rejected cleanly with 400 and leave zero files on disk.
    let valid_sha = compute_bytes_sha256(b"trusted-classroom-bytes");
    let tls_cfg =
        lesson_vault_lib::sync_server::tls::build_pinned_client_config(&cfg.cert_fingerprint)
            .expect("pinned client tls config");
    let http_client = reqwest::Client::builder()
        .use_preconfigured_tls(tls_cfg)
        .no_proxy()
        .build()
        .expect("test http client");
    let tamper_resp = http_client
        .put(format!(
            "https://127.0.0.1:{port}/sync/blobs/{valid_sha}?path=classroom_photos/photos/ph-bad/tamper.jpg"
        ))
        .bearer_auth(&cfg.bearer_token)
        .body(b"tampered-bytes".to_vec())
        .send()
        .await
        .expect("send tamper put");
    assert_eq!(tamper_resp.status(), StatusCode::BAD_REQUEST);
    assert!(!mac_root.join("classroom_photos/photos/ph-bad/tamper.jpg").exists());

    let bad_shape_resp = http_client
        .put(format!(
            "https://127.0.0.1:{port}/sync/blobs/{valid_sha}?path=classroom_photos/unknown/id/bad.jpg"
        ))
        .bearer_auth(&cfg.bearer_token)
        .body(b"trusted-classroom-bytes".to_vec())
        .send()
        .await
        .expect("send bad shape put");
    assert_eq!(bad_shape_resp.status(), StatusCode::BAD_REQUEST);
    assert!(!mac_root.join("classroom_photos/unknown/id/bad.jpg").exists());
}

#[tokio::test]
async fn archive_and_prune_aware_bootstrap_skips_archived_and_pruned_photos_while_retaining_active_unassigned_and_metadata_media() {
    use cubby_core::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        CreateStudentInput, ImportClassroomPhotoBytesInput, NormalizedFaceBox, PruneSemesterScope,
        UpdateSemesterInput,
    };
    use cubby_ffi::MobilePhotoFileState;

    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mut mac = Vault::create(&mac_root)
        .expect("mac vault")
        .with_trash_adapter(Arc::new(FakeTrashAdapter));

    let cls = mac
        .create_class(CreateClassInput {
            name: "K2 Sunflowers".to_string(),
            academic_year: Some("2026-2027".to_string()),
            coverage_radar_target: Some(3),
        })
        .expect("create class");
    let student = mac
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Maya Chen".to_string(),
            short_name: "Maya".to_string(),
            aliases: vec![],
            pronouns: None,
            avatar_color: Some("blue".to_string()),
            face_consent: Some(true),
        })
        .expect("create student");

    let avatar_src = dir.path().join("maya_avatar.png");
    fs::write(&avatar_src, b"mac-avatar-maya-bytes").expect("write avatar src");
    let student = mac
        .set_student_avatar_from_file(&student.id, &avatar_src)
        .expect("set student avatar");
    let avatar_rel = student.avatar_relative_path.expect("avatar rel");

    let enrol_src = dir.path().join("maya_enrol.jpg");
    fs::write(&enrol_src, b"mac-enrol-maya-bytes").expect("write enrol src");
    let enrol_ref = mac
        .add_enrolment_face_reference_from_file(
            &student.id,
            &enrol_src,
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("add enrolment ref");
    let enrol_rel = enrol_ref.enrolment_relative_path.expect("enrol rel");

    let sem_active = mac
        .create_semester(CreateSemesterInput {
            name: "2026–27 Fall".to_string(),
            start_date: Some("2026-09-01".to_string()),
            end_date: Some("2027-01-20".to_string()),
        })
        .expect("create active sem");
    let sem_archived = mac
        .create_semester(CreateSemesterInput {
            name: "2025–26 Spring".to_string(),
            start_date: Some("2026-02-01".to_string()),
            end_date: Some("2026-06-30".to_string()),
        })
        .expect("create archived sem");
    let sem_pruned = mac
        .create_semester(CreateSemesterInput {
            name: "2025–26 Fall".to_string(),
            start_date: Some("2025-09-01".to_string()),
            end_date: Some("2026-01-20".to_string()),
        })
        .expect("create pruned sem");

    let act_active = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_active.id.clone(),
            name: "Active Leaves".to_string(),
            activity_date: "2026-10-05".to_string(),
            description: None,
            category: Some(ActivityCategory::Art),
        })
        .expect("act active");
    let act_archived = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_archived.id.clone(),
            name: "Archived Garden".to_string(),
            activity_date: "2026-04-05".to_string(),
            description: None,
            category: Some(ActivityCategory::Ib),
        })
        .expect("act archived");
    let act_pruned = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem_pruned.id.clone(),
            name: "Pruned Harvest".to_string(),
            activity_date: "2025-10-05".to_string(),
            description: None,
            category: Some(ActivityCategory::English),
        })
        .expect("act pruned");

    // Set cover on archived activity (covers/ MUST still download on bootstrap!).
    let cover_src = dir.path().join("archived_cover.jpg");
    fs::write(&cover_src, b"mac-archived-cover-bytes").expect("write cover src");
    let act_archived = mac
        .set_photo_activity_cover_from_file(&act_archived.id, &cover_src)
        .expect("set archived cover");
    let cover_rel = act_archived.cover_relative_path.expect("cover rel");

    let active_photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act_active.id.clone()),
            filename: "active.jpg".to_string(),
            bytes: b"mac-active-photo-bytes".to_vec(),
            captured_at: None,
        })
        .expect("import active photo");
    let archived_photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act_archived.id.clone()),
            filename: "archived.jpg".to_string(),
            bytes: b"mac-archived-photo-bytes".to_vec(),
            captured_at: None,
        })
        .expect("import archived photo");
    let pruned_photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act_pruned.id.clone()),
            filename: "pruned.jpg".to_string(),
            bytes: b"mac-pruned-photo-bytes".to_vec(),
            captured_at: None,
        })
        .expect("import pruned photo");
    let unassigned_photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: None,
            filename: "unassigned.jpg".to_string(),
            bytes: b"mac-unassigned-photo-bytes".to_vec(),
            captured_at: None,
        })
        .expect("import unassigned photo");

    // Archive `sem_archived` and archive+prune `sem_pruned`.
    mac.update_semester(UpdateSemesterInput {
        id: sem_archived.id.clone(),
        name: None,
        start_date: None,
        clear_start_date: false,
        end_date: None,
        clear_end_date: false,
        archived: Some(true),
    })
    .expect("archive sem_archived");
    mac.update_semester(UpdateSemesterInput {
        id: sem_pruned.id.clone(),
        name: None,
        start_date: None,
        clear_start_date: false,
        end_date: None,
        clear_end_date: false,
        archived: Some(true),
    })
    .expect("archive sem_pruned");
    mac.prune_semester_photos(&sem_pruned.id, PruneSemesterScope::AllPhotos)
        .expect("prune sem_pruned");
    drop(mac);

    let manager = start_sync_manager(config_dir);
    let status = manager.enable_for_vault(&mac_root).expect("enable server");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("bound addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-boot-archive-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");
    assert_eq!(paired.protocol_version, 1);

    let cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-boot-archive-1".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
    };

    // Fresh bootstrap MUST download: active_photo, unassigned_photo, avatar, cover, enrolment (5 blobs)
    // and MUST skip: archived_photo and pruned_photo!
    let boot = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("bootstrap");
    assert!(boot.did_bootstrap);
    assert_eq!(boot.downloaded_blobs, 5);

    assert_eq!(
        fs::read(ios_root.join(&active_photo.relative_path)).unwrap(),
        b"mac-active-photo-bytes"
    );
    assert_eq!(
        fs::read(ios_root.join(&unassigned_photo.relative_path)).unwrap(),
        b"mac-unassigned-photo-bytes"
    );
    assert_eq!(
        fs::read(ios_root.join(&avatar_rel)).unwrap(),
        b"mac-avatar-maya-bytes"
    );
    assert_eq!(
        fs::read(ios_root.join(&cover_rel)).unwrap(),
        b"mac-archived-cover-bytes"
    );
    assert_eq!(
        fs::read(ios_root.join(&enrol_rel)).unwrap(),
        b"mac-enrol-maya-bytes"
    );
    assert!(
        !ios_root.join(&archived_photo.relative_path).exists(),
        "bootstrap must skip archived-semester classroom photo"
    );
    assert!(
        !ios_root.join(&pruned_photo.relative_path).exists(),
        "bootstrap must skip pruned classroom photo"
    );

    // Verify mobile read models report exact PhotoFileState values!
    let ios_engine = open_or_create_mobile_engine(ios_root.to_string_lossy().into_owned())
        .await
        .expect("open ios engine");
    let archived_detail = ios_engine
        .get_photo_activity_detail(act_archived.id.clone())
        .await
        .expect("archived detail");
    assert_eq!(archived_detail.photos.len(), 1);
    assert_eq!(archived_detail.photos[0].file_state, MobilePhotoFileState::Offloaded);
    assert!(!archived_detail.photos[0].file_pruned);
    assert!(archived_detail.activity.cover_local_path.is_some());

    let pruned_detail = ios_engine
        .get_photo_activity_detail(act_pruned.id.clone())
        .await
        .expect("pruned detail");
    assert_eq!(pruned_detail.photos.len(), 1);
    assert_eq!(pruned_detail.photos[0].file_state, MobilePhotoFileState::Pruned);
    assert!(pruned_detail.photos[0].file_pruned);
}

#[tokio::test]
async fn incremental_sync_auto_offloads_archived_semesters_after_push_redownloads_on_unarchive_and_unlinks_remote_pruned_photos() {
    use cubby_core::face_matcher::{l2_normalize, EMBEDDING_DIM};
    use cubby_core::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        CreateStudentInput, ImportClassroomPhotoBytesInput, NormalizedFaceBox, PruneSemesterScope,
        UpdateSemesterInput,
    };
    use cubby_ffi::{
        ImportMobileClassroomPhotoBytesInput, MobileDetectedFaceInput, MobileNormalizedFaceBox,
        MobilePhotoFileState,
    };

    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");
    let ios_face_cache_dir = dir.path().join("IosFaceCache");
    let ios_face_cache_path = ios_face_cache_dir.join("face_cache.db");

    let mut mac = Vault::create(&mac_root)
        .expect("mac vault")
        .with_trash_adapter(Arc::new(FakeTrashAdapter));
    let cls = mac
        .create_class(CreateClassInput {
            name: "K2 Oaks".to_string(),
            academic_year: Some("2026-2027".to_string()),
            coverage_radar_target: Some(3),
        })
        .expect("create class");
    let student = mac
        .create_student(CreateStudentInput {
            class_id: cls.id.clone(),
            full_name: "Leo Park".to_string(),
            short_name: "Leo".to_string(),
            aliases: vec![],
            pronouns: None,
            avatar_color: Some("green".to_string()),
            face_consent: Some(true),
        })
        .expect("create student");
    let enrol_src = dir.path().join("leo_enrol.jpg");
    fs::write(&enrol_src, b"leo-enrol-portrait-bytes").expect("write enrol");
    let enrol_ref = mac
        .add_enrolment_face_reference_from_file(
            &student.id,
            &enrol_src,
            NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
        )
        .expect("enrol ref");
    let enrol_rel = enrol_ref.enrolment_relative_path.expect("enrol rel");

    let sem = mac
        .create_semester(CreateSemesterInput {
            name: "2026–27 Fall".to_string(),
            start_date: Some("2026-09-01".to_string()),
            end_date: Some("2027-01-20".to_string()),
        })
        .expect("create sem");
    let act = mac
        .create_photo_activity(CreatePhotoActivityInput {
            class_id: cls.id.clone(),
            semester_id: sem.id.clone(),
            name: "Field Day".to_string(),
            activity_date: "2026-10-12".to_string(),
            description: None,
            category: Some(ActivityCategory::Ib),
        })
        .expect("create act");
    let mac_photo = mac
        .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(act.id.clone()),
            filename: "mac_field.jpg".to_string(),
            bytes: b"mac-field-day-photo-bytes".to_vec(),
            captured_at: None,
        })
        .expect("import mac photo");
    drop(mac);

    let manager = start_sync_manager(config_dir);
    let status = manager.enable_for_vault(&mac_root).expect("enable server");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("bound addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-inc-archive-1".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");

    let cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-inc-archive-1".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
    };

    // 1. Initial bootstrap (semester is active): both mac_photo and enrolment portrait download.
    let boot = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("bootstrap");
    assert!(boot.did_bootstrap);
    assert_eq!(boot.downloaded_blobs, 2);
    assert!(ios_root.join(&mac_photo.relative_path).is_file());
    assert!(ios_root.join(&enrol_rel).is_file());

    // 2. Teacher captures a new photo on iPhone while Mac archives the Semester!
    let ios_engine = open_or_create_mobile_engine(ios_root.to_string_lossy().into_owned())
        .await
        .expect("open ios engine");
    ios_engine
        .configure_face_cache(ios_face_cache_path.to_string_lossy().into_owned())
        .await
        .expect("configure face cache");

    let ios_captured = ios_engine
        .import_classroom_photos_from_bytes(
            Some(act.id.clone()),
            vec![ImportMobileClassroomPhotoBytesInput {
                filename: "ios_capture.jpg".to_string(),
                bytes: b"ios-field-day-capture-bytes".to_vec(),
                captured_at: None,
            }],
        )
        .await
        .expect("ios import photo")
        .pop()
        .expect("ios photo");
    let ios_captured_local = PathBuf::from(ios_captured.local_file_path.as_deref().unwrap());
    assert!(ios_captured_local.is_file());

    {
        let mut mac = Vault::open(&mac_root)
            .expect("reopen mac")
            .with_trash_adapter(Arc::new(FakeTrashAdapter));
        mac.update_semester(UpdateSemesterInput {
            id: sem.id.clone(),
            name: None,
            start_date: None,
            clear_start_date: false,
            end_date: None,
            clear_end_date: false,
            archived: Some(true),
        })
        .expect("mac archive semester");
    }

    // 2a. If sync fails before push completes (e.g. unauthorized token), ZERO local photos may be offloaded!
    let mut bad_cfg = cfg.clone();
    bad_cfg.bearer_token = "0".repeat(64);
    let fail_err = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), bad_cfg, None, None)
        .await
        .expect_err("bad token must fail");
    assert!(matches!(fail_err, CubbyFfiError::Unauthorized { .. }));
    assert!(ios_root.join(&mac_photo.relative_path).is_file());
    assert!(ios_captured_local.is_file());

    // 2b. Successful incremental sync: uploads iPhone's new photo to Mac FIRST, pulls archive flag,
    //     and auto-offloads both local archived-semester photos ONLY after push+pull+upload succeed!
    let inc_archive = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("incremental sync with auto-offload");
    assert!(!inc_archive.did_bootstrap);
    assert_eq!(inc_archive.uploaded_blobs, 1, "iPhone photo must upload to Mac before offload");
    assert_eq!(inc_archive.offloaded_photos, 2);
    assert_eq!(
        inc_archive.offloaded_bytes,
        (b"mac-field-day-photo-bytes".len() + b"ios-field-day-capture-bytes".len()) as u64
    );

    // Mac now holds iPhone's captured photo safely, while iPhone has offloaded both local copies
    // (and kept enrolment portrait intact!).
    let mac_has_ios_photo = {
        let mac = Vault::open(&mac_root).expect("reopen mac");
        let p = mac
            .get_classroom_photo(&ios_captured.id)
            .expect("mac has ios photo row");
        fs::read(mac_root.join(&p.relative_path)).expect("mac has ios photo file")
    };
    assert_eq!(mac_has_ios_photo, b"ios-field-day-capture-bytes");
    assert!(!ios_root.join(&mac_photo.relative_path).exists());
    assert!(!ios_captured_local.exists());
    assert!(ios_root.join(&enrol_rel).is_file());

    // 2c. A subsequent sync MUST NEVER re-download the offloaded archived-semester photos!
    let inc_noop = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("follow-up sync");
    assert_eq!(inc_noop.downloaded_blobs, 0);
    assert_eq!(inc_noop.offloaded_photos, 0);
    assert!(!ios_root.join(&mac_photo.relative_path).exists());
    assert!(!ios_captured_local.exists());

    // 3. Unarchiving the Semester on Mac causes the next iPhone sync to re-download both non-pruned photos!
    {
        let mut mac = Vault::open(&mac_root)
            .expect("reopen mac")
            .with_trash_adapter(Arc::new(FakeTrashAdapter));
        mac.update_semester(UpdateSemesterInput {
            id: sem.id.clone(),
            name: None,
            start_date: None,
            clear_start_date: false,
            end_date: None,
            clear_end_date: false,
            archived: Some(false),
        })
        .expect("mac unarchive semester");
    }

    let inc_unarchive = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("sync after unarchive");
    assert_eq!(inc_unarchive.downloaded_blobs, 2);
    assert_eq!(inc_unarchive.offloaded_photos, 0);
    assert_eq!(
        fs::read(ios_root.join(&mac_photo.relative_path)).unwrap(),
        b"mac-field-day-photo-bytes"
    );
    assert_eq!(
        fs::read(&ios_captured_local).unwrap(),
        b"ios-field-day-capture-bytes"
    );

    // 4. Seed FaceCache entries on iPhone for `mac_photo`, then Mac archives & prunes the Semester
    //    (`file_pruned = 1`). Even with `auto_offload_archived_semesters: false`, syncing the remote
    //    `file_pruned = 1` update MUST unlink the local copies on iPhone immediately (never routing
    //    to `.trash/`) and post-sync `reconcile_face_cache` MUST purge their FaceCache rows!
    ios_engine.reload_vault().await.expect("reload ios engine");
    let mut unit_vec = vec![0.0_f32; EMBEDDING_DIM];
    unit_vec[0] = 1.0;
    let unit_vec = l2_normalize(&unit_vec).expect("unit vec");
    let _ = ios_engine
        .store_face_enrolment_embedding(
            enrol_ref.id.clone(),
            "coreml-mobilefacenet-v1".to_string(),
            unit_vec.clone(),
        )
        .await
        .expect("store enrol emb");
    let analysed = ios_engine
        .record_photo_face_analysis(
            mac_photo.id.clone(),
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
                embedding: unit_vec,
            }],
        )
        .await
        .expect("record face analysis on ios");
    assert_eq!(analysed.retained_face_count, 1);

    {
        let mut mac = Vault::open(&mac_root)
            .expect("reopen mac")
            .with_trash_adapter(Arc::new(FakeTrashAdapter));
        mac.update_semester(UpdateSemesterInput {
            id: sem.id.clone(),
            name: None,
            start_date: None,
            clear_start_date: false,
            end_date: None,
            clear_end_date: false,
            archived: Some(true),
        })
        .expect("re-archive sem");
        mac.prune_semester_photos(&sem.id, PruneSemesterScope::AllPhotos)
            .expect("mac prune semester");
    }

    let mut no_offload_cfg = cfg.clone();
    no_offload_cfg.auto_offload_archived_semesters = false;
    let inc_prune = client
        .sync_with_peer(
            ios_root.to_string_lossy().into_owned(),
            no_offload_cfg,
            None,
            None,
        )
        .await
        .expect("sync remote prune");
    assert_eq!(inc_prune.downloaded_blobs, 0);
    assert!(!ios_root.join(&mac_photo.relative_path).exists());
    assert!(!ios_captured_local.exists());
    assert!(
        !ios_root.join(".trash").exists(),
        "remotely pruned photos must be directly unlinked on mobile, never lingering in .trash/"
    );
    assert!(ios_root.join(&enrol_rel).is_file(), "enrolment portrait must remain intact");

    ios_engine.reload_vault().await.expect("reload after prune");
    let detail_pruned = ios_engine
        .get_photo_activity_detail(act.id.clone())
        .await
        .expect("detail after prune");
    assert_eq!(detail_pruned.photos.len(), 2);
    assert!(detail_pruned
        .photos
        .iter()
        .all(|p| p.file_state == MobilePhotoFileState::Pruned && p.file_pruned));

    let reconcile = ios_engine
        .reconcile_face_cache(Some("coreml-mobilefacenet-v1".to_string()))
        .await
        .expect("post-sync reconcile face cache");
    assert!(
        reconcile.deleted_photo_face_count >= 1,
        "post-sync reconcile_face_cache must purge cached face embeddings for pruned photos; got {reconcile:?}"
    );
    assert!(
        reconcile.deleted_orphaned_photo_state_count >= 1,
        "post-sync reconcile_face_cache must purge cached photo states for pruned photos; got {reconcile:?}"
    );
}

#[tokio::test]
async fn phase7_face_cache_reconciliation_executes_atomically_on_both_mac_server_and_ios_client() {
    use cubby_core::face_analysis;
    use cubby_core::face_inference::COREML_FACE_MODEL_ID;
    use cubby_core::face_matcher::{l2_normalize, EMBEDDING_DIM};
    use cubby_core::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        CreateStudentInput, DetectedFaceObservation, FaceCache, ImportClassroomPhotoBytesInput,
        NormalizedFaceBox, RecordPhotoAnalysisInput, StoreEnrolmentEmbeddingInput,
    };

    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacFaceVault");
    let ios_root = dir.path().join("IosFaceVault");
    let mac_face_cache_path = dir.path().join("MacLocalCache").join("face_cache.db");
    let ios_face_cache_path = dir.path().join("IosLocalCache").join("face_cache.db");

    let unit_vec = |idx: usize| {
        let mut v = vec![0.0_f32; EMBEDDING_DIM];
        v[idx] = 1.0;
        l2_normalize(&v).expect("unit vec")
    };

    let (maya_id, leo_id, maya_ref_id, leo_ref_id, photo_id) = {
        let mut mac = Vault::create(&mac_root)
            .expect("create mac")
            .with_trash_adapter(Arc::new(FakeTrashAdapter));
        let cls = mac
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
        let maya = mac
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Maya Chen".to_string(),
                short_name: "Maya".to_string(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("maya");
        let leo = mac
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Leo Park".to_string(),
                short_name: "Leo".to_string(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("leo");
        let act = mac
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: cls.id.clone(),
                semester_id: sem.id.clone(),
                name: "Blocks".to_string(),
                activity_date: "2026-10-15".to_string(),
                category: Some(ActivityCategory::Art),
                description: None,
            })
            .expect("act");
        let box_a = NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3);
        let maya_ref = mac
            .add_enrolment_face_reference_from_bytes(&maya.id, "maya.jpg", b"maya-ref", box_a)
            .expect("maya ref");
        let leo_ref = mac
            .add_enrolment_face_reference_from_bytes(&leo.id, "leo.jpg", b"leo-ref", box_a)
            .expect("leo ref");
        let photo = mac
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "blocks.jpg".to_string(),
                bytes: b"blocks-photo".to_vec(),
                captured_at: None,
            })
            .expect("photo");

        // Seed Mac's FaceCache for both Maya and Leo.
        let mut mac_cache =
            FaceCache::open_for_vault(&mac_face_cache_path, &mac).expect("mac face cache");
        face_analysis::store_enrolment_embedding(
            &mac,
            &mut mac_cache,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: maya_ref.id.clone(),
                model_id: COREML_FACE_MODEL_ID.to_string(),
                embedding: unit_vec(0),
            },
        )
        .expect("mac maya emb");
        face_analysis::store_enrolment_embedding(
            &mac,
            &mut mac_cache,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: leo_ref.id.clone(),
                model_id: COREML_FACE_MODEL_ID.to_string(),
                embedding: unit_vec(1),
            },
        )
        .expect("mac leo emb");

        (maya.id, leo.id, maya_ref.id, leo_ref.id, photo.id)
    };

    let manager = start_sync_manager(config_dir).with_face_cache_path(mac_face_cache_path.clone());
    let status = manager.enable_for_vault(&mac_root).expect("enable server");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-phase7".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");

    let cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-phase7".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: Some(ios_face_cache_path.to_string_lossy().into_owned()),
        active_face_model_id: Some(COREML_FACE_MODEL_ID.to_string()),
    };

    // 1. Bootstrap iPhone Vault.
    let boot = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg.clone(), None, None)
        .await
        .expect("bootstrap");
    assert!(boot.did_bootstrap);

    // Seed iPhone's local FaceCache for Maya and Leo.
    {
        let mut ios = Vault::open(&ios_root).expect("open ios");
        let mut ios_cache =
            FaceCache::open_for_vault(&ios_face_cache_path, &ios).expect("ios face cache");
        face_analysis::store_enrolment_embedding(
            &ios,
            &mut ios_cache,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: maya_ref_id,
                model_id: COREML_FACE_MODEL_ID.to_string(),
                embedding: unit_vec(0),
            },
        )
        .expect("ios maya emb");
        face_analysis::store_enrolment_embedding(
            &ios,
            &mut ios_cache,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: leo_ref_id,
                model_id: COREML_FACE_MODEL_ID.to_string(),
                embedding: unit_vec(1),
            },
        )
        .expect("ios leo emb");
        face_analysis::record_photo_analysis(
            &mut ios,
            &mut ios_cache,
            RecordPhotoAnalysisInput {
                photo_id: photo_id.clone(),
                model_id: COREML_FACE_MODEL_ID.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3),
                    pixel_width: 120.0,
                    score: 0.95,
                    sharpness: 85.0,
                    frontal: true,
                    embedding: unit_vec(0),
                }],
            },
        )
        .expect("ios photo face");
    }

    // 2. Mac forgets Maya's face data; iPhone forgets Leo's face data.
    {
        let mut mac = Vault::open(&mac_root)
            .expect("open mac")
            .with_trash_adapter(Arc::new(FakeTrashAdapter));
        mac.forget_student_face_data(&maya_id)
            .expect("mac forget maya");
    }
    {
        let mut ios = Vault::open(&ios_root).expect("open ios");
        ios.forget_student_face_data(&leo_id)
            .expect("ios forget leo");
    }

    // 3. Single incremental sync over pinned TLS with NO manual `reconcile_face_cache` call!
    client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg, None, None)
        .await
        .expect("incremental sync with Phase 7");

    // 4. Both iPhone (pull apply) AND MacBook (`handle_push_ops`) MUST have purged the forgotten
    //    students' biometric embeddings atomically during sync!
    {
        let ios = Vault::open(&ios_root).expect("ios check");
        let ios_cache = FaceCache::open_for_vault(&ios_face_cache_path, &ios).expect("ios cache");
        assert!(
            ios_cache
                .list_cached_enrolment_embeddings_for_student(&maya_id)
                .unwrap()
                .is_empty(),
            "iPhone Phase 7 must purge Maya's enrolment embeddings atomically during sync"
        );
        assert!(
            ios_cache
                .list_cached_photo_faces(&photo_id)
                .unwrap()
                .is_empty(),
            "iPhone Phase 7 must purge Maya's cached photo faces atomically during sync"
        );
    }
    {
        let mac = Vault::open(&mac_root).expect("mac check");
        let mac_cache = FaceCache::open_for_vault(&mac_face_cache_path, &mac).expect("mac cache");
        assert!(
            mac_cache
                .list_cached_enrolment_embeddings_for_student(&leo_id)
                .unwrap()
                .is_empty(),
            "Mac server Phase 7 in handle_push_ops must purge Leo's enrolment embeddings atomically"
        );
    }
}

#[tokio::test]
async fn pushed_classroom_photo_blob_reopens_completed_mac_face_job_to_pending() {
    use cubby_core::face_analysis;
    use cubby_core::face_inference::COREML_FACE_MODEL_ID;
    use cubby_core::face_matcher::{l2_normalize, EMBEDDING_DIM};
    use cubby_core::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        CreateStudentInput, DetectedFaceObservation, FaceCache, ImportClassroomPhotoBytesInput,
        LocalFaceJobStatus, NormalizedFaceBox, RecordPhotoAnalysisInput,
        StoreEnrolmentEmbeddingInput, UpsertLocalFaceJobInput,
    };

    let dir = TempDir::new().expect("tempdir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacPostBlobVault");
    let ios_root = dir.path().join("IosPostBlobVault");
    let mac_face_cache_path = dir.path().join("MacLocalCache").join("face_cache.db");

    let mut unit_vec = vec![0.0_f32; EMBEDDING_DIM];
    unit_vec[0] = 1.0;
    let unit_vec = l2_normalize(&unit_vec).expect("unit vec");

    let activity_id = {
        let mut mac = Vault::create(&mac_root)
            .expect("create mac")
            .with_trash_adapter(Arc::new(FakeTrashAdapter));
        let cls = mac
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
        let maya = mac
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Maya Chen".to_string(),
                short_name: "Maya".to_string(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("maya");
        let act = mac
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: cls.id,
                semester_id: sem.id,
                name: "Garden Walk".to_string(),
                activity_date: "2026-10-20".to_string(),
                category: Some(ActivityCategory::Art),
                description: None,
            })
            .expect("act");
        let box_a = NormalizedFaceBox::new(0.1, 0.1, 0.3, 0.3);
        let maya_ref = mac
            .add_enrolment_face_reference_from_bytes(&maya.id, "maya.jpg", b"maya-ref", box_a)
            .expect("maya ref");
        let initial_photo = mac
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "garden-1.jpg".to_string(),
                bytes: b"mac-garden-photo-1".to_vec(),
                captured_at: None,
            })
            .expect("initial photo");

        // Mark MacBook's FaceCache analysis for this Photo Activity as Completed.
        let mut mac_cache =
            FaceCache::open_for_vault(&mac_face_cache_path, &mac).expect("mac face cache");
        face_analysis::store_enrolment_embedding(
            &mac,
            &mut mac_cache,
            StoreEnrolmentEmbeddingInput {
                face_reference_id: maya_ref.id,
                model_id: COREML_FACE_MODEL_ID.to_string(),
                embedding: unit_vec.clone(),
            },
        )
        .expect("mac maya emb");
        face_analysis::record_photo_analysis(
            &mut mac,
            &mut mac_cache,
            RecordPhotoAnalysisInput {
                photo_id: initial_photo.id,
                model_id: COREML_FACE_MODEL_ID.to_string(),
                faces: vec![DetectedFaceObservation {
                    face_box: box_a,
                    pixel_width: 120.0,
                    score: 0.95,
                    sharpness: 85.0,
                    frontal: true,
                    embedding: unit_vec,
                }],
            },
        )
        .expect("mac photo analysis");
        face_analysis::checkpoint_local_face_job(
            &mut mac_cache,
            UpsertLocalFaceJobInput {
                activity_id: act.id.clone(),
                status: LocalFaceJobStatus::Completed,
                cursor_photo_id: None,
                message: None,
            },
        )
        .expect("mark mac face job completed");

        let before_state = face_analysis::evaluate_activity_face_state(
            &mac,
            &mac_cache,
            &act.id,
            COREML_FACE_MODEL_ID,
        )
        .expect("evaluate before state");
        let before_job = before_state
            .evaluation
            .job_progress
            .job
            .expect("job exists");
        assert_eq!(before_job.status, LocalFaceJobStatus::Completed);
        assert_eq!(before_state.evaluation.job_progress.pending_photos, 0);

        act.id
    };

    let manager = start_sync_manager(config_dir).with_face_cache_path(mac_face_cache_path.clone());
    let status = manager.enable_for_vault(&mac_root).expect("enable server");
    let qr = status.qr_payload.expect("qr");
    let port = manager.bound_addr().expect("addr").port();

    let client = PeerSyncClient::new();
    let paired = client
        .pair(
            "127.0.0.1".to_string(),
            port,
            qr.cert_fingerprint.clone(),
            qr.pairing_code,
            "ios-post-blob".to_string(),
            "Teacher iPhone".to_string(),
        )
        .await
        .expect("pair");

    let cfg = PeerSyncConfig {
        host: "127.0.0.1".to_string(),
        port,
        cert_fingerprint: qr.cert_fingerprint,
        bearer_token: paired.bearer_token,
        device_id: "ios-post-blob".to_string(),
        device_name: "Teacher iPhone".to_string(),
        expected_vault_id: Some(paired.vault_id),
        oversized_inbox_threshold_bytes: None,
        auto_offload_archived_semesters: true,
        face_cache_path: None,
        active_face_model_id: None,
    };

    // 1. Bootstrap iPhone Vault from MacBook.
    let boot = client
        .sync_with_peer(
            ios_root.to_string_lossy().into_owned(),
            cfg.clone(),
            None,
            None,
        )
        .await
        .expect("bootstrap");
    assert!(boot.did_bootstrap);

    // 2. Capture a new Classroom Photo on iPhone for the already-Completed Photo Activity.
    let pushed_photo = {
        let mut ios = Vault::open(&ios_root).expect("open ios");
        ios.import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            activity_id: Some(activity_id.clone()),
            filename: "garden-2.jpg".to_string(),
            bytes: b"iphone-garden-photo-2".to_vec(),
            captured_at: None,
        })
        .expect("ios import photo")
    };

    // 3. Incremental sync pushes the `classroom_photos` op first (`POST /sync/ops`) and then
    //    uploads the blob (`PUT /sync/blobs/{sha}`). Post-blob FaceCache reconciliation in
    //    `handle_put_blob` MUST reopen MacBook's Completed face job to Pending once the blob lands!
    let inc = client
        .sync_with_peer(ios_root.to_string_lossy().into_owned(), cfg, None, None)
        .await
        .expect("incremental sync");
    assert!(!inc.did_bootstrap);
    assert!(inc.pushed_ops > 0);
    assert_eq!(inc.uploaded_blobs, 1);

    let mac = Vault::open(&mac_root).expect("reopen mac");
    let synced_photo = mac
        .get_classroom_photo(&pushed_photo.id)
        .expect("mac has pushed photo");
    assert_eq!(
        fs::read(mac_root.join(&synced_photo.relative_path)).expect("mac photo blob on disk"),
        b"iphone-garden-photo-2"
    );

    let mac_cache = FaceCache::open_for_vault(&mac_face_cache_path, &mac).expect("mac cache");
    let after_state = face_analysis::evaluate_activity_face_state(
        &mac,
        &mac_cache,
        &activity_id,
        COREML_FACE_MODEL_ID,
    )
    .expect("evaluate after state");
    let progress = after_state.evaluation.job_progress;
    let reopened_job = progress.job.expect("job exists");
    assert_eq!(
        reopened_job.status,
        LocalFaceJobStatus::Pending,
        "MacBook Completed face job must reopen to Pending after pushed ClassroomPhoto blob uploads"
    );
    assert_eq!(reopened_job.message.as_deref(), Some("New photos synced"));
    assert_eq!(progress.total_photos, 2);
    assert_eq!(progress.analysed_photos, 1);
    assert_eq!(progress.pending_photos, 1);
    assert_eq!(progress.next_photo_id.as_deref(), Some(pushed_photo.id.as_str()));
}
