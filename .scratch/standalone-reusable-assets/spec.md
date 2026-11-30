# Standalone Reusable Assets (Files & Text Ideas) — Specification

Status: resolved

## Problem Statement

In the initial prototype of Lesson Asset & Prep Vault, every **Asset** had to be attached to a single **Lesson** at creation time, was deleted whenever that **Lesson** was deleted, and could only represent an imported digital file. Teachers do not always start by writing a full **Lesson** plan: they accumulate worksheets, flashcards, craft templates, songs, and physical game ideas over time under curriculum **Themes** such as *Christmas*, and later browse those **Assets** by activity **Tags** (such as *Worksheet*, *Game*, or *Craft*) for inspiration when assembling a new **Lesson**. Without standalone reusable **Assets**, teachers have nowhere to drop unattached files or jot down file-less physical game ideas under a **Theme**, cannot explain how to use a tricky craft template on the **Asset** itself, cannot reuse a single **Asset** across multiple **Lessons**, and have no quick way to move files into the **Vault** (trashing originals) directly on drag-and-drop or file pick.

## Solution

Elevate **Assets** to first-class, reusable teaching items inside the **Vault** that can exist standalone (linked to zero **Lessons**) or be linked to one or many **Lessons**, organized under zero, one, or multiple **Themes** and a shared **Tag** vocabulary across **Lessons** and **Assets**. Every **Asset** carries an editable display title and optional Markdown notes—covering both copied digital files (PDFs, images, audio, other files) with usage notes and standalone text-only **Assets** (for physical games or activity ideas with no file).

The sidebar remains **Theme**-first (**All**, **Unassigned**, and the user's **Themes**), while the main header adds a **Lessons | Assets** switcher so each **Theme** serves as one unified home for both its **Lessons** and its inspiration **Assets**. Inside the **Assets** tab, teachers can drop files or jot down text **Assets**, filter by clickable **Tag** pills (**AND** matching), **Asset** kind, **Unused** status, and instant search, inspect/edit any **Asset** in a slide-over **Asset** Inspector without losing grid scroll, and use persistent multi-select across filter changes to create a brand-new **Lesson** (inheriting the active **Theme** and the union of selected **Assets**' **Tags**) or add selected **Assets** to an existing **Lesson**. Both drag-and-drop and the split **Add Files** button default safely to Copy while supporting an explicit **⌘** Move mode that copies, verifies, and moves originals to macOS Trash with live visual feedback. Weekly **Bundles** stay strictly **Lessons**-only and automatically include linked text **Assets** and file **Asset** notes in each **Lesson**'s exported notes sheet.

## User Stories

### Standalone & Reusable Asset Model

