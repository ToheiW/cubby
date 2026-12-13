# Zero-Cloud iPhone Companion, Local Peer Sync & Embedded Gemini MCP — Specification

Status: ready-for-agent

## Problem Statement

Teachers using **Cubby** on macOS can organize reusable **Lessons**, **Assets**, **Asset Groups**, **Timetable Weeks**, **Prep Checklists**, **Calendar Events**, and **Todos** locally—and co-plan with an AI assistant on their laptop via `lesson-vault-mcp`. However, the moment they step away from their MacBook (standing up in the classroom during morning setup, commuting on the bus, or capturing a worksheet from WeChat on their phone), their **Vault** is completely unreachable. Existing cloud-sync workarounds either risk silent SQLite WAL corruption (syncing `vault.db` through iCloud Drive) or require paying for and securing an always-on cloud server and public OAuth endpoints just to let mobile AI tools read and edit teaching materials. Teachers need a zero-cloud, offline-first iPhone companion that holds a complete local **Vault**, syncs cleanly with their MacBook whenever the laptop is open, and lets them plan lessons, generate print-ready materials, and schedule **Timetable Weeks** with **Gemini** directly on their phone—even when their MacBook is closed.

## Solution

Deliver a zero-cloud, local-first iPhone companion (**Cubby iOS**) paired directly with MacBook **Cubby** (`ADR-0015`, `ADR-0016`), built in five incremental phases sharing one cross-platform Rust core:

1. **Cross-Platform Rust Core (`cubby-core`):** Extract the platform-independent **Vault**, `VaultSession`, `McpServer`, and preview/trash traits out of the macOS Tauri desktop shell so macOS desktop and iPhone execute 100% identical domain invariants and MCP tools without duplicating logic in Swift.
2. **Peer-to-Peer HLC Sync Engine (`ADR-0015`):** Add an additive SQLite migration capturing every **Vault** write (including writes from desktop `lesson-vault-mcp`) via triggers into a Hybrid Logical Clock (HLC) op-log paired with SHA-256 content-addressed file blobs and bidirectional **Inbox** manifest reconciliation. Preserve teacher notes on concurrent edits with explicit `--- Sync Conflict ---` blocks, merge **Prep Checklist** completions by union, eliminate offline **Timetable Week** row duplication via deterministic UUIDv5 IDs (`ADR-0009`), and route remotely deleted Mac files through recoverable macOS Trash.
3. **MacBook Local Sync Listener & QR Pairing:** Embed a pinned self-signed TLS local sync server inside MacBook **Cubby** advertised over Bonjour (`_cubby-sync._tcp`) with a live QR-code IP/Tailscale fallback for restricted school Wi-Fi networks, automatic desktop UI refresh via `VaultDbWatcher` (`ADR-0005`), and a desktop **Paired Devices** management modal.
4. **Shared UniFFI Bridge (`cubby-ffi`):** Package `cubby-core` (local **Vault**, peer sync client, and embedded `McpServer` in `McpMode::EmbeddedMobile`) via UniFFI (`>= 0.33.0`) as a three-slice `CubbyCore.xcframework` (`macos-arm64`, `ios-arm64-sim`, `ios-arm64`) supporting fast native Swift Testing against the real Rust core (`ADR-0004`).
5. **Native SwiftUI iOS Companion & Embedded Gemini MCP (`ADR-0016`):** Build a 4-tab iOS HIG SwiftUI app (**Timetable** [Today-first + Mon–Fri strip + **Prep Checklist** sheet], **Gemini**, **Library**, **Calendar**) with a persistent 1-tap ambient **Emerald Sync** pill in the top bar, Light and Dark Mode support, classroom audio playback, native Quick Look, a pure-Swift iOS **Share Extension** staging files into the **Inbox**, and an in-app **Gemini** co-planner calling the local Rust `McpServer` in-process (auto-running non-destructive tools with inline tappable Cubby cards, requiring one-tap confirmation for `destructive_hint` tools, keeping chat logs iPhone-local outside `vault.db`, and providing a native HTML→A4 PDF generator so generated worksheets land as print-ready PDF **Assets**).

## User Stories

### Cross-Platform Core & Desktop Continuity

