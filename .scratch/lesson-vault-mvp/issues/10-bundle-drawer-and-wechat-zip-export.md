# 10: Weekly Bundle drawer & WeChat/Windows-ready ZIP export

**What to build:** Complete the teacher's core weekly workflow with a collapsible right-side **Bundle** drawer accessible from both browsing and **Lesson** detail views, allowing cross-**Theme** **Lesson** selection, drag-to-reorder sequencing, live WeChat file-size warnings, and one-click export of a clean, Windows-safe, HTML-free `.zip` archive straight to Downloads — immediately revealed in Finder to drag into WeChat.

**Blocked by:** 04 (TipTap WYSIWYG Markdown editor for Lesson aims & notes), 05 (Stateless Props list on Lessons), 06 (Freeform Tags with inline autocomplete & pill filtering), 07 (Copy-on-import Assets, duplicate renaming & post-import Trash toast), 08 (Image & pdf.js thumbnails, Cover selection & in-app Quick Preview)

**Status:** resolved

- [x] A top-bar **Bundle** button with a live count badge toggles a collapsible right-side **Bundle** drawer accessible from Grid, List, and **Lesson** detail views; every **Lesson** card, list row, and detail header includes a quick one-click toggle to add or remove that **Lesson** from the ephemeral cross-**Theme** queue.
- [x] Inside the **Bundle** drawer, queued **Lessons** display their Cover thumbnail and title, can be dragged to reorder (controlling the `01_`, `02_`, ... export numbering), removed individually, or cleared all at once.
- [x] A live estimated total size indicator sums current on-disk **Asset** sizes across queued **Lessons** and transitions cleanly across WeChat guidance tiers: green (< 100 MB), amber warning (100–200 MB), and red warning (> 200 MB), without ever blocking export.
- [x] Clicking **"Export .ZIP for WeChat"** generates a single `.zip` directly into the user's Downloads folder named `Week_Prep_YYYY-MM-DD.zip` (auto-suffixing `-2`, `-3`, ... on duplicate same-day exports) and immediately triggers **Reveal in Finder**.
- [x] The generated `.zip` contains zero HTML files and zero macOS metadata (`__MACOSX`, `.DS_Store`), sanitizes all folder and file names for Windows (stripping `< > : " / \ | ? *`, control characters, trailing dots/spaces, and Windows reserved device names, and deduplicating colliding lesson folder names), and produces:
  - A root `00_Weekly_Prop_Checklist.txt` (UTF-8 with Windows CRLF line endings) listing `[ ]` checkboxes for every **Prop** grouped under each numbered **Lesson** in queue order.
  - One numbered subfolder per queued **Lesson** (`01_<Sanitized_Title>/`, `02_<Sanitized_Title>/`, ...) containing `00_Lesson_Notes.txt` (title, **Themes**, **Tags**, Markdown aims/notes, and **Props** in CRLF plain text) plus all existing **Asset** files for that **Lesson**.
- [x] If any queued **Lesson** references an **Asset** missing on disk, export still succeeds for all present files and returns clear warning details surfaced in the UI listing the missing file(s).
- [x] Rust `vault` integration tests unzip the real generated archive to assert exact folder structure, Windows-safe sanitization, CRLF checklist and notes content, zero macOS metadata, duplicate output naming, queue ordering, and missing-file warnings; Vitest + Testing Library tests verify cross-**Theme** queueing, drawer reordering, WeChat size tier badges (< 100 MB / 100–200 MB / > 200 MB), export invocation, and missing-file warning display through the in-memory `VaultAdapter`.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `dd2d10c`).
