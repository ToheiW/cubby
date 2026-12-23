# T2: Native macOS `WKWebView` A4 PDF Adapter in `src-tauri`

Status: resolved
Blocked by: 01

## Goal

Implement `MacOsWebKitPdfRenderer` in `src-tauri` using a native macOS `WKWebView` Objective-C bridge (`WebKit` + `AppKit`) so Desktop **Bundle** exports render true multi-page A4 portrait PDFs offline with native English + Chinese (CJK) typography and running headers/footers.

## Owned Files

- `src-tauri/native/webkit_pdf_macos.m` (new — Objective-C ARC implementation)
- `src-tauri/build.rs` (compile `webkit_pdf_macos.m` and link `WebKit`)
- `src-tauri/src/webkit_pdf.rs` (new — safe Rust wrapper implementing `cubby_core::vault::BundlePdfRenderer`)
- `src-tauri/src/lib.rs` (declare module and inject `Arc<MacOsWebKitPdfRenderer>` into `VaultSession::new(...)`)

Do **not** touch `crates/cubby-core/` (except consuming the trait from T1), `crates/cubby-ffi/`, `ios/`, or `src/`.

## Requirements

1. **Native macOS `WKWebView` A4 Pagination (`webkit_pdf_macos.m`)**:
   - Mirror the proven safety patterns from `ios/Sources/CubbyGemini/WebKitA4PdfRenderer.swift`:
     - Fail-closed `WKNavigationDelegate` (allow only the initial `about:blank` / local HTML load; cancel external HTTP/HTTPS/file navigations).
     - Wait for navigation completion + `document.fonts.ready` + two `requestAnimationFrame` ticks before printing.
     - Enforce a bounded timeout (e.g., 15–20 seconds) so a stalled render fails cleanly rather than hanging the app.
   - Dispatch `WKWebView` creation/rendering onto the macOS main thread safely (handling calls from background Tauri command worker threads without deadlocking).
   - Export paginated **A4 Portrait** (`595.28 × 841.89` pt) multi-page PDF via `NSPrintInfo` + `NSPrintOperation` (`NSPrintSaveJob` targeting a unique temp file in `std::env::temp_dir()`—never inside the **Vault** per `ADR-0002`), with `showsPrintPanel = NO`, `showsProgressPanel = NO`, and `Page X of Y` running footer/header support.
   - Read the generated PDF bytes, verify non-empty `%PDF-` header, and immediately delete the temporary file (including on error paths).
2. **Rust Wrapper (`src-tauri/src/webkit_pdf.rs`)**:
   - Implements `BundlePdfRenderer` (`Send + Sync`).
   - Maps any Objective-C / timeout / empty-output / IO error into a descriptive `VaultError` so T3 fails loudly without fallback.
3. **Desktop Wiring (`src-tauri/src/lib.rs`)**:
   - Pass `MacOsWebKitPdfRenderer` into `VaultSession` when constructing the Tauri desktop app (leaving `vault_test_bridge` and headless `VaultSession` constructors using `StubBundlePdfRenderer`).

## Acceptance & Verification

- `src-tauri` compiles cleanly with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo check --manifest-path src-tauri/Cargo.toml` and `cargo test --manifest-path src-tauri/Cargo.toml`.
- Add an ignored or macOS-gated smoke test (or verify via `cargo test` where AppKit is available) confirming that `MacOsWebKitPdfRenderer` produces a valid `%PDF-` document with multiple pages when given long bilingual English/CJK HTML, and fails cleanly on invalid/timeout conditions without leaving temp files behind.
- Run `npm run lint:changed`.
