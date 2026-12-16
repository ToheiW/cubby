//! UniFFI device-local `FaceCache` & pure-Rust face matcher primitives for iPhone (`ADR-0019`,
//! Phase 3 Ticket 07).
//!
//! Raw 128-d face embeddings stay exclusively in the device-local SQLite `FaceCache` strictly
//! outside the **Vault** directory (marked `isExcludedFromBackup = true` on iOS), while synced
//! `vault.db` holds only opt-in `face_consent`, face-bound **Photo Tags**, **Reference Gallery**
//! pointers, and IoU-keyed rejections/dismissals.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::sync::{Arc, Mutex};

use cubby_core::face_inference::COREML_FACE_MODEL_ID;
use cubby_core::face_matcher::{
    bbox_iou, GalleryAdmission, IOU_MATCH, MIN_REF_SCORE, MIN_REF_SHARPNESS, MIN_REF_WIDTH,
};
use cubby_core::vault::sync::{
    validate_classroom_photo_relative_path, verify_ancestors_no_symlinks, ClassroomMediaKind,
    CLASSROOM_MEDIA_ENROLMENTS_SUBDIR, CLASSROOM_MEDIA_PHOTOS_SUBDIR,
};
use cubby_core::vault::{
    ActivityFaceJobProgress, AddFaceDismissalInput, AddFaceRejectionInput,
    AddPhotoFaceReferenceInput, DetectedFaceObservation, FaceCache, LocalFaceJob,
    LocalFaceJobStatus, NormalizedFaceBox, PhotoTagSource, RecordPhotoAnalysisInput,
    StoreEnrolmentEmbeddingInput, UpsertLocalFaceJobInput, UpsertPhotoTagInput, Vault,
};

use crate::classroom::u32_saturating;
use crate::error::CubbyFfiError;
use crate::photo_coverage::{build_classroom_photo_dto, student_name_lookup, MobileClassroomPhoto};

// ---------------------------------------------------------------------------
// UniFFI Value DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MobileNormalizedFaceBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl From<NormalizedFaceBox> for MobileNormalizedFaceBox {
    fn from(value: NormalizedFaceBox) -> Self {
        Self {
            x: value.x,
            y: value.y,
            w: value.w,
            h: value.h,
        }
    }
}

