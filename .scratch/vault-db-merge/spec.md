# Merge `Database` and `Vault` into One Deep Rust Module — Specification

Status: ready-for-agent

## Problem Statement

Teachers rely on their **Vault** behaving as one self-contained local folder where metadata in SQLite and **Asset** files on disk are always in agreement—especially when files are edited or moved externally in Finder, when **Lessons** are opened or bundled, or when legacy **Vaults** are migrated. Today, the Rust backend splits that single concept across two separate modules (`Database` and `Vault`), creating a hypothetical one-adapter seam with real reliability and maintenance costs:

- **Fragile disk-hydration leaks**: `Database` constructs every **Asset** with `is_missing` hardcoded to false and stale SQLite `size_bytes`, forcing `Vault` to remember to run manual disk hydration across 21 separate call sites. Two write paths (`import_file_assets` and `delete_asset`) already skip hydration, and any future query or mutation risks returning unhydrated **Assets** whose missing-file state or live byte size is silently wrong.
- **Shallow pass-through boilerplate**: `Database` is a concrete SQLite struct used exclusively by `Vault`, yet it forces 32 of `Vault`'s 46 public methods to exist as thin forwarders (12 pure pass-throughs and 20 forwarders whose sole extra responsibility is calling disk hydration), plus a nested `VaultError::Db(DbError)` error wrapper that duplicates `"NotFound"` semantics and prefixes user-facing messages with redundant `"Database error: "` text.
- **Leaky escape hatches and public internals**: `Vault` exposes raw `db()` and `db_mut()` accessors, and `Database` exposes low-level persistence helpers (`insert_asset`, `update_asset_size`, `update_asset_relative_path`) that allow creating **Asset** database rows without touching disk—weakening the **Vault**'s core invariants.
- **Split, overlapping test suites**: 42 unit tests run against an in-memory `Database` (which cannot verify disk hydration or real WAL storage) alongside 38 `Vault` tests running against temporary folders, producing 18 substantially overlapping CRUD tests while scattering unique SQL, migration, and rollback checks across a separate layer.

## Solution

Collapse `Database` into one deep `Vault` module that directly owns the SQLite `Connection` alongside the **Vault** root folder, `TrashAdapter`, and verified-import tracking. Organize `Vault` into focused domain and task submodules—themes, lessons, tags, props, assets (split cleanly into core metadata/queries and file import/migration), bundle, migrations, config, and trash—so every operation has direct access to both SQLite and the **Vault** directory with zero forwarding boilerplate.

Fold **Asset** disk hydration (`is_missing` detection and live `size_bytes` refresh with lazy SQLite write-back) into the single internal row-hydration funnel so it becomes structurally impossible for any `Vault` read to return an unhydrated **Asset**. Flatten `DbError` directly into `VaultError` with distinct variants for missing **Vault** folders versus missing domain records, tighten `Vault`'s public API so raw SQLite access and low-level row writers cannot escape the module, align `delete_asset` with the rest of `Vault`'s delete methods, and consolidate all Rust domain tests onto real `TempDir`-backed **Vaults** (removing `open_in_memory()` completely) with zero changes to the frontend wire contract.

## User Stories

### Teacher Experience & Vault Invariants

