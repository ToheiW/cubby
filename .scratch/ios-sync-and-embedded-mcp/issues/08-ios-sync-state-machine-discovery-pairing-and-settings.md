# 08: Build iOS Sync state machine, Bonjour discovery, QR pairing, background lifecycle, and Settings

**What to build:** Deliver the complete iPhone pairing, local network discovery, and zero-cloud bidirectional sync experience in `CubbyApp` (`ADR-0015`, `ADR-0016`). After this ticket lands, teachers can scan MacBook **Cubby**'s QR code to pair (or reconnect over direct LAN/Tailscale IP on restricted school Wi-Fi), see the persistent top-bar **Sync** pill light up **Emerald** with an unsynced local edit count badge whenever MacBook **Cubby** is nearby, trigger 1-tap bidirectional sync with determinate progress (`X / Y files`), manage auto-sync and **Vault** unpairing in Settings, and survive iOS background suspension cleanly.

**Blocked by:** 07

**Status:** resolved

- [x] `@Observable` `SyncStore` on `@MainActor` models sync lifecycle as an explicit Swift `enum` state machine (`idle`, `browsing`, `connecting`, `syncing(progress)`, `failed`) using value types (`struct`/`enum`) and `let`, with zero `ObservableObject`/`@Published` or ad-hoc `@unchecked Sendable`.
- [x] `CubbyApp`'s `Info.plist` declares `NSLocalNetworkUsageDescription` and `NSBonjourServices` (`_cubby-sync._tcp`); ATS is never globally disabled.
- [x] Live `PeerDiscoveryPort` adapter starts `NWBrowser` strictly after `didBecomeActive`, enforces a 4–5 s `.waiting` timeout surfacing a clear Local Network permission / school Wi-Fi live QR recovery hint, resolves `NWEndpoint.service` → `(ip, port)` in Swift, and passes the resolved endpoint plus the Keychain-pinned TLS fingerprint to Rust `PeerSyncClient`.
- [x] Active sync and initial bootstrap transfers are wrapped in `UIApplication.beginBackgroundTask` and cancel cleanly via the Rust Tokio cancellation token inside `expirationHandler`.
- [x] Persistent top-bar **Sync** pill lights up **Emerald** with a live dot and a subtle badge showing pending unsynced local iPhone edits when MacBook **Cubby** is nearby; tapping triggers manual bidirectional sync with determinate inline progress (`X / Y files`), inline completion confirmation, and a soft size warning if untriaged **Inbox** files exceed 250 MB.
- [x] QR pairing / direct-connect scanner flow supports first-time pairing with fast initial **bootstrap** progress and school Wi-Fi live QR reconnect (LAN IP or Tailscale IP fallback) when mDNS multicast is blocked.
- [x] iOS **Settings** sheet exposes:
  - *"Auto-sync when Mac is nearby"* toggle (off by default).
  - Paired MacBook status, school Wi-Fi live QR reconnect entry, and an explicit *"Unpair & Switch Vault"* action (enforcing one paired **Vault** at a time, prompting for confirmation when unsynced local edits exist, clearing Keychain credentials, and resetting local private **Vault** storage so pairing with a new `vault_id` bootstraps cleanly without cross-**Vault** contamination).
  - Gemini API key entry stored via `KeychainStore` (optional, never blocking offline browsing of the app).
- [x] Parallel **Swift Testing** suites against the real `CubbyCore.xcframework` with `PeerDiscoveryPort` and `KeychainStore` stubs verify nearby detection, `.waiting` timeout → permission/QR recovery state, `SyncStore` state-machine transitions, pending unsynced edit badge counts via `CubbyClient`, default-off auto-sync, oversized **Inbox** warning propagation, *"Unpair & Switch Vault"* confirmation and local **Vault** + Keychain reset, and cancellation handling.
