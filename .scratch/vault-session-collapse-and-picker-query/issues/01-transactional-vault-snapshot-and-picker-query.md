# 01: Transactional Vault snapshot and GetAssetPickerItems query

**What to build:** Move `VaultSnapshot` assembly into `Vault` under a single SQLite read transaction (sealing the internal **Bundle** size estimation helper inside `Vault`), and add the new transactional `GetAssetPickerItems` query to `Vault`, `VaultSession`, and the generated TypeScript bindings so the frontend can fetch scoped **Tags**, pruned `effectiveTagIds`, and filtered **Assets** / **Asset Groups** in one round-trip while all existing `VaultQuery` variants remain intact.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] `Vault` exposes `get_vault_snapshot` and `get_asset_picker_items` from a dedicated `snapshot` submodule, executing all reads for each call under a single SQLite read transaction (`BEGIN DEFERRED`) without nested connection-lock acquisitions.
- [ ] The internal **Bundle** size helper for pre-loaded **Lessons** is sealed back to `vault`-internal visibility.
- [ ] `GetAssetPickerItems` accepts `{ filter, tagIds, kind, searchQuery, includeGroups }` (defaulting `includeGroups` to `true`) and returns `{ scopedTags, effectiveTagIds, items }`:
  - When `includeGroups` is `true`, `scopedTags` and `items` include both standalone **Assets** and **Asset Groups** matching the scope and filters.
  - When `includeGroups` is `false`, **Asset Groups** are excluded from both `scopedTags` and `items` (and requesting the **Groups** kind filter returns an empty `items` list alongside standalone `scopedTags` and `effectiveTagIds`).
  - `effectiveTagIds` preserves order, deduplicates, and prunes any requested **Tag** IDs not present in `scopedTags`.
- [ ] `VaultQuery::GetAssetPickerItems` and `VaultQueryReply::GetAssetPickerItems` are wired through `VaultSession`, and the `tauri-specta` TypeScript bindings are regenerated without removing any existing `VaultQuery` variants yet.
- [ ] Existing `VaultSnapshot` unit tests are relocated into `Vault`'s snapshot submodule, and new unit tests verify `GetAssetPickerItems` for `include_groups: true/false`, stale-**Tag** pruning, kind filtering, and search filtering.
- [ ] Full Rust and frontend checks (`cargo test`, `pnpm check`, `pnpm test`) pass green.
