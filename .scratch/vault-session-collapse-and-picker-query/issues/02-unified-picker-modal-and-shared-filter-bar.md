# 02: Unify LinkExistingAssetModal picker and reuse AssetFilterBar

**What to build:** Replace the picker modal's dual-query reactive loop and duplicated filter markup with a single `GetAssetPickerItems` query and the shared `AssetFilterBar`, so teachers linking materials to a **Lesson** get the **Groups** kind filter and instant single-round-trip stale-**Tag** pruning, while teachers adding standalone **Assets** to an **Asset Group** see only standalone **Assets** and standalone **Tags** with no **Groups** filter pill.

**Blocked by:** 01: Transactional Vault snapshot and GetAssetPickerItems query

**Status:** ready-for-agent

- [ ] `VaultStore` replaces `listAssetsForPicker`, `listAssetLibraryItemsForPicker`, and `listScopedAssetTagsForPicker` with a single `queryAssetPicker` method backed by `GetAssetPickerItems` (returning empty `{ scopedTags, effectiveTagIds, items }` when no **Vault** is active).
- [ ] `AssetFilterBar` accepts optional props (`showGroupsFilter`, `showUnusedToggle`, `hasExtraActiveFilters`, `embedded`) with defaults that preserve existing main-canvas behavior unchanged.
- [ ] `LinkExistingAssetModal` replaces its two query props, two reactive `$effect` loops, and two request counters with one `onQueryPicker` callback, an `includeGroups` prop (default `true`), and one request counter, synchronizing server-pruned `effectiveTagIds` back into modal state without triggering a redundant second IPC round-trip.
- [ ] `LinkExistingAssetModal` embeds `AssetFilterBar` with `showGroupsFilter={includeGroups}`, `showUnusedToggle={false}`, `hasExtraActiveFilters` reflecting active search text, and `embedded={true}`, so clicking **Clear filters** resets search, kind, and **Tag** filters together.
- [ ] **Lesson** linking passes `includeGroups={true}` (exposing the **Groups** kind pill and returning **Assets** + **Asset Groups**), while **Asset Group** member adding passes `includeGroups={false}` (hiding the **Groups** kind pill and excluding **Asset Groups** from both results and scoped **Tag** pills).
- [ ] Frontend integration tests over the real Rust bridge verify both picker workflows, single-query stale-**Tag** pruning on **Theme** scope switch, **Groups** pill visibility/filtering, and **Clear filters** behavior, and the full test suite passes green.
