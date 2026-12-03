# 03: Native macOS Quick Look Panel (`QLPreviewPanel`) in the Asset Inspector

**What to build:** Give teachers full multi-page, multi-slide, and multi-sheet inspection inside macOS's native Quick Look panel (`QLPreviewPanel`) directly from the **Asset** Inspector drawer. Clicking an Office **Asset**'s preview image, clicking a **Quick Look** action button, or pressing `Space` opens native macOS Quick Look—supporting all non-missing file-backed **Assets** (Office, PDF, image, audio, and `other` files such as `.rtf` or `.csv`) without altering existing inline PDF, image, or audio previews—while respecting text editing, focused controls, and grid keyboard behavior, and automatically syncing or closing the native panel whenever the user switches **Assets**, deletes an **Asset**, closes the drawer, or switches **Vaults**.

**Blocked by:** 02: Native macOS Quick Look Thumbnails & Out-of-Vault Cache Across All Views

**Status:** resolved

- [x] Native macOS `QLPreviewPanel` commands (`open` for a resolved non-missing file-backed `assetId`, and `close`) execute on the macOS AppKit main thread with a clean `QLPreviewPanelDataSource` bridge, are exported via `tauri-specta` (with bindings freshness test passing), and are exposed on the existing `DesktopShellAdapter` seam (with recorded open/close calls on `MockDesktopShellAdapter`).
- [x] In the **Asset** Inspector file actions row, every non-missing file-backed **Asset** (Office, PDF, image, audio, and `other`) displays a **Quick Look** button alongside **Open in Default App** and **Reveal in Finder**, disabled whenever `isMissing` is true and hidden for text-only **Assets**.
- [x] For an Office **Asset** in the **Asset** Inspector, clicking the rendered preview image opens Quick Look for that **Asset** (with a clear clickable hover affordance), and even when thumbnail generation failed on an unreadable non-missing Office file, **Quick Look** remains available in the actions row.
- [x] Pressing `Space` while the **Asset** Inspector is open triggers Quick Look for the currently inspected non-missing file-backed **Asset**, while strictly ignoring `Space` when typing in the title input or Markdown notes editor, when focus is on a button, link, or form control, when a delete confirmation dialog is open, or when a **Tag**/**Theme** picker dropdown is open.
- [x] Pressing `Space` on cards or rows in the **Assets** Grid or **Assets** List (outside the **Asset** Inspector) retains standard button activation behavior untouched.
- [x] Existing inline previews in the **Asset** Inspector—PDF `Page X of Y` canvas and Left/Right arrow navigation, inline images, and the inline audio player—continue to work unchanged alongside the new **Quick Look** option.
- [x] Closing the **Asset** Inspector drawer, deleting the currently inspected **Asset**, switching **Vaults**, or switching to a text-only or missing **Asset** automatically calls `close` on the Quick Look panel; switching to another non-missing file-backed **Asset** while Quick Look was opened from the Inspector keeps the panel cleanly synchronized rather than showing a stale file.
- [x] Verified with full-app Vitest tests through `MockDesktopShellAdapter` + the real Rust stdio bridge covering click, button, `Space` guards, all file kinds, missing/text states, and panel lifecycle synchronization.

## Comments

- Resolved on integration branch `feat/office-document-previews` (commit `3e44022`, merged in `d313318`; code-review `QuickLookMode` toggle/sync fix in `78a6958`).
