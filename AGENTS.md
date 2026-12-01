## Agent skills

### Issue tracker

Issues and specs are tracked as local markdown files under `.scratch/<feature-slug>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Uses the default five canonical triage labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context layout (`GLOSSARY.md` and `docs/adr/` at the repo root). See `docs/agents/domain.md`.

### Design interviews

When grilling or asking multi-question design clarifications, ask questions **one by one** and wait for the answer before moving to the next question.

## Code organization

### Rust backend modules

Strongly prefer splitting Rust backend modules (such as `src-tauri/src/tauri_cmd/`, `src-tauri/src/session/`, and `src-tauri/src/vault/`) into separate domain/task-focused submodules (e.g., `themes.rs`, `lessons.rs`, `tags.rs`, `props.rs`, `assets.rs`, `bundle.rs`) rather than accumulating handlers or logic in `mod.rs`. Keep `mod.rs` focused on shared state/types, top-level lifecycle helpers, and submodule exports.

### Testing adapters

Back frontend **Vault** tests with the real Rust `Vault` stdio bridge (`local-substitutable`), and mock only OS-only seams (`DesktopShellAdapter`, `TrashAdapter`). Never create in-memory fake adapters that re-implement **Vault** or domain logic in TypeScript. See `docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md`.
