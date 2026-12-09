# 03: Frontend Asset Prep Settings, Print Batch Pre-Filtering & Auto-Mark Print Sync

**What to build:** Wire the new **Prep Checklist** and **Asset** prep mutations into **Cubby**'s frontend stores, add reusable **Prep Steps** and **Already Made** controls to `AssetInspectorDrawer`, and update `PrintBatchModal` to display prep status badges (`Already printed`, `Already made`, `No print needed`), start satisfied/no-print rows unchecked by default, and automatically mark `Print` done for the target **Timetable Week** upon successful submission.

**Blocked by:** 01: Vault Prep Schema, Domain Engine, Print Batch Annotations & Specta Wire Contract

**Status:** resolved

## Acceptance Criteria

- [x] Store wiring (`src/lib/store/vaultStore.svelte.ts`, `src/lib/store/timetable.svelte.ts`, `src/lib/store/assetInspector.svelte.ts`):
  - Expose `updateAssetPrepConfig`, `setAssetAlreadyMade`, `toggleWeeklyPrepStep`, `updateWeeklyAssetPrepSteps`, and `markPrintPrepCompleted` backed by the real `VaultClient`.
  - Expose `prepChecklist` on `timetable` store derived from `timetable.snapshot.prepChecklist` and keep it refreshed after mutations and snapshot syncs.
- [x] Create `src/lib/components/AssetPrepSettingsSection.svelte` and integrate it into `src/lib/components/AssetInspectorDrawer.svelte` for printable **Assets** (`pdf`, `office`, `image`):
  - Quick toggle buttons for built-in **Prep Steps**: `Print`, `Laminate`, `Cut` (showing active state and persisting immediately via `updateAssetPrepConfig`).
  - Custom **Prep Step** input + add button and per-chip remove button (validating non-empty labels and surfacing errors cleanly).
  - Explicit **No prep needed** toggle (with helper copy for slides/reference photos; disables/dims step chips while enabled).
  - Explicit **Already Made** toggle with clear description (*"Physical copy kept in classroom — satisfies all Prep Steps across future Timetable Weeks until cleared"*).
  - Never shown as actionable prep steps for non-printable **Assets** (`audio`, `text`, `other`).
- [x] Update `src/lib/components/PrintBatchModal.svelte` (and entry points that open it from a **Timetable Week** context):
  - Initialize each `EditableBatchRow.checked` from `item.defaultChecked` (`false` for `alreadyPrinted`, `alreadyMade`, `noPrintNeeded`; `true` for `needed`).
  - Keep all printable **Assets** visible in the batch table and display a clear inline status badge on non-`needed` rows: `Already printed`, `Already made`, or `No print needed`.
  - Allow teachers to manually check any unchecked row to reprint it (recalculating sheet estimates and Print button enablement live).
  - Support `ResolvePrintBatchInput` with `kind: 'timetableWeek'` (week header title, day + slot context badges) as well as `weekStartDate` passed when opening Print Batch for a **Lesson**, **Asset Group**, or **Asset** from a **Timetable Week** context.
  - When `submitPrintBatch` finishes (whether all items succeed or submission halts partway through on an error), collect every row with outcome `submitted` and, if `batch.weekStartDate` is present, call `vaultStore.markPrintPrepCompleted(batch.weekStartDate, submittedAssetIds)` so `Print` is automatically marked done for that week (never flipping `alreadyMade`) and show a subtle confirmation indicator in the submission summary.
- [x] Add real-Rust-backed Vitest tests (`src/printBatch.test.ts` and/or a dedicated `src/prepChecklist.test.ts` using `stdioVaultClient` + mocked `DesktopShellAdapter` only for OS print calls):
  - `AssetInspectorDrawer` toggling `Print`/`Laminate`/`Cut`, adding/removing custom steps, toggling `No prep needed`, and toggling **Already Made**.
  - `PrintBatchModal` starting `Already printed`, `Already made`, and `No print needed` rows unchecked with visible badges, allowing manual re-check, and auto-marking `Print` done after mocked submission (including partial submission on mid-batch error).
- [x] `npm run check` and targeted Vitest suites pass.

## Comments

- **Resolved**: Implemented in `#11`, reviewed in two-axis Neon High code review (`#14`, `#15`), and frontend review fixes landed in `#23`.
