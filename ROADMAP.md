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
- **Goal:** Provide a calm, single-day vertical workspace for morning classroom setup and active teaching, without the visual density of the full weekly **Timetable** grid or library.
- **Scope:**
  - Displays today's **Calendar Events**, chronological **Slots** with expanded **Lesson** notes, and **Todos** due today.
  - Includes a morning **Props** grab-list scoped to today's active **Slots**.
  - Quick-action access to scheduled **Assets**: one-click audio playback (songs/chants) and native Quick Look / open for slides, PDFs, and flashcards.
  - On iPhone, build on the existing daily **Timetable**, Morning Props and resource shortcuts with **Now & Next** and a **Lesson** reading mode. See [iPhone classroom priorities](#iphone-classroom-priorities).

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

### 7. Replace an Asset’s File
- **Status:** Planned (`needs-triage`)
- **Goal:** Let a teacher replace a file with a revised copy, including a Gemini-generated version, without relinking the **Asset** everywhere it is used.
- **Scope:**
  - Default to **Save as new Asset**. Offer **Update existing Asset** to replace the file while preserving the **Asset** ID, **Lesson** and **Timetable** links, **Asset Group** membership, **Themes**, **Tags**, notes and print settings.
  - Warn before replacing a file used by multiple **Lessons** and show which **Lessons** will be affected.
  - Add replacement support in the Rust **Vault** and verify that the revised file syncs between devices under the same **Asset** ID.
- **Open question:** How should replacement affect **Already Made** and completed **Prep Steps** when physical copies may be out of date?

### 8. Unified Classroom Hub (Observations, Photo Coverage & Reporting)
- **Status:** Planned (`needs-triage`)
- **Goal:** Merge daily student observation journaling (FieldNotes) and classroom photo coverage + ML face tagging (Photo Coverage) into **Cubby** under a single shared student roster, reusing **Cubby**'s LAN peer-to-peer sync, UniFFI iOS companion, Share Extension, and embedded Gemini MCP across macOS and iPhone.
- **UI Shape:**
  - **macOS Desktop:** New **Classroom** sidebar section below **Prep** (`Daily Log`, `Photo Activities`, `Students`, `Reports` with Monthly Narrative + Semester Photo sub-tabs).
  - **iPhone Companion:** Fold weekly `Prep` into a top segment inside `Timetable` (`Plan`) to keep a clean 5-tab bar with a dedicated **Class** tab (`Notes`, `Photos`, `Roster`), plus embedded **Gemini** MCP support for triaging unsorted notes and drafting reports.
- **Phased Delivery:**
  - **Phase 1 — Unified Data Model, Sync & Blob Foundation (`cubby-core`):** [Feature spec](.scratch/unified-classroom-hub-phase-1/spec.md) (`ready-for-agent`).
    - Add UUID-keyed SQLite migration (`0010_classroom_hub.sql`) with HLC insert/update/delete triggers registered in `SYNC_DOMAIN_TABLES` and `TABLE_SCHEMAS` for shared **Classes**, **Students** (unified roster + opt-in `face_consent`), **Semesters** (with Phase 4 `archived` flag), **Learning Domains**, **Observations** (with **Quotes**, **Milestones**, starred, context), **Unsorted Notes**, **Report Sections**, **Monthly Reports** (explicit date windows), **Collation Groups** (**Progressions** & **Duplicate Clusters**), **Photo Activities**, **Activity Rosters**, **Classroom Photos**, **Photo Tags**, **Reference Gallery** pointers, box-keyed face rejections/dismissals, and **Photo Report Selections**.
    - Extend content-addressed SHA-256 blob sync (`BlobKind::ClassroomPhoto`) under `<vault>/classroom_photos/` (`photos/`, `avatars/`, `covers/`, `enrolments/`) so classroom photos sync over LAN separately from curriculum `assets/` and `inbox/`.
    - Port pure-Rust `@Student`/`#domain` quick-capture parsing and Photo Coverage's face-gallery cosine matching (`FLOOR = 0.60`, `MARGIN = 0.30`, `GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`, `IOU_MATCH = 0.5`) into `cubby-core`, with a device-local SQLite face cache stored outside `vault.db` (`ADR-0019`).
  - **Phase 2 — FieldNotes on Desktop, iPhone & Embedded MCP:**
    - Wire Roster and FieldNotes operations through the desktop session protocol, `cubby-ffi` UniFFI bridge, and `cubby-core` MCP server (both desktop stdio MCP and iOS `McpMode::EmbeddedMobile` with safety guardrails).
    - Build Svelte 5 desktop views for **Students**, **Daily Log** (`⌘K` Quick Note, **Coverage Radar**, **Unsorted** triage), and **Monthly Narrative Report Studio**.
    - Build the iPhone **Class → Notes & Roster** views with Coverage Radar, quick `@Student #domain` capture, and **Unsorted Notes** capture synced to Mac.
  - **Phase 3 — Photo Coverage + On-Device CoreML Face Tagging:**
    - Convert `yunet.onnx` and `sface.onnx` once to CoreML (`YuNet.mlpackage` + `SFace.mlpackage`) and run the same CoreML inference stack on **both** macOS desktop and iPhone behind a thin `FaceInferencePort` so both devices run on-device face detection/embeddings on the Apple Neural Engine with identical embeddings (`ADR-0019`).
    - Build iPhone **Class → Photos** with `PhotosPicker` multi-select import, Share Extension routing to Classroom Photos, inline one-tap `Name ✓` face-suggestion chips, compact review queue, and roster coverage counts.
    - Build Svelte 5 **Photo Activities**, **Student Face Enrolment**, and **Semester Photo Reports** (2 categories from `English`/`IB`/`Art`, 2–3 photos per student, folder export) into **Cubby** desktop, matching Photo Coverage's exact UX rules.
  - **Phase 4 — Legacy Data Import & Storage Hygiene:**
    - Add an optional one-time desktop importer for existing `fieldnotes.db` and Photo Coverage `vault.db` + `assets/` folders (with student-merge preview and SHA-256 photo verification).
    - Add **Classroom Storage** management and semester photo archiving/pruning controls so multi-year classroom photo archives don't fill up iPhone storage.

---

## iPhone classroom priorities

Use the MacBook for most planning and the iPhone for teaching, last-minute preparation and occasional sharing with colleagues. Items appear in suggested delivery order and are planned (`needs-triage`) unless marked otherwise.

### High priority

1. **Now & Next** — Open today's **Timetable** at the current **Slot**, highlight what's on now, show the next **Slot** and keep the rest of the day visible. Dim finished **Slots**. Keep notes, audio, previews and printing within easy reach.
2. **Lesson reading mode** — Render Markdown with clear headings, numbered steps and adjustable text size. Keep linked resources close to the instructions, offer an optional keep-awake setting and use a separate **Edit** action.
3. **Context-aware Gemini** — [Feature spec](.scratch/context-aware-gemini/spec.md) (`ready-for-agent`). Open **More → Ask Gemini** from any **Lesson**, including the originating **Slot** when available. Review **Planning Context** and edit prompts before sending. General and contextual **Planning Chats** share offline, versioned **Temporary Previews** for printing, sharing and selective saving.
   - Later, extend **Ask Gemini** to **Slots**, **Assets** and **Timetable Weeks**. File replacement remains [a separate feature](#7-replace-an-assets-file).
4. **Quick file sharing** — Open the iOS share sheet from generated worksheets, **Asset** details, **Timetable** resources, **Asset Groups** and **Lesson** attachments. Let teachers send one file or a selection to colleagues through apps such as WeChat without assembling a weekly **Bundle**.

### Medium priority

5. **Recently generated materials** — Find, preview, reprint or share recent Gemini creations without searching through chat history.
6. **Quick reflection** — Bring the “Note for next time” workflow in item 1 of Planned Features to the iPhone **Timetable** immediately after teaching.
7. **Todo editing and deletion** — Edit titles, notes, due dates and linked **Calendar Events**, or delete an existing **Todo** from the iPhone Calendar.
8. **Home Screen widget** — Show the next **Lesson** and its start time at a glance. Tap to open the relevant **Slot**.

### Low priority

9. **Tomorrow preview** — Jump directly to tomorrow's **Slots**, required **Props** and outstanding **Prep Steps** from today's view.

### Keep on the MacBook for now

Defer full **Timetable** and template editors, full **Lesson** creation forms, **Asset Group**, **Theme** and **Tag** administration, bulk metadata editing, advanced library filters, **Print Profile** administration, weekly **Bundle** creation and multiple **Vault** management. Gemini already handles occasional requests to place **Lessons**, **Assets** and **Asset Groups** in **Slots** on iPhone.

---

## Explicit Scope Boundaries

- **Biometric & PII separation inside the Vault:** Keep classroom photos in their own `<vault>/classroom_photos/` namespace (separate from reusable curriculum `assets/` and `inbox/`), keep student face matching strictly opt-in per child, and store raw face embedding vectors only in device-local caches outside `vault.db` (never synced over the network or included in backups).
- **Offline & local-first:** Keep the **Vault**, saved materials, classroom observations, photos, face matching, and reference features available offline. Store data in the local **Vault** or device-local storage as appropriate. Optional Gemini requests require network access. Teachers can still open saved worksheets, **Lesson** notes, observations, and classroom photos without Gemini.
