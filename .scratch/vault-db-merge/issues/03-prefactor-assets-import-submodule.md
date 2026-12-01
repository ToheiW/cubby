# 03: Prefactor Asset file import and legacy disk migration into an import submodule

**What to build:** Separate **Asset** file-ingestion and disk-migration mechanics from core **Asset** metadata queries before merging `db`'s **Asset** layer, keeping the **Asset** module cohesive and comfortably navigable. Extract `import_file_assets`, MIME/kind detection, verified-original `trash_original_files`, filename splitting, and idempotent v1→v2 legacy disk-path migration (`migrate_legacy_asset_paths`) along with their existing tests into a dedicated `import` child submodule under `vault`'s `assets` module, preserving every external behavior and `TrashAdapter` interaction unchanged.

**Blocked by:** 01: Flatten VaultError and move SQLite lifecycle, migrations, and NavSelection into Vault

**Status:** ready-for-agent

- [ ] `vault`'s `assets` module is structured as a directory module with a dedicated child `import` submodule owning `ImportFileAssetsInput`, `ImportAssetsResult`, MIME/kind detection, filename splitting, path normalization, `import_file_assets`, `trash_original_files`, and `migrate_legacy_asset_paths`.
- [ ] `ImportFileAssetsInput` and `ImportAssetsResult` remain re-exported from `vault` with unchanged `serde` and `specta::Type` annotations, and `split_filename` remains accessible to `bundle`.
- [ ] `migrate_legacy_asset_paths` uses `Vault`'s internal connection accessor and flattened `VaultError` cleanly with no `DbError` references.
- [ ] All existing file-import, copy-and-verify rollback, `move_originals`, verified-only `trash_original_files` (using `FakeTrashAdapter`), and idempotent v1→v2 legacy disk-migration tests live in the `import` submodule and pass unchanged.
- [ ] Full Rust test suite remains green.
