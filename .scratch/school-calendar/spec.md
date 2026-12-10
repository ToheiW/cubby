# School Calendar & Non-Prep Todos — Specification

Status: ready-for-agent

## Problem Statement

Teachers planning their school year in **Cubby** already use **Timetable** for weekly lesson-slot grids and **Prep Checklist** for physical printable **Asset** preparation (*Print*, *Laminate*, *Cut*). However, school life also includes broader date-anchored happenings—such as *Christmas Performance*, *Spirit Week*, *Parent–Teacher Conferences*, *Field Trips*, and *Staff Meetings*—plus actionable non-prep **Todos** like sending permission slips, ordering costumes, buying stage tinsel, or submitting report card comments. Today, **Cubby** has no dedicated **Calendar** workspace for multi-week/monthly school happenings or non-prep **Todos**, forcing teachers to track them in separate apps, miss upcoming events while planning a **Timetable Week**, or misuse weekly notes and **Prep Steps** for unrelated administrative tasks. Nor can they ask an AI assistant via `lesson-vault-mcp` to turn a school email into upcoming **Calendar Events** and linked **Todos**.

## Solution

Add a local-first **Calendar** workspace inside the **Vault** (persisted in `vault.db`, participating in live snapshot sync per `ADR-0005`, and exposed via `lesson-vault-mcp` per `ADR-0010`) following `GLOSSARY.md` and `ADR-0013`:

- **Two distinct lightweight entities**:
  - **Calendar Event**: A non-recurring school occurrence anchored to an inclusive date range (`startDate`–`endDate`, single-day or multi-day), all-day by default with optional `startTime`/`endTime` (`HH:MM`), curated swatch color (reusing the existing 10-color palette), and optional freeform notes. Not checkable and not linked to **Themes**, **Lessons**, **Assets**, or **Asset Groups**.
  - **Todo**: A non-recurring checkable action item outside weekly **Asset** **Prep Steps**, carrying a required title, optional notes, optional explicit `dueDate`, optional `eventId` link to a **Calendar Event**, `completedAt`, and `sortOrder`. Additive-friendly relational schema so optional fields (such as priority or custom color) can be added cleanly later.
