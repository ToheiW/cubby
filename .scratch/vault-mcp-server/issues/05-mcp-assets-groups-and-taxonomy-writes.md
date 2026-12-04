# 05: Saving Assets, generated file creation, Asset Groups & taxonomy tools over MCP

**What to build:** Enable AI assistants to save materials directly into the **Vault** — importing existing local files (strictly copy-only), staging files/folders into the **Inbox**, saving text-only **Assets**, writing AI-generated content directly as new file-backed **Assets**, organizing **Assets** and **Asset Groups**, and managing **Themes** and **Tags** under strict taxonomy and safety guardrails.

**Blocked by:** 01 (SQLite multi-process concurrency & live background GUI refresh in Cubby), 02 (`lesson-vault-mcp` headless binary, Vault discovery & overview)

**Status:** ready-for-agent

- [ ] The Rust **Vault** engine adds direct content-to-file **Asset** creation (`create_file_asset_from_bytes`) that sanitizes filenames (rejecting empty names, path separators, traversal segments, and `.`-prefixed hidden names), rejects empty payloads and payloads exceeding the size cap (e.g., 25 MiB), detects `mime_type` and `AssetKind`, writes atomically into `assets/<asset_id>/<filename>`, applies **Themes**/**Tags**/**Lesson**/**Asset Group** links in one SQLite transaction (`ADR-0006`), and removes the created asset folder if the DB transaction fails.
- [ ] `save_generated_file_asset` exposes content-to-file creation over MCP accepting `filename`, either UTF-8 `text_content` or `base64_content`, and optional `title`, `notes_markdown`, `theme_ids`, `tag_names`, `lesson_id`, and `group_id`.
- [ ] `import_files_to_vault` imports one or more local file paths directly into `assets/<asset_id>/<filename>` with optional `theme_ids`, `tag_names`, `lesson_id`, `group_id` or `create_group_title`, `title`, and `notes_markdown` — strictly copy-only (original files outside the **Vault** are never modified or trashed).
- [ ] `add_to_inbox` copies one or more local files or nested folders into `vault/inbox/` (preserving hierarchy, collision suffixing, and ignore rules per `ADR-0008`), strictly copy-only.
- [ ] `create_text_asset` creates a text-only **Asset** (`AssetKind::Text`) with `title`, `notes_markdown`, and optional `theme_ids`, `tag_names`, `lesson_id`, and `group_id`.
- [ ] `update_asset` updates an **Asset**'s title, notes, **Themes**, **Tags**, or **Asset Group** membership (supporting both single-asset edits and bulk metadata updates across multiple **Asset** IDs while preserving `ADR-0006` exclusive ownership).
- [ ] `manage_asset_group` creates or updates an **Asset Group** (title, notes, **Themes**, **Tags**, and adding/removing member **Assets**, enforcing `ADR-0006` exclusive membership and group-level **Theme**/**Tag** ownership).
- [ ] `create_theme` and `update_theme` manage **Themes** explicitly, and `rename_tag` renames an existing **Tag**; saving and updating tools reject unknown **Theme** IDs without creating **Themes**, while **Tags** reuse existing names case-insensitively and auto-create when genuinely new.
- [ ] Automated Rust domain tests and MCP JSON-RPC tests verify every save/update/group/taxonomy workflow, filename sanitization, rollback cleanup, `ADR-0006` group invariants, copy-only preservation of source files, and rejection of unknown **Theme** IDs.
