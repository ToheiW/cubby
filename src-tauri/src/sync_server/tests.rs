//! Loopback pinned-TLS integration tests for MacBook's embedded local sync server (`ADR-0015`).
//!
//! Spins up the real `SyncServerManager` (Axum + `rustls` + real self-signed ECDSA P-256 cert)
//! on `127.0.0.1:0` and stubs ONLY OS Bonjour advertisement (`LanDiscoveryAdapter`).

use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use chrono::Duration;
use cubby_core::session::{VaultRequest, VaultSession, VaultSessionCmd};
use cubby_core::vault::trash::{SoftDeleteTrashAdapter, TrashAdapter, TrashError};
use cubby_core::vault::{
    compute_bytes_sha256, compute_file_sha256, decode_bootstrap_manifest_json,
    install_bootstrap_snapshot_with_trash, parse_bootstrap_frame_prefix,
    AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, BlobUploadResponse,
    CreateCalendarTodoInput, CreateFileAssetFromBytesInput, CreateLessonInput, CreateThemeInput,
    HandshakeRequest, HandshakeResponse, ListLessonsInput, PairRequest, PairResponse,
    RemoteApplyContext, SaveScheduleTemplateInput, ScheduleTemplateRowInput, SyncOpsPullResponse,
    SyncOpsPushRequest, SyncOpsPushResponse, TimetableItemKind, Vault, BONJOUR_SERVICE_TYPE,
};
use cubby_print::{
    DriverDialect, LocalPrinterConfigStore, OfficeConvertRequest, OfficeConverterTool,
    OfficePdfCache, PrintError, PrintRuntime, PrinterConfig,
};
use reqwest::StatusCode;
use rustls_pki_types::ServerName;
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;

use crate::sync_server::discovery::{LanDiscoveryAdapter, ServiceAdvertisement};
use crate::sync_server::network::{select_hosts_from_ipv4s, DetectedHosts};
use crate::sync_server::printing::{
    format_cups_filter_options, has_km_auth_credential_directive, parse_allowed_km_pjl_auth_lines,
    parse_network_endpoint_from_uri, verify_confined_cache_pdf, CupsDeviceUriResolver,
    KmPjlAuthExtractor, MacSyncPrintProvider, MobilePrintProvisioningResponse,
    MobilePrinterAuthStatus, OfficePrintPdfManifest, PRINT_PROVISIONING_SCHEMA_VERSION,
};
use crate::sync_server::tls::build_pinned_client_config;
use crate::sync_server::SyncServerManager;
use crate::tauri_cmd::VaultDbWatcher;

#[derive(Default)]
struct SpyDiscoveryAdapter {
    starts: Mutex<Vec<ServiceAdvertisement>>,
    stops: AtomicUsize,
}

impl SpyDiscoveryAdapter {
    fn started(&self) -> Vec<ServiceAdvertisement> {
        self.starts.lock().expect("starts lock").clone()
    }

    fn stop_count(&self) -> usize {
        self.stops.load(Ordering::SeqCst)
    }
}

impl LanDiscoveryAdapter for SpyDiscoveryAdapter {
    fn start(&self, ad: &ServiceAdvertisement) -> Result<(), String> {
        self.starts.lock().expect("starts lock").push(ad.clone());
        Ok(())
    }

    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeTrashAdapter {
    trashed: Mutex<Vec<PathBuf>>,
}

impl TrashAdapter for FakeTrashAdapter {
    fn trash_paths(&self, paths: &[PathBuf]) -> Result<(), TrashError> {
        let mut guard = self.trashed.lock().expect("trash lock");
        for path in paths {
            guard.push(path.clone());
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

fn build_pinned_reqwest_client(cert_fp: &str) -> reqwest::Client {
    let tls_cfg = build_pinned_client_config(cert_fp).expect("pinned client config");
    reqwest::Client::builder()
        .no_proxy()
        .use_preconfigured_tls(tls_cfg)
        .timeout(StdDuration::from_secs(15))
        .build()
        .expect("reqwest client")
}

fn base_url(addr: SocketAddr) -> String {
    format!("https://127.0.0.1:{}", addr.port())
}

async fn pair_device(
    client: &reqwest::Client,
    url: &str,
    pairing_code: &str,
    device_id: &str,
    device_name: &str,
) -> PairResponse {
    let resp = client
        .post(format!("{url}/sync/pair"))
        .json(&PairRequest {
            pairing_code: pairing_code.to_string(),
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
        })
        .send()
        .await
        .expect("pair request");
    assert_eq!(resp.status(), StatusCode::OK);
    resp.json::<PairResponse>().await.expect("pair response")
}

async fn download_and_install_bootstrap(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    ios_root: &Path,
    snap_tmp: &Path,
) -> (Vault, cubby_core::vault::BootstrapManifest, Vec<u8>) {
    let resp = client
        .get(format!("{url}/sync/bootstrap"))
        .bearer_auth(token)
        .send()
        .await
        .expect("bootstrap request");
    assert_eq!(resp.status(), StatusCode::OK);
    let raw_body = resp.bytes().await.expect("bootstrap body");
    assert!(raw_body.len() > 8);

    let prefix: [u8; 8] = raw_body[..8].try_into().expect("8-byte prefix");
    let json_len = parse_bootstrap_frame_prefix(&prefix).expect("parse prefix");
    let manifest =
        decode_bootstrap_manifest_json(&raw_body[8..8 + json_len]).expect("decode manifest");
    let db_bytes = raw_body[8 + json_len..].to_vec();
    assert_eq!(db_bytes.len() as u64, manifest.db_size_bytes);
    assert_eq!(compute_bytes_sha256(&db_bytes), manifest.db_sha256);

    fs::write(snap_tmp, &db_bytes).expect("write snapshot tmp");
    let ios_trash: Arc<dyn TrashAdapter> = Arc::new(SoftDeleteTrashAdapter::for_vault(ios_root));
    let ios = install_bootstrap_snapshot_with_trash(
        ios_root,
        snap_tmp,
        &manifest.source_device_id,
        "MacBook",
        manifest.outbox_seq,
        ios_trash,
    )
    .expect("install bootstrap");

    // Download and verify every bootstrap blob (Assets + Inbox).
    for blob in &manifest.blobs {
        let blob_resp = client
            .get(format!("{url}/sync/blobs/{}", blob.sha256))
            .bearer_auth(token)
            .send()
            .await
            .expect("get bootstrap blob");
        assert_eq!(blob_resp.status(), StatusCode::OK);
        let bytes = blob_resp.bytes().await.expect("blob bytes");
        ios.install_verified_blob(&blob.relative_path, &blob.sha256, &bytes)
            .expect("install verified bootstrap blob");
    }

    (ios, manifest, db_bytes)
}

#[test]
fn select_hosts_prefers_lan_and_includes_tailscale_fallback() {
    let detected = select_hosts_from_ipv4s(&[
        Ipv4Addr::new(127, 0, 0, 1),
        Ipv4Addr::new(169, 254, 10, 5),
        Ipv4Addr::new(100, 88, 12, 34),
        Ipv4Addr::new(192, 168, 1, 42),
    ]);
    assert_eq!(detected.primary_host, "192.168.1.42");
    assert_eq!(detected.fallback_hosts, vec!["100.88.12.34".to_string()]);

    let tailscale_only = select_hosts_from_ipv4s(&[Ipv4Addr::new(100, 101, 2, 3)]);
    assert_eq!(tailscale_only.primary_host, "100.101.2.3");
    assert!(tailscale_only.fallback_hosts.is_empty());

    let offline = select_hosts_from_ipv4s(&[Ipv4Addr::LOCALHOST]);
    assert_eq!(offline.primary_host, "127.0.0.1");
}

#[tokio::test]
async fn tls_persistence_pinned_fingerprint_verification_and_mismatch_rejection() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let vault_root = dir.path().join("MacVault");
    let vault = Vault::create(&vault_root).expect("create vault");
    let vault_id = vault.sync_meta().expect("meta").vault_id;
    drop(vault);

    let discovery = Arc::new(SpyDiscoveryAdapter::default());
    let manager = SyncServerManager::with_options(
        config_dir.clone(),
        Arc::new(FakeTrashAdapter::default()),
        discovery,
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );

    let status1 = manager.enable_for_vault(&vault_root).expect("enable 1");
    assert!(status1.running);
    let fp1 = status1.cert_fingerprint.clone().expect("cert fp");
    assert_eq!(fp1.len(), 64);

    // Cert and private key must live strictly in app_config/sync/<vault_id>/, never inside Vault.
    let key_path = config_dir.join("sync").join(&vault_id).join("key.pem");
    let cert_path = config_dir.join("sync").join(&vault_id).join("cert.pem");
    assert!(key_path.is_file());
    assert!(cert_path.is_file());
    assert!(!vault_root.join("key.pem").exists());
    assert!(!vault_root.join("cert.pem").exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&key_path).expect("stat key").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "TLS private key must be mode 0600");
    }

