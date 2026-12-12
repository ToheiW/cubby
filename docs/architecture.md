# Lesson Asset & Prep Vault — Architecture & Module Guide

This document explains how **Lesson Asset & Prep Vault** currently works end to end: its module layout, how the Svelte 5 frontend and Rust/Tauri v2 backend fit together, how the Tauri IPC + `tauri-specta` contract works, and how each module operates internally.

---

## 1. High-Level Architecture

Lesson Asset & Prep Vault is a local-first desktop application built on **Tauri v2** (Rust backend) and **Svelte 5** (TypeScript + Tailwind CSS v4 frontend). All persistent state lives in a single self-contained **Vault** folder on disk (`vault.db` SQLite database + `assets/<asset_id>/<filename>` files), while the frontend holds reactive view state synchronized through a single coarse read model (`GetVaultSnapshot`).

```mermaid
flowchart TB
  subgraph Frontend["Frontend (Svelte 5 + TypeScript)"]
    UI["UI Components<br/>AppShell, Canvases, LessonDetail,<br/>AssetInspectorDrawer, BundleDrawer, Modals"]
    Ctx["Svelte Context<br/>appContext.ts &amp; shellModals.ts"]
    Store["VaultStore<br/>and feature stores"]
    Ports["Narrow Frontend Ports<br/>VaultClient (3 methods) &amp;<br/>DesktopShellAdapter (OS-only)"]
    Bindings["Generated Bindings<br/>src/lib/bindings.ts (tauri-specta)"]
  end

  subgraph Transport["IPC / Test Transport"]
    TauriIPC["Tauri IPC<br/>vault_execute + 3 OS commands"]
    TestBridge["Vitest NDJSON Stdio Bridge<br/>vault_test_bridge (--features test-bridge)"]
  end

  subgraph Backend["Rust Backend (src-tauri)"]
    TauriCmd["tauri_cmd/<br/>mod.rs, modifiers.rs, opener.rs"]
    Session["session/<br/>VaultSession + protocol.rs +<br/>snapshot.rs + lifecycle.rs + delegates"]
    Vault["vault/<br/>Vault (SQLite WAL + Migrations +<br/>Assets/Import + Bundle ZIP + TrashAdapter)"]
  end

  subgraph Disk["Local Filesystem & OS"]
    SQLite["&lt;vault&gt;/vault.db"]
    AssetFiles["&lt;vault&gt;/assets/&lt;asset_id&gt;/&lt;file&gt;"]
    Config["&lt;app_config_dir&gt;/config.json"]
    Downloads["&lt;download_dir&gt;/Week_Prep_YYYY-MM-DD.zip"]
    OS["OS Trash, Finder, Dialogs, CoreGraphics"]
  end

  UI --> Ctx --> Store --> Ports
  Ports --> Bindings --> TauriIPC --> TauriCmd --> Session
  Ports -. "Vitest tests" .-> TestBridge -.-> Session
  TauriCmd --> OS
  Session --> Vault
  Vault --> SQLite
  Vault --> AssetFiles
  Vault --> Config
  Vault --> Downloads
  Vault --> OS
```

### Core Architectural Principles
1. **Single self-contained Vault folder (ADR-0002 & ADR-0003)**: Every file-backed **Asset** is copied into `<vault>/assets/<asset_id>/<original_filename>` and indexed in `<vault>/vault.db`. **Assets** are first-class entities independent of **Lessons** (linked M:N via `lesson_assets`), so deleting a **Lesson** never deletes **Asset** files.
2. **Coarse Snapshot Sync (ADR-0005)**: Every read transition—startup, navigation/tab/filter/search changes, mutations, opening a **Lesson**, opening the **Asset** Inspector, and editing a non-empty **Bundle**—reconciles through one Rust `GetVaultSnapshot` query instead of ad-hoc client-side cache patching.
3. **Narrow Ports & Rust-Backed Frontend Tests (ADR-0004)**: All domain persistence crosses a single 3-method `VaultClient` (`session`, `query`, `mutate`) typed from Rust via `tauri-specta`. In production it calls Tauri's `vault_execute`; in Vitest it talks over NDJSON stdio to the real Rust `vault_test_bridge` binary. Only OS-only seams (`DesktopShellAdapter` and `TrashAdapter`) are mocked in tests.

