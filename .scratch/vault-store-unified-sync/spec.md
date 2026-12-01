# Deepen VaultStore with Unified Mutation Sync — Specification

Status: resolved

## Problem Statement

Teachers using Lesson Asset & Prep Vault depend on every view of their **Vault**—sidebar **Theme** counts, filtered **Lesson** and **Asset** grids, the active **Lesson** editor, the **Asset** Inspector drawer, and the weekly **Bundle** drawer—staying strictly consistent after every edit. Today, frontend state is managed by a single monolithic `VaultStore` exposing 128 public symbols while manually patching ~10 overlapping client-side caches across ~25 mutation methods. That ad-hoc reconciliation has produced concrete user-facing bugs and maintenance friction:

- **Missed cross-view invalidations**: Updating a **Lesson**'s **Themes** or **Tags** never refreshes queued items in the **Bundle**; deleting a **Theme** leaves stale **Theme** IDs on queued **Bundle** **Lessons**; deleting an **Asset** leaves stale cover thumbnails on non-active **Lessons** in the **Bundle**; and deleting a **Lesson**, unlinking an **Asset**, linking **Assets**, or running bulk metadata updates fails to refresh the open **Asset** Inspector when the inspected **Asset** is filtered out of the visible grid.
- **Redundant IPC cascades and full-table count scans**: Deleting a single **Asset** triggers up to 10 IPC calls (including 3 completely redundant queries), while creating or deleting a **Lesson** runs an unfiltered `listLessons(all)` scan solely to recompute `VaultInfo.lessonCount`, and other mutations rely on fragile client-side `+/- N` count arithmetic.
- **Inconsistent reset and pre-ADR-0003 navigation coupling**: Startup initialization and **Vault** switching duplicate ~20 lines of reset assignments with subtle omissions (forgetting to clear the PDF preview cache or reset navigation/tab/asset state on startup, and duplicating assignments). Meanwhile, a pre-ADR-0003 leftover clears the global "Move originals to Trash?" toast whenever the teacher switches **Themes**, tabs, or searches—causing standalone file-import prompts to vanish mid-workflow.
- **Bloated interface and race hazards**: Unrelated workflows (**Bundle** queueing/export, **Asset** Inspector, external file import/Trash staging, and pure desktop-shell pass-throughs) are flattened onto one class alongside five overlapping request-ID counters and no **Vault**-generation guard against in-flight requests crossing a **Vault** switch.

## Solution

Replace ad-hoc client-side cache patching with a single coarse read-model query—`GetVaultSnapshot`—on the Rust `VaultQuery` protocol (ADR-0005). In one SQLite lock and one IPC round-trip, Rust computes exact `VaultInfo` counts, normalizes stale **Theme** and **Tag** filter IDs, loads **Themes**, **Tags**, scoped **Asset** **Tags**, filtered **Lessons** and **Assets**, and refreshes the active **Lesson**, inspected **Asset** (with its linked **Lessons**, even when filtered out of the grid), and surviving **Bundle** items (in user order) with their WeChat size estimate. Every DB-mutating operation and view/filter transition on the frontend routes through one unified `syncSnapshot()` path—deleting 100% of manual cache patching while preserving instant optimistic drag-and-drop reorders for **Themes** and **Props**.

Decompose `VaultStore` into **four focused, deep Svelte 5 rune modules** composed under one root `VaultStore` entry point: core `VaultStore` (lifecycle, navigation/catalog/filters/bulk selection, active **Lesson** + **Props**, `createTextAsset`, `deleteAsset`, and snapshot/reset coordination), `store.bundle` (`BundleQueue`), `store.inspector` (`AssetInspector`), and `store.import` (`AssetImport`). Drop the flat duplicate symbols from `VaultStore`, remove two pure `DesktopShellAdapter` pass-throughs (`subscribeFileDrop`, `isCommandKeyPressed`) so `App` wires them directly from the shell, unify startup and **Vault** switching behind one `resetForVaultSwitch()` path with an injectable `onVaultReset` hook, and make the Trash-originals toast cleanly **Vault**-scoped per ADR-0003.

## User Stories

### Teacher Experience & Cross-View Coherence

