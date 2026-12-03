# Vault Inbox & Dock Drop Triage — Specification

Status: ready-for-agent

## Problem Statement

Teachers collect teaching files continuously from browsers, email, downloads, and existing nested archive folders (such as a multi-year `Teachers/` folder with dozens of subfolders). Today, getting those files into a **Vault** requires opening the app first and importing them directly as **Assets**, where untagged files immediately land in `All` and `Unassigned` alongside deliberately unassigned **Assets** and **Lessons**. Dragging a large batch of files in at once scatters them into `Unassigned` with no clear separation between "newly captured and not yet sorted" versus "already reviewed", and macOS offers no frictionless way to save a file directly into a watched **Vault** folder from another app or drop files onto the app's Dock icon for quick batch triage later.

## Solution

Add a filesystem-backed **Inbox** (`vault/inbox/`) inside every **Vault**, paired with macOS Dock icon drag-and-drop and a rapid Mail/Superhuman-style split-triage workspace:

- **Watched `vault/inbox/` folder inside every Vault**: Creating or opening a **Vault** automatically creates `vault/inbox/` on disk and watches it live (with debouncing plus open/focus rescans). Teachers can save directly into `vault/inbox/` from any browser or app, copy an entire deeply nested folder (such as `Teachers/`) into it in Finder, drop files/folders onto the **Inbox** window, or drop them onto the macOS Dock icon.
- **Dedicated staging boundary (ADR-0008)**: Files sitting in `vault/inbox/` remain purely filesystem-backed until triaged—they never pollute `All`, `Unassigned`, global search, or **Lesson**/**Asset Group** pickers, and moving, renaming, or deleting them externally in Finder updates the **Inbox** cleanly with zero ghost rows in `vault.db`.
- **macOS Dock icon intake**: Dragging any file or nested folder onto the app's Dock icon copies it non-destructively into `vault/inbox/` (preserving folder structure, suffixing collisions, and offering the existing optional **"Move originals to Trash?"** toast), handling warm drops (toast with **"View Inbox"** without interrupting current work), cold-launch drops (auto-opening the last **Vault** straight into **Inbox**), and no-**Vault** drops (queuing on the Vault Picker until a **Vault** is opened or created).
- **Mail / Superhuman-style Split Triage**: Clicking the top-level **Inbox** item in the sidebar (with its live count badge) opens a two-pane triage workspace—never a thumbnail grid:
  - **Left queue**: Compact collapsible filename list grouped by subfolder with checkboxes and per-folder **Select all** for fast batch filing of nested archives.
  - **Right triage stage**: Large live preview (PDF, image, audio, or Office Quick Look) with subfolder breadcrumb, one-click **Theme** and **Tag** chips, optional title/notes, **Asset Group** and **Lesson** assignment, an opt-in **"Keep selection for next"** toggle for repetitive folder triage, and **File & Next** (`⌘↵`), **Move to Unassigned**, **Trash**, and **Open / Reveal in Finder** actions that promote the file into `assets/<asset_id>/<filename>` and auto-advance to the next item.

## User Stories

### Vault Inbox Folder, Scanning & Live Tracking

1. As a teacher creating a new **Vault**, I want an `inbox/` subfolder to be created automatically inside the **Vault** root, so that I can immediately bookmark it in Finder or save files into it from other apps without creating it manually.
2. As a teacher opening an existing **Vault** created before this feature, I want the app to automatically ensure `vault/inbox/` exists on disk without affecting any existing **Lessons**, **Themes**, **Tags**, **Assets**, or **Asset Groups**, so that older **Vaults** gain the **Inbox** seamlessly.
3. As a teacher saving a PDF or image from Chrome, Safari, or Word directly into `vault/inbox/`, I want the running app to detect the new file automatically in real time and update the **Inbox** sidebar count badge and queue without manual refresh.
4. As a teacher copying a large, deeply nested folder (such as my old `Teachers/` archive containing hundreds of files) into `vault/inbox/` in Finder, I want the watcher to debounce filesystem bursts so the UI updates smoothly once the copy settles without flickering or locking up.
5. As a teacher with a deeply nested folder inside `vault/inbox/` (such as `Teachers/Autumn/Senses/Crafts/cutout.pdf`), I want the **Inbox** to scan `vault/inbox/` recursively so every nested file appears for triage with its relative subfolder path preserved as context.
6. As a teacher using macOS Finder, browsers, and Microsoft Office alongside `vault/inbox/`, I want hidden files and directories (`.`-prefixed items like `.DS_Store` and `.git`), Office lock files (`~$*`), and browser partial downloads (`.crdownload`, `.download`, `.part`, `.tmp`) to be silently ignored so incomplete or system files never clutter my **Inbox**.
7. As a teacher who edits, renames, moves, or deletes a file directly inside `vault/inbox/` in Finder while the app is open or closed, I want the **Inbox** to reflect the exact current contents of `vault/inbox/` (via live watch, **Vault** open, and window focus rescans) with zero broken "missing file" warnings or stale database entries.
8. As a teacher browsing `All`, `Unassigned`, **Themes**, global search, **Link Existing Asset** modals, or **Add to Group** modals, I want untriaged files sitting in `vault/inbox/` to stay completely excluded from those views until I file them, so that large incoming batches never scatter into my organized **Assets**.
9. As a teacher who switches from one **Vault** to another, I want the filesystem watcher to stop watching the previous **Vault**'s `inbox/` and start watching the newly opened **Vault**'s `inbox/`, clearing any stale **Inbox** state or previews immediately.

### macOS Dock Icon & In-App Intake

10. As a teacher, I want to drag one or more files of any type onto the app's macOS Dock icon so that they are copied into my active **Vault**'s `vault/inbox/` for later triage.
11. As a teacher, I want to drag an entire nested folder (such as `Teachers/Winter/Christmas/`) onto the app's macOS Dock icon so that the folder and all its nested files are copied into `vault/inbox/` with their subfolder structure intact.
12. As a teacher double-clicking PDFs, images, or Office documents in Finder, I want the app's macOS document-type registration to use `Alternate` handler rank so that Dock drag-and-drop works for any file or folder without hijacking Finder's default double-click apps.
13. As a teacher dropping files or folders onto the Dock icon, I want originals to be copied non-destructively by default (matching `ADR-0002`) and followed by the same optional **"Move originals to Trash?"** toast used by normal file imports, so that I never risk losing originals unexpectedly while still having one-click cleanup when desired.
14. As a teacher dropping a file or folder onto the Dock icon when a file or folder with the same name already exists in `vault/inbox/`, I want the incoming item to be automatically suffixed (`-2`, `-3`, etc.) rather than overwriting an untriaged file.
15. As a teacher who accidentally drops a file that is already inside `vault/inbox/` onto the Dock icon or **Inbox** window, I want the app to treat it as a safe no-op rather than creating a duplicate `-2` copy.
16. As a teacher who is actively editing a **Lesson** or browsing a **Theme** when I drop files onto the Dock icon, I want the files to be ingested into `vault/inbox/`, the **Inbox** sidebar badge to update, and a toast with a **"View Inbox"** button to appear—without yanking me away from my current view.
17. As a teacher whose app is closed when I drag files or folders onto the Dock icon (cold launch), I want the app to launch, automatically open my last active **Vault**, ingest the dropped items into `vault/inbox/`, and open directly to the **Inbox** view ready for triage.
18. As a teacher who drops files onto the Dock icon before any **Vault** has been configured or while the Vault Picker is showing, I want the dropped paths to be queued safely in memory with a visible notice on the Vault Picker, and automatically ingested into `vault/inbox/` as soon as I open or create a **Vault**.
19. As a teacher currently viewing the **Inbox** inside the app, I want to drag files or folders directly onto the **Inbox** window (or click **Add Files…** in the **Inbox** top bar) to copy them into `vault/inbox/` with the same collision suffixing and optional **"Move originals to Trash?"** toast.
20. As a teacher viewing the **Inbox**, I want an **"Open Folder in Finder"** button in the top bar that opens `vault/inbox/` directly in macOS Finder so I can drag files in, inspect them, or bookmark the folder in Finder's sidebar.

### Sidebar Navigation & Split-Triage Workspace

21. As a teacher, I want **Inbox** to appear as a top-level navigation item in the left sidebar above `All` and `Unassigned`, using the inbox icon and displaying a live badge with the number of untriaged files whenever the count is greater than zero.
22. As a teacher looking at the left sidebar, I want `Unassigned` to use a distinct icon separate from **Inbox**, so that "untriaged intake files" (**Inbox**) and "filed **Lessons**/**Assets** with no **Theme**" (`Unassigned`) are visually unmistakable.
23. As a teacher opening the **Inbox** view, I want a dedicated Mail/Superhuman-style split-triage layout (with no `Lessons | Assets` tab switcher and no thumbnail grid) that makes full use of my desktop screen width.
24. As a teacher scanning the left triage queue, I want incoming files displayed as a compact filename list grouped by their relative subfolder (with root-level files in a clean top section and collapsible subfolder headers), so that I can see where files came from at a glance.
25. As a teacher triaging a large `Teachers/` archive, I want to search the **Inbox** by filename or subfolder path and filter by file type (`All`, `PDF`, `Image`, `Office`, `Audio`, `Other`) in the **Inbox** top bar, so that I can focus on a specific slice (such as all PDFs inside `Winter/Christmas`) without losing my place.
26. As a teacher working through the left queue, I want to navigate items with mouse clicks or keyboard navigation, and check multiple items (or click a per-folder **Select all** button on any subfolder header) to switch the right pane into batch-triage mode.
27. As a teacher whose **Inbox** is empty (either initially or after filing the last item), I want a calm empty state explaining that I can drop files onto the window, drop them onto the Dock icon, or save directly into `vault/inbox/` (with an **Open Folder in Finder** button).

