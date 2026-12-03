# 04: External-Edit Thumbnail Refresh & Cache Cleanup Lifecycle

**What to build:** Keep Office thumbnails fresh when teachers edit files externally and prevent the OS thumbnail cache from growing unbounded over time. When a teacher opens an Office **Asset** via **Open in Default App**, saves edits in Word, Pages, Keynote, Numbers, or WPS Office, and switches back to the app, regaining window focus refreshes file metadata and busts stale cached thumbnails so the updated page/slide/sheet appears automatically without restarting the app. In addition, deleting a standalone **Asset** or deleting an **Asset Group** with its files prunes their cached thumbnails on a best-effort basis, and the disk cache enforces a bounded size/entry cap via oldest-entry eviction.

**Blocked by:** 02: Native macOS Quick Look Thumbnails & Out-of-Vault Cache Across All Views

**Status:** resolved

- [x] When a **Vault** is open and the application window regains focus (throttled/debounced cleanly to avoid redundant churn), the frontend reconciles live file metadata via snapshot refresh and invalidates in-memory Office thumbnail entries whose underlying file metadata (`sizeBytes` or disk `mtime`) changed—appending a cache-busting query version when a new cached thumbnail path/revision is returned so the webview immediately renders the updated image.
- [x] Modifying an Office file on disk (changing its contents/size or `mtime`) causes the next thumbnail request to miss the stale cache entry, regenerate a fresh PNG at the appropriate bucket size, and serve the updated preview across both thumbnails and the **Asset** Inspector.
- [x] Deleting a standalone Office **Asset** or deleting an **Asset Group** (with its member files) triggers best-effort removal of all cached thumbnail files belonging to those deleted **Asset** IDs from the OS cache directory, without failing the delete operation if cache files are absent or busy.
- [x] The disk thumbnail cache enforces a bounded maximum size/entry limit by evicting least-recently-used or oldest cached PNGs whenever new writes exceed the cap, ensuring macOS's app cache directory never grows without bound across long-lived or multiple **Vaults**.
- [x] Verified with Rust disk-cache tests against `TempDir` (external-edit `mtime`/`size` invalidation, delete-time pruning of per-**Asset** entries, and bounded cache eviction) and full-app Vitest tests over the real Rust stdio bridge verifying window-focus refresh after an on-disk file edit.

## Comments

- Resolved on integration branch `feat/office-document-previews` (commit `35c65fd`, merged in `92e819a`; code-review refinements in `78a6958`).
