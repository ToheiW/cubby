# Architecture Review v3 Candidates — `lesson_vault` (2026-12-03)

Visual report: `.scratch/architecture-review-v3/2026-12-03-report.html`

Scoped by recent git churn hot spots across `src/` and `src-tauri/src/` following completion of the v2 architecture review refactors (`vault-snapshot-selection-sync`, `vault-session-collapse-and-picker-query`, and adapter seam cleanup) and delivery of **Asset Groups** (ADR-0006), native Quick Look **Asset** previews (ADR-0007), and the **Vault** **Inbox** (ADR-0008).

---

## 01. Unify `Vault` write transactions and **Asset Group**–**Lesson** linkage *(Top Recommendation)*

- **Strength**: `Strong`
- **Dependency category**: `local-substitutable`
- **Status**: Open
- **Files**: `src-tauri/src/vault/assets/mod.rs`, `src-tauri/src/vault/assets/import.rs`, `src-tauri/src/vault/asset_groups.rs`, `src-tauri/src/vault/lessons.rs`, `src-tauri/src/vault/inbox/triage.rs`, `src-tauri/src/vault/inbox/intake.rs`, `src-tauri/src/vault/bundle.rs`
- **Problem**: Because **Asset** insertion opens its own SQLite transaction per item and **Asset Group**–**Lesson** invariants are enforced ad-hoc across five submodules, multi-item imports commit partially on mid-batch failure, **Inbox** triage clones 120 lines of SQL that drift on **Lesson** **Theme** and cover rules, inspecting or deleting a grouped **Asset** reports zero linked **Lessons**, and grouping an already-linked **Asset** renders it twice in **Lesson** detail.
- **Solution**: Deepen the internal **Vault** implementation around transaction-scoped write primitives, whole-batch disk staging, and one unified **Asset**–**Lesson** linkage implementation behind the existing **Vault** interface.
- **Wins**:
  - Locality: one **Vault** linkage rule
  - Atomic multi-item **Asset** import transactions
  - Grouped **Assets** resolve linked **Lessons**
  - Eliminate duplicate **Lesson** **Asset** rows
  - Delete cloned **Inbox** triage SQL

---

## 02. Centralize global drop routing and **Vault** / **Inbox** intake

- **Strength**: `Strong`
- **Dependency category**: `in-process`, `local-substitutable`, `mock`
- **Status**: Open
- **Files**: `src/lib/components/FileDropOverlay.svelte`, `src/lib/components/AddFilesSplitButton.svelte`, `src/lib/components/AppShell.svelte`, `src/lib/components/AssetsCanvas.svelte`, `src/lib/components/LessonAssetsZone.svelte`, `src/lib/components/InboxWorkspace.svelte`, `src/lib/components/AssetGroupInspectorDrawer.svelte`, `src/lib/components/ImportFeedbackToasts.svelte`, `src/lib/store/assetImport.svelte.ts`, `src/lib/store/vaultStore.svelte.ts`
- **Problem**: Subscribing to the window-wide drop stream from four view modules while splitting Dock and **Inbox** intake across `VaultStore` and `AssetImport` causes a dead drop zone when inspecting an **Asset Group** member, a parallel double-import race when opening **Inbox** from a warm toast over an open **Asset Group** drawer, and unblocked drops behind open modals.
- **Solution**: Mount one drop overlay in `AppShell` backed by a single deep intake module that owns active target resolution, modal suppression, shared Command-key tracking, and unified **Vault** and **Inbox** toast state.
- **Wins**:
  - Locality: one drop-routing module
  - Fix dead **Asset Group** drops
  - Prevent parallel double-import drop race
  - Modal dialogs block background drops
  - Leverage: one intake toast module

---

## 03. Collapse **Asset** and **Inbox** preview stages and Quick Look

- **Strength**: `Strong`
- **Dependency category**: `in-process`, `mock`
- **Status**: Open
- **Files**: `src/lib/components/AssetInspectorDrawer.svelte`, `src/lib/components/InboxPreviewPane.svelte`, `src/lib/office/quickLookGuards.ts`, `src/lib/office/quickLookGuards.test.ts`, `src/lib/office/officeThumbnailLoader.svelte.ts`, `src/lib/store/vaultStore.svelte.ts`, `src/App.svelte`
- **Problem**: Maintaining ~350-line duplicate preview and Quick Look state machines in `AssetInspectorDrawer` and `InboxPreviewPane`—while extracting `quickLookGuards.ts` solely for isolated tests—left the **Asset** inspector hijacking `⌘+Arrow` during PDF pagination, omitting Office retry, hardcoding modal checks, and scattering Quick Look close calls across five modules.
- **Solution**: Collapse both inline preview implementations and `quickLookGuards.ts` into one deep preview stage and app-scoped Quick Look controller, replacing the guard tests with tests at the shared preview interface.
- **Wins**:
  - Locality: one preview state machine
  - Fix PDF shortcut modifier hijack
  - Restore Office retry in inspector
  - Delete shallow Quick Look guards
  - Test one deep preview interface

