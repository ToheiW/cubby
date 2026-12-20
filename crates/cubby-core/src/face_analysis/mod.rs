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

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::face_inference::{
    FaceInferenceError, FaceInferencePort, InferredFace, COREML_FACE_MODEL_ID,
};
use crate::face_matcher::models_compatible;
use crate::vault::{
    ActivityFaceEvaluation, ActivityFaceJobProgress, CachedPhotoState, DetectedFaceObservation,
    FaceCache, FaceCachePurgeResult, LocalFaceJob, LocalFaceJobStatus, NormalizedFaceBox,
    RecordPhotoAnalysisInput, RecordPhotoAnalysisResult, StoreEnrolmentEmbeddingInput,
    StoreEnrolmentEmbeddingResult, UpsertLocalFaceJobInput, Vault, VaultError, VaultPathScope,
};

use enrolment::{map_inference_error, pick_face_matching_box};

pub use coordinator::{
    FaceAnalysisCoordinator, FaceProgressCallback, UnavailableFaceInferencePort,
};
pub use enrolment::{
    accept_face_match, accept_face_match_with_optional_cache, commit_enrolment_face_reference,
    format_enrolment_rejection_feedback, inspect_enrolment_image, AcceptFaceMatchInput,
    AcceptFaceMatchResult, CommitEnrolmentFaceReferenceInput, CommitEnrolmentFaceReferenceResult,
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

/// Synced **Reference Gallery** target whose embedding is not yet cached in device-local
/// `FaceCache` for the active CoreML model version.
#[derive(Debug, Clone, PartialEq)]
pub enum PendingReferenceTarget {
    Enrolment {
        face_reference_id: String,
        student_id: String,
        local_file_path: PathBuf,
        face_box: NormalizedFaceBox,
    },
    Photo {
        face_reference_id: String,
        student_id: String,
        photo_id: String,
        local_file_path: PathBuf,
        face_box: NormalizedFaceBox,
    },
}

/// Pending **Classroom Photo** queued for local CoreML analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPhotoTarget {
    pub photo_id: String,
    pub local_file_path: Option<PathBuf>,
}

/// Complete platform-neutral face analysis plan for a **Photo Activity**.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityAnalysisPlan {
    pub activity_id: String,
    pub model_id: String,
    pub is_eligible: bool,
    pub did_reset_incompatible_model: bool,
    pub missing_references: Vec<PendingReferenceTarget>,
    pub job_progress: ActivityFaceJobProgress,
    pub pending_photos: Vec<PendingPhotoTarget>,
}

/// Summary returned by [`reconcile_face_cache`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FaceCacheReconcileResult {
    pub purge: FaceCachePurgeResult,
    pub reset_activity_ids: Vec<String>,
    pub reset_photo_count: usize,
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

pub(crate) fn ensure_compatible_model(
    cache: &mut FaceCache,
    active_model_id: &str,
) -> Result<bool, VaultError> {
    if cache.has_incompatible_model_embeddings(active_model_id)? {
        let _ = cache.reset_for_model_version(active_model_id)?;
        return Ok(true);
    }
    Ok(false)
}

