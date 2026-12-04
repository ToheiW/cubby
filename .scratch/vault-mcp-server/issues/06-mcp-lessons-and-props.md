# 06: Lesson & Prop creation and editing over MCP

**What to build:** Enable AI assistants to draft complete **Lessons** directly in the **Vault** and iteratively refine existing **Lessons** — including titles, Markdown learning aims, **Themes**, **Tags**, **Props** checklists, and linked standalone **Assets** and **Asset Groups** — so teaching plans brainstormed in chat are immediately ready for **Cubby** scheduling and **Bundle** export.

**Blocked by:** 01 (SQLite multi-process concurrency & live background GUI refresh in Cubby), 02 (`lesson-vault-mcp` headless binary, Vault discovery & overview)

**Status:** ready-for-agent

- [ ] `create_lesson` creates a **Lesson** with `title`, optional `aims_markdown`, `theme_ids` (existing **Theme** IDs only; unknown IDs fail cleanly without creating **Themes**), `tag_names` (case-insensitive reuse + freeform creation), initial `props` checklist items, and optional linked `asset_ids` and `group_ids`, returning the complete created `LessonDetail`.
- [ ] `update_lesson` supports partial updates to an existing **Lesson**: updating `title`, `aims_markdown`, `theme_ids`, `tag_names`, managing **Props** (adding, renaming, removing, and reordering **Props**), and linking/unlinking standalone **Assets** and **Asset Groups** (rejecting linking a grouped member **Asset** individually when it belongs to an **Asset Group**, per `ADR-0006`).
- [ ] Deleting a **Lesson** is intentionally omitted from MCP (`delete_lesson` is not exposed).
- [ ] End-to-end MCP JSON-RPC tests verify creating a **Lesson** with **Props** and linked **Assets**/**Asset Groups**, iterating on aims/**Props**/**Themes**/**Tags**/links via `update_lesson`, verifying persisted state via `get_lesson` and `search_vault`, and verifying validation errors for unknown **Lesson**, **Theme**, **Asset**, or **Asset Group** IDs.
