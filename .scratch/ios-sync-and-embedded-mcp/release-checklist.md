# Cubby iOS Physical-Hardware Release Gate Checklist

> **Scope:** Manual verification gate for OS, hardware, and real-network behaviors that macOS `swift test` and iOS Simulator cannot emulate (`ADR-0015`, `ADR-0016`, Ticket 11). Run every gate below on a physical iPhone (detached from Xcode debugger where noted) before shipping TestFlight or production builds.

---

## 0. Automated Pre-Flight (MacBook + iOS Simulator)

Run these commands on your MacBook before physical-device testing:

```bash
# 1. One-time Xcode first-launch setup & iOS Simulator runtime (required once after installing Xcode)
sudo xcodebuild -runFirstLaunch
xcodebuild -downloadPlatform iOS

# Generate the Rust XCFramework and Swift bindings from a fresh checkout.
bash scripts/build-cubby-xcframework.sh --release

# 2. Fast real-Rust SwiftPM suite (all 5 test targets against CubbyCore.xcframework)
swift test --package-path ios

# 3. Real iOS Simulator adapter smoke suite (WKWebView A4 PDF, Quick Look, AVAudioSession, XCTMemoryMetric, XCUIApplication)
xcodebuild test \
  -project ios/Cubby.xcodeproj \
  -scheme CubbyApp \
  -destination 'platform=iOS Simulator,name=iPhone 16'
```

- [ ] `swift test --package-path ios` passes 100% with 0 warnings.
- [ ] `xcodebuild test -project ios/Cubby.xcodeproj -scheme CubbyApp` passes `CubbyAppSimulatorTests` (multi-page A4 `PDFDocument` with extractable text, Quick Look `.pdf`/`.docx`/`.pptx`/`.xlsx`/`.png` staging, `AVAudioSession` `.playback` + interruption/route-change, `ShareExtensionMemoryMetricTests`) and `CubbyAppUITests` (`CubbyAppSmokeUITests`).

---

## 1. Detached-Debugger Screen Lock & Background Suspension (`0xDEAD10CC`)

- [ ] Install a Release or signed Debug build of **Cubby** on a physical iPhone and **unplug / detach Xcode debugger** (launch directly from the Home Screen).
- [ ] Start a multi-file sync or initial bootstrap from MacBook **Cubby** (`X / Y files` progress visible in the top-bar **Emerald Sync** pill).
- [ ] Mid-transfer, press the iPhone Side Button to lock the screen (and also test swiping Home to background the app) for **at least 60 seconds**.
- [ ] Unlock the iPhone and return to **Cubby**:
  - [ ] App resumes cleanly (no crash or relaunch from cold splash).
  - [ ] Active sync either paused cleanly via `beginBackgroundTask`'s `expirationHandler` (`SyncCancellationToken`) or completed cleanly.
  - [ ] Tapping **Sync** completes remaining files with zero SQLite errors.
- [ ] Inspect iPhone crash logs (**Settings -> Privacy & Security -> Analytics & Improvements -> Analytics Data** or Console.app `log collect --device`):
  - [ ] **Zero** `0xDEAD10CC` RunningBoard file-lock termination reports (`CubbyApp` or `CubbyShareExtension`).
  - [ ] Verify private **Vault** (`vault.db`, `assets/`, `inbox/`) lives exclusively inside the main app's private `Application Support/CubbyVault/` container, never inside the shared App Group container.

---

## 2. `CubbyShareExtension` Instruments Allocations (`< 120 MB` Ceiling)

- [ ] Attach **Instruments -> Allocations** to `CubbyShareExtension` on a physical iPhone (or run via Xcode Scheme `CubbyShareExtension` -> Profile).
- [ ] Share large real teaching files into **Cubby** from **each** of these host apps:
  - [ ] **WeChat:** multi-page PDF worksheet (> 20 MB) and high-resolution photo.
  - [ ] **Safari:** downloaded PDF document.
  - [ ] **Files:** `.docx` / `.pptx` / `.xlsx` Office document and audio clip (`.mp3` / `.m4a`).
  - [ ] **Mail:** large attachment (> 25 MB).
- [ ] Confirm peak persistent & transient memory in Instruments Allocations remains strictly **`< 120 MB`** across every share (confirming disk-to-disk `loadFileRepresentation` + `FileManager.copyItem` inside `autoreleasepool` without buffering payloads in `Data`).
- [ ] Open **Cubby** immediately after sharing:
  - [ ] Staged files automatically ingest into **Library -> Inbox** with the updated **Emerald** count badge and zero duplicate entries.
  - [ ] Temporary copies under `<AppGroup>/ShareStaging/` are deleted cleanly after ingestion.

---

## 3. Local Network Permission, Home Bonjour & School Wi-Fi Live QR Fallback

- [ ] **Fresh install on Home Wi-Fi:**
  - [ ] Launch **Cubby** and confirm `NSLocalNetworkUsageDescription` permission prompt appears only after the app is active (`didBecomeActive`), never prematurely during background launch.
  - [ ] Deny Local Network once in **iOS Settings -> Cubby**, return to the app, wait 4–5 seconds, and confirm timeout/permission recovery guidance surfaces cleanly with a direct QR reconnect path.
  - [ ] Re-enable Local Network; open MacBook **Cubby** with Local Sync enabled and verify `_cubby-sync._tcp` auto-discovery lights up the top-bar **Sync** pill **Emerald** with live presence dot and pending edit count badge.
- [ ] **Restricted School Wi-Fi (mDNS/Bonjour multicast blocked or client-isolated):**
  - [ ] On school Wi-Fi (or with Bonjour blocked), verify the 4–5 s `.waiting` timeout surfaces the clear School Wi-Fi QR recovery hint.
  - [ ] Open MacBook **Cubby -> Settings -> iPhone Sync** and scan its live QR code (encoding current LAN IP and/or Tailscale IP).
  - [ ] Confirm direct-IP reconnect succeeds over pinned TLS (using the Keychain-pinned certificate fingerprint) and syncs cleanly.

