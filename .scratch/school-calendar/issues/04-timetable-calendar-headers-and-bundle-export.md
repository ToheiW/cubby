# 04: Timetable read-only Calendar Event headers and Bundle export

**What to build:** Surface **Calendar Events** passively inside **Timetable** day headers (and weekend week-header notes when applicable) with one-click navigation back to **Calendar**, and include each Mon–Sun week's **Calendar Events** in `00_Weekly_Timetable.txt` when exporting a **Timetable Week** as a **Bundle**—while strictly preserving `ADR-0009` lazy week snapshots, `ADR-0012` **Prep Checklist** separation, and `ADR-0013` read-only boundaries.

**Blocked by:** 01: Calendar Vault foundation, IPC contract, and workspace shell

**Status:** ready-for-agent

- [ ] **Timetable** day headers render compact read-only tinted **Calendar Event** pills directly beneath the date on days that have overlapping **Calendar Events** (showing swatch dot, optional `HH:MM` start time, truncated title with full details on tooltip), and render nothing extra on weeks without events.
- [ ] When a **Calendar Event** falls on a Saturday or Sunday of the displayed **Timetable Week** and that weekend day is not an active column in the week, **Timetable** displays a quiet single-line weekend event note in the week header so weekend school events stay visible during weekly planning.
- [ ] Clicking any **Calendar Event** pill in **Timetable** navigates directly to the **Calendar** workspace on that event's month with its inspector drawer open.
- [ ] Displaying **Calendar Events** in **Timetable** never mutates **Timetable** day-off overrides, never materializes untouched future **Timetable Weeks**, and never mixes **Todos** into **Timetable** or **Prep Checklist**.
- [ ] Exporting a **Timetable Week** as a **Bundle** includes that Mon–Sun week's **Calendar Events** (including multi-day spans and weekend events) in `00_Weekly_Timetable.txt`, while excluding **Todos** completely from **Bundles**.
- [ ] Rust unit tests verify `00_Weekly_Timetable.txt` output for single-day, multi-day, weekend, and no-event weeks (plus zero **Todo** leakage), and Rust-backed Vitest tests verify **Timetable** day-header pills, weekend note, click-to-Calendar navigation, and untouched week/Prep Checklist isolation.
