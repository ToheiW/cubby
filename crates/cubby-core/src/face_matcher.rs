//! Pure-Rust face-gallery cosine matcher and alignment geometry.
//!
//! Ports Photo Coverage's exact matching thresholds, reference gallery
//! deduplication/capping rules, IoU box re-attachment, 5-point alignment
//! geometry, frontal-pose check, sharpness scoring, and enrolment quality
//! gates so macOS and iPhone CoreML inference (`ADR-0019`) produce identical
//! suggestion chips, review-queue candidates, and gallery behavior.

use serde::{Deserialize, Serialize};

/// Minimum cosine similarity required for a candidate to be considered at all.
pub const FLOOR: f32 = 0.60;

/// Minimum lead over the best rival student required for a `ClearMatch` chip.
pub const MARGIN: f32 = 0.30;

/// Maximum number of reference embeddings retained per student's Reference Gallery.
pub const GALLERY_CAP: usize = 20;

/// Cosine similarity at or above which a candidate reference is treated as a
/// near-duplicate of an existing reference in the student's gallery.
pub const DUPLICATE_SIMILARITY: f32 = 0.97;

/// Minimum bounding-box Intersection-over-Union (IoU) used to match boxes for
/// rejections, dismissals, and re-analysis box re-attachment.
pub const IOU_MATCH: f32 = 0.5;

/// Minimum detected face width (in pixels) for an enrolment reference image.
pub const MIN_REF_WIDTH: f32 = 80.0;

/// Minimum detector confidence score for an enrolment reference image.
pub const MIN_REF_SCORE: f32 = 0.80;

/// Minimum Laplacian-variance sharpness score for an enrolment reference image.
pub const MIN_REF_SHARPNESS: f32 = 40.0;

/// Embedding dimensionality produced by SFace.
pub const EMBEDDING_DIM: usize = 128;

/// Aligned square crop side length (pixels) expected by SFace.
pub const ALIGNED_FACE_SIZE: u32 = 112;

/// Maximum number of ranked candidates returned for a review-queue face.
pub const MAX_REVIEW_CANDIDATES: usize = 3;

/// Standard SFace / ArcFace 112x112 5-point alignment template:
/// `[left_eye, right_eye, nose_tip, left_mouth, right_mouth]`.
pub const TEMPLATE: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];

/// Canonical `<detector>+<recognizer>` model identifier convention.
pub const DEFAULT_MODEL_ID: &str = "yunet_2023mar+sface_2021dec";

/// Formats a detector + recognizer pair into the canonical `model_id` string.
pub fn format_model_id(detector: &str, recognizer: &str) -> String {
    format!("{detector}+{recognizer}")
}

/// Returns `true` when two non-empty model identifiers match exactly.
/// Embeddings produced by different models must never be scored together.
pub fn models_compatible(a: &str, b: &str) -> bool {
    !a.is_empty() && a == b
}

/// Returns the L2-normalized unit vector of `v`, or `None` if `v` is empty,
/// has zero norm, or contains non-finite values.
pub fn l2_normalize(v: &[f32]) -> Option<Vec<f32>> {
    if v.is_empty() {
        return None;
    }
    let mut sum_sq = 0.0_f64;
    for &x in v {
        if !x.is_finite() {
            return None;
        }
        sum_sq += (x as f64) * (x as f64);
    }
    let norm = sum_sq.sqrt();
    if norm <= 0.0 || !norm.is_finite() {
        return None;
    }
    Some(v.iter().map(|&x| ((x as f64) / norm) as f32).collect())
}

/// Computes cosine similarity in `[-1.0, 1.0]` between two embedding slices.
/// Returns `0.0` if slices are empty, differ in length, contain non-finite
/// values, or have zero norm.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0_f64;
    let mut norm_a = 0.0_f64;
    let mut norm_b = 0.0_f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        if !x.is_finite() || !y.is_finite() {
            return 0.0;
        }
        let xf = x as f64;
        let yf = y as f64;
        dot += xf * yf;
        norm_a += xf * xf;
        norm_b += yf * yf;
    }
    let denom = (norm_a * norm_b).sqrt();
    if denom <= 0.0 || !denom.is_finite() {
        return 0.0;
    }
    (dot / denom).clamp(-1.0, 1.0) as f32
}

/// Axis-aligned face bounding box `(x, y, w, h)` in either normalized `[0, 1]`
/// or pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FaceBox {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn area(self) -> f32 {
        if self.is_valid() {
            self.w * self.h
        } else {
            0.0
        }
    }

    pub fn is_valid(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.w.is_finite()
            && self.h.is_finite()
            && self.w > 0.0
            && self.h > 0.0
    }
}

/// Result of matching an existing bounding box to a newly detected box by IoU.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoxReattachment {
    pub detected_index: usize,
    pub iou: f32,
}

/// Computes Intersection-over-Union (IoU) in `[0.0, 1.0]` for two boxes.
/// Returns `0.0` if either box has non-positive or non-finite dimensions.
pub fn bbox_iou(a: FaceBox, b: FaceBox) -> f32 {
    if !a.is_valid() || !b.is_valid() {
        return 0.0;
    }
    let ax1 = a.x as f64;
    let ay1 = a.y as f64;
    let ax2 = ax1 + a.w as f64;
    let ay2 = ay1 + a.h as f64;

    let bx1 = b.x as f64;
    let by1 = b.y as f64;
    let bx2 = bx1 + b.w as f64;
    let by2 = by1 + b.h as f64;

    let inter_w = (ax2.min(bx2) - ax1.max(bx1)).max(0.0);
    let inter_h = (ay2.min(by2) - ay1.max(by1)).max(0.0);
    let inter_area = inter_w * inter_h;
    if inter_area <= 0.0 {
        return 0.0;
    }

    let union_area = (a.w as f64 * a.h as f64) + (b.w as f64 * b.h as f64) - inter_area;
    if union_area <= 0.0 {
        return 0.0;
    }
    (inter_area / union_area).clamp(0.0, 1.0) as f32
}

/// Finds the highest-IoU candidate in `candidates` meeting `IOU_MATCH` (`0.5`).
pub fn find_best_iou_match(target: FaceBox, candidates: &[FaceBox]) -> Option<BoxReattachment> {
    let mut best: Option<BoxReattachment> = None;
    for (idx, &candidate) in candidates.iter().enumerate() {
        let iou = bbox_iou(target, candidate);
        if iou >= IOU_MATCH {
            let is_better = match best {
                None => true,
                Some(prev) => iou > prev.iou,
            };
            if is_better {
                best = Some(BoxReattachment {
                    detected_index: idx,
                    iou,
                });
            }
        }
    }
    best
}

