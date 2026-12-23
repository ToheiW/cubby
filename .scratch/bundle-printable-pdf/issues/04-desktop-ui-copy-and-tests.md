# T4: Desktop UI Copy & Rust-Backed Vitest Updates

Status: resolved
Blocked by: 03

## Goal

Update Desktop Svelte 5 **Bundle** UI copy to reflect the unified printable PDF prep guide and update all Rust-backed Vitest suites (`vault_test_bridge`) to assert on the new PDF archive structure and zero `.txt` files.

## Owned Files

- `src/lib/components/TimetableExportBar.svelte`
- `src/lib/components/BundleDrawer.svelte` (check export summary / error banner copy)
- `src/App.test.ts`
- `src/timetableBundleExport.test.ts`
- `src/timetableCalendarHeaders.test.ts`

Do **not** touch `crates/`, `src-tauri/`, or `ios/`.

## Requirements

1. **Desktop UI Copy (`GLOSSARY.md` compliant)**:
   - Update `src/lib/components/TimetableExportBar.svelte`:
     - Export summary line (currently `'Prop checklist & weekly overview included'`): update to clearly reflect the unified printable PDF (e.g., `'Printable Weekly Prep Guide PDF included'`).
     - Props preview popover footer (currently `'Checkable boxes appear on the printable Prop checklist inside your exported Bundle.'`): keep accurate to the printable PDF prep guide inside the exported **Bundle**.
   - Check `src/lib/components/BundleDrawer.svelte` to ensure export success/error messaging surfaces PDF render errors cleanly and uses canonical `GLOSSARY.md` terms.
2. **Update Rust-Backed Vitest Suites**:
   - `src/App.test.ts`:
     - Update ad-hoc **Bundle** and **Asset Group** ZIP export assertions to expect `Lesson Prep Guide (YYYY-MM-DD).pdf` at ZIP root and **zero** `.txt` files (`00_Weekly_Prop_Checklist.txt`, `00_Lesson_Notes.txt`, `00_Group_Notes.txt` removed), while verifying **Asset** files and **Asset Group** subfolders remain intact and inspecting the deterministic stub PDF payload for expected **Lesson**/**Prop**/**Asset Group** content.
   - `src/timetableBundleExport.test.ts`:
     - Update Timetable Week **Bundle** ZIP assertions to expect `Weekly Prep Guide (YYYY-MM-DD).pdf` and **zero** `.txt` files, verifying Timetable overview, **Days Off**, **Prop** checklist, **Unscheduled Tray**, and **Asset** notes in the PDF payload, plus updated UI copy assertions.
   - `src/timetableCalendarHeaders.test.ts`:
     - Update the test verifying weekday & weekend **Calendar Events** (and **Todo** exclusion) in exported weekly **Bundles** to inspect `Weekly Prep Guide (YYYY-MM-DD).pdf` instead of `00_Weekly_Timetable.txt`.

## Acceptance & Verification

- Run `npm run check`, `npm test`, and `npm run lint:changed` — all passing with zero errors.