/// Non-mutating evaluation of the full non-biometric face-matching state for a **Photo Activity**
/// (eligibility, suggestions, top-3 review queue, job progress, Lightbox face boxes, and
/// unreadable photo reasons).
///
/// On a model-version mismatch, returns empty suggestions/review queue plus derived progress
/// (surfacing stale-model / pending counts) without mutating `FaceCache`; callers perform
/// explicit model resets via [`plan_activity_face_analysis`] or write operations.
pub fn evaluate_activity_face_state(
    vault: &Vault,
    cache: &FaceCache,
    activity_id: &str,
    active_model_id: &str,
) -> Result<ActivityFaceState, VaultError> {
    let active_model_id = active_model_id.trim();
    if active_model_id.is_empty() {
        return Err(VaultError::Validation(
            "Face model_id must not be empty.".to_string(),
        ));
    }

    let (eligible, consented_student_count, consented_with_references_count) =
        activity_eligibility(vault, activity_id)?;

    let evaluation = if cache.has_incompatible_model_embeddings(active_model_id)? {
        // Model upgrade pending rebuild: surface empty suggestions + pending progress without mutating cache.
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
                if face.content_sha256 == photo.content_sha256
                    && models_compatible(&face.model_id, active_model_id)
                {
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

/// Plans local CoreML face analysis for `activity_id` under `active_model_id`:
/// - Synchronizes incompatible model-version embeddings (`did_reset_incompatible_model`).
/// - Evaluates unified activity eligibility (`>= 1` consented student AND `>= 1` reference).
/// - Lazily attaches `FaceCache` links for photo-backed references whose face is already cached.
/// - Deduplicates uncached photo-backed reference targets and resolves contained local file paths
///   (skipping pruned/offloaded/missing files).
/// - Returns derived job progress and the cursor-ordered pending photo queue.
pub fn plan_activity_face_analysis(
    vault: &Vault,
    cache: &mut FaceCache,
    activity_id: &str,
    active_model_id: &str,
) -> Result<ActivityAnalysisPlan, VaultError> {
    let active_model_id = active_model_id.trim();
    if active_model_id.is_empty() {
        return Err(VaultError::Validation(
            "Face model_id must not be empty.".to_string(),
        ));
    }

    let _ = vault.get_photo_activity(activity_id)?;
    let (is_eligible, _, _) = activity_eligibility(vault, activity_id)?;
    let did_reset_incompatible_model = ensure_compatible_model(cache, active_model_id)?;
    let (job_progress, pending_photo_ids) =
        cache.derive_activity_job_progress_and_pending_ids(vault, activity_id, active_model_id)?;

    let mut missing_references = Vec::new();
    if is_eligible {
        let refs = vault.list_face_references_for_activity_roster(activity_id)?;
        let mut seen_ref_photo_ids: HashSet<String> = HashSet::new();
        for fref in refs {
            if let (Some(ref rel_path), Some(ref sha)) =
                (&fref.enrolment_relative_path, &fref.enrolment_sha256)
            {
                if !cache.has_cached_enrolment_embedding(&fref.id, sha, Some(active_model_id))? {
                    if let Some(local_file_path) = vault
                        .resolve_existing_contained_blob_path(VaultPathScope::FaceEnrolment, rel_path)
                    {
                        missing_references.push(PendingReferenceTarget::Enrolment {
                            face_reference_id: fref.id,
                            student_id: fref.student_id,
                            local_file_path,
                            face_box: fref.face_box,
                        });
                    }
                }
            } else if let Some(ref photo_id) = fref.photo_id {
                let Ok(photo) = vault.get_classroom_photo(photo_id) else {
                    continue;
                };
                if let Some(matching_face_id) = cache.find_best_cached_photo_reference_face_id(
                    &photo.id,
                    &photo.content_sha256,
                    fref.face_box,
                    Some(active_model_id),
                )? {
                    if !cache.has_photo_reference_link(&fref.id)? {
                        cache.attach_photo_reference_link(
                            &matching_face_id,
                            &fref.student_id,
                            &fref.id,
                        )?;
                    }
                } else if !photo.file_pruned && seen_ref_photo_ids.insert(photo.id.clone()) {
                    if let Some(local_file_path) = vault.resolve_existing_contained_blob_path(
                        VaultPathScope::ClassroomPhoto,
                        &photo.relative_path,
                    ) {
                        missing_references.push(PendingReferenceTarget::Photo {
                            face_reference_id: fref.id,
                            student_id: fref.student_id,
                            photo_id: photo.id,
                            local_file_path,
                            face_box: fref.face_box,
                        });
                    }
                }
            }
        }
    }

    let pending_photos = if is_eligible && !pending_photo_ids.is_empty() {
        let photos = vault.list_classroom_photos_for_activity(activity_id)?;
        let path_info_by_id: HashMap<String, (String, bool)> = photos
            .into_iter()
            .map(|p| (p.id, (p.relative_path, p.file_pruned)))
            .collect();
        pending_photo_ids
            .into_iter()
            .map(|photo_id| {
                let local_file_path = path_info_by_id.get(&photo_id).and_then(|(rel_path, pruned)| {
                    if *pruned {
                        None
                    } else {
                        vault.resolve_existing_contained_blob_path(
                            VaultPathScope::ClassroomPhoto,
                            rel_path,
                        )
                    }
                });
                PendingPhotoTarget {
                    photo_id,
                    local_file_path,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(ActivityAnalysisPlan {
        activity_id: activity_id.to_string(),
        model_id: active_model_id.to_string(),
        is_eligible,
        did_reset_incompatible_model,
        missing_references,
        job_progress,
        pending_photos,
    })
}

/// Ensures model compatibility and stores a 128-d enrolment embedding in device-local `FaceCache`.
pub fn store_enrolment_embedding(
    vault: &Vault,
    cache: &mut FaceCache,
    input: StoreEnrolmentEmbeddingInput,
) -> Result<StoreEnrolmentEmbeddingResult, VaultError> {
    let _ = ensure_compatible_model(cache, &input.model_id)?;
    cache.store_enrolment_embedding(vault, input)
}

/// Ensures model compatibility and records local CoreML face detections/embeddings for a
/// **Classroom Photo** (enforcing consent-scoped retention and IoU tag re-attachment).
pub fn record_photo_analysis(
    vault: &mut Vault,
    cache: &mut FaceCache,
    input: RecordPhotoAnalysisInput,
) -> Result<RecordPhotoAnalysisResult, VaultError> {
    let _ = ensure_compatible_model(cache, &input.model_id)?;
    cache.record_photo_analysis(vault, input)
}

/// Marks a **Classroom Photo** as `unreadable` in device-local `FaceCache`.
pub fn mark_photo_unreadable(
    vault: &Vault,
    cache: &mut FaceCache,
    photo_id: &str,
    model_id: Option<&str>,
    reason: &str,
) -> Result<CachedPhotoState, VaultError> {
    cache.mark_photo_unreadable(vault, photo_id, model_id, reason)
}

/// Checkpoints a resumable per-activity local face analysis job row.
pub fn checkpoint_local_face_job(
    cache: &mut FaceCache,
    input: UpsertLocalFaceJobInput,
) -> Result<LocalFaceJob, VaultError> {
    cache.upsert_local_face_job(input)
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
    let plan = plan_activity_face_analysis(vault, cache, activity_id, model_id)?;
    let mut hydrated_count = 0usize;

    for target in plan.missing_references {
        match target {
            PendingReferenceTarget::Enrolment {
                face_reference_id,
                local_file_path,
                face_box,
                ..
            } => {
                let inferred = match inference.detect_and_embed_enrolment(&local_file_path) {
                    Ok(res) => res,
                    Err(FaceInferenceError::UnreadableImage { .. }) => continue,
                    Err(err) => return Err(map_inference_error(err)),
                };
                if let Some(face) = pick_face_matching_box(&inferred.faces, face_box) {
                    cache.store_enrolment_embedding_for_hydration(
                        vault,
                        StoreEnrolmentEmbeddingInput {
                            face_reference_id,
                            model_id: inferred.model_id,
                            embedding: face.embedding.clone(),
                        },
                    )?;
                    hydrated_count += 1;
                }
            }
            PendingReferenceTarget::Photo {
                photo_id,
                local_file_path,
                ..
            } => match inference.detect_and_embed_photo(&local_file_path) {
                Ok(res) => {
                    let observations: Vec<DetectedFaceObservation> = res
                        .faces
                        .iter()
                        .map(InferredFace::to_detected_face_observation)
                        .collect();
                    let _ = cache.record_photo_analysis(
                        vault,
                        RecordPhotoAnalysisInput {
                            photo_id,
                            model_id: res.model_id,
                            faces: observations,
                        },
                    )?;
                    hydrated_count += 1;
                }
                Err(FaceInferenceError::UnreadableImage { .. }) => continue,
                Err(err) => return Err(map_inference_error(err)),
            },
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

/// Runs a unified post-sync / external-DB-update hygiene pass on `FaceCache`:
/// 1. Purges local embeddings for students whose `face_consent` was revoked or whose
///    **Forget face data** synced, plus orphaned references, deleted/pruned photos, and jobs.
/// 2. Uses a single SQL JOIN over `face_references` + `students` (with `model_id` awareness) to
///    detect newly synced references not yet hydrated locally and resets affected analysed
///    activities (preserving `Paused` jobs).
/// 3. Reopens any `Completed` activity job when newly synced `Available` (or stale-model) photos
///    are pending for that activity.
pub fn reconcile_face_cache(
    vault: &Vault,
    cache: &mut FaceCache,
    active_model_id: Option<&str>,
) -> Result<FaceCacheReconcileResult, VaultError> {
    let effective_model_id = active_model_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| cache.active_model_id().ok().flatten())
        .unwrap_or_else(|| COREML_FACE_MODEL_ID.to_string());

    let purge = cache.reconcile_privacy_with_vault(vault)?;

    let mut reset_activity_ids: BTreeSet<String> = BTreeSet::new();
    let mut reset_photo_count = 0usize;

    let unhydrated_students =
        cache.find_students_with_unhydrated_references(vault, &effective_model_id)?;
    for student_id in unhydrated_students {
        let reset = cache.reset_analysis_for_student_activities_if_analysed(
            vault,
            &student_id,
            "New synced face reference arrived",
        )?;
        for act_id in reset.reset_activity_ids {
            reset_activity_ids.insert(act_id);
        }
        reset_photo_count += reset.reset_photo_count;
    }

    for job in cache.list_local_face_jobs()? {
        if job.status == LocalFaceJobStatus::Completed {
            if let Ok(progress) =
                cache.derive_activity_job_progress(vault, &job.activity_id, &effective_model_id)
            {
                if progress.pending_photos > 0 {
                    let _ = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
                        activity_id: job.activity_id.clone(),
                        status: LocalFaceJobStatus::Pending,
                        cursor_photo_id: None,
                        message: Some("New photos synced".to_string()),
                    })?;
                    reset_activity_ids.insert(job.activity_id);
                }
            }
        }
    }

    Ok(FaceCacheReconcileResult {
        purge,
        reset_activity_ids: reset_activity_ids.into_iter().collect(),
        reset_photo_count,
    })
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
