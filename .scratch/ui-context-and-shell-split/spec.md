# Collapse the UI Prop Pass-Through Chain & Split AppShell — Specification

Status: resolved

## Problem Statement

Teachers using Lesson Asset & Prep Vault rely on a responsive, cohesive desktop interface spanning sidebar **Theme** navigation, top-bar search and filtering, **Lesson** and **Asset** canvases, the **Lesson** editor, the **Asset** Inspector drawer, the weekly **Bundle** drawer, and file-import feedback toasts. Today, that entire UI is wired through a brittle 126-prop pass-through chain rooted in `App` and `AppShell`:

- **Massive pass-through boilerplate**: `App` forwards 126 reactive values and callback wrappers into `AppShell`, which in turn forwards 39 props into `LessonDetail`, 25 props into `LessonAssetsZone`, 21 props into `AssetInspectorDrawer`, and 15 props into `BundleDrawer`. Intermediate components touch none of these callbacks—they merely forward them through multiple layers, so adding or changing a single **Vault** action forces edits across up to four unrelated UI modules.
- **Monolithic layout shell**: `AppShell` has grown to 1,454 lines combining unrelated concerns—the **Vault** switcher and **Theme** drag-reorder sidebar, the top navigation/search/action bar, both **Lessons** and **Assets** canvases with their empty states, bulk-action modal orchestration, drag-and-drop overlays, import toasts, and cross-section modal state—making layout changes risky and hard to navigate.
- **Stale local UI chrome across Vault switches**: Because switching **Vaults** swaps the active **Vault** synchronously in one update tick, `AppShell` stays mounted across **Vault** switches. Local shell modal, dialog, and dropdown states (such as an open **Theme** modal, New Text **Asset** modal, bulk metadata modal, or delete confirmation) can linger when a teacher switches to a different **Vault**.
- **Desktop-shell callback threading**: Desktop drag-and-drop subscription and Command-key state queries are threaded down through `App`, `AppShell`, `LessonDetail`, and `LessonAssetsZone` solely to reach `FileDropOverlay`.

## Solution

Provide the composed `VaultStore` and `DesktopShellAdapter` once via typed Svelte context at `App`, exposing narrow per-slice reader hooks (`useVaultStore`, `useBundleQueue`, `useAssetInspector`, `useAssetImport`, and `useDesktopShell`) so feature containers pull only the state and actions they own—completely eliminating multi-hop prop pass-through.

Establish a crisp two-tier UI component boundary:
- **Context-reading feature and layout containers** (`AppShell`, `VaultPicker`, `VaultSidebar`, `VaultTopBar`, `LessonsCanvas`, `AssetsCanvas`, `ImportFeedbackToasts`, `BundleDrawer`, `LessonDetail`, `LessonAssetsZone`, `AssetInspectorDrawer`, and `FileDropOverlay`) read store slices or desktop-shell capabilities from context and take zero props—or only narrow local parameters (such as a single guaranteed non-null `lesson` or `asset` entity, or drop-zone scope and handler).
- **Pure prop-driven leaf views, widgets, and modals** (`LessonGrid`, `LessonList`, `AssetGrid`, `AssetList`, `AssetFilterBar`, `AssetSelectionBar`, `LessonPropsList`, `TrashOriginalsToast`, `LinkExistingAssetModal`, `NewTextAssetModal`, `AddToLessonModal`, `BulkAssetMetaModal`, `ThemeModal`, delete confirmation dialogs, `LessonNotesEditor`, `LessonTagPicker`, `AssetThumbnail`, `ThemeIcon`, and `AddFilesSplitButton`) remain clean, explicit 1-hop prop-driven components with zero context coupling.

Decompose the 1,454-line `AppShell` into five focused layout modules (`VaultSidebar`, `VaultTopBar`, `LessonsCanvas`, `AssetsCanvas`, and `ImportFeedbackToasts`), leaving `AppShell` as a slim layout orchestrator that mounts the two cross-section modals (`ThemeModal` and `NewTextAssetModal`) once behind a tiny `ShellModals` context. Extract shared view-heading and search-scope label derivations into a pure utility module so `VaultStore` stays strictly domain-focused, and key `AppShell` on the active **Vault** path at `App` so switching **Vaults** automatically resets every local modal, dialog, and dropdown.

