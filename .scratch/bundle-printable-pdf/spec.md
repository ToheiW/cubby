# Bundle Printable PDF Upgrade

Status: resolved

**Platforms Touched:** Rust (`crates/cubby-core`, `src-tauri` native macOS `WKWebView` Objective-C adapter), Desktop (`src/` Svelte 5 UI copy & Vitest tests)
**FFI / iOS Impact:** None (`crates/cubby-ffi` and `ios/` untouched; `BundlePdfRenderer` trait seam keeps `cubby-core` cross-platform)
**Schema Impact:** None (`vault.db` unchanged)
**ADRs:** `ADR-0022` (new), honoring `ADR-0002`, `ADR-0004`, `ADR-0006`, `ADR-0009`, `ADR-0010`, `ADR-0012`, `ADR-0013`, `ADR-0021`

---

## 1. Problem & Goal

Today, exporting a **Timetable Week** or ad-hoc **Lesson** **Bundle** `.zip` produces up to five plain-text CRLF files (`00_Weekly_Timetable.txt`, `00_Weekly_Prop_Checklist.txt`, `00_Lesson_Notes.txt`, `00_Group_Notes.txt`, and `00_Asset_Notes.txt`). On a Windows school PC, teachers have to open and print multiple separate `.txt` files with raw Markdown syntax, weak visual hierarchy, and no print pagination.

Upgrade both **Timetable Week** and ad-hoc **Lesson** **Bundle** exports to replace all five generated `.txt` files with a single, clean, A4 portrait printable PDF at the `.zip` root—designed for scannable classroom use and sharing with colleagues—while structuring the pure-Rust HTML/CSS builder and `BundlePdfRenderer` seam so Roadmap item #1 (*Printable 1-Page Daily / Weekly Plan & Sub Sheet*) can reuse them later.

---

## 2. Settled Design Decisions

