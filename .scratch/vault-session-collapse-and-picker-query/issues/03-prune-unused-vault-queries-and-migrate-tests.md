# 03: Prune unused VaultQuery variants and migrate frontend tests

**What to build:** Shrink the `VaultQuery` IPC contract from 13 variants down to the 6 production-driven queries (`GetVaultSnapshot`, `GetAssetPickerItems`, `ListLessons`, `ListAssetGroups`, `ListAssetLessons`, `ListAssetGroupLessons`) by removing all 8 zero-production-caller variants, regenerating the TypeScript bindings, and migrating frontend test assertions off the removed queries onto `GetVaultSnapshot` or `GetAssetPickerItems`.

**Blocked by:** 02: Unify LinkExistingAssetModal picker and reuse AssetFilterBar

**Status:** ready-for-agent

- [ ] The 8 zero-production-caller variants (`ListThemes`, `ListTags`, `GetLesson`, `GetAssetGroup`, `EstimateBundleSize`, `ListAssets`, `ListAssetLibraryItems`, `ListScopedAssetTags`) are removed from `VaultQuery`, `VaultQueryReply`, and `VaultSession` query dispatch.
- [ ] All underlying methods on `Vault` remain intact for internal composition and Rust unit tests.
- [ ] `tauri-specta` TypeScript bindings are regenerated and contain only the 6 production `VaultQuery` variants.
- [ ] All frontend tests and test harness helpers (including `App`, **Asset Groups**, `VaultStore`, `VaultBridge`, and port contract tests) are migrated off the removed query variants to assert persisted state through `GetVaultSnapshot`, `GetAssetPickerItems`, or the remaining 4 queries, without weakening any test assertions.
- [ ] Full Rust and frontend checks (`cargo test`, `pnpm check`, `pnpm test`) pass green.
