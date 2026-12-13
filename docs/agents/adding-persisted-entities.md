# Adding persisted entities

Use this checklist for new Vault entities, join tables, and changes to existing fields or relationships. Record decisions in the feature issue or change description. Mark inapplicable items with a short reason. Paths below start at the repository root unless linked.

## 1. Define the data and its lifecycle

- [ ] Name the entity using the [glossary](../../GLOSSARY.md). Decide who owns it, how two offline devices identify the same record, and what happens to related records and files on deletion.
- [ ] Add a numbered SQL migration in [migrations/](../../crates/cubby-core/src/vault/migrations/) and register it in [migrations.rs](../../crates/cubby-core/src/vault/migrations.rs). Preserve released migrations. Specify keys, constraints, indexes, defaults and any backfill for existing rows.
- [ ] Keep validation and writes in a domain module under `crates/cubby-core/src/vault/`. Group dependent writes in a transaction. Test invalid input, deletion, and reopening the Vault.

## 2. Decide how each table travels between devices

Follow [ADR 0015](../adr/0015-zero-cloud-hlc-peer-sync.md). Every application table belongs to exactly one category.

- [ ] **Synced domain data** goes in `SYNC_DOMAIN_TABLES` in [sync/mod.rs](../../crates/cubby-core/src/vault/sync/mod.rs) and `TABLE_SCHEMAS` in [sync/schema.rs](../../crates/cubby-core/src/vault/sync/schema.rs) in the same reconciliation order. Include join tables. List every column, alphabetize primary key names, identify mergeable notes, and match SQLite foreign keys and delete actions.
- [ ] **Bookkeeping or device-only data** goes in `NON_REPLICATED_TABLES` in [sync/tests.rs](../../crates/cubby-core/src/vault/sync/tests.rs) with a reason. A name prefix grants no exemption. Check [bootstrap.rs](../../crates/cubby-core/src/vault/sync/bootstrap.rs) separately. Pairing copies a database snapshot, so excluding a table from row sync alone cannot keep its contents private. Prefer storing device-only data outside the Vault.

For synced data only, complete these steps.

- [ ] Add or replace insert, update and delete triggers in the new migration. Follow [migration 9](../../crates/cubby-core/src/vault/migrations/0009_peer_sync.sql) for trigger suppression, clocks, canonical keys, full row payloads and deletion records. All columns on synced tables currently travel together.
- [ ] Add or update a `TableExercise` in `sync/tests.rs`. Provide valid parent rows first and check the expected primary key JSON. Decide how peers receive pre-existing or backfilled rows and how older peers handle the change.
- [ ] Review [remote application](../../crates/cubby-core/src/vault/sync/apply.rs) for missing parents, conflicts and file transfers. Test two Vaults exchanging changes, including a deletion, concurrent edits and any relationship repair.

**Example** — Deleting a Calendar Event keeps its Todos and clears their event link. [Migration 8](../../crates/cubby-core/src/vault/migrations/0008_school_calendar.sql) uses `ON DELETE SET NULL`, the sync schema uses `FkOnDelete::SetNull`, and remote application clears dangling links. Test that both devices end up with the same unlinked Todo.

## 3. Choose which consumers need access

- [ ] Decide whether to include the data in [Vault snapshots](../../crates/cubby-core/src/vault/snapshot.rs), search, and exports. Test refresh after local and remote changes where relevant.
- [ ] **Desktop** — Add operations in `crates/cubby-core/src/session/protocol.rs` and dispatch in `session/mod.rs`. Regenerate changed bindings with `cargo test --manifest-path src-tauri/Cargo.toml regenerate_typescript_bindings -- --ignored`. Test through the [Rust stdio bridge](../adr/0004-specta-ipc-contract-and-rust-backed-tests.md).
- [ ] **iPhone** — Expose needed operations through `crates/cubby-ffi` and `ios/Sources/CubbyClient`. Rebuild with `scripts/build-cubby-xcframework.sh` and run affected Swift Testing suites against the [real framework](../adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md).
- [ ] **MCP** — Decide which reads and writes are appropriate for desktop and embedded mobile. Check tool discovery, destructive action confirmation and returned data.

## 4. Verify from the repository root

```sh
cargo test -p cubby-core --lib vault::sync::
cargo test -p cubby-core --lib
```

The first command runs focused sync checks. The second includes those checks plus the other core tests. For desktop changes also run `npm run check` and the affected Vitest suites.

- [ ] Test a fresh Vault and an upgrade from the previous schema with representative rows. Verify existing data survives and the new data persists after reopening.
- [ ] Check failures against the migration, registration, schema and trigger payloads before changing expectations. The automated checks compare the migrated database with Rust metadata and exercise local writes. They cannot decide whether a field should be shared or prove that a feature works on both devices.
