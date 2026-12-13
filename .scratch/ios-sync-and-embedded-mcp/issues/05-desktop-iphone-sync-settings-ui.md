# 05: Build MacBook desktop iPhone Sync settings modal and IPC contract

**What to build:** Expose the MacBook local sync lifecycle, live QR pairing/connect payload, and **Paired Devices** management over typed `tauri-specta` IPC and the thin Rust stdio session bridge, and build the desktop **iPhone Sync** settings modal in MacBook **Cubby** so teachers can enable local sync, scan a QR code from their iPhone (at home or over direct LAN/Tailscale IP on school Wi-Fi), inspect last-synced timestamps, and revoke **Paired Devices**.

**Blocked by:** 04

**Status:** resolved

- [x] Dedicated Tauri command submodule (`src-tauri/src/tauri_cmd/`), `tauri-specta` bindings, thin Rust stdio session bridge, and TypeScript `VaultClient` expose local sync settings operations end-to-end (enable/disable local sync, get sync status and live QR payload with LAN/Tailscale host info, regenerate single-use pairing code, list **Paired Devices**, and revoke a **Paired Device**).
- [x] MacBook **Cubby** provides an **iPhone Sync** settings modal containing:
  - A Local Sync enable/disable toggle reflecting live listener state.
  - A live **Pair / Connect QR Code** encoding `{ host, port, vaultId, certFingerprint, pairingCode }` usable for both first-time pairing and school Wi-Fi direct-IP/Tailscale fallback, with a control to refresh expired pairing codes.
  - A **Paired Devices** list showing each device's name, last-synced timestamp, and a one-click **Revoke** action.
- [x] Incoming sync writes applied while MacBook **Cubby** is open trigger `VaultDbWatcher` → `GetVaultSnapshot` and live-update open **Lessons**, **Assets**, **Timetable**, **Prep Checklist**, **Calendar Events**, **Todos**, and **Inbox** views without restarting the app.
- [x] `typescript_bindings_are_up_to_date` passes, and Rust-backed Vitest integration tests (`vault_test_bridge` + `MockDesktopShellAdapter`, zero TypeScript **Vault** fakes) verify toggling local sync, displaying/refreshing the QR payload, listing and revoking **Paired Devices**, and live snapshot refresh.
