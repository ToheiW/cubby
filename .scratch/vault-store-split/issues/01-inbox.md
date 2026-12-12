# 01: Extract Inbox workflows

**What to build:** Keep intake and triage working from Dock drops through filing, with pending paths surviving the Vault picker.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Inbox owns its scoped state and snapshot reconciliation. VaultStore retains Dock queuing, navigation and watchers.
- [ ] Verify cold, warm and queued intake, sticky choices, external changes, Quick Look and palette navigation.
- [ ] Migrate callers and tests directly, remove replaced flat members and pass type checks and the Rust-backed frontend suite.
