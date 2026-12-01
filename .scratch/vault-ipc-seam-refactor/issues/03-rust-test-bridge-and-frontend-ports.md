# 03: `vault_test_bridge` Stdio Binary, Frontend Ports (`VaultClient` & `DesktopShellAdapter`) & Real-Rust Test Harness

**What to build:** Build the `local-substitutable` **`vault_test_bridge`** Rust NDJSON stdio binary backed directly by `VaultSession::execute`, automate its incremental Cargo build in Vitest `globalSetup`, implement the split frontend ports (**`VaultClient`** with 3 entry points and stateless **`DesktopShellAdapter`** with 8 OS-only operations) for both production Tauri and Vitest, and deliver a declarative real-Rust test harness (`createTestVault` / `renderApp` + 12-line `withVaultFaults` interceptor) ready to replace the in-memory fake across all frontend tests.

**Blocked by:** 02: Shared Tauri-Free `VaultSession`, `tauri-specta` v2 Wire Contract & Outer Tauri Commands

**Status:** resolved

- [x] A dedicated `vault_test_bridge` Rust binary reads NDJSON requests over `stdin` and writes ID-correlated JSON responses over `stdout`, forwarding `vault` messages directly into `VaultSession::execute` (zero duplicated per-operation match arms) and supporting harness-only `harness` controls (`ResetSession` with optional pinned export date allocating fresh `TempDir` + `VaultSession` + `FakeTrashAdapter`, `TrashedPaths`, `CreateSparseFile` via `File::set_len`, `SetLastVaultPath`, and `WriteCorruptVault`).
- [x] Dev-profile Cargo settings optimize ZIP compression crates (`flate2`, `miniz_oxide`, `crc32fast`) so real 210 MB sparse-file **Bundle** exports complete rapidly in debug builds, and Vitest `globalSetup` runs an incremental `cargo build` for `vault_test_bridge` once per test run.
- [x] Frontend **`VaultClient`** defines 3 entry points (`session`, `query`, `mutate`) with return types inferred directly from the `tauri-specta` generated unions, backed by `TauriVaultClient` (unwrapping `tauri-specta` result envelopes cleanly into `Error` rejections) and `StdioVaultClient` (reusing one persistent `vault_test_bridge` process per Vitest worker with `< 1 ms` session resets and concurrent request-ID correlation).
- [x] Frontend **`DesktopShellAdapter`** defines 8 flat stateless OS-only methods (`pickFolder`, `pickFiles`, `onFileDrop`, `isCommandKeyPressed`, `convertFileSrc`, `resolveAssetUrl(vaultRoot, relativePath)`, `openAssetInDefaultApp`, `revealAssetInFinder`) with `TauriDesktopShellAdapter` for production and `MockDesktopShellAdapter` (pure OS side-effect mock, zero domain state) for tests.
- [x] A tiny non-fake `withVaultFaults` interceptor wraps `VaultClient.mutate` for targeted disk-error simulation, and declarative real-Rust helpers (`createTestVault` / `renderApp`) seed **Themes**, **Lessons**, **Tags**, **Props**, and **Assets** through real `VaultClient` calls into `TempDir` (never creating an in-memory **Vault** fake per ADR-0004).
- [x] An end-to-end Vitest smoke test verifies `StdioVaultClient` + `vault_test_bridge` on concurrent `Promise.all` queries, sparse-file 210 MB **Bundle** size estimation and real `.zip` export, `FakeTrashAdapter` path reporting, and `withVaultFaults` error injection; all existing tests and typechecks remain green.

## Comments

- Resolved on integration branch `feat/vault-ipc-seam-refactor` (merge commit `e5bd137`; code review refinements in `ae3dc37`).
