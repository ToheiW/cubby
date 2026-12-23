# T3: Bundle ZIP Integration, Size Estimates & Rust Tests

Status: resolved
Blocked by: 01

## Goal

Wire `BundlePdfRenderer` and the T1 HTML/CSS builder into both ad-hoc **Lesson** and **Timetable Week** **Bundle** ZIP exporters in `crates/cubby-core`, replacing all five `.txt` files with the single root-level printable PDF, bumping nominal size estimates, enforcing fail-loud error cleanup, and updating Rust tests.

## Owned Files

- `crates/cubby-core/src/vault/bundle/mod.rs`
- `crates/cubby-core/src/vault/timetable/bundle.rs`
- `crates/cubby-core/src/vault/mod.rs` (if `Vault` holds or accepts `Arc<dyn BundlePdfRenderer>`)
- `crates/cubby-core/src/session/mod.rs` (hold `Arc<dyn BundlePdfRenderer>`, defaulting to `StubBundlePdfRenderer` in test/headless constructors and adding `with_pdf_renderer` for `src-tauri`)
- `crates/cubby-core/src/bin/vault_test_bridge.rs` (ensure bridge uses `StubBundlePdfRenderer`)
- Rust **Bundle** & **Timetable** tests under `crates/cubby-core/`

Do **not** touch `src-tauri/native/`, `crates/cubby-ffi/`, `ios/`, or `src/`.

## Requirements

1. **Replace all 5 `.txt` files with one root-level PDF**:
   - Remove generation of:
     - `00_Weekly_Timetable.txt`
     - `00_Weekly_Prop_Checklist.txt`
     - `00_Lesson_Notes.txt`
     - `00_Group_Notes.txt`
     - `00_Asset_Notes.txt`
   - Emit exactly one root-level PDF in the ZIP:
     - **Timetable Week Bundle:** `Weekly Prep Guide (<week_start_YYYY-MM-DD>).pdf`
     - **Ad-hoc Lesson Bundle:** `Lesson Prep Guide (<export_date_YYYY-MM-DD>).pdf`
   - Preserve all existing **Asset** file/folder layout rules (`01_<Lesson>/`, `<Asset_Group>/`, `Timetable_Assets/`, `Unscheduled_Assets/`), Windows-safe sanitization, chronological deduplication, exclusion of **Days Off** / hidden rows, inclusion of **Unscheduled Tray**, zero `__MACOSX`/`.DS_Store`, and missing-asset warnings.
   - Note: Text-only **Assets** and **Asset**/**Asset Group** notes now live inside the unified PDF; do not emit empty folders solely for text-only items if no file-backed **Assets** belong in that folder (or keep consistent with existing empty-folder rules—verify and document in tests).
2. **Fail Loudly on PDF Render Error**:
   - If `BundlePdfRenderer::render_html_to_a4_pdf` returns `Err(...)` or empty/non-PDF bytes, abort export immediately, delete any partial `.zip` file on disk, and return `Err(...)`. Never fall back to `.txt`.
3. **Update Nominal Size Estimates**:
   - Bump nominal overhead constants in `bundle/mod.rs` / `timetable/bundle.rs` to reflect a single PDF (e.g., base PDF overhead + per-Lesson nominal bytes) while keeping WeChat size tiers (`< 100 MB` green, `100–200 MB` amber, `> 200 MB` red) accurate.
4. **Preserve Sharing Boundary**:
   - Confirm **Prep Steps**, **Already Made**, **Todos** (`ADR-0013`), and **Lesson Reflections** (`ADR-0021`) never appear in the rendered PDF HTML.

## Acceptance & Verification

- Update and expand Rust tests in `crates/cubby-core` covering:
  - Ad-hoc **Bundle** ZIP contains `Lesson Prep Guide (YYYY-MM-DD).pdf` and **zero** `.txt` entries; verifies PDF content (Lessons, Themes/Tags, Markdown notes, Props, Asset/Group notes) and missing-asset warnings.
  - **Timetable Week** **Bundle** ZIP contains `Weekly Prep Guide (YYYY-MM-DD).pdf` and **zero** `.txt` entries; verifies Timetable overview, **Days Off**, read-only **Calendar Events** (weekday + weekend), **Unscheduled Tray**, Props checklist, and exclusion of **Todos**, **Prep Steps**, **Already Made**, and **Lesson Reflections**.
  - Prop Checklist section is omitted when no **Props** exist.
  - Failing `BundlePdfRenderer` mock deletes the partial `.zip` file and returns `Err` without falling back to `.txt`.
- Run `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p cubby-core` and `npm run lint:changed`.
