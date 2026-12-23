# T1: Pure-Rust Bundle HTML/CSS Builder & `BundlePdfRenderer` Trait

Status: resolved

## Goal

Build the reusable pure-Rust HTML/CSS document generator and `BundlePdfRenderer` trait seam in `crates/cubby-core` so both **Timetable Week** and ad-hoc **Lesson** **Bundles** render clean, A4 portrait, bilingual English/CJK printable prep guides—structured cleanly so Roadmap item #1 (*Printable 1-Page Daily / Weekly Plan & Sub Sheet*) can reuse the renderer later.

## Owned Files

- `crates/cubby-core/Cargo.toml` (add `pulldown-cmark`)
- `crates/cubby-core/src/vault/bundle/pdf_doc.rs` (new — structured document models, Markdown → escaped HTML helper, A4 print CSS, HTML builders for Timetable & Ad-hoc Bundles)
- `crates/cubby-core/src/vault/bundle/pdf_renderer.rs` (new — `BundlePdfRenderer` trait + deterministic `StubBundlePdfRenderer` for headless tests & `vault_test_bridge`)
- `crates/cubby-core/src/vault/bundle/mod.rs` (module exports only; do not rewrite ZIP export flow—that belongs to T3)
- `crates/cubby-core/src/vault/mod.rs` (re-export `BundlePdfRenderer` / `StubBundlePdfRenderer` as needed)

Do **not** touch `src-tauri/`, `crates/cubby-ffi/`, `ios/`, or `src/`.

## Requirements

1. **`BundlePdfRenderer` trait**:
   - `pub trait BundlePdfRenderer: Send + Sync { fn render_html_to_a4_pdf(&self, html: &str) -> Result<Vec<u8>, VaultError>; }`
   - Provide `StubBundlePdfRenderer` (deterministic, offline, zero OS calls) returning a valid minimal `%PDF-1.4` byte sequence that embeds the UTF-8 HTML payload (e.g., as a PDF comment or uncompressed stream) so headless Rust tests and Vitest (`vault_test_bridge`) can assert both valid PDF magic bytes (`%PDF-`) and exact rendered content without a GUI event loop.
   - Confirm `crates/cubby-core` still compiles cleanly with `--no-default-features` so `crates/cubby-ffi` stays unaffected.
2. **Markdown → HTML (`pulldown-cmark`)**:
   - Render headings, paragraphs, bold/italic, bullet/numbered lists, task lists, blockquotes, code spans/blocks, and horizontal rules.
   - Escape all raw HTML / inline HTML events (never pass raw `<script>`, `<iframe>`, or unescaped user text into the output).
3. **Reusable A4 Portrait HTML/CSS Template**:
   - `@page { size: A4 portrait; margin: ...; }` with clean print rules and `break-inside: avoid` on **Lesson** cards, **Asset** note blocks, and **Prop** groups; `break-after: avoid` on section/day headings.
   - System font stack supporting native English + Chinese (CJK): `"SF Pro Text", "SF Pro Display", "PingFang SC", -apple-system, BlinkMacSystemFont, sans-serif`.
   - Adult-facing, high-contrast scannable hierarchy with restrained purposeful color (ink/slate neutrals, subtle pill badges for **Themes**/**Tags**, soft hairline borders—nothing cute).
   - Running header/footer support (`Page X of Y` via CSS `@page` margin boxes / print metadata hooks compatible with macOS `WKWebView` / `NSPrintOperation`).
4. **Document Sections**:
   - **Timetable Week Bundle (`Weekly Prep Guide (YYYY-MM-DD).pdf`)**:
     1. *Weekly Timetable Overview*: week date range, optional Week Note, compact vertical day-by-day schedule (`Time | Slot | Plan & Files`) with **no forced page breaks between days**, read-only **Calendar Events** per day, **Days Off** with reasons, active **Slots** (time, label, `(No plan needed)`, freeform note, scheduled items with archive path or missing-file badge), optional Weekend **Calendar Events**, and **Unscheduled Tray** items.
     2. *Prop Checklist* (starts on a fresh page; **omitted** if no **Props** exist across included **Lessons**): square checkboxes (`☐`) grouped by **Lesson**, plus an **Unscheduled** section if unscheduled-only **Lessons** have **Props**.
     3. *Lesson & Asset Reference Sheets* (starts on a fresh page): per-**Lesson** cards (**Themes**/**Tags** pills, Markdown aims/notes, inline **Props**, notable linked **Asset** and **Asset Group** notes), plus standalone **Timetable** and **Unscheduled Tray** **Asset** / **Asset Group** notes when present.
   - **Ad-hoc Lesson Bundle (`Lesson Prep Guide (YYYY-MM-DD).pdf`)**:
     1. *Prop Checklist* (omitted if no **Props** exist across included **Lessons**).
     2. *Lesson & Asset Reference Sheets* (starts on a fresh page if Prop Checklist was rendered).
   - **Sharing boundary**: Never include **Prep Steps**, **Already Made**, **Todos** (`ADR-0013`), or **Lesson Reflections** (`ADR-0021`).

## Acceptance & Verification

- Unit tests in `crates/cubby-core` covering:
  - HTML escaping of hostile Markdown / titles (`<script>`, `&`, quotes) and CJK bilingual text preservation.
  - Prop Checklist omission when no **Props** exist vs. fresh-page inclusion when **Props** exist.
  - Timetable overview structure (no per-day page breaks, **Days Off**, read-only **Calendar Events**, **Unscheduled Tray**, archive paths & missing-file badges).
  - Ad-hoc Bundle structure (no Timetable overview).
  - `StubBundlePdfRenderer` returning valid `%PDF-` bytes.
- Run `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p cubby-core` and `npm run lint:changed`.
