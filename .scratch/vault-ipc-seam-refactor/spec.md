# Narrow & Verify the Vault IPC Seam (Specta Contract & Real Rust Test Bridge) — Specification

Status: resolved

## Problem Statement

Across the desktop shell seam between the Svelte frontend and the Rust backend, Lesson Asset & Prep Vault currently pays a steep maintenance and correctness tax on every feature change. A single 49-method frontend **Vault** adapter conflates 41 **Vault** domain operations with 8 OS-only desktop-shell capabilities (native folder/file dialogs, webview drag-and-drop, macOS Command-key state, asset URL conversion, and opening or revealing an **Asset** in Finder or its default app). Because Rust serializes `snake_case` outputs and unpacks positional command arguments, the production Tauri adapter hand-maintains 11 duplicate `Raw*` interfaces, 9 manual mapping functions, and 45 stringly-typed IPC calls with zero automated test coverage—so any field rename or command mismatch breaks production silently at runtime.

At the same time, all frontend store and UI tests run against a 1,741-line in-memory TypeScript fake that re-implements SQLite persistence, **Vault** disk rules, MIME detection, sorting, and **Bundle** estimation. That fake has already drifted to pre-ADR-0003 behavior, creating false-green tests and leaking stale user-facing bugs: tests still assert legacy `(2)` filename collision renaming instead of asset-scoped disk paths, tests still assert **Lesson** deletion moves files to macOS Trash, and the **Delete Lesson** confirmation dialog still warns teachers that deleting a **Lesson** moves **Asset** files to macOS Trash—directly contradicting ADR-0003. In addition, bulk **Tag** and **Theme** updates on selected **Assets** currently fire two separate non-atomic IPC calls, and dead or superseded commands remain wired across both tiers.

## Solution

Split the conflated seam into two cleanly separated, single-responsibility seams: a narrow 3-entry-point **`VaultClient`** (`session`, `query`, `mutate`) strictly for **Vault** domain operations, and a flat 8-method stateless **`DesktopShellAdapter`** strictly for OS-only desktop capabilities. Adopt **`tauri-specta` v2** with `#[serde(rename_all = "camelCase")]` as the single source of truth across the wire so Rust keeps idiomatic `snake_case` fields internally while generating typed `camelCase` TypeScript types and typed command bindings—verified automatically for freshness in `cargo test`—eliminating all hand-written `Raw*` types, manual mappers, and stringly-typed IPC invokes.

On the Rust side, extract a Tauri-free **`VaultSession`** module organized into domain submodules (`lifecycle`, `themes`, `lessons`, `tags`, `props`, `assets`, `bundle`) that executes a single typed `VaultRequest` / `VaultReply` protocol. Both the outer Tauri command adapter and a new `local-substitutable` **`vault_test_bridge`** stdio binary dispatch the exact same `VaultRequest` directly into `VaultSession`, guaranteeing byte-for-byte identical serialization, locking, config persistence, and domain rules between production and Vitest. Delete the 1,741-line in-memory TypeScript **Vault** fake permanently per ADR-0004 (mocking only OS-only `DesktopShellAdapter` and `TrashAdapter` seams), perform surgical command cleanup (removing dead and superseded commands, merging bulk **Tag** and **Theme** edits into one atomic transaction, unifying duplicated navigation filter enums and **Asset** kind types), and repair the pre-ADR-0003 **Delete Lesson** warning copy and drifted test assertions.

## User Stories

### Teacher Experience & Correctness

1. As a teacher deleting a **Lesson**, I want the confirmation dialog to state accurately that deleting the **Lesson** keeps all linked **Assets** intact in my **Vault**, so that I am never misled into thinking shared files will be moved to macOS Trash.
2. As a teacher applying both **Tags** and **Themes** to multiple selected **Assets** at once, I want the bulk metadata update to succeed or fail atomically in a single transaction, so that a validation or disk error never leaves my **Assets** half-tagged and half-themed.
3. As a teacher importing files with identical filenames into my **Vault**, I want every imported **Asset** to preserve its original filename inside its own asset-scoped folder per ADR-0003, so that my files stay clean and predictable in Finder and in UI tests.
4. As a teacher switching between different **Vault** folders in one session, I want image and PDF previews to resolve URLs strictly from the currently active **Vault** path without hidden adapter state, so that previews never point to a stale previous **Vault**.
5. As a teacher opening or revealing an **Asset** in its default macOS app or Finder, I want the backend to verify that the **Asset** record is file-backed and present on disk before launching the OS opener, so that text-only or externally deleted **Assets** produce a clear missing-file error instead of failing silently.
6. As a teacher exporting a weekly **Bundle**, I want the generated `.zip` archive to appear in my Downloads folder and reveal cleanly in Finder while production wire serialization matches every field expected by the drawer UI, so that export summaries and missing-**Asset** warnings never break due to casing or DTO mismatches.

