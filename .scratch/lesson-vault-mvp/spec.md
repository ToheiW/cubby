# Lesson Asset & Prep Vault — MVP Specification

Status: resolved

## Problem Statement

Teaching young learners requires juggling two tightly coupled kinds of preparation for every **Lesson**: digital **Assets** (worksheets, flashcards, craft templates, images, audio clips) and physical **Props** (instruments, blindfolds, art items), alongside written learning aims and teaching notes. Today those pieces are scattered across Finder folders, downloads, notes apps, and chat threads. Files go missing or break when folders are reorganized, revisiting a **Lesson** months later requires hunting down what **Props** and **Assets** belong together, and assembling a week's worth of materials to transfer via WeChat to a Windows school PC for printing is repetitive, error-prone, and prone to macOS archive clutter and invalid Windows filenames.

## Solution

Lesson Asset & Prep Vault is a single-user, offline-first macOS desktop application built around a self-contained local **Vault** folder. A teacher organizes reusable **Lessons** across curriculum **Themes** and descriptive **Tags**, writes aims and notes in a clean live-formatting Markdown editor, lists required physical **Props**, and drops any digital **Assets** directly into the **Lesson** where they are safely copied into the **Vault**. When prepping for an upcoming week, the teacher adds **Lessons** from any **Themes** into a collapsible **Bundle** drawer, checks the live WeChat file-size estimate, and exports a single clean, Windows-friendly ZIP archive straight to Downloads — complete with a root weekly **Prop** checklist text file and numbered per-**Lesson** folders containing plain-text notes and sanitized **Assets** — immediately revealed in Finder to drag straight into WeChat.

## User Stories

### Vault Setup & Management

1. As a teacher launching the app for the first time, I want to be prompted to create a new **Vault** folder or open an existing **Vault** folder (Obsidian-style), so that I control where my entire teaching **Vault** lives on my Mac (for example in my home directory or iCloud Drive).
2. As a teacher opening an existing **Vault** folder on a new Mac or after moving the folder, I want the app to load all existing **Themes**, **Tags**, **Lessons**, **Props**, and **Assets** directly from that self-contained folder, so that backing up or relocating my data is just copying one folder.
3. As a teacher starting with a brand-new **Vault**, I want to land on a clean empty state with clear actions to create my first **Theme** and **Lesson**, so that I am not cluttered with fake sample data I have to delete.
4. As a teacher using the app day to day, I want the app to remember my last opened **Vault** automatically on launch, so that I go straight to my **Lessons** without re-selecting the folder every time.
5. As a teacher who wants to relocate or switch **Vaults** later, I want an option to switch to another existing **Vault** or create a new one, so that I am never locked into my first folder choice.

### Themes & Sidebar Navigation

6. As a teacher, I want a dark left sidebar displaying **All Lessons**, **Unassigned**, and my list of **Themes**, so that I can jump directly to any curriculum area or see everything at once.
7. As a teacher, I want to create a new **Theme** with a name and a chosen icon and color accent, so that my sidebar feels visual and easy to scan.
8. As a teacher, I want to rename a **Theme** and edit its icon or color at any time, so that my curriculum structure can evolve naturally.
9. As a teacher, I want to drag to reorder **Themes** in the sidebar, so that my current or most frequently taught **Themes** stay at the top.
10. As a teacher, I want to delete a **Theme** without deleting any of the **Lessons** inside it, so that removing an outdated curriculum grouping never destroys my reusable **Lessons** (any **Lesson** left with zero **Themes** remains accessible under **All Lessons** and **Unassigned**).
11. As a teacher, I want to assign a single **Lesson** to multiple **Themes** (many-to-many), so that a versatile activity like a listening game can appear under both *The Senses* and *Music* without duplicating files.
12. As a teacher, I want to leave a **Lesson** unassigned to any **Theme** while drafting it, so that I can capture ideas quickly and organize them later via the **Unassigned** view.

### Tags & Filtering

13. As a teacher, I want to attach multiple freeform **Tags** (such as *Songs/Tambourins* or *Craft*) to any **Lesson** independently of its **Themes**, so that I can classify activity types and focus areas across the curriculum.
14. As a teacher editing a **Lesson**, I want an inline **Tag** input with autocomplete suggestions from existing **Tags** that creates a new **Tag** on Enter, so that tagging stays fast and avoids accidental duplicates.
15. As a teacher, I want to remove a **Tag** from a **Lesson** with one click, and have unused **Tags** cleaned up automatically, so that my **Tag** suggestions stay tidy.
16. As a teacher browsing **Lessons**, I want to click any **Tag** pill on a **Lesson** to filter the view by that **Tag** (and easily clear the filter), so that I can quickly find every craft or song **Lesson**.

