# 06: iPhone Archive-Aware Sync, Safe Auto-Offload & UniFFI Exports (cubby-ffi + CubbyCore.xcframework)

**What to build:** Make `cubby-ffi`'s `PeerSyncClient` archive- and prune-aware across fresh pairing bootstrap and incremental LAN sync (`SYNC_PROTOCOL_VERSION = 1`), wire post-sync auto-offload and remote prune cleanup, expose Classroom Storage / offload / `PhotoFileState` / face-cache clearing APIs over UniFFI, verify end-to-end over pinned-TLS loopback sync tests, and rebuild `CubbyCore.xcframework`.

**Blocked by:** 03: Classroom Storage Accounting, Mac Export & Prune, Mobile Offload Guard & Clear Face Cache (cubby-core)

**Status:** resolved

- [x] **Archive- & prune-aware `PeerSyncClient`:** After installing the bootstrap snapshot, filter `manifest.blobs` through `BlobRetentionPolicy { exclude_archived_semesters: true }` against the installed `vault.db` before downloading blobs (keeping `Unassigned`, `avatars/`, `covers/`, `enrolments/`, `assets/`, and `inbox/` intact). During incremental sync, pass the retention policy to `missing_blob_entries_with_policy` (respecting the device-local `auto_offload_archived_semesters` setting while always skipping `file_pruned = 1`).
- [x] **Remote prune cleanup & post-sync auto-offload:** When remote ops apply `file_pruned = 1`, unlink local photo files immediately and purge their entries in post-sync `reconcile_face_cache`. At the end of a successful incremental sync (only after push + pull + blob upload succeed with zero errors), automatically invoke `offload_archived_semester_photos(None)` when `auto_offload_archived_semesters` is enabled.
- [x] **UniFFI exports & `CubbyCore.xcframework` rebuild:** Export `classroom_storage_summary`, `check_mobile_offload_eligibility`, `offload_archived_semester_photos`, `clear_local_face_cache`, sync auto-offload flag wiring, and `PhotoFileState` (`Available | Offloaded | Pruned`) on mobile photo read models through `cubby-ffi` and `CubbyClient` Swift wrappers. Rebuild `CubbyCore.xcframework` cleanly.
- [x] **End-to-end wire verification:** Extend `cubby-ffi`'s pinned-TLS loopback sync tests (`peer_sync_client_loopback`) to prove: (1) fresh bootstrap skips archived-semester and pruned photos while downloading active photos, avatars, covers, and enrolments; (2) post-sync auto-offload removes local archived-semester photos only after push succeeds and never re-downloads them; (3) unarchiving a **Semester** on Mac causes the next sync to re-download non-pruned photos; and (4) syncing a Mac `file_pruned = 1` update removes the local copy on iPhone automatically.
- [x] **Verification:** `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test -p cubby-ffi` and `scripts/verify-ios.sh --rebuild-xcframework` pass cleanly.

## Comments

- Merged to `feat/unified-classroom-hub-phase-4` in `e56ba71` (post-review fixes in `a3d7d0f`).
