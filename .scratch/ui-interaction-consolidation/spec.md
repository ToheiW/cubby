# Consolidate Duplicated UI Interaction Mechanics — Specification

Status: ready-for-agent

## Problem Statement

Teachers editing **Lessons**, **Assets**, **Themes**, **Tags**, **Props**, and weekly **Bundles** expect consistent keyboard behavior, accessible popups, reliable autosave, and smooth drag-and-drop everywhere in the app. Today, those core UI interaction mechanics are copy-pasted across multiple Svelte components with subtle behavioral drift and active UX bugs:

- **Duplicate DOM IDs and broken `Escape` behavior on **Tag** pickers**: Opening the **Asset** Inspector while viewing a **Lesson** mounts two instances of the **Tag** picker simultaneously, both hardcoding the same `lesson-tag-suggestions` `id` and `aria-controls` value—breaking combobox accessibility linkage. In addition, pressing `Escape` while a **Tag** dropdown is open does not stop propagation, causing the entire **Asset** Inspector drawer to close unexpectedly. Meanwhile, the New Text **Asset** modal hand-rolls a second, less accessible **Tag** input without keyboard arrow navigation or a `Create` option.
- **Inconsistent **Theme** dropdowns without dismissal ergonomics**: **Lesson** detail, the **Asset** Inspector, and the New Text **Asset** modal each duplicate ~70 lines of identical **Theme** chip-row and `Add Theme` dropdown markup, and none of the three dismiss the dropdown when clicking outside or pressing `Escape`.
- **Copy-pasted title autosave state machines**: **Lesson** detail and the **Asset** Inspector duplicate ~95 lines of identical debounced title-autosave logic (350ms timer, blur flush, flush on entity switch and unmount, cancel before delete, unchanged-value skip), multiplying the chance of subtle autosave regressions when fixing one screen without the other.
- **Three copy-pasted HTML5 drag-reorder loops**: Sidebar **Themes**, **Lesson** **Props**, and the weekly **Bundle** queue each re-implement identical `draggedId` / `dragOverId` state, `dataTransfer` fallback, and splice-reorder logic.
- **Domain-language drift in shared editor naming**: The rich Markdown notes editor reused by both **Lessons** and **Assets** is still named `LessonNotesEditor` with a `lessonId` prop, forcing the **Asset** Inspector to pass an **Asset** ID as `lessonId`, while the **Asset** kind filter options array is duplicated between the **Assets** filter bar and the Link Existing **Asset** modal.

## Solution

Extract deep, single-source UI modules for each genuinely duplicated interaction mechanic while keeping one-off or intentionally distinct modal palettes simple:

- Replace `LessonTagPicker` with a generalized `TagPicker` component that generates unique per-instance listbox IDs via Svelte 5's `$props.id()`, stops `Escape` propagation when closing an open dropdown, enforces case-insensitive deduplication, and supports optional bound `inputValue` and comma-commit so **Lesson** detail, the **Asset** Inspector, and the New Text **Asset** modal all share one accessible **Tag** picker.
- Extract a controlled `ThemePicker` component unifying the chip row + `Add Theme` dropdown menu across **Lesson** detail, the **Asset** Inspector, and the New Text **Asset** modal, adding click-outside and `Escape` menu dismissal in one place.
- Extract an `AutosaveTitle` component mirroring `NotesEditor`'s `documentId` / `onSave` / `flush()` / `cancelPending()` contract to replace the duplicated title-autosave blocks in **Lesson** detail and the **Asset** Inspector.
- Extract a headless Svelte 5 rune controller (`createDragReorder`) to replace all three copy-pasted HTML5 drag-reorder loops across sidebar **Themes**, **Lesson** **Props**, and the weekly **Bundle** queue.
- Rename `LessonNotesEditor` to `NotesEditor` and its `lessonId` prop to `documentId` so **Lessons** and **Assets** share glossary-accurate naming, and centralize the **Asset** kind filter options constant in the shared **Asset** display utilities.

## User Stories

### Teacher Experience & Accessibility Fixes

