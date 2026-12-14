# Unified Classroom Hub — Phase 2: FieldNotes on Desktop, iPhone & Embedded MCP

Status: resolved

## Problem Statement

Phase 1 ([spec](../unified-classroom-hub-phase-1/spec.md)) establishes the unified Classroom Hub SQLite schema, HLC peer-to-peer sync, `classroom_photos` blob sync, and pure-Rust `@Student`/`#domain` quick-capture parser inside `cubby-core`. However, teachers cannot yet capture classroom **Observations** or **Unsorted Notes**, spot under-observed **Students** on the **Coverage Radar**, manage their **Class** roster and **Report Sections**, write **Monthly Reports**, or use **Gemini** / desktop MCP to triage raw notes and draft narratives. Phase 2 delivers the complete FieldNotes workflow across macOS desktop, iPhone, and MCP—keeping the iPhone fast and single-purpose for in-classroom visibility and capture, and the MacBook calm and structured for triage, roster configuration, and monthly narrative writing.

## Solution

Wire Phase 1's Roster and FieldNotes domain capabilities through three cohesive surfaces:

1. **macOS Desktop (Svelte 5 + Tauri IPC + `session/protocol.rs`):** Add a single **Classroom** entry to the **Vault** sidebar (matching the `Assets | Lessons` and `Month | Upcoming` workspace-tab pattern) with `Daily Log | Students | Reports` top tabs, silent active-**Class** auto-selection (no Class name cluttering headers), triple-entry quick capture (`⌘K` leading `@`, global `⌘J` modal, and compact inline **Daily Log** bar), inline **Unsorted Notes** convert/split/dismiss triage, a live **Student Peek** drawer, slide-over **Student Inspector** + quiet `Manage Class` settings, and a **Zen Section-Synced Report Studio** backed by `monthly_reports.draft_text` Markdown.
2. **iPhone Companion (SwiftUI + `cubby-ffi` UniFFI):** Fold weekly **Prep** (`PrepTabView`) into a top segmented control inside Tab 1 (**Plan**: `Timetable | Prep`) so Tab 2 becomes **Class** (`Notes | Roster`) within a clean 5-tab bar (`Plan`, `Class`, `Gemini`, `Library`, `Calendar`). Prioritize instant **Coverage Radar** visibility and one-handed / voice-dictated capture (`@Student #domain` quick-insert chips and 1-tap **Unsorted** dump), with **Unsorted Notes** Gemini handoff and read-only **Student** timelines and **Monthly Reports** in `Roster`.
3. **MCP Surface (Desktop Stdio + iOS `McpMode::EmbeddedMobile`):** Expose read, capture, atomic triage, collation, and drafting MCP tools plus `triage-unsorted-notes` and `draft-monthly-report` prompts across both desktop stdio MCP and iPhone's embedded **Gemini** host—while excluding all Class/Student/Domain/Section/Report deletions and biometric fields from MCP and gating destructive or `teacher_edited`-overwriting mutations behind native iPhone confirmation cards.

> **Rust / FFI Scope Callout:** Phase 2 modifies `crates/cubby-core` (desktop session protocol ops, Specta types, and MCP tools/resources/prompts), `src-tauri/` (Specta `src/lib/bindings.ts` regeneration and managed student avatar media/picker plumbing), and `crates/cubby-ffi` (UniFFI Classroom read models, mutations, and quick-capture parser/autocomplete exports, requiring a `CubbyCore.xcframework` rebuild via `scripts/verify-ios.sh --rebuild-xcframework`).

---

## User Stories

### Unobtrusive Active Class Handling (Desktop & iPhone)

1. As a teacher who teaches one **Class** for an entire school year, I want **Cubby** to auto-select my single active **Class** silently without displaying the Class name or a Class switcher in the **Daily Log** or iPhone **Class** headers, so that workspace headers stay calm and uncluttered.
2. As a teacher opening **Classroom** in a **Vault** with zero **Classes** yet, I want a clean first-run setup card on Mac (and a gentle setup/pair prompt on iPhone) to create my **Class** and initial **Students** without hunting through settings.
3. As a teacher transitioning at the end of a school year, I want rare **Class** management (renaming, changing the **Coverage Radar** target, archiving a past **Class**, creating a new **Class**, or switching if more than one active **Class** exists) tucked unobtrusively inside `Classroom → Students` (`Manage Class ⋯`) on Mac and only revealed in `Roster`'s `⋯` menu on iPhone when multiple active **Classes** exist.