impl From<MobileNormalizedFaceBox> for NormalizedFaceBox {
    fn from(value: MobileNormalizedFaceBox) -> Self {
        Self {
            x: value.x,
            y: value.y,
            w: value.w,
            h: value.h,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileLocalFaceJobStatus {
    Pending,
    Running,
    Paused,
    Completed,
    Failed,
}

impl From<LocalFaceJobStatus> for MobileLocalFaceJobStatus {
    fn from(value: LocalFaceJobStatus) -> Self {
        match value {
            LocalFaceJobStatus::Pending => Self::Pending,
            LocalFaceJobStatus::Running => Self::Running,
            LocalFaceJobStatus::Paused => Self::Paused,
            LocalFaceJobStatus::Completed => Self::Completed,
            LocalFaceJobStatus::Failed => Self::Failed,
        }
    }
}

impl From<MobileLocalFaceJobStatus> for LocalFaceJobStatus {
    fn from(value: MobileLocalFaceJobStatus) -> Self {
        match value {
            MobileLocalFaceJobStatus::Pending => Self::Pending,
            MobileLocalFaceJobStatus::Running => Self::Running,
            MobileLocalFaceJobStatus::Paused => Self::Paused,
            MobileLocalFaceJobStatus::Completed => Self::Completed,
            MobileLocalFaceJobStatus::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileLocalFaceJob {
    pub activity_id: String,
    pub status: MobileLocalFaceJobStatus,
    pub cursor_photo_id: Option<String>,
    pub message: Option<String>,
    pub updated_at: String,
}

impl From<LocalFaceJob> for MobileLocalFaceJob {
    fn from(value: LocalFaceJob) -> Self {
        Self {
            activity_id: value.activity_id,
            status: value.status.into(),
            cursor_photo_id: value.cursor_photo_id,
            message: value.message,
            updated_at: value.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileActivityFaceJobProgress {
    pub activity_id: String,
    pub job: Option<MobileLocalFaceJob>,
    pub total_photos: u32,
    pub analysed_photos: u32,
    pub unreadable_photos: u32,
    pub pending_photos: u32,
    pub stale_model_photos: u32,
    pub completed_photos: u32,
    pub next_photo_id: Option<String>,
}

impl From<ActivityFaceJobProgress> for MobileActivityFaceJobProgress {
    fn from(value: ActivityFaceJobProgress) -> Self {
        Self {
            activity_id: value.activity_id,
            job: value.job.map(Into::into),
            total_photos: u32_saturating(value.total_photos),
            analysed_photos: u32_saturating(value.analysed_photos),
            unreadable_photos: u32_saturating(value.unreadable_photos),
            pending_photos: u32_saturating(value.pending_photos),
            stale_model_photos: u32_saturating(value.stale_model_photos),
            completed_photos: u32_saturating(value.completed_photos),
            next_photo_id: value.next_photo_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileActivityFaceSuggestion {
    pub photo_id: String,
    pub face_id: String,
    pub face_box: MobileNormalizedFaceBox,
    pub student_id: String,
    pub student_short_name: String,
    pub student_full_name: String,
    pub score: f32,
    pub margin: f32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileFaceMatchCandidate {
    pub student_id: String,
    pub student_short_name: String,
    pub student_full_name: String,
    pub score: f32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileActivityReviewQueueItem {
    pub photo_id: String,
    pub face_id: String,
    pub face_box: MobileNormalizedFaceBox,
    pub candidates: Vec<MobileFaceMatchCandidate>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileActivityFaceEvaluation {
    pub activity_id: String,
    pub model_id: String,
    pub consented_student_count: u32,
    pub eligible_reference_student_count: u32,
    pub is_analysis_eligible: bool,
    pub suggestions: Vec<MobileActivityFaceSuggestion>,
    pub review_queue: Vec<MobileActivityReviewQueueItem>,
    pub job_progress: MobileActivityFaceJobProgress,
}

/// Synced **Reference Gallery** target whose embedding is not yet cached in device-local
/// `FaceCache` for the active CoreML model version.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum MobilePendingReferenceTarget {
    Enrolment {
        face_reference_id: String,
        student_id: String,
        local_file_path: String,
        face_box: MobileNormalizedFaceBox,
    },
    Photo {
        face_reference_id: String,
        student_id: String,
        photo_id: String,
        local_file_path: String,
        face_box: MobileNormalizedFaceBox,
    },
}

/// Pending photo item returned in [`MobileActivityAnalysisPlan::pending_photos`] so the iOS
/// runner can process an entire activity queue without re-querying `prepare_activity_face_analysis`
/// after every single photo.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePendingPhotoTarget {
    pub photo_id: String,
    pub local_file_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileActivityAnalysisPlan {
    pub activity_id: String,
    pub model_id: String,
    pub is_eligible: bool,
    pub did_reset_incompatible_model: bool,
    pub missing_references: Vec<MobilePendingReferenceTarget>,
    pub job_progress: MobileActivityFaceJobProgress,
    pub next_photo_id: Option<String>,
    pub next_photo_local_path: Option<String>,
    pub pending_photos: Vec<MobilePendingPhotoTarget>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileDetectedFaceInput {
    pub face_box: MobileNormalizedFaceBox,
    pub pixel_width: f32,
    pub score: f32,
    pub sharpness: f32,
    pub frontal: bool,
    pub embedding: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileRecordPhotoAnalysisResult {
    pub photo_id: String,
    pub model_id: String,
    pub detected_face_count: u32,
    pub retained_face_count: u32,
    pub discarded_face_count: u32,
    pub reattached_tag_student_ids: Vec<String>,
    pub demoted_tag_student_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileAcceptFaceTagSource {
    FaceChip,
    ReviewQueue,
}

impl From<MobileAcceptFaceTagSource> for PhotoTagSource {
    fn from(value: MobileAcceptFaceTagSource) -> Self {
        match value {
            MobileAcceptFaceTagSource::FaceChip => Self::FaceChip,
            MobileAcceptFaceTagSource::ReviewQueue => Self::ReviewQueue,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileAcceptFaceTagInput {
    pub photo_id: String,
    pub student_id: String,
    pub face_id: Option<String>,
    pub face_box: MobileNormalizedFaceBox,
    pub source: MobileAcceptFaceTagSource,
    /// Optional list of candidate `student_id`s to record IoU-keyed `face_rejections` for
    /// (used by Review banner **`Not listed`** when rejecting top-3 candidates while picking a
    /// different student from the roster).
    pub reject_student_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileAcceptFaceTagResult {
    pub photo: MobileClassroomPhoto,
    pub appended_reference_id: Option<String>,
    pub triggered_analysis_reset: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct MobileFaceCacheReconcileResult {
    pub purged_student_ids: Vec<String>,
    pub deleted_photo_face_count: u32,
    pub deleted_enrolment_embedding_count: u32,
    pub deleted_orphaned_photo_state_count: u32,
    pub reset_activity_ids: Vec<String>,
    pub reset_photo_count: u32,
}

// ---------------------------------------------------------------------------
// Path Resolution Helpers (strictly validated inside managed media subdirs)
// ---------------------------------------------------------------------------

fn resolve_inference_media_path(
    vault: &Vault,
    relative_path: &str,
    expected_kind: ClassroomMediaKind,
) -> Option<String> {
    let (media_kind, clean_rel) = validate_classroom_photo_relative_path(relative_path).ok()?;
    if media_kind != expected_kind {
        return None;
    }
    if verify_ancestors_no_symlinks(vault.root(), &clean_rel).is_err() {
        return None;
    }
    let candidate = vault.root().join(&clean_rel);
    let meta = fs::symlink_metadata(&candidate).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let subspace = match expected_kind {
        ClassroomMediaKind::Photo => CLASSROOM_MEDIA_PHOTOS_SUBDIR,
        ClassroomMediaKind::Enrolment => CLASSROOM_MEDIA_ENROLMENTS_SUBDIR,
        ClassroomMediaKind::Avatar | ClassroomMediaKind::Cover => return None,
    };
    let subspace_root = vault.root().join("classroom_photos").join(subspace);
    let canon_root = fs::canonicalize(&subspace_root).ok()?;
    let canon_file = fs::canonicalize(&candidate).ok()?;
    if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
        return None;
    }
    Some(canon_file.to_string_lossy().into_owned())
}

fn ensure_compatible_model(
    cache: &mut FaceCache,
    active_model_id: &str,
) -> Result<bool, CubbyFfiError> {
    if cache.has_incompatible_model_embeddings(active_model_id)? {
        let _ = cache.reset_for_model_version(active_model_id)?;
        return Ok(true);
    }
    Ok(false)
}

fn compute_activity_eligibility(
    vault: &Vault,
    activity_id: &str,
) -> Result<(u32, u32, bool), CubbyFfiError> {
    let consented = vault.list_consented_students_for_activity(activity_id)?;
    let refs = vault.list_face_references_for_activity_roster(activity_id)?;
    let students_with_refs: HashSet<&str> = refs.iter().map(|r| r.student_id.as_str()).collect();
    let eligible_ref_student_count = u32_saturating(students_with_refs.len());
    let is_eligible = !students_with_refs.is_empty();
    Ok((
        u32_saturating(consented.len()),
        eligible_ref_student_count,
        is_eligible,
    ))
}

fn require_face_cache(vault: &Vault) -> Result<Arc<Mutex<FaceCache>>, CubbyFfiError> {
    vault.face_cache().ok_or_else(|| CubbyFfiError::Validation {
        message: "Device-local FaceCache is not configured for this Vault yet.".to_string(),
    })
}

// ---------------------------------------------------------------------------
// Core Operations
// ---------------------------------------------------------------------------

pub fn get_activity_face_evaluation(
    vault: &Vault,
    activity_id: &str,
    active_model_id: &str,
) -> Result<MobileActivityFaceEvaluation, CubbyFfiError> {
    let cache_arc = require_face_cache(vault)?;
    let activity = vault.get_photo_activity(activity_id)?;
    let student_names = student_name_lookup(vault, &activity.class_id)?;
    let (consented_count, eligible_ref_student_count, is_eligible) =
        compute_activity_eligibility(vault, activity_id)?;

    let eval = {
        let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
            message: "FaceCache mutex poisoned".to_string(),
        })?;
        let _ = ensure_compatible_model(&mut cache, active_model_id)?;
        cache.evaluate_activity_faces(vault, activity_id, active_model_id)?
    };

    let suggestions = eval
        .suggestions
        .into_iter()
        .map(|s| {
            let (short_name, full_name) = student_names
                .get(&s.student_id)
                .cloned()
                .unwrap_or_else(|| (s.student_id.clone(), s.student_id.clone()));
            MobileActivityFaceSuggestion {
                photo_id: s.photo_id,
                face_id: s.face_id,
                face_box: s.face_box.into(),
                student_id: s.student_id,
                student_short_name: short_name,
                student_full_name: full_name,
                score: s.score,
                margin: s.margin,
            }
        })
        .collect();

    let review_queue = eval
        .review_queue
        .into_iter()
        .map(|item| {
            let candidates = item
                .candidates
                .into_iter()
                .map(|c| {
                    let (short_name, full_name) = student_names
                        .get(&c.student_id)
                        .cloned()
                        .unwrap_or_else(|| (c.student_id.clone(), c.student_id.clone()));
                    MobileFaceMatchCandidate {
                        student_id: c.student_id,
                        student_short_name: short_name,
                        student_full_name: full_name,
                        score: c.score,
                    }
                })
                .collect();
            MobileActivityReviewQueueItem {
                photo_id: item.photo_id,
                face_id: item.face_id,
                face_box: item.face_box.into(),
                candidates,
            }
        })
        .collect();

    Ok(MobileActivityFaceEvaluation {
        activity_id: eval.activity_id,
        model_id: eval.model_id,
        consented_student_count: consented_count,
        eligible_reference_student_count: eligible_ref_student_count,
        is_analysis_eligible: is_eligible,
        suggestions,
        review_queue,
        job_progress: eval.job_progress.into(),
    })
}

pub fn prepare_activity_face_analysis(
    vault: &Vault,
    activity_id: &str,
    active_model_id: &str,
) -> Result<MobileActivityAnalysisPlan, CubbyFfiError> {
    let cache_arc = require_face_cache(vault)?;
    let _ = vault.get_photo_activity(activity_id)?;
    let (_, _, is_eligible) = compute_activity_eligibility(vault, activity_id)?;

    let (did_reset, missing_references, job_progress, pending_photo_ids) = {
        let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
            message: "FaceCache mutex poisoned".to_string(),
        })?;
        let did_reset = ensure_compatible_model(&mut cache, active_model_id)?;
        let (progress, pending_ids) =
            cache.derive_activity_job_progress_and_pending_ids(vault, activity_id, active_model_id)?;

        let mut missing = Vec::new();
        if is_eligible {
            let refs = vault.list_face_references_for_activity_roster(activity_id)?;
            let mut seen_ref_photo_ids: HashSet<String> = HashSet::new();
            for fref in refs {
                if let (Some(ref rel_path), Some(ref sha)) =
                    (&fref.enrolment_relative_path, &fref.enrolment_sha256)
                {
                    if !cache.has_cached_enrolment_embedding(
                        &fref.id,
                        sha,
                        Some(active_model_id),
                    )? {
                        if let Some(local_file_path) = resolve_inference_media_path(
                            vault,
                            rel_path,
                            ClassroomMediaKind::Enrolment,
                        ) {
                            missing.push(MobilePendingReferenceTarget::Enrolment {
                                face_reference_id: fref.id,
                                student_id: fref.student_id,
                                local_file_path,
                                face_box: fref.face_box.into(),
                            });
                        }
                    }
                } else if let Some(ref photo_id) = fref.photo_id {
                    if let Ok(photo) = vault.get_classroom_photo(photo_id) {
                        if let Some(matching_face_id) =
                            cache.find_best_cached_photo_reference_face_id(
                                &photo.id,
                                &photo.content_sha256,
                                fref.face_box,
                                Some(active_model_id),
                            )?
                        {
                            if !cache.has_photo_reference_link(&fref.id)? {
                                cache.attach_photo_reference_link(
                                    &matching_face_id,
                                    &fref.student_id,
                                    &fref.id,
                                )?;
                            }
                        } else if seen_ref_photo_ids.insert(photo.id.clone()) {
                            if let Some(local_file_path) = resolve_inference_media_path(
                                vault,
                                &photo.relative_path,
                                ClassroomMediaKind::Photo,
                            ) {
                                missing.push(MobilePendingReferenceTarget::Photo {
                                    face_reference_id: fref.id,
                                    student_id: fref.student_id,
                                    photo_id: photo.id,
                                    local_file_path,
                                    face_box: fref.face_box.into(),
                                });
                            }
                        }
                    }
                }
            }
        }
        (did_reset, missing, progress, pending_ids)
    };

    let pending_photos: Vec<MobilePendingPhotoTarget> = if is_eligible {
        let photos = vault.list_classroom_photos_for_activity(activity_id)?;
        let rel_path_by_id: HashMap<String, String> = photos
            .into_iter()
            .map(|p| (p.id, p.relative_path))
            .collect();
        pending_photo_ids
            .into_iter()
            .map(|pid| {
                let local_file_path = rel_path_by_id.get(&pid).and_then(|rel_path| {
                    resolve_inference_media_path(vault, rel_path, ClassroomMediaKind::Photo)
                });
                MobilePendingPhotoTarget {
                    photo_id: pid,
                    local_file_path,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let (next_photo_id, next_photo_local_path) = if let Some(first) = pending_photos.first() {
        (Some(first.photo_id.clone()), first.local_file_path.clone())
    } else {
        (None, None)
    };

    Ok(MobileActivityAnalysisPlan {
        activity_id: activity_id.to_string(),
        model_id: active_model_id.to_string(),
        is_eligible,
        did_reset_incompatible_model: did_reset,
        missing_references,
        job_progress: job_progress.into(),
        next_photo_id,
        next_photo_local_path,
        pending_photos,
    })
}

pub fn store_face_enrolment_embedding(
    vault: &Vault,
    face_reference_id: String,
    model_id: String,
    embedding: Vec<f32>,
) -> Result<bool, CubbyFfiError> {
    let cache_arc = require_face_cache(vault)?;
    let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
        message: "FaceCache mutex poisoned".to_string(),
    })?;
    let _ = ensure_compatible_model(&mut cache, &model_id)?;
    let result = cache.store_enrolment_embedding(
        vault,
        StoreEnrolmentEmbeddingInput {
            face_reference_id,
            model_id,
            embedding,
        },
    )?;
    Ok(result.triggered_analysis_reset)
}

pub fn record_photo_face_analysis(
    vault: &mut Vault,
    photo_id: String,
    model_id: String,
    faces: Vec<MobileDetectedFaceInput>,
) -> Result<MobileRecordPhotoAnalysisResult, CubbyFfiError> {
    let cache_arc = require_face_cache(vault)?;
    let observations: Vec<DetectedFaceObservation> = faces
        .into_iter()
        .map(|f| DetectedFaceObservation {
            face_box: f.face_box.into(),
            pixel_width: f.pixel_width,
            score: f.score,
            sharpness: f.sharpness,
            frontal: f.frontal,
            embedding: f.embedding,
        })
        .collect();

    let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
        message: "FaceCache mutex poisoned".to_string(),
    })?;
    let _ = ensure_compatible_model(&mut cache, &model_id)?;
    let res = cache.record_photo_analysis(
        vault,
        RecordPhotoAnalysisInput {
            photo_id,
            model_id,
            faces: observations,
        },
    )?;
    Ok(MobileRecordPhotoAnalysisResult {
        photo_id: res.photo_id,
        model_id: res.model_id,
        detected_face_count: u32_saturating(res.detected_face_count),
        retained_face_count: u32_saturating(res.retained_face_count),
        discarded_face_count: u32_saturating(res.discarded_face_count),
        reattached_tag_student_ids: res.reattached_tag_student_ids,
        demoted_tag_student_ids: res.demoted_tag_student_ids,
    })
}

pub fn mark_photo_face_unreadable(
    vault: &Vault,
    photo_id: String,
    model_id: Option<String>,
    reason: String,
) -> Result<(), CubbyFfiError> {
    let cache_arc = require_face_cache(vault)?;
    let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
        message: "FaceCache mutex poisoned".to_string(),
    })?;
    let _ = cache.mark_photo_unreadable(vault, &photo_id, model_id.as_deref(), &reason)?;
    Ok(())
}

pub fn checkpoint_local_face_job(
    vault: &Vault,
    activity_id: String,
    status: MobileLocalFaceJobStatus,
    cursor_photo_id: Option<String>,
    message: Option<String>,
) -> Result<MobileLocalFaceJob, CubbyFfiError> {
    let cache_arc = require_face_cache(vault)?;
    let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
        message: "FaceCache mutex poisoned".to_string(),
    })?;
    let job = cache.upsert_local_face_job(UpsertLocalFaceJobInput {
        activity_id,
        status: status.into(),
        cursor_photo_id,
        message,
    })?;
    Ok(job.into())
}

/// Accepts a clear `Name ✓` chip or Review Queue pick (including `Not listed` roster picks):
/// - Records `PhotoTag` provenance (`face chip` / `review queue`) with face box.
/// - **Never** raises manual `activity_rosters.photo_count`.
/// - Writes IoU-keyed `face_rejections` for any `reject_student_ids` (excluding `student_id`).
/// - For opted-in students, auto-appends a quality-gated (`frontal`, `score >= 0.80`,
///   `sharpness >= 40.0`), non-duplicate (`< 0.97`) photo-backed **Reference Gallery** entry up
///   to the 20-slot cap (`GALLERY_CAP = 20`).
pub fn accept_face_suggestion(
    vault: &mut Vault,
    input: MobileAcceptFaceTagInput,
) -> Result<MobileAcceptFaceTagResult, CubbyFfiError> {
    let face_box: NormalizedFaceBox = input.face_box.into();
    face_box.validate()?;

    // 1. Upsert face-bound PhotoTag (never alters manual activity_rosters.photo_count).
    let _ = vault.upsert_photo_tag(UpsertPhotoTagInput {
        photo_id: input.photo_id.clone(),
        student_id: input.student_id.clone(),
        source: input.source.into(),
        face_box: Some(face_box),
    })?;

    // 2. Record IoU-keyed rejections for any rejected rival candidates (e.g. `Not listed`).
    for reject_sid in &input.reject_student_ids {
        if reject_sid != &input.student_id {
            let _ = vault.add_face_rejection(AddFaceRejectionInput {
                photo_id: input.photo_id.clone(),
                student_id: reject_sid.clone(),
                face_box,
            })?;
        }
    }

    // 3. Auto-append quality-gated, non-duplicate photo-backed reference up to 20 slots for
    //    opted-in students when FaceCache holds the matching face embedding.
    let mut appended_reference_id: Option<String> = None;
    let mut triggered_analysis_reset = false;

    let student = vault.get_student(&input.student_id)?;
    if student.face_consent {
        if let Some(cache_arc) = vault.face_cache() {
            // Find matching cached face and check quality + gallery admission without holding the
            // cache lock across Vault mutations.
            let candidate_to_admit: Option<(String, NormalizedFaceBox, Vec<f32>, String)> = {
                let cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
                    message: "FaceCache mutex poisoned".to_string(),
                })?;
                let cached_faces = cache.list_cached_photo_faces(&input.photo_id)?;
                let target_box = face_box.to_face_box();

                let matched = input
                    .face_id
                    .as_deref()
                    .and_then(|fid| cached_faces.iter().find(|f| f.id == fid))
                    .or_else(|| {
                        cached_faces
                            .iter()
                            .filter_map(|f| {
                                let iou = bbox_iou(target_box, f.face_box.to_face_box());
                                (iou >= IOU_MATCH).then_some((iou, f))
                            })
                            .max_by(|a, b| a.0.total_cmp(&b.0))
                            .map(|(_, f)| f)
                    });

                if let Some(face) = matched {
                    let passes_quality = face.frontal
                        && face.pixel_width.is_finite()
                        && face.pixel_width >= MIN_REF_WIDTH
                        && face.score.is_finite()
                        && face.score >= MIN_REF_SCORE
                        && face.sharpness.is_finite()
                        && face.sharpness >= MIN_REF_SHARPNESS;
                    if passes_quality {
                        let admission = cache.evaluate_photo_reference_admission(
                            vault,
                            &input.student_id,
                            &face.embedding,
                            &face.model_id,
                        )?;
                        if admission == GalleryAdmission::Admit {
                            Some((
                                face.id.clone(),
                                face.face_box,
                                face.embedding.clone(),
                                face.model_id.clone(),
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            if let Some((matched_face_id, matched_box, matched_embedding, matched_model_id)) =
                candidate_to_admit
            {
                let new_ref = vault.add_photo_face_reference(AddPhotoFaceReferenceInput {
                    student_id: input.student_id.clone(),
                    photo_id: input.photo_id.clone(),
                    face_box: matched_box,
                })?;
                let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
                    message: "FaceCache mutex poisoned".to_string(),
                })?;
                cache.attach_photo_reference_link(&matched_face_id, &input.student_id, &new_ref.id)?;
                let reset = cache.on_photo_reference_added(
                    vault,
                    &input.student_id,
                    &new_ref.id,
                    &matched_embedding,
                    &matched_model_id,
                )?;
                appended_reference_id = Some(new_ref.id);
                triggered_analysis_reset = reset.triggered_analysis_reset;
            }
        }
    }

    let photo = build_classroom_photo_dto(vault, &input.photo_id)?;
    Ok(MobileAcceptFaceTagResult {
        photo,
        appended_reference_id,
        triggered_analysis_reset,
    })
}

pub fn reject_face_suggestion(
    vault: &mut Vault,
    photo_id: String,
    student_id: String,
    face_box: MobileNormalizedFaceBox,
) -> Result<(), CubbyFfiError> {
    let _ = vault.add_face_rejection(AddFaceRejectionInput {
        photo_id,
        student_id,
        face_box: face_box.into(),
    })?;
    Ok(())
}

pub fn dismiss_face_box(
    vault: &mut Vault,
    photo_id: String,
    face_box: MobileNormalizedFaceBox,
) -> Result<(), CubbyFfiError> {
    let _ = vault.add_face_dismissal(AddFaceDismissalInput {
        photo_id,
        face_box: face_box.into(),
    })?;
    Ok(())
}

/// Post-sync privacy purge & staleness reconciliation (`ADR-0019`, Ticket 07):
/// 1. Purges all local cached vectors for any child whose `face_consent` was revoked or whose
///    **Forget face data** synced from MacBook, plus orphaned refs/photos/jobs.
/// 2. Detects newly synced `face_references` (enrolment or photo-backed) that are not yet embedded
///    locally and marks affected rostered activities for on-demand local analysis.
/// 3. Marks any `Completed` activity job with newly synced unanalysed photos back to `Pending`.
pub fn reconcile_face_cache(
    vault: &Vault,
    active_model_id: Option<&str>,
) -> Result<MobileFaceCacheReconcileResult, CubbyFfiError> {
    let Some(cache_arc) = vault.face_cache() else {
        return Ok(MobileFaceCacheReconcileResult::default());
    };
    let mut cache = cache_arc.lock().map_err(|_| CubbyFfiError::Internal {
        message: "FaceCache mutex poisoned".to_string(),
    })?;

    let effective_model_id = active_model_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| cache.active_model_id().ok().flatten())
        .unwrap_or_else(|| COREML_FACE_MODEL_ID.to_string());

    let purge = cache.reconcile_privacy_with_vault(vault)?;

    let mut reset_activity_ids: BTreeSet<String> = BTreeSet::new();
    let mut reset_photo_count = 0usize;

    // Detect consented students whose synced face_references are not yet embedded locally.
    let classes = vault.list_classes(true)?;
    let mut photo_sha_cache: HashMap<String, Option<String>> = HashMap::new();
    for class in classes {
        let students = vault.list_students(&class.id, true)?;
        for student in students {
            if !student.face_consent {
                continue;
            }
            let refs = vault.list_face_references_for_student(&student.id)?;
            if refs.is_empty() {
                continue;
            }
            let mut has_uncached_ref = false;
            for fref in &refs {
                if let Some(ref sha) = fref.enrolment_sha256 {
                    if !cache.has_cached_enrolment_embedding(
                        &fref.id,
                        sha,
                        Some(&effective_model_id),
                    )? {
                        has_uncached_ref = true;
                        break;
                    }
                } else if let Some(ref photo_id) = fref.photo_id {
                    let expected_sha = if let Some(cached) = photo_sha_cache.get(photo_id) {
                        cached.clone()
                    } else {
                        let sha = vault
                            .get_classroom_photo(photo_id)
                            .ok()
                            .filter(|p| p.file_state == cubby_core::vault::PhotoFileState::Available)
                            .map(|p| p.content_sha256);
                        photo_sha_cache.insert(photo_id.clone(), sha.clone());
                        sha
                    };
                    if let Some(sha) = expected_sha {
                        if !cache.has_cached_photo_reference_face(
                            photo_id,
                            &sha,
                            fref.face_box,
                            Some(&effective_model_id),
                        )? {
                            has_uncached_ref = true;
                            break;
                        }
                    }
                }
            }

            if has_uncached_ref {
                let reset = cache.reset_analysis_for_student_activities(
                    vault,
                    &student.id,
                    Some("New face references synced"),
                )?;
                for act_id in reset.reset_activity_ids {
                    reset_activity_ids.insert(act_id);
                }
                reset_photo_count += reset.reset_photo_count;
            }
        }
    }

    // Mark completed jobs back to pending whenever newly synced photos arrived for that Activity.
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

    Ok(MobileFaceCacheReconcileResult {
        purged_student_ids: purge.purged_student_ids,
        deleted_photo_face_count: u32_saturating(purge.deleted_photo_face_count),
        deleted_enrolment_embedding_count: u32_saturating(purge.deleted_enrolment_embedding_count),
        deleted_orphaned_photo_state_count: u32_saturating(
            purge.deleted_orphaned_photo_state_count,
        ),
        reset_activity_ids: reset_activity_ids.into_iter().collect(),
        reset_photo_count: u32_saturating(reset_photo_count),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use cubby_core::face_matcher::EMBEDDING_DIM;
    use cubby_core::vault::{
        CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput, CreateStudentInput,
        ImportClassroomPhotoBytesInput,
    };
    use tempfile::TempDir;

    use super::*;
    use crate::CubbyMobileEngine;

    fn unit_vec(primary_idx: usize, secondary: Option<(usize, f32)>) -> Vec<f32> {
        let mut v = vec![0.0_f32; EMBEDDING_DIM];
        v[primary_idx] = 1.0;
        if let Some((idx, weight)) = secondary {
            v[idx] = weight;
        }
        cubby_core::face_matcher::l2_normalize(&v).expect("unit vector")
    }

    #[tokio::test]
    async fn face_cache_rejects_in_vault_path_and_supports_full_matching_accept_reject_dismiss_reconcile_loop() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CubbyVault");
        let outside_cache = dir
            .path()
            .join("CubbyLocal")
            .join("FaceCache")
            .join("face-cache.sqlite");

        // Seed a Vault with Class, Semester, 2 students (Maya consented + enrolment, Leo consented + enrolment), and an Activity.
        let (class_id, _sem_id, act_id, maya_id, leo_id, maya_ref_id, leo_ref_id, p1_id, p2_id, p3_id) = {
            let mut vault = crate::create_mobile_vault(&vault_root).expect("create vault");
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
                    face_consent: Some(true),
                    ..Default::default()
                })
                .expect("maya");
            let leo = vault
                .create_student(CreateStudentInput {
                    class_id: cls.id.clone(),
                    full_name: "Leo Park".to_string(),
                    short_name: "Leo".to_string(),
                    face_consent: Some(true),
                    ..Default::default()
                })
                .expect("leo");
            let act = vault
                .create_photo_activity(CreatePhotoActivityInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    name: "Leaf Rubbings".to_string(),
                    activity_date: "2026-10-15".to_string(),
                    ..Default::default()
                })
                .expect("act");

            let box_a = NormalizedFaceBox {
                x: 0.1,
                y: 0.1,
                w: 0.3,
                h: 0.3,
            };
            let maya_ref = vault
                .add_enrolment_face_reference_from_bytes(
                    &maya.id,
                    "maya_ref.jpg",
                    b"fake-maya-ref",
                    box_a,
                )
                .expect("maya ref");
            let leo_ref = vault
                .add_enrolment_face_reference_from_bytes(
                    &leo.id,
                    "leo_ref.jpg",
                    b"fake-leo-ref",
                    box_a,
                )
                .expect("leo ref");

            let p1 = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "p1.jpg".to_string(),
                    bytes: b"photo-1".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p1");
            let p2 = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "p2.jpg".to_string(),
                    bytes: b"photo-2".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p2");
            let p3 = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "p3.jpg".to_string(),
                    bytes: b"photo-3".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p3");

            (
                cls.id,
                sem.id,
                act.id,
                maya.id,
                leo.id,
                maya_ref.id,
                leo_ref.id,
                p1.id,
                p2.id,
                p3.id,
            )
        };
        let _ = class_id;

        let engine = CubbyMobileEngine::open_existing(vault_root.to_string_lossy().into_owned())
            .expect("open engine");

        // 1. Inside-Vault path must be strictly rejected (ADR-0019).
        let bad_path = vault_root.join("face-cache.sqlite");
        assert!(engine
            .configure_face_cache(bad_path.to_string_lossy().into_owned())
            .await
            .is_err());

        // 2. Outside-Vault path succeeds.
        engine
            .configure_face_cache(outside_cache.to_string_lossy().into_owned())
            .await
            .expect("configure face cache");
        assert!(outside_cache.exists());

        // 3. Prepare plan discovers both missing enrolment references and first pending photo.
        let model_id = COREML_FACE_MODEL_ID.to_string();
        let plan = engine
            .prepare_activity_face_analysis(act_id.clone(), model_id.clone())
            .await
            .expect("plan");
        assert!(plan.is_eligible);
        assert_eq!(plan.missing_references.len(), 2);
        assert_eq!(plan.next_photo_id.as_deref(), Some(p1_id.as_str()));
        assert!(plan.next_photo_local_path.is_some());

        // 4. Store enrolment embeddings for Maya (axis 0) and Leo (axis 1).
        let maya_emb = unit_vec(0, None);
        let leo_emb = unit_vec(1, None);
        let _ = engine
            .store_face_enrolment_embedding(maya_ref_id.clone(), model_id.clone(), maya_emb.clone())
            .await
            .expect("store maya emb");
        let _ = engine
            .store_face_enrolment_embedding(leo_ref_id.clone(), model_id.clone(), leo_emb.clone())
            .await
            .expect("store leo emb");

        // 5. Record photo 1 with a clear Maya match (slightly varied vector < 0.97 cosine so it
        //    qualifies for automatic Reference Gallery append upon acceptance!) and a stranger face
        //    (axis 2, must be discarded by consent-scoped retention).
        let maya_photo_emb = unit_vec(0, Some((3, 0.30))); // cos(maya) ~= 0.957 (< 0.97, >= 0.60, margin > 0.30)
        let stranger_emb = unit_vec(2, None);
        let face_box_1 = MobileNormalizedFaceBox {
            x: 0.15,
            y: 0.15,
            w: 0.28,
            h: 0.28,
        };
        let rec1 = engine
            .record_photo_face_analysis(
                p1_id.clone(),
                model_id.clone(),
                vec![
                    MobileDetectedFaceInput {
                        face_box: face_box_1,
                        pixel_width: 140.0,
                        score: 0.95,
                        sharpness: 85.0,
                        frontal: true,
                        embedding: maya_photo_emb,
                    },
                    MobileDetectedFaceInput {
                        face_box: MobileNormalizedFaceBox {
                            x: 0.6,
                            y: 0.2,
                            w: 0.2,
                            h: 0.2,
                        },
                        pixel_width: 120.0,
                        score: 0.90,
                        sharpness: 70.0,
                        frontal: true,
                        embedding: stranger_emb,
                    },
                ],
            )
            .await
            .expect("record p1");
        assert_eq!(rec1.detected_face_count, 2);
        assert_eq!(rec1.retained_face_count, 1);
        assert_eq!(rec1.discarded_face_count, 1);

        // 6. Record photo 2 with an ambiguous Maya/Leo face -> ReviewQueue!
        let ambiguous_emb = unit_vec(0, Some((1, 0.92))); // cos(maya) ~= 0.736, cos(leo) ~= 0.677, margin < 0.30
        let face_box_2 = MobileNormalizedFaceBox {
            x: 0.2,
            y: 0.2,
            w: 0.3,
            h: 0.3,
        };
        let _ = engine
            .record_photo_face_analysis(
                p2_id.clone(),
                model_id.clone(),
                vec![MobileDetectedFaceInput {
                    face_box: face_box_2,
                    pixel_width: 130.0,
                    score: 0.92,
                    sharpness: 60.0,
                    frontal: true,
                    embedding: ambiguous_emb,
                }],
            )
            .await
            .expect("record p2");

        // 7. Mark photo 3 unreadable and checkpoint job.
        engine
            .mark_photo_face_unreadable(
                p3_id.clone(),
                Some(model_id.clone()),
                "corrupt_image: truncated jpeg".to_string(),
            )
            .await
            .expect("mark p3 unreadable");
        let job = engine
            .checkpoint_local_face_job(
                act_id.clone(),
                MobileLocalFaceJobStatus::Completed,
                None,
                None,
            )
            .await
            .expect("checkpoint");
        assert_eq!(job.status, MobileLocalFaceJobStatus::Completed);

        // 8. Evaluate activity faces: 1 clear suggestion (Maya on p1), 1 review item (Maya + Leo on p2).
        let eval = engine
            .get_activity_face_evaluation(act_id.clone(), model_id.clone())
            .await
            .expect("eval");
        assert!(eval.is_analysis_eligible);
        assert_eq!(eval.job_progress.analysed_photos, 2);
        assert_eq!(eval.job_progress.unreadable_photos, 1);
        assert_eq!(eval.job_progress.pending_photos, 0);
        assert_eq!(eval.suggestions.len(), 1);
        assert_eq!(eval.suggestions[0].student_id, maya_id);
        assert_eq!(eval.suggestions[0].student_short_name, "Maya");
        assert_eq!(eval.review_queue.len(), 1);
        assert_eq!(eval.review_queue[0].photo_id, p2_id);
        assert_eq!(eval.review_queue[0].candidates.len(), 2);

        // 9. Accept Maya's Name ✓ chip -> records FaceChip provenance, auto-appends photo ref,
        //    and NEVER bumps manual photo_count!
        let accepted = engine
            .accept_face_suggestion(MobileAcceptFaceTagInput {
                photo_id: p1_id.clone(),
                student_id: maya_id.clone(),
                face_id: Some(eval.suggestions[0].face_id.clone()),
                face_box: face_box_1,
                source: MobileAcceptFaceTagSource::FaceChip,
                reject_student_ids: vec![],
            })
            .await
            .expect("accept maya chip");
        assert!(accepted.appended_reference_id.is_some());
        assert_eq!(accepted.photo.tags.len(), 1);
        assert_eq!(
            accepted.photo.tags[0].source,
            crate::photo_coverage::MobilePhotoTagSource::FaceChip
        );
        assert!(accepted.photo.tags[0].face_box.is_some());

        let detail = engine
            .get_photo_activity_detail(act_id.clone())
            .await
            .expect("detail");
        let maya_roster = detail
            .roster
            .iter()
            .find(|r| r.student_id == maya_id)
            .expect("maya roster");
        assert_eq!(maya_roster.photo_count, 0, "Accepting Name ✓ must NEVER raise manual photo_count");
        assert_eq!(maya_roster.tagged_photo_count, 1);

        // 10. Dismiss review face on p2 -> disappears from review queue cleanly.
        engine
            .dismiss_face_box(p2_id.clone(), face_box_2)
            .await
            .expect("dismiss p2");
        let eval_after_dismiss = engine
            .get_activity_face_evaluation(act_id.clone(), model_id.clone())
            .await
            .expect("eval after dismiss");
        assert!(eval_after_dismiss.suggestions.is_empty());
        assert!(eval_after_dismiss.review_queue.is_empty());

        // 11. Simulate remote MacBook Forget face data for Maya & revoke consent -> post-sync
        //     reconcile_face_cache immediately purges Maya's local vectors on iPhone while keeping
        //     Leo's cached enrolment embedding intact!
        {
            let mut peer_vault = crate::open_mobile_vault(&vault_root).expect("reopen vault");
            let _ = peer_vault
                .forget_student_face_data(&maya_id)
                .expect("forget maya");
            let _ = peer_vault
                .set_student_face_consent(&maya_id, false)
                .expect("revoke maya consent");
        }
        let reconcile = engine
            .reconcile_face_cache(Some(model_id.clone()))
            .await
            .expect("reconcile");
        assert!(reconcile.purged_student_ids.contains(&maya_id));
        assert!(reconcile.deleted_enrolment_embedding_count >= 1);
        assert!(reconcile.deleted_photo_face_count >= 1);

        // Verify Leo's enrolment embedding is still cached while Maya has zero cached vectors.
        let cache_check = FaceCache::open_for_vault(
            &outside_cache,
            &crate::open_mobile_vault(&vault_root).expect("vault"),
        )
        .expect("open cache check");
        assert!(cache_check
            .list_cached_enrolment_embeddings_for_student(&maya_id)
            .expect("maya enrols")
            .is_empty());
        assert!(cache_check
            .list_cached_photo_faces(&p1_id)
            .expect("p1 faces")
            .is_empty());
        assert_eq!(
            cache_check
                .list_cached_enrolment_embeddings_for_student(&leo_id)
                .expect("leo enrols")
                .len(),
            1
        );

        let _ = fs::remove_file(&outside_cache);
    }

    #[tokio::test]
    async fn accept_face_suggestion_enforces_duplicate_gate_20_slot_cap_not_listed_rejections_and_sync_staleness_reset() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("CubbyVault");
        let outside_cache = dir
            .path()
            .join("CubbyLocal")
            .join("FaceCache")
            .join("face-cache.sqlite");

        let (act_id, maya_id, leo_id, zoe_id, maya_ref_id, leo_ref_id, p1_id, p2_id) = {
            let mut vault = crate::create_mobile_vault(&vault_root).expect("create vault");
            let cls = vault
                .create_class(CreateClassInput {
                    name: "K2 Foxes".to_string(),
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
                    face_consent: Some(true),
                    ..Default::default()
                })
                .expect("maya");
            let leo = vault
                .create_student(CreateStudentInput {
                    class_id: cls.id.clone(),
                    full_name: "Leo Park".to_string(),
                    short_name: "Leo".to_string(),
                    face_consent: Some(true),
                    ..Default::default()
                })
                .expect("leo");
            let zoe = vault
                .create_student(CreateStudentInput {
                    class_id: cls.id.clone(),
                    full_name: "Zoe Lin".to_string(),
                    short_name: "Zoe".to_string(),
                    face_consent: Some(false),
                    ..Default::default()
                })
                .expect("zoe");
            let act = vault
                .create_photo_activity(CreatePhotoActivityInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    name: "Clay Bowls".to_string(),
                    activity_date: "2026-10-16".to_string(),
                    ..Default::default()
                })
                .expect("act");

            let box_a = NormalizedFaceBox {
                x: 0.1,
                y: 0.1,
                w: 0.3,
                h: 0.3,
            };
            let maya_ref = vault
                .add_enrolment_face_reference_from_bytes(
                    &maya.id,
                    "maya_ref.jpg",
                    b"maya-enrol",
                    box_a,
                )
                .expect("maya ref");
            let leo_ref = vault
                .add_enrolment_face_reference_from_bytes(
                    &leo.id,
                    "leo_ref.jpg",
                    b"leo-enrol",
                    box_a,
                )
                .expect("leo ref");
            let p1 = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "p1.jpg".to_string(),
                    bytes: b"p1-bytes".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p1");
            let p2 = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "p2.jpg".to_string(),
                    bytes: b"p2-bytes".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p2");
            (act.id, maya.id, leo.id, zoe.id, maya_ref.id, leo_ref.id, p1.id, p2.id)
        };

        let engine = CubbyMobileEngine::open_existing(vault_root.to_string_lossy().into_owned())
            .expect("open engine");
        engine
            .configure_face_cache(outside_cache.to_string_lossy().into_owned())
            .await
            .expect("configure cache");

        let model_id = COREML_FACE_MODEL_ID.to_string();
        let maya_emb = unit_vec(0, None);
        let leo_emb = unit_vec(1, None);
        let _ = engine
            .store_face_enrolment_embedding(maya_ref_id, model_id.clone(), maya_emb.clone())
            .await
            .expect("maya emb");
        let _ = engine
            .store_face_enrolment_embedding(leo_ref_id, model_id.clone(), leo_emb.clone())
            .await
            .expect("leo emb");

        let box_1 = MobileNormalizedFaceBox {
            x: 0.2,
            y: 0.2,
            w: 0.25,
            h: 0.25,
        };
        // Photo 1 has near-duplicate embedding of Maya (cos == 1.0 >= 0.97) -> must NOT append duplicate ref!
        let _ = engine
            .record_photo_face_analysis(
                p1_id.clone(),
                model_id.clone(),
                vec![MobileDetectedFaceInput {
                    face_box: box_1,
                    pixel_width: 140.0,
                    score: 0.96,
                    sharpness: 90.0,
                    frontal: true,
                    embedding: maya_emb.clone(),
                }],
            )
            .await
            .expect("record p1");

        let accept_dup = engine
            .accept_face_suggestion(MobileAcceptFaceTagInput {
                photo_id: p1_id.clone(),
                student_id: maya_id.clone(),
                face_id: None,
                face_box: box_1,
                source: MobileAcceptFaceTagSource::FaceChip,
                reject_student_ids: vec![],
            })
            .await
            .expect("accept dup");
        assert!(
            accept_dup.appended_reference_id.is_none(),
            "Near-duplicate (>= 0.97) embedding must not append a duplicate Reference Gallery entry"
        );

        // Photo 2 has an ambiguous face (Maya + Leo); teacher taps "Not listed" and picks unconsented Zoe.
        let ambiguous = unit_vec(0, Some((1, 0.95)));
        let _ = engine
            .record_photo_face_analysis(
                p2_id.clone(),
                model_id.clone(),
                vec![MobileDetectedFaceInput {
                    face_box: box_1,
                    pixel_width: 130.0,
                    score: 0.91,
                    sharpness: 75.0,
                    frontal: true,
                    embedding: ambiguous,
                }],
            )
            .await
            .expect("record p2");

        let accept_not_listed = engine
            .accept_face_suggestion(MobileAcceptFaceTagInput {
                photo_id: p2_id.clone(),
                student_id: zoe_id.clone(),
                face_id: None,
                face_box: box_1,
                source: MobileAcceptFaceTagSource::ReviewQueue,
                reject_student_ids: vec![maya_id.clone(), leo_id.clone()],
            })
            .await
            .expect("accept not listed");
        assert!(
            accept_not_listed.appended_reference_id.is_none(),
            "Unconsented student must never receive an auto-appended Reference Gallery entry"
        );
        assert_eq!(accept_not_listed.photo.tags.len(), 1);
        assert_eq!(accept_not_listed.photo.tags[0].student_id, zoe_id);

        // Verify both Maya and Leo rejections were recorded on p2.
        let vault_verify = crate::open_mobile_vault(&vault_root).expect("verify vault");
        let rejs = vault_verify
            .list_face_rejections_for_photo(&p2_id)
            .expect("rejs");
        assert_eq!(rejs.len(), 2);

        // Mark job Completed, then simulate a newly synced photo arriving via peer vault ->
        // reconcile_face_cache resets job to Pending!
        let _ = engine
            .checkpoint_local_face_job(
                act_id.clone(),
                MobileLocalFaceJobStatus::Completed,
                None,
                None,
            )
            .await
            .expect("complete job");
        {
            let mut peer = crate::open_mobile_vault(&vault_root).expect("peer vault");
            let _ = peer
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "synced_p3.jpg".to_string(),
                    bytes: b"p3-from-mac".to_vec(),
                    activity_id: Some(act_id.clone()),
                    captured_at: None,
                })
                .expect("import p3");
        }
        let rec = engine
            .reconcile_face_cache(Some(model_id.clone()))
            .await
            .expect("reconcile");
        assert!(rec.reset_activity_ids.contains(&act_id));

        let eval = engine
            .get_activity_face_evaluation(act_id, model_id)
            .await
            .expect("eval");
        assert_eq!(eval.job_progress.pending_photos, 1);
        assert_eq!(
            eval.job_progress.job.map(|j| j.status),
            Some(MobileLocalFaceJobStatus::Pending)
        );
    }

    #[tokio::test]
    async fn accept_face_suggestion_rejects_narrow_face_below_min_ref_width() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let outside_cache = dir.path().join("LocalCache").join("face-cache.sqlite");

        let (maya_id, maya_ref_id, p1_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let cls = vault
                .create_class(CreateClassInput {
                    name: "K1 Owls".to_string(),
                    ..Default::default()
                })
                .expect("class");
            let sem = vault
                .create_semester(CreateSemesterInput {
                    name: "2026-27 Fall".to_string(),
                    ..Default::default()
                })
                .expect("semester");
            let maya = vault
                .create_student(CreateStudentInput {
                    class_id: cls.id.clone(),
                    full_name: "Maya Chen".to_string(),
                    short_name: "Maya".to_string(),
                    ..Default::default()
                })
                .expect("maya");
            vault
                .set_student_face_consent(&maya.id, true)
                .expect("consent");
            let maya_ref = vault
                .add_enrolment_face_reference_from_bytes(
                    &maya.id,
                    "maya.jpg",
                    b"maya-portrait",
                    NormalizedFaceBox {
                        x: 0.2,
                        y: 0.2,
                        w: 0.4,
                        h: 0.4,
                    },
                )
                .expect("maya ref");
            let act = vault
                .create_photo_activity(CreatePhotoActivityInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    name: "Music Circle".to_string(),
                    activity_date: "2026-10-20".to_string(),
                    ..Default::default()
                })
                .expect("activity");
            let p1 = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "narrow.jpg".to_string(),
                    bytes: b"narrow-photo".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p1");
            (maya.id, maya_ref.id, p1.id)
        };

        let engine = CubbyMobileEngine::open_existing(vault_root.to_string_lossy().into_owned())
            .expect("open engine");
        engine
            .configure_face_cache(outside_cache.to_string_lossy().into_owned())
            .await
            .expect("configure cache");

        let model_id = COREML_FACE_MODEL_ID.to_string();
        let maya_emb = unit_vec(0, None);
        let distinct_maya_emb = unit_vec(0, Some((2, 0.55)));
        let _ = engine
            .store_face_enrolment_embedding(maya_ref_id, model_id.clone(), maya_emb)
            .await
            .expect("maya emb");

        let narrow_box = MobileNormalizedFaceBox {
            x: 0.7,
            y: 0.1,
            w: 0.08,
            h: 0.1,
        };
        let _ = engine
            .record_photo_face_analysis(
                p1_id.clone(),
                model_id,
                vec![MobileDetectedFaceInput {
                    face_box: narrow_box,
                    pixel_width: 60.0, // < MIN_REF_WIDTH (80.0)
                    score: 0.96,
                    sharpness: 95.0,
                    frontal: true,
                    embedding: distinct_maya_emb,
                }],
            )
            .await
            .expect("record narrow face");

        let accepted = engine
            .accept_face_suggestion(MobileAcceptFaceTagInput {
                photo_id: p1_id,
                student_id: maya_id,
                face_id: None,
                face_box: narrow_box,
                source: MobileAcceptFaceTagSource::FaceChip,
                reject_student_ids: vec![],
            })
            .await
            .expect("accept suggestion");
        assert!(
            accepted.appended_reference_id.is_none(),
            "narrow face (< 80px wide) must NOT be auto-appended into Reference Gallery on iOS"
        );
    }

    #[tokio::test]
    async fn reconcile_face_cache_does_not_reopen_completed_job_for_offloaded_or_pruned_photos() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let outside_cache = dir.path().join("face_cache.db");

        let (act_id, p_avail_id) = {
            let mut vault = Vault::create(&vault_root).expect("create vault");
            let cls = vault
                .create_class(CreateClassInput {
                    name: "K2 Bears".to_string(),
                    ..Default::default()
                })
                .expect("class");
            let sem = vault
                .create_semester(CreateSemesterInput {
                    name: "2025-26 Fall".to_string(),
                    ..Default::default()
                })
                .expect("semester");
            let act = vault
                .create_photo_activity(CreatePhotoActivityInput {
                    class_id: cls.id.clone(),
                    semester_id: sem.id.clone(),
                    name: "Archived Activity".to_string(),
                    activity_date: "2025-10-10".to_string(),
                    ..Default::default()
                })
                .expect("activity");
            let p_avail = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "avail.jpg".to_string(),
                    bytes: b"avail-bytes".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p_avail");
            let p_offloaded = vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: "offloaded.jpg".to_string(),
                    bytes: b"offloaded-bytes".to_vec(),
                    activity_id: Some(act.id.clone()),
                    captured_at: None,
                })
                .expect("p_offloaded");
            fs::remove_file(vault_root.join(&p_offloaded.relative_path))
                .expect("remove offloaded file");
            (act.id, p_avail.id)
        };

        let engine = CubbyMobileEngine::open_existing(vault_root.to_string_lossy().into_owned())
            .expect("open engine");
        engine
            .configure_face_cache(outside_cache.to_string_lossy().into_owned())
            .await
            .expect("configure cache");

        let model_id = COREML_FACE_MODEL_ID.to_string();
        let _ = engine
            .record_photo_face_analysis(p_avail_id, model_id.clone(), vec![])
            .await
            .expect("record avail");
        let _ = engine
            .checkpoint_local_face_job(
                act_id.clone(),
                MobileLocalFaceJobStatus::Completed,
                None,
                None,
            )
            .await
            .expect("complete job");

        let reconciled = engine
            .reconcile_face_cache(Some(model_id.clone()))
            .await
            .expect("reconcile");
        assert!(
            reconciled.reset_activity_ids.is_empty(),
            "offloaded photo must not reopen a Completed job; got {reconciled:?}"
        );

        let eval = engine
            .get_activity_face_evaluation(act_id, model_id)
            .await
            .expect("eval");
        assert_eq!(eval.job_progress.total_photos, 1);
        assert_eq!(eval.job_progress.pending_photos, 0);
        assert_eq!(
            eval.job_progress.job.map(|j| j.status),
            Some(MobileLocalFaceJobStatus::Completed)
        );
    }
}
