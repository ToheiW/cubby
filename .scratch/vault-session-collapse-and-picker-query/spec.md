# Collapse VaultSession Pass-Throughs, Move Snapshot Assembly into Vault, and Unify the Asset Picker Query — Specification

Status: ready-for-agent

## Problem Statement

Teachers using Lesson Asset & Prep Vault expect fast, consistent **Asset** and **Asset Group** picking when linking materials to a **Lesson** or adding standalone **Assets** to an **Asset Group**, and maintainers expect the Rust backend and IPC seam to remain compact, transactional, and free of dead pass-through layers.

Today, two closely related architectural leaks degrade both the picker experience and backend clarity:

- **Dual-query race loop and duplicated filter controls in the Asset picker modal**: Opening the picker modal to link **Assets** or **Asset Groups** to a **Lesson**—or to add standalone **Assets** to an **Asset Group**—triggers two separate reactive query loops (`listScopedAssetTags` and either `listAssetLibraryItems` or `listAssets`), coordinated by two client-side request counters and client-side stale-**Tag** pruning. Switching **Theme** scope when a **Tag** filter is active can transiently query with stale **Tag** IDs before the **Tag** response arrives and triggers a second refetch. In addition, the picker duplicates the kind-pill and **Tag**-pill filter markup already maintained in the main **Asset** library filter bar, omits the **Groups** kind pill when linking to a **Lesson**, and exposes **Asset Group**-only **Tags** even when adding standalone **Assets** to an **Asset Group** (where **Asset Groups** cannot be selected).
- **Shallow `VaultSession` pass-throughs, non-transactional snapshot assembly, and bloated `VaultQuery` surface**: After converging main UI reads onto `GetVaultSnapshot` (ADR-0005), `VaultSession` still spreads dozens of one-line pass-through wrappers across multiple shallow domain submodules, assembles `VaultSnapshot` outside `Vault` across ~10 separate non-transactional database calls (requiring an internal **Bundle** size helper to leak out of `Vault`), retains 8 `VaultQuery` variants with zero production callers once the picker is unified, and maintains ~1,580 lines of session unit tests that duplicate `Vault` domain tests.

## Solution

Unify the picker read path and collapse the redundant session pass-through layer together:

- **Single transactional picker query (`GetAssetPickerItems`)**: Replace the modal's separate **Tag** and item queries with one `VaultQuery` that resolves scoped **Tags**, prunes stale **Tag** selections, and returns matching library items in a single SQLite read transaction inside `Vault`. An `includeGroups` flag lets **Lesson** linking include **Asset Groups** while **Asset Group** member adding excludes **Asset Groups** from both returned items and scoped **Tags**.
- **Shared `AssetFilterBar` in the picker modal**: Parameterize the existing `AssetFilterBar` with optional display flags so `LinkExistingAssetModal` reuses it directly—showing the **Groups** kind pill when linking to a **Lesson**, hiding it when adding standalone **Assets** to an **Asset Group**, hiding the **Unused** toggle in the modal, and routing clear-filters through one shared control.
- **Prune dead `VaultQuery` variants (13 → 6)**: Remove all 8 zero-production-caller variants from the IPC query contract (`ListThemes`, `ListTags`, `GetLesson`, `GetAssetGroup`, `EstimateBundleSize`, `ListAssets`, `ListAssetLibraryItems`, `ListScopedAssetTags`), leaving only the 6 queries used in production (`GetVaultSnapshot`, `GetAssetPickerItems`, `ListLessons`, `ListAssetGroups`, `ListAssetLessons`, `ListAssetGroupLessons`).
- **Transactional snapshot & picker assembly inside `Vault`**: Move `VaultSnapshot` and `GetAssetPickerItems` assembly into `Vault` under a single SQLite read transaction, sealing the internal **Bundle** size estimation helper back inside `Vault`.
- **Thin 3-file `VaultSession` seam**: Delete the shallow domain pass-through submodules in `VaultSession`, dispatch directly from `VaultSession` to `Vault`, update the agent architecture guide to reflect that `VaultSession` is a thin wire-dispatch and lifecycle seam rather than a domain module, and trim session tests to session-owned responsibilities while relocating snapshot tests into `Vault`.

