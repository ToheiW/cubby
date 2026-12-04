# 02: `lesson-vault-mcp` headless binary, Vault discovery & overview

**What to build:** Deliver the standalone headless Rust `stdio` MCP server binary (`lesson-vault-mcp`) backed directly by the Rust **Vault** engine (`ADR-0010`), capable of resolving the user's **Vault** automatically or via override, printing ready-to-paste client configuration JSON via `--print-config`, completing the MCP JSON-RPC 2.0 handshake over `stdio`, and serving the **Vault** overview resource (`vault://overview`) and tool (`get_vault_overview`) with zero desktop GUI overhead.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] A standalone headless Rust binary target (`lesson-vault-mcp`) builds cleanly against the library crate without initializing Tauri, AppKit, or WebView, emitting strictly newline-delimited JSON-RPC messages on `stdout` and all diagnostics/errors on `stderr`.
- [ ] CLI supports `--vault <path>`, `--print-config`, `--help`, and `--version`.
- [ ] `--print-config` outputs ready-to-paste `mcpServers` JSON referencing the resolved executable path (including `--vault` when supplied) and exits cleanly with status 0.
- [ ] **Vault** resolution follows strict precedence: `--vault <path>` → `LESSON_VAULT_PATH` environment variable → Cubby's saved `last_vault_path` in the macOS application config directory (`com.lessonvault.app` `config.json`), failing with a clear `stderr` error if the resolved path is missing or invalid (`vault.db` absent).
- [ ] The MCP server stays bound to that single **Vault** for the session and exposes no `switch_vault` or `create_vault` tools.
- [ ] The MCP JSON-RPC `stdio` server handles `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/read`, `prompts/list`, and `prompts/get`, returning structured `isError: true` tool results for domain/validation failures rather than dropping the connection.
- [ ] `resources/read` for `vault://overview` and `tools/call` for `get_vault_overview` (`readOnlyHint: true`) both return the **Vault** name, item counts (**Themes**, **Lessons**, **Assets**, **Inbox**), all **Themes** (`id`, `name`, `icon`, `color`), and all **Tags** (`id`, `name`).
- [ ] Automated tests cover the MCP JSON-RPC seam over in-memory `Read`/`Write` streams backed by a real `Vault` in `TempDir`, plus subprocess smoke tests exercising `--print-config`, `--vault`, `LESSON_VAULT_PATH`, `config.json` fallback, invalid-path errors, and a live `stdio` handshake and overview call.
