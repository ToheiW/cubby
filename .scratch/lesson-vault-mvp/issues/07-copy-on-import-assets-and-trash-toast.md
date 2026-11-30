# 07: Copy-on-import Assets, duplicate renaming & post-import Trash toast

**What to build:** Let the teacher drag and drop any files from Finder (or pick them via a native macOS file dialog) into a **Lesson**'s **Asset** drop zone, safely copying each file into the **Vault** with collision-safe renaming, offering an opt-in post-import **"Move originals to Trash?"** toast, and supporting safe **Asset** deletion, native **Open in Default App** / **Reveal in Finder**, and graceful **"Missing file"** handling if a file is later moved outside the app.

**Blocked by:** 03 (Lesson CRUD, visual grid/list views & M:N Theme assignment)

**Status:** resolved

- [x] The **Lesson** detail view includes a drag-and-drop **Asset** zone (handling native Tauri file drop events) plus a native file picker button accepting any file type (PDFs, images, audio clips, documents, craft templates).
- [x] Importing copies each source file into the **Lesson**'s folder inside the **Vault**, computes byte size and file kind/MIME type, and inserts the **Asset** metadata row atomically (cleaning up any copied file if the database write fails).
- [x] Dropping a file whose filename matches an existing **Asset** on the same **Lesson** automatically renames the copy (e.g., appending ` (2)`, ` (3)` before the extension) so earlier versions are never overwritten.
- [x] After a verified import succeeds, a dismissible toast offers a one-click **"Move originals to Trash?"** action that moves only those verified original source paths to macOS Trash via the swappable `TrashAdapter` (never permanent deletion).
- [x] Each **Asset** renders as a tile with its filename, formatted size, crisp file-type icon, and actions to **Open in Default App**, **Reveal in Finder**, and delete (moving the **Vault** file to macOS Trash and removing its database row).
- [x] If an **Asset**'s file is missing from disk when loading a **Lesson**, the UI displays a clear **"Missing file"** badge on that tile instead of crashing, while keeping all other **Assets** usable.
- [x] Rust tests (`db` + `vault` with real `TempDir` and fake `TrashAdapter`) verify copy-on-import, collision renaming, rollback on failure, post-import original trashing, **Asset** deletion to Trash, and missing-file detection; Vitest + Testing Library tests verify import, Trash toast action, deletion, and missing-file UI states through the in-memory `VaultAdapter`.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `0b22677`).
