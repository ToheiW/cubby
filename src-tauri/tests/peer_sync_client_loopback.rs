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