/// Re-attaches existing face boxes to newly detected boxes after re-analysis
/// using greedy one-to-one matching in descending IoU order (requiring
/// `IoU >= IOU_MATCH`). Returns one `Option<BoxReattachment>` per existing box.
pub fn reattach_boxes_by_iou(
    existing_boxes: &[FaceBox],
    detected_boxes: &[FaceBox],
) -> Vec<Option<BoxReattachment>> {
    let mut pairs: Vec<(usize, usize, f32)> = Vec::new();
    for (ei, &existing) in existing_boxes.iter().enumerate() {
        for (di, &detected) in detected_boxes.iter().enumerate() {
            let iou = bbox_iou(existing, detected);
            if iou >= IOU_MATCH {
                pairs.push((ei, di, iou));
            }
        }
    }

    // Sort by descending IoU, then deterministic tie-break on (existing_idx, detected_idx).
    pairs.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
    });

    let mut assignments: Vec<Option<BoxReattachment>> = vec![None; existing_boxes.len()];
    let mut claimed_detected = vec![false; detected_boxes.len()];

    for (ei, di, iou) in pairs {
        if assignments[ei].is_none() && !claimed_detected[di] {
            assignments[ei] = Some(BoxReattachment {
                detected_index: di,
                iou,
            });
            claimed_detected[di] = true;
        }
    }

    assignments
}

/// Admission decision when considering a candidate embedding for a student's
/// Reference Gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum GalleryAdmission {
    Admit,
    SkipDuplicate,
    SkipGalleryFull,
    SkipInvalidEmbedding,
}

/// Returns `true` when `candidate` has cosine similarity `>= DUPLICATE_SIMILARITY`
/// (`0.97`) against any embedding already in `existing_gallery`.
pub fn is_near_duplicate<E: AsRef<[f32]>>(candidate: &[f32], existing_gallery: &[E]) -> bool {
    existing_gallery
        .iter()
        .any(|existing| cosine_similarity(candidate, existing.as_ref()) >= DUPLICATE_SIMILARITY)
}

/// Evaluates whether a candidate embedding should be admitted to a student's
/// Reference Gallery, enforcing `GALLERY_CAP` (`20`) and `DUPLICATE_SIMILARITY`
/// (`0.97`).
pub fn evaluate_gallery_admission<E: AsRef<[f32]>>(
    candidate: &[f32],
    existing_gallery: &[E],
) -> GalleryAdmission {
    if l2_normalize(candidate).is_none() {
        return GalleryAdmission::SkipInvalidEmbedding;
    }
    if existing_gallery.len() >= GALLERY_CAP {
        return GalleryAdmission::SkipGalleryFull;
    }
    if is_near_duplicate(candidate, existing_gallery) {
        return GalleryAdmission::SkipDuplicate;
    }
    GalleryAdmission::Admit
}

/// Filters `items` in order, keeping only non-duplicate entries (cosine
/// similarity `< DUPLICATE_SIMILARITY` against previously kept items) up to
/// `GALLERY_CAP` (`20`).
pub fn deduplicate_and_cap_gallery<T, F>(items: Vec<T>, embedding_of: F) -> Vec<T>
where
    F: Fn(&T) -> &[f32],
{
    let mut kept: Vec<T> = Vec::with_capacity(items.len().min(GALLERY_CAP));
    for item in items {
        if kept.len() >= GALLERY_CAP {
            break;
        }
        let emb = embedding_of(&item);
        let duplicate = kept
            .iter()
            .any(|prev| cosine_similarity(emb, embedding_of(prev)) >= DUPLICATE_SIMILARITY);
        if !duplicate {
            kept.push(item);
        }
    }
    kept
}

/// A rostered student's Reference Gallery embeddings for matching.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudentGallery {
    pub student_id: String,
    pub consented: bool,
    pub embeddings: Vec<Vec<f32>>,
}

/// A synced box-keyed rejection of a `(face_box, student_id)` pairing on a photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceRejection {
    pub student_id: String,
    pub face_box: FaceBox,
}

/// Per-photo suppression context applied before ranking candidates for a face.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MatchContext<'a> {
    pub already_tagged_student_ids: &'a [String],
    pub rejections: &'a [FaceRejection],
    pub dismissed_boxes: &'a [FaceBox],
}

/// A ranked candidate student with their maximum cosine similarity against the
/// query face embedding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MatchCandidate {
    pub student_id: String,
    pub score: f32,
}

/// Classification of a detected face against a photo activity's rostered,
/// consented students.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FaceClassification {
    /// Top candidate clears `FLOOR` (`0.60`) and beats the best rival student
    /// by at least `MARGIN` (`0.30`).
    ClearMatch {
        candidate: MatchCandidate,
        margin: f32,
    },
    /// At least one candidate clears `FLOOR` (`0.60`), but the lead over the
    /// best rival is smaller than `MARGIN` (`0.30`). Holds up to the top 3
    /// candidates ordered by descending score.
    ReviewQueue { candidates: Vec<MatchCandidate> },
    /// No eligible candidate reached `FLOOR` (`0.60`).
    BelowFloor,
    /// Face box matched a dismissed box on this photo via `IoU >= IOU_MATCH`.
    Dismissed,
}

/// Scores `query_embedding` against every eligible student in `galleries`
/// (consented, non-empty gallery, not already tagged, and not box-rejected via
/// `IoU >= IOU_MATCH`), using each student's maximum cosine similarity across
/// their Reference Gallery. Returns candidates sorted by descending score
/// (ties broken by ascending `student_id`).
pub fn score_against_gallery(
    face_box: FaceBox,
    query_embedding: &[f32],
    galleries: &[StudentGallery],
    context: &MatchContext<'_>,
) -> Vec<MatchCandidate> {
    let mut best_by_student: std::collections::BTreeMap<String, f32> =
        std::collections::BTreeMap::new();

    for gallery in galleries {
        if !gallery.consented || gallery.embeddings.is_empty() {
            continue;
        }
        if context
            .already_tagged_student_ids
            .iter()
            .any(|id| id == &gallery.student_id)
        {
            continue;
        }
        let is_rejected = context.rejections.iter().any(|rej| {
            rej.student_id == gallery.student_id && bbox_iou(face_box, rej.face_box) >= IOU_MATCH
        });
        if is_rejected {
            continue;
        }

        let best_score = gallery
            .embeddings
            .iter()
            .map(|emb| cosine_similarity(query_embedding, emb))
            .fold(f32::NEG_INFINITY, f32::max);

        if best_score.is_finite() {
            best_by_student
                .entry(gallery.student_id.clone())
                .and_modify(|existing| {
                    if best_score > *existing {
                        *existing = best_score;
                    }
                })
                .or_insert(best_score);
        }
    }

    let mut scored: Vec<MatchCandidate> = best_by_student
        .into_iter()
        .map(|(student_id, score)| MatchCandidate { student_id, score })
        .collect();

    scored.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.student_id.cmp(&b.student_id))
    });

    scored
}

