# 01: Schema Migration 0011, Prune/Archive-Aware Sync Engine, PhotoFileState & Domain Docs

**What to build:** Extend the persisted **Vault** schema and HLC sync engine so **Pruned Photos** sync cleanly across devices and mobile devices can skip archived-**Semester** and pruned photo blobs without bumping `SYNC_PROTOCOL_VERSION`, expose explicit photo availability (`Available`, `Offloaded`, `Pruned`) on **Classroom Photo** read models, update domain documentation (**Offloaded Photo**, **Pruned Photo**, and `ADR-0020`), and verify strict MCP exclusion.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] **Additive migration `0011_classroom_photo_pruning.sql`:** Preserve released migrations `1–10`, register version `11`, add `file_pruned INTEGER NOT NULL DEFAULT 0 CHECK (file_pruned IN (0, 1))` to `classroom_photos`, and recreate `classroom_photos` HLC insert/update/delete sync triggers so `row_json` carries `file_pruned` with zero outbox churn on upgrade from v10 to v11.
- [x] **Sync schema, remote prune application & integrity:** Complete every applicable item in `docs/agents/adding-persisted-entities.md` (`TABLE_SCHEMAS`, `TableExercise` in `sync/tests.rs`). When applying a remote `classroom_photos` upsert with `file_pruned == 1`, remove any local on-disk photo file (ignoring `NotFound` cleanly) and record the photo ID for post-sync `FaceCache` purge. Preserve `file_pruned = 1` across photo moves (`activity_id` updates) and non-destructive **Photo Activity** deletion, and ensure deleting a pruned photo row succeeds cleanly when the file is already absent.
- [x] **Archive- & prune-aware blob manifest (`SYNC_PROTOCOL_VERSION = 1`):** Exclude `file_pruned = 1` rows from `query_recorded_blob_manifest`, `BootstrapManifest`, `list_recorded_blob_manifest`, and `missing_blob_entries` everywhere. Add `BlobRetentionPolicy { exclude_archived_semesters: bool }` helpers (`missing_blob_entries_with_policy`, `filter_manifest_for_policy`) that omit **Classroom Photos** in archived **Semesters** (`semesters.archived = 1`) while never excluding `Unassigned` photos, `avatars/`, `covers/`, `enrolments/`, curriculum `assets/`, or `inbox/`, and re-include non-pruned photos if a **Semester** is unarchived.
- [x] **Photo availability read model & report export warning:** Expose `PhotoFileState` (`Available | Offloaded | Pruned`) on **Classroom Photo** read models (regenerating desktop Specta bindings and keeping desktop typecheck/tests green) and make semester photo report export (`copy_reports`) warn gracefully when a selected **Photo Report Selection** is pruned rather than failing.
- [x] **Domain docs & MCP exclusion:** Add **Offloaded Photo** and **Pruned Photo** to `GLOSSARY.md` under **Classroom**, author `docs/adr/0020-classroom-photo-offloading-and-pruning.md`, and add an MCP negative test asserting zero legacy-import, semester-archiving, photo-pruning, offload, or face-cache-clearing tools exist in `LocalDesktop` or `EmbeddedMobile`.
- [x] **Verification:** `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p cubby-core --lib vault::sync::`, `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p cubby-core --lib`, `npm run check`, and `npm test` pass cleanly.

## Comments

- Merged to `feat/unified-classroom-hub-phase-4` in `53a0b64` (post-review fixes in `a3d7d0f`).