1. As a teacher opening a **Vault**, I want every **Asset** surfaced anywhere in the app—in the **Assets** grid, inside a **Lesson**, as a **Lesson** cover thumbnail, in the **Asset** Inspector, or in a weekly **Bundle**—to always reflect its true on-disk presence (`is_missing`) and current file size, so that externally moved or edited files in Finder are never misreported.
2. As a teacher whose **Asset** file was edited externally in Finder, I want reading that **Asset** through my **Vault** to refresh its live byte size and lazily update the stored size in SQLite, so that **Bundle** size estimates and **Asset** details stay self-healing and accurate.
3. As a teacher opening a legacy v1 **Vault**, I want SQLite schema migrations and legacy file-path relocations (`assets/<lesson_id>/<filename>` to `assets/<asset_id>/<filename>`) to continue running idempotently on open without losing **Themes**, **Lessons**, **Tags**, **Props**, or **Assets**, so that existing **Vaults** upgrade seamlessly.
4. As a teacher whose previously opened **Vault** folder was moved or deleted, I want startup to still recognize the missing **Vault** folder cleanly and route me to the missing-**Vault** recovery state, so that my onboarding experience is unaffected by internal error flattening.
5. As a teacher opening a corrupted `vault.db` file, I want startup to report a clear SQLite error without redundant nested prefixes, so that failure diagnostics stay concise and readable.
6. As a teacher deleting an **Asset**, **Lesson**, **Theme**, or **Prop**, I want deletion semantics (including moving file **Assets** to the OS Trash, pruning orphaned **Tags**, falling back **Lesson** cover thumbnails, and preserving **Assets** when a **Lesson** or **Theme** is deleted) to behave identically to before, so that no classroom data is ever lost or orphaned.

### Deep Unified `Vault` Module Structure

7. As a developer working on the Rust backend, I want the separate `db` module and concrete `Database` struct deleted completely, so that **Vault** metadata and filesystem behavior live in one deep module matching the domain glossary.
8. As a developer maintaining `Vault`, I want `Vault` to directly own its SQLite `Connection` alongside its root folder path, `TrashAdapter`, and verified-original import tracking, so that all 32 shallow forwarding methods disappear permanently.
9. As a developer navigating the backend codebase, I want `Vault` split into focused domain and task submodules—themes, lessons, tags, props, assets, bundle, migrations (with embedded SQL files), config, and trash—so that `Vault`'s root module stays small and focused on struct state, lifecycle (`create`, `open`, `info`), error types, and re-exports.
10. As a developer maintaining **Asset** logic without wading through a multi-thousand-line file, I want the merged `assets` submodule split into a core metadata/query/hydration/linking/deletion module and a dedicated file-ingestion module (`import_file_assets`, MIME/kind detection, verified-original trashing, and legacy v1 disk migration), so that every Rust source file stays cohesive and navigable.
11. As a developer consuming domain types in `VaultSession` and protocol definitions, I want all domain and input/output DTOs (`Theme`, `LessonSummary`, `LessonDetail`, `Asset`, `AssetKind`, `Tag`, `PropItem`, `NavSelection`, `VaultInfo`, and all create/update/list/import/bundle inputs and results) re-exported cleanly from the root `vault` module, so that downstream modules import from one canonical place.
12. As a developer maintaining the TypeScript IPC boundary, I want all `serde` attributes and `tauri-specta` v2 type names preserved identically after moving domain types into `vault`, so that generated TypeScript bindings have zero diff and zero frontend changes are required.

### Single Hydration Funnel & Error Flattening

13. As a developer adding new **Lesson** or **Asset** queries, I want `Vault`'s internal `hydrate_asset_row` helper to be the single place where **Assets** are constructed from SQLite rows and hydrated against disk (`is_missing` and live `size_bytes` with lazy SQLite write-back), so that it is structurally impossible to forget disk hydration on any read path.
14. As a developer removing redundant boilerplate, I want all 21 manual `hydrate_asset` and `hydrate_lesson_assets` call sites deleted across `Vault` methods, so that hydration locality lives in one place.
15. As a developer keeping **Lesson** reads fast and consistent, I want `get_lesson` to reuse the already-hydrated **Asset** entry from the **Lesson**'s **Assets** list when populating `summary.cover_asset`, avoiding redundant filesystem `stat` calls for the cover file.
16. As a developer handling errors across `Vault` and `VaultSession`, I want `DbError` deleted and its `Sqlite`, `Validation`, and `NotFound(String)` variants flattened directly onto `VaultError`, so that callers never unwrap nested `VaultError::Db(...)` errors.
17. As a developer distinguishing startup failures from missing domain items, I want the missing-**Vault**-folder variant renamed from `VaultError::NotFound(PathBuf)` to `VaultError::VaultNotFound(PathBuf)` while `VaultError::NotFound(String)` represents missing **Themes**, **Lessons**, **Assets**, **Props**, or **Tags**, so that `VaultSession` lifecycle and snapshot handlers match unambiguous variants.
18. As a developer reading error messages in tests and logs, I want flattened `VaultError` variants to drop the redundant `"Database error: "` wrapper prefix while keeping `"SQLite error: ..."`, `"Validation error: ..."`, and `"Not found: ..."` messages clear and compatible with existing frontend error assertions.