### Seam Split & Interface Depth

7. As a developer maintaining the frontend, I want **Vault** domain persistence operations separated onto `VaultClient` and OS-only desktop capabilities separated onto `DesktopShellAdapter`, so that domain state and OS side effects vary independently across their own seams.
8. As a developer using `VaultClient`, I want a deep 3-entry-point interface (`session`, `query`, `mutate`) whose return type is inferred automatically from each operation's `op` discriminator, so that adding a **Vault** operation never requires mirroring boilerplate across two 39-method TypeScript adapters.
9. As a developer calling `DesktopShellAdapter`, I want a flat 8-method stateless interface (`pickFolder`, `pickFiles`, `onFileDrop`, `isCommandKeyPressed`, `convertFileSrc`, `resolveAssetUrl`, `openAssetInDefaultApp`, `revealAssetInFinder`), so that OS dialog, drag-and-drop, modifier, URL, and opener calls stay explicit and readable at every call site.
10. As a developer calling `resolveAssetUrl`, I want `VaultStore` to pass the active **Vault** root path explicitly into `DesktopShellAdapter`, so that neither the Tauri adapter nor the test mock holds hidden mutable `activeVaultRoot` state.
11. As a developer consuming `VaultClient` or `DesktopShellAdapter`, I want `tauri-specta`'s `{ status: 'ok' | 'error' }` result envelope unwrapped strictly inside the production Tauri adapters into standard rejected `Error` instances, so that store and UI modules never couple to `tauri-specta` internals.

### Rust ↔ TypeScript Wire Contract (`tauri-specta` v2)

12. As a developer writing Rust backend modules, I want all Rust structs and enums to keep idiomatic `snake_case` field names internally while serializing `camelCase` JSON across the wire, so that both Rust and TypeScript follow their native conventions without manual conversion code.
13. As a developer maintaining the Tauri IPC adapter, I want `tauri-specta` v2 to generate the TypeScript wire types and typed command bindings directly from Rust, so that all 11 hand-written `Raw*` interfaces, all 9 manual `map*` functions, and all stringly-typed `invoke('...')` calls are deleted permanently.
14. As a developer adding or renaming a field on a Rust domain struct or request variant, I want a `cargo test` bindings-freshness check to fail immediately if the checked-in TypeScript bindings file is out of date, so that wire drift is caught before merge.
15. As a developer passing optional query filters or optional input fields from TypeScript into Rust, I want optional Rust input fields defaulted via `serde` and marked optional for `specta`, so that common calls omit unnecessary `null`, `false`, or empty-array noise.
16. As a developer working with byte sizes and counts across Rust and TypeScript, I want 64-bit integer and `usize` wire fields (`size_bytes`, `total_bytes`, counts, sort orders) exported cleanly as TypeScript `number` rather than `bigint` or export errors, so that existing UI formatting and WeChat **Bundle** size calculations continue working seamlessly.
17. As a developer filtering **Lessons** or **Assets**, I want Rust's duplicated navigation filter enums (`LessonFilter` and `AssetFilter`) unified into one `NavSelection` enum and stringly-typed **Asset** kinds tightened into a typed `AssetKind` enum, so that invalid kinds and duplicated filter definitions cannot cross the seam.

### Surgical Command Cleanup & Shared `VaultSession`