1. As a teacher editing a **Lesson**'s **Themes** or **Tags** while that **Lesson** is queued in my weekly **Bundle**, I want the **Bundle** drawer to immediately reflect the updated **Themes** and **Tags**, so that my export queue never shows stale metadata.
2. As a teacher deleting a **Theme** while **Lessons** from that **Theme** are open, inspected, or queued in my **Bundle**, I want the deleted **Theme** removed cleanly from every open view and my navigation to fall back to **All** if I was viewing that **Theme**, so that no view ever displays a deleted **Theme**.
3. As a teacher deleting an **Asset** that serves as the cover thumbnail of a queued **Bundle** **Lesson** (even when that **Lesson** is not currently open), I want the **Bundle** item's thumbnail and size estimate to update immediately and any open **Asset** Inspector for that **Asset** to close cleanly, so that deleted **Assets** never linger as ghost covers or broken inspector drawers.
4. As a teacher inspecting an **Asset** in the **Asset** Inspector while my grid is filtered to another **Theme**, kind, or search query, I want deleting a linked **Lesson**, unlinking the **Asset**, linking the **Asset** to another **Lesson**, or applying bulk metadata updates to immediately refresh the Inspector's metadata and linked **Lessons** list, so that the Inspector is always accurate regardless of grid filters.
5. As a teacher renaming a **Lesson**, editing **Lesson** aims or **Props**, or editing an **Asset**'s title or notes while a search query is active, I want the filtered **Lesson** and **Asset** lists, active **Lesson**, Inspector, and **Bundle** size estimate to stay automatically synchronized with what is persisted in my **Vault**, so that edits never drift out of sync with search results or export estimates.
6. As a teacher detaching the last occurrence of a **Tag** while filtering by that **Tag** on either the **Lessons** or **Assets** tab, I want the orphaned **Tag** filter cleared automatically in one step so I am never stranded on an empty view filtered by a deleted **Tag**.
7. As a teacher dragging **Themes** in the sidebar or **Props** inside a **Lesson** to reorder them, I want the reordered list to respond immediately without snapping back, and to roll back cleanly with an inline error if saving fails, so that drag-and-drop feels tactile and trustworthy.
8. As a teacher importing files into my **Vault** (either standalone or into a **Lesson**) in default copy mode, I want the bottom-right "Move originals to Trash?" toast to stay available even if I switch **Themes**, change tabs, close a **Lesson**, or search before clicking it, so that I do not accidentally lose the option to clean up originals while organizing.
9. As a teacher switching to a different **Vault** folder in the same session, I want all previous **Vault** state—navigation, filters, search, selection, active **Lesson**, **Asset** Inspector, **Bundle** queue, import notices, and cached PDF previews—to reset atomically and ignore any in-flight responses from the previous **Vault**, so that data from two **Vaults** never mixes.
10. As a teacher viewing **Vault** counts (such as the empty-**Vault** onboarding state on the **Lessons** tab), I want `VaultInfo` counts (`themeCount`, `lessonCount`, `assetCount`) to always reflect exact SQLite truth after every create, import, or delete, so that counts never drift from client-side arithmetic.

### Coarse Rust Snapshot Query & Reconciliation (`VaultSession`)