### Encapsulation & API Hygiene

19. As a developer protecting **Vault** invariants, I want `Vault::db()` and `Vault::db_mut()` removed from the public API, so that external callers cannot execute raw SQL or bypass disk hydration.
20. As a developer ensuring every file **Asset** on disk stays paired with its SQLite row, I want low-level persistence helpers (`insert_asset`, `CreateAssetInput`, `update_asset_size`, `update_asset_relative_path`, `get_theme`, `list_props`, `list_lesson_assets`, `stats`) kept private or module-internal inside `vault`, so that callers can only create **Assets** via `import_file_assets` or `create_text_asset`.
21. As a developer keeping test instrumentation out of production APIs, I want raw SQLite connection access (`conn` / `conn_mut`) and schema diagnostic helpers (`migration_version`, `journal_mode`, `foreign_keys_enabled`) gated behind `#[cfg(test)]` inside `vault`, so that production code never reaches into SQLite internals directly.
22. As a developer keeping module boundaries tight, I want domain and migration submodules inside `vault` declared as private modules (with public DTOs re-exported from `vault`, and `estimate_bundle_size_for_lessons` exposed crate-internally), leaving only `config` and `trash` public for `VaultConfigStore` and `TrashAdapter`.
23. As a developer keeping `Vault`'s delete API consistent, I want `Vault::delete_asset` to return `Result<(), VaultError>` like `delete_theme`, `delete_lesson`, `delete_prop`, and `VaultSession::delete_asset`, eliminating the ambiguity of returning an **Asset** struct whose file was just trashed.
24. As a developer keeping UI-projection concerns separated from core **Vault** persistence, I want `get_vault_snapshot` to remain in `VaultSession`'s snapshot submodule—updating only its `vault` imports and `VaultError::NotFound` matches—so that `Vault` stays focused on core domain operations.

### Unified Test Suite & Documentation Hygiene

25. As a developer trusting Rust tests to catch real filesystem and SQLite bugs, I want `open_in_memory()` deleted completely so that every Rust domain test runs against a real `TempDir`-backed `Vault` with WAL mode, foreign keys, and live disk hydration.
26. As a developer preserving 100% of schema and edge-case coverage during consolidation, I want all 24 unique SQL, schema, migration, foreign-key, `CHECK`-constraint, `serde` round-trip, `LIKE` wildcard-escaping, multi-filter, orphan-**Tag**-pruning, and trigger-based atomic-rollback tests migrated into their matching `vault` submodules.
27. As a developer eliminating test duplication without losing negative-path checks, I want unique `Validation`, `NotFound`, and edge-case assertions from the 18 overlapping `db` tests folded into the surviving `vault` tests, and the purely redundant happy-path CRUD duplicates removed.
28. As a developer making migrated tests exercise authentic behavior, I want migrated tests that need file **Assets** to create real files via `import_file_assets` (or use `create_text_asset` when file bytes are irrelevant), reserving `#[cfg(test)]` raw connection access and internal `insert_asset` strictly for schema, migration, constraint, and SQLite-trigger rollback tests.
29. As a developer onboarding future contributors and agents, I want the repository's agent guidelines updated to reflect the removal of the `db` module (referencing `tauri_cmd`, `session`, and `vault` as the Rust backend modules), while keeping the domain glossary unchanged since it already models **Vault** as one unified concept.

