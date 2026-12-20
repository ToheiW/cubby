use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::face_inference::{FaceInferenceError, FaceInferencePort, InferredFace};
use crate::face_matcher::{
    enrolment_gate_failure, evaluate_gallery_admission, find_best_iou_match,
    select_enrolment_face, EnrolmentRejectionReason, FaceBox, GalleryAdmission, GALLERY_CAP,
    MIN_REF_SCORE, MIN_REF_SHARPNESS, MIN_REF_WIDTH,
};
use crate::vault::{
    AddFaceRejectionInput, AddPhotoFaceReferenceInput, FaceCache, FaceReference, NormalizedFaceBox,
    PhotoTag, PhotoTagSource, StoreEnrolmentEmbeddingInput, UpsertPhotoTagInput, Vault, VaultError,
};

/// Preview of a single detected face on an enrolment portrait prior to committing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct EnrolmentCandidatePreview {
    pub index: usize,
    pub face_box: NormalizedFaceBox,
    pub pixel_width: f32,
    pub pixel_height: f32,
    pub score: f32,
    pub sharpness: f32,
    pub frontal: bool,
    pub passes_quality_gate: bool,
    pub rejection_reason: Option<EnrolmentRejectionReason>,
    pub feedback_message: Option<String>,
}

/// Result of inspecting a candidate enrolment portrait before saving it to a student's
/// **Reference Gallery**.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct EnrolmentImageInspection {
    pub source_path: String,
    pub model_id: String,
    pub image_width: u32,
    pub image_height: u32,
    pub recommended_face_index: Option<usize>,
    pub candidates: Vec<EnrolmentCandidatePreview>,
}

/// Input to commit a chosen face from an enrolment portrait into a student's **Reference Gallery**.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommitEnrolmentFaceReferenceInput {
    pub student_id: String,
    pub source_path: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub face_index: Option<usize>,
}

/// Outcome of committing an enrolment portrait reference.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommitEnrolmentFaceReferenceResult {
    pub reference: FaceReference,
    pub gallery_admission: GalleryAdmission,
    pub reset_activity_count: usize,
}

/// Input to accept a clear face suggestion chip, review queue candidate, or `Not listed` pick.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AcceptFaceMatchInput {
    pub photo_id: String,
    pub student_id: String,
    /// Optional device-local `FaceCache` face ID to match directly before falling back to IoU.
    #[serde(skip)]
    pub face_id: Option<String>,
    pub face_box: NormalizedFaceBox,
    pub source: PhotoTagSource,
    /// Optional rival candidates to reject for this `(photo_id, face_box)` (used by `Not listed`).
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub rejected_candidate_student_ids: Vec<String>,
}

/// Outcome of accepting a face match (never raises manual `photo_count`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AcceptFaceMatchResult {
    pub tag: PhotoTag,
    pub added_reference: Option<FaceReference>,
    pub gallery_admission: Option<GalleryAdmission>,
    pub rejected_count: usize,
    /// Whether admitting a new photo-backed reference triggered an activity analysis reset.
    #[serde(skip)]
    pub triggered_analysis_reset: bool,
}

/// Clear teacher-facing quality-gate feedback citing exact Photo Coverage thresholds.
pub fn format_enrolment_rejection_feedback(
    reason: EnrolmentRejectionReason,
    face: &InferredFace,
) -> String {
    match reason {
        EnrolmentRejectionReason::NotFrontal => {
            "Face is turned too far away — use a front-facing portrait.".to_string()
        }
        EnrolmentRejectionReason::TooSmall => format!(
            "Face is too small ({:.0}px wide; requires width ≥ {:.0}px).",
            face.pixel_width, MIN_REF_WIDTH
        ),
        EnrolmentRejectionReason::LowScore => format!(
            "Face confidence is too low ({:.2}; requires score ≥ {:.2}).",
            face.score, MIN_REF_SCORE
        ),
        EnrolmentRejectionReason::TooBlurry => format!(
            "Face is too blurry (sharpness {:.1}; requires sharpness ≥ {:.1}).",
            face.sharpness, MIN_REF_SHARPNESS
        ),
    }
}