11. As a developer adding unified sync across the IPC seam, I want a single additive `GetVaultSnapshot` variant on `VaultQuery` accepting the current view context (navigation selection, **Lesson** **Tag** filter, **Asset** filter **Tags**/kind/unused-only, search query, optional active **Lesson** ID, optional inspected **Asset** ID, and queued **Bundle** **Lesson** IDs), so that the frontend refreshes every projection in one SQLite lock and one IPC round-trip.
12. As a developer maintaining the Rust wire contract, I want `VaultSnapshotInput` and `VaultSnapshot` serialized as `camelCase` JSON and exported via `tauri-specta` v2 alongside existing bindings, so that TypeScript receives strict end-to-end typing with zero manual DTO mappers.
13. As a developer organizing the Rust backend per project conventions, I want the `GetVaultSnapshot` handler implemented in its own focused `snapshot` submodule under `VaultSession`, so that session dispatch stays clean and navigable.
14. As a developer querying a **Vault** snapshot after destructive mutations, I want Rust to fetch `VaultInfo`, **Themes**, and **Tags** first, normalize stale filter IDs (falling back a missing **Theme** to `all`, clearing a missing `activeTagId`, stripping missing IDs from `assetFilterTagIds`), query `scopedAssetTags`, `lessons`, and `assets` with those effective filters, and return the normalized effective filter state on `VaultSnapshot`, so that mutations never need pre-pruning or two-pass refreshes.
15. As a developer reconciling deleted entities in `GetVaultSnapshot`, I want missing `activeLessonId` or `inspectedAssetId` inputs to resolve gracefully to `null` (and empty `inspectedAssetLessons`) rather than returning a `NotFound` error, so that deleting the active **Lesson** or inspected **Asset** closes those views automatically through the normal snapshot path.
16. As a developer reconciling queued **Bundle** **Lessons** in `GetVaultSnapshot`, I want Rust to resolve surviving `bundleLessonIds` in their original user-chosen order while silently dropping deleted **Lesson** IDs, returning both refreshed `LessonSummary` items and their matching `BundleSizeEstimate` in the same pass, so that **Bundle** summaries and WeChat size tiers can never go stale or fail after a **Lesson** deletion.
17. As a developer resolving an inspected **Asset** in `GetVaultSnapshot`, I want Rust to hydrate the **Asset** directly via `Vault::get_asset` and load its linked **Lessons** via `list_asset_lessons`, so that the Inspector remains accurate even when the **Asset** is excluded by active grid filters.
18. As a developer supporting modal pickers, delete-confirmation usage lookups, direct **Lesson** opening, **Asset** inspection, and local **Bundle** toggling, I want all existing narrow `VaultQuery` variants (`ListThemes`, `ListTags`, `ListScopedAssetTags`, `ListLessons`, `GetLesson`, `ListAssets`, `ListAssetLessons`, `EstimateBundleSize`) preserved intact, so that lightweight non-mutating reads and contract tests remain fast and unbroken.

### Universal Frontend Sync & Concurrency Safety

19. As a developer maintaining frontend state, I want every DB-mutating operation (all mutations except pure OS/export side effects `TrashOriginalFiles` and `ExportBundleZip`) and every view/filter transition (startup load, **Vault** activation, nav selection, tab switch, search, **Tag** filter, **Asset** filters, search-all actions) to reconcile through one `syncSnapshot()` method, so that all manual cache patching (`syncAssetInState`, `syncBundleItemSummary`, manual array `.map(...)` updates) is deleted permanently.
20. As a developer eliminating IPC waste, I want `deleteAsset` to execute 1 mutation plus 1 `GetVaultSnapshot` query instead of a 10-call refresh cascade, and `createNewLesson`, `createLessonFromSelectedAssets`, and `deleteLesson` to receive exact `VaultInfo.lessonCount` from `GetVaultSnapshot` without ever issuing unfiltered `listLessons(all)` count scans.
21. As a developer supporting smooth drag-and-drop UX, I want `reorderThemes` and `reorderProps` to apply optimistic array ordering before awaiting the mutation, roll back cleanly on failure, and confirm canonical state through `syncSnapshot()` on success.
22. As a developer preventing stale async races, I want `VaultStore` to maintain a monotonic `vaultGeneration` incremented on every **Vault** reset and a monotonic `syncSeq` incremented on every `syncSnapshot()` call, so that replies from a previous **Vault** or an older overlapping snapshot are silently discarded.
23. As a developer preventing concurrent UI clobbering, I want `syncSnapshot()` to track per-slice revisions (or requested target IDs) for `activeLesson`, `store.inspector`, and `store.bundle`, so that if a teacher opens a **Lesson**, opens/closes the Inspector, or adds/removes/reorders a **Bundle** item while a snapshot is in flight, the returning snapshot never overwrites their newer local selection.
24. As a developer preserving granular error feedback, I want errors from mutations and their post-mutation sync to continue routing to each operation's existing error channel (`errorMessage` for global/lifecycle/theme/bulk/import/delete ops, `lessonSaveError` for **Lesson**/**Prop** edits, `store.inspector.saveError` for Inspector edits, and `store.bundle.exportError` for **Bundle** estimation/export).

### Four Deep Composed Store Modules & Seam Hygiene

