# 02: Migrate Themes, Props, and Tags onto Vault with consolidated TempDir tests

**What to build:** Move **Theme**, **Prop**, and **Tag** persistence and business rules directly onto `Vault` so managing curriculum **Themes**, stateless **Props**, and freeform **Tags** no longer routes through shallow `Database` forwarders. Implement **Theme**, **Prop**, and **Tag** operations directly on `Vault` submodules using `Vault`'s SQLite connection (including shared **Tag** normalization, case-insensitive upsert, and orphan pruning across both **Lessons** and **Assets**), remove their pass-through methods from `Vault` root and their source from `db`, and consolidate all unique and error-path tests onto real `TempDir`-backed **Vaults**.

**Blocked by:** 01: Flatten VaultError and move SQLite lifecycle, migrations, and NavSelection into Vault

**Status:** ready-for-agent

- [ ] `Theme`, `CreateThemeInput`, `UpdateThemeInput`, `PropItem`, and `Tag` are defined in private `themes`, `props`, and `tags` submodules under `vault` and re-exported from `vault`.
- [ ] All **Theme**, **Prop**, and **Tag** methods (`list_themes`, `create_theme`, `update_theme`, `reorder_themes`, `delete_theme`, `add_prop`, `update_prop`, `reorder_props`, `delete_prop`, `list_tags`, `attach_tag_to_lesson`, `detach_tag_from_lesson`, `attach_tag_to_asset`, `detach_tag_from_asset`) execute SQL directly on `Vault` with no forwarding boilerplate in `Vault` root.
- [ ] Internal helpers (`get_theme`, `list_props`, `normalize_tag_name`, `upsert_tag_in_tx`, `prune_orphan_tags`, `list_lesson_tags`, `list_asset_tags`) are non-public (`pub(super)` / `pub(crate)` as needed during migration) rather than public `Vault` APIs.
- [ ] All unique **Theme**, **Prop**, and **Tag** invariants (partial icon/color preservation on update, accurate non-Cartesian `lesson_count` + `asset_count`, moving **Assets**/**Lessons** to Unassigned on **Theme** deletion, blank-input `Validation` and missing-ID `NotFound` errors, foreign-**Lesson** **Prop** IDs ignored during reorder, shared **Tag** orphan pruning across **Lessons** and **Assets**, and **Unassigned** + **Tag** filtering) are covered by consolidated tests running against real `TempDir`-backed **Vaults**, with redundant happy-path duplicates removed.
- [ ] Migrated **Theme**, **Prop**, and **Tag** code is deleted from `db`, and all Rust tests pass.