    // Re-enabling preserves the exact same pinned certificate fingerprint.
    manager
        .disable_for_vault(Some(&vault_root))
        .expect("disable");
    let status2 = manager.enable_for_vault(&vault_root).expect("enable 2");
    assert_eq!(status2.cert_fingerprint.as_deref(), Some(fp1.as_str()));

    let addr = manager.bound_addr().expect("bound addr");
    let url = base_url(addr);

    // Matching pinned fingerprint connects cleanly (returns 401 on unauthenticated endpoint, proving TLS passed).
    let pinned_ok = build_pinned_reqwest_client(&fp1);
    let resp = pinned_ok
        .get(format!("{url}/sync/ops?since=0"))
        .send()
        .await
        .expect("pinned TLS should connect");
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Mismatched certificate fingerprint MUST be rejected at TLS handshake!
    let wrong_fp = "0".repeat(64);
    let pinned_bad = build_pinned_reqwest_client(&wrong_fp);
    let err = pinned_bad
        .get(format!("{url}/sync/ops?since=0"))
        .send()
        .await
        .expect_err("mismatched fingerprint must fail TLS handshake");
    assert!(
        err.is_connect() || err.is_request(),
        "expected TLS handshake error, got: {err}"
    );
}

#[tokio::test]
async fn single_use_qr_pairing_expiry_lan_tailscale_fallback_and_bonjour_advertisement() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let vault_root = dir.path().join("MacVault");
    let vault = Vault::create(&vault_root).expect("create vault");
    let vault_id = vault.sync_meta().expect("meta").vault_id;
    drop(vault);

