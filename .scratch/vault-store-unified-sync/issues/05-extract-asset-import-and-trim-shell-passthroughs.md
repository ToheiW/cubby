# 05: Extract `AssetImport` Sub-Controller (`store.import`), Vault-Scoped Trash Toast & Shell Pass-Through Cleanup

**What to build:** Extract external file-import staging, pending Trash-originals confirmation, and move-notice feedback into a focused `AssetImport` Svelte 5 rune module composed onto `VaultStore` as `store.import`, make the Trash-originals toast **Vault**-scoped across navigation/search/**Lesson** close/delete per ADR-0003, and drop the two pure drag-and-drop `DesktopShellAdapter` pass-throughs (`subscribeFileDrop`, `isCommandKeyPressed`) from `VaultStore` so `App` wires them directly from the shell.

**Blocked by:** 02: Unified `syncSnapshot()`, Single `resetForVaultSwitch()` & Concurrency Guards in `VaultStore`

**Status:** resolved

- [x] A dedicated `AssetImport` rune module owns all external file-import reactive state (`isImporting`, `pendingTrashOriginals`, `moveNotice`, `isTrashingOriginals`) and public actions (`pickAndImport`, `importFiles`, `trashPendingOriginals`, `dismissTrashToast`, `dismissMoveNotice`).
- [x] `AssetImport` reads standalone import defaults (active **Theme** and active **Asset** filter **Tag** names) from core `VaultStore` via a narrow callback, delegates post-import reconciliation to `syncSnapshot()`, routes failures to core `errorMessage`, and exposes `reset()` called exclusively by `resetForVaultSwitch()`.
- [x] Per ADR-0003, `pendingTrashOriginals` stays **Vault**-scoped and is no longer cleared by `closeLesson`, `selectNav`, `setActiveTab`, `setSearchQuery`, `searchAllLessons`, `searchAllAssets`, or `deleteLesson`; it clears only on **Vault** switch, explicit dismiss, trashing originals, or a subsequent import, leaving core navigation completely decoupled from `store.import`.
- [x] `VaultStore` exposes `readonly import: AssetImport`, removes all flat duplicate import properties and methods (`isImportingAssets`, `pendingTrashOriginals`, `importMoveNotice`, `isTrashingOriginals`, `pickAndImportFileAssets`, `importFileAssets`, `trashPendingOriginals`, `dismissTrashOriginalsToast`, `dismissImportMoveNotice`), and removes the two pure shell pass-throughs (`subscribeFileDrop`, `isCommandKeyPressed`) while keeping `resolveAssetUrl`, `openAssetInDefaultApp`, and `revealAssetInFinder`.
- [x] `App` resolves its `DesktopShellAdapter` once (defaulting to the Tauri adapter when omitted), passes `shell.onFileDrop` and `shell.isCommandKeyPressed` directly to `AppShell`, and wires import props directly to `vaultStore.import.*` without altering `AppShell`'s prop interface (reserved for Candidate 03).
- [x] `VaultStore` tests are migrated to `store.import.*` and add explicit coverage verifying `store.import.pendingTrashOriginals` survives navigation, tab switches, search, and **Lesson** close/delete while clearing on **Vault** switch, explicit dismiss, trashing, and subsequent imports; an `App` UI test verifies the Trash toast stays visible across navigation.
- [x] Full `cargo test`, frontend typecheck, and all frontend tests (`App` + `VaultStore` + bridge) pass with zero regressions.

## Comments

- Resolved on integration branch `feat/vault-store-unified-sync` (merge commit `17dc79c`; code review refinements in `d7d3848`).
