# Cubby Roadmap

Planned future features for **Cubby** (*Lesson Asset & Prep Vault*). All items follow the local-first, offline-capable single-teacher philosophy in [`PRODUCT.md`](PRODUCT.md) and the canonical domain language in [`GLOSSARY.md`](GLOSSARY.md).

When an item is ready to be scoped and built, expand it into a full spec under `.scratch/<feature-slug>/spec.md` per [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md).

---

## Planned Features

### 1. Quick "Next Time" Reflection Note from the Timetable
- **Status:** Planned (`needs-triage`)
- **Goal:** Capture post-lesson adjustments the moment a **Slot** finishes, so next year's prep benefits from real classroom feedback without leaving the **Timetable**.
- **Scope:**
  - One-click *"Note for next time"* action on any scheduled **Lesson**, **Asset**, or **Asset Group** chip inside a **Timetable Week** **Slot**.
  - Appends a dated tip directly to the underlying **Lesson** or **Asset** notes (without altering the **Timetable Week** layout or creating a separate reflection system).
  - Surfaces recent "next time" tips clearly when inspecting or rescheduling that item in future weeks or school years.
  - On iPhone, let the teacher type or dictate a quick note from the finished **Slot** and sync it back to the MacBook with the next **Vault** sync.

### 2. Printable 1-Page Daily / Weekly Plan & Sub Sheet
- **Status:** Planned (`needs-triage`)
- **Goal:** Produce a crisp, high-contrast printable sheet designed to clip to a whiteboard or hand to a co-teacher or substitute—complementing `.zip` **Bundles** with a classroom-ready reference.
- **Scope:**
  - Dedicated print-ready Daily and Weekly HTML/PDF layout generated directly from a **Timetable Week** (including read-only **Calendar Events**).
  - Shows each **Slot**'s time, label, **Lesson** aims/steps, **Props** required *inline per Slot*, and whether linked **Assets** are **Already Made** or need distributing.
  - Optional co-teacher/substitute mode for clean, scannable formatting.
  - One-click printing via `cubby-print` as well as save/reveal for WeChat sharing.

### 3. "Today" Focus View (Morning Setup & Desk Mode)
- **Status:** Planned (`needs-triage`)
- **Goal:** Provide a calm, single-day vertical workspace on macOS for morning classroom setup and active teaching, without the visual density of the full weekly **Timetable** grid or library.
- **Scope:**
  - Displays today's **Calendar Events**, chronological **Slots** with expanded **Lesson** notes, and **Todos** due today.
  - Includes a morning **Props** grab-list scoped to today's active **Slots**.
  - Quick-action access to scheduled **Assets**: one-click audio playback (songs/chants) and native Quick Look / open for slides, PDFs, and flashcards.
  - Complements the iPhone **Timetable**'s shipped **Now & Next**, Morning **Props**, and **Lesson** reading mode.

### 4. Duplicate File Detection on Intake & Import
- **Status:** Planned (`needs-triage`)
- **Goal:** Keep the **Vault** clean over multiple school years and avoid splitting **Already Made** flags, **Prep Steps**, **Print Profiles**, or notes across duplicate copies of the same file.
- **Scope:**
  - Compute SHA-256 content hashes for managed file **Assets** in the **Vault**.
  - Check incoming files during **Inbox** triage and direct import against existing **Vault** hashes.
  - When a match is found, warn the user with where the existing **Asset** lives (**Themes**, **Tags**, **Asset Group**, **Lessons**) and offer to reuse/link the existing **Asset** (and optionally move the redundant incoming file to macOS Trash) rather than importing a duplicate.

### 5. Full Keyboard / Vim Canvas Navigation
- **Status:** Planned (`needs-triage`)
- **Goal:** Extend home-row Vim navigation beyond the shipped Command Palette (`⌘K` / `/` / `:`) and global `g`-chords into full cursor-based navigation across grids, lists, and day cells.
- **Scope:**
  - Visible keyboard focus cursor with `h`/`j`/`k`/`l` and `Enter` across **Asset** grids/lists, **Lesson** grids/lists, **Timetable** **Slots**, and **Calendar** month cells.
  - Quick item actions from the keyboard cursor (e.g., `Space` Quick Look, open inspector, add to **Bundle**, print) without touching the mouse.

### 6. Replace an Asset’s File
- **Status:** Planned (`needs-triage`)
- **Goal:** Let a teacher replace a file with a revised copy, including a Gemini-generated version, without relinking the **Asset** everywhere it is used.
- **Scope:**
  - Default to **Save as new Asset**. Offer **Update existing Asset** to replace the file while preserving the **Asset** ID, **Lesson** and **Timetable** links, **Asset Group** membership, **Themes**, **Tags**, notes and print settings.
  - Warn before replacing a file used by multiple **Lessons** and show which **Lessons** will be affected.
  - Add replacement support in the Rust **Vault** and verify that the revised file syncs between devices under the same **Asset** ID.
