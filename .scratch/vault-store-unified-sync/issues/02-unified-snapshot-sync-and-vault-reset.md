# 02: Unified `syncSnapshot()`, Single `resetForVaultSwitch()` & Concurrency Guards in `VaultStore`

**What to build:** Replace all ad-hoc client-side cache patching, multi-call refresh cascades, full `listLessons(all)` count scans, client-side count arithmetic, and duplicated startup/switch reset blocks inside `VaultStore` with one `syncSnapshot()` reconciliation path and one `resetForVaultSwitch()` lifecycle hook backed by `GetVaultSnapshot` (ADR-0005), fixing every missed **Bundle** and **Asset** Inspector invalidation while keeping the existing public `VaultStore` surface green prior to sub-controller extraction.

**Blocked by:** 01: Rust `GetVaultSnapshot` Query, Single-Pass Reconciliation & Specta Bindings

**Status:** resolved

- [x] All ad-hoc refresh and cache-patching helpers (`loadVaultData`, `refreshThemes`, `refreshLessons`, `refreshAssets`, `refreshScopedAssetTags`, `syncAssetInState`, `syncBundleItemSummary`, manual `activeVault` count increments/decrements, unfiltered `listLessons(all)` count scans, and manual `lessons.map(...)` patches) are deleted from `VaultStore`.
- [x] Every DB-mutating operation (all mutations except pure OS/export side effects `trashOriginalFiles` and `exportBundleZip`) and every view/filter transition (`initialize`, `activateVault`, `selectNav`, `setActiveTab`, `setSearchQuery`, `clearSearch`, `searchAllLessons`, `searchAllAssets`, `selectTagFilter`, `clearTagFilter`, `setAssetFilterTagIds`, `toggleAssetFilterTag`, `setAssetFilterKind`, `toggleAssetUnusedOnly`, `setAssetUnusedOnly`, `clearAssetFilters`) reconciles state through one `syncSnapshot()` method.
- [x] `reorderThemes` and `reorderProps` preserve instant optimistic local ordering before awaiting `vault.mutate(...)`, roll back cleanly on failure, and confirm canonical state via `syncSnapshot()` on success.
- [x] `syncSnapshot()` updates `activeVault`, `themes`, `tags`, `scopedAssetTags`, `lessons`, `assets`, normalized effective filters (`navSelection`, `activeTagId`, `assetFilterTagIds`), `activeLesson`, `inspectedAsset` + `inspectedAssetLessons`, and `bundleItems` + `bundleEstimate` atomically, while routing mutation and sync failures to each operation's existing error channel (`errorMessage`, `lessonSaveError`, `assetSaveError`, `bundleExportError`).
- [x] Concurrency and non-clobbering invariants are enforced: a monotonic `vaultGeneration` discards in-flight replies from a prior **Vault**, a monotonic `syncSeq` resolves overlapping snapshots latest-wins, and per-slice revision guards prevent an in-flight snapshot from clobbering concurrent `openLesson`, `closeLesson`, `inspectAsset`, `closeAssetInspector`, or local **Bundle** toggle/remove/reorder/clear actions.
- [x] Both `initialize()` (before startup and on non-opened/error outcomes) and `activateVault()` invoke one shared `resetForVaultSwitch()` hook that resets all **Vault** state consistently, bumps `vaultGeneration`, and invokes an optional `onVaultReset` dependency on `createVaultStore` (defaulting to clearing the PDF preview cache).
- [x] Real-Rust `VaultStore` tests (backed by `StdioVaultClient` and `withVaultFaults` per ADR-0004) verify all newly fixed behaviors:
  - `setLessonThemes`, `attachTagToLesson`, `detachTagFromLesson`, and `deleteTheme` keep queued **Bundle** items in sync.
  - `deleteAsset` updates non-active **Bundle** **Lesson** covers and auto-closes the **Asset** Inspector while issuing 1 `getVaultSnapshot` instead of a 10-call cascade (verified via a `vault.query` spy).
  - `createNewLesson`, `createLessonFromSelectedAssets`, and `deleteLesson` never issue `listLessons(all)` count scans while keeping exact `VaultInfo.lessonCount`.
  - `deleteLesson`, `unlinkAssetFromLesson`, `linkAssetsToLesson`, and `bulkAddAssetMetadata` refresh `inspectedAsset` and `inspectedAssetLessons` even when the inspected **Asset** is excluded by active grid filters.
  - Deleting the active **Theme** normalizes `navSelection` to `all` and detaching the last **Tag** clears stale **Tag** filters in one snapshot.
  - In-flight snapshots from a previous **Vault** are discarded on **Vault** switch, overlapping snapshots resolve latest-wins, concurrent focused/local **Bundle** edits are never clobbered, `onVaultReset` fires on both `initialize()` and **Vault** switching, and `reorderThemes` / `reorderProps` roll back cleanly on injected faults.
- [x] Full `cargo test`, frontend typecheck, and all frontend tests (`App` + `VaultStore` + bridge) pass with zero regressions.

## Comments

- Resolved on integration branch `feat/vault-store-unified-sync` (merge commit `529573c`; code review refinements in `d7d3848`).
