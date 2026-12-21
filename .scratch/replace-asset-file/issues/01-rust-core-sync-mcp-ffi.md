# 01 — Rust Core, Peer Sync, Desktop MCP, Session Bindings & FFI

Status: `resolved`
Spec: `.scratch/replace-asset-file/spec.md`

## Scope
1. **Rust Vault Core (`crates/cubby-core/src/vault/assets/`):**
   - Add `AssetReplacementPreflight` + `Vault::inspect_asset_replacement(&self, asset_id, source)` (from external path, Inbox `relative_path`, or bytes+filename) returning:
     - Current asset summary (`asset_id`, `title`, `filename`, `kind`, `size_bytes`, `content_sha256`, `already_made`, `group_id`, `group_title`)
     - Proposed file info (`filename`, `mime_type`, `kind`, `size_bytes`, `content_sha256`)
     - `is_identical_to_current: bool`
     - `affected_lessons: Vec<AffectedLessonSummary>` (deduplicated union of direct `lesson_assets` + indirect `lesson_asset_groups` via `asset.group_id`)
     - `active_timetable_week_starts: Vec<String>` (current & future weeks where Asset or its Asset Group appears directly or via affected Lessons, or directly in Slots/Unscheduled Tray)
     - `completed_prep_week_starts: Vec<String>` (current & future weeks in `timetable_week_asset_prep` with non-empty `completed_steps_json`)
     - `matching_other_assets: Vec<DuplicateAssetMatch>` (other Assets with matching SHA-256, excluding `asset_id`)
   - Add `Vault::replace_asset_file_from_path`, `Vault::replace_asset_file_from_bytes`, and `Vault::replace_asset_file_from_inbox` (sharing one core transactional helper):
     - Reject `AssetKind::Text`.
     - If `new_sha256 == current_sha256`, return `ReplaceAssetFileResult { unchanged: true, ... }` cleanly without touching disk, DB, or prep.
     - Stage new file in `assets/<asset_id>/.tmp-<uuid>` (copy for path/bytes, or move/stage for Inbox), compute SHA-256, detect `(mime_type, kind)`, sanitize filename.
     - In a DB transaction: update `assets` (`filename`, `relative_path`, `mime_type`, `kind`, `size_bytes`, `content_sha256`, `updated_at`, and `already_made = 0` if `reset_prep_progress`); if `reset_prep_progress`, clear `completed_steps_json = '[]'` on `timetable_week_asset_prep` rows where `asset_id = ?` and `week_start_date >= current_monday` (preserving `extra_steps_json` and `removed_steps_json`).
     - Swap files safely: trash the old `assets/<asset_id>/<old_filename>` via `self.trash.trash_path(...)` (even on same filename!), rename staged file to `assets/<asset_id>/<new_filename>`, and if Inbox source remove the consumed Inbox file cleanly (rolling back on error).
     - Preserve `title`, `notes_markdown`, `group_id`, `group_sort_order`, `print_profile_id`, `print_overrides_json`, `prep_steps_json`, `prep_no_prep_needed`, Themes, Tags, Lesson/Timetable links.
2. **Peer Sync (`crates/cubby-core/src/vault/sync/` + `src-tauri/src/sync_server/`):**
   - In `apply_upsert_op` (`sync/apply.rs`), handle `"assets"` superseded `relative_path` cleanup via `media_cleanup.queue_asset_for_trash` when `relative_path` changes.
   - On MacBook/Desktop sync blob installation (`StagedBlobInstall` / `sync_server/routes.rs` / `sync_client/mod.rs`), when overwriting an existing `assets/` file at the same `relative_path`, route the existing file to `TrashAdapter` before moving the staged file into place so concurrent or remote replacements are recoverable on Mac.
   - Add two-Vault peer sync tests covering: same-filename replacement sync, changed-filename/extension replacement sync (verifying old file is cleaned up / trashed on Mac), `Already Made` + current/future `Prep Checklist` reset syncing while past weeks remain untouched, and concurrent offline replacement LWW convergence with reversible Mac Trash.
3. **Desktop Session Protocol & Specta Bindings (`crates/cubby-core/src/session/`, `src-tauri/`, `src/lib/bindings.ts`):**
   - Expose `inspectAssetReplacement` and `replaceAssetFile` (supporting external path or Inbox relative path) in `VaultSession` & Tauri commands, and regenerate `src/lib/bindings.ts`.
4. **Desktop MCP (`crates/cubby-core/src/mcp/`):**
   - Add `replace_asset_file` tool (available in Desktop mode; NOT silently mutating in EmbeddedMobile) supporting `source_path` (Desktop-only), `text_content`, or `base64_content`, `filename`, `reset_prep_progress` (default `true`), and `confirm_shared_replacement` (default `false`).
   - Block with affected Lessons list when `affected_lessons.len() > 1 && !confirm_shared_replacement`.
5. **FFI (`crates/cubby-ffi/`):**
   - Expose `inspect_asset_replacement` and `replace_asset_file` (from file path or bytes) in `cubby-ffi` and rebuild `CubbyCore.xcframework` via `scripts/build-cubby-xcframework.sh`.

## Verification
- `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`
- `cargo test --manifest-path src-tauri/Cargo.toml regenerate_typescript_bindings -- --ignored`
- `scripts/build-cubby-xcframework.sh`