25. As a developer consuming or maintaining frontend state, I want `VaultStore` decomposed into 4 cohesive Svelte 5 rune modules composed onto `VaultStore` (`VaultStore` core + `store.bundle` as `BundleQueue`, `store.inspector` as `AssetInspector`, `store.import` as `AssetImport`) with the flat duplicate symbols removed from `VaultStore`, so that top-level surface area shrinks dramatically while preserving one `createVaultStore` entry point for snapshot sync and reset coordination.
26. As a developer working on weekly **Bundle** features, I want `BundleQueue` (`store.bundle`) to own queued **Lessons** (`items`, `lessonIds`), `drawerOpen`, `estimate`, `sizeTier` (green / amber / red WeChat thresholds), `isEstimating`, `isExporting`, `lastExport`, `exportError`, and all **Bundle** actions (`toggleDrawer`, `setDrawerOpen`, `toggleLesson`, `removeLesson`, `reorder`, `clear`, `exportZip`, `dismissExportResult`, `clearExportError`), plus snapshot reconciliation and **Vault**-switch reset methods.
27. As a developer working on **Asset** inspection features, I want `AssetInspector` (`store.inspector`) to own `asset`, `lessons`, `isLoadingLessons`, `saveError`, `isSaving`, open/close/jump (`open`, `close`, `jumpToLesson`), `clearSaveError`, and the 4 Inspector-exclusive metadata edits (`updateAsset`, `setThemes`, `attachTag`, `detachTag`), while `deleteAsset` and `createTextAsset` remain on core `VaultStore` since they are triggered outside the Inspector as well.
28. As a developer working on external file import, I want `AssetImport` (`store.import`) to own `isImporting`, `pendingTrashOriginals`, `moveNotice`, `isTrashingOriginals`, and actions (`pickAndImport`, `importFiles`, `trashPendingOriginals`, `dismissTrashToast`, `dismissMoveNotice`), reading active standalone **Theme**/**Tag** context cleanly from core and resetting only on **Vault** switch, explicit dismiss, trashing, or a subsequent import.
29. As a developer maintaining clean seams between `VaultStore` and `DesktopShellAdapter`, I want the two zero-logic pass-throughs (`subscribeFileDrop`, `isCommandKeyPressed`) removed from `VaultStore` and wired directly from `shell` in `App`, while keeping `resolveAssetUrl`, `openAssetInDefaultApp`, and `revealAssetInFinder` on `VaultStore` since they bind `activeVault.path` or route errors to `errorMessage`.
30. As a developer preventing missed **Vault**-switch cleanup, I want startup initialization and **Vault** activation to share one unified `resetForVaultSwitch()` hook that resets core state, resets `store.bundle`, `store.inspector`, and `store.import`, bumps `vaultGeneration`, and invokes an optional injectable `onVaultReset` dependency (defaulting to clearing the PDF preview cache).
31. As a developer preparing for Candidate 03 (Svelte context) and Candidate 06 (root `PdfRenderer` / `FileDropOverlay` injection), I want `store.bundle`, `store.inspector`, `store.import`, and `onVaultReset` designed as clean standalone classes/hooks so future refactors can expose per-slice Svelte contexts and inject `PdfRenderer` without revisiting store internals.

## Implementation Decisions

### Rust `GetVaultSnapshot` Protocol & Submodule

- **Additive `VaultQuery` Variant**: Extend `VaultQuery` with `GetVaultSnapshot { input: VaultSnapshotInput }` and `VaultQueryReply` with `GetVaultSnapshot { data: VaultSnapshot }`. Keep all 8 existing narrow `VaultQuery` variants intact for modal pickers, delete-confirmation usage lookups, direct `openLesson` / `inspectAsset` reads, `BundleQueue` local toggle estimation, and existing bridge contract tests.
- **Snapshot Input Contract (`VaultSnapshotInput`)**:
  - `navSelection: NavSelection` (default `{ kind: 'all' }`)
  - `activeTagId?: string | null`
  - `assetFilterTagIds?: string[]`
  - `assetFilterKind?: AssetKind | null`
  - `assetUnusedOnly?: boolean`
  - `searchQuery?: string | null`
  - `activeLessonId?: string | null`
  - `inspectedAssetId?: string | null`
  - `bundleLessonIds?: string[]`
  All optional fields use `#[serde(default)]` and `#[specta(optional)]` so TypeScript callers can omit defaults cleanly.
- **Snapshot Output Contract (`VaultSnapshot`)**:
  - `vault: VaultInfo` (exact `path`, `name`, `themeCount`, `lessonCount`, `assetCount`)
  - `effectiveNavSelection: NavSelection`
  - `effectiveActiveTagId: string | null`
  - `effectiveAssetFilterTagIds: string[]`
  - `themes: Theme[]`
  - `tags: Tag[]`
  - `scopedAssetTags: Tag[]`
  - `lessons: LessonSummary[]`
  - `assets: Asset[]`
  - `activeLesson: LessonDetail | null`
  - `inspectedAsset: Asset | null`
  - `inspectedAssetLessons: LessonSummary[]`
  - `bundleItems: LessonSummary[]`
  - `bundleEstimate: BundleSizeEstimate`
- **Single-Pass Execution & Normalization (`VaultSession` `snapshot` submodule)**: Acquire the active `Vault` lock once and execute in deterministic order:
  1. Load `vault.info()`, `vault.list_themes()`, and `vault.list_tags()`.
  2. Normalize filters against the freshly loaded **Themes** and **Tags**: if `navSelection` targets a **Theme** ID absent from `themes`, fall back to `{ kind: 'all' }`; if `activeTagId` is absent from `tags`, clear to `None`; strip any IDs from `assetFilterTagIds` absent from `tags` (deduplicating while preserving order).
  3. Query `list_scoped_asset_tags`, `list_lessons`, and `list_assets` using the normalized effective filters.
  4. If `activeLessonId` is provided, fetch via `vault.get_lesson`: treat `NotFound` cleanly as `None`, propagating unexpected DB/IO errors.
  5. If `inspectedAssetId` is provided, fetch via `vault.get_asset`: if found, also fetch `vault.list_asset_lessons`; if `NotFound`, return `inspectedAsset = None` and empty `inspectedAssetLessons`.
  6. If `bundleLessonIds` is non-empty, deduplicate in input order, resolve surviving **Lesson** details (skipping any `NotFound` IDs), extract surviving `LessonSummary` items in original user order, and compute their `BundleSizeEstimate` in the same pass (or empty estimate if none survive).
- **Bindings Regeneration**: Re-export TypeScript bindings via `tauri-specta` and re-export `VaultSnapshotInput` and `VaultSnapshot` from the frontend types module as needed; verify via the existing Rust bindings-freshness test.

### Frontend Store Decomposition (4 Focused Deep Modules)

- **Root Composition on `VaultStore`**: Split frontend store state into 4 focused Svelte 5 rune modules composed on `VaultStore` (`store.bundle`, `store.inspector`, `store.import`) and remove the flat duplicate properties and methods from `VaultStore`. Update the only two callers in the codebase (`App` and the `VaultStore` test suite) directly—no backwards-compatible flat forwarding shims.
- **Core `VaultStore` Responsibilities**:
  - **Vault** lifecycle: `status`, `activeVault`, `missingVaultPath`, `errorMessage`, `isBusy`, `initialize()`, `createNewVault()`, `openExistingVault()`, `clearError()`.
  - Navigation, search, and catalog filters: `navSelection`, `activeTab`, `viewMode`, `searchQuery`, `themes`, `tags`, `scopedAssetTags`, `activeTagId`, `activeTheme`, `activeTag`, `lessons`, `assets`, `assetFilterTagIds`, `assetFilterKind`, `assetUnusedOnly`, `hasActiveAssetFilters`, `selectedAssetIds`, `isRunningBulkAction`, plus navigation/filter/selection/bulk actions (`selectNav`, `setActiveTab`, `setViewMode`, `setSearchQuery`, `clearSearch`, `searchAllLessons`, `searchAllAssets`, `selectTagFilter`, `clearTagFilter`, `setAssetFilterTagIds`, `toggleAssetFilterTag`, `setAssetFilterKind`, `toggleAssetUnusedOnly`, `setAssetUnusedOnly`, `clearAssetFilters`, `toggleAssetSelection`, `clearSelectedAssets`, `createLessonFromSelectedAssets`, `linkSelectedAssetsToLesson`, `bulkAddAssetMetadata`).
  - Domain CRUD & direct lookups: **Theme** CRUD (`createTheme`, `updateTheme`, `reorderThemes`, `deleteTheme`), **Lesson** + **Prop** CRUD (`activeLesson`, `lessonSaveError`, `isSavingLesson`, `clearLessonSaveError`, `createNewLesson`, `openLesson`, `closeLesson`, `updateLesson`, `setLessonThemes`, `setLessonCoverAsset`, `attachTagToLesson`, `detachTagFromLesson`, `deleteLesson`, `addProp`, `updateProp`, `reorderProps`, `deleteProp`, `linkAssetsToLesson`, `unlinkAssetFromLesson`), **Asset** creation/deletion (`createTextAsset`, `deleteAsset`), stateless picker/usage queries (`listAllLessons`, `listAssetsForPicker`, `listScopedAssetTagsForPicker`, `listAssetLessons`), and the 3 stateful/error-reporting shell helpers (`resolveAssetUrl`, `openAssetInDefaultApp`, `revealAssetInFinder`).
  - Sub-controller composition: `readonly bundle: BundleQueue`, `readonly inspector: AssetInspector`, `readonly import: AssetImport`.
- **`BundleQueue` (`store.bundle`)**:
  - Reactive state: `items`, `lessonIds` (derived), `drawerOpen`, `estimate`, `sizeTier` (derived WeChat green/amber/red threshold), `isEstimating`, `isExporting`, `lastExport`, `exportError`.
  - Public actions: `toggleDrawer()`, `setDrawerOpen(open)`, `toggleLesson(lesson)`, `removeLesson(lessonId)`, `reorder(orderedIds)`, `clear()`, `exportZip()`, `dismissExportResult()`, `clearExportError()`, `refreshEstimate()`.
  - Coordinator hooks: tracks a local mutation revision counter (`version`) incremented on `toggleLesson` / `removeLesson` / `reorder` / `clear` / `reset`, exposes `getSnapshotInputIds()` and `applySnapshot(requestedVersion, items, estimate)` (replacing `items` + `estimate` directly when unchanged during flight, or patching surviving summaries in place and letting the local estimate refresh win when locally modified during flight), and exposes `reset()`.
- **`AssetInspector` (`store.inspector`)**:
  - Reactive state: `asset`, `lessons`, `isLoadingLessons`, `saveError`, `isSaving`.
  - Public actions: `open(asset)`, `close()`, `jumpToLesson(lessonId)`, `updateAsset(input)`, `setThemes(assetId, themeIds)`, `attachTag(assetId, name)`, `detachTag(assetId, tagId)`, `clearSaveError()`.
  - Coordinator hooks: accepts narrow callbacks from `VaultStore` (`syncSnapshot`, `onJumpToLesson`), tracks `inspectRequestId` and a local target `version` so `applySnapshot(requestedAssetId, requestedVersion, asset, lessons)` updates or auto-closes cleanly without clobbering a newer `open()` / `close()`, and exposes `reset()`.
  - The 4 Inspector mutation methods mutate via `VaultClient`, then call `syncSnapshot()`, routing failures to `saveError` and toggling `isSaving`.
- **`AssetImport` (`store.import`)**:
  - Reactive state: `isImporting`, `pendingTrashOriginals`, `moveNotice`, `isTrashingOriginals`.
  - Public actions: `pickAndImport(options)`, `importFiles(options)`, `trashPendingOriginals()`, `dismissTrashToast()`, `dismissMoveNotice()`.
  - Coordinator hooks: reads active standalone **Theme**/**Tag** context (`getStandaloneImportDefaults()`) from core, triggers `syncSnapshot()` after `ImportFileAssets`, routes failures to core `errorMessage`, keeps `pendingTrashOriginals` **Vault**-scoped across navigation/search/**Lesson** close/delete (ADR-0003), and exposes `reset()` called exclusively on **Vault** reset.

### Unified Sync, Reset & Concurrency Mechanics

- **Single `syncSnapshot()` Coordinator**:
  - Guarded by `vaultGeneration` (captured before awaiting; mismatch discards response) and monotonic `syncSeq` (latest-wins; older response discarded).
  - Captures current view/filter inputs plus focused/queued revisions (`activeLessonVersion`, `inspector.version`, `bundle.version`) and target IDs (`activeLesson?.id`, `inspector.asset?.id`, `bundle.lessonIds`), issues one `vault.query({ op: 'getVaultSnapshot', input })`, and applies the response atomically across core, `bundle`, and `inspector`.
  - Updates `activeVault`, `themes`, `tags`, `scopedAssetTags`, `lessons`, `assets`, and effective normalized filters (`navSelection`, `activeTagId`, `assetFilterTagIds`) in one pass.
  - Deletes `loadVaultData`, `refreshThemes`, `refreshLessons`, `refreshAssets`, `refreshScopedAssetTags`, `syncAssetInState`, `syncBundleItemSummary`, all client-side `activeVault` count mutations, and all manual `lessons.map(...)` patches.
- **Universal Mutation & Navigation Sync**:
  - Every DB-mutating operation calls `syncSnapshot()` after its `vault.mutate(...)` succeeds (creating a **Lesson** sets `activeLesson = created` before/alongside syncing; deleting an **Asset** prunes `assetId` from `selectedAssetIds` before/after syncing while preserving cross-filter persistence for remaining selections).
  - `reorderThemes` and `reorderProps` apply optimistic local ordering before `vault.mutate(...)`, restore the previous order on error, and run `syncSnapshot()` on success.
  - Pure side-effect mutations (`trashOriginalFiles`, `exportBundleZip`) do not mutate **Vault** DB state and do not trigger `syncSnapshot()`.
  - View/filter transitions (`initialize`, `activateVault`, `selectNav`, `setActiveTab`, `setSearchQuery`, `clearSearch`, `searchAllLessons`, `searchAllAssets`, `selectTagFilter`, `clearTagFilter`, `setAssetFilterTagIds`, `toggleAssetFilterTag`, `setAssetFilterKind`, `toggleAssetUnusedOnly`, `setAssetUnusedOnly`, `clearAssetFilters`) all reconcile via `syncSnapshot()`.
- **Single `resetForVaultSwitch()` Hook & Shell Hygiene**:
  - Both `initialize()` (before startup and on non-opened/error outcomes) and `activateVault()` call one `resetForVaultSwitch()` method that increments `vaultGeneration`, bumps `syncSeq` and `activeLessonVersion`, resets every core field (including `navSelection`, `activeTab`, `activeTagId`, `assetFilter*`, `selectedAssetIds`, `searchQuery`, `themes`, `tags`, `scopedAssetTags`, `lessons`, `assets`, `activeLesson`, `lessonSaveError`, `isSavingLesson`, `isRunningBulkAction`), calls `bundle.reset()`, `inspector.reset()`, and `import.reset()`, and invokes `onVaultReset()`.
  - `createVaultStore` accepts optional `{ vault, shell, onVaultReset }` where `onVaultReset` defaults to clearing the PDF preview cache (`getPdfRenderer().clearCache()`).
  - Remove `subscribeFileDrop` and `isCommandKeyPressed` from `VaultStore`; resolve the effective `DesktopShellAdapter` once in `App` (defaulting to the Tauri adapter when no prop is injected) and pass `shell.onFileDrop` and `shell.isCommandKeyPressed` directly to `AppShell`.

## Testing Decisions

### What Makes a Good Test

Tests must verify observable behavior, cross-view state coherence, and persisted domain invariants across real seams rather than testing internal implementation details or mocking **Vault** domain state. Per ADR-0004, every frontend store and UI test runs against the real Rust `VaultSession`, SQLite, `TempDir`, and `FakeTrashAdapter` via `StdioVaultClient`, mocking only OS-only `DesktopShellAdapter` operations and using `withVaultFaults` solely for simulated disk/IPC fault injection. Do not create standalone mock-wired unit test suites for `BundleQueue`, `AssetInspector`, or `AssetImport` in isolation—their primary invariants are cross-slice snapshot synchronization and atomic **Vault**-switch reset, which are verified directly at the composed `VaultStore` seam.

### Seams & Modules Covered

All verification stays on the **three existing high-level seams** with zero new test seams introduced:

1. **Full-App UI Seam (`<App {vault, shell} />`)**:
   - **Prior art**: Existing full-app Svelte Testing Library integration suite (41 end-to-end tests rendered through `renderApp`).
   - Continues running end-to-end across real Rust persistence with zero structural rewrites, verifying that re-wiring `App` onto `store.bundle`, `store.inspector`, `store.import`, and direct `shell.onFileDrop` / `shell.isCommandKeyPressed` causes zero UI regressions, plus targeted UI checks for newly fixed coherence bugs (e.g., **Bundle** metadata sync and navigation-persistent Trash toast).

2. **Composed Store Seam (`createVaultStore({ vault, shell, onVaultReset })`)**:
   - **Prior art**: Existing real-Rust `VaultStore` integration suite (24 multi-step tests backed by `createTestVault` and `withVaultFaults`).
   - Migrate existing assertions to the narrowed `store.bundle`, `store.inspector`, and `store.import` surface and add explicit behavioral coverage for:
     - Previously missed invalidations: `setLessonThemes` / `attachTagToLesson` / `detachTagFromLesson` syncing `store.bundle.items`; `deleteTheme` cleaning `store.bundle.items`, `activeLesson`, and `store.inspector.asset`; `deleteAsset` refreshing non-active **Bundle** **Lesson** covers & closing `store.inspector`; `deleteLesson`, `unlinkAssetFromLesson`, `linkAssetsToLesson`, and `bulkAddAssetMetadata` refreshing `store.inspector.asset` and `store.inspector.lessons` even when the inspected **Asset** is excluded by active grid filters.
     - Stale filter normalization: deleting the active **Theme** falls back `navSelection` to `all`, and detaching the last **Tag** clears `activeTagId` / strips `assetFilterTagIds` in one snapshot.
     - IPC round-trip efficiency: spying on `vault.query` to verify `deleteAsset` issues 1 `getVaultSnapshot` instead of a 10-call cascade, and `createNewLesson` / `createLessonFromSelectedAssets` / `deleteLesson` never issue `listLessons(all)` count scans while keeping exact `VaultInfo` counts.
     - Concurrency & non-clobbering invariants: in-flight snapshot from a previous **Vault** discarded after **Vault** switch; out-of-order overlapping `syncSnapshot` resolved latest-wins; concurrent `openLesson`, `store.inspector.open`, and `store.bundle.toggleLesson` not clobbered by an in-flight snapshot.
     - Unified reset & Trash toast invariants: `onVaultReset` invoked on both `initialize()` and **Vault** switching; `store.import.pendingTrashOriginals` preserved across `closeLesson`, `selectNav`, `setSearchQuery`, `setActiveTab`, and `deleteLesson`, and cleared on **Vault** switch, explicit dismiss, trashing, or a subsequent import.
     - Optimistic drag-reorder & fault rollback: `reorderThemes` and `reorderProps` update immediately and roll back cleanly under `withVaultFaults`.

3. **Rust Session & Wire Contract Seam (`VaultSession::execute` & `tauri-specta` freshness check)**:
   - **Prior art**: Existing `VaultSession` Rust integration test suite and bindings-freshness test.
   - Verify `VaultQuery::GetVaultSnapshot` directly in Rust: single-pass stale **Theme**/**Tag** filter normalization, graceful `None` for missing `activeLessonId` / `inspectedAssetId`, silent dropping of deleted `bundleLessonIds` with preserved user ordering and accurate `BundleSizeEstimate`, hydrated filtered-out `inspectedAsset` + `inspectedAssetLessons`, exact `VaultInfo` counts, and checked-in TypeScript bindings freshness.

