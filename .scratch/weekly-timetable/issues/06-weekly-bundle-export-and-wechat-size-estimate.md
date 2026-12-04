# 06: Weekly Bundle export & live WeChat size estimate

**What to build:** Connect the **Timetable** directly to weekly **Bundle** export while keeping the existing ad-hoc **Bundle** drawer intact for manual library exports. Every **Timetable Week** header displays a live deduplicated WeChat size tier indicator (`green` / `amber` / `red`), missing-file warnings, a subtle skipped-item notice when items sit on a **Day Off** or hidden row, and a one-click **"Export Week as Bundle"** button. Exporting generates `Week_Prep_<week-monday-YYYY-MM-DD>.zip` in Downloads (auto-suffixed on collision) and reveals it in Finder, packaging deduplicated scheduled **Lessons**, directly scheduled standalone **Assets** and **Asset Groups** in `Timetable_Assets/`, **Unscheduled Tray** backup items in `Unscheduled_Assets/`, consolidated checkable **Props** in `00_Weekly_Prop_Checklist.txt`, and a human-readable weekly overview in `00_Weekly_Timetable.txt`.

**Blocked by:** 04 (Flexible week overrides — Days Off, extra days & Slot/row tweaks)

**Status:** resolved

- [x] The existing ad-hoc manual **Bundle** drawer and its export behavior remain completely intact when browsing **Lessons** in the library views.
- [x] `GetVaultSnapshot` returns a live deduplicated `BundleSizeEstimate` (total bytes, asset count, and missing-file warnings) plus `excludedInactiveItemCount` (items currently on **Days Off** or hidden rows) for the active **Timetable Week**, rendered in the **Timetable** header with the existing WeChat size tier bar (`green` < 100 MB, `amber` 100–200 MB, `red` > 200 MB) and a subtle skipped-item count notice whenever inactive items exist.
- [x] Clicking **"Export Week as Bundle"** writes `Week_Prep_<week_start_monday_YYYY-MM-DD>.zip` (disambiguated `-2`, `-3`, … on collision) using existing Windows-safe filename sanitization and CRLF (`\r\n`) plain text formatting, then reveals the generated archive in Finder via `DesktopShellAdapter`.
- [x] Export includes all items in visible **Slots** on active non-**Day Off** days plus all **Unscheduled Tray** items, and excludes items sitting on **Days Off** or hidden rows.
- [x] Repeated **Lessons**, standalone **Assets**, and **Asset Groups** across multiple **Slots** and/or the **Unscheduled Tray** are deduplicated so each file or folder is packaged only once (first chronological scheduled appearance wins) while `00_Weekly_Timetable.txt` still lists each item in every **Slot** where it is scheduled.
- [x] Archive structure matches the agreed layout:
  - `00_Weekly_Timetable.txt` listing the week date range, optional week note, every active day (explicitly showing **Days Off** and their reasons), chronological visible **Slots** with effective times, effective labels, freeform notes, and item references, followed by an `Unscheduled` section;
  - `00_Weekly_Prop_Checklist.txt` listing checkable `[ ]` **Props** for included scheduled **Lessons** followed by an `Unscheduled` section for unscheduled-only **Lessons**;
  - `01_<Sanitized_Lesson_Title>/`, `02_.../` for scheduled **Lessons** in chronological first-appearance order using existing `00_Lesson_Notes.txt`, direct **Asset**, and **Asset Group** subfolder conventions;
  - `Timetable_Assets/` for deduplicated directly scheduled standalone **Assets** and **Asset Groups** (with text-only **Assets** and **Asset** notes compiled into `Timetable_Assets/00_Asset_Notes.txt`);
  - `Unscheduled_Assets/` for **Unscheduled Tray** items not already exported in scheduled **Slots** (numbered **Lesson** subfolders for unscheduled-only **Lessons**, standalone **Assets**, **Asset Group** subfolders, and `Unscheduled_Assets/00_Asset_Notes.txt` for text-only **Assets** and notes).
- [x] Missing file-backed **Assets** are skipped safely without failing the zip and surfaced in both the live estimate and `BundleExportResult.missingAssets`.
- [x] Verified with Rust `Vault` / `Bundle` unit tests (`TempDir`, inspecting zip entries, CRLF formatting, deduplication, and Day-off exclusion) plus full-stack Svelte integration tests backed by the real Rust stdio bridge, `MockDesktopShellAdapter`, and real zip verification helpers.

## Comments

- Resolved on integration branch `feat/weekly-timetable` (commit `0ba0844`, merged in `e7646cb`; code-review refinements in `ea1123a`).
