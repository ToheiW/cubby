# Weekly Prep Checklist & Already Made Assets — Specification

Status: resolved

## Problem Statement

Teachers planning a **Timetable Week** in **Cubby** often prepare classroom materials across several evenings before teaching: printing worksheets on Monday night, laminating and cutting flashcards on Tuesday, and reusing durable laminated sets from a previous **Timetable Week** without re-printing them. Today, **Cubby** knows which **Assets**, **Asset Groups**, and **Lessons** are scheduled on each **Slot** (and can batch-print a day via `PrintBatchModal`), but it has no way to track which **Prep Steps** (*Print*, *Laminate*, *Cut*, or custom steps) have already been completed for a **Timetable Week**, no way to mark durable **Assets** as **Already Made**, and no way to prevent **Print Batch** from re-selecting already-printed, **Already Made**, or reference-only **Assets** (such as slides or example photos). As a result, teachers must remember in their head what still needs printing or cutting, risk double-printing materials when opening **Print Day** a second time, and cannot ask an AI assistant via `lesson-vault-mcp` *"What do I still need to prep for Thursday?"* or *"Mark the flashcards as laminated."*

## Solution

Add a **Vault**-persisted **Weekly Prep Checklist** and **Already Made** capability across the Rust **Vault** engine, `tauri-specta` IPC bridge, `lesson-vault-mcp`, and **Cubby** UI, following `ADR-0012` and `GLOSSARY.md`:

- **Asset-level reusable Prep Steps & Already Made flag**: Store default **Prep Steps** on each **Asset** (printable **Assets**—`PDF`, `Office`, `Image`—default to `[Print]`, with quick toggles for `Print`, `Laminate`, `Cut`, custom step labels, and an explicit `No prep needed` opt-out for slides/reference photos) alongside an explicit **Already Made** boolean flag for durable physical classroom copies. **Print Profiles** stay strictly printer settings, and **Props** remain stateless on **Lessons** (checked only on exported **Bundle** checklists).
- **Per-`(Timetable Week, Asset)` Prep Checklist persistence**: Persist completion checkmarks and optional week-only step adjustments once per `(Timetable Week, Asset)` pair inside `vault.db`. Progress is shared across all **Slots** and the **Unscheduled Tray** in that **Timetable Week**, preserved when dragging items across days or out of the **Unscheduled Tray**, and starts fresh when copying from a previous week (keeping only **Already Made**). **Days Off** and hidden rows are excluded from remaining counts, and non-printable **Assets** (`Audio`, `Text`, `Other`) are excluded by default.
- **Prep-aware Print Batch integration**: Annotate resolved print batches for a **Timetable Day**, **Timetable Week** (*Print remaining*), or a **Lesson** / **Asset Group** / **Asset** opened from a **Timetable Week** context. **Assets** already marked `Print` done for that week, marked **Already Made**, or with `Print` disabled / `No prep needed` remain visible in the batch with clear status badges (`Already printed`, `Already made`, `No print needed`) and start **unchecked** by default. On successful submission (in both **Cubby** and `lesson-vault-mcp`), auto-mark `Print` done for the target **Timetable Week** while keeping manual toggling always available.
- **Glanceable Timetable UX & Asset Inspector controls**: Add day-header readiness pills (`Ready` or remaining print/prep counts), subtle **Timetable** item-chip indicators with tooltips of remaining **Prep Steps**, a collapsible Weekly **Prep Checklist** drawer (grouped by day + **Unscheduled** section, filterable to *Still to do* / *All* / single day, one-click checkboxes, **Already Made** toggle, per-week one-off step adjustments, and *Print remaining* for day or week), and default **Prep Steps** + **Already Made** controls in `AssetInspectorDrawer`.
- **MCP prep tools & print sync (`lesson-vault-mcp`)**: Expose read and mutation tools for weekly **Prep Checklist** inspection, step toggling, week-only step adjustments, and **Asset** prep defaults / **Already Made** updates; enrich `get_timetable_week` with prep readiness summary; and auto-mark `Print` done on successful `submit_print_batch` (plus add `plan_timetable_week_print` / prep-aware default filtering). Leave **Bundle** ZIP export unchanged.

## User Stories

### Asset Prep Configuration & Already Made