18. As a developer maintaining the **Vault** command surface, I want dead `get_active_vault` and superseded `import_assets` removed across Rust and TypeScript, so that obsolete code paths no longer carry maintenance weight.
19. As a developer implementing bulk **Asset** metadata updates, I want `bulk_add_asset_tags` and `bulk_add_asset_themes` replaced by a single atomic `BulkUpdateAssetMetadata` operation accepting typed input fields, so that bulk edits execute in one SQLite transaction and one IPC round-trip.
20. As a developer passing structured inputs to **Vault** operations, I want Rust input structs (`CreateThemeInput`, `UpdateThemeInput`, `CreateLessonInput`, `UpdateLessonInput`, `CreateTextAssetInput`, `UpdateAssetInput`, `ImportFileAssetsInput`, `ListLessonsInput`, `ListAssetsInput`, `BulkUpdateAssetMetadataInput`, etc.) to derive `Deserialize` and `specta::Type` directly, so that commands never unpack positional parameters manually.
21. As a developer maintaining the Rust backend, I want one Tauri-free `VaultSession` module owning the active `Vault` mutex, `VaultConfigStore`, export directory path, and injectable `TrashAdapter`, so that startup resolution, **Vault** switching, locking, error formatting, and **Bundle** export follow the exact same code path in production and tests.
22. As a developer navigating the Rust backend per project code-organization standards, I want `VaultSession` split cleanly into domain submodules (`lifecycle`, `themes`, `lessons`, `tags`, `props`, `assets`, `bundle`) rather than accumulating handlers in a monolithic root module, so that every domain stays locally navigable.
23. As a developer maintaining strict seam discipline in Rust, I want Tauri-only host effects (`asset_protocol_scope` directory allowlisting on **Vault** activation, `opener` Finder reveal after **Bundle** export, and `opener` invocation after `resolve_asset_path` verification) to stay strictly in the outer Tauri command adapter rather than behind hypothetical `Noop*` traits inside `VaultSession`, so that `VaultSession` has zero Tauri imports and zero single-adapter traits.
24. As a developer wiring Tauri commands, I want `tauri_cmd` reduced to a single `vault_execute` command for all **Vault** operations plus thin desktop-shell commands (`is_command_key_pressed`, `open_asset_in_default_app`, `reveal_asset_in_finder`), so that registering new **Vault** operations never requires editing command registration lists or bridge match arms.

### Real Rust Stdio Test Bridge & Elimination of In-Memory Vault Fakes

25. As a developer running frontend tests, I want the 1,741-line in-memory TypeScript **Vault** fake deleted completely and replaced by a `StdioVaultClient` talking over newline-delimited JSON stdio to a `vault_test_bridge` Rust binary running real `VaultSession`, SQLite, `TempDir`, and `FakeTrashAdapter`, so that every frontend test verifies real Rust behavior with zero dual-implementation drift.
26. As a developer running `npm test`, I want Vitest `globalSetup` to automatically run an incremental `cargo build` for `vault_test_bridge` once per run, so that tests never accidentally run against a stale Rust binary and repeat runs stay fast.
27. As a developer running the full 66-test frontend suite, I want `vault_test_bridge` to stay alive as a persistent per-worker child process supporting a fast `< 1 ms` session-reset harness command (allocating a fresh `TempDir` for config, **Vaults**, fixtures, and exports plus a fresh `FakeTrashAdapter`), so that full real-SQLite isolation stays fast across every test.
28. As a developer running concurrent `Promise.all` refreshes in `VaultStore`, I want the stdio bridge to correlate requests and responses by monotonic request ID over NDJSON, so that parallel queries resolve accurately without head-of-line corruption.
29. As a developer writing store and UI tests, I want a declarative real-Rust test harness (`createTestVault` / `renderApp`) that seeds **Themes**, **Lessons**, **Tags**, **Props**, and **Assets** through real `VaultClient` calls into `TempDir`, so that test setup stays concise and readable without any fake TypeScript persistence state.
30. As a developer testing the 210 MB WeChat **Bundle** size tiers (green / amber / red) and missing-**Asset** warnings, I want the test bridge harness to create instant zero-block sparse source files via `File::set_len` and unlink real **Vault** files on disk, paired with dev-profile optimization on compression crates (`flate2` / `miniz_oxide`), so that real size estimation and real ZIP export execute rapidly in Vitest.
31. As a developer testing the 3 simulated disk-error scenarios (`updateLesson`, file import, **Bundle** export), I want a tiny (~12-line) non-fake `withVaultFaults` interceptor wrapping `VaultClient.mutate` that throws a configured error for a targeted mutation `op` before forwarding everything else to real Rust, so that error-handling UI is verified cleanly without faking **Vault** state.
32. As a developer testing macOS Trash safety in frontend tests, I want the test bridge harness to expose `FakeTrashAdapter`'s recorded trashed paths, so that frontend tests verify real ADR-0003 invariants (deleting a **Lesson** records zero trashed paths; explicit Move import or **Asset** deletion records only the expected verified paths).
33. As a future contributor or AI agent extending Lesson Asset & Prep Vault, I want ADR-0004 and project guidelines to explicitly prohibit creating in-memory fake adapters for **Vault** or domain logic, so that future work always tests against the real Rust `Vault` bridge and mocks only OS-only seams.