## User Stories

### Teacher Workflows & Layout Continuity

1. As a teacher opening the application with no active **Vault** or a missing **Vault** folder, I want the **Vault** picker to let me create a new **Vault**, open an existing **Vault**, see missing-path or startup error messages, and dismiss errors cleanly, so that onboarding and recovery work identically after moving `VaultPicker` onto context.
2. As a teacher working inside a **Vault**, I want the sidebar **Vault** switcher to display the current **Vault** name and path and let me open another existing **Vault** or create a new **Vault**, so that switching between **Vaults** stays effortless.
3. As a teacher switching to a different **Vault** while a modal, delete confirmation dialog, or dropdown is open, I want all local shell modal, dialog, and dropdown UI state to reset and close cleanly for the new **Vault**, so that stale dialogs from the previous **Vault** never bleed into the newly opened **Vault**.
4. As a teacher organizing my curriculum in the sidebar, I want to navigate between `All`, `Unassigned`, and individual **Themes**, create new **Themes**, edit existing **Themes**, delete **Themes** with confirmation, and drag-and-drop **Themes** to reorder them, so that curriculum organization remains smooth and uninterrupted.
5. As a teacher using the top bar, I want to see the active heading and **Theme** badge, switch between **Lessons** and **Assets** tabs, see the current item count, clear an active **Lesson** **Tag** filter chip, search with Escape-to-clear, toggle between grid and list views, trigger context-appropriate primary actions (`New Lesson` vs `Add Files` and `New Text Asset`), and toggle the weekly **Bundle** drawer with its live count badge, so that every navigation and creation shortcut works unchanged.
6. As a teacher searching within a scoped **Theme**, **Tag**, or **Asset** filter, I want the pinned search-scope banner beneath the top bar to show my active scope and offer a one-click `Search All Lessons` or `Search All Assets` action, so that broadening a search stays fast and predictable.
7. As a teacher browsing the **Assets** tab, I want the **Asset** filter bar (kind pills, `Unused` toggle, scoped **Tag** chips, and `Clear filters`) to remain pinned full-width above the scrolling canvas and **Bundle** drawer, so that filtering controls never scroll out of sight.
8. As a teacher encountering a global **Vault** error, I want the dismissible error alert banner to appear cleanly above the main canvas, so that errors remain immediately visible and actionable.
9. As a teacher browsing the **Lessons** tab, I want to view **Lessons** in grid or list mode, click a **Tag** to filter, toggle a **Lesson** into or out of the weekly **Bundle**, open a **Lesson**, or use the empty-state actions (`Create First Theme`, `Create First Lesson`, `Search All Lessons`, `Clear Search`, `Clear Tag Filter`), so that every **Lessons** canvas flow continues working seamlessly.
10. As a teacher viewing an empty **Lessons** canvas with no **Themes** yet, I want clicking `Create First Theme` to open the same **Theme** creation modal used by the sidebar's `+ New Theme` button, so that **Theme** creation behaves consistently from every entry point.
11. As a teacher browsing the **Assets** tab, I want to drag and drop files onto the window (holding Command to move originals to Trash), browse **Assets** in grid or list mode, inspect an **Asset**, delete an **Asset** with affected-**Lessons** confirmation, or use empty-state recovery buttons (`Search All Assets`, `Clear Search`, `Clear Filters`), so that standalone **Asset** management remains intact.
12. As a teacher selecting multiple **Assets** on the **Assets** tab, I want the floating selection bar to let me create a new **Lesson** from selected **Assets**, link selected **Assets** to an existing **Lesson** via the picker modal, bulk-apply **Tags** and **Themes** via the bulk metadata modal, or clear selection, so that bulk **Asset** curation works without regressions.
13. As a teacher editing an open **Lesson**, I want to navigate back to the current scope label, toggle the **Lesson** in the weekly **Bundle**, delete the **Lesson**, auto-save the title and notes, manage assigned **Themes**, **Tags**, and **Props**, and see inline save-status or error banners, so that the **Lesson** workspace remains fast and cohesive.
14. As a teacher managing **Assets** inside an open **Lesson**, I want to drop files (with Command-move support), pick files via the split button, link existing **Vault** **Assets** via the picker modal, create a new text **Asset** pre-scoped to that **Lesson** and its **Themes**, inspect any linked **Asset**, set a visual **Asset** as the **Lesson** cover, open a file in its default app, reveal it in Finder, or unlink it from the **Lesson**, so that all **Lesson**-level **Asset** workflows stay unchanged.
15. As a teacher creating a new text **Asset** from either the **Assets** tab top bar or inside an open **Lesson**, I want the New Text **Asset** modal to pre-populate the appropriate **Themes**, **Tags**, and optional **Lesson** link context, so that note-taking fits seamlessly into both workflows.
16. As a teacher inspecting an **Asset** in the **Asset** Inspector drawer, I want to preview images, PDFs, audio, or text notes, edit its title, notes, **Themes**, and **Tags**, see and jump to linked **Lessons**, set it as cover when viewing a linked **Lesson**, open it in its default app or reveal it in Finder, delete it with confirmation, and close the drawer cleanly, so that the Inspector remains fully synchronized with the rest of the **Vault**.
17. As a teacher preparing a weekly **Bundle**, I want the collapsible **Bundle** drawer to display queued **Lessons**, WeChat size estimate and tier warnings, drag-to-reorder handles, remove/clear actions, and ZIP export feedback, so that weekly prep export continues working reliably.
18. As a teacher importing files into my **Vault**, I want the bottom-right `Move originals to Trash?` toast and move-confirmation toast to appear and dismiss reliably across navigation, so that file import cleanup remains clear and unobtrusive.

