# Architecture Review v2 Candidates — `lesson_vault` (2026-12-02)

Visual report: `.scratch/architecture-review-v2/2026-12-02-report.html`

Scoped by recent git churn hot spots across `src/` and `src-tauri/src/` following completion of the v1 architecture review refactors (`vault-ipc-seam-refactor`, `vault-store-unified-sync`, `ui-context-and-shell-split`, `vault-db-merge`, and `ui-interaction-consolidation`).

---

## 01. Converge Vault selection reads onto `GetVaultSnapshot` *(Top Recommendation)*

- **Strength**: `Strong`
- **Dependency category**: `local-substitutable`, `in-process`
- **Status**: Specced → `.scratch/vault-snapshot-selection-sync/spec.md`
- **Files**: `src/lib/store/vaultStore.svelte.ts`, `src/lib/store/bundleQueue.svelte.ts`, `src/lib/store/assetInspector.svelte.ts`, `src/lib/store/vaultStore.test.ts`, `src/App.test.ts`
- **Problem**: Although mutations and filter transitions already reconcile via `GetVaultSnapshot` (ADR-0005), three selection workflows (`openLesson`, `AssetInspector.open`, and `BundleQueue` membership edits) still issue pre-ADR-0005 point queries (`GetLesson`, `ListAssetLessons`, `EstimateBundleSize`), forcing five extra concurrency/version counters (`activeLessonVersion`, `AssetInspector._version`, `inspectRequestId`, `BundleQueue._version`, `estimateRequestId`), custom snapshot conflict-merge logic, an unused `refreshEstimate()` method, and a real bug where opening the **Asset** Inspector displays stale `isMissing: false` when a file vanished on disk.
- **Solution**: Keep the four-module store composition (`VaultStore`, `store.bundle`, `store.inspector`, `store.import`), Svelte context hooks, and `vaultScope.ts` intact, and route `openLesson`, `AssetInspector.open`, and non-empty `BundleQueue` membership edits through `syncSnapshot()`, deleting the five extra counters and `refreshEstimate()` while keeping `closeLesson`, `AssetInspector.close`, `BundleQueue.clear`, and `BundleQueue.reorder` synchronous.
- **Wins**:
  - Locality: delete five extra counters
  - Fresh **Asset** disk status on inspect
  - Graceful `null` on missing **Lesson**
  - Drop unused `refreshEstimate` method
  - Unlocks `VaultQuery` pruning in 02

---

## 02. Collapse `VaultSession` pass-throughs and move snapshot assembly into `Vault`

- **Strength**: `Strong`
- **Dependency category**: `local-substitutable`
- **Status**: Open
- **Files**: `src-tauri/src/session/mod.rs`, `src-tauri/src/session/protocol.rs`, `src-tauri/src/session/snapshot.rs`, `src-tauri/src/session/{themes,lessons,tags,props,assets}.rs`, `src-tauri/src/vault/mod.rs`
- **Problem**: `VaultSession` spreads thirty-four one-line pass-through functions across five submodules (`234` lines), retains unused `VaultQuery` variants (`ListThemes`, `ListTags`, plus `GetLesson` and `EstimateBundleSize` once Candidate 01 lands), builds `VaultSnapshot` outside `Vault` across nine non-transactional calls (leaking `estimate_bundle_size_for_lessons` as `pub(crate)`), and duplicates ~1,600 lines of `Vault` domain tests in `session/mod.rs`.
- **Solution**: Dispatch `Vault` operations directly inside `VaultSession`, prune unused `VaultQuery` variants, move `VaultSnapshot` assembly into `Vault` under one SQLite read transaction, and trim `session/mod.rs` tests to session lifecycle, `Vault` switching, and wire round-trips (refining the `session/` clause in `AGENTS.md`).
- **Wins**:
  - Interface shrinks on `VaultQuery`
  - Delete five shallow session modules
  - Locality: transactional snapshot inside `Vault`
  - Seal leaked **Bundle** helper inside `Vault`
  - Replace duplicate session domain tests

---

## 03. Pull leaked Finder reveal and PDF rendering behind `App` adapters

