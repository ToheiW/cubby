# Split VaultStore

Status: resolved

## Problem Statement

Changes to Inbox triage, Lesson editing, selection and sharing currently require editing one large store. A change to one workflow can inadvertently alter another, especially during a Vault switch or a snapshot refresh. Teachers need their selection, current Lesson and feedback to behave consistently throughout the refactor.

## Solution

Design four extractions together so each has a clear responsibility. Ship the **Inbox** extraction first as an independent change. The other three cover **Lesson** editing, **Asset** and **Asset Group** selection with bulk actions, and sharing.

Preserve user-visible behaviour and the Rust contract throughout the split. Keep picker freshness and atomic linking of mixed selections as separate work. Preserve selection across filters, including hidden **Assets** and **Asset Groups**, as covered by the mixed selection test.

## User Stories

1. As a teacher, I want files dropped on the Dock before I choose a Vault to arrive once in the chosen Inbox, so that I can start with files already in hand.
2. As a teacher, I want a warm Dock drop to leave my current view open, so that I can finish editing.
3. As a teacher, I want the option to trash verified originals after intake, so that I can manage duplicate files.
4. As a teacher, I want the Inbox to advance when a file disappears, so that I can continue triage.
5. As a teacher, I want the Command Palette to reveal a matching Inbox item even when filtered out, so that I can inspect it.
6. As a teacher, I want my sticky Theme and Tag choices preserved between files, so that repeated filing is fast.
7. As a teacher, I want Quick Look to follow my Inbox selection, so that previews stay relevant.
8. As a teacher, I want to open a Lesson from any workspace and close it during refresh, so that background work respects my latest choice.
9. As a teacher, I want a deleted Lesson to disappear from the editor, so that I can return to the grid safely.
10. As a teacher, I want to retry a failed save only for its original Lesson, so that I cannot edit a different Lesson by mistake.
11. As a teacher, I want failed Prop reorders rolled back, so that the editor reflects the saved order.
12. As a teacher, I want cover and link edits reflected in the Inspector and Bundle, so that all views agree.
13. As a teacher, I want selections to persist through filtering, so that I can combine Assets and Asset Groups from different views.
14. As a teacher, I want a Lesson created from selection to open with the correct Themes, so that I can edit it immediately.
15. As a teacher, I want a successful link to clear my selection, so that I can start another batch.
16. As a teacher, I want bulk metadata edits to retain my selection, so that I can continue organizing the same items.
17. As a teacher, I want drag-and-drop grouping to work independently of selection, so that I can group items directly.
18. As a teacher, I want clipboard confirmation for the copied item, so that I know which content is ready to paste.
19. As a teacher, I want skipped items and sharing errors explained, so that I can recover.
20. As a teacher, I want existing feedback cleared when I switch Vaults, so that the next Vault starts cleanly.
21. As a maintainer, I want each workflow to expose one interface to UI and tests, so that changes stay local.
22. As a maintainer, I want a single snapshot coordinator, so that stale results cannot override current state.

## Implementation Decisions

### Caller migration

Expose the four modules as `store.inbox`, `store.lessonEditor`, `store.assetSelection` and `store.sharing`. Follow the existing Svelte context hooks for UI access. Migrate UI, command handlers and tests in the same change as their module. Remove the corresponding flat properties and methods as they move.

### Coordination

`VaultStore` owns Vault activation and switching, navigation, watchers, shared errors, and cross-module workflows. It constructs the child stores with only the dependencies and callbacks they need. Children never receive the whole parent or look up sibling stores.

Keep one snapshot request path with the existing generation and request sequence checks. Only apply a current response. Give each child the portion of the snapshot it needs and reset Vault-specific state on switch. Coordinating a workflow should preserve the existing number of refreshes.

### Inbox

