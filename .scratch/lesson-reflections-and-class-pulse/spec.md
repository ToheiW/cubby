# Lesson Reflections & Class Pulse Planning Context

**Status:** Design settled (`/grill-with-docs`)
**ADR:** [ADR-0021](../../docs/adr/0021-lesson-reflections-and-class-pulse-planning-context.md)
**Glossary Terms Added:** **Lesson Reflection**, **Class Pulse** (in [GLOSSARY.md](../../GLOSSARY.md))
**Platforms Touched:** Rust (`crates/cubby-core` SQLite migration `0012`, HLC peer sync, `McpServer`, `VaultSession`), FFI (`crates/cubby-ffi` + `CubbyCore.xcframework`), Desktop (`src/` Svelte 5), iPhone (`ios/` SwiftUI + `CubbyGemini`)

---

## 1. Problem & Goals

**Cubby** holds both curriculum plans (**Lessons**, **Themes**, **Tags**, **Timetable Weeks**, **Slots**) and classroom evidence (**Classes**, **Students**, **Observations**, **Learning Domains**, **Monthly Reports**) in one local synced **Vault**. Teachers want post-teaching reflections and classroom **Observations** to guide AI lesson planning across both Desktop MCP and iPhone **Planning Chat**, while avoiding four early-years pitfalls:

1. **Routine-care noise:** Observations such as *"Milos is eating nicely"* or *"Cynthia put on her shoes quicker"* belong in **Monthly Reports** (`Self-Help`), not lesson planning.
2. **Rapid toddler decay:** Developmental abilities shift every 2–3 weeks, whereas school curriculum **Themes** run 7–8 weeks.
3. **Model over-steering / rigidity:** Single off-day reflections or named children shouldn't cause the AI to ban activity types or hardcode individual student names into reusable **Lessons**.
4. **Context pollution & overload:** Dumping raw logs into every prompt bloats tokens and distracts from the teacher's immediate request.

---

## 2. Domain & Data Model (Migration `0012`)

All new tables and columns are **Synced domain data** (`ADR-0015`) with full HLC insert/update/delete triggers, `SYNC_DOMAIN_TABLES` registration, `TABLE_SCHEMAS` entries, and `TableExercise` sync tests.

### 2.1 `lesson_reflections` (new synced table)
Dated post-teaching entries attached to a **Lesson**.

| Column | Type | Constraints / Notes |
|---|---|---|
| `id` | `TEXT PRIMARY KEY` | UUID v4 |
| `lesson_id` | `TEXT NOT NULL` | `REFERENCES lessons(id) ON DELETE CASCADE` |
| `class_id` | `TEXT` | Nullable; `REFERENCES classes(id) ON DELETE CASCADE` |
| `taught_on` | `TEXT NOT NULL` | ISO `YYYY-MM-DD` (defaults to today or originating **Slot** date) |
| `signals_json` | `TEXT NOT NULL DEFAULT '[]'` | JSON array of unique fixed tokens from: `worked_well`, `too_long`, `too_hard`, `too_easy`, `needs_tweak` |
| `notes` | `TEXT NOT NULL DEFAULT ''` | Single freeform reflection box (*"What landed, or what to tweak next time?"*) |
| `created_at` | `TEXT NOT NULL` | RFC 3339 UTC |
| `updated_at` | `TEXT NOT NULL` | RFC 3339 UTC |

**Invariants & Validation:**
- At least one of `signals_json` (non-empty) OR trimmed `notes` (non-empty) must be provided.
- `taught_on` must be a valid `YYYY-MM-DD` calendar date.
- `signals_json` values are validated against the fixed enum, deduplicated, and stored in canonical order.
- Indexes: `(lesson_id, taught_on DESC, created_at DESC)` and `(class_id, taught_on DESC)` where `class_id IS NOT NULL`.
- **Lifecycle:** Deleting a **Lesson** cascades and deletes its **Lesson Reflections**. Archiving a **Class** keeps all linked **Lesson Reflections** intact. Deleting a **Class** cascades and deletes **Lesson Reflections** linked to that **Class** (unlinked reflections persist until the **Lesson** is deleted).

### 2.2 `class_pulses` (new synced table)
At most one living **Class Pulse** per **Class** (1:1 keyed by `class_id`).

