//! On-device CoreML face analysis orchestrator, student enrolment workflow, and
//! background job coordinator (`ADR-0019`).
//!
//! Connects [`crate::face_inference::FaceInferencePort`], device-local
//! [`crate::vault::FaceCache`], pure-Rust [`crate::face_matcher`], and synced
//! [`crate::vault::Vault`] state while keeping all raw 128-d embeddings strictly
//! inside `FaceCache` outside the **Vault** folder.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::face_inference::{
    FaceInferenceError, FaceInferencePort, InferredFace, COREML_FACE_MODEL_ID,
};
use crate::face_matcher::{
    enrolment_gate_failure, evaluate_gallery_admission, find_best_iou_match,
    select_enrolment_face, EnrolmentRejectionReason, FaceBox, GalleryAdmission, GALLERY_CAP,
    MIN_REF_SCORE, MIN_REF_SHARPNESS, MIN_REF_WIDTH,
};
use crate::vault::{
    ActivityFaceEvaluation, ActivityFaceJobProgress, AddFaceRejectionInput,
    AddPhotoFaceReferenceInput, DetectedFaceObservation, FaceCache, FaceCachePurgeResult,
    FaceReference, LocalFaceJobStatus, NormalizedFaceBox, PhotoTag, PhotoTagSource,
    RecordPhotoAnalysisInput, StoreEnrolmentEmbeddingInput, UpsertLocalFaceJobInput,
    UpsertPhotoTagInput, Vault, VaultError,
};

/// Minimum interval between mid-run progress notifications emitted by [`FaceAnalysisCoordinator`].
/// Completion, pause, and failure notifications are always emitted immediately.
const PROGRESS_NOTIFY_THROTTLE: Duration = Duration::from_millis(1000);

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
}

/// Non-biometric face box overlay returned to the Desktop Lightbox (zero raw embeddings).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityPhotoFaceBox {
    pub face_id: String,
    pub photo_id: String,
    pub face_box: NormalizedFaceBox,
    pub score: f32,
    pub sharpness: f32,
    pub frontal: bool,
}

/// Unreadable image summary for a photo skipped during local CoreML analysis.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UnreadablePhotoInfo {
    pub photo_id: String,
    pub reason: String,
}

/// Complete non-biometric face-matching view state for a **Photo Activity**.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityFaceState {
    pub activity_id: String,
    pub eligible_for_analysis: bool,
    pub consented_student_count: usize,
    pub consented_with_references_count: usize,
    pub evaluation: ActivityFaceEvaluation,
    pub photo_faces: Vec<ActivityPhotoFaceBox>,
    pub unreadable_photos: Vec<UnreadablePhotoInfo>,
}

/// Result of stepping one photo in an activity face analysis job.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ActivityAnalysisStepOutcome {
    Ineligible,
    Paused,
    Completed,
    AnalysedPhoto {
        photo_id: String,
        detected_faces: usize,
        retained_faces: usize,
    },
    SkippedUnreadablePhoto {
        photo_id: String,
        reason: String,
    },
    Failed {
        message: String,
    },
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
/// - Writes IoU-keyed `face_rejections` for any `rejected_candidate_student_ids`.
/// - When the student has `face_consent == true`, automatically appends a high-quality,
///   non-duplicate (`< 0.97`) photo-backed **Reference Gallery** entry up to `GALLERY_CAP = 20`.
pub fn accept_face_match(
    vault: &mut Vault,
    cache: &mut FaceCache,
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

    let student = vault.get_student(&input.student_id)?;
    if student.face_consent {
        let existing_refs = vault.list_face_references_for_student(&student.id)?;
        let cached_faces = cache.list_cached_photo_faces(&input.photo_id)?;
        let candidate_boxes: Vec<FaceBox> = cached_faces
            .iter()
            .map(|f| f.face_box.to_face_box())
            .collect();

        if let Some(matched) = find_best_iou_match(input.face_box.to_face_box(), &candidate_boxes) {
            let face = &cached_faces[matched.detected_index];
            let passes_photo_ref_quality = face.frontal
                && face.pixel_width.is_finite()
                && face.pixel_width >= MIN_REF_WIDTH
                && face.score.is_finite()
                && face.score >= MIN_REF_SCORE
                && face.sharpness.is_finite()
                && face.sharpness >= MIN_REF_SHARPNESS;

            if passes_photo_ref_quality {
                if existing_refs.len() >= GALLERY_CAP {
                    gallery_admission = Some(GalleryAdmission::SkipGalleryFull);
                } else {
                    let existing_embeddings = cache.list_student_reference_embeddings_for_admission(
                        vault,
                        &student.id,
                        None,
                        &face.model_id,
                    )?;
                    let admission =
                        evaluate_gallery_admission(&face.embedding, &existing_embeddings);
                    gallery_admission = Some(admission);

                    if admission == GalleryAdmission::Admit {
                        let new_ref = vault.add_photo_face_reference(AddPhotoFaceReferenceInput {
                            student_id: student.id.clone(),
                            photo_id: input.photo_id.clone(),
                            face_box: face.face_box,
                        })?;
                        cache.attach_photo_reference_link(&face.id, &student.id, &new_ref.id)?;
                        let _ = cache.on_photo_reference_added(
                            vault,
                            &student.id,
                            &new_ref.id,
                            &face.embedding,
                            &face.model_id,
                        )?;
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
    })
}

/// Checks whether a **Photo Activity** meets strict on-device analysis gating:
/// `>= 1` rostered student with `face_consent == true` AND `>= 1` **Reference Gallery** entry.
pub fn activity_eligibility(
    vault: &Vault,
    activity_id: &str,
) -> Result<(bool, usize, usize), VaultError> {
    let consented_students = vault.list_consented_students_for_activity(activity_id)?;
    let refs = vault.list_face_references_for_activity_roster(activity_id)?;
    let students_with_refs: HashSet<&str> = refs.iter().map(|r| r.student_id.as_str()).collect();
    let eligible = !consented_students.is_empty() && !students_with_refs.is_empty();
    Ok((eligible, consented_students.len(), students_with_refs.len()))
}

/// Computes the full non-biometric face-matching state for a **Photo Activity** (suggestions,
/// top-3 review queue, job progress, Lightbox face boxes, and unreadable photo reasons).
pub fn get_activity_face_state(
    vault: &Vault,
    cache: &FaceCache,
    activity_id: &str,
    active_model_id: &str,
) -> Result<ActivityFaceState, VaultError> {
    let (eligible, consented_student_count, consented_with_references_count) =
        activity_eligibility(vault, activity_id)?;

    let evaluation = if cache.has_incompatible_model_embeddings(active_model_id)? {
        // Model upgrade pending rebuild: surface empty suggestions + pending progress without failing read.
        let job_progress = cache.derive_activity_job_progress(vault, activity_id, active_model_id)?;
        ActivityFaceEvaluation {
            activity_id: activity_id.to_string(),
            model_id: active_model_id.to_string(),
            consented_student_count,
            suggestions: Vec::new(),
            review_queue: Vec::new(),
            job_progress,
        }
    } else {
        cache.evaluate_activity_faces(vault, activity_id, active_model_id)?
    };

    let photos = vault.list_classroom_photos_for_activity(activity_id)?;
    let photo_ids: Vec<String> = photos.iter().map(|p| p.id.clone()).collect();
    let cached_faces_by_photo = cache.list_cached_photo_faces_by_photo(&photo_ids, false)?;
    let mut photo_faces = Vec::new();
    for photo in &photos {
        if let Some(faces) = cached_faces_by_photo.get(&photo.id) {
            for face in faces {
                if face.content_sha256 == photo.content_sha256 && face.model_id == active_model_id {
                    photo_faces.push(ActivityPhotoFaceBox {
                        face_id: face.id.clone(),
                        photo_id: face.photo_id.clone(),
                        face_box: face.face_box,
                        score: face.score,
                        sharpness: face.sharpness,
                        frontal: face.frontal,
                    });
                }
            }
        }
    }

    let unreadable_photos = cache
        .list_unreadable_photo_states_for_activity(vault, activity_id)?
        .into_iter()
        .filter_map(|state| {
            state.unreadable_reason.map(|reason| UnreadablePhotoInfo {
                photo_id: state.photo_id,
                reason,
            })
        })
        .collect();

    Ok(ActivityFaceState {
        activity_id: activity_id.to_string(),
        eligible_for_analysis: eligible,
        consented_student_count,
        consented_with_references_count,
        evaluation,
        photo_faces,
        unreadable_photos,
    })
}

/// Computes any missing local `FaceCache` embeddings for synced `face_references` pointers
/// belonging to opted-in students on `activity_id`'s roster.
pub fn hydrate_activity_reference_embeddings(
    vault: &mut Vault,
    cache: &mut FaceCache,
    inference: &dyn FaceInferencePort,
    activity_id: &str,
    model_id: &str,
) -> Result<usize, VaultError> {
    if cache.has_incompatible_model_embeddings(model_id)? {
        let _ = cache.reset_for_model_version(model_id)?;
    }

    let refs = vault.list_face_references_for_activity_roster(activity_id)?;
    let mut hydrated_count = 0usize;
    let mut hydrated_photos: HashSet<String> = HashSet::new();

    for fref in refs {
        if let Some(ref enrol_sha) = fref.enrolment_sha256 {
            let already_cached = cache
                .get_cached_enrolment_embedding(&fref.id)?
                .is_some_and(|cached| {
                    cached.content_sha256 == *enrol_sha && cached.model_id == model_id
                });
            if already_cached {
                continue;
            }
            let Some(enrol_path) = vault.resolve_face_enrolment_path(&fref.id)? else {
                continue;
            };
            let inferred = match inference.detect_and_embed_enrolment(&enrol_path) {
                Ok(res) => res,
                Err(FaceInferenceError::UnreadableImage { .. }) => continue,
                Err(err) => return Err(map_inference_error(err)),
            };
            if let Some(face) = pick_face_matching_box(&inferred.faces, fref.face_box) {
                cache.store_enrolment_embedding_for_hydration(
                    vault,
                    StoreEnrolmentEmbeddingInput {
                        face_reference_id: fref.id.clone(),
                        model_id: inferred.model_id,
                        embedding: face.embedding.clone(),
                    },
                )?;
                hydrated_count += 1;
            }
        } else if let Some(ref photo_id) = fref.photo_id {
            if hydrated_photos.contains(photo_id) {
                continue;
            }
            let Ok(photo) = vault.get_classroom_photo(photo_id) else {
                continue;
            };
            if let Some(matching_face_id) = cache.find_best_cached_photo_reference_face_id(
                photo_id,
                &photo.content_sha256,
                fref.face_box,
                Some(model_id),
            )? {
                if !cache.has_photo_reference_link(&fref.id)? {
                    cache.attach_photo_reference_link(
                        &matching_face_id,
                        &fref.student_id,
                        &fref.id,
                    )?;
                }
                continue;
            }
            let Some(photo_path) = vault.resolve_classroom_photo_path(photo_id)? else {
                continue;
            };
            hydrated_photos.insert(photo_id.clone());
            match inference.detect_and_embed_photo(&photo_path) {
                Ok(res) => {
                    let observations: Vec<DetectedFaceObservation> = res
                        .faces
                        .iter()
                        .map(InferredFace::to_detected_face_observation)
                        .collect();
                    let _ = cache.record_photo_analysis(
                        vault,
                        RecordPhotoAnalysisInput {
                            photo_id: photo_id.clone(),
                            model_id: res.model_id,
                            faces: observations,
                        },
                    )?;
                    hydrated_count += 1;
                }
                Err(FaceInferenceError::UnreadableImage { .. }) => continue,
                Err(err) => return Err(map_inference_error(err)),
            }
        }
    }

    Ok(hydrated_count)
}

/// Runs one resumable step of local CoreML analysis for `activity_id` synchronously.
///
/// Respects strict consent/reference gating, pauses cleanly when `local_face_jobs.status == Paused`,
/// checkpoints `cursor_photo_id` per photo, and records `unreadable_reason` on decode failures.
pub fn step_activity_face_analysis(
    vault: &mut Vault,
    cache: &mut FaceCache,
    inference: &dyn FaceInferencePort,
    activity_id: &str,
) -> Result<ActivityAnalysisStepOutcome, VaultError> {
    let (eligible, _, _) = activity_eligibility(vault, activity_id)?;
    if !eligible {
        return Ok(ActivityAnalysisStepOutcome::Ineligible);
    }

    if let Some(job) = cache.get_local_face_job(activity_id)? {
        if job.status == LocalFaceJobStatus::Paused {
            return Ok(ActivityAnalysisStepOutcome::Paused);
        }
    }

    let model_id = match inference.model_id() {
        Ok(id) => id,
        Err(err) => {
            let msg = err.to_string();
            let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                activity_id: activity_id.to_string(),
                status: LocalFaceJobStatus::Failed,
                cursor_photo_id: cache
                    .get_local_face_job(activity_id)
                    .ok()
                    .flatten()
                    .and_then(|j| j.cursor_photo_id),
                message: Some(msg.clone()),
            });
            return Ok(ActivityAnalysisStepOutcome::Failed { message: msg });
        }
    };

    if cache.has_incompatible_model_embeddings(&model_id)? {
        let _ = cache.reset_for_model_version(&model_id)?;
    }

    hydrate_activity_reference_embeddings(vault, cache, inference, activity_id, &model_id)?;

    let progress = cache.derive_activity_job_progress(vault, activity_id, &model_id)?;
    let Some(photo_id) = progress.next_photo_id else {
        let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
            activity_id: activity_id.to_string(),
            status: LocalFaceJobStatus::Completed,
            cursor_photo_id: None,
            message: None,
        })?;
        return Ok(ActivityAnalysisStepOutcome::Completed);
    };

    let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
        activity_id: activity_id.to_string(),
        status: LocalFaceJobStatus::Running,
        cursor_photo_id: Some(photo_id.clone()),
        message: None,
    })?;

    let photo_path = match vault.resolve_classroom_photo_path(&photo_id)? {
        Some(path) => path,
        None => {
            let reason = "file_not_found: Classroom photo file is missing on disk.".to_string();
            let _ = cache.mark_photo_unreadable(vault, &photo_id, Some(&model_id), &reason)?;
            checkpoint_after_photo(vault, cache, activity_id, &photo_id, &model_id, false)?;
            return Ok(ActivityAnalysisStepOutcome::SkippedUnreadablePhoto { photo_id, reason });
        }
    };

    match inference.detect_and_embed_photo(&photo_path) {
        Ok(res) => {
            let observations: Vec<DetectedFaceObservation> = res
                .faces
                .iter()
                .map(InferredFace::to_detected_face_observation)
                .collect();
            let recorded = cache.record_photo_analysis(
                vault,
                RecordPhotoAnalysisInput {
                    photo_id: photo_id.clone(),
                    model_id: res.model_id,
                    faces: observations,
                },
            )?;
            checkpoint_after_photo(vault, cache, activity_id, &photo_id, &model_id, false)?;
            Ok(ActivityAnalysisStepOutcome::AnalysedPhoto {
                photo_id,
                detected_faces: recorded.detected_face_count,
                retained_faces: recorded.retained_face_count,
            })
        }
        Err(err) => {
            if let Some(reason) = err.unreadable_reason() {
                let _ = cache.mark_photo_unreadable(vault, &photo_id, Some(&model_id), &reason)?;
                checkpoint_after_photo(vault, cache, activity_id, &photo_id, &model_id, false)?;
                Ok(ActivityAnalysisStepOutcome::SkippedUnreadablePhoto { photo_id, reason })
            } else {
                let msg = err.to_string();
                let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                    activity_id: activity_id.to_string(),
                    status: LocalFaceJobStatus::Failed,
                    cursor_photo_id: Some(photo_id),
                    message: Some(msg.clone()),
                })?;
                Ok(ActivityAnalysisStepOutcome::Failed { message: msg })
            }
        }
    }
}

