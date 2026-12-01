# 01: Rust `GetVaultSnapshot` Query, Single-Pass Reconciliation & Specta Bindings

**What to build:** Add an additive `GetVaultSnapshot` read-model query across the Rust `VaultSession` and `tauri-specta` wire contract so the frontend can reconcile every **Vault** view—exact `VaultInfo` counts, normalized active **Theme**/**Tag** filters, **Themes**, **Tags**, scoped **Asset** **Tags**, filtered **Lessons** and **Assets**, active **Lesson**, hydrated inspected **Asset** (+ linked **Lessons**), and surviving user-ordered **Bundle** items + WeChat size estimate—in a single SQLite lock and a single IPC round-trip (ADR-0005).

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] `VaultQuery` and `VaultQueryReply` gain an additive `GetVaultSnapshot` variant accepting `VaultSnapshotInput` (optional fields defaulted via `serde` and marked optional for `specta`) and returning `VaultSnapshot`, serialized as `camelCase` JSON while preserving all 8 existing narrow `VaultQuery` variants intact.
- [x] A dedicated `snapshot` submodule inside `VaultSession` executes `GetVaultSnapshot` under a single active `Vault` lock in deterministic order:
  - Loads exact `VaultInfo` counts (`themeCount`, `lessonCount`, `assetCount`), `themes`, and `tags` first.
  - Normalizes stale filter inputs against fresh **Themes** and **Tags**: falls back a missing `navSelection` **Theme** to `all`, clears a missing `activeTagId` to `null`, strips missing IDs from `assetFilterTagIds` (deduplicating while preserving order), and returns `effectiveNavSelection`, `effectiveActiveTagId`, and `effectiveAssetFilterTagIds` on `VaultSnapshot`.
  - Queries `scopedAssetTags`, `lessons`, and `assets` using the effective normalized filters and search query.
  - Resolves `activeLessonId` via `get_lesson`, returning `null` cleanly on `NotFound` while propagating unexpected DB/IO errors.
  - Resolves `inspectedAssetId` via hydrated `get_asset` (independent of active grid filters) plus `list_asset_lessons`, returning `inspectedAsset = null` and empty `inspectedAssetLessons` cleanly on `NotFound`.
  - Deduplicates `bundleLessonIds` in input order, silently skips deleted **Lesson** IDs, returns surviving `bundleItems` (`LessonSummary`) in original user order, and computes their matching `bundleEstimate` (`BundleSizeEstimate`, or an empty estimate when none survive) in the same pass.
- [x] `tauri-specta` TypeScript bindings are regenerated and frontend type re-exports expose `VaultSnapshotInput` and `VaultSnapshot` as needed, with the Rust bindings-freshness test passing.
- [x] Rust `VaultSession` tests verify single-pass stale **Theme** and **Tag** filter normalization, graceful `None` for missing `activeLessonId` and `inspectedAssetId`, silent dropping of deleted `bundleLessonIds` with preserved user ordering and accurate `BundleSizeEstimate`, hydrated filtered-out `inspectedAsset` + `inspectedAssetLessons`, exact `VaultInfo` counts, and `camelCase` JSON round-trips.
- [x] A real-Rust stdio bridge test exercises `vault.query({ op: 'getVaultSnapshot', ... })` end-to-end across the `VaultClient` seam.
- [x] Full `cargo test`, frontend typecheck, and existing frontend tests pass with zero regressions.

## Comments

- Resolved on integration branch `feat/vault-store-unified-sync` (merge commit `34feff5`; code review refinements in `d7d3848`).