### Developer Architecture & Context Ergonomics

19. As a developer wiring frontend views at the root, I want `App` to initialize a single typed app context holding the composed `VaultStore` and `DesktopShellAdapter` and pass zero props to `AppShell` and `VaultPicker`, so that root composition stays concise and readable.
20. As a developer consuming **Vault** state inside feature containers, I want narrow typed context reader hooks (`useVaultStore`, `useBundleQueue`, `useAssetInspector`, `useAssetImport`, and `useDesktopShell`) that throw a clear descriptive error if invoked outside `App`, so that components declare only the slice they depend on and misuse fails fast.
21. As a developer implementing or modifying `FileDropOverlay`, I want it to obtain desktop file-drop subscription and Command-key polling directly from `useDesktopShell()` while keeping only local `scopeLabel`, `onDropFiles`, and optional `pollIntervalMs` props, so that `AppShell`, `LessonDetail`, and `LessonAssetsZone` never forward desktop-shell callbacks.
22. As a developer adding a new **Vault**, **Lesson**, **Asset**, or **Bundle** action in the future, I want zero intermediate components between `App` and the owning container to forward callbacks, so that new features only touch the store and the container that actually invokes them.
23. As a developer maintaining the shell layout, I want `AppShell` split into five focused, cohesive modules (`VaultSidebar`, `VaultTopBar`, `LessonsCanvas`, `AssetsCanvas`, and `ImportFeedbackToasts`) plus a slim `AppShell` layout orchestrator, so that each layout region is small, readable, and locally maintainable.
24. As a developer coordinating cross-section modals (`ThemeModal` and `NewTextAssetModal`), I want `AppShell` to mount both modals once and expose a tiny typed `ShellModals` context (`openCreateTheme`, `openEditTheme`, `openNewTextAsset`), so that `VaultSidebar`, `VaultTopBar`, `LessonsCanvas`, and `LessonAssetsZone` can open them directly without passing callbacks through `LessonDetail` or layout containers.
25. As a developer reading conditionally mounted entity containers (`LessonDetail`, `LessonAssetsZone`, and `AssetInspectorDrawer`), I want each to receive a single guaranteed non-null entity prop (`lesson` or `asset`) while pulling all supporting catalog data and actions from context, so that prop counts collapse dramatically (`39 → 1`, `25 → 1`, `21 → 1`) without sacrificing TypeScript non-null safety.
26. As a developer maintaining reusable and leaf UI components (`LessonGrid`, `LessonList`, `AssetGrid`, `AssetList`, `AssetFilterBar`, `AssetSelectionBar`, `LessonPropsList`, `TrashOriginalsToast`, modals, dialogs, and editor/picker widgets), I want them to stay pure prop-driven components wired 1 hop from their immediate container, so that their data dependencies stay explicit and future deduplication work (Candidate 05) stays unencumbered.
27. As a developer avoiding duplicated UI copy logic without bloating `VaultStore`, I want shared scope and heading derivations (`getSectionHeading`, `getActiveScopeLabel`, `isLessonScopedFilter`, `isAssetScopedFilter`) placed in a dedicated pure view-scope utility module, so that `VaultTopBar`, `LessonDetail`, `LessonsCanvas`, and `AssetsCanvas` share one source of truth while `VaultStore` stays strictly domain-focused.
28. As a developer planning Candidate 06, I want the root app context designed cleanly around injected application capabilities (`store`, `shell`), so that injecting `PdfRenderer` alongside `DesktopShellAdapter` at `App` later requires no structural rework.