    let discovery = Arc::new(SpyDiscoveryAdapter::default());
    let manager = SyncServerManager::with_options(
        config_dir.clone(),
        Arc::new(FakeTrashAdapter::default()),
        discovery.clone(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    )
    .with_hosts_override(DetectedHosts {
        primary_host: "192.168.1.50".to_string(),
        fallback_hosts: vec!["100.77.88.99".to_string()],
    });

    let status = manager.enable_for_vault(&vault_root).expect("enable");
    let qr = status.qr_payload.expect("qr payload");
    assert_eq!(qr.host, "192.168.1.50");
    assert_eq!(qr.fallback_hosts, vec!["100.77.88.99".to_string()]);
    assert_eq!(qr.vault_id, vault_id);
    assert_eq!(qr.port, manager.bound_addr().unwrap().port());

    // Verify Bonjour advertisement carries non-sensitive TXT fields only.
    let ads = discovery.started();
    assert_eq!(ads.len(), 1);
    assert_eq!(ads[0].service_type, BONJOUR_SERVICE_TYPE);
    assert_eq!(ads[0].vault_id, vault_id);
    assert_eq!(ads[0].cert_fingerprint, qr.cert_fingerprint);
    assert_eq!(ads[0].port, qr.port);

    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(manager.bound_addr().unwrap());

    // Wrong pairing code rejected.
    let bad_resp = client
        .post(format!("{url}/sync/pair"))
        .json(&PairRequest {
            pairing_code: "WRONG-CODE".to_string(),
            device_id: "ios-1".to_string(),
            device_name: "iPhone".to_string(),
        })
        .send()
        .await
        .expect("wrong pair");
    assert_eq!(bad_resp.status(), StatusCode::UNAUTHORIZED);

    // Valid code succeeds once.
    let paired = pair_device(&client, &url, &qr.pairing_code, "ios-1", "Scott's iPhone").await;
    assert_eq!(paired.bearer_token.len(), 64, "256-bit hex Bearer token");
    assert_eq!(paired.vault_id, vault_id);

    // Reusing the exact same single-use code fails immediately.
    let reuse_resp = client
        .post(format!("{url}/sync/pair"))
        .json(&PairRequest {
            pairing_code: qr.pairing_code.clone(),
            device_id: "ios-2".to_string(),
            device_name: "Other iPhone".to_string(),
        })
        .send()
        .await
        .expect("reuse pair");
    assert_eq!(reuse_resp.status(), StatusCode::UNAUTHORIZED);

    // Verify short-TTL expiry cleanly on a dedicated short-TTL manager (zero race under load).
    drop(manager);
    let short_ttl_manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::milliseconds(40),
    );
    let short_status = short_ttl_manager
        .enable_for_vault(&vault_root)
        .expect("enable short ttl");
    let expiring_qr = short_status.qr_payload.expect("expiring qr");
    let short_url = base_url(short_ttl_manager.bound_addr().unwrap());
    tokio::time::sleep(StdDuration::from_millis(90)).await;
    let expired_resp = client
        .post(format!("{short_url}/sync/pair"))
        .json(&PairRequest {
            pairing_code: expiring_qr.pairing_code,
            device_id: "ios-3".to_string(),
            device_name: "Late iPhone".to_string(),
        })
        .send()
        .await
        .expect("expired pair");
    assert_eq!(expired_resp.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn bearer_auth_enforcement_paired_device_listing_and_immediate_revocation() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let vault_root = dir.path().join("MacVault");
    let _vault = Vault::create(&vault_root).expect("create vault");

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager.enable_for_vault(&vault_root).expect("enable");
    let fp = status.cert_fingerprint.unwrap();
    let qr1 = status.qr_payload.unwrap();
    let client = build_pinned_reqwest_client(&fp);
    let url = base_url(manager.bound_addr().unwrap());

    // All non-pairing routes reject missing / invalid Bearer tokens with 401.
    let dummy_sha = "a".repeat(64);
    assert_eq!(
        client
            .post(format!("{url}/sync/handshake"))
            .json(&HandshakeRequest {
                vault_id: None,
                device_id: "x".to_string(),
                device_name: "x".to_string(),
                last_pulled_seq: 0,
                last_pushed_seq: 0,
            })
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .get(format!("{url}/sync/bootstrap"))
            .bearer_auth("bogus-token")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        client
            .head(format!("{url}/sync/blobs/{dummy_sha}"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Pair two devices.
    let dev1 = pair_device(&client, &url, &qr1.pairing_code, "iphone-1", "Teacher iPhone").await;
    let qr2 = manager.regenerate_pairing_code().expect("qr2");
    let dev2 = pair_device(&client, &url, &qr2.pairing_code, "ipad-2", "Classroom iPad").await;

    let devices = manager
        .list_paired_devices(Some(&vault_root))
        .expect("list paired");
    assert_eq!(devices.len(), 2);

    // Revoke iphone-1 -> Bearer token rejected IMMEDIATELY while ipad-2 still works.
    let revoked = manager
        .revoke_paired_device(Some(&vault_root), "iphone-1")
        .expect("revoke");
    assert!(revoked);

    let after_revoke = client
        .get(format!("{url}/sync/ops?since=0"))
        .bearer_auth(&dev1.bearer_token)
        .send()
        .await
        .expect("revoked pull");
    assert_eq!(after_revoke.status(), StatusCode::UNAUTHORIZED);

    let dev2_ok = client
        .get(format!("{url}/sync/ops?since=0"))
        .bearer_auth(&dev2.bearer_token)
        .send()
        .await
        .expect("dev2 pull");
    assert_eq!(dev2_ok.status(), StatusCode::OK);

    let remaining = manager
        .list_paired_devices(Some(&vault_root))
        .expect("remaining");
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].device_id, "ipad-2");
}

#[tokio::test]
async fn bootstrap_streams_verified_snapshot_and_leaks_zero_credentials() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mut mac = Vault::create(&mac_root).expect("mac vault");
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Nature".to_string(),
            icon: "leaf".to_string(),
            color: "emerald".to_string(),
        })
        .expect("theme");
    let lesson = mac
        .create_lesson(CreateLessonInput {
            title: "Seeds".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson");
    let pdf = mac
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "seeds.pdf".to_string(),
            bytes: b"%PDF-1.4 seeds worksheet".to_vec(),
            theme_ids: vec![theme.id],
            lesson_id: Some(lesson.summary.id.clone()),
            ..Default::default()
        })
        .expect("pdf");
    fs::write(mac.inbox_dir().join("photo.txt"), b"classroom photo note").expect("inbox");
    let mac_meta = mac.sync_meta().expect("mac meta");
    drop(mac);

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.unwrap();
    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(manager.bound_addr().unwrap());

    let paired = pair_device(&client, &url, &qr.pairing_code, "ios-boot", "iPhone").await;
    let token_hash = compute_bytes_sha256(paired.bearer_token.as_bytes());

    // Handshake prior to bootstrap reports `bootstrapRequired: true`.
    let hs1 = client
        .post(format!("{url}/sync/handshake"))
        .bearer_auth(&paired.bearer_token)
        .json(&HandshakeRequest {
            vault_id: None,
            device_id: "ios-boot".to_string(),
            device_name: "iPhone".to_string(),
            last_pulled_seq: 0,
            last_pushed_seq: 0,
        })
        .send()
        .await
        .expect("hs1")
        .json::<HandshakeResponse>()
        .await
        .expect("hs1 json");
    assert!(hs1.bootstrap_required);
    assert_eq!(hs1.vault_id, mac_meta.vault_id);

    // Download & install bootstrap snapshot + blobs.
    let (ios, manifest, raw_db_bytes) = download_and_install_bootstrap(
        &client,
        &url,
        &paired.bearer_token,
        &ios_root,
        &dir.path().join("snap.db"),
    )
    .await;

    // Security invariant: neither raw Bearer token nor its SHA-256 hash may appear ANYWHERE in the
    // streamed bootstrap SQLite snapshot!
    let db_lossy = String::from_utf8_lossy(&raw_db_bytes);
    assert!(
        !db_lossy.contains(&paired.bearer_token),
        "bootstrap snapshot leaked raw Bearer token!"
    );
    assert!(
        !db_lossy.contains(&token_hash),
        "bootstrap snapshot leaked Bearer token hash!"
    );

    let ios_meta = ios.sync_meta().expect("ios meta");
    assert_eq!(ios_meta.vault_id, mac_meta.vault_id);
    assert_ne!(ios_meta.device_id, mac_meta.device_id);
    assert_eq!(manifest.blobs.len(), 2);
    assert!(ios_root.join(pdf.relative_path.as_deref().unwrap()).is_file());
    assert!(ios.inbox_dir().join("photo.txt").is_file());

    // Handshake with matching vault_id reports `bootstrapRequired: false`.
    let hs2 = client
        .post(format!("{url}/sync/handshake"))
        .bearer_auth(&paired.bearer_token)
        .json(&HandshakeRequest {
            vault_id: Some(ios_meta.vault_id.clone()),
            device_id: "ios-boot".to_string(),
            device_name: "iPhone".to_string(),
            last_pulled_seq: manifest.outbox_seq,
            last_pushed_seq: 0,
        })
        .send()
        .await
        .expect("hs2")
        .json::<HandshakeResponse>()
        .await
        .expect("hs2 json");
    assert!(!hs2.bootstrap_required);

    // Mismatched vault_id returns 409 Conflict.
    let mismatch = client
        .post(format!("{url}/sync/handshake"))
        .bearer_auth(&paired.bearer_token)
        .json(&HandshakeRequest {
            vault_id: Some("wrong-vault-id".to_string()),
            device_id: "ios-boot".to_string(),
            device_name: "iPhone".to_string(),
            last_pulled_seq: 0,
            last_pushed_seq: 0,
        })
        .send()
        .await
        .expect("mismatch hs");
    assert_eq!(mismatch.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn incremental_ops_and_inbox_push_pull_bump_data_version_and_trigger_vault_db_watcher() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let export_dir = dir.path().join("exports");
    let mac_root = dir.path().join("MacVault");
    let ios_root = dir.path().join("IosVault");

    let mac = Vault::create(&mac_root).expect("mac vault");
    let theme = mac
        .create_theme(CreateThemeInput {
            name: "Math".to_string(),
            icon: "hash".to_string(),
            color: "blue".to_string(),
        })
        .expect("theme");
    drop(mac);

    // Open a desktop `VaultSession` and attach the real `VaultDbWatcher` to verify live UI refresh!
    let session = Arc::new(VaultSession::new(
        config_dir.clone(),
        export_dir,
        Arc::new(FakeTrashAdapter::default()),
    ));
    session
        .execute(VaultRequest::Session(VaultSessionCmd::OpenVault {
            path: mac_root.to_string_lossy().into_owned(),
        }))
        .expect("open mac session");
    let version_before = session
        .data_version()
        .expect("data_version")
        .expect("open vault");

    let watcher_hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&watcher_hits);
    let session_for_watcher = Arc::clone(&session);
    let db_watcher = VaultDbWatcher::with_debounce(
        StdDuration::from_millis(50),
        Arc::new(move || session_for_watcher.data_version().ok().flatten()),
        Arc::new(move || {
            hits_clone.fetch_add(1, Ordering::SeqCst);
        }),
    );
    db_watcher.watch_vault(&mac_root).expect("watch mac vault");

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.unwrap();
    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(manager.bound_addr().unwrap());

    let paired = pair_device(&client, &url, &qr.pairing_code, "ios-inc", "iPhone").await;
    let (mut ios, boot_manifest, _) = download_and_install_bootstrap(
        &client,
        &url,
        &paired.bearer_token,
        &ios_root,
        &dir.path().join("snap.db"),
    )
    .await;

    // Make offline edits on iPhone (Lesson + Todo + Inbox file).
    let ios_lesson = ios
        .create_lesson(CreateLessonInput {
            title: "Number Bonds".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("ios lesson");
    let ios_todo = ios
        .create_calendar_todo(CreateCalendarTodoInput {
            title: "Print number line".to_string(),
            due_date: Some("2026-09-01".to_string()),
            event_id: None,
            notes: None,
        })
        .expect("ios todo");
    fs::write(ios.inbox_dir().join("from-ios.txt"), b"ios drop").expect("ios inbox");
    ios.refresh_local_inbox_manifest().expect("ios refresh");

    let ops = ios.list_sync_outbox_since(0).expect("ios ops");
    let inbox_entries = ios.list_inbox_manifest_entries().expect("ios inbox");
    let max_seq = ops.last().map(|o| o.seq).unwrap_or(0);

    // Push ops + inbox manifest to MacBook server.
    let push_resp = client
        .post(format!("{url}/sync/ops"))
        .bearer_auth(&paired.bearer_token)
        .json(&SyncOpsPushRequest {
            device_id: "ios-inc".to_string(),
            device_name: "iPhone".to_string(),
            ops,
            inbox_entries,
            max_pushed_seq: max_seq,
        })
        .send()
        .await
        .expect("push ops")
        .json::<SyncOpsPushResponse>()
        .await
        .expect("push json");
    assert!(push_resp.apply_result.applied_upserts >= 2);
    assert_eq!(push_resp.inbox_result.needed_blobs.len(), 1);

    // Upload the needed Inbox blob via `PUT /sync/blobs/:sha256`.
    let needed = &push_resp.inbox_result.needed_blobs[0];
    let upload_resp = client
        .put(format!(
            "{url}/sync/blobs/{}?path={}",
            needed.sha256, needed.vault_relative_path
        ))
        .bearer_auth(&paired.bearer_token)
        .body(b"ios drop".to_vec())
        .send()
        .await
        .expect("put inbox blob");
    assert_eq!(upload_resp.status(), StatusCode::OK);

    // Verify `PRAGMA data_version` bumped on desktop `VaultSession` AND `VaultDbWatcher` fired!
    let version_after = session
        .data_version()
        .expect("data_version after")
        .expect("open vault");
    assert!(
        version_after > version_before,
        "POST /sync/ops must bump PRAGMA data_version on desktop VaultSession"
    );

    let deadline = Instant::now() + StdDuration::from_secs(3);
    while watcher_hits.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        tokio::time::sleep(StdDuration::from_millis(25)).await;
    }
    assert!(
        watcher_hits.load(Ordering::SeqCst) >= 1,
        "VaultDbWatcher must fire automatically after POST /sync/ops commit"
    );

    // Verify MacBook has the pushed Lesson, Todo, and Inbox file.
    let mut mac_check = Vault::open(&mac_root).expect("reopen mac");
    assert!(mac_check
        .list_lessons(ListLessonsInput::default())
        .unwrap()
        .iter()
        .any(|l| l.id == ios_lesson.summary.id && l.title == "Number Bonds"));
    assert!(mac_check
        .list_calendar_todos()
        .unwrap()
        .iter()
        .any(|t| t.id == ios_todo.id));
    assert_eq!(
        fs::read(mac_check.inbox_dir().join("from-ios.txt")).expect("mac inbox file"),
        b"ios drop"
    );

    // Now make a new edit on MacBook and pull it on iPhone via `GET /sync/ops?since=...`.
    let mac_lesson = mac_check
        .create_lesson(CreateLessonInput {
            title: "Shapes Walk".to_string(),
            theme_ids: vec![theme.id],
        })
        .expect("mac lesson");
    drop(mac_check);

    let pull = client
        .get(format!("{url}/sync/ops?since={}", boot_manifest.outbox_seq))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("pull ops")
        .json::<SyncOpsPullResponse>()
        .await
        .expect("pull json");
    assert!(!pull.ops.is_empty());

    ios.apply_remote_ops(
        &RemoteApplyContext {
            peer_device_id: paired.server_device_id.clone(),
            peer_device_name: "MacBook".to_string(),
            local_device_name: "iPhone".to_string(),
            local_pushed_seq_watermark: Some(max_seq),
        },
        &pull.ops,
    )
    .expect("ios apply pulled ops");

    assert!(ios
        .list_lessons(ListLessonsInput::default())
        .unwrap()
        .iter()
        .any(|l| l.id == mac_lesson.summary.id && l.title == "Shapes Walk"));

    // Verify `last_synced_at` is populated for `ios-inc` in `list_paired_devices`.
    let paired_list = manager
        .list_paired_devices(Some(&mac_root))
        .expect("paired list");
    assert!(paired_list[0].last_synced_at.is_some());
}

