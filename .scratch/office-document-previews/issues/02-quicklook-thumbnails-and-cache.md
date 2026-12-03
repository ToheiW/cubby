# 02: Native macOS Quick Look Thumbnails & Out-of-Vault Cache Across All Views

**What to build:** Render crisp page-1, slide-1, and sheet-1 thumbnails for all six Microsoft Office formats across every surface where PDFs currently show thumbnails—as well as a higher-resolution preview stage inside the **Asset** Inspector—using native macOS `QLThumbnailGenerator` offline with zero third-party installs. Generated thumbnail PNGs are stored atomically in macOS's OS app cache directory (never inside the **Vault** folder, preserving ADR-0002) using two size buckets (`480px` thumbnails and `960px` inspector previews) keyed by file path, modification time, byte size, and bucket, so reopening a **Vault** loads cached thumbnails immediately while corrupted, empty, or password-protected files reject generic Finder icons and fall back cleanly to our Word/PowerPoint/Excel badges.

**Blocked by:** 01: Tracer Bullet — Office Asset Kind, Migration, Filtering, Format Badges & Cover Eligibility

**Status:** resolved

- [x] A dedicated Rust thumbnail cache module stores generated PNGs in macOS's OS app cache directory (never inside the **Vault** folder), scopes that cache directory on Tauri's asset protocol at startup, writes cache entries atomically, deduplicates concurrent in-flight generation requests for the same key, and keys entries by canonical file path, modification timestamp, byte size, and bucket (`thumbnail` = `480px`, `inspector` = `960px`).
- [x] Native macOS `QLThumbnailGenerator` is isolated behind a single thin `QuickLookThumbnailer` Rust trait (mirroring `TrashAdapter` per ADR-0004) and requests content-only thumbnails (no generic Finder `.icon` fallback), returning an unavailable error when macOS cannot render actual document content (such as corrupted, empty, or password-protected Office files).
- [x] A `tauri-specta` command resolves an `assetId` via the active **Vault** session, verifies the **Asset** is a present Office file, returns the cached PNG path (or `null` when content thumbnail generation is unavailable), and passes the bindings freshness test.
- [x] The existing `DesktopShellAdapter` seam exposes Office thumbnail URL resolution by `assetId` and bucket (`thumbnail` | `inspector`), backed by frontend in-memory caching and in-flight deduplication that clears cleanly on **Vault** switch; `MockDesktopShellAdapter` supports configurable thumbnail URLs, `null` fallbacks, delays, and errors for Vitest tests.
- [x] Office **Assets** load thumbnails asynchronously without blocking interaction and render them cropped cleanly from the top on white backgrounds (matching PDFs) across **Assets** Grid, **Assets** List, **Asset Group** covers and 2×2 collages, **Lesson** card covers, **Lesson** detail tiles, **Asset Group** Inspector rows, **Link Existing Asset** modal rows, and **Bundle** drawer covers.
- [x] Inside the **Asset** Inspector drawer, non-missing Office **Assets** render the high-resolution `inspector` (`960px`) preview image; while loading they show a calm loading state, and if thumbnail generation returns `null` or fails they display a clean format-badged fallback card keeping **Open in Default App** and **Reveal in Finder** enabled.
- [x] Missing Office **Assets** (`isMissing`) show the exact same amber missing-file indicator on cards/covers and missing-file warning card in the **Asset** Inspector as missing PDFs, with cover and file actions disabled.
- [x] Verified with Rust disk-cache tests against `TempDir` using a deterministic fake `QuickLookThumbnailer` (testing cold miss, warm hit, two-bucket sizing, `mtime`/`size` invalidation, and non-poisoning error fallback) and full-app Vitest tests via `MockDesktopShellAdapter` + the real Rust stdio bridge.

## Comments

- Resolved on integration branch `feat/office-document-previews` (commit `2f0bbf0`, merged in `e2bb945`; code-review refinements in `78a6958`).
