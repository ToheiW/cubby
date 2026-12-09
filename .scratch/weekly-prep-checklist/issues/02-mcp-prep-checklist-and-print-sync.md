# 02: MCP Prep Checklist Tools, Timetable Enrichment & Print Batch Auto-Mark Sync

**What to build:** Expose weekly **Prep Checklist** reads and mutations in `lesson-vault-mcp`, enrich `get_timetable_week` with prep readiness data, make MCP batch print planning prep-aware (including week-level planning), and auto-mark `Print` done in the **Vault** whenever `submit_print_batch` successfully submits printable **Assets** for a **Timetable Week**.

**Blocked by:** 01: Vault Prep Schema, Domain Engine, Print Batch Annotations & Specta Wire Contract

**Status:** resolved

## Acceptance Criteria

- [x] Add a dedicated `src-tauri/src/mcp/prep.rs` module registered in `src-tauri/src/mcp/tools.rs` with strict JSON Schemas (`additionalProperties: false`) and explicit `ToolAnnotations`:
  - `get_weekly_prep_checklist` (`readOnlyHint: true`): accepts optional `week_date` (normalized to Monday, defaults to current local week), optional `weekday`, and optional `only_remaining` boolean; returns structured weekly/day/unscheduled **Prep Checklist** entries and readiness counts.
  - `set_weekly_prep_step` (`readOnlyHint: false`, `destructiveHint: false`): accepts `week_date` (optional, defaults to current week) and either a single `(asset_id, step_key, done)` or an array of updates; persists completion and returns the updated weekly readiness summary.
  - `update_weekly_prep_steps` (`readOnlyHint: false`, `destructiveHint: false`): accepts `week_date`, `asset_id`, optional `extra_steps` (array of step labels), and optional `removed_step_keys`; updates per-**Timetable Week** one-off step adjustments and returns the updated entry/summary.
  - `update_asset_prep_config` (`readOnlyHint: false`, `destructiveHint: false`): accepts `asset_id` plus optional `steps`, `no_prep_needed`, `reset_to_default`, and `already_made`; updates the **Asset**'s reusable **Prep Steps** and/or **Already Made** flag (never auto-flipping **Already Made**).
- [x] Enrich `get_timetable_week` in `src-tauri/src/mcp/timetable/read.rs` and `src-tauri/src/mcp/timetable/views.rs`:
  - Include compact prep readiness counts on active days and on the week payload, and include the full weekly **Prep Checklist** summary when `include_prep_summary: true` is passed, while preserving existing **Prop** checklist fields (`propsByLesson`, `deduplicatedProps`, etc.).
- [x] Update `src-tauri/src/mcp/printing.rs` and `src-tauri/src/mcp/tools.rs`:
  - Update `printing::call_tool` to accept `&mut Vault` so `submit_print_batch` can persist prep completion.
  - Extend `StoredPlan` to retain `week_start_date: Option<String>` and per-item `asset_id: Option<String>` (and preserve both on any generated `retry_plan_token`).
  - Annotate items in `plan_timetable_day_print` with `printPrepStatus` (`needed`, `alreadyPrinted`, `alreadyMade`, `noPrintNeeded`) and add optional `include_already_prepped: bool` (default `false`: items that are `alreadyPrinted`, `alreadyMade`, or `noPrintNeeded` are excluded from the print queue by default and reported in a clear `alreadyPreppedExcluded` list so the assistant can see and explicitly include them if requested).
  - Add `plan_timetable_week_print` (`readOnlyHint: true`) accepting `week_date`, optional `include_unscheduled` (default `true`), optional `include_already_prepped` (default `false`), optional exclusions/overrides, and optional `printer`, returning a `plan_token` bound to that `week_start_date`.
  - Allow optional `week_date` on `plan_file_print_batch` when printing **Vault** **Asset** IDs in a week context so `submit_print_batch` can also auto-mark `Print` done for those **Assets**.
  - In `submit_print_batch`: after `submit_batch` returns, collect every `BatchItemStatus::Submitted` item with an `asset_id`; if `week_start_date` is present and at least one **Asset** succeeded (even when a later item fails and halts the batch), call `vault.mark_print_prep_completed(&week_start_date, &submitted_asset_ids)` and return `prepMarkedPrintedAssetIds` in the JSON response.
- [x] Update `lesson-vault-mcp` server instructions in `src-tauri/src/mcp/mod.rs` to document the new prep tools, `plan_timetable_week_print`, and automatic `Print` step completion on successful submission.
- [x] Leave **Bundle** ZIP export unchanged.
- [x] Add end-to-end MCP JSON-RPC `stdio` tests (in `src-tauri/tests/` matching existing `mcp_*` test conventions, using a real `TempDir` **Vault** and fake `PrintRuntime`) verifying all 4 new prep tools, `get_timetable_week` enrichment, `plan_timetable_day_print` / `plan_timetable_week_print` prep filtering + `include_already_prepped`, and `submit_print_batch` auto-marking `Print` done (including partial submit before halt-on-error + retry token).
- [x] `cargo test --workspace` passes.

## Comments

- **Resolved**: Implemented in `#9`, reviewed in two-axis Neon High code review (`#14`, `#15`), and MCP review fixes landed in `#21`.
