# 04: Extract sharing and clipboard feedback

**What to build:** Keep Asset and Asset Group copy, sharing and feedback together with the existing desktop shell.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Preserve copied-target state, skipped-item feedback, dismissal and errors.
- [x] Verify timer cleanup and visible feedback reset on Vault switch without adding a snapshot refresh.
- [x] Migrate callers and tests directly, remove replaced flat members and pass type checks and the Rust-backed frontend suite.
