# 05: MCP tools and Vault overview for Calendar Events and Todos

**What to build:** Expose **Calendar Events** and **Todos** through the standalone Rust stdio MCP server (`lesson-vault-mcp`, `ADR-0010`) so teachers can ask an AI assistant to turn school emails or flyers into **Calendar Events** and linked **Todos**, inspect upcoming dates, and check off or update non-prep tasks—with every mutation backed directly by the Rust **Vault** engine and live-synced into open **Cubby** windows.

**Blocked by:** 01: Calendar Vault foundation, IPC contract, and workspace shell

**Status:** ready-for-agent

- [ ] Dedicated MCP calendar submodule registers focused read/write tools: `list_calendar_events`, `create_calendar_event`, `update_calendar_event`, `delete_calendar_event` (supporting optional `deleteLinkedTodos`, defaulting to `false`), `list_calendar_todos`, `create_calendar_todo`, `update_calendar_todo`, `set_calendar_todo_completed`, and `delete_calendar_todo`.
- [ ] `list_calendar_events` supports optional `startDate`, `endDate`, and `query` filtering and includes linked **Todo** counts (`total` and `open`) per event; `list_calendar_todos` supports optional `includeCompleted`, `eventId`, `dueBefore`, `dueAfter`, `undatedOnly`, and `query` filtering.
- [ ] `get_vault_overview` includes a concise `calendar` summary reporting upcoming **Calendar Events** (next 30 days) and open / overdue / due-today **Todo** counts.
- [ ] All MCP tools enforce identical Rust **Vault** validation and invariants (explicit due dates, color palette validation, unlink-by-default deletion, clean structured errors for invalid dates/times/missing IDs).
- [ ] Rust MCP unit/integration tests cover every calendar tool, filter combination, validation error, linked-todo lifecycle, and `get_vault_overview` calendar summary against a real temporary **Vault**.
