# 04: Extract `AssetInspector` Sub-Controller (`store.inspector`)

**What to build:** Extract **Asset** inspection state, linked **Lessons** lookup, inline save error/loading state, jump-to-**Lesson** navigation, and the four Inspector-exclusive **Asset** metadata edits into a focused `AssetInspector` Svelte 5 rune module composed onto `VaultStore` as `store.inspector`, removing the flat Inspector symbols from `VaultStore` while keeping `deleteAsset` and `createTextAsset` on core `VaultStore`.

**Blocked by:** 02: Unified `syncSnapshot()`, Single `resetForVaultSwitch()` & Concurrency Guards in `VaultStore`

**Status:** resolved

- [x] A dedicated `AssetInspector` rune module owns all Inspector reactive state (`asset`, `lessons`, `isLoadingLessons`, `saveError`, `isSaving`) and public actions (`open`, `close`, `jumpToLesson`, `updateAsset`, `setThemes`, `attachTag`, `detachTag`, `clearSaveError`), with all four metadata edits mutating via `VaultClient`, delegating post-mutation reconciliation to `VaultStore`'s `syncSnapshot()`, and routing errors to `saveError`.
- [x] `AssetInspector` exposes narrow coordinator hooks used by `VaultStore`: its local target revision `version` + current inspected **Asset** ID, `applySnapshot(requestedAssetId, requestedVersion, asset, lessons)` (updating live metadata & linked **Lessons** or auto-closing cleanly when deleted without clobbering concurrent `open()` / `close()`), and `reset()` invoked by `resetForVaultSwitch()`.
- [x] `jumpToLesson(lessonId)` closes the Inspector and delegates switching to the **Lessons** tab and opening the target **Lesson** via a narrow callback provided by `VaultStore`.
- [x] `deleteAsset` and `createTextAsset` remain on core `VaultStore` (since both are invoked outside `AssetInspectorDrawer`), with snapshot sync auto-closing `store.inspector` when the inspected **Asset** is deleted.
- [x] `VaultStore` exposes `readonly inspector: AssetInspector` and removes the flat duplicate Inspector properties and methods (`inspectedAsset`, `inspectedAssetLessons`, `isLoadingInspectedAssetLessons`, `assetSaveError`, `isSavingAsset`, `inspectAsset`, `closeAssetInspector`, `jumpToLessonFromInspector`, `updateAsset`, `setAssetThemes`, `attachTagToAsset`, `detachTagFromAsset`, `clearAssetSaveError`).
- [x] `App` wires `AppShell`'s Inspector props directly to `vaultStore.inspector.*` without altering `AppShell`'s prop interface (reserved for Candidate 03).
- [x] `VaultStore` tests are migrated to `store.inspector.*`, and all `App` UI tests, `VaultStore` tests, and typechecks pass against the real Rust `VaultSession` bridge with zero regressions (no separate mock-wired unit test harness for `AssetInspector`).

## Comments

- Resolved on integration branch `feat/vault-store-unified-sync` (merge commit `ba1af1e`; code review refinements in `d7d3848`).