1. As a teacher inspecting an **Asset** while viewing a **Lesson**, I want both **Tag** pickers to have distinct combobox-to-listbox accessibility IDs, so that screen readers and keyboard navigation never collide across the two open editors.
2. As a teacher pressing `Escape` while a **Tag** autocomplete dropdown or **Theme** dropdown menu is open inside the **Asset** Inspector or New Text **Asset** modal, I want `Escape` to close only the open dropdown without closing the entire drawer or modal, so that I do not accidentally lose my place while tagging or assigning **Themes**.
3. As a teacher opening an `Add Theme` dropdown in a **Lesson**, the **Asset** Inspector, or the New Text **Asset** modal, I want clicking anywhere outside the menu to close it automatically, so that I do not have to click the `Add Theme` trigger again to dismiss it.
4. As a teacher creating a new text **Asset**, I want the same keyboard-accessible **Tag** combobox (ArrowUp/ArrowDown navigation, `Enter` or comma commit, `Create "..."` option, and case-insensitive deduplication) as **Lessons** and the **Asset** Inspector, while still automatically capturing any typed **Tag** text when I submit the form.
5. As a teacher editing a **Lesson** title or an **Asset** title, I want debounced autosave (350ms), immediate save on blur, automatic flush when switching items, navigating back, closing the drawer, or unmounting, and cancellation on explicit delete to behave identically and reliably in both editors.
6. As a teacher reordering **Themes** in the sidebar, **Props** inside a **Lesson**, or **Lessons** in my weekly **Bundle** drawer via drag-and-drop, I want visual drag/drop-target feedback and reordering behavior to stay consistent everywhere (including disabling drag while inline-editing a **Prop** and resetting drag state when switching **Lessons**).
7. As a teacher applying bulk **Tags** and **Themes** to multiple selected **Assets** in the bulk metadata modal, I want to keep the fast, flat, always-visible `"Existing Tags"` and `"Add Themes"` quick-click palette, so that bulk tagging stays one-click effortless.

### Shared `TagPicker` & `ThemePicker` Modules

8. As a developer maintaining **Tag** selection UI, I want `LessonTagPicker` renamed and generalized to `TagPicker` with unique `$props.id()` listbox IDs, so that mounting multiple instances on screen can never create duplicate DOM IDs.
9. As a developer using `TagPicker` in both immediate-save views (**Lesson** detail, **Asset** Inspector) and draft-form modals (New Text **Asset** modal), I want `TagPicker` to accept a simple list of selected **Tag** items (`{ id, name }`), `allTags`, `onAddTag(name)`, `onRemoveTag(id)`, optional `bind:inputValue`, optional `commitOnComma`, and optional `label` / `placeholder` / `ariaLabel`, so that one component handles both immediate persistence and local draft state with zero duplicate suggestion logic.
10. As a developer handling keyboard events inside nested drawers and modals, I want `TagPicker` to call `stopPropagation()` and `preventDefault()` on `Escape` only while its dropdown is open, so that a second `Escape` still cleanly closes the enclosing drawer or modal.
11. As a developer maintaining **Theme** assignment UI, I want a single `ThemePicker` component taking `themes`, `selectedThemeIds`, `onChange(nextThemeIds)`, optional `resetKey` (auto-closing the menu when switching **Lessons** or **Assets**), and optional `label`, `menuLabel`, and `emptyMessage`, so that ~200 lines of duplicated chip and dropdown markup collapse into one controlled component.
12. As a developer handling dropdown dismissal inside `ThemePicker`, I want `ThemePicker` to close its menu on outside click (`pointerdown` / `click` outside the container), on `Escape` (stopping propagation so enclosing drawers/modals stay open), and whenever `resetKey` changes, so that all three dropdown callers gain consistent dismissal behavior automatically.
13. As a developer keeping component interfaces deep and free of mode flags, I want the bulk metadata modal's flat toggle-pill **Theme** grid and flat always-visible `"Existing Tags"` strip left untouched rather than adding layout variant switches to `ThemePicker` or `TagPicker`.

### `AutosaveTitle`, `NotesEditor`, `createDragReorder`, and Shared Filter Options

