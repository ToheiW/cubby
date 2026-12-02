# Converge Vault Selection Reads onto GetVaultSnapshot — Specification

Status: ready-for-agent

## Problem Statement

Teachers working in Lesson Asset & Prep Vault expect opening a **Lesson**, inspecting an **Asset** in the **Asset** Inspector drawer, and adding or removing **Lessons** in the weekly **Bundle** drawer to always reflect the current state of their **Vault** on disk without stale flags or race conditions.

Although mutations and filter transitions already reconcile through the coarse Rust `GetVaultSnapshot` query (ADR-0005), three local selection workflows still bypass `GetVaultSnapshot` and issue legacy point queries (`GetLesson`, `ListAssetLessons`, and `EstimateBundleSize`):

- **Stale missing-file status in the Asset Inspector**: Opening an **Asset** in the **Asset** Inspector copies the cached grid **Asset** object and only queries its linked **Lessons**. If the **Asset**'s underlying file was moved or deleted in Finder after the grid last loaded, the Inspector falsely displays the **Asset** as present (`isMissing: false`) with outdated byte metadata until an unrelated mutation triggers a snapshot refresh.
- **Inconsistent missing-Lesson handling when opening a Lesson**: Deleting or losing a **Lesson** resolves gracefully to `null` during snapshot refreshes, whereas opening a missing **Lesson** via the legacy `GetLesson` point query raises a top-level error banner while leaving the **Lessons** grid unrefreshed.
- **Six extra concurrency counters and dual-query race glue**: Because `openLesson`, **Asset** inspection, and **Bundle** membership updates run parallel point queries alongside `GetVaultSnapshot`, `VaultStore`, `AssetInspector`, and `BundleQueue` must maintain five extra version and request-ID counters (`activeLessonVersion`, `AssetInspector._version`, `inspectRequestId`, `BundleQueue._version`, and `estimateRequestId`), custom snapshot conflict-merging branches, and an unused public `refreshEstimate()` method solely to keep in-flight snapshots and point queries from clobbering one another.

## Solution

Finish `GetVaultSnapshot` convergence across the existing four-module frontend store (`VaultStore`, `BundleQueue`, `AssetInspector`, and `AssetImport`) without altering UI call sites, Svelte context hooks, view-scope utilities, or the Rust wire contract:

