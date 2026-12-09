# 04: Timetable Glanceable Readiness Badges, Item Chip Indicators & Collapsible Weekly Prep Checklist Drawer

**What to build:** Surface weekly prep readiness directly on the **Timetable** workspace with day-header readiness pills, subtle item-chip indicators with tooltips of remaining **Prep Steps**, and a collapsible Weekly **Prep Checklist** drawer grouped by day + **Unscheduled** section with filters, one-click checkboxes, **Already Made** toggle, per-week one-off step adjustments, and **Print remaining** actions for individual days and the whole week.

**Blocked by:** 03: Frontend Asset Prep Settings, Print Batch Pre-Filtering & Auto-Mark Print Sync

**Status:** resolved

## Acceptance Criteria

- [x] Day-header readiness pills in `src/lib/components/TimetableWorkspace.svelte`:
  - Every active (non-**Day Off**) day header that has at least one printable **Asset** displays a compact clickable readiness pill:
    - `Ready` (calm emerald pill with check icon) when `daySummary.isReady` is true.
    - Remaining count summary (e.g., `2 to print`, `2 to print · 1 prep`, or `2 prep`) when steps remain.
  - **Days Off** do not show remaining counts or readiness pills.
  - Clicking a day's readiness pill opens the collapsible Weekly **Prep Checklist** drawer pre-filtered to that day.
  - Add a **Prep Checklist** toggle button in the **Timetable** top toolbar showing the week's overall remaining count badge (or `Ready` check when complete).
- [x] Item-chip readiness indicators & tooltips in `src/lib/components/TimetableItemChip.svelte`, `src/lib/components/TimetableSlotCard.svelte`, and `src/lib/components/TimetableUnscheduledTray.svelte`:
  - Pass `PlacementPrepSummary` (from `timetable.prepChecklist.placements`) down to each `TimetableItemChip`.
  - When `printableAssetCount > 0`, render a subtle, low-noise status indicator (ready check vs remaining prep indicator) that does not crowd the chip layout.
  - Attach an accessible `title` / tooltip listing the exact remaining **Prep Steps** (for single **Assets**, e.g. *"Remaining: Print, Laminate"*; for **Lessons** / **Asset Groups**, listing remaining **Asset** names and their remaining steps; when ready, *"Ready to teach"* or *"Already made"*).
  - Non-printable items (`printableAssetCount === 0`) show no prep indicator.
- [x] Build collapsible `src/lib/components/TimetablePrepDrawer.svelte` and mount it in `src/lib/components/TimetableWorkspace.svelte` (matching `TimetableLibraryDrawer.svelte`'s drawer ergonomics, keyboard accessibility, and focus management):
  - Header showing week readiness summary, close button, and a **Print remaining** button for the whole week (disabled when `remainingPrintCount === 0`, opens `PrintBatchModal` with `{ kind: 'timetableWeek', weekStartDate, includeUnscheduled: true }`).
  - Filter controls:
    - Status segmented toggle: **Still to do** (default) vs **All**.
    - Scope/day filter chips: **All days**, each active non-**Day Off** day, and **Unscheduled** (when unscheduled printable **Assets** exist).
  - Grouped sections:
    - One section per active non-**Day Off** day (with day name, date, remaining badge, and a per-day **Print remaining** button opening `PrintBatchModal` for that day).
    - Dedicated **Unscheduled** section for printable **Assets** in the **Unscheduled Tray** (retaining progress when dragged into a **Slot**).
  - Per-**Asset** checklist row:
    - Clickable **Asset** title (opens `AssetInspectorDrawer`), kind badge, and context hint if shared across multiple days/slots.
    - One-click **Prep Step** checkboxes (toggling via `toggleWeeklyPrepStep` with immediate UI update; disabled/badged when satisfied by **Already Made**).
    - Explicit **Already Made** toggle button (`setAssetAlreadyMade`).
    - Lightweight per-week adjustment control (`+ Step` to add a one-off week step, plus ability to skip/restore a default step for this week via `updateWeeklyAssetPrepSteps`).
  - Empty states: celebratory *"All prepped for this week!"* when **Still to do** filter has 0 remaining items; helpful empty state when no printable **Assets** are scheduled.
- [x] Add real-Rust-backed Vitest tests verifying day-header pills, **Day Off** exclusion, item-chip indicators & tooltips, opening/filtering the Weekly **Prep Checklist** drawer, toggling **Prep Steps** and **Already Made**, adding a one-off week step, triggering **Print remaining** for a day and for the week, and preserving checkmarks when moving an **Asset** from the **Unscheduled Tray** to a **Slot**.
- [x] `npm run check` and targeted Vitest suites pass.

## Comments

- **Resolved**: Implemented in `#11`, reviewed in two-axis Neon High code review (`#14`, `#15`), and frontend review fixes landed in `#23`.