/// Inspects a local image file for candidate enrolment faces and reports quality-gate outcomes.
pub fn inspect_enrolment_image(
    inference: &dyn FaceInferencePort,
    source_path: &Path,
) -> Result<EnrolmentImageInspection, VaultError> {
    if !source_path.is_file() {
        return Err(VaultError::Validation(format!(
            "Selected enrolment portrait does not exist: '{}'.",
            source_path.display()
        )));
    }
    let result = inference
        .detect_and_embed_enrolment(source_path)
        .map_err(map_inference_error)?;

    let matcher_candidates: Vec<_> = result
        .faces
        .iter()
        .map(InferredFace::to_enrolment_candidate)
        .collect();
    let recommended_face_index = select_enrolment_face(&matcher_candidates);

    let candidates = result
        .faces
        .iter()
        .enumerate()
        .map(|(index, face)| {
            let reason = enrolment_gate_failure(&face.to_enrolment_candidate());
            let feedback_message =
                reason.map(|r| format_enrolment_rejection_feedback(r, face));
            EnrolmentCandidatePreview {
                index,
                face_box: face.face_box,
                pixel_width: face.pixel_width,
                pixel_height: face.pixel_height,
                score: face.score,
                sharpness: face.sharpness,
                frontal: face.frontal,
                passes_quality_gate: reason.is_none(),
                rejection_reason: reason,
                feedback_message,
            }
        })
        .collect();

    Ok(EnrolmentImageInspection {
        source_path: source_path.to_string_lossy().into_owned(),
        model_id: result.model_id,
        image_width: result.image_width,
        image_height: result.image_height,
        recommended_face_index,
        candidates,
    })
}

