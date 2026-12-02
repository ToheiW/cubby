# Office Document Previews — Specification

Status: ready-for-agent

## Problem Statement

Teachers rely heavily on Microsoft Office teaching materials alongside PDFs and images—Word worksheets and reading passages (`.docx`, `.doc`), PowerPoint slide decks and interactive games (`.pptx`, `.ppt`), and Excel trackers, word lists, or schedules (`.xlsx`, `.xls`). Today, all of these files are bucketed under the generic `Other` kind in the **Vault**: they appear as identical blank file icons across the **Assets** grid, **Assets** list, **Lesson** detail view, and **Asset Group** collages; they cannot be filtered separately from `.zip` or `.txt` files; they cannot serve as **Lesson** or **Asset Group** covers; and opening them in the **Asset** Inspector displays only *"Preview not available in-app for this file type"*. Teachers have to launch an external app just to recognize which slide deck or worksheet a file actually is.

## Solution

Promote Microsoft Office files (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`) to first-class visual **Assets** (`office` kind) with native macOS Quick Look previews that work completely offline with zero third-party installs:

- **Visual thumbnails everywhere PDFs have them**: Using macOS `QLThumbnailGenerator`, every Office **Asset** renders a crisp page-1, slide-1, or sheet-1 thumbnail across the **Assets** grid, **Assets** list, **Asset Group** covers and 2×2 collages, **Lesson** card covers, **Lesson** detail tiles, **Asset Group** Inspector rows, **Link Existing Asset** modal, and **Bundle** drawer.
- **Cover parity with PDFs and images**: Office **Assets** are visual, so they can be explicitly chosen via **Set as Cover**, selected automatically as fallback covers for **Lessons** and **Asset Groups**, and included in **Asset Group** 2×2 collages.
- **Dedicated filtering and clear format identity**: An **Office** pill joins the **Asset** filter bar, existing Office **Assets** in older **Vaults** are upgraded automatically on open, and cards/badges visually distinguish Word, PowerPoint, and Excel formats (`DOCX`/`DOC`, `PPTX`/`PPT`, `XLSX`/`XLS`) with distinct format-colored fallback icons.
- **Full multi-page, multi-slide, and multi-sheet inspection via native macOS Quick Look**: Inside the **Asset** Inspector, an Office **Asset** displays a high-resolution first-page/slide/sheet preview image; clicking that preview, clicking **Quick Look**, or pressing `Space` opens macOS's native `QLPreviewPanel` for full scrolling, slide stepping, and sheet switching. **Quick Look** (button + `Space`) is also available for every other non-missing file-backed **Asset** (PDFs, images, audio, and `other` files like `.rtf` or `.csv`) without altering their existing inline previews.
- **Fast out-of-Vault caching with automatic external-edit refresh**: Generated thumbnail PNGs are cached in macOS's OS app cache directory (keeping the **Vault** folder clean in Finder and iCloud Drive) in two size buckets (`480px` and `960px`), keyed by file path, modification time, and byte size, so reopening the app is instant and editing an Office file via **Open in Default App** automatically refreshes its thumbnail when returning to the app.

## User Stories

### Supported Formats, Classification & Vault Upgrade

1. As a teacher, I want newly imported `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` files (regardless of filename casing like `.DOCX` or `.Pptx`) to be classified as **Office** **Assets**, so that my worksheets, slide decks, and spreadsheets receive first-class preview and organization support automatically on import.
2. As a teacher opening an existing **Vault** created before this feature, I want any previously imported `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` **Assets** (whether currently present or missing on disk) to be automatically migrated from `Other` to `Office`, so that my existing library gains Office thumbnails, filtering, and cover eligibility without re-importing anything.
3. As a teacher, I want non-Office files such as `.zip`, `.txt`, `.md`, `.rtf`, `.csv`, `.pages`, `.key`, `.numbers`, `.odt`, `.odp`, and `.ods` to remain under `Other`, so that the `Office` kind reliably represents the six supported Microsoft Office formats.
4. As a teacher importing Office files via the file picker or Finder drag-and-drop (in Copy mode, **⌘** Move mode, into a **Lesson**, into an **Asset Group**, or standalone), I want the import flow to preserve all existing copy-verification, **Theme**/**Tag** snapshotting, and trash-original behavior unchanged, so that importing Office documents feels seamless and safe.

### Office Thumbnails Across the Workspace

5. As a teacher browsing the **Assets** Grid, I want each Office **Asset** card to display a crisp page-1, slide-1, or sheet-1 thumbnail image (cropped cleanly from the top just like PDFs), so that I can visually recognize worksheets, presentations, and spreadsheets at a glance.
6. As a teacher browsing the **Assets** List, I want each Office **Asset** row (both standalone and expanded inside an **Asset Group**) to display its rendered thumbnail tile, so that visual scanning works in list view as well as grid view.
7. As a teacher viewing a **Lesson** card in the **Lessons** Grid, I want a **Lesson** whose cover is an Office **Asset** to render that document's thumbnail on the 16:10 card cover, so that slide-deck or worksheet-based **Lessons** look just as visual as PDF or photo **Lessons**.
8. As a teacher working inside a **Lesson** detail view, I want direct Office **Asset** tiles, linked **Asset Group** covers backed by an Office **Asset**, and expanded **Asset Group** member rows to display their Office thumbnails, so that every material attached to a **Lesson** is immediately identifiable.
9. As a teacher inspecting an **Asset Group** in the **Asset Group** Inspector drawer, I want Office member rows to display their thumbnails, so that I can reorder or pick a cover visually.
10. As a teacher linking existing **Assets** to a **Lesson** or adding existing **Assets** to an **Asset Group** via the picker modal, I want Office **Assets** and Office-backed **Asset Groups** to display their thumbnails in the picker rows, so that I pick the right file without guessing from filenames.
11. As a teacher reviewing queued **Lessons** in the **Bundle** drawer, I want any queued **Lesson** whose cover is an Office **Asset** to show its Office thumbnail, so that the weekly export queue remains visually consistent.
12. As a teacher browsing a grid with many Office **Assets**, I want thumbnails to load asynchronously without blocking scrolling, clicking, or editing, showing a clean format-specific placeholder icon until each thumbnail is ready.

### Lesson & Asset Group Cover Eligibility

13. As a teacher inspecting an Office **Asset** linked to the active **Lesson** (directly or via a linked **Asset Group**), I want the **Set as Cover** button (and **Current Cover** indicator when selected) to appear just as it does for PDFs and images, so that I can feature a title slide or worksheet on the **Lesson** card.
14. As a teacher inside a **Lesson** detail view or **Asset Group** Inspector, I want hover/row cover-selection controls to treat Office **Assets** as cover-eligible, so that I can switch a **Lesson** or **Asset Group** cover to an Office document in one click.
15. As a teacher who links Office **Assets** to a **Lesson** or **Asset Group** without choosing an explicit cover, I want automatic cover fallback to pick the first visual **Asset** in order—including Office **Assets** alongside images and PDFs—so that a **Lesson** containing only a `.pptx` deck automatically displays slide 1 as its cover.
16. As a teacher creating a **Lesson** from selected Office **Assets**, I want the new **Lesson** to automatically inherit the first visual Office **Asset** as its initial cover, matching PDF and image behavior.
17. As a teacher browsing an **Asset Group** card in the **Assets** Grid with no explicit cover, I want Office members to participate in the up-to-4-item visual 2×2 collage alongside images and PDFs, so that mixed crafts (such as a `.docx` worksheet, `.pptx` deck, and `.png` photo) show all their visual previews together.

### Filtering & Format-Specific Badges

18. As a teacher in the **Assets** tab or in **Asset** picker modals, I want an **Office** pill in the **Asset** kind filter bar (`All | Groups | PDF | Office | Image | Audio | Text | Other` in the library; `All | PDF | Office | Image | Audio | Text | Other` where Groups are omitted), so that I can isolate all my Word, PowerPoint, and Excel materials in one click.
19. As a teacher combining the **Office** kind filter with **Themes**, **Tags**, **Unused**, or search queries, I want filtering and empty-state/clear-filter behavior to work identically to the **PDF** filter, so that narrowing large **Vaults** stays predictable.
20. As a teacher glancing at an Office **Asset** card badge, list row, or **Asset** Inspector header pill, I want to see its specific format badge (`DOCX`, `DOC`, `PPTX`, `PPT`, `XLSX`, `XLS`) rather than a vague `File` label, so that I immediately know whether a material is a document, slide deck, or spreadsheet.
21. As a teacher seeing an Office **Asset** while its thumbnail is loading or if its thumbnail cannot be rendered, I want a distinct format-colored icon badge—blue for Word (`.docx`/`.doc`), orange for PowerPoint (`.pptx`/`.ppt`), and green for Excel (`.xlsx`/`.xls`)—so that Office file types remain visually distinguishable even without a rendered thumbnail.

### Asset Inspector Preview & Native macOS Quick Look

22. As a teacher opening an Office **Asset** in the **Asset** Inspector drawer, I want the file preview stage to render a sharp high-resolution first-page, first-slide, or first-sheet preview image (using the higher-resolution inspector bucket), so that I can read headings and recognize the layout right inside the drawer.
23. As a teacher inspecting an Office **Asset**, I want clicking directly on the preview image to open macOS's native Quick Look panel (`QLPreviewPanel`) for that file, so that I can smoothly scroll every page of a `.docx`, step through every slide of a `.pptx`, or switch tabs across an `.xlsx` workbook without launching a separate editor.
24. As a teacher inspecting any non-missing file-backed **Asset** (Office, PDF, image, audio, or `other` files like `.rtf` or `.csv`) in the **Asset** Inspector, I want a **Quick Look** action button alongside **Open in Default App** and **Reveal in Finder**, so that I can pop any file out into full-size macOS Quick Look whenever I want a larger view.
25. As a teacher inspecting any non-missing file-backed **Asset** in the **Asset** Inspector, I want pressing `Space` to open/toggle macOS Quick Look for that **Asset**, matching native macOS Finder muscle memory.
26. As a teacher typing in the **Asset** title input, typing in the **Notes & Instructions** editor, confirming a delete dialog, or activating a focused button inside the **Asset** Inspector, I want pressing `Space` to perform its normal typing or button-click behavior instead of triggering Quick Look, so that typing spaces never unexpectedly pops up a preview window.
27. As a teacher browsing the **Assets** Grid or **Assets** List (outside the **Asset** Inspector), I want pressing `Space` on a focused card or row to retain its normal button activation behavior rather than intercepting grid keyboard navigation.
28. As a teacher inspecting a PDF, image, or audio **Asset**, I want all existing inline previews (PDF `Page X of Y` canvas and Left/Right arrow keys, inline image display, and inline HTML5 audio player) to continue working identically, so that adding Quick Look enhances without regressing existing workflows.
29. As a teacher who has the native Quick Look panel open and then switches to a different **Asset** inside the **Asset** Inspector (for example, navigating via an **Asset Group**), I want the Quick Look panel to stay cleanly synchronized (updating or closing cleanly when switching to a text-only or missing **Asset**), so that the floating panel never shows a stale file.
30. As a teacher who closes the **Asset** Inspector drawer or deletes the currently inspected **Asset** while Quick Look is open, I want the native Quick Look panel to close automatically, so that no orphaned preview window lingers behind or points to a trashed file.

### Caching, Performance & External-Edit Refresh

31. As a teacher reopening my **Vault** across app sessions, I want previously generated Office thumbnails to load immediately from disk cache without re-running Quick Look generation for unchanged files, so that large **Vaults** feel snappy on startup.
32. As a teacher who syncs or backs up my **Vault** folder via Finder or iCloud Drive, I want cached Office thumbnails to be stored strictly outside the **Vault** in macOS's app cache directory, so that my **Vault** folder stays clean, self-contained, and free of throwaway cache clutter.
33. As a teacher who clicks **Open in Default App**, edits a `.docx`, `.pptx`, or `.xlsx` file in Word, Pages, Keynote, Numbers, or WPS Office, saves it, and switches back to Lesson Asset & Prep Vault, I want the app to detect the updated file metadata when the window regains focus and automatically refresh the **Asset**'s thumbnail (and file size), so that my previews never stay stuck showing an outdated version.
34. As a teacher who views the same Office **Asset** in multiple places at different card sizes (list row, grid card, collage cell, Lesson cover), I want all thumbnail surfaces to share one cached thumbnail resolution rather than generating redundant copies per pixel width, so that disk and CPU usage stay minimal.
35. As a teacher who deletes Office **Assets** or uses the app over months across large **Vaults**, I want deleted **Assets**' cached thumbnails to be cleaned up on a best-effort basis and total on-disk cache size to stay bounded, so that the OS cache directory never grows without limit.
36. As a teacher switching to a different **Vault**, I want in-memory thumbnail caches to clear cleanly and any open Quick Look panel to close, so that previews never leak across **Vaults**.

### Missing, Corrupted & Password-Protected File Resilience

37. As a teacher whose Office file is corrupted, empty, or password-protected so macOS Quick Look cannot render actual document content, I want the app to reject generic macOS Finder document icons and fall back cleanly to our own Word/PowerPoint/Excel badge in cards and a helpful fallback card in the **Asset** Inspector, so that the UI stays cohesive and clear.
38. As a teacher whose Office file fails thumbnail generation in the **Asset** Inspector, I want **Open in Default App**, **Reveal in Finder**, and **Quick Look** (when the file exists on disk) to remain clickable, so that I can still open or unlock the file externally.
39. As a teacher whose Office **Asset** was moved or deleted externally in Finder (`isMissing`), I want the exact same amber missing-file indicator on cards/covers and missing-file warning card in the **Asset** Inspector as PDFs, with **Quick Look**, **Open in Default App**, **Reveal in Finder**, and **Set as Cover** disabled.

### Bundle Export

40. As a teacher exporting a weekly **Bundle** `.zip` containing **Lessons** with Office **Assets** (directly linked or inside **Asset Groups**), I want the exported archive to copy the original `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` files verbatim with no PDF conversion and no thumbnail files included, so that exported weekly prep packages remain directly editable and lightweight.

## Implementation Decisions

### Domain Model, SQLite Schema & Vault Classification

- **New `AssetKind::Office` variant**: Add `Office` (serialized as `"office"`) to the Rust `AssetKind` enum and `AssetFilterKind` enum, regenerated automatically into the TypeScript IPC bindings via `tauri-specta` (ADR-0004).
- **Visual eligibility**: Update `AssetKind::is_visual()` in Rust and the shared visual-kind predicate on the frontend so `Image`, `Pdf`, and `Office` are all visual kinds. All existing **Lesson** cover, **Asset Group** cover, automatic cover fallback, and **Asset Group** 2×2 collage rules automatically include `Office` through this single predicate.
- **Extension and MIME classification**: Update the file import classifier to map `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` (case-insensitively) to `AssetKind::Office` while preserving their exact existing MIME types (`application/msword`, `application/vnd.openxmlformats-officedocument.wordprocessingml.document`, `application/vnd.ms-powerpoint`, `application/vnd.openxmlformats-officedocument.presentationml.presentation`, `application/vnd.ms-excel`, `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet`). Keep `.rtf`, `.csv`, `.txt`, `.md`, `.zip`, iWork, and OpenDocument mapped to `AssetKind::Other`.
- **SQLite migration (`0004`)**: Add an idempotent schema migration that rebuilds/updates the `assets` table `CHECK` constraints to allow `'office'` as a file-backed kind (requiring non-null `filename` and `relative_path`), preserves all existing foreign keys, indexes, and timestamps, and backfills existing rows where `kind = 'other'` and either `mime_type` matches one of the six Microsoft Office MIME types or `LOWER(filename)` ends in `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, or `.xls` (covering both present and missing files).
- **Bundle export**: No format conversion or thumbnail bundling; `Bundle` export continues copying all file-backed **Assets** (including `AssetKind::Office`) verbatim.

### Native macOS Quick Look & Out-of-Vault Thumbnail Cache (ADR-0007)

- **Dedicated Rust preview submodule under the Tauri command/platform layer**: Follow the repo's Rust backend organization guidelines by isolating Quick Look thumbnail generation, disk caching, and `QLPreviewPanel` control in focused submodules rather than accumulating logic in top-level `mod.rs` or polluting `Vault` / `VaultSession` with AppKit concerns.
- **Two thumbnail resolution buckets**: Define a typed `ThumbnailBucket` enum (`thumbnail` = `480px` max edge for all card, list, collage, modal, and cover surfaces; `inspector` = `960px` max edge for the **Asset** Inspector preview stage). Every thumbnail call maps into one of these two buckets instead of caching separately per pixel width.
- **Content-only Quick Look thumbnail generation**: On macOS, invoke `QLThumbnailGenerator` requesting content thumbnails only (never generic `.icon` representation fallback) and encode the resulting image as PNG bytes. If macOS cannot generate content (corrupted, empty, or password-protected file), return a clean unavailable/error result so the UI renders its own format badge.
- **Out-of-Vault disk cache**: Store cached PNG files in macOS's OS app cache directory (`app_cache_dir()/thumbnails/`), never inside the **Vault** root (ADR-0002). Allow that cache directory on Tauri's asset protocol scope at startup so the webview can load cached PNGs efficiently via `convertFileSrc` without pushing base64 strings over IPC for every card.
- **Cache keying, invalidation & bounds**:
  - Derive each cache entry key deterministically from `(canonical_file_path, modified_timestamp_nanos, size_bytes, bucket)` (hashed to a flat filename prefixable by `asset_id` so delete cleanup can prune stale entries cleanly).
  - Write cache files atomically (write temp file in cache dir, then rename) so concurrent reads never observe truncated PNGs.
  - Deduplicate concurrent in-flight Rust generation requests for the same key so scrolling or opening a group collage does not spawn duplicate Quick Look work.
  - Enforce a bounded cache size (e.g., pruning least-recently-used/oldest files when exceeding a configured byte/count cap) and perform best-effort deletion of an **Asset**'s cached thumbnails when that **Asset** (or its parent **Asset Group**) is deleted.
- **Native macOS `QLPreviewPanel` integration**:
  - Expose Tauri commands (registered in `tauri-specta`) for `get_office_thumbnail` (resolves `asset_id` via `VaultSession`, verifies file exists and is an Office **Asset**, returns cached PNG path or `null` if content preview unavailable), `open_asset_quick_look` (resolves any non-missing file-backed `asset_id` via `VaultSession` and opens/updates macOS's shared `QLPreviewPanel` on the main AppKit thread), and `close_asset_quick_look` (closes `QLPreviewPanel` if currently visible).
  - `QLPreviewPanel` runs on the macOS main thread with a small AppKit `QLPreviewPanelDataSource` / responder bridge holding the active file URL so repeated calls seamlessly update the active preview item and `Space` / `Escape` inside the native panel dismisses it cleanly.

### Frontend Adapter, Caching, Refresh & UI Behavior

- **Extend existing `DesktopShellAdapter` seam**: Add `getOfficeThumbnailUrl(assetId, bucket)` (backed by the Tauri command + `convertFileSrc` in the Tauri adapter), `openAssetQuickLook(assetId)`, and `closeAssetQuickLook()` directly onto `DesktopShellAdapter`.
- **Frontend in-memory thumbnail cache & revision busting**:
  - Maintain a lightweight in-memory cache/in-flight deduplicator keyed by `(assetId, bucket, cacheGeneration)` (mirroring the caching wrapper around `PdfRenderer`) so navigating between views or re-rendering cards doesn't re-invoke IPC for thumbnails already resolved in this session.
  - Clear the in-memory Office thumbnail cache and close Quick Look on **Vault** switch / generation change (matching `pdfRenderer.clearCache()`).
  - **External-edit refresh on window focus**: Listen for window focus (throttled/debounced cleanly, active only while a **Vault** is open). On regain of focus, bump a lightweight thumbnail revision or trigger a snapshot refresh so any externally edited file's updated `sizeBytes` / `mtime` is picked up from disk and the Rust cache key automatically regenerates the fresh thumbnail; append a cache-busting query token (`?v=...`) when the cached file path/version changes so `WKWebView` does not serve a stale cached image.
- **Format-specific visual identity helper**: Add a small frontend helper mapping an Office **Asset**'s MIME type / filename extension to its sub-format (`word` / `powerpoint` / `excel`), short badge label (`DOCX`, `DOC`, `PPTX`, `PPT`, `XLSX`, `XLS`), and Tailwind color tokens (blue for Word, orange for PowerPoint, green for Excel) plus distinct Lucide icons (`FileText` / `Presentation` / `FileSpreadsheet`).
- **Component updates**:
  - **AssetThumbnail**: Extend to resolve Office thumbnails via the `thumbnail` bucket (`480px`), rendering `<img class="h-full w-full object-cover object-top bg-white" />` (matching PDF crop/background styling) and falling back cleanly to the format-colored Word/PowerPoint/Excel icon badge while loading or on error/null.
  - **AssetFilterBar & asset display helpers**: Add `{ value: 'office', label: 'Office' }` right after `PDF` in both library and modal filter option lists, and update badge label formatting so Office cards and Inspector pills show their format label (`DOCX`, `PPTX`, `XLSX`, etc.).
  - **AssetGrid, AssetList, LessonAssetsZone, AssetGroupInspectorDrawer**: Update `isVisual` checks to share a single `isVisualAssetKind(kind)` helper (`image | pdf | office`) so cover buttons, cover indicators, and 2×2 collages stay consistent everywhere.
  - **AssetInspectorDrawer**:
    - For `asset.kind === 'office'` (non-missing): request the `inspector` bucket (`960px`) thumbnail and render it as a clickable preview image (with a subtle hover hint/affordance to open Quick Look). While loading, show a calm loading state; if thumbnail generation returns `null` or fails, render a clean format-badged fallback card explaining that inline thumbnail preview isn't available and pointing to **Quick Look** / **Open in Default App**.
    - In the file actions row for all non-missing file-backed **Assets** (`kind !== 'text'`): add a **Quick Look** button (disabled when `asset.isMissing`) alongside **Open in Default App** and **Reveal in Finder**.
    - Keyboard handling: in the drawer's `keydown` handler, when `event.key === ' '` (Spacebar) and `asset.kind !== 'text'` and `!asset.isMissing` and `!deleteDialogOpen` and focus is NOT inside an `INPUT`, `TEXTAREA`, `SELECT`, `BUTTON`, `A`, or `contentEditable` element (and no TagPicker/ThemePicker dropdown is active), prevent default page scroll and call `openAssetQuickLook(asset.id)`.
    - Panel lifecycle sync: when the Inspector closes, when the inspected **Asset** is deleted, or when switching to a text-only or missing **Asset**, invoke `closeAssetQuickLook()`. If switching between non-missing file-backed **Assets** while Quick Look was triggered from the Inspector, update/sync the preview cleanly.

## Testing Decisions

### Testing Philosophy

Tests verify observable external behavior and domain invariants—never private helper methods, CSS class strings, or internal cache maps. Following ADR-0004, **Vault** and domain logic are always tested against the real Rust SQLite implementation (never TypeScript in-memory fakes), while OS and native rendering boundaries are isolated behind minimal adapters.

### Seams & Modules Tested

1. **Frontend & Full-Stack UI Seam — Existing `DesktopShellAdapter` + Real Rust `VaultClient` stdio bridge** *(zero new frontend seams)*:
   - Extend `MockDesktopShellAdapter` with configurable per-asset/per-bucket Office thumbnail responses (URL, `null`, delayed promise, or error) and recorded `openAssetQuickLook` / `closeAssetQuickLook` calls.
   - Exercise full user workflows through mounted Svelte UI + real Rust `Vault` stdio bridge:
     - Importing `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls` files (mixed casing) produces `office` **Assets** with format-specific badges (`DOCX`, `PPTX`, `XLSX`, etc.) and filters accurately under the **Office** filter pill alongside **Themes**, **Tags**, **Unused**, and search.
     - Office thumbnails render in **Assets** Grid, **Assets** List, **Asset Group** covers and 2×2 collages, **Lesson** card covers, **Lesson** detail tiles, **Asset Group** Inspector, **Link Existing Asset** modal, and **Bundle** drawer; missing or failed thumbnails fall back cleanly to Word/PowerPoint/Excel badges.
     - Office **Assets** support explicit **Set as Cover**, automatic **Lesson** and **Asset Group** cover fallback, and cover persistence across snapshot reloads.
     - Inside **Asset** Inspector: Office preview renders at `inspector` bucket; clicking the Office preview, clicking **Quick Look**, or pressing `Space` invokes `openAssetQuickLook(asset.id)` for any non-missing file-backed **Asset** (Office, PDF, image, audio, other); pressing `Space` while typing in Title/Notes or focused on a button does NOT trigger Quick Look; closing the drawer, deleting the **Asset**, or switching to a text/missing **Asset** calls `closeAssetQuickLook()`; existing PDF `Page X of Y`, image, and audio previews remain unchanged.
     - Window focus triggers thumbnail cache invalidation/refresh after external edits, and **Vault** switching clears cached thumbnails and closes Quick Look.

2. **Rust Vault Domain & Migration Tests — Existing `Vault` + `TempDir` + `FakeTrashAdapter`** *(zero new seams)*:
   - SQLite migration `0004`: opening a v3 **Vault** containing `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls` (including uppercase extensions and missing files) plus `.rtf`, `.csv`, `.zip`, `.pdf`, `.png`, and `text` rows migrates only the six Office formats from `other` → `office` idempotently while leaving all other rows untouched.
   - `AssetKind::Office` wire serialization (`"office"`), `is_visual() == true`, `AssetFilterKind::Office` queries, **Lesson** and **Asset Group** cover selection & auto-fallback, and verbatim **Bundle** `.zip` export (verifying original Office bytes are archived with no extra thumbnail files).
   - `tauri-specta` TypeScript bindings freshness test passes with the new `AssetKind::Office`, `AssetFilterKind::Office`, and Quick Look commands.

3. **Rust Disk Thumbnail Cache Tests — 1 thin new OS trait (`QuickLookThumbnailer`)**:
   - Mirroring `TrashAdapter` / `FakeTrashAdapter` (ADR-0004), isolate only the macOS `QLThumbnailGenerator` FFI call behind a single `QuickLookThumbnailer` trait (`generate_png(path, max_pixel_size) -> Result<Vec<u8>, ThumbnailError>`).
   - Test the real disk `ThumbnailCache` against `TempDir` with a deterministic fake generator:
     - Cold miss calls generator once at the bucket pixel size (`480` or `960`), writes atomic PNG outside the **Vault**, and returns the cached path.
     - Warm hit returns the cached path without invoking the generator again.
     - Modifying the source file's contents/size or `mtime` (simulating an external edit) invalidates the cache key and regenerates a fresh thumbnail.
     - Generator failure (simulating corrupted/password-protected file or content-unavailable error) returns unavailable cleanly without poisoning the cache with empty/corrupt PNGs.
     - Deleting an **Asset** prunes its cached thumbnails; exceeding the cache cap evicts oldest entries cleanly.

### Prior Art in the Codebase

- Frontend full-stack integration tests backed by the real Rust stdio bridge (`App` test suite and `Asset Group` integration test suites) using `MockDesktopShellAdapter` and `MockPdfRenderer`.
- Rust `Vault` migration, import, cover-selection, and `Bundle` export unit tests using `TempDir` and `FakeTrashAdapter`.

## Out of Scope

- **Non-Microsoft Office formats for thumbnails/Office classification**: Apple iWork packages (`.pages`, `.key`, `.numbers`), OpenDocument (`.odt`, `.odp`, `.ods`), `.rtf`, and `.csv` remain `AssetKind::Other` without thumbnails (though `.rtf`/`.csv` and other file-backed **Assets** still gain the **Quick Look** button and `Space` shortcut inside the **Asset** Inspector).
- **Inline DOM/HTML/canvas rendering of multi-page Office documents** inside the Svelte drawer (e.g., `docx-preview`, SheetJS tables, or JS slide renderers).
- **PDF conversion via LibreOffice, Microsoft Office, or iWork** (neither for previewing nor during **Bundle** `.zip` export).
- **In-app editing** of Office documents (users continue using **Open in Default App**).
- **Grid/List Spacebar Quick Look** outside the **Asset** Inspector (preserving standard button activation on cards/rows).
- **Cross-platform (Windows / Linux) preview backends** (per ADR-0001, the app targets macOS).

## Further Notes

- Architectural decision recorded in ADR-0007 (native macOS Quick Look + out-of-Vault thumbnail cache).
- Domain terminology updated in the root glossary so **Asset** explicitly includes Office documents.
- **Manual macOS verification checklist** (for the thin native FFI layer not exercised in headless `cargo test` / jsdom):
  - Verify `QLThumbnailGenerator` produces crisp content thumbnails for real `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` files at both Retina (`2×`) and non-Retina scales.
  - Verify an encrypted/password-protected `.docx` and a corrupted `.xlsx` do not display a generic macOS Finder icon and instead fall back to the app's Word/Excel badge.
  - Verify `QLPreviewPanel` opens smoothly on click, button press, and `Space`, supports multi-page scrolling, slide navigation, and Excel sheet switching, updates/closes cleanly on **Asset** switch, drawer close, and delete, and does not steal focus when typing spaces in Title or Notes.
  - Verify editing an Office file via **Open in Default App**, saving, and returning to the app refreshes the thumbnail automatically.
