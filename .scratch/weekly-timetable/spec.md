# Weekly Timetable & Flexible Schedule Planning — Specification

Status: ready-for-agent

## Problem Statement

Teaching a kindergarten class follows a predictable weekly rhythm of daily time rows—such as *08:30 Circle Time*, *10:30 IB*, and specialist blocks like *P.E.* that need no lesson plan—yet real school weeks rarely stay rigid. Public holidays create days off, make-up days add a Saturday, assemblies shift a single afternoon block, and the normal daily schedule itself changes at the start of each school year. Today, the **Vault** organizes reusable **Lessons**, **Assets**, and **Asset Groups**, and exports an ephemeral flat **Bundle** queue, but offers no visual weekly **Timetable** where a teacher can see at a glance what is planned across the week, attach a quick song or book **Asset** directly to a **Slot** without creating a whole **Lesson**, flex around schedule disruptions without losing planned work, or export a full week's materials (including backup items) as a single print- and classroom-ready **Bundle**.

## Solution

Add a persistent, flexible weekly **Timetable** workspace to the **Vault** built around four cohesive capabilities:

- **Editable yearly Schedule Template (`ADR-0009`)**: Define one editable normal weekly schedule—active weekdays (Monday–Friday by default), shared daily time rows (start time, optional end time, and optional row default label like *Circle Time*), and per-weekday **Slot** labels with a soft *"no plan needed"* flag for routine or specialist periods like *P.E.*. Untouched future **Timetable Weeks** inherit the live **Schedule Template** automatically; once a week is edited or populated, it saves its own snapshot so changing your schedule next school year never scrambles past weeks.
- **Visual calendar-dated Timetable Weeks with soft constraints**: Navigate week by week (starting Monday) with an optional week title/note (such as *"Christmas Week"*). Drop any ordered mix of **Lessons**, standalone **Assets** (such as a song or book), and **Asset Groups** into any **Slot**, plus lightweight freeform notes for one-off events like *"Leo's Birthday"*. Flex around real-world disruptions non-destructively—mark **Days Off** (with reason, keeping placed items intact to move), add a temporary extra day (such as a Saturday make-up day), override any **Slot**'s label, displayed time, or *no plan needed* state, or add/hide/adjust rows for that week only.
- **Unscheduled Tray, Copy Previous Week, & in-place inspection**: Park flexible weekly items or reshuffling overflow in each week's **Unscheduled Tray**, duplicate recurring routines with **"Copy from previous week"**, drag items from a filterable Library drawer or inline `+` cell picker, scan the week visually via **Theme** color accents and item-type icons, and click placed **Assets** / **Asset Groups** to inspect them in-place (with Quick Look) or **Lessons** to open **Lesson** detail and return straight to that week.
- **One-click Export Week as Bundle**: Keep the existing ad-hoc **Bundle** drawer for manual library exports, and add direct **"Export Week as Bundle"** on any **Timetable Week** (with live WeChat size estimate) producing a deduplicated `.zip` containing `00_Weekly_Timetable.txt`, `00_Weekly_Prop_Checklist.txt`, numbered **Lesson** folders, directly attached items in `Timetable_Assets/`, and **Unscheduled Tray** backup items in `Unscheduled_Assets/`, while excluding **Day Off** items with a clear notice.

## User Stories

### Navigation & Calendar Week Management

1. As a teacher, I want **Timetable** to appear as a dedicated top-level item in the left sidebar alongside **Inbox**, so that I can open my weekly schedule without scoping it to a single **Theme**.
2. As a teacher opening the **Timetable** view, I want it to open directly to the current calendar week (starting Monday) and display the week's formatted date range, so that I immediately see this week's teaching plan.
3. As a teacher planning ahead or reviewing prior teaching, I want Previous Week (`<`), **Today**, and Next Week (`>`) controls in the **Timetable** header, so that I can jump smoothly across past, current, and future **Timetable Weeks**.
4. As a teacher organizing themed or special weeks, I want an optional lightweight week title/note field in the week header (such as *"Christmas Week"* or *"Parent Visit Thursday"*), so that I can label the focus of each **Timetable Week** at a glance.
5. As a teacher opening a **Vault** created before this feature, I want my existing **Lessons**, **Themes**, **Tags**, **Props**, **Assets**, **Asset Groups**, and **Inbox** to migrate cleanly with zero data loss and immediately gain the **Timetable** workspace.
6. As a teacher opening the **Timetable** in a **Vault** that has no **Schedule Template** rows configured yet, I want a calm first-run setup prompt letting me open **Edit Schedule** or start from an editable kindergarten starter schedule in one click, so that I am never stuck staring at an unexplained blank screen.
7. As a teacher switching from one **Vault** to another, I want the **Timetable** to load the newly opened **Vault**'s **Schedule Template** and **Timetable Weeks** cleanly without leaking state from the previous **Vault**.