1. As a teacher importing a new worksheet PDF, Office doc, or image **Asset**, I want it to default to requiring `[Print]` with zero extra setup, so that every printable **Asset** immediately participates in my weekly **Prep Checklist**.
2. As a teacher prepping a reference slide deck or example photo **Asset** that I only show on screen, I want to toggle **No prep needed** in the **Asset Inspector**, so that it never clutters my **Prep Checklist** and starts unchecked (`No print needed`) in **Print Batch**.
3. As a teacher preparing durable classroom flashcards or craft templates, I want to configure reusable default **Prep Steps** on the **Asset** using quick toggles (`Print`, `Laminate`, `Cut`) plus optional custom step labels (such as *"Hole punch"* or *"Put in ziplock bags"*), so that every future **Timetable Week** using that **Asset** knows all required prep steps.
4. As a teacher who has laminated and cut a set of flashcards to keep in a classroom bin, I want to explicitly toggle **Already Made** on that **Asset** (from either the **Asset Inspector** or the Weekly **Prep Checklist** drawer), so that all of its **Prep Steps** are automatically satisfied across current and future **Timetable Weeks** until I clear the flag.
5. As a teacher whose laminated set gets lost or damaged months later, I want to clear **Already Made** on the **Asset** and immediately see its normal **Prep Steps** resurface as remaining for the current **Timetable Week** (retaining any checkmarks already recorded for that week).
6. As a teacher who adds a new **Prep Step** (for example, adding `Laminate`) to an **Asset** that I already marked `Print` done earlier this week, I want `Laminate` to immediately appear as remaining for this week without wiping my completed `Print` checkmark.

### Weekly Prep Checklist Persistence & Timetable Rules

7. As a teacher who schedules the same flashcard **Asset** on Monday and Wednesday (or links it to two **Lessons** in the same **Timetable Week**), I want its **Prep Checklist** completion tracked once per `(Timetable Week, Asset)` pair, so that checking off `Print` or `Laminate` once satisfies it everywhere in that week.
8. As a teacher who drops materials into the **Unscheduled Tray** on Sunday evening, starts prepping them, and later drags them into Tuesday's **Slot**, I want the **Unscheduled Tray** to appear in its own section of the **Prep Checklist** and preserve all completed **Prep Steps** when items move into a **Slot** or across days.
9. As a teacher who marks Wednesday as a **Day Off** (or hides a row for the week), I want **Assets** scheduled only on that **Day Off** or hidden row excluded from remaining prep counts so my readiness pills reflect only active teaching days.
10. As a teacher using **Copy from previous week**, I want weekly **Prep Checklist** checkmarks to start fresh for the new **Timetable Week** while keeping **Already Made** **Assets** automatically satisfied.
11. As a teacher who needs a one-off extra step for one specific week (such as *"Print 2 extra copies for guest"* or *"Staple into packet"*), or wants to skip a default step for one week only, I want optional per-**Timetable Week** step adjustments on an **Asset** without altering its reusable defaults for future weeks.

### Print Batch Integration

12. As a teacher opening **Print Day** (or **Print remaining** for the week, or **Print** on a **Lesson** / **Asset Group** / **Asset** from a **Timetable Week** context), I want **Assets** that are already marked `Print` done for that week, marked **Already Made**, or have `Print` disabled / `No prep needed` to remain visible in the **Print Batch** modal with clear status badges (`Already printed`, `Already made`, `No print needed`) and start **unchecked** by default, so I can reprint any of them intentionally with one click without accidentally double-printing.
13. As a teacher submitting a **Print Batch** from a **Timetable Week** context (in **Cubby** or via `lesson-vault-mcp`), I want every **Asset** that submits successfully to be automatically marked `Print` done for that **Timetable Week** (even if the batch halts partway through on a later item), while never auto-flipping **Already Made** and always allowing me to manually uncheck `Print` if a paper jam happens.

### Glanceable Timetable UX & Prep Drawer