/// Validates, copies, and caches an enrolment portrait into a consented student's
/// 20-slot **Reference Gallery**.
pub fn commit_enrolment_face_reference(
    vault: &mut Vault,
    cache: &mut FaceCache,
    inference: &dyn FaceInferencePort,
    input: CommitEnrolmentFaceReferenceInput,
) -> Result<CommitEnrolmentFaceReferenceResult, VaultError> {
    let student = vault.get_student(&input.student_id)?;
    if !student.face_consent {
        return Err(VaultError::Validation(format!(
            "Enable on-device face matching consent for '{}' before adding enrolment photos.",
            student.short_name
        )));
    }

    let existing_refs = vault.list_face_references_for_student(&student.id)?;
    if existing_refs.len() >= GALLERY_CAP {
        return Err(VaultError::Validation(format!(
            "{} already has the maximum of {GALLERY_CAP} Reference Gallery photos. Remove one before adding another.",
            student.short_name
        )));
    }

    let source_path = Path::new(&input.source_path);
    if !source_path.is_file() {
        return Err(VaultError::Validation(format!(
            "Selected enrolment portrait does not exist: '{}'.",
            source_path.display()
        )));
    }

    let inferred = inference
        .detect_and_embed_enrolment(source_path)
        .map_err(map_inference_error)?;

    if inferred.faces.is_empty() {
        return Err(VaultError::Validation(
            "No face detected in this photo. Choose a clear, front-facing portrait.".to_string(),
        ));
    }

    let chosen_index = match input.face_index {
        Some(idx) => {
            if idx >= inferred.faces.len() {
                return Err(VaultError::Validation(format!(
                    "Selected face index {idx} is out of range (detected {} face(s)).",
                    inferred.faces.len()
                )));
            }
            idx
        }
        None => {
            let matcher_candidates: Vec<_> = inferred
                .faces
                .iter()
                .map(InferredFace::to_enrolment_candidate)
                .collect();
            if let Some(best) = select_enrolment_face(&matcher_candidates) {
                best
            } else {
                // Report the specific quality gate failure from the largest detected face.
                let largest = inferred
                    .faces
                    .iter()
                    .max_by(|a, b| {
                        (a.pixel_width * a.pixel_height)
                            .total_cmp(&(b.pixel_width * b.pixel_height))
                    })
                    .expect("non-empty faces");
                let reason = enrolment_gate_failure(&largest.to_enrolment_candidate())
                    .unwrap_or(EnrolmentRejectionReason::LowScore);
                return Err(VaultError::Validation(format_enrolment_rejection_feedback(
                    reason, largest,
                )));
            }
        }
    };

    let chosen = &inferred.faces[chosen_index];
    if let Some(reason) = enrolment_gate_failure(&chosen.to_enrolment_candidate()) {
        return Err(VaultError::Validation(format_enrolment_rejection_feedback(
            reason, chosen,
        )));
    }

    if cache.has_incompatible_model_embeddings(&inferred.model_id)? {
        let _ = cache.reset_for_model_version(&inferred.model_id)?;
    }

    // Check near-duplicate and 20-slot gallery admission before copying the enrolment file.
    let existing_embeddings = cache.list_student_reference_embeddings_for_admission(
        vault,
        &student.id,
        None,
        &inferred.model_id,
    )?;
    match evaluate_gallery_admission(&chosen.embedding, &existing_embeddings) {
        GalleryAdmission::Admit => {}
        GalleryAdmission::SkipDuplicate => {
            return Err(VaultError::Validation(
                "This portrait looks nearly identical to an existing Reference Gallery photo. Try a different angle or lighting.".to_string(),
            ));
        }
        GalleryAdmission::SkipGalleryFull => {
            return Err(VaultError::Validation(format!(
                "{} already has the maximum of {GALLERY_CAP} Reference Gallery photos.",
                student.short_name
            )));
        }
        GalleryAdmission::SkipInvalidEmbedding => {
            return Err(VaultError::Validation(
                "CoreML produced an invalid face embedding for this portrait.".to_string(),
            ));
        }
    }

    let reference =
        vault.add_enrolment_face_reference_from_file(&student.id, source_path, chosen.face_box)?;

    let stored = match cache.store_enrolment_embedding(
        vault,
        StoreEnrolmentEmbeddingInput {
            face_reference_id: reference.id.clone(),
            model_id: inferred.model_id,
            embedding: chosen.embedding.clone(),
        },
    ) {
        Ok(stored) => stored,
        Err(err) => {
            // Roll back the synced reference + permanently unlink its enrolment copy on cache failure.
            let _ = vault.delete_face_reference(&reference.id);
            return Err(err);
        }
    };

    Ok(CommitEnrolmentFaceReferenceResult {
        reference,
        gallery_admission: stored.gallery_admission,
        reset_activity_count: stored.reset_activity_ids.len(),
    })
}

/// Accepts a clear face chip, review queue pick, or `Not listed` pick:
/// - Writes the face-bound **Photo Tag** with exact provenance (`face chip` / `review queue` /
///   `backfill`) and **never** raises manual `activity_rosters.photo_count`.
/// - Writes deduplicated IoU-keyed `face_rejections` for any `rejected_candidate_student_ids`.
/// - When the student has `face_consent == true`, matches the cached face by `face_id` first
///   (falling back to best IoU >= `IOU_MATCH`) and automatically appends a quality-gated,
///   non-duplicate (`< 0.97`) photo-backed **Reference Gallery** entry up to `GALLERY_CAP = 20`.
pub fn accept_face_match(
    vault: &mut Vault,
    cache: &mut FaceCache,
    input: AcceptFaceMatchInput,
) -> Result<AcceptFaceMatchResult, VaultError> {
    accept_face_match_with_optional_cache(vault, Some(cache), input)
}