---

## 4. Classroom Audio Playback, Hardware Silent Switch & Interruptions

- [ ] Flip the iPhone's **hardware Ring/Silent switch to Silent** (or enable Silent Mode via Action Button).
- [ ] Open a scheduled audio **Asset** (morning song) from **Timetable** (or **Lesson Detail** / **Library**) and tap **Play**:
  - [ ] Audio plays clearly through the iPhone speaker despite Silent Mode (`AVAudioSession.Category.playback`).
  - [ ] Compact `AudioMiniPlayerBar` docks cleanly above the 4-tab bar across tab switches without obscuring scroll content or tab taps.
- [ ] **Phone call interruption:** place an incoming phone call (or trigger Siri/alarm) while audio is playing:
  - [ ] Playback pauses immediately (`Paused — Audio interrupted`) and does **not** surprise-resume loudly when the call ends.
- [ ] **Bluetooth disconnect:** connect AirPods or a Bluetooth classroom speaker, start playback, then power off / disconnect the Bluetooth device:
  - [ ] Playback pauses immediately (`Paused — Output disconnected`) instead of blasting through the iPhone speaker.

---

## 5. End-to-End Physical MacBook <-> iPhone Pairing, Bootstrap & Offline Conflict Merge

- [ ] **First-time QR Pairing & Initial Bootstrap:**
  - [ ] On MacBook **Cubby -> Settings -> iPhone Sync**, enable Local Sync and display the single-use pairing QR code.
  - [ ] Scan the QR code on iPhone **Cubby -> Settings -> Pair with MacBook QR Code** (and verify a second scan of the same single-use code is rejected).
  - [ ] Verify determinate progress (`X / Y files`) completes initial bootstrap and mirrors all **Lessons**, **Assets**, **Asset Groups**, **Themes**, **Tags**, **Timetable Weeks**, **Prep Checklists**, **Calendar Events**, **Todos**, and **Inbox** files locally.
  - [ ] Enable Airplane Mode on iPhone and verify Quick Look opens `.pdf`, `.docx`, `.pptx`, `.xlsx`, images, and generated worksheets offline with zero internet required.
- [ ] **Offline Divergence & Conflict-Safe Merge:**
  - [ ] Put both devices offline (disconnect Wi-Fi) and perform all of the following concurrently:
    1. Edit the **same Lesson's** aims/notes on both MacBook and iPhone -> after sync, verify both edits are preserved with an explicit `--- Sync Conflict (<Device>, <Date>) ---` block.
    2. Check off *Print* on MacBook and *Laminate* on iPhone in the **Prep Checklist** for the same **Asset** -> after sync, verify both steps remain checked (set-union merge).
    3. Schedule Monday on MacBook and Tuesday on iPhone in the same untouched future **Timetable Week** -> after sync, verify both days merge into one clean grid with zero duplicate time rows (deterministic UUIDv5 row IDs).
    4. Drop a new file into MacBook's **Inbox** and share a file into iPhone's **Inbox** -> after sync, verify bidirectional **Inbox** parity, and verify MacBook's open UI refreshes live without restarting (`VaultDbWatcher`).
    5. Delete an **Asset** or **Inbox** file on iPhone -> after sync, verify MacBook routes the removed file into recoverable **macOS Trash**.
- [ ] **Embedded Gemini Co-Planner & Vault Switch:**
  - [ ] Save a Gemini API key on iPhone, ask **Gemini** to create a **Lesson** and generate a printable A4 worksheet PDF (`render_html_to_pdf_asset`), tap the inline result cards (Quick Look PDF, **Lesson Detail**, **Timetable** day jump), and confirm the generated PDF syncs to MacBook cleanly while chat transcripts remain iPhone-only outside `vault.db`.
  - [ ] Verify a destructive prompt (e.g., trashing an **Inbox** item or deleting a **Todo**) pauses on the native **Cancel / Confirm** card naming exact items and executes only after **Confirm**.
  - [ ] Verify **Settings -> Unpair & Switch Vault** warns when unsynced local edits exist, clears paired credentials while preserving the Gemini API key, and cleanly resets local Vault storage.

---

## 6. TestFlight Signing, Entitlements & Security Verification

- [ ] Archive `CubbyApp` (`Release` configuration) in Xcode Organizer and inspect the signed `.ipa` / `.xcarchive`:
  - [ ] `CubbyApp.entitlements` and `CubbyShareExtension.entitlements` declare the matching signed App Group (`group.com.cubby.lessonvault`).
  - [ ] `CubbyApp/Info.plist` declares `NSLocalNetworkUsageDescription`, `NSBonjourServices` (`_cubby-sync._tcp`), and `NSCameraUsageDescription`, with **zero** `NSAllowsArbitraryLoads` exceptions.
  - [ ] Keychain items (paired MacBook TLS pin + bearer token, Gemini API key) use `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` and omit `kSecAttrAccessGroup` (unshared with `CubbyShareExtension`).
  - [ ] Private `Application Support/CubbyVault` files carry `NSFileProtectionCompleteUntilFirstUserAuthentication`.
  - [ ] Inspect the archived `CubbyShareExtension.appex` binary (`otool -L` / `nm -u`): **zero** references to `CubbyCore.xcframework`, `CubbyCoreFFI`, `cubby_ffi`, or `uniffi`.
  - [ ] Upload to TestFlight and smoke-test installing + updating over a prior build on a physical iPhone (Light Mode, Dark Mode, Dynamic Type XL, and Reduce Motion enabled).
