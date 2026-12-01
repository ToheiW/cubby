# 05: Migrate `VaultStore` Test Suite to Real Rust Bridge & Repair Pre-ADR-0003 Assertions

**What to build:** Migrate every test in the `VaultStore` integration test suite off `InMemoryVaultAdapter` onto the real Rust **`vault_test_bridge`** (`StdioVaultClient`), `MockDesktopShellAdapter`, and `withVaultFaults`, repairing drifted pre-ADR-0003 assertions so all store tests verify real SQLite persistence, real disk hydration, real sparse-file **Bundle** estimation/export, and true ADR-0003 **Asset** retention invariants.

**Blocked by:** 04: Cut Over `VaultStore` & `App` to `VaultClient` + `DesktopShellAdapter` (with Temporary Test Shim)

**Status:** resolved

- [x] Zero references to `InMemoryVaultAdapter` or legacy `VaultAdapter` remain in the `VaultStore` test suite; every test runs against real Rust `VaultSession` via `StdioVaultClient` + `TempDir` + `FakeTrashAdapter` and mocks only `DesktopShellAdapter`.
- [x] Startup tests (`none`, `opened`, `missing`, corrupt `error`) and **Vault** switching tests run against real temporary folders, real `VaultConfigStore` persistence, and real `Vault` reopening, verifying stateless `resolveAssetUrl` updates cleanly across **Vault** switches.
- [x] Pre-ADR-0003 drifted assertions are repaired: duplicate-filename imports assert preserved original filenames inside asset-scoped folders (no legacy `(2)` collision renaming), and **Lesson** deletion asserts linked **Assets** stay intact in the **Vault** with zero paths recorded in `FakeTrashAdapter`.
- [x] The 210 MB WeChat **Bundle** test uses zero-block sparse source files (`CreateSparseFile`) and real disk deletion (`isMissing`) to assert green / amber / red tiers, missing-**Asset** warnings, and real `.zip` file creation on disk.
- [x] Simulated disk-error tests use the tiny non-fake `withVaultFaults` interceptor without altering real Rust persistence state, and atomic bulk **Tag**/**Theme** updates are verified against real SQLite.
- [x] The entire `VaultStore` test suite, `svelte-check`, and `cargo test` pass cleanly and swiftly.

## Comments

- Resolved on integration branch `feat/vault-ipc-seam-refactor` (merge commit `073a1af`; code review refinements in `ae3dc37`).
