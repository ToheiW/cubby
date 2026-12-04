# Top Bar Redesign (Calm Split) — Specification

Status: ready-for-agent

## Problem Statement

The main **Vault** top chrome has grown incrementally as **Assets**, **Asset Groups**, text **Assets**, **Tags**, **Bundles**, and **Inbox** were added, making the header visually loud and spatially cramped—especially on the **Assets** tab:

- **Overcrowded primary header row**: On the **Assets** tab, Row 1 packs nine separate controls onto a single line—section heading, `Lessons | Assets` switcher, item count, search box, `Grid | List` toggle, `Add Files ▾` split button, an amber `New Text Asset` button, an indigo `New Group` button, and the `Bundle` button—mixing four competing accent colors and squeezing long **Theme** names on narrower macOS windows.
- **Unbounded multi-row **Tag** cloud**: Below the header, `AssetFilterBar` renders an 8-item kind bar plus `Unused` on Row 2, followed by every scoped **Tag** as an always-expanded wrapping pill cloud. With 20+ **Tags**, the top chrome eats ~170px+ vertically and keeps growing unboundedly as the teacher adds more **Tags**.
- **Inconsistent tab rhythm and missing **Lessons** **Tag** picker**: Switching between **Lessons** and **Assets** shifts the vertical position of the canvas dramatically, and while **Lessons** supports filtering by an active **Tag** (`vaultStore.activeTag`), teachers can only trigger it by hunting for a **Tag** chip on a **Lesson** card rather than picking a **Tag** from the toolbar.
- **Duplicate search clear icons and noisy zero-count badge**: WebKit's native `::-webkit-search-cancel-button` renders directly next to the custom `×` clear button inside `type="search"` inputs, and `Bundle` displays a `0` badge even when empty.
- **Drift across **Inbox** and the Link Existing **Asset** modal**: **Inbox** keeps search in Row 1 and kind pills in Row 2, while `LinkExistingAssetModal` inherits the same wrapping **Tag** cloud through the shared `AssetFilterBar`.

## Solution

Adopt a **Calm Split** two-row top chrome across the library (**Lessons** and **Assets**), **Inbox**, and the shared `AssetFilterBar`:

- **Row 1 — Identity & Primary Actions**: Keep Row 1 calm and scannable with section identity on the left and at most two actions on the right. On **Assets**, collapse `Add Files / Move Files`, `New Text Asset`, and `New Group` into a single `Add Files ▾` split button (left side opens the file picker immediately with `⌘` switching to `Move Files`; the chevron menu lists `Copy Files into Vault…`, `Move Files into Vault… (originals → Trash)`, a divider, `New Text Asset`, and `New Group`). Hide the `Bundle` count pill when `0` so the empty state stays quiet.
- **Row 2 — Browse, Filter & View Toolbar**: Move `Search` and `[ Grid | List ]` onto a slim, consistent second toolbar row alongside compact filter controls:
  - **Assets**: `Search` · divider · `Type ▾` dropdown (`All`, `Groups`, `PDF`, `Office`, `Image`, `Audio`, `Text`, `Other`) · searchable multi-select `Tags ▾` popover · `Unused` toggle · inline removable chips for active **Tags** only · `Clear` (when any filter is active) on the left; `[ Grid | List ]` on the right.
  - **Lessons**: `Search` · divider · searchable single-select `Tags ▾` popover · inline removable active **Tag** chip (when set) · `Clear` on the left; `[ Grid | List ]` on the right—eliminating vertical layout jump when switching between **Lessons** and **Assets**.
  - **Inbox**: Row 1 holds `Inbox` + count on the left and `Open Folder in Finder` + `Add Files…` on the right; Row 2 holds `Search` · `Type ▾` dropdown (`All`, `PDF`, `Office`, `Image`, `Audio`, `Other`) · `Clear filters` (when active).
- **Shared `AssetFilterBar` in `LinkExistingAssetModal`**: Upgrade `AssetFilterBar` itself to use the compact `Type ▾` dropdown + searchable `Tags ▾` popover + inline active **Tag** chips so the Link Existing **Asset** modal automatically drops its wrapping **Tag** cloud and stays consistent with the **Assets** toolbar.
- **Search clear-button polish**: Suppress WebKit's native `::-webkit-search-cancel-button` globally in `src/app.css` so every `type="search"` input renders only our custom clear button.

No Rust backend, SQLite schema, or IPC contract changes are required; all filtering and creation actions reuse existing `VaultStore` and `AssetImport` methods.

