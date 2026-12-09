# 05: End-to-End Verification, Two-Axis Code Review & Polish

**What to build:** Run the full Rust, TypeScript, and real-Rust-backed Vitest test suites across the entire Weekly **Prep Checklist** & **Already Made** feature, perform a two-axis code review (Standards + Spec) against `AGENTS.md`, `GLOSSARY.md`, `ADR-0012`, and `.scratch/weekly-prep-checklist/spec.md`, and fix any regressions, edge-case gaps, or standards issues discovered.

**Blocked by:** 02: MCP Prep Checklist Tools, Timetable Enrichment & Print Batch Auto-Mark Sync, 04: Timetable Glanceable Readiness Badges, Item Chip Indicators & Collapsible Weekly Prep Checklist Drawer

**Status:** resolved

## Acceptance Criteria

- [x] Run full Rust verification suite (`cargo test --workspace`) and verify all unit, migration, print batch, and MCP E2E tests pass with zero warnings in new code.
- [x] Run full frontend verification suite (`npm run check` and `npm test`) backed by the real Rust `vault_test_bridge` and confirm zero regressions across existing **Timetable**, **Print Batch**, **Print Profiles**, **Asset Inspector**, and **Vault** live sync tests.
- [x] Verify every approved edge case end-to-end:
  - Printable **Assets** (`PDF`, `Office`, `Image`) default to `[Print]`; `Audio`, `Text`, `Other` excluded by default.
  - `No prep needed` excludes from remaining counts and defaults unchecked (`No print needed`) in **Print Batch**.
  - **Already Made** is strictly explicit (never auto-flipped), satisfies all **Prep Steps** across future weeks, and clearing it restores week-level progress cleanly.
  - Adding a new default **Prep Step** to an **Asset** immediately surfaces as remaining on existing weeks without wiping already-completed steps.
  - **Days Off** and hidden rows are excluded from remaining counts.
  - **Unscheduled Tray** appears in its own section and retains progress when moved into a **Slot** or across days.
  - **Copy from previous week** starts weekly checkmarks fresh while keeping **Already Made**.
  - **Print Batch** (both **Cubby** and `lesson-vault-mcp`) defaults already-printed / **Already Made** / no-print-needed **Assets** unchecked with badges/notes and auto-marks `Print` done on successful submission.
  - **Bundle** ZIP export is unchanged, **Props** remain stateless, and **Print Profiles** remain strictly printer settings.
- [x] Perform two-axis review (Standards: Rust submodule hygiene, 3-file `session/` seam, real-Rust-backed tests, canonical `GLOSSARY.md` terminology; Spec: all user stories & acceptance criteria) and resolve any findings.
- [x] Mark tickets and spec resolved once all checks pass.

## Comments

- **Resolved**: Full implementation (`#6`, `#9`, `#11`) underwent two-axis Neon High code review (`#14`, `#15`) with all findings fixed and verified in `#18`, `#21`, and `#23`.
