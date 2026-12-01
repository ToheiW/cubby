# 03: Extract `BundleQueue` Sub-Controller (`store.bundle`)

**What to build:** Extract ephemeral weekly **Bundle** queueing, WeChat size-tier computation, size estimation, drawer visibility, and `.zip` export into a focused `BundleQueue` Svelte 5 rune module composed onto `VaultStore` as `store.bundle`, removing the flat **Bundle** properties and methods from `VaultStore` and updating `App` and the `VaultStore` test suite directly.

**Blocked by:** 02: Unified `syncSnapshot()`, Single `resetForVaultSwitch()` & Concurrency Guards in `VaultStore`

**Status:** resolved

- [x] A dedicated `BundleQueue` rune module owns all weekly **Bundle** reactive state (`items`, derived `lessonIds`, `drawerOpen`, `estimate`, derived `sizeTier` for green / amber / red WeChat thresholds, `isEstimating`, `isExporting`, `lastExport`, `exportError`) and public actions (`toggleDrawer`, `setDrawerOpen`, `toggleLesson`, `removeLesson`, `reorder`, `clear`, `exportZip`, `dismissExportResult`, `clearExportError`, `refreshEstimate`).
- [x] `BundleQueue` exposes narrow coordinator hooks used by `VaultStore`: its local revision `version` + `getSnapshotInputIds()`, `applySnapshot(requestedVersion, items, estimate)` (applying refreshed summaries & estimate directly when unchanged during flight, or patching surviving summaries in place without clobbering concurrent local **Bundle** edits), and `reset()` invoked by `resetForVaultSwitch()`.
- [x] `VaultStore` exposes `readonly bundle: BundleQueue` and removes all flat duplicate `bundle*` properties and methods (`bundleItems`, `bundleLessonIds`, `bundleDrawerOpen`, `bundleEstimate`, `bundleSizeTier`, `isEstimatingBundle`, `isExportingBundle`, `lastBundleExport`, `bundleExportError`, `toggleBundleDrawer`, `setBundleDrawerOpen`, `refreshBundleEstimate`, `toggleLessonInBundle`, `removeLessonFromBundle`, `reorderBundle`, `clearBundle`, `exportBundleZip`, `dismissBundleExportResult`, `clearBundleExportError`).
- [x] `App` wires `AppShell`'s **Bundle** props directly to `vaultStore.bundle.*` without altering `AppShell`'s prop interface (reserved for Candidate 03).
- [x] `VaultStore` tests are migrated to `store.bundle.*`, and all `App` UI tests, `VaultStore` tests, and typechecks pass against the real Rust `VaultSession` bridge with zero regressions (no separate mock-wired unit test harness for `BundleQueue`).

## Comments

- Resolved on integration branch `feat/vault-store-unified-sync` (merge commit `d9b6afb`; code review refinements in `d7d3848`).
