# Replace an Asset’s File

**Status:** `resolved`
**Platforms Touched:** Rust (`crates/cubby-core`, `crates/cubby-ffi`, `src-tauri` Desktop session protocol & Specta TS bindings), Desktop (`src/` Svelte 5), iOS (`ios/Sources/CubbyClient`, `ios/Sources/CubbyAppCore`, `ios/Sources/CubbyGemini`, `ios/Apps/CubbyAppUITests`)
**Schema Impact:** None — all required columns (`filename`, `relative_path`, `mime_type`, `kind`, `size_bytes`, `content_sha256`, `already_made`, `prep_steps_json`, `prep_no_prep_needed`) and `timetable_week_asset_prep` already exist and are replicated by `0009_peer_sync.sql` triggers.

---

## 1. Problem & Goal

Teachers regularly revise worksheets, flashcards, slides, or audio clips — including asking Gemini to remake lesson materials a week ahead after reviewing them. Today, saving a revised file always creates a brand-new **Asset**, forcing the teacher to relink **Lessons**, **Timetable** **Slots**, **Asset Groups**, **Themes**, **Tags**, notes, and **Print Profiles** manually (or accumulating duplicate files on existing **Lessons**).

Let teachers replace a file-backed **Asset**’s backing file in place under the same `asset_id` across Desktop, iPhone, and MCP while keeping **Save as new Asset** as the default for Gemini **Temporary Previews**, warning clearly when an **Asset** is shared across multiple **Lessons**, safely resetting stale prep progress, routing old files to Trash on Mac, and syncing the updated file cleanly across **Paired Devices**.

---

## 2. Settled Design Decisions

1. **Entry points & surfaces:**
   - **Desktop Asset Inspector (`AssetInspectorDrawer`)**: **Replace File…** action (copy-only from external file picker).
   - **Desktop Inbox Triage (`InboxTriagePanel`)**: option on a single **Inbox** item to replace an existing file-backed **Asset**’s file (moves the file out of **Inbox**, consuming the **Inbox** item).
   - **iPhone Gemini Temporary Previews (`TemporaryPreviewCardView` & `RecentMaterialsSheet`)**:
     - Keep **Attach to Lesson** / **Save to Vault** (new **Asset**) as the defaults.
     - Add **Update existing Asset…** in the `•••` overflow menu on both screens.
     - Always stay preview-first on iPhone (`ADR-0018`): Gemini never silently overwrites an existing **Asset** during a tool call. Native PDF / generated-file tool calls accept an optional `replace_asset_id` hint so the **Temporary Preview** card surfaces a subtle one-tap *"Replace `<Asset Title>`…"* chip/row when Gemini targeted an existing **Asset** (or when an earlier version of the preview was already saved).
     - Tapping **Update existing Asset…** without a pre-selected target opens a picker showing **Suggested & this Lesson’s file Assets** first, plus search across all file-backed **Assets** in the **Vault**.
     - Confirming updates the target **Asset**’s file and sets `version.savedAssetId = targetAsset.id`.
   - **iPhone Asset Detail (`AssetDetailView`)**: **Replace File** action via iOS Files / Photos picker (copy-only into the **Vault**).
   - **Desktop MCP (`lesson-vault-mcp`)**: add `replace_asset_file` accepting `source_path` (Desktop-only), `text_content`, or `base64_content`. Succeeds directly when affected **Lessons** ≤ 1; blocks and returns the affected **Lessons** list unless `confirm_shared_replacement: true` is passed when > 1 **Lesson** is affected.