- Route `openLesson`, `AssetInspector.open`, and non-empty `BundleQueue` membership changes (`toggleLesson`, `removeLesson`) through `VaultStore`'s unified `syncSnapshot()` path, eliminating all production store calls to `GetLesson`, `EstimateBundleSize`, and Inspector `ListAssetLessons`.
- Preserve instant tactile UI feedback by staging optimistic state on `AssetInspector.open` (`asset` preview + loading indicator) and `BundleQueue` membership edits (`items` list + estimating indicator) before `syncSnapshot()` hydrates live disk `isMissing` / `sizeBytes`, linked **Lessons**, refreshed **Bundle** summaries, and `BundleSizeEstimate` in one Rust pass.
- Handle empty **Bundle** transitions (`clear` or removing the final queued **Lesson**), `closeLesson`, `AssetInspector.close`, and `BundleQueue.reorder` synchronously with zero IPC round-trips while protecting them against in-flight snapshots via target-state checks rather than version counters.
- Delete the five obsolete per-slice version and request counters plus `BundleQueue.refreshEstimate()`, leaving `vaultGeneration` and `syncSeq` (alongside `AssetImport`'s **Vault**-switch generation guard) as the single concurrency model.

## User Stories

### Teacher Experience & Live Vault Accuracy

1. As a teacher opening the **Asset** Inspector for a file-backed **Asset** whose file was moved or deleted in Finder after the grid loaded, I want the Inspector to immediately check disk state via `GetVaultSnapshot` and display the missing-file warning, so that I never try to preview or rely on a file that is no longer in my **Vault**.
2. As a teacher opening the **Asset** Inspector for a file-backed **Asset** whose file size changed externally on disk, I want the Inspector and visible **Asset** list to reflect the updated byte size on open, so that file metadata and **Bundle** size estimates stay accurate.
3. As a teacher clicking an **Asset** to inspect it, I want the **Asset** Inspector drawer to slide open immediately showing the **Asset**'s current title and a loading state for linked **Lessons** while the snapshot resolves, so that opening the drawer feels instant.
4. As a teacher opening the **Asset** Inspector for an **Asset** that was just deleted, I want the Inspector drawer to close cleanly as soon as the snapshot confirms the **Asset** no longer exists, so that I am never stranded inside a broken Inspector drawer.
5. As a teacher clicking a **Lesson** in the grid or jumping to a **Lesson** from the **Asset** Inspector, I want opening that **Lesson** to load its full **Props**, linked **Assets**, **Themes**, and **Tags** while refreshing the surrounding **Vault** snapshot in the same round-trip, so that the **Lesson** editor and sidebar counts are always consistent.
6. As a teacher attempting to open a **Lesson** that no longer exists in the **Vault**, I want the app to stay cleanly on the refreshed **Lessons** grid with `activeLesson` set to `null` and without a top-level error banner, so that stale cards disappear gracefully per ADR-0005.
7. As a teacher toggling a **Lesson** into or out of my weekly **Bundle** (or removing an item in the **Bundle** drawer while other items remain), I want the **Bundle** badge and queued list to update immediately and the WeChat size estimate to refresh through `GetVaultSnapshot`, so that queueing **Lessons** feels responsive and accurate.
8. As a teacher clearing my weekly **Bundle** or removing the last **Lesson** from the **Bundle**, I want the queue and WeChat size estimate to reset to zero immediately without waiting on a backend query, so that emptying a **Bundle** is instantaneous.
9. As a teacher dragging queued **Lessons** in the **Bundle** drawer to reorder them—even while a background snapshot is in flight—I want my custom **Lesson** order preserved while still receiving updated **Lesson** summaries and WeChat size estimates when the snapshot completes, so that drag-reordering never snaps back or loses size accuracy.
10. As a teacher closing an open **Lesson**, closing the **Asset** Inspector, or clearing my **Bundle** while an earlier snapshot query is still in flight, I want those closed or cleared views to remain closed and empty when the older snapshot finishes, so that dismissed panels never pop back open.

### Developer Architecture, Concurrency Locality & Error Routing

11. As a developer maintaining frontend state modules, I want the existing four-module store composition (`VaultStore`, `store.bundle`, `store.inspector`, `store.import`), Svelte context hooks, and pure view-scope utilities kept intact, so that UI modules require zero edits and recent context seams remain stable.
12. As a developer staging backend cleanups incrementally, I want Rust `VaultQuery` definitions and generated TypeScript bindings left untouched in this pass, so that test-harness `getLesson` helpers continue working and wire-protocol pruning happens cleanly in a dedicated Rust session refactor.
13. As a developer reasoning about async races in `VaultStore`, I want `activeLessonVersion`, `AssetInspector._version`, `AssetInspector.inspectRequestId`, `BundleQueue._version`, and `BundleQueue.estimateRequestId` deleted in favor of `vaultGeneration`, `syncSeq`, and current target-ID checks, so that concurrency invariants have locality in one place.
14. As a developer simplifying `BundleQueue`'s interface, I want the unused public `refreshEstimate()` method and `hasActiveVault` dependency callback removed from `BundleQueue`, so that `BundleQueue`'s interface exposes only real caller operations and delegates all snapshot reads to `VaultStore`.
15. As a developer eliminating unused IPC traffic from frontend store modules, I want zero calls to `getLesson` or `estimateBundleSize` anywhere in production store modules, and `listAssetLessons` called only by `VaultStore.listAssetLessons` for standalone delete-confirmation dialogs outside the Inspector.
16. As a developer preserving isolated error feedback, I want snapshot transport failures triggered by `AssetInspector.open` to route exclusively to `inspector.saveError` (leaving global `errorMessage` untouched), failures triggered by `BundleQueue.toggleLesson` or `removeLesson` to route exclusively to `bundle.exportError`, and transport failures triggered by `VaultStore.openLesson` to route to `errorMessage` while restoring `activeLessonId` consistency.
17. As a developer handling overlapping selection calls (such as clicking Lesson A and immediately clicking Lesson B, or rapidly toggling multiple **Lessons** in the **Bundle**), I want `syncSeq` latest-wins suppression to ensure superseded snapshots neither overwrite newer selections nor prematurely clear `isLoadingLessons` or `isEstimating` while the newer snapshot is still in flight.
18. As a developer switching **Vaults** while a selection snapshot is in flight, I want `vaultGeneration` and `resetForVaultSwitch()` to discard the stale **Vault**'s reply completely, so that entities from the previous **Vault** never leak into the newly opened **Vault**.

## Implementation Decisions

### Module Scope & Unchanged External Seams

- Modify only the frontend store modules (`VaultStore`, `BundleQueue`, and `AssetInspector`) and their tests; keep `AssetImport`, Svelte context reader hooks, UI presentation modules, view-scope formatting helpers, Rust backend modules, and generated TypeScript wire bindings unchanged.
- Keep `VaultStore.listAssetLessons(assetId)` intact for the standalone **Assets** canvas delete-confirmation dialog, which previews affected **Lessons** without opening the **Asset** Inspector.

### `VaultStore` Active Lesson Target & Unified `syncSnapshot()`

- Replace `activeLessonVersion` with a private synchronous `activeLessonId: string | null` field representing the currently desired open **Lesson** ID (initialized to `null`).
- Update `clearActiveLessonState()` and `resetForVaultSwitch()` to set `activeLessonId = null` alongside `activeLesson = null` and `lessonSaveError = null`.
- In `createNewLesson()` and `createLessonFromSelectedAssets()`, set both `activeLesson = created` and `activeLessonId = created.id` (when `vaultGeneration` still matches) before awaiting `syncSnapshot()`.
- In `syncSnapshot()`:
  - Capture `requestedActiveLessonId = this.activeLessonId`, `requestedInspectedAssetId = this.inspector.asset?.id ?? null`, and `requestedBundleIds = this.bundle.getSnapshotInputIds()`.
  - After `getVaultSnapshot` resolves and passes the `vaultGeneration` and `syncSeq` latest-wins guard, reconcile `activeLesson` by checking `this.activeLessonId === requestedActiveLessonId`: assign `this.activeLesson = snapshot.activeLesson`, and when `snapshot.activeLesson === null`, also clear `this.activeLessonId = null` (handling deleted **Lessons** cleanly).
  - Forward `(requestedInspectedAssetId, snapshot.inspectedAsset, snapshot.inspectedAssetLessons)` to `this.inspector.applySnapshot(...)` and `(requestedBundleIds, snapshot.bundleItems, snapshot.bundleEstimate)` to `this.bundle.applySnapshot(...)`.
- In `openLesson(id)`:
  - Clear `errorMessage` and `lessonSaveError`. If there is no `activeVault`, return `null`.
  - Capture `generation = this.vaultGeneration` and the previous `activeLesson` ID, set `this.activeLessonId = id`, and await `this.syncSnapshot()`.
  - If superseded by a **Vault** switch (`generation !== this.vaultGeneration`) or by a newer `openLesson` / `closeLesson` (`this.activeLesson?.id !== id`), return `null`; otherwise return `this.activeLesson` (which is `null` without setting `errorMessage` when the **Lesson** no longer exists in SQLite).
  - If `syncSnapshot()` throws (which only happens when this call's snapshot is still the latest non-superseded snapshot in the current **Vault**), restore `this.activeLessonId = this.activeLesson?.id ?? null` if `this.activeLessonId === id`, set `this.errorMessage = formatError(err)`, and return `null`.

### `AssetInspector` Snapshot Convergence

- Remove `_version`, the `version` getter, and `inspectRequestId` from `AssetInspector`.
- In `open(asset)`:
  - Clear `saveError = null`, stage `this.asset = asset`, `this.lessons = []`, and `this.isLoadingLessons = true` synchronously, and await `this.deps.syncSnapshot()`.
  - Do not clear `isLoadingLessons` in a `finally` block (so a superseded `open` call never clears the loading indicator of a newer in-flight snapshot). Instead, `applySnapshot` clears `isLoadingLessons = false` on success, and `catch (err)` sets `this.lessons = []`, `this.isLoadingLessons = false`, and `this.saveError = formatError(err)` when `this.asset?.id === asset.id`.
- Simplify `applySnapshot(requestedAssetId, asset, lessons)`:
  - Guard with `(this.asset?.id ?? null) === requestedAssetId` so closing the Inspector or switching to a different **Asset** while a snapshot was in flight is never clobbered.
  - When `asset` is non-null, assign `this.asset = asset`, `this.lessons = lessons`, and `this.isLoadingLessons = false` (hydrating fresh disk `isMissing` and `sizeBytes` alongside `lessons`).
  - When `asset` is `null` and `requestedAssetId !== null`, call `this.reset()` to auto-close the drawer for a deleted **Asset**.

### `BundleQueue` Snapshot Convergence

- Remove `refreshEstimate()`, `_version`, the `version` getter, `estimateRequestId`, and the `hasActiveVault` dependency callback from `BundleQueue`; inject `{ vault, syncSnapshot, getVaultGeneration }` via `BundleQueueDeps` (wiring `syncSnapshot: () => this.syncSnapshot()` in `VaultStore`'s constructor).
- Keep `BundleQueue`'s `vault` dependency solely for `exportBundleZip` inside `exportZip()`.
- In `toggleLesson(lesson)` and `removeLesson(lessonId)`:
  - Clear `exportError = null` and `lastExport = null` (`removeLesson` returns early if `lessonId` is absent from `items`).
  - Update `this.items` synchronously for immediate UI feedback.
  - When `this.items.length === 0`, synchronously set `this.estimate = emptyBundleEstimate()` and `this.isEstimating = false` and return without calling `syncSnapshot()`.
  - Otherwise, set `this.isEstimating = true` and await `this.deps.syncSnapshot()` inside `try / catch`. On `catch (err)`, if `generation === this.deps.getVaultGeneration()` and `this.items.length > 0`, set `this.exportError = formatError(err)` and `this.isEstimating = false` (avoiding a `finally` block so superseded calls do not clear `isEstimating` while a newer snapshot is still in flight).
- Keep `reorder(orderedIds)` and `clear()` synchronous with zero IPC calls (`clear()` resets `items = []`, `estimate = emptyBundleEstimate()`, `isEstimating = false`, `lastExport = null`, `exportError = null`).
- Simplify `applySnapshot(requestedIds, items, estimate)`:
  - If `this.items.length === 0`, ensure `this.estimate = emptyBundleEstimate()` and `this.isEstimating = false`, and return (preserving a synchronous `clear()` or final-item removal executed during an in-flight snapshot).
  - Build a lookup map from `items` by ID and a set of `deletedRequestedIds` (`requestedIds` absent from `items`). Filter `this.items` to drop `deletedRequestedIds` and map remaining entries to their refreshed `LessonSummary` from the lookup map, preserving current user ordering across concurrent `reorder()` calls.
  - If the reconciled `this.items` is empty, set `this.estimate = emptyBundleEstimate()` and `this.isEstimating = false`; otherwise set `this.estimate = estimate` and `this.isEstimating = false`.

## Testing Decisions

### What Makes a Good Test

Tests must assert observable state, persisted **Vault** coherence, error-channel routing, and wire-level query discipline through existing high-level interfaces rather than inspecting private fields or internal counter names. Per ADR-0004, every test runs against the real Rust `vault_test_bridge` (`VaultSession`, SQLite, `TempDir`, and `FakeTrashAdapter`), mocking only OS-only `DesktopShellAdapter` interactions and using fault/gate wrappers on `VaultClient` strictly to simulate transport errors or controlled in-flight timing. Do not add standalone unit tests that instantiate `BundleQueue` or `AssetInspector` in isolation.

### Seams & Modules Covered

All verification stays on the **two existing highest frontend seams** with **zero new seams**:

1. **Composed `VaultStore` Seam** (primary seam, exercising `VaultStore`, `store.inspector`, and `store.bundle` together via `createVaultStore`):
   - **Prior art**: Existing 39-test real-Rust `VaultStore` integration suite.
   - Keep existing workflow, reset, optimistic drag-reorder, Trash-toast scoping, and concurrent non-clobbering tests passing.
   - Replace the obsolete `listAssetLessons`-versus-snapshot dual-query race test with focused `GetVaultSnapshot` selection tests verifying:
     - `openLesson`, `store.inspector.open`, `store.bundle.toggleLesson`, and `store.bundle.removeLesson` issue `getVaultSnapshot` exclusively—making zero `getLesson`, `listAssetLessons`, or `estimateBundleSize` calls—while emptying or clearing the **Bundle** issues zero queries.
     - `store.inspector.open(asset)` stages `inspector.asset` and `isLoadingLessons === true` immediately, refreshes stale `isMissing` (`false → true`) when the underlying file was unlinked on disk after initial load, populates linked **Lessons**, and auto-closes when the **Asset** was deleted externally.
     - `openLesson` on an unknown or externally deleted **Lesson** ID resolves to `null`, keeps `activeLesson === null`, refreshes `store.lessons`, and leaves `errorMessage === null`.
     - Snapshot transport faults on `store.inspector.open`, `store.bundle.toggleLesson`, and `openLesson` route to `inspector.saveError`, `bundle.exportError`, and `store.errorMessage` respectively without cross-polluting other error channels, and overlapping rapid `store.bundle.toggleLesson` or `store.inspector.open` calls keep `isEstimating` / `isLoadingLessons` true until the latest snapshot settles.
2. **Full `<App>` UI Seam** (end-to-end regression seam via `renderApp`):
   - **Prior art**: Existing 37-test Svelte Testing Library `<App>` integration suite backed by the real Rust bridge.
   - Keep all 37 existing end-to-end UI tests passing unchanged, and add a targeted UI regression test verifying that unlinking a file **Asset** on disk after `<App>` renders and then clicking that **Asset** to open the **Asset** Inspector drawer immediately surfaces the missing-file warning inside the drawer.

## Out of Scope

- Merging `BundleQueue`, `AssetInspector`, `AssetImport`, or pure view-scope formatting helpers back into a single flat `VaultStore` class.
- Pruning `GetLesson`, `EstimateBundleSize`, `ListThemes`, or `ListTags` from Rust `VaultQuery` or regenerating TypeScript bindings (deferred to the Rust `VaultSession` deepening pass).
- Moving `GetVaultSnapshot` execution from `VaultSession` into `Vault` or wrapping it in a SQLite read transaction (deferred to the Rust `VaultSession` deepening pass).
- Pulling **Bundle** Finder reveal out of `tauri_cmd` or injecting `PdfRenderer` at `<App>` (Candidate 3).
- Centralizing global webview file-drop and `⌘` Copy-vs-Move listeners in `AppShell` (Candidate 5) or refactoring `LinkExistingAssetModal`'s picker queries (Candidate 6).
- Pruning older workflow tests from the `VaultStore` integration suite beyond replacing the obsolete dual-query race test.

## Further Notes

- **ADR alignment**: Completes **ADR-0005** on the frontend by ensuring every read transition—initial load, filter/tab/search changes, mutations, and entity/queue selections—reconciles through `GetVaultSnapshot`, while honoring **ADR-0004**'s real-Rust test bridge requirement. No new ADR or `GLOSSARY.md` changes are needed.
- **Unlocks Candidate 2**: Removing the last production callers of `GetLesson` and `EstimateBundleSize` on the frontend allows the subsequent Rust `VaultSession` pass to prune dead `VaultQuery` variants cleanly alongside test-harness updates.
