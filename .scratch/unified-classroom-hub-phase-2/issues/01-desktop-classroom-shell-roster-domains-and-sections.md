# 01: Desktop Classroom Shell, Students Roster, Learning Domains & Report Sections

**What to build:** Add the **Classroom** workspace to **Cubby** desktop as a single sidebar entry with `Daily Log | Students | Reports` top tabs (matching `Assets | Lessons` and `Month | Upcoming`), silent active-**Class** auto-selection with no Class name cluttering headers, full **Students** roster and avatar management, and unobtrusive **Class**, **Report Section**, and **Learning Domain** configuration—backed end-to-end by desktop session protocol ops, regenerated TypeScript bindings, and real Rust-backed tests.

**Blocked by:** None (can start immediately once Phase 1 is merged)

**Status:** resolved

- [ ] **Single Classroom sidebar entry & workspace shell:** Add one `Classroom` navigation item to the desktop sidebar opening a unified workspace with `Daily Log | Students | Reports` top tabs (with lightweight placeholders for Daily Log and Reports until tickets `02` and `04` land) and zero Phase 3 biometric (`face_consent` / Face Enrolment) or **Semester** UI.
- [ ] **Silent active-Class auto-selection & first-run setup:** Automatically select the single active (non-archived) **Class** without showing the Class name or a switcher in workspace headers; when a **Vault** has zero **Classes**, display a one-step setup card to create a **Class** and initial **Students**.
- [ ] **Starter Report Sections auto-seeding:** Creating a new **Class** automatically seeds an editable starter set of ordered **Report Sections** (*Overview*, *Social & Self-Help* → *Social* + *Self-Help*, *Motor Skills* → *Motor*, *Language & Inquiry* → *Language* + *Inquiry* + *Numeracy*) mapped to the 6 pre-seeded **Learning Domains** so **Report Studio** works out of the box.
- [ ] **Students roster & slide-over Student Inspector:** Display active **Students** by default (with an archived filter toggle) showing avatar (color swatch or managed avatar photo), full name, `@short_name`, aliases, pronouns, and current-window observation count. Clicking a row opens a slide-over **Student Inspector** to edit fields (enforcing per-class case-insensitive `short_name` uniqueness), upload or remove a managed avatar photo via native file picker (stored under `classroom_photos/avatars/` and served safely inside the active **Vault** boundary without ever exposing `enrolments/`), **Archive / Restore** as the primary removal action, or permanently delete behind an explicit confirmation dialog.
- [ ] **Unobtrusive Class, Report Section & Learning Domain administration:** Tuck a subtle `Manage Class ⋯` button inside `Students` opening a tabbed modal for **Class Settings** (rename, academic year, `coverage_radar_target`, archive, create, or switch when multiple active **Classes** exist), ordered **Report Sections** (add, rename, reorder, map **Learning Domains**), and **Vault**-level **Learning Domains** (add, rename, recolor, delete).
- [x] **Verification:** Rust session-protocol tests pass via `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`, TypeScript bindings are regenerated cleanly, and desktop `npm run check` + `npm test` verify all roster, avatar, section, and domain flows through the real Rust stdio bridge.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `009f41c`; post-review hardening at `1774ed3`).