1. As a teacher using MacBook **Cubby**, I want all existing desktop workflows, local `lesson-vault-mcp` automation, `cubby-print` batch printing, and `tauri-specta` IPC contracts to continue working identically after extracting the shared Rust core, so that building the iPhone companion never regresses my laptop workspace.
2. As a developer maintaining **Cubby**, I want a single pure-Rust core crate that compiles cleanly without Tauri, desktop Trash, or macOS CUPS dependencies, so that desktop macOS and iOS share one authoritative **Vault** and MCP engine.
3. As a teacher running local `lesson-vault-mcp` on my MacBook while **Cubby** is closed, I want those MCP writes to be automatically recorded for sync by SQLite triggers, so that lessons planned with my laptop AI automatically appear on my iPhone on the next sync.

### Pairing, Local Network Discovery & Zero-Cloud Sync

4. As a teacher setting up my iPhone for the first time, I want to open an **iPhone Sync** modal on MacBook **Cubby**, enable local sync, and scan a one-time QR code with my iPhone, so that pairing requires zero cloud accounts, passwords, or manual network setup.
5. As a teacher on a shared school or cafe Wi-Fi network, I want every direct MacBook ↔ iPhone sync connection encrypted with a pinned self-signed TLS certificate and a paired 256-bit device token, so that no other device on the same Wi-Fi can inspect or modify my **Vault**.
6. As a teacher pairing my iPhone with an existing multi-hundred-file **Vault**, I want initial pairing to stream a fast, consistent Vault bootstrap snapshot and content-addressed file blobs with determinate progress (`X / Y files`), so that my iPhone gets a complete offline **Vault** in seconds.
7. As a teacher opening MacBook **Cubby** on home Wi-Fi, I want my iPhone's top-bar **Sync** pill to automatically light up **Emerald** (with a subtle badge showing my pending local iPhone edits), so that I know at a glance my laptop is nearby and ready to sync.
8. As a teacher ready to sync, I want tapping the top-bar **Sync** pill to bidirectionally push my iPhone changes, pull MacBook changes, transfer new/changed **Asset** and **Inbox** files, and confirm completion inline—with an optional *"Auto-sync when Mac is nearby"* switch in Settings (off by default) so I stay in control.
9. As a teacher on school Wi-Fi where Bonjour/mDNS multicast is blocked, I want my iPhone to surface a clear timeout recovery hint and let me connect via MacBook **Cubby**'s live QR code (encoding the Mac's current LAN IP or private Tailscale IP), so that sync works reliably at school as well as at home.
10. As a teacher who keeps my MacBook open while syncing from my iPhone, I want incoming **Lessons**, **Assets**, **Timetable** changes, **Prep Checklist** updates, **Calendar Events**, **Todos**, and **Inbox** drops to appear live in MacBook **Cubby** without restarting the app.
11. As a teacher who switches **Vaults** on MacBook or replaces my phone, I want my iPhone to pair cleanly with one **Vault** at a time (with an explicit *"Unpair & Switch Vault"* action in iOS Settings and a *"Revoke"* button per **Paired Device** on MacBook), so that device trust and Vault identity remain unambiguous.
12. As a teacher who cares about long-term data ownership, I want both my MacBook and my iPhone to hold 100% of `vault.db`, **Assets**, and **Inbox** files locally on device, so that both devices work indefinitely with zero servers and zero subscriptions.

### Conflict Resolution & Deletion Safety

13. As a teacher who edits a **Lesson**'s notes on my MacBook in the morning and asks **Gemini** on my iPhone to add a reflection to that *same* **Lesson** on the bus, I want sync to preserve both edits by appending a clearly marked `--- Sync Conflict (<Device>, <Date>) ---` block rather than silently overwriting either note.
14. As a teacher who checks off *Print* on my MacBook and *Laminate* on my iPhone for the same **Asset** before syncing, I want **Prep Checklist** completions merged by set-union so neither checkmark is lost.
15. As a teacher who independently schedules Monday of an untouched future **Timetable Week** on my MacBook and Tuesday of that same week on my iPhone while offline, I want both devices to generate matching deterministic row IDs from the **Schedule Template** so syncing merges both days into one clean grid with zero duplicate time rows.
16. As a teacher who updates my **Schedule Template** on my MacBook while offline, I want untouched future **Timetable Weeks** to inherit the new template after sync while already-edited weeks preserve their snapshots per `ADR-0009`.
17. As a teacher who creates the same **Tag** (e.g., *Worksheet*) or **Print Profile** name offline on both devices, I want sync to deterministically merge the duplicate name and remap links without triggering SQLite uniqueness or foreign-key errors.
18. As a teacher who deletes an **Asset** or **Inbox** file on my iPhone and later syncs with my MacBook, I want MacBook **Cubby** to move that file into recoverable **macOS Trash** rather than permanently deleting it from disk.
19. As a teacher who edits an item on one device while deleting it on another offline, I want newer-timestamp-wins semantics with safe orphan foreign-key cleanup so the database always remains valid and passes `PRAGMA foreign_key_check`.

