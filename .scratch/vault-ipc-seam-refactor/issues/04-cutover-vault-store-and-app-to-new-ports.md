# 04: Cut Over `VaultStore` & `App` to `VaultClient` + `DesktopShellAdapter` (with Temporary Test Shim)

**What to build:** Rewire `VaultStore` and `App` to cross the new **`VaultClient`** (`session`, `query`, `mutate`) and stateless **`DesktopShellAdapter`** seams—removing hidden `activeVaultRoot` adapter state, switching bulk **Asset** metadata edits to the single atomic `BulkUpdateAssetMetadata` mutation, dropping obsolete `importAssets` calls, and re-exporting `tauri-specta` generated domain types from the frontend types module—while keeping a tiny temporary compatibility shim strictly so the two unmigrated test suites stay green during parallel migration.

**Blocked by:** 03: `vault_test_bridge` Stdio Binary, Frontend Ports (`VaultClient` & `DesktopShellAdapter`) & Real-Rust Test Harness

**Status:** ready-for-agent

- [ ] Frontend domain types (`VaultInfo`, `StartupVaultState`, `NavSelection`, `Theme`, `Tag`, `PropItem`, `AssetKind`, `Asset`, `LessonSummary`, `LessonDetail`, `ImportAssetsResult`, `BundleSizeEstimate`, `BundleExportResult`, and wire input types) are re-exported directly from the `tauri-specta` generated bindings module, with TypeScript retaining only UI-only types.
- [ ] `VaultStore` consumes `VaultClient` (`session`, `query`, `mutate`) and stateless `DesktopShellAdapter`, passing `activeVault.path` explicitly to `resolveAssetUrl`, calling single atomic `BulkUpdateAssetMetadata` for bulk **Tag**/**Theme** updates, and using `ImportFileAssets` for all file imports.
- [ ] `App` and `createVaultStore` accept optional `{ vault, shell }` dependencies defaulting cleanly to `TauriVaultClient` and `TauriDesktopShellAdapter` in production, so production Tauri desktop runs execute 100% through `tauri-specta` v2 generated bindings with zero `Raw*` DTO mappers.
- [ ] A minimal temporary compatibility shim bridges legacy `VaultAdapter` test construction into `{ vault, shell }` exclusively until Tickets 05 and 06 finish migrating both test suites (clearly marked for removal in Ticket 07).
- [ ] `cargo test`, `svelte-check`, and the entire existing Vitest suite pass with zero regressions.
