//! MacBook embedded pinned-TLS local HTTPS sync server (`ADR-0015`).
//!
//! Lifecycle controller (`SyncServerManager`) binds an Axum + `rustls` HTTPS listener to an
//! ephemeral LAN port (`0.0.0.0:0` in production, `127.0.0.1:0` in loopback tests), advertises
//! `_cubby-sync._tcp.local.` through [`LanDiscoveryAdapter`], generates live single-use 5-minute
//! QR pairing payloads with LAN + Tailscale IP fallback, manages Paired Devices & immediate
//! revocation, and shuts down cleanly when disabled or switching Vaults.

pub mod auth;
pub mod discovery;
pub mod network;
pub mod printing;
pub mod routes;
pub mod tls;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration as StdDuration;

use chrono::Duration;
use cubby_core::vault::trash::TrashAdapter;
use cubby_core::vault::{
    LocalSyncStatus, PairedDeviceInfo, QrPairingPayload, Vault, QR_PAIRING_SCHEMA_VERSION,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as HyperAutoBuilder;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_rustls::TlsAcceptor;

use auth::{
    load_vault_sync_settings, save_vault_sync_settings, SyncAuthStore, VaultSyncSettings,
    DEFAULT_PAIRING_CODE_TTL_SECONDS,
};
use discovery::{BonjourDiscoveryAdapter, LanDiscoveryAdapter, ServiceAdvertisement};
use network::{detect_local_hosts, local_device_name, DetectedHosts};
use printing::{MacSyncPrintProvider, SyncPrintProvider};
use routes::{
    build_sync_router, AssetBlobInstalledCallback, SyncServerState, DEFAULT_MAX_BLOB_UPLOAD_BYTES,
};
use tls::{build_server_config, load_or_create_vault_tls_identity};

const TLS_HANDSHAKE_TIMEOUT: StdDuration = StdDuration::from_secs(10);
const RUNTIME_SHUTDOWN_TIMEOUT: StdDuration = StdDuration::from_secs(2);

struct RunningServer {
    vault_root: PathBuf,
    vault_id: String,
    bound_addr: SocketAddr,
    cert_fingerprint: String,
    auth: Arc<SyncAuthStore>,
    preferred_host: Option<String>,
    shutdown_tx: watch::Sender<bool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl RunningServer {
    fn shutdown_in_place(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    fn shutdown(mut self) {
        self.shutdown_in_place();
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.shutdown_in_place();
    }
}

/// Managed lifecycle controller for MacBook's embedded pinned-TLS local HTTPS sync server.
/// Cleanly wired into `src-tauri` (`app.manage(...)`) and directly usable in Ticket 05 Tauri
/// commands and loopback tests.
pub struct SyncServerManager {
    config_dir: PathBuf,
    face_cache_path: Option<PathBuf>,
    trash: Arc<dyn TrashAdapter>,
    discovery: Arc<dyn LanDiscoveryAdapter>,
    print_provider: Arc<dyn SyncPrintProvider>,
    on_asset_blob_installed: Option<AssetBlobInstalledCallback>,
    bind_ip: IpAddr,
    pairing_ttl: Duration,
    max_blob_upload_bytes: u64,
    hosts_override: Mutex<Option<DetectedHosts>>,
    /// Serializes all lifecycle mutations (`enable`, `disable`, `stop`, `on_vault_changed`) so
    /// overlapping transitions never leak listeners or Bonjour processes.
    lifecycle_lock: Mutex<()>,
    running: Mutex<Option<RunningServer>>,
}

impl SyncServerManager {
    /// Constructs the production MacBook manager (binds `0.0.0.0:0`, advertises via macOS Bonjour).
    pub fn for_macos(config_dir: PathBuf, trash: Arc<dyn TrashAdapter>) -> Self {
        Self {
            config_dir,
            face_cache_path: None,
            trash,
            discovery: Arc::new(BonjourDiscoveryAdapter::new()),
            print_provider: Arc::new(MacSyncPrintProvider::default_macos()),
            on_asset_blob_installed: None,
            bind_ip: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            pairing_ttl: Duration::seconds(DEFAULT_PAIRING_CODE_TTL_SECONDS),
            max_blob_upload_bytes: DEFAULT_MAX_BLOB_UPLOAD_BYTES,
            hosts_override: Mutex::new(None),
            lifecycle_lock: Mutex::new(()),
            running: Mutex::new(None),
        }
    }

    /// Constructs a configurable manager (primarily for loopback integration tests where only
    /// `LanDiscoveryAdapter` is stubbed and the listener binds `127.0.0.1:0`).
    pub fn with_options(
        config_dir: PathBuf,
        trash: Arc<dyn TrashAdapter>,
        discovery: Arc<dyn LanDiscoveryAdapter>,
        bind_ip: IpAddr,
        pairing_ttl: Duration,
    ) -> Self {
        Self {
            config_dir,
            face_cache_path: None,
            trash,
            discovery,
            print_provider: Arc::new(MacSyncPrintProvider::default_macos()),
            on_asset_blob_installed: None,
            bind_ip,
            pairing_ttl,
            max_blob_upload_bytes: DEFAULT_MAX_BLOB_UPLOAD_BYTES,
            hosts_override: Mutex::new(None),
            lifecycle_lock: Mutex::new(()),
            running: Mutex::new(None),
        }
    }

    pub fn with_max_blob_upload_bytes(mut self, max_bytes: u64) -> Self {
        self.max_blob_upload_bytes = max_bytes;
        self
    }

    /// Configures the device-local SQLite `FaceCache` path (strictly outside the **Vault**
    /// directory, `ADR-0019`) so incoming `POST /sync/ops` requests attach `FaceCache` and
    /// execute Phase 7 `reconcile_after_sync` atomically on MacBook.
    pub fn with_face_cache_path(mut self, face_cache_path: PathBuf) -> Self {
        self.face_cache_path = Some(face_cache_path);
        self
    }

    pub fn with_print_provider(mut self, provider: Arc<dyn SyncPrintProvider>) -> Self {
        self.print_provider = provider;
        self
    }

    /// Registers a callback invoked with the affected `asset_id` immediately after an uploaded
    /// `BlobKind::Asset` blob is committed to disk (used by Desktop to evict `ThumbnailCache` and
    /// emit `vault-changed` after `POST /sync/ops` -> `PUT /sync/blobs`).
    pub fn with_on_asset_blob_installed(mut self, callback: AssetBlobInstalledCallback) -> Self {
        self.on_asset_blob_installed = Some(callback);
        self
    }

    pub fn with_hosts_override(self, hosts: DetectedHosts) -> Self {
        self.set_hosts_override(Some(hosts));
        self
    }

    pub fn set_hosts_override(&self, hosts: Option<DetectedHosts>) {
        if let Ok(mut guard) = self.hosts_override.lock() {
            *guard = hosts;
        }
    }

    /// Persists `enabled = true` for the Vault at `vault_root`, starts the pinned-TLS HTTPS
    /// listener on an ephemeral port, starts Bonjour advertisement, and returns live status + QR.
    pub fn enable_for_vault(&self, vault_root: &Path) -> Result<LocalSyncStatus, String> {
        let _lifecycle = self
            .lifecycle_lock
            .lock()
            .map_err(|_| "SyncServerManager lifecycle lock poisoned".to_string())?;
        let canonical_root = fs_canonical_or_buf(vault_root);
        let vault_id = read_vault_id(&canonical_root)?;
        save_vault_sync_settings(
            &self.config_dir,
            &vault_id,
            &VaultSyncSettings { enabled: true },
        )?;
        self.start_listener_for_vault_locked(&canonical_root, &vault_id)?;
        drop(_lifecycle);
        self.status(Some(&canonical_root))
    }

    /// Persists `enabled = false` (if a Vault is active) and cleanly stops the listener and
    /// Bonjour advertisement.
    pub fn disable_for_vault(&self, active_vault_root: Option<&Path>) -> Result<LocalSyncStatus, String> {
        let _lifecycle = self
            .lifecycle_lock
            .lock()
            .map_err(|_| "SyncServerManager lifecycle lock poisoned".to_string())?;
        if let Some(root) = active_vault_root {
            if let Ok(vault_id) = read_vault_id(root) {
                let _ = save_vault_sync_settings(
                    &self.config_dir,
                    &vault_id,
                    &VaultSyncSettings { enabled: false },
                );
            }
        }
        self.stop_listener_locked()?;
        drop(_lifecycle);
        self.status(active_vault_root)
    }

    /// Shuts down any active listener and Bonjour advertisement immediately without modifying the
    /// persisted `enabled` preference.
    pub fn stop_listener(&self) -> Result<(), String> {
        let _lifecycle = self
            .lifecycle_lock
            .lock()
            .map_err(|_| "SyncServerManager lifecycle lock poisoned".to_string())?;
        self.stop_listener_locked()
    }

    fn stop_listener_locked(&self) -> Result<(), String> {
        let prev = {
            let mut guard = self
                .running
                .lock()
                .map_err(|_| "SyncServerManager lock poisoned".to_string())?;
            guard.take()
        };
        self.discovery.stop();
        if let Some(server) = prev {
            server.shutdown();
        }
        Ok(())
    }

    /// Lifecycle hook invoked whenever the desktop app opens, switches, or closes a Vault:
    /// always shuts down the previous Vault's listener cleanly, and auto-starts the new Vault's
    /// listener if local sync was previously enabled for that Vault.
    pub fn on_vault_changed(&self, new_vault_root: Option<&Path>) {
        let Ok(_lifecycle) = self.lifecycle_lock.lock() else {
            return;
        };
        if let Err(err) = self.stop_listener_locked() {
            eprintln!("Failed to stop sync server on Vault change: {err}");
        }
        let Some(root) = new_vault_root else {
            return;
        };
        let canonical_root = fs_canonical_or_buf(root);
        let Ok(vault_id) = read_vault_id(&canonical_root) else {
            return;
        };
        if let Ok(settings) = load_vault_sync_settings(&self.config_dir, &vault_id) {
            if settings.enabled {
                if let Err(err) = self.start_listener_for_vault_locked(&canonical_root, &vault_id) {
                    eprintln!(
                        "Failed to auto-start sync server for Vault {}: {err}",
                        canonical_root.display()
                    );
                }
            }
        }
    }

    fn resolve_current_hosts(&self) -> DetectedHosts {
        if let Ok(guard) = self.hosts_override.lock() {
            if let Some(ref hosts) = *guard {
                return hosts.clone();
            }
        }
        if self.bind_ip.is_loopback() {
            return DetectedHosts {
                primary_host: self.bind_ip.to_string(),
                fallback_hosts: Vec::new(),
            };
        }
        detect_local_hosts()
    }

    /// Returns the live status (including freshly detected LAN/Tailscale QR pairing payload when
    /// running, and Paired Devices list with `last_synced_at` & `paired_at`).
    pub fn status(&self, active_vault_root: Option<&Path>) -> Result<LocalSyncStatus, String> {
        let state = match active_vault_root {
            Some(root) => match Vault::open(root) {
                Ok(vault) => {
                    let vault_id = vault
                        .sync_meta()
                        .map_err(|e| format!("Failed to read sync_meta: {e}"))?
                        .vault_id;
                    let peers = vault
                        .list_sync_peers()
                        .map_err(|e| format!("Failed to list sync_peers: {e}"))?;
                    Some((vault_id, peers))
                }
                Err(_) => None,
            },
            None => None,
        };
        let borrowed = state.as_ref().map(|(vid, peers)| (vid.as_str(), peers.as_slice()));
        self.status_with_vault_state(borrowed)
    }

    /// Fast-path status query that reuses an already-open `Vault`'s `(vault_id, sync_peers)`
    /// without opening a second SQLite connection.
    pub fn status_with_vault_state(
        &self,
        vault_state: Option<(&str, &[cubby_core::vault::SyncPeer])>,
    ) -> Result<LocalSyncStatus, String> {
        let paired_devices = self.list_paired_devices_with_vault_state(vault_state)?;
        let guard = self
            .running
            .lock()
            .map_err(|_| "SyncServerManager lock poisoned".to_string())?;

        if let Some(ref srv) = *guard {
            let hosts = apply_preferred_host(
                self.resolve_current_hosts(),
                srv.preferred_host.as_deref(),
            );
            let active_code = srv.auth.current_or_generate_pairing_code()?;
            let qr = QrPairingPayload {
                version: QR_PAIRING_SCHEMA_VERSION,
                host: hosts.primary_host.clone(),
                port: srv.bound_addr.port(),
                vault_id: srv.vault_id.clone(),
                cert_fingerprint: srv.cert_fingerprint.clone(),
                pairing_code: active_code.code,
                fallback_hosts: hosts.fallback_hosts.clone(),
                expires_at: active_code.expires_at.to_rfc3339(),
            };
            return Ok(LocalSyncStatus {
                enabled: true,
                running: true,
                vault_id: Some(srv.vault_id.clone()),
                host: Some(hosts.primary_host),
                fallback_hosts: hosts.fallback_hosts,
                port: Some(srv.bound_addr.port()),
                cert_fingerprint: Some(srv.cert_fingerprint.clone()),
                qr_payload: Some(qr),
                paired_devices,
            });
        }

        let (vault_id, enabled) = match vault_state {
            Some((vid, _)) => {
                let enabled = load_vault_sync_settings(&self.config_dir, vid)
                    .map(|s| s.enabled)
                    .unwrap_or(false);
                (Some(vid.to_string()), enabled)
            }
            None => (None, false),
        };

        Ok(LocalSyncStatus {
            enabled,
            running: false,
            vault_id,
            host: None,
            fallback_hosts: Vec::new(),
            port: None,
            cert_fingerprint: None,
            qr_payload: None,
            paired_devices,
        })
    }

    /// Generates a brand-new single-use 5-minute pairing code and returns the refreshed QR payload
    /// with freshly detected LAN/Tailscale host addresses.
    pub fn regenerate_pairing_code(&self) -> Result<QrPairingPayload, String> {
        self.regenerate_pairing_code_with_host(None)
    }

    /// Generates a brand-new single-use 5-minute pairing code and returns the refreshed QR payload,
    /// optionally promoting `preferred_host` (e.g. a detected Tailscale IP on restricted school
    /// Wi-Fi) to the primary `host` field.
    pub fn regenerate_pairing_code_with_host(
        &self,
        preferred_host: Option<&str>,
    ) -> Result<QrPairingPayload, String> {
        let mut guard = self
            .running
            .lock()
            .map_err(|_| "SyncServerManager lock poisoned".to_string())?;
        let srv = guard
            .as_mut()
            .ok_or_else(|| "Local sync server is not running".to_string())?;
        let detected = self.resolve_current_hosts();
        if let Some(raw_host) = preferred_host {
            let trimmed = raw_host.trim();
            if !trimmed.is_empty() {
                srv.preferred_host = Some(trimmed.to_string());
            }
        }
        let hosts = apply_preferred_host(detected, srv.preferred_host.as_deref());
        let fresh = srv.auth.regenerate_pairing_code()?;
        Ok(QrPairingPayload {
            version: QR_PAIRING_SCHEMA_VERSION,
            host: hosts.primary_host,
            port: srv.bound_addr.port(),
            vault_id: srv.vault_id.clone(),
            cert_fingerprint: srv.cert_fingerprint.clone(),
            pairing_code: fresh.code,
            fallback_hosts: hosts.fallback_hosts,
            expires_at: fresh.expires_at.to_rfc3339(),
        })
    }

    /// Lists all active (non-revoked) Paired Devices for the active Vault, joining
    /// `credentials.json` authorization state with `vault.db` `sync_peers` cursors & `last_synced_at`.
    pub fn list_paired_devices(
        &self,
        active_vault_root: Option<&Path>,
    ) -> Result<Vec<PairedDeviceInfo>, String> {
        let Some(root) = active_vault_root else {
            return Ok(Vec::new());
        };
        let vault = Vault::open(root).map_err(|e| format!("Failed to open Vault: {e}"))?;
        let vault_id = vault
            .sync_meta()
            .map_err(|e| format!("Failed to read sync_meta: {e}"))?
            .vault_id;
        let peers = vault
            .list_sync_peers()
            .map_err(|e| format!("Failed to list sync_peers: {e}"))?;
        self.list_paired_devices_with_vault_state(Some((&vault_id, &peers)))
    }

    pub fn list_paired_devices_with_vault_state(
        &self,
        vault_state: Option<(&str, &[cubby_core::vault::SyncPeer])>,
    ) -> Result<Vec<PairedDeviceInfo>, String> {
        let Some((vault_id, peers)) = vault_state else {
            return Ok(Vec::new());
        };
        let peers_by_id: HashMap<&str, &cubby_core::vault::SyncPeer> = peers
            .iter()
            .map(|p| (p.peer_device_id.as_str(), p))
            .collect();

        let authorized = {
            let guard = self
                .running
                .lock()
                .map_err(|_| "SyncServerManager lock poisoned".to_string())?;
            if let Some(ref srv) = *guard {
                if srv.vault_id == vault_id {
                    srv.auth.list_authorized_devices()?
                } else {
                    SyncAuthStore::load(&self.config_dir, vault_id, self.pairing_ttl)?
                        .list_authorized_devices()?
                }
            } else {
                SyncAuthStore::load(&self.config_dir, vault_id, self.pairing_ttl)?
                    .list_authorized_devices()?
            }
        };

        let mut list: Vec<PairedDeviceInfo> = authorized
            .into_iter()
            .map(|cred| {
                if let Some(peer) = peers_by_id.get(cred.device_id.as_str()) {
                    PairedDeviceInfo {
                        device_id: cred.device_id,
                        device_name: peer.peer_name.clone(),
                        last_synced_at: peer.last_synced_at.clone(),
                        paired_at: cred.paired_at,
                        last_pulled_seq: peer.last_pulled_seq,
                        last_pushed_seq: peer.last_pushed_seq,
                    }
                } else {
                    PairedDeviceInfo {
                        device_id: cred.device_id,
                        device_name: cred.device_name,
                        last_synced_at: None,
                        paired_at: cred.paired_at,
                        last_pulled_seq: 0,
                        last_pushed_seq: 0,
                    }
                }
            })
            .collect();
        list.sort_by(|a, b| a.paired_at.cmp(&b.paired_at).then_with(|| a.device_id.cmp(&b.device_id)));
        Ok(list)
    }

    /// Immediately revokes `device_id`: deletes its Bearer token hash from `credentials.json`
    /// (so in-flight/future requests fail immediately with `401 Unauthorized`) and removes its
    /// peer row from `vault.db` `sync_peers`.
    pub fn revoke_paired_device(
        &self,
        active_vault_root: Option<&Path>,
        device_id: &str,
    ) -> Result<bool, String> {
        let root = active_vault_root
            .ok_or_else(|| "No active Vault is currently open".to_string())?;
        let mut vault = Vault::open(root).map_err(|e| format!("Failed to open Vault: {e}"))?;
        let vault_id = vault
            .sync_meta()
            .map_err(|e| format!("Failed to read sync_meta: {e}"))?
            .vault_id;

        let revoked_cred = {
            let guard = self
                .running
                .lock()
                .map_err(|_| "SyncServerManager lock poisoned".to_string())?;
            if let Some(ref srv) = *guard {
                if srv.vault_id == vault_id {
                    srv.auth.revoke_device(device_id)?
                } else {
                    SyncAuthStore::load(&self.config_dir, &vault_id, self.pairing_ttl)?
                        .revoke_device(device_id)?
                }
            } else {
                SyncAuthStore::load(&self.config_dir, &vault_id, self.pairing_ttl)?
                    .revoke_device(device_id)?
            }
        };

        let removed_peer = vault
            .remove_sync_peer(device_id)
            .map_err(|e| format!("Failed to remove sync peer from vault.db: {e}"))?;

        Ok(revoked_cred || removed_peer)
    }

    /// Returns the currently bound local socket address if the server is running.
    pub fn bound_addr(&self) -> Option<SocketAddr> {
        self.running
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.bound_addr))
    }

    /// Test-bridge helper that exercises the real `SyncAuthStore` single-use pairing code flow
    /// and `Vault::upsert_sync_peer` without needing an external HTTPS client in Vitest.
    #[cfg(any(test, feature = "test-bridge"))]
    pub fn pair_device_for_test(
        &self,
        active_vault_root: &Path,
        device_id: &str,
        device_name: &str,
        mark_synced: bool,
    ) -> Result<PairedDeviceInfo, String> {
        let mut vault =
            Vault::open(active_vault_root).map_err(|e| format!("Failed to open Vault: {e}"))?;
        let vault_id = vault
            .sync_meta()
            .map_err(|e| format!("Failed to read sync_meta: {e}"))?
            .vault_id;

        let stored = {
            let guard = self
                .running
                .lock()
                .map_err(|_| "SyncServerManager lock poisoned".to_string())?;
            if let Some(ref srv) = *guard {
                if srv.vault_id == vault_id {
                    let active = srv.auth.current_or_generate_pairing_code()?;
                    let (_, stored) = srv
                        .auth
                        .consume_pairing_code_and_issue_token(&active.code, device_id, device_name)?
                        .ok_or_else(|| "Pairing code rejected".to_string())?;
                    stored
                } else {
                    let auth = SyncAuthStore::load(&self.config_dir, &vault_id, self.pairing_ttl)?;
                    let active = auth.current_or_generate_pairing_code()?;
                    let (_, stored) = auth
                        .consume_pairing_code_and_issue_token(&active.code, device_id, device_name)?
                        .ok_or_else(|| "Pairing code rejected".to_string())?;
                    stored
                }
            } else {
                let auth = SyncAuthStore::load(&self.config_dir, &vault_id, self.pairing_ttl)?;
                let active = auth.current_or_generate_pairing_code()?;
                let (_, stored) = auth
                    .consume_pairing_code_and_issue_token(&active.code, device_id, device_name)?
                    .ok_or_else(|| "Pairing code rejected".to_string())?;
                stored
            }
        };

        let mut peer = vault
            .upsert_sync_peer(&stored.device_id, &stored.device_name)
            .map_err(|e| format!("Failed to upsert sync peer: {e}"))?;
        if mark_synced {
            peer = vault
                .update_sync_peer_cursors(&stored.device_id, Some(1), Some(1))
                .map_err(|e| format!("Failed to update sync peer cursors: {e}"))?;
        }

        Ok(PairedDeviceInfo {
            device_id: stored.device_id,
            device_name: peer.peer_name,
            last_synced_at: peer.last_synced_at,
            paired_at: stored.paired_at,
            last_pulled_seq: peer.last_pulled_seq,
            last_pushed_seq: peer.last_pushed_seq,
        })
    }

    fn start_listener_for_vault_locked(&self, vault_root: &Path, vault_id: &str) -> Result<(), String> {
        // If already running for this exact Vault, keep the live listener intact.
        {
            let guard = self
                .running
                .lock()
                .map_err(|_| "SyncServerManager lock poisoned".to_string())?;
            if let Some(ref srv) = *guard {
                if srv.vault_root == vault_root && srv.vault_id == vault_id {
                    return Ok(());
                }
            }
        }

        self.stop_listener_locked()?;

        let identity = load_or_create_vault_tls_identity(&self.config_dir, vault_id)?;
        let server_config = build_server_config(&identity)?;
        let auth = Arc::new(SyncAuthStore::load(
            &self.config_dir,
            vault_id,
            self.pairing_ttl,
        )?);
        let device_name = local_device_name();

        let state = SyncServerState {
            vault_root: vault_root.to_path_buf(),
            vault_id: vault_id.to_string(),
            config_dir: self.config_dir.clone(),
            face_cache_path: self.face_cache_path.clone(),
            device_name: device_name.clone(),
            cert_fingerprint: identity.cert_fingerprint.clone(),
            auth: Arc::clone(&auth),
            trash: Arc::clone(&self.trash),
            print_provider: Arc::clone(&self.print_provider),
            max_blob_upload_bytes: self.max_blob_upload_bytes,
            on_asset_blob_installed: self.on_asset_blob_installed.clone(),
        };
        let router = build_sync_router(state);

        let bind_addr = SocketAddr::new(self.bind_ip, 0);
        let std_listener = std::net::TcpListener::bind(bind_addr)
            .map_err(|e| format!("Failed to bind local sync listener on {bind_addr}: {e}"))?;
        std_listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to set sync listener nonblocking: {e}"))?;
        let bound_addr = std_listener
            .local_addr()
            .map_err(|e| format!("Failed to inspect bound sync port: {e}"))?;

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let tls_acceptor = TlsAcceptor::from(server_config);

        let worker = thread::Builder::new()
            .name(format!("cubby-sync-{}", &vault_id[..vault_id.len().min(8)]))
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        eprintln!("Failed to start sync server Tokio runtime: {err}");
                        return;
                    }
                };

                rt.block_on(async move {
                    let listener = match TcpListener::from_std(std_listener) {
                        Ok(l) => l,
                        Err(err) => {
                            eprintln!("Failed to wrap TcpListener in Tokio: {err}");
                            return;
                        }
                    };

                    loop {
                        tokio::select! {
                            biased;
                            _ = shutdown_rx.changed() => {
                                if *shutdown_rx.borrow() {
                                    break;
                                }
                            }
                            accepted = listener.accept() => {
                                let (tcp_stream, _peer_addr) = match accepted {
                                    Ok(pair) => pair,
                                    Err(err) => {
                                        eprintln!("Sync server accept error: {err}");
                                        continue;
                                    }
                                };
                                let acceptor = tls_acceptor.clone();
                                let app = router.clone();
                                let mut conn_shutdown = shutdown_rx.clone();
                                tokio::spawn(async move {
                                    let tls_stream = tokio::select! {
                                        biased;
                                        _ = conn_shutdown.changed() => {
                                            return;
                                        }
                                        res = tokio::time::timeout(
                                            TLS_HANDSHAKE_TIMEOUT,
                                            acceptor.accept(tcp_stream),
                                        ) => match res {
                                            Ok(Ok(s)) => s,
                                            _ => return,
                                        }
                                    };
                                    let io = TokioIo::new(tls_stream);
                                    let service = TowerToHyperService::new(app);
                                    let builder = HyperAutoBuilder::new(TokioExecutor::new());
                                    let conn = builder.serve_connection_with_upgrades(io, service);
                                    tokio::pin!(conn);
                                    tokio::select! {
                                        _ = conn.as_mut() => {}
                                        _ = conn_shutdown.changed() => {
                                            if *conn_shutdown.borrow() {
                                                conn.as_mut().graceful_shutdown();
                                                let _ = tokio::time::timeout(
                                                    StdDuration::from_secs(1),
                                                    conn,
                                                ).await;
                                            }
                                        }
                                    }
                                });
                            }
                        }
                    }
                });

                // Bound shutdown so slow blocking tasks can never wedge `worker.join()`.
                rt.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
            })
            .map_err(|e| format!("Failed to spawn sync server thread: {e}"))?;

        let ad = ServiceAdvertisement::for_cubby(
            bound_addr.port(),
            vault_id.to_string(),
            device_name,
            identity.cert_fingerprint.clone(),
        );
        if let Err(err) = self.discovery.start(&ad) {
            let _ = shutdown_tx.send(true);
            let _ = worker.join();
            return Err(err);
        }

        let running = RunningServer {
            vault_root: vault_root.to_path_buf(),
            vault_id: vault_id.to_string(),
            bound_addr,
            cert_fingerprint: identity.cert_fingerprint,
            auth,
            preferred_host: None,
            shutdown_tx,
            worker: Some(worker),
        };
        let mut guard = self
            .running
            .lock()
            .map_err(|_| "SyncServerManager lock poisoned".to_string())?;
        *guard = Some(running);
        Ok(())
    }
}

impl Drop for SyncServerManager {
    fn drop(&mut self) {
        let _ = self.stop_listener();
    }
}

fn apply_preferred_host(detected: DetectedHosts, preferred: Option<&str>) -> DetectedHosts {
    let Some(preferred) = preferred.map(str::trim).filter(|s| !s.is_empty()) else {
        return detected;
    };
    let mut all = Vec::with_capacity(1 + detected.fallback_hosts.len());
    all.push(detected.primary_host);
    all.extend(detected.fallback_hosts);

    if let Some(pos) = all.iter().position(|h| h == preferred) {
        let chosen = all.remove(pos);
        DetectedHosts {
            primary_host: chosen,
            fallback_hosts: all,
        }
    } else {
        let primary = all.remove(0);
        DetectedHosts {
            primary_host: primary,
            fallback_hosts: all,
        }
    }
}

fn read_vault_id(vault_root: &Path) -> Result<String, String> {
    let vault = Vault::open(vault_root).map_err(|e| format!("Failed to open Vault: {e}"))?;
    let meta = vault
        .sync_meta()
        .map_err(|e| format!("Failed to read sync_meta: {e}"))?;
    Ok(meta.vault_id)
}

fn fs_canonical_or_buf(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