### Visual Browsing, Grid/List Views & Search

17. As a teacher viewing a **Theme**, **All Lessons**, or **Unassigned**, I want to browse **Lessons** in a visual multi-column card grid showing each **Lesson**'s cover thumbnail, title, **Theme**/**Tag** pills, and quick **Bundle** toggle, so that I can recognize lessons at a glance by their worksheets or photos.
18. As a teacher with many **Lessons**, I want to toggle between the visual grid view and a compact list view in the top bar, so that I can either scan visually or scan many titles quickly.
19. As a teacher looking for a specific activity or worksheet, I want an instant search bar in the top bar that matches **Lesson** titles, aims/notes, **Props**, **Tags**, and **Asset** filenames, so that I can locate a **Lesson** even if I only remember one prop or filename.
20. As a teacher searching within a selected **Theme**, I want clear feedback on the active **Theme** and **Tag** filters alongside search (with a quick way to search across **All Lessons**), so that I never miss a match hidden in another **Theme**.
21. As a teacher, I want to create a new **Lesson** from the current view (pre-linking it to the active **Theme** if one is selected), so that adding a new teaching plan takes a single click.
22. As a teacher, I want to delete a **Lesson** only after confirming in a confirmation dialog, with its **Vault** **Asset** files moved safely to macOS Trash, so that accidental deletion is both hard to trigger and recoverable.

### Lesson Detail, Aims/Notes & Props

23. As a teacher inspecting a **Lesson**, I want to edit its title inline and manage its assigned **Themes** and **Tags** right in the header, so that metadata updates feel immediate.
24. As a teacher writing learning aims, activity steps, and teaching notes, I want a live-formatting WYSIWYG Markdown editor (supporting headings, bold/italic, bulleted/numbered lists, and Markdown shortcuts) that stores clean Markdown underneath, so that editing feels as fluid as Notion or Obsidian while exporting cleanly as plain text.
25. As a teacher editing a **Lesson**, I want all changes to title, notes, **Themes**, **Tags**, and **Props** to auto-save automatically after a short debounce without needing a Save button, with subtle save-state feedback if an error occurs, so that I never lose prep notes.
26. As a teacher preparing classroom setup, I want to add, edit, reorder, and remove physical **Props** on a **Lesson** as a clean stateless list (without persistent checkboxes on the **Lesson** itself), so that reusing a **Lesson** months later never shows stale checked-off state from a previous term.

### Assets, Import Safety, Thumbnails & Quick Preview

27. As a teacher adding teaching files to a **Lesson**, I want to drag and drop one or more files from Finder (or choose them via a native file picker) into the **Asset** drop zone, accepting any file type (PDFs, images, audio clips, documents, craft templates), so that every file needed for class lives in one place.
28. As a teacher importing files, I want the app to copy every imported file into the **Lesson**'s folder inside the **Vault** and record it in the **Vault** database before confirming success, so that moving or renaming the original files later never breaks my **Lesson**.
29. As a teacher importing files from Desktop or Downloads, I want a post-import toast offering a one-click **"Move originals to Trash?"** action after the copy has succeeded, moving originals to macOS Trash (never permanent deletion), so that I can keep my Mac clutter-free without risking data loss.
30. As a teacher importing a file whose name matches an existing **Asset** in the same **Lesson**, I want the app to automatically deduplicate the filename (for example appending `(2)` before the extension), so that importing a revised worksheet never silently overwrites the earlier version.
31. As a teacher visually scanning **Assets** and **Lesson** cards, I want real thumbnails rendered for image **Assets** and real first-page thumbnails rendered for PDF **Assets** (via `pdf.js`), with crisp file-type icons for audio clips and other file formats, so that worksheets and flashcards are immediately recognizable.
32. As a teacher, I want each **Lesson** to automatically use its first image or PDF **Asset** as its grid cover thumbnail, and I want a **"Set as Cover"** action on any visual **Asset** to override it, so that every **Lesson** looks great with zero effort while still letting me pick the best preview image.
33. As a teacher reviewing a **Lesson**'s **Assets**, I want clicking an **Asset** to open an in-app Quick Preview (image lightbox, interactive `pdf.js` page viewer, or inline HTML5 audio player), so that I can verify worksheets, flashcards, and listening tracks without leaving the app.
34. As a teacher who needs to edit or print a single **Asset** directly on my Mac, I want quick actions on every **Asset** (and inside Quick Preview) to **Open in Default App** and **Reveal in Finder**, so that native macOS tools are always one click away.
35. As a teacher removing an unwanted **Asset** from a **Lesson**, I want deleting it to move the file in the **Vault** to macOS Trash and remove it from the **Lesson** (automatically updating the **Lesson** cover if the deleted **Asset** was the cover), so that cleanup is safe and leaves no broken thumbnails.
36. As a teacher who manually moved or deleted a file inside the **Vault** folder using Finder, I want the app to handle the missing file gracefully by showing a clear **"Missing file"** badge on that **Asset** instead of crashing, so that the rest of the **Lesson** remains usable.

