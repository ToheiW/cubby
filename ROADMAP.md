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
- **Goal:** Provide a calm, single-day vertical workspace for morning classroom setup and active teaching, without the visual density of the full weekly **Timetable** grid or library.
- **Scope:**
  - Displays today's **Calendar Events**, chronological **Slots** with expanded **Lesson** notes, and **Todos** due today.
  - Includes a morning **Props** grab-list scoped to today's active **Slots**.
  - Quick-action access to scheduled **Assets**: one-click audio playback (songs/chants) and native Quick Look / open for slides, PDFs, and flashcards.

### 4. Duplicate File Detection on Intake & Import
- **Status:** Planned (`needs-triage`)
- **Goal:** Keep the **Vault** clean over multiple school years and avoid splitting **Already Made** flags, **Prep Steps**, **Print Profiles**, or notes across duplicate copies of the same file.
- **Scope:**
  - Compute SHA-256 content hashes for managed file **Assets** in the **Vault**.
  - Check incoming files during **Inbox** triage and direct import against existing **Vault** hashes.
  - When a match is found, warn the user with where the existing **Asset** lives (**Themes**, **Tags**, **Asset Group**, **Lessons**) and offer to reuse/link the existing **Asset** (and optionally move the redundant incoming file to macOS Trash) rather than importing a duplicate.

### 5. Global Command Palette (`Cmd+K`)
- **Status:** Planned (`needs-triage`)
- **Goal:** Make jumping anywhere in the **Vault** or triggering common workflows instantaneous from the keyboard.
- **Scope:**
  - Keyboard-triggered (`Cmd+K`) instant search across **Lessons**, **Assets**, **Asset Groups**, **Themes**, **Tags**, **Calendar Events**, **Todos**, and **Timetable Weeks** (supporting mixed English and CJK queries).
  - Quick commands for frequent actions such as jumping to today / next **Timetable Week**, opening the **Inbox**, batch-printing today's **Slots**, or adding a **Todo**.

### 6. Full Keyboard / Vim Canvas Navigation
- **Status:** Planned (`needs-triage`)
- **Goal:** Extend home-row Vim navigation beyond the Command Palette and global `g`-chords into full cursor-based navigation across grids, lists, and day cells.
- **Scope:**
  - Visible keyboard focus cursor with `h`/`j`/`k`/`l` and `Enter` across **Asset** grids/lists, **Lesson** grids/lists, **Timetable** **Slots**, and **Calendar** month cells.
  - Quick item actions from the keyboard cursor (e.g., `Space` Quick Look, open inspector, add to **Bundle**, print) without touching the mouse.

---

## Explicit Scope Boundaries

- **No photo management:** Classroom photo organization stays in a separate photos app.
- **No student/child records:** Individual student notes, rosters, attendance, and observations stay in a separate notes app.
- **Offline & local-first:** All roadmap features store data strictly inside the local **Vault** folder (or machine-local caches/settings where appropriate) with zero cloud dependencies.
