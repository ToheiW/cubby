# 01: Vault Prep Schema, Domain Engine, Print Batch Annotations & Specta Wire Contract

**What to build:** Add SQLite migration `0007`, implement the **Vault** prep domain module (`src-tauri/src/vault/prep.rs`), extend `Asset` with reusable **Prep Steps** and **Already Made**, enrich `print_batch.rs` with week-level batch resolution and prep status annotations (`Already printed`, `Already made`, `No print needed`), wire the new queries/mutations through `src-tauri/src/session/` (`protocol.rs`, `mod.rs`), and regenerate `src/lib/bindings.ts` via `tauri-specta`.

**Blocked by:** None

**Status:** resolved

## Acceptance Criteria

- [x] Add idempotent SQLite migration `7` in `src-tauri/src/vault/migrations.rs` and `src-tauri/src/vault/migrations/0007_weekly_prep_checklist.sql`:
  - `assets` gains `prep_steps_json TEXT`, `prep_no_prep_needed INTEGER NOT NULL DEFAULT 0 CHECK (prep_no_prep_needed IN (0, 1))`, and `already_made INTEGER NOT NULL DEFAULT 0 CHECK (already_made IN (0, 1))`.
  - New table `timetable_week_asset_prep (week_start_date TEXT NOT NULL, asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE, completed_steps_json TEXT NOT NULL DEFAULT '[]', extra_steps_json TEXT NOT NULL DEFAULT '[]', removed_step_keys_json TEXT NOT NULL DEFAULT '[]', updated_at TEXT NOT NULL, PRIMARY KEY (week_start_date, asset_id))` with indexes on `week_start_date` and `asset_id`.
  - Existing v6 **Vaults** migrate cleanly with zero data loss and pass `PRAGMA foreign_key_check`.
- [x] Implement `src-tauri/src/vault/prep.rs` (exported from `src-tauri/src/vault/mod.rs`) covering:
  - Canonical step definitions: built-ins `"print"` (`Print`), `"laminate"` (`Laminate`), `"cut"` (`Cut`), plus validated custom steps (`custom:<slug>`, deduplicated case-insensitively, canonical ordering built-ins then custom).
  - Printable **Assets** (`Pdf`, `Office`, `Image`) default to `[Print]` when `prep_steps_json IS NULL` and `prep_no_prep_needed == 0`; non-printable **Assets** (`Audio`, `Text`, `Other`) are excluded from the **Prep Checklist** by default.
  - `AssetPrepConfig` + `already_made: bool` exposed on `Asset` payloads in `src-tauri/src/vault/assets/mod.rs`.
  - `get_weekly_prep_checklist(week_start_date: Option<&str>) -> Result<WeeklyPrepChecklist, VaultError>` walking active non-**Day Off** days, non-hidden rows, expanded **Lessons** (direct **Assets** + linked **Asset Groups**' members), direct **Asset Groups**, direct **Assets**, and the **Unscheduled Tray**:
    - Deduplicates once per `(Timetable Week, Asset)` across all **Slots** and the **Unscheduled Tray**.
    - Excludes **Days Off** and hidden rows from remaining counts; places **Unscheduled Tray** items in their own `unscheduled_asset_ids` section while preserving progress when moved into a **Slot**.
    - Applies **Already Made** (satisfies all effective **Prep Steps** across current/future weeks without wiping underlying `completed_steps_json`), `no_prep_needed`, and per-week `extra_steps` / `removed_step_keys`.
    - Adding a new default **Prep Step** to an **Asset** immediately surfaces as remaining on existing weeks without wiping already-completed steps.
    - Computes `DayPrepSummary` per active day and `PlacementPrepSummary` per `placement_id` (with `remaining_step_labels` and `remaining_asset_details` for chip tooltips).
  - Mutations: `update_asset_prep_config`, `set_asset_already_made`, `toggle_weekly_prep_step`, `update_weekly_asset_prep_steps`, and `mark_print_prep_completed` (idempotently marks `"print"` done for the given `(week_start_date, asset_ids)` without ever auto-flipping `already_made`).
  - Confirm `copy_previous_timetable_week` in `src-tauri/src/vault/timetable/weeks.rs` does NOT copy `timetable_week_asset_prep` rows so weekly checkmarks start fresh while **Already Made** carries forward.
- [x] Include `prep_checklist: WeeklyPrepChecklist` on `TimetableSnapshot` (`src-tauri/src/vault/timetable/mod.rs` & `weeks.rs` / `snapshot.rs`) so every `GetVaultSnapshot` returns up-to-date readiness alongside the active **Timetable Week**.
- [x] Extend `src-tauri/src/vault/print_batch.rs`:
  - Add `ResolvePrintBatchInput::TimetableWeek { week_start_date: Option<String>, include_unscheduled: Option<bool> }` for week-level "Print remaining" resolution (respecting **Days Off** and hidden rows, deduplicating across the week with day/slot context badges).
  - Add optional `week_start_date: Option<String>` on `Lesson`, `AssetGroup`, and `Asset` variants of `ResolvePrintBatchInput`.
  - Add `PrintPrepStatus` (`Needed`, `AlreadyPrinted`, `AlreadyMade`, `NoPrintNeeded`), `already_made: bool`, and `default_checked: bool` to `ResolvedPrintBatchItem` (unchecked by default when `AlreadyPrinted`, `AlreadyMade`, or `NoPrintNeeded`).
- [x] Wire `GetWeeklyPrepChecklist` and the five prep mutations through `src-tauri/src/session/protocol.rs` and `src-tauri/src/session/mod.rs` (keeping `session/` as a 3-file seam per `AGENTS.md`), update `src/lib/bindings.ts` and `src/lib/types/index.ts`, and update `src/lib/adapter/vaultClient.ts`, `src/lib/adapter/tauriVaultClient.ts`, and `src/test/stdioVaultClient.ts`.
- [x] Add thorough Rust unit/integration tests in `src-tauri/src/vault/prep.rs` and `src-tauri/src/vault/print_batch.rs` covering migration `0007`, defaults, custom steps, `No prep needed`, **Already Made** set/clear, adding a step without wiping completed steps, **Days Off** / hidden row exclusion, **Unscheduled Tray** move preservation, **Copy from previous week**, week print batch resolution, prep status annotations, and `mark_print_prep_completed`.
- [x] `cargo test --workspace` and `npm run check` pass.

## Comments

- **Resolved**: Implemented in `#6`, reviewed in two-axis Neon High code review (`#14`, `#15`), and backend review fixes landed in `#18`.
