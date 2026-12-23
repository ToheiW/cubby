# Cubby Roadmap

Planned future features for **Cubby** (*Lesson Asset & Prep Vault*). All items follow the local-first, offline-capable single-teacher philosophy in [`PRODUCT.md`](PRODUCT.md) and the canonical domain language in [`GLOSSARY.md`](GLOSSARY.md).

When an item is ready to be scoped and built, expand it into a full spec under `.scratch/<feature-slug>/spec.md` per [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md).

---

## Planned Features

### 1. Printable 1-Page Daily / Weekly Plan & Sub Sheet
- **Status:** Planned (`needs-triage`)
- **Goal:** Produce a crisp, high-contrast printable sheet designed to clip to a whiteboard or hand to a co-teacher or substitute—complementing `.zip` **Bundles** with a classroom-ready reference.
- **Scope:**
  - Dedicated print-ready Daily and Weekly HTML/PDF layout generated directly from a **Timetable Week** (including read-only **Calendar Events**).
  - Shows each **Slot**'s time, label, **Lesson** aims/steps, **Props** required *inline per Slot*, and whether linked **Assets** are **Already Made** or need distributing.
  - Optional co-teacher/substitute mode for clean, scannable formatting.
  - One-click printing via `cubby-print` as well as save/reveal for WeChat sharing.

### 2. Full Keyboard / Vim Canvas Navigation
- **Status:** Planned (`needs-triage`)
- **Goal:** Extend home-row Vim navigation beyond the shipped Command Palette (`⌘K` / `/` / `:`) and global `g`-chords into full cursor-based navigation across grids, lists, and day cells.
- **Scope:**
  - Visible keyboard focus cursor with `h`/`j`/`k`/`l` and `Enter` across **Asset** grids/lists, **Lesson** grids/lists, **Timetable** **Slots**, and **Calendar** month cells.
  - Quick item actions from the keyboard cursor (e.g., `Space` Quick Look, open inspector, add to **Bundle**, print) without touching the mouse.

---

## iPhone classroom priorities

Use the MacBook for most planning and the iPhone for teaching, last-minute preparation and occasional sharing with colleagues. Items appear in suggested delivery order and are planned (`needs-triage`) unless marked otherwise.

### High priority

1. **Extend Ask Gemini beyond Lessons** — Extend the shipped **Lesson** **Ask Gemini** and **Planning Context** flow to **Slots**, **Assets** and **Timetable Weeks**.

### Medium priority

2. **Home Screen widget** — Show the next **Lesson** and its start time at a glance. Tap to open the relevant **Slot**.

### Keep on the MacBook for now

Defer full **Timetable** and template editors, full **Lesson** creation forms, **Asset Group**, **Theme** and **Tag** administration, bulk metadata editing, advanced library filters, **Print Profile** administration, weekly **Bundle** creation and multiple **Vault** management. Gemini already handles occasional requests to place **Lessons**, **Assets** and **Asset Groups** in **Slots** on iPhone.

---

## Shipped Milestones

Completed roadmap items are retained here for traceability with links to their resolved specifications:

- **Global Command Palette (`⌘K`) & Tier 2 Vim Chords** — [Spec](.scratch/command-palette/spec.md) (`resolved`, `ADR-0014`).
- **iPhone Companion, Local HLC Peer Sync & Embedded Gemini MCP** — [Spec](.scratch/ios-sync-and-embedded-mcp/spec.md) (`resolved`, `ADR-0015`, `ADR-0016`), including **Direct iPhone School-Copier Printing** ([Spec](.scratch/ios-direct-printing/spec.md), `ADR-0017`), **Lazy File Previews** ([Spec](.scratch/ios-file-previews/spec.md)), **Calendar Events on iPhone** ([Spec](.scratch/iphone-calendar-events/spec.md)), **Gemini Model Switcher** ([Spec](.scratch/gemini-model-switcher/spec.md)), **Now & Next** (`CurrentSlotCard` / `TeachingDay`), and **Lesson Reading Mode** (Markdown formatting, adjustable text size, optional keep-awake, separate Edit sheet).
- **Context-Aware Gemini on iPhone (Lessons & Temporary Previews)** — [Spec](.scratch/context-aware-gemini/spec.md) (`resolved`, `ADR-0018`).
- **Unified Classroom Hub (Observations, Photo Coverage, On-Device CoreML Face Tagging, Reporting, Legacy Import & Storage Archiving)** — Delivered across four phases: [Phase 1](.scratch/unified-classroom-hub-phase-1/spec.md), [Phase 2](.scratch/unified-classroom-hub-phase-2/spec.md), [Phase 3](.scratch/unified-classroom-hub-phase-3/spec.md), and [Phase 4](.scratch/unified-classroom-hub-phase-4/spec.md) (all `resolved`, `ADR-0019`, `ADR-0020`).
- **Quick "Next Time" Lesson Reflections & Class Pulse Planning Context** — [Spec](.scratch/lesson-reflections-and-class-pulse/spec.md) (`resolved`, `ADR-0021`), covering post-lesson reflections from Desktop and iPhone **Timetable** **Slots** and **Lesson** details, synced **Class Pulse** with pinned **Active Theme**, per-**Learning Domain** planning filters, and shared Desktop/Mobile MCP planning insights.
- **iPhone Classroom Companion Enhancements (Todo Editing & Deletion, Quick File Sharing, Recently Generated Materials, and Tomorrow Preview)** — Completed iPhone **Calendar** Todo editor (title, notes, due date, linked **Calendar Event**, and confirmed delete), native iOS share sheet support (single-file and multi-select) across **Asset** details, **Lesson** attachments, **Asset Groups**, and **Timetable** resources, the searchable **Recent Materials** sheet in the Gemini tab for previewing, printing, sharing, or saving generated creations across chats, and the 1-tap **Tomorrow** preview showing tomorrow's **Slots**, required **Props**, and checkable outstanding **Prep Steps** across week boundaries.
- **Duplicate File Detection on Intake & Import** — [Spec](.scratch/duplicate-file-detection/spec.md) (`resolved`), adding SHA-256 duplicate pre-checks during Desktop Direct Import (with review modal, reuse/link/merge, Asset Group conflict guard, and opt-in Trash cleanup) and size-prefiltered duplicate badges/inline resolution banners across single and batch **Inbox** triage.
- **macOS Timetable Day View (Default Launch & Morning Desk Mode)** — [Spec](.scratch/timetable-day-view/spec.md) (`resolved`), reframing the former "Today" Focus View into the default `Week | Day` macOS **Timetable** view with a pinned weekday readiness strip, chronological **Slots** with full planning parity, expanded **Lesson** cards (aims, latest **Lesson Reflection**, inline **Props**, and all linked **Assets** / **Asset Groups**), inline audio playback and native Quick Look, and a sticky context rail (**Prep Steps**, read-only **Calendar Events**, **Props**, conditional **Todos**, and **Unscheduled Tray**).
- **Replace an Asset’s File** — [Spec](.scratch/replace-asset-file/spec.md) (`resolved`), adding in-place file replacement under the same **Asset** ID across Desktop (**Asset** Inspector and **Inbox** triage), iPhone (preview-first Gemini **Temporary Previews** & **Recent Materials** with `replace_asset_id` suggestions, plus **Asset** Detail Files/Photos picker), and Desktop MCP (`replace_asset_file`), preserving metadata/links/print settings, warning on multi-**Lesson** usage (direct + **Asset Group**), resetting **Already Made** and current/future **Prep Steps** by default (with opt-out and past-week preservation), routing replaced/remotely overwritten Mac files to macOS Trash, cleaning up superseded synced files, and busting Desktop/iOS preview caches.
- **Bundle Printable PDF Upgrade** — [Spec](.scratch/bundle-printable-pdf/spec.md) (`resolved`, `ADR-0022`), replacing all five generated `.txt` files in **Timetable Week** and ad-hoc **Lesson** **Bundle** `.zip` exports with a single A4 portrait printable PDF (`Weekly Prep Guide (YYYY-MM-DD).pdf` / `Lesson Prep Guide (YYYY-MM-DD).pdf`) built via a reusable pure-Rust HTML/CSS + `pulldown-cmark` generator and rendered offline on macOS through a native `WKWebView` adapter (`BundlePdfRenderer`).

---

## Explicit Scope Boundaries

- **Biometric & PII separation inside the Vault:** Keep classroom photos in their own `<vault>/classroom_photos/` namespace (separate from reusable curriculum `assets/` and `inbox/`), keep student face matching strictly opt-in per child, and store raw face embedding vectors only in device-local caches outside `vault.db` (never synced over the network or included in backups).
- **Offline & local-first:** Keep the **Vault**, saved materials, classroom observations, photos, face matching, and reference features available offline. Store data in the local **Vault** or device-local storage as appropriate. Optional Gemini requests require network access. Teachers can still open saved worksheets, **Lesson** notes, observations, and classroom photos without Gemini.