## User Stories

### Library Header & Consolidated Creation Actions

1. As a teacher browsing **Assets**, I want Row 1 of the top bar to show only the current scope (`All`, `Unassigned`, or **Theme**), `Lessons | Assets` switcher, item count, `+ Add Files ▾`, and `Bundle`, so that the header feels calm and long **Theme** names never feel cramped.
2. As a teacher importing files on the **Assets** tab, I want clicking the primary half of the `Add Files ▾` split button to open the file picker immediately (and holding `⌘` to switch it to `⌘ Move Files`), so that my fastest 1-click import workflow stays unchanged.
3. As a teacher creating a text **Asset** or empty **Asset Group** from the **Assets** tab, I want `New Text Asset` and `New Group` accessible inside the `Add Files ▾` dropdown menu (separated by a subtle divider below `Copy Files` and `Move Files`), so that all **Asset** creation actions live in one predictable place without extra colored buttons cluttering the header.
4. As a teacher creating a **Text Asset** or **Asset Group** from inside a **Theme** or active **Tag** filter on the **Assets** tab, I want those actions to continue inheriting the current **Theme** and **Asset** **Tag** filter exactly as they do today.
5. As a teacher with an empty **Bundle** queue, I want the `Bundle` button to appear quietly without a `0` badge, and display its emerald count badge only once one or more **Lessons** are queued.
6. As a teacher inspecting a **Lesson** opened from the **Timetable** or **Inbox**, I want inapplicable library controls (`Lessons | Assets`, search, view toggle, `Bundle` on **Timetable**) to remain hidden just as they are today.

### Browse, Filter & View Toolbar (Assets & Lessons)

7. As a teacher working across **Lessons** and **Assets**, I want Row 2 to hold `Search`, filter controls, and the `Grid | List` toggle on both tabs, so that switching between **Lessons** and **Assets** never shifts the canvas vertically and search always lives in the same spot.
8. As a teacher with 20+ **Tags**, I want **Asset** **Tag** filtering to live inside a searchable `Tags ▾` popover (with an active count badge when 1+ **Tags** are selected) rather than a multi-row pill cloud, so that the top chrome stays compact regardless of how many **Tags** exist in my **Vault**.
9. As a teacher who has selected one or more **Tags** on **Assets**, I want only the currently active **Tags** rendered inline as removable `# Tag ×` chips beside the filter buttons (with a `Clear` action when any filter is active), so that I can always see and dismiss active filters in one click.
10. As a teacher filtering **Assets** by file type (`All`, `Groups`, `PDF`, `Office`, `Image`, `Audio`, `Text`, `Other`), I want a compact `Type ▾` dropdown that shows the active kind label when narrowed (e.g., `PDF ▾`) and resets to `All`, sitting right next to `Tags ▾` and `Unused`.
11. As a teacher browsing **Lessons**, I want a searchable `Tags ▾` popover right beside `Search` on Row 2 (in addition to clicking `# Tag` chips on **Lesson** cards), displaying the selected **Tag** as a removable chip (`data-testid="active-tag-filter"`), so that I can filter **Lessons** by **Tag** without hunting for a card first.
12. As a teacher searching while scoped to a **Theme**, `Unassigned`, or active filters, I want the `search-scope-banner` (`Search All Assets` / `Search All Lessons`) to continue appearing cleanly below Row 2.

### Inbox & Shared Asset Picker Parity

13. As a teacher triaging files in the **Inbox**, I want the **Inbox** top chrome to follow the same **Calm Split** layout—`Inbox` + count and `Open Folder in Finder` / `Add Files…` on Row 1; `Search` + `Type ▾` dropdown + `Clear filters` on Row 2—so that **Inbox** feels part of the same design system as the library.
14. As a teacher linking existing **Assets** or **Asset Groups** into a **Lesson** or **Asset Group** via `LinkExistingAssetModal`, I want the modal's embedded `AssetFilterBar` to use the same compact `Type ▾` dropdown, searchable `Tags ▾` popover, and active **Tag** chips, so that large **Tag** lists never push the modal's asset list off-screen.
15. As a teacher pressing `Escape` while a `Type ▾` or `Tags ▾` popover is open inside `LinkExistingAssetModal`, I want `Escape` to close only the open popover without dismissing the modal itself.

### Polish & Ergonomics