#[tokio::test]
async fn streaming_blob_head_get_put_tamper_rejection_and_mid_transfer_eof_recovery() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let _vault = Vault::create(&mac_root).expect("mac vault");

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.unwrap();
    let addr = manager.bound_addr().unwrap();
    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(addr);

    let paired = pair_device(&client, &url, &qr.pairing_code, "ios-blob", "iPhone").await;

    let payload = vec![0x5a_u8; 256 * 1024]; // 256 KiB multi-chunk stream
    let sha = compute_bytes_sha256(&payload);

    // 1. HEAD returns 404 before upload.
    let head_missing = client
        .head(format!("{url}/sync/blobs/{sha}"))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("head missing");
    assert_eq!(head_missing.status(), StatusCode::NOT_FOUND);

    // 2. Tampered upload rejected with 400 leaving zero stray temp/destination files.
    let tamper_resp = client
        .put(format!("{url}/sync/blobs/{sha}?path=inbox/t.bin"))
        .bearer_auth(&paired.bearer_token)
        .body(b"tampered-bytes".to_vec())
        .send()
        .await
        .expect("tamper put");
    assert_eq!(tamper_resp.status(), StatusCode::BAD_REQUEST);
    assert!(fs::read_dir(mac_root.join("inbox")).unwrap().next().is_none());

    // 3. Path traversal rejected with 400.
    let escape_resp = client
        .put(format!("{url}/sync/blobs/{sha}?path=../escape.bin"))
        .bearer_auth(&paired.bearer_token)
        .body(payload.clone())
        .send()
        .await
        .expect("escape put");
    assert_eq!(escape_resp.status(), StatusCode::BAD_REQUEST);
    assert!(!dir.path().join("escape.bin").exists());

    // 4. Mid-transfer EOF / abrupt TLS TCP disconnect during PUT leaves zero partial/temp files!
    {
        let tls_cfg = Arc::new(build_pinned_client_config(&qr.cert_fingerprint).unwrap());
        let connector = tokio_rustls::TlsConnector::from(tls_cfg);
        let tcp = tokio::net::TcpStream::connect(addr)
            .await
            .expect("raw tcp connect");
        let server_name = ServerName::try_from("localhost").unwrap().to_owned();
        let mut tls_stream = connector
            .connect(server_name, tcp)
            .await
            .expect("raw tls connect");

        let headers = format!(
            "PUT /sync/blobs/{sha}?path=inbox/interrupted.bin HTTP/1.1\r\n\
             Host: 127.0.0.1\r\n\
             Authorization: Bearer {}\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n",
            paired.bearer_token,
            payload.len()
        );
        tls_stream
            .write_all(headers.as_bytes())
            .await
            .expect("write headers");
        // Send only first 4 KiB then drop the socket abruptly (mid-transfer EOF!).
        tls_stream
            .write_all(&payload[..4096])
            .await
            .expect("write partial chunk");
        tls_stream.flush().await.expect("flush partial");
        drop(tls_stream);
    }

    // Give server a moment to observe EOF and run TempFileDropGuard cleanup.
    tokio::time::sleep(StdDuration::from_millis(120)).await;
    assert!(
        fs::read_dir(mac_root.join("inbox")).unwrap().next().is_none(),
        "abrupt mid-transfer EOF must leave zero temp or partial files behind"
    );

    // 5. Recovery retry: full streaming PUT succeeds, HEAD returns 200, GET streams exact bytes!
    let ok_put = client
        .put(format!("{url}/sync/blobs/{sha}?path=inbox/interrupted.bin"))
        .bearer_auth(&paired.bearer_token)
        .body(payload.clone())
        .send()
        .await
        .expect("retry put");
    assert_eq!(ok_put.status(), StatusCode::OK);
    let upload_json = ok_put.json::<BlobUploadResponse>().await.expect("put json");
    assert_eq!(upload_json.sha256, sha);
    assert_eq!(upload_json.size_bytes, payload.len() as u64);

    // Register Inbox manifest so HEAD/GET can locate the uploaded Inbox blob by SHA-256.
    let mut mac = Vault::open(&mac_root).expect("open mac");
    mac.refresh_local_inbox_manifest().expect("refresh mac inbox");
    drop(mac);

    let head_ok = client
        .head(format!("{url}/sync/blobs/{sha}"))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("head ok");
    assert_eq!(head_ok.status(), StatusCode::OK);
    assert_eq!(
        head_ok
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()),
        Some("262144")
    );

    let get_ok = client
        .get(format!("{url}/sync/blobs/{sha}"))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("get ok");
    assert_eq!(get_ok.status(), StatusCode::OK);
    let downloaded = get_ok.bytes().await.expect("get bytes");
    assert_eq!(downloaded.as_ref(), payload.as_slice());
    assert_eq!(
        compute_file_sha256(&mac_root.join("inbox/interrupted.bin")).unwrap(),
        sha
    );
}

