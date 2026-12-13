## Agent skills

### Issue tracker

Issues and specs are tracked as local markdown files under `.scratch/<feature-slug>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Uses the default five canonical triage labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout (`GLOSSARY.md` and `docs/adr/` at the repo root). See `docs/agents/domain.md`.

### Persisted entities

When adding or changing a Vault table, column, or relationship, follow [Adding persisted entities](docs/agents/adding-persisted-entities.md) and run its sync checks.

### Design interviews

When grilling or asking multi-question design clarifications, ask questions **one by one** and wait for the answer before moving to the next question.

## Code organization

### Svelte 5 desktop

- **Split by responsibility.** Before adding to a workspace, drawer, or modal, identify who owns the new behavior. Keep layout and coordination in the parent. Extract a section when it owns its own editing, focus, or keyboard behavior. Use a local snippet for repeated markup. Avoid pass-through components and arbitrary line limits.
- **Keep related actions together.** Put pure display calculations in `.ts`. When pending state, undo, and announcements for one action span multiple components, move them together into a per-workspace `.svelte.ts` factory or class (see [timetablePrep.svelte.ts](src/lib/utils/timetablePrep.svelte.ts)). Keep DOM focus in the view, Vault calls in the store, and domain rules in Rust.
- **Give state one owner.** Use typed `$props()` and callback props for changes. Reserve `$bindable` for intentional two-way editing. Avoid mutating parent-owned data or sharing mutable Vault state through module globals. Model mutually exclusive menus or modes with one discriminated union and a single dismissal path (see [TimetablePopovers](src/lib/utils/timetablePopovers.svelte.ts)).
- **Derive display state.** Use pure `$derived` or `$derived.by` for filters, counts, and labels. Destructuring a `$state` object once can capture stale values. Read changing fields inside a derivation or pass a getter. Trigger saves from explicit actions. Avoid effects that copy state back and forth.
- **Bound effect lifetimes.** Read dependencies synchronously in `$effect` because reads after `await` are untracked. Return cleanup for listeners, timers, subscriptions, and cancellable work.
- **Preserve identity across refreshes.** Key editable or reorderable `{#each}` rows by stable IDs. A same-record snapshot refresh must preserve dirty drafts, focus, and open editors. Reset transient state when the Vault or record changes. Guard late results, errors, and undo callbacks with the Vault generation and a request or visit identity. Leaving and returning to the same week can make a date-only check pass incorrectly.
- **Verify behavior.** Run `npm run check` and affected Vitest suites. For changed interactions, cover keyboard activation, Escape, focus restoration, and relevant refresh or delayed-save races. Use the real Vault bridge as described below.

Svelte references — [reactive modules](https://svelte.dev/docs/svelte/svelte-js-files), [snippets](https://svelte.dev/docs/svelte/snippet), [props](https://svelte.dev/docs/svelte/$props), [state](https://svelte.dev/docs/svelte/$state), [derived values](https://svelte.dev/docs/svelte/$derived), [effects](https://svelte.dev/docs/svelte/$effect), and [keyed lists](https://svelte.dev/docs/svelte/each).

### Rust backend modules

Strongly prefer splitting domain-heavy Rust backend modules (such as `src-tauri/src/tauri_cmd/` and `src-tauri/src/vault/`) into separate domain/task-focused submodules (e.g., `themes.rs`, `lessons.rs`, `tags.rs`, `props.rs`, `assets.rs`, `bundle.rs`) rather than accumulating handlers or logic in `mod.rs`. Keep `mod.rs` focused on shared state/types, top-level lifecycle helpers, and submodule exports. Keep `src-tauri/src/session/` as a thin 3-file wire-dispatch and lifecycle seam (`mod.rs`, `lifecycle.rs`, `protocol.rs`) rather than adding shallow pass-through submodules.

### Testing adapters

Back frontend **Vault** tests with the real Rust `Vault` stdio bridge (`local-substitutable`), and mock only OS/rendering side-effect seams (`DesktopShellAdapter`, `PdfRenderer`, `TrashAdapter`). Never create in-memory fake adapters that re-implement **Vault** or domain logic in TypeScript or Swift. On iOS, back Swift Testing suites (`@Test`, `#expect`, parallel `struct` suites, per-test temp directories) with the real three-slice `CubbyCore.xcframework` and substitute only thin `Sendable` OS/external seams (`KeychainStore`, `PeerDiscoveryPort`, `GeminiTransport`, `PdfRendererPort`, `AudioPlaybackPort`); reserve XCTest strictly for `XCUIApplication` UI tests and `XCTMetric` benchmarks. See `docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md` and `docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md`.

### Swift / iOS companion

- **Swift 6 + split actor isolation:** Compile all Swift targets in Swift 6 language mode with Approachable Concurrency enabled. Set `DefaultActorIsolation = MainActor` on app and extension targets (`CubbyApp`, `CubbyShareExtension`), and keep raw UniFFI bindings (`CubbyCoreFFI`, requiring `uniffi >= 0.33.0`) and thin Rust wrapper modules (`CubbyClient`) `nonisolated`.
- **Never block `MainActor` or Swift's cooperative thread pool:** Never invoke synchronous blocking Rust FFI on `MainActor` or directly inside Swift `async` tasks (including `Task.detached`). Export UniFFI `async fn` backed by Tokio or dispatch synchronous FFI onto a dedicated GCD queue via continuation, batched at feature granularity.
- **Private Vault + pure-Swift Share Staging (zero App Group SQLite):** Store the live iPhone **Vault** (`vault.db`, **Assets**, **Inbox**) in the main app's private `Application Support` directory (`NSFileProtectionCompleteUntilFirstUserAuthentication`), never in the App Group container (`0xDEAD10CC` prevention). Keep `CubbyShareExtension` pure Swift with zero `CubbyCore.xcframework` linkage, streaming shared URLs via `loadFileRepresentation` + `FileManager.copyItem` inside `autoreleasepool` (never loading payloads into `Data`) into `<AppGroup>/ShareStaging/`.
- **Value types, `@Observable`, and state-machine enums:** Default to `struct`/`enum`, `let`, and `@Observable` (never `ObservableObject`/`@Published` or ad-hoc `@unchecked Sendable`). Model Sync and Gemini/MCP turns (including destructive-tool confirmation) as `enum` state machines so invalid transitions are unrepresentable.
- **Local Network, pinned TLS, Keychain & background hygiene:** Start `NWBrowser` only after `didBecomeActive` (with a `.waiting` timeout fallback to QR/Settings), pin the MacBook's leaf/SPKI fingerprint in Rust `rustls` (never disabling ATS globally), ignore `SIGPIPE` at Rust startup, cancel in-flight sync tasks inside `beginBackgroundTask`'s `expirationHandler`, and store secrets (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`) exclusively in Keychain unshared with `CubbyShareExtension`.
- **Main-actor native media & paginated A4 PDF + structured logging:** Isolate `WKWebView` + `UIPrintPageRenderer` (attached hidden window, awaiting `document.fonts.ready` + `requestAnimationFrame`, exact A4 `595.28 × 841.89` pt) and `AVAudioPlayer` (`.playback` session + interruption/route-change observers) on `@MainActor`. Use `os.Logger` with privacy annotations rather than `print()`.
