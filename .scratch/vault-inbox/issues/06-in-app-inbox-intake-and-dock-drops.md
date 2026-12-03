# 06: In-app Inbox intake & macOS Dock icon drops

**What to build:** Enable effortless file and nested-folder intake into `vault/inbox/` from three entry points—dragging files or folders onto the macOS Dock icon, dragging files or folders onto the **Inbox** window, and clicking **Add Files…** in the **Inbox** top bar. All three share a single non-destructive `AddToInbox` flow that preserves nested folder hierarchies, auto-suffixes collisions, skips items already inside `vault/inbox/`, and offers the existing optional **"Move originals to Trash?"** toast—with tailored UX for warm Dock drops, cold-launch Dock drops, and drops arriving while on the Vault Picker.

**Blocked by:** 01: Inbox scanning, sidebar badge & Split-Triage shell

**Status:** resolved

- [x] `AddToInbox` accepts any mix of regular files and nested folders, copying files non-destructively into `vault/inbox/` while preserving nested folder structure for dropped folders, applying the same hidden/temp/symlink ignore rules as Inbox scanning, verifying copied byte sizes, and rolling back partial copies on I/O failure.
- [x] Name collisions in `vault/inbox/` (for both files and top-level dropped folders) are resolved automatically by suffixing `-2`, `-3`, etc. rather than overwriting existing untriaged items; source paths already located inside `vault/inbox/` are safely skipped without creating duplicates.
- [x] Successfully copied external source files and top-level dropped folders are recorded as verified originals so the existing optional **"Move originals to Trash?"** toast works seamlessly for both loose files and dropped folders (and rejects unverified paths).
- [x] Clicking **Add Files…** in the **Inbox** top bar or dragging files/folders onto the **Inbox** window copies them into `vault/inbox/` via `AddToInbox`, refreshes the **Inbox** queue and badge immediately, and shows the optional **"Move originals to Trash?"** toast.
- [x] The macOS app bundle registers document types (`public.item` and `public.folder`) with `LSHandlerRank` set to `Alternate`, enabling Dock icon drops for any file or folder without overriding Finder's default double-click apps.
- [x] Tauri `RunEvent::Opened` converts dropped `file://` URLs to local paths, buffers cold-launch drops in a managed queue until the frontend drains them via `takePendingDockDrops`, and emits live `dock-files-dropped` events for warm drops through `DesktopShellAdapter`.
- [x] **Warm Dock drop (Vault open)**: copies items into `vault/inbox/`, updates the **Inbox** sidebar badge, stays on the user's current view without interrupting active work, and shows a toast with a **"View Inbox"** action button alongside the optional **"Move originals to Trash?"** toast.
- [x] **Cold-launch Dock drop (app closed)**: launches the app, auto-opens the last active **Vault**, ingests the dropped items into `vault/inbox/`, navigates directly to **Inbox**, and offers the optional **"Move originals to Trash?"** toast.
- [x] **No-Vault Dock drop (Vault Picker / first launch)**: queues dropped paths in memory with a visible notice banner on the Vault Picker (`N item(s) waiting for Inbox…`), and automatically ingests them into `vault/inbox/` and opens **Inbox** as soon as the user opens or creates a **Vault**.
- [x] Verified with Rust `AddToInbox` / collision / folder-trash / `PendingDockDrops` unit and integration tests (`TempDir` + `FakeTrashAdapter`), `tauri-specta` bindings freshness test, and full-stack frontend tests exercising in-app drops and warm, cold-launch, and Vault-Picker Dock drops through `MockDesktopShellAdapter` and the real Rust stdio bridge.

## Comments

- Resolved on integration branch `feat/vault-inbox` (commit `4fa22ac`, merged in `c923367`; code-review refinements in `7001659`).
