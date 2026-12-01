# Architecture Review Candidates — `lesson_vault` (2026-11-30)

Visual report: `.scratch/architecture-review/2026-11-30-report.html`

Scoped by recent git churn hot spots across `src/` and `src-tauri/src/`.

---

## 01. Narrow & verify the Vault IPC seam *(Top Recommendation)*

- **Strength**: `Strong`
- **Dependency category**: `ports & adapters`, `mock`
- **Status**: Specced & ticketed → `.scratch/vault-ipc-seam-refactor/spec.md` (`issues/01..07`), ADR-0004 recorded
- **Files**: `src/lib/adapter/vaultAdapter.ts`, `src/lib/adapter/tauriVaultAdapter.ts`, `src/lib/adapter/inMemoryVaultAdapter.ts`, `src-tauri/src/tauri_cmd/*.rs`, `src-tauri/src/lib.rs`
- **Problem**: `VaultAdapter` conflates 41 **Vault** RPCs with 8 desktop-shell calls across an untested 633-line `tauriVaultAdapter` and a 1,741-line `InMemoryVaultAdapter` that drifted to pre-ADR-0003 rules (`resolveUniqueFilename`, `trashedLessonIds`, missing 18 MIME extensions).
- **Solution**: Split desktop-shell operations into a stateless `DesktopShellAdapter` (`mock`), emit `camelCase` JSON via `tauri-specta` v2 from Rust (deleting all 11 `Raw*` DTOs and 9 mappers), share a Tauri-free `VaultSession`, and replace `InMemoryVaultAdapter` permanently with a real Rust `vault_test_bridge` stdio adapter (`local-substitutable`).
- **Wins**:
  - Delete 11 `Raw` DTOs, 9 mappers
  - Two real seams replace one conflated
  - Kill pre-ADR-0003 fake adapter drift
  - Tests cover wire contract directly

---

## 02. Deepen `VaultStore` with unified mutation sync

- **Strength**: `Strong`
- **Dependency category**: `ports & adapters`, `in-process`
- **Status**: Specced & ticketed → `.scratch/vault-store-unified-sync/spec.md` (`issues/01..05`), ADR-0005 recorded
- **Files**: `src/lib/store/vaultStore.svelte.ts`, `src/lib/store/vaultStore.test.ts`
- **Problem**: `VaultStore` exposes 128 public symbols (44 reactive fields + 84 methods) while manually patching 10 overlapping caches across ~25 mutation methods, causing 10-call refresh cascades (`deleteAsset`), full `listLessons(all)` scans solely for counts, duplicated 20-field reset blocks (`initialize` / `activateVault`), and missed **Bundle** or **Tag** invalidations.
- **Solution**: Consolidate post-mutation state reconciliation into one sync path (optionally paired with a coarse **Vault** snapshot `VaultQuery` variant now that Candidate 01 makes adding queries trivial) and split orthogonal **Bundle** queue, **Asset** Inspector, and **Asset** import state into deep focused modules with one Vault-switch reset hook.
- **Wins**:
  - Locality: sync invariants live once
  - Delete 10-call `deleteAsset` refresh cascade
  - Shrink interface into focused modules
  - One reset path on **Vault** switch

---

## 03. Collapse the 116-prop UI pass-through chain

- **Strength**: `Strong`
- **Dependency category**: `in-process`
- **Status**: Resolved → `.scratch/ui-context-and-shell-split/spec.md`
- **Files**: `src/App.svelte`, `src/lib/components/AppShell.svelte`, `src/lib/components/LessonDetail.svelte`, `src/lib/components/LessonAssetsZone.svelte`, `src/lib/components/AssetInspectorDrawer.svelte`
- **Problem**: `App` forwards 116 props through `AppShell` (1,454 LOC), `LessonDetail` (34 props), and `LessonAssetsZone` (20 props) even though 41/41 tests mount `<App>` directly and middle modules only forward callbacks untouched.
- **Solution**: Provide **Vault** state via Svelte context at `<App>`, shrink child interfaces to local parameters only, and break `AppShell` into focused layout modules (`VaultSidebar`, `VaultTopBar`, `LessonsCanvas`, `AssetsCanvas`, `ImportFeedbackToasts`).
- **Wins**:
  - Delete ~400 lines of prop forwarding
  - One root seam matches test surface
  - Split 1,454-line `AppShell` along seams
  - Leverage: new actions skip 4 modules