- **Strength**: `Strong`
- **Dependency category**: `mock`
- **Status**: Open
- **Files**: `src-tauri/src/tauri_cmd/mod.rs`, `src-tauri/src/tauri_cmd/opener.rs`, `src/lib/adapter/desktopShell.ts`, `src/lib/adapter/tauriDesktopShell.ts`, `src/lib/pdf/pdfRenderer.ts`, `src/App.svelte`, `src/test/testVaultHarness.ts`
- **Problem**: **Bundle** Finder reveal hides inside `tauri_cmd::vault_execute`—bypassing `vault_test_bridge` (0% test coverage) and failing completed `.zip` exports if Finder errors—while `PdfRenderer` leaks past `App` through a mutable global singleton requiring `beforeEach`/`afterEach` global mutation across all 37 `App.test.ts` tests and a bespoke `onVaultReset` callback on `VaultStore`.
- **Solution**: Route **Bundle** Finder reveal through `DesktopShellAdapter` after `.zip` persistence completes, and inject `PdfRenderer` at the `App` seam alongside `VaultClient` and `DesktopShellAdapter`.
- **Wins**:
  - Two adapters test **Bundle** Finder reveal
  - Finder errors stop failing exports
  - Delete global `PdfRenderer` test hooks
  - All mocks enter at `App` seam

---

## 04. Centralize SQLite batch hydration and cross-table invariants inside `Vault`

- **Strength**: `Worth exploring`
- **Dependency category**: `local-substitutable`
- **Status**: Open
- **Files**: `src-tauri/src/vault/assets/mod.rs`, `src-tauri/src/vault/lessons.rs`, `src-tauri/src/vault/tags.rs`, `src-tauri/src/vault/props.rs`
- **Problem**: Per-row SQLite hydration triggers N+1 queries with silent read-time `size_bytes` writes (`list_asset_lessons` even calls `get_lesson` in a loop only to discard **Props** and **Assets**), while **Lesson** cover fallback (`pick_cover_asset` vs `resolve_lesson_cover_asset`), orphan **Tag** pruning, **Theme** existence checks (`NotFound` vs raw `Sqlite` FK error), and 12 manual `lessons.updated_at` sites drift across four submodules.
- **Solution**: Batch-hydrate **Lesson** and **Asset** rows behind one internal cover rule, and centralize orphan **Tag** pruning, **Theme** existence checks, and timestamp updates inside shared internal `Vault` helpers without changing `Vault`'s external interface.
- **Wins**:
  - Locality: one **Lesson** cover rule
  - Eliminate N+1 SQLite row hydration
  - Consistent `NotFound` on unknown **Themes**
  - Existing `Vault` interface tests survive

---

## 05. Lift webview file-drop and `⌘` Copy-vs-Move routing to `AppShell`

- **Strength**: `Worth exploring`
- **Dependency category**: `mock`, `in-process`
- **Status**: Open
- **Files**: `src/lib/components/FileDropOverlay.svelte`, `src/lib/components/AddFilesSplitButton.svelte`, `src/lib/components/AssetsCanvas.svelte`, `src/lib/components/LessonAssetsZone.svelte`, `src/lib/components/AppShell.svelte`
- **Problem**: Child views (`AssetsCanvas` and `LessonAssetsZone`) subscribe directly to global webview file-drop events—allowing dropped files to import behind open modal dialogs—while `⌘` modifier state is tracked twice across 80ms IPC polling timers and global `window` listeners.
- **Solution**: Lift the single webview file-drop subscription and `⌘` modifier tracking into `AppShell` so active modal suppression and **Lesson**-versus-**Vault** drop routing live in one module.
- **Wins**:
  - Locality: one file-drop routing module
  - Modal dialogs block background drops
  - Unify Command-key Copy-vs-Move state
  - Test drop routing once at `App`

---

## 06. Collapse `LinkExistingAssetModal` dual-query loop into one picker query

- **Strength**: `Speculative`
- **Dependency category**: `local-substitutable`, `in-process`
- **Status**: Open
- **Files**: `src/lib/components/LinkExistingAssetModal.svelte`, `src/lib/components/AssetFilterBar.svelte`, `src/lib/store/vaultStore.svelte.ts`, `src-tauri/src/session/protocol.rs`
- **Problem**: `LinkExistingAssetModal` coordinates two separate `$effect` query loops (`onListScopedAssetTags` + `onListAssets`), two race counters, client-side stale **Tag** pruning, two store pass-throughs, and duplicated filter-pill markup to replicate normalization that Rust already performs for snapshots.
- **Solution**: Combine scoped **Tag** resolution, stale-filter pruning, and **Asset** listing into a single Rust picker query paired with the shared `AssetFilterBar` module.
- **Wins**:
  - Interface shrinks across modal seam
  - Delete dual effect race counters
  - Locality: tag pruning stays in Rust
  - Reuse shared **Asset** filter bar