### Desktop Daily Log, Quick Capture & Unsorted Notes Triage

4. As a teacher on Mac, I want a single **Classroom** entry in the left sidebar (showing a badge when **Unsorted Notes** > 0) with top workspace tabs for `Daily Log | Students | Reports`, so that **Cubby**'s sidebar stays uncluttered and matches the `Assets | Lessons` and `Month | Upcoming` conventions.
5. As a teacher, I want `⌘K` to stay **Cubby**'s Global Command Palette (now also searching **Students** and **Observations**, and listing Classroom commands in `>` mode), while typing a leading `@` inside `⌘K` flips it straight into Quick Observation Capture so I can log a moment from any screen without leaving my place.
6. As a teacher, I want a dedicated global `⌘J` Quick Capture modal (for `@Student` notes, whole-**Class** notes without `@`, **Unsorted Note** dumps, **Quote** / **Milestone** / **Starred** toggles, optional **Context**, and timestamp override) alongside a compact inline bar at the top of the **Daily Log** that expands on focus.
7. As a teacher, I want `@Student` / `#domain` autocomplete and live parsing backed directly by Phase 1's pure-Rust parser, showing inline 1-click disambiguation chips for ambiguous `@` mentions (blocking silent misattribution) and explicit *Keep as plain text* or *Create Learning Domain* choices for unknown `#` tokens.
8. As a teacher, I want the **Coverage Radar** in the **Daily Log** to default to each **Student**'s open reporting window (since the day after their latest **Monthly Report** `period_end`, falling back to the last 30 days if they have no prior report), with a subtle switcher (`Since last report` / `Last 30 days` / `Last 14 days`) and filter pills (`Needs Notes (<target)`, `No Quote Yet`, `All`).
9. As a teacher, I want waiting **Unsorted Notes** (from iPhone or pasted raw text) surfaced in a collapsible inline banner/drawer at the top of the **Daily Log** where I can **Convert** a note into one **Observation**, **Split** a multi-child brain-dump into multiple **Observations** in one atomic transaction that clears the source **Unsorted Note**, or **Dismiss** it.
10. As a teacher, I want clicking any **Student** pill in the **Coverage Radar** or **Daily Log** to open a right-hand **Student Peek** drawer showing their window count vs target, **Quotes** (highlighting already-used vs unused), recent **Observations**, `+ Log for [Name]`, and `Open Monthly Report →` without navigating away.
11. As a teacher, I want to edit or delete (with confirmation) any **Observation** inline from the **Daily Log** or **Student Peek** drawer.

### Desktop Students, Learning Domains & Report Sections

12. As a teacher, I want `Classroom → Students` to show a clean roster list (active **Students** by default, with an archived filter toggle) displaying each child's avatar (color swatch or optional managed avatar photo), full name, `@short_name`, aliases, pronouns, and current-window observation count.
13. As a teacher, I want clicking a **Student** row to open a slide-over **Student Inspector** where I can edit details, upload or remove a managed avatar photo via native macOS file picker (stored under `classroom_photos/avatars/`), browse their full observation & report history, **Archive / Restore** them (primary action for mid-year leavers), or permanently delete them behind an explicit confirmation dialog.
14. As a teacher, I want a quiet `Manage Class ⋯` modal (also reachable via `Configure Sections` in **Reports**) with tabs for **Class Settings**, ordered **Report Sections** mapped to **Learning Domains** (auto-seeded with an editable default set when creating a new **Class**), and **Vault**-level **Learning Domains** (add, rename, recolor, delete).
15. As a teacher, I want Phase 3 biometric/face-matching controls (`face_consent`, face enrolment) and **Semester** administration kept out of Phase 2's UI so there are no empty or non-functional placeholders.

### Desktop Monthly Narrative Report Studio

