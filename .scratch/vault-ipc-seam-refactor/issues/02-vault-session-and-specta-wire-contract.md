# 02: Shared Tauri-Free `VaultSession`, `tauri-specta` v2 Wire Contract & Outer Tauri Commands

**What to build:** Introduce a Tauri-free **`VaultSession`** module organized into domain submodules (`lifecycle`, `themes`, `lessons`, `tags`, `props`, `assets`, `bundle`) executing a single typed `VaultRequest` / `VaultReply` protocol, wire **`tauri-specta` v2** with `camelCase` TypeScript output (while keeping Rust fields `snake_case`), replace the 45-command Tauri IPC surface with `vault_execute` plus 3 disk-verified desktop-shell commands, export the checked-in TypeScript bindings module, and enforce contract sync permanently via a `cargo test` bindings-freshness check.

**Blocked by:** 01: Rust Prefactor — Unify `NavSelection` & `AssetKind` and Add Atomic Bulk Asset Metadata

**Status:** ready-for-agent

- [ ] A Tauri-free `VaultSession` module owns the active `Vault` mutex, `VaultConfigStore`, plain `config_dir` and `export_dir` paths, injectable `TrashAdapter`, and optional export-date override (zero Tauri imports and zero `Noop*` host traits).
- [ ] `VaultSession` is split into domain submodules (`lifecycle`, `themes`, `lessons`, `tags`, `props`, `assets`, `bundle`) per project code-organization standards and exposes `execute` (handling all 39 **Vault** `Session`, `Query`, and `Mutate` operations) and `resolve_asset_path` (verifying DB record, file-backed kind, and disk file existence).
- [ ] Dead `get_active_vault` and superseded `import_assets` are absent from the `VaultRequest` contract, and `BulkUpdateAssetMetadata` replaces the split bulk **Tag**/**Theme** commands.
- [ ] `tauri-specta` v2 + `specta-typescript` generates `camelCase` TypeScript wire types and typed command bindings from Rust structs/enums (exporting byte sizes, counts, and sort orders cleanly as TypeScript `number`, with optional inputs marked optional) into a checked-in bindings module.
- [ ] The outer Tauri command module exposes only `vault_execute` (applying `asset_protocol_scope` directory allowlisting on **Vault** activation replies and revealing exported **Bundle** ZIPs in Finder on `ExportBundleZip` replies) plus `is_command_key_pressed`, `open_asset_in_default_app`, and `reveal_asset_in_finder` (both opener commands calling `VaultSession::resolve_asset_path` before invoking the OS opener).
- [ ] Rust tests cover `VaultSession` lifecycle (`none` / `opened` / `missing` / corrupt `error`, **Vault** switching, no-active-**Vault** errors, `FakeTrashAdapter` injection), `resolve_asset_path` missing-file rejection, `camelCase` `VaultRequest` / `VaultReply` JSON round-trips, and a bindings-freshness test asserting byte-for-byte equality with the checked-in TypeScript bindings file.
- [ ] Full `cargo test`, frontend typecheck, and existing frontend tests pass with zero regressions.