---

## 04. Collapse **Asset** × **Inbox** shell seam and deepen `VaultSession` thumbnails

- **Strength**: `Strong`
- **Dependency category**: `local-substitutable`, `mock`
- **Status**: Open
- **Files**: `src/lib/adapter/desktopShell.ts`, `src/lib/adapter/tauriDesktopShell.ts`, `src/test/mockDesktopShell.ts`, `src/test/ports.test.ts`, `src-tauri/src/tauri_cmd/mod.rs`, `src-tauri/src/tauri_cmd/opener.rs`, `src-tauri/src/tauri_cmd/inbox.rs`, `src-tauri/src/tauri_cmd/quicklook.rs`, `src-tauri/src/tauri_cmd/thumbnails.rs`, `src-tauri/src/session/mod.rs`, `src-tauri/src/bin/vault_test_bridge.rs`
- **Problem**: Cloning shell commands across **Asset** and **Inbox** targets inflated `DesktopShellAdapter` to 20 methods (plus a single-adapter 16-hook `TauriDesktopShellDeps` seam and a 440-line mock) while stranding path validation and `ThumbnailCache` inside `tauri_cmd/`—bypassing `vault_test_bridge` and orphaning `inbox__*` PNGs on **Inbox** triage and trash.
- **Solution**: Parameterize the shell seam by a discriminated **Vault** target, delete `TauriDesktopShellDeps` and the eight `VaultStore` pass-throughs, and move `ThumbnailCache` inside `VaultSession` so Tauri and `vault_test_bridge` share one validation and cache-pruning implementation.
- **Wins**:
  - Shell interface shrinks by half
  - Two adapters test path validation
  - Locality: prune **Inbox** cached thumbnails
  - Delete single-adapter Tauri shell hooks
  - Delete eight store pass-through methods

---

## 05. Extract **Inbox** and **Asset** selection modules and snapshot picker lists

- **Strength**: `Worth exploring`
- **Dependency category**: `local-substitutable`, `in-process`
- **Status**: Open
- **Files**: `src/lib/store/vaultStore.svelte.ts`, `src/lib/components/InboxClassificationFields.svelte`, `src/lib/components/InboxTriagePanel.svelte`, `src/lib/components/InboxBatchTriagePanel.svelte`, `src-tauri/src/vault/snapshot.rs`, `src-tauri/src/session/protocol.rs`
- **Problem**: Accumulating **Inbox** cursor/triage state, unpruned **Asset** and **Asset Group** selections, and non-atomic two-step **Lesson** linking inside the 1,689-line `VaultStore`—while `InboxClassificationFields` exposes five `bind:` props and caches out-of-band `listAllLessons` / `listAllAssetGroups` calls keyed only on counts—leaves stale dropdown titles after renames and retains off-screen selected **Assets**.
- **Solution**: Extract **Inbox** (including a private triage draft) and **Asset** selection into `applySnapshot` store modules, carry lightweight **Lesson** and **Asset Group** picker summaries in `VaultSnapshot` (dropping unused `snapshot.assets`), and unify **Lesson** item linking into one atomic mutation.
- **Wins**:
  - Locality: prune selections on snapshot
  - Eliminate stale **Inbox** picker caches
  - Interface shrinks on triage form
  - Atomic **Lesson** linkage across **Vault**
  - Drop unused snapshot **Assets** array

---

## 06. Consolidate inspector drawer chrome, drag-grouping preview, and `TestVaultSeed`

- **Strength**: `Speculative`
- **Dependency category**: `in-process`, `local-substitutable`
- **Status**: Open
- **Files**: `src/lib/components/AssetGrid.svelte`, `src/lib/components/AssetList.svelte`, `src/lib/components/AssetsCanvas.svelte`, `src/lib/components/AssetInspectorDrawer.svelte`, `src/lib/components/AssetGroupInspectorDrawer.svelte`, `src/test/testVaultHarness.ts`
- **Problem**: `AssetGrid` and `AssetList` mirror a 12-prop interface and duplicate the floating drag-grouping portal, both inspector drawers clone slide-over dialog chrome, autosave flush/cancel choreography, and **Lesson** jump lists, and `TestVaultSeed` cannot declaratively seed **Asset Groups** or **Inbox** items.
- **Solution**: Lift drag-grouping state and its preview portal into `AssetsCanvas`, extract a shared inspector drawer shell module, and extend `TestVaultSeed` with real Rust-backed **Asset Group** and **Inbox** fixtures.
- **Wins**:
  - Leverage: one drag-preview implementation
  - Interface shrinks on grid modules
  - Locality: one inspector flush lifecycle
  - Seed **Asset Groups** in harness
  - Seed **Inbox** items at seam