---

## 2. Tauri IPC Layer & `tauri-specta`

### 2.1 Tauri Setup & Managed State (`src-tauri/src/lib.rs`)
`lesson_vault_lib::run()` wires the desktop app:
1. Builds the `tauri_specta::Builder<tauri::Wry>` via `tauri_cmd::specta_builder()`.
2. Registers `tauri-plugin-dialog` (native folder/file pickers) and `tauri-plugin-opener` (open in default app / reveal in Finder).
3. In `.setup(|app| ...)`, resolves `app_config_dir()` and `download_dir()`, constructs `VaultSession::new(config_dir, export_dir, Arc::new(SystemTrashAdapter))`, and registers it directly as Tauri managed state (`app.manage(...)`). There is no separate `AppState` wrapper—`VaultSession` itself holds `Mutex<Option<Vault>>`.
4. Attaches `specta_builder.invoke_handler()` to serve all Tauri IPC commands.

### 2.2 The 4 Registered Tauri Commands (`src-tauri/src/tauri_cmd/`)
Instead of registering 40+ individual Tauri commands, the backend exposes **4 commands** via `tauri_specta::collect_commands!`:

| Command | Module | Purpose |
| --- | --- | --- |
| `vault_execute` | `tauri_cmd/mod.rs` | Single domain gateway accepting `VaultRequest` and returning `Result<VaultReply, String>`. |
| `is_command_key_pressed` | `tauri_cmd/modifiers.rs` | Polls macOS `CoreGraphics` (`CGEventSourceFlagsState(1) & 0x0010_0000`) to detect live `⌘` key state for Copy-vs-Move UX without requiring Accessibility permissions. Returns `false` on non-macOS. |
| `open_asset_in_default_app` | `tauri_cmd/opener.rs` | Resolves an **Asset**'s canonical on-disk path via `VaultSession::resolve_asset_path` and opens it with `app.opener().open_path(...)`. |
| `reveal_asset_in_finder` | `tauri_cmd/opener.rs` | Resolves the **Asset**'s path and reveals it via `app.opener().reveal_item_in_dir(...)`. |

**Tauri-only side effects inside `vault_execute`**:
After `session.execute(request)` succeeds, `vault_execute` handles two OS/Tauri concerns that `VaultSession` deliberately does not know about:
1. **Dynamic Asset Protocol Scoping**: Whenever `Startup` (opened), `CreateVault`, or `OpenVault` activates a **Vault**, `vault_execute` calls `app.asset_protocol_scope().allow_directory(vault_root, true)`. Because `tauri.conf.json` configures `assetProtocol: { enable: true, scope: [] }`, the webview can only load local images/PDFs/audio via `convertFileSrc` from the currently active **Vault** folder.
2. **Bundle Export Reveal**: When `ExportBundleZip` succeeds, `vault_execute` calls `app.opener().reveal_item_in_dir(&result.zip_path)` so the teacher's exported ZIP immediately highlights in Finder.

### 2.3 How `tauri-specta` Generates the Wire Contract
All protocol structs and enums in `src-tauri/src/session/protocol.rs` derive `serde::{Serialize, Deserialize}` and `specta::Type` with `#[serde(rename_all = "camelCase")]`:
- **Top-level envelope**: `VaultRequest` and `VaultReply` use `#[serde(tag = "channel", content = "payload", rename_all = "camelCase")]` with three channels: `"session"`, `"query"`, and `"mutate"`.
- **Inner operations**: `VaultSessionCmd`, `VaultQuery`, `VaultMutation` (and their `*Reply` counterparts) use `#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]`.
- **Exporter configuration** (`tauri_cmd::typescript_exporter()`):
  - `Typescript::default().bigint(BigIntExportBehavior::Number).header("// @ts-nocheck")`
  - Exports all TypeScript types and the typed `commands` object into `src/lib/bindings.ts`.
- **Drift prevention (no runtime auto-write)**: Bindings are **not** regenerated on debug app startup. Instead, `src-tauri/src/tauri_cmd/mod.rs` defines two Rust tests:
  - `typescript_bindings_are_up_to_date` — runs in `cargo test` and fails if the checked-in `src/lib/bindings.ts` drifts from the Rust types.
  - `regenerate_typescript_bindings` (`#[ignore]`) — run explicitly via `cargo test --manifest-path src-tauri/Cargo.toml regenerate_typescript_bindings -- --ignored` to overwrite `src/lib/bindings.ts`.