---

## 04. Merge `Database` and `Vault` into one deep Rust module

- **Strength**: `Strong`
- **Dependency category**: `local-substitutable`, `mock`
- **Status**: Resolved → `.scratch/vault-db-merge/spec.md` (`issues/01..06`)
- **Files**: `src-tauri/src/vault/mod.rs`, `src-tauri/src/vault/lessons.rs`, `src-tauri/src/vault/assets.rs`, `src-tauri/src/db/*.rs`
- **Problem**: `Database` sits behind a hypothetical one-adapter seam used only by `Vault`, forcing 33/48 shallow forwarding methods on `Vault`, leaking `Asset` disk-hydration (`is_missing` / live `size_bytes`) across 21 call sites, and splitting 71 overlapping tests across both seams.
- **Solution**: Collapse `Database` into one deep `Vault` module organized into domain submodules (`themes`, `lessons`, `tags`, `props`, `assets`, `bundle`, `migrations`, `config`, `trash`) per `AGENTS.md`, centralizing SQLite access and disk hydration behind one test surface while preserving the `TrashAdapter` seam.
- **Wins**:
  - Delete hypothetical one-adapter `Database` seam
  - Locality: single **Asset** disk-hydration path
  - Replace 71 overlapping tests at `Vault`
  - Preserve domain submodules per `AGENTS.md`

---

## 05. Consolidate duplicated UI interaction mechanics

- **Strength**: `Worth exploring`
- **Dependency category**: `in-process`
- **Status**: Specced → `.scratch/ui-interaction-consolidation/spec.md`
- **Files**: `src/lib/components/LessonDetail.svelte`, `src/lib/components/AssetInspectorDrawer.svelte`, `src/lib/components/LessonTagPicker.svelte`, `src/lib/components/NewTextAssetModal.svelte`, `src/lib/components/BulkAssetMetaModal.svelte`, `src/lib/components/LinkExistingAssetModal.svelte`
- **Problem**: Title autosave (×2), **Theme** pickers (×3), **Tag** pickers (×3, plus active duplicate `#lesson-tag-suggestions` DOM ID bug when `LessonDetail` and `AssetInspectorDrawer` are both open), drag-reorder loops (×3), and scoped **Asset** filter queries with race guards (×2) are copy-pasted across UI modules.
- **Solution**: Extract deep, single-source UI modules (`ThemePicker`, `TagPicker` with unique instance IDs, `AutosaveTitle`, `AssetQuery`, `DragReorder`) and rename `LessonNotesEditor`'s `lessonId` prop to `documentId`.
- **Wins**:
  - Locality: fix metadata bugs once
  - Fix duplicate **Tag** listbox DOM ID
  - Delete 3 copy-pasted drag-reorder loops
  - One **Asset** query module, two views

---

## 06. Centralize root desktop-shell capabilities

- **Strength**: `Speculative`
- **Dependency category**: `mock`
- **Status**: Open
- **Files**: `src/lib/components/FileDropOverlay.svelte`, `src/lib/components/AddFilesSplitButton.svelte`, `src/lib/pdf/pdfRenderer.ts`, `src/lib/components/AssetThumbnail.svelte`, `src/lib/components/AssetInspectorDrawer.svelte`
- **Problem**: `FileDropOverlay` mounts twice (`AppShell` + `LessonAssetsZone`) with duplicated 80ms Command-key polling, while `PdfRenderer` hides behind a mutable module-global singleton requiring manual `resetPdfRenderer()` test teardown.
- **Solution**: Mount one root `FileDropOverlay` routed by active view (**Lesson** vs **Assets** tab) and inject `PdfRenderer` alongside `DesktopShellAdapter` at `<App>`.
- **Wins**:
  - Single `FileDropOverlay` seam at app root
  - Inject `PdfRenderer` like other adapters
  - Delete global singleton test teardown
