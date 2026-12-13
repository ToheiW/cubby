# 04: Embed MacBook local sync HTTPS server with pinned TLS, QR pairing, and Bonjour advertisement

**What to build:** Embed the lightweight pinned-TLS local HTTPS sync server (Axum + `rustls`) inside MacBook **Cubby** (`src-tauri`) with Bonjour (`_cubby-sync._tcp.local.`) advertisement, single-use QR pairing, 256-bit **Paired Device** Bearer authentication, streaming SHA-256 blob transfer, and automatic desktop UI refresh via `VaultDbWatcher` (`ADR-0005`, `ADR-0015`).

**Blocked by:** 03

**Status:** resolved

- [x] Dedicated MacBook sync server submodule binds an Axum + `rustls` HTTPS listener to an ephemeral LAN port when local sync is enabled and shuts down cleanly when disabled or when switching **Vaults**.
- [x] Server generates and persists a per-**Vault** self-signed TLS certificate, SHA-256 leaf/SPKI fingerprint, and **Paired Device** Bearer token hashes in MacBook app config (strictly outside the **Vault** folder and never inside `vault.db`/`sync_peers`) so `GET /sync/bootstrap` never leaks credentials.
- [x] Server advertises `_cubby-sync._tcp.local.` via Bonjour/mDNS behind a thin `LanDiscoveryAdapter` seam with non-sensitive TXT metadata (`vaultId`, `deviceName`, `certFp`).
- [x] Single-use 5-minute QR pairing payload generation encodes `{ host, port, vaultId, certFingerprint, pairingCode }`, supporting both the MacBook's current LAN IP and private Tailscale IP fallback for restricted school Wi-Fi networks where mDNS multicast is blocked.
- [x] Sync HTTP API enforces paired 256-bit Bearer token auth on all non-pairing endpoints and implements:
  - `POST /sync/pair`: validates single-use 5-minute pairing code, registers the **Paired Device** metadata in `sync_peers`, persists the hashed 256-bit Bearer token in MacBook app config outside `vault.db`, and returns the Bearer token to the newly paired device.
  - `POST /sync/handshake`: verifies `vault_id`, exchanges per-device sequence cursors, and returns whether initial bootstrap is required.
  - `GET /sync/bootstrap`: streams a consistent `VACUUM INTO` snapshot and SHA-256 blob manifest.
  - `POST /sync/ops` & `GET /sync/ops?since=<seq>`: batched HLC op push/pull; incoming applied writes bump `PRAGMA data_version`, automatically firing `VaultDbWatcher` → `GetVaultSnapshot` so MacBook **Cubby** refreshes live without restart.
  - `HEAD/PUT/GET /sync/blobs/:sha256`: streaming SHA-256-verified **Asset** and **Inbox** blob transfer rejecting tampered or mismatched digests.
- [x] **Paired Device** management supports listing paired devices (with `last_synced_at` and `paired_at`) and revoking a device so its Bearer token is rejected immediately.
- [x] Loopback integration tests spin up the real `sync_server` on `127.0.0.1:0` with a real self-signed TLS certificate (stubbing only `LanDiscoveryAdapter`) and verify single-use QR pairing validation and expiry, certificate fingerprint verification and mismatch rejection, **Paired Device** token revocation, full initial bootstrap (confirming no Bearer tokens or hashes are present in the bootstrap snapshot), incremental op push/pull, SHA-256 blob streaming and tamper rejection, mid-transfer EOF/disconnect recovery, and `PRAGMA data_version` bump triggering `VaultDbWatcher`.
