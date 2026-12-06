# 03: Week-level structure overrides, template sync, and generalized copy week (`manage_timetable_week`)

**What to build:** Enable AI assistants to manage week-level notes, structure overrides, **Schedule Template** syncing, and week copying (from the previous week or any historical **Timetable Week**) via `manage_timetable_week` without altering the global **Schedule Template**.

**Blocked by:** 01: Timetable discovery, Schedule Template resource, and read-only week views

**Status:** ready-for-agent

- [ ] The Rust **Vault** engine generalizes previous-week copying into `copy_timetable_week(source_week_date, target_week_date)` (with `copy_previous_timetable_week` delegating to it for `target - 7 days`), rejecting identical normalized source and target weeks and empty source weeks while preserving existing row matching, **Unscheduled Tray** fallback, non-destructive append, preserving existing **Slot** notes by merging/appending distinct non-empty notes, and Day-Off/week-note exclusion rules.
- [ ] `manage_timetable_week` (`readOnlyHint: false`, `destructiveHint: false`) requires an explicit `week_date` (normalized to Monday) and a discriminated `action` supporting:
  - `set_note` (set or clear the **Timetable Week**'s optional `note`),
  - `set_day_off` (mark or clear a Day Off with optional `reason`, accepting integer or named `weekday`, preserving existing placements intact),
  - `toggle_extra_day` (enable or disable an extra day such as Saturday or Sunday for that week only, accepting integer or named `weekday`),
  - `upsert_row` (add a week-only row or update an existing row's `start_time`, `end_time`, and `default_label`),
  - `hide_row` and `restore_row` (toggle row visibility for that week while keeping placements intact),
  - `reorder_rows` (reorder the week's rows by `ordered_row_ids`),
  - `apply_schedule_template` (sync a materialized **Timetable Week** to the current **Schedule Template**, moving items from removed rows safely into its **Unscheduled Tray** per `ADR-0009`), and
  - `copy_week` (optional `source_week_date`, defaulting to `target - 7 days` when omitted).
- [ ] Every action returns the updated enriched **Timetable Week** (with `dayName`, `date`, and `templateDiffers`) and surfaces invalid arguments or domain errors as structured MCP `isError: true` results.
- [ ] MCP JSON-RPC `stdio` protocol tests (backed by a real **Vault**) verify every `manage_timetable_week` action—including Day Off preservation, extra day toggling without mutating the global **Schedule Template**, row upsert/hide/restore/reorder, `apply_schedule_template` moving removed-row items to the **Unscheduled Tray**, and `copy_week` from both the default previous week and an explicit historical `source_week_date` (plus error handling for empty or identical source/target weeks).