## Implementation Decisions

### Seam Split & Frontend Interfaces

- **Two Independent Frontend Seams**: Replace the single 49-method `VaultAdapter` with two ports:
  - **`VaultClient`** (`local-substitutable`): Exposes exactly **3** entry points—`session(cmd)`, `query(q)`, and `mutate(m)`—accepting discriminated `VaultSessionCmd`, `VaultQuery`, and `VaultMutation` payloads generated from Rust and returning the matched reply's `data` type via TypeScript `Extract<..., { op }>['data']`.
  - **`DesktopShellAdapter`** (`mock`): Exposes **8** flat stateless OS-only operations (`pickFolder`, `pickFiles`, `onFileDrop`, `isCommandKeyPressed`, `convertFileSrc`, `resolveAssetUrl(vaultRoot, relativePath)`, `openAssetInDefaultApp(assetId)`, and `revealAssetInFinder(assetId)`).
- **Stateless URL Resolution**: Remove the cached `activeVaultRoot` shadow field from the desktop-shell/Tauri adapter. `VaultStore` owns `activeVault.path` and supplies it explicitly to `DesktopShellAdapter.resolveAssetUrl(vaultRoot, relativePath)`.
- **Uniform Error & Envelope Hiding**: Both `TauriVaultClient` and `StdioVaultClient` unwrap transport envelopes internally, validate that reply `channel` and `op` match the request, and reject with standard `Error(message)` on Rust errors. Callers never inspect `tauri-specta`'s `{ status: 'ok' | 'error' }` result envelope.
- **Root Injection**: Update `App` and `createVaultStore` to accept optional `{ vault, shell }` dependencies defaulting to the production Tauri adapters when omitted, so production instantiation stays zero-argument while Vitest injects `StdioVaultClient` and `MockDesktopShellAdapter`.

### Rust Wire Contract (`tauri-specta` v2) & Surgical Operation Cleanup