14. As a teacher scanning my **Timetable** week at a glance, I want each active day header to display a compact readiness pill—either `Ready` (when all printable **Assets** for that day have zero remaining **Prep Steps**) or remaining print/prep counts (e.g., `2 to print · 3 prep`)—and clicking it to open the Weekly **Prep Checklist** drawer filtered to that day.
15. As a teacher looking at individual scheduled **Lessons**, **Asset Groups**, and **Assets** on **Timetable** **Slots** and in the **Unscheduled Tray**, I want subtle item-chip readiness indicators (ready vs remaining prep) with tooltips listing the exact remaining **Prep Steps** (and **Asset** names for multi-**Asset** **Lessons** / **Asset Groups**).
16. As a teacher working through my evening prep, I want a collapsible Weekly **Prep Checklist** drawer in the **Timetable** workspace grouped by active day plus an **Unscheduled** section, with filters (*Still to do*, *All*, or a single day), one-click **Prep Step** checkboxes, an **Already Made** toggle per **Asset**, quick per-week step add/remove controls, and **Print remaining** buttons for both individual days and the whole week.

### MCP External Surface (`lesson-vault-mcp`)

17. As a teacher asking my AI assistant *"What do I still need to print or cut for this week?"* or *"Mark the weather flashcards as laminated and already made"*, I want `lesson-vault-mcp` to expose focused read and mutation tools for the weekly **Prep Checklist** and **Asset** prep config, enrich `get_timetable_week` with prep readiness data, and auto-mark `Print` done when `submit_print_batch` succeeds for a **Timetable Week** context.

## Implementation Decisions

### 1. SQLite Schema & Migration (`0007_weekly_prep_checklist.sql`)

Add migration `7` in `src-tauri/src/vault/migrations.rs` (`src-tauri/src/vault/migrations/0007_weekly_prep_checklist.sql`):

- **Extend `assets` table** (additive, backward-compatible defaults for existing **Vaults**):
  - `prep_steps_json TEXT` — nullable JSON array of `PrepStepDef` (`{ "key": "...", "label": "..." }`). `NULL` means "use default for kind" (`[Print]` for `pdf` / `office` / `image`; `[]` for `audio` / `text` / `other`).
  - `prep_no_prep_needed INTEGER NOT NULL DEFAULT 0 CHECK (prep_no_prep_needed IN (0, 1))` — explicit opt-out flag (`1` means no prep steps required regardless of `prep_steps_json`).
  - `already_made INTEGER NOT NULL DEFAULT 0 CHECK (already_made IN (0, 1))` — explicit durable physical copy flag; never auto-flipped by print or step completion.
- **Create `timetable_week_asset_prep` table**:
  ```sql
  CREATE TABLE IF NOT EXISTS timetable_week_asset_prep (
      week_start_date TEXT NOT NULL,
      asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
      completed_steps_json TEXT NOT NULL DEFAULT '[]',
      extra_steps_json TEXT NOT NULL DEFAULT '[]',
      removed_step_keys_json TEXT NOT NULL DEFAULT '[]',
      updated_at TEXT NOT NULL,
      PRIMARY KEY (week_start_date, asset_id)
  );
  CREATE INDEX IF NOT EXISTS idx_timetable_week_asset_prep_week
      ON timetable_week_asset_prep (week_start_date);
  CREATE INDEX IF NOT EXISTS idx_timetable_week_asset_prep_asset
      ON timetable_week_asset_prep (asset_id);
  ```
  - `week_start_date` is always normalized to ISO Monday (`YYYY-MM-DD`) via `normalize_week_start_date`. No FK to `timetable_weeks` is used so prep rows work cleanly even on untouched/projected weeks; `ON DELETE CASCADE` on `assets(id)` prevents orphan rows when an **Asset** is deleted.

### 2. Canonical Prep Domain Model (`src-tauri/src/vault/prep.rs`)

Keep all prep resolution, normalization, and persistence logic in a dedicated submodule `src-tauri/src/vault/prep.rs` (exported from `src-tauri/src/vault/mod.rs`), avoiding bloat in `mod.rs` or `timetable/mod.rs`:

- **Built-in & Custom Step Keys**:
  - Built-in keys: `"print"` (`"Print"`), `"laminate"` (`"Laminate"`), `"cut"` (`"Cut"`).
  - Custom step labels are trimmed, rejected if empty or overly long (e.g., max 80 chars), and assigned a deterministic normalized key `custom:<lowercase-collapsed-slug>` (or mapped to the matching built-in key if the user types `"Print"`, `"Laminate"`, or `"Cut"` case-insensitively). Duplicate keys within a list are deduplicated preserving order.
  - Canonical ordering when saving built-ins: `print`, `laminate`, `cut`, followed by custom steps in user order.
