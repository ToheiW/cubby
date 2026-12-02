# 04: Collapse VaultSession pass-throughs, trim session tests, and update AGENTS.md

**What to build:** Collapse `VaultSession` from a set of shallow domain pass-through submodules into a focused 3-file wire-dispatch and lifecycle seam, audit and trim duplicate domain tests in `VaultSession` down to session-owned behavior without losing coverage, and update the repository's `AGENTS.md` Rust module guidance to match.

**Blocked by:** 03: Prune unused VaultQuery variants and migrate frontend tests

**Status:** ready-for-agent

- [ ] The 8 shallow `VaultSession` submodules (`themes`, `lessons`, `tags`, `props`, `assets`, `asset_groups`, `bundle`, `snapshot`) are deleted, leaving `VaultSession` with only its core dispatch module, lifecycle module, and wire protocol module.
- [ ] `VaultSession` dispatches all 6 `VaultQuery` variants and all `VaultMutation` variants directly to `Vault` via `with_vault` (with the small **Bundle** export helper applying `export_date_override` and `export_dir` in the core session module).
- [ ] Every existing domain test in `VaultSession` is audited against `Vault` domain unit tests before removal so zero unique domain edge-case coverage is lost (relocating any unique edge-case assertion into `Vault` tests if found).
- [ ] `VaultSession` unit tests cover session-owned responsibilities concisely: startup (`None`, `Opened`, `Missing`, `Error`), create/open/switch active **Vault**, `NoActiveVault` guard, `export_date_override` / `export_dir` **Bundle** export, `resolve_asset_path`, and representative `execute()` wire round-trips across session, all 6 queries, and mutations.
- [ ] The `Rust backend modules` section of `AGENTS.md` removes `src-tauri/src/session/` from the domain-split list while preserving `src-tauri/src/tauri_cmd/` and `src-tauri/src/vault/`.
- [ ] Full Rust and frontend checks (`cargo test`, `pnpm check`, `pnpm test`) pass green.