- **Single Source of Truth in Rust**: Add pinned `tauri-specta` v2, `specta` v2, and `specta-typescript` dependencies to the Rust crate. Annotate all cross-seam Rust structs and enums with `#[derive(Serialize, Deserialize, specta::Type)]` and `#[serde(rename_all = "camelCase")]` (plus `rename_all_fields = "camelCase"` on tagged enums with struct variants). Export `i64`/`u64`/`usize` fields as TypeScript `number` (via `specta-typescript` integer configuration or explicit per-field `number` mapping, safe up to `Number.MAX_SAFE_INTEGER`). Mark optional input/filter fields with `#[serde(default)]` and `#[specta(optional)]`.
- **Generated Bindings Module & Re-exports**: Export the generated TypeScript bindings from the Rust `tauri-specta` builder into a checked-in bindings module. Re-export domain DTOs and input types from the frontend types module while keeping UI-only types (`ViewMode`, `VaultTab`, `BundleSizeTier`, `PendingTrashOriginals`, `ImportMoveNotice`, `FileDropEvent`, dialog option structs) in TypeScript. Delete all 11 `Raw*` snake_case interfaces and all 9 manual `map*` functions.
- **Unified Domain Enums**: Replace duplicate `LessonFilter` and `AssetFilter` Rust enums with one canonical `NavSelection` (`all` | `unassigned` | `theme { themeId }`), and replace stringly-typed `Asset.kind` / filter `kind` strings with a typed `AssetKind` enum (`image` | `pdf` | `audio` | `text` | `other`).
- **Surgical Command Scope (39 Vault Operations)**:
  - **Session commands (3)**: `Startup`, `CreateVault`, `OpenVault` (dead `get_active_vault` removed).
  - **Queries (8)**: `ListThemes`, `ListTags`, `ListScopedAssetTags`, `ListLessons`, `GetLesson`, `ListAssets`, `ListAssetLessons`, `EstimateBundleSize`.
  - **Mutations (28)**: `CreateTheme`, `UpdateTheme`, `ReorderThemes`, `DeleteTheme`; `CreateLesson`, `CreateLessonFromAssets`, `UpdateLesson`, `SetLessonThemes`, `SetLessonCoverAsset`, `DeleteLesson`; `AttachTagToLesson`, `DetachTagFromLesson`, `AttachTagToAsset`, `DetachTagFromAsset`; `AddProp`, `UpdateProp`, `ReorderProps`, `DeleteProp`; `CreateTextAsset`, `ImportFileAssets`, `UpdateAsset`, `SetAssetThemes`, `LinkAssetsToLesson`, `UnlinkAssetFromLesson`, `BulkUpdateAssetMetadata`, `TrashOriginalFiles`, `DeleteAsset`; `ExportBundleZip` (superseded `import_assets` removed; `bulk_add_asset_tags` + `bulk_add_asset_themes` merged into atomic `BulkUpdateAssetMetadata`).
  - **Void Reply Uniformity**: Every reply variant carries an explicit `data` payload (using Rust unit `()` serializing to `null` for void mutations) so TypeScript projects `Extract<Reply, { op }>['data']` cleanly without conditional special cases.
- **Atomic Bulk Metadata Transaction**: Implement `bulk_update_asset_metadata` inside a single SQLite transaction on `Database`/`Vault`: validate non-empty `asset_ids`, validate at least one non-blank **Tag** name or **Theme** ID, validate referenced **Assets** and **Themes** exist, upsert **Tags** case-insensitively, attach `asset_tags` and `asset_themes` idempotently, update timestamps, and return the hydrated **Assets** (all-or-nothing on failure).

### Shared Tauri-Free `VaultSession` & Outer Tauri Adapter

- **Pure `VaultSession` Module**: Extract a Tauri-free `VaultSession` module initialized with plain values (`config_dir: PathBuf`, `export_dir: PathBuf`, `trash: Arc<dyn TrashAdapter>`, plus an optional date string override for deterministic **Bundle** export naming in tests). `VaultSession` owns `Mutex<Option<Vault>>` and `VaultConfigStore`, injects `Arc::clone(&self.trash)` on every `Vault::create` / `Vault::open` / startup open, and exposes exactly **2** public entry points:
  1. `execute(&self, request: VaultRequest) -> Result<VaultReply, VaultError>` (dispatched cleanly across domain submodules `lifecycle`, `themes`, `lessons`, `tags`, `props`, `assets`, `bundle` per project code-organization standards).
  2. `resolve_asset_path(&self, asset_id: &str) -> Result<PathBuf, VaultError>` (Rust-only helper verifying DB presence, file-backed kind, and disk file existence prior to OS open/reveal).
- **Zero Hypothetical Traits**: Do not introduce `NoopScope`, `NoopOpener`, or `ExportDirProvider` traits inside `VaultSession`. Keep Tauri host side effects strictly in the outer Tauri command adapter:
  - Resolve `app_config_dir()` and `download_dir()` once during Tauri setup and pass them as plain `PathBuf` values alongside `SystemTrashAdapter` into `VaultSession`.
  - In the Tauri `vault_execute` command, inspect successful `VaultReply` activation results (`CreateVault`, `OpenVault`, and `Startup(Opened)`) to authorize the **Vault** root via `app.asset_protocol_scope().allow_directory(root, true)` before returning to the WebView, and inspect `ExportBundleZip` replies to invoke `app.opener().reveal_item_in_dir(&result.zip_path)`.
  - In the Tauri desktop-shell commands (`is_command_key_pressed`, `open_asset_in_default_app`, `reveal_asset_in_finder`), call `VaultSession::resolve_asset_path(&asset_id)` before invoking `tauri-plugin-opener`, keeping arbitrary filesystem opener paths off the IPC surface.