## Implementation Decisions

### Module Topology & Removal of `db`

- **Delete `db` module and `Database` struct**: Remove the top-level `db` module from the library crate and fold all SQLite connection setup, PRAGMA configuration (`foreign_keys = ON`, `journal_mode = WAL`), schema migrations, and query/mutation methods directly into the `vault` module.
- **`Vault` struct ownership**: `Vault` directly owns `root: PathBuf`, `conn: rusqlite::Connection`, `trash: Arc<dyn TrashAdapter>`, and `verified_import_originals: Mutex<HashSet<PathBuf>>`. `Vault::create` and `Vault::open` open the SQLite connection on `vault.db`, apply connection PRAGMAs, run migrations, and (on `open`) run idempotent legacy **Asset** disk-path migration.
- **Submodule layout inside `vault`**:
  - Root `vault` module: `Vault` struct, `VAULT_DB_FILENAME`, `VAULT_ASSETS_DIRNAME`, `VaultError`, `VaultInfo`, `NavSelection`, `Vault::create`, `Vault::open`, `Vault::with_trash_adapter`, `Vault::root`, `Vault::asset_dir`, `Vault::info`, private connection/stats helpers, `#[cfg(test)]` diagnostic/connection helpers, and public re-exports of all domain DTOs plus crate-internal re-export of `estimate_bundle_size_for_lessons`.
  - Private domain/infrastructure submodules: `migrations` (with embedded v1 and v2 SQL scripts), `themes`, `lessons`, `tags`, `props`, `assets` (split into core `assets` module + child `import` module), and `bundle`.
  - Public external-seam submodules: `config` (`VaultConfigStore`) and `trash` (`TrashAdapter`, `SystemTrashAdapter`, `FakeTrashAdapter`, `TrashError`).

### `assets` Submodule Split

- **Core `assets` module**: Owns `Asset`, `AssetKind` (with `FromStr<Err = VaultError>`, `ToSql`, `FromSql`, `Display`, `as_str`, `is_visual`), `ListAssetsInput`, `CreateTextAssetInput`, `UpdateAssetInput`, `BulkUpdateAssetMetadataInput`, internal `CreateAssetInput`, single-funnel `hydrate_asset_row`, and `impl Vault` methods for `get_asset`, `create_text_asset`, `update_asset`, `set_asset_themes`, `list_assets`, `list_scoped_asset_tags`, `list_asset_lessons`, `link_assets_to_lesson`, `unlink_asset_from_lesson`, `bulk_update_asset_metadata`, `delete_asset`, and `resolve_asset_path`, plus internal helpers (`insert_asset`, `list_lesson_assets`, `list_asset_theme_ids`, `list_asset_lesson_ids`, `update_asset_size`, `update_asset_relative_path`).
- **Child `import` module**: Owns `ImportFileAssetsInput`, `ImportAssetsResult`, MIME/kind detection, filename splitting (`pub(crate)` for `bundle`), path normalization, cross-directory file move helper, and `impl Vault` methods for `import_file_assets`, `trash_original_files`, and `migrate_legacy_asset_paths`.

### Error Model (`VaultError`)

- **Flatten `DbError` into `VaultError`**: Delete `DbError` entirely. Replace `VaultError::Db(#[from] DbError)` with three direct variants:
  - `Sqlite(#[from] rusqlite::Error)` — displays `"SQLite error: {0}"`
  - `Validation(String)` — displays `"Validation error: {0}"`
  - `NotFound(String)` — displays `"Not found: {0}"`
- **Disambiguate missing **Vault** folder**: Rename `VaultError::NotFound(PathBuf)` to `VaultError::VaultNotFound(PathBuf)` (`"Vault folder does not exist: {0}"`), consistent with `InvalidVault(PathBuf)` and `NoActiveVault`.
- **Caller updates**:
  - `VaultSession` lifecycle maps `VaultError::VaultNotFound(_)` to `StartupVaultState::Missing`.
  - `VaultSession` snapshot matches `VaultError::NotFound(_)` (replacing `VaultError::Db(DbError::NotFound(_))`) when silently clearing stale active **Lesson**, inspected **Asset**, or queued **Bundle** IDs.
  - `AssetKind::from_str` returns `VaultError::Validation(...)`.
  - `migrations::run_migrations` and `verify_foreign_keys` return `Result<(), VaultError>`.

