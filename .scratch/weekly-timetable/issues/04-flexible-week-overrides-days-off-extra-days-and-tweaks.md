# 04: Flexible week overrides — Days Off, extra days & Slot/row tweaks

**What to build:** Make every constraint on an individual **Timetable Week** soft and non-destructive without touching the yearly **Schedule Template**. Teachers can mark any weekday in a week as a **Day Off** with an optional reason (such as *"National Day"*)—visually dimming that column while keeping already-placed items intact and draggable to other **Slots** or the **Unscheduled Tray**—temporarily enable an extra day for that week only (such as a Saturday make-up day, safely moving its items into the **Unscheduled Tray** if later turned off), override any single **Slot**'s label, displayed time, or *"no plan needed"* flag for that week only, and add, edit, reorder, or non-destructively hide and restore daily time rows for that week only.

**Blocked by:** 03 (Collapsible Library drawer, Unscheduled Tray & drag-and-drop scheduling)

**Status:** resolved

- [x] Every day column header on a **Timetable Week** lets the teacher toggle **Day Off** and enter/edit an optional reason (e.g., *"Public Holiday"*), lazily materializing the week if untouched and never altering the **Schedule Template** or other weeks.
- [x] Marking a day as **Day Off** dims the day column visually with its reason banner while keeping any pre-existing **Slot** items and freeform notes intact and draggable to active days or the **Unscheduled Tray** (never silently deleted).
- [x] A week-level **+ Extra Day** control lets the teacher temporarily activate an inactive weekday (such as Saturday or Sunday) for that **Timetable Week** only; toggling that extra day back off automatically moves any placed items from that day safely into the week's **Unscheduled Tray**.
- [x] Every **Slot** provides a subtle override popover to customize that single **Slot**'s label, displayed time (such as shifting Wednesday `10:30` to `11:00`, highlighted distinctly when overridden), or soft *"no plan needed"* state for that week only, plus a quick way to clear overrides back to the row default.
- [x] Week-level row controls let the teacher add a week-only time row (such as `15:00 · Parent Showcase`), edit a row's time/default label, reorder rows, and non-destructively hide a row for that week—with a compact control to restore any hidden rows along with their preserved items and notes.
- [x] All week-only overrides persist in the materialized **Timetable Week** snapshot (`ADR-0009`), reconcile through `GetVaultSnapshot` (`ADR-0005`), and leave the **Schedule Template** and all other **Timetable Weeks** completely unchanged.
- [x] Verified with Rust `Vault` / `VaultSession` override and non-destructive invariant tests (`TempDir`) plus full-stack Svelte integration tests backed by the real Rust stdio bridge (`MockDesktopShellAdapter`).

## Comments

- Resolved on integration branch `feat/weekly-timetable` (commit `e32cb93`; code-review refinements in `ea1123a`).