| Column | Type | Constraints / Notes |
|---|---|---|
| `class_id` | `TEXT PRIMARY KEY` | `REFERENCES classes(id) ON DELETE CASCADE` |
| `current_theme_id` | `TEXT` | Nullable; `REFERENCES themes(id) ON DELETE SET NULL` |
| `theme_focus_note` | `TEXT` | Nullable; optional 1-line focus (e.g. *"Week 3 of 8 — insects & garden habitats"*) |
| `body_markdown` | `TEXT NOT NULL DEFAULT ''` | Concise ~150-word / 5–8 bullet class-level planning snapshot |
| `teacher_edited` | `INTEGER NOT NULL DEFAULT 0` | `CHECK (teacher_edited IN (0, 1))`; set to `1` on direct teacher edits, cleared to `0` on accepted AI refresh |
| `last_refreshed_at` | `TEXT` | Nullable RFC 3339 UTC timestamp of last pulse refresh / meaningful update (drives staleness badge & delta cutoff) |
| `created_at` | `TEXT NOT NULL` | RFC 3339 UTC |
| `updated_at` | `TEXT NOT NULL` | RFC 3339 UTC |

**Invariants & Behavior:**
- Soft UI guidance for `body_markdown`: ~150 words / 5–8 class-level bullets covering interests/hooks, attention & pacing sweet spot, emerging skills, and recent teaching takeaways (no hard rejection if slightly longer, capped sensibly e.g. 4,000 chars).
- **Staleness threshold:** **21 days** since `COALESCE(last_refreshed_at, updated_at)` when `body_markdown` is non-empty.
- **Active Theme preservation:** Routine AI pulse refreshes preserve `current_theme_id` and `theme_focus_note` unless the caller explicitly supplies new values.
- **Overwrite guard:** AI updates via MCP refuse to overwrite when `teacher_edited == 1` unless `overwrite_teacher_edited: true` is explicitly passed after teacher confirmation.

### 2.3 `learning_domains.include_in_planning` (column addition on existing synced table)
- `ALTER TABLE learning_domains ADD COLUMN include_in_planning INTEGER NOT NULL DEFAULT 1 CHECK (include_in_planning IN (0, 1));`
- Backfill in migration `0012`: set `include_in_planning = 0` for the starter `Self-Help` domain (matching `STARTER_DOMAIN_SELF_HELP_ID` or `LOWER(TRIM(name)) = 'self-help'`).
- Update `learning_domains` HLC sync triggers and `TABLE_SCHEMAS` so `include_in_planning` syncs across devices.
- Creating a new **Learning Domain** defaults `include_in_planning = true` (configurable on create/update).

---

## 3. Rust Core Filtering & Planning Insights Engine

Implemented once in `crates/cubby-core/src/vault/` so Desktop, iPhone, Desktop MCP, and Embedded Mobile MCP behave identically.

### 3.1 Recency, Domain Filtering & Ranking Rules
When assembling `PlanningInsights` for a target **Class** (defaults to active **Class** if `class_id` omitted):

1. **Class Pulse block:**
   - Returns `activeTheme` (`id`, `name`, `icon`, `color`), `themeFocusNote`, `bodyMarkdown`, `teacherEdited`, `lastRefreshedAt`, `updatedAt`, `ageDays`, and `isStale` (`ageDays >= 21`).
2. **Recent Delta (pull-only via `get_planning_insights`):**
   - **Window & cutoff:**
     - **Observations:** last **21 days** (configurable via optional `observation_window_days`, capped at 60), filtered to items strictly newer than `last_refreshed_at` when `mode = "delta"` (or full window when `mode = "refresh"` for refreshing the **Class Pulse**).
     - **Lesson Reflections:** last **30 days** (configurable via optional `reflection_window_days`, capped at 90), scoped to the target **Class**, filtered to items newer than `last_refreshed_at` in `delta` mode or full window in `refresh` mode.
   - **Observation noise filter (unless `include_excluded_domains: true`):**
     - If an **Observation** has ≥1 **Learning Domain**, include it iff **at least one** attached domain has `include_in_planning == true` (skip if *all* attached domains are excluded, e.g. `Self-Help`-only).
     - If an **Observation** has **0 Learning Domains**, include it iff it is **whole-Class** (`student_ids.is_empty()`), `is_milestone == true`, or `starred == true`.
   - **Priority ranking (before applying caps):**
     1. Whole-**Class** observations first
     2. `is_milestone == true`
     3. `starred == true`
     4. Most recent `observed_at`
   - **Strict caps:** Default max **15 Observations** and max **8 Lesson Reflections** (with `truncatedCount` metadata if more existed).
   - **Class-level framing:** Each delta observation omits `studentIds` / `studentNames`, exposing only `scope: "whole_class" | "individual"`, `relativeAge` (e.g. `"3 days ago"`), `observedAt`, `domains`, `isMilestone`, `starred`, `isQuote`, and `text`.