#[test]
fn clean_shutdown_on_disable_and_vault_switch() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let vault_a = dir.path().join("VaultA");
    let vault_b = dir.path().join("VaultB");
    let _va = Vault::create(&vault_a).expect("vault a");
    let _vb = Vault::create(&vault_b).expect("vault b");

    let discovery = Arc::new(SpyDiscoveryAdapter::default());
    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        discovery.clone(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );

    let st_a = manager.enable_for_vault(&vault_a).expect("enable A");
    assert!(st_a.running);
    let addr_a = manager.bound_addr().expect("addr A");
    assert!(TcpStream::connect(addr_a).is_ok());

    // Switch to Vault B (which does not have local sync enabled) -> stops Vault A cleanly!
    manager.on_vault_changed(Some(&vault_b));
    assert!(manager.bound_addr().is_none());
    assert!(discovery.stop_count() >= 1);
    assert!(
        TcpStream::connect(addr_a).is_err(),
        "old port must stop accepting connections after Vault switch"
    );

    // Switch back to Vault A -> auto-restarts because Vault A persisted `enabled: true`!
    manager.on_vault_changed(Some(&vault_a));
    assert!(manager.bound_addr().is_some());

    // Disable explicitly -> shuts down and persists `enabled: false`.
    let st_off = manager
        .disable_for_vault(Some(&vault_a))
        .expect("disable A");
    assert!(!st_off.enabled);
    assert!(!st_off.running);
    assert!(manager.bound_addr().is_none());
}

#[tokio::test]
async fn clamped_last_pushed_seq_prevents_watermark_poisoning() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let mac = Vault::create(&mac_root).expect("mac vault");
    let _theme = mac
        .create_theme(CreateThemeInput {
            name: "Art".to_string(),
            icon: "palette".to_string(),
            color: "rose".to_string(),
        })
        .expect("theme");
    let expected_seq = mac.latest_outbox_seq().expect("outbox seq");
    assert!(expected_seq > 0);
    drop(mac);

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.unwrap();
    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(manager.bound_addr().unwrap());

    let paired = pair_device(&client, &url, &qr.pairing_code, "ios-clamp", "iPhone").await;

    // 1. Handshake claiming an inflated `lastPulledSeq = 999_999` must clamp to `server_outbox_seq`.
    let hs = client
        .post(format!("{url}/sync/handshake"))
        .bearer_auth(&paired.bearer_token)
        .json(&HandshakeRequest {
            vault_id: Some(paired.vault_id.clone()),
            device_id: "ios-clamp".to_string(),
            device_name: "iPhone".to_string(),
            last_pulled_seq: 999_999,
            last_pushed_seq: 0,
        })
        .send()
        .await
        .expect("handshake")
        .json::<HandshakeResponse>()
        .await
        .expect("hs json");
    assert_eq!(hs.server_outbox_seq, expected_seq);
    assert_eq!(hs.peer_last_pushed_seq, expected_seq);

    // 2. Pull with an inflated `since = 999_999` must also remain clamped at `server_outbox_seq`.
    let pull = client
        .get(format!("{url}/sync/ops?since=999999"))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("pull");
    assert_eq!(pull.status(), StatusCode::OK);

    let mac_check = Vault::open(&mac_root).expect("reopen mac");
    let peer = mac_check
        .get_sync_peer("ios-clamp")
        .expect("get peer")
        .expect("peer exists");
    assert_eq!(
        peer.last_pushed_seq, expected_seq,
        "client-supplied seq > server_outbox_seq must NEVER poison sync_peers.last_pushed_seq"
    );
}

#[tokio::test]
async fn pair_rejects_whitespace_and_control_device_id_without_consuming_code() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let _vault = Vault::create(&mac_root).expect("mac vault");

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager.enable_for_vault(&mac_root).expect("enable");
    let qr = status.qr_payload.unwrap();
    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(manager.bound_addr().unwrap());

    for bad_id in ["has space", "has\ttab", "has\nnewline", "has\0nul", "   "] {
        let resp = client
            .post(format!("{url}/sync/pair"))
            .json(&PairRequest {
                pairing_code: qr.pairing_code.clone(),
                device_id: bad_id.to_string(),
                device_name: "iPhone".to_string(),
            })
            .send()
            .await
            .expect("pair bad device_id");
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "device_id '{bad_id:?}' must be rejected with 400"
        );
    }

    // Active single-use pairing code must NOT have been consumed by invalid device_id attempts.
    let paired = pair_device(&client, &url, &qr.pairing_code, "valid-ios-1", "iPhone").await;
    assert_eq!(paired.bearer_token.len(), 64);
}

#[test]
fn stalled_half_open_tls_client_does_not_block_fast_shutdown() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let mac_root = dir.path().join("MacVault");
    let _vault = Vault::create(&mac_root).expect("mac vault");

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let _status = manager.enable_for_vault(&mac_root).expect("enable");
    let addr = manager.bound_addr().expect("bound addr");

    // Hold a raw TCP connection open WITHOUT sending a TLS ClientHello (stalled handshake).
    let _stalled_socket = TcpStream::connect(addr).expect("connect raw tcp");
    std::thread::sleep(StdDuration::from_millis(50));

    let started = Instant::now();
    manager.stop_listener().expect("stop listener");
    let elapsed = started.elapsed();

    assert!(
        elapsed < StdDuration::from_secs(2),
        "stop_listener() must complete quickly despite a stalled half-open TLS client (took {elapsed:?})"
    );
    assert!(manager.bound_addr().is_none());
    assert!(TcpStream::connect(addr).is_err());
}

#[test]
fn bonjour_service_advertisement_truncates_multibyte_device_name_within_rfc6763_budget() {
    let emoji_name = "🍎教室MacBook".repeat(20);
    let ad = ServiceAdvertisement::for_cubby(
        8443,
        "12345678-abcd-ef00-0000-000000000000".to_string(),
        emoji_name,
        "a".repeat(64),
    );
    assert!(
        ad.device_name.len() <= 63,
        "deviceName TXT value must be <= 63 UTF-8 bytes; got {} bytes",
        ad.device_name.len()
    );
    assert!(!ad.device_name.is_empty());
    assert!(format!("deviceName={}", ad.device_name).len() <= 255);
}

#[derive(Default)]
struct FakePrintRuntime {
    preset_plists: HashMap<String, Vec<u8>>,
    converted_inputs: Mutex<Vec<PathBuf>>,
}

impl FakePrintRuntime {
    fn converted_paths(&self) -> Vec<PathBuf> {
        self.converted_inputs.lock().expect("converted lock").clone()
    }
}

impl PrintRuntime for FakePrintRuntime {
    fn submit_cups_job(
        &self,
        _queue: &str,
        _args: &[String],
        _file_path: &Path,
    ) -> Result<String, PrintError> {
        Err(PrintError::Cups("not used in sync_server tests".to_string()))
    }

    fn list_cups_queues(&self) -> Result<Vec<String>, PrintError> {
        Ok(Vec::new())
    }

    fn send_ipp_request(
        &self,
        _ipp_uri: &str,
        _body: &[u8],
        _timeout: StdDuration,
    ) -> Result<Vec<u8>, PrintError> {
        Err(PrintError::Ipp("not used in sync_server tests".to_string()))
    }

    fn read_preset_plist(&self, cups_queue: &str) -> Result<Option<Vec<u8>>, PrintError> {
        Ok(self.preset_plists.get(cups_queue).cloned())
    }

    fn probe_office_converter(&self, tool: OfficeConverterTool) -> Option<PathBuf> {
        (tool == OfficeConverterTool::LibreOffice).then(|| PathBuf::from("/fake/soffice"))
    }

    fn run_office_converter(&self, request: &OfficeConvertRequest) -> Result<(), PrintError> {
        self.converted_inputs
            .lock()
            .expect("converted lock")
            .push(request.input_path.clone());
        let file_name = request
            .input_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("doc");
        let pdf_bytes = format!("%PDF-1.4\n% converted {file_name}\n%%EOF\n");
        fs::write(&request.output_pdf_path, pdf_bytes.as_bytes()).map_err(PrintError::Io)
    }
}

struct FakeKmPjlExtractor {
    lines_by_queue: HashMap<String, Result<Vec<String>, String>>,
}