- **Types (all `#[serde(rename_all = "camelCase")]` + `specta::Type`)**:
  - `PrepStepDef { key: String, label: String, is_builtin: bool }`
  - `AssetPrepConfig { no_prep_needed: bool, steps: Vec<PrepStepDef>, is_default: bool }` (plus `already_made: bool` directly on `Asset`)
  - `PrepStepState { key: String, label: String, is_builtin: bool, is_week_extra: bool, is_done: bool, satisfied_by_already_made: bool }`
  - `PrepPlacementContext { placement_id: String, source: LessonPrepPlacementSource, weekday: Option<u8>, week_row_id: Option<String>, time_label: Option<String>, slot_label: Option<String>, via_item_kind: TimetableItemKind, via_item_title: String }`
  - `AssetPrepEntry { asset_id: String, title: String, filename: Option<String>, kind: AssetKind, is_missing: bool, already_made: bool, no_prep_needed: bool, steps: Vec<PrepStepState>, removed_default_steps: Vec<PrepStepDef>, remaining_count: u32, print_remaining: bool, is_ready: bool, weekdays: Vec<u8>, in_unscheduled_tray: bool, contexts: Vec<PrepPlacementContext> }`
  - `DayPrepSummary { weekday: u8, date: String, is_day_off: bool, total_assets: u32, ready_assets: u32, remaining_print_count: u32, remaining_step_count: u32, is_ready: bool, asset_ids: Vec<String> }`
  - `PlacementPrepSummary { placement_id: String, printable_asset_count: u32, remaining_print_count: u32, remaining_step_count: u32, all_already_made: bool, is_ready: bool, remaining_step_labels: Vec<String>, remaining_asset_details: Vec<String> }`
  - `WeeklyPrepChecklist { week_start_date: String, total_assets: u32, ready_assets: u32, remaining_print_count: u32, remaining_step_count: u32, is_ready: bool, days: Vec<DayPrepSummary>, unscheduled_asset_ids: Vec<String>, entries: Vec<AssetPrepEntry>, placements: Vec<PlacementPrepSummary> }`