16. As a macOS teacher typing in any search input (`Assets`, `Lessons`, `Inbox`, `LinkExistingAssetModal`, or the `Tags ▾` filter box), I want to see only a single clean `×` clear button—never WebKit's overlapping native cancel icon.
17. As a teacher using popovers (`Add Files ▾`, `Type ▾`, `Tags ▾`), I want clicking outside, pressing `Escape`, or opening another popover in the same bar to dismiss the currently open popover cleanly.

## Implementation Decisions

### Global Search Input Polish (`src/app.css`)

- Add a base CSS rule suppressing WebKit's native cancel icon on `input[type='search']`:
  ```css
  input[type="search"]::-webkit-search-cancel-button {
    -webkit-appearance: none;
    appearance: none;
  }
  ```
- Keep every existing custom `X` clear button and `Escape`-to-clear handler intact.

### Split Button Extension (`src/lib/components/AddFilesSplitButton.svelte`)

- Extend `AddFilesSplitButton` with an optional `extraItems` prop (or menu-item array) rather than duplicating the split-button + `⌘` modifier + dismissal state in `VaultTopBar`:
  - Shape: `extraItems?: Array<{ label: string; description?: string; icon?: 'text' | 'group'; onSelect: () => void | Promise<void> }>` (or passing a Svelte snippet for extra menu items rendered below a divider).
  - Preserve existing default behavior when `extraItems` is omitted (`AssetGroupInspectorDrawer.svelte` and `LessonAssetsZone.svelte` continue rendering only `Copy Files into Vault…` and `Move Files into Vault…`).
  - On the **Assets** tab in `VaultTopBar.svelte`, pass `New Text Asset` (`openNewTextAssetFromAssetsTab`) and `New Group` (`() => void vaultStore.createNewAssetGroup()`) as the extra menu items below a subtle horizontal divider inside the dropdown menu, preserving `data-testid="add-files-split-button"` and `⌘`-held `Move Files` behavior on the primary trigger.
  - Keep `role="menu"` and `role="menuitem"` semantics so keyboard and Testing Library queries remain clean and accessible.

### Shared Filter Popover Primitives & `AssetFilterBar.svelte`

- Refactor `AssetFilterBar.svelte` (preserving `data-testid="asset-filter-bar"`) from an 8-pill track + wrapping **Tag** cloud into a compact single-row inline control cluster that works both standalone (embedded inside `VaultTopBar` Row 2) and inside `LinkExistingAssetModal` (`embedded={true}`):
  - **`Type ▾` dropdown**:
    - Trigger button (`aria-haspopup="menu"`, `aria-expanded`, `aria-label="Asset kind"` or labeled `Type` / active kind label such as `PDF`, `Groups`, etc.).
    - When `selectedKind !== null`, style the trigger in an active state (e.g., dark slate or subtle active pill) showing the chosen kind name; when `null`, show `Type`.
    - Menu (`role="menu"`, `aria-label="Asset kind"`) renders `kindOptions` (`ASSET_LIBRARY_KIND_FILTER_OPTIONS` when `showGroupsFilter` is true, `ASSET_KIND_FILTER_OPTIONS` otherwise) as `role="menuitemradio"` with `aria-checked={isSelected}` and a checkmark icon; selecting an option invokes `onSelectKind(option.value)` and closes the menu.
  - **Searchable `Tags ▾` popover**:
    - Trigger button (`aria-haspopup="dialog"` or `aria-haspopup="menu"`, `aria-expanded`, labeled `Tags` with a count badge when `selectedTagIds.length > 0`). Hidden or disabled with an empty state only when `scopedTags.length === 0` (hide the trigger when `scopedTags.length === 0` if no tags exist in scope, matching current behavior where the tag row is hidden when empty—or keep trigger disabled/hidden; hiding when `scopedTags.length === 0 && selectedTagIds.length === 0` avoids dead controls on fresh **Vaults**).
    - Popover panel includes a live filter input (`placeholder="Filter tags…"`, auto-focused on open, local `tagQuery` state reset on close) and a scrollable list of matching `scopedTags` rendered as checkboxes/toggle buttons (`role="menuitemcheckbox"`, `aria-checked={isSelected}`).
    - Clicking a **Tag** calls `onToggleTag(tag.id)` and keeps the popover open for multi-select; pressing `Escape` closes the popover (calling `event.stopPropagation()` so enclosing modals like `LinkExistingAssetModal` remain open) and returns focus to the trigger.
    - Clicking outside dismisses the popover via `popoverDismiss` (extend `popoverDismiss` or pass an option `stopEscapePropagation?: boolean` so modal-hosted popovers never leak `Escape` to the parent modal).
  - **`Unused` toggle**:
    - Remains a 1-click toggle button (`aria-pressed={unusedOnly}`) right next to `Tags ▾` when `showUnusedToggle` is true.
  - **Inline active **Tag** chips & `Clear` action**:
    - Render only selected **Tags** (resolved from `scopedTags` by `selectedTagIds`) inline as compact removable amber chips (`# TagName ×`, with `aria-label="Remove Tag filter {tag.name}"`).
    - When `hasActiveFilters` is true (`selectedKind !== null || selectedTagIds.length > 0 || (showUnusedToggle && unusedOnly) || hasExtraActiveFilters`), show a compact `Clear` / `Clear filters` button.
