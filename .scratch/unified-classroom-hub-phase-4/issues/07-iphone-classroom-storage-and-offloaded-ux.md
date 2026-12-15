# 07: iPhone Classroom Storage View, Offloaded/Pruned Photo UX & CoreML Gallery Resilience (ios/)

**What to build:** Deliver the iPhone **Settings → Classroom Storage** experience, calm **Offloaded Photo** (*"Archived on MacBook"*) and **Pruned Photo** (*"Archived externally"*) UI states across `Class → Photos` and Photo Detail, and resilient `CubbyFaceCoreML` gallery hydration that skips offloaded photo-backed references cleanly.

**Blocked by:** 06: iPhone Archive-Aware Sync, Safe Auto-Offload & UniFFI Exports (cubby-ffi + CubbyCore.xcframework)

**Status:** resolved

- [x] **`Settings → Classroom Storage` (`ClassroomStorageView` & store):** Display total on-iPhone **Vault** + **Classroom Storage** breakdown (per-**Semester** bytes, offloaded/pruned counts, Unassigned, Avatars/Covers/Enrolments, Assets/Inbox, and device-local **Face Cache**). Wire the device-local **"Auto-offload archived semesters"** toggle (`UserDefaults`, default `true`) into `SyncStore` / `PeerSyncClient`, explain clearly that archived photos remain safely on MacBook and re-download if unarchived, provide **"Offload Archived Semesters"** (with exact reclaimable MB and disabled explanation when unpaired or unsynced) plus per-archived-semester **Offload**, and provide **"Clear Local Face Cache"**. Keep **Semester** archiving/unarchiving and Vault-wide **Prune** off iPhone.
- [x] **Offloaded & Pruned Photo UX:** In `Class → Photos` and Photo Detail, render `PhotoFileState.offloaded` with a calm *"Archived on MacBook"* placeholder and `PhotoFileState.pruned` with *"Archived externally"*, preserving filename, **Photo Tags**, **Activity Roster** counts, cover photo, and `★ Report` badge while cleanly disabling image-only actions (Share, Pick for Parents, Set as Cover, Face Analysis).
- [x] **CoreML gallery hydration resilience:** Update `CubbyFaceCoreML` / gallery hydration so loading a consented **Student**'s **Reference Gallery** skips any `photo_id`-backed reference whose local file is offloaded without failing or stalling analysis, while continuing to use `enrolments/` portraits, cached `FaceCache` embeddings, and active-semester photo references.
- [x] **Verification:** Add Swift Testing (`@Test`, parallel `struct` suites, per-test temp dirs against real `CubbyCore.xcframework`) covering `ClassroomStorageView` / store metrics, unpaired/unsynced offload refusal, safe manual offload after synced peer state, `autoOffloadArchivedSemesters` default-on persistence, Clear Local Face Cache, `PhotoFileState` disabled image-action states in `ClassPhotosStore`, and CoreML gallery loader skipping offloaded refs. Pass `scripts/verify-ios.sh --ios-sim`.

## Comments

- Merged to `feat/unified-classroom-hub-phase-4` in `44a0545` (post-review fixes in `a3d7d0f`).
