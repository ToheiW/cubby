# Timetable MCP Support (`lesson-vault-mcp`) — Specification

Status: ready-for-agent

## Problem Statement

Teachers already use AI assistants connected to `lesson-vault-mcp` to search their **Vault**, save new **Lessons**, **Assets**, and **Asset Groups**, and triage their **Inbox**—yet the **Timetable** remains completely invisible to those assistants. When planning a teaching week, a teacher cannot ask an AI assistant *"What's on my Timetable next week?"*, *"Plan a Weather & Seasons week using what's already in my Vault"*, *"Mark Wednesday as a holiday and shift Circle Time activities around"*, *"Copy our November weather week into next week"*, or *"What Props do I need to gather for this week?"* without manually transcribing their schedule into chat and then manually re-entering every placement and **Slot** note back into **Cubby**.

## Solution

Extend the standalone Rust `stdio` MCP server (`lesson-vault-mcp`, per `ADR-0010`) with a compact, cohesive **Timetable** capability surface backed directly by the existing Rust **Vault** engine and **Timetable** snapshot architecture (`ADR-0009`):

- **Lightweight Timetable discovery**: Enrich the existing `vault://overview` MCP Resource and `get_vault_overview` tool with a compact 3-field **Timetable** summary (`currentWeekStartDate`, `plannedWeekCount`, `hasScheduleTemplate`), expose the global **Schedule Template** as a read-only `vault://schedule-template` MCP Resource (mirrored by `get_schedule_template`), and update server instructions so clients immediately discover **Timetable** workflows.
- **Six cohesive, LLM-friendly Timetable tools**: Keep the MCP tool surface crisp rather than exposing a dozen granular mutations:
  - Read tools (`readOnlyHint: true`): `list_timetable_weeks` (including date-range and scheduled-item lookup), `get_timetable_week` (including optional `include_prep_summary: true` for read-only weekly **Prop** checklists, missing-file warnings, and **Bundle** size estimates), and `get_schedule_template`.
  - Write tools (`destructiveHint: false`): batch-friendly atomic `schedule_timetable_items` (add, move/reorder, and remove placements across **Slots** and the **Unscheduled Tray**), batch-friendly atomic `update_timetable_slot` (patch **Slot** notes, labels, times, and soft-hint overrides), and `manage_timetable_week` (week note, Days Off, extra days, week row overrides, template sync, and copying from the previous week or any historical **Timetable Week**).
- **Ergonomic addressing with soft-hint guardrails**: Accept any `YYYY-MM-DD` date (normalized to Monday), accept weekdays as either ISO integers (`1`–`7`) or case-insensitive day names (`monday`/`mon`…`sunday`/`sun`) while returning numeric weekday, `dayName`, and ISO `date`, address rows explicitly by `week_row_id` (seamlessly resolving **Schedule Template** row IDs on untouched weeks), enforce single-transaction batch atomicity, and follow **Cubby**'s soft-hint behavior while surfacing structured `warnings` when writes target a `noPlanNeeded` **Slot**, a Day Off, a hidden row, or duplicate an item already in the same **Slot** or **Unscheduled Tray**.
- **Built-in `plan-week` workflow prompt & live GUI coexistence**: Ship a `plan-week` MCP Prompt encoding best-practice weekly planning rules, and rely on Cubby's existing `PRAGMA data_version` live sync watcher (`ADR-0005`, `ADR-0010`) so external **Timetable** MCP edits appear immediately in an open **Cubby** window.

## User Stories

### Discovery & Overview

1. As a teacher starting a chat with my AI assistant, I want `vault://overview` and `get_vault_overview` to include a lightweight **Timetable** summary (`currentWeekStartDate`, `plannedWeekCount`, and `hasScheduleTemplate`), so that the assistant immediately knows what week "this week" is and whether my **Vault** has planned **Timetable Weeks**.
2. As a teacher whose AI client supports MCP Resources, I want a read-only `vault://schedule-template` resource alongside the `get_schedule_template` tool, so that the assistant can inspect my default active weekdays, daily time rows, and default **Slot** labels and soft planning hints (`noPlanNeeded`) before planning a week.
3. As a teacher opening an MCP session, I want the server's initialization instructions to mention **Timetable** inspection and planning alongside Library and **Inbox** workflows, so that the assistant knows to use the **Timetable** tools when I ask about my weekly schedule.

### Reading & Exploring Timetable Weeks