/// Runs analysis steps for `activity_id` until complete, paused, ineligible, or failed.
pub fn run_activity_face_analysis_sync(
    vault: &mut Vault,
    cache: &mut FaceCache,
    inference: &dyn FaceInferencePort,
    activity_id: &str,
) -> Result<ActivityFaceJobProgress, VaultError> {
    let model_id = inference
        .model_id()
        .unwrap_or_else(|_| COREML_FACE_MODEL_ID.to_string());
    loop {
        match step_activity_face_analysis(vault, cache, inference, activity_id)? {
            ActivityAnalysisStepOutcome::AnalysedPhoto { .. }
            | ActivityAnalysisStepOutcome::SkippedUnreadablePhoto { .. } => continue,
            ActivityAnalysisStepOutcome::Completed
            | ActivityAnalysisStepOutcome::Paused
            | ActivityAnalysisStepOutcome::Ineligible
            | ActivityAnalysisStepOutcome::Failed { .. } => break,
        }
    }
    cache.derive_activity_job_progress(vault, activity_id, &model_id)
}

/// Pauses analysis for `activity_id`, preserving its latest `cursor_photo_id`.
pub fn pause_activity_face_job(
    cache: &mut FaceCache,
    activity_id: &str,
) -> Result<ActivityFaceJobProgress, VaultError> {
    let existing = cache.get_local_face_job(activity_id)?;
    let cursor = existing.and_then(|j| j.cursor_photo_id);
    let job = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
        activity_id: activity_id.to_string(),
        status: LocalFaceJobStatus::Paused,
        cursor_photo_id: cursor,
        message: Some("Paused by user".to_string()),
    })?;
    Ok(ActivityFaceJobProgress {
        activity_id: activity_id.to_string(),
        job: Some(job),
        total_photos: 0,
        analysed_photos: 0,
        unreadable_photos: 0,
        pending_photos: 0,
        stale_model_photos: 0,
        completed_photos: 0,
        next_photo_id: None,
    })
}

/// Runs a post-sync / external-DB-update hygiene pass on `FaceCache`.
pub fn reconcile_face_cache(
    vault: &Vault,
    cache: &mut FaceCache,
) -> Result<FaceCachePurgeResult, VaultError> {
    cache.reconcile_post_sync(vault)
}