## Implementation Decisions

### Root App Context & Narrow Slice Hooks

- **Single Root App Context Module**: Create a typed Svelte context module initialized once in `App` via `setAppContext({ store: vaultStore, shell: effectiveShell })` using a private symbol key.
- **Narrow Reader Hooks**: Export five typed reader functions backed by that single root context:
  - `useVaultStore()` → `VaultStore`
  - `useBundleQueue()` → `BundleQueue` (`store.bundle`)
  - `useAssetInspector()` → `AssetInspector` (`store.inspector`)
  - `useAssetImport()` → `AssetImport` (`store.import`)
  - `useDesktopShell()` → `DesktopShellAdapter`
  Every hook validates that the root context is present and throws a descriptive error if called outside `App`.
- **Root Mounting & Vault-Switch Reset**: `App` creates `effectiveShell` and `vaultStore`, registers the root app context, kicks off `vaultStore.initialize()` on mount, renders `<VaultPicker />` with zero props when not ready, and renders `<AppShell />` with zero props inside a keyed block on `vaultStore.activeVault.path` when ready so switching **Vaults** unmounts and remounts `AppShell` cleanly, automatically resetting all local shell modals, dialogs, and dropdowns.

### Two-Tier Component Interface Boundary

- **Tier 1 — Context-Reading Containers**:
  - Zero-prop containers: `AppShell`, `VaultPicker`, `VaultSidebar`, `VaultTopBar`, `LessonsCanvas`, `AssetsCanvas`, `ImportFeedbackToasts`, and `BundleDrawer`.
  - Single-entity narrowed containers:
    - `LessonDetail` accepts only `{ lesson: LessonDetail }` (shrinking from 39 props to 1) and reads `useVaultStore()`, `useBundleQueue()`, and `getSectionHeading(...)` internally.
    - `LessonAssetsZone` accepts only `{ lesson: LessonDetail }` (shrinking from 25 props to 1) and reads `useVaultStore()`, `useAssetImport()`, `useAssetInspector()`, and `useShellModals()` internally.
    - `AssetInspectorDrawer` accepts only `{ asset: Asset }` (shrinking from 21 props to 1) and reads `useAssetInspector()` and `useVaultStore()` internally (deriving `isLinkedToActiveLesson` and `isCoverInActiveLesson` directly from `vaultStore.activeLesson`).
  - Desktop-shell capability consumer:
    - `FileDropOverlay` reads `useDesktopShell()` for `onFileDrop` and `isCommandKeyPressed`, keeping only `{ scopeLabel?, onDropFiles, pollIntervalMs? }` as local props.
- **Tier 2 — Pure Prop-Driven Leaf Views, Widgets, and Modals (Unchanged Interfaces)**:
  - Keep `LessonGrid`, `LessonList`, `AssetGrid`, `AssetList`, `AssetFilterBar`, `AssetSelectionBar`, `LessonPropsList`, `TrashOriginalsToast`, `LinkExistingAssetModal`, `NewTextAssetModal`, `AddToLessonModal`, `BulkAssetMetaModal`, `ThemeModal`, `DeleteAssetDialog`, `DeleteLessonDialog`, `DeleteThemeDialog`, `LessonNotesEditor`, `LessonTagPicker`, `AssetThumbnail`, `ThemeIcon`, and `AddFilesSplitButton` strictly prop-driven with zero Svelte context dependencies, wired 1 hop directly from their owning container.

### `AppShell` Decomposition & `ShellModals` Context