## Out of Scope

- **Collapsing `AppShell`'s 116-prop pass-through chain or introducing Svelte context**: `AppShell` and child component prop signatures remain unchanged here and are addressed separately in Candidate 03.
- **Merging Rust `Database` and `Vault`**: Rust storage module structure stays untouched beyond adding the `GetVaultSnapshot` query handler in `VaultSession` (Candidate 04).
- **Consolidating duplicated UI pickers, drag-reorder loops, or autosave logic**: UI component refactors stay separate (Candidate 05).
- **Centralizing root `FileDropOverlay` or removing the global `PdfRenderer` singleton**: Only an injectable `onVaultReset` hook is added to `createVaultStore` (defaulting to clearing the existing PDF renderer cache) so Candidate 06 can plug in cleanly later.
- **Embedding `VaultSnapshot` inside `VaultMutationReply`**: Explicitly rejected in ADR-0005 to avoid coupling mutation contracts to UI view filters.
- **In-memory TypeScript fake adapters or isolated mock-wired unit tests for store sub-controllers**: Prohibited by ADR-0004.

## Further Notes

- **ADR-0005** records the decision to reconcile frontend state via the coarse `GetVaultSnapshot` Rust query rather than client-side cache patching.
- Composing `store.bundle`, `store.inspector`, and `store.import` as standalone rune classes directly prepares for Candidate 03, where `App` can provide narrow per-slice Svelte context helpers (such as `useBundleQueue`, `useAssetInspector`, `useAssetImport`, and `useVaultStore`) without touching store internals again.
- `GLOSSARY.md` requires no changes: all concepts stay strictly within the 7 canonical domain terms (**Vault**, **Theme**, **Tag**, **Lesson**, **Prop**, **Asset**, **Bundle**).

## Comments

- All 5 tickets and two-axis code review fixes implemented and verified on integration branch `feat/vault-store-unified-sync` (through `d7d3848`).