### Real Rust Stdio Test Bridge, Build Automation & Pre-ADR-0003 Cleanup

- **`vault_test_bridge` Binary**: Add a dedicated Rust binary reading newline-delimited JSON requests from `stdin` and writing correlated JSON responses to `stdout`. Support two top-level message kinds:
  - `vault`: forwards `VaultRequest` directly to `VaultSession::execute` and returns the serialized `VaultReply` — **zero** duplicated per-operation dispatch arms.
  - `harness`: test-harness-only controls (`ResetSession` with optional pinned export date creating a fresh `TempDir` + `VaultSession` + `FakeTrashAdapter`; `TrashedPaths` returning paths recorded by `FakeTrashAdapter`; `CreateSparseFile` allocating zero-block files via `File::set_len`; `SetLastVaultPath` / `WriteCorruptVault` for startup-recovery tests). Harness controls are never compiled into the Tauri desktop app and never exposed on `VaultClient`.
- **Vitest Build & Worker Lifecycle**: Add a Vitest `globalSetup` hook that runs an incremental `cargo build` for `vault_test_bridge` once per Vitest run. Configure dev-profile optimization (`opt-level = 3`) for ZIP compression crates (`flate2`, `miniz_oxide`, `crc32fast`) in Cargo configuration so real 210 MB sparse-file **Bundle** exports complete rapidly in debug builds. Reuse one persistent `vault_test_bridge` process per Vitest worker and call `ResetSession` between tests for `< 1 ms` `TempDir` isolation.
- **Delete In-Memory Fake & Enforce ADR-0004**: Remove `InMemoryVaultAdapter` completely. Keep only `MockDesktopShellAdapter` (OS-only mock) and a tiny (~12-line) `withVaultFaults` interceptor wrapping `VaultClient.mutate` for the 3 simulated disk-error tests.
- **Pre-ADR-0003 Dialog & Test Repair**: Update the **Delete Lesson** confirmation dialog copy so it accurately states that deleting a **Lesson** removes the **Lesson** from the **Vault** while keeping all linked **Assets** intact (removing the stale warning about moving **Asset** files to macOS Trash). Update the two false-green frontend assertions that previously verified pre-ADR-0003 `(2)` collision renaming and `trashedLessonIds` to assert true ADR-0003 behavior.

## Testing Decisions

### What Makes a Good Test

Tests must verify observable behavior and persisted domain invariants across the real seam rather than internal implementation details or duplicated TypeScript fakes. Every frontend store and UI test should assert what a teacher actually sees and what persists in real SQLite and on disk inside `TempDir`: real migrations, real search and filter semantics, real ADR-0003 **Asset** retention on **Lesson** deletion, real atomic bulk metadata rollback/commit, real missing-file disk hydration, and real `.zip` **Bundle** outputs—while mocking only genuine OS-only GUI side effects (`DesktopShellAdapter` and `TrashAdapter`).

### Testing Seams & Modules Covered

All automated verification concentrates across three minimal, high-leverage seams:

1. **Highest Frontend UI & Store Seam (`<App {vault, shell} />` and `createVaultStore(vault, shell)`)**:
   - **Prior art**: Existing full-app Svelte Testing Library integration suite (`App` tests) and `VaultStore` integration suite (66 total tests).
   - **Backings**: Real `StdioVaultClient` → `vault_test_bridge` → `VaultSession` → real `Vault` / SQLite / `TempDir` / `FakeTrashAdapter` (`local-substitutable`), paired with `MockDesktopShellAdapter` (`mock` for native dialogs, drag-drop, Command-key state, URL conversion, and recorded open/reveal calls) and a declarative real-Rust test harness (`createTestVault` / `renderApp`).
   - **Coverage**:
     - Full migration of all existing `VaultStore` and `App` tests off the deleted in-memory fake onto real Rust.
     - Startup states (`none`, `opened`, `missing`, corrupt `error`) and **Vault** switching clearing ephemeral **Bundle** state and resolving **Asset** URLs without stale root state.
     - Pre-ADR-0003 repairs: importing duplicate filenames into asset-scoped folders without `(2)` collision renaming; deleting a **Lesson** leaving linked **Assets** intact with zero paths recorded in `FakeTrashAdapter` and accurate **Delete Lesson** dialog copy.
     - Atomic bulk **Tag** + **Theme** metadata assignment in a single mutation.
     - 210 MB WeChat **Bundle** green/amber/red tier estimation via zero-block sparse files (`File::set_len`), externally deleted disk file detection (`isMissing`), and real `.zip` export verification on disk.
     - The 3 simulated disk-error UI tests (`updateLesson`, file import, **Bundle** export) via the non-fake `withVaultFaults` interceptor.

