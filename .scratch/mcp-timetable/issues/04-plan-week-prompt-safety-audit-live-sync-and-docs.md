# 04: `plan-week` prompt, safety audit, live Timetable GUI sync verification, and docs

**What to build:** Complete the **Timetable** MCP experience with a built-in `plan-week` workflow prompt, updated server instructions, an expanded MCP tool safety audit, end-to-end coexistence verification (both `VaultDbWatcher` and live **Cubby** **Timetable** UI refresh), and updated setup/tool documentation.

**Blocked by:** 02: Atomic batch scheduling and Slot editing (`schedule_timetable_items` & `update_timetable_slot`), 03: Week-level structure overrides, template sync, and generalized copy week (`manage_timetable_week`)

**Status:** ready-for-agent

- [ ] `prompts/list` and `prompts/get` expose a built-in `plan-week` MCP Prompt accepting optional `week_date` and `goal` arguments, referencing only registered MCP tools/resources and guiding the assistant to inspect `vault://overview` and `get_timetable_week`, check recent weeks via `list_timetable_weeks`, respect Days Off, hidden rows, and `noPlanNeeded` soft hints, search existing **Lessons**, **Assets**, and **Asset Groups** before creating new ones, batch-schedule into **Slots** and the **Unscheduled Tray**, and finish with `get_timetable_week(include_prep_summary: true)` to report the weekly **Prop** checklist and any missing-file warnings.
- [ ] `SERVER_INSTRUCTIONS` returned on MCP `initialize` is updated to describe **Timetable** inspection and planning alongside Library and **Inbox** workflows.
- [ ] The MCP safety audit test verifies that all 6 **Timetable** tools are registered with valid schemas and `destructiveHint: false`, and explicitly asserts that global **Schedule Template** editing (`save_schedule_template`) and **Bundle** disk export (`export_timetable_week_bundle_to_dir` / `export_bundle`) are absent from `tools/list`.
- [ ] An end-to-end Rust integration test drives a full **Timetable** planning flow through `McpServer` (inspect overview & template → schedule items & **Slot** notes → set a Day Off → inspect `include_prep_summary: true`) while confirming `VaultDbWatcher` (`PRAGMA data_version`) emits a `vault-changed` notification for external **Timetable** commits.
- [ ] A frontend live-refresh test (mounted Svelte app + real Rust **Vault** stdio bridge + `MockDesktopShellAdapter`, per `ADR-0004`) opens the **Timetable** view, commits external **Timetable** writes directly to `vault.db` via an independent Rust **Vault** connection (scheduling a **Lesson**, adding a **Slot** note, and marking a Day Off), emits `vault-changed` without window focus, and verifies the active **Timetable Week** grid refreshes live.
- [ ] The repository README MCP section is updated to document the 6 **Timetable** tools, the `vault://schedule-template` resource, and the `plan-week` prompt.