2. **File type, text-only Assets, and metadata rules:**
   - Strictly for file-backed **Assets** (`kind != 'text'`); reject text-only **Assets** with a clear validation error.
   - Cross-format replacement is allowed (e.g., `.docx` / `.png` → `.pdf`, or any supported file type): re-detect `mime_type`, `kind`, `size_bytes`, and `content_sha256`, and update `filename` + `relative_path` to `assets/<asset_id>/<new_filename>`.
   - Preserve `id`, `title`, `notes_markdown`, `group_id`, `group_sort_order`, **Themes**, **Tags**, **Lesson**/**Timetable** links, `print_profile_id`, `print_overrides_json`, `prep_steps_json`, and `prep_no_prep_needed`.
3. **Affected Lessons & confirmation UX:**
   - **Affected Lessons** = deduplicated union of direct `lesson_assets` links and indirect `lesson_asset_groups` links via `asset.group_id`.
   - Interactive UI (Desktop & iPhone) always shows a compact confirmation dialog/sheet showing `old file → new file`:
     - Amber multi-**Lesson** warning listing affected **Lessons** whenever affected **Lessons** > 1 (or when replacing from a specific **Lesson**/**Planning Context** and another **Lesson** is also affected).
     - Quiet info note if the **Asset** belongs to an **Asset Group** or is scheduled on current/future **Timetable Weeks**.
     - Non-blocking heads-up note if the replacement file’s SHA-256 already matches a *different* **Asset** in the **Vault**.
     - Contextual prep-reset checkbox (checked by default) shown *only* when **Already Made** is set or current/future **Timetable Weeks** have completed **Prep Steps**.
4. **Effect on `Already Made` & `Prep Steps`:**
   - **Past Timetable Weeks** (`week_start_date < current_monday`): never modified.
   - **Current & future Timetable Weeks** (`week_start_date >= current_monday`): clear `completed_steps_json` to `[]` while preserving `extra_steps_json` and `removed_steps_json`.
   - **`already_made`:** clear to `false`.
   - Interactive UI defaults to resetting prep (opt-out checkbox when relevant); Desktop MCP defaults `reset_prep_progress: true` (opt-out with `false`) and returns what was cleared.
5. **Old file safety & duplicate edge cases:**
   - **Self-identical SHA-256** (`new_sha256 == current_asset.content_sha256`): treat as a no-op with a friendly result/message (do not reset prep state, trash files, or churn sync).
   - **Old file disposal:** on MacBook, route the replaced file to **macOS Trash** via `TrashAdapter` — including same-filename swaps (stage new file → trash old file → atomic rename staged file into place). On iPhone, route via `SoftDeleteTrashAdapter`.
   - **Other-Asset duplicate SHA-256:** surface non-blocking info list (`matchingOtherAssets`) in preflight/confirm, still allow replacement.
6. **Peer sync & renderer caches:**
   - Fix `apply_upsert_op` in `crates/cubby-core/src/vault/sync/apply.rs` to queue superseded `assets.relative_path` files for `media_cleanup.queue_asset_for_trash` when filename/extension changes.
   - On MacBook, when remote blob sync overwrites an existing **Asset** file at the same `relative_path`, move the existing file to **macOS Trash** (via `TrashAdapter`) before moving the staged blob into place so even rare concurrent offline replacements remain recoverable on Mac.
   - Keep existing HLC LWW for file metadata/blob and existing `notes_markdown` conflict merge (`ADR-0015`).
   - Bust Desktop PDF/image caches (`createCachedPdfRenderer` / `AssetInspectorDrawer` / card thumbnails) and verify iOS `ThumbnailCache` invalidation so updated files render immediately after local replacement or peer sync.

---

## 3. Architecture & Verification Plan

1. **Issue 01 (`01-rust-core-sync-mcp-ffi.md`):** Rust `Vault` preflight & replacement APIs, sync cleanup + Mac Trash on remote overwrite, Desktop session protocol & Specta TS bindings, Desktop MCP `replace_asset_file`, and `cubby-ffi` + `CubbyCore.xcframework` rebuild.
2. **Issue 02 (`02-desktop-ui.md`):** Desktop Svelte 5 `ReplaceAssetFileModal`, `AssetInspectorDrawer` replace flow, `InboxTriagePanel` replace-existing-Asset flow, PDF cache-busting, and Rust-backed Vitest suites + `npm run check`.
3. **Issue 03 (`03-ios-gemini-and-ui.md`):** iOS `CubbyClient` wrapper, Gemini `replace_asset_id` tool hint + `TemporaryPreviewCardView` / `RecentMaterialsSheet` update flow + target picker & confirm sheet, `AssetDetailView` replace-file flow, Swift Testing suites, and `CubbyAppUITests` on iOS Simulator.
