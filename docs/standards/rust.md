# Rust Backend Standards

Applies when editing or reviewing Rust code under `crates/` or `src-tauri/`.

- **Split domain-heavy modules by task.** In `src-tauri/src/tauri_cmd/`, `crates/cubby-core/src/vault/`, and `crates/cubby-core/src/mcp/`, place domain handlers and logic in task-focused submodules (`themes.rs`, `lessons.rs`, `tags.rs`, `props.rs`, `assets.rs`, `bundle.rs`, etc.) rather than accumulating them in `mod.rs`. Keep `mod.rs` focused on shared state/types, top-level lifecycle helpers, and submodule exports.
- **Keep `session/` thin.** Keep `crates/cubby-core/src/session/` as a 3-file wire-dispatch and lifecycle seam (`mod.rs`, `lifecycle.rs`, `protocol.rs`) rather than adding shallow pass-through submodules.
- **Sync-tracked mutations.** Any Vault mutation that touches synced tables must preserve sync outbox triggers/tracking (see [Adding persisted entities](../agents/adding-persisted-entities.md)).
- **Verify.** Run `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test` (or package-scoped `-p cubby-core -p cubby-ffi`). When changing `crates/cubby-ffi`, rebuild the three-slice XCFramework via `scripts/build-cubby-xcframework.sh --offline`.