- **Open question:** How should replacement affect **Already Made** and completed **Prep Steps** when physical copies may be out of date?

---

## iPhone classroom priorities

Use the MacBook for most planning and the iPhone for teaching, last-minute preparation and occasional sharing with colleagues. Items appear in suggested delivery order and are planned (`needs-triage`) unless marked otherwise.

### High priority

1. **Quick file sharing** — Open the iOS share sheet from **Asset** details, **Timetable** resources, **Asset Groups** and **Lesson** attachments (building on existing sharing for Gemini **Temporary Previews** and Classroom **Pick for Parents**). Let teachers send one file or a selection to colleagues through apps such as WeChat without assembling a weekly **Bundle**.
2. **Extend Ask Gemini beyond Lessons** — Extend the shipped **Lesson** **Ask Gemini** and **Planning Context** flow to **Slots**, **Assets** and **Timetable Weeks**. File replacement remains [a separate feature](#6-replace-an-assets-file).

### Medium priority

3. **Recently generated materials** — Find, preview, reprint or share recent Gemini creations without searching through chat history.
4. **Quick reflection** — Bring the “Note for next time” workflow in item 1 of Planned Features to the iPhone **Timetable** immediately after teaching.
5. **Todo editing and deletion** — Add iPhone **Calendar** UI to edit titles, notes, due dates and linked **Calendar Events**, or delete an existing **Todo**.
6. **Home Screen widget** — Show the next **Lesson** and its start time at a glance. Tap to open the relevant **Slot**.

### Low priority

7. **Tomorrow preview** — Jump directly to tomorrow's **Slots**, required **Props** and outstanding **Prep Steps** from today's view.

### Keep on the MacBook for now

Defer full **Timetable** and template editors, full **Lesson** creation forms, **Asset Group**, **Theme** and **Tag** administration, bulk metadata editing, advanced library filters, **Print Profile** administration, weekly **Bundle** creation and multiple **Vault** management. Gemini already handles occasional requests to place **Lessons**, **Assets** and **Asset Groups** in **Slots** on iPhone.

---

## Shipped Milestones

Completed roadmap items are retained here for traceability with links to their resolved specifications:

- **Global Command Palette (`⌘K`) & Tier 2 Vim Chords** — [Spec](.scratch/command-palette/spec.md) (`resolved`, `ADR-0014`).
- **iPhone Companion, Local HLC Peer Sync & Embedded Gemini MCP** — [Spec](.scratch/ios-sync-and-embedded-mcp/spec.md) (`resolved`, `ADR-0015`, `ADR-0016`), including **Direct iPhone School-Copier Printing** ([Spec](.scratch/ios-direct-printing/spec.md), `ADR-0017`), **Lazy File Previews** ([Spec](.scratch/ios-file-previews/spec.md)), **Calendar Events on iPhone** ([Spec](.scratch/iphone-calendar-events/spec.md)), **Gemini Model Switcher** ([Spec](.scratch/gemini-model-switcher/spec.md)), **Now & Next** (`CurrentSlotCard` / `TeachingDay`), and **Lesson Reading Mode** (Markdown formatting, adjustable text size, optional keep-awake, separate Edit sheet).
- **Context-Aware Gemini on iPhone (Lessons & Temporary Previews)** — [Spec](.scratch/context-aware-gemini/spec.md) (`resolved`, `ADR-0018`).
- **Unified Classroom Hub (Observations, Photo Coverage, On-Device CoreML Face Tagging, Reporting, Legacy Import & Storage Archiving)** — Delivered across four phases: [Phase 1](.scratch/unified-classroom-hub-phase-1/spec.md), [Phase 2](.scratch/unified-classroom-hub-phase-2/spec.md), [Phase 3](.scratch/unified-classroom-hub-phase-3/spec.md), and [Phase 4](.scratch/unified-classroom-hub-phase-4/spec.md) (all `resolved`, `ADR-0019`, `ADR-0020`).

---

## Explicit Scope Boundaries

- **Biometric & PII separation inside the Vault:** Keep classroom photos in their own `<vault>/classroom_photos/` namespace (separate from reusable curriculum `assets/` and `inbox/`), keep student face matching strictly opt-in per child, and store raw face embedding vectors only in device-local caches outside `vault.db` (never synced over the network or included in backups).
- **Offline & local-first:** Keep the **Vault**, saved materials, classroom observations, photos, face matching, and reference features available offline. Store data in the local **Vault** or device-local storage as appropriate. Optional Gemini requests require network access. Teachers can still open saved worksheets, **Lesson** notes, observations, and classroom photos without Gemini.