fn checkpoint_after_photo(
    vault: &Vault,
    cache: &mut FaceCache,
    activity_id: &str,
    processed_photo_id: &str,
    model_id: &str,
    pause_requested: bool,
) -> Result<bool, VaultError> {
    let progress = cache.derive_activity_job_progress(vault, activity_id, model_id)?;
    if progress.next_photo_id.is_none() {
        let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
            activity_id: activity_id.to_string(),
            status: LocalFaceJobStatus::Completed,
            cursor_photo_id: None,
            message: None,
        })?;
        return Ok(true);
    }

    let current_paused = pause_requested
        || cache
            .get_local_face_job(activity_id)?
            .is_some_and(|j| j.status == LocalFaceJobStatus::Paused);

    let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
        activity_id: activity_id.to_string(),
        status: if current_paused {
            LocalFaceJobStatus::Paused
        } else {
            LocalFaceJobStatus::Running
        },
        cursor_photo_id: Some(processed_photo_id.to_string()),
        message: if current_paused {
            Some("Paused by user".to_string())
        } else {
            None
        },
    })?;
    Ok(false)
}

fn pick_face_matching_box(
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

fn map_inference_error(err: FaceInferenceError) -> VaultError {
    match err {
        FaceInferenceError::UnreadableImage { message, .. } => {
            VaultError::Validation(format!("Could not read image: {message}"))
        }
        FaceInferenceError::WorkerUnavailable(msg)
        | FaceInferenceError::Protocol(msg)
        | FaceInferenceError::Io(msg) => VaultError::Validation(msg),
    }
}

/// Optional callback invoked (throttled) whenever a background activity analysis job
/// advances, pauses, completes, or fails. Argument is `activity_id`.
pub type FaceProgressCallback = Arc<dyn Fn(String) + Send + Sync>;

struct ActiveWorkerSlot {
    activity_id: String,
    pause_flag: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

/// Background off-main-thread coordinator for resumable desktop CoreML face analysis.
///
/// Guarantees:
/// - Never scans the entire Vault on launch; runs only on explicit `start_or_resume`.
/// - Strictly gated on ≥1 consented rostered student with ≥1 Reference Gallery entry.
/// - Releases the `Vault` mutex during CoreML inference calls so UI queries/mutations never block.
/// - Checkpoints `cursor_photo_id` after every photo and honours `pause` / `stop_all` cleanly.
pub struct FaceAnalysisCoordinator {
    generation: Arc<AtomicU64>,
    worker: Mutex<Option<ActiveWorkerSlot>>,
    on_progress: Mutex<Option<FaceProgressCallback>>,
}

impl Default for FaceAnalysisCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl FaceAnalysisCoordinator {
    pub fn new() -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(0)),
            worker: Mutex::new(None),
            on_progress: Mutex::new(None),
        }
    }

    pub fn set_progress_callback(&self, cb: Option<FaceProgressCallback>) {
        if let Ok(mut guard) = self.on_progress.lock() {
            *guard = cb;
        }
    }

    fn emit_progress(&self, activity_id: &str) {
        let cb = self.on_progress.lock().ok().and_then(|g| g.clone());
        if let Some(callback) = cb {
            callback(activity_id.to_string());
        }
    }

    /// Stops any active background worker (called on Vault switch or session drop).
    pub fn stop_all(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let prev = self.worker.lock().ok().and_then(|mut g| g.take());
        if let Some(mut slot) = prev {
            slot.cancel_flag.store(true, Ordering::SeqCst);
            if let Some(handle) = slot.handle.take() {
                let _ = handle.join();
            }
        }
    }

    /// Pauses an active or pending analysis job for `activity_id`, preserving its cursor.
    pub fn pause(
        &self,
        vault_mutex: &Arc<Mutex<Option<Vault>>>,
        activity_id: &str,
    ) -> Result<ActivityFaceState, VaultError> {
        if let Ok(guard) = self.worker.lock() {
            if let Some(ref slot) = *guard {
                if slot.activity_id == activity_id {
                    slot.pause_flag.store(true, Ordering::SeqCst);
                }
            }
        }

        let state = {
            let guard = vault_mutex.lock().map_err(|_| VaultError::LockPoisoned)?;
            let vault = guard.as_ref().ok_or(VaultError::NoActiveVault)?;
            let cache_arc = vault.face_cache().ok_or_else(|| {
                VaultError::Validation("Device-local FaceCache is not initialized.".to_string())
            })?;
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let _ = pause_activity_face_job(&mut cache, activity_id)?;
            let model_id = cache
                .active_model_id()?
                .unwrap_or_else(|| COREML_FACE_MODEL_ID.to_string());
            get_activity_face_state(vault, &cache, activity_id, &model_id)?
        };
        self.emit_progress(activity_id);
        Ok(state)
    }

    /// Starts or resumes off-main-thread analysis for `activity_id` when eligible.
    ///
    /// Returns the immediate [`ActivityFaceState`] without blocking on CoreML inference.
    pub fn start_or_resume(
        &self,
        vault_mutex: Arc<Mutex<Option<Vault>>>,
        inference: Arc<dyn FaceInferencePort>,
        activity_id: &str,
    ) -> Result<ActivityFaceState, VaultError> {
        let model_id = inference
            .model_id()
            .unwrap_or_else(|_| COREML_FACE_MODEL_ID.to_string());

        // Check eligibility & pending work synchronously under a brief lock.
        let (eligible, has_pending, initial_state) = {
            let guard = vault_mutex.lock().map_err(|_| VaultError::LockPoisoned)?;
            let vault = guard.as_ref().ok_or(VaultError::NoActiveVault)?;
            let cache_arc = vault.face_cache().ok_or_else(|| {
                VaultError::Validation("Device-local FaceCache is not initialized.".to_string())
            })?;
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let (eligible, _, _) = activity_eligibility(vault, activity_id)?;
            if !eligible {
                let state = get_activity_face_state(vault, &cache, activity_id, &model_id)?;
                return Ok(state);
            }

            if cache.has_incompatible_model_embeddings(&model_id)? {
                let _ = cache.reset_for_model_version(&model_id)?;
            }

            let progress = cache.derive_activity_job_progress(vault, activity_id, &model_id)?;
            let has_pending = progress.next_photo_id.is_some();
            if has_pending {
                let cursor = progress.job.and_then(|j| j.cursor_photo_id);
                let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                    activity_id: activity_id.to_string(),
                    status: LocalFaceJobStatus::Running,
                    cursor_photo_id: cursor,
                    message: None,
                })?;
            } else {
                let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                    activity_id: activity_id.to_string(),
                    status: LocalFaceJobStatus::Completed,
                    cursor_photo_id: None,
                    message: None,
                })?;
            }
            let state = get_activity_face_state(vault, &cache, activity_id, &model_id)?;
            (eligible, has_pending, state)
        };

        if !eligible || !has_pending {
            return Ok(initial_state);
        }

        // If a worker is already running for this exact activity and not paused/cancelled, keep it.
        {
            let mut guard = self.worker.lock().map_err(|_| VaultError::LockPoisoned)?;
            if let Some(ref slot) = *guard {
                let still_running = slot
                    .handle
                    .as_ref()
                    .is_some_and(|h| !h.is_finished());
                if still_running
                    && slot.activity_id == activity_id
                    && !slot.pause_flag.load(Ordering::SeqCst)
                    && !slot.cancel_flag.load(Ordering::SeqCst)
                {
                    return Ok(initial_state);
                }
            }
            // Cancel any previous worker for another activity or finished slot.
            if let Some(mut old) = guard.take() {
                old.cancel_flag.store(true, Ordering::SeqCst);
                if let Some(handle) = old.handle.take() {
                    drop(guard);
                    let _ = handle.join();
                    guard = self.worker.lock().map_err(|_| VaultError::LockPoisoned)?;
                }
            }

            let my_gen = self.generation.load(Ordering::SeqCst);
            let generation_ref = Arc::clone(&self.generation);
            let pause_flag = Arc::new(AtomicBool::new(false));
            let cancel_flag = Arc::new(AtomicBool::new(false));
            let pause_clone = Arc::clone(&pause_flag);
            let cancel_clone = Arc::clone(&cancel_flag);
            let activity_owned = activity_id.to_string();
            let cb_opt = self.on_progress.lock().ok().and_then(|g| g.clone());

            let handle = thread::Builder::new()
                .name(format!("cubby-face-analysis-{}", &activity_owned[..activity_owned.len().min(8)]))
                .spawn(move || {
                    run_background_worker_loop(
                        vault_mutex,
                        inference,
                        activity_owned,
                        my_gen,
                        generation_ref,
                        pause_clone,
                        cancel_clone,
                        cb_opt,
                    );
                })
                .map_err(|err| {
                    VaultError::Validation(format!(
                        "Failed to spawn background face analysis thread: {err}"
                    ))
                })?;

            *guard = Some(ActiveWorkerSlot {
                activity_id: activity_id.to_string(),
                pause_flag,
                cancel_flag,
                handle: Some(handle),
            });
        }

        Ok(initial_state)
    }
}

