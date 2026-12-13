# 02: Add SQLite sync schema (v9), HLC clock, domain write triggers, and deterministic UUIDv5 Timetable Week rows

**What to build:** Establish the additive SQLite sync foundation (`migration 9`) and Hybrid Logical Clock (HLC) engine inside `cubby-core` (`ADR-0015`) so every **Vault** mutation—whether from MacBook **Cubby**, desktop `lesson-vault-mcp` while **Cubby** is closed, or **Cubby iOS**—is atomically recorded into an HLC op-log without echoing remote writes, and so offline **Timetable Week** materialization uses deterministic UUIDv5 row IDs that never duplicate rows across devices (`ADR-0009`).

**Blocked by:** 01

**Status:** resolved

- [x] Additive **Vault** SQLite migration `9` runs cleanly on both fresh and pre-existing v8 **Vaults** and adds:
  - `assets.content_sha256` column with lazy SHA-256 backfill for existing file-backed **Assets**.
  - `sync_meta` (`device_id`, shared `vault_id`, `last_hlc`).
  - `sync_peers` (`peer_device_id`, `peer_name`, `last_pulled_seq`, `last_pushed_seq`, `last_synced_at`, `paired_at`) storing **Paired Devices**.
  - `sync_control` singleton table with `suppress_triggers` flag so remote-apply transactions never echo pulled writes back into `sync_outbox`.
  - `sync_row_clock` (`table_name`, `pk_json`, `hlc`, `deleted`) tracking per-row HLC timestamps and tombstones.
  - `sync_outbox` (`seq`, `table_name`, `pk_json`, `op`, `row_json`, `hlc`).
  - `sync_inbox_manifest` (`relative_path`, `sha256`, `size_bytes`, `mtime_ms`, `deleted`, `hlc`) for bidirectional **Inbox** reconciliation (`ADR-0008`).
- [x] Dedicated `cubby-core` sync submodule implements lexicographically sortable HLC timestamps formatted as `<wall_ms_16hex>-<counter_4hex>-<device_id>`, supporting strictly monotonic local ticks and remote HLC absorption.
- [x] SQLite `AFTER INSERT`, `AFTER UPDATE`, and `AFTER DELETE` triggers across all 22 domain tables (all 27 actual v8 domain tables in `sqlite_master` — 81 triggers total) atomically populate `sync_outbox` and `sync_row_clock` whenever `sync_control.suppress_triggers = 0`, capturing desktop UI writes, standalone `lesson-vault-mcp` writes (even while MacBook **Cubby** is closed), and iOS writes uniformly.
- [x] Lazy **Timetable Week** materialization generates deterministic UUIDv5 IDs for template-derived `timetable_week_rows` derived from `(week_start_date, source_template_row_id)` while preserving `ADR-0009` snapshot isolation (untouched future **Timetable Weeks** inherit **Schedule Template** updates; already-edited weeks preserve their snapshots).
- [x] Rust unit and integration tests verify migration `9` on fresh and pre-existing **Vaults**, `assets.content_sha256` lazy backfill, HLC monotonicity and lexicographic ordering, trigger capture across all 27 domain tables (including raw SQLite / `lesson-vault-mcp` writes and FK cascades), `suppress_triggers = 1` echo suppression, deterministic UUIDv5 `timetable_week_rows` generation, and `ADR-0009` snapshot isolation.
