# 07: Autonomous Inbox triage & recoverable Inbox trash over MCP

**What to build:** Enable AI assistants to file untriaged **Inbox** items (individually or in batches, including grouping related multi-part files into an **Asset Group** or linking to a **Lesson**) out of `vault/inbox/` into organized **Vault** **Assets**, and recoverably trash confirmed junk/duplicates from `vault/inbox/` to macOS Trash while keeping permanent **Vault** deletions off-limits.

**Blocked by:** 01 (SQLite multi-process concurrency & live background GUI refresh in Cubby), 02 (`lesson-vault-mcp` headless binary, Vault discovery & overview)

**Status:** ready-for-agent

- [ ] `file_inbox_items` promotes one or more validated `vault/inbox/` `relative_paths` into `assets/<asset_id>/<filename>` using the **Vault**'s atomic promotion rules (`ADR-0008`), supporting `title`, `notes_markdown`, `theme_ids` (existing **Theme** IDs only), `tag_names`, `lesson_id`, `group_id` or `create_group_title` (enforcing `ADR-0006` group ownership), and explicit `allow_unassigned`, pruning now-empty parent subfolders inside `vault/inbox/` while preserving `vault/inbox/` itself.
- [ ] `file_inbox_items` rejects empty classifications when `allow_unassigned` is false, rejects unknown **Theme**/**Lesson**/**Asset Group** IDs, rejects path traversal (`../`) or missing files, and rolls back relocated files cleanly on error.
- [ ] `trash_inbox_items` (explicitly annotated with MCP `destructiveHint: true`) moves one or more validated `vault/inbox/` files to macOS Trash via `TrashAdapter` and prunes now-empty parent subfolders, strictly rejecting any path outside `vault/inbox/`.
- [ ] End-to-end MCP JSON-RPC tests backed by a real `Vault`, `TempDir`, and `FakeTrashAdapter` verify single-item filing, batch filing with `create_group_title` and existing `group_id`, `allow_unassigned` filing, **Lesson** linking, empty-subfolder pruning, path-traversal rejection, and recoverable `trash_inbox_items` behavior.