/// Classifies an undecided face against rostered, consented students'
/// Reference Galleries, enforcing dismissal suppression (`IoU >= 0.5`),
/// already-tagged and box-rejected filtering, `FLOOR` (`0.60`), `MARGIN`
/// (`0.30`), and top-3 review-queue capping.
pub fn classify_face(
    face_box: FaceBox,
    query_embedding: &[f32],
    galleries: &[StudentGallery],
    context: &MatchContext<'_>,
) -> FaceClassification {
    if context
        .dismissed_boxes
        .iter()
        .any(|&dismissed| bbox_iou(face_box, dismissed) >= IOU_MATCH)
    {
        return FaceClassification::Dismissed;
    }

    let mut scored = score_against_gallery(face_box, query_embedding, galleries, context);
    let Some(top) = scored.first() else {
        return FaceClassification::BelowFloor;
    };

    if top.score < FLOOR {
        return FaceClassification::BelowFloor;
    }

    let rival_score = scored.get(1).map(|c| c.score).unwrap_or(0.0);
    let margin = top.score - rival_score;

    if margin >= MARGIN {
        FaceClassification::ClearMatch {
            candidate: scored.remove(0),
            margin,
        }
    } else {
        scored.truncate(MAX_REVIEW_CANDIDATES);
        FaceClassification::ReviewQueue { candidates: scored }
    }
}

/// 2D point `[x, y]`.
pub type Point2D = [f32; 2];

/// Five facial landmarks ordered `[left_eye, right_eye, nose_tip, left_mouth, right_mouth]`.
pub type Landmarks5 = [Point2D; 5];

/// Row-major 2x3 affine transformation matrix `[[a, b, tx], [c, d, ty]]`.
pub type Affine2x3 = [[f32; 3]; 2];

/// Applies a 2x3 affine transform to a 2D point.
pub fn apply_affine(m: &Affine2x3, p: Point2D) -> Point2D {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2],
    ]
}

/// Inverts a 2x3 affine matrix, returning `None` if singular or non-finite.
pub fn invert_affine_2x3(m: &Affine2x3) -> Option<Affine2x3> {
    let a = m[0][0] as f64;
    let b = m[0][1] as f64;
    let tx = m[0][2] as f64;
    let c = m[1][0] as f64;
    let d = m[1][1] as f64;
    let ty = m[1][2] as f64;

    let det = a * d - b * c;
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    let inv_det = 1.0 / det;
    let ia = d * inv_det;
    let ib = -b * inv_det;
    let ic = -c * inv_det;
    let id = a * inv_det;
    let itx = -(ia * tx + ib * ty);
    let ity = -(ic * tx + id * ty);

    Some([[ia as f32, ib as f32, itx as f32], [ic as f32, id as f32, ity as f32]])
}

/// Estimates the optimal orientation-preserving 2D similarity transform
/// (uniform scale, rotation, translation — 4 DOF, Umeyama closed form)
/// mapping `src` 5-point landmarks to `dst`. Returns `None` if `src` is
/// degenerate or contains non-finite coordinates.
pub fn estimate_similarity_transform(src: &Landmarks5, dst: &Landmarks5) -> Option<Affine2x3> {
    for i in 0..5 {
        if !src[i][0].is_finite()
            || !src[i][1].is_finite()
            || !dst[i][0].is_finite()
            || !dst[i][1].is_finite()
        {
            return None;
        }
    }

    let mut mean_sx = 0.0_f64;
    let mut mean_sy = 0.0_f64;
    let mut mean_dx = 0.0_f64;
    let mut mean_dy = 0.0_f64;
    for i in 0..5 {
        mean_sx += src[i][0] as f64;
        mean_sy += src[i][1] as f64;
        mean_dx += dst[i][0] as f64;
        mean_dy += dst[i][1] as f64;
    }
    mean_sx /= 5.0;
    mean_sy /= 5.0;
    mean_dx /= 5.0;
    mean_dy /= 5.0;

    let mut var_s = 0.0_f64;
    let mut num_a = 0.0_f64;
    let mut num_b = 0.0_f64;
    for i in 0..5 {
        let sx = src[i][0] as f64 - mean_sx;
        let sy = src[i][1] as f64 - mean_sy;
        let dx = dst[i][0] as f64 - mean_dx;
        let dy = dst[i][1] as f64 - mean_dy;

        var_s += sx * sx + sy * sy;
        num_a += sx * dx + sy * dy;
        num_b += sx * dy - sy * dx;
    }

    if var_s < 1e-12 || !var_s.is_finite() {
        return None;
    }

    let a = num_a / var_s;
    let b = num_b / var_s;
    if (a * a + b * b) < 1e-12 {
        return None;
    }

    let tx = mean_dx - (a * mean_sx - b * mean_sy);
    let ty = mean_dy - (b * mean_sx + a * mean_sy);

    Some([[a as f32, (-b) as f32, tx as f32], [b as f32, a as f32, ty as f32]])
}

/// Estimates the 2D similarity transform mapping detected 5-point landmarks
/// into the canonical 112x112 SFace alignment `TEMPLATE`.
pub fn align_transform_to_template(landmarks: &Landmarks5) -> Option<Affine2x3> {
    estimate_similarity_transform(landmarks, &TEMPLATE)
}

