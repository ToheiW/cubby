# 03: Batch triage & per-folder bulk filing

**What to build:** Add multi-selection and per-subfolder batch triage to the **Inbox** Split-Triage workspace so a teacher working through a deeply nested archive (such as `Teachers/Autumn/Senses/`) can check multiple files—or click **Select all** on any subfolder header—and file, group into an **Asset Group**, link to a **Lesson**, move to `Unassigned`, or trash the entire selection in one action.

**Blocked by:** 02: Single-item filing, Trash & sticky triage flow

**Status:** resolved

- [x] Every row in the left **Inbox** queue has a selection checkbox, and every collapsible subfolder header (and root section header when items exist) provides a **Select all** / deselect toggle scoped to the currently visible/filtered items in that folder.
- [x] Checking one or more items switches the right-hand triage stage to a **Batch Triage** panel showing the selected count, a **Clear selection** action, and a compact summary of the checked filenames.
- [x] From **Batch Triage**, the user can bulk-file all checked items with chosen **Themes** and/or **Tags**, promoting every file atomically from `vault/inbox/` into `assets/<asset_id>/<filename>` in one operation.
- [x] From **Batch Triage**, the user can **Group into Asset Group**—either creating a new **Asset Group** containing all checked items (with any staged **Themes**/**Tags** owned by the group) or adding all checked items to an existing **Asset Group** (inheriting the group's **Themes**/**Tags** per `ADR-0006`).
- [x] From **Batch Triage**, the user can **Link to Lesson** (promoting all checked items and linking them to the selected **Lesson**), **Move to Unassigned** (promoting all checked items with no **Themes**/**Tags**), or **Trash** (moving all checked files to macOS Trash via `TrashAdapter`).
- [x] Batch promotion is atomic: if any file move or SQLite write fails mid-batch, every already-moved file in the batch is restored to its original `vault/inbox/` path and no partial **Assets** are committed.
- [x] After a batch file or trash completes, empty subfolders left behind in `vault/inbox/` are pruned automatically, the batch selection clears, the **Inbox** badge updates, and the right pane returns cleanly to the next remaining item (or empty state).
- [x] Filtering or searching the **Inbox** never causes stale or non-existent checked paths to fail batch actions.
- [x] Verified with Rust batch promotion/rollback/trash tests and full-stack frontend integration tests backed by the real Rust stdio bridge.

## Comments

- Resolved on integration branch `feat/vault-inbox` (commit `a7f8e17`, merged in `217265c`; code-review refinements in `7001659`).
