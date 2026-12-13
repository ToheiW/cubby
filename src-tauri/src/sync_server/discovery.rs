//! Thin `LanDiscoveryAdapter` seam and real macOS Bonjour advertiser (`_cubby-sync._tcp.local.`)
//! carrying only non-sensitive TXT metadata (`vaultId`, `deviceName`, `certFp`).

use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use cubby_core::vault::BONJOUR_SERVICE_TYPE;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceAdvertisement {
    pub service_type: String,
    pub instance_name: String,
    pub port: u16,
    pub vault_id: String,
    pub device_name: String,
    pub cert_fingerprint: String,
}

impl ServiceAdvertisement {
    pub fn for_cubby(
        port: u16,
        vault_id: String,
        device_name: String,
        cert_fingerprint: String,
    ) -> Self {
        let short_id = vault_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect::<String>();
        let clean_device_name = truncate_utf8_bytes(
            &device_name
                .chars()
                .filter(|c| !c.is_control())
                .collect::<String>(),
            63,
        );
        let instance_name = format!("Cubby-{short_id}");
        Self {
            service_type: BONJOUR_SERVICE_TYPE.to_string(),
            instance_name,
            port,
            vault_id,
            device_name: if clean_device_name.is_empty() {
                "MacBook".to_string()
            } else {
                clean_device_name
            },
            cert_fingerprint,
        }
    }
}

/// Thin OS discovery seam stubbed only in loopback tests (`ADR-0004`).
pub trait LanDiscoveryAdapter: Send + Sync {
    fn start(&self, ad: &ServiceAdvertisement) -> Result<(), String>;
    fn stop(&self);
}

/// No-op discovery adapter for non-macOS targets or environments without Bonjour.
#[derive(Default)]
pub struct NoopDiscoveryAdapter;

impl LanDiscoveryAdapter for NoopDiscoveryAdapter {
    fn start(&self, _ad: &ServiceAdvertisement) -> Result<(), String> {
        Ok(())
    }

    fn stop(&self) {}
}

/// Real macOS Bonjour advertiser backed by `/usr/bin/dns-sd -R`, advertising
/// `_cubby-sync._tcp.local.` with TXT records `vaultId`, `deviceName`, and `certFp`.
/// Always terminates and reaps the child process cleanly on `stop()` and `Drop`.
#[derive(Default)]
pub struct BonjourDiscoveryAdapter {
    child: Mutex<Option<Child>>,
}

impl BonjourDiscoveryAdapter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl LanDiscoveryAdapter for BonjourDiscoveryAdapter {
    fn start(&self, ad: &ServiceAdvertisement) -> Result<(), String> {
        let mut guard = self
            .child
            .lock()
            .map_err(|_| "Bonjour discovery lock poisoned".to_string())?;
        if let Some(mut prev) = guard.take() {
            let _ = prev.kill();
            let _ = prev.wait();
        }

        #[cfg(target_os = "macos")]
        {
            let txt_vault = format!("vaultId={}", ad.vault_id);
            let txt_device = format!("deviceName={}", ad.device_name);
            let txt_fp = format!("certFp={}", ad.cert_fingerprint);

            let child = Command::new("/usr/bin/dns-sd")
                .args([
                    "-R",
                    &ad.instance_name,
                    &ad.service_type,
                    "local",
                    &ad.port.to_string(),
                    &txt_vault,
                    &txt_device,
                    &txt_fp,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Failed to start Bonjour dns-sd advertisement: {e}"))?;

            *guard = Some(child);
            Ok(())
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _ = ad;
            Ok(())
        }
    }

    fn stop(&self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

/// Truncates `s` to at most `max_bytes` UTF-8 bytes on a valid char boundary (keeps RFC 6763
/// Bonjour TXT records strictly within the 255-byte limit even for 4-byte emoji/CJK names).
fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

impl Drop for BonjourDiscoveryAdapter {
    fn drop(&mut self) {
        self.stop();
    }
}
