# 07: Contract — Delete Legacy `VaultAdapter`, `InMemoryVaultAdapter`, `Raw*` Mappers & Migration Shim

**What to build:** Complete the expand–contract cycle by deleting every obsolete frontend and backend artifact now that production and all 66 frontend tests run cleanly on `VaultClient`, `DesktopShellAdapter`, `tauri-specta` v2, and `vault_test_bridge`, then verify the entire Rust and TypeScript test/typecheck matrix passes with zero in-memory **Vault** fakes left in the codebase.

**Blocked by:** 05: Migrate `VaultStore` Test Suite to Real Rust Bridge & Repair Pre-ADR-0003 Assertions, 06: Migrate `App` UI Integration Test Suite to Real Rust Bridge & Fix `DeleteLessonDialog` ADR-0003 Copy

**Status:** ready-for-agent

- [ ] The legacy `VaultAdapter` interface, legacy `tauriVaultAdapter` (all 11 `Raw*` interfaces and 9 `map*` functions), the 1,741-line `InMemoryVaultAdapter`, and the temporary Ticket 04 migration shim on `App` / `createVaultStore` are deleted completely.
- [ ] Any remaining obsolete backend operations (`get_active_vault`, `import_assets`, split `bulk_add_asset_tags` / `bulk_add_asset_themes`) and dead unused helpers are removed cleanly from Rust modules.
- [ ] Zero in-memory fake adapters for **Vault** or domain logic exist anywhere in the codebase (enforcing ADR-0004).
- [ ] Full `cargo test` (including `tauri-specta` bindings freshness check), `svelte-check`, frontend production build, and full `npm test` pass cleanly from a fresh run with zero warnings or regressions.