16. As a teacher, I want `Classroom → Reports` to open the **Report Studio** with a top **Class Stepper** (`← Maya Chen (1 of 6) →`, plus a status dropdown showing `todo` / `draft` / `done` pills) and a **Cycle / History** selector to inspect previous report periods.
17. As a teacher, I want a **Start Report Cycle** action where I pick one cutoff date (`period_end`, defaulting to today) and an optional period label, and **Cubby** automatically initializes each active **Student**'s `period_start` to the day after their previous **Monthly Report**'s `period_end` (or a chosen start date for first-ever reports), while still allowing per-student date overrides.
18. As a teacher, I want a **Section View** (default) that pairs each **Report Section**'s collated observations on the left directly across from its narrative editor block on the right—cleanly serialized as `### <Section Name>` Markdown headings inside `monthly_reports.draft_text` (preserving any prose outside known headings)—plus a 1-click toggle to **Full Markdown**, **Copy Markdown**, and **Copy Plain Text** for pasting into school portals.
19. As a teacher, I want observations in the window grouped under their mapped **Report Sections** (with an **Unmapped / General** bucket so untagged notes are never hidden), allowing me to group related notes into a **Progression** (with an editable growth summary) or **Duplicate Cluster**, **Unfold** any grouped observation (saving a durable teacher override), and click **Cite / Mark Used** to link observations (`report_observations`).
20. As a teacher, I want any **Quote** already cited in an earlier **Monthly Report** to display a clear `⚠ Used in <Previous Period>` warning badge so I never accidentally repeat the same quote across reports.
21. As a teacher, I want editing a narrative in **Report Studio** to set `teacher_edited = true` (protecting my wording from accidental MCP overwrites), and **Mark Done ✓** to mark the report complete (reopenable anytime).
22. As a teacher, I want **Daily Log**, **Students**, and **Report Studio** to auto-refresh via `vault_db_watcher` when iPhone sync or desktop MCP updates `vault.db`—while never clobbering unsaved keystrokes in an active **Report Studio** editor (showing a non-intrusive *"External update available — Reload"* banner if that exact report changed externally).

### iPhone Companion (`Plan` + `Class`)

23. As a teacher on iPhone, I want weekly **Prep** folded into a top segmented control inside Tab 1 (**Plan**: `Timetable` default | `Prep` with remaining count), keeping a clean 5-tab bar (**`Plan` · `Class` · `Gemini` · `Library` · `Calendar`**) while preserving Now & Next, `PrepTabView`, the persistent top-bar Sync pill, Settings, and `AudioMiniPlayerBar`.
24. As a teacher on iPhone, I want Tab 2 (**Class**) to have **no Class name in the header**, switching cleanly between `Notes` and `Roster` (ready for `Photos` in Phase 3), with a subtle tab badge only when **Unsorted Notes** > 0.
25. As a teacher on iPhone during class, I want `Class → Notes` to prioritize two things above all else:
    - Immediately seeing who needs closer observation via a top **Coverage Radar** strip (same open-window logic as Mac, under-target children surfaced first; tapping a child opens/focuses quick capture prefilled with `@Name `), and
    - Capturing notes effortlessly one-handed via the Rust `@Student`/`#domain` parser with tappable quick-insert student & domain chips above the keyboard, inline disambiguation chips, `Quote` / `Milestone` / `Star` toggles, and a 1-tap **`Unsorted`** toggle for quick voice-dictated brain-dumps.
26. As a teacher on iPhone, I want waiting **Unsorted Notes** surfaced in a compact banner in `Class → Notes` that opens a queue sheet to **Promote**, **Dismiss**, or tap **✨ Triage with Gemini** (handing off directly to the `Gemini` tab with those waiting notes).
27. As a teacher on iPhone, I want `Class → Roster` to show the active roster (including synced student avatars when present) and open a **Student Detail** view with that child's **Observations** (`All | Quotes | Milestones`), a `+ Log Note` action, and read-only **Monthly Reports** (with Copy/Share), while keeping roster, domain, and section administration on MacBook.

### MCP & `McpMode::EmbeddedMobile` Safety Guardrails

28. As a teacher using desktop MCP (Claude/Cursor) or iPhone's embedded **Gemini**, I want `get_vault_overview` / `vault://overview` to include a lightweight `classroom` summary alongside dedicated Classroom tools for reading the roster, checking the **Coverage Radar**, searching/listing **Observations** and **Unsorted Notes**, capturing observations or unsorted notes, atomically triaging **Unsorted Notes**, creating **Collation Groups**, and drafting **Monthly Reports**.
29. As a teacher, I want destructive Class/Student/Domain/Section/Report deletions and all biometric/face-matching fields completely excluded from MCP, and I want iPhone's embedded **Gemini** (`McpMode::EmbeddedMobile` + `GeminiMCPHost`) to pause on a native confirmation card before executing `delete_observation`, `dismiss_unsorted_note`, or any `save_monthly_report_draft` call that overwrites a `teacher_edited` report.

