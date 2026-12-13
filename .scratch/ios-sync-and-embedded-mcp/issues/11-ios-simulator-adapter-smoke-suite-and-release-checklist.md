# 11: Add iOS Simulator adapter smoke suite (`xcodebuild test`) and physical-hardware release checklist

**What to build:** Complete the end-to-end verification pyramid (`ADR-0004`, `ADR-0016`) by adding an `xcodebuild test` iOS Simulator smoke suite that exercises the **real** iOS platform adapters (`WKWebView` + `UIPrintPageRenderer`, Quick Look URL staging, `AVAudioSession`, `XCUIApplication`, and `XCTMemoryMetric` for `CubbyShareExtension`) alongside an executable physical-device release gate checklist for OS behaviors Simulator cannot emulate.

**Blocked by:** 08, 09, 10

**Status:** resolved

- [x] `xcodebuild test` iOS Simulator adapter smoke suite exercises the real `WKWebView` + `UIPrintPageRenderer` (`render_html_to_pdf_asset`) adapter and asserts it produces a non-blank, multi-page A4 (`595.28 × 841.89` pt) `PDFDocument` with extractable text.
- [x] Simulator adapter smoke suite verifies real Quick Look URL staging from private `Application Support` preserves original file extensions (`.pdf`, `.docx`, `.pptx`, `.xlsx`, images) and produces readable local file URLs.
- [x] Simulator adapter smoke suite verifies real `AVAudioSession` `.playback` category configuration and interruption / route-change state transitions.
- [x] XCTest is reserved strictly for `XCUIApplication` smoke UI tests (verifying 4-tab navigation, Today view, **Prep Checklist** detent sheet, **Library** search, **Calendar** view, and **Sync** pill / **Settings**) and `XCTMemoryMetric` checks on `CubbyShareExtension` disk-to-disk streaming.
- [x] Physical-hardware release gate checklist is documented in `.scratch/ios-sync-and-embedded-mcp/release-checklist.md` covering every OS behavior Simulator cannot emulate:
  - Detached-debugger screen lock and background suspension during active sync (`0xDEAD10CC` RunningBoard verification).
  - Instruments Allocations peak memory `< 120 MB` on `CubbyShareExtension` when sharing large photos and multi-page PDFs from WeChat, Safari, Files, and Mail.
  - Local Network permission prompt, home Wi-Fi Bonjour auto-discovery, and restricted school Wi-Fi live QR (LAN IP / Tailscale IP) fallback.
  - Classroom audio playback with hardware Silent Switch enabled plus phone call and Bluetooth disconnect auto-pause.
  - End-to-end physical MacBook ↔ iPhone QR pairing, initial bootstrap (`X / Y files`), offline conflict merge (`--- Sync Conflict ---`, **Prep Checklist** union, UUIDv5 **Timetable Week**), and TestFlight signing/entitlement verification (App Group, unshared Keychain, `NSFileProtectionCompleteUntilFirstUserAuthentication`).