## User Stories

### Teacher Picker Experience

1. As a teacher linking existing materials to a **Lesson**, I want the picker modal to load matching **Assets**, **Asset Groups**, and scoped **Tags** in a single step, so that changing **Theme** scope never flashes stale results or triggers redundant reloads.
2. As a teacher filtering the picker modal by a **Tag** and then switching to a different **Theme** where that **Tag** does not apply, I want the stale **Tag** filter to be pruned immediately on the backend and reflected in the modal pills, so that I immediately see valid matches without hitting an empty state.
3. As a teacher linking existing materials to a **Lesson**, I want to filter the picker by the **Groups** kind pill alongside PDF, Image, Audio, and Text, so that I can quickly find reusable **Asset Groups** just like in the main **Asset** library.
4. As a teacher adding existing standalone **Assets** to an **Asset Group**, I want **Asset Groups** to be excluded from both the picker results and the **Groups** kind filter pill, so that I only see valid standalone **Assets** that can join the flat, exclusive **Asset Group** (ADR-0006).
5. As a teacher adding existing standalone **Assets** to an **Asset Group**, I want scoped **Tag** pills in the picker to include only **Tags** attached to standalone **Assets** in the selected scope (excluding **Tags** that only exist on **Asset Groups**), so that clicking any visible **Tag** pill can actually match standalone **Assets**.
6. As a teacher using the picker modal, I want the **Unused** filter toggle to stay hidden in the modal, so that the picker stays focused on selecting reusable **Assets** and **Asset Groups** regardless of whether they are already used in other **Lessons**.
7. As a teacher with a search query, kind filter, or **Tag** filter active in the picker modal, I want clicking **Clear filters** to reset search, kind, and **Tag** filters together, so that I can return to the full scoped list in one click.
8. As a teacher searching or switching filters rapidly in the picker modal, I want older in-flight picker responses to be ignored when a newer request finishes, so that the displayed list and **Tag** pills always match my latest filter selection.
9. As a teacher using the main **Asset** library canvas, I want the `AssetFilterBar` (including the **Groups** kind pill, **Unused** toggle, scoped **Tag** pills, and **Clear filters** button) to behave identically to before, so that reusing the component in the picker modal causes zero regressions on the main canvas.

### Transactional Vault Reads & Backend Maintainability

10. As a teacher opening or refreshing my **Vault**, I want `VaultSnapshot` to be assembled under a single SQLite read transaction inside `Vault`, so that counts, **Themes**, **Tags**, **Lessons**, **Assets**, **Asset Groups**, and **Bundle** estimates always reflect one consistent point-in-time view of the database.
11. As a teacher opening the picker modal, I want `GetAssetPickerItems` to resolve scoped **Tags**, prune invalid **Tag** IDs, and query matching items under a single SQLite read transaction inside `Vault`, so that the **Tag** pills and item list are always mutually consistent.
12. As a maintainer working on the Rust backend, I want `VaultSession` to dispatch `VaultQuery` and `VaultMutation` directly to `Vault` without intermediate one-line pass-through submodules, so that adding or modifying a **Vault** operation requires touching fewer files.
13. As a maintainer working on the Rust backend, I want **Bundle** size estimation for pre-loaded **Lessons** to remain private inside `Vault`, so that `Vault`'s internal helpers do not leak across module boundaries.
14. As a maintainer working across the Rust-to-TypeScript IPC boundary, I want `VaultQuery` to expose only the 6 queries used in production (with generated TypeScript bindings updated automatically), so that the wire contract stays narrow and self-documenting.
15. As a maintainer reading the repository's agent guidelines, I want the Rust module organization guidance to accurately describe `VaultSession` as a thin wire-dispatch and lifecycle seam (while continuing to split `Vault` and Tauri command handlers by domain), so that future changes do not re-introduce shallow pass-through files.
16. As a maintainer running the Rust test suite, I want `VaultSnapshot` and `GetAssetPickerItems` unit tests to live alongside snapshot assembly inside `Vault`, and `VaultSession` tests to focus strictly on session lifecycle, **Vault** switching, and wire round-trips, so that domain rules are tested once at the right seam instead of duplicated in session tests.

