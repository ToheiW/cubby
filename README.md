# Cubby — Lesson Asset & Prep Vault

A local-first desktop workspace for organizing reusable **Lessons**, **Props**, **Assets**, **Asset Groups**, **Themes**, **Tags**, and an **Inbox** into print-ready weekly prep **Bundles**.

## Development

```bash
npm install
npm test
cargo test --workspace
```

---

## macOS Installation (`Cubby`, `Cubby Print`, and `lesson-vault-mcp`)

`scripts/install-macos.sh` builds and installs:

- **Cubby** (`/Applications/Cubby.app`)
- **MCP server** (`/Applications/Cubby.app/Contents/MacOS/lesson-vault-mcp` + symlink `~/.local/bin/lesson-vault-mcp`)
- **Cubby Print** standalone GPUI batch printer (`/Applications/Cubby Print.app` + symlink `~/.local/bin/cubby-print`, supporting Spotlight/Dock launch, Finder **Open With** / Dock-icon drag-and-drop, and CLI file paths)

```bash
# Full install (Cubby + lesson-vault-mcp + Cubby Print)
npm run install:mac

# Selective installs
npm run install:cubby   # Cubby.app + lesson-vault-mcp only
npm run install:print   # Cubby Print.app + ~/.local/bin/cubby-print only
npm run install:mcp     # Refresh lesson-vault-mcp inside an existing Cubby.app

# Pass --no-launch to skip opening the app after install
bash scripts/install-macos.sh --no-launch
```

---

## MCP Server (`lesson-vault-mcp`) Setup

Cubby ships a standalone, headless Rust `stdio` Model Context Protocol (MCP) server binary (`lesson-vault-mcp`) backed directly by the Rust **Vault** engine and `cubby-print`. AI assistants can search your **Vault**, inspect **Inbox** files, save new **Lessons**/**Assets**/**Asset Groups**, triage your **Inbox**, inspect or plan **Timetable Weeks** (including weekly **Prop** checklists), and safely check printer status or batch-print **Timetable** days and local files whether Cubby is open or closed — and when Cubby is open side-by-side, external MCP writes automatically trigger a live GUI refresh.

### 1. Build & Install the Binary

Run `npm run install:mac` (or `npm run install:mcp` after Cubby is installed) to install `/Applications/Cubby.app/Contents/MacOS/lesson-vault-mcp` and symlink it to `~/.local/bin/lesson-vault-mcp`.

To build just the MCP binary without installing:

```bash
cargo build --release -p lesson-vault --bin lesson-vault-mcp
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

### 5. Built-in Resources, Timetable Tools, Prompts & Safety Guarantees

- **Resources**:
  - `vault://overview` (also exposed via `get_vault_overview`) — Returns your **Vault** name, item counts, **Themes**, **Tags**, and a lightweight **Timetable** summary (`currentWeekStartDate`, `plannedWeekCount`, `hasScheduleTemplate`).
  - `vault://schedule-template` (also exposed via `get_schedule_template`) — Returns your read-only global **Schedule Template** (default active weekdays, shared daily time rows, per-weekday **Slot** labels, and soft `noPlanNeeded` planning hints).
