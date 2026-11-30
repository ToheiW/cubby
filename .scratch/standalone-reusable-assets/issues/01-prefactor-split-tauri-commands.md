# 01: Prefactor — Split Tauri command layer into domain submodules

**What to build:** Reorganize the monolithic Tauri command module into domain-focused submodules (`themes`, `lessons`, `tags`, `props`, `assets`, `bundle`) mirroring the database module structure, keeping the root command module focused on shared application state, **Vault** lifecycle commands, and submodule exports. Zero user-facing behavior changes; every existing command name, payload shape, and test remains intact so subsequent vertical slices can add commands cleanly without growing a single file.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Tauri commands are split into domain-focused submodules (`themes`, `lessons`, `tags`, `props`, `assets`, `bundle`), with the root command module retaining only shared state, startup/**Vault** lifecycle commands, and submodule exports.
- [x] All existing Tauri command names, parameter names, and return payloads remain identical for the frontend.
- [x] Existing Rust unit/integration tests and frontend typecheck/test suites pass with zero regressions.

## Comments

- Resolved on integration branch `feat/standalone-reusable-assets` (merge commit `3c91491`).
