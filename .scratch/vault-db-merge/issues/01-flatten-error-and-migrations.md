# 01: Flatten VaultError and move SQLite lifecycle, migrations, and NavSelection into Vault

**What to build:** Establish the unified `Vault` error and schema foundation so teachers see clean, non-redundant error messages on startup and missing-**Vault** recovery while every subsequent domain migration can build directly on `Vault` without touching `DbError`. Delete `DbError` by flattening `Sqlite`, `Validation`, and `NotFound(String)` onto `VaultError` (renaming the missing-**Vault**-folder variant to `VaultError::VaultNotFound`), update `VaultSession` lifecycle and snapshot error handling accordingly, move `NavSelection` and SQLite schema migrations into `vault`, add temporary internal connection accessors on `Vault` and top-level DTO re-exports from `vault` to support incremental expand–contract migration, and move the core schema, PRAGMA, v1→v2 migration, `CHECK`-constraint, and DTO serialization tests onto real `TempDir`-backed **Vaults**.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] `DbError` is deleted and `VaultError` directly defines `Sqlite(#[from] rusqlite::Error)`, `Validation(String)`, `NotFound(String)`, and `VaultNotFound(PathBuf)` (replacing `VaultError::Db` and `VaultError::NotFound(PathBuf)`).
- [ ] `VaultError` display messages drop the redundant `"Database error: "` prefix while preserving `"SQLite error: ..."`, `"Validation error: ..."`, `"Not found: ..."`, and `"Vault folder does not exist: ..."`.
- [ ] `VaultSession` startup maps `VaultError::VaultNotFound(_)` to `StartupVaultState::Missing`, corrupt `vault.db` startup assertions verify `"SQLite error"`, and `VaultSession` snapshot handling matches `VaultError::NotFound(_)` for stale active **Lesson**, inspected **Asset**, and queued **Bundle** IDs.
- [ ] `NavSelection` and SQLite migrations (v1 initial schema and v2 reusable **Assets** schema with `foreign_key_check` verification) live inside `vault`, returning `VaultError`.
- [ ] `Vault` exposes module-internal connection accessors (`conn` / `conn_mut`) and re-exports all domain DTOs from `vault` so subsequent domain tickets can migrate incrementally while keeping CI green.
- [ ] Core lifecycle, WAL + foreign-key PRAGMA, idempotent reopen, v1→v2 SQL migration, stateless **Prop** schema, v2 `CHECK` constraint, `NavSelection` serde, and input-DTO serde tests run against real `TempDir`-backed **Vaults** and pass.
- [ ] Existing Rust tests, `tauri-specta` bindings-freshness test (zero diff), and frontend tests remain green.