impl Drop for FaceAnalysisCoordinator {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_background_worker_loop(
    vault_mutex: Arc<Mutex<Option<Vault>>>,
    inference: Arc<dyn FaceInferencePort>,
    activity_id: String,
    expected_gen: u64,
    generation: Arc<AtomicU64>,
    pause_flag: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
    on_progress: Option<FaceProgressCallback>,
) {
    let notify = |act_id: &str| {
        if let Some(ref cb) = on_progress {
            cb(act_id.to_string());
        }
    };

    let model_id = match inference.model_id() {
        Ok(id) => id,
        Err(err) => {
            record_worker_failure(&vault_mutex, &activity_id, &err.to_string());
            notify(&activity_id);
            return;
        }
    };

    // Phase 1: Hydrate any missing reference embeddings off-lock.
    if let Err(err) = hydrate_references_unlocked(
        &vault_mutex,
        inference.as_ref(),
        &activity_id,
        &model_id,
        expected_gen,
        &generation,
        &pause_flag,
        &cancel_flag,
    ) {
        record_worker_failure(&vault_mutex, &activity_id, &err.to_string());
        notify(&activity_id);
        return;
    }

    let mut last_notify = Instant::now() - PROGRESS_NOTIFY_THROTTLE;

    // Phase 2: Snapshot the pending photo queue and prebuild the activity's StudentGallery once
    // (avoiding per-photo O(P) progress scans and repeated gallery rebuilds from SQLite).
    // Re-check at the end of the queue in case new photos were imported while running.
    loop {
        if cancel_flag.load(Ordering::SeqCst) || generation.load(Ordering::SeqCst) != expected_gen {
            return;
        }
        if pause_flag.load(Ordering::SeqCst) {
            notify(&activity_id);
            return;
        }

        let batch: Option<(Vec<(String, Option<PathBuf>)>, Vec<crate::face_matcher::StudentGallery>)> = {
            let Ok(guard) = vault_mutex.lock() else {
                return;
            };
            let Some(vault) = guard.as_ref() else {
                return;
            };
            let Some(cache_arc) = vault.face_cache() else {
                return;
            };
            let Ok(mut cache) = cache_arc.lock() else {
                return;
            };

            let Ok((eligible, _, _)) = activity_eligibility(vault, &activity_id) else {
                return;
            };
            if !eligible {
                return;
            }
            if cache
                .get_local_face_job(&activity_id)
                .ok()
                .flatten()
                .is_some_and(|j| j.status == LocalFaceJobStatus::Paused)
            {
                return;
            }

            let Ok((_, pending_ids)) = cache.derive_activity_job_progress_and_pending_ids(
                vault,
                &activity_id,
                &model_id,
            ) else {
                return;
            };
            if pending_ids.is_empty() {
                let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                    activity_id: activity_id.clone(),
                    status: LocalFaceJobStatus::Completed,
                    cursor_photo_id: None,
                    message: None,
                });
                None
            } else {
                let galleries = cache
                    .build_activity_galleries_strict(vault, &activity_id, &model_id)
                    .unwrap_or_default();
                let mut queue = Vec::with_capacity(pending_ids.len());
                for pid in pending_ids {
                    let path = vault.resolve_classroom_photo_path(&pid).ok().flatten();
                    queue.push((pid, path));
                }
                Some((queue, galleries))
            }
        };

        let Some((pending_queue, galleries)) = batch else {
            notify(&activity_id);
            return;
        };

        for (idx, (photo_id, maybe_path)) in pending_queue.iter().enumerate() {
            if cancel_flag.load(Ordering::SeqCst)
                || generation.load(Ordering::SeqCst) != expected_gen
            {
                return;
            }
            if pause_flag.load(Ordering::SeqCst) {
                notify(&activity_id);
                return;
            }

            // Run CoreML inference completely outside the Vault mutex!
            let inference_outcome = match maybe_path {
                Some(path) => inference.detect_and_embed_photo(path),
                None => Err(FaceInferenceError::UnreadableImage {
                    code: crate::face_inference::UnreadableImageCode::FileNotFound,
                    message: "Classroom photo file is missing on disk.".to_string(),
                }),
            };

            if cancel_flag.load(Ordering::SeqCst)
                || generation.load(Ordering::SeqCst) != expected_gen
            {
                return;
            }

            let is_last_in_batch = idx + 1 == pending_queue.len();

            // Persist outcome & checkpoint cursor once under a brief lock.
            let (stop_loop, failed) = {
                let Ok(mut guard) = vault_mutex.lock() else {
                    return;
                };
                let Some(vault) = guard.as_mut() else {
                    return;
                };
                let Some(cache_arc) = vault.face_cache() else {
                    return;
                };
                let Ok(mut cache) = cache_arc.lock() else {
                    return;
                };
                let paused_now = pause_flag.load(Ordering::SeqCst)
                    || cache
                        .get_local_face_job(&activity_id)
                        .ok()
                        .flatten()
                        .is_some_and(|j| j.status == LocalFaceJobStatus::Paused);

                match inference_outcome {
                    Ok(res) => {
                        let observations: Vec<DetectedFaceObservation> = res
                            .faces
                            .iter()
                            .map(InferredFace::to_detected_face_observation)
                            .collect();
                        let _ = cache.record_photo_analysis_with_galleries(
                            vault,
                            RecordPhotoAnalysisInput {
                                photo_id: photo_id.clone(),
                                model_id: res.model_id,
                                faces: observations,
                            },
                            Some(&galleries),
                        );
                        if paused_now {
                            let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                                activity_id: activity_id.clone(),
                                status: LocalFaceJobStatus::Paused,
                                cursor_photo_id: Some(photo_id.clone()),
                                message: Some("Paused by user".to_string()),
                            });
                            (true, false)
                        } else if !is_last_in_batch {
                            let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                                activity_id: activity_id.clone(),
                                status: LocalFaceJobStatus::Running,
                                cursor_photo_id: Some(photo_id.clone()),
                                message: None,
                            });
                            (false, false)
                        } else {
                            let completed = checkpoint_after_photo(
                                vault,
                                &mut cache,
                                &activity_id,
                                photo_id,
                                &model_id,
                                false,
                            )
                            .unwrap_or(false);
                            (completed, false)
                        }
                    }
                    Err(err) => {
                        if let Some(reason) = err.unreadable_reason() {
                            let _ = cache.mark_photo_unreadable(
                                vault,
                                photo_id,
                                Some(&model_id),
                                &reason,
                            );
                            if paused_now {
                                let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                                    activity_id: activity_id.clone(),
                                    status: LocalFaceJobStatus::Paused,
                                    cursor_photo_id: Some(photo_id.clone()),
                                    message: Some("Paused by user".to_string()),
                                });
                                (true, false)
                            } else if !is_last_in_batch {
                                let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                                    activity_id: activity_id.clone(),
                                    status: LocalFaceJobStatus::Running,
                                    cursor_photo_id: Some(photo_id.clone()),
                                    message: None,
                                });
                                (false, false)
                            } else {
                                let completed = checkpoint_after_photo(
                                    vault,
                                    &mut cache,
                                    &activity_id,
                                    photo_id,
                                    &model_id,
                                    false,
                                )
                                .unwrap_or(false);
                                (completed, false)
                            }
                        } else {
                            let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                                activity_id: activity_id.clone(),
                                status: LocalFaceJobStatus::Failed,
                                cursor_photo_id: Some(photo_id.clone()),
                                message: Some(err.to_string()),
                            });
                            (true, true)
                        }
                    }
                }
            };

            if stop_loop || failed || last_notify.elapsed() >= PROGRESS_NOTIFY_THROTTLE {
                last_notify = Instant::now();
                notify(&activity_id);
            }

            if stop_loop || failed {
                return;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn hydrate_references_unlocked(
    vault_mutex: &Arc<Mutex<Option<Vault>>>,
    inference: &dyn FaceInferencePort,
    activity_id: &str,
    model_id: &str,
    expected_gen: u64,
    generation: &Arc<AtomicU64>,
    pause_flag: &Arc<AtomicBool>,
    cancel_flag: &Arc<AtomicBool>,
) -> Result<(), VaultError> {
    enum PendingRefTask {
        Enrolment {
            reference_id: String,
            face_box: NormalizedFaceBox,
            path: PathBuf,
        },
        Photo {
            photo_id: String,
            path: PathBuf,
        },
    }

    let tasks: Vec<PendingRefTask> = {
        let guard = vault_mutex.lock().map_err(|_| VaultError::LockPoisoned)?;
        let Some(vault) = guard.as_ref() else {
            return Ok(());
        };
        let Some(cache_arc) = vault.face_cache() else {
            return Ok(());
        };
        let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
        let refs = vault.list_face_references_for_activity_roster(activity_id)?;
        let mut out = Vec::new();
        let mut seen_photos = HashSet::new();

        for fref in refs {
            if let Some(ref enrol_sha) = fref.enrolment_sha256 {
                let cached = cache
                    .get_cached_enrolment_embedding(&fref.id)?
                    .is_some_and(|c| c.content_sha256 == *enrol_sha && c.model_id == model_id);
                if !cached {
                    if let Some(path) = vault.resolve_face_enrolment_path(&fref.id)? {
                        out.push(PendingRefTask::Enrolment {
                            reference_id: fref.id,
                            face_box: fref.face_box,
                            path,
                        });
                    }
                }
            } else if let Some(ref photo_id) = fref.photo_id {
                if seen_photos.contains(photo_id) {
                    continue;
                }
                let Ok(photo) = vault.get_classroom_photo(photo_id) else {
                    continue;
                };
                if let Some(matching_face_id) = cache.find_best_cached_photo_reference_face_id(
                    photo_id,
                    &photo.content_sha256,
                    fref.face_box,
                    Some(model_id),
                )? {
                    if !cache.has_photo_reference_link(&fref.id)? {
                        cache.attach_photo_reference_link(
                            &matching_face_id,
                            &fref.student_id,
                            &fref.id,
                        )?;
                    }
                } else if let Some(path) = vault.resolve_classroom_photo_path(photo_id)? {
                    seen_photos.insert(photo_id.clone());
                    out.push(PendingRefTask::Photo {
                        photo_id: photo_id.clone(),
                        path,
                    });
                }
            }
        }
        out
    };

    for task in tasks {
        if cancel_flag.load(Ordering::SeqCst)
            || pause_flag.load(Ordering::SeqCst)
            || generation.load(Ordering::SeqCst) != expected_gen
        {
            return Ok(());
        }

        match task {
            PendingRefTask::Enrolment {
                reference_id,
                face_box,
                path,
            } => {
                let inferred = match inference.detect_and_embed_enrolment(&path) {
                    Ok(res) => res,
                    Err(FaceInferenceError::UnreadableImage { .. }) => continue,
                    Err(err) => return Err(map_inference_error(err)),
                };
                if let Some(face) = pick_face_matching_box(&inferred.faces, face_box) {
                    let guard = vault_mutex.lock().map_err(|_| VaultError::LockPoisoned)?;
                    if let Some(vault) = guard.as_ref() {
                        if let Some(cache_arc) = vault.face_cache() {
                            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
                            let _ = cache.store_enrolment_embedding_for_hydration(
                                vault,
                                StoreEnrolmentEmbeddingInput {
                                    face_reference_id: reference_id,
                                    model_id: inferred.model_id,
                                    embedding: face.embedding.clone(),
                                },
                            );
                        }
                    }
                }
            }
            PendingRefTask::Photo { photo_id, path } => {
                let inferred = match inference.detect_and_embed_photo(&path) {
                    Ok(res) => res,
                    Err(FaceInferenceError::UnreadableImage { .. }) => continue,
                    Err(err) => return Err(map_inference_error(err)),
                };
                let observations: Vec<DetectedFaceObservation> = inferred
                    .faces
                    .iter()
                    .map(InferredFace::to_detected_face_observation)
                    .collect();
                let mut guard = vault_mutex.lock().map_err(|_| VaultError::LockPoisoned)?;
                if let Some(vault) = guard.as_mut() {
                    if let Some(cache_arc) = vault.face_cache() {
                        let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
                        let _ = cache.record_photo_analysis(
                            vault,
                            RecordPhotoAnalysisInput {
                                photo_id,
                                model_id: inferred.model_id,
                                faces: observations,
                            },
                        );
                    }
                }
            }
        }
    }

    Ok(())
}

fn record_worker_failure(
    vault_mutex: &Arc<Mutex<Option<Vault>>>,
    activity_id: &str,
    message: &str,
) {
    if let Ok(guard) = vault_mutex.lock() {
        if let Some(vault) = guard.as_ref() {
            if let Some(cache_arc) = vault.face_cache() {
                if let Ok(mut cache) = cache_arc.lock() {
                    let cursor = cache
                        .get_local_face_job(activity_id)
                        .ok()
                        .flatten()
                        .and_then(|j| j.cursor_photo_id);
                    let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                        activity_id: activity_id.to_string(),
                        status: LocalFaceJobStatus::Failed,
                        cursor_photo_id: cursor,
                        message: Some(message.to_string()),
                    });
                }
            }
        }
    }
}

