# 04: TipTap WYSIWYG Markdown editor for Lesson aims & notes

**What to build:** Replace any plain notes placeholder inside the **Lesson** detail view with a live-formatting Notion/Obsidian-style WYSIWYG Markdown editor (powered by headless TipTap) so the teacher can write learning aims, teaching notes, and activity steps with effortless rich formatting while storing clean plain Markdown that auto-saves automatically.

**Blocked by:** 03 (Lesson CRUD, visual grid/list views & M:N Theme assignment)

**Status:** resolved

- [x] Inside **Lesson** detail, the Learning Aims & Notes area mounts a Tailwind-styled headless TipTap editor supporting headings, bold, italic, bulleted lists, numbered lists, and standard Markdown input shortcuts.
- [x] Editor content serializes cleanly to and loads faithfully from Markdown (`aims_markdown`) persisted in the **Vault** database.
- [x] Edits trigger debounced auto-save without a manual Save button, flush cleanly when navigating away from the **Lesson**, and surface a visible error indicator if persistence fails.
- [x] Switching between different **Lessons** updates editor contents accurately without leaking notes from the previously viewed **Lesson**.
- [x] Rust tests verify Markdown persistence round-trips in `db` / `vault`, and frontend Vitest + Testing Library tests verify loading, editing, debounced auto-save, and error-state feedback through the in-memory `VaultAdapter`.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `6c97565`).