- **`AppShell` (Slim Layout Orchestrator)**:
  - Owns the top-level split frame (sidebar + right column), global `errorMessage` alert banner, `<main>` view switching (`LessonDetail` when `activeLesson` is open, else `AssetsCanvas` when `activeTab === 'assets'`, else `LessonsCanvas`), conditional `<BundleDrawer />` and `<AssetInspectorDrawer asset={inspector.asset} />`, `<ImportFeedbackToasts />`, and the two cross-section modals (`ThemeModal` and `NewTextAssetModal`).
  - Registers a tiny typed `ShellModals` Svelte context (`setShellModals` / `useShellModals`) with three explicit trigger methods:
    - `openCreateTheme()` — opens `ThemeModal` in create mode (used by `VaultSidebar` and `LessonsCanvas`).
    - `openEditTheme(theme: Theme)` — opens `ThemeModal` in edit mode (used by `VaultSidebar`).
    - `openNewTextAsset(context: NewTextAssetContext)` — opens `NewTextAssetModal` with initial `themeIds`, `tagNames`, `lessonId`, and `lessonTitle` (used by `VaultTopBar` on the **Assets** tab and `LessonAssetsZone` inside an open **Lesson**).
- **`VaultSidebar`**:
  - Owns the **Vault** switcher dropdown (`switcherOpen`), primary navigation (`All`, `Unassigned`), **Themes** list with existing drag-and-drop reorder state (`draggedThemeId`, `dragOverThemeId`), and sidebar-only `DeleteThemeDialog` (`deletingTheme`).
  - Calls `useVaultStore()` and `useShellModals()` (`openCreateTheme`, `openEditTheme`).
- **`VaultTopBar`**:
  - Owns the `<header>` bar (active **Theme** badge, section heading, **Lessons** / **Assets** tab switcher, item count, active **Lesson** **Tag** pill, instant search input with Escape-to-clear, grid/list view toggle, context-sensitive primary CTAs, and **Bundle** drawer toggle with badge), the pinned search-scope banner (`Search All Lessons` / `Search All Assets`), and the pinned full-width `AssetFilterBar` when `!activeLesson && activeTab === 'assets'`—preserving exact current non-scrolling full-width layout above `<main>` and `BundleDrawer`.
  - Calls `useVaultStore()`, `useBundleQueue()`, `useAssetImport()`, and `useShellModals()` (`openNewTextAsset`).
- **`LessonsCanvas`**:
  - Renders `LessonGrid` or `LessonList` when `lessons.length > 0`, otherwise renders all existing **Lessons** empty states (scoped search, global search, active **Tag**, empty **Vault**, unassigned, and empty **Theme**), wiring `Create First Theme` to `shellModals.openCreateTheme()`.
- **`AssetsCanvas`**:
  - Renders the standalone `FileDropOverlay`, `AssetGrid` or `AssetList` (or all existing **Assets** empty states), floating `AssetSelectionBar`, and owns the **Assets**-tab-only modals and dialog (`AddToLessonModal`, `BulkAssetMetaModal`, and list-triggered `DeleteAssetDialog` with its affected-**Lessons** lookup).
- **`ImportFeedbackToasts`**:
  - Reads `useAssetImport()` and renders `TrashOriginalsToast` when `pendingTrashOriginals` is set, or the move-confirmation toast when `importMoveNotice` is set.

### Shared View-Scope Utility Module

- Extract a small pure utility module (`vaultScope`) alongside existing display/format utilities, providing:
  - `getSectionHeading(navSelection, activeTheme)` → `'All' | 'Unassigned' | activeTheme?.name ?? 'Theme'`
  - `isLessonScopedFilter(navSelection, activeTag)` → `boolean`
  - `isAssetScopedFilter(navSelection, hasActiveAssetFilters)` → `boolean`
  - `getActiveScopeLabel(...)` → formatted scope string (such as `The Senses · #Worksheet · PDF · Unused` or `#Songs`)
- Consumed by `VaultTopBar`, `LessonDetail`, `LessonsCanvas`, and `AssetsCanvas` so UI display labels live once without expanding `VaultStore`.

## Testing Decisions

### What Makes a Good Test