- **Explicit linked-Todo invariants**:
  - Deleting a **Calendar Event** unlinks its **Todos** by default (`eventId` becomes `null`, preserving them as standalone **Todos**), while offering an explicit opt-in option to delete linked **Todos** alongside the event.
  - A linked **Todo** without a `dueDate` remains undated (visible in the event's linked-todos section and in the *No Date* group with an event badge), never auto-inheriting the event's date onto the month grid.
  - Rescheduling a **Calendar Event** leaves explicit **Todo** due dates untouched.
- **Calendar UI (Cubby macOS Operate world)**:
  - Dedicated top-level **Calendar** sidebar workspace (alongside **Inbox** and **Timetable**), with a quiet badge showing overdue + due-today open **Todos** when greater than zero.
  - Calendar-led split workspace: Monday-start **Month** grid + **Upcoming** chronological agenda toggle on the left, persistent collapsible right **Todos** rail (pinned inline quick-add bar, Overdue / Upcoming / No Date / collapsed Completed groups, manual drag-reorder within No Date and same-day ties), anchored quick-add event popover (triggered by day `+` or dragging across consecutive days for multi-day spans), anchored `+N more` day-overflow popover with *"Open week in Timetable"*, and a right-edge slide-over inspector drawer for **Calendar Events** (including inline linked-**Todos** management and event duplication) and **Todos**.
  - Strict visual separation on the Month grid: **Calendar Events** render as tinted spanning ribbons/pills; dated **Todos** render below them as compact neutral checkable rows with a tiny color dot when linked to an event (with a toolbar toggle to show/hide grid todos).
- **Read-only Timetable & Bundle integration**:
  - **Timetable** displays matching **Calendar Events** as compact read-only tinted pills in day headers (clicking jumps to that event in **Calendar**), plus a quiet weekend note in the week header when an event falls on an inactive Saturday or Sunday. **Calendar Events** never auto-mutate **Timetable** day-off overrides or materialize untouched **Timetable Weeks**, and **Todos** never mix into **Prep Checklist**.
  - Exporting a **Timetable Week** as a **Bundle** lists that Mon–Sun week's **Calendar Events** in the weekly overview text file (`00_Weekly_Timetable.txt`), while keeping **Todos** out of **Bundles**.
- **MCP automation (`lesson-vault-mcp`)**:
  - Expose focused read/write tools for **Calendar Events** and **Todos** plus upcoming events and open todo summary metrics in `get_vault_overview`.

## User Stories

### Calendar Navigation & Workspace

1. As a teacher opening **Cubby**, I want a top-level **Calendar** item in the sidebar next to **Timetable**, so that I can jump straight to school-wide dates and non-prep **Todos** without digging into a weekly lesson grid.
2. As a teacher with overdue or due-today **Todos**, I want a subtle numeric badge on the **Calendar** sidebar entry only when the count is greater than zero, so that I notice urgent admin tasks without noisy zero badges.
3. As a teacher switching between **Vaults** (for example, different classes or school years), I want each **Vault** to own its own **Calendar Events** and **Todos**, so that school calendars stay completely isolated per **Vault**.
4. As a teacher navigating across months in **Calendar**, I want `<` / `Today` / `>` buttons, keyboard shortcuts (`[`, `]`, `T`), and a month/year jump picker, so that I can quickly inspect future months like December or May and snap back to today.
5. As a teacher wanting a quick multi-month scan without flipping month pages, I want an **Upcoming** agenda view toggle alongside **Month**, so that I can read upcoming **Calendar Events** chronologically with full titles, date spans, times, notes previews, and linked-todo progress chips.
6. As a teacher looking for a specific school event or admin task, I want a toolbar search box (clearable with `Escape`) that filters visible **Calendar Events** and **Todos**, so that I can locate *"Christmas"* or *"permission"* immediately.
7. As a teacher working on a narrower window or a dense month, I want to collapse and expand the right **Todos** rail (with automatic collapse below 1024px container width), so that the 7-column **Month** grid always stays legible.

### Calendar Events (Create, Span, Edit, Duplicate, Delete)

8. As a teacher adding a single-day school event like *"Christmas Performance"*, I want to click a day cell's `+` affordance (or `+ New Event`) to open an anchored quick-add popover pre-filled with that date, type a title, pick a color swatch, optionally add `startTime`/`endTime`, and press `Enter` to save without a heavy modal.
9. As a teacher adding a multi-day event like *"Spirit Week"* (Mon–Fri) or *"Winter Break"*, I want to drag across consecutive days on the **Month** grid (or set `startDate` and `endDate` in the popover/inspector) and see the event render as a continuous horizontal tinted ribbon spanning across those days.
10. As a teacher scheduling recurring-hour multi-day events like *"Parent–Teacher Conferences"* (Dec 9–10, 15:00–18:00), I want optional `startTime`/`endTime` (`HH:MM`) supported on both single-day and multi-day **Calendar Events** (all-day by default when omitted), with clear validation if `endTime` is set without `startTime` or before `startTime`.
11. As a teacher color-coding school happenings (e.g., rose for holidays, amber for performances, sky for meetings), I want to choose from the **Vault**'s curated 10-color swatch palette without managing a separate category taxonomy.
12. As a teacher recording practical event details (dress code, stage setup, room number, parent arrival time), I want optional freeform notes on every **Calendar Event** editable inside the right-edge inspector drawer while keeping the **Month** grid visible.
13. As a teacher who wants to repeat a similar one-off event later in the year without a recurrence engine, I want a one-click **Duplicate** action in the **Calendar Event** inspector that creates a copy ready to adjust to a new date.
14. As a teacher deleting a **Calendar Event** that has linked **Todos**, I want an inline confirmation warning me how many linked **Todos** will be kept as standalone **Todos**, plus an optional unchecked checkbox to also delete those linked **Todos** if I want them removed together.
15. As a teacher inspecting a crowded day with more than 3–4 items, I want overflow cleanly collapsed behind a `+N more` pill that opens an anchored day popover listing every **Calendar Event** and **Todo** on that date, plus a one-click *"Open week in Timetable"* link.

### Non-Prep Todos & Event Linking

16. As a teacher remembering a quick non-prep task like *"Fix broken easel"* or *"Call Leo's parents"*, I want an always-ready inline quick-add bar pinned at the top of the **Todos** rail (`Title`, optional due-date chip, optional linked-event chip, `Enter` to save), so that capture takes seconds.
17. As a teacher capturing tasks with no deadline yet, I want **Todos** to allow an omitted `dueDate` and live in a **No Date** section that I can manually drag-reorder.
18. As a teacher tracking deadlines alongside school events, I want open **Todos** grouped clearly in the right rail as **Overdue** → **Upcoming** (ascending by due date, with manual reorder for same-day ties) → **No Date**, with completed **Todos** collapsed into a toggleable **Completed (N)** disclosure at the bottom.
19. As a teacher preparing for *"Christmas Performance"* on Dec 18, I want to attach **Todos** like *"Send costume note"* (due Dec 10) and *"Buy stage tinsel"* (no due date) directly to that **Calendar Event**—either from the **Todos** rail or inline inside the **Calendar Event** inspector.
20. As a teacher viewing my **Month** grid, I want dated **Todos** to appear inline on their due date beneath **Calendar Event** ribbons as visually distinct neutral rows with interactive checkboxes (and a tiny color dot when linked to an event), plus a toolbar toggle to hide grid todos when I want an events-only scan.
21. As a teacher who attaches an undated **Todo** to a **Calendar Event**, I want it to remain undated (showing inside the event's inspector and in the **No Date** group with an event badge) rather than cluttering the event's day cell on the **Month** grid.
22. As a teacher who reschedules a **Calendar Event** from Dec 18 to Dec 20, I want explicit due dates on linked **Todos** (like Dec 10) left untouched rather than silently shifted.
23. As a teacher checking off a **Todo** (from either the **Month** grid, **Todos** rail, or **Calendar Event** inspector), I want immediate visual feedback and an undo toast so accidental clicks are effortlessly reversible, plus the ability to uncheck, delete, or clear completed **Todos** inside the collapsed Completed section.
24. As a teacher clicking a **Calendar Event** chip on a **Todo** row (or clicking the **Todo** row itself), I want to jump straight into the corresponding inspector drawer to view/edit full details and notes.

### Timetable & Bundle Integration

25. As a teacher planning a **Timetable Week**, I want **Calendar Events** occurring on active weekdays of that week to appear as compact read-only tinted pills inside the matching day headers, so that I immediately know Thursday has *"Christmas Performance"* without copying it into a week note.
26. As a teacher whose school has a Saturday *"Christmas Fair"* during a Mon–Fri **Timetable Week**, I want a quiet single-line weekend event note in the **Timetable** week header so weekend school events aren't invisible while planning the week.
27. As a teacher clicking a **Calendar Event** pill in a **Timetable** day header (or clicking *"Open week in Timetable"* from **Calendar**), I want smooth one-click navigation between the two workspaces with the target event or week focused.
28. As a teacher adding a *"Winter Break"* **Calendar Event**, I want **Timetable** day-off overrides and lazy week snapshots (`ADR-0009`) left completely untouched, and my non-prep **Todos** kept completely separate from **Prep Checklist** (`ADR-0012`).
29. As a teacher exporting a **Timetable Week** as a **Bundle**, I want `00_Weekly_Timetable.txt` to list that Mon–Sun week's **Calendar Events** under their matching days (including weekend events), while keeping **Todos** out of the exported **Bundle**.

### Live Sync & MCP Automation

30. As a teacher pasting a school calendar email into my AI assistant, I want `lesson-vault-mcp` to create, list, update, and delete **Calendar Events** and **Todos** (including linking **Todos** to events and toggling completion), and summarize upcoming events and open/overdue **Todos** in `get_vault_overview`.
31. As a teacher keeping **Cubby** open while `lesson-vault-mcp` updates `vault.db`, I want **Cubby**'s existing snapshot live-sync (`ADR-0005`) to refresh **Calendar Events**, **Todos**, and **Timetable** event headers automatically without manual reloads.

## Implementation Decisions

### 1. SQLite Schema & Additive Migration (`0008_school_calendar.sql`)

Add migration `8` to the **Vault** migration runner with two dedicated tables designed to stay minimal now while welcoming additive columns (like priority or custom todo color) in future migrations:

- `calendar_events`:
  - `id TEXT PRIMARY KEY`
  - `title TEXT NOT NULL`
  - `start_date TEXT NOT NULL` (`YYYY-MM-DD`, validated ISO date)
  - `end_date TEXT NOT NULL` (`YYYY-MM-DD`, validated `end_date >= start_date`)
  - `start_time TEXT` (nullable `HH:MM`)
  - `end_time TEXT` (nullable `HH:MM`; requires `start_time IS NOT NULL` and `end_time >= start_time`)
  - `color TEXT NOT NULL` (curated swatch ID matching the **Vault** color palette, defaulting to `sky`)
  - `notes TEXT` (nullable trimmed freeform text)
  - `created_at TEXT NOT NULL`
  - `updated_at TEXT NOT NULL`
  - Indexes on `(start_date, end_date)` for month/week range overlap queries.
- `calendar_todos`:
  - `id TEXT PRIMARY KEY`
  - `title TEXT NOT NULL`
  - `notes TEXT` (nullable trimmed freeform text)
  - `due_date TEXT` (nullable `YYYY-MM-DD`, strictly explicit)
  - `event_id TEXT REFERENCES calendar_events(id) ON DELETE SET NULL`
  - `completed_at TEXT` (nullable RFC3339 timestamp)
  - `sort_order INTEGER NOT NULL DEFAULT 0`
  - `created_at TEXT NOT NULL`
  - `updated_at TEXT NOT NULL`
  - Indexes on `(completed_at, due_date, sort_order)` and `(event_id)`.

### 2. Rust Vault Calendar Domain Module

Place all calendar validation, querying, and persistence in a dedicated **Vault** domain submodule (keeping the top-level **Vault** module focused on lifecycle, shared types, and exports per repo code-organization rules):

- **Domain types** (`#[serde(rename_all = "camelCase")]` + `specta::Type`):
  - `CalendarEvent` (`id`, `title`, `startDate`, `endDate`, `startTime`, `endTime`, `color`, `notes`, `createdAt`, `updatedAt`)
  - `CalendarTodo` (`id`, `title`, `notes`, `dueDate`, `eventId`, `completedAt`, `sortOrder`, `createdAt`, `updatedAt`)
  - Explicit create/update/delete/filter input payloads (`CreateCalendarEventInput`, `UpdateCalendarEventInput`, `DeleteCalendarEventInput` with `deleteLinkedTodos: bool`, `CreateCalendarTodoInput`, `UpdateCalendarTodoInput`, `ReorderCalendarTodosInput`, `CalendarRangeFilter`).
- **Validation & invariants**:
  - Trim titles and reject empty titles; normalize optional blank notes/times/due dates to `None`.
  - Validate ISO dates (`YYYY-MM-DD`) and `endDate >= startDate`; validate `HH:MM` times and reject `endTime` without `startTime` or `endTime < startTime`.
  - Validate swatch color against the curated 10-color palette (defaulting cleanly when omitted on creation).
  - Validate `eventId` references an existing **Calendar Event** when provided on create/update.
  - `delete_calendar_event`: inside a transaction, if `deleteLinkedTodos == true`, explicitly delete linked rows before deleting the event; otherwise rely on `ON DELETE SET NULL` so linked **Todos** become standalone (`eventId = None`).
  - `duplicate_calendar_event`: clones title, date span, times, color, and notes into a new **Calendar Event** (does not duplicate linked **Todos**).
  - `reorder_calendar_todos`: updates `sort_order` across supplied **Todo** IDs atomically.
  - `clear_completed_calendar_todos`: deletes all rows where `completed_at IS NOT NULL`.
  - `list_calendar_events_overlapping(start_date, end_date)`: returns all events where `start_date <= range_end AND end_date >= range_start`, deterministically ordered by `start_date ASC`, span length DESC (so longer multi-day ribbons stack cleanly above shorter/single-day events), `start_time ASC NULLS FIRST`, `title ASC`.
- **Snapshot integration (`ADR-0005`)**:
  - Include `calendarEvents: Vec<CalendarEvent>` and `calendarTodos: Vec<CalendarTodo>` in the **Vault** snapshot so opening/switching **Vaults**, window-focus refresh, and `vault.db` live-sync refresh both **Calendar** and **Timetable** day headers automatically with zero extra polling.

### 3. IPC & Session Wire Seam (`ADR-0004`)

Expose all calendar mutations through a dedicated Tauri command submodule, register them in the `tauri-specta` builder, expose matching operations over the thin Rust `Vault` stdio session seam (for Rust-backed Vitest tests), and regenerate TypeScript bindings (`VaultClient` + `bindings.ts`). All mutations return the refreshed snapshot (or updated entity + snapshot sync consistent with existing `Vault` commands) so frontend state stays authoritative.

### 4. Timetable Read-Only Surfacing & Bundle Export

- **Timetable UI**: Derive per-day and weekend **Calendar Events** for the displayed **Timetable Week** directly from the **Vault** snapshot's `calendarEvents` (zero auto-materialization or database writes). Render compact tinted event pills in active weekday headers and a quiet weekend line in the week header when an event overlaps an inactive Saturday or Sunday. Clicking a pill navigates to **Calendar** on that event's month with its inspector open.
- **Bundle Export (`00_Weekly_Timetable.txt`)**: Query overlapping **Calendar Events** for the exported Mon–Sun **Timetable Week** inside the Rust **Timetable** bundle builder and list each day's events (with optional time range) under that day's section—including a compact weekend events block if events fall on Saturday/Sunday when those days aren't active teaching columns. Never include **Todos** in **Bundles**.

### 5. Frontend Calendar Store & UI Architecture

- Add a focused reactive **Calendar** store module (alongside the **Timetable** store) owning view state (`displayedMonth`, `viewMode: 'month' | 'upcoming'`, `searchQuery`, `showTodosOnGrid`, `todosRailOpen`, `selectedItem: { kind: 'event' | 'todo'; id: string } | null`, anchored quick-add / day-overflow popover state, and navigation helper `openCalendarForEvent(eventId)` + cross-navigation `openTimetableForDate(isoDate)`).
- Extend primary navigation selection to support `{ kind: 'calendar' }`; render `CalendarWorkspace` inside `AppShell` (suppressing the library `VaultTopBar` just like `TimetableWorkspace` renders its own dedicated 56px header).
- Implement week-row horizontal band layout for multi-day **Calendar Event** ribbons across 7-column Mon–Sun weeks (up to 3–4 visible tracks per day cell before `+N more` overflow popover) and reuse existing Cubby primitives (`THEME_COLORS`, `portalPopover`, `popoverDismiss`, `focusTrap`, `InlineConfirmBanner`, `createDragReorder`, and `app.css` motion utilities with full `prefers-reduced-motion` and `aria-live="polite"` support).
- Auto-collapse the right **Todos** rail into a toggleable slide-over below `1024px` container width.

### 6. MCP External Surface (`lesson-vault-mcp`, `ADR-0010`)

Add a dedicated MCP calendar submodule wired into the MCP tool registry and `get_vault_overview`:

- Tools:
  - `list_calendar_events` (optional `startDate`, `endDate`, `query`; returns matching events with linked todo counts)
  - `create_calendar_event`
  - `update_calendar_event`
  - `delete_calendar_event` (supports optional `deleteLinkedTodos`, defaulting to `false`)
  - `list_calendar_todos` (optional `includeCompleted`, `eventId`, `dueBefore`, `dueAfter`, `undatedOnly`, `query`)
  - `create_calendar_todo`
  - `update_calendar_todo`
  - `set_calendar_todo_completed`
  - `delete_calendar_todo`
- Enrich `get_vault_overview` with a concise `calendar` summary (upcoming **Calendar Events** in the next 30 days plus open/overdue/due-today **Todo** counts).

## Testing Decisions

### Testing Philosophy & Seams

Follow `ADR-0004`: test external user-facing behavior through the real Rust **Vault** engine—never create in-memory TypeScript fakes that re-implement **Vault** or calendar logic. Keep seams minimal and high:

1. **Rust `Vault` & Bundle unit/integration tests**: Test SQLite migration `8` on fresh and migrated **Vaults**, every **Calendar Event** and **Todo** invariant (date/time validation, color validation, `ON DELETE SET NULL` vs `deleteLinkedTodos`, undated linked todos, rescheduling leaving due dates intact, deterministic overlap sorting, reorder, clear completed, snapshot inclusion), and `00_Weekly_Timetable.txt` **Bundle** output (including multi-day & weekend events and verifying **Todos** are excluded).
2. **Rust `lesson-vault-mcp` tool tests**: Test every MCP calendar tool and `get_vault_overview` calendar summary directly against a real temp `Vault` (prior art: existing MCP timetable and prep test suites).
3. **Frontend Rust-backed Vitest + Testing Library integration tests**: Mount the real Svelte UI against the Rust `Vault` stdio bridge (prior art: existing `timetable*.test.ts` and `prepChecklist.test.ts` suites) to verify:
   - Sidebar navigation, overdue/due-today badge, Month/Upcoming views, keyboard navigation (`[`, `]`, `T`, `Escape`), and search filtering.
   - Multi-day ribbon rendering, day-overflow `+N more` popover, anchored quick-add popover, drag-to-span creation, Event inspector editing, linked-Todo creation/completion, duplication, and delete confirmation (both keep-unlinked default and delete-linked opt-in).
   - Inline Todo quick-add, Overdue/Upcoming/No Date/Completed grouping, manual reorder, completion undo toast, inline grid check-off & grid-todos toggle, and Todo inspector editing.
   - **Timetable** read-only day-header event pills, weekend event note, and bidirectional navigation between **Timetable** and **Calendar** without mutating **Timetable Weeks** or leaking into **Prep Checklist**.
   - Live refresh when `vault.db` changes externally.

## Out of Scope

- Recurring **Calendar Events** or recurring **Todos** (RRULEs or repeat schedules).
- Linking **Calendar Events** or **Todos** to **Themes**, **Lessons**, **Assets**, or **Asset Groups**.
- Auto-marking **Timetable** **Days Off** or mutating **Timetable Weeks** from **Calendar Events**.
- Mixing **Todos** into **Prep Checklist** or exporting **Todos** into **Bundles**.
- Structured event categories, Todo priorities, subtasks, or custom Todo colors (schema remains additive-friendly for future follow-ups).
- `.ics` import/export, Apple/Google Calendar sync, or OS push notifications/reminders.

## Further Notes

- Visual tokens and interaction details follow the confirmed `impeccable` **Calendar** UI design brief, preserving Cubby's macOS **Operate** visual world (`#1e232a` sidebar, `#f5f6f8` ground, white surfaces, `slate-900` primary buttons, `emerald-600/700` active/focus states, `THEME_COLORS` swatches, zero-modal progressive disclosure).
- `GLOSSARY.md` has been updated with **Calendar**, **Calendar Event**, and **Todo**, and `ADR-0013` captures the decoupling boundary.