### Single `Asset` Disk-Hydration Funnel

- **Centralized hydration inside `Vault::hydrate_asset_row`**: Every SQLite read path that materializes an `Asset` (`get_asset`, `list_assets`, `list_lesson_assets`, and cover resolution) goes through `Vault::hydrate_asset_row`. After loading `theme_ids`, `tags`, and `lesson_ids`, it inspects disk for non-text **Assets** with a `relative_path`:
  - If the file exists on disk as a regular file, `is_missing` is `false`; if live file length differs from the stored `size_bytes`, `asset.size_bytes` is updated in memory and lazily persisted via `UPDATE assets SET size_bytes = ?1 WHERE id = ?2` (ignoring write-back errors so reads remain resilient).
  - Otherwise `is_missing` is `true`.
  - For `AssetKind::Text` or `relative_path == None`, `is_missing` is always `false`.
- **Eliminate manual hydration calls**: Remove `hydrate_asset` and `hydrate_lesson_assets` and all 21 manual call sites across `Vault` methods.
- **Avoid double-statting cover **Assets****: In `get_lesson`, populate `summary.cover_asset` by cloning the matching entry from the already-hydrated `detail.assets` vector when present, falling back to `get_asset` only if absent.
- **`delete_asset` contract**: Change `Vault::delete_asset(&mut self, asset_id: &str)` to return `Result<(), VaultError>`. Fetch the **Asset** record before trashing its file on disk and cleaning up its empty folder, then delete the SQLite row and prune orphan **Tags** inside a transaction.

### Encapsulation & `VaultSession` Boundary

- **Hide SQLite internals**: Remove `pub fn db()` and `pub fn db_mut()`. Gate `conn(&self) -> &Connection`, `conn_mut(&mut self) -> &mut Connection`, `migration_version`, `journal_mode`, and `foreign_keys_enabled` with `#[cfg(test)]` and `pub(super)`/`pub(crate)` visibility as needed inside `vault`.
- **Keep persistence helpers internal**: `insert_asset`, `CreateAssetInput`, `update_asset_size`, `update_asset_relative_path`, `get_theme`, `list_props`, `list_lesson_assets`, and `stats` are non-public inside `vault`.
- **Preserve `VaultSession` snapshot boundary**: Keep `get_vault_snapshot` inside `VaultSession`'s snapshot submodule without moving UI-projection types (`VaultSnapshot`, `VaultSnapshotInput`) onto `Vault`. Update all `VaultSession` submodules to import domain DTOs from `crate::vault` instead of `crate::db`.
- **Preserve wire contract**: All `serde` and `specta::Type` annotations on moved domain DTOs remain untouched, producing zero diff in generated TypeScript bindings.

### Documentation Updates

- Update the repository's agent rules document (`AGENTS.md`) under Rust backend modules to remove the `db` directory reference and list `tauri_cmd`, `session`, and `vault`.
- Leave the domain glossary untouched (`Database` was never a glossary term, and **Vault** already describes the unified folder of metadata and **Assets**).
- Do not create a new ADR (this internal module consolidation does not meet the ADR bar and follows directly from ADR-0002 and ADR-0004).

## Testing Decisions

### What Makes a Good Test Here

