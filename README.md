# Cubby — Lesson Asset & Prep Vault

A local-first desktop workspace for organizing reusable **Lessons**, **Props**, **Assets**, **Asset Groups**, **Themes**, **Tags**, and an **Inbox** into print-ready weekly prep **Bundles**.

## Development

```bash
npm install
npm test
cargo test --manifest-path src-tauri/Cargo.toml
```

---

## MCP Server (`lesson-vault-mcp`) Setup

Cubby ships a standalone, headless Rust `stdio` Model Context Protocol (MCP) server binary (`lesson-vault-mcp`) backed directly by the Rust **Vault** engine. AI assistants can search your **Vault**, inspect **Inbox** files, save new **Lessons**/**Assets**/**Asset Groups**, and triage your **Inbox** whether Cubby is open or closed — and when Cubby is open side-by-side, external MCP writes automatically trigger a live GUI refresh.

### 1. Build & Install the Binary

On macOS, `npm run install:mac` (which runs `scripts/install-macos.sh`) builds and installs both `Cubby.app` and `lesson-vault-mcp` into `/Applications/Cubby.app`:

```bash
npm run install:mac
```

The installed MCP binary is placed at `/Applications/Cubby.app/Contents/MacOS/lesson-vault-mcp`.

To build just the MCP binary without reinstalling the app:

```bash
cargo build --manifest-path src-tauri/Cargo.toml --release --bin lesson-vault-mcp
```

Because `.cargo/config.toml` sets a shared `target-dir`, standalone `cargo build` places the binary at `/tmp/lesson-vault-cargo-target/release/lesson-vault-mcp` (unless `CARGO_TARGET_DIR` is overridden).

### 2. Vault Resolution Order

`lesson-vault-mcp` stays bound to a single **Vault** for the session and resolves the **Vault** path in this order:

1. `--vault <path>` CLI flag
2. `LESSON_VAULT_PATH` environment variable
3. Cubby's saved `last_vault_path` (`~/Library/Application Support/com.lessonvault.app/config.json` on macOS)

If you use a single **Vault** in Cubby, no path flag or environment variable is required.

### 3. Generate Ready-to-Paste Config (`--print-config`)

Run `--print-config` to print a ready-to-paste `mcpServers` JSON snippet with the exact binary path:

```bash
# Auto-discover Cubby's last-opened Vault
/Applications/Cubby.app/Contents/MacOS/lesson-vault-mcp --print-config

# Or pin to a specific Vault path
/Applications/Cubby.app/Contents/MacOS/lesson-vault-mcp --print-config --vault "/path/to/MyVault"
```

Example output:

```json
{
  "mcpServers": {
    "lesson-vault": {
      "command": "/absolute/path/to/lesson-vault-mcp",
      "args": []
    }
  }
}
```

You can also pin a **Vault** via `env` instead of `--vault`:

```json
{
  "mcpServers": {
    "lesson-vault": {
      "command": "/absolute/path/to/lesson-vault-mcp",
      "args": [],
      "env": {
        "LESSON_VAULT_PATH": "/path/to/MyVault"
      }
    }
  }
}
```

### 4. Client Configuration

Merge the `lesson-vault` entry under `"mcpServers"` in your MCP client's configuration file:

- **Gemini CLI**: `~/.gemini/settings.json` (or `.gemini/settings.json` per workspace)
- **Antigravity**: MCP Servers configuration JSON (e.g., `~/.gemini/antigravity/mcp_config.json` or via the MCP Servers config editor)
- **Claude Desktop** (macOS): `~/Library/Application Support/Claude/claude_desktop_config.json`

Restart or reload the client after saving the config.

### 5. Built-in Resource, Prompts & Safety Guarantees

- **Resource**: `vault://overview` (also exposed via the `get_vault_overview` tool) returns your **Vault** name, item counts, **Themes**, and **Tags**.
- **Built-in Prompts**:
  - `triage-inbox` — Guides the assistant to check existing **Themes**/**Tags**, inspect ambiguous filenames with `inspect_item`, auto-file high-confidence items (grouping multi-part sets into an **Asset Group**), leave ambiguous/unmatched items in the **Inbox** without inventing duplicate **Themes**, and ask before moving suspected junk to macOS Trash.
  - `save-to-vault` — Guides the assistant to inspect existing **Themes**/**Tags** first, choose the right save tool (local import, generated file **Asset**, text-only **Asset**, or **Lesson** with **Props**), and summarize what was saved.
- **Safety**: Local imports (`import_files_to_vault`, `add_to_inbox`) are strictly copy-only. Permanent top-level deletes (`delete_asset`, `delete_asset_group`, `delete_lesson`, `delete_theme`, `trash_original_files`) and multi-**Vault** switching (`switch_vault`, `create_vault`) are intentionally omitted from MCP; only recoverable macOS Trash for validated `vault/inbox/` items (`trash_inbox_items`, flagged `destructiveHint: true`) is exposed.