14. As a developer maintaining title editing in **Lesson** detail and the **Asset** Inspector, I want an `AutosaveTitle` component exposing the same `documentId`, `title`, `debounceMs` (default 350ms), `ariaLabel`, `placeholder`, optional style `class`, `onSave(documentId, nextTitle)` (returning the persisted title string when saved), and imperative `flush()` / `cancelPending()` API as `NotesEditor`, so that ~190 lines of duplicated timer and entity-switch code live in one place.
15. As a developer ensuring backend validation stays intact, I want `AutosaveTitle` to skip redundant saves when a non-blank title matches the last persisted trimmed title, while still passing blank/whitespace edits through to `onSave` so backend validation errors continue surfacing in the editor's save-error banner.
16. As a developer eliminating glossary drift in the shared Markdown editor, I want `LessonNotesEditor` renamed to `NotesEditor` (along with its unit test suite) and its `lessonId` prop renamed to `documentId` (updating internal tracking state accordingly), with **Lesson** detail and the **Asset** Inspector each passing their own explicit `ariaLabel`, `placeholder`, and `testId`.
17. As a developer eliminating duplicated HTML5 drag-reorder loops across **Themes**, **Props**, and **Bundle** items, I want a headless Svelte 5 rune controller `createDragReorder({ getIds, onReorder })` exposing reactive `draggedId`, `dragOverId`, `isDragging(id)`, `isDropTarget(id)`, `reset()`, and `handlers(id)` (`ondragstart`, `ondragover`, `ondrop`, `ondragend`), so that all three lists share one tested reorder implementation while keeping full control over their distinct row markup.
18. As a developer preventing drag-and-drop regressions in test and browser environments, I want `createDragReorder` to resolve the dropped source ID from internal `draggedId` first with fallback to `dataTransfer.getData('text/plain')`, ignore self-drops or unknown IDs, and clear drag state immediately on drop, `dragend`, or `reset()`.
19. As a developer maintaining **Asset** kind filter pills across the **Assets** filter bar and the Link Existing **Asset** modal, I want the 6-item **Asset** kind filter options list (`All`, `PDF`, `Image`, `Audio`, `Text`, `Other`) defined once in the shared **Asset** display utility module and imported by both components, while leaving the Link Existing **Asset** modal's sole remaining direct query effects in place rather than extracting a single-caller `AssetQuery` module.

## Implementation Decisions

### `NotesEditor` Rename & `documentId` Prop

- Rename the shared TipTap Markdown editor component from `LessonNotesEditor` to `NotesEditor` (and its companion unit test file accordingly).
- Rename its `lessonId` prop and callback parameter to `documentId` (along with internal `syncedDocumentId` / `pendingDocumentId` variables).
- Update **Lesson** detail and the **Asset** Inspector to import `NotesEditor` and pass their own explicit `ariaLabel`, `placeholder`, and `testId` (`lesson-notes-editor` for **Lessons**, `asset-notes-editor` for **Assets**), keeping default editor behavior and TipTap lifecycle intact.

### `AutosaveTitle` Component

- Create `AutosaveTitle` as a Svelte 5 component mirroring `NotesEditor`'s lifecycle contract:
  - Props: `documentId: string`, `title: string`, `ariaLabel: string`, `placeholder?: string`, `debounceMs?: number` (default `350`), `class?: string`, and `onSave: (documentId: string, nextTitle: string) => Promise<string | null | void> | string | null | void`.
  - Exported imperative methods: `flush()` and `cancelPending()`.
  - Internal state tracks `draftTitle`, `lastSyncedDocumentId`, `lastPersistedTitle`, plus non-reactive `debounceTimer`, `pendingDocumentId`, and `pendingTitle`.
  - Switching `documentId` flushes any pending edit for the previous document before syncing the new `title`; external `title` updates sync when `pendingTitle === null`; unmount flushes any pending edit unless cancelled by `cancelPending()`.
  - `persistTitle` skips saving only when `targetId === lastSyncedDocumentId`, trimmed text equals `lastPersistedTitle.trim()`, and trimmed text is non-empty—ensuring blank titles still invoke `onSave` for backend validation. When `onSave` resolves to a persisted title string for the currently synced document, `lastPersistedTitle` updates to that value.
- Replace the duplicated title-autosave state and `<input>` markup in both **Lesson** detail and the **Asset** Inspector with `AutosaveTitle`, wiring `flush()` into back/close handlers and `cancelPending()` into delete-confirmation handlers alongside `notesEditorRef`.

### `ThemePicker` Component