/// Fallback [`FaceInferencePort`] used when `cubby-face-worker` is not yet built/bundled.
pub struct UnavailableFaceInferencePort {
    reason: String,
}

impl UnavailableFaceInferencePort {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl FaceInferencePort for UnavailableFaceInferencePort {
    fn model_id(&self) -> Result<String, FaceInferenceError> {
        Ok(COREML_FACE_MODEL_ID.to_string())
    }

    fn detect_and_embed_photo(
        &self,
        _image_path: &Path,
    ) -> Result<crate::face_inference::PhotoInferenceResult, FaceInferenceError> {
        Err(FaceInferenceError::WorkerUnavailable(self.reason.clone()))
    }

    fn detect_and_embed_enrolment(
        &self,
        _image_path: &Path,
    ) -> Result<crate::face_inference::EnrolmentInferenceResult, FaceInferenceError> {
        Err(FaceInferenceError::WorkerUnavailable(self.reason.clone()))
    }
}

/// Convenience helper for mapping `HashMap<String, Vec<NormalizedFaceBox>>` in UI/tests.
pub fn group_photo_face_boxes(
    boxes: &[ActivityPhotoFaceBox],
) -> HashMap<String, Vec<ActivityPhotoFaceBox>> {
    let mut map: HashMap<String, Vec<ActivityPhotoFaceBox>> = HashMap::new();
    for item in boxes {
        map.entry(item.photo_id.clone())
            .or_default()
            .push(item.clone());
    }
    map
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::face_inference::{
        EnrolmentInferenceResult, FakeFaceInferencePort, PhotoInferenceResult, UnreadableImageCode,
    };
    use crate::face_matcher::{l2_normalize, EMBEDDING_DIM};
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        ActivityCategory, AddFaceDismissalInput, CreateClassInput, CreatePhotoActivityInput,
        CreateSemesterInput, CreateStudentInput, ImportClassroomPhotoInput, PhotoFaceState,
    };

    fn basis_embedding(axis: usize) -> Vec<f32> {
        let mut v = vec![0.0_f32; EMBEDDING_DIM];
        v[axis % EMBEDDING_DIM] = 1.0;
        v
    }

    fn blended_embedding(axis_a: usize, w_a: f32, axis_b: usize, w_b: f32) -> Vec<f32> {
        let mut v = vec![0.0_f32; EMBEDDING_DIM];
        v[axis_a % EMBEDDING_DIM] += w_a;
        v[axis_b % EMBEDDING_DIM] += w_b;
        l2_normalize(&v).expect("normalize blended")
    }

    fn make_face(
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        pixel_width: f32,
        score: f32,
        sharpness: f32,
        frontal: bool,
        embedding: Vec<f32>,
    ) -> InferredFace {
        InferredFace {
            face_box: NormalizedFaceBox { x, y, w, h },
            pixel_width,
            pixel_height: pixel_width,
            score,
            sharpness,
            frontal,
            landmarks: [
                [0.35, 0.45],
                [0.65, 0.45],
                [0.50, 0.60],
                [0.40, 0.78],
                [0.60, 0.78],
            ],
            embedding,
        }
    }

    struct TestFixture {
        _dir: TempDir,
        vault: Vault,
        cache: Arc<Mutex<FaceCache>>,
        trash: Arc<FakeTrashAdapter>,
        inference: Arc<FakeFaceInferencePort>,
        src_dir: PathBuf,
        maya_id: String,
        leo_id: String,
        activity_id: String,
    }