## Implementation Decisions

### 1. Unified Picker Query Contract (`GetAssetPickerItems`)

- Introduce `AssetPickerInput` and `AssetPickerResult` types owned by `Vault` and exposed through `VaultQuery::GetAssetPickerItems` / `VaultQueryReply::GetAssetPickerItems` via `tauri-specta` v2 (ADR-0004).
- `AssetPickerInput` accepts:
  - `filter: NavSelection` (defaulting to `All`)
  - `tagIds: Vec<String>` (defaulting to empty)
  - `kind: Option<AssetFilterKind>` (defaulting to `None`)
  - `searchQuery: Option<String>` (defaulting to `None`)
  - `includeGroups: bool` (defaulting to `true`)
- `AssetPickerResult` returns:
  - `scopedTags: Vec<Tag>`
  - `effectiveTagIds: Vec<String>`
  - `items: Vec<AssetLibraryItem>`
- Inside `Vault`, `get_asset_picker_items` executes under a single SQLite read transaction:
  - Resolves `scopedTags` for `filter`—including **Asset Group** **Tags** when `includeGroups` is `true`, and restricting to standalone (ungrouped) **Asset** **Tags** when `includeGroups` is `false`.
  - Computes `effectiveTagIds` by keeping only requested `tagIds` that exist in `scopedTags`, preserving order and deduplicating.
  - When `includeGroups` is `true`, queries `AssetLibraryItem`s using `filter`, `effectiveTagIds`, `kind`, and `searchQuery` (with `unusedOnly: false`).
  - When `includeGroups` is `false`:
    - If `kind` is `Some(AssetFilterKind::Group)`, returns an empty `items` list (while still returning the standalone `scopedTags` and `effectiveTagIds`).
    - Otherwise, queries standalone **Assets** using `filter`, `effectiveTagIds`, `kind`, and `searchQuery` (with `unusedOnly: false`) and wraps each result as `AssetLibraryItem::Asset`.

### 2. Prune Zero-Production-Caller `VaultQuery` Variants

- Remove the following 8 variants from `VaultQuery` and `VaultQueryReply` in the session wire protocol and regenerate the TypeScript bindings:
  - `ListThemes`
  - `ListTags`
  - `GetLesson`
  - `GetAssetGroup`
  - `EstimateBundleSize`
  - `ListAssets`
  - `ListAssetLibraryItems`
  - `ListScopedAssetTags`
- Retain the 6 production queries:
  - `GetVaultSnapshot`
  - `GetAssetPickerItems`
  - `ListLessons`
  - `ListAssetGroups`
  - `ListAssetLessons`
  - `ListAssetGroupLessons`
- Keep all underlying methods on `Vault` intact for internal composition (such as snapshot assembly) and direct Rust unit testing.

### 3. Transactional Snapshot & Picker Assembly Inside `Vault`

- Move `VaultSnapshotInput`, `VaultSnapshot`, `get_vault_snapshot`, and `get_asset_picker_items` into a dedicated `snapshot` submodule inside `Vault`, re-exporting the input/output types for the session wire protocol.
- Acquire the SQLite connection lock once and open a SQLite read transaction (`BEGIN DEFERRED` / `Transaction`) for the duration of `get_vault_snapshot` and `get_asset_picker_items`, refactoring the underlying `Vault` read helpers to operate on `&Connection` (which `rusqlite::Transaction` derefs to) so all reads within a snapshot or picker query observe one consistent transactional view without nested mutex acquisitions.
- Seal `estimate_bundle_size_for_lessons` back to `vault`-internal visibility (`pub(super)`) rather than `pub(crate)`.

### 4. Collapse `VaultSession` Pass-Through Submodules