### 2.4 Frontend Type-Safe Transport (`src/lib/adapter/`)
- **`vaultClient.ts`**: Defines the 3-method `VaultClient` interface:
  ```ts
  export interface VaultClient {
    session<C extends VaultSessionCmd>(cmd: C): Promise<VaultSessionData<C['op']>>;
    query<Q extends VaultQuery>(query: Q): Promise<VaultQueryData<Q['op']>>;
    mutate<M extends VaultMutation>(mutation: M): Promise<VaultMutationData<M['op']>>;
  }
  ```
  Conditional types (`Extract<VaultQueryReply, { op: Op }>['data']`) infer the exact return type from the `op` string literal at compile time. `createVaultClientFromTransport(transport)` wraps any `(VaultRequest) => Promise<VaultReply>` function and verifies at runtime (`assertExpectedReply`) that the returned `channel` and `op` match the request.
- **`tauriVaultClient.ts`**: Connects `createVaultClientFromTransport` to `commands.vaultExecute` from `$lib/bindings` and unwraps `specta`'s `{ status: 'ok', data } | { status: 'error', error }` discriminated union via `unwrapSpectaResult`, throwing a standard `Error` on failure.
- **`desktopShell.ts` & `tauriDesktopShell.ts`**: Encapsulate all stateless OS-only interactions behind `DesktopShellAdapter`:
  - `pickFolder` / `pickFiles` (`@tauri-apps/plugin-dialog`)
  - `onFileDrop` (`getCurrentWebview().onDragDropEvent`)
  - `isCommandKeyPressed` (`commands.isCommandKeyPressed`)
  - `convertFileSrc` / `resolveAssetUrl` (`@tauri-apps/api/core`)
  - `openAssetInDefaultApp` / `revealAssetInFinder` (`commands.*`)

---

## 3. Frontend Modules & Internals (`src/`)

### 3.1 Composition Root & Svelte Context
- **`src/App.svelte`**: Accepts optional `{ vault, shell }` props (defaulting to `createTauriVaultClient()` and `createTauriDesktopShellAdapter()`). Instantiates `VaultStore`, registers `{ store, shell, pdf, officeThumbnails }` in Svelte context via `setAppContext(...)`, and calls `vaultStore.initialize()` on mount. Renders:
  - loading screen while `status === 'loading'`,
  - `<VaultPicker />` when `status === 'picker'`, or
  - `{#key vaultStore.activeVault.path}<AppShell />{/key}` when `status === 'ready'` (keying on the **Vault** path forces a clean remount of all local UI/modal state on **Vault** switch).
- `src/lib/context/appContext.ts` exposes the parent through `useVaultStore()` and individual feature stores through their own hooks. Components can access the same reactive objects without passing the parent down the UI tree.
- **`src/lib/context/shellModals.ts`**: Context provided by `AppShell.svelte` (`setShellModals` / `useShellModals`) to open shell-owned modals (`ThemeModal` create/edit, `NewTextAssetModal`) from deeply nested components without prop drilling.

### 3.2 Frontend stores (`src/lib/store/`)

#### 1. `VaultStore` (`vaultStore.svelte.ts`)

The parent owns Vault activation and switching, navigation, filters, library collections, watchers and shared errors. It creates the feature stores once and supplies dependencies and callbacks for workflows that span them. For example, the parent queues Dock drops while the Vault picker is open. After activation it passes those paths to the Inbox for intake.

| Store | Svelte hook | Responsibility |
| --- | --- | --- |
| `store.inbox` | `useInboxStore()` | Intake, filters, selection by relative path, triage, file actions and warm Dock feedback |
| `store.lessonEditor` | `useLessonEditor()` | Requested and displayed Lesson, creation, deletion, edits, links, Props, save errors and retry |
| `store.assetSelection` | `useAssetSelection()` | Asset and Asset Group selection across filters, bulk actions and busy state |
| `store.sharing` | `useSharing()` | Clipboard and Share Sheet actions, copied-item feedback and toast timers |
| `store.inspector` | `useAssetInspector()` | Inspected Asset or Asset Group, linked Lessons and metadata edits |
| `store.bundle` | `useBundleQueue()` | Queued Lessons, size estimates and Bundle export |
| `store.import` | `useAssetImport()` | File import, progress and the prompt to trash verified originals |
| `store.timetable` | `useTimetableStore()` | Timetable Week, Schedule Template, Prep Checklist and weekly Bundle export |
| `store.calendar` | `useCalendarStore()` | Calendar Events, Todos and Calendar navigation |