3. **Lesson-specific reflections (for `get_lesson` & `PlanningContextSnapshot`):**
   - Return the **latest 2 Lesson Reflections** (ordered by `taught_on DESC, created_at DESC`) plus `totalReflectionCount`.
   - Each summary includes `relativeAge` (e.g. `"6 days ago"`, `"11 months ago"`), `className`, and `cohortRelation` (`"active_class" | "other_active_class" | "archived_class" | "unlinked"`).

---

## 4. Shared MCP Surface (`LocalDesktop` & `EmbeddedMobile`)

All new tools live in `crates/cubby-core/src/mcp/` and are enabled in **both** `McpMode::LocalDesktop` and `McpMode::EmbeddedMobile`:

### 4.1 MCP Tools
- **Updated:**
  - `get_lesson`: includes `recentReflections` (latest 2, with `relativeAge` & `cohortRelation`) and `reflectionCount`.
  - `get_classroom_roster`: includes `includeInPlanning` on each `McpLearningDomain` and a lightweight `hasClassPulse` / `classPulseAgeDays` / `activeThemeName` summary on active **Class**.
- **New:**
  - `list_lesson_reflections` (read-only): list reflections by `lesson_id` and/or `class_id` with optional recency/limit filters.
  - `add_lesson_reflection`: create a **Lesson Reflection** (`lesson_id`, optional `class_id` defaulting to active **Class**, optional `taught_on` defaulting to today, optional `signals`, optional `notes`).
  - `update_lesson_reflection`: edit an existing **Lesson Reflection**.
  - `delete_lesson_reflection` (`destructive_hint: true`, added to `MOBILE_CONFIRMATION_REQUIRED_TOOLS`): delete a **Lesson Reflection**.
  - `get_planning_insights` (read-only): returns the **Class Pulse**, pinned **Active Theme**, staleness info, capped recent delta (`mode: "delta"` default, or `mode: "refresh"` for full 21d/30d refresh window), and an embedded `softHintGuidance` block.
  - `update_class_teaching_pulse`: upsert the **Class Pulse** for a **Class** (`body_markdown`, optional `current_theme_id`, optional `theme_focus_note`, optional `overwrite_teacher_edited`). Preserves `current_theme_id` and `theme_focus_note` if omitted; refuses overwrite when `teacher_edited == true` unless `overwrite_teacher_edited == true`.

### 4.2 Desktop-Only MCP Additions (`LocalDesktop`)
- **Resource:** `vault://classroom/pulse` (compact JSON of the active **Class Pulse** + active **Theme** + staleness metadata).
- **Prompts:**
  - Update `plan-week` in `crates/cubby-core/src/mcp/prompts.rs` to consult `get_planning_insights` as soft guidance (honoring the pinned **Active Theme** and treating reflections/observations lightly).
  - Add `refresh-class-pulse` workflow prompt: calls `get_planning_insights(mode: "refresh")`, drafts 5–8 concise class-level bullets (no individual student names, preserving the pinned **Active Theme**), presents the diff to the teacher, and calls `update_class_teaching_pulse` upon approval.

### 4.3 Soft-Hint Framing Rules (Both Modes)
Baked into `DESKTOP_SERVER_INSTRUCTIONS`, `EMBEDDED_MOBILE_*_INSTRUCTIONS`, and `get_planning_insights`:
- Treat **Class Pulse**, **Lesson Reflections**, and recent **Observations** as **lightweight, evolving soft hints**, never rigid constraints or bans.
- Toddlers change weekly and single off-days happen; use signals to gently calibrate pacing, prep, or scaffolding rather than refusing activity types.
- Keep **Class Pulse** bullets and newly drafted reusable **Lessons** class-wide and free of individual **Student** names unless the teacher explicitly asks for individual differentiation (using `get_classroom_roster` / `list_observations`).

---

## 5. UI & Platform Integration