- Delete the 8 shallow `VaultSession` submodules (`themes`, `lessons`, `tags`, `props`, `assets`, `asset_groups`, `bundle`, and `snapshot`).
- Leave `VaultSession` structured as three focused files:
  - Core session struct, `with_vault`, direct `execute_query` / `execute_mutation` dispatch to `Vault`, `resolve_asset_path`, and the small **Bundle** export helper (applying `export_date_override` and `export_dir`).
  - Session lifecycle handling (startup, create **Vault**, open **Vault**, activate **Vault**).
  - Wire protocol definitions (`VaultRequest`, `VaultReply`, `VaultSessionCmd`, `VaultQuery`, `VaultMutation`, and their replies).
- Update the `Rust backend modules` section of the repository's `AGENTS.md` to remove `src-tauri/src/session/` from the domain-submodule split rule while keeping `src-tauri/src/tauri_cmd/` and `src-tauri/src/vault/`.

### 5. Reuse `AssetFilterBar` and Collapse `LinkExistingAssetModal` Picker Loop

- Extend `AssetFilterBar` with optional props that default to existing canvas behavior:
  - `showGroupsFilter?: boolean` (default `true`): selects `ASSET_LIBRARY_KIND_FILTER_OPTIONS` when `true` and `ASSET_KIND_FILTER_OPTIONS` when `false`.
  - `showUnusedToggle?: boolean` (default `true`): renders the **Unused** button only when `true`.
  - `hasExtraActiveFilters?: boolean` (default `false`): includes external filter state (such as modal search text) when deciding whether to show the **Clear filters** button.
  - `embedded?: boolean` (default `false`): omits the canvas outer border/background/padding wrapper when embedded inside another toolbar container.
- Replace `VaultStore`'s three picker pass-throughs (`listAssetsForPicker`, `listAssetLibraryItemsForPicker`, `listScopedAssetTagsForPicker`) with a single `queryAssetPicker(input)` method calling `VaultQuery::GetAssetPickerItems` (returning an empty result `{ scopedTags: [], effectiveTagIds: [], items: [] }` if no **Vault** is active).
- Update `LinkExistingAssetModal`:
  - Replace `onListLibraryItems` and `onListScopedAssetTags` props with a single `onQueryPicker` callback plus an `includeGroups?: boolean` prop (default `true`).
  - Pass `includeGroups={true}` from `LessonAssetsZone` and `includeGroups={false}` from `AssetGroupInspectorDrawer`.
  - Collapse the two `$effect` blocks and two request counters (`assetsRequestId`, `tagsRequestId`) into a single `$effect` with one request counter (`pickerRequestId`).
  - When `GetAssetPickerItems` returns `effectiveTagIds` that differ from the current `selectedTagIds`, synchronize `selectedTagIds` cleanly without triggering a redundant second IPC round-trip for the same effective filter state.
  - Replace the duplicated kind-pill, **Tag**-pill, and **Clear filters** markup with `<AssetFilterBar>` configured with `showGroupsFilter={includeGroups}`, `showUnusedToggle={false}`, `hasExtraActiveFilters={searchQuery.trim().length > 0}`, and `embedded={true}`.

## Testing Decisions

### What Makes a Good Test

- Tests assert observable behavior at high-level seams—returned data, persisted SQLite/filesystem state, and rendered UI behavior—rather than internal helper structure or private state fields.
- Per ADR-0004, frontend tests run against the real Rust `VaultSession` + SQLite + `TempDir` + `FakeTrashAdapter` via the stdio `VaultClient` bridge; no in-memory TypeScript fakes of **Vault** logic are introduced. Only OS-only side-effect adapters (`DesktopShellAdapter`, `PdfRenderer`) are mocked.
- No new test seams are introduced; all verification uses the three existing seams.

### Seams & Modules Under Test