- Tests should assert **external `Vault` behavior**—persisted metadata across **Vault** reopen, live disk hydration (`is_missing`, external file size changes), Trash side effects via `FakeTrashAdapter`, transaction atomicity, and typed `VaultError` variants—rather than internal SQLite wrapper mechanics.
- Tests should run against real `TempDir`-backed **Vaults** with real SQLite WAL files (`local-substitutable` per ADR-0004), never an in-memory SQLite shortcut that bypasses disk hydration or folder layout.
- Tests should construct file **Assets** through `Vault::import_file_assets` (with real temporary files) or text **Assets** through `Vault::create_text_asset`, reserving `#[cfg(test)]` `conn()` and internal `insert_asset` strictly for low-level schema, migration, constraint, and SQLite-trigger rollback invariants that cannot be induced via public methods.

### Testing Seams

1. **Primary domain seam — `Vault` (with real `TempDir` + SQLite + `FakeTrashAdapter`)**:
   - Single Rust domain test surface replacing the split `Database` + `Vault` tests.
   - Tests live alongside their respective `vault` submodules (`vault` root for lifecycle/PRAGMAs/v1→v2 SQL migrations/`CHECK` constraints/DTO serde round-trips, plus `themes`, `lessons`, `tags`, `props`, `assets`, `assets::import`, and `bundle`).
   - Preserves 100% of the 24 unique SQL/schema/migration/wildcard/filtering/orphan-pruning/rollback tests formerly in `db`, folds all unique `Validation`/`NotFound`/edge-case assertions from the 18 overlapping `db` tests into surviving `vault` tests, and deletes purely duplicate happy-path CRUD tests.
2. **Existing upper seams (regression verification only — no new seams)**:
   - **`VaultSession` Rust tests**: Verify `VaultError::VaultNotFound` → `StartupVaultState::Missing`, corrupt `vault.db` → `StartupVaultState::Error` (updating the message assertion from `"Database error"` to `"SQLite error"`), `GetVaultSnapshot` handling of `VaultError::NotFound`, and full `VaultRequest` dispatch.
   - **`tauri-specta` bindings-freshness test**: Confirms generated TypeScript bindings remain byte-for-byte up to date with zero wire-contract drift.
   - **Frontend `VaultStore` and `App` suites via `vault_test_bridge`**: Confirms end-to-end compatibility and error-message assertions (`/not found/i`, `/theme not found/i`) pass unchanged against the merged `Vault`.

### Prior Art

- Existing `Vault` integration-style unit tests in the `vault` root, `assets`, and `bundle` submodules (creating a `TempDir`, calling `Vault::create` / `Vault::open`, injecting `FakeTrashAdapter`, mutating files on disk, and reopening the **Vault** to verify durability).
- Existing `VaultSession` tests and the Rust-backed `vault_test_bridge` frontend suites established by ADR-0004.

## Out of Scope

- Changing any SQLite schema tables, columns, indexes, or adding a v3 migration.
- Changing any TypeScript code, Svelte components, `VaultStore`, `VaultRequest`/`VaultReply` protocol enums, or generated `tauri-specta` bindings.
- Moving `get_vault_snapshot`, `VaultSnapshot`, or `VaultSnapshotInput` out of `VaultSession` onto `Vault`.
- Introducing a trait abstraction or secondary storage adapter for SQLite, or refactoring `TrashAdapter` / `VaultConfigStore`.
- Implementing Candidates 05 or 06 from the architecture review.

## Further Notes

- **Zero wire-contract impact**: Because `tauri-specta` emits bare Rust type names independent of Rust module paths, relocating the 17 wire DTOs from `crate::db` to `crate::vault` does not alter any JSON payload or generated TypeScript type.
- **ADR & Glossary alignment**: This refactor directly reinforces ADR-0002 (self-contained **Vault** folder), ADR-0003 (asset-scoped files + SQLite notes), and ADR-0004 (no in-memory fake storage seams). No new ADR or glossary update is warranted.
- **Error-string compatibility**: Frontend tests only match case-insensitive `/not found/i` and `/theme not found/i`, both of which remain satisfied by `VaultError::NotFound(String)`. Only the single Rust `VaultSession` corrupt-DB test checks `"Database error"` and will be updated to `"SQLite error"`.