---

## Implementation Decisions

> All Rust backend work builds strictly on the Phase 1 behavioral contract in `.scratch/unified-classroom-hub-phase-1/spec.md` without assuming unmerged Phase 1 symbol names. Follow [docs/standards/rust.md](../../docs/standards/rust.md), [docs/standards/svelte.md](../../docs/standards/svelte.md), and [docs/standards/ios.md](../../docs/standards/ios.md).

### 1. Desktop Session Protocol, Tauri IPC & Live Refresh (`crates/cubby-core`, `src-tauri/`)

- **Session Protocol (`crates/cubby-core/src/session/protocol.rs`):** Add typed Specta-exported Classroom ops delegating to Phase 1's `Vault` domain modules:
  - **Bootstrap & Roster:** get classroom workspace state (active Class resolution, Classes list, active/archived Students, Learning Domains, Class Report Sections, waiting Unsorted Notes count), Class CRUD + archive/unarchive (auto-seeding editable starter **Report Sections** on new Class creation: *Overview*, *Social & Self-Help* → Social/Self-Help, *Motor Skills* → Motor, *Language & Inquiry* → Language/Inquiry/Numeracy), Student CRUD + archive/unarchive + delete, Student managed avatar upload (copy-and-verify into `classroom_photos/avatars/`) and clear, Learning Domain CRUD, and Report Section CRUD + reorder + domain mapping updates.
  - **Quick Capture & Daily Log:** expose Phase 1's pure-Rust quick-capture parse & inline autocomplete helpers over IPC (so desktop UI never re-implements `@`/`#` parsing in TypeScript), Observation list/search/filter + CRUD, Coverage Radar query (supporting `"since_last_report"` with 30-day fallback, `"last_30_days"`, and `"last_14_days"`, returning per-student observation counts, target, and quote counts), and Unsorted Note capture, atomic multi-observation triage/split, and dismissal.
  - **Report Studio:** list report cycles/history, batch-initialize a report cycle for a Class given `(period_end, period_label, default_first_period_start)`, get hydrated **Monthly Report** detail (window, status, `draft_text`, `teacher_edited`, section-collated observations, unmapped observations, **Collation Groups**, durable unfold overrides, linked `report_observations`, and `used_in_previous_report` metadata for every **Quote**), update report window/draft/status/cited observations, and **Collation Group** CRUD + unfold-override toggles.