Tests must verify user-observable UI workflows, cross-view rendering, and real persisted **Vault** behavior rather than internal component decomposition or Svelte context wiring details. Per ADR-0004, all full-app UI tests run against the real Rust `VaultSession`, SQLite, `TempDir`, and `FakeTrashAdapter` via `StdioVaultClient`, mocking only OS-only `DesktopShellAdapter` operations and stubbing `PdfRenderer`. Do not add isolated mock-context component test suites for `VaultSidebar`, `VaultTopBar`, `LessonsCanvas`, `AssetsCanvas`, `BundleDrawer`, or `AssetInspectorDrawer`—their behavior is exercised end-to-end through the real `<App>` tree.

### Seams & Modules Covered

All verification stays on the **two existing frontend UI seams** with zero new test seams introduced:

1. **Primary Full-App UI Seam (`<App {vault, shell} />`)**:
   - **Prior art**: Existing 41 end-to-end Svelte Testing Library tests in the `App` integration suite mounted through `renderApp`.
   - Every existing test must pass untouched without structural rewrites, proving complete behavioral parity across **Vault** picker, sidebar **Theme** CRUD & drag-reorder, top-bar tabs/search/filtering, **Lessons** and **Assets** grids/lists/empty states, bulk **Asset** actions, **Lesson** editor & **Props** & linked **Assets**, **Asset** Inspector drawer, weekly **Bundle** drawer, drag-and-drop overlays, and import toasts.
   - Add a targeted full-app regression test verifying that switching **Vaults** while a local shell modal (such as `ThemeModal` or `NewTextAssetModal`) is open cleanly resets and closes the modal in the newly activated **Vault**.

2. **Existing Leaf Editor Seam (`LessonNotesEditor`)**:
   - **Prior art**: Existing standalone TipTap Markdown editor test suite.
   - Continues passing untouched, confirming that pure prop-driven leaf widgets remain decoupled from Svelte context.

## Out of Scope

- **Consolidating duplicated UI interaction mechanics (Candidate 05)**: Title autosave, **Theme**/**Tag** pickers, drag-reorder loops, scoped **Asset** filter queries, and renaming `LessonNotesEditor`'s `lessonId` prop remain untouched here; existing implementations move cleanly as-is when splitting `AppShell`.
- **Centralizing root `FileDropOverlay` or injecting `PdfRenderer` (Candidate 06)**: `FileDropOverlay` remains mounted in both `AssetsCanvas` and `LessonAssetsZone` (reading `useDesktopShell()` from context instead of prop-drilling), and `PdfRenderer` remains on its existing singleton until Candidate 06 plugs it into the root app context.
- **Rust backend, IPC wire contract, or `VaultStore` architecture changes**: No changes to Rust commands, `VaultClient`, `DesktopShellAdapter`, or `VaultStore` public state/methods (already stabilized by Candidates 01 and 02, ADR-0004, and ADR-0005).
- **Converting pure leaf views, widgets, or modals to read Svelte context**: Leaf grids, lists, filter/selection bars, modals, dialogs, and editor/picker primitives stay pure prop-driven components.
- **Isolated mock-context container unit tests**: Explicitly excluded per ADR-0004 and the single-root `<App>` testing seam.
- **Domain documentation changes**: No edits to `GLOSSARY.md` (all new modules use the 7 canonical domain terms) and no new ADR (idiomatic Svelte 5 context wiring is straightforward to adjust and does not meet the three-prong ADR bar).

## Further Notes

- Respects **ADR-0004** (full-app tests backed by the real Rust bridge, mocking only OS-only seams) and **ADR-0005** (keeping `VaultStore` focused on unified snapshot sync without adding UI presentation strings or shell pass-throughs back onto the store).
- Directly builds on Candidate 02's decomposition of `VaultStore` into `store.bundle`, `store.inspector`, and `store.import`, exposing each as its own narrow context hook (`useBundleQueue`, `useAssetInspector`, `useAssetImport`).
- Keeps `App`'s root context cleanly structured so Candidate 06 can add `PdfRenderer` alongside `DesktopShellAdapter` without revisiting intermediate layout components.

## Comments

- Implemented directly from spec on `main`, verified with `npm run check` (0 errors, 0 warnings), `npm run build`, `npm test` (6 files, 103/103 tests), and two-axis `/code-review` (0 hard Standards violations, 0 Spec findings).