- Keep pending Dock paths in `VaultStore` so drops received at the Vault picker survive activation. Hand them to `store.inbox` once the Vault is ready. Cold and queued drops open the Inbox and close the active Lesson. Warm drops preserve the current view and show a toast. Route verified originals to the existing Asset Import prompt.
- Move intake, filtering, active path, selection, sticky Theme and Tag choices, triage, Inbox file actions and toast state into `store.inbox`. It reconciles incoming items by relative path, removes vanished selections and advances the active item when needed. Keep form drafts local to the existing UI.
- Keep navigation from the Command Palette in the parent. Coordinate closing the Inspector and Lesson, opening the Inbox, selecting the requested path and clearing filters if necessary.

### Lesson editing

- Keep creation, opening, closing, deletion, editing, Themes, Tags, Props, covers and Asset or Asset Group links together in `store.lessonEditor`. The parent supplies navigation context and coordinates entry from other features.
- Keep the requested Lesson ID distinct from the displayed Lesson. Supply the requested ID to snapshot coordination and accept the returned Lesson only if the request still matches. Closing during a refresh must leave the editor closed. Opening a missing Lesson returns to the refreshed grid.
- Keep save errors and retries scoped to the originating Lesson and Vault. Preserve optimistic Prop reordering and rollback. Preserve the existing shared error path for cover and link operations.

### Asset selection

- `store.assetSelection` owns selected Asset and Asset Group IDs, bulk action availability, busy state and selection-based actions. Keep library filters, grid data and operations on explicit IDs available independently of selection.
- Coordinate through the parent to reuse Lesson creation and linking in the editor, and grouping from both drag-and-drop and bulk actions. Creating a Lesson from selection inherits the current navigation defaults, activates the new Lesson, clears selection on success and refreshes once.
- Successful linking clears selection. Bulk Theme and Tag updates retain it. Grouping, deletion and ungrouping remove affected IDs. Never infer deletion from an item being absent in a filtered snapshot.

### Sharing

`store.sharing` owns clipboard and Share Sheet actions for Assets and Asset Groups, copied-target feedback, toast dismissal and timers. Use the existing desktop shell and formatting helpers. Cancel timers and clear visible feedback on Vault reset. Sharing requires no snapshot refresh.

### Delivery order

Extract Inbox, Lesson editing, Asset selection and sharing in that order. Asset selection uses the new Lesson editor interface.

## Testing Decisions

Verify observable behaviour through the existing app and store interfaces. Follow the Dock-drop, selection, snapshot race and sharing suites. Use the real Rust Vault stdio bridge per ADR-0004 and mock only desktop, rendering or Trash effects. Check snapshot counts and ordering where existing tests enforce ADR-0005.

Each extraction should pass `npm run check` and `npm test` on its own. Update tests to exercise the new caller interface. Retain tests covering multiple modules at the VaultStore level.

1. **Inbox** — verify file intake, warm and cold Dock drops, queued drops at the picker, external deletion, triage, Quick Look and Command Palette navigation.
2. **Lesson editing** — verify opening and closing during a refresh, missing Lessons, retry after a failed save, Prop rollback, links and Inspector navigation.
3. **Asset selection** — verify mixed selection through filter changes, grouping by drag and bulk action, Lesson creation and linking, metadata updates and Vault reset.
4. **Sharing** — verify copy and share feedback for individual Assets and Asset Groups, skipped items, failures, dismissal and timer cleanup.

## Out of Scope

Keep the Rust contract, schema, picker caches, mixed-link transaction semantics and existing user-visible behaviour unchanged. Leave unrelated stores and test reorganization outside this work.

## Verification

The integrated changes passed the Svelte check, the production build and all 360 tests across 43 files with two Vitest workers. The suite includes a regression test for a failed Lesson save while opening another Lesson also fails.

## Further Notes

A pending copy or share can finish after a Vault switch and show feedback in the newly opened Vault. Reproduce by delaying a desktop shell response, switching Vaults, then releasing the response. In a separate fix, ignore stale feedback on both success and failure and check other asynchronous actions for the same risk.

Mixed linking runs two Rust mutations. If linking Assets succeeds and linking Asset Groups fails, the first mutation persists while the shared error path skips reconciliation. The Lesson, Inspector and Bundle can remain stale until the next refresh. Address this in the separate mixed-linking work and cover partial failure with the Rust-backed test harness.
