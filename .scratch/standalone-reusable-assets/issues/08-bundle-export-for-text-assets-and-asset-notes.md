# 08: Weekly Bundle export and size estimate for Text Assets and file Asset notes

**What to build:** Update weekly **Bundle** size estimation and Windows-friendly ZIP export so **Bundles** remain strictly **Lessons**-only while cleanly incorporating linked **Text Assets** and annotated file **Assets** into each **Lesson**'s printable `00_Lesson_Notes.txt` sheet without treating text-only **Assets** as missing files on disk.

**Blocked by:** 02: Reusable Asset model, Vault migration, and Lessons | Assets Theme tab

**Status:** resolved

- [x] **Bundle** size estimation never flags linked text-only **Assets** as missing files on disk and accounts for their nominal text overhead alongside normal binary file **Asset** sizes and missing-file warnings.
- [x] Exporting a **Bundle** appends a cleanly formatted **Assets & Activity Notes** section to a **Lesson**'s `00_Lesson_Notes.txt` (with CRLF line endings for Windows Notepad) whenever that **Lesson** has any linked text-only **Assets** or any linked file **Assets** carrying non-empty notes, listing each item's title (plus filename for file **Assets**) and Markdown notes.
- [x] Exporting a **Bundle** omits the **Assets & Activity Notes** section (or keeps existing output clean) when a **Lesson** has no text **Assets** and no annotated file **Assets**, and skips binary ZIP file copying for text-only **Assets** while exporting all file **Assets** normally.
- [x] Shared **Assets** linked to multiple **Lessons** inside the same **Bundle** export cleanly into each respective **Lesson**'s numbered folder without path or filename conflicts.
- [x] Rust `Vault` bundle tests verify size estimation, missing-file accuracy, CRLF `00_Lesson_Notes.txt` rendering of text **Assets** and file **Asset** notes, and multi-**Lesson** shared **Asset** ZIP export.

## Comments

- Resolved on integration branch `feat/standalone-reusable-assets` (merge commit `17406cd`).