- Create `ThemePicker` as a controlled Svelte 5 component consolidating the 3 chip-row + `Add Theme` dropdown pickers (**Lesson** detail, **Asset** Inspector, and New Text **Asset** modal):
  - Props: `themes: Theme[]`, `selectedThemeIds: string[]`, `onChange: (nextThemeIds: string[]) => void | Promise<void>`, `resetKey?: string | number | null`, `label?: string` (default `'Themes:'`), `labelLayout?: 'inline' | 'stacked'` (or optional label styling so the modal's stacked heading and detail views' inline `'Themes:'` label both fit cleanly without altering layout semantics), `menuLabel?: string` (default `'Assign Themes'`), and `emptyMessage?: string` (default `'No Themes yet. Create one in the sidebar.'`).
  - Preserves exact chip rendering (`ThemeIcon`, `getThemeColorOption`, `aria-label="Remove Theme {theme.name}"`), trigger button (`aria-haspopup="menu"`, `aria-expanded`, `Add Theme`), and dropdown items (`role="menu"`, `role="menuitemcheckbox"`, `aria-checked`, `Check` icon).
  - Closes the dropdown automatically when `resetKey` changes, when clicking outside the picker container, or when pressing `Escape` while open (calling `preventDefault()` and `stopPropagation()` so enclosing drawers/modals stay open).
- Leave the bulk metadata modal's flat toggle-pill **Theme** selector untouched.

### `TagPicker` Component

- Rename `LessonTagPicker` to `TagPicker` and generalize it to serve **Lesson** detail, the **Asset** Inspector, and the New Text **Asset** modal:
  - Generate a unique per-instance listbox ID via Svelte 5's `$props.id()` (e.g., `tag-suggestions-${uid}`) and bind it to both the combobox's `aria-controls` and the listbox's `id`, eliminating the hardcoded `#lesson-tag-suggestions` DOM ID collision.
  - Props: `selectedTags: Array<{ id: string; name: string }>`, `allTags: Tag[]`, `onAddTag: (name: string) => void | Promise<void>`, `onRemoveTag: (id: string) => void | Promise<void>`, optional bindable `inputValue?: string` (default `''`), optional `commitOnComma?: boolean` (default `false`), optional `label?: string | null` (default `'Tags:'`), optional `ariaLabel?: string` (default `'Add Tag'`), and optional `placeholder?: string` (default `'Add tag…'`).
  - Filter `allTags` excluding already-selected **Tags** case-insensitively (by ID or lowercase name) and suppress duplicate `Create "..."` options case-insensitively.
  - Keep full keyboard navigation (`ArrowDown`, `ArrowUp`, `Enter`, `Escape`, and optional `,` when `commitOnComma` is true). When `Escape` is pressed while the dropdown is open, close the dropdown and call `event.preventDefault()` + `event.stopPropagation()` so enclosing drawers and modals remain open.
  - In the New Text **Asset** modal, map local `selectedTagNames` into `{ id: name, name }` items, bind `inputValue`, enable `commitOnComma`, and preserve auto-committing any non-empty `inputValue` on form submit.
- Leave the bulk metadata modal's flat always-visible `"Existing Tags"` quick-click palette untouched.

### Headless `createDragReorder` Controller

- Create a headless Svelte 5 rune controller `createDragReorder` in the shared utilities module:
  - Input: `{ getIds: () => string[], onReorder: (nextIds: string[]) => void | Promise<unknown> }`.
  - Returns reactive getters `draggedId` and `dragOverId`, helper predicates `isDragging(id)` and `isDropTarget(id)` (`dragOverId === id && draggedId !== id`), `reset()`, and `handlers(id)` returning `{ ondragstart, ondragover, ondrop, ondragend }`.
  - Preserves exact HTML5 `dataTransfer` behavior (`effectAllowed = 'move'`, `setData('text/plain', id)`, `dropEffect = 'move'`), resolves `sourceId = draggedId ?? event.dataTransfer?.getData('text/plain') ?? null`, clears drag state on drop and `dragend`, ignores self-drops or missing indices, computes splice-reordered IDs, and invokes `onReorder(nextIds)`.
- Replace the duplicated drag-reorder loops in the **Vault** sidebar (**Themes**), **Lesson** **Props** list (preserving `draggable={!isEditing}` and calling `drag.reset()` on `lessonId` change), and **Bundle** drawer (**Bundle** queue).

### Shared **Asset** Kind Filter Options (Drop `AssetQuery`)

- Do **not** extract an `AssetQuery` module (since Candidate 02's `GetVaultSnapshot` eliminated `VaultStore`'s duplicate query loop, leaving Link Existing **Asset** modal as the sole caller).
- Export a single `ASSET_KIND_FILTER_OPTIONS` constant (`All`, `PDF`, `Image`, `Audio`, `Text`, `Other`) from the shared **Asset** display utilities and import it in both the **Assets** filter bar and the Link Existing **Asset** modal.