### Scope & Filenames
- **In scope:** Both **Timetable Week Bundle** (`ExportTimetableWeekBundle`) and **Ad-hoc Lesson Bundle** (`ExportBundleZip`) exports.
- **Single unified PDF, zero `.txt` files:** Replace all 5 generated `.txt` files (`00_Weekly_Timetable.txt`, `00_Weekly_Prop_Checklist.txt`, `00_Lesson_Notes.txt`, `00_Group_Notes.txt`, `00_Asset_Notes.txt`) with one root-level PDF alongside the existing **Asset** files and folders (`01_<Lesson>/`, `<Asset_Group>/`, `Timetable_Assets/`, `Unscheduled_Assets/`).
- **Human-friendly PDF filenames (at ZIP root):**
  - **Timetable Week Bundle:** `Weekly Prep Guide (YYYY-MM-DD).pdf` (using the week's Monday ISO date)
  - **Ad-hoc Lesson Bundle:** `Lesson Prep Guide (YYYY-MM-DD).pdf` (using the export date)
- **Out of scope:** Standalone 1-page Daily/Weekly Plan & Sub Sheet UI or `cubby-print` direct print action (Roadmap #1), iOS **Bundle** export, MCP **Bundle** export (`ADR-0010`), and `.txt` fallback.

### Sharing Boundary (Colleague-Safe)
- Exported **Bundles** are strictly for sharing and classroom delivery.
- **Included:** **Timetable Week** schedule overview, week note, read-only **Calendar Events** (weekday + weekend), **Days Off** with reasons, active **Slots** (effective time, label, freeform note, scheduled items with archive paths or missing-file badges), **Unscheduled Tray** items, checkable **Props**, **Lesson** **Themes**/**Tags** pills, Markdown-rendered **Lesson** aims/notes, and **Asset** / **Asset Group** notes (including text-only **Assets**).
- **Explicitly excluded:** Personal preparation and reflection state — **Prep Steps**, **Already Made**, **Todos** (`ADR-0013`), and **Lesson Reflections** / **Class Pulse** (`ADR-0021`).

### Paper Size, Structure & Pagination (A4 Portrait)
All documents render to **A4 Portrait** (`595.28 × 841.89` pt / `210mm × 297mm`) with running header/footer (`Page X of Y`):
1. **Section 1 — Weekly Timetable Overview** *(Timetable Week Bundles only)*:
   - Compact vertical day-by-day schedule (`Time | Slot | Plan & Files`) with **no forced page breaks between days** (targeting ~1–2 pages total).
   - Header showing week date range and optional Week Note.
   - Read-only **Calendar Events** on each day and optional **Weekend Calendar Events** section.
   - **Days Off** clearly marked with their reason (inactive items remain excluded from the ZIP and PDF, matching `ADR-0009`).
   - Active **Slots** showing effective time, label, `(No plan needed)` when set, optional freeform note, and scheduled items (`Lesson`, `Asset`, `Asset (Text)`, `Asset Group`) with deterministic archive paths or missing-file badges.
   - **Unscheduled Tray** items listed at the bottom of the overview when present.
2. **Section 2 — Prop Checklist** *(starts on a fresh page; omitted entirely if no Props exist across included Lessons)*:
   - Pen-friendly square checkboxes (`☐`) grouped by **Lesson** (and an **Unscheduled** subgroup for Timetable **Bundles** when unscheduled-only **Lessons** have **Props**).
3. **Section 3 — Lesson & Asset Reference Sheets** *(starts on a fresh page)*:
   - One structured card/block per included **Lesson** (with `break-inside: avoid` on compact blocks/cards so headings never orphan), displaying **Lesson** title, **Theme** & **Tag** pills, Markdown-rendered aims/notes (`pulldown-cmark`, raw HTML escaped for safety), inline **Props**, and notable linked **Asset** / **Asset Group** notes (including text-only **Assets** and member **Asset** notes).
   - Standalone **Timetable** and **Unscheduled Tray** **Asset** / **Asset Group** notes rendered when present (replacing `00_Asset_Notes.txt` and standalone `00_Group_Notes.txt`).

### Visual Style & Bilingual Typography
- **Hierarchy first:** Clean, adult-facing, high-contrast scannable hierarchy designed for school printers.
- **Restrained purposeful color:** Subtle, purposeful accent tones (e.g., muted slate/ink typography, understated pill badges, soft borders/tints) suitable for school color printers—nothing cute or decorative.
- **Native English + Chinese (CJK):** System font stack prioritizing `"SF Pro Text", "SF Pro Display", "PingFang SC", -apple-system, sans-serif` (zero bundled fonts).
- **Pagination hygiene:** Running header/footer with `Page X of Y`, `break-inside: avoid` on **Lesson**/**Asset** cards and day headers (`break-after: avoid`), clean table/list wrapping for long CJK or Windows filenames.

### Architecture & Error Handling (`ADR-0022`)
- **`crates/cubby-core`:**
  - Add `pulldown-cmark` to `crates/cubby-core/Cargo.toml` for safe Markdown → HTML conversion (escaping raw HTML tags/scripts).
  - Create a reusable pure-Rust document builder module (e.g. `crates/cubby-core/src/vault/bundle/pdf_doc.rs`) producing self-contained HTML + CSS from structured **Bundle** document models (designed so Roadmap #1 can add Daily/Sub Sheet layouts later).
  - Define `pub trait BundlePdfRenderer: Send + Sync { fn render_html_to_a4_pdf(&self, html: &str) -> Result<Vec<u8>, VaultError>; }` plus a deterministic stub renderer for headless tests and `vault_test_bridge`.
  - Bump nominal bundle size estimate constants to reflect PDF overhead (still negligible relative to 100/200 MB WeChat tiers).
- **`src-tauri`:**
  - Implement a native macOS `WKWebView` Objective-C bridge (`src-tauri/native/webkit_pdf_macos.m`, compiled in `src-tauri/build.rs` with `WebKit` linked) exposed to Rust as `MacOsWebKitPdfRenderer: BundlePdfRenderer`.
  - Uses offscreen `WKWebView` on the main thread, fail-closed `WKNavigationDelegate` (blocks external network loads), waits for `document.fonts.ready` + 2× `requestAnimationFrame`, and captures multi-page A4 portrait PDF bytes with running header/footer (`Page X of Y`) via `NSPrintOperation` (`NSPrintSaveJob` writing to a unique temp file outside the **Vault**, read into `Vec<u8>` and cleaned up immediately).
  - Wire `MacOsWebKitPdfRenderer` into `VaultSession::new(...)` in `src-tauri/src/lib.rs`.
- **Fail loudly:** If `BundlePdfRenderer::render_html_to_a4_pdf` fails (or returns empty/invalid PDF bytes), abort export, delete any partial `.zip` file, and return a clear `VaultError` surfaced in the desktop UI. Never fall back to `.txt`.

---

## 3. Tickets

Implementation is split into 4 non-overlapping tickets under `.scratch/bundle-printable-pdf/issues/`:

1. **[`01-core-html-pdf-builder-and-trait.md`](issues/01-core-html-pdf-builder-and-trait.md)** (`T1`): Pure-Rust HTML/CSS document builder (`pulldown-cmark`), A4 print styling, `BundlePdfRenderer` trait, and deterministic test stub in `crates/cubby-core`.
2. **[`02-macos-webkit-pdf-adapter.md`](issues/02-macos-webkit-pdf-adapter.md)** (`T2`): Native macOS `WKWebView` Objective-C A4 PDF adapter in `src-tauri` + `build.rs` wiring + `VaultSession` injection.
3. **[`03-bundle-zip-integration-and-tests.md`](issues/03-bundle-zip-integration-and-tests.md)** (`T3`, blocked by `01`): Integrate `BundlePdfRenderer` into ad-hoc & Timetable **Bundle** ZIP exporters, remove all 5 `.txt` outputs, update size estimates, fail-loud cleanup, and Rust tests in `crates/cubby-core`.
4. **[`04-desktop-ui-copy-and-tests.md`](issues/04-desktop-ui-copy-and-tests.md)** (`T4`, blocked by `03`): Update Desktop Svelte 5 UI copy (`BundleDrawer.svelte`, `TimetableExportBar.svelte`) and Rust-backed Vitest suites (`App.test.ts`, `timetableBundleExport.test.ts`, `timetableCalendarHeaders.test.ts`).