- **Resolution Rules**:
  - Walk the target `TimetableWeek`:
    - Active days only: skip days where `is_day_off == true` and skip rows where `is_hidden == true` (matching `resolve_timetable_day_print_batch` and `ADR-0009`).
    - Expand every scheduled `Lesson` (its direct **Assets** and linked **Asset Groups**' members), direct `AssetGroup`, and direct `Asset` across active **Slots** and the **Unscheduled Tray**.
    - Filter to printable **Asset** kinds (`AssetKind::Pdf | AssetKind::Office | AssetKind::Image`). Exclude `Audio`, `Text`, `Other` by default.
    - Deduplicate by `asset_id` across the week while recording every `weekday` where it appears, whether `in_unscheduled_tray` is true, and its `contexts`.
    - Compute per-placement summaries (`placements`) keyed by `placement_id` so every `TimetableItemChip` (whether an **Asset**, **Asset Group**, or **Lesson**) has O(1) lookup for its indicator and tooltip without duplicating domain logic in TypeScript.
    - Note on `remaining_print_count` vs `remaining_step_count`:
      - An **Asset** with `no_prep_needed == true` and no week-extra steps has `steps = []`, `remaining_count = 0`, `is_ready = true`.
      - An **Asset** with `already_made == true` has all effective steps `is_done = true`, `satisfied_by_already_made = true`, `remaining_count = 0`, `print_remaining = false`, `is_ready = true`.
      - Day totals count distinct **Assets** appearing on that active day; week totals count distinct **Assets** across active days + **Unscheduled Tray** (never double-counting an **Asset** appearing on both Monday and Wednesday).
- **Snapshot & Wire Contract (`src-tauri/src/session/protocol.rs` & `mod.rs`)**:
  - Extend `Asset` with `prep_config: AssetPrepConfig` and `already_made: bool`.
  - Extend `TimetableSnapshot` with `prep_checklist: WeeklyPrepChecklist` so `GetVaultSnapshot` always delivers up-to-date prep readiness alongside the active **Timetable Week** (including after live DB sync).
  - Add `VaultQuery::GetWeeklyPrepChecklist { week_start_date: Option<String> }` → `WeeklyPrepChecklist`.
  - Add `VaultMutation` variants:
    - `UpdateAssetPrepConfig { input: UpdateAssetPrepConfigInput }` (`asset_id`, optional `no_prep_needed`, optional `steps: Option<Vec<PrepStepInput>>` where `None` leaves unchanged and `Some(vec)` sets custom/built-in steps, optional `reset_to_default: bool`, optional `already_made: bool`) → `Asset`
    - `SetAssetAlreadyMade { asset_id: String, already_made: bool }` → `Asset`
    - `ToggleWeeklyPrepStep { week_start_date: String, asset_id: String, step_key: String, done: bool }` → `WeeklyPrepChecklist`
    - `UpdateWeeklyAssetPrepSteps { input: UpdateWeeklyAssetPrepStepsInput }` (`week_start_date`, `asset_id`, `extra_steps: Vec<PrepStepInput>`, `removed_step_keys: Vec<String>`) → `WeeklyPrepChecklist`
    - `MarkPrintPrepCompleted { week_start_date: String, asset_ids: Vec<String> }` → `WeeklyPrepChecklist`

### 3. Print Batch Integration (`src-tauri/src/vault/print_batch.rs`)

- Extend `ResolvePrintBatchInput`:
  - `TimetableDay { week_start_date, weekday, date }` (existing)
  - `TimetableWeek { week_start_date: Option<String>, include_unscheduled: Option<bool> }` (new — resolves all active non-day-off days + optionally unscheduled tray for "Print remaining" for the week, deduplicated by **Asset** with day/slot context badges)
  - `Lesson { lesson_id, week_start_date: Option<String> }`
  - `AssetGroup { group_id, week_start_date: Option<String> }`
  - `Asset { asset_id, week_start_date: Option<String> }`
- Add `PrintPrepStatus` enum (`Needed`, `AlreadyPrinted`, `AlreadyMade`, `NoPrintNeeded`) and attach `already_made: bool`, `print_prep_status: PrintPrepStatus`, and `default_checked: bool` to `ResolvedPrintBatchItem`.
- Resolution rules for `print_prep_status`:
  1. `asset.already_made == true` → `AlreadyMade` (`default_checked: false`)
  2. Effective steps (for `week_start_date` when provided, or asset defaults when omitted) do not contain `"print"` (e.g., `no_prep_needed`, `"print"` disabled on asset, or `"print"` removed for that week) → `NoPrintNeeded` (`default_checked: false`)
  3. `week_start_date` is provided and `"print"` is in `completed_steps` for `(week_start_date, asset_id)` → `AlreadyPrinted` (`default_checked: false`)
  4. Otherwise → `Needed` (`default_checked: true`)
- Ensure `ResolvedVaultPrintBatch.week_start_date` is populated whenever a week context was provided so both **Cubby** and `lesson-vault-mcp` know which **Timetable Week** to mark `Print` done upon successful submission.

### 4. MCP Surface (`src-tauri/src/mcp/`)

- Add a dedicated `src-tauri/src/mcp/prep.rs` submodule registered in `src-tauri/src/mcp/tools.rs` with strict JSON Schemas (`additionalProperties: false`) and explicit `ToolAnnotations`:
  - `get_weekly_prep_checklist` (`readOnlyHint: true`): Returns the full `WeeklyPrepChecklist` for `week_date` (normalized to Monday, defaulting to current week), with optional `weekday` and `only_remaining` filters.
  - `set_weekly_prep_step` (`readOnlyHint: false`, `destructiveHint: false`): Marks one or more `(asset_id, step_key, done)` entries for a `week_date`, returning the updated `WeeklyPrepChecklist` summary.
  - `update_weekly_prep_steps` (`readOnlyHint: false`, `destructiveHint: false`): Adds/removes per-week one-off **Prep Steps** for a `(week_date, asset_id)`.
  - `update_asset_prep_config` (`readOnlyHint: false`, `destructiveHint: false`): Updates an **Asset**'s default **Prep Steps** (`Print`, `Laminate`, `Cut`, custom steps), `no_prep_needed`, and/or **Already Made** flag.
- Enrich `get_timetable_week` (`src-tauri/src/mcp/timetable/read.rs` & `views.rs`): include compact `prepSummary` readiness counts per day and for the week (or include `prepChecklist` when `include_prep_summary: true` and compact day readiness counts on `days`).
- Update `src-tauri/src/mcp/printing.rs`:
  - Change `printing::call_tool` to accept `&mut Vault` so `submit_print_batch` can persist prep updates.
  - Store `week_start_date: Option<String>` and per-item `asset_id: Option<String>` in `StoredPlan` (and preserve them when creating a `retry_plan_token`).
  - In `plan_timetable_day_print` (and a new `plan_timetable_week_print` tool): surface `printPrepStatus` on each resolved item and default to excluding already-printed / **Already Made** / no-print-needed items unless `include_already_prepped: true` is passed (while listing excluded prepped items clearly in the plan output so the assistant knows why they were skipped).
  - In `submit_print_batch`: after `submit_batch` returns, collect every `BatchItemStatus::Submitted` item with an `asset_id` and, when `week_start_date` is set, call `vault.mark_print_prep_completed(&week_start_date, &submitted_asset_ids)` and include `prepMarkedPrintedAssetIds` in the response payload.
- Update `lesson-vault-mcp` server instructions in `src-tauri/src/mcp/mod.rs` to document the new prep tools and auto-mark behavior.

### 5. Cubby Frontend (`src/lib/`)

- **Bindings & Store**:
  - Regenerate `src/lib/bindings.ts` via `tauri-specta` and re-export new prep types from `src/lib/types/index.ts`.
  - Expose prep queries/mutations on `VaultClient` (`tauriVaultClient.ts`, `stdioVaultClient.ts`), `vaultStore.svelte.ts`, and `timetable.svelte.ts` (exposing `prepChecklist` derived from `timetable.snapshot.prepChecklist`, plus actions for toggling steps, updating week overrides, toggling **Already Made**, and marking print completed).
- **`AssetInspectorDrawer.svelte` + `AssetPrepSettingsSection.svelte`**:
  - Show a **Prep Steps** section for printable **Assets** (`PDF`, `Office`, `Image`) alongside `AssetPrintSettingsSection.svelte`:
    - Quick toggle chips for `Print`, `Laminate`, `Cut`
    - Add/remove custom **Prep Step** input
    - Explicit **No prep needed** toggle (dims/disables default steps while active, with helper copy for slides/reference photos)
    - Explicit **Already Made** toggle with clear explanation (*"Physical copy kept in classroom — satisfies all Prep Steps in future weeks"*)
- **`PrintBatchModal.svelte`**:
  - Initialize each row's `checked` from `item.defaultChecked` (unchecked for `AlreadyPrinted`, `AlreadyMade`, `NoPrintNeeded`) while keeping all rows visible with subtle status badges (`Already printed`, `Already made`, `No print needed`).
  - Pass `weekStartDate` when opening Print Batch from Timetable context (day header, week print remaining, or inspecting/printing from a Timetable Week).
  - After `submitPrintBatch` finishes (full or partial), if `batch.weekStartDate` is present and at least one row has `status === 'submitted'`, call `vaultStore.markPrintPrepCompleted(batch.weekStartDate, submittedAssetIds)` so `Print` is automatically checked off and the Timetable readiness pills/drawer update immediately.
- **Timetable Glanceability & Collapsible Weekly Prep Checklist Drawer**:
  - **Day headers** (`TimetableWorkspace.svelte`): Render a compact clickable readiness pill on each active (non-Day Off) day header—`Ready` (emerald) when all printable **Assets** on that day are ready, or remaining count (e.g. `2 to print`, `3 prep`)—opening the Weekly **Prep Checklist** drawer filtered to that day. Also add a top-bar toggle button for the **Prep Checklist** drawer showing the week's overall remaining badge.
  - **Item chips** (`TimetableItemChip.svelte`, `TimetableSlotCard.svelte`, `TimetableUnscheduledTray.svelte`): Render a subtle status dot/icon for items containing printable **Assets** (ready check vs remaining prep dot) with an accessible tooltip listing the exact remaining **Prep Steps** (and **Asset** names when inside a **Lesson** or **Asset Group**).
  - **Weekly Prep Checklist Drawer** (`TimetablePrepDrawer.svelte`): Collapsible right-side drawer (consistent with `TimetableLibraryDrawer.svelte`) displaying:
    - Filter bar: *Still to do* / *All* toggle + day filter chips (*All days*, individual active days, *Unscheduled*).
    - Header **Print remaining (Week)** button opening `PrintBatchModal` with `{ kind: 'timetableWeek', weekStartDate, includeUnscheduled: true }`.
    - Grouped sections for each active day (with per-day **Print remaining** button) and an **Unscheduled** section (omitting **Days Off**).
    - Per-**Asset** rows with one-click **Prep Step** checkboxes, an **Already Made** toggle button, a lightweight "+ Step" / skip-for-week popover for per-week adjustments, and click-to-inspect **Asset** action.

## Testing Decisions

- **Real-Rust-backed tests (`ADR-0004`)**: Every frontend test uses the real Rust `vault_test_bridge` (`stdioVaultClient`), mocking only `DesktopShellAdapter` for OS print submission (`preparePrintBatch` / `submitPrintBatch`). No TypeScript fakes for prep domain logic.
- **Rust Vault unit & integration tests (`src-tauri/src/vault/prep.rs` & `print_batch.rs`)**:
  - Migration `0007` upgrade on existing v6 **Vaults** (defaults applied cleanly, FK cascade on **Asset** deletion).
  - Default `[Print]` for printable kinds, exclusion of `Audio`/`Text`/`Other`, `No prep needed` opt-out, built-in + custom **Prep Steps**, and **Already Made** override + clear restoration.
  - Adding a new default **Prep Step** to an **Asset** preserves already-completed steps while surfacing the new step as remaining.
  - Deduplication across multiple **Slots** / **Lessons** / **Asset Groups** in the same week; **Days Off** and hidden rows excluded; **Unscheduled Tray** included and progress preserved when moved to a **Slot**; **Copy from previous week** starts weekly checkmarks fresh while keeping **Already Made**.
  - Print batch annotations (`Needed`, `AlreadyPrinted`, `AlreadyMade`, `NoPrintNeeded`), `TimetableWeek` batch resolution, and `mark_print_prep_completed`.
- **MCP E2E JSON-RPC tests (`src-tauri/tests/mcp_prep.rs` or `mcp_printing.rs`)**:
  - `get_weekly_prep_checklist`, `set_weekly_prep_step`, `update_weekly_prep_steps`, `update_asset_prep_config`, `get_timetable_week` enrichment, `plan_timetable_day_print` / `plan_timetable_week_print` prep filtering, and `submit_print_batch` auto-marking `Print` done (including partial submit before halt-on-error) without flipping **Already Made**.
- **Vitest + Testing Library frontend tests**:
  - `AssetInspectorDrawer` prep step toggles, custom step add/remove, `No prep needed`, and **Already Made**.
  - `PrintBatchModal` unchecked defaults + status badges (`Already printed`, `Already made`, `No print needed`), manual re-checking to reprint, and auto-marking `Print` done after mocked OS submission.
  - `TimetableWorkspace` day-header readiness pills, item-chip indicators + tooltips, collapsible `TimetablePrepDrawer` filters/checkboxes/**Already Made**/**Print remaining** actions, and live update when dragging from **Unscheduled Tray** to a **Slot**.

## Out of Scope

- Changing **Bundle** ZIP export contents or formatting (remains unchanged).
- Adding live **Prep Step** inheritance to **Print Profiles** (**Print Profiles** stay strictly printer settings).
- Making **Props** checkable in-app (**Props** remain stateless on **Lessons**, checked only on exported **Bundle** checklists).
- Auto-flipping **Already Made** when `Laminate` or `Cut` is checked off (**Already Made** is strictly an explicit toggle).
- Tracking prep state on non-printable **Assets** (`Audio`, `Text`, `Other`) by default.

## Comments

- **Resolved**: Implemented across backend (`#6`), MCP (`#9`), and frontend (`#11`), reviewed via two-axis Neon High code review (`#14`, `#15`), and all findings resolved in `#18`, `#21`, and `#23`.
