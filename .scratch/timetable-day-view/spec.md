# Timetable Day View (macOS)

Status: resolved

## Goal

Provide a calm, focused single-day workspace inside the macOS **Timetable** that serves as Cubby's default launch view on Today—combining full chronological **Slot** planning parity with classroom-ready **Lesson** expansion, inline **Asset** quick actions, and a sticky **Prep Step** readiness rail.

## Design Summary

- **Default launch view**: Cubby opens directly to Today in **Timetable → Day View** (preserving macOS Dock-drop routing to **Inbox** and brand-new **Vault** setup).
- **View switcher & navigation**: `Week | Day` segmented tablist in the Timetable header, day-by-day prev/next navigation across week boundaries, `D`/`W` mode shortcuts, `T` for Today, and clicking a day header in Week View zooms directly into that day.
- **Pinned weekday readiness strip** (`TimetableDayStrip.svelte`): Shows active weekdays (Mon–Fri plus any extra Sat/Sun days in the **Timetable Week**), item counts, Today marker, and live readiness badges (Day Off, Ready, or remaining **Prep Steps** count).
- **Two-column desk layout** (`TimetableDayView.svelte`):
  - **Chronological Slots** (`TimetableDaySlotRow.svelte`): Clean timeline card with drag-and-drop placement (`TimetableDndController`), `+ Add` (`TimetableSlotPickerPopover`), inline **Slot** note editing, **Slot** overrides (`TimetableSlotOverridePopover`), compact collapsed `No plan needed` rows, remove-with-undo, Day Off banner, and weekend banner with 1-click "Preview Monday →".
  - **Expanded Lesson cards** (`TimetableDayLessonCard.svelte`): Expanded by default (with per-card collapse), showing **Theme** badge, **Tags**, safe Markdown `aimsMarkdown` (no raw HTML), latest **Lesson Reflection** snippet, quick `Reflect` modal trigger, inline **Props**, and all linked **Assets** and **Asset Groups** (loaded via batch `get_lesson_details` without touching iOS FFI or SQLite schema).
  - **Asset rows** (`TimetableDayAssetRow.svelte`): 1-click mutually exclusive inline audio playback, native macOS Quick Look trigger, inline text note preview, click-to-inspect **Asset**, **Already Made** badge, and live checkable **Prep Step** pills synced with the **Prep Checklist**.
- **Sticky right context rail** (`TimetableDayRail.svelte`):
  1. **Day Prep Steps** with `Remaining | All` filter, `done/total` counter, checkable pills, `Print X remaining`, and `Full week →` drawer link.
  2. **Calendar Events** (read-only, click opens inspector).
  3. **Day Props** aggregated across that day's **Lessons**.
  4. **Todos Due [Day]** (checkable, rendered only when at least one **Todo** is due; strictly outside **Prep Checklists** and **Bundles** per `ADR-0013`).
  5. **Unscheduled Tray** with drag-to-Slot and quick `+ Place` into the next open **Slot**.

## Components

- `src/lib/components/TimetableDayView.svelte`
- `src/lib/components/TimetableDayStrip.svelte`
- `src/lib/components/TimetableDaySlotRow.svelte`
- `src/lib/components/TimetableDayLessonCard.svelte`
- `src/lib/components/TimetableDayAssetRow.svelte`
- `src/lib/components/TimetableDayRail.svelte`
- `src/lib/utils/safeMarkdown.ts`
