# 07: Weekly Bundle ZIP Subfolder Export & Size Estimation

**What to build:** Extend weekly **Bundle** size estimation, missing-file warnings, and `.zip` archive generation so **Lessons** linked to **Asset Groups** export cleanly with each group's files organized into a named subfolder inside its **Lesson** folder, complete with group and member notes and accurate WeChat size tier calculations.

**Blocked by:** 06 (Live-Linked Asset Groups in Lessons, Covers & Lesson Search)

**Status:** resolved

- [x] **Bundle** size estimation traverses both directly linked **Assets** and all members of linked **Asset Groups** for every queued **Lesson**, deduplicating by **Asset** ID so no file is double-counted, adding nominal text overhead for text members and group notes, and updating WeChat size tier warnings accurately.
- [x] Any missing file **Asset** inside a linked **Asset Group** is surfaced in **Bundle** missing-file warnings with both the **Lesson** title and **Asset Group** context, while text-only members are never flagged as missing.
- [x] Exporting a **Bundle** `.zip` creates a sanitized unique subfolder inside each numbered **Lesson** folder for every linked **Asset Group** (resolving case-insensitive name collisions against sibling files or folders cleanly) and writes the group's file **Assets** inside that subfolder in member order.
- [x] When a linked **Asset Group** has non-empty Markdown notes, **Bundle** export writes a `00_Group_Notes.txt` file inside that group's subfolder, and appends the group's title, group notes, and any text members or annotated file members under a clear group heading inside the **Lesson**'s `00_Lesson_Notes.txt`.
- [x] Verified with Rust bundle estimation/ZIP inspection tests (including real `.zip` entry paths, collision handling, CRLF notes formatting, deduplication, and sparse large-file tier checks) and store/app Vitest tests verifying live **Bundle** estimates and export warnings when queued **Lessons** contain **Asset Groups**.

## Comments

- Resolved on integration branch `feat/asset-groups` (commit `4c62a0c`; code review refinements in `6b4977b`).