/// Variant of [`accept_face_match`] that still writes the **Photo Tag** and deduplicated
/// rejections when no device-local [`FaceCache`] is attached yet (skipping Reference Gallery
/// auto-append).
pub fn accept_face_match_with_optional_cache(
    vault: &mut Vault,
    cache: Option<&mut FaceCache>,
    input: AcceptFaceMatchInput,
) -> Result<AcceptFaceMatchResult, VaultError> {
    input.face_box.validate()?;

    let tag = vault.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: input.photo_id.clone(),
        student_id: input.student_id.clone(),
        source: input.source,
        face_box: Some(input.face_box),
    })?;

    let mut rejected_count = 0usize;
    let mut seen_rejects = HashSet::new();
    for rejected_student_id in &input.rejected_candidate_student_ids {
        if rejected_student_id == &input.student_id {
            continue;
        }
        if seen_rejects.insert(rejected_student_id.clone()) {
            let _ = vault.add_face_rejection(AddFaceRejectionInput {
                photo_id: input.photo_id.clone(),
                student_id: rejected_student_id.clone(),
                face_box: input.face_box,
            })?;
            rejected_count += 1;
        }
    }

    let mut added_reference = None;
    let mut gallery_admission = None;
    let mut triggered_analysis_reset = false;

    if let Some(cache) = cache {
        let student = vault.get_student(&input.student_id)?;
        if student.face_consent {
            let cached_faces = cache.list_cached_photo_faces(&input.photo_id)?;
            let matched_face = input
                .face_id
                .as_deref()
                .and_then(|fid| cached_faces.iter().find(|f| f.id == fid))
                .or_else(|| {
                    let candidate_boxes: Vec<FaceBox> = cached_faces
                        .iter()
                        .map(|f| f.face_box.to_face_box())
                        .collect();
                    find_best_iou_match(input.face_box.to_face_box(), &candidate_boxes)
                        .map(|m| &cached_faces[m.detected_index])
                });

            if let Some(face) = matched_face {
                let passes_photo_ref_quality = face.frontal
                    && face.pixel_width.is_finite()
                    && face.pixel_width >= MIN_REF_WIDTH
                    && face.score.is_finite()
                    && face.score >= MIN_REF_SCORE
                    && face.sharpness.is_finite()
                    && face.sharpness >= MIN_REF_SHARPNESS;

                if passes_photo_ref_quality {
                    let admission = cache.evaluate_photo_reference_admission(
                        vault,
                        &student.id,
                        &face.embedding,
                        &face.model_id,
                    )?;
                    gallery_admission = Some(admission);

                    if admission == GalleryAdmission::Admit {
                        let new_ref = vault.add_photo_face_reference(AddPhotoFaceReferenceInput {
                            student_id: student.id.clone(),
                            photo_id: input.photo_id.clone(),
                            face_box: face.face_box,
                        })?;
                        cache.attach_photo_reference_link(&face.id, &student.id, &new_ref.id)?;
                        let reset = cache.on_photo_reference_added(
                            vault,
                            &student.id,
                            &new_ref.id,
                            &face.embedding,
                            &face.model_id,
                        )?;
                        triggered_analysis_reset = reset.triggered_analysis_reset;
                        added_reference = Some(new_ref);
                    }
                }
            }
        }
    }

    Ok(AcceptFaceMatchResult {
        tag,
        added_reference,
        gallery_admission,
        rejected_count,
        triggered_analysis_reset,
    })
}

pub(super) fn pick_face_matching_box(
    faces: &[InferredFace],
    target_box: NormalizedFaceBox,
) -> Option<&InferredFace> {
    if faces.is_empty() {
        return None;
    }
    let boxes: Vec<FaceBox> = faces.iter().map(|f| f.face_box.to_face_box()).collect();
    if let Some(best) = find_best_iou_match(target_box.to_face_box(), &boxes) {
        return Some(&faces[best.detected_index]);
    }
    if faces.len() == 1 {
        return Some(&faces[0]);
    }
    let matcher_candidates: Vec<_> = faces.iter().map(InferredFace::to_enrolment_candidate).collect();
    select_enrolment_face(&matcher_candidates)
        .map(|idx| &faces[idx])
        .or_else(|| faces.first())
}

pub(super) fn map_inference_error(err: FaceInferenceError) -> VaultError {
    match err {
        FaceInferenceError::UnreadableImage { message, .. } => {
            VaultError::Validation(format!("Could not read image: {message}"))
        }
        FaceInferenceError::WorkerUnavailable(msg)
        | FaceInferenceError::Protocol(msg)
        | FaceInferenceError::Io(msg) => VaultError::Validation(msg),
    }
}
