# 06: Migrate `App` UI Integration Test Suite to Real Rust Bridge & Fix `DeleteLessonDialog` ADR-0003 Copy

**What to build:** Repair the stale pre-ADR-0003 **Delete Lesson** confirmation dialog copy so teachers are accurately told deleting a **Lesson** keeps all linked **Assets** intact in the **Vault** (removing the false warning about macOS Trash), and migrate all full-app UI integration tests off `InMemoryVaultAdapter` onto the real Rust **`vault_test_bridge`**, `MockDesktopShellAdapter`, and `withVaultFaults` so every UI workflow is verified end-to-end against real Rust behavior.

**Blocked by:** 04: Cut Over `VaultStore` & `App` to `VaultClient` + `DesktopShellAdapter` (with Temporary Test Shim)

**Status:** resolved

- [x] The **Delete Lesson** confirmation dialog accurately informs teachers that deleting a **Lesson** removes only the **Lesson** from the **Vault** while leaving all linked **Assets** intact (no macOS Trash warning for **Lesson** deletion per ADR-0003).
- [x] Zero references to `InMemoryVaultAdapter` or legacy `VaultAdapter` remain in the full-app UI test suite; every test mounts `App` against real Rust `VaultSession` via `StdioVaultClient` + `TempDir` + `FakeTrashAdapter` and mocks only `DesktopShellAdapter` (plus `PdfRenderer` where canvas preview is exercised).
- [x] Pre-ADR-0003 drifted UI assertions are repaired: **Lesson** deletion tests verify the updated dialog copy, assert zero paths recorded in `FakeTrashAdapter`, and confirm linked **Assets** remain intact; duplicate-filename import tests assert asset-scoped storage preserving original filenames.
- [x] Copy vs. Move (`⌘`) import flows, post-import Trash toast actions, **Asset** Inspector live edits, unlinking vs. permanent **Asset** deletion, atomic bulk **Tag**/**Theme** updates, and **Bundle** drawer workflows all pass against real Rust persistence and `FakeTrashAdapter`.
- [x] Simulated save/import/export failure UI tests use the tiny non-fake `withVaultFaults` interceptor rather than fake backend state.
- [x] The entire `App` UI test suite, `svelte-check`, and `cargo test` pass cleanly.

## Comments

- Resolved on integration branch `feat/vault-ipc-seam-refactor` (merge commit `9a0af7c`; code review refinements in `ae3dc37`).
