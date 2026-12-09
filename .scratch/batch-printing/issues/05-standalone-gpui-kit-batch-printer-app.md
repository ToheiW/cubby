# 05: Standalone `gpui` + `gpui-kit` batch-printer desktop app

**What to build:** Ship a fast, **Vault**-independent standalone native desktop batch-printing application (`cubby-print-app`) built with Rust `gpui` and `gpui-kit` in its own workspace crate, so teachers can drag-and-drop 3–4 arbitrary PDFs, images, or Office files from Finder, see live C458 printer status, configure per-file settings in seconds, and batch-print without clicking through individual macOS Print dialogs.

**Blocked by:** 01: Cargo workspace prefactor & core CUPS print crate (preset auth, IPP preflight, local printer config), 02: Office-to-PDF conversion pipeline with out-of-Vault caching

**Status:** resolved

- [x] `cubby-print-app` lives in its own Cargo workspace crate depending only on `gpui-kit` and `cubby-print` (zero dependency on **Cubby**'s SQLite **Vault**, Tauri, or `lesson-vault-mcp`, keeping GPUI compile overhead isolated).
- [x] Teachers can add arbitrary PDF, image, and Office files via Finder drag-and-drop onto the window, a native file picker button, or CLI file path arguments passed on launch, and can remove or reorder rows in the batch.
- [x] The window header shows a printer switcher backed by the shared out-of-Vault local printer config, live IPP telemetry (printer state, toner/tray levels, active warnings/errors), a manual refresh action, and a built-in **Printer Setup** panel (select CUPS queue, select saved **macOS Print Preset**, configure IPP URI and safety caps, test connection).
- [x] The interactive batch table lets teachers adjust each file's Paper Size (`A4`/`A3`), Tray (`Auto`/`Bypass Tray`), Copies, Color (`Grayscale`/`Color`), Duplex, Page Range, and Scaling, apply quick local preset chips (stored locally alongside printer config, independent of any **Vault**), and see total copy/sheet estimates update live.
- [x] Unsupported, missing, or unconvertible Office files appear in a clear **"Skipped / Print manually"** section with a reason and an **"Open in Default App"** action.
- [x] Clicking **Print Batch** runs `cubby-print`'s two-phase prepare/preflight and sequential submission—blocking on unreachable/stopped IPP preflight unless explicitly overridden, displaying per-row CUPS job IDs or errors, halting on the first `lp` error, and providing a one-click **"Retry remaining"** button.
- [x] Headless `#[gpui::test]` UI tests backed by the real `cubby-print` engine and a fake `PrintRuntime` verify adding/reordering/removing files, toggling per-file settings (including A3 and Bypass Tray), applying quick local preset chips, IPP warning vs blocking states, Printer Setup persistence, and submit + retry-remaining flows.
