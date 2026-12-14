# 03: Pure-Rust Face-Gallery Cosine Matcher & Alignment Geometry

**What to build:** Port Photo Coverage's exact pure-Rust face-gallery cosine matching, review-queue classification, gallery deduplication/capping, IoU box re-attachment, and enrolment quality/alignment geometry into `cubby-core` so future macOS and iPhone CoreML inference (`ADR-0019`) produce identical suggestion chips, review-queue candidates, and gallery behavior.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [ ] Preserves Photo Coverage's exact constants and 5-point alignment `TEMPLATE`: `FLOOR = 0.60`, `MARGIN = 0.30`, `GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`, `IOU_MATCH = 0.5`, `MIN_REF_WIDTH = 80.0`, `MIN_REF_SCORE = 0.80`, `MIN_REF_SHARPNESS = 40.0`, and model identifier convention.
- [ ] Scores a query embedding against each rostered, consented **Student**'s **Reference Gallery** using maximum cosine similarity per student and filters out already-tagged students, box-matched rejected `(face, student)` pairings, and box-matched dismissed faces (matched via IoU ≥ `0.5`).
- [ ] Classifies each undecided face as a **Clear match** (suggestion chip) only when its top candidate clears `FLOOR` (`0.60`) and beats the best rival student by at least `MARGIN` (`0.30`); routes faces with at least one candidate ≥ `FLOOR` that do not clear `MARGIN` to the review queue with up to the top three candidates; ignores faces below `FLOOR`.
- [ ] Enforces **Reference Gallery** near-duplicate suppression (skipping candidates with cosine similarity ≥ `0.97` against an existing reference for that student) and `GALLERY_CAP` (`20`) capping.
- [ ] Provides pure geometry helpers for 5-point affine alignment, frontal-pose check, sharpness scoring, bounding-box IoU, re-analysis IoU box re-attachment (≥ `0.5`), and enrolment-face selection (largest face passing frontal, width, score, and sharpness gates).
- [x] Covered by direct input/output unit tests verifying floor/margin boundary cases, top-3 queue ordering, rejection and dismissal suppression via IoU, near-duplicate skipping, gallery capping, IoU re-attachment, and enrolment quality filtering.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-1` (merged at `6db3381`; post-review zero-norm/NaN admission & duplicate-student scoring hardening at `b2061f3`).