- **Timetable Tools** (all annotated `destructiveHint: false`):
  - `get_schedule_template` (`readOnlyHint: true`) — Returns the read-only global **Schedule Template** (mirrors `vault://schedule-template`).
  - `list_timetable_weeks` (`readOnlyHint: true`) — Lists materialized **Timetable Weeks** newest-first with scheduled/**Unscheduled Tray** counts, Days Off, week notes, optional `from_date`/`to_date` filters, optional `item_kind` + `item_id` lookup across **Slots** and **Unscheduled Trays**, and `limit` pagination.
  - `get_timetable_week` (`readOnlyHint: true`) — Returns a **Timetable Week** grid (defaults to the current week; normalizes any `YYYY-MM-DD` date to Monday; projects untouched weeks read-only from the live **Schedule Template** without writing to `vault.db`). Pass `include_prep_summary: true` to include weekly **Prop** checklists (`propsByLesson` and `deduplicatedProps`), `missingAssets` warnings, `excludedInactiveItemCount` (excluding Days Off and hidden rows), and `bundleEstimate`.
  - `schedule_timetable_items` — Atomically executes an ordered batch of `add`, `move`, and `remove` operations across **Slots** and the **Unscheduled Tray** in a single SQLite transaction. Never deletes underlying **Lessons**, **Assets**, or **Asset Groups**, and returns structured `warnings` for `noPlanNeeded` **Slots**, Days Off, hidden rows, or same-**Slot**/same-tray duplicates.
  - `update_timetable_slot` — Atomically patches one or more **Slots** in a **Timetable Week** (`freeform_note`, `label_override`, `time_override`, `no_plan_needed_override`, or `clear_no_plan_needed_override`), returning soft `warnings` for Day Off or hidden-row targets.
  - `manage_timetable_week` — Manages week-scoped overrides and workflows (`set_note`, `set_day_off`, `toggle_extra_day`, `upsert_row`, `hide_row`, `restore_row`, `reorder_rows`, `apply_schedule_template`, and `copy_week` with optional `source_week_date` defaulting to the previous week) without modifying the global **Schedule Template**.
- **Printing Tools** (plan-then-confirm flow):
  - `printer_status` (`readOnlyHint: true`) — Returns live unauthenticated IPP telemetry (printer state, alerts, input tray levels, toner/consumable levels, queued job count, and warning vs blocking status).
  - `list_print_profiles` (`readOnlyHint: true`) — Lists all **Vault** **Print Profiles**.
  - `plan_timetable_day_print` (`readOnlyHint: true`) — Resolves a **Timetable** day's deduplicated scheduled **Assets** with **Print Profiles**, prepares Office files, estimates total sheets, checks live IPP preflight, and mints a short-lived `plan_token`.
  - `plan_file_print_batch` (`readOnlyHint: true`) — Plans a print batch for arbitrary absolute local file paths and/or **Vault** **Asset** IDs, minting a short-lived `plan_token`.
  - `submit_print_batch` (`openWorldHint: true`) — Consumes a valid `plan_token`, enforces copy/sheet safety caps and IPP preflight gating (overrideable with `force: true`), submits sequentially, and returns a fresh `retry_plan_token` for unsent items if CUPS halts mid-batch.
- **Built-in Prompts**:
  - `triage-inbox` — Guides the assistant to check existing **Themes**/**Tags**, inspect ambiguous filenames with `inspect_item`, auto-file high-confidence items (grouping multi-part sets into an **Asset Group**), leave ambiguous/unmatched items in the **Inbox** without inventing duplicate **Themes**, and ask before moving suspected junk to macOS Trash.
  - `save-to-vault` — Guides the assistant to inspect existing **Themes**/**Tags** first, choose the right save tool (local import, generated file **Asset**, text-only **Asset**, or **Lesson** with **Props**), and summarize what was saved.
  - `plan-week` — Accepts optional `week_date` and `goal` arguments; guides the assistant to read `vault://overview`, `vault://schedule-template`, `get_timetable_week`, and recent weeks via `list_timetable_weeks`, respect Days Off, hidden rows, and `noPlanNeeded` soft hints, search existing **Lessons**, **Assets**, and **Asset Groups** before creating new ones, batch-schedule into **Slots** and the **Unscheduled Tray**, and finish with `get_timetable_week(include_prep_summary: true)` to report the weekly **Prop** checklist and any missing-file warnings.
- **Safety**: Local imports (`import_files_to_vault`, `add_to_inbox`) are strictly copy-only. Permanent top-level deletes (`delete_asset`, `delete_asset_group`, `delete_lesson`, `delete_theme`, `trash_original_files`), multi-**Vault** switching (`switch_vault`, `create_vault`), global **Schedule Template** editing (`save_schedule_template`), and **Bundle** disk exports (`export_timetable_week_bundle_to_dir` / `export_bundle`) are intentionally omitted from MCP; only recoverable macOS Trash for validated `vault/inbox/` items (`trash_inbox_items`, flagged `destructiveHint: true`) is exposed.