- Reuse a single small shared searchable **Tag** filter popover component (e.g., `TagFilterPopover.svelte`) between `AssetFilterBar` (multi-select for **Assets** and `LinkExistingAssetModal`) and `VaultTopBar`'s **Lessons** Row 2 (single-select backed by `vaultStore.tags` and `vaultStore.activeTagId`) so search filtering, keyboard dismissal, and styling stay 100% consistent without copy-pasted markup.

### `VaultTopBar.svelte` — Calm Split Layout

- **Library view (`!isTimetableView && !isInboxView`)**:
  - **Row 1 (`<header>`, `h-13` / `h-14`, white bg, bottom border)**:
    - Left: Optional **Theme** icon badge + heading (`sectionHeading`) + `[ Lessons | Assets ]` segmented tablist (hidden on `isNonLibraryLessonDetail`) + muted count (`(15 Assets)` / `(8 Lessons)`).
    - Right:
      - When `!vaultStore.activeLesson && vaultStore.activeTab === 'assets'`: `<AddFilesSplitButton variant="primary" ... />` with `New Text Asset` and `New Group` in its dropdown menu.
      - Otherwise: `New Lesson` button (unchanged).
      - When `!isTimetableContext`: `Bundle` toggle button; omit the numeric count pill (`data-testid="bundle-count-badge"`) when `bundle.items.length === 0`, and render the emerald count pill when `bundle.items.length > 0`.
  - **Row 2 (Browse & Filter toolbar — rendered whenever `!vaultStore.activeLesson`, soft `bg-slate-50/70` or `bg-white` bar with `border-b border-slate-200`)**:
    - Left:
      - Search input (`aria-label="Search Assets"` / `"Search Lessons"`, same handlers & `Escape`-to-clear behavior).
      - Subtle vertical divider (`h-4 w-px bg-slate-200`).
      - On **Assets** tab: embedded `AssetFilterBar` controls (`Type ▾`, `Tags ▾`, `Unused`, inline active **Tag** chips, `Clear`).
      - On **Lessons** tab: `TagFilterPopover` (single-select over `vaultStore.tags`; selecting an already-active **Tag** toggles it off via `clearTagFilter()`, selecting another calls `selectTagFilter(tag.id)`) + the removable active **Tag** chip (`data-testid="active-tag-filter"`, `aria-label="Clear Tag filter"`) when `vaultStore.activeTag` is set.
    - Right: `[ Grid | List ]` view mode toggle (`role="group"`, `aria-label="View mode"`).
  - **Row 3 (conditional, unchanged)**: `search-scope-banner` rendered below Row 2 only when `!vaultStore.activeLesson && hasActiveSearch && isScopedFilter`.
  - **Lesson detail view (`vaultStore.activeLesson` is active)**: Row 2 is hidden (just as the view toggle and `AssetFilterBar` are hidden today). If viewing a **Lesson** inside a library context (`!isNonLibraryLessonDetail`), keep Row 1 calm (`Theme`/scope + `Lessons | Assets` + `New Lesson` + `Bundle`); search only needs to appear in library browse mode (or keep search accessible if desired—verify whether any test searches while inside `LessonDetail`, and preserve behavior if so).
- **Inbox view (`isInboxView`)**:
  - **Row 1 (`<header>`)**: `Inbox` icon + heading + item count on the left; `Open Folder in Finder` + `Add Files…` on the right.
  - **Row 2**: `Search Inbox` input + subtle divider + `Type ▾` dropdown (`All`, `PDF`, `Office`, `Image`, `Audio`, `Other`, backed by `vaultStore.inboxFilterKind` / `setInboxFilterKind`) + `Clear filters` button when `vaultStore.hasActiveInboxFilters`.