1. **Rust `Vault` seam (`vault::snapshot` unit tests)**:
   - Relocate existing `VaultSnapshot` tests from `session` into `vault::snapshot`, verifying filter normalization, `VaultInfo` counts, active **Lesson**, inspected **Asset** and **Asset Group**, missing-entity graceful `None`, and **Bundle** estimate/surviving items.
   - Add unit tests for `get_asset_picker_items` covering:
     - `include_groups: true` returning both standalone **Assets** and **Asset Groups** along with combined scoped **Tags**.
     - `include_groups: false` excluding **Asset Groups** from both `items` and `scoped_tags`, and returning empty items if `kind: Some(AssetFilterKind::Group)` is passed.
     - Server-side stale-**Tag** pruning and deduplication in `effective_tag_ids` when switching **Theme** scope.
     - Kind and search query filtering in both modes.
2. **Rust `VaultSession` seam (`session` unit tests)**:
   - Audit every existing domain test in `session` against `vault` tests to ensure zero unique domain edge-case coverage is lost before removing duplicates.
   - Keep concise session-focused tests covering: startup (`None`, `Opened`, `Missing`, `Error`), create/open/switch active **Vault**, `NoActiveVault` guard, `export_date_override` and `export_dir` **Bundle** export, `resolve_asset_path`, and representative `execute()` wire round-trips across session, query (all 6 retained `VaultQuery` variants), and mutation channels.
3. **Frontend `App`, `AssetGroups`, `VaultStore`, and `VaultBridge` seams**:
   - Update `LinkExistingAssetModal` / **Asset Group** / **Lesson** integration tests to verify:
     - **Lesson** picker shows the **Groups** kind pill, filters to **Asset Groups** via the shared `AssetFilterBar`, and prunes stale **Tags** in a single `getAssetPickerItems` round-trip when switching **Theme** scope.
     - **Asset Group** member picker hides the **Groups** kind pill, hides the **Unused** toggle, excludes **Asset Groups** from results, and excludes **Asset Group**-only **Tags** from scoped **Tag** pills.
     - Clearing filters in the modal resets search, kind, and **Tag** filters together.
   - Migrate existing frontend integration tests (`App`, `AssetGroups`, `AssetGroupsDnd`, `VaultStore`, `VaultBridge`, `ports`, and test harness helpers) that previously queried the 8 pruned `VaultQuery` variants to assert persisted state through `getVaultSnapshot` or `getAssetPickerItems`.

### Prior Art

- `Vault` domain unit tests in the existing `vault` submodules (using `TempDir` and `FakeTrashAdapter`).
- `VaultSnapshot` convergence tests in `VaultStore` and `VaultBridge` test suites (from Candidate 01).
- Real-bridge UI integration tests in `App`, `AssetGroups`, and `AssetGroupsDnd` test suites.

## Out of Scope

- Removing or refactoring the remaining 4 non-snapshot, non-picker queries (`ListLessons`, `ListAssetGroups`, `ListAssetLessons`, `ListAssetGroupLessons`) used by bulk action pickers and delete-from-canvas dialogs.
- Removing the derived `assets` field from `VaultSnapshot` (kept for compatibility with existing snapshot consumers).
- Batch SQLite hydration and N+1 read-time `size_bytes` cleanup inside `Vault` (tracked separately as Architecture Review v2 Candidate 04).
- Moving Finder reveal or `PdfRenderer` behind `App` adapters (tracked separately as Candidate 03).
- Lifting webview file-drop and Command-key state to `AppShell` (tracked separately as Candidate 05).
- Changes to `GLOSSARY.md` or new ADRs (all domain concepts already match `GLOSSARY.md`, and this work reinforces ADR-0005 and ADR-0006 without introducing a new hard-to-reverse trade-off).

## Further Notes

- Check during implementation whether any `Vault` read helpers called inside `get_vault_snapshot` or `get_asset_picker_items` perform read-time `size_bytes` updates on SQLite; using a standard `BEGIN DEFERRED` transaction (`conn.transaction()` / `unchecked_transaction()`) keeps read-only snapshots consistent while safely accommodating any existing read-time metadata sync until Candidate 04 removes read-time writes.
- After modifying `VaultQuery` / `VaultQueryReply`, regenerate the `tauri-specta` TypeScript bindings and run the full Rust (`cargo test`) and frontend (`pnpm test` / `pnpm check`) suites to confirm zero contract drift.