## Testing Decisions

### What Makes a Good Test Here

- Tests should verify user-visible behavior, accessibility semantics (roles, `aria-controls`/`id` uniqueness, keyboard navigation, `Escape` scoping, click-outside dismissal), autosave durability, and drag-reorder outcomes rather than internal reactive field names.
- High-level UI interactions should be exercised through the real `<App>` root backed by the Rust `vault_test_bridge` (`local-substitutable` per ADR-0004) so metadata mutations, **Theme**/**Tag** pickers, and drag reorders are validated end-to-end against real SQLite persistence.
- Direct unit tests are reserved strictly for pure or timer-sensitive mechanics where fake timers or isolated drag events provide cleaner, deterministic coverage.

### Testing Seams

1. **Primary seam — `<App>` (existing highest seam, backed by real Rust `vault_test_bridge` + mocked `DesktopShellAdapter`)**:
   - All existing `<App>` integration tests continue passing unchanged (covering **Lesson** and **Asset** title autosave, notes editing, **Theme**/**Tag** assignment, New Text **Asset** creation, Bulk metadata modal, Link Existing **Asset** modal, **Assets** filter bar, and drag-reordering of **Themes**, **Props**, and **Bundle** items).
   - Add targeted regression tests in the `<App>` suite covering:
     - Opening **Lesson** detail and the **Asset** Inspector simultaneously produces two `TagPicker` comboboxes whose `aria-controls` IDs are non-empty and distinct, with matching unique listbox `id` elements when opened.
     - Pressing `Escape` while a `TagPicker` or `ThemePicker` popup is open inside the **Asset** Inspector or New Text **Asset** modal closes only the popup and keeps the drawer/modal open; pressing `Escape` again closes the drawer/modal.
     - Clicking outside an open `ThemePicker` menu dismisses the menu.
2. **Focused unit seams (timer-sensitive and pure mechanics only)**:
   - **`NotesEditor` unit suite** (existing seam renamed from `LessonNotesEditor` tests and updated to `documentId`): debounce, toolbar formatting, unmount flush, and entity-switch flush without leaking notes.
   - **`AutosaveTitle` unit suite** (new small unit seam mirroring `NotesEditor` tests): fake-timer debounce, immediate blur flush, unmount flush, entity-switch flush to the previous `documentId`, `cancelPending()` suppression, unchanged non-blank skip, external title sync, and blank-title passthrough.
   - **`createDragReorder` unit suite** (new pure unit seam): splice reorder across indices, `dataTransfer` fallback when `draggedId` is null, self-drop and unknown-ID no-ops, `isDragging` / `isDropTarget` predicates, and `reset()`.
   - No standalone component unit tests for `ThemePicker` or `TagPicker` (both are thoroughly tested through `<App>`).

### Prior Art

- Existing `<App>` integration tests backed by the real Rust `vault_test_bridge`.
- Existing `LessonNotesEditor` fake-timer unit tests (which become `NotesEditor` unit tests and serve as the direct template for `AutosaveTitle` unit tests).

## Out of Scope

- Extracting an `AssetQuery` module or refactoring the Link Existing **Asset** modal's direct `listAssets` / `listScopedAssetTags` query effects.
- Extracting a shared filter-pill bar component between the **Assets** filter bar and the Link Existing **Asset** modal beyond sharing `ASSET_KIND_FILTER_OPTIONS`.
- Refactoring the Bulk **Asset** Metadata modal's flat always-visible `"Existing Tags"` or `"Add Themes"` toggle-pill UI into `TagPicker` or `ThemePicker`.
- Changing TipTap's internal mount/sync `$effect` lifecycle inside `NotesEditor` beyond the rename to `NotesEditor` and `documentId`.
- Any Rust backend changes, IPC/Specta changes, `GLOSSARY.md` edits, `AGENTS.md` edits, or new ADRs.
- Implementing Candidate 06 (root `FileDropOverlay` / `PdfRenderer` injection).

## Further Notes

- **Glossary & ADR alignment**: Renaming `LessonNotesEditor` → `NotesEditor`, `lessonId` → `documentId`, and `LessonTagPicker` → `TagPicker` removes code-vs-glossary drift without introducing any new domain terms. No changes to `GLOSSARY.md`, `AGENTS.md`, or `docs/adr/` are needed.
- **Zero backend impact**: All changes are strictly frontend (`src/`); Rust tests and generated TypeScript bindings remain untouched.
