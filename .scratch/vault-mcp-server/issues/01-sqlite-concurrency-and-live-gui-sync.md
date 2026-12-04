# 01: SQLite multi-process concurrency & live background GUI refresh in Cubby

**What to build:** Enable safe concurrent access to `vault.db` between **Cubby** and external processes (such as `lesson-vault-mcp`) and automatically refresh **Cubby**'s UI snapshot in real time whenever an external process modifies the active **Vault** — even while **Cubby** does not have window focus — without causing self-write refresh loops during normal in-app editing.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] **Vault** SQLite connections configure `PRAGMA busy_timeout` (e.g., 5000ms) alongside WAL mode and foreign keys so concurrent write transactions from two independent `Vault` handles against the same `vault.db` succeed without `SQLITE_BUSY` errors.
- [ ] **Cubby** watches the active **Vault**'s `vault.db` / `vault.db-wal` for external writes using a debounced watcher (mirroring `InboxWatcher`'s generation-guarded lifecycle and clean teardown on retarget or **Vault** switch).
- [ ] Debounced filesystem events on `vault.db` / `vault.db-wal` check SQLite `PRAGMA data_version` on **Cubby**'s active connection and emit a `vault-changed` event to the frontend only when `data_version` has advanced (confirming an external write rather than **Cubby**'s own write).
- [ ] Switching **Vaults** or returning to the Vault Picker retargets or stops the external DB watcher cleanly so stale events from a previously opened **Vault** never leak.
- [ ] `DesktopShellAdapter` exposes `onVaultChanged(handler)` (wired to the `vault-changed` Tauri event in production and controllable in `MockDesktopShellAdapter`), and the frontend **Vault** store refreshes via `GetVaultSnapshot` (`ADR-0005`) whenever an external change arrives while a **Vault** is ready.
- [ ] Automated tests verify: (a) parallel writes across two real `Vault` handles in `TempDir` succeed cleanly under `busy_timeout`, (b) `VaultDbWatcher` fires once on debounced external connection commits, ignores **Cubby**'s own writes, and stops cleanly on retarget/drop, and (c) full-stack frontend tests backed by the real Rust `Vault` stdio bridge (`ADR-0004`) live-update the UI on `onVaultChanged` without window focus.