impl KmPjlAuthExtractor for FakeKmPjlExtractor {
    fn extract_km_pjl_auth(
        &self,
        _runtime: &dyn PrintRuntime,
        printer: &PrinterConfig,
    ) -> Result<Vec<String>, String> {
        self.lines_by_queue
            .get(&printer.cups_queue)
            .cloned()
            .unwrap_or_else(|| Err("No fake KM auth configured".to_string()))
    }
}

struct FakeCupsUriResolver {
    uris: HashMap<String, String>,
}

impl CupsDeviceUriResolver for FakeCupsUriResolver {
    fn resolve_device_uri(&self, cups_queue: &str) -> Option<String> {
        self.uris.get(cups_queue).cloned()
    }
}

fn sample_km_ready_plist(preset_name: &str) -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.print.customPresetsList</key>
  <array>
    <dict>
      <key>PresetName</key>
      <string>{preset_name}</string>
      <key>com.apple.print.preset.settings</key>
      <dict>
        <key>KMAuthentication</key>
        <true/>
        <key>UserType</key>
        <string>Private</string>
        <key>UserName</key>
        <string>teacher</string>
        <key>UserKey</key>
        <string>SUPER_SECRET_ENC_KEY_999</string>
        <key>OutputMethod</key>
        <string>AuthPrint</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>"#
    )
    .into_bytes()
}

#[test]
fn print_provisioning_uri_parsing_and_pjl_allowlist_filtering() {
    assert_eq!(
        parse_network_endpoint_from_uri("http://192.168.48.255:631/ipp"),
        Some(("192.168.48.255".to_string(), 9100))
    );
    assert_eq!(
        parse_network_endpoint_from_uri("socket://10.0.1.50:9102"),
        Some(("10.0.1.50".to_string(), 9102))
    );
    assert_eq!(
        parse_network_endpoint_from_uri("socket://10.0.1.50"),
        Some(("10.0.1.50".to_string(), 9100))
    );
    assert_eq!(parse_network_endpoint_from_uri("usb://HP/LaserJet"), None);

    let raw_filter_out = "\
        \x1b%-12345X@PJL JOB NAME=\"CubbyAuthProbe\"\r\n\
        @PJL SET KMUSERNAME=\"teacher\"\r\n\
        @PJL SET KMUSERKEY2=\"ENC_SECRET_123\"\r\n\
        @PJL SET KMUSERNAME=\"bad\x1binjected\"\r\n\
        @PJL SET KMUSERKEY2=\"bad\0nul\"\r\n\
        @PJL SET COPIES=1\r\n\
        @PJL SET DUPLEX=OFF\r\n\
        @PJL SET BOXHOLDTYPE=AUTHPRINT\r\n\
        @PJL ENTER LANGUAGE=POSTSCRIPT\r\n";
    let filtered = parse_allowed_km_pjl_auth_lines(raw_filter_out);
    assert_eq!(
        filtered,
        vec![
            "@PJL SET KMUSERNAME=\"teacher\"".to_string(),
            "@PJL SET KMUSERKEY2=\"ENC_SECRET_123\"".to_string(),
            "@PJL SET BOXHOLDTYPE=AUTHPRINT".to_string(),
        ]
    );
    assert!(has_km_auth_credential_directive(&filtered));

    // Generic headers alone (without any credential/auth-mode key) must NOT satisfy credential proof.
    let headers_only = parse_allowed_km_pjl_auth_lines(
        "@PJL SET KMDRIVER=TRUE\r\n@PJL SET STRINGCODESET=UTF8\r\n@PJL SET USERNAME=\"scott\"\r\n",
    );
    assert_eq!(headers_only.len(), 3);
    assert!(
        !has_km_auth_credential_directive(&headers_only),
        "generic headers alone must not count as valid KM auth credentials"
    );

    // CUPS argv[5] option quoting for whitespace, quotes, and backslashes.
    let formatted = format_cups_filter_options(&[
        ("KMAuthentication".to_string(), "true".to_string()),
        ("UserName".to_string(), "Ms. Jane Doe".to_string()),
        ("SectionName".to_string(), r#"Dept "A"\1"#.to_string()),
    ]);
    assert_eq!(
        formatted,
        r#"KMAuthentication=true UserName="Ms. Jane Doe" SectionName="Dept \"A\"\\1""#
    );
}

#[tokio::test]
async fn print_provisioning_and_office_pdf_endpoints_enforce_bearer_auth() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let vault_root = dir.path().join("MacVault");
    let _vault = Vault::create(&vault_root).expect("create vault");

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    );
    let status = manager.enable_for_vault(&vault_root).expect("enable");
    let fp = status.cert_fingerprint.unwrap();
    let client = build_pinned_reqwest_client(&fp);
    let url = base_url(manager.bound_addr().unwrap());

    // Missing Bearer token -> 401 on all 3 new endpoints.
    for path in [
        "/v1/sync/print-provisioning",
        "/v1/sync/office-print-pdfs?today=2026-12-14",
        "/v1/sync/office-print-pdfs/some-asset-id",
    ] {
        let resp = client
            .get(format!("{url}{path}"))
            .send()
            .await
            .expect("unauth request");
        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "missing auth must be 401 on {path}"
        );

        let bad_resp = client
            .get(format!("{url}{path}"))
            .bearer_auth("invalid-token-0000")
            .send()
            .await
            .expect("bad auth request");
        assert_eq!(
            bad_resp.status(),
            StatusCode::UNAUTHORIZED,
            "invalid bearer token must be 401 on {path}"
        );
    }
}