### 5.1 Desktop (`src/` Svelte 5)
- **Lesson Detail:** Add a compact **Reflections** section listing dated **Lesson Reflections** (signals chips, date, Class badge, notes) with quick-add, edit, and delete.
- **Timetable Slot:** Add a quiet **"Reflect"** action on scheduled **Lessons** inside a **Slot** that opens the quick reflection composer prefilled with that **Lesson**, the **Slot**'s date (`taughtOn`), and the active **Class**.
- **Classroom Workspace (`ClassroomHeader`):** Add a 1-click **Class Pulse** button/drawer showing the pinned **Active Theme** selector, 1-line theme focus note, Markdown **Class Pulse** editor, *"Updated X days ago"* / 21-day stale badge, and quick copy/prompt hint for Desktop MCP refresh.
- **Classroom Settings (`ClassroomSettings`):** Add an **"Include in AI planning"** toggle next to each **Learning Domain** (with `Self-Help` off by default).

### 5.2 iPhone (`ios/` SwiftUI + `CubbyGemini`)
- **Lesson Detail & Timetable Slot:** Mirror quick **Lesson Reflection** viewing and 15-second capture (signal chips + notes + prefilled `taughtOn` and active **Class**).
- **Class Tab (`Class → Roster`):** Add a compact **Class Pulse** row/sheet showing the **Active Theme**, focus line, editable Markdown pulse, age/stale indicator, and a **"Refresh with Gemini"** button that opens a **Planning Chat** prefilled to refresh the pulse from recent **Observations** & **Lesson Reflections**.
- **Planning Chat (`CubbyGemini`):**
  - **Class Pulse toggle pill:** When the active **Class** has a non-empty **Class Pulse** (or pinned **Active Theme**), show a 1-tap **"Class Pulse"** pill in `PlanningContextCardView` (default **ON**, 1-tap **OFF** for unrelated chats; tapping the label opens quick-view/edit).
  - **Lesson Reflections in `PlanningContextSnapshot`:** When chatting from a **Lesson** (or **Slot**), automatically bundle that **Lesson**'s latest 1–2 **Lesson Reflections** (with `relativeAge` and cohort label).
  - **`GeminiToolGroup` placement:** Include `get_planning_insights` and `list_lesson_reflections` in core/planning inference so planning turns stay lean; put `add_lesson_reflection` / `update_lesson_reflection` / `delete_lesson_reflection` in `.vaultWrite` and `update_class_teaching_pulse` in `.classroom`.
  - **Confirmation cards:** Require native confirmation on `delete_lesson_reflection` and on `update_class_teaching_pulse` when `overwrite_teacher_edited: true`.

---

## 6. Explicit Boundaries & Non-Goals

- **Exported Bundles:** **Lesson Reflections** and **Class Pulse** are strictly internal and **excluded** from exported/printed **Bundles**.
- **Top-Level Vault Search / Command Palette:** **Lesson Reflections** are **excluded** from top-level Library search results (browsable on the **Lesson** and via `list_lesson_reflections`).
- **Vault Snapshots:** Include `reflectionCount` on `LessonSummary` (or `Lesson`) in the Vault snapshot so badges render cheaply; load full **Lesson Reflections** on demand or with `get_lesson`; include active `ClassPulse` in the Classroom workspace snapshot.
- **Multi-Class Behavior:** Default to the active **Class** in UI and MCP, with explicit optional `class_id` overrides on MCP tools.

---

## 7. Persisted-Entity Checklist (`docs/agents/adding-persisted-entities.md`)

- [ ] Add migration `0012_lesson_reflections_and_class_pulse.sql` and register in `crates/cubby-core/src/vault/migrations.rs`.
- [ ] Add domain modules in `crates/cubby-core/src/vault/` (transactional writes, validation, fresh + upgrade migration tests).
- [ ] Register `lesson_reflections` and `class_pulses` in `SYNC_DOMAIN_TABLES` (`sync/mod.rs`) and `TABLE_SCHEMAS` (`sync/schema.rs`), update `learning_domains` schema + triggers for `include_in_planning`, and add `TableExercise` + two-Vault sync/cascade/conflict tests in `sync/tests.rs`.
- [ ] Wire Desktop `VaultSession` protocol (`session/protocol.rs`, `session/mod.rs`) and regenerate TypeScript bindings (`regenerate_typescript_bindings`).
- [ ] Expose operations via `crates/cubby-ffi` + `ios/Sources/CubbyClient` and rebuild `CubbyCore.xcframework`.
- [ ] Implement shared MCP tools (`LocalDesktop` + `EmbeddedMobile`), Desktop resource/prompts, and iOS `CubbyGemini` `PlanningContext` + `GeminiToolGroup` + confirmation gates.
- [ ] Verify with `cargo test -p cubby-core --lib vault::sync::`, `cargo test`, `npm run check`, `npm test`, and `scripts/verify-ios.sh --all --rebuild-xcframework`.