1. As a teacher, I want to store an **Asset** in my **Vault** without attaching it to any **Lesson**, so that I can build a browsable inspiration pool before planning specific **Lessons**.
2. As a teacher, I want to link a single **Asset** to multiple **Lessons** (many-to-many), so that a favorite bingo sheet or song can be reused across age groups without duplicating files.
3. As a teacher, I want deleting a **Lesson** to keep all of its linked **Assets** intact in my **Vault** and in any other **Lessons**, so that cleaning up an old **Lesson** never destroys reusable teaching items.
4. As a teacher, I want every **Asset** to belong to zero, one, or multiple **Themes** (with zero **Themes** landing in **Unassigned**), so that cross-cutting items like a winter song can live in both *Christmas* and *Weather & Seasons*, and quick imports can be sorted later.
5. As a teacher, I want deleting a **Theme** to leave all of its **Assets** (as well as its **Lessons**) intact in **All** and **Unassigned**, so that reorganizing my curriculum sidebar never deletes teaching items.
6. As a teacher, I want **Tags** to be a single shared vocabulary across both **Lessons** and **Assets**, so that typing `#craft` or `#game` autocompletes consistently everywhere without duplicate tag lists.
7. As a teacher, I want unused **Tags** to be pruned automatically only when neither any **Lesson** nor any **Asset** uses them, so that **Tags** used strictly on standalone **Assets** are never lost when editing **Lessons**.
8. As a teacher, I want every **Asset** to have an editable display title (defaulting to the filename for file **Assets**, without renaming the underlying file on disk), so that messy download filenames like `scan_04_final_v2.pdf` read cleanly while browsing.
9. As a teacher, I want to add optional Markdown notes/instructions to any file **Asset**, so that I can record age suitability, folding steps for a craft template, or printing instructions right on the **Asset**.
10. As a teacher, I want to create a text-only **Asset** with a title and Markdown body and no external file, so that I can store physical games or classroom activity ideas (such as *Christmas Freeze Dance*) right alongside PDFs and images under the same **Themes** and **Tags**.
11. As a teacher, I want structured physical **Props** to remain strictly on **Lessons** (while letting me jot supply reminders in an **Asset**'s notes), so that **Assets** stay lightweight and my weekly **Bundle** **Prop** checklist remains predictable.

### Theme-First Navigation & Browsing Assets

12. As a teacher, I want the left sidebar to stay **Theme**-first with **All**, **Unassigned**, and my **Themes**, so that my curriculum structure stays simple and familiar.
13. As a teacher, I want a **Lessons | Assets** switcher in the main header for **All**, **Unassigned**, and every **Theme**, so that clicking *Christmas* lets me flip effortlessly between my *Christmas* **Lessons** and my *Christmas* **Assets** without losing my **Theme** context.
14. As a teacher browsing the **Assets** tab, I want to switch between visual grid view and compact list view using the existing view toggle, so that I can scan thumbnails visually or scan many titles quickly.
15. As a teacher viewing file **Assets** in the grid, I want to see visual thumbnails for images and PDFs, distinct type icons for audio and other files, the display title, **Theme** chips, **Tag** pills, an indicator when the **Asset** has notes, and a badge showing how many **Lessons** use it, so that I can evaluate items at a glance.
16. As a teacher viewing text-only **Assets** in the grid, I want to see a clean note-preview card showing the title, an excerpt of its Markdown instructions, **Theme** chips, **Tag** pills, and its linked **Lesson** count, so that physical game ideas are just as scannable as worksheets.

### Filtering & Instant Search

17. As a teacher in the **Assets** tab, I want a compact filter bar showing clickable **Tag** pills for **Tags** used by **Assets** in the current scope (**All**, **Unassigned**, or the active **Theme**), so that I can click `#worksheet`, `#game`, or `#craft` immediately without typing.
18. As a teacher selecting multiple **Tag** pills in the **Assets** filter bar, I want **AND** matching (showing **Assets** that carry all selected **Tags**), so that I can narrow down combinations like `#craft` + `#preschool`.
19. As a teacher in the **Assets** tab, I want the available **Tag** pills for the current scope to stay visible even while one or more **Tag** filters are active, so that switching from `#worksheet` to `#game` takes a single click.
20. As a teacher in the **Assets** tab, I want to filter by **Asset** kind (*All*, *PDF*, *Image*, *Audio*, *Text*, *Other*), so that I can quickly look only at printable PDFs or only at text game ideas.
21. As a teacher in the **Assets** tab, I want an **Unused** filter toggle showing only **Assets** linked to zero **Lessons**, so that I can spot fresh or forgotten inspiration items I have not yet used in a **Lesson**.
22. As a teacher in the **Assets** tab, I want the top search bar to match **Asset** titles, original filenames, Markdown notes, and attached **Tags** within the active scope (with a quick action to broaden search to **All** **Assets**), so that I can find any file or game idea from a single keyword.
23. As a teacher searching in the **Lessons** tab, I want search to match linked **Asset** display titles and notes in addition to filenames, **Lesson** titles, aims/notes, **Props**, and **Lesson** **Tags**, so that renamed or text-only **Assets** are also discoverable via their **Lessons**.

### Adding, Importing & Copy vs. Move (`⌘`) Workflows

24. As a teacher in the **Assets** tab, I want to drag and drop files anywhere onto the view or click **Add Files**, so that I can rapidly stock a **Theme** with worksheets, images, and audio.
25. As a teacher in the **Assets** tab, I want newly dropped files or newly created text **Assets** to automatically inherit the currently open **Theme** (and any active **Tag** filters), so that dropping ten worksheets while viewing *Christmas* + `#worksheet` requires zero repetitive tagging.
26. As a teacher importing a file or creating a text **Asset** directly inside a **Lesson**, I want that new **Asset** to automatically snapshot the **Lesson**'s current **Themes** at creation time (while remaining independent of later **Theme** edits on the **Lesson**), so that it is immediately discoverable in that **Theme**'s **Assets** tab rather than stranded in **Unassigned**.
27. As a teacher creating a text-only **Asset** (from either the **Assets** tab or inside a **Lesson**), I want a clean creation dialog where I can enter a title, Markdown instructions, **Themes**, and **Tags**, and cancel cleanly without leaving empty placeholder records behind.
28. As a teacher dragging files from Finder into either the **Assets** tab or a **Lesson**, I want default drag-and-drop to **copy** files into the **Vault** (showing a clear *"Drop to copy into Vault"* overlay and the existing opt-in *"Move originals to Trash?"* toast afterward), so that accidental data loss is impossible.
29. As a teacher dragging files from Finder into either the **Assets** tab or a **Lesson**, I want holding the **⌘ Command** key to dynamically flip the drop overlay color and label live to *"⌘ Held — Drop to move into Vault (originals will be moved to macOS Trash)"* even before the app window has focus, so that I always have unmistakable visual confirmation before releasing the mouse.
30. As a teacher dropping files with **⌘ Command** held, I want the app to copy and verify every file into the **Vault** first and only then move the verified originals to **macOS Trash** (never permanently deleting them and skipping the redundant post-import trash prompt), so that tidying my Downloads folder is fast and recoverable.
31. As a teacher using the **Add Files** button (in both the **Assets** tab and **Lesson** detail), I want a split **Add Files | ▾** button where clicking the main button copies by default, clicking **▾** offers explicit **Copy Files into Vault…** and **Move Files into Vault… (originals → Trash)** options, and holding **⌘** flips the main button live to **⌘ Move Files**, so that button imports share the exact same safe default and muscle memory as drag-and-drop.

### Inspiration-to-Lesson & Lesson-to-Asset Workflows

32. As a teacher browsing *Christmas* **Assets** for inspiration, I want multi-select checkboxes on **Asset** cards whose selection **persists** across **Tag**, kind, **Unused**, and search filter changes, so that I can pick a `#worksheet`, switch to `#game` and pick a physical game, then switch to `#craft` and pick a craft template in one smooth pass.
33. As a teacher with one or more **Assets** selected, I want a floating bottom action bar showing the selection count with actions to **Create Lesson**, **Add to Existing Lesson…**, bulk **Add Tags / Themes**, and **Clear**, so that turning inspiration into a **Lesson** or batch-organizing a drop takes one click.
34. As a teacher clicking **Create Lesson** from selected **Assets**, I want the new **Lesson** to be pre-assigned to the active **Theme** (or shared **Themes** when in **All**), linked to all selected **Assets**, pre-populated with the union of the selected **Assets**' **Tags**, and opened immediately in **Lesson** detail so I can add its title, learning aims, and **Props**.
35. As a teacher clicking **Add to Existing Lesson…** from selected **Assets**, I want a quick searchable picker of my **Lessons** to link all selected **Assets** without duplicating any already-linked **Asset**, so that I can enrich an existing **Lesson** from the **Assets** tab.
36. As a teacher editing a **Lesson**, I want a **Link Existing Asset…** button opening a searchable picker (defaulting to the **Lesson**'s **Theme** and filterable by **Theme**, **Tag**, and kind, with already-linked **Assets** clearly marked), so that I can pull existing **Vault** **Assets** into a **Lesson** while writing it.
37. As a teacher editing a **Lesson**, I want a **New Text Asset** button right alongside **Add Files** and **Link Existing Asset…**, so that I can jot down a reusable physical game idea on the fly without leaving the **Lesson**.

### Asset Inspector, Unlinking, Deletion & Migration

38. As a teacher clicking any **Asset** (from either the **Assets** tab or inside a **Lesson**), I want a slide-over **Asset** Inspector drawer to open over the current view without losing my grid scroll position or active filters, so that I can skim, preview, annotate, and tag many **Assets** rapidly.
39. As a teacher using the **Asset** Inspector, I want to preview file **Assets** (image, PDF, audio, or missing-file warning with *Open in Default App* and *Reveal in Finder*), edit the title and Markdown notes with autosave, manage **Themes** and **Tags**, and see clickable **Used in Lessons** links that jump straight to any linked **Lesson**.
40. As a teacher editing a shared **Asset**'s title or notes, I want the change to update live everywhere that **Asset** is linked across my **Lessons**, so that improvements to craft instructions or game rules stay in one source of truth.
41. As a teacher removing an **Asset** inside a **Lesson**, I want the action to clearly **unlink** the **Asset** from that **Lesson** only (clearing and falling back the **Lesson** cover if it was the cover, while leaving the **Asset** intact in the **Vault** and other **Lessons**), so that editing a **Lesson** never accidentally trashes a shared file.
42. As a teacher permanently deleting an **Asset** from the **Assets** tab or **Asset** Inspector, I want a confirmation dialog listing any **Lessons** that currently use it before its file (if any) is moved to macOS Trash and its record is removed from the **Vault**, so that I never silently break a **Lesson** that depends on it.
43. As a teacher opening an existing **Vault** created before this update, I want all existing **Lessons**, covers, and files to migrate automatically—preserving every **Lesson** link, inheriting each **Lesson**'s **Themes** onto its existing **Assets**, and reorganizing files into asset-scoped **Vault** folders without losing or crashing on any missing files—so that upgrading is completely seamless.

### Weekly Bundles with Text Assets & Asset Notes

44. As a teacher building a weekly **Bundle**, I want **Bundles** to remain strictly **Lessons**-only, so that my weekly export workflow stays structured around complete **Lessons**.
45. As a teacher exporting a **Bundle** containing a **Lesson** with linked text-only **Assets** or file **Assets** that carry notes, I want an **Assets & Activity Notes** section appended inside that **Lesson**'s `00_Lesson_Notes.txt` containing the title and notes of each text **Asset** and annotated file **Asset**, so that every game rule and craft instruction prints cleanly on one sheet without cluttering the folder with extra text files.
46. As a teacher estimating or exporting a **Bundle** containing text-only **Assets**, I want text **Assets** never to be flagged as missing files on disk and to contribute smoothly to the **Lesson**'s exported notes, so that my WeChat size estimate and export warnings remain accurate.

## Implementation Decisions

### Domain Model & Storage Architecture (ADR-0003)

- **Single Canonical Asset Entity**: Keep one unified **Asset** model representing both file-backed items (`image`, `pdf`, `audio`, `other`) and file-less text items (`text`). Every **Asset** carries `title`, `notes_markdown`, nullable `filename` and `relative_path` (enforced by a database check invariant: `text` has both null; non-`text` has both non-null), `mime_type`, `kind`, `size_bytes`, `created_at`, and `updated_at`, plus hydrated `is_missing`, `theme_ids`, `tags`, and `lesson_ids`.
- **Many-to-Many Join Tables**: Introduce `lesson_assets` (with `sort_order` and `created_at`), `asset_themes`, and `asset_tags` with cascading deletes. `lessons.cover_asset_id` continues referencing `assets(id)` with `ON DELETE SET NULL`, and unlinking an **Asset** from a **Lesson** explicitly clears `cover_asset_id` if it matches so cover fallback resolves automatically to the next linked visual **Asset**.
- **Shared Tag Lifecycle**: Extend orphan-tag cleanup to prune a **Tag** only when it has zero rows in `lesson_tags` **and** zero rows in `asset_tags`, invoked consistently on detaching tags or deleting either a **Lesson** or an **Asset**.
- **Theme Counts**: Enrich **Theme** summaries with both `lesson_count` and `asset_count` computed via independent correlated subqueries to avoid multi-join row multiplication.
- **Asset-Scoped Disk Layout & Safe Migration**: Per ADR-0002 and ADR-0003, file **Assets** live at `assets/<asset_id>/<filename>` inside the **Vault**, while text-only **Assets** and **Asset** notes live in SQLite alongside **Lesson** notes. Opening a v1 **Vault** runs:
  1. Database migration v2 (using SQLite's safe table-rebuild sequence with foreign keys temporarily disabled outside the transaction and verified via `PRAGMA foreign_key_check` afterward), backfilling `title = filename`, `lesson_assets`, and `asset_themes` from each legacy **Asset**'s original **Lesson**.
  2. Idempotent **Vault**-open disk migration relocating legacy `assets/<lesson_id>/<filename>` files to `assets/<asset_id>/<filename>`, updating `relative_path`, removing empty legacy folders, and tolerating externally missing files cleanly.
- **Lesson Deletion Invariant**: Deleting a **Lesson** never touches disk files under `assets/`; only deleting an **Asset** moves its file (and cleans its empty asset folder) to macOS Trash.

### Backend Module Organization & Commands

- **Domain-Split Tauri Command Layer**: Per repository code-organization standards, split the Tauri command module into domain-focused submodules (`themes`, `lessons`, `tags`, `props`, `assets`, `bundle`) mirroring the database module, keeping the root command module strictly for shared application state, **Vault** lifecycle commands, modifier inspection, and submodule exports.
- **Unified File Import Contract**: Consolidate file importing into a single `import_file_assets` operation accepting source paths, explicit `theme_ids`, `tag_names`, optional `lesson_id`, and `move_originals`. When `lesson_id` is supplied, the **Lesson**'s current **Themes** are snapshotted and merged onto the newly created **Assets** and the **Assets** are linked to that **Lesson**. When `move_originals` is true, verified external originals are trashed immediately via the trash adapter only after copy, metadata verification, and database insertion succeed (returning a `trashed_original_count` and leaving `verified_original_paths` empty so the opt-in toast is suppressed).
- **Bulk & Inspiration-to-Lesson Operations**: Provide dedicated backend operations for `create_text_asset`, `list_assets` (supporting scope, **AND** multi-tag filtering, kind filter, `unused_only`, and escaped case-insensitive search across title/filename/notes/tags), `list_scoped_asset_tags` (returning all **Tags** used by **Assets** in the current scope independent of active **Tag** filters), `list_asset_lessons`, `update_asset`, `set_asset_themes`, `attach_tag_to_asset`, `detach_tag_from_asset`, `bulk_add_asset_tags`, `bulk_add_asset_themes`, `link_assets_to_lesson`, `unlink_asset_from_lesson`, and `create_lesson_from_assets` (atomically creating the **Lesson**, assigning **Themes**, linking **Assets**, and copying the union of selected **Assets**' **Tags**).
- **Native macOS `⌘ Command` Detection**: Add a tiny platform-gated modifier module querying macOS CoreGraphics `CGEventSourceFlagsState` (read-only combined session state, zero Accessibility permissions required) exposed as `is_command_key_pressed`, returning `false` on non-macOS targets.

### Bundle Export Behavior

- **Estimate**: Text **Assets** contribute nominal text overhead rather than binary bytes and are never reported as missing files.
- **Notes Rendering**: When a **Lesson** has any linked text **Assets** or any linked file **Assets** with non-empty `notes_markdown`, append an **Assets & Activity Notes** section to that **Lesson**'s `00_Lesson_Notes.txt` showing each item's title (plus filename for file **Assets**) and notes.
- **Archive Writing**: Skip `text` **Assets** during binary file copying into the ZIP archive while continuing to export all file **Assets** normally.

### Frontend State, Components & Interactions

- **Vault Adapter Parity**: Extend the frontend **Vault** adapter contract with all new **Asset**, **Lesson**-linking, bulk-tagging/theming, and `isCommandKeyPressed` methods, implemented identically in both the Tauri adapter and the in-memory test adapter.
- **Reactive Store Synchronization**: Extend the Svelte store with `activeTab` (`lessons` | `assets`), `assets`, `scopedAssetTags`, `assetFilterTagIds`, `assetFilterKind`, `assetUnusedOnly`, persistent `selectedAssetIds`, and `inspectedAsset` / `inspectedAssetLessons`. Mutations to any **Asset** refresh and synchronize affected **Lessons**, **Themes**, **Tags**, active **Lesson** detail, inspected **Asset**, and **Bundle** estimates.
- **Navigation & Header**: Rename sidebar `All Lessons` to `All`, add the **`Lessons | Assets`** segmented tab switcher in the header, and switch header actions contextually (**New Lesson** on **Lessons** tab; split **Add Files | ▾** + **New Text Asset** on **Assets** tab).
- **Copy vs. Move UI Consistency**:
  - **Split `Add Files | ▾` Button**: Tracks window `metaKey` state so holding **⌘** flips the primary button live from **Add Files** (Copy) to amber **⌘ Move Files** (Move); the **▾** dropdown offers explicit **Copy Files into Vault…** and **Move Files into Vault… (originals → Trash)**. Reused identically in the **Assets** tab and **Lesson** detail.
  - **Live File Drop Overlay**: Subscribes to file drop events; while hovering over the window, polls `isCommandKeyPressed` at a short interval to toggle the overlay live between Copy and **⌘ Move (originals → macOS Trash)**, and re-queries `isCommandKeyPressed` at drop time before dispatching import. Reused in both the **Assets** tab and **Lesson** detail.
- **Asset Library, Inspector & Modals**:
  - **Asset Library View**: Renders the filter bar (**Tag** pills with **AND** matching, kind pills, **Unused** toggle, Clear), Grid and List layouts (reusing thumbnail rendering with a text-note card variant), persistent multi-select checkboxes, and a floating selection bar (**Create Lesson**, **Add to Lesson…**, bulk **Tag / Theme…**, **Clear**).
  - **Asset Inspector Drawer**: Slide-over panel preserving scroll/filters underneath; reuses the existing Markdown notes editor and **Tag** autocomplete picker, adds file preview + *Open in Default App* / *Reveal in Finder*, editable title, **Theme** multi-select chips, clickable **Used in Lessons** links, and **Delete Asset** confirmation dialog listing affected **Lessons**.
  - **Lesson Detail Updates**: Replaces per-**Asset** delete with **Unlink from Lesson**, adds **Link Existing Asset…** modal (defaulting to the **Lesson**'s **Theme**), adds **New Text Asset** modal, and opens the **Asset** Inspector when clicking any linked **Asset**.

## Testing Decisions

### What Makes a Good Test

Tests should verify observable external behavior and persisted domain invariants—never internal helper details, SQL strings, or component internals. Every test should assert what a teacher or **Vault** consumer actually experiences: migrated data stays intact, shared files survive **Lesson** deletion, filters compose accurately, persistent selection produces the expected **Lesson** with inherited **Themes** and **Tags**, and Move mode copies and verifies before trashing originals.

### Testing Seams & Modules Covered

Reuse the codebase's two existing top-level seams with no new architectural seams:

1. **Frontend UI & Store Seam (`VaultAdapter` via `InMemoryVaultAdapter` + fake `PdfRenderer`)**:
   - **Full App Integration Tests** (prior art: existing `App` integration test suite) and **Store Tests** (prior art: existing `VaultStore` unit test suite) verifying:
     - Switching **Lessons | Assets** inside **All**, **Unassigned**, and **Themes**.
     - Creating standalone file and text **Assets** (inheriting active **Theme** and active **Tag** filters), and creating **Assets** inside a **Lesson** (snapshotting the **Lesson**'s **Themes**).
     - Filtering by multiple **Tag** pills (**AND**), kind, **Unused**, and search (including scope retention of available **Tag** pills).
     - Persistent multi-select across filter switches → **Create Lesson from X Assets** (verifying **Theme**, linked **Assets**, and union of **Tags**), **Add to Existing Lesson…**, and bulk **Tag**/**Theme** assignment.
     - **Link Existing Asset…** modal from inside **Lesson** detail.
     - **Asset** Inspector live edits propagating immediately to linked **Lessons**, **Unlink** inside a **Lesson** keeping the **Asset** in the **Vault**, and **Delete Asset** warning about affected **Lessons**.
     - Split **Add Files | ▾** Copy default, explicit Move menu item, live **⌘** key flip, and **⌘**+drag-and-drop overlay switching & Move dispatch.
2. **Rust Backend Seam (`Vault` + `TrashAdapter` via `FakeTrashAdapter` over `TempDir` and real SQLite, plus `Database::open_in_memory()`)**:
   - **Database & Migration Tests** (prior art: existing database module test suites) verifying v1 → v2 schema migration, `CHECK` constraints for file vs. text **Assets**, many-to-many **Asset ↔ Lesson** / **Asset ↔ Theme** / **Asset ↔ Tag** queries, **AND** multi-tag filtering, `unused_only`, `create_lesson_from_assets`, cover fallback on unlink, and shared **Tag** orphan pruning across both **Lessons** and **Assets**.
   - **Vault Filesystem & Bundle Tests** (prior art: existing **Vault** asset and bundle test suites) verifying legacy disk path migration (including missing-file tolerance), copy vs. `move_originals` trashing via `FakeTrashAdapter`, rollback on failure, **Lesson** deletion never touching shared files on disk, **Asset** deletion trashing only its own file and cleaning its folder, and **Bundle** estimation/ZIP export rendering text **Assets** and file **Asset** notes into `00_Lesson_Notes.txt`.

## Out of Scope

- Exporting loose standalone **Assets** directly in a weekly **Bundle** without attaching them to a **Lesson** (**Bundles** stay **Lessons**-only).
- Structured **Props** attached directly to **Assets** (**Props** remain strictly on **Lessons**).
- Mirroring text-only **Assets** or **Asset** notes as separate editable `.md` files on disk (kept in SQLite per ADR-0003).
- Renaming underlying files on disk when editing an **Asset**'s display title (display title is metadata; real filename is preserved on disk and export).
- Attaching multiple binary files to a single **Asset** or converting an existing text **Asset** into a file **Asset** in place.
- Automated OS-level synthetic Finder drag-and-drop UI tests for CoreGraphics `CGEventSourceFlagsState` (verified via the `VaultAdapter` seam in automated tests and manually in desktop dev mode).

## Further Notes

- Canonical domain vocabulary from the repository glossary (**Theme**, **Tag**, **Lesson**, **Prop**, **Asset**, **Vault**, **Bundle**) has already been updated and should be used consistently in all UI copy, types, database tables, and tests.
- Architectural rationale for many-to-many ownership, asset-scoped disk layout (`assets/<asset_id>/<filename>`), and SQLite-stored text **Assets**/notes is documented in ADR-0003 alongside ADR-0001 and ADR-0002.
- The companion implementation plan in the session artifact directory maps out the concrete file-by-file execution sequence and manual macOS verification checklist.

## Comments

- All 8 tickets and code review fixes implemented and verified on integration branch `feat/standalone-reusable-assets` (through `79b8371`).