#[tokio::test]
async fn print_provisioning_returns_multi_printer_payload_diagnostics_and_redacts_debug() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let vault_root = dir.path().join("MacVault");
    let _vault = Vault::create(&vault_root).expect("create vault");

    let store = LocalPrinterConfigStore::new(dir.path().join("printers.json"));
    let mut c458_ready = PrinterConfig::default_c458();
    c458_ready.id = "c458-ready".to_string();
    c458_ready.macos_preset_name = Some("SchoolAuth".to_string());
    c458_ready.is_default = true;

    let mut c458_missing = PrinterConfig::default_c458();
    c458_missing.id = "c458-missing".to_string();
    c458_missing.name = "Upstairs C458".to_string();
    c458_missing.cups_queue = "Upstairs_C458".to_string();
    c458_missing.ipp_uri = Some("http://192.168.48.200:631/ipp".to_string());
    c458_missing.macos_preset_name = None;
    c458_missing.is_default = false;

    let generic_socket = PrinterConfig {
        id: "hallway-hp".to_string(),
        name: "Hallway HP".to_string(),
        cups_queue: "Hallway_HP".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 50,
        max_total_sheets_per_batch: 250,
    };

    let usb_only = PrinterConfig {
        id: "desk-usb".to_string(),
        name: "Desk USB".to_string(),
        cups_queue: "Desk_USB".to_string(),
        ipp_uri: None,
        macos_preset_name: None,
        driver_dialect: DriverDialect::GenericCups,
        is_default: false,
        max_copies_per_item: 20,
        max_total_sheets_per_batch: 100,
    };

    let mut c458_headers_only = PrinterConfig::default_c458();
    c458_headers_only.id = "c458-headers-only".to_string();
    c458_headers_only.name = "Headers-Only C458".to_string();
    c458_headers_only.cups_queue = "Headers_Only_C458".to_string();
    c458_headers_only.ipp_uri = Some("http://192.168.48.201:631/ipp".to_string());
    c458_headers_only.macos_preset_name = Some("SchoolAuth".to_string());
    c458_headers_only.is_default = false;

    let mut c458_corrupt_plist = PrinterConfig::default_c458();
    c458_corrupt_plist.id = "c458-corrupt-plist".to_string();
    c458_corrupt_plist.name = "Corrupt Plist C458".to_string();
    c458_corrupt_plist.cups_queue = "Corrupt_Plist_C458".to_string();
    c458_corrupt_plist.ipp_uri = Some("http://192.168.48.202:631/ipp".to_string());
    c458_corrupt_plist.macos_preset_name = Some("BrokenPreset".to_string());
    c458_corrupt_plist.is_default = false;

    store
        .save(&[
            c458_ready,
            c458_missing,
            generic_socket,
            usb_only,
            c458_headers_only,
            c458_corrupt_plist,
        ])
        .expect("save printers.json");

    let mut runtime = FakePrintRuntime::default();
    runtime.preset_plists.insert(
        "KONICA_MINOLTA_bizhub_C458".to_string(),
        sample_km_ready_plist("SchoolAuth"),
    );
    runtime.preset_plists.insert(
        "Headers_Only_C458".to_string(),
        sample_km_ready_plist("SchoolAuth"),
    );
    runtime.preset_plists.insert(
        "Corrupt_Plist_C458".to_string(),
        b"<<<not-valid-xml-or-binary-plist>>>".to_vec(),
    );

    let secret_pjl_token = "OPAQUE_KM_SECRET_KEY_XYZ789";
    let mut km_lines = HashMap::new();
    km_lines.insert(
        "KONICA_MINOLTA_bizhub_C458".to_string(),
        Ok(vec![
            "@PJL SET KMUSERNAME=\"teacher\"".to_string(),
            format!("@PJL SET KMUSERKEY2=\"{secret_pjl_token}\""),
        ]),
    );
    // Simulate psToKMC759PS emitting only non-credential headers (must downgrade to IncompleteCredentials).
    km_lines.insert(
        "Headers_Only_C458".to_string(),
        Ok(vec![
            "@PJL SET KMDRIVER=TRUE".to_string(),
            "@PJL SET STRINGCODESET=UTF8".to_string(),
            "@PJL SET USERNAME=\"scott\"".to_string(),
        ]),
    );

    let mut cups_uris = HashMap::new();
    cups_uris.insert(
        "Hallway_HP".to_string(),
        "socket://10.0.0.55:9101".to_string(),
    );
    cups_uris.insert("Desk_USB".to_string(), "usb://HP/DeskJet".to_string());

    let provider = Arc::new(MacSyncPrintProvider::with_components(
        store,
        OfficePdfCache::new(dir.path().join("office-cache")),
        Arc::new(runtime),
        Arc::new(FakeKmPjlExtractor {
            lines_by_queue: km_lines,
        }),
        Arc::new(FakeCupsUriResolver { uris: cups_uris }),
    ));

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    )
    .with_print_provider(provider);

    let status = manager.enable_for_vault(&vault_root).expect("enable");
    let qr = status.qr_payload.unwrap();
    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(manager.bound_addr().unwrap());
    let paired = pair_device(&client, &url, &qr.pairing_code, "ios-print-1", "iPhone").await;

    let resp = client
        .get(format!("{url}/v1/sync/print-provisioning"))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("get print provisioning");
    assert_eq!(resp.status(), StatusCode::OK);

    let body: MobilePrintProvisioningResponse = resp.json().await.expect("provisioning json");
    assert_eq!(body.schema_version, PRINT_PROVISIONING_SCHEMA_VERSION);
    // USB printer must be excluded; 5 networked printers remain (including isolated error printers).
    assert_eq!(body.printers.len(), 5);

    // 1. Ready Konica Minolta C458
    let p0 = &body.printers[0];
    assert_eq!(p0.id, "c458-ready");
    assert_eq!(p0.host, "192.168.48.255");
    assert_eq!(p0.raw_port, 9100);
    assert!(p0.is_default);
    assert_eq!(p0.auth_status, MobilePrinterAuthStatus::Ready);
    assert_eq!(p0.pjl_auth_lines.len(), 2);
    assert!(!p0.auth_summary.contains(secret_pjl_token));
    assert!(!p0.auth_summary.contains("SUPER_SECRET_ENC_KEY_999"));

    // 2. Missing preset KM C458
    let p1 = &body.printers[1];
    assert_eq!(p1.id, "c458-missing");
    assert_eq!(p1.host, "192.168.48.200");
    assert_eq!(p1.raw_port, 9100);
    assert_eq!(p1.auth_status, MobilePrinterAuthStatus::MissingPreset);
    assert!(p1.pjl_auth_lines.is_empty());
    assert!(!p1.auth_summary.is_empty());

    // 3. Generic CUPS networked printer resolved via CUPS socket:// URI
    let p2 = &body.printers[2];
    assert_eq!(p2.id, "hallway-hp");
    assert_eq!(p2.host, "10.0.0.55");
    assert_eq!(p2.raw_port, 9101);
    assert_eq!(p2.auth_status, MobilePrinterAuthStatus::NotRequired);
    assert!(p2.pjl_auth_lines.is_empty());

    // 4. KM C458 where extractor emitted only generic headers -> must be downgraded to IncompleteCredentials
    let p3 = &body.printers[3];
    assert_eq!(p3.id, "c458-headers-only");
    assert_eq!(p3.auth_status, MobilePrinterAuthStatus::IncompleteCredentials);
    assert!(p3.pjl_auth_lines.is_empty());

    // 5. KM C458 with corrupt plist -> isolated per-printer as IncompleteCredentials (no HTTP 500!)
    let p4 = &body.printers[4];
    assert_eq!(p4.id, "c458-corrupt-plist");
    assert_eq!(p4.auth_status, MobilePrinterAuthStatus::IncompleteCredentials);
    assert!(p4.pjl_auth_lines.is_empty());
    assert!(!p4.auth_summary.is_empty());

    // Redaction check: Debug output MUST NEVER expose pjlAuthLines contents.
    let debug_str = format!("{body:?}");
    assert!(
        !debug_str.contains(secret_pjl_token),
        "Debug output leaked pjlAuthLines secret!"
    );
    assert!(
        debug_str.contains("[REDACTED; 2 lines]"),
        "Debug output should redact pjlAuthLines cleanly"
    );
}