**Snapshot coordination (ADR-0005)**

1. `syncSnapshot()` captures the Vault generation, request sequence, current filters, requested Lesson and Inspector targets, queued Bundle IDs and relevant Timetable Week.
2. It issues one `getVaultSnapshot` query. A Vault switch or a newer request invalidates both stale results and stale errors.
3. The parent reconciles normalized filters and library collections. It passes each relevant part of the snapshot to the Inbox, Lesson editor, Inspector, Bundle queue, Timetable and Calendar.
4. The editor checks the requested Lesson ID again before applying the returned Lesson. Closing the editor during a refresh leaves it closed. A missing Lesson closes the editor, while a transport failure restores the previous target and reports a shared error.

Inbox selection drops vanished paths. Asset selection survives filtering because a hidden item may still exist. When creating a Lesson from selection, the parent connects the editor's success callback to selection clearing before the single refresh. Sharing has no snapshot dependency.

Theme and Prop reordering apply optimistically and roll back on failure. Picker and deletion dialogs can still request narrow reads through `queryAssetPicker()`, `listAllLessons()`, `listAllAssetGroups()`, `listAssetLessons()` and `listAssetGroupLessons()`.

#### 2. `AssetInspector` (`assetInspector.svelte.ts`)
Owns the slide-over **Asset** Inspector drawer state (`asset`, `lessons`, `isLoadingLessons`, `saveError`, `isSaving`).
- **`open(asset)`**: Clears `saveError`, synchronously stages `this.asset = asset`, `this.lessons = []`, `this.isLoadingLessons = true` for instant drawer open, and awaits `deps.syncSnapshot()`. Deliberately omits a `finally` block so a superseded earlier `open` never clears `isLoadingLessons` while a newer snapshot is in flight. Transport errors route exclusively to `inspector.saveError`.
- **`applySnapshot(requestedAssetId, asset, lessons)`**: Guards on `(this.asset?.id ?? null) === requestedAssetId` so closing or switching **Assets** during an in-flight snapshot is never clobbered. When `asset` is non-null, hydrates live disk `isMissing`/`sizeBytes`, `lessons`, and clears `isLoadingLessons`. When `asset` is `null` for a non-null request, calls `reset()` to auto-close the drawer for an externally deleted **Asset**.
- **Metadata mutations** (`updateAsset`, `setThemes`, `attachTag`, `detachTag`): Run through `runAssetMutation`, syncing via `deps.syncSnapshot()` and routing errors to `saveError`.

#### 3. `BundleQueue` (`bundleQueue.svelte.ts`)
Owns the ephemeral weekly **Bundle** drawer (`items`, `drawerOpen`, `estimate`, `isEstimating`, `isExporting`, `lastExport`, `exportError`) and derived `lessonIds` and WeChat `sizeTier` (`green` < 100 MB, `amber` 100–200 MB, `red` > 200 MB).
- **`toggleLesson` & `removeLesson`**: Update `this.items` synchronously for immediate UI feedback. If `this.items.length === 0`, reset `estimate` to zero and `isEstimating = false` synchronously with zero IPC calls. Otherwise set `isEstimating = true` and await `deps.syncSnapshot()`, routing transport errors exclusively to `exportError`.
- **`reorder` & `clear`**: Purely synchronous with zero IPC calls.
- **`applySnapshot(requestedIds, items, estimate)`**: If `this.items.length === 0`, preserves the cleared state. Otherwise drops any `requestedIds` absent from `items` (deleted **Lessons**), maps remaining items to their refreshed `LessonSummary` while preserving user drag order across concurrent `reorder()` calls, and updates `estimate` and `isEstimating = false`.
- **`exportZip()`**: Calls `{ op: 'exportBundleZip', lessonIds }` directly on `deps.vault`, guarded by `getVaultGeneration()`.