### Weekly Bundle Export (WeChat & Windows School PC Ready)

37. As a teacher prepping for the upcoming week, I want a collapsible right-side **Bundle** drawer accessible from both the browsing grid/list and the **Lesson** detail view (with a top-bar badge showing the current count), so that I can assemble my week seamlessly while navigating across **Themes**.
38. As a teacher browsing cards or viewing a **Lesson**, I want a quick one-click toggle to add or remove a **Lesson** from the current **Bundle** queue, supporting **Lessons** from multiple **Themes** in the same **Bundle**, so that cross-curricular weeks are effortless to pack.
39. As a teacher organizing my teaching sequence for the week, I want to drag to reorder **Lessons** inside the **Bundle** drawer (and remove individual **Lessons** or clear the queue), so that the numbered folders in the exported ZIP match the exact order I will teach them.
40. As a teacher sending weekly materials through WeChat, I want a live estimated total file size indicator in the **Bundle** drawer that stays green under 100 MB, shows an amber warning between 100 MB and 200 MB, and shows a red warning above 200 MB without blocking export, so that I stay aware of WeChat transfer limits while remaining in control.
41. As a teacher clicking **"Export .ZIP for WeChat"**, I want one-click export that writes a dated ZIP archive directly to my Downloads folder (auto-incrementing the filename if an export already exists for today) and immediately reveals it in Finder, so that I can drag it straight into WeChat with zero extra dialogs.
42. As a teacher unzipping the **Bundle** on a Windows school computer, I want the ZIP archive to contain zero macOS metadata clutter (no `__MACOSX` or `.DS_Store` files) and Windows-safe sanitized folder and file names (stripping forbidden Windows characters and reserved edge cases), so that extraction on a school PC never errors.
43. As a teacher printing and opening materials on a school computer, I want the exported ZIP to use a plain, readable folder structure with no HTML files: a root weekly **Prop** checklist plain-text file (using printable `[ ]` checkboxes grouped by numbered **Lesson**) and one numbered subfolder per **Lesson** containing a plain-text **Lesson** notes file (title, aims, notes, and **Props**) alongside all of that **Lesson**'s **Assets**, so that every text file opens cleanly in Windows Notepad and every printable **Asset** is immediately accessible.
44. As a teacher exporting a **Bundle** where one **Asset** file is missing on disk, I want the exporter to warn me clearly about the missing file(s) rather than failing silently or crashing, so that I know immediately if something needs to be re-imported before sending to school.

## Implementation Decisions

### Architectural Layering & Module Boundaries