#[tokio::test]
async fn office_pdf_manifest_scopes_to_current_and_next_week_plus_cached_and_streams_safely() {
    let dir = TempDir::new().expect("temp dir");
    let config_dir = dir.path().join("app_config");
    let vault_root = dir.path().join("MacVault");
    let cache_dir = dir.path().join("office-cache");
    let office_cache = OfficePdfCache::new(&cache_dir);

    let mut vault = Vault::create(&vault_root).expect("create vault");
    let theme = vault
        .create_theme(CreateThemeInput {
            name: "Science".to_string(),
            icon: "flask".to_string(),
            color: "emerald".to_string(),
        })
        .expect("theme");

    // Set up a 1-row Schedule Template so current week has an active slot.
    let template = vault
        .save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2, 3, 4, 5],
            rows: vec![ScheduleTemplateRowInput {
                id: None,
                start_time: "09:00".to_string(),
                end_time: Some("09:45".to_string()),
                default_label: Some("Lesson".to_string()),
                slots: vec![],
            }],
        })
        .expect("save schedule template");
    assert_eq!(template.rows.len(), 1);

    // 1. Current week (2026-12-14) scheduled via a Lesson: .docx
    let lesson = vault
        .create_lesson(CreateLessonInput {
            title: "Water Cycle".to_string(),
            theme_ids: vec![theme.id.clone()],
        })
        .expect("lesson");
    let current_week_docx = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "water-cycle.docx".to_string(),
            bytes: b"fake docx current week".to_vec(),
            theme_ids: vec![theme.id.clone()],
            lesson_id: Some(lesson.summary.id.clone()),
            ..Default::default()
        })
        .expect("current week docx");

    // Also attach a regular PDF to the same Lesson (must NOT appear in Office PDF manifest).
    let scheduled_pdf = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "water-diagram.pdf".to_string(),
            bytes: b"%PDF-1.4 native pdf".to_vec(),
            theme_ids: vec![theme.id.clone()],
            lesson_id: Some(lesson.summary.id.clone()),
            ..Default::default()
        })
        .expect("scheduled pdf");

    let current_week = vault
        .get_timetable_week("2026-12-14")
        .expect("get current week");
    let current_row_id = current_week.rows[0].id.clone();
    vault
        .add_timetable_slot_item(AddTimetableSlotItemInput {
            week_start_date: "2026-12-14".to_string(),
            week_row_id: current_row_id,
            weekday: 2, // Tuesday
            item_kind: TimetableItemKind::Lesson,
            item_id: lesson.summary.id.clone(),
            target_index: None,
        })
        .expect("schedule lesson in current week");

    // 2. Next week (2026-12-21) Unscheduled Tray: .pptx
    let next_week_pptx = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "winter-slides.pptx".to_string(),
            bytes: b"fake pptx next week".to_vec(),
            theme_ids: vec![theme.id.clone()],
            ..Default::default()
        })
        .expect("next week pptx");
    vault
        .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
            week_start_date: "2026-12-21".to_string(),
            item_kind: TimetableItemKind::Asset,
            item_id: next_week_pptx.id.clone(),
            target_index: None,
        })
        .expect("add pptx to next week unscheduled tray");

    // 3. Unscheduled archived Office Asset (.xlsx), NOT cached -> must be EXCLUDED & NOT converted.
    let unscheduled_uncached_xlsx = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "archived-roster.xlsx".to_string(),
            bytes: b"fake xlsx archived uncached".to_vec(),
            theme_ids: vec![theme.id.clone()],
            ..Default::default()
        })
        .expect("unscheduled xlsx");

    // 4. Unscheduled archived Office Asset (.doc), ALREADY cached in Mac's OfficePdfCache -> INCLUDED without re-converting!
    let unscheduled_cached_doc = vault
        .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
            filename: "old-handout.doc".to_string(),
            bytes: b"fake doc already cached".to_vec(),
            theme_ids: vec![theme.id.clone()],
            ..Default::default()
        })
        .expect("unscheduled cached doc");
    let cached_doc_source = vault_root.join(unscheduled_cached_doc.relative_path.as_deref().unwrap());
    let (_, pre_cached_name) =
        OfficePdfCache::cache_key_for_file(&cached_doc_source).expect("cache key");
    fs::create_dir_all(&cache_dir).expect("create cache dir");
    fs::write(
        cache_dir.join(&pre_cached_name),
        b"%PDF-1.4\n% precached old handout\n%%EOF\n",
    )
    .expect("write precached pdf");

    drop(vault);

    let fake_runtime = Arc::new(FakePrintRuntime::default());
    let provider = Arc::new(MacSyncPrintProvider::with_components(
        LocalPrinterConfigStore::new(dir.path().join("printers.json")),
        office_cache.clone(),
        fake_runtime.clone(),
        Arc::new(FakeKmPjlExtractor {
            lines_by_queue: HashMap::new(),
        }),
        Arc::new(FakeCupsUriResolver {
            uris: HashMap::new(),
        }),
    ));

    let manager = SyncServerManager::with_options(
        config_dir,
        Arc::new(FakeTrashAdapter::default()),
        Arc::new(SpyDiscoveryAdapter::default()),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        Duration::minutes(5),
    )
    .with_print_provider(provider);

    let status = manager.enable_for_vault(&vault_root).expect("enable");
    let qr = status.qr_payload.unwrap();
    let client = build_pinned_reqwest_client(&qr.cert_fingerprint);
    let url = base_url(manager.bound_addr().unwrap());
    let paired = pair_device(&client, &url, &qr.pairing_code, "ios-office-1", "iPhone").await;

    // Invalid `today` date -> 400 Bad Request.
    let bad_date_resp = client
        .get(format!("{url}/v1/sync/office-print-pdfs?today=not-a-date"))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("bad date req");
    assert_eq!(bad_date_resp.status(), StatusCode::BAD_REQUEST);

    // Valid manifest request for Wednesday 2026-12-16 (current week = 2026-12-14, next week = 2026-12-21).
    let manifest_resp = client
        .get(format!("{url}/v1/sync/office-print-pdfs?today=2026-12-16"))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("manifest req");
    assert_eq!(manifest_resp.status(), StatusCode::OK);
    let manifest: OfficePrintPdfManifest = manifest_resp.json().await.expect("manifest json");
    assert_eq!(manifest.today, "2026-12-16");
    assert_eq!(manifest.current_week_start, "2026-12-14");
    assert_eq!(manifest.next_week_start, "2026-12-21");

    let entry_ids: Vec<&str> = manifest.entries.iter().map(|e| e.asset_id.as_str()).collect();
    assert!(entry_ids.contains(&current_week_docx.id.as_str()));
    assert!(entry_ids.contains(&next_week_pptx.id.as_str()));
    assert!(entry_ids.contains(&unscheduled_cached_doc.id.as_str()));
    assert!(
        !entry_ids.contains(&unscheduled_uncached_xlsx.id.as_str()),
        "unscheduled uncached Office Asset must be excluded"
    );
    assert!(
        !entry_ids.contains(&scheduled_pdf.id.as_str()),
        "native PDF Asset must not be in Office PDF manifest"
    );
    assert_eq!(manifest.entries.len(), 3);

    // Verify ONLY the 2 missing scheduled-week Office Assets were converted (neither the
    // unscheduled archived .xlsx nor the already-cached .doc was converted).
    let converted = fake_runtime.converted_paths();
    assert_eq!(converted.len(), 2);

    // Stream download the converted current-week Office PDF and verify headers + SHA-256.
    let docx_entry = manifest
        .entries
        .iter()
        .find(|e| e.asset_id == current_week_docx.id)
        .expect("docx entry");
    let pdf_resp = client
        .get(format!(
            "{url}/v1/sync/office-print-pdfs/{}",
            current_week_docx.id
        ))
        .bearer_auth(&paired.bearer_token)
        .send()
        .await
        .expect("download office pdf");
    assert_eq!(pdf_resp.status(), StatusCode::OK);
    assert_eq!(
        pdf_resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/pdf")
    );
    let header_sha = pdf_resp
        .headers()
        .get("x-cubby-pdf-sha256")
        .and_then(|v| v.to_str().ok())
        .expect("X-Cubby-Pdf-Sha256 header")
        .to_string();
    let pdf_bytes = pdf_resp.bytes().await.expect("pdf bytes");
    assert_eq!(pdf_bytes.len() as u64, docx_entry.pdf_size_bytes);
    assert_eq!(compute_bytes_sha256(&pdf_bytes), docx_entry.pdf_sha256);
    assert_eq!(header_sha, docx_entry.pdf_sha256);

    // 404 on unknown Asset ID, non-Office Asset, and uncached Office Asset.
    for missing_id in [
        "nonexistent-asset-id",
        scheduled_pdf.id.as_str(),
        unscheduled_uncached_xlsx.id.as_str(),
    ] {
        let resp = client
            .get(format!("{url}/v1/sync/office-print-pdfs/{missing_id}"))
            .bearer_auth(&paired.bearer_token)
            .send()
            .await
            .expect("missing office pdf req");
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "expected 404 for '{missing_id}'"
        );
    }

    // Path-traversal rejection via percent-encoded separators and `..`.
    for traversal_seg in ["..%2F..%2Fetc%2Fpasswd", "..", "foo..bar"] {
        let resp = client
            .get(format!("{url}/v1/sync/office-print-pdfs/{traversal_seg}"))
            .bearer_auth(&paired.bearer_token)
            .send()
            .await
            .expect("traversal req");
        assert!(
            resp.status() == StatusCode::BAD_REQUEST || resp.status() == StatusCode::NOT_FOUND,
            "traversal '{traversal_seg}' must be rejected with 400/404, got {}",
            resp.status()
        );
    }

    // Symlink escape inside cache_dir must be rejected by verify_confined_cache_pdf.
    #[cfg(unix)]
    {
        let outside_secret = dir.path().join("outside-secret.pdf");
        fs::write(&outside_secret, b"%PDF-1.4 secret outside cache").expect("outside secret");
        let symlink_path = cache_dir.join("symlink-escape.pdf");
        std::os::unix::fs::symlink(&outside_secret, &symlink_path).expect("create symlink");
        let err = verify_confined_cache_pdf(&cache_dir, &symlink_path)
            .expect_err("symlink inside cache dir must be rejected");
        assert!(err.contains("symlink"));
    }
}
