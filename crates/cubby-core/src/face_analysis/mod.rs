//! On-device CoreML face analysis orchestrator, student enrolment workflow, and
//! background job coordinator (`ADR-0019`).
//!
//! Connects [`crate::face_inference::FaceInferencePort`], device-local
//! [`crate::vault::FaceCache`], pure-Rust [`crate::face_matcher`], and synced
//! [`crate::vault::Vault`] state while keeping all raw 128-d embeddings strictly
//! inside `FaceCache` outside the **Vault** folder.

mod coordinator;
mod enrolment;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::face_inference::{
    FaceInferenceError, FaceInferencePort, InferredFace, COREML_FACE_MODEL_ID,
};
use crate::vault::{
    ActivityFaceEvaluation, ActivityFaceJobProgress, DetectedFaceObservation, FaceCache,
    FaceCachePurgeResult, LocalFaceJobStatus, NormalizedFaceBox, RecordPhotoAnalysisInput,
    StoreEnrolmentEmbeddingInput, UpsertLocalFaceJobInput, Vault, VaultError,
};

use enrolment::{map_inference_error, pick_face_matching_box};

pub use coordinator::{
    FaceAnalysisCoordinator, FaceProgressCallback, UnavailableFaceInferencePort,
};
pub use enrolment::{
    accept_face_match, commit_enrolment_face_reference, format_enrolment_rejection_feedback,
    inspect_enrolment_image, AcceptFaceMatchInput, AcceptFaceMatchResult,
    CommitEnrolmentFaceReferenceInput, CommitEnrolmentFaceReferenceResult,
    EnrolmentCandidatePreview, EnrolmentImageInspection,
};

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
