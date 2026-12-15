# 05: Desktop Classroom Storage Panel, Semester Archiving, Export & Prune Modal & Pruned Photo UX (session + src-tauri + src/)

**What to build:** Wire desktop storage accounting, **Semester** archive export, Mac **Pruned Photo** reclamation, and **Clear Local Face Cache** through the session protocol and Tauri shell, add **Semester** archiving controls and `Settings → Classroom Storage` + 2-step **Export & Prune** modal, and render calm **Pruned Photo** placeholders across desktop photo views.

**Blocked by:** 03: Classroom Storage Accounting, Mac Export & Prune, Mobile Offload Guard & Clear Face Cache (cubby-core)

**Status:** resolved

- [x] **Session protocol, Tauri commands & Specta bindings:** Expose `classroom_storage_summary`, `export_semester_archive`, `prune_semester_photos`, `clear_local_face_cache`, and native archive destination folder picker / Finder reveal through the desktop session & Tauri IPC seam, regenerating TypeScript Specta bindings.
- [x] **Semester Archive/Unarchive & Settings → Classroom Storage:** Add `Archive` / `Unarchive` actions and a subtle *"Manage Storage…"* link to `Manage Class ⋯ → Semesters`. Add `ClassroomStoragePanel` inside desktop **Settings** showing total and per-**Semester** storage breakdown (`Active` / `Archived`, photo counts, on-disk size, pruned count), Unassigned, Avatars/Covers, Enrolment Portraits, Assets/Inbox, and local **Face Cache**, with **Archive / Unarchive**, **Export Semester Archive…**, **Export & Prune Photos…** (enabled for archived semesters with unpruned photos), and **Clear Local Face Cache**.
- [x] **2-step `PruneSemesterModal`:**
  - Step 1: Optional **Export Semester Archive to Folder…** with *"Include Semester Reports"* checked by default and *"Reveal in Finder"* after export, plus a *"Skip export — I already have a backup"* bypass.
  - Step 2: Scope radio (**Prune all photos in this Semester** default vs **Prune unselected photos only (keep Semester Report Selections)**) displaying exact MB previews for both, a clear notice showing how many photo-backed `face_references` will be removed while keeping enrolment portraits, tags, rosters, and reports intact, and **Move Photos to Trash** confirmation.
- [x] **Calm Pruned Photo UX:** Across **Photo Activities**, Lightbox, and `Reports → Semester Photo`, render `PhotoFileState::Pruned` items with a calm *"Archived externally"* badge, filename, confirmed **Photo Tags**, and `★` indicator, cleanly disabling image-only actions (Export, Copy to Clipboard, Pick for Parents, Set as Cover, Face Analysis).
- [x] **Verification:** `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`, `npm run check`, and `npm test` pass, including real `StdioVaultClient` Vitest integration tests covering Semester Archive/Unarchive, Classroom Storage breakdown, Export & Prune (`All` vs `Keep Report Selections`), Clear Local Face Cache, and Pruned placeholder rendering.

## Comments

- Merged to `feat/unified-classroom-hub-phase-4` in `759958f` (post-review fixes in `a3d7d0f`).