### Schedule Template Editing & Yearly Changes

8. As a teacher setting up my normal yearly schedule, I want an **Edit Schedule** editor where I can toggle which weekdays are active by default (Monday–Friday by default, with Saturday/Sunday toggleable), so that my grid matches my school week.
9. As a teacher whose daily lesson times stay consistent across the week, I want to add, edit, reorder, and remove shared daily time rows—each with a start time, an optional end time (such as `08:30` or `08:30–09:15`), and an optional default row label (such as *Circle Time*)—so that I don't have to re-type repeating daily times five times.
10. As a kindergarten teacher whose subjects vary by weekday at the same time of day, I want to customize per-weekday **Slot** labels inside the **Schedule Template** (such as Monday `10:30` = *IB*, Tuesday `10:30` = *P.E.*, Wednesday `10:30` = *Music*), falling back automatically to the row's default label when left blank.
11. As a teacher whose timetable includes routine or specialist blocks like *P.E.*, *Lunch*, or *Nap*, I want to flag specific **Slots** in the **Schedule Template** as *"no plan needed"*, so that they render visually quieter on the grid instead of looking like empty gaps waiting for a **Lesson**.
12. As a teacher starting a new school year with new bell times and slots, I want editing my **Schedule Template** to update all untouched future **Timetable Weeks** automatically while leaving every past or already-planned **Timetable Week** intact with its own saved layout, so that my teaching history is never scrambled or orphaned.
13. As a teacher who tweaks my **Schedule Template** mid-year after already planning next week, I want already-planned **Timetable Weeks** whose snapshot differs from the current **Schedule Template** to offer an optional **"Apply current schedule"** action, so that I can opt in to adopting the updated template when I want to.
14. As a teacher clicking **"Apply current schedule"** on an already-planned **Timetable Week**, I want matching rows to update cleanly while preserving their placed items and notes, and any items sitting in removed rows or removed weekdays to move safely into that week's **Unscheduled Tray** rather than being deleted.

### Scheduling Lessons, Assets, Asset Groups & Freeform Notes

15. As a teacher planning a **Slot**, I want to place one or more **Lessons** from the **Vault** into the same **Slot** (in a controllable order), so that a multi-part block like *Circle Time* can combine two short **Lessons**.
16. As a kindergarten teacher who often teaches a standalone song, book, or craft kit without writing a full **Lesson**, I want to attach standalone **Assets** and **Asset Groups** directly into any **Slot**, so that I never have to create dummy **Lessons** just to put a song or storybook on the **Timetable**.
17. As a teacher reusing materials across the week or year, I want the same **Lesson**, **Asset**, or **Asset Group** to be freely schedulable in multiple **Slots** in the same week and across different **Timetable Weeks**, without duplicating the underlying **Vault** record.
18. As a teacher recording one-off classroom events or reminders (such as *"Leo's Birthday"*, *"Fire Drill"*, or *"Bring raincoats"*), I want an optional lightweight freeform note on any **Slot**—usable either on its own or alongside scheduled items—so that ephemeral reminders never clutter my reusable **Lesson** library.
19. As a teacher organizing my week, I want a collapsible **Library** drawer on the **Timetable** view that lets me browse **Lessons**, standalone **Assets**, and **Asset Groups** with filters for item type, **Theme**, **Tag**, and live search, so that I can quickly find what I need and drag it straight onto any **Slot** or into the **Unscheduled Tray**.
20. As a teacher who prefers staying focused on the grid without opening the side drawer, I want an inline `+` quick-pick button inside every **Slot** (and in the **Unscheduled Tray**) that opens a searchable picker across **Lessons**, **Assets**, and **Asset Groups**, so that I can schedule items in a couple of keystrokes.
21. As a teacher adjusting my week on the fly, I want to drag and drop placed items to reorder them within a **Slot**, move them between **Slots** on the same or different days, move them between any **Slot** and the **Unscheduled Tray**, or remove them from the week without deleting them from the **Vault**.
22. As a teacher who deletes a **Lesson**, **Asset**, or **Asset Group** from the **Vault** elsewhere in the app, I want its references across all **Timetable Weeks** to clean up automatically with no broken or ghost cards left on the grid.

