# 01: Inbox scanning, sidebar badge & Split-Triage shell

**What to build:** Create the foundational **Inbox** experience across the **Vault** backend and desktop UI. Opening or creating any **Vault** automatically ensures `vault/inbox/` exists on disk and recursively scans it for untriaged files (preserving relative subfolder context while ignoring hidden/system files, Office lock files, browser partial downloads, and symlinks) without inserting anything into `vault.db` or leaking untriaged files into `All`, `Unassigned`, global search, or **Asset** pickers (`ADR-0008`). In the UI, add a top-level **Inbox** item with a live pending-count badge above `All` and `Unassigned` in the sidebar (giving `Unassigned` a distinct icon), and open a Mail/Superhuman-style Split-Triage workspace: a dedicated **Inbox** top bar (filename/path search, file-type filters, and **Open Folder in Finder**), a slim left queue grouped by collapsible subfolders, a calm empty state, and a right-hand preview pane showing the selected item's inline PDF/image/audio preview, subfolder breadcrumb, file metadata, **Open in Default App**, and **Reveal in Finder**.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Creating a new **Vault** or opening an existing **Vault** automatically creates `vault/inbox/` on disk idempotently without modifying existing **Lessons**, **Themes**, **Tags**, **Assets**, or **Asset Groups**.
- [x] Recursive scanning of `vault/inbox/` detects top-level and deeply nested files, reports normalized relative paths, optional subfolder paths, filename-stem title suggestions, MIME types, `AssetKind` classifications (including `Office`), sizes, and timestamps, and silently ignores `.`-prefixed hidden files/folders (such as `.DS_Store`), `~$*` Office lock files, partial downloads (`.crdownload`, `.download`, `.part`, `.tmp`), and symlinks.
- [x] Files sitting in `vault/inbox/` remain purely filesystem-backed (no `vault.db` rows) and never appear in `All`, `Unassigned`, **Theme** views, global search, **Link Existing Asset** modals, or **Add to Group** modals.
- [x] `VaultInfo` reports `inboxCount`, `VaultSnapshot` includes scanned `inboxItems` under `ADR-0005` snapshot sync, `NavSelection` supports `Inbox`, and generated `tauri-specta` TypeScript bindings stay up to date (`ADR-0004`).
- [x] The sidebar shows **Inbox** as a top-level item above `All` and `Unassigned` with the inbox icon and a live count badge whenever `inboxCount > 0`, while `Unassigned` uses a distinct icon.
- [x] Selecting **Inbox** hides the `Lessons | Assets` tab switcher and opens the Split-Triage workspace with an **Inbox** top bar (count, filename/subfolder-path search, `All | PDF | Office | Image | Audio | Other` filter pills, and **Open Folder in Finder**), a compact collapsible subfolder-grouped filename queue on the left (supporting click and keyboard selection), and a large live preview pane on the right (inline PDF with page controls, inline image, inline audio player, fallback card for other types, subfolder breadcrumb, **Open in Default App**, and **Reveal in Finder**).
- [x] All Inbox OS opener/reveal actions strictly validate that the requested path resolves inside the active **Vault**'s `vault/inbox/` (rejecting path traversal or out-of-Inbox paths).
- [x] An empty **Inbox** (and an empty search/filter match) renders a clear, helpful empty state with an **Open Folder in Finder** shortcut (or clear-filters control when filtered).
- [x] Switching **Vaults** or externally adding/removing/renaming files in `vault/inbox/` and regaining window focus refreshes the **Inbox** badge and queue cleanly with zero missing-file errors.
- [x] Verified with Rust `Vault` / `VaultSession` integration tests (`TempDir`) and full-stack frontend integration tests backed by the real Rust stdio bridge and `MockDesktopShellAdapter` (no TypeScript **Vault** fakes).

## Comments

- Resolved on integration branch `feat/vault-inbox` (commit `1dd76d7`, merged in `659eb6b`; code-review refinements in `7001659`).