    fn setup_fixture() -> TestFixture {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let cache_db = dir.path().join("LocalCache").join("face_cache.db");
        let src_dir = dir.path().join("Sources");
        fs::create_dir_all(&src_dir).expect("mkdir src");

        let trash = Arc::new(FakeTrashAdapter::new());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(Arc::clone(&trash) as Arc<dyn crate::vault::trash::TrashAdapter>);
        let cache = Arc::new(Mutex::new(
            FaceCache::open_for_vault(&cache_db, &vault).expect("open face cache"),
        ));
        vault
            .set_face_cache(Some(Arc::clone(&cache)))
            .expect("attach face cache");

        let cls = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                ..Default::default()
            })
            .expect("sem");
        let maya = vault
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Maya Chen".to_string(),
                short_name: "Maya".to_string(),
                ..Default::default()
            })
            .expect("maya");
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Leo Park".to_string(),
                short_name: "Leo".to_string(),
                ..Default::default()
            })
            .expect("leo");
        let _zoe = vault
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Zoe Lin".to_string(),
                short_name: "Zoe".to_string(),
                ..Default::default()
            })
            .expect("zoe");
        let act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: cls.id.clone(),
                semester_id: sem.id.clone(),
                name: "Leaf Rubbings".to_string(),
                activity_date: "2026-10-12".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("activity");

        TestFixture {
            _dir: dir,
            vault,
            cache,
            trash,
            inference: Arc::new(FakeFaceInferencePort::new()),
            src_dir,
            maya_id: maya.id,
            leo_id: leo.id,
            activity_id: act.id,
        }
    }

    fn write_fixture_image(dir: &Path, name: &str, contents: &[u8]) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, contents).expect("write image");
        p
    }

    #[test]
    fn analysis_is_strictly_gated_on_consent_and_references_and_handles_pause_resume_and_unreadable_skip() {
        let mut fx = setup_fixture();

        let p1_src = write_fixture_image(&fx.src_dir, "p1.jpg", b"photo-1");
        let p2_src = write_fixture_image(&fx.src_dir, "p2_corrupt.jpg", b"bad-bytes");
        let p3_src = write_fixture_image(&fx.src_dir, "p3.jpg", b"photo-3");
        let p1 = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: p1_src,
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("p1");
        let p2 = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: p2_src,
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("p2");
        let p3 = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: p3_src,
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("p3");

        // 1. Gate: 0 consented students -> Ineligible, zero FaceInferencePort calls.
        {
            let mut cache = fx.cache.lock().unwrap();
            let outcome = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("step 0");
            assert_eq!(outcome, ActivityAnalysisStepOutcome::Ineligible);
        }
        assert!(fx.inference.recorded_calls().is_empty());

        // 2. Gate: consent ON for Maya, but 0 references -> still Ineligible!
        fx.vault
            .set_student_face_consent(&fx.maya_id, true)
            .expect("consent maya");
        {
            let mut cache = fx.cache.lock().unwrap();
            let outcome = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("step consent only");
            assert_eq!(outcome, ActivityAnalysisStepOutcome::Ineligible);
        }
        assert!(fx.inference.recorded_calls().is_empty());

        // 3. Enrol Maya with a high-quality portrait -> now eligible!
        let maya_enrol = write_fixture_image(&fx.src_dir, "maya_portrait.jpg", b"maya-enrol");
        fx.inference.set_enrolment_result(
            &maya_enrol,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 400,
                image_height: 400,
                faces: vec![make_face(
                    0.2,
                    0.15,
                    0.4,
                    0.5,
                    160.0,
                    0.96,
                    95.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );
        {
            let mut cache = fx.cache.lock().unwrap();
            commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: maya_enrol.to_string_lossy().into_owned(),
                    face_index: None,
                },
            )
            .expect("commit maya enrolment");
        }

        // Configure photo inference responses (p1 clear match Maya, p2 corrupt, p3 clear match Maya).
        let p1_path = fx.vault.resolve_classroom_photo_path(&p1.id).unwrap().unwrap();
        let p2_path = fx.vault.resolve_classroom_photo_path(&p2.id).unwrap().unwrap();
        let p3_path = fx.vault.resolve_classroom_photo_path(&p3.id).unwrap().unwrap();

        fx.inference.set_photo_result(
            &p1_path,
            Ok(PhotoInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 800,
                image_height: 600,
                faces: vec![make_face(
                    0.1,
                    0.1,
                    0.2,
                    0.25,
                    120.0,
                    0.94,
                    80.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );
        fx.inference.set_photo_result(
            &p2_path,
            Err(FaceInferenceError::UnreadableImage {
                code: UnreadableImageCode::CorruptImage,
                message: "Truncated JPEG stream".to_string(),
            }),
        );
        fx.inference.set_photo_result(
            &p3_path,
            Ok(PhotoInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 800,
                image_height: 600,
                faces: vec![make_face(
                    0.5,
                    0.2,
                    0.2,
                    0.25,
                    130.0,
                    0.95,
                    85.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );

        // Step 1: analyses p1 and checkpoints cursor_photo_id = p1.id.
        {
            let mut cache = fx.cache.lock().unwrap();
            let s1 = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("step 1");
            assert!(matches!(
                s1,
                ActivityAnalysisStepOutcome::AnalysedPhoto { ref photo_id, detected_faces: 1, retained_faces: 1 }
                if photo_id == &p1.id
            ));
            let job = cache.get_local_face_job(&fx.activity_id).unwrap().unwrap();
            assert_eq!(job.status, LocalFaceJobStatus::Running);
            assert_eq!(job.cursor_photo_id.as_deref(), Some(p1.id.as_str()));

            // Pause -> further step returns Paused without processing p2.
            let _ = pause_activity_face_job(&mut cache, &fx.activity_id).expect("pause");
            let paused = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("paused step");
            assert_eq!(paused, ActivityAnalysisStepOutcome::Paused);
            assert!(cache.get_cached_photo_state(&p2.id).unwrap().is_none());

            // Resume -> sets Running preserving cursor, steps p2 (unreadable skip) then p3 (analysed) -> Completed!
            let _ = cache
                .upsert_local_face_job(UpsertLocalFaceJobInput {
                    activity_id: fx.activity_id.clone(),
                    status: LocalFaceJobStatus::Running,
                    cursor_photo_id: Some(p1.id.clone()),
                    message: None,
                })
                .expect("resume");

            let s2 = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("step 2");
            assert!(matches!(
                s2,
                ActivityAnalysisStepOutcome::SkippedUnreadablePhoto { ref photo_id, ref reason }
                if photo_id == &p2.id && reason.contains("corrupt_image")
            ));
            let p2_state = cache.get_cached_photo_state(&p2.id).unwrap().unwrap();
            assert_eq!(p2_state.face_state, PhotoFaceState::Unreadable);
            assert!(p2_state
                .unreadable_reason
                .as_deref()
                .unwrap()
                .contains("Truncated JPEG"));

            let s3 = step_activity_face_analysis(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("step 3");
            assert!(matches!(
                s3,
                ActivityAnalysisStepOutcome::AnalysedPhoto { ref photo_id, .. }
                if photo_id == &p3.id
            ));

            let state = get_activity_face_state(
                &fx.vault,
                &cache,
                &fx.activity_id,
                COREML_FACE_MODEL_ID,
            )
            .expect("activity state");
            assert!(state.eligible_for_analysis);
            assert_eq!(state.evaluation.suggestions.len(), 2);
            assert_eq!(state.evaluation.job_progress.analysed_photos, 2);
            assert_eq!(state.evaluation.job_progress.unreadable_photos, 1);
            assert_eq!(state.evaluation.job_progress.pending_photos, 0);
            assert_eq!(state.unreadable_photos.len(), 1);
            assert_eq!(state.unreadable_photos[0].photo_id, p2.id);
            assert_eq!(
                state.evaluation.job_progress.job.as_ref().unwrap().status,
                LocalFaceJobStatus::Completed
            );
        }
    }

    #[test]
    fn enrolment_quality_gates_multi_face_picker_auto_gallery_growth_iou_suppression_and_forget_bypass_trash() {
        let mut fx = setup_fixture();
        fx.vault
            .set_student_face_consent(&fx.maya_id, true)
            .expect("consent maya");
        fx.vault
            .set_student_face_consent(&fx.leo_id, true)
            .expect("consent leo");

        // 1. Multi-face enrolment portrait: face 0 fails blurry/small gate, face 1 passes!
        let multi_portrait = write_fixture_image(&fx.src_dir, "two_kids.jpg", b"two-kids");
        fx.inference.set_enrolment_result(
            &multi_portrait,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 1000,
                image_height: 800,
                faces: vec![
                    make_face(0.05, 0.1, 0.06, 0.08, 60.0, 0.92, 80.0, true, basis_embedding(0)),
                    make_face(0.55, 0.15, 0.25, 0.35, 220.0, 0.95, 88.0, true, basis_embedding(0)),
                ],
            }),
        );

        let inspection =
            inspect_enrolment_image(fx.inference.as_ref(), &multi_portrait).expect("inspect");
        assert_eq!(inspection.candidates.len(), 2);
        assert!(!inspection.candidates[0].passes_quality_gate);
        assert_eq!(
            inspection.candidates[0].rejection_reason,
            Some(EnrolmentRejectionReason::TooSmall)
        );
        assert!(inspection.candidates[0]
            .feedback_message
            .as_deref()
            .unwrap()
            .contains("80px"));
        assert!(inspection.candidates[1].passes_quality_gate);
        assert_eq!(inspection.recommended_face_index, Some(1));

        // Picking the failing face index 0 is rejected with clear feedback
        {
            let mut cache = fx.cache.lock().unwrap();
            let err = commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: multi_portrait.to_string_lossy().into_owned(),
                    face_index: Some(0),
                },
            )
            .expect_err("too small rejected");
            assert!(err.to_string().contains("80px"));

            // Picking valid face index 1 succeeds and caches embedding!
            let committed = commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: multi_portrait.to_string_lossy().into_owned(),
                    face_index: Some(1),
                },
            )
            .expect("commit face 1");
            assert_eq!(committed.gallery_admission, GalleryAdmission::Admit);

            // Near-duplicate enrolment (>= 0.97) is rejected cleanly
            let dup_err = commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: multi_portrait.to_string_lossy().into_owned(),
                    face_index: Some(1),
                },
            )
            .expect_err("duplicate rejected");
            assert!(dup_err.to_string().to_lowercase().contains("identical"));
        }

        // Enrol Leo on orthogonal axis 1
        let leo_portrait = write_fixture_image(&fx.src_dir, "leo.jpg", b"leo");
        fx.inference.set_enrolment_result(
            &leo_portrait,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 400,
                image_height: 400,
                faces: vec![make_face(
                    0.2,
                    0.2,
                    0.4,
                    0.4,
                    160.0,
                    0.96,
                    90.0,
                    true,
                    basis_embedding(1),
                )],
            }),
        );
        {
            let mut cache = fx.cache.lock().unwrap();
            commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.leo_id.clone(),
                    source_path: leo_portrait.to_string_lossy().into_owned(),
                    face_index: None,
                },
            )
            .expect("enrol leo");
        }

        // Import classroom photo with:
        // - Face A: clear match for Maya (blended 0.85 axis 0 + 0.52 axis 2 -> sim 0.85 >= 0.60, < 0.97 non-dup!)
        // - Face B: borderline review face between Maya & Leo (0.72 axis 0 + 0.69 axis 1)
        let group_src = write_fixture_image(&fx.src_dir, "group.jpg", b"group-photo");
        let group_photo = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: group_src,
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("group photo");
        let group_path = fx
            .vault
            .resolve_classroom_photo_path(&group_photo.id)
            .unwrap()
            .unwrap();
        let face_a_box = NormalizedFaceBox {
            x: 0.1,
            y: 0.1,
            w: 0.25,
            h: 0.3,
        };
        let face_b_box = NormalizedFaceBox {
            x: 0.55,
            y: 0.1,
            w: 0.25,
            h: 0.3,
        };
        fx.inference.set_photo_result(
            &group_path,
            Ok(PhotoInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 1000,
                image_height: 800,
                faces: vec![
                    make_face(
                        face_a_box.x,
                        face_a_box.y,
                        face_a_box.w,
                        face_a_box.h,
                        180.0,
                        0.93,
                        75.0,
                        true,
                        blended_embedding(0, 0.85, 2, 0.52),
                    ),
                    make_face(
                        face_b_box.x,
                        face_b_box.y,
                        face_b_box.w,
                        face_b_box.h,
                        170.0,
                        0.91,
                        70.0,
                        true,
                        blended_embedding(0, 0.72, 1, 0.69),
                    ),
                ],
            }),
        );

        {
            let mut cache = fx.cache.lock().unwrap();
            let _ = run_activity_face_analysis_sync(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
            )
            .expect("run analysis");

            let state = get_activity_face_state(
                &fx.vault,
                &cache,
                &fx.activity_id,
                COREML_FACE_MODEL_ID,
            )
            .expect("state");
            assert_eq!(state.evaluation.suggestions.len(), 1);
            assert_eq!(state.evaluation.suggestions[0].student_id, fx.maya_id);
            assert_eq!(state.evaluation.review_queue.len(), 1);
            assert_eq!(state.evaluation.review_queue[0].candidates.len(), 2);

            // Accept Maya's clear chip -> records face chip provenance, auto-appends non-dup photo ref,
            // and NEVER raises manual photo_count!
            let accepted = accept_face_match(
                &mut fx.vault,
                &mut cache,
                AcceptFaceMatchInput {
                    photo_id: group_photo.id.clone(),
                    student_id: fx.maya_id.clone(),
                    face_box: face_a_box,
                    source: PhotoTagSource::FaceChip,
                    rejected_candidate_student_ids: Vec::new(),
                },
            )
            .expect("accept maya chip");
            assert_eq!(accepted.tag.source, PhotoTagSource::FaceChip);
            assert!(accepted.added_reference.is_some());
            assert_eq!(accepted.gallery_admission, Some(GalleryAdmission::Admit));

            let roster = fx.vault.list_activity_roster(&fx.activity_id).unwrap();
            let maya_roster = roster.iter().find(|r| r.student_id == fx.maya_id).unwrap();
            assert_eq!(maya_roster.photo_count, 0, "manual photo_count must remain 0");
            assert_eq!(maya_roster.tagged_photo_count, 1);

            // Dismiss Face B via IoU-keyed dismissal -> disappears from review queue
            fx.vault
                .add_face_dismissal(AddFaceDismissalInput {
                    photo_id: group_photo.id.clone(),
                    face_box: face_b_box,
                })
                .expect("dismiss face b");
            let state_after_dismiss = get_activity_face_state(
                &fx.vault,
                &cache,
                &fx.activity_id,
                COREML_FACE_MODEL_ID,
            )
            .expect("state after dismiss");
            assert!(state_after_dismiss.evaluation.suggestions.is_empty());
            assert!(state_after_dismiss.evaluation.review_queue.is_empty());
        }

        // Verify Maya now has 2 references (1 enrolment + 1 auto-appended From photo)
        let maya_refs = fx.vault.list_face_references_for_student(&fx.maya_id).unwrap();
        assert_eq!(maya_refs.len(), 2);
        let enrol_disk_path = fx
            .vault
            .resolve_face_enrolment_path(&maya_refs[0].id)
            .unwrap()
            .expect("enrolment file exists on disk");
        assert!(enrol_disk_path.is_file());

        // Set Maya's manual photo_count to 2 to verify Forget face data keeps manual coverage untouched.
        fx.vault
            .set_photo_count(&fx.activity_id, &fx.maya_id, 2)
            .expect("set manual count");

        // Forget face data for Maya -> permanently unlinks enrolment file (bypassing FakeTrashAdapter!),
        // clears references, demotes tag to `was a face tag`, purges FaceCache, keeps manual count = 2!
        let forgotten = fx
            .vault
            .forget_student_face_data(&fx.maya_id)
            .expect("forget maya");
        assert_eq!(forgotten.deleted_reference_ids.len(), 2);
        assert_eq!(forgotten.permanently_unlinked_enrolment_count, 1);
        assert_eq!(forgotten.demoted_tag_count, 1);
        assert!(!enrol_disk_path.exists(), "enrolment file must be unlinked");
        assert!(
            fx.trash.trashed_paths().is_empty(),
            "enrolment unlink must NEVER touch TrashAdapter"
        );

        let maya_tags = fx.vault.list_photo_tags_for_photo(&group_photo.id).unwrap();
        assert_eq!(maya_tags.len(), 1);
        assert_eq!(maya_tags[0].source, PhotoTagSource::WasAFaceTag);
        assert!(maya_tags[0].face_box.is_none());

        let roster_after = fx.vault.list_activity_roster(&fx.activity_id).unwrap();
        let maya_after = roster_after
            .iter()
            .find(|r| r.student_id == fx.maya_id)
            .unwrap();
        assert_eq!(maya_after.photo_count, 2);

        let cache = fx.cache.lock().unwrap();
        assert!(cache
            .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
            .unwrap()
            .is_empty());
        // Leo's cached enrolment embedding remains intact!
        assert_eq!(
            cache
                .list_cached_enrolment_embeddings_for_student(&fx.leo_id)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn post_sync_reconcile_purges_remotely_revoked_student_and_deleted_photos() {
        let mut fx = setup_fixture();
        fx.vault
            .set_student_face_consent(&fx.maya_id, true)
            .expect("consent maya");

        let maya_enrol = write_fixture_image(&fx.src_dir, "maya_sync.jpg", b"maya-sync");
        fx.inference.set_enrolment_result(
            &maya_enrol,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 400,
                image_height: 400,
                faces: vec![make_face(
                    0.2,
                    0.2,
                    0.4,
                    0.4,
                    160.0,
                    0.96,
                    90.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );
        {
            let mut cache = fx.cache.lock().unwrap();
            commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: maya_enrol.to_string_lossy().into_owned(),
                    face_index: None,
                },
            )
            .expect("enrol maya");
        }

        // Simulate external peer sync writing directly to vault.db (without attached FaceCache)
        let mut external_vault = Vault::open(fx.vault.root()).expect("open external vault");
        external_vault
            .set_student_face_consent(&fx.maya_id, false)
            .expect("remote revoke consent");

        // Post-sync reconcile purges Maya's local FaceCache embeddings!
        let mut cache = fx.cache.lock().unwrap();
        assert_eq!(
            cache
                .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
                .unwrap()
                .len(),
            1
        );
        let purge = reconcile_face_cache(&fx.vault, &mut cache).expect("reconcile post sync");
        assert_eq!(purge.purged_student_ids, vec![fx.maya_id.clone()]);
        assert_eq!(purge.deleted_enrolment_embedding_count, 1);
        assert!(cache
            .list_cached_enrolment_embeddings_for_student(&fx.maya_id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn background_coordinator_runs_off_thread_notifies_and_enforces_gallery_cap() {
        let mut fx = setup_fixture();
        fx.vault
            .set_student_face_consent(&fx.maya_id, true)
            .expect("consent maya");

        // Enrol 20 orthogonal portraits -> all 20 succeed; 21st hits GALLERY_CAP = 20!
        {
            let mut cache = fx.cache.lock().unwrap();
            for i in 0..GALLERY_CAP {
                let p = write_fixture_image(
                    &fx.src_dir,
                    &format!("maya_cap_{i}.jpg"),
                    format!("maya-cap-{i}").as_bytes(),
                );
                fx.inference.set_enrolment_result(
                    &p,
                    Ok(EnrolmentInferenceResult {
                        model_id: COREML_FACE_MODEL_ID.to_string(),
                        image_width: 400,
                        image_height: 400,
                        faces: vec![make_face(
                            0.2,
                            0.2,
                            0.4,
                            0.4,
                            140.0,
                            0.95,
                            80.0,
                            true,
                            basis_embedding(i),
                        )],
                    }),
                );
                commit_enrolment_face_reference(
                    &mut fx.vault,
                    &mut cache,
                    fx.inference.as_ref(),
                    CommitEnrolmentFaceReferenceInput {
                        student_id: fx.maya_id.clone(),
                        source_path: p.to_string_lossy().into_owned(),
                        face_index: None,
                    },
                )
                .expect("commit within 20 cap");
            }

            let p21 = write_fixture_image(&fx.src_dir, "maya_cap_21.jpg", b"maya-cap-21");
            fx.inference.set_enrolment_result(
                &p21,
                Ok(EnrolmentInferenceResult {
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    image_width: 400,
                    image_height: 400,
                    faces: vec![make_face(
                        0.2,
                        0.2,
                        0.4,
                        0.4,
                        140.0,
                        0.95,
                        80.0,
                        true,
                        basis_embedding(25),
                    )],
                }),
            );
            let cap_err = commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: p21.to_string_lossy().into_owned(),
                    face_index: None,
                },
            )
            .expect_err("21st enrolment must fail cap");
            assert!(cap_err.to_string().contains("20"));
        }

        // Import 2 photos and run FaceAnalysisCoordinator asynchronously!
        let ph1 = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: write_fixture_image(&fx.src_dir, "bg1.jpg", b"bg-1"),
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("bg1");
        let ph2 = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: write_fixture_image(&fx.src_dir, "bg2.jpg", b"bg-2"),
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("bg2");

        for pid in [&ph1.id, &ph2.id] {
            let p = fx.vault.resolve_classroom_photo_path(pid).unwrap().unwrap();
            fx.inference.set_photo_result(
                &p,
                Ok(PhotoInferenceResult {
                    model_id: COREML_FACE_MODEL_ID.to_string(),
                    image_width: 800,
                    image_height: 600,
                    faces: vec![make_face(
                        0.2,
                        0.2,
                        0.2,
                        0.2,
                        120.0,
                        0.95,
                        85.0,
                        true,
                        basis_embedding(0),
                    )],
                }),
            );
        }

        let vault_mutex = Arc::new(Mutex::new(Some(fx.vault)));
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let coordinator = FaceAnalysisCoordinator::new();
        coordinator.set_progress_callback(Some(Arc::new(move |act_id| {
            let _ = tx.send(act_id);
        })));

        let started = coordinator
            .start_or_resume(
                Arc::clone(&vault_mutex),
                Arc::clone(&fx.inference) as Arc<dyn FaceInferencePort>,
                &fx.activity_id,
            )
            .expect("start coordinator");
        assert!(started.eligible_for_analysis);

        // Wait for progress callback signaling completion
        let notified_act = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("background progress notification");
        assert_eq!(notified_act, fx.activity_id);

        // Poll briefly for completion if throttled notification arrived mid-job
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let guard = vault_mutex.lock().unwrap();
            let vault = guard.as_ref().unwrap();
            let cache = fx.cache.lock().unwrap();
            let state = get_activity_face_state(
                vault,
                &cache,
                &fx.activity_id,
                COREML_FACE_MODEL_ID,
            )
            .expect("state");
            if state
                .evaluation
                .job_progress
                .job
                .as_ref()
                .is_some_and(|j| j.status == LocalFaceJobStatus::Completed)
            {
                assert_eq!(state.evaluation.suggestions.len(), 2);
                assert_eq!(state.evaluation.job_progress.analysed_photos, 2);
                break;
            }
            assert!(Instant::now() < deadline, "timed out waiting for background worker");
            drop(cache);
            drop(guard);
            thread::sleep(Duration::from_millis(20));
        }

        coordinator.stop_all();
    }

    #[test]
    fn hydrate_photo_backed_reference_attaches_link_on_already_cached_face_preventing_repeated_post_sync_resets() {
        let mut fx = setup_fixture();
        fx.vault
            .set_student_face_consent(&fx.maya_id, true)
            .expect("consent maya");

        let enrol_src = write_fixture_image(&fx.src_dir, "maya_enrol.jpg", b"maya-enrol-img");
        fx.inference.set_enrolment_result(
            &enrol_src,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 400,
                image_height: 400,
                faces: vec![make_face(
                    0.2,
                    0.2,
                    0.4,
                    0.4,
                    160.0,
                    0.96,
                    90.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );
        {
            let mut cache = fx.cache.lock().unwrap();
            commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: enrol_src.to_string_lossy().into_owned(),
                    face_index: None,
                },
            )
            .expect("commit enrolment");
        }

        // Import Photo P and run analysis on Device A so Maya's face is cached with reference_id = NULL.
        let p_src = write_fixture_image(&fx.src_dir, "group_p.jpg", b"group-photo-p");
        let photo = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: p_src,
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("import photo");
        let photo_path = fx
            .vault
            .resolve_classroom_photo_path(&photo.id)
            .unwrap()
            .unwrap();
        let face_box = NormalizedFaceBox {
            x: 0.15,
            y: 0.2,
            w: 0.25,
            h: 0.25,
        };
        fx.inference.set_photo_result(
            &photo_path,
            Ok(PhotoInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 800,
                image_height: 600,
                faces: vec![make_face(
                    face_box.x,
                    face_box.y,
                    face_box.w,
                    face_box.h,
                    140.0,
                    0.95,
                    85.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );

        {
            let mut cache = fx.cache.lock().unwrap();
            loop {
                let outcome = step_activity_face_analysis(
                    &mut fx.vault,
                    &mut cache,
                    fx.inference.as_ref(),
                    &fx.activity_id,
                )
                .expect("step 1");
                if matches!(outcome, ActivityAnalysisStepOutcome::Completed { .. }) {
                    break;
                }
            }
        }

        // Simulate a photo-backed face_references row arriving via sync from Device B.
        let synced_ref = fx
            .vault
            .add_photo_face_reference(AddPhotoFaceReferenceInput {
                student_id: fx.maya_id.clone(),
                photo_id: photo.id.clone(),
                face_box,
            })
            .expect("add synced photo reference");

        {
            let mut cache = fx.cache.lock().unwrap();
            assert!(
                !cache.has_photo_reference_link(&synced_ref.id).expect("check link before"),
                "precondition: newly synced photo reference is not yet linked in local FaceCache"
            );

            // First post-sync reconcile resets the activity because the new reference isn't linked yet.
            let _ = cache.reconcile_post_sync(&fx.vault).expect("first reconcile");
            assert_eq!(
                cache
                    .get_local_face_job(&fx.activity_id)
                    .expect("job after first reconcile")
                    .map(|j| j.status),
                Some(LocalFaceJobStatus::Pending),
                "first reconcile should reset job to Pending for unlinked synced photo reference"
            );

            // Hydrate reference embeddings while the photo face is already cached locally.
            let _ = hydrate_activity_reference_embeddings(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                &fx.activity_id,
                COREML_FACE_MODEL_ID,
            )
            .expect("hydrate");

            assert!(
                cache.has_photo_reference_link(&synced_ref.id).expect("check link after"),
                "hydration must attach photo reference link to already-cached matching face"
            );

            // Re-run analysis to completion, then verify a subsequent post-sync reconcile does NOT reset again.
            loop {
                let outcome = step_activity_face_analysis(
                    &mut fx.vault,
                    &mut cache,
                    fx.inference.as_ref(),
                    &fx.activity_id,
                )
                .expect("step 2");
                if matches!(outcome, ActivityAnalysisStepOutcome::Completed { .. }) {
                    break;
                }
            }

            let _ = cache.reconcile_post_sync(&fx.vault).expect("second reconcile");
            assert_eq!(
                cache
                    .get_local_face_job(&fx.activity_id)
                    .expect("job after second reconcile")
                    .map(|j| j.status),
                Some(LocalFaceJobStatus::Completed),
                "subsequent post-sync reconcile must not repeatedly reset already-linked photo reference"
            );
        }
    }

    #[test]
    fn accept_face_match_rejects_narrow_background_face_below_min_ref_width() {
        let mut fx = setup_fixture();
        fx.vault
            .set_student_face_consent(&fx.maya_id, true)
            .expect("consent maya");

        let enrol_src = write_fixture_image(&fx.src_dir, "maya_enrol_w.jpg", b"maya-enrol-w");
        fx.inference.set_enrolment_result(
            &enrol_src,
            Ok(EnrolmentInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 400,
                image_height: 400,
                faces: vec![make_face(
                    0.2,
                    0.2,
                    0.4,
                    0.4,
                    160.0,
                    0.96,
                    90.0,
                    true,
                    basis_embedding(0),
                )],
            }),
        );
        {
            let mut cache = fx.cache.lock().unwrap();
            commit_enrolment_face_reference(
                &mut fx.vault,
                &mut cache,
                fx.inference.as_ref(),
                CommitEnrolmentFaceReferenceInput {
                    student_id: fx.maya_id.clone(),
                    source_path: enrol_src.to_string_lossy().into_owned(),
                    face_index: None,
                },
            )
            .expect("commit enrolment");
        }

        // Photo has a frontal, sharp, high-score face that is ONLY 64px wide (< MIN_REF_WIDTH = 80px),
        // with a non-duplicate embedding (cosine ~ 0.85 with basis_embedding(0)).
        let p_src = write_fixture_image(&fx.src_dir, "narrow_bg.jpg", b"narrow-bg-photo");
        let photo = fx
            .vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: p_src,
                activity_id: Some(fx.activity_id.clone()),
                captured_at: None,
            })
            .expect("import photo");
        let photo_path = fx
            .vault
            .resolve_classroom_photo_path(&photo.id)
            .unwrap()
            .unwrap();
        let small_box = NormalizedFaceBox {
            x: 0.7,
            y: 0.1,
            w: 0.08,
            h: 0.1,
        };
        let mut distinct_maya = basis_embedding(0);
        distinct_maya[1] = 0.55; // distinct enough (< 0.97) while matching Maya (> 0.60)
        fx.inference.set_photo_result(
            &photo_path,
            Ok(PhotoInferenceResult {
                model_id: COREML_FACE_MODEL_ID.to_string(),
                image_width: 800,
                image_height: 600,
                faces: vec![make_face(
                    small_box.x,
                    small_box.y,
                    small_box.w,
                    small_box.h,
                    64.0, // < MIN_REF_WIDTH (80.0)
                    0.95,
                    90.0,
                    true,
                    distinct_maya,
                )],
            }),
        );

        let mut cache = fx.cache.lock().unwrap();
        let _ = step_activity_face_analysis(
            &mut fx.vault,
            &mut cache,
            fx.inference.as_ref(),
            &fx.activity_id,
        )
        .expect("analyse photo");

        let accepted = accept_face_match(
            &mut fx.vault,
            &mut cache,
            AcceptFaceMatchInput {
                photo_id: photo.id.clone(),
                student_id: fx.maya_id.clone(),
                face_box: small_box,
                source: PhotoTagSource::FaceChip,
                rejected_candidate_student_ids: vec![],
            },
        )
        .expect("accept face match");

        assert!(
            accepted.added_reference.is_none(),
            "tiny face (< 80px wide) must NOT be auto-appended into Reference Gallery"
        );
    }
}
