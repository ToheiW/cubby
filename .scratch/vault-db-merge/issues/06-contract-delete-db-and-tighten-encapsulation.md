# 06: Contract — delete Database and db, tighten Vault encapsulation, switch VaultSession imports, and verify end-to-end

**What to build:** Finish the expand–contract sequence by removing the obsolete `Database` struct and `db` module completely so `Vault` directly owns its SQLite `Connection` behind a tight, well-encapsulated public interface. Remove `open_in_memory()` and raw `pub fn db()` / `db_mut()` escape hatches, restrict `conn`/`conn_mut` and schema diagnostics to `#[cfg(test)]`, keep domain and migration submodules private under `vault` (leaving only `config` and `trash` public), update all `VaultSession` imports to `vault`, update `AGENTS.md`, and verify the entire backend and frontend test suites end-to-end.

**Blocked by:** 05: Merge Assets onto Vault with a single disk-hydration funnel and delete_asset alignment

**Status:** ready-for-agent

- [ ] `Vault` directly owns `conn: rusqlite::Connection` alongside `root`, `trash`, and `verified_import_originals`; `Database` and `open_in_memory()` are deleted completely.
- [ ] The top-level `db` module is deleted completely and removed from the crate root, with zero references to `crate::db`, `Database`, or `DbError` remaining anywhere in the codebase.
- [ ] `Vault::db()` and `Vault::db_mut()` are deleted; `conn`, `conn_mut`, `migration_version`, `journal_mode`, and `foreign_keys_enabled` are gated with `#[cfg(test)]` inside `vault`, and `stats` remains private to `vault`.
- [ ] Inside `vault`, `migrations`, `themes`, `lessons`, `tags`, `props`, `assets`, and `bundle` are private modules (with all public domain DTOs re-exported from `vault` and `estimate_bundle_size_for_lessons` exposed as `pub(crate)`), while only `config` and `trash` remain `pub mod`.
- [ ] All `VaultSession` submodules (including `protocol` and `snapshot`) import domain DTOs exclusively from `vault`, keeping `get_vault_snapshot` inside `VaultSession`'s snapshot submodule.
- [ ] `AGENTS.md` is updated to replace `db` with `session` alongside `tauri_cmd` and `vault` under Rust backend modules; `GLOSSARY.md` remains untouched and no new ADR is created.
- [ ] Full Rust test suite (`cargo test`), `tauri-specta` bindings-freshness check (zero diff in generated TypeScript bindings), and full frontend test suite (`VaultStore` and `App` via `vault_test_bridge`) all pass cleanly.
