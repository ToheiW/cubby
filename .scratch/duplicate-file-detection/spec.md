# Duplicate File Detection on Intake & Import

**Status:** `resolved`
**Platforms Touched:** Rust (`crates/cubby-core` + `src-tauri` Desktop session protocol & Specta TS bindings), Desktop (`src/` Svelte 5)
**Schema / FFI Impact:** None — `assets.content_sha256` (added in migration `0009_peer_sync.sql`) and `Vault::backfill_missing_asset_sha256()` already exist; every file import and Inbox filing already populates `content_sha256`.

---

## 1. Problem & Goal

Over multiple school years, teachers download or drop the same worksheets, flashcards, slides, or audio tracks more than once. Importing duplicate copies splits `Already Made` flags, `Prep Steps`, `Print Profiles`, and notes across multiple **Assets**.

Detect exact byte-for-byte duplicates via SHA-256 content hashes during Desktop **Direct Import** and **Inbox** triage, show where the existing **Asset** already lives, and let the teacher reuse/link it cleanly instead of creating a duplicate.

---

## 2. Settled Design Decisions

1. **Trigger points:**
   - **Direct Import** (Library, Lesson, or Asset Group via picker or drag-and-drop): pre-import duplicate check before calling `importFileAssets`. When any incoming file matches an existing Vault Asset, open a single duplicate-review modal before importing.
   - **Inbox intake (`addToInbox` / Dock drop):** stays completely frictionless (no blocking modal on drop).
   - **Inbox triage (`InboxWorkspace`):** compute/attach duplicate matches for Inbox items (fast `size_bytes` pre-filter so non-matching files never read bytes from disk; only files whose size matches an existing file-backed Asset are hashed), showing an inline **"Already in Vault"** badge in the queue and a clear resolution banner in both single-item and batch triage panels.
2. **Reuse behavior & escape hatch:**
   - Default action: **Reuse existing Asset** — links the existing Asset to the target **Lesson** (if any), merges any chosen **Themes** and **Tags** onto the existing Asset (preserving existing metadata), and avoids creating a duplicate Asset.
   - Secondary escape hatch: **"Import copy anyway"** remains available per file (or for the whole batch) when the teacher intentionally wants an independent copy.
3. **Redundant incoming file cleanup:**
   - **Inbox triage:** resolving a duplicate by reusing the existing Asset (or discarding) moves the redundant `<vault>/inbox/...` file to macOS Trash automatically.
   - **Direct Import:** offers an opt-in checkbox in the review modal to move redundant external source files to macOS Trash — **unchecked by default** in Copy mode, **checked automatically** when the user chose Move mode (`moveOriginals: true`).
4. **Asset Group exclusivity (`ADR-0006`):**
   - If the teacher is importing or filing into **Asset Group B** and the existing matching Asset already lives in **Asset Group A**, **do not** silently move it out of Group A.
   - Warn explicitly (`Currently in Asset Group: <Group A>`) and let the teacher pick: **Keep in current group (skip adding here)**, **Move to this group**, or **Import copy anyway**.
   - If the existing Asset is currently ungrouped (`groupId == null`), reusing it into target Group B adds it to Group B normally.
5. **Legacy Vault backfill:**
   - Before checking duplicates in Rust, lazily call `backfill_missing_asset_sha256()` if any file-backed Asset still has `content_sha256 IS NULL`.

---

## 3. Rust Core & Session Surface

- **`crates/cubby-core/src/vault/assets/duplicates.rs` (or module under `assets/`):**
  - `DuplicateAssetMatch`: summarizes an existing Asset matching a content hash: `asset_id`, `title`, `filename`, `kind`, `relative_path`, `already_made`, `group_id`, `group_title`, `theme_ids`, `tag_names`, `lesson_ids`, `lesson_titles`.
  - `IncomingDuplicateCheckItem`: `{ source_path, filename, size_bytes, content_sha256, matches: Vec<DuplicateAssetMatch> }`.
  - `Vault::check_file_duplicates(&self, source_paths: &[String]) -> Result<Vec<IncomingDuplicateCheckItem>, VaultError>`:
    - Backfills missing hashes if needed (`SELECT EXISTS(SELECT 1 FROM assets WHERE relative_path IS NOT NULL AND content_sha256 IS NULL)`).
    - Pre-filters by `size_bytes` against existing file-backed Assets so non-matching files skip hashing.
    - Computes SHA-256 only for size-matched files and returns all matching existing Assets (ordered by `updated_at DESC`).
  - `Vault::resolve_duplicate_reuse(...)`: atomic helper (or composed via existing vault operations) to link existing Asset to optional `lesson_id`, optionally merge `theme_ids` and `tag_names`, optionally move/add to `group_id` when explicitly requested, and optionally trash the redundant Inbox file (`relative_path`).
  - Enrich `InboxItem` (in `scan_inbox`) with `duplicate_matches: Vec<DuplicateAssetMatch>` using the same fast `size_bytes`-prefiltered check so `InboxQueue`, `InboxTriagePanel`, and `InboxBatchTriagePanel` immediately display duplicate badges and details with zero extra round-trips.
- **`VaultSession` protocol (`crates/cubby-core/src/session/`):**
  - Add query/mutation `checkFileDuplicates` and `reuseExistingAsset` (for atomic reuse + optional metadata merge + optional inbox trash) and regenerate `src/lib/bindings.ts` via `regenerate_typescript_bindings`.

---

## 4. Desktop UI (`src/`)

- **Direct Import (`AssetImport` store + `DuplicateImportModal.svelte`):**
  - Before invoking `importFileAssets`, call `checkFileDuplicates(sourcePaths)`.
  - If no matches, proceed directly with `importFileAssets` as before (zero friction).
  - If 1+ matches, open `DuplicateImportModal`:
    - Lists each conflicting file with where the existing Asset lives (Title, Asset Group, Themes, Tags, Lessons, `Already Made` badge).
    - Per-file action selector:
      - Normal match: **Reuse existing** (default) / **Import copy anyway** / **Skip** (when standalone with no Lesson/Group target, default is **Skip & reuse existing** with link to jump to existing Asset).
      - Asset Group conflict (`targetGroupId` set and existing Asset is in another group): **Keep in current group (Skip)** (default) / **Move to this group** / **Import copy anyway**.
    - Shows count of non-duplicate files in the same batch that will import normally.
    - Checkbox: *"Move skipped/reused original files to macOS Trash"* (off by default; on if `moveOriginals` was true).
    - Primary button executes new imports + reuse/link actions + optional trashing in one smooth pass.
- **Inbox Triage (`InboxQueue`, `InboxTriagePanel`, `InboxBatchTriagePanel`):**
  - Queue rows display a subtle **"Duplicate"** pill when `item.duplicateMatches.length > 0`.
  - Single-item triage panel shows an inline warning card listing the existing Asset's location (Themes, Tags, Asset Group, Lessons, `Already Made`), with clear actions:
    - **Use existing & trash Inbox file** (links to selected Lesson / adds to selected Group with group-conflict guard / merges selected Themes & Tags, then trashes Inbox copy)
    - **Open existing Asset** (jumps to it in Library)
    - **File as new copy anyway** (normal `fileInboxItems`)
  - Batch triage panel shows a warning banner when any selected Inbox items are duplicates, offering **Reuse existing & file N new** (trashing redundant Inbox files) or **File all as new copies**.
