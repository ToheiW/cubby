# 05: Apply current schedule sync & Copy from previous week

**What to build:** Deliver the two week-level workflow accelerators that make multi-week and mid-year planning effortless: (1) detecting when the live **Schedule Template** differs from an already-materialized **Timetable Week** and offering an opt-in **"Apply current schedule"** sync action that updates matching rows/defaults while safely moving items from any removed rows or removed weekdays into the **Unscheduled Tray**, and (2) **"Copy from previous week"** so teachers can quickly bring forward last week's recurring **Lessons**, **Assets**, **Asset Groups**, **Slot** freeform notes, and **Unscheduled Tray** items into the current week without copying last week's one-off **Day Off** flags.

**Blocked by:** 04 (Flexible week overrides — Days Off, extra days & Slot/row tweaks)

**Status:** resolved

- [x] `GetVaultSnapshot` reports `templateDiffers` for materialized **Timetable Weeks** whose structure has drifted from the current **Schedule Template**, displaying a non-intrusive **"Schedule changed — Apply current schedule"** banner/button in the week header (never auto-overwriting a planned week).
- [x] Triggering **"Apply current schedule"** updates the materialized week's active weekdays, daily time rows, and default **Slot** labels/hints from the current **Schedule Template**: matching existing rows by their source template row linkage preserves placed items, freeform notes, and explicit per-**Slot** overrides, inserts any newly added template rows, and preserves existing week-level **Day Off** flags, extra days, and week notes.
- [x] When **"Apply current schedule"** removes a template row or removes a non-extra weekday that still contains scheduled items, all affected items are moved automatically and safely into that week's **Unscheduled Tray** (never silently deleted).
- [x] `GetVaultSnapshot` reports `previousWeekHasContent` based on the immediately preceding Monday (`week_start_date - 7 days`), enabling the **"Copy from previous week"** header button whenever the prior week has scheduled items, **Slot** freeform notes, or **Unscheduled Tray** items (and disabling it cleanly when the prior week is empty).
- [x] Triggering **"Copy from previous week"** lazily materializes the target week if untouched, copies the previous week's placed **Lessons**, **Assets**, **Asset Groups**, and **Slot** freeform notes into matching rows (overflowing any items whose source row has no match in the target week into the **Unscheduled Tray**), copies the prior week's **Unscheduled Tray** items, and intentionally omits prior **Day Off** flags and reasons.
- [x] Both actions run atomically inside SQLite transactions, reconcile via `GetVaultSnapshot` (`ADR-0005`), and keep generated `tauri-specta` bindings in sync (`ADR-0004`).
- [x] Verified with Rust `Vault` / `VaultSession` template-sync and copy-week invariant tests (`TempDir`) plus full-stack Svelte integration tests backed by the real Rust stdio bridge (`MockDesktopShellAdapter`).

## Comments

- Resolved on integration branch `feat/weekly-timetable` (commit `b664a04`; code-review refinements in `ea1123a`).
