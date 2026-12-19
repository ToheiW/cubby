use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::face_inference::{
    FaceInferenceError, FaceInferencePort, InferredFace, COREML_FACE_MODEL_ID,
};
use crate::vault::{
    DetectedFaceObservation, LocalFaceJobStatus, NormalizedFaceBox, RecordPhotoAnalysisInput,
    StoreEnrolmentEmbeddingInput, UpsertLocalFaceJobInput, Vault, VaultError,
};

use super::enrolment::{map_inference_error, pick_face_matching_box};
use super::{
    activity_eligibility, checkpoint_after_photo, get_activity_face_state, pause_activity_face_job,
    ActivityFaceState,
};

/// Minimum interval between mid-run progress notifications emitted by [`FaceAnalysisCoordinator`].
/// Completion, pause, and failure notifications are always emitted immediately.
const PROGRESS_NOTIFY_THROTTLE: Duration = Duration::from_millis(1000);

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