- **Desktop runtime**: Built on Tauri v2 (Rust backend + macOS WKWebView frontend) per ADR-0001, scoped strictly to single-user offline macOS usage.
- **Self-contained Vault**: Managed via an Obsidian-style first-launch prompt to open or create a **Vault** directory per ADR-0002. The active **Vault** path is persisted in lightweight Tauri app preferences; the **Vault** directory itself contains the SQLite database and per-**Lesson** **Asset** folders, with no background Finder file watcher in v1.
- **Strict module layering across two runtimes**:
  - **Rust `db` module**: Owns the bundled `rusqlite` SQLite connection, embedded forward-only schema migrations, WAL mode and foreign-key enforcement, and all relational queries for **Themes**, **Tags**, **Lessons**, **Props**, **Assets**, and search. Exposes clean Rust domain structs and typed errors; performs no filesystem or Tauri calls.
  - **Rust `vault` module**: Composes the `db` module with **Vault** filesystem management and **Bundle** ZIP generation. Coordinates multi-step mutations safely (for example, copying **Assets** to disk and computing file sizes before committing database rows, rolling back disk writes on database error), handles duplicate filename auto-renaming, detects missing files on disk, invokes a swappable OS trash interface for moving deleted **Assets**, deleted **Lessons**, and post-import originals to macOS Trash, and builds clean cross-platform ZIP archives using the Rust `zip` crate.
  - **Rust `tauri` module**: Thin IPC layer registering Tauri commands, holding managed application state (active **Vault** instance + persisted Vault path config), dynamically scoping Tauri's `asset://` protocol to the active **Vault** root whenever a **Vault** is opened or switched, and delegating native OS actions (folder picker, file picker, Reveal in Finder, Open in Default App). Command handlers stay thin wrappers that translate arguments/errors and delegate all business logic to the `vault` module.
  - **Frontend `types` module**: Hand-written TypeScript domain types and command payload/response interfaces mirroring the Rust IPC contracts (chosen over RC macro codegen for minimal Tauri v2 friction across ~15–20 commands).
  - **Frontend `adapter` module**: Defines the typed `VaultAdapter` interface plus its production Tauri implementation wrapping `invoke()`, `convertFileSrc()`, native file/folder pickers, Tauri drag-and-drop file path events, and OS open/reveal actions. All UI and store code talks exclusively to this interface.
  - **Frontend `store` module**: Svelte 5 rune-based reactive domain stores managing active **Vault** state, **Theme** list and selection (**All Lessons**, **Unassigned**, or specific **Theme**), active **Tag** filter, search query, grid/list view preference, currently inspected **Lesson** state with debounced auto-save, post-import trash toast state, and the ephemeral cross-**Theme** **Bundle** export queue (ordered **Lesson** list + live computed total size + WeChat threshold tier).
  - **Frontend `components` module**: Pure presentation and interaction Svelte 5 + Tailwind CSS components implementing the modern macOS visual aesthetic (dark left sidebar, light main content area, rounded cards): first-launch **Vault** picker, **Theme** sidebar (with create/edit/reorder/delete), top search bar and view/bundle controls, visual **Lesson** grid and compact list views, **Lesson** detail editor (header with **Theme**/**Tag** pickers, TipTap WYSIWYG Markdown editor, stateless **Props** list, drag-and-drop **Asset** zone), in-app Quick Preview modal (image lightbox, `pdf.js` viewer, HTML5 audio player), collapsible right-side **Bundle** drawer, and post-import Trash toast.

### Data Model & Schema Decisions

- **SQLite engine**: Bundled `rusqlite` with `PRAGMA foreign_keys = ON` and `PRAGMA journal_mode = WAL`, initialized via embedded SQL migrations on **Vault** open.
- **Relational schema**:
  - **Themes table**: unique ID, name, icon identifier, color token, `sort_order`, timestamps.
  - **Lessons table**: unique ID, title, `aims_markdown` (plain Markdown serialized by TipTap), nullable `cover_asset_id` (foreign key referencing **Assets** with `ON DELETE SET NULL` or updated automatically in application logic), timestamps.
  - **Lesson–Theme join table**: composite primary key `(lesson_id, theme_id)` with `ON DELETE CASCADE` on both sides so **Theme : Lesson** is strictly many-to-many and deleting a **Theme** never deletes **Lessons**.
  - **Tags table & Lesson–Tag join table**: unique ID, normalized case-insensitive unique name; many-to-many join with `ON DELETE CASCADE`; orphaned **Tags** with zero remaining **Lessons** are pruned automatically.
  - **Props table**: unique ID, `lesson_id` (`ON DELETE CASCADE`), text label, `sort_order`. Deliberately omits any `is_checked` column because **Props** are stateless requirements on a **Lesson**.
  - **Assets table**: unique ID, `lesson_id` (`ON DELETE CASCADE`), display filename, Vault-relative storage path, detected MIME type / kind, byte size (refreshed from disk if edited externally), `created_at`.
- **Search indexing**: Multi-field instant search executed in the `db` module across **Lesson** title, `aims_markdown`, linked **Prop** labels, linked **Tag** names, and linked **Asset** filenames, composable with the active **Theme** (**All Lessons** / **Unassigned** / specific **Theme**) and active **Tag** filter.

### Asset Handling, Editor & Preview Decisions

- **Copy-on-import + Trash toast**: Importing accepts an array of source filesystem paths (from Tauri drag-and-drop events or native file dialog). The `vault` module copies each file into the **Lesson**'s subfolder inside the **Vault**, auto-renaming collisions (`name (2).ext`, `name (3).ext`, ...), inserts the **Asset** metadata row, and returns the created **Assets** along with the verified original paths so the frontend can offer the post-import **"Move originals to Trash?"** toast. Clicking the toast action invokes a dedicated trash command that moves only those verified original paths to macOS Trash via the `trash` crate.
- **Cover selection**: When a **Lesson**'s `cover_asset_id` is unset (or its cover **Asset** is deleted), the cover resolves automatically to the earliest visual **Asset** (image or PDF) attached to the **Lesson**; manual **"Set as Cover"** updates `cover_asset_id` explicitly.
- **PDF thumbnails & previews**: Handled entirely in the frontend via `pdf.js` loading **Asset** bytes through Tauri's `asset://` protocol (`convertFileSrc()`), rendering crisp first-page thumbnails for cards and **Asset** tiles (with lightweight in-memory caching per session) and interactive page navigation inside Quick Preview. Images render directly via `asset://`; audio clips play via native HTML5 audio controls; other file types display crisp file-type icons and can open via macOS default app.
- **WYSIWYG Markdown editor**: Built on headless TipTap (ProseMirror core + starter formatting extensions + Markdown serialization) mounted inside a dedicated Svelte 5 component, styled with Tailwind to feel clean and native, emitting Markdown changes into a debounced auto-save handler.

### Weekly Bundle ZIP Export Decisions

- **Archive contents & structure**: Generated entirely in Rust using the `zip` crate with zero HTML files and zero macOS metadata entries (`__MACOSX`, `.DS_Store`):
  - Root plain-text checklist file (`00_Weekly_Prop_Checklist.txt`) formatted with Windows-friendly CRLF line endings, listing each included **Lesson** in queue order with `[ ]` checkbox lines for every **Prop** (or an explicit note if a **Lesson** has no **Props**).
  - One numbered subfolder per **Lesson** in queue order (`01_<Sanitized_Title>`, `02_<Sanitized_Title>`, ...), deduplicated if two queued **Lessons** share the same sanitized title.
  - Inside each **Lesson** subfolder: a plain-text notes file (`00_Lesson_Notes.txt`) containing the **Lesson** title, **Themes**, **Tags**, Markdown aims/notes, and **Props** list, followed by all existing **Asset** files for that **Lesson** with Windows-safe sanitized filenames (stripping/replacing `< > : " / \ | ? *`, control characters, trailing dots/spaces, and Windows reserved device names).
- **Destination & UX**: One-click export writes directly to the user's macOS Downloads directory using a dated filename (`Week_Prep_YYYY-MM-DD.zip`, auto-suffixed `-2`, `-3`, etc. if a file already exists for that day), triggers **Reveal in Finder** highlighting the new archive, and returns a structured export summary including any missing **Asset** files skipped with warnings.
- **WeChat size guardrail**: Live estimated total byte size sums the current on-disk sizes of all **Assets** across queued **Lessons** (plus nominal overhead for text files), displaying green (< 100 MB), amber (100–200 MB), and red (> 200 MB) indicators without blocking export.

## Testing Decisions

### What Makes a Good Test

- Tests verify **external behavior through module interfaces**, never private helper functions, internal SQL strings, or DOM implementation details.
- Backend tests run against **real SQLite databases, real temporary directories, and real ZIP archives** rather than mocking database or filesystem layers — asserting on actual persisted state, actual copied/renamed files, and unzipped archive contents.
- External OS desktop side effects (macOS Trash, Finder reveal, native dialogs, WKWebView IPC) are the only dependencies substituted in automated tests.

### Modules & Seams Under Test

1. **Rust `db` module (unit/integration tests against real SQLite)**:
   - Schema migrations run cleanly on a fresh database and are idempotent on reopen.
   - Full CRUD and ordering for **Themes** and **Props** (confirming stateless **Props** with no checked state).
   - Many-to-many **Theme : Lesson** and **Tag : Lesson** linking, verifying that deleting a **Theme** preserves its **Lessons** (leaving zero-**Theme** **Lessons** queryable as **Unassigned**) and that unused **Tags** are pruned.
   - Multi-field search across titles, aims/notes, **Props**, **Tags**, and **Asset** filenames combined with **Theme** and **Tag** filters.
   - Cover **Asset** auto-fallback when the explicit cover **Asset** is deleted.
2. **Rust `vault` module (integration tests against real `db` + real `TempDir` + fake `TrashAdapter`)**:
   - Creating a new **Vault** and reopening an existing **Vault** from disk.
   - Copy-on-import behavior, duplicate filename auto-renaming (`(2)`, `(3)`), rollback/atomicity if a copy fails, and post-import trashing of verified originals through the fake trash adapter.
   - Deleting **Assets** and **Lessons** moves Vault files via the trash adapter and cleans up DB state.
   - Missing-file detection when a Vault file is removed outside the app.
   - Full **Bundle** `.zip` export: verifying auto-numbered Downloads output filenames, absence of `__MACOSX`/`.DS_Store`, Windows-safe sanitization of hostile **Lesson** titles and **Asset** filenames, exact structure and CRLF contents of `00_Weekly_Prop_Checklist.txt` and per-**Lesson** `00_Lesson_Notes.txt`, preservation of queue ordering, live size calculation, and warning reporting when an **Asset** is missing on disk.
3. **Frontend `store` and `components` modules (Vitest + Testing Library against an in-memory `VaultAdapter` seam)**:
   - First-launch **Vault** picker gating and switching into an active **Vault**.
   - **Theme** sidebar navigation (**All Lessons**, **Unassigned**, individual **Themes**), **Tag** pill filtering, grid/list toggle, and instant search behavior.
   - **Lesson** editing flows: inline title, **Theme**/**Tag** chips, stateless **Props** list CRUD, and debounced auto-save calls through the adapter.
   - **Asset** import flow triggering the **"Move originals to Trash?"** toast and invoking trash only when explicitly clicked, plus **"Set as Cover"** and **"Missing file"** badge states.
   - Collapsible **Bundle** drawer flows: adding/removing **Lessons** across multiple **Themes**, reordering queue items, verifying green / amber (> 100 MB) / red (> 200 MB) WeChat size states, and triggering export.
4. **Rust `tauri` module & native macOS WKWebView integration**:
   - Kept deliberately thin (pass-through IPC registration and OS plugins) and verified via Rust compilation checks plus a manual smoke checklist in Tauri dev mode covering real Finder drag-and-drop, `asset://` image loading, `pdf.js` canvas thumbnail/preview rendering, real macOS Trash recovery, and **Reveal in Finder** after ZIP export.

### Prior Art

This is a greenfield repository with no pre-existing application code or test suite yet. These test patterns establish the initial testing baseline for both the Rust Cargo test suite and the frontend Vitest suite.

## Out of Scope

- Multi-user accounts, authentication, permissions, user avatars, or cloud sync infrastructure (users may optionally place their **Vault** folder in iCloud Drive themselves, but the app implements no sync engine).
- Cross-platform desktop support (Windows/Linux app builds) or Mac App Store signing/notarization/auto-update pipelines in v1.
- Saved or named **Bundle** history in SQLite (**Bundles** are strictly ephemeral export queues in v1).
- Persistent per-**Lesson** checked state on **Props** (`is_checked`).
- Card bookmarking / favorites functionality (dropped from mockup for v1).
- Background Finder filesystem watching for externally dropped files inside the **Vault** folder.
- Pre-seeded sample **Lessons** on first launch.
- HTML or PDF generation for exported prep sheets (exports use clean plain-text `.txt` files inside the `.zip` folder structure).
- Calendar scheduling, timetable views, in-app PDF editing, flashcard layout generation, and AI features (deferred to v2+).

## Further Notes

- **Domain glossary & ADRs**: All terminology strictly follows `GLOSSARY.md` (**Theme**, **Tag**, **Lesson**, **Prop**, **Asset**, **Vault**, **Bundle**) and honors ADR-0001 (Tauri v2 desktop shell) and ADR-0002 (self-contained managed **Vault**).
- **Visual design target**: Modern native macOS aesthetic matching the project UI mockup — dark charcoal left sidebar with iconed **Themes**, crisp light-gray/white main content area, rounded tactile **Lesson** cards with prominent worksheet/photo thumbnails, pill **Tag** badges, and a green primary **"Export .ZIP for WeChat"** action button in the **Bundle** drawer (omitting the mockup's user avatars and bookmark icons).
- **Future v2 readiness**: Keeping **Lessons**, aims/notes, **Props**, **Themes**, **Tags**, and **Assets** in normalized SQLite tables inside the self-contained **Vault** preserves a clean foundation for future AI-assisted tagging, activity suggestions, or saved **Bundles** without storage refactoring.

## Comments

- All 10 tickets and code review fixes implemented and verified on integration branch `feat/lesson-vault-mvp`.
