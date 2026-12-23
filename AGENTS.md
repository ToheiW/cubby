# Repository Guide

## Workflow & Domain Pointers

- **Issues & specs**: Tracked under `.scratch/<feature-slug>/`. See [issue-tracker.md](docs/agents/issue-tracker.md) and [triage-labels.md](docs/agents/triage-labels.md) (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`).
- **Domain vocabulary & ADRs**: Read `GLOSSARY.md` and relevant `docs/adr/` files before exploring. See [domain.md](docs/agents/domain.md).
- **Persisted Vault schema**: When adding or changing a Vault table, column, or relationship, follow [adding-persisted-entities.md](docs/agents/adding-persisted-entities.md) and run its sync checks.
- **iOS UI changes (`ios/`)**: Any iOS UI update must run the `CubbyAppUITests` XCTest suite on an iOS Simulator. See [ios-ui-verification.md](docs/agents/ios-ui-verification.md).
- **Rust / FFI changes (`crates/`, `src-tauri/`)**: Give the user a heads-up before editing Rust or FFI code (builds and tests are slow), and proceed without waiting for permission. During `/grill-me`, call out explicitly if the feature will touch Rust or FFI.

## Verification Commands

- **Sandbox**: Set `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` for Xcode-shimmed tools (`git`, `cargo`, `xcrun`, `swift`). `cargo fetch`, `git commit`/`push`, and `scripts/install-macos.sh --install-only` require running outside the sandbox.
- **Desktop (Svelte 5)**: `npm run check` and `npm test`.
- **macOS & iPhone App Installs**: `scripts/install-macos.sh` supports `--build-only` (sandbox-safe release build) and `--install-only` (installs built bundles into `/Applications` and `~/.local/bin` without rebuilding). `scripts/install-ios.sh` installs onto a connected iPhone (pass `--skip-rust --wifi` when `CubbyCore.xcframework` is already fresh and installing over Wi-Fi).
- **Rust (`crates/`, `src-tauri/`)**: `cargo test` (for sandboxed `src-tauri` runs, add `-- --skip sync_server::tests`).
- **iOS (`ios/`)**: `scripts/verify-ios.sh` (sets `DEVELOPER_DIR` and `/tmp` Clang/SwiftPM caches, reuses or builds `CubbyCore.xcframework`, runs mechanical Swift checks, and executes `swift test`). Pass `--ios-sim` or `--all` to also compile iOS Simulator targets and typecheck `CubbyAppMain.swift` / `CubbyAppSmokeUITests.swift`; pass `--rebuild-xcframework` when `crates/cubby-ffi` changes.
- **Fast mechanical lint (all platforms)**: Run `npm run lint:changed` before finishing any edit—even without committing (runs `.githooks/pre-commit --changed` on uncommitted/staged files: hygiene, Svelte 5, Rust, `rustfmt`, iOS, SwiftLint, Tauri parity).
- **Git hooks**: Versioned in `.githooks/` (`pre-commit`, `pre-push`); enable via `scripts/setup-hooks.sh` (bypass with `CUBBY_SKIP_HOOKS=1`).

## Coding & Testing Standards

Read the standards doc for every area you edit or review:

- **Svelte 5 desktop (`src/`)**: [docs/standards/svelte.md](docs/standards/svelte.md)
- **Rust backend (`crates/`, `src-tauri/`)**: [docs/standards/rust.md](docs/standards/rust.md)
- **Swift / iOS companion (`ios/`)**: [docs/standards/ios.md](docs/standards/ios.md)
- **Testing adapters (all platforms)**: Back **Vault** tests with the real Rust core (stdio bridge on desktop, three-slice `CubbyCore.xcframework` on iOS) and substitute only thin OS/external seams (`DesktopShellAdapter`, `PdfRenderer`, `TrashAdapter`; on iOS `KeychainStore`, `PeerDiscoveryPort`, `GeminiTransport`, `PdfRendererPort`, `AudioPlaybackPort`, `DirectPrinterTransport`). Never emulate Vault or domain logic in TypeScript or Swift. Use Swift Testing (`@Test`, `#expect`, parallel `struct` suites, per-test temp dirs) on iOS; reserve XCTest strictly for `XCUIApplication` UI tests and `XCTMetric` benchmarks. See [ADR-0004](docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md) and [ADR-0016](docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md).
