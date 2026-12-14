# 07: Device-Local FaceCache Store & Privacy Purge Integration

**What to build:** Build the standalone device-local SQLite `FaceCache` store living strictly outside the **Vault** folder (keyed by `vault_id`), and integrate it with `Vault` and the pure-Rust face matcher so each device stores raw 128-d `f32` embeddings, per-photo analysis state, and resumable analysis job cursors locally—evaluating an activity's suggestion chips and review queue identically to Photo Coverage while guaranteeing zero biometric vectors ever enter `vault.db`, bootstrap snapshots, or LAN sync (`ADR-0019`).

**Blocked by:** 03: Pure-Rust Face-Gallery Cosine Matcher & Alignment Geometry; 06: Photo Coverage Domain Operations, Semester Reports & Reference Gallery

**Status:** resolved

- [ ] Opens and migrates a dedicated SQLite `FaceCache` at a caller-supplied path outside the **Vault** directory (keyed by `vault_id`), storing `cached_photo_faces` (box, score, sharpness, frontal, `model_id`, `content_sha256`, 128-d `f32` embedding `BLOB`), `cached_enrolment_embeddings`, `cached_photo_state` (`face_state`, `unreadable_reason`, `analysed_model`), and resumable `local_face_jobs` cursors (`status`, `cursor_photo_id`, `message`, `updated_at` with derived progress per Photo Coverage `ADR-0006`).
- [ ] Enforces consent-scoped retention: stores embeddings only for faces matching an opted-in **Student** above `FLOOR` (`0.60`) or backing an accepted **Reference Gallery** entry, discarding non-matching face embeddings immediately.
- [ ] Combines synced `Vault` state (rostered consented students, `photo_tags`, `face_references`, `face_rejections`, `face_dismissals`) with local `FaceCache` embeddings via the pure-Rust cosine matcher to compute an activity's suggestion chips (`Clear match`), top-3 review queue, and derived job progress; returns empty suggestions/queue when zero rostered students have `face_consent`.
- [ ] Supports model-version invalidation/rebuild resets (refusing to score mixed `model_id` embeddings), analysis resets when a student opts in or adds a non-duplicate reference, and IoU-based face re-attachment (`IOU_MATCH = 0.5`) during re-analysis (demoting unmatched face tags to `was a face tag`).
- [ ] Automatically purges a **Student**'s cached photo embeddings and enrolment embeddings from `FaceCache` whenever **Forget face data** or `face_consent = 0` runs locally or is reconciled after remote sync apply.
- [x] Verified via real `Vault` + separate-directory `FaceCache` integration tests confirming zero embedding columns or vectors exist in `vault.db` or `VACUUM INTO` bootstrap snapshots, accurate suggestion/queue evaluation across synced rejections/dismissals, model-version rebuild invalidation, and complete local + post-sync privacy purge.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-1` (merged at `9e26735`; post-review shared `cached_photo_faces` purge safety, atomic `record_photo_analysis` tag updates, global `model_id` checks, dangling-symlink guard, and orphaned `local_face_jobs` pruning at `b2061f3`).