- **Tauri Media & Bindings (`src-tauri/`):**
  - Regenerate `src/lib/bindings.ts` via Specta.
  - Provide safe local avatar image serving/reading for `classroom_photos/avatars/...` (strictly path-validated inside the active **Vault**'s `classroom_photos/avatars/` directory, never exposing `enrolments/`).
  - Reuse `vault_db_watcher` notifications so desktop Classroom stores refresh automatically after LAN sync or desktop stdio MCP mutations while guarding dirty **Report Studio** drafts against clobbering (displaying an inline *"External update available — Reload"* banner when the active report's `updated_at` changes while dirty).

### 2. Desktop Svelte 5 UI (`src/`)

- **Navigation & Store Architecture:**
  - Add a single `Classroom` entry to `VaultSidebar.svelte` (with amber **Unsorted Notes** count badge when > 0), selecting `{ kind: 'classroom', tab: 'dailyLog' | 'students' | 'reports' }`.
  - Create a modular Svelte 5 rune store (`src/lib/store/classroom.svelte.ts`) under `vaultStore` managing silent active-Class selection (persisted per-Vault only if >1 active Class exists, otherwise silently auto-selecting the single active Class), Daily Log filters, Student Peek state, Unsorted triage state, and Report Studio state.
- **Command Palette & Global Shortcuts (`src/lib/commands/`):**
  - Keep `⌘K` bound to Cubby's Global Command Palette; extend search to index active **Students** and **Observations** and register Classroom navigation/action commands in `COMMAND_REGISTRY` (including Vim `g`-chords, e.g. `g l` Daily Log, `g s` Students, `g r` Reports).
  - When a user types a leading `@` inside `⌘K`, transition the palette seamlessly into Quick Observation Capture mode backed by the Rust parser/autocomplete.
  - Register global `⌘J` shortcut opening the Quick Capture modal from any workspace (supporting whole-Class notes, `@Student` mentions, `Unsorted` mode, `Quote`/`Milestone`/`Starred` toggles, `Context`, and date/time).
- **Daily Log (`ClassroomWorkspace` → `DailyLogView`):**
  - Compact top inline composer expanding on focus, sharing the same Rust-backed `@`/`#` autocomplete, live clean-prose preview, inline ambiguous-`@` candidate resolution pills (blocking save until resolved or dismissed as plain text), and unknown-`#` *Keep as plain text / Create Learning Domain* prompt.
  - Compact **Coverage Radar** bar with window selector (`Since last report ▾`, `Last 30 days`, `Last 14 days`) and filter chips (`Needs Notes`, `No Quote Yet`, `All`).
  - Collapsible top **Unsorted Notes** triage banner/drawer supporting **Convert**, atomic **Split** (2+ observations), **Dismiss**, and **Paste Raw Note**.
  - Chronological observation feed with filters (search, student, domain, quotes, milestones, starred), inline edit/confirm-delete, and a right-hand **Student Peek** drawer on clicking any student chip.
- **Students & Quiet Configuration (`StudentsView` + `StudentInspectorDrawer` + `ManageClassModal`):**
  - Clean active/archived roster table with slide-over **Student Inspector** (fields, avatar upload/remove, observation & report history, primary **Archive/Restore**, secondary confirmed delete).
  - Subtle `Manage Class ⋯` button opening tabbed modal for **Class Settings**, ordered **Report Sections** (with domain mapping), and **Learning Domains**. Zero Phase 3 face/consent or Semester UI.
- **Zen Section-Synced Report Studio (`ReportStudioView`):**
  - Top **Class Stepper** (`← Student (i of N) →` + status dropdown) + **Cycle / History** picker + **Start Report Cycle** modal.
  - Pure Markdown section-sync utility (`src/lib/utils/reportMarkdown.ts`): splits `draft_text` on `### <Section Name>` headings into per-section editor blocks paired side-by-side with each section's collated evidence cards, preserves any prose outside known headings in an unsectioned block so nothing is ever lost, and serializes cleanly back to Markdown on autosave/save.
  - 1-click toggle between `Section View` and `Full Markdown`, plus **Copy Markdown** and **Copy Plain Text** (stripping Markdown syntax for school portals).
  - Evidence cards support grouping into **Progressions** (with editable summary) or **Duplicate Clusters**, **Unfold** overrides, **Cite / Mark Used** toggles, and `⚠ Used in <Period>` badges on previously cited **Quotes**.

### 3. `cubby-ffi` UniFFI Bridge & iPhone Companion (`crates/cubby-ffi`, `ios/`)

- **UniFFI Exports (`crates/cubby-ffi`):**
  - Export coarse, Swift-ergonomic Classroom read models and async mutations on `CubbyMobileEngine` (all executed via `run_blocking` off `MainActor`):
    - Active Class resolution & minimal Class summary list (for the hidden multi-class switcher).
    - `ClassNotesView` (open-window **Coverage Radar** items sorted under-target first, waiting **Unsorted Notes**, recent **Observations**, active **Students** & **Learning Domains** for quick-insert chips).
    - `StudentTimelineView` (student profile + local avatar path if synced, chronological observations, read-only **Monthly Reports**).
    - Quick-capture parser & autocomplete exports (reusing Phase 1's pure-Rust parser directly over FFI so iPhone and Mac resolve `@Student` / `#domain`, CJK, aliases, and ambiguities identically).
    - Mutations: create/update/delete **Observation**, capture **Unsorted Note** (`source: 'quick_capture'`), promote/triage or dismiss **Unsorted Note**, and minimal first-run Class creation if an unpaired iPhone has zero Classes.
  - Rebuild `CubbyCore.xcframework` with `scripts/verify-ios.sh --rebuild-xcframework`.
- **iPhone 5-Tab Restructure (`ios/Sources/CubbyAppCore/`):**
  - Update `CubbyTab` to `.plan`, `.classroom`, `.gemini`, `.library`, `.calendar`.
  - **Tab 1 — `PlanTabView`:** Top segmented control (`Timetable` default | `Prep` showing remaining count), wrapping the existing `TimetableTabView` and `PrepTabView` inside a single `NavigationStack` with the shared Sync pill, Settings button, and `AudioMiniPlayerBar`. Preserve the remaining Prep badge on `Plan`.
  - **Tab 2 — `ClassTabView`:** No Class name in the navigation header; clean top segmented control (`Notes` | `Roster`) and tab badge when **Unsorted Notes** > 0.
    - **`Notes` segment:** Top horizontal **Coverage Radar** strip (under-target students first; tap chip → opens/focuses composer prefilled with `@Name `), compact amber **Unsorted Notes** banner (when > 0) opening the queue sheet with **Promote**, **Dismiss**, and **✨ Triage with Gemini** deep-link, fast **Quick Capture** composer with above-keyboard tappable `@Student` & `#domain` chips, `Quote`/`Milestone`/`Star` toggles, inline disambiguation chips, and a 1-tap `Unsorted` dictation mode toggle, followed by the day-grouped **Daily Log** feed (edit + confirmed delete).
    - **`Roster` segment:** Read-only active roster list pushing `StudentDetailView` (`All | Quotes | Milestones` observation filter, `+ Log Note` button, and read-only **Monthly Reports** with Copy/Share). Show a `Switch Class` option in `⋯` only when >1 active Class exists.
  - Refresh `ClassStore` automatically after `SyncStore` sync completion and after `GeminiStore` vault mutations.

### 4. MCP Server & `McpMode::EmbeddedMobile` Guardrails (`crates/cubby-core/src/mcp/`, `ios/Sources/CubbyGemini/`)

- **Overview & Resources:**
  - Extend `get_vault_overview` and `vault://overview` with a `classroom` summary object (active Class ID/name, active student count, under-target student count, waiting **Unsorted Notes** count, open/draft **Monthly Reports** count).
  - Add read-only resource `vault://classroom/roster` returning active Class roster, **Learning Domains**, and **Report Sections** (strictly omitting `face_consent` and any photo/biometric fields).
- **Tools (`crates/cubby-core/src/mcp/classroom.rs`):**
  - *Read-only (`readOnlyHint: true`, `destructiveHint: false`):* `get_classroom_roster`, `get_coverage_radar`, `list_observations`, `list_unsorted_notes`, `list_monthly_reports`, `get_monthly_report`.
  - *Constructive writes (`readOnlyHint: false`, `destructiveHint: false`):* `create_observation` (accepts either structured IDs or `quick_text` parsed by Phase 1's parser, returning structured ambiguity/unmatched errors without guessing), `update_observation`, `capture_unsorted_note`, `triage_unsorted_note` (atomic 1..N observation creation + source unsorted removal), `upsert_collation_group` (honoring durable unfold overrides unless explicitly cleared), `save_monthly_report_draft` (rejects overwriting when `teacher_edited == true` unless `overwrite_teacher_edited: true`).
  - *Destructive (`destructiveHint: true`):* `delete_observation`, `dismiss_unsorted_note`.
  - *Explicitly excluded from MCP:* deleting **Classes**, **Students**, **Learning Domains**, **Report Sections**, or **Monthly Reports**, and any biometric/face-matching fields or tools.
- **Prompts (`crates/cubby-core/src/mcp/prompts.rs`):**
  - `triage-unsorted-notes`: instructs the model to inspect roster & domains, split multi-child notes accurately without guessing ambiguous names, and ask before dismissing raw notes.
  - `draft-monthly-report`: instructs the model to call `get_monthly_report`, organize prose under the Class's **Report Sections**, avoid any **Quote** already cited in an earlier report, optionally maintain **Collation Groups**, and never overwrite `teacher_edited` drafts without explicit confirmation.
- **Embedded Mobile Guardrails (`McpMode::EmbeddedMobile` & `GeminiMCPHost.swift`):**
  - Register `delete_observation` and `dismiss_unsorted_note` in `MOBILE_CONFIRMATION_REQUIRED_TOOLS` and update `McpServer` system instructions for both `LocalDesktop` and `EmbeddedMobile`.
  - Update `GeminiMCPHost.evaluateSafety` and `buildPendingToolCall` so:
    1. `delete_observation` and `dismiss_unsorted_note` always pause on a native confirmation card naming the affected student/note excerpt.
    2. `save_monthly_report_draft` pauses on a native confirmation card whenever `overwrite_teacher_edited == true` (clearly warning that the teacher's manually edited draft will be replaced).
    3. Add human-readable activity pill labels for every Classroom MCP tool and support the **✨ Triage with Gemini** contextual handoff from `Class → Notes` (pre-attaching waiting **Unsorted Notes** context into a chat turn).

---

## Testing Decisions

Every layer must be tested through real Rust-backed seams — never emulating **Vault**, parser, or MCP behavior in TypeScript or Swift fakes ([ADR-0004](../../docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md), [ADR-0016](../../docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md)).

1. **`cubby-core` (Rust — `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`):**
   - **Session protocol seam:** Test all Classroom protocol ops against a real `Vault` (silent single-class resolution, starter **Report Section** seeding, quick-capture parse/ambiguity/autocomplete, Coverage Radar window calculations, atomic multi-observation **Unsorted Note** split, Report Cycle auto-chaining, **Collation Groups**, and **Quote** cross-report reuse tracking).
   - **MCP seam (`LocalDesktop` + `EmbeddedMobile`):** Verify `get_vault_overview` Classroom summary, every new tool, structured ambiguity rejection on `create_observation`, `teacher_edited` refusal unless `overwrite_teacher_edited: true`, `triage-unsorted-notes` / `draft-monthly-report` prompts, absence of forbidden roster/class/report delete & biometric tools, and `tool_requires_confirmation` for `delete_observation` and `dismiss_unsorted_note`.
2. **Desktop Svelte 5 (`npm run check` + `npm test`):**
   - **Pure utility tests:** `reportMarkdown.ts` round-trip section splitting/re-joining (preserving unsectioned prose and plain-text export).
   - **Real `StdioVaultClient` UI integration tests:** Single `Classroom` sidebar nav & Unsorted badge, `⌘K` leading `@` quick capture & `⌘J` modal, inline disambiguation for ambiguous `@` mentions and unknown `#` domains, **Coverage Radar** window & filter pills, **Unsorted Notes** split-triage, **Student Peek** & **Student Inspector**, `Manage Class` sections/domains, **Report Studio** Section View ↔ Full Markdown + Quote reuse warning + `teacher_edited` flag, and `vault_db_watcher` external-update preservation when dirty.
3. **iOS Companion (`scripts/verify-ios.sh --rebuild-xcframework --ios-sim`):**
   - **Swift Testing (`@Test`, parallel suites, real `CubbyCore.xcframework`):**
     - `Plan` tab switching (`Timetable` default | `Prep`) with badge counts preserved.
     - `ClassStore` against real local `CubbyClient` vaults: silent active Class loading, **Coverage Radar** ordering, Rust-backed `@`/`#` quick capture & disambiguation, **Unsorted Notes** capture/promote/dismiss, and **Student Detail** timeline + read-only **Monthly Reports**.
     - `GeminiMCPHost` safety tests verifying native confirmation cards trigger for `delete_observation`, `dismiss_unsorted_note`, and `save_monthly_report_draft(overwrite_teacher_edited: true)`, while constructive reads/logging auto-execute with accurate activity pill labels.

---

## Out of Scope

- **Photo Activities**, **Activity Rosters**, **Classroom Photos**, **Photo Tags**, **Reference Gallery**, **Student** `face_consent` / Face Enrolment UI, **Semester** management UI, CoreML model integration, and Semester Photo Reports (Phase 3).
- iPhone `Class → Photos` segment and Share Extension routing to Classroom Photos (Phase 3).
- Full **Report Studio** writing/collation UI and roster/section administration UI on iPhone (kept on MacBook; iPhone provides read-only **Monthly Reports** and **Gemini** drafting/triage handoff).
- Legacy standalone `fieldnotes.db` / Photo Coverage `vault.db` importer and iPhone semester photo storage pruning controls (Phase 4).

---

## Further Notes

- Canonical vocabulary updated in [GLOSSARY.md](../../GLOSSARY.md) under **Classroom** (adding **Daily Log**, **Coverage Radar**, and **Report Studio**).
- Foundational contract: [Phase 1 Spec](../unified-classroom-hub-phase-1/spec.md).
- Relevant ADRs: [ADR-0004](../../docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md), [ADR-0010](../../docs/adr/0010-rust-stdio-mcp-server.md), [ADR-0015](../../docs/adr/0015-zero-cloud-hlc-peer-sync.md), [ADR-0016](../../docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md), and [ADR-0019](../../docs/adr/0019-classroom-hub-biometric-separation-and-coreml.md).
