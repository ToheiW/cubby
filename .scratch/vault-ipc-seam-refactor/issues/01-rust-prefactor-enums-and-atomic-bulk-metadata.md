# 01: Rust Prefactor — Unify `NavSelection` & `AssetKind` and Add Atomic Bulk Asset Metadata

**What to build:** Prepare the Rust database and **Vault** modules for a single typed `camelCase` wire contract by unifying duplicated navigation filter enums into one `NavSelection`, tightening stringly-typed **Asset** kinds into a typed `AssetKind` enum, implementing a single-transaction atomic `bulk_update_asset_metadata` operation that applies both **Tags** and **Themes** to selected **Assets** together, and adding `Deserialize` + defaulted input structs for all **Vault** mutations and queries so commands no longer unpack positional arguments.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Duplicated **Lesson** and **Asset** navigation filter enums are unified into a single `NavSelection` enum (`all`, `unassigned`, `theme` with `themeId`).
- [x] **Asset** kind values and **Asset** kind query filters use a typed `AssetKind` enum (`image`, `pdf`, `audio`, `text`, `other`) instead of raw strings.
- [x] `bulk_update_asset_metadata` applies both **Tag** additions (with case-insensitive upsert) and **Theme** additions across all requested **Assets** inside a single atomic SQLite transaction, rejecting empty payloads and rolling back completely if any **Asset** or **Theme** ID is invalid.
- [x] Structured input structs (`CreateThemeInput`, `UpdateThemeInput`, `ListLessonsInput`, `CreateLessonInput`, `CreateLessonFromAssetsInput`, `UpdateLessonInput`, `ListAssetsInput`, `CreateTextAssetInput`, `UpdateAssetInput`, `ImportFileAssetsInput`, `BulkUpdateAssetMetadataInput`) derive `Deserialize` with `camelCase` serialization rules and sensible `serde` defaults for optional fields.
- [x] All Rust database and **Vault** tests pass (including new tests for `bulk_update_asset_metadata` commit, deduplication, empty-payload validation, and rollback), and existing frontend typecheck and test suites stay green.

## Comments

- Resolved on integration branch `feat/vault-ipc-seam-refactor` (merge commit `8799053`; code review refinements in `ae3dc37`).