#### 4. `AssetImport` (`assetImport.svelte.ts`)
Owns file import progress and post-import Trash UX (`isImporting`, `pendingTrashOriginals`, `moveNotice`, `isTrashingOriginals`) guarded by an internal **Vault**-switch `generation` counter.
- **`pickAndImport` / `importFiles`**: Inherits active Theme and Tag filters when importing standalone (`lessonId === null`), calls `importFileAssets` + `syncSnapshot()`, and either displays `moveNotice` (Move mode) or stages `pendingTrashOriginals` (Copy mode) so the teacher can optionally trash originals via `trashPendingOriginals()`.
- `pendingTrashOriginals` stays **Vault**-scoped across navigation, tab switches, search, and **Lesson** close/delete, clearing only on **Vault** switch (`reset()`), dismiss, trash, or a subsequent import.

### 3.3 UI Components, PDF Rendering & Utilities
- **Layout & Navigation**: `AppShell.svelte`, `VaultSidebar.svelte` (All / Unassigned / draggable **Themes**), `VaultTopBar.svelte` (Lessons | Assets tabs, search, grid/list toggle, **Bundle** drawer toggle).
- **Canvases**: `LessonsCanvas.svelte` (`LessonGrid` / `LessonList`) and `AssetsCanvas.svelte` (`AssetFilterBar`, `AssetSelectionBar`, `AssetGrid` / `AssetList`).
- **Editors & Drawers**:
  - `LessonDetail.svelte`: Inline `AutosaveTitle.svelte` (debounced with flush-on-unmount), `NotesEditor.svelte` (TipTap v3 WYSIWYG Markdown editor), `LessonPropsList.svelte` (draggable stateless **Props**), `LessonAssetsZone.svelte`, `ThemePicker.svelte`, `TagPicker.svelte`.
  - `AssetInspectorDrawer.svelte`: Image/PDF/audio/generic preview, live missing-file warning, cover selection, title/notes/Theme/Tag editing, linked **Lessons** jump list.
  - `BundleDrawer.svelte`: Draggable queued **Lessons**, WeChat size tier bar, ZIP export button and missing-file summary.
- **Modals & Toasts**: `ThemeModal`, `NewTextAssetModal`, `LinkExistingAssetModal`, `AddToLessonModal`, `BulkAssetMetaModal`, `DeleteThemeDialog`, `DeleteLessonDialog`, `DeleteAssetDialog`, `ImportFeedbackToasts`, `TrashOriginalsToast`, `FileDropOverlay`, `AddFilesSplitButton`.
- **PDF Rendering (`src/lib/pdf/pdfRenderer.ts`)**: Lazily imports `pdfjs-dist`, configures its web worker, and wraps it in `createCachedPdfRenderer` (deduplicating in-flight thumbnail renders and caching data URLs per `url::maxWidth`). `VaultStore` clears this cache on **Vault** switch via `onVaultReset`. Tests inject a stub via `setPdfRenderer` / `resetPdfRenderer`.
- **Utilities (`src/lib/utils/`)**: `dragReorder.svelte.ts` (pointer drag-reorder helper), `vaultScope.ts` (pure scope/header formatting), `assetDisplay.ts`, `format.ts`.

---

## 4. Rust Backend Modules & Internals (`src-tauri/src/`)

### 4.1 Session Layer (`src-tauri/src/session/`)
`VaultSession` is the runtime-agnostic facade shared identically by Tauri (`vault_execute`) and the Vitest bridge (`vault_test_bridge`):
```rust
pub struct VaultSession {
    vault: Mutex<Option<Vault>>,
    config_store: VaultConfigStore,
    export_dir: PathBuf,
    trash: Arc<dyn TrashAdapter>,
    export_date_override: Option<String>,
}
```
- **`mod.rs`**: Routes `VaultRequest::{Session, Query, Mutate}` to domain submodules (`lifecycle.rs`, `snapshot.rs`, `themes.rs`, `lessons.rs`, `tags.rs`, `props.rs`, `assets.rs`, `bundle.rs`) and exposes `with_vault` / `with_vault_mut` lock helpers plus `resolve_asset_path`.
- **`lifecycle.rs`**:
  - `Startup`: Reads `last_vault_path` from `VaultConfigStore` (`<config_dir>/config.json`). Returns `None` if unset, `Opened { vault }` on success, `Missing { missing_path }` on `VaultError::VaultNotFound`, or `Error { path, message }` on corrupt/invalid **Vaults**.
  - `CreateVault` / `OpenVault`: Opens/creates a `Vault`, injects `Arc::clone(&self.trash)`, persists `last_vault_path`, and swaps the active `Vault` inside `self.vault`.
