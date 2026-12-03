# 01: Tracer Bullet — Office Asset Kind, Migration, Filtering, Format Badges & Cover Eligibility

**What to build:** Promote Microsoft Office files (`.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls`) from generic `Other` files to first-class visual **Office** **Assets** across the **Vault**, IPC contract, and UI. Newly imported Office files (case-insensitively) classify as `office`, existing v3 **Vaults** automatically backfill previously imported Office **Assets** from `other` to `office` on open without touching files on disk, teachers can filter their library and picker modals with a new **Office** pill, cards and Inspector pills show format-specific labels (`DOCX`/`DOC`, `PPTX`/`PPT`, `XLSX`/`XLS`) and Word/PowerPoint/Excel color-coded icon badges (blue/orange/green), Office **Assets** work everywhere as visual covers for **Lessons** and **Asset Groups** (explicit **Set as Cover**, automatic fallback, and 2×2 collages), and exported **Bundle** archives continue copying original Office files verbatim.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Importing `.docx`, `.doc`, `.pptx`, `.ppt`, `.xlsx`, and `.xls` files (including uppercase or mixed-case extensions, via file picker or Finder drag-and-drop, in Copy or **⌘** Move mode, standalone, into a **Lesson**, or into an **Asset Group**) classifies them as `office` **Assets** while preserving their existing Office MIME types and all copy-verification, **Theme**/**Tag** snapshotting, and trash-original behaviors.
- [x] Non-Office files such as `.rtf`, `.csv`, `.txt`, `.md`, `.zip`, `.pages`, `.key`, `.numbers`, `.odt`, `.odp`, and `.ods` remain classified as `other`.
- [x] Opening an existing v3 **Vault** idempotently runs SQLite migration v4, updating the `assets` kind check constraints to allow `office` as a file-backed kind and backfilling existing `other` rows whose MIME type or case-insensitive filename matches any of the six Microsoft Office formats (including files currently missing on disk) without altering other rows, timestamps, foreign keys, or files on disk.
- [x] Regenerated `tauri-specta` TypeScript bindings expose the `office` variant on both `AssetKind` and `AssetFilterKind`, and the bindings freshness test passes.
- [x] The **Asset** filter bar displays an **Office** pill right after **PDF** (in both the **Assets** tab library and picker modals), and combining **Office** with **Themes**, **Tags**, **Unused**, search, and clear-filters works identically to the **PDF** filter.
- [x] Office **Assets** render format-specific badges (`DOCX`, `DOC`, `PPTX`, `PPT`, `XLSX`, `XLS`) on cards, list rows, and the **Asset** Inspector header, along with distinct format-colored icon badges—blue for Word (`.docx`/`.doc`), orange for PowerPoint (`.pptx`/`.ppt`), and green for Excel (`.xlsx`/`.xls`).
- [x] Office **Assets** are visual (`is_visual() == true`) across backend and frontend: they can be explicitly set via **Set as Cover** on **Lessons** and **Asset Groups**, are chosen automatically by **Lesson** and **Asset Group** fallback cover selection and new-**Lesson** creation from selected **Assets**, and participate in **Asset Group** 2×2 visual collages.
- [x] Exporting a weekly **Bundle** `.zip` copies linked Office **Assets** (direct and inside **Asset Groups**) verbatim as their original files with no format conversion.
- [x] Verified end-to-end with Rust migration/domain/cover/**Bundle** tests and full-app Vitest tests running over the real Rust stdio bridge (per ADR-0004).

## Comments

- Resolved on integration branch `feat/office-document-previews` (commit `b375940`, merged in `6f6ee1e`; code-review refinements in `78a6958`).
