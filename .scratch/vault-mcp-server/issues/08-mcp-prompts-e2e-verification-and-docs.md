# 08: Built-in MCP Prompts, end-to-end triage/coexistence verification & setup docs

**What to build:** Tie the full `lesson-vault-mcp` experience together with built-in MCP Prompts (`triage-inbox` and `save-to-vault`) encoding the teacher's exact taxonomy and autonomy rules, verify the complete MCP tool surface, annotations, full multi-tool triage workflow, and live side-by-side **Cubby** watcher coexistence end-to-end, and document one-time MCP client setup.

**Blocked by:** 03 (Unified Vault search, entity detail lookup & Inbox listing over MCP), 04 (On-demand file content inspection (`inspect_item`) over MCP), 05 (Saving Assets, generated file creation, Asset Groups & taxonomy tools over MCP), 06 (Lesson & Prop creation and editing over MCP), 07 (Autonomous Inbox triage & recoverable Inbox trash over MCP)

**Status:** ready-for-agent

- [ ] `prompts/list` and `prompts/get` expose `triage-inbox` and `save-to-vault` prompts referencing the exact implemented MCP tools and resources.
- [ ] The `triage-inbox` prompt instructs the model to read `vault://overview` / `get_vault_overview` first, list **Inbox** items, inspect ambiguous filenames with `inspect_item` before guessing, auto-file high-confidence items (grouping obvious multi-part sets into an **Asset Group**), leave ambiguous or unmatched-topic items in the **Inbox** without inventing duplicate **Themes**, and ask the user before calling `trash_inbox_items` on suspected junk.
- [ ] The `save-to-vault` prompt guides the model to inspect existing **Themes** and **Tags** first, choose the right save tool (local import vs generated file **Asset** vs text-only **Asset** vs **Lesson** with **Props**), and summarize what was saved.
- [ ] An automated MCP tool-surface safety audit test asserts every registered tool's MCP annotations (`readOnlyHint`, `destructiveHint`) and confirms that `delete_asset`, `delete_asset_group`, `delete_lesson`, `delete_theme`, `trash_original_files`, `switch_vault`, and `create_vault` are all absent.
- [ ] An end-to-end multi-tool integration test exercises a realistic **Inbox** triage session (`get_vault_overview` → `list_inbox` → `inspect_item` → `file_inbox_items` with `create_group_title` + leaving an ambiguous item untouched + `trash_inbox_items`) and verifies that MCP writes on a **Vault** actively watched by `VaultDbWatcher` advance `PRAGMA data_version` and trigger live GUI refresh notification.
- [ ] Project documentation includes concise setup instructions for wiring `lesson-vault-mcp` into MCP clients (Gemini CLI, Antigravity, Claude Desktop) using `--print-config`, `--vault`, and `LESSON_VAULT_PATH`.
