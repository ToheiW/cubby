# 04: BlobKind::ClassroomPhoto, Managed Media & Loopback Wire Sync

**What to build:** Extend **Cubby**'s content-addressed SHA-256 blob sync and managed media layer with `BlobKind::ClassroomPhoto` under a dedicated `<vault>/classroom_photos/` directory (`photos/`, `avatars/`, `covers/`, `enrolments/`), completely isolated from curriculum **Assets** and the **Inbox**, wired end-to-end across `cubby-core`, the MacBook pinned-TLS sync server, and the mobile `PeerSyncClient` (`ADR-0015`, `ADR-0019`).

**Blocked by:** 01: Classroom Hub Schema (0010), HLC Sync Triggers & Reconciliation

**Status:** resolved

- [ ] Extends `BlobKind` with `ClassroomPhoto` and validates relative paths strictly under `classroom_photos/` (`photos/<photo_id>/<file>`, `avatars/<student_id>/<token>/<file>`, `covers/<activity_id>/<token>/<file>`, `enrolments/<face_ref_id>/<file>`), rejecting path traversal, absolute paths, and symlinked ancestors.
- [ ] Includes all four managed classroom media types in recorded blob manifests, missing-blob detection, SHA-256 blob lookup, atomic tamper-verified blob installation, and `VACUUM INTO` bootstrap snapshot manifests.
- [ ] Provides safe copy-and-verify managed media helpers for classroom photos, avatars, covers, and enrolment faces, with rollback on database error.
- [ ] Enforces deletion hygiene matching Photo Coverage and `ADR-0019`: routine local and remotely synced deletes of photos, avatars, and covers route through `TrashAdapter` (reversible OS Trash), while removing an enrolment face or applying a remote delete of a `face_references` enrolment row permanently unlinks the file without ever sending it to Trash.
- [ ] Updates both the Mac sync server blob routes and the mobile `PeerSyncClient` to upload, download, verify, and bootstrap `BlobKind::ClassroomPhoto` blobs cleanly.
- [x] Verified by two-Vault blob/tamper/Trash-vs-permanent-unlink tests in `cubby-core` and extended pinned-TLS localhost `peer_sync_client_loopback` tests confirming Classroom Hub ops and `classroom_photos/` blobs round-trip across bootstrap and incremental sync.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-1` (merged at `e201e73`, with 8/8 `peer_sync_client_loopback` TLS tests passing; post-review avatar/cover self-heal, `has_classroom_hub_data` unpaired vault guard, and unlink-before-Trash fixes at `b2061f3`).