### Visual Scanning & In-Place Inspection

23. As a teacher scanning my week at a glance, I want every placed item chip on the grid to display a **Theme** color accent (reusing its **Theme**'s configured color), a clear icon distinguishing **Lesson**, **Asset** kind (audio, PDF, image, Office, text), and **Asset Group**, plus a compact **Prop** count or file count, so that I can visually read the flow of my week immediately.
24. As a teacher reviewing a scheduled **Asset** or **Asset Group** on the **Timetable**, I want clicking its chip to open the existing **Asset** Inspector or **Asset Group** Inspector drawer right over the **Timetable** (complete with previews, audio playback, and macOS Quick Look), so that I can verify the material without losing my place in the week.
25. As a teacher reviewing a scheduled **Lesson** on the **Timetable**, I want clicking its chip to open the **Lesson** detail view with a back button that returns me straight to the exact **Timetable Week** I came from, so that I can edit aims, **Props**, or linked **Assets** and jump right back to scheduling.

### Soft Constraints, Days Off & Week-Only Schedule Exceptions

26. As a teacher dealing with a public holiday or teacher prep day, I want to mark any day in a specific **Timetable Week** as a **Day Off** with an optional reason (such as *"National Day"*), dimming that column visually while leaving my **Schedule Template** untouched.
27. As a teacher who already placed **Lessons** or **Assets** on a day before learning it is a **Day Off**, I want toggling **Day Off** to be strictly non-destructive—keeping all placed items intact and draggable to another day or into the **Unscheduled Tray** rather than silently deleting them.
28. As a teacher with an occasional Saturday make-up day or weekend school event, I want to temporarily enable an extra day (such as Saturday or Sunday) for that **Timetable Week** only, and if I later turn that extra day off while items are still in it, have those items move safely into the **Unscheduled Tray**.
29. As a teacher whose school shifts one block during a special week (such as an assembly pushing Wednesday `10:30` to `11:00`, or rain replacing Tuesday *P.E.* with an indoor craft), I want to override any single **Slot**'s label, displayed time, or *no plan needed* flag for that week only—and be able to place **Lessons** / **Assets** / notes into a *"no plan needed"* **Slot** at any time with zero hard blocking.
30. As a teacher facing a special event week (such as a *15:00 Parent Showcase* or half-day afternoon cancellation), I want to add a week-only time row, adjust a row's time, or non-destructively hide/restore a row for that **Timetable Week** only without altering my **Schedule Template**.

### Unscheduled Tray & Copy Previous Week

31. As a teacher planning a week before deciding exact days and times, I want an **Unscheduled Tray** on each **Timetable Week** where I can collect **Lessons**, **Assets**, and **Asset Groups** intended for that week and drag them into **Slots** whenever I am ready.
32. As a teacher reshuffling a week around a sudden **Day Off** or schedule sync, I want to drag items from any **Slot** into the **Unscheduled Tray** as a safe holding area until I slot them elsewhere or keep them as flexible backup activities.
33. As a teacher whose kindergarten weeks share recurring songs, stories, or rhythms from week to week, I want a **"Copy from previous week"** action that copies the prior week's scheduled items, **Slot** freeform notes, and **Unscheduled Tray** items into the current week—without copying last week's one-off **Day Off** flags—so that I can build a new week quickly from last week's baseline.

### Weekly Bundle Export

34. As a teacher who sometimes wants a quick ad-hoc export outside the calendar, I want the existing manual **Bundle** drawer to remain available and unchanged when browsing **Lessons** in the library.
35. As a teacher ready to take a planned week to school or send it via WeChat, I want a live WeChat size tier indicator (`green` / `amber` / `red`) and missing-file warnings right on the **Timetable Week** header, reflecting all scheduled active items plus **Unscheduled Tray** items (deduplicated).
36. As a teacher clicking **"Export Week as Bundle"**, I want a `.zip` named with the week's Monday date (`Week_Prep_<YYYY-MM-DD>.zip`, auto-suffixed on collision) saved to my Downloads folder and revealed in Finder, so that even when planning two weeks ahead the filename clearly identifies which week it belongs to.
37. As a teacher exporting a **Timetable Week** that has a **Day Off** (or hidden row) still holding unmoved items, I want those inactive items excluded from the exported **Bundle** and a subtle skipped-item count notice displayed in the week header, so that cancelled days never bloat my zip unexpectedly.
38. As a teacher who uses backup activities from my **Unscheduled Tray** when classroom plans shift on the fly, I want all **Unscheduled Tray** items (deduplicated against scheduled **Slots**) included in the exported zip under `Unscheduled_Assets/`, listed in `00_Weekly_Timetable.txt`, and with any unscheduled **Lesson** **Props** included in `00_Weekly_Prop_Checklist.txt`.
39. As a teacher who schedules the same *Hello Song* **Asset** or recurring **Lesson** across multiple **Slots** in a week, I want the exported **Bundle** to deduplicate files and folders so each **Lesson**, **Asset**, or **Asset Group** is packaged only once in the zip while `00_Weekly_Timetable.txt` still lists it in every **Slot** where it occurs, keeping the archive compact for WeChat limits.
40. As a teacher opening an exported weekly **Bundle** on my classroom computer, I want `00_Weekly_Timetable.txt` (showing the week range, week note, **Days Off** with reasons, chronological daily **Slots** with effective times/labels/notes/items, and the **Unscheduled Tray**), `00_Weekly_Prop_Checklist.txt`, numbered **Lesson** folders (`01_<Lesson>/`), directly scheduled items in `Timetable_Assets/`, and tray items in `Unscheduled_Assets/`, all formatted with Windows-safe filenames and CRLF plain text matching existing **Bundle** exports.

## Implementation Decisions

### Domain Architecture & Persistence (`ADR-0002`, `ADR-0009`)

- **Dedicated Rust Timetable module**: Place all **Schedule Template**, **Timetable Week** materialization, override, sync, copy, and query logic in a dedicated domain-focused Rust submodule under the **Vault** layer rather than expanding top-level lifecycle modules. Keep the session layer as a thin wire-dispatch seam.
- **Additive SQLite migration inside the Vault**: Store all **Schedule Template** and **Timetable Week** tables inside the **Vault** database so the **Vault** remains portable and single-folder syncable (`ADR-0002`). Existing pre-timetable **Vaults** migrate cleanly with zero impact on existing tables.
- **Schedule Template data model**:
  - Singleton active template configuration storing active weekdays (`1` = Monday through `7` = Sunday; default Monday–Friday active).
  - Template time rows storing stable `id`, `start_time`, optional `end_time`, optional `default_label`, and `sort_order`. Saving edits to the **Schedule Template** preserves existing row IDs for edited/reordered rows so later per-week template syncs match rows reliably.
  - Template per-weekday **Slot** metadata keyed by `(template_row_id, weekday)` storing optional `label` override and `no_plan_needed` boolean.
- **Lazy Timetable Week snapshot materialization (`ADR-0009`)**:
  - Every **Timetable Week** is identified by its canonical Monday ISO date (`YYYY-MM-DD`). Any input date passed to week commands is validated/normalized to Monday.
  - Reading an untouched week performs a read-only projection from the live **Schedule Template** with zero writes to SQLite and marks `isMaterialized: false`.
  - The first mutation touching a week (setting a week note, toggling a **Day Off** or extra day, editing/adding/hiding/reordering a row, editing a **Slot**, placing an item in a **Slot** or **Unscheduled Tray**, or copying from the previous week) atomically materializes the week's snapshot tables inside a single SQLite transaction:
    - Week record (`week_start_date`, optional `note`, timestamps, and a fingerprint/version marker or structural comparison against the live **Schedule Template** so the UI knows when **"Apply current schedule"** is relevant).
    - Week day records (`weekday`, `is_extra_day`, `is_day_off`, optional `day_off_reason`).
    - Week row records (`id`, `source_template_row_id` nullable, `start_time`, optional `end_time`, optional `default_label`, `sort_order`, `is_hidden`).
    - Week **Slot** records keyed by `(week_row_id, weekday)` (`label_override`, `time_override`, `no_plan_needed`, `freeform_note`).
    - Scheduled **Slot** item records (`id`, `week_start_date`, `week_row_id`, `weekday`, `item_kind`, nullable foreign keys `lesson_id` / `asset_id` / `asset_group_id` with `ON DELETE CASCADE`, `sort_order`, enforcing exactly one non-null target ID matching `item_kind`).
    - **Unscheduled Tray** item records (`id`, `week_start_date`, `item_kind`, nullable foreign keys with `ON DELETE CASCADE`, `sort_order`).
- **Soft-constraint & non-destructive invariants**:
  - Toggling **Day Off** on a day never deletes its **Slot** items or freeform notes; items remain visible in muted form and draggable to active days or the **Unscheduled Tray**.
  - Disabling a temporary extra day that contains items moves those items automatically into the **Unscheduled Tray** before removing the extra day.
  - Hiding a week row sets `is_hidden = true` (non-destructive and reversible via restore); hidden rows and their items are excluded from export and reported alongside skipped **Day Off** counts.
  - Setting `no_plan_needed = true` on a **Slot** (in the template or week) is purely a visual/planning hint and never rejects item placements or freeform notes.
  - Explicit **"Apply current schedule"** sync matches existing materialized rows by `source_template_row_id`, updates default times/labels and inserts new template rows, preserves manually preserved week-only rows only if desired or moves items from any removed template rows and removed non-extra weekdays safely into the **Unscheduled Tray**—never deleting placed items.
  - **"Copy from previous week"** reads the prior Monday (`week_start_date - 7 days`), copies placed items and **Slot** freeform notes into matching rows (by `source_template_row_id` or fallback row index, overflowing unmatched items into the **Unscheduled Tray**), copies the prior week's **Unscheduled Tray** items, and intentionally omits prior **Day Off** flags and reasons.

### IPC Contract & Coarse Snapshot Sync (`ADR-0004`, `ADR-0005`)

- **Navigation & Snapshot projection**:
  - Extend `NavSelection` with a `timetable` variant.
  - Extend `VaultSnapshotInput` with optional `timetableWeekStart` (`YYYY-MM-DD`, Monday). When `navSelection` is `timetable`, `GetVaultSnapshot` returns a `timetable` projection under the same single SQLite lock containing:
    - The current **Schedule Template**;
    - The resolved **Timetable Week** (active/extra days, visible and hidden rows, resolved **Slots** with hydrated **LessonSummary** / **Asset** / **AssetGroup** data including **Theme** metadata and **Prop**/member counts, and hydrated **Unscheduled Tray** items);
    - `isMaterialized` and `templateDiffers` flags (driving the non-intrusive **"Apply current schedule"** prompt);
    - `previousWeekHasContent` boolean (driving the **"Copy from previous week"** control);
    - Live deduplicated `BundleSizeEstimate` for the week plus `excludedInactiveItemCount` (items currently sitting on **Days Off** or hidden rows).
  - Keep `GetVaultSnapshot` as the single reconciliation point after every **Timetable** mutation (`ADR-0005`), permitting optimistic pre-apply only for drag-and-drop moves/reorders within the **Timetable** view.
- **Library Picker query**:
  - Provide a dedicated read query for the collapsible **Timetable** Library drawer and inline `+` cell picker that searches and filters across **Lessons**, standalone **Assets**, and **Asset Groups** by type, **Theme**, **Tag**, and search text without altering global sidebar filters.
- **Typed Mutations (generated via `tauri-specta` camelCase contract)**:
  - Template editing: `saveScheduleTemplate`.
  - Week metadata & days: `setTimetableWeekNote`, `setTimetableDayOff`, `toggleTimetableExtraDay`.
  - Week rows & **Slots**: `upsertTimetableWeekRow`, `hideTimetableWeekRow`, `restoreTimetableWeekRow`, `reorderTimetableWeekRows`, `updateTimetableSlot`.
  - Item placement & movement: `addTimetableSlotItem`, `addTimetableUnscheduledItem`, `removeTimetableItem`, `moveTimetableItem` (unified atomic move/reorder across **Slots** and the **Unscheduled Tray**).
  - Week-level helpers & export: `applyScheduleTemplateToWeek`, `copyPreviousTimetableWeek`, `exportTimetableWeekBundle`.

### Weekly Bundle Export Extension

- **Extend the existing Rust Bundle exporter** rather than duplicating zip/sanitization logic:
  - Reuse existing Windows-safe filename sanitization, CRLF (`\r\n`) text formatting, Deflate archive writing, `00_Lesson_Notes.txt` / `00_Group_Notes.txt` generation, missing-file reporting, and Downloads collision suffixing (`-2`, `-3`, ...).
  - Name weekly exports `Week_Prep_<week_start_monday_YYYY-MM-DD>.zip` and reveal the generated zip in Finder via the existing `DesktopShellAdapter`.
  - **Active vs. inactive filtering**: Include items in visible **Slots** on active non-**Day Off** days plus all **Unscheduled Tray** items; exclude items sitting on **Days Off** or hidden rows.
  - **Chronological deduplication**: Walk included **Slots** in `(weekday asc, row sort_order asc, item sort_order asc)` order, then walk the **Unscheduled Tray** in `sort_order` order:
    - Each unique **Lesson** is exported once (scheduled **Lessons** as `01_<Sanitized_Lesson_Title>/`, `02_.../`; **Lessons** appearing *only* in the **Unscheduled Tray** under `Unscheduled_Assets/01_<Sanitized_Lesson_Title>/`).
    - Each unique directly scheduled standalone **Asset** or **Asset Group** is exported once under `Timetable_Assets/` (with text-only **Assets** and non-empty **Asset** notes compiled into `Timetable_Assets/00_Asset_Notes.txt`, and **Asset Groups** in sanitized subfolders with `00_Group_Notes.txt`).
    - Each unique **Unscheduled Tray** standalone **Asset** or **Asset Group** not already exported in `Timetable_Assets/` is exported once under `Unscheduled_Assets/` (with `Unscheduled_Assets/00_Asset_Notes.txt` for text-only **Assets** and notes).
    - `00_Weekly_Prop_Checklist.txt` lists checkable `[ ]` **Props** for all included scheduled **Lessons** followed by an `Unscheduled` section for unscheduled-only **Lessons**.
    - `00_Weekly_Timetable.txt` renders the week date range, optional week note, every active day (explicitly marking **Days Off** and their reason), every visible **Slot** with effective time, effective label, freeform note, and every scheduled item (referencing repeated items wherever they occur), followed by an `Unscheduled` section listing all **Unscheduled Tray** items.
  - **Live size estimate**: Run the exact same inclusion and deduplication rules for the week's `BundleSizeEstimate` so the WeChat tier indicator (`green` < 100 MB, `amber` 100–200 MB, `red` > 200 MB) matches what export actually packages.

### Frontend UI & Interaction

- **Top-level Sidebar & Shell routing**:
  - Add **Timetable** alongside **Inbox** in the top navigation section of the sidebar.
  - Route `navSelection.kind === 'timetable'` (when `activeLesson` is null) to a full-width **Timetable** workspace; opening a placed **Lesson** sets `activeLesson` while keeping `navSelection` on `timetable` and preserving `timetableWeekStart` in store state, so clicking Back from **Lesson** detail returns straight to that exact week.
  - Clicking a placed **Asset** or **Asset Group** populates the existing inspected **Asset** / **Asset Group** state so the existing inspector drawers (including PDF/image/audio previews and Quick Look) open smoothly over the **Timetable**.
  - Keep the existing manual **Bundle** drawer available when browsing library views; hide its toggle on the **Timetable** view (which surfaces its own week export bar) just as **Inbox** hides it.
- **Visual Grid & Controls**:
  - **Week header**: `<` / **Today** / `>` week switcher, date range label, inline editable week title/note, non-intrusive **"Apply current schedule"** banner when `templateDiffers` is true, **Edit Schedule**, **Copy Previous Week**, collapsible **Library** drawer toggle, and **Export Week as Bundle** with live WeChat size bar and skipped Day-off count notice.
  - **Grid layout**: Columns = active weekdays (each header showing weekday name, date, and Day Off toggle/reason editor) plus a compact `+ Extra Day` menu for temporary Saturday/Sunday activation; Rows = daily time rows (each row header showing time and week-only edit/hide controls) plus a subtle `+ Add Row` / restore-hidden-rows footer.
  - **Slot cards**: Show effective label (and highlighted overridden time when changed for this week), subtle muted appearance when flagged *no plan needed* (still accepting drops, `+` quick-pick, and notes), ordered item chips with **Theme** color left stripe, distinct **Lesson** / **Asset** kind / **Asset Group** icon, title, compact **Prop** or file count badge, drag handles, quick remove (`×`), inline freeform note editor, inline `+` picker popover, and a subtle **Slot** override popover (label, time override, *no plan needed* toggle).
  - **Unscheduled Tray**: Dedicated drop-enabled strip/panel below or alongside the grid labeled clearly as included in `Unscheduled_Assets/` on export, supporting drag-in, drag-out to **Slots**, reordering, inline `+` picker, and remove.
  - **Collapsible Library Drawer**: Filterable by type (`All | Lessons | Assets | Asset Groups`), **Theme**, **Tag**, and live search; supports drag-and-drop onto any **Slot** or the **Unscheduled Tray** as well as one-click add to the **Unscheduled Tray**.
  - **Schedule Template Editor**: Modal/sheet editing active weekdays, reorderable daily time rows (start time, optional end time, optional row default label), and a per-weekday cell grid to set recurring **Slot** labels and toggle soft *no plan needed* flags, plus a one-click starter preset when empty.

## Testing Decisions

### Testing Philosophy

Tests verify observable user behavior, persisted SQLite state, domain invariants, and real `.zip` archive outputs—never private helper methods, CSS class names, or internal reactive state. Per `ADR-0004`, all **Timetable**, **Schedule Template**, and **Bundle** logic is tested against the real Rust `VaultSession`, SQLite database, `TempDir`, and `FakeTrashAdapter` via the stdio bridge—never TypeScript in-memory fakes. Only OS and rendering side-effect seams (`DesktopShellAdapter`, `PdfRenderer`, `TrashAdapter`) are mocked.

### Seams & Modules Tested (Zero New Test Seams)

1. **Full-Stack UI & Store Seam (Primary, Highest Seam)** — Existing mounted Svelte application backed by the real Rust **`VaultClient` stdio bridge** + existing **`MockDesktopShellAdapter`** + **`MockPdfRenderer`** + existing test zip inspection helpers:
   - Deterministic current-week / **Today** behavior verified using standard Vitest system clock control (no new clock seam).
   - **Navigation & first-run**: Opening **Timetable** from the sidebar, first-run starter schedule flow, editing the **Schedule Template** (active weekdays, daily time rows, per-weekday labels, soft *no plan needed* flags), navigating Previous / **Today** / Next weeks, and verifying state resets cleanly on **Vault** switch.
   - **Scheduling & inspection**: Placing **Lessons**, standalone **Assets**, and **Asset Groups** via both the collapsible **Library** drawer (with **Theme**/**Tag**/type/search filters and drag-and-drop) and inline `+` **Slot** pickers; placing multiple items in one **Slot**; reusing the same item across multiple **Slots** and weeks; adding freeform **Slot** notes and week notes; dragging/reordering items across **Slots** and the **Unscheduled Tray**; clicking a placed **Asset** or **Asset Group** to open its inspector drawer in-place; clicking a placed **Lesson** to open **Lesson** detail and returning straight to the same **Timetable Week**.
   - **Soft constraints & schedule evolution**: Toggling **Day Off** with a reason and dragging pre-placed items off the dimmed day into another **Slot** or the **Unscheduled Tray**; adding and removing a temporary Saturday extra day (verifying items move safely to the **Unscheduled Tray**); overriding a single **Slot**'s label, displayed time, and *no plan needed* state; dropping an item onto a *"no plan needed"* **Slot**; adding and hiding/restoring a week-only row; editing the **Schedule Template** and verifying untouched future weeks adopt changes immediately while past/planned weeks preserve their snapshot; clicking **"Apply current schedule"** on a planned week and verifying removed-row items land safely in the **Unscheduled Tray**; clicking **"Copy from previous week"** and verifying items/notes copy while prior **Day Off** flags do not.
   - **Weekly Bundle export**: Verifying the live WeChat size tier indicator and skipped Day-off count notice update as items and **Days Off** change; clicking **Export Week as Bundle**, verifying `revealPathInFinder` receives `Week_Prep_<monday-YYYY-MM-DD>.zip`, and inspecting the real exported `.zip` contents (`00_Weekly_Timetable.txt`, `00_Weekly_Prop_Checklist.txt`, deduplicated `01_<Lesson>/` folders, `Timetable_Assets/`, `Unscheduled_Assets/`, and Day-off exclusion); verifying the existing ad-hoc **Bundle** drawer still works unchanged from library views.

2. **Rust Domain, Migration & Archive Seam** — Existing **`Vault` / `VaultSession`** (`TempDir` + `FakeTrashAdapter`) + existing **`tauri-specta`** bindings freshness check:
   - SQLite migration test upgrading an existing pre-timetable **Vault** without affecting **Lessons**, **Themes**, **Tags**, **Props**, **Assets**, or **Asset Groups**.
   - Lazy materialization (`ADR-0009`): reading untouched weeks performs no writes and reflects live **Schedule Template** updates; mutating a week materializes an isolated snapshot that survives subsequent **Schedule Template** edits.
   - Explicit template sync preserves matching row items/notes and moves items from removed rows or removed weekdays safely into the **Unscheduled Tray**.
   - Cascade cleanup when a referenced **Lesson**, **Asset**, or **Asset Group** is deleted (or an **Asset Group** is ungrouped) from the **Vault**.
   - Copy-from-previous-week invariants (row matching, overflow to **Unscheduled Tray**, exclusion of prior **Day Off** state).
   - Deduplicated week **Bundle** size estimation and full `.zip` content assertions (CRLF line endings, Windows-safe sanitized names, collision disambiguation, deduplication of repeated **Lessons** / **Assets** / **Asset Groups**, `Timetable_Assets/`, `Unscheduled_Assets/`, `00_Weekly_Timetable.txt`, `00_Weekly_Prop_Checklist.txt`, missing-file warnings, and Day-off / hidden-row exclusion).
   - `tauri-specta` TypeScript bindings freshness check preventing Rust/TypeScript IPC drift.

### Prior Art in the Codebase

- Full-stack Svelte integration suites backed by the real Rust stdio bridge (existing **App**, **Asset Group**, drag-and-drop, and **Inbox** integration suites using `MockDesktopShellAdapter`, `MockPdfRenderer`, and test zip inspection helpers).
- Rust **Vault** domain, migration, rollback, **Asset Group**, **Inbox**, and **Bundle** archive unit test suites using `TempDir` and `FakeTrashAdapter`.

## Out of Scope

- **Multiple classes / homerooms per Vault**: The **Timetable** models a single kindergarten class schedule per **Vault**; multi-class sections or per-cell class entities are out of scope.
- **Multiple versioned or effective-dated Schedule Templates**: Per `ADR-0009`, each **Vault** holds one editable **Schedule Template** plus per-week snapshots rather than a list of named/dated yearly templates.
- **Default Lessons or Assets attached to the Schedule Template**: Recurring materials (such as daily Circle Time songs) are brought forward via **"Copy from previous week"** rather than attached directly to the **Schedule Template**.
- **Printable PDF or HTML Timetable generation**: Weekly export generates plain-text `00_Weekly_Timetable.txt` matching existing **Bundle** `.txt` conventions; visual PDF/HTML grid rendering is deferred.
- **External calendar sync (iCal / Google Calendar / Apple Calendar)**: All scheduling stays local inside the self-contained **Vault** (`ADR-0002`).
- **Month or year overview grids**: Navigation is week-by-week (Monday–Sunday) focused on weekly teaching prep.

## Further Notes

- Architectural decision recorded in `ADR-0009` (single editable **Schedule Template** with lazy per-week snapshot materialization); builds on `ADR-0001` through `ADR-0008`.
- Root domain vocabulary updated in `GLOSSARY.md` with **Timetable**, **Schedule Template**, **Timetable Week**, **Slot**, and **Unscheduled Tray**, alongside updated definitions for **Vault**, **Asset**, **Asset Group**, and **Bundle**.