### Bidirectional Inbox & iOS Share Extension

20. As a teacher receiving a PDF worksheet, flashcard image, Office document, or audio clip in WeChat, Safari, Files, or Mail on my iPhone, I want to share it directly to **Cubby** from the iOS **Share Sheet**, so that capturing teaching materials on the go takes two taps.
21. As a teacher sharing large photos or PDFs from the iOS **Share Extension**, I want the extension to copy files directly from disk into staging without loading them into memory or holding SQLite locks, so that it never crashes from iOS's ~120 MB memory ceiling or triggers `0xDEAD10CC` kills.
22. As a teacher returning to **Cubby iOS** after sharing files, I want staged files to ingest automatically into my local **Inbox** (and sync into MacBook **Cubby**'s **Inbox** on the next sync), while files dropped into MacBook's **Inbox** also sync down to my iPhone so I can review or triage them on the commute.
23. As a teacher who accidentally drops an oversized raw file (e.g., > 250 MB) into my **Inbox**, I want a soft size warning during sync rather than silently exhausting iPhone storage.

### Embedded Gemini Assistant (24/7 Local MCP on iPhone)

24. As a teacher commuting with my MacBook closed in my bag, I want to open the **Gemini** tab inside **Cubby iOS** and ask *"Plan Monday, generate a phonics worksheet, and add it to my Timetable"*, so that AI co-planning works 24/7 using the exact same Rust MCP tools as my laptop.
25. As a teacher entering my personal Gemini API key on iPhone, I want it stored securely in the iOS Keychain (never in `vault.db`, `UserDefaults`, or shared with the Share Extension), with a clean setup prompt when unset that never blocks offline browsing of the rest of the app.
26. As a teacher watching **Gemini** inspect and plan my week, I want non-destructive MCP tools (reading **Vault** overview, searching, creating **Lessons**, saving **Assets**, scheduling **Slots**, adding **Todos**) to run automatically and display quiet, collapsible tool-activity pills (e.g., `✓ Read Timetable · 9 ms`) without noisy raw JSON.
27. As a teacher asking **Gemini** to generate a printable worksheet or flashcard sheet, I want **Gemini** to call a native `render_html_to_pdf_asset` tool that renders clean styled HTML/CSS into a real multi-page A4 **PDF Asset** on my iPhone, so that generated materials open cleanly in Quick Look and are immediately print-ready on my MacBook.
28. As a teacher receiving a reply where **Gemini** created or scheduled items, I want tappable native Cubby result cards inline beneath the reply (tap a generated PDF **Asset** card to open Quick Look immediately; tap a **Lesson** card to open **Lesson Detail**; tap a scheduled **Slot** card to jump straight to that day in **Timetable**).
29. As a teacher asking **Gemini** to perform a destructive action (such as trashing **Inbox** items or deleting a **Calendar Event** or **Todo**), I want execution to pause on a clear native **Cancel / Confirm** card naming the exact items affected, so that **Gemini** can never silently delete anything.
30. As a teacher attaching a photo of a physical worksheet or whiteboard note in the **Gemini** tab (or using iOS keyboard voice dictation), I want to ask **Gemini** to turn it into a structured **Lesson** or **Text Asset** in my **Vault**.
31. As a teacher using **Gemini** across multiple days, I want my chat threads to persist locally on my iPhone outside `vault.db`, so that recent conversations stay handy without bloating my synced **Vault** with raw LLM transcripts.
32. As a teacher trying to send a **Gemini** prompt while completely offline (e.g., in an elevator or airplane mode), I want a clear non-destructive inline retry banner that preserves my typed prompt while reminding me the rest of **Cubby** works offline.

### Native SwiftUI iOS Companion Experience (4-Tab Operate UI)

33. As a teacher pulling out my phone during morning classroom setup, I want **Cubby iOS** to open straight to the **Timetable** tab focused on **Today**, showing a compact Mon–Fri readiness strip, today's **Calendar Events**, a collapsible **Morning Props** grab-list, and chronological **Slots** in one clean vertical scroll.
34. As a teacher standing in front of my class, I want to tap **Play** on a scheduled audio **Asset** (like a morning song) and hear it play cleanly through the speaker even when the iPhone hardware Silent Switch is on, with a compact mini-player bar and automatic pause on calls or Bluetooth disconnect.
35. As a teacher checking a scheduled **Lesson** between periods, I want **Props** and linked 1-tap **Assets** (Quick Look / Play) surfaced at the top of **Lesson Detail** above editable notes, so I don't have to scroll past paragraphs while teaching.
36. As a teacher preparing materials for the week, I want a single-tap **Prep Checklist** pill on **Timetable** that opens a detent sheet where I can check off *Print*, *Laminate*, *Cut*, or toggle **Already Made** with haptic feedback.
37. As a teacher opening **Timetable** on a weekend or Day Off, I want to see the Day-Off reason or a clear *"Weekend — Preview Monday"* prompt with one tap to jump straight to Monday's **Slots**.
38. As a teacher browsing my curriculum in the **Library** tab, I want a native search bar supporting mixed English and Chinese (CJK) queries, a pinned **Inbox** highlight row with an emerald count badge (and quick mobile triage), and a segmented switch across **Assets**, **Lessons**, and colored **Themes**.
39. As a teacher viewing any PDF, Office document (`.docx`/`.pptx`/`.xlsx`), image, or generated worksheet on my iPhone, I want native iOS **Quick Look** to open instantly from local storage with zero internet required.
40. As a teacher checking upcoming school happenings in the **Calendar** tab, I want a compact Mon–Sun month grid highlighting Today in **Emerald** with **Calendar Event** and **Todo** dots, paired below with chronological **Calendar Events** and checkable **Todos** (highlighting overdue items in system red and showing linked event pills).
41. As a teacher using iPhone in Dark Mode, with larger Dynamic Type text, or with Reduce Motion enabled, I want every screen, control, and badge to adapt natively via iOS semantic colors, system text styles, 44×44 pt touch targets, and reduced-motion transitions.

## Implementation Decisions

### 1. Workspace Refactor: Cross-Platform `cubby-core` Crate
- Extract the platform-independent **Vault** engine, `VaultSession`, `McpServer`, and preview/trash traits from the macOS Tauri crate into a dedicated workspace library crate (`cubby-core`).
- Keep `tauri`, `tauri-specta`, macOS Objective-C Quick Look/Share bridges, and desktop UI inside the Tauri shell crate, which depends on `cubby-core` with `specta`, `desktop-trash`, and `printing` features enabled and re-exports the domain modules so existing desktop commands, binaries, and tests remain intact.
- Gate desktop-only dependencies (`specta`, `trash`, `cubby-print`) behind optional Cargo features so `cubby-core` compiles cleanly with `--no-default-features` for iOS and headless targets, providing a cross-platform soft-delete `TrashAdapter` for non-desktop platforms.
- Add `McpMode` (`LocalDesktop` vs. `EmbeddedMobile`) to `McpServer` along with direct programmatic entry points (`instructions_for_mode`, `list_tools`, `call_tool`) so iOS executes MCP tools in-process without stdio framing. In `EmbeddedMobile`, omit Mac-only local-path and CUPS tools (`import_files_to_vault`, `add_to_inbox`, `printer_status`, `plan_*_print`, `submit_print_batch`) while keeping all planning, search, inspection, taxonomy, **Lesson**, **Asset** (`save_generated_file_asset`, `create_text_asset`, `manage_asset_group`), **Inbox** triage, **Timetable**, **Prep Checklist**, **Calendar**, and **Todo** tools active.

### 2. SQLite Sync Schema & Conflict-Safe HLC Peer Sync Engine (`ADR-0015`)
- Add an additive **Vault** migration (`version 9`) introducing:
  - `assets.content_sha256` (lazily backfilled for existing file-backed **Assets**, also preparing for future duplicate detection).
  - `sync_meta` (`device_id`, shared `vault_id`, `last_hlc`).
  - `sync_peers` (`peer_device_id`, `peer_name`, `last_pulled_seq`, `last_pushed_seq`, `last_synced_at`, `paired_at`) supporting **Paired Devices**.
  - `sync_control` singleton (`suppress_triggers` flag toggled inside remote-apply transactions so pulled writes never echo back into the outbox).
  - `sync_row_clock` (`table_name`, `pk_json`, `hlc`, `deleted`) tracking per-row HLC state and tombstones.
  - `sync_outbox` (`seq`, `table_name`, `pk_json`, `op`, `row_json`, `hlc`) populated atomically by SQLite `AFTER INSERT / UPDATE / DELETE` triggers across all 22 domain tables (capturing desktop UI, desktop `lesson-vault-mcp`, and iOS writes uniformly).
  - `sync_inbox_manifest` (`relative_path`, `sha256`, `size_bytes`, `mtime_ms`, `deleted`, `hlc`) reconciling the filesystem-backed **Inbox** (`ADR-0008`) into the same bidirectional sync stream, with a soft warning threshold for oversized untriaged files (~250 MB).
- Implement lexicographically sortable HLC timestamps (`<wall_ms_16hex>-<counter_4hex>-<device_id>`).
- Update lazy **Timetable Week** materialization so template-derived `timetable_week_rows` use deterministic UUIDv5 IDs derived from `(week_start_date, source_template_row_id)`, plus a sync-apply reconciliation pass matching legacy v4 rows by `(week_start_date, source_template_row_id)` so concurrent offline scheduling never duplicates rows while preserving `ADR-0009` snapshot isolation.
- Transactional remote apply (`BEGIN IMMEDIATE`, `suppress_triggers = 1`, `PRAGMA defer_foreign_keys = ON`) enforces:
  - Row-level HLC LWW for structured scalar fields and delete-vs-edit (newer timestamp wins).
  - Conflict-preserving Markdown note merging on concurrent edits to `aims_markdown`, `notes_markdown`, `note`, and `notes` (appending `--- Sync Conflict (<Device>, <Date>) ---` so teacher notes are never silently overwritten).
  - Set-union merge of `completed_steps_json` on `timetable_week_asset_prep`.
  - Deterministic UNIQUE-name canonicalization + join-table ID remapping for concurrent offline duplicate `tags` and `print_profiles`.
  - Orphan FK guard dropping child ops whose parent holds a newer tombstone, verified with `PRAGMA foreign_key_check`.
  - Reversible remote deletion: MacBook routes incoming file deletions through `TrashAdapter` (macOS Trash); iPhone routes them through soft-delete `.trash/` with 30-day pruning.
- Provide a fast first-time **bootstrap** path (`VACUUM INTO` consistent SQLite snapshot + full SHA-256 blob manifest) so initial iPhone pairing transfers a large **Vault** in seconds without replaying historical ops.

### 3. MacBook Local Sync Server, Pinned TLS & Desktop Settings UI
- Embed a lightweight HTTPS sync listener (Axum + `rustls`) inside MacBook **Cubby** bound to an ephemeral LAN port when local sync is enabled, generating and persisting a per-Vault self-signed TLS certificate and SHA-256 leaf/SPKI fingerprint in app config (never inside the **Vault** folder).
- Advertise `_cubby-sync._tcp.local.` via Bonjour/mDNS with non-sensitive TXT metadata (`vaultId`, `deviceName`, `certFp`).
- Expose endpoints protected by paired 256-bit Bearer tokens (except single-use 5-minute QR pairing):
  - `POST /sync/pair` (validates one-time pairing code, registers **Paired Device**, issues Bearer token).
  - `POST /sync/handshake` (verifies `vault_id`, exchanges cursors and bootstrap-needed flag).
  - `GET /sync/bootstrap` (streams consistent initial snapshot + blob manifest).
  - `POST /sync/ops` & `GET /sync/ops?since=<seq>` (batched HLC op exchange; incoming writes bump `PRAGMA data_version`, automatically firing `VaultDbWatcher` → `GetVaultSnapshot`).
  - `HEAD/PUT/GET /sync/blobs/:sha256` (streaming SHA-256-verified file transfer).
- Add a desktop **iPhone Sync** settings modal with Local Sync toggle, live **Pair / Connect QR Code** (encoding `{ host, port, vaultId, certFingerprint, pairingCode }` for both first-time pairing and school Wi-Fi direct-IP/Tailscale fallback), and **Paired Devices** list with last-synced timestamps and one-click **Revoke**.

### 4. UniFFI Bridge & Three-Slice XCFramework (`cubby-ffi`)
- Build a UniFFI (`>= 0.33.0`) Rust FFI crate exposing a thread-safe `CubbyMobileEngine` handle over `cubby-core` with:
  - Coarse read models matching `ADR-0005` (`Today`, `TimetableWeek`, `PrepChecklist`, `CalendarMonth`, `Search`, `Library`, `LessonDetail`, `AssetDetail`, `Inbox`).
  - Typed domain mutations and `ingest_staged_inbox_file`.
  - Embedded MCP bridge (`mcp_instructions`, `mcp_list_tools_json`, `mcp_call_tool_json`).
  - `PeerSyncClient` (Rust `reqwest` + `rustls` with a custom `ServerCertVerifier` pinning the MacBook's leaf/SPKI fingerprint independent of rotating DHCP LAN IPs, ignoring `SIGPIPE` at startup, supporting cancellation tokens for iOS background suspension, and reporting determinate progress callbacks).
- Package `CubbyCore.xcframework` with **three separate slices** (`aarch64-apple-darwin`, `aarch64-apple-ios-sim`, `aarch64-apple-ios`; never `lipo`-merging device and simulator `arm64`) so fast macOS `swift test`, iOS Simulator `xcodebuild test`, and physical iPhone builds all run against the exact same Rust core.

### 5. Native SwiftUI iOS Companion & Swift 6 Architecture (`ADR-0016`)
- **Module & Concurrency Split:**
  - Compile all Swift targets in Swift 6 mode with Approachable Concurrency.
  - Keep raw UniFFI bindings (`CubbyCoreFFI`) and thin concurrency wrapper (`CubbyClient`) `nonisolated` (no default `MainActor`). Never run blocking sync FFI on `MainActor` or Swift's fixed-size cooperative thread pool (including `Task.detached`): export UniFFI `async fn` on Tokio or dispatch sync FFI onto a dedicated GCD queue via continuation, batched at feature granularity.
  - Set `DefaultActorIsolation = MainActor` on `CubbyApp` and `CubbyShareExtension`; use `@Observable` stores, value types (`struct`/`enum`), and explicit `enum` state machines for Sync (`idle`, `browsing`, `connecting`, `syncing(progress)`, `failed`) and Gemini turns (`idle`, `streaming`, `awaitingConfirmation(PendingToolCall)`, `executingTool`, `failed`).
- **Private Vault + Pure-Swift Share Staging (Zero App Group SQLite):**
  - Store the live iPhone **Vault** (`vault.db`, `assets/`, `inbox/`) strictly inside the main app's private `Application Support` directory with `NSFileProtectionCompleteUntilFirstUserAuthentication` (eliminating `0xDEAD10CC` App Group SQLite lock kills and `QLPreviewController` App Group sandbox errors).
  - Keep `CubbyShareExtension` 100% pure Swift with zero `CubbyCore.xcframework` linkage: stream shared URLs via `loadFileRepresentation` + `FileManager.copyItem` inside `autoreleasepool` (never loading payloads into `Data`) into `<AppGroup>/ShareStaging/<uuid>/` with a tiny JSON manifest and post a Darwin notification; `CubbyApp` ingests staged items into `inbox/` on launch/foreground and deletes staged copies.
- **Discovery, Secrets & Background Lifecycle:**
  - Declare `NSLocalNetworkUsageDescription` and `NSBonjourServices` (`_cubby-sync._tcp`) on the main app's `Info.plist`. Start `NWBrowser` strictly after `didBecomeActive` with a 4–5 s `.waiting` timeout surfacing Settings/QR recovery; resolve `NWEndpoint.service` → `(ip, port)` in Swift and pass the resolved endpoint + Keychain-pinned fingerprint to Rust `PeerSyncClient`.
  - Store the Gemini API key and paired Mac TLS cert pin exclusively in Keychain (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, unshared with `CubbyShareExtension`).
  - Wrap active sync transfers in `beginBackgroundTask` and cancel cleanly via Tokio cancellation token in `expirationHandler`.
- **4-Tab Operate UI (Per Approved Design Brief):**
  - Four native tabs (**Timetable** [Today-first + Mon–Fri strip + Morning **Props** grab-list + detent-sheet **Prep Checklist**], **Gemini**, **Library** [Search + pinned **Inbox** badge + **Assets/Lessons/Themes**], **Calendar** [Month + **Calendar Events** + checkable **Todos**]) using semantic iOS Light/Dark colors, Cubby **Emerald** single tint, Dynamic Type, 44×44 pt targets, SF Symbols, and no nested cards or one-sided stripes.
  - Persistent top-bar **Sync** pill lighting up **Emerald** with live dot + unsynced edit badge when MacBook is nearby; 1-tap manual sync with inline progress + optional Settings toggle for auto-sync.
  - **Gemini Assistant** streams via `URLSession.bytes(for:)` with cooperative cancellation, keeps chat history in iPhone-local `Application Support` SQLite outside `vault.db`, renders tappable inline Cubby result cards, enforces one-tap confirmation before executing any `destructive_hint = true` MCP tool, and exposes `@MainActor` `render_html_to_pdf_asset` using a hidden window-attached `WKWebView` awaiting `document.fonts.ready` + `requestAnimationFrame` before `UIPrintPageRenderer` A4 (`595.28 × 841.89` pt) pagination.
  - Native Quick Look (`QLPreviewController` / `.quickLookPreview`) and `@MainActor` `AVAudioPlayer` (`.playback` audio session + interruption and route-change observers) + `os.Logger` structured logging everywhere.

## Testing Decisions

Good tests verify **observable external behavior** (converged **Vault** state, rendered UI/store state, wire protocol enforcement, valid multi-page PDF output, and file-system invariants) rather than internal helper choreography, and never re-implement **Vault** or MCP rules in TypeScript or Swift fakes (`ADR-0004`).

### 1. Core Domain, Sync Engine & Desktop UI (Existing Rust & Vitest Seam)
- **Prior art:** Existing `Vault` Rust integration tests with `FakeTrashAdapter` and frontend Vitest suites backed by `vault_test_bridge` (`ADR-0004`).
- **Coverage:**
  - Verify `cubby-core` compiles with `--no-default-features` and `McpMode::EmbeddedMobile` exposes all planning/generation tools while excluding desktop disk/CUPS tools; verify `typescript_bindings_are_up_to_date` remains green.
  - Drive two independent `TempDir`-backed real `Vault` instances through offline divergence and bidirectional sync to verify: exact state convergence, conflict-preserving Markdown note merging, **Prep Checklist** union merge, deterministic UUIDv5 **Timetable Week** offline materialization (and legacy v4 reconciliation), UNIQUE `tags`/`print_profiles` merge, bidirectional **Inbox** intake/triage/trash, reversible `FakeTrashAdapter` invocation on Mac remote deletes, initial `bootstrap` snapshot seeding, and zero `PRAGMA foreign_key_check` violations.
  - Test MacBook's **iPhone Sync** desktop settings UI through `vault_test_bridge` + `MockDesktopShellAdapter`.

### 2. MacBook Local Sync Server & Pinned TLS (Loopback Integration Seam)
- Spin up the real MacBook `sync_server` on `127.0.0.1:0` with a real self-signed TLS cert and drive it end-to-end with the real Rust `PeerSyncClient`, stubbing **only** OS Bonjour advertisement (`LanDiscoveryAdapter`).
- Verify: single-use QR pairing token validation & expiry, certificate fingerprint pin verification and rejection of mismatched certs, **Paired Device** token revocation, full initial bootstrap, incremental op push/pull, SHA-256 blob streaming and tamper rejection, mid-transfer EOF/disconnect recovery, and `PRAGMA data_version` bump triggering `VaultDbWatcher`.

### 3. iOS Stores, Share Staging & Embedded Gemini MCP Host (Fast `swift test` Against Real Rust Core)
- Run parallel **Swift Testing** suites (`@Test`, `#expect`, `try #require`, `struct` suites, isolated per-test temp directories) against the **real three-slice `CubbyCore.xcframework`** (`aarch64-apple-darwin` slice)—zero Swift domain fakes.
- Substitute **only** thin `Sendable` OS/external ports:
  - `KeychainStore` (in-memory stub for API key & cert pin lifecycle)
  - `PeerDiscoveryPort` (simulated `NWBrowser` stream verifying nearby detection, `.waiting` timeout → permission/QR recovery UI)
  - `GeminiTransport` (scripted SSE responses verifying multi-turn tool calls, inline result cards, cancellation, and that `destructive_hint = true` tools cannot execute before explicit confirmation—backed by the **real** Rust `McpServer`)
  - `PdfRendererPort` & `AudioPlaybackPort` (fakes in fast unit tests)
  - `ShareStagingStore` (tested directly against real temp directories enforcing URL-only copy with corrupt/partial manifest recovery and idempotent ingestion)
- Include a cooperative-thread-pool stress test firing `> 2 × activeProcessorCount` concurrent FFI calls while asserting a `@MainActor` tick stays responsive.

### 4. iOS Simulator Adapter Smoke Suite (`xcodebuild test`) & Physical Hardware Release Gate
- Run an `xcodebuild test` Simulator suite exercising the **real** iOS adapters: assert `WKWebView` + `UIPrintPageRenderer` produces a non-blank, multi-page A4 `PDFDocument` with extractable text; assert Quick Look URL staging preserves file extensions; assert `AVAudioSession` category/interruption state transitions; reserve XCTest strictly for `XCUIApplication` smoke UI tests and `XCTMemoryMetric` Share Extension checks.
- Gate physical-device releases on a manual hardware checklist covering OS behaviors Simulator cannot emulate: detached-debugger lock/background suspension (`0xDEAD10CC` verification), Instruments Allocations `< 120 MB` on `CubbyShareExtension`, Local Network permission prompt and school Wi-Fi live QR fallback, and hardware Silent Switch classroom audio playback.

## Out of Scope

- Cloud sync server, hosted relay, user accounts, or public HTTPS MCP endpoints (for official external mobile Gemini/Claude apps).
- Multi-user collaboration or multi-teacher shared **Vaults**.
- Keeping multiple separate **Vaults** paired simultaneously on one iPhone (one **Paired Device** **Vault** at a time, with explicit unpair & switch).
- Printing directly from iPhone to the school Konica Minolta bizhub C458 or relaying print jobs through MacBook (deferred to Future Phase 6).
- Wired USB-cable sync transport via `usbmuxd` (parked as a roadmap fallback only if school Wi-Fi isolates peers and Personal Hotspot isn't convenient).
- AI raster image generation tool inside the **Gemini** tab (follow-up after `render_html_to_pdf_asset`).
- Desktop-only authoring flows on iPhone: `.zip` **Bundle** export, full **Schedule Template** grid editing, and in-app PDF/Office document editing.

## Further Notes

- **Environment Prerequisite (Phases 4–5):** Phases 1–3 build and pass automated tests immediately on this MacBook without Xcode. Phases 4–5 require installing Xcode, adding Rust iOS targets (`aarch64-apple-ios`, `aarch64-apple-ios-sim`), and—for permanent non-expiring TestFlight builds with the Share Extension on a physical iPhone—an Apple Developer membership.
- **Future Phase 6 (iPhone Printing):** Because the school's Konica Minolta bizhub C458 natively accepts direct PDF (`application/pdf`, up to 64 MB) over TCP `9100` with `@PJL` framing and exposes unauthenticated IPP preflight (`http://192.168.48.255:631/ipp`), future iPhone printing can work even with MacBook closed by copying the opaque pre-encrypted Konica Minolta PJL auth block from MacBook's Print Preset into the iPhone's Keychain (plus an optional MacBook `cubby-print` relay endpoint for complex `.pptx`/`.docx` batches and standard AirPrint for home printers).
- **UI Reference:** Screen layouts, Light/Dark semantic tokens, and interaction details are captured in the approved iOS Shape Design Brief and clickable prototype produced alongside this spec.
