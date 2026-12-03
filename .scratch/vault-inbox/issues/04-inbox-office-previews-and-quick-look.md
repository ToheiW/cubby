# 04: Inbox Office Quick Look previews & native Quick Look panel

**What to build:** Bring `ADR-0007` native macOS Quick Look preview parity to untriaged files in the **Inbox** Split-Triage stage. Office documents (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`) sitting in `vault/inbox/` render crisp high-resolution previews using the existing out-of-Vault thumbnail cache (with distinct Word/PowerPoint/Excel fallback cards when content preview is unavailable), and every file in the **Inbox** gets a **Quick Look** action button and `Space` shortcut opening macOS's native `QLPreviewPanel`—synchronizing or closing cleanly when switching items, leaving **Inbox**, or switching **Vaults**.

**Blocked by:** 01: Inbox scanning, sidebar badge & Split-Triage shell

**Status:** resolved

- [x] Path-validated Tauri commands expose Office thumbnail generation (`inspector` bucket via the existing out-of-Vault `ThumbnailCache`) and native macOS `QLPreviewPanel` open/toggle/sync for files inside the active **Vault**'s `vault/inbox/`, rejecting any path outside `vault/inbox/` or missing files.
- [x] `DesktopShellAdapter` exposes the Inbox Office thumbnail and Inbox Quick Look methods alongside the existing **Asset** methods, with `tauri-specta` bindings kept in sync.
- [x] Selecting an Office file (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, `.xls`) in the **Inbox** renders its high-resolution preview image in the right triage stage; clicking the preview opens native Quick Look; unavailable/corrupt/password-protected files fall back cleanly to the format-colored Word/PowerPoint/Excel badge card without blocking **Open in Default App**, **Reveal in Finder**, or **Quick Look**.
- [x] Every file in the **Inbox** (Office, PDF, image, audio, and `Other` types like `.rtf` or `.csv`) exposes a **Quick Look** button in the triage stage header and responds to pressing `Space` to open/toggle native Quick Look.
- [x] Pressing `Space` while focused inside text inputs, textareas, search boxes, **Tag** inputs, buttons, or dialogs inside the **Inbox** retains normal typing/button behavior and never triggers Quick Look.
- [x] Switching to another **Inbox** item keeps Quick Look synchronized; leaving the **Inbox** view, emptying the **Inbox**, entering batch mode with no single preview, or switching **Vaults** closes any open native Quick Look panel automatically.
- [x] Editing an Office file in `vault/inbox/` externally and returning focus to the app refreshes its cached preview cleanly via the existing file-metadata cache key.
- [x] Verified with Rust path-validation and `ThumbnailCache` (`FakeQuickLookThumbnailer`) tests plus full-stack frontend integration tests via `MockDesktopShellAdapter`.

## Comments

- Resolved on integration branch `feat/vault-inbox` (commit `244ce0e`, merged in `b5502a1`; code-review refinements in `7001659`).
