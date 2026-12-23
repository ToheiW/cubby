# Render unified printable Bundle PDFs from pure-Rust HTML via a macOS WKWebView adapter seam

Previously, **Bundle** `.zip` exports generated up to five plain-text CRLF files (`00_Weekly_Timetable.txt`, `00_Weekly_Prop_Checklist.txt`, `00_Lesson_Notes.txt`, `00_Group_Notes.txt`, and `00_Asset_Notes.txt`). While lightweight, plain text loses Markdown structure, forces teachers to open and print multiple separate files on a Windows school PC, and produces poor print legibility for classroom delivery or sharing with colleagues.

**Cubby** replaces all five generated `.txt` files in both **Timetable Week** and ad-hoc **Lesson** **Bundles** with a single root-level A4 portrait printable PDF (`Weekly Prep Guide (YYYY-MM-DD).pdf` or `Lesson Prep Guide (YYYY-MM-DD).pdf`) built through a two-layer architecture:

1. **Pure-Rust HTML/CSS document builder & renderer seam (`crates/cubby-core`)**: A reusable HTML/CSS builder converts **Timetable Week** or ad-hoc **Lesson** **Bundle** models and Markdown aims/notes (via `pulldown-cmark` with HTML escaping) into a self-contained A4 print document (`Weekly Timetable Overview` when applicable, fresh-page `Prop Checklist` when **Props** exist, and fresh-page `Lesson & Asset Reference Sheets`). Rendering HTML to PDF bytes is abstracted behind `pub trait BundlePdfRenderer: Send + Sync`, keeping `crates/cubby-core` completely cross-platform and leaving `crates/cubby-ffi` (iOS) untouched. Headless Rust tests and `vault_test_bridge` inject a deterministic stub implementation (`ADR-0004`).
2. **Native macOS `WKWebView` Objective-C adapter (`src-tauri`)**: The desktop shell implements `BundlePdfRenderer` using macOS `WebKit` (`WKWebView`) and native paginated PDF export (`NSPrintOperation` / `NSPrintSaveJob` or equivalent paginated WebKit print API) configured for A4 portrait (`595.28 × 841.89` pt), running offscreen on the main thread with fail-closed navigation, `document.fonts.ready` + two `requestAnimationFrame` ticks before capture, and native macOS `PingFang SC` / `SF Pro` font rendering for bilingual English + Chinese (CJK) text. Temporary print output stays strictly in OS temp directories outside the **Vault** (`ADR-0002`).

If PDF rendering fails, **Bundle** export fails loudly, removes any partial `.zip` file, and surfaces the error to the user rather than silently falling back to `.txt` files.

## Considered Options

- **Pure-Rust PDF generation (`printpdf`, `genpdf`, `lopdf`)**: Rejected. Lacks HTML/CSS pagination, table/card layout, and system font fallback; supporting mixed English + Chinese (CJK) + checkbox glyphs would require bundling 8–16 MB of CJK fonts and writing custom line-breaking and Markdown-to-PDF layout code.
- **Bundled Typst or headless Chromium / Playwright**: Rejected. Adds large binary weight or external runtime dependencies that conflict with **Cubby**'s lightweight offline macOS desktop shell (`ADR-0001`, `ADR-0007`).
- **Keep `.txt` files alongside the PDF or fall back to `.txt` on failure**: Rejected. Duplicate text files clutter the `.zip` archive on Windows school PCs, and silent fallback masks broken PDF generation instead of letting the teacher catch it before sending over WeChat.
- **Embed HTML rendering directly in `crates/cubby-core` with `#[cfg(target_os = "macos")]` FFI**: Rejected. Couples domain logic to AppKit/WebKit and breaks headless `cargo test` / `vault_test_bridge` determinism; injecting `BundlePdfRenderer` matches the existing `TrashAdapter` seam (`ADR-0004`).

## Consequences

- Zero bundled fonts or external binaries are added to **Cubby**; bilingual English/CJK text, Markdown formatting, running `Page X of Y` headers/footers, and `break-inside: avoid` card pagination work 100% offline using macOS system fonts.
- Because the HTML/CSS builder lives as a reusable module in `crates/cubby-core` behind `BundlePdfRenderer`, future printable features—specifically Roadmap item #1 (*Printable 1-Page Daily / Weekly Plan & Sub Sheet*)—can reuse the same rendering pipeline and `cubby-print` integration (`ADR-0011`) without duplicating WebKit FFI code.
- Automated `cargo test` and Vitest (`vault_test_bridge`) suites remain fast and headless via the deterministic stub `BundlePdfRenderer`, while a focused macOS integration test or manual smoke check verifies real `WKWebView` A4 pagination and CJK rendering.
- **Bundle** exports enforce a strict colleague-sharing boundary: personal tracking and reflection state (**Prep Steps**, **Already Made**, **Todos** per `ADR-0013`, and **Lesson Reflections** per `ADR-0021`) are excluded from the generated PDF.

## macOS WebKit Printing Invariants (for Roadmap #1 reuse)

- **CSS `@page` margin boxes are unsupported**: macOS `WKWebView` does not implement `@page` margin boxes, so running `Page X of Y` footers require a CoreGraphics/CoreText post-pass over the generated PDF.
- **Offscreen `WKWebView` pauses `requestAnimationFrame`**: Settle JS must force layout and race `requestAnimationFrame` against a short timer so capture never stalls offscreen.
- **`NSPrintOperation` does not retain its delegate**: Timeout handling must defer teardown until `printOperationDidRun:` fires to avoid dangling-delegate crashes.