/// Warps an interleaved 8-bit RGB image (`src_w * src_h * 3` bytes) using the
/// forward 2x3 `affine` transform into a `dst_w x dst_h` RGB buffer with
/// bilinear interpolation (zero-padded out of bounds).
pub fn warp_affine_rgb_bilinear(
    src_rgb: &[u8],
    src_w: u32,
    src_h: u32,
    affine: &Affine2x3,
    dst_w: u32,
    dst_h: u32,
) -> Option<Vec<u8>> {
    let expected_src_len = (src_w as usize).checked_mul(src_h as usize)?.checked_mul(3)?;
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 || src_rgb.len() < expected_src_len {
        return None;
    }
    let inv = invert_affine_2x3(affine)?;
    let dst_len = (dst_w as usize).checked_mul(dst_h as usize)?.checked_mul(3)?;
    let mut out = vec![0_u8; dst_len];

    let max_sx = (src_w - 1) as f32;
    let max_sy = (src_h - 1) as f32;

    for dy in 0..dst_h {
        for dx in 0..dst_w {
            let [sx, sy] = apply_affine(&inv, [dx as f32, dy as f32]);
            if sx < 0.0 || sy < 0.0 || sx > max_sx || sy > max_sy {
                continue;
            }
            let x0 = sx.floor() as u32;
            let y0 = sy.floor() as u32;
            let x1 = (x0 + 1).min(src_w - 1);
            let y1 = (y0 + 1).min(src_h - 1);
            let fx = sx - x0 as f32;
            let fy = sy - y0 as f32;

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let i00 = ((y0 * src_w + x0) * 3) as usize;
            let i10 = ((y0 * src_w + x1) * 3) as usize;
            let i01 = ((y1 * src_w + x0) * 3) as usize;
            let i11 = ((y1 * src_w + x1) * 3) as usize;
            let dst_idx = ((dy * dst_w + dx) * 3) as usize;

            for c in 0..3 {
                let val = w00 * src_rgb[i00 + c] as f32
                    + w10 * src_rgb[i10 + c] as f32
                    + w01 * src_rgb[i01 + c] as f32
                    + w11 * src_rgb[i11 + c] as f32;
                out[dst_idx + c] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Some(out)
}

/// Checks whether 5 facial landmarks `[left_eye, right_eye, nose, left_mouth, right_mouth]`
/// represent a roughly frontal face suitable for enrolment and reliable recognition.
///
/// Validates non-degenerate inter-eye geometry, bounded head roll (`<= 25°`),
/// horizontal nose symmetry between the eyes (yaw), and vertical eye -> nose -> mouth
/// ordering (pitch).
pub fn is_frontal_pose(landmarks: &Landmarks5) -> bool {
    for &[x, y] in landmarks {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
    }

    let left_eye = landmarks[0];
    let right_eye = landmarks[1];
    let nose = landmarks[2];
    let left_mouth = landmarks[3];
    let right_mouth = landmarks[4];

    let dx = right_eye[0] - left_eye[0];
    let dy = right_eye[1] - left_eye[1];
    let eye_dist = dx.hypot(dy);
    if eye_dist < 1e-3 || dx <= 0.0 {
        return false;
    }

    // Roll check: eye line within ±25 degrees of horizontal.
    let roll_deg = dy.atan2(dx).to_degrees().abs();
    if roll_deg > 25.0 {
        return false;
    }

    // Local orthonormal frame aligned to the eye axis (u: left->right, v: downward).
    let ux = dx / eye_dist;
    let uy = dy / eye_dist;
    let vx = -uy;
    let vy = ux;

    // Yaw check: nose projection along eye axis must lie within [0.25, 0.75] of eye span.
    let nose_rel_x = nose[0] - left_eye[0];
    let nose_rel_y = nose[1] - left_eye[1];
    let nose_along_eyes = (nose_rel_x * ux + nose_rel_y * uy) / eye_dist;
    if !(0.25..=0.75).contains(&nose_along_eyes) {
        return false;
    }

    // Pitch check: nose strictly below eye midpoint and mouth midpoint strictly below nose.
    let eye_mid = [
        0.5 * (left_eye[0] + right_eye[0]),
        0.5 * (left_eye[1] + right_eye[1]),
    ];
    let mouth_mid = [
        0.5 * (left_mouth[0] + right_mouth[0]),
        0.5 * (left_mouth[1] + right_mouth[1]),
    ];

    let nose_below_eyes = ((nose[0] - eye_mid[0]) * vx + (nose[1] - eye_mid[1]) * vy) / eye_dist;
    let mouth_below_nose = ((mouth_mid[0] - nose[0]) * vx + (mouth_mid[1] - nose[1]) * vy) / eye_dist;

    (0.15..=1.20).contains(&nose_below_eyes) && (0.15..=1.20).contains(&mouth_below_nose)
}

/// Computes focus sharpness as the variance of the 4-neighbor discrete Laplacian
/// over an 8-bit grayscale (`luma`) buffer of size `width x height`.
/// Returns `0.0` for images smaller than 3x3 or under-sized buffers.
pub fn laplacian_variance(luma: &[u8], width: u32, height: u32) -> f32 {
    if width < 3 || height < 3 {
        return 0.0;
    }
    let w = width as usize;
    let h = height as usize;
    let Some(total) = w.checked_mul(h) else {
        return 0.0;
    };
    if luma.len() < total {
        return 0.0;
    }

    let count = ((w - 2) * (h - 2)) as f64;
    let mut sum = 0.0_f64;
    let mut sum_sq = 0.0_f64;

    for y in 1..(h - 1) {
        let row = y * w;
        let up = (y - 1) * w;
        let down = (y + 1) * w;
        for x in 1..(w - 1) {
            let center = luma[row + x] as f64;
            let lap = luma[row + x - 1] as f64
                + luma[row + x + 1] as f64
                + luma[up + x] as f64
                + luma[down + x] as f64
                - 4.0 * center;
            sum += lap;
            sum_sq += lap * lap;
        }
    }

    let mean = sum / count;
    let var = (sum_sq / count - mean * mean).max(0.0);
    var as f32
}

/// Computes focus sharpness (Laplacian variance) on an interleaved 8-bit RGB
/// image using BT.601 luma conversion.
pub fn laplacian_variance_rgb(rgb: &[u8], width: u32, height: u32) -> f32 {
    let Some(pixel_count) = (width as usize).checked_mul(height as usize) else {
        return 0.0;
    };
    let Some(expected_len) = pixel_count.checked_mul(3) else {
        return 0.0;
    };
    if rgb.len() < expected_len {
        return 0.0;
    }
    let luma: Vec<u8> = rgb[..expected_len]
        .chunks_exact(3)
        .map(|px| {
            let y = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
            y.round().clamp(0.0, 255.0) as u8
        })
        .collect();
    laplacian_variance(&luma, width, height)
}

/// Detected face metrics evaluated when selecting a face for student enrolment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrolmentFaceCandidate {
    pub face_box: FaceBox,
    pub pixel_width: f32,
    pub pixel_height: f32,
    pub score: f32,
    pub sharpness: f32,
    pub frontal: bool,
}

/// Specific quality gate failed by an enrolment face candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum EnrolmentRejectionReason {
    NotFrontal,
    TooSmall,
    LowScore,
    TooBlurry,
}

/// Returns the first quality gate failed by `candidate`, or `None` if it passes
/// all enrolment gates (`frontal`, `pixel_width >= MIN_REF_WIDTH`,
/// `score >= MIN_REF_SCORE`, `sharpness >= MIN_REF_SHARPNESS`).
pub fn enrolment_gate_failure(
    candidate: &EnrolmentFaceCandidate,
) -> Option<EnrolmentRejectionReason> {
    if !candidate.frontal {
        return Some(EnrolmentRejectionReason::NotFrontal);
    }
    if !candidate.pixel_width.is_finite()
        || !candidate.pixel_height.is_finite()
        || candidate.pixel_height <= 0.0
        || candidate.pixel_width < MIN_REF_WIDTH
    {
        return Some(EnrolmentRejectionReason::TooSmall);
    }
    if !candidate.score.is_finite() || candidate.score < MIN_REF_SCORE {
        return Some(EnrolmentRejectionReason::LowScore);
    }
    if !candidate.sharpness.is_finite() || candidate.sharpness < MIN_REF_SHARPNESS {
        return Some(EnrolmentRejectionReason::TooBlurry);
    }
    None
}

/// Returns `true` when `candidate` passes all enrolment quality gates.
pub fn is_enrolment_quality(candidate: &EnrolmentFaceCandidate) -> bool {
    enrolment_gate_failure(candidate).is_none()
}

/// Selects the index of the largest detected face (by pixel area
/// `pixel_width * pixel_height`, tie-broken by score descending then index)
/// passing all enrolment quality gates (`frontal`, width ≥ `80.0`, score ≥
/// `0.80`, sharpness ≥ `40.0`).
pub fn select_enrolment_face(candidates: &[EnrolmentFaceCandidate]) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| is_enrolment_quality(c))
        .max_by(|(idx_a, a), (idx_b, b)| {
            let area_a = a.pixel_width * a.pixel_height;
            let area_b = b.pixel_width * b.pixel_height;
            area_a
                .total_cmp(&area_b)
                .then_with(|| a.score.total_cmp(&b.score))
                .then_with(|| idx_b.cmp(idx_a))
        })
        .map(|(idx, _)| idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_vec_at_angle(theta: f32) -> Vec<f32> {
        vec![theta.cos(), theta.sin()]
    }

    fn unit_vec_with_cos(target_cos: f32) -> Vec<f32> {
        let sin = (1.0 - target_cos * target_cos).max(0.0).sqrt();
        vec![target_cos, sin]
    }

    #[test]
    fn constants_match_photo_coverage_spec() {
        assert!((FLOOR - 0.60).abs() < 1e-6);
        assert!((MARGIN - 0.30).abs() < 1e-6);
        assert_eq!(GALLERY_CAP, 20);
        assert!((DUPLICATE_SIMILARITY - 0.97).abs() < 1e-6);
        assert!((IOU_MATCH - 0.5).abs() < 1e-6);
        assert!((MIN_REF_WIDTH - 80.0).abs() < 1e-6);
        assert!((MIN_REF_SCORE - 0.80).abs() < 1e-6);
        assert!((MIN_REF_SHARPNESS - 40.0).abs() < 1e-6);
        assert_eq!(EMBEDDING_DIM, 128);
        assert_eq!(ALIGNED_FACE_SIZE, 112);
        assert_eq!(MAX_REVIEW_CANDIDATES, 3);

        // Standard SFace / ArcFace 112x112 5-point alignment template.
        assert_eq!(TEMPLATE.len(), 5);
        assert!((TEMPLATE[0][0] - 38.2946).abs() < 1e-4);
        assert!((TEMPLATE[0][1] - 51.6963).abs() < 1e-4);
        assert!((TEMPLATE[1][0] - 73.5318).abs() < 1e-4);
        assert!((TEMPLATE[1][1] - 51.5014).abs() < 1e-4);
        assert!((TEMPLATE[2][0] - 56.0252).abs() < 1e-4);
        assert!((TEMPLATE[2][1] - 71.7366).abs() < 1e-4);
        assert!((TEMPLATE[3][0] - 41.5493).abs() < 1e-4);
        assert!((TEMPLATE[3][1] - 92.3655).abs() < 1e-4);
        assert!((TEMPLATE[4][0] - 70.7299).abs() < 1e-4);
        assert!((TEMPLATE[4][1] - 92.2041).abs() < 1e-4);
    }

    #[test]
    fn model_id_convention_formats_and_checks_compatibility() {
        assert_eq!(
            format_model_id("yunet_2023mar", "sface_2021dec"),
            "yunet_2023mar+sface_2021dec"
        );
        assert_eq!(DEFAULT_MODEL_ID, "yunet_2023mar+sface_2021dec");
        assert!(models_compatible(DEFAULT_MODEL_ID, "yunet_2023mar+sface_2021dec"));
        assert!(!models_compatible(DEFAULT_MODEL_ID, "yunet_2023mar+sface_2024"));
        assert!(!models_compatible("", ""));
    }

    #[test]
    fn cosine_similarity_handles_identical_orthogonal_opposite_and_degenerate_vectors() {
        assert!((cosine_similarity(&[1.0, 0.0, 0.0], &[3.0, 0.0, 0.0]) - 1.0).abs() < 1e-6);
        assert!((cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]) - 0.0).abs() < 1e-6);
        assert!((cosine_similarity(&[1.0, 0.0], &[-2.0, 0.0]) - (-1.0)).abs() < 1e-6);
        assert!((cosine_similarity(&[3.0, 4.0], &[4.0, 3.0]) - 0.96).abs() < 1e-6);
        assert_eq!(cosine_similarity(&[], &[]), 0.0);
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[1.0]), 0.0);
        assert_eq!(cosine_similarity(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
        assert_eq!(cosine_similarity(&[f32::NAN, 1.0], &[1.0, 0.0]), 0.0);
    }

    #[test]
    fn l2_normalize_produces_unit_vector_and_rejects_zero() {
        let unit = l2_normalize(&[3.0, 4.0]).expect("unit vector");
        assert!((unit[0] - 0.6).abs() < 1e-6);
        assert!((unit[1] - 0.8).abs() < 1e-6);
        assert!(l2_normalize(&[0.0, 0.0]).is_none());
        assert!(l2_normalize(&[]).is_none());
    }

    #[test]
    fn bbox_iou_computes_exact_overlap_and_handles_degenerate_boxes() {
        let a = FaceBox::new(0.1, 0.1, 0.4, 0.4);
        assert!((bbox_iou(a, a) - 1.0).abs() < 1e-6);

        // Disjoint boxes
        let b = FaceBox::new(0.6, 0.6, 0.2, 0.2);
        assert_eq!(bbox_iou(a, b), 0.0);

        // Exact IoU = 0.5: [0,0,1,1] and [1/3,0,1,1] -> inter=2/3, union=4/3 => 0.5
        let left = FaceBox::new(0.0, 0.0, 1.0, 1.0);
        let shifted = FaceBox::new(1.0 / 3.0, 0.0, 1.0, 1.0);
        assert!((bbox_iou(left, shifted) - 0.5).abs() < 1e-5);

        // Degenerate / negative / NaN
        assert_eq!(bbox_iou(FaceBox::new(0.0, 0.0, 0.0, 1.0), left), 0.0);
        assert_eq!(bbox_iou(FaceBox::new(0.0, 0.0, -0.5, 1.0), left), 0.0);
        assert_eq!(bbox_iou(FaceBox::new(f32::NAN, 0.0, 1.0, 1.0), left), 0.0);
    }

    #[test]
    fn reattach_boxes_by_iou_is_greedy_one_to_one_and_enforces_iou_match_threshold() {
        let existing = vec![
            FaceBox::new(0.10, 0.10, 0.20, 0.20),
            FaceBox::new(0.12, 0.10, 0.20, 0.20),
            FaceBox::new(0.60, 0.60, 0.20, 0.20),
        ];
        let detected = vec![
            FaceBox::new(0.60, 0.60, 0.05, 0.05),
            FaceBox::new(0.10, 0.10, 0.20, 0.20),
        ];

        let reattached = reattach_boxes_by_iou(&existing, &detected);
        assert_eq!(reattached.len(), 3);
        let first = reattached[0].expect("existing[0] should attach to detected[1]");
        assert_eq!(first.detected_index, 1);
        assert!((first.iou - 1.0).abs() < 1e-6);
        assert!(
            reattached[1].is_none(),
            "detected[1] is already claimed by existing[0]"
        );
        assert!(reattached[2].is_none(), "IoU below 0.5 must not re-attach");
    }

    #[test]
    fn reattach_boxes_by_iou_accepts_exact_threshold_half() {
        // Exact binary IEEE-754 IoU == 0.5: area 0.5 contained inside area 1.0
        let existing = vec![FaceBox::new(0.0, 0.0, 0.5, 1.0)];
        let detected = vec![FaceBox::new(0.0, 0.0, 1.0, 1.0)];
        let reattached = reattach_boxes_by_iou(&existing, &detected);
        let matched = reattached[0].expect("IoU == 0.5 should re-attach");
        assert_eq!(matched.detected_index, 0);
        assert!((matched.iou - 0.5).abs() < 1e-6);
    }

    #[test]
    fn gallery_admission_skips_near_duplicates_at_or_above_097() {
        let existing = vec![vec![1.0_f32, 0.0]];

        // At/above DUPLICATE_SIMILARITY (0.97) -> SkipDuplicate
        let at_threshold = unit_vec_with_cos(0.9701);
        assert_eq!(
            evaluate_gallery_admission(&at_threshold, &existing),
            GalleryAdmission::SkipDuplicate
        );
        assert!(is_near_duplicate(&at_threshold, &existing));

        // Slightly below 0.97 -> Admit
        let below_threshold = unit_vec_with_cos(0.969);
        assert_eq!(
            evaluate_gallery_admission(&below_threshold, &existing),
            GalleryAdmission::Admit
        );
        assert!(!is_near_duplicate(&below_threshold, &existing));
    }

    #[test]
    fn gallery_admission_and_deduplicate_enforce_gallery_cap_of_20() {
        // 25 mutually well-separated unit vectors on the unit circle
        let candidates: Vec<(usize, Vec<f32>)> = (0..25)
            .map(|i| {
                let angle = (i as f32) * (std::f32::consts::TAU / 25.0);
                (i, unit_vec_at_angle(angle))
            })
            .collect();

        // Gallery with 19 items admits the 20th
        let nineteen: Vec<Vec<f32>> = candidates.iter().take(19).map(|(_, v)| v.clone()).collect();
        assert_eq!(
            evaluate_gallery_admission(&candidates[19].1, &nineteen),
            GalleryAdmission::Admit
        );

        // Gallery at GALLERY_CAP (20) refuses the 21st
        let twenty: Vec<Vec<f32>> = candidates.iter().take(20).map(|(_, v)| v.clone()).collect();
        assert_eq!(
            evaluate_gallery_admission(&candidates[20].1, &twenty),
            GalleryAdmission::SkipGalleryFull
        );

        // deduplicate_and_cap_gallery skips duplicates and caps at 20
        let mut with_dups = candidates.clone();
        with_dups.insert(1, (999, candidates[0].1.clone())); // duplicate of 0
        let kept = deduplicate_and_cap_gallery(with_dups, |(_, emb)| emb.as_slice());
        assert_eq!(kept.len(), GALLERY_CAP);
        assert!(kept.iter().all(|(id, _)| *id != 999));
        assert_eq!(kept[0].0, 0);
        assert_eq!(kept[19].0, 19);
    }

    #[test]
    fn classify_face_uses_max_similarity_per_student_and_ignores_unconsented() {
        let query = vec![1.0_f32, 0.0];
        let face_box = FaceBox::new(0.1, 0.1, 0.2, 0.2);
        let galleries = vec![
            StudentGallery {
                student_id: "unconsented".into(),
                consented: false,
                embeddings: vec![vec![1.0, 0.0]],
            },
            StudentGallery {
                student_id: "empty".into(),
                consented: true,
                embeddings: vec![],
            },
            StudentGallery {
                student_id: "leo".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.10), unit_vec_with_cos(0.92)],
            },
            StudentGallery {
                student_id: "mia".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.20)],
            },
        ];

        let decision = classify_face(face_box, &query, &galleries, &MatchContext::default());
        match decision {
            FaceClassification::ClearMatch { candidate, margin } => {
                assert_eq!(candidate.student_id, "leo");
                assert!((candidate.score - 0.92).abs() < 1e-4);
                assert!((margin - 0.72).abs() < 1e-4);
            }
            other => panic!("expected ClearMatch for leo, got {other:?}"),
        }
    }

    #[test]
    fn classify_face_enforces_floor_and_margin_boundaries() {
        let query = vec![1.0_f32, 0.0];
        let face_box = FaceBox::new(0.1, 0.1, 0.2, 0.2);
        let ctx = MatchContext::default();

        // Below FLOOR (0.599 < 0.60) -> BelowFloor
        let below_floor = vec![StudentGallery {
            student_id: "s1".into(),
            consented: true,
            embeddings: vec![unit_vec_with_cos(0.599)],
        }];
        assert_eq!(
            classify_face(face_box, &query, &below_floor, &ctx),
            FaceClassification::BelowFloor
        );

        // Above FLOOR with no rival -> ClearMatch
        let single_match = vec![StudentGallery {
            student_id: "s1".into(),
            consented: true,
            embeddings: vec![unit_vec_with_cos(0.601)],
        }];
        assert!(matches!(
            classify_face(face_box, &query, &single_match, &ctx),
            FaceClassification::ClearMatch { .. }
        ));

        // Exact margin >= 0.30 (0.91 vs 0.60 -> 0.31 >= 0.30) -> ClearMatch
        let clear_margin = vec![
            StudentGallery {
                student_id: "s1".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.91)],
            },
            StudentGallery {
                student_id: "s2".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.60)],
            },
        ];
        assert!(matches!(
            classify_face(face_box, &query, &clear_margin, &ctx),
            FaceClassification::ClearMatch { .. }
        ));

        // Margin below 0.30 (0.89 vs 0.60 -> 0.29 < 0.30) -> ReviewQueue
        let tight_margin = vec![
            StudentGallery {
                student_id: "s1".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.89)],
            },
            StudentGallery {
                student_id: "s2".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.60)],
            },
        ];
        assert!(matches!(
            classify_face(face_box, &query, &tight_margin, &ctx),
            FaceClassification::ReviewQueue { .. }
        ));

        // Rival below FLOOR (0.50) still blocks ClearMatch when 0.75 - 0.50 = 0.25 < 0.30
        let sub_floor_rival = vec![
            StudentGallery {
                student_id: "s1".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.75)],
            },
            StudentGallery {
                student_id: "s2".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.50)],
            },
        ];
        match classify_face(face_box, &query, &sub_floor_rival, &ctx) {
            FaceClassification::ReviewQueue { candidates } => {
                assert_eq!(candidates.len(), 2);
                assert_eq!(candidates[0].student_id, "s1");
                assert_eq!(candidates[1].student_id, "s2");
            }
            other => panic!("expected ReviewQueue, got {other:?}"),
        }
    }

    #[test]
    fn classify_face_orders_review_queue_and_caps_at_top_three() {
        let query = vec![1.0_f32, 0.0];
        let face_box = FaceBox::new(0.1, 0.1, 0.2, 0.2);
        let galleries = vec![
            StudentGallery {
                student_id: "s_low".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.61)],
            },
            StudentGallery {
                student_id: "s_mid".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.72)],
            },
            StudentGallery {
                student_id: "s_top".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.80)],
            },
            StudentGallery {
                student_id: "s_fourth".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.65)],
            },
            StudentGallery {
                student_id: "s_second".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.78)],
            },
        ];

        match classify_face(face_box, &query, &galleries, &MatchContext::default()) {
            FaceClassification::ReviewQueue { candidates } => {
                let ids: Vec<&str> = candidates.iter().map(|c| c.student_id.as_str()).collect();
                assert_eq!(ids, vec!["s_top", "s_second", "s_mid"]);
            }
            other => panic!("expected ReviewQueue with top 3, got {other:?}"),
        }
    }

    #[test]
    fn classify_face_filters_already_tagged_rejected_and_dismissed_via_iou() {
        let query = vec![1.0_f32, 0.0];
        let face_box = FaceBox::new(0.10, 0.10, 0.20, 0.20);
        let overlapping_box = FaceBox::new(0.11, 0.10, 0.20, 0.20); // IoU > 0.5
        let distant_box = FaceBox::new(0.70, 0.70, 0.20, 0.20); // IoU == 0.0

        let galleries = vec![
            StudentGallery {
                student_id: "alice".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.95)],
            },
            StudentGallery {
                student_id: "bob".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.88)],
            },
            StudentGallery {
                student_id: "carol".into(),
                consented: true,
                embeddings: vec![unit_vec_with_cos(0.20)],
            },
        ];

        // 1. Rejection on a distant box (IoU < 0.5) does NOT suppress alice
        let distant_reject = MatchContext {
            already_tagged_student_ids: &[],
            rejections: &[FaceRejection {
                student_id: "alice".into(),
                face_box: distant_box,
            }],
            dismissed_boxes: &[distant_box],
        };
        match classify_face(face_box, &query, &galleries, &distant_reject) {
            FaceClassification::ReviewQueue { candidates } => {
                assert_eq!(candidates[0].student_id, "alice");
            }
            other => panic!("expected alice to remain top candidate, got {other:?}"),
        }

        // 2. Rejection on an overlapping box (IoU >= 0.5) suppresses alice -> bob wins ClearMatch
        let overlapping_reject = MatchContext {
            already_tagged_student_ids: &[],
            rejections: &[FaceRejection {
                student_id: "alice".into(),
                face_box: overlapping_box,
            }],
            dismissed_boxes: &[],
        };
        match classify_face(face_box, &query, &galleries, &overlapping_reject) {
            FaceClassification::ClearMatch { candidate, .. } => {
                assert_eq!(candidate.student_id, "bob");
            }
            other => panic!("expected bob ClearMatch after alice rejected, got {other:?}"),
        }

        // 3. Already-tagged alice also suppresses alice -> bob wins ClearMatch
        let tagged_ids = vec!["alice".to_string()];
        let tagged_ctx = MatchContext {
            already_tagged_student_ids: &tagged_ids,
            rejections: &[],
            dismissed_boxes: &[],
        };
        match classify_face(face_box, &query, &galleries, &tagged_ctx) {
            FaceClassification::ClearMatch { candidate, .. } => {
                assert_eq!(candidate.student_id, "bob");
            }
            other => panic!("expected bob ClearMatch when alice already tagged, got {other:?}"),
        }

        // 4. Dismissed box with IoU >= 0.5 suppresses the entire face
        let dismissed_ctx = MatchContext {
            already_tagged_student_ids: &[],
            rejections: &[],
            dismissed_boxes: &[overlapping_box],
        };
        assert_eq!(
            classify_face(face_box, &query, &galleries, &dismissed_ctx),
            FaceClassification::Dismissed
        );
    }

    #[test]
    fn five_point_similarity_transform_recovers_scale_rotation_and_translation() {
        // Transform TEMPLATE by a known similarity (scale 2.0, rotate 30 deg, translate (120, 80))
        let scale = 2.0_f32;
        let angle = 30.0_f32.to_radians();
        let (sin_a, cos_a) = angle.sin_cos();
        let tx = 120.0_f32;
        let ty = 80.0_f32;

        let mut detected: Landmarks5 = [[0.0; 2]; 5];
        for (i, &[x, y]) in TEMPLATE.iter().enumerate() {
            detected[i] = [
                scale * (cos_a * x - sin_a * y) + tx,
                scale * (sin_a * x + cos_a * y) + ty,
            ];
        }

        let affine = align_transform_to_template(&detected).expect("valid similarity transform");
        for i in 0..5 {
            let mapped = apply_affine(&affine, detected[i]);
            assert!(
                (mapped[0] - TEMPLATE[i][0]).abs() < 1e-3,
                "x mismatch at landmark {i}: {} vs {}",
                mapped[0],
                TEMPLATE[i][0]
            );
            assert!(
                (mapped[1] - TEMPLATE[i][1]).abs() < 1e-3,
                "y mismatch at landmark {i}: {} vs {}",
                mapped[1],
                TEMPLATE[i][1]
            );
        }

        // Degenerate collapsed points return None
        assert!(align_transform_to_template(&[[10.0, 10.0]; 5]).is_none());

        // Inverse maps template back to detected
        let inv = invert_affine_2x3(&affine).expect("invertible");
        let roundtrip = apply_affine(&inv, TEMPLATE[2]);
        assert!((roundtrip[0] - detected[2][0]).abs() < 1e-3);
        assert!((roundtrip[1] - detected[2][1]).abs() < 1e-3);
    }

    #[test]
    fn warp_affine_rgb_bilinear_preserves_identity_image() {
        let w = 4_u32;
        let h = 4_u32;
        let mut src = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                src.push((x * 50) as u8);
                src.push((y * 50) as u8);
                src.push(128);
            }
        }
        let identity: Affine2x3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let warped = warp_affine_rgb_bilinear(&src, w, h, &identity, w, h).expect("warped");
        assert_eq!(warped, src);
    }

    #[test]
    fn frontal_pose_check_accepts_frontal_and_rejects_turned_rolled_or_inverted_faces() {
        // Canonical TEMPLATE is frontal
        assert!(is_frontal_pose(&TEMPLATE));

        // Mildly rolled (10 deg) frontal face still passes
        let mild_angle = 10.0_f32.to_radians();
        let (s, c) = mild_angle.sin_cos();
        let mild_rolled: Landmarks5 = TEMPLATE.map(|[x, y]| [c * x - s * y, s * x + c * y]);
        assert!(is_frontal_pose(&mild_rolled));

        // Strongly turned profile (nose shifted right next to right eye) fails
        let mut profile = TEMPLATE;
        profile[2][0] = TEMPLATE[1][0] - 1.0;
        assert!(!is_frontal_pose(&profile));

        // Heavily rolled (45 deg) fails
        let steep_angle = 45.0_f32.to_radians();
        let (s45, c45) = steep_angle.sin_cos();
        let steep_rolled: Landmarks5 =
            TEMPLATE.map(|[x, y]| [c45 * x - s45 * y, s45 * x + c45 * y]);
        assert!(!is_frontal_pose(&steep_rolled));

        // Inverted / nose above eyes fails
        let mut inverted = TEMPLATE;
        inverted[2][1] = 20.0;
        assert!(!is_frontal_pose(&inverted));

        // Degenerate zero eye distance fails
        assert!(!is_frontal_pose(&[[50.0, 50.0]; 5]));
    }

    #[test]
    fn laplacian_variance_scores_flat_blurry_low_and_crisp_edges_high() {
        // Uniform flat image -> 0.0
        let flat = vec![128_u8; 16 * 16];
        assert_eq!(laplacian_variance(&flat, 16, 16), 0.0);

        // Smooth linear gradient -> 0.0 (second derivative is zero)
        let mut gradient = Vec::with_capacity(16 * 16);
        for y in 0..16 {
            for x in 0..16 {
                gradient.push((x * 10 + y * 5) as u8);
            }
        }
        assert!(laplacian_variance(&gradient, 16, 16) < 1e-4);

        // High-contrast checkerboard -> high sharpness well above MIN_REF_SHARPNESS (40.0)
        let mut sharp = Vec::with_capacity(16 * 16);
        for y in 0..16 {
            for x in 0..16 {
                sharp.push(if (x + y) % 2 == 0 { 220 } else { 30 });
            }
        }
        let sharp_score = laplacian_variance(&sharp, 16, 16);
        assert!(
            sharp_score > MIN_REF_SHARPNESS,
            "expected sharp checkerboard > {MIN_REF_SHARPNESS}, got {sharp_score}"
        );

        // RGB wrapper matches grayscale on monochrome input
        let sharp_rgb: Vec<u8> = sharp.iter().flat_map(|&v| [v, v, v]).collect();
        assert!((laplacian_variance_rgb(&sharp_rgb, 16, 16) - sharp_score).abs() < 1e-2);

        // Too small (< 3x3) returns 0.0
        assert_eq!(laplacian_variance(&[0; 4], 2, 2), 0.0);
    }

    #[test]
    fn select_enrolment_face_filters_quality_gates_and_picks_largest_passing_face() {
        let candidates = vec![
            // 0: huge face, but NOT frontal -> rejected
            EnrolmentFaceCandidate {
                face_box: FaceBox::new(0.0, 0.0, 0.5, 0.5),
                pixel_width: 300.0,
                pixel_height: 300.0,
                score: 0.99,
                sharpness: 120.0,
                frontal: false,
            },
            // 1: too narrow (< MIN_REF_WIDTH = 80.0) -> rejected
            EnrolmentFaceCandidate {
                face_box: FaceBox::new(0.1, 0.1, 0.1, 0.1),
                pixel_width: 79.9,
                pixel_height: 90.0,
                score: 0.95,
                sharpness: 100.0,
                frontal: true,
            },
            // 2: low detector score (< MIN_REF_SCORE = 0.80) -> rejected
            EnrolmentFaceCandidate {
                face_box: FaceBox::new(0.2, 0.2, 0.3, 0.3),
                pixel_width: 200.0,
                pixel_height: 200.0,
                score: 0.79,
                sharpness: 100.0,
                frontal: true,
            },
            // 3: too blurry (< MIN_REF_SHARPNESS = 40.0) -> rejected
            EnrolmentFaceCandidate {
                face_box: FaceBox::new(0.2, 0.2, 0.3, 0.3),
                pixel_width: 220.0,
                pixel_height: 220.0,
                score: 0.95,
                sharpness: 39.9,
                frontal: true,
            },
            // 4: passes all gates at exact thresholds (80x80 = 6400)
            EnrolmentFaceCandidate {
                face_box: FaceBox::new(0.3, 0.3, 0.2, 0.2),
                pixel_width: 80.0,
                pixel_height: 80.0,
                score: 0.80,
                sharpness: 40.0,
                frontal: true,
            },
            // 5: passes all gates and is larger (150x160 = 24000) -> WINNER
            EnrolmentFaceCandidate {
                face_box: FaceBox::new(0.5, 0.2, 0.3, 0.3),
                pixel_width: 150.0,
                pixel_height: 160.0,
                score: 0.88,
                sharpness: 65.0,
                frontal: true,
            },
        ];

        assert_eq!(
            enrolment_gate_failure(&candidates[0]),
            Some(EnrolmentRejectionReason::NotFrontal)
        );
        assert_eq!(
            enrolment_gate_failure(&candidates[1]),
            Some(EnrolmentRejectionReason::TooSmall)
        );
        assert_eq!(
            enrolment_gate_failure(&candidates[2]),
            Some(EnrolmentRejectionReason::LowScore)
        );
        assert_eq!(
            enrolment_gate_failure(&candidates[3]),
            Some(EnrolmentRejectionReason::TooBlurry)
        );
        assert_eq!(enrolment_gate_failure(&candidates[4]), None);
        assert!(is_enrolment_quality(&candidates[4]));
        assert!(!is_enrolment_quality(&candidates[3]));

        assert_eq!(select_enrolment_face(&candidates), Some(5));
        assert_eq!(select_enrolment_face(&candidates[..4]), None);
    }

    #[test]
    fn evaluate_gallery_admission_rejects_zero_norm_and_nan_embeddings() {
        let existing: Vec<Vec<f32>> = vec![];
        assert_eq!(
            evaluate_gallery_admission(&[0.0, 0.0, 0.0], &existing),
            GalleryAdmission::SkipInvalidEmbedding
        );
        assert_eq!(
            evaluate_gallery_admission(&[f32::NAN, 1.0, 0.0], &existing),
            GalleryAdmission::SkipInvalidEmbedding
        );
        assert_eq!(
            evaluate_gallery_admission(&[], &existing),
            GalleryAdmission::SkipInvalidEmbedding
        );
    }

    #[test]
    fn score_against_gallery_merges_duplicate_student_entries_by_max_similarity() {
        let query = vec![1.0, 0.0, 0.0];
        let galleries = vec![
            StudentGallery {
                student_id: "s1".into(),
                consented: true,
                embeddings: vec![vec![0.5, 0.8660254, 0.0]],
            },
            StudentGallery {
                student_id: "s1".into(),
                consented: true,
                embeddings: vec![vec![0.95, 0.3122499, 0.0]],
            },
        ];
        let candidates = score_against_gallery(
            FaceBox::new(0.1, 0.1, 0.2, 0.2),
            &query,
            &galleries,
            &MatchContext::default(),
        );
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].student_id, "s1");
        assert!((candidates[0].score - 0.95).abs() < 1e-4);
    }
}