4. As a teacher asking *"Which weeks have I planned so far?"*, I want `list_timetable_weeks` to list my materialized **Timetable Weeks** ordered newest-first with scheduled item counts, **Unscheduled Tray** counts, Days Off, week note previews, and pagination limits, so that the assistant can browse my planning history without flooding its context window.
5. As a teacher asking *"What did I teach in November?"*, I want `list_timetable_weeks` to accept optional `from_date` and `to_date` filters (normalized to week start dates), so that the assistant can narrow results to a specific month or term.
6. As a teacher asking *"When did I last schedule Raindrop Rhythm?"* or *"Which weeks use this craft Asset Group?"*, I want `list_timetable_weeks` to accept optional `item_kind` and `item_id` filters, so that the assistant can find every **Timetable Week** where a specific **Lesson**, **Asset**, or **Asset Group** appears.
7. As a teacher asking *"What's on my Timetable this week?"*, I want `get_timetable_week` to default to the current week when `week_date` is omitted, so that I don't have to look up Monday's date first.
8. As a teacher mentioning any day in a week (such as *"the week of 2026-12-09"*), I want `get_timetable_week` to accept any `YYYY-MM-DD` date and normalize it to that week's Monday, so that mid-week dates work naturally without errors.
9. As a teacher asking about a future week I haven't touched yet, I want `get_timetable_week` to return a read-only projection inherited from my live **Schedule Template** (with `isMaterialized: false`) without writing anything to `vault.db`, preserving `ADR-0009` lazy materialization.
10. As a teacher inspecting a **Timetable Week** through my AI assistant, I want every day in the response to include its ISO `weekday` (`1`–`7`), human-readable `dayName` (`Monday`–`Sunday`), ISO `date`, `isExtraDay`, `isDayOff`, and `dayOffReason`, so that the assistant never misaligns days or confuses Sunday-based indexing with Monday-based indexing.
11. As a teacher inspecting a **Timetable Week**, I want every row and **Slot** to include its `weekRowId`, time range, hidden status, effective label, `timeOverride`, `effectiveNoPlanNeeded` hint, `freeformNote`, and ordered placements (with each placement's `id`, `itemKind`, and referenced **Lesson**, **Asset**, or **Asset Group** summary), plus `unscheduledItems` and `templateDiffers`, so that the assistant sees the complete weekly grid accurately.

### Weekly Prep & Prop Summaries

12. As a teacher asking *"What Props do I need to gather for next week?"*, I want `get_timetable_week` with `include_prep_summary: true` to return both `propsByLesson` (matching Cubby's exported **Bundle** checklist order for scheduled and **Unscheduled Tray** **Lessons**) and `deduplicatedProps` (each unique **Prop** paired with the **Lessons** that require it), so that I get a clean shopping/prep checklist right in chat.
13. As a teacher checking weekly readiness, I want `prepSummary` to exclude items on Days Off and hidden rows while reporting `excludedInactiveItemCount`, matching Cubby's exact **Bundle** export rules so I never prepare **Props** for a cancelled day or hidden period.
14. As a teacher preparing to export a **Bundle** in **Cubby**, I want `prepSummary` to surface `missingAssets` warnings and `bundleEstimate` (`assetCount` and `totalBytes`), so that my AI assistant can flag missing files or large **Bundle** sizes before I export.
15. As a teacher asking quick schedule questions that don't need full **Prop** checklists, I want `include_prep_summary` to default to `false`, so that routine **Timetable Week** reads stay fast and compact.

### Batch Scheduling & Slot Planning

16. As a teacher asking my AI assistant to plan a whole **Timetable Week** around a **Theme**, I want `schedule_timetable_items` to execute a batch of `add`, `move`, and `remove` operations across **Slots** and the **Unscheduled Tray** in a single call, so that the assistant can populate or reorganize an entire week in one round-trip.
17. As a teacher modifying an untouched future **Timetable Week** in one batch call, I want `schedule_timetable_items` to materialize the week lazily on the first edit and resolve **Schedule Template** `week_row_id` values cleanly across all operations in the batch, so that the assistant doesn't have to re-fetch row IDs after the first placement.
18. As a teacher relying on safe planning edits, I want `schedule_timetable_items` to run its entire operation batch inside a single atomic SQLite transaction so that any invalid `item_id`, unknown `week_row_id`, invalid `placement_id`, or inactive weekday rolls back the entire batch and never leaves a half-planned week.
19. As a teacher placing materials flexibly for a week without fixed times yet, I want `schedule_timetable_items` to add **Lessons**, **Assets**, and **Asset Groups** directly to the week's **Unscheduled Tray**, and to move items freely between **Slots** and the **Unscheduled Tray** (including explicit `target_index` reordering).
20. As a teacher removing an activity from a **Slot** or **Unscheduled Tray**, I want `schedule_timetable_items`'s `remove` operation to unschedule only that placement without ever deleting the underlying **Lesson**, **Asset**, or **Asset Group** from my **Vault**.
21. As a teacher giving weekday instructions in natural language, I want all **Timetable** write tools to accept `weekday` as either an ISO integer (`1`–`7`) or a case-insensitive day name (`"monday"`, `"mon"`, `"tuesday"`, `"tue"`, etc.) and to require an explicit `week_date`, so that the assistant writes to the exact intended day and never mutates the wrong week by omission.
22. As a teacher whose **Schedule Template** marks periods like *P.E.* or *Snack* as `noPlanNeeded` (a soft planning hint), I want `schedule_timetable_items` to allow placing backup or special items there without hard-blocking while returning a clear `warnings` list whenever a write targets a `noPlanNeeded` **Slot**, a Day Off, a hidden row, or duplicates an item already present in that exact same **Slot** or **Unscheduled Tray**, so that the assistant catches accidental placements immediately.
23. As a teacher adding quick reminders or one-off activity tweaks to specific periods (such as *"Bring rain boots"* or *"Shortened 09:00–09:20 assembly"*), I want `update_timetable_slot` to update one or multiple **Slots** in a **Timetable Week** inside a single atomic transaction—supporting patch semantics for `freeform_note`, `label_override`, `time_override`, and `no_plan_needed_override` (plus clearing overrides or notes explicitly)—and returning soft warnings if a target **Slot** is on a Day Off or hidden row.

### Week-Level Structure Overrides, Sync & Copy Week

24. As a teacher setting a weekly theme banner or general reminder on a **Timetable Week**, I want `manage_timetable_week` (`set_note`) to set or clear the week's optional `note`.
25. As a teacher adjusting for holidays, field trips, or teacher workdays, I want `manage_timetable_week` (`set_day_off`) to mark or clear a Day Off with an optional reason while preserving any existing placements on that day intact (excluded from active prep until cleared).
26. As a teacher running a special weekend event or open house, I want `manage_timetable_week` (`toggle_extra_day`) to enable or disable an extra day (such as Saturday or Sunday) for that **Timetable Week** only, without altering the global **Schedule Template**.
27. As a teacher adapting a single week's daily periods (such as adding a special afternoon assembly row, tweaking a row's times/label, hiding a period, restoring a hidden period, or reordering rows), I want `manage_timetable_week` to support `upsert_row`, `hide_row`, `restore_row`, and `reorder_rows` scoped strictly to that **Timetable Week**.
28. As a teacher who updated my **Schedule Template** inside **Cubby** and wants an already-planned future week to adopt the new row structure, I want `manage_timetable_week` (`apply_schedule_template`) to sync that **Timetable Week** to the current **Schedule Template** while safely moving any items from removed rows into its **Unscheduled Tray** per `ADR-0009`.
29. As a teacher saying *"Copy last week's schedule into this week"* or *"Copy our Weather & Seasons week from 2025-11-10 into next week"*, I want `manage_timetable_week` (`copy_week`) to accept an optional `source_week_date` (defaulting to `target - 7 days` when omitted), appending placements to matching **Slots** (or falling back to the **Unscheduled Tray** for unmatched rows/days), preserving existing **Slot** notes by merging/appending distinct non-empty notes, and never copying prior Days Off or week notes.

### Guided Planning Workflow & Live Coexistence

30. As a teacher saying *"Help me plan next week"*, I want a built-in `plan-week` MCP Prompt (accepting optional `week_date` and `goal` arguments) that guides the assistant to read `vault://overview` and `get_timetable_week`, inspect recent weeks via `list_timetable_weeks`, respect Days Off, hidden rows, and `noPlanNeeded` soft hints, search existing **Lessons**, **Assets**, and **Asset Groups** before inventing new ones, schedule items in a batch, and finish by presenting the weekly **Prop** checklist and any missing-file warnings.
31. As a teacher keeping **Cubby** open on the **Timetable** view alongside my AI assistant, I want MCP **Timetable** writes (placements, **Slot** notes, Days Off, row overrides, copy week) to trigger Cubby's live background snapshot refresh automatically without window focus, so that I watch the weekly grid update in real time.
32. As a teacher delegating **Timetable** planning to an AI assistant, I want global **Schedule Template** editing (`save_schedule_template`) and arbitrary-path **Bundle** disk exports (`export_timetable_week_bundle_to_dir`) to remain absent from the MCP tool surface, so that structural curriculum defaults and local filesystem exports stay strictly under my visual control in **Cubby**.

## Implementation Decisions

### Core Vault Domain Additions (Timetable Engine)

Add focused, Tauri-agnostic domain helpers in the Rust **Vault** timetable submodules so MCP handlers stay thin and share all invariants with **Cubby**:

- **List planned Timetable Weeks**: Add a read-only query method in the timetable weeks submodule returning materialized **Timetable Week** summaries (`weekStartDate`, `note`, `scheduledItemCount`, `unscheduledItemCount`, `daysOff`, `updatedAt`, plus `totalCount`) ordered by `week_start_date DESC`, supporting optional `from_date` / `to_date` (each normalized to Monday), optional `item_kind` + `item_id` (matching items scheduled in **Slots** or the **Unscheduled Tray**), and `limit` (with a sensible default cap such as 25). Also expose a lightweight overview summary helper (`currentWeekStartDate`, `plannedWeekCount`, `hasScheduleTemplate`).
- **Generalize week copying (`copy_timetable_week`)**: Generalize the existing previous-week copy logic in the timetable sync submodule into `copy_timetable_week(source_week_date, target_week_date)` (rejecting identical normalized source and target weeks, and keeping `copy_previous_timetable_week` as a thin delegation wrapper for `target - 7 days`). Preserve all existing matching, **Unscheduled Tray** fallback, non-destructive append, preserving existing **Slot** notes by merging/appending distinct non-empty notes, and Day-Off/week-note exclusion guarantees.
- **Weekly prep summary builder**: Promote the existing `TimetableBundlePlan` aggregation inside the timetable bundle submodule into a reusable read-only `get_timetable_week_prep_summary(week_start_date)` helper returning `propsByLesson` (scheduled in chronological order + **Unscheduled Tray**, matching exported checklist order), `deduplicatedProps` (case-insensitively deduplicated **Prop** labels preserving first-seen casing alongside the list of **Lesson** titles requiring each **Prop**), `missingAssets`, `excludedInactiveItemCount`, and `bundleEstimate`.
- **Single-transaction batch helpers**: Add atomic batch methods in the timetable slots/tray submodules for:
  - Applying an ordered list of placement operations (`add` to **Slot** or **Unscheduled Tray**, `move` to **Slot** or **Unscheduled Tray**, `remove` by `placement_id`) for a normalized `week_start_date` inside one SQLite transaction, lazily materializing the week once and resolving **Schedule Template** row IDs seamlessly across all operations in the batch, while collecting structured soft `warnings` (`noPlanNeeded` **Slot**, Day Off, hidden row, or exact same-slot / same-tray duplicate item).
  - Applying a list of **Slot** metadata patches for a normalized `week_start_date` inside one SQLite transaction (preserving existing patch semantics where omitted fields remain unchanged, empty strings clear optional text fields, and `clear_no_plan_needed_override` resets the soft-hint override), while collecting soft `warnings` for Day Off or hidden-row targets.

### MCP Module Structure & Wire Contracts

Place all **Timetable** MCP definitions, argument parsing, response shaping, and handlers in a dedicated domain-focused timetable submodule within the Rust MCP module tree (consistent with existing `assets`, `lessons`, `taxonomy`, `search`, `inbox_triage`, and `overview` submodules), wired cleanly into the central tool registry, resource dispatcher, prompt registry, and server instructions:

- **Shared input parsing & response enrichment**:
  - Normalize `week_date` (`YYYY-MM-DD`) to Monday via the existing **Vault** normalizer; default to the current local week only on read tools (`get_timetable_week`) and require `week_date` explicitly on all write tools.
  - Parse `weekday` flexibly from either JSON integers (`1`–`7`) or case-insensitive weekday strings (`monday`/`mon` through `sunday`/`sun`), returning clear structured MCP `isError: true` validation messages on invalid values.
  - Enrich serialized **Timetable Week** days with `dayName` alongside `weekday` and ISO `date`, and include `templateDiffers` on `get_timetable_week` responses (plus `prepSummary` only when `include_prep_summary: true`).
  - Use strict JSON Schema definitions (`additionalProperties: false` / `deny_unknown_fields`) so malformed arguments produce recoverable MCP tool errors.
- **Resources & Overview**:
  - Extend `VaultOverview` (served by both `vault://overview` and `get_vault_overview`) with a `timetable` object containing `currentWeekStartDate`, `plannedWeekCount`, and `hasScheduleTemplate`.
  - Register `vault://schedule-template` (`application/json`) in `resources/list` and `resources/read`, returning the active **Schedule Template** payload.
- **MCP Tool Registry (6 new tools, all annotated `destructiveHint: false`)**:
  - `list_timetable_weeks` (`readOnlyHint: true`): optional `from_date`, `to_date`, `item_kind`, `item_id` (requiring `item_kind` when `item_id` is supplied and vice versa), `limit`.
  - `get_timetable_week` (`readOnlyHint: true`): optional `week_date`, optional `include_prep_summary` (default `false`).
  - `get_schedule_template` (`readOnlyHint: true`): empty argument object.
  - `schedule_timetable_items` (`readOnlyHint: false`, `destructiveHint: false`): required `week_date` and non-empty `operations` array where each operation specifies `action` (`add`, `move`, or `remove`) with its corresponding target fields (`destination` `slot` with `week_row_id` + `weekday` or `unscheduled`, `item_kind` + `item_id`, `placement_id`, optional `target_index`). Returns the updated **Timetable Week** plus `warnings`.
  - `update_timetable_slot` (`readOnlyHint: false`, `destructiveHint: false`): required `week_date` and `updates` array (supporting one or multiple **Slot** patches by `week_row_id` + `weekday` with optional `freeform_note`, `label_override`, `time_override`, `no_plan_needed_override`, `clear_no_plan_needed_override`). Returns the updated **Timetable Week** plus `warnings`.
  - `manage_timetable_week` (`readOnlyHint: false`, `destructiveHint: false`): required `week_date` and discriminated `action` (`set_note`, `set_day_off`, `toggle_extra_day`, `upsert_row`, `hide_row`, `restore_row`, `reorder_rows`, `apply_schedule_template`, `copy_week` with optional `source_week_date`). Returns the updated **Timetable Week**.
- **Built-in Prompt & Instructions**:
  - Register `plan-week` in `prompts/list` and `prompts/get` with optional `week_date` and `goal` arguments, referencing only registered MCP tool and resource names and encoding the **Timetable** planning workflow (check overview & week structure, inspect recent weeks, respect Days Off / hidden rows / `noPlanNeeded` hints, search existing **Vault** items first, batch schedule into **Slots** and **Unscheduled Tray**, and conclude with `get_timetable_week(include_prep_summary: true)`).
  - Update `SERVER_INSTRUCTIONS` to cover **Timetable** discovery and planning alongside Library and **Inbox** workflows.
- **Safety Exclusions**:
  - Explicitly exclude `save_schedule_template` and **Bundle** disk export (`export_timetable_week_bundle_to_dir` / `export_bundle`) from the MCP tool surface and enforce their absence in the MCP safety audit test.
- **Live GUI Sync Coexistence**:
  - No new Tauri watcher plumbing is required: Cubby's existing `VaultDbWatcher` (`PRAGMA data_version` → `vault-changed`) already triggers `refreshSnapshot()`, which passes the active **Timetable Week** start date and applies `snapshot.timetable` whenever the user is viewing the **Timetable**.

## Testing Decisions

### Testing Philosophy

Tests verify observable protocol responses, SQLite persistence, transaction atomicity, and domain invariants—never internal helper functions or private state. Following `ADR-0004`, every test runs against the real Rust **Vault** engine, real SQLite database, and temporary directories, substituting only OS/UI side-effect boundaries (`DesktopShellAdapter` in frontend live-sync tests).

### Seams & Modules Tested

1. **Primary Seam (existing) — MCP JSON-RPC `stdio` Protocol Seam**:
   - Drive the real `McpServer` over JSON-RPC backed by a real `Vault` in a temporary directory.
   - Verify end-to-end:
     - `initialize` instructions, `tools/list` schema validity and safety audit (confirming all 6 **Timetable** tools have `destructiveHint: false` and confirming `save_schedule_template` and **Bundle** export tools are absent), `resources/list` + `resources/read` (`vault://overview` timetable summary + `vault://schedule-template`), and `prompts/list` + `prompts/get` (`plan-week` referencing registered tools and encoding soft-hint/prep rules).
     - `list_timetable_weeks` across untouched vs materialized weeks, date-range filtering, `item_kind` + `item_id` lookup across **Slots** and **Unscheduled Tray**, descending sort order, and `limit` pagination.
     - `get_schedule_template` and `get_timetable_week` covering default current week, mid-week date normalization to Monday, untouched template inheritance (`isMaterialized: false`, no DB write), materialized week reads with `dayName`/`date`/`templateDiffers`, and `include_prep_summary: true` verifying `propsByLesson`, case-insensitive `deduplicatedProps`, `missingAssets`, `excludedInactiveItemCount` (excluding Days Off and hidden rows), and `bundleEstimate`.
     - `schedule_timetable_items` covering flexible `weekday` parsing (integers and full/abbreviated day names), multi-operation batch planning (`add`, `move`, `remove`) on an untouched week using **Schedule Template** row IDs, full rollback on mid-batch validation errors, non-deletion of underlying **Vault** entities on `remove`, and structured `warnings` for `noPlanNeeded` **Slots**, Days Off, hidden rows, and exact same-slot / same-tray duplicates.
     - `update_timetable_slot` covering single and batched **Slot** patch updates (setting and clearing notes, label overrides, time overrides, and `no_plan_needed_override`), transaction rollback on invalid mid-batch input, and Day Off / hidden-row `warnings`.
     - `manage_timetable_week` covering every action (`set_note`, `set_day_off`, `toggle_extra_day`, `upsert_row`, `hide_row`, `restore_row`, `reorder_rows`, `apply_schedule_template` preserving removed-row items in the **Unscheduled Tray**, and `copy_week` from both the previous week by default and an explicit historical `source_week_date`).
     - Live coexistence verification pairing `McpServer` **Timetable** writes with `VaultDbWatcher` (`PRAGMA data_version`) to confirm external **Timetable** commits emit a `vault-changed` notification.
2. **Secondary Seam (existing) — Frontend Live-Refresh Seam**:
   - Through the mounted Svelte app backed by the real Rust **Vault** stdio test bridge and `MockDesktopShellAdapter`, navigate to the **Timetable** view, commit external **Timetable** writes directly to `vault.db` (scheduling a **Lesson**, adding a **Slot** note, and marking a Day Off) via a second independent Rust **Vault** connection, emit `vault-changed` without window focus, and verify the active **Timetable Week** grid refreshes live with the new items, notes, and Day Off banner.

### Prior Art in the Codebase

- Existing end-to-end MCP JSON-RPC protocol tests, safety audits, prompt verification tests, and `VaultDbWatcher` coexistence tests in the Rust MCP integration test suite.
- Existing Rust **Vault** timetable snapshot, override, sync, copy-week, and **Bundle** estimate tests.
- Existing full-stack frontend live background sync tests driving `MockDesktopShellAdapter` `vault-changed` events over the real Rust **Vault** stdio bridge.

## Out of Scope

- **Editing the global Schedule Template over MCP**: `save_schedule_template` remains GUI-only in **Cubby**.
- **Exporting weekly Bundles to disk over MCP**: Writing zip/folder **Bundles** to arbitrary local filesystem paths remains GUI-only in **Cubby**; MCP provides read-only weekly prep and **Prop** summaries instead.
- **Cross-week or multi-week batch scheduling in a single tool call**: Batch operations in `schedule_timetable_items` and `update_timetable_slot` target one **Timetable Week** per call to keep transaction scope and error reporting clear.
- **Adding schedule history directly to `get_lesson` or `get_asset` payloads**: Schedule lookup by item lives in `list_timetable_weeks` (`item_kind` + `item_id`) so existing library tool contracts remain lean and backward-compatible.
- **Changes to `GLOSSARY.md` or new ADRs**: All concepts map directly to existing canonical glossary terms and extend `ADR-0009` and `ADR-0010` without introducing a new architectural trade-off.

## Further Notes

- Builds directly on `ADR-0004`, `ADR-0005`, `ADR-0006`, `ADR-0009`, and `ADR-0010`.
- Update the MCP documentation in the repository README once implemented to list the new **Timetable** tools, `vault://schedule-template` resource, and `plan-week` prompt.
