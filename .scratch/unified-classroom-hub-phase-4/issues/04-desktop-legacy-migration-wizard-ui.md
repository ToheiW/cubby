# 04: Desktop Legacy Migration Wizard UI & Native Pickers (session + src-tauri + src/)

**What to build:** Expose the legacy migration engine to the macOS desktop app via session protocol ops, Specta bindings, and native Tauri file/folder pickers with default macOS path auto-detection, and deliver the 3-step `LegacyImportModal` wizard reachable from **Settings**, `Manage Class ⋯`, and the empty first-run **Classroom** setup card.

**Blocked by:** 02: Legacy Migration Engine — WAL-Safe Dual-Source Preview & Atomic Commit (cubby-core)

**Status:** resolved

- [x] **Session protocol, Tauri IPC & auto-detection:** Add legacy import preview, execute, and default-source detection ops to `cubby-core` session protocol and `src-tauri` (using native file/folder pickers for `fieldnotes.db` and `PhotoVault/` and auto-detecting `~/Library/Application Support/FieldNotes/fieldnotes.db` and `~/Documents/PhotoVault` when present), and regenerate TypeScript Specta bindings.
- [x] **Three entry points:** Make the wizard reachable from desktop **Settings** (Vault/Classroom section), `Classroom → Students → Manage Class ⋯`, and a subtle secondary action on the empty first-run **Classroom** setup card when the **Vault** has 0 **Classes**.
- [x] **3-step guided `LegacyImportModal`:**
  - Step 1 (**Select Sources**): Enable FieldNotes, Photo Coverage, or both with auto-detected paths, pickers, and Target **Class** selector (`CreateFromFieldNotes` / `CreateNew` / `ExistingClass`).
  - Step 2 (**Review & Match**): Display dry-run `New` vs `Already imported (skipped)` counts, estimated copied media size, missing-file warnings, an editable **Student Match Review** table pairing FieldNotes, Photo Coverage, and existing **Students** (with manual remap or create-new), an explicit **Face Matching Consent** checkbox (default ON when legacy opted-in students exist, noting raw ONNX vectors are never imported and any >20 overflow is trimmed to 20), and an optional `PhotoVault/inbox/` import toggle when images are found.
  - Step 3 (**Import & Summary**): Show progress during commit/blob verification, final imported/skipped counts and warnings, refresh the **Vault** store, and provide a one-click **Open Classroom →** button.
- [x] **Verification:** `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`, `npm run check`, and `npm test` pass, including real `StdioVaultClient` Vitest integration tests exercising dry-run Student Match Review, consent toggle, commit, and idempotent re-run skipped counts against synthetic WAL-mode fixtures.

## Comments

- Merged to `feat/unified-classroom-hub-phase-4` in `711bb6f` (post-review fixes in `a3d7d0f`).