- **`snapshot.rs` (`get_vault_snapshot`)**: Executes under a single `with_vault` lock:
  1. Loads `vault_info`, `themes`, and `tags`.
  2. **Self-heals stale filters**: falls back deleted `NavSelection::Theme` to `All`, clears deleted `active_tag_id`, and strips/deduplicates deleted IDs from `asset_filter_tag_ids`.
  3. Queries `scoped_asset_tags`, filtered `lessons`, and filtered `assets` (hydrating live disk `is_missing` / `size_bytes`).
  4. Resolves `active_lesson` (`NotFound` → `None`), `(inspected_asset, inspected_asset_lessons)` (`NotFound` → `(None, [])`), and `bundle_lesson_ids` (deduplicated, skipping `NotFound`, producing `bundle_items` + `bundle_estimate`).

### 4.2 Core Vault Engine (`src-tauri/src/vault/`)

#### On-Disk Layout & SQLite Setup (`mod.rs`, `config.rs`, `migrations.rs`)
```text
<vault_root>/
├── vault.db                         # SQLite database (WAL mode, foreign_keys = ON)
└── assets/
    └── <asset_uuid>/
        └── <original_filename>      # File-backed Assets only (text Assets have no disk file)
```
- Opening a **Vault** enables `PRAGMA foreign_keys = ON` and `PRAGMA journal_mode = WAL`, runs embedded SQL migrations tracked in `schema_migrations`, and executes `migrate_legacy_asset_paths()` (idempotently relocating v1 `assets/<lesson_id>/<file>` paths to `assets/<asset_id>/<file>`).

#### SQLite Schema (`migrations/0001_initial.sql`, `0002_reusable_assets.sql`)
- `themes (id, name, icon, color, sort_order, created_at, updated_at)`
- `lessons (id, title, aims_markdown, cover_asset_id REFERENCES assets(id) ON DELETE SET NULL, created_at, updated_at)`
- `lesson_themes (lesson_id, theme_id)` — M:N, `ON DELETE CASCADE`
- `tags (id, name UNIQUE COLLATE NOCASE, created_at)`
- `lesson_tags (lesson_id, tag_id)` — M:N, `ON DELETE CASCADE`
- `props (id, lesson_id REFERENCES lessons(id) ON DELETE CASCADE, label, sort_order, created_at)` — stateless classroom requirements
- `assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)` — `CHECK` constraints enforce `kind IN ('image','pdf','audio','text','other')` and require `filename`/`relative_path` to be `NULL` for `'text'` and non-`NULL` for file-backed kinds.
- `lesson_assets (lesson_id, asset_id, sort_order, created_at)` — M:N, `ON DELETE CASCADE`
- `asset_themes (asset_id, theme_id)` & `asset_tags (asset_id, tag_id)` — M:N, `ON DELETE CASCADE`

