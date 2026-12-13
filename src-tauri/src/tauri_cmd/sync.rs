use tauri::{AppHandle, Manager};

use crate::session::VaultSession;
use crate::sync_server::SyncServerManager;
use crate::vault::{LocalSyncStatus, PairedDeviceInfo, QrPairingPayload};

use super::run_vault_blocking;

pub fn get_local_sync_status_for_session(
    session: &VaultSession,
    sync_server: &SyncServerManager,
) -> Result<LocalSyncStatus, String> {
    let state = session
        .active_vault_sync_state()
        .map_err(|e| e.to_string())?;
    let borrowed = state
        .as_ref()
        .map(|(_, vid, peers)| (vid.as_str(), peers.as_slice()));
    sync_server.status_with_vault_state(borrowed)
}

pub fn set_local_sync_enabled_for_session(
    session: &VaultSession,
    sync_server: &SyncServerManager,
    enabled: bool,
) -> Result<LocalSyncStatus, String> {
    let active_root = session.active_vault_root().map_err(|e| e.to_string())?;
    if enabled {
        let root = active_root.ok_or_else(|| "No active Vault is currently open".to_string())?;
        sync_server.enable_for_vault(&root)
    } else {
        sync_server.disable_for_vault(active_root.as_deref())
    }
}

pub fn regenerate_sync_pairing_code_for_session(
    sync_server: &SyncServerManager,
    preferred_host: Option<&str>,
) -> Result<QrPairingPayload, String> {
    sync_server.regenerate_pairing_code_with_host(preferred_host)
}

pub fn list_paired_devices_for_session(
    session: &VaultSession,
    sync_server: &SyncServerManager,
) -> Result<Vec<PairedDeviceInfo>, String> {
    let state = session
        .active_vault_sync_state()
        .map_err(|e| e.to_string())?;
    let borrowed = state
        .as_ref()
        .map(|(_, vid, peers)| (vid.as_str(), peers.as_slice()));
    sync_server.list_paired_devices_with_vault_state(borrowed)
}

pub fn revoke_paired_device_for_session(
    session: &VaultSession,
    sync_server: &SyncServerManager,
    device_id: &str,
) -> Result<bool, String> {
    let active_root = session.active_vault_root().map_err(|e| e.to_string())?;
    sync_server.revoke_paired_device(active_root.as_deref(), device_id)
}

#[tauri::command]
#[specta::specta]
pub async fn get_local_sync_status(app: AppHandle) -> Result<LocalSyncStatus, String> {
    run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let sync_server = app.state::<SyncServerManager>();
        get_local_sync_status_for_session(&session, &sync_server)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn set_local_sync_enabled(
    app: AppHandle,
    enabled: bool,
) -> Result<LocalSyncStatus, String> {
    run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let sync_server = app.state::<SyncServerManager>();
        set_local_sync_enabled_for_session(&session, &sync_server, enabled)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn regenerate_sync_pairing_code(
    app: AppHandle,
    preferred_host: Option<String>,
) -> Result<QrPairingPayload, String> {
    run_vault_blocking(move || {
        let sync_server = app.state::<SyncServerManager>();
        regenerate_sync_pairing_code_for_session(&sync_server, preferred_host.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_paired_devices(app: AppHandle) -> Result<Vec<PairedDeviceInfo>, String> {
    run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let sync_server = app.state::<SyncServerManager>();
        list_paired_devices_for_session(&session, &sync_server)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn revoke_paired_device(app: AppHandle, device_id: String) -> Result<bool, String> {
    run_vault_blocking(move || {
        let session = app.state::<VaultSession>();
        let sync_server = app.state::<SyncServerManager>();
        revoke_paired_device_for_session(&session, &sync_server, &device_id)
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::Arc;

    use chrono::Duration;
    use tempfile::TempDir;

    use crate::session::{VaultRequest, VaultSession, VaultSessionCmd};
    use crate::sync_server::discovery::NoopDiscoveryAdapter;
    use crate::sync_server::network::DetectedHosts;
    use crate::sync_server::SyncServerManager;
    use crate::vault::trash::FakeTrashAdapter;

    use super::*;

    #[test]
    fn sync_commands_toggle_listener_switch_preferred_host_and_regenerate_code() {
        let dir = TempDir::new().expect("temp dir");
        let config_dir = dir.path().join("config");
        let exports_dir = dir.path().join("exports");
        let trash = Arc::new(FakeTrashAdapter::new());

        let session = VaultSession::new(config_dir.clone(), exports_dir, Arc::clone(&trash) as _);
        let sync_server = SyncServerManager::with_options(
            config_dir,
            Arc::clone(&trash) as _,
            Arc::new(NoopDiscoveryAdapter),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            Duration::seconds(300),
        )
        .with_hosts_override(DetectedHosts {
            primary_host: "192.168.1.42".to_string(),
            fallback_hosts: vec!["100.64.12.8".to_string()],
        });

        let vault_path = dir.path().join("SyncCmdVault");
        session
            .execute(VaultRequest::Session(VaultSessionCmd::CreateVault {
                path: vault_path.to_string_lossy().into_owned(),
            }))
            .expect("create vault");

        let initial = get_local_sync_status_for_session(&session, &sync_server).expect("status");
        assert!(!initial.enabled);
        assert!(!initial.running);
        assert!(initial.qr_payload.is_none());

        let enabled =
            set_local_sync_enabled_for_session(&session, &sync_server, true).expect("enable");
        assert!(enabled.enabled);
        assert!(enabled.running);
        let qr1 = enabled.qr_payload.expect("qr payload");
        assert_eq!(qr1.host, "192.168.1.42");
        assert_eq!(qr1.fallback_hosts, vec!["100.64.12.8".to_string()]);

        // Switch preferred host to Tailscale IP and regenerate single-use pairing code
        let qr2 = regenerate_sync_pairing_code_for_session(&sync_server, Some("100.64.12.8"))
            .expect("regenerate with Tailscale host");
        assert_eq!(qr2.host, "100.64.12.8");
        assert_eq!(qr2.fallback_hosts, vec!["192.168.1.42".to_string()]);
        assert_ne!(qr2.pairing_code, qr1.pairing_code);

        // Subsequent status preserves the chosen host while running
        let after_switch =
            get_local_sync_status_for_session(&session, &sync_server).expect("status after switch");
        assert_eq!(after_switch.host.as_deref(), Some("100.64.12.8"));

        let disabled =
            set_local_sync_enabled_for_session(&session, &sync_server, false).expect("disable");
        assert!(!disabled.enabled);
        assert!(!disabled.running);
        assert!(disabled.qr_payload.is_none());
    }
}
