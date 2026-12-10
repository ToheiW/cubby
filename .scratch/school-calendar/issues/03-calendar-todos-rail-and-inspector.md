# 03: Calendar Todos rail, inline capture, and Todo inspector

**What to build:** Deliver the persistent collapsible right-hand **Todos** rail, zero-modal inline **Todo** capture, manual drag-reorder, completion undo toasts, inline grid check-off synchronization, responsive `<1024px` rail auto-collapse, and the right-edge **Todo** inspector drawer so teachers can effortlessly manage non-prep **Todos** alongside their school calendar.

**Blocked by:** 02: Calendar Month/Upcoming views and Calendar Event flows

**Status:** ready-for-agent

- [ ] Right-hand **Todos** rail pins an inline quick-add composer at the top (`Add a todo…`, optional compact due-date chip, optional linked-**Calendar Event** chip, `Enter` to save immediately with zero modal) and shows a helpful teaching prompt when empty.
- [ ] Open **Todos** are grouped cleanly into **Overdue** (restrained semantic warning date text), **Upcoming** (ascending by due date with manual drag-reorder inside same-day ties), and **No Date** (manual drag-reorder persisted via `reorder_calendar_todos`), with completed **Todos** tucked into a collapsed **Completed (N)** disclosure supporting uncheck, individual delete, and *"Clear completed"*.
- [ ] Each **Todo** row supports one-click completion toggle (from the rail, the **Month** grid, or the **Calendar Event** inspector) with immediate feedback, `aria-live="polite"` announcement, and a reversible undo toast; clicking a linked **Calendar Event** chip opens that event's inspector, while clicking the row body opens the **Todo** inspector.
- [ ] Right-edge **Todo** inspector drawer (`lv-drawer-right-enter`) lets teachers edit title, completion state, explicit `dueDate` (with clear), `eventId` link (with clear and jump-to-event), notes, and delete the **Todo**—enforcing that undated linked **Todos** never auto-inherit the event's date onto the **Month** grid.
- [ ] Below `1024px` container width, the **Todos** rail automatically collapses into a toggleable slide-over drawer so the 7-column **Month** grid stays uncramped, and live external `vault.db` refreshes preserve clean UX without losing state.
- [ ] Rust-backed Vitest + Testing Library integration tests cover inline capture (dated, undated, event-linked), grouping/overdue states, manual reorder persistence, check-off + undo toast + clear completed, Month-grid inline check-off & visibility toggle, Todo inspector editing, and live-sync refresh.