#### Domain Internals
- **`themes.rs`**: CRUD + transactional `reorder_themes`, computing live `lesson_count` and `asset_count` subqueries.
- **`lessons.rs`**: CRUD, `create_lesson_from_assets` (inherits intersection of shared **Themes** when `theme_ids` is `None`, union of **Tags**, first visual **Asset** as cover), `set_lesson_themes`, `set_lesson_cover_asset` (validates linked + `Image | Pdf`), and `delete_lesson` (preserves **Assets** on disk, prunes orphan **Tags**). `list_lessons` searches title, aims, **Prop** labels, **Tag** names, and linked **Asset** title/filename/notes via escaped `LIKE`.
- **`tags.rs`**: Case-insensitive `upsert_tag_in_tx` and automatic `prune_orphan_tags` (removes **Tags** referenced by neither `lesson_tags` nor `asset_tags`).
- **`props.rs`**: Stateless **Prop** CRUD + transactional `reorder_props`.
- **`assets/mod.rs`**:
  - `hydrate_asset_row` joins `theme_ids`, `tags`, `lesson_ids`, and checks `fs::metadata(&full_path)` on disk—setting `is_missing = true` if absent or syncing changed `size_bytes` back into SQLite.
  - `list_assets` supports `NavSelection`, multi-**Tag** AND filtering, `kind`, `unused_only`, and multi-field search.
  - `bulk_update_asset_metadata` validates all **Asset** and **Theme** IDs in a single transaction (atomic rollback on any invalid ID) and additively attaches **Tags**/**Themes**.
  - `delete_asset` moves the file to Trash via `TrashAdapter`, removes the empty `assets/<asset_id>` directory, deletes the DB row (cascading joins and `SET NULL` on `cover_asset_id`), and prunes orphan **Tags**.
- **`assets/import.rs`**:
  - Validates all source files upfront, copies each into `assets/<new_uuid>/<original_filename>`, verifies copied byte count against source size, detects `(mime_type, AssetKind)` from extension, and rolls back disk files if the DB insert fails.
  - In **Move** mode (`move_originals: true`), immediately trashes verified external originals via `TrashAdapter`.
  - In **Copy** mode (`move_originals: false`), records canonical external paths in `Vault.verified_import_originals` (`Mutex<HashSet<PathBuf>>`). Subsequent `trash_original_files` calls are security-gated: any path inside the **Vault** root or not in `verified_import_originals` is rejected with `VaultError::UnverifiedTrashPath`.
- **`trash.rs`**: Defines `TrashAdapter` with `SystemTrashAdapter` (`trash::delete` → OS Trash/Recycle Bin) and `FakeTrashAdapter` (in-test `std::fs` deletion + recorded `trashed_paths()` + fault injection).
- **`bundle.rs`**:
  - `estimate_bundle_size_for_lessons`: Sums nominal text/checklist overhead (`1024 B`/lesson + `512 B` checklist), text **Asset** overhead (`max(title + notes, 256 B)`), file **Asset** notes, and live file `size_bytes` while collecting `MissingAssetWarning`s without aborting.
  - `export_bundle_to_dir`: Writes `Week_Prep_<YYYY-MM-DD>.zip` (disambiguated `-2`, `-3`, …) with Deflate compression, Windows-safe path sanitization (forbidden chars stripped, reserved device names `CON`/`PRN`/`AUX`/`NUL`/`COM1`–`9`/`LPT1`–`9` prefixed with `_`), CRLF `.txt` line endings, and graceful skipping of missing files (reported in `missing_assets`):
    ```text
    Week_Prep_YYYY-MM-DD.zip
    ├── 00_Weekly_Prop_Checklist.txt
    ├── 01_<Sanitized_Lesson_Title>/
    │   ├── 00_Lesson_Notes.txt
    │   └── <file-backed Assets...>
    └── 02_<Sanitized_Lesson_Title>/
        └── ...
    ```

---

## 5. Testing Architecture (Real Rust Bridge)

Per **ADR-0004**, frontend tests never re-implement **Vault** or SQLite logic in TypeScript fakes:
1. **`src/test/globalSetup.ts`** ensures the Rust `vault_test_bridge` binary is built (`cargo build --manifest-path src-tauri/Cargo.toml --bin vault_test_bridge --features test-bridge`).
2. **`src-tauri/src/bin/vault_test_bridge.rs`** runs an NDJSON request/response loop over `stdin`/`stdout` backed by a real `VaultSession`, `FakeTrashAdapter`, and `tempfile::TempDir`. It accepts two frame kinds:
   - `"vault"` — executes any `VaultRequest` through `session.execute(...)` (identical wire protocol to Tauri).
   - `"harness"` — 6 test-control ops (`resetSession`, `trashedPaths`, `createSparseFile`, `unlinkVaultFile`, `setLastVaultPath`, `writeCorruptVault`).
3. **`src/test/stdioVaultClient.ts`** implements `VaultClient` over this persistent per-worker child process (`getSharedStdioVaultClient()`), allowing `< 1 ms` `TempDir` resets between tests.
4. **`src/test/testVaultHarness.ts`** provides `createTestVault(...)` (for `VaultStore` integration tests) and `renderApp(App, ...)` (for full Svelte Testing Library `<App>` tests), pairing the real Rust bridge with `withVaultFaults` (mutation fault injection) and `MockDesktopShellAdapter` (OS-only dialogs/drag-drop/opener mock).