### Live Previews & File Actions in the Triage Stage

28. As a teacher inspecting a PDF in the **Inbox**, I want a large inline PDF preview with page navigation (`Page X of Y` and Left/Right arrow keys) inside the right triage stage so I can read the worksheet before tagging it.
29. As a teacher inspecting an image in the **Inbox**, I want a large inline image preview inside the right triage stage so I can immediately identify photos, flashcards, or craft examples.
30. As a teacher inspecting an audio file in the **Inbox**, I want an inline audio player inside the right triage stage so I can listen to songs or listening clips before filing them.
31. As a teacher inspecting a Microsoft Office document (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`) in the **Inbox**, I want a sharp Quick Look preview image (using the out-of-Vault thumbnail cache per `ADR-0007`) and clicking the preview, clicking **Quick Look**, or pressing `Space` to open native macOS `QLPreviewPanel` for full multi-page/slide/sheet viewing.
32. As a teacher inspecting any file in the **Inbox** (including `Other` types like `.rtf`, `.csv`, or `.txt`), I want **Quick Look** (button and `Space`, suppressed while typing in text inputs/buttons), **Open in Default App**, and **Reveal in Finder** actions right in the triage stage, with any open Quick Look panel syncing or closing cleanly when I advance, file, trash, or leave the **Inbox**.

### Rapid Single-Item & Batch Filing (Promotion out of Inbox)

33. As a teacher triaging a single file in the right pane, I want one-click toggleable **Theme** chips and **Tag** chips (plus quick creation of a new **Tag** inline), optional editable **Asset** title (defaulting to the filename stem) and optional **Asset** notes, plus optional **Asset Group** and **Lesson** pickers, so that I can fully classify a file in seconds without hunting through menus.
34. As a teacher who has chosen at least one **Theme**, **Tag**, **Lesson**, or **Asset Group** on the current **Inbox** item, I want clicking **File & Next** (or pressing `⌘↵`) to atomically move the file from `vault/inbox/...` into `assets/<asset_id>/<filename>`, create the **Asset** record (with all staged **Themes**, **Tags**, title, notes, **Lesson** link, and/or **Asset Group** membership) in `vault.db`, remove it from the **Inbox** queue, and immediately advance to the next item in the queue.
35. As a teacher working through a subfolder where every file shares the same **Theme** (such as 20 files in `Teachers/Winter/Christmas/`) but needs different **Tags** (*Worksheet*, *Craft*, *Song*), I want an opt-in **"Keep selection for next"** toggle (off by default) so that my selected **Themes**/**Tags** stay pre-selected on the next card after **File & Next**, letting me tag rapidly without re-clicking **Christmas** 20 times.
36. As a teacher who wants to clear a file out of the **Inbox** without assigning any **Theme**, **Tag**, **Lesson**, or **Asset Group** yet, I want a **Move to Unassigned** action that promotes the file into `assets/<asset_id>/<filename>` as an unassigned **Asset** and advances to the next queue item.
37. As a teacher who checks multiple files in the left queue (or clicks **Select all** on a subfolder), I want the right pane to switch to a **Batch Triage** panel (`N files selected`) where I can:
    - Assign **Themes** and/or **Tags** to promote all selected files at once into `assets/<asset_id>/<filename>`
    - **Group into Asset Group** (creating a new **Asset Group** with staged **Themes**/**Tags**, or adding all selected files into an existing **Asset Group** where they inherit the group's **Themes**/**Tags** per `ADR-0006`)
    - **Link to Lesson** (promoting all selected files and linking them to an existing **Lesson**)
    - **Move to Unassigned** (promoting all selected files with no **Theme**/**Tag**)
    - **Trash** (moving all selected files from `vault/inbox/` to macOS Trash)
38. As a teacher who files or trashes the last remaining file inside a nested subfolder of `vault/inbox/` (such as `Teachers/Autumn/Senses/Crafts/`), I want the app to automatically prune now-empty parent subfolders inside `vault/inbox/` (while never removing `vault/inbox/` itself), so that `vault/inbox/` stays tidy as I work through an old archive.
39. As a teacher who deletes an item from the **Inbox** (single or batch), I want the file moved to macOS Trash (via `TrashAdapter`) rather than permanently unlinked, and the view to advance cleanly to the next remaining item.
40. As a teacher who later removes all **Themes** and **Tags** from an already-filed **Asset**, I want that **Asset** to remain in `assets/<asset_id>/<filename>` under `Unassigned` and never move back into `vault/inbox/`.
41. As a teacher whose filing operation encounters an unexpected database error, I want the file relocation to roll back cleanly so the file remains safely in `vault/inbox/` and is never lost or stranded.

## Implementation Decisions

### Vault Disk Layout, Scanning & Promotion (Backend Domain)

- **Dedicated Rust Inbox submodule**: Add a focused `inbox` submodule under the `vault` module (following the repo's Rust backend organization rules rather than accumulating handlers in `mod.rs`) with constant `VAULT_INBOX_DIRNAME = "inbox"`.
- **Auto-creation on Vault lifecycle**: Ensure both `Vault::create` and `Vault::open` create `vault/inbox/` (`create_dir_all`) idempotently.
- **Recursive filesystem scanner & hygiene rules**:
  - Walk `vault/inbox/` recursively, skipping symlinks (preventing directory cycles and out-of-Vault escapes), skipping any file or directory whose name starts with `.` (`.DS_Store`, `.git`, etc.), skipping Office lock files starting with `~$`, and skipping partial/temp download extensions (`.crdownload`, `.download`, `.part`, `.tmp`).
  - Represent each scanned file as a typed `InboxItem` DTO (`relativePath` normalized with forward slashes relative to `vault/inbox/`, `filename`, `subfolder` as `Option<String>`, `titleSuggestion` from filename stem, `mimeType`, `kind` reusing the existing `AssetKind` classifier including `Office`, `sizeBytes`, and `modifiedAt`).
  - Sort scanned items deterministically (by subfolder then filename, or newest modified within group as needed by the UI) and report `inboxCount` on `VaultInfo` and `inboxItems` in `VaultSnapshot` (consistent with `ADR-0005` coarse snapshot sync—no ad-hoc client-side cache patching).
- **Safe path validation & empty-subfolder pruning**:
  - All mutations and OS actions targeting an Inbox item validate that `relativePath` is strictly relative, contains no `..` or root components, resolves canonically inside `vault/inbox/`, and points to a regular file (never a symlink escaping `vault/inbox/`).
  - After any promotion or trash operation removes a file from `vault/inbox/`, walk upward through empty parent directories stopping strictly below `vault/inbox/` (never removing `vault/inbox/` itself).
- **Non-destructive intake into `vault/inbox/` (`AddToInbox`)**:
  - Accept mixed source paths (both regular files and directories).
  - Canonicalize source paths; silently skip any source path already residing inside `vault/inbox/` (returning skipped count/feedback cleanly rather than duplicating).
  - For regular files, copy into `vault/inbox/<filename>` (auto-suffixing stem with `-2`, `-3`, ... on collision).
  - For directories, copy recursively into `vault/inbox/<dirname>/...` (auto-suffixing the top-level directory name `-2`, `-3`, ... on collision), applying the same hidden/temp/symlink ignore rules so junk files from dragged folders are never copied in, and failing cleanly if a directory contains zero importable files.
  - Verify copied file byte sizes against source sizes (rolling back partial copies on I/O failure), record successfully copied top-level source paths in `Vault`'s existing `verified_import_originals` set, and return an `InboxIntakeResult` carrying imported count/items plus `verifiedOriginalPaths` so the existing optional **"Move originals to Trash?"** toast works identically to normal imports (extending `TrashImportOriginals` to allow trashing verified directories as well as files when a folder was dropped and verified).
- **Atomic promotion out of `vault/inbox/` (`FileInboxItems`)**:
  - Support both single-item promotion (with optional custom `title`, optional `notes`, `themeIds`, `tagNames`, optional `lessonId`, optional `groupId` or `createGroupTitle`) and batch promotion (`relativePaths: Vec<String>` with shared `themeIds`, `tagNames`, optional `lessonId`, optional `groupId` or `createGroupTitle`, or explicit `allowUnassigned: true` for **Move to Unassigned**).
  - Validate inputs upfront (all `relativePaths` exist inside `vault/inbox/`, target `themeIds` / `lessonId` / `groupId` exist, and unless `allowUnassigned` is true, at least one of `themeIds`, `tagNames`, `lessonId`, `groupId`, or `createGroupTitle` is provided).
  - Relocate each file from `vault/inbox/<rel_path>` to `assets/<asset_id>/<filename>` (via `fs::rename` with copy+remove fallback) and insert the **Asset** row, **Theme**/**Tag** links, **Lesson** link, and/or **Asset Group** membership inside a single SQLite transaction. Enforce `ADR-0006` rules when adding to an existing **Asset Group** (clear per-asset Themes/Tags so the group owns them) or creating a new **Asset Group** (assign staged Themes/Tags to the new group).
  - If the SQLite transaction or any file move in the batch fails, move every relocated file back to its original `vault/inbox/<rel_path>` path and clean up any empty `assets/<asset_id>/` folders before returning the error.
  - On commit, prune now-empty parent subfolders inside `vault/inbox/` and return the promoted **Assets** (and newly created **Asset Group** if applicable).
- **Trash from Inbox (`TrashInboxItems`)**:
  - Accept one or more validated Inbox `relativePaths`, move each file to macOS Trash via the existing `TrashAdapter`, and prune any now-empty parent subfolders inside `vault/inbox/`.

### Live Filesystem Watcher, Dock Drop & Tauri Platform Layer

- **Thin `session` protocol additions (preserving 3-file seam)**:
  - Add `NavSelection::Inbox` (serialized as `{ kind: "inbox" }`) alongside `All`, `Unassigned`, and `Theme`.
  - Keep `GetVaultSnapshot` as the single read seam (`ADR-0005`): include `inboxCount` on `VaultInfo` and `inboxItems` on `VaultSnapshot` (scanning `vault/inbox/` during snapshot read so badge and queue stay always consistent with disk).
  - Add Inbox mutations to `VaultMutation` (`AddToInbox`, `FileInboxItems`, `TrashInboxItems`) and regenerate TypeScript bindings via `tauri-specta` (`ADR-0004`).
- **Debounced live watcher (`notify`) in dedicated Tauri command/platform submodule**:
  - Maintain a managed `InboxWatcher` state in the Tauri shell layer that watches the active **Vault**'s `vault/inbox/` recursively using `notify`.
  - Whenever `vault_execute` opens, creates, or switches a **Vault**, retarget the watcher to the new `vault/inbox/` (and stop watching when no **Vault** is active).
  - Debounce filesystem events (~250–300ms quiet window) and emit a single Tauri event (`inbox-changed`) to the frontend so the store refreshes its snapshot smoothly during large folder copies.
- **macOS Dock icon drop registration & `RunEvent::Opened`**:
  - Add a macOS `Info.plist` merge declaring `CFBundleDocumentTypes` accepting `public.item` and `public.folder` with `LSHandlerRank` set to `Alternate` (enabling Dock icon drag-and-drop for any file or folder without overriding Finder double-click associations).
  - Switch Tauri runtime launch to `Builder::build(...).run(|app_handle, event| ...)` and handle `RunEvent::Opened { urls }`:
    - Convert `file://` URLs to local filesystem paths.
    - Store paths in a managed `PendingDockDrops` queue if the frontend has not yet signaled readiness (cold launch), or emit a `dock-files-dropped` event (carrying `{ paths, coldLaunch }`) to the frontend when ready.
    - Expose a thin `take_pending_dock_drops` Tauri command so the frontend drains any cold-launch dropped paths right after mounting/initializing.
  - Frontend Dock-drop orchestration:
    - If a **Vault** is active and `coldLaunch` is true: call `AddToInbox`, refresh snapshot, navigate to `NavSelection::Inbox`, and show the optional Trash Originals toast if applicable.
    - If a **Vault** is active and `coldLaunch` is false (warm drop): call `AddToInbox`, refresh snapshot, stay on the current view, and show a toast with a **"View Inbox"** action button (plus the optional **"Move originals to Trash?"** toast).
    - If no **Vault** is active (Vault Picker): hold the paths in store state, show a banner on the Vault Picker (`N item(s) waiting to be added to Inbox once you open or create a Vault`), and automatically ingest them into `vault/inbox/` and open **Inbox** as soon as the user opens or creates a **Vault**.
- **Inbox file preview & OS actions (reusing `ADR-0007` infrastructure)**:
  - Extend the Tauri command/opener/thumbnail/Quick Look layer with Inbox-path variants (`get_inbox_office_thumbnail`, `open_inbox_quick_look`, `open_inbox_file_in_default_app`, `reveal_inbox_file_in_finder`, `open_inbox_folder_in_finder`), each strictly validating the relative path against the active **Vault**'s `vault/inbox/` before invoking `ThumbnailCache`, `QLPreviewPanel`, or the opener plugin.
  - Because `ThumbnailCache` keys entries by `(canonical_file_path, mtime, size_bytes, bucket)`, Office documents in `vault/inbox/` share the exact same out-of-Vault macOS cache and content-only `QLThumbnailGenerator` pipeline as organized **Assets**.
  - Because `scope_asset_protocol` already scopes the entire active **Vault** root recursively, PDF, image, and audio files inside `vault/inbox/` load directly via `resolveAssetUrl(vaultRoot, "inbox/" + relativePath)` with zero extra protocol scoping changes.

### Frontend Adapter, Store & Split-Triage UI

- **Extend existing `DesktopShellAdapter` seam**:
  - Add `onInboxChanged(handler)`, `onDockFilesDropped(handler)`, `takePendingDockDrops()`, `openInboxFolderInFinder()`, `getInboxOfficeThumbnailUrl(relativePath, bucket)`, `openInboxQuickLook(relativePath, mode?)`, `openInboxFileInDefaultApp(relativePath)`, and `revealInboxFileInFinder(relativePath)`.
- **Vault store integration**:
  - Subscribe to `onInboxChanged` (refreshing snapshot when a **Vault** is open) and `onDockFilesDropped` + initial `takePendingDockDrops()` drain on app mount.
  - Track `pendingDockDropPaths`, Inbox search/file-type filter state, active Inbox item `relativePath`, checked Inbox item paths (for batch triage), and the opt-in **"Keep selection for next"** sticky toggle + remembered Theme/Tag selection in transient UI state (cleared on **Vault** switch).
  - When filing or trashing items, deterministically advance active selection to the next remaining item in the filtered queue (or previous item if the last item was filed, or `null` when empty), and close Quick Look if the queue empties or leaves **Inbox**.
- **UI Components**:
  - **Sidebar**: Add top-level **Inbox** button above `All` and `Unassigned` with `<Inbox>` icon and live count pill badge when `vault.inboxCount > 0`. Update `Unassigned` to use a distinct icon (such as `<CircleDashed>` or `<FolderOpen>`).
  - **Top bar**: When `navSelection.kind === 'inbox'`, display the **Inbox** heading + item count (hiding the `Lessons | Assets` switcher), search input (matching filename and subfolder path), file-type filter pills (`All | PDF | Office | Image | Audio | Other`), **Open Folder in Finder**, and **Add Files…** (wired to `AddToInbox`).
  - **Split-Triage Inbox workspace**:
    - Support webview file/folder drag-and-drop overlay directly onto the **Inbox** canvas (copying dropped files/folders into `vault/inbox/`).
    - **Left slim queue pane**: Subfolder-grouped compact filename rows (with collapsible subfolder headers, item counts, per-folder **Select all** toggle, row checkboxes, file-kind badge/icon, and active-row highlight).
    - **Right triage workspace (single-item mode)**:
      - Top header showing filename, subfolder breadcrumb (when nested), file size, and OS action buttons (**Quick Look**, **Open in Default App**, **Reveal in Finder**).
      - Large live preview stage reusing existing PDF viewer (`PdfRenderer`), inline image viewer, HTML5 audio player, and Office Quick Look preview (`inspector` bucket + click/button/`Space` for native `QLPreviewPanel`, suppressing `Space` inside text inputs/buttons).
      - Quick-triage controls: clickable **Theme** pills (toggle on/off), clickable **Tag** pills + inline new **Tag** input, collapsible/optional Title (pre-filled from filename stem) and Notes fields, optional **Lesson** picker and **Asset Group** picker (existing group or new group title), opt-in **"Keep selection for next"** toggle, and action bar with **File & Next** (`⌘↵`, enabled when at least one Theme/Tag/Lesson/Group is selected), **Move to Unassigned**, and **Trash**.
    - **Right triage workspace (batch mode, when 1+ checkboxes are checked)**:
      - Summary header (`N items selected` + Clear selection) with compact list of checked filenames.
      - Batch controls for **Themes**, **Tags**, **Group into Asset Group** (new or existing), **Link to Lesson**, **Move to Unassigned**, and **Trash**, committing all checked items in one action and advancing cleanly.

## Testing Decisions

### Testing Philosophy

Tests verify observable external behavior, filesystem state, and domain invariants—never private helper methods, CSS classes, or internal reactive maps. Per `ADR-0004`, all **Vault** and **Inbox** domain logic is tested against the real Rust `VaultSession`, SQLite database, `TempDir`, and `FakeTrashAdapter` via the stdio bridge—never TypeScript in-memory fakes. Only OS/rendering side-effect boundaries (`DesktopShellAdapter`, `PdfRenderer`, `TrashAdapter`, `QuickLookThumbnailer`) are mocked.

### Seams & Modules Tested (Zero New Test Seams)

1. **Full-Stack UI & Store Seam — Existing `VaultClient` (real Rust stdio bridge) + `DesktopShellAdapter` (`MockDesktopShellAdapter`) + `MockPdfRenderer`**:
   - Extend `MockDesktopShellAdapter` with controllable emitters for `onInboxChanged` and `onDockFilesDropped`, configurable initial `takePendingDockDrops()`, Inbox Office thumbnail responses, and recorded Inbox Quick Look / opener / Finder calls.
   - Exercise full user workflows through the mounted Svelte app backed by the real Rust `Vault` stdio bridge:
     - Sidebar **Inbox** badge reflects real files placed inside `TempDir`'s `vault/inbox/` (including nested subfolders), stays excluded from `All`, `Unassigned`, global search, and **Lesson**/**Asset Group** pickers, and updates live when `onInboxChanged` fires.
     - Single-item Split Triage: selecting a file renders its preview (PDF, image, audio, Office Quick Look + `Space` shortcut safety), displays its subfolder breadcrumb, stages **Themes**, **Tags**, title, notes, **Lesson** link, or **Asset Group**, and clicking **File & Next** (or `⌘↵`) moves the file out of `vault/inbox/` into `assets/<asset_id>/<filename>`, removes it from the queue, updates the badge, makes it appear as a normal **Asset** under its **Theme**/**Tag**, and auto-advances to the next item.
     - **"Keep selection for next"** toggle preserves selected **Themes**/**Tags** across consecutive **File & Next** actions when enabled, and resets them when disabled.
     - **Move to Unassigned** promotes an item with zero **Themes**/**Tags** into `Unassigned`, and **Trash** moves the file out of `vault/inbox/` via `FakeTrashAdapter`.
     - Batch triage: filtering by search/file-type, clicking per-folder **Select all** on a nested subfolder, and bulk-filing with **Themes**/**Tags**, grouping into a new/existing **Asset Group** (verifying `ADR-0006` ownership), linking to a **Lesson**, moving to `Unassigned`, or trashing—plus verifying empty subfolders inside `vault/inbox/` are pruned while `vault/inbox/` itself remains.
     - Dock icon drop flows: warm drop copies files/folders into `vault/inbox/`, stays on current view, updates badge, and shows **"View Inbox"** + **"Move originals to Trash?"** toasts; cold launch opens straight to **Inbox**; Vault Picker queues dropped paths with a visible notice and ingests them upon opening/creating a **Vault**.
     - Window drag-and-drop and **Add Files…** on the **Inbox** view copy into `vault/inbox/` with collision suffixing and optional Trash Originals toast.

2. **Rust Domain, Watcher & Platform Tests — Existing `Vault` / `VaultSession` (`TempDir` + `FakeTrashAdapter`) + Existing `QuickLookThumbnailer`**:
   - `Vault::create` and `Vault::open` auto-create `vault/inbox/`.
   - Recursive scanner detects nested files, reports relative paths and subfolders, and ignores `.DS_Store`, dotfiles/dotdirs, `~$*` lock files, `.crdownload`/`.download`/`.part`/`.tmp`, and symlinks.
   - `AddToInbox` copies loose files and nested folders preserving hierarchy, auto-suffixes collisions (`-2`, `-3`), skips paths already inside `vault/inbox/`, verifies copied sizes, and authorizes verified originals for `TrashImportOriginals`.
   - `FileInboxItems` atomically moves files into `assets/<asset_id>/<filename>`, applies metadata/links/`ADR-0006` group ownership, rolls back relocated files on SQLite failure, prunes empty subfolders inside `vault/inbox/`, and rejects path-traversal inputs (`../`, absolute paths).
   - `TrashInboxItems` trashes files via `FakeTrashAdapter` and prunes empty subfolders.
   - Real debounced `notify` filesystem watcher test against a `TempDir` `vault/inbox/` verifying burst writes collapse into clean notifications and retargeting stops watching the old directory.
   - Pure Rust unit tests for `PendingDockDrops` queue buffering/draining and path-containment guards on Inbox thumbnail/opener/Quick Look commands (reusing `FakeQuickLookThumbnailer` for Office Inbox thumbnail caching).
   - `tauri-specta` TypeScript bindings freshness test.

### Prior Art in the Codebase

- Full-stack frontend tests backed by the real Rust stdio bridge (`App` test suite, `Asset Group` integration tests, and Office Quick Look / thumbnail lifecycle integration tests) using `MockDesktopShellAdapter` and `MockPdfRenderer`.
- Rust `Vault` import, migration, rollback, and **Asset Group** unit tests using `TempDir` and `FakeTrashAdapter`.
- Rust `ThumbnailCache` tests using `TempDir` and a fake `QuickLookThumbnailer`.

## Out of Scope

- **Auto-creating Themes or Tags from subfolder names**: Nested subfolders in `vault/inbox/` are displayed as grouping/breadcrumb context for human triage, not automatically converted into **Themes** or **Tags**.
- **Pre-triage persistent notes or database sync for untriaged files**: Per `ADR-0008`, untriaged files in `vault/inbox/` have no `vault.db` row until promoted (title/notes entered in the triage panel are committed on **File & Next** and are not persisted back into `vault/inbox/` if abandoned).
- **Moving Assets back into the Inbox**: Clearing **Themes** and **Tags** from an already-filed **Asset** leaves it in `Unassigned` and never relocates it back to `vault/inbox/`.
- **Creating text-only Assets in the Inbox**: The **Inbox** is strictly for incoming files; text-only **Assets** continue to be created directly in the **Assets** / **Lesson** views.
- **Cross-platform (Windows / Linux) Dock/shell integration**: Per `ADR-0001`, Dock drop and Quick Look integration target macOS.

## Further Notes

- Architectural decision recorded in `ADR-0008` (filesystem-backed `vault/inbox/` staging until triage promotion); builds on `ADR-0002`, `ADR-0003`, `ADR-0004`, `ADR-0005`, `ADR-0006`, and `ADR-0007`.
- Domain terminology updated in the root glossary (`GLOSSARY.md`) with **Inbox**.
- **Manual macOS bundle verification checklist** (for the thin native `.app` bundle / LaunchServices layer not exercised in headless tests):
  - Build the macOS `.app` bundle and verify dragging single files, multiple files, and a deeply nested folder onto the Dock icon works in warm, cold-launch, and no-**Vault** (Vault Picker) states.
  - Verify double-clicking `.pdf`, `.png`, `.docx`, `.pptx`, and `.xlsx` files in Finder continues opening their normal default apps (`LSHandlerRank: Alternate`).
  - Verify saving a file directly into `vault/inbox/` via Chrome/Safari "Save As…" updates the **Inbox** badge and queue live without surfacing `.crdownload`/`.download` partial files.
  - Verify clicking **Open Folder in Finder** opens `vault/inbox/` cleanly in Finder and Quick Look (`Space` / button / Office preview click) works smoothly for Inbox files.
