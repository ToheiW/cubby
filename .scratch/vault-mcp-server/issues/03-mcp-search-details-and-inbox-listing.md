# 03: Unified Vault search, entity detail lookup & Inbox listing over MCP

**What to build:** Give MCP clients fast, accurate read-only visibility across the entire **Vault** library and **Inbox** — allowing an AI assistant to search **Lessons**, **Assets**, **Asset Groups**, and **Inbox** items with filters in one call, inspect full **Lesson**/**Asset**/**Asset Group** details (including **Props**, linked items, and absolute disk paths), and list untriaged **Inbox** items with subfolder context.

**Blocked by:** 02 (`lesson-vault-mcp` headless binary, Vault discovery & overview)

**Status:** ready-for-agent

- [ ] `search_vault` (`readOnlyHint: true`) queries across **Lessons** (title, aims, **Props**, **Tags**, linked **Assets**/**Asset Groups**), **Assets** (title, filename, notes, **Tags**), **Asset Groups** (title, notes, **Tags**, member titles/filenames/notes), and optionally **Inbox** items (filename and subfolder path), supporting filters for `query`, `theme_id`, `unassigned_only`, `tag_ids`/`tag_names`, `kind`, `unused_only`, `entity_types`, and bounded `limit` with total match counts.
- [ ] `get_lesson` (`readOnlyHint: true`) returns the full **Lesson** detail including title, Markdown aims, **Props**, **Themes**, **Tags**, linked standalone **Assets** (with absolute file paths when file-backed), and linked **Asset Groups** (with their member **Assets**), returning a structured `isError: true` result when the ID does not exist.
- [ ] `get_asset` (`readOnlyHint: true`) returns full metadata for an **Asset** or **Asset Group** (title, notes, filename, kind, MIME type, size, missing-file status, **Themes**, **Tags**, group membership or member **Assets**, linked **Lessons**, and absolute disk path for file-backed **Assets**), returning a structured `isError: true` result when not found.
- [ ] `list_inbox` (`readOnlyHint: true`) returns all untriaged **Inbox** items (`relativePath`, `filename`, `subfolder`, `titleSuggestion`, `mimeType`, `kind`, `sizeBytes`, `modifiedAt`), with optional substring filter (`query`) and `kind` filter, respecting `ADR-0008` ignore rules.
- [ ] Untriaged **Inbox** files never leak into **Asset** or **Lesson** search results unless `inbox` is explicitly included in `search_vault`'s entity scope.
- [ ] End-to-end MCP JSON-RPC tests verify every filter combination, limit/truncation behavior, missing-ID errors, **Prop** and **Asset Group** search matches, and `Inbox` isolation against a real populated `Vault` in `TempDir`.