- **Timetable view (`isTimetableView`)**: Untouched (`TimetableWorkspace` renders its own header).

### `LinkExistingAssetModal.svelte` Alignment

- Keep the modal's `Theme scope` select + `Search Assets` input on line 1 of its filter header, and render the updated compact `AssetFilterBar` (`embedded={true}`, `showGroupsFilter={includeGroups}`, `showUnusedToggle={false}`) directly below it.
- Because `Type ▾` and `Tags ▾` popovers call `stopPropagation()` on `Escape`, pressing `Escape` while filtering inside the modal dismisses only the open popover while a second `Escape` closes the modal.

## Testing Decisions

### Testing Philosophy

- Follow `ADR-0004`: validate all top-bar, filter, and creation interactions through the real `<App>` root backed by the Rust `vault_test_bridge` (`local-substitutable`), mocking only `DesktopShellAdapter` and `PdfRenderer`.
- Assert user-visible roles, accessible labels (`role="menu"`, `role="menuitem"`, `role="menuitemradio"`, `role="menuitemcheckbox"`, `aria-expanded`, `aria-checked`), and real persisted outcomes rather than CSS classes.

### Existing Test Suites to Update

Because `New Text Asset`, `New Group`, **Asset** kind options, **Asset** **Tag** chips, and **Inbox** kind options move from flat inline buttons into split-button / dropdown popovers, update the UI interaction helpers in the existing integration tests while keeping all behavioral assertions intact:

1. `src/App.test.ts` — Opening `New Text Asset` from the **Assets** tab now clicks the `Add Files` chevron menu (`More file import options`) then `New Text Asset`; selecting **Asset** kind or **Asset** **Tag** filters opens `Type ▾` / `Tags ▾` before clicking the option; verifying active **Tag** chips asserts inline chips inside `asset-filter-bar`.
2. `src/assetGroups.test.ts` — Clicking `New Group` from the **Assets** tab now goes through the `Add Files` chevron menu; `AssetFilterBar` kind/tag filtering (both in the library and inside `LinkExistingAssetModal`) interacts with the `Type ▾` and `Tags ▾` popovers.
3. `src/assetGroupsLessons.test.ts` — `LinkExistingAssetModal` `Groups` filter test interacts with the `Type ▾` dropdown inside `asset-filter-bar`.
4. `src/officeAssets.test.ts` — `Office` kind filter test selects `Office` via the `Type ▾` dropdown inside `asset-filter-bar`.
5. `src/Inbox.test.ts` — **Inbox** file-type filter tests select file kinds via the `Type ▾` dropdown on Row 2.

### New Regression Tests to Add

1. **Consolidated `Add Files ▾` split menu (`src/App.test.ts` / `src/assetGroups.test.ts`)**:
   - Clicking the primary half of `Add Files` imports files directly (and `⌘`-click triggers Move Files) without opening the menu.
   - Clicking the chevron opens the menu showing `Copy Files into Vault…`, `Move Files into Vault…`, `New Text Asset`, and `New Group`; triggering `New Text Asset` or `New Group` still inherits active **Theme** and **Asset** **Tag** filters.
   - `AssetGroupInspectorDrawer` and `LessonAssetsZone` continue rendering `AddFilesSplitButton` without `New Text Asset` / `New Group` inside the split menu.
2. **Searchable `Tags ▾` popover on **Assets** and **Lessons** (`src/App.test.ts`)**:
   - On **Assets**, opening `Tags ▾` filters the **Tag** list as the user types, supports toggling multiple **Tags** without closing the popover, shows the count badge on the trigger, renders only active **Tags** as removable inline chips, and clears via chip `×` or `Clear`.
   - On **Lessons**, opening `Tags ▾` on Row 2 filters **Lessons** by the selected **Tag**, shows `data-testid="active-tag-filter"`, and clears on chip `×` or clicking the active **Tag** again.
3. **Popover `Escape` scoping inside `LinkExistingAssetModal` (`src/assetGroupsLessons.test.ts`)**:
   - Pressing `Escape` while `Type ▾` or `Tags ▾` is open inside `LinkExistingAssetModal` closes only the popover and leaves the modal open; pressing `Escape` a second time closes the modal.
4. **Quiet `Bundle` badge (`src/App.test.ts`)**:
   - `Bundle` button renders no count badge when empty (`0`), and displays the count badge once a **Lesson** is added to the **Bundle**.