2. **Rust Core Session Seam (`VaultSession::execute` and `VaultSession::resolve_asset_path`)**:
   - **Prior art**: Existing Rust `Vault`, `Database`, `Bundle`, and command startup test suites using `TempDir` and `FakeTrashAdapter`.
   - **Coverage**:
     - `VaultSession` lifecycle (`Startup`, `CreateVault`, `OpenVault`), `VaultConfigStore` persistence, no-active-**Vault** error guarding, and `FakeTrashAdapter` injection across **Vault** switches.
     - `BulkUpdateAssetMetadata` atomicity (commits both **Tags** and **Themes** together; rolls back completely on invalid **Theme** or missing **Asset**; rejects empty payload).
     - `resolve_asset_path` succeeding for present file **Assets** and rejecting text-only or externally deleted **Assets** with `AssetFileMissing`.
     - CamelCase JSON round-trip tests verifying `VaultRequest` / `VaultReply`, `NavSelection`, `AssetKind`, `StartupVaultState`, and optional defaulted input fields serialize and deserialize identically to the TypeScript contract.

3. **Wire Contract Freshness Gate (`tauri-specta` Bindings Test)**:
   - A single Rust `cargo test` assertion builds the live `tauri-specta` v2 TypeScript output in memory and compares it byte-for-byte against the checked-in bindings file, failing immediately if any Rust wire struct, enum, or command diverges without regenerating bindings.

## Out of Scope

- **Coarse-grained Vault snapshot queries & `VaultStore` internal sync overhaul (Candidate 2)**: `VaultStore`'s multi-call `loadVaultData` fan-out and internal cache reconciliation stay as-is in this spec so Candidate 1 strictly shrinks and verifies the IPC seam without expanding it.
- **Collapsing the 116-prop UI pass-through chain via Svelte context (Candidate 3)** and splitting `AppShell`.
- **Merging `Database` into `Vault` (Candidate 4)**: Existing `Database` / `Vault` internal structure stays intact except for adding atomic `bulk_update_asset_metadata` and unifying `NavSelection` / `AssetKind`.
- **Consolidating duplicated UI pickers, autosave, and drag-reorder loops (Candidate 5)** (including the duplicate `Tag` listbox DOM ID fix).
- **Root-level `FileDropOverlay` and injected `PdfRenderer` refactoring (Candidate 6)**.
- **Consolidating single-field **Lesson** or **Asset** setters into partial-patch `EditLesson` / `EditAsset` mutations**: Existing surgical per-operation variants remain distinct to avoid partial-patch complexity in this pass.
- **Automated OS-level GUI testing of Finder dialogs, WKWebView drag-and-drop, or CoreGraphics `CGEventSourceFlagsState`**: Covered via `MockDesktopShellAdapter` in automated suites and verified manually in desktop dev mode.

## Further Notes

- **ADR & Guardrail Alignment**: This spec implements ADR-0004 and reinforces ADR-0001, ADR-0002, and ADR-0003. Per project guidelines, **never create new in-memory fake adapters for Vault or domain logic**.
- **Domain & Architecture Vocabulary**: All types, module names, user-facing copy, and tests use canonical glossary terms (**Theme**, **Tag**, **Lesson**, **Prop**, **Asset**, **Vault**, **Bundle**) consistently.
- **Clean Runway for Follow-Up Candidates**: Once this spec lands, adding a coarse **Vault** snapshot query (Candidate 2) requires adding only one `VaultQuery` variant and regenerating bindings—with zero edits to `TauriVaultClient`, `StdioVaultClient`, or `vault_test_bridge`.

## Comments

- All 7 tickets and two-axis code review fixes implemented and verified on integration branch `feat/vault-ipc-seam-refactor` (through `ae3dc37`).
