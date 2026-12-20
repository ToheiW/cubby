use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::face_matcher::{
    bbox_iou, cosine_similarity, deduplicate_and_cap_gallery, evaluate_gallery_admission,
    models_compatible, reattach_boxes_by_iou, FaceBox, GalleryAdmission, StudentGallery, FLOOR,
    IOU_MATCH,
};
use crate::vault::face_cache::{
    decode_embedding, encode_normalized_embedding, FaceCache, LocalFaceJobStatus, PhotoFaceState,
};
use crate::vault::photo_coverage::{FaceReference, NormalizedFaceBox, PhotoFileState};
use crate::vault::{Vault, VaultError};

/// A cached face detection + 128-d L2-normalized embedding stored in device-local `FaceCache`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CachedPhotoFace {
    pub id: String,
    pub photo_id: String,
    pub content_sha256: String,
    pub face_box: NormalizedFaceBox,
    pub pixel_width: f32,
    pub score: f32,
    pub sharpness: f32,
    pub frontal: bool,
    pub model_id: String,
    pub embedding: Vec<f32>,
    pub retained_student_ids: Vec<String>,
    pub created_at: String,
}

/// A cached enrolment reference embedding stored in device-local `cached_enrolment_embeddings`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CachedEnrolmentEmbedding {
    pub face_reference_id: String,
    pub student_id: String,
    pub content_sha256: String,
    pub model_id: String,
    pub embedding: Vec<f32>,
    pub created_at: String,
}

/// Per-photo analysis state stored in device-local `cached_photo_state`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CachedPhotoState {
    pub photo_id: String,
    pub content_sha256: String,
    pub face_state: PhotoFaceState,
    pub unreadable_reason: Option<String>,
    pub analysed_model: Option<String>,
    pub updated_at: String,
}

/// Resumable per-activity analysis cursor row stored in `local_face_jobs`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LocalFaceJob {
    pub activity_id: String,
    pub status: LocalFaceJobStatus,
    pub cursor_photo_id: Option<String>,
    pub message: Option<String>,
    pub updated_at: String,
}

/// Input to create or update a resumable `local_face_jobs` row.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpsertLocalFaceJobInput {
    pub activity_id: String,
    pub status: LocalFaceJobStatus,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub cursor_photo_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub message: Option<String>,
}

/// Progress derived from the activity's current `classroom_photos`, `cached_photo_state`, and
/// `local_face_jobs.cursor_photo_id` (Photo Coverage `ADR-0006` — never stores drifting counters).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityFaceJobProgress {
    pub activity_id: String,
    pub job: Option<LocalFaceJob>,
    pub total_photos: usize,
    pub analysed_photos: usize,
    pub unreadable_photos: usize,
    pub pending_photos: usize,
    pub stale_model_photos: usize,
    pub completed_photos: usize,
    pub next_photo_id: Option<String>,
}

/// Input to store a 128-d embedding for a synced enrolment-backed `face_references` row.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StoreEnrolmentEmbeddingInput {
    pub face_reference_id: String,
    pub model_id: String,
    pub embedding: Vec<f32>,
}

/// Outcome of storing an enrolment embedding, including whether it was a non-duplicate reference
/// that triggered an analysis reset across the student's rostered activities.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StoreEnrolmentEmbeddingResult {
    pub cached: CachedEnrolmentEmbedding,
    pub gallery_admission: GalleryAdmission,
    pub triggered_analysis_reset: bool,
    pub reset_activity_ids: Vec<String>,
    pub reset_photo_count: usize,
}

/// A single face detected on a photo by local inference prior to consent-scoped filtering.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DetectedFaceObservation {
    pub face_box: NormalizedFaceBox,
    pub pixel_width: f32,
    pub score: f32,
    pub sharpness: f32,
    pub frontal: bool,
    pub embedding: Vec<f32>,
}

/// Input to persist the results of analysing a single **Classroom Photo** with `model_id`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct RecordPhotoAnalysisInput {
    pub photo_id: String,
    pub model_id: String,
    pub faces: Vec<DetectedFaceObservation>,
}

/// Summary returned by [`FaceCache::record_photo_analysis`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct RecordPhotoAnalysisResult {
    pub photo_id: String,
    pub model_id: String,
    pub detected_face_count: usize,
    pub retained_face_count: usize,
    pub discarded_face_count: usize,
    pub reattached_tag_student_ids: Vec<String>,
    pub demoted_tag_student_ids: Vec<String>,
    pub retained_faces: Vec<CachedPhotoFace>,
}

/// Summary returned when resetting cached photo analysis state and jobs for a student's
/// rostered activities (e.g. on student opt-in or adding a non-duplicate reference).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AnalysisResetResult {
    pub reset_activity_ids: Vec<String>,
    pub reset_photo_count: usize,
}

pub(crate) fn validate_model_id(model_id: &str) -> Result<&str, VaultError> {
    let trimmed = model_id.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(
            "Face model_id must not be empty.".to_string(),
        ));
    }
    Ok(trimmed)
}

fn map_enrolment_row(row: &Row<'_>) -> rusqlite::Result<CachedEnrolmentEmbedding> {
    let blob: Vec<u8> = row.get(4)?;
    let embedding = decode_embedding(&blob).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Blob, Box::new(err))
    })?;
    Ok(CachedEnrolmentEmbedding {
        face_reference_id: row.get(0)?,
        student_id: row.get(1)?,
        content_sha256: row.get(2)?,
        model_id: row.get(3)?,
        embedding,
        created_at: row.get(5)?,
    })
}

fn map_photo_state_row(row: &Row<'_>) -> rusqlite::Result<CachedPhotoState> {
    let state_raw: String = row.get(2)?;
    let face_state = PhotoFaceState::from_db(&state_raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(err))
    })?;
    Ok(CachedPhotoState {
        photo_id: row.get(0)?,
        content_sha256: row.get(1)?,
        face_state,
        unreadable_reason: row.get(3)?,
        analysed_model: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

fn map_local_face_job_row(row: &Row<'_>) -> rusqlite::Result<LocalFaceJob> {
    let status_raw: String = row.get(1)?;
    let status = LocalFaceJobStatus::from_db(&status_raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
    })?;
    Ok(LocalFaceJob {
        activity_id: row.get(0)?,
        status,
        cursor_photo_id: row.get(2)?,
        message: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

impl FaceCache {
    /// Stores (or replaces) the 128-d L2-normalized embedding for an enrolment-backed
    /// `face_references` row of an opted-in **Student**.
    ///
    /// Evaluates gallery admission (`GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`) against the
    /// student's existing Reference Gallery embeddings for `model_id`; when the new embedding is a
    /// non-duplicate addition (`GalleryAdmission::Admit`), automatically resets cached analysis
    /// state and jobs for every **Photo Activity** on which the student is rostered.
    pub(crate) fn store_enrolment_embedding(
        &mut self,
        vault: &Vault,
        input: StoreEnrolmentEmbeddingInput,
    ) -> Result<StoreEnrolmentEmbeddingResult, VaultError> {
        let model_id = validate_model_id(&input.model_id)?.to_string();
        let reference = vault.get_face_reference(&input.face_reference_id)?;
        let Some(content_sha256) = reference.enrolment_sha256.clone() else {
            return Err(VaultError::Validation(format!(
                "Face reference '{}' is photo-backed, not an enrolment reference.",
                reference.id
            )));
        };
        let student = vault.get_student(&reference.student_id)?;
        if !student.face_consent {
            return Err(VaultError::Validation(format!(
                "Cannot cache enrolment embedding for student '{}' without face_consent enabled.",
                student.short_name
            )));
        }

        let (normalized, blob) = encode_normalized_embedding(&input.embedding)?;

        // Enforce single global model_id consistency across the entire FaceCache before storing.
        self.ensure_model_compatible_with_cache(&model_id)?;

        // Check existing Reference Gallery embeddings for this student (excluding this reference_id)
        // to enforce single-model compatibility and near-duplicate admission gating.
        let existing_refs = vault.list_face_references_for_student(&student.id)?;
        let other_refs: Vec<FaceReference> = existing_refs
            .into_iter()
            .filter(|r| r.id != reference.id)
            .collect();
        let existing_embeddings =
            self.collect_reference_embeddings_strict(vault, &other_refs, &model_id)?;
        let deduped_existing = deduplicate_and_cap_gallery(existing_embeddings, |e| e.as_slice());
        let admission = evaluate_gallery_admission(&normalized, &deduped_existing);

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO cached_enrolment_embeddings (
                 vault_id, face_reference_id, student_id, content_sha256, model_id, embedding, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(vault_id, face_reference_id) DO UPDATE SET
                 student_id = excluded.student_id,
                 content_sha256 = excluded.content_sha256,
                 model_id = excluded.model_id,
                 embedding = excluded.embedding,
                 created_at = excluded.created_at",
            params![
                self.vault_id,
                reference.id,
                student.id,
                content_sha256,
                model_id,
                blob,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO face_cache_meta (vault_id, active_model_id, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(vault_id) DO UPDATE SET
                 active_model_id = COALESCE(face_cache_meta.active_model_id, excluded.active_model_id),
                 updated_at = excluded.updated_at",
            params![self.vault_id, model_id, now],
        )?;
        tx.commit()?;

        let (triggered_analysis_reset, reset_activity_ids, reset_photo_count) =
            if admission == GalleryAdmission::Admit {
                let reset = self.reset_analysis_for_student_activities(
                    vault,
                    &student.id,
                    Some("New non-duplicate face reference added"),
                )?;
                (
                    !reset.reset_activity_ids.is_empty(),
                    reset.reset_activity_ids,
                    reset.reset_photo_count,
                )
            } else {
                (false, Vec::new(), 0)
            };

        Ok(StoreEnrolmentEmbeddingResult {
            cached: CachedEnrolmentEmbedding {
                face_reference_id: reference.id,
                student_id: student.id,
                content_sha256,
                model_id,
                embedding: normalized,
                created_at: now,
            },
            gallery_admission: admission,
            triggered_analysis_reset,
            reset_activity_ids,
            reset_photo_count,
        })
    }

    pub(crate) fn ensure_model_compatible_with_cache(
        &self,
        model_id: &str,
    ) -> Result<(), VaultError> {
        if let Some(active) = self.active_model_id()? {
            if !models_compatible(&active, model_id) {
                return Err(VaultError::Validation(format!(
                    "FaceCache active model '{active}' is incompatible with '{model_id}'; run reset_for_model_version first."
                )));
            }
        }
        let incompatible_enrol: Option<String> = self
            .conn
            .query_row(
                "SELECT model_id FROM cached_enrolment_embeddings
                 WHERE vault_id = ?1 AND model_id != ?2
                 LIMIT 1",
                params![self.vault_id, model_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(other) = incompatible_enrol {
            return Err(VaultError::Validation(format!(
                "FaceCache contains enrolment embeddings for model '{other}', incompatible with '{model_id}'; run reset_for_model_version first."
            )));
        }
        let incompatible_face: Option<String> = self
            .conn
            .query_row(
                "SELECT model_id FROM cached_photo_faces
                 WHERE vault_id = ?1 AND model_id != ?2
                 LIMIT 1",
                params![self.vault_id, model_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(other) = incompatible_face {
            return Err(VaultError::Validation(format!(
                "FaceCache contains photo face embeddings for model '{other}', incompatible with '{model_id}'; run reset_for_model_version first."
            )));
        }
        Ok(())
    }

    /// Lists all cached enrolment embeddings for `student_id` in this `vault_id`.
    pub fn list_cached_enrolment_embeddings_for_student(
        &self,
        student_id: &str,
    ) -> Result<Vec<CachedEnrolmentEmbedding>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT face_reference_id, student_id, content_sha256, model_id, embedding, created_at
             FROM cached_enrolment_embeddings
             WHERE vault_id = ?1 AND student_id = ?2
             ORDER BY created_at ASC, face_reference_id ASC",
        )?;
        let rows = stmt.query_map(params![self.vault_id, student_id], map_enrolment_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    /// Loads a single cached enrolment embedding by `face_reference_id`.
    #[cfg(test)]
    pub(crate) fn get_cached_enrolment_embedding(
        &self,
        face_reference_id: &str,
    ) -> Result<Option<CachedEnrolmentEmbedding>, VaultError> {
        self.conn
            .query_row(
                "SELECT face_reference_id, student_id, content_sha256, model_id, embedding, created_at
                 FROM cached_enrolment_embeddings
                 WHERE vault_id = ?1 AND face_reference_id = ?2",
                params![self.vault_id, face_reference_id],
                map_enrolment_row,
            )
            .optional()
            .map_err(VaultError::from)
    }

    /// Hydrates a missing cached enrolment embedding for an already-synced `face_references` row
    /// without resetting currently running activity jobs.
    pub(crate) fn store_enrolment_embedding_for_hydration(
        &mut self,
        vault: &Vault,
        input: StoreEnrolmentEmbeddingInput,
    ) -> Result<CachedEnrolmentEmbedding, VaultError> {
        let model_id = validate_model_id(&input.model_id)?.to_string();
        let reference = vault.get_face_reference(&input.face_reference_id)?;
        let Some(content_sha256) = reference.enrolment_sha256.clone() else {
            return Err(VaultError::Validation(format!(
                "Face reference '{}' is photo-backed, not an enrolment reference.",
                reference.id
            )));
        };
        let student = vault.get_student(&reference.student_id)?;
        if !student.face_consent {
            return Err(VaultError::Validation(format!(
                "Cannot cache enrolment embedding for student '{}' without face_consent enabled.",
                student.short_name
            )));
        }

        let (normalized, blob) = encode_normalized_embedding(&input.embedding)?;
        self.ensure_model_compatible_with_cache(&model_id)?;

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO cached_enrolment_embeddings (
                 vault_id, face_reference_id, student_id, content_sha256, model_id, embedding, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(vault_id, face_reference_id) DO UPDATE SET
                 student_id = excluded.student_id,
                 content_sha256 = excluded.content_sha256,
                 model_id = excluded.model_id,
                 embedding = excluded.embedding,
                 created_at = excluded.created_at",
            params![
                self.vault_id,
                reference.id,
                student.id,
                content_sha256,
                model_id,
                blob,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO face_cache_meta (vault_id, active_model_id, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(vault_id) DO UPDATE SET
                 active_model_id = COALESCE(face_cache_meta.active_model_id, excluded.active_model_id),
                 updated_at = excluded.updated_at",
            params![self.vault_id, model_id, now],
        )?;
        tx.commit()?;

        Ok(CachedEnrolmentEmbedding {
            face_reference_id: reference.id,
            student_id: student.id,
            content_sha256,
            model_id,
            embedding: normalized,
            created_at: now,
        })
    }

    /// Associates a cached detected photo face with an accepted photo-backed `face_references` row.
    pub(crate) fn attach_photo_reference_link(
        &mut self,
        face_id: &str,
        student_id: &str,
        reference_id: &str,
    ) -> Result<(), VaultError> {
        self.conn.execute(
            "INSERT INTO cached_photo_face_students (face_id, vault_id, student_id, reference_id)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(face_id, student_id) DO UPDATE SET
                 reference_id = excluded.reference_id",
            params![face_id, self.vault_id, student_id, reference_id],
        )?;
        Ok(())
    }

    /// Returns `true` when `reference_id` has an active link in `cached_photo_face_students`.
    pub(crate) fn has_photo_reference_link(&self, reference_id: &str) -> Result<bool, VaultError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM cached_photo_face_students
             WHERE vault_id = ?1 AND reference_id = ?2",
            params![self.vault_id, reference_id],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// Returns `true` when `reference_id` is linked to a cached photo face on `photo_id`
    /// matching `expected_sha256` and `active_model_id`.
    pub(crate) fn has_linked_photo_reference_face(
        &self,
        reference_id: &str,
        photo_id: &str,
        expected_sha256: &str,
        active_model_id: &str,
    ) -> Result<bool, VaultError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*)
             FROM cached_photo_face_students s
             INNER JOIN cached_photo_faces f ON f.id = s.face_id
             WHERE s.vault_id = ?1
               AND f.vault_id = ?1
               AND s.reference_id = ?2
               AND f.photo_id = ?3
               AND f.content_sha256 = ?4
               AND f.model_id = ?5",
            params![
                self.vault_id,
                reference_id,
                photo_id,
                expected_sha256,
                active_model_id
            ],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// Returns deduplicated cached Reference Gallery embeddings for `student_id` under `model_id`
    /// so admission gating (`GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`) can run prior to
    /// persisting a new `face_references` row.
    pub(crate) fn list_student_reference_embeddings_for_admission(
        &self,
        vault: &Vault,
        student_id: &str,
        exclude_reference_id: Option<&str>,
        model_id: &str,
    ) -> Result<Vec<Vec<f32>>, VaultError> {
        let model_id = validate_model_id(model_id)?;
        let refs: Vec<FaceReference> = vault
            .list_face_references_for_student(student_id)?
            .into_iter()
            .filter(|r| exclude_reference_id != Some(r.id.as_str()))
            .collect();
        let raw = self.collect_reference_embeddings_strict(vault, &refs, model_id)?;
        Ok(deduplicate_and_cap_gallery(raw, |e| e.as_slice()))
    }

    /// Lists all `cached_photo_state` rows currently marked `unreadable` for photos in `activity_id`.
    pub(crate) fn list_unreadable_photo_states_for_activity(
        &self,
        vault: &Vault,
        activity_id: &str,
    ) -> Result<Vec<CachedPhotoState>, VaultError> {
        let photos = vault.list_classroom_photos_for_activity(activity_id)?;
        let photo_ids: Vec<String> = photos.iter().map(|p| p.id.clone()).collect();
        let states_by_id = self.load_cached_photo_states_map(&photo_ids)?;
        let mut unreadable = Vec::new();
        for photo in photos {
            if let Some(state) = states_by_id.get(&photo.id) {
                if state.content_sha256 == photo.content_sha256
                    && state.face_state == PhotoFaceState::Unreadable
                {
                    unreadable.push(state.clone());
                }
            }
        }
        Ok(unreadable)
    }

    /// Records the results of running local face detection & recognition on a **Classroom Photo**:
    ///
    /// 1. Refuses to score against mixed/incompatible `model_id` embeddings in `FaceCache`.
    /// 2. Re-attaches existing face-bound **Photo Tags** (`face chip`, `review queue`, `backfill`,
    ///    or any tag carrying a face box) to newly detected boxes via greedy 1:1 IoU matching
    ///    (`IOU_MATCH = 0.5`), updating re-attached tag boxes and demoting unmatched face-bound
    ///    tags to `was a face tag`.
    /// 3. Enforces consent-scoped retention (`ADR-0019`): retains embeddings **only** for faces
    ///    matching an opted-in rostered **Student** above `FLOOR` (`0.60`) or backing an accepted
    ///    photo-backed **Reference Gallery** entry on this photo, discarding all non-matching face
    ///    embeddings immediately.
    /// 4. Updates `cached_photo_state` to `analysed` with `analysed_model = model_id`.
    pub(crate) fn record_photo_analysis(
        &mut self,
        vault: &mut Vault,
        input: RecordPhotoAnalysisInput,
    ) -> Result<RecordPhotoAnalysisResult, VaultError> {
        self.record_photo_analysis_with_galleries(vault, input, None)
    }

    /// Variant of [`Self::record_photo_analysis`] that accepts a prebuilt activity
    /// [`StudentGallery`] slice to avoid rebuilding and deduplicating all rostered students'
    /// reference embeddings from SQLite on every photo during a batch activity analysis run.
    pub(crate) fn record_photo_analysis_with_galleries(
        &mut self,
        vault: &mut Vault,
        input: RecordPhotoAnalysisInput,
        prebuilt_galleries: Option<&[StudentGallery]>,
    ) -> Result<RecordPhotoAnalysisResult, VaultError> {
        let model_id = validate_model_id(&input.model_id)?.to_string();
        let photo = vault.get_classroom_photo(&input.photo_id)?;

        // Enforce single global model_id consistency even when `galleries` is empty.
        self.ensure_model_compatible_with_cache(&model_id)?;

        // Validate and L2-normalize all incoming detections up front before mutating anything.
        let mut prepared_faces: Vec<(&DetectedFaceObservation, FaceBox, Vec<f32>, Vec<u8>)> =
            Vec::with_capacity(input.faces.len());
        for obs in &input.faces {
            obs.face_box.validate()?;
            if !obs.pixel_width.is_finite() || obs.pixel_width < 0.0 {
                return Err(VaultError::Validation(
                    "Detected face pixel_width must be a finite non-negative number.".to_string(),
                ));
            }
            if !obs.score.is_finite() || !obs.sharpness.is_finite() {
                return Err(VaultError::Validation(
                    "Detected face score and sharpness must be finite numbers.".to_string(),
                ));
            }
            let (normalized, blob) = encode_normalized_embedding(&obs.embedding)?;
            prepared_faces.push((obs, obs.face_box.to_face_box(), normalized, blob));
        }

        // Load rostered consented student galleries (enforcing single model_id) if this photo
        // belongs to a Photo Activity and no prebuilt slice was supplied.
        let owned_galleries: Vec<StudentGallery>;
        let galleries: &[StudentGallery] = if let Some(pre) = prebuilt_galleries {
            pre
        } else if let Some(ref activity_id) = photo.activity_id {
            owned_galleries =
                self.build_activity_galleries_strict(vault, activity_id, &model_id)?;
            &owned_galleries
        } else {
            &[]
        };

        // Load accepted photo-backed Reference Gallery entries pointing directly to THIS photo
        // for opted-in students.
        let photo_refs = list_consented_photo_references_for_photo(vault, &photo.id)?;
        let detected_boxes: Vec<FaceBox> = prepared_faces.iter().map(|(_, b, _, _)| *b).collect();
        let ref_boxes: Vec<FaceBox> = photo_refs.iter().map(|r| r.face_box.to_face_box()).collect();
        let ref_attachments = reattach_boxes_by_iou(&ref_boxes, &detected_boxes);

        // Map detected_idx -> Vec<(student_id, reference_id)> for faces backing an accepted ref.
        let mut backing_refs_by_detected_idx: HashMap<usize, Vec<(String, String)>> = HashMap::new();
        for (ref_idx, maybe_match) in ref_attachments.into_iter().enumerate() {
            if let Some(m) = maybe_match {
                let fref = &photo_refs[ref_idx];
                backing_refs_by_detected_idx
                    .entry(m.detected_index)
                    .or_default()
                    .push((fref.student_id.clone(), fref.id.clone()));
            }
        }

        // IoU-based face re-attachment for existing face-bound Photo Tags on this photo.
        // Compute all re-attachments and demotions up front, then apply them atomically in a
        // single Vault transaction (without re-validating `activity_rosters` membership so
        // preserved tags for removed students do not abort re-analysis).
        let existing_tags = vault.list_photo_tags_for_photo(&photo.id)?;
        let mut reattached_tag_updates: Vec<(String, NormalizedFaceBox)> = Vec::new();
        let mut reattached_tag_student_ids = Vec::new();
        let mut demoted_tag_student_ids = Vec::new();

        let mut boxed_face_tags = Vec::new();
        let mut unboxed_face_tags = Vec::new();
        for tag in existing_tags {
            if tag.source.is_face_bound() || tag.face_box.is_some() {
                if let Some(b) = tag.face_box {
                    boxed_face_tags.push((tag, b.to_face_box()));
                } else {
                    unboxed_face_tags.push(tag);
                }
            }
        }

        for tag in unboxed_face_tags {
            demoted_tag_student_ids.push(tag.student_id);
        }

        if !boxed_face_tags.is_empty() {
            let existing_boxes: Vec<FaceBox> = boxed_face_tags.iter().map(|(_, b)| *b).collect();
            let reattachments = reattach_boxes_by_iou(&existing_boxes, &detected_boxes);
            for ((tag, _), maybe_match) in boxed_face_tags.into_iter().zip(reattachments) {
                if let Some(m) = maybe_match {
                    let new_box = prepared_faces[m.detected_index].0.face_box;
                    reattached_tag_updates.push((tag.student_id.clone(), new_box));
                    reattached_tag_student_ids.push(tag.student_id);
                } else {
                    demoted_tag_student_ids.push(tag.student_id);
                }
            }
        }

        vault.apply_face_tag_reattachments(
            &photo.id,
            &reattached_tag_updates,
            &demoted_tag_student_ids,
        )?;

        // Consent-scoped retention: keep ONLY faces matching an opted-in student above FLOOR
        // (0.60) OR backing an accepted Reference Gallery entry on this photo.
        let now = Utc::now().to_rfc3339();
        let mut to_store: Vec<(
            String,
            &DetectedFaceObservation,
            Vec<f32>,
            Vec<u8>,
            BTreeMap<String, Option<String>>,
        )> = Vec::new();
        let mut discarded_face_count = 0usize;

        for (idx, (obs, _box, normalized, blob)) in prepared_faces.into_iter().enumerate() {
            let mut retained_students: BTreeMap<String, Option<String>> = BTreeMap::new();

            if let Some(backing) = backing_refs_by_detected_idx.get(&idx) {
                for (sid, ref_id) in backing {
                    retained_students.insert(sid.clone(), Some(ref_id.clone()));
                }
            }

            for gallery in galleries {
                if !gallery.consented || gallery.embeddings.is_empty() {
                    continue;
                }
                let best_sim = gallery
                    .embeddings
                    .iter()
                    .map(|emb| cosine_similarity(&normalized, emb))
                    .fold(f32::NEG_INFINITY, f32::max);
                if best_sim >= FLOOR {
                    retained_students
                        .entry(gallery.student_id.clone())
                        .or_insert(None);
                }
            }

            if retained_students.is_empty() {
                discarded_face_count += 1;
                continue;
            }

            to_store.push((
                Uuid::new_v4().to_string(),
                obs,
                normalized,
                blob,
                retained_students,
            ));
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM cached_photo_faces WHERE vault_id = ?1 AND photo_id = ?2",
            params![self.vault_id, photo.id],
        )?;

        let mut retained_faces = Vec::with_capacity(to_store.len());
        for (face_id, obs, normalized, blob, retained_students) in to_store {
            tx.execute(
                "INSERT INTO cached_photo_faces (
                     id, vault_id, photo_id, content_sha256,
                     box_x, box_y, box_w, box_h,
                     pixel_width, score, sharpness, frontal, model_id, embedding, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    face_id,
                    self.vault_id,
                    photo.id,
                    photo.content_sha256,
                    obs.face_box.x,
                    obs.face_box.y,
                    obs.face_box.w,
                    obs.face_box.h,
                    obs.pixel_width as f64,
                    obs.score as f64,
                    obs.sharpness as f64,
                    if obs.frontal { 1 } else { 0 },
                    model_id,
                    blob,
                    now
                ],
            )?;
            let mut student_ids = Vec::with_capacity(retained_students.len());
            for (student_id, ref_id) in retained_students {
                tx.execute(
                    "INSERT INTO cached_photo_face_students (face_id, vault_id, student_id, reference_id)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![face_id, self.vault_id, student_id, ref_id],
                )?;
                student_ids.push(student_id);
            }
            retained_faces.push(CachedPhotoFace {
                id: face_id,
                photo_id: photo.id.clone(),
                content_sha256: photo.content_sha256.clone(),
                face_box: obs.face_box,
                pixel_width: obs.pixel_width,
                score: obs.score,
                sharpness: obs.sharpness,
                frontal: obs.frontal,
                model_id: model_id.clone(),
                embedding: normalized,
                retained_student_ids: student_ids,
                created_at: now.clone(),
            });
        }

        tx.execute(
            "INSERT INTO cached_photo_state (
                 vault_id, photo_id, content_sha256, face_state,
                 unreadable_reason, analysed_model, updated_at
             ) VALUES (?1, ?2, ?3, 'analysed', NULL, ?4, ?5)
             ON CONFLICT(vault_id, photo_id) DO UPDATE SET
                 content_sha256 = excluded.content_sha256,
                 face_state = 'analysed',
                 unreadable_reason = NULL,
                 analysed_model = excluded.analysed_model,
                 updated_at = excluded.updated_at",
            params![self.vault_id, photo.id, photo.content_sha256, model_id, now],
        )?;
        tx.execute(
            "INSERT INTO face_cache_meta (vault_id, active_model_id, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(vault_id) DO UPDATE SET
                 active_model_id = COALESCE(face_cache_meta.active_model_id, excluded.active_model_id),
                 updated_at = excluded.updated_at",
            params![self.vault_id, model_id, now],
        )?;
        tx.commit()?;

        Ok(RecordPhotoAnalysisResult {
            photo_id: photo.id,
            model_id,
            detected_face_count: input.faces.len(),
            retained_face_count: retained_faces.len(),
            discarded_face_count,
            reattached_tag_student_ids,
            demoted_tag_student_ids,
            retained_faces,
        })
    }

    /// Marks a **Classroom Photo** as `unreadable` in device-local `cached_photo_state` and clears
    /// any previously cached faces for it.
    pub(crate) fn mark_photo_unreadable(
        &mut self,
        vault: &Vault,
        photo_id: &str,
        model_id: Option<&str>,
        reason: &str,
    ) -> Result<CachedPhotoState, VaultError> {
        let photo = vault.get_classroom_photo(photo_id)?;
        let trimmed_reason = reason.trim();
        if trimmed_reason.is_empty() {
            return Err(VaultError::Validation(
                "Unreadable photo reason must not be empty.".to_string(),
            ));
        }
        let analysed_model = match model_id {
            Some(m) => Some(validate_model_id(m)?.to_string()),
            None => None,
        };
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM cached_photo_faces WHERE vault_id = ?1 AND photo_id = ?2",
            params![self.vault_id, photo.id],
        )?;
        tx.execute(
            "INSERT INTO cached_photo_state (
                 vault_id, photo_id, content_sha256, face_state,
                 unreadable_reason, analysed_model, updated_at
             ) VALUES (?1, ?2, ?3, 'unreadable', ?4, ?5, ?6)
             ON CONFLICT(vault_id, photo_id) DO UPDATE SET
                 content_sha256 = excluded.content_sha256,
                 face_state = 'unreadable',
                 unreadable_reason = excluded.unreadable_reason,
                 analysed_model = excluded.analysed_model,
                 updated_at = excluded.updated_at",
            params![
                self.vault_id,
                photo.id,
                photo.content_sha256,
                trimmed_reason,
                analysed_model,
                now
            ],
        )?;
        tx.commit()?;

        Ok(CachedPhotoState {
            photo_id: photo.id,
            content_sha256: photo.content_sha256,
            face_state: PhotoFaceState::Unreadable,
            unreadable_reason: Some(trimmed_reason.to_string()),
            analysed_model,
            updated_at: now,
        })
    }

    /// Lists all cached faces stored for `photo_id` in this `vault_id`.
    pub fn list_cached_photo_faces(&self, photo_id: &str) -> Result<Vec<CachedPhotoFace>, VaultError> {
        let mut by_photo =
            self.list_cached_photo_faces_by_photo(&[photo_id.to_string()], true)?;
        Ok(by_photo.remove(photo_id).unwrap_or_default())
    }

    /// Batch-loads cached faces for `photo_ids` in chunked SQL queries, optionally skipping
    /// `cached_photo_face_students` when callers only need boxes/embeddings/metrics.
    pub(crate) fn list_cached_photo_faces_by_photo(
        &self,
        photo_ids: &[String],
        include_retained_students: bool,
    ) -> Result<HashMap<String, Vec<CachedPhotoFace>>, VaultError> {
        let mut result: HashMap<String, Vec<CachedPhotoFace>> = HashMap::new();
        if photo_ids.is_empty() {
            return Ok(result);
        }

        const CHUNK_SIZE: usize = 450;
        let mut all_faces: Vec<CachedPhotoFace> = Vec::new();

        for chunk in photo_ids.chunks(CHUNK_SIZE) {
            let placeholders = (0..chunk.len())
                .map(|i| format!("?{}", i + 2))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT id, photo_id, content_sha256,
                        box_x, box_y, box_w, box_h,
                        pixel_width, score, sharpness, frontal, model_id, embedding, created_at
                 FROM cached_photo_faces
                 WHERE vault_id = ?1 AND photo_id IN ({placeholders})
                 ORDER BY photo_id ASC, box_x ASC, box_y ASC, id ASC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let mut sql_params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk.len() + 1);
            sql_params.push(&self.vault_id);
            for pid in chunk {
                sql_params.push(pid);
            }
            let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), |row| {
                let blob: Vec<u8> = row.get(12)?;
                let embedding = decode_embedding(&blob).map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        12,
                        rusqlite::types::Type::Blob,
                        Box::new(err),
                    )
                })?;
                Ok(CachedPhotoFace {
                    id: row.get(0)?,
                    photo_id: row.get(1)?,
                    content_sha256: row.get(2)?,
                    face_box: NormalizedFaceBox {
                        x: row.get(3)?,
                        y: row.get(4)?,
                        w: row.get(5)?,
                        h: row.get(6)?,
                    },
                    pixel_width: row.get::<_, f64>(7)? as f32,
                    score: row.get::<_, f64>(8)? as f32,
                    sharpness: row.get::<_, f64>(9)? as f32,
                    frontal: row.get::<_, i64>(10)? != 0,
                    model_id: row.get(11)?,
                    embedding,
                    retained_student_ids: Vec::new(),
                    created_at: row.get(13)?,
                })
            })?;
            for row in rows {
                all_faces.push(row?);
            }
        }

        if include_retained_students && !all_faces.is_empty() {
            let face_ids: Vec<String> = all_faces.iter().map(|f| f.id.clone()).collect();
            let mut students_by_face: HashMap<String, Vec<String>> = HashMap::new();
            for chunk in face_ids.chunks(CHUNK_SIZE) {
                let placeholders = (0..chunk.len())
                    .map(|i| format!("?{}", i + 2))
                    .collect::<Vec<_>>()
                    .join(", ");
                let sql = format!(
                    "SELECT face_id, student_id
                     FROM cached_photo_face_students
                     WHERE vault_id = ?1 AND face_id IN ({placeholders})
                     ORDER BY face_id ASC, student_id ASC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let mut sql_params: Vec<&dyn rusqlite::ToSql> =
                    Vec::with_capacity(chunk.len() + 1);
                sql_params.push(&self.vault_id);
                for fid in chunk {
                    sql_params.push(fid);
                }
                let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (fid, sid) = row?;
                    students_by_face.entry(fid).or_default().push(sid);
                }
            }
            for face in &mut all_faces {
                if let Some(sids) = students_by_face.remove(&face.id) {
                    face.retained_student_ids = sids;
                }
            }
        }

        for face in all_faces {
            result.entry(face.photo_id.clone()).or_default().push(face);
        }
        Ok(result)
    }

    /// Batch-loads `cached_photo_state` rows for `photo_ids` in chunked SQL queries.
    pub(crate) fn load_cached_photo_states_map(
        &self,
        photo_ids: &[String],
    ) -> Result<HashMap<String, CachedPhotoState>, VaultError> {
        let mut states: HashMap<String, CachedPhotoState> = HashMap::new();
        if photo_ids.is_empty() {
            return Ok(states);
        }

        const CHUNK_SIZE: usize = 450;
        for chunk in photo_ids.chunks(CHUNK_SIZE) {
            let placeholders = (0..chunk.len())
                .map(|i| format!("?{}", i + 2))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT photo_id, content_sha256, face_state, unreadable_reason, analysed_model, updated_at
                 FROM cached_photo_state
                 WHERE vault_id = ?1 AND photo_id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let mut sql_params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk.len() + 1);
            sql_params.push(&self.vault_id);
            for pid in chunk {
                sql_params.push(pid);
            }
            let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), map_photo_state_row)?;
            for row in rows {
                let state = row?;
                states.insert(state.photo_id.clone(), state);
            }
        }
        Ok(states)
    }

    /// Batch-loads `cached_enrolment_embeddings` rows for `face_reference_ids`.
    pub(crate) fn load_cached_enrolment_embeddings_map(
        &self,
        face_reference_ids: &[String],
    ) -> Result<HashMap<String, CachedEnrolmentEmbedding>, VaultError> {
        let mut out: HashMap<String, CachedEnrolmentEmbedding> = HashMap::new();
        if face_reference_ids.is_empty() {
            return Ok(out);
        }

        const CHUNK_SIZE: usize = 450;
        for chunk in face_reference_ids.chunks(CHUNK_SIZE) {
            let placeholders = (0..chunk.len())
                .map(|i| format!("?{}", i + 2))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT face_reference_id, student_id, content_sha256, model_id, embedding, created_at
                 FROM cached_enrolment_embeddings
                 WHERE vault_id = ?1 AND face_reference_id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let mut sql_params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk.len() + 1);
            sql_params.push(&self.vault_id);
            for rid in chunk {
                sql_params.push(rid);
            }
            let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), map_enrolment_row)?;
            for row in rows {
                let emb = row?;
                out.insert(emb.face_reference_id.clone(), emb);
            }
        }
        Ok(out)
    }

    #[cfg(test)]
    pub(crate) fn get_cached_photo_state(
        &self,
        photo_id: &str,
    ) -> Result<Option<CachedPhotoState>, VaultError> {
        self.conn
            .query_row(
                "SELECT photo_id, content_sha256, face_state, unreadable_reason, analysed_model, updated_at
                 FROM cached_photo_state
                 WHERE vault_id = ?1 AND photo_id = ?2",
                params![self.vault_id, photo_id],
                map_photo_state_row,
            )
            .optional()
            .map_err(VaultError::from)
    }

    pub(crate) fn upsert_local_face_job(
        &mut self,
        input: UpsertLocalFaceJobInput,
    ) -> Result<LocalFaceJob, VaultError> {
        let activity_id = input.activity_id.trim();
        if activity_id.is_empty() {
            return Err(VaultError::Validation(
                "Local face job activity_id must not be empty.".to_string(),
            ));
        }
        let cursor_photo_id = input
            .cursor_photo_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let message = input
            .message
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO local_face_jobs (vault_id, activity_id, status, cursor_photo_id, message, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(vault_id, activity_id) DO UPDATE SET
                 status = excluded.status,
                 cursor_photo_id = excluded.cursor_photo_id,
                 message = excluded.message,
                 updated_at = excluded.updated_at",
            params![
                self.vault_id,
                activity_id,
                input.status.as_str(),
                cursor_photo_id,
                message,
                now
            ],
        )?;

        Ok(LocalFaceJob {
            activity_id: activity_id.to_string(),
            status: input.status,
            cursor_photo_id,
            message,
            updated_at: now,
        })
    }

    pub(crate) fn get_local_face_job(&self, activity_id: &str) -> Result<Option<LocalFaceJob>, VaultError> {
        self.conn
            .query_row(
                "SELECT activity_id, status, cursor_photo_id, message, updated_at
                 FROM local_face_jobs
                 WHERE vault_id = ?1 AND activity_id = ?2",
                params![self.vault_id, activity_id],
                map_local_face_job_row,
            )
            .optional()
            .map_err(VaultError::from)
    }

    pub(crate) fn list_local_face_jobs(&self) -> Result<Vec<LocalFaceJob>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT activity_id, status, cursor_photo_id, message, updated_at
             FROM local_face_jobs
             WHERE vault_id = ?1
             ORDER BY updated_at DESC, activity_id ASC",
        )?;
        let rows = stmt.query_map(params![self.vault_id], map_local_face_job_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    /// Finds the best-IoU cached face on `photo_id` matching `expected_sha256`, `target_box`
    /// (`IoU >= IOU_MATCH`), and `active_model_id` (when supplied), returning its `face_id`.
    pub(crate) fn find_best_cached_photo_reference_face_id(
        &self,
        photo_id: &str,
        expected_sha256: &str,
        target_box: NormalizedFaceBox,
        active_model_id: Option<&str>,
    ) -> Result<Option<String>, VaultError> {
        let faces = self
            .list_cached_photo_faces_by_photo(&[photo_id.to_string()], false)?
            .remove(photo_id)
            .unwrap_or_default();
        let target = target_box.to_face_box();
        let best = faces
            .into_iter()
            .filter_map(|face| {
                if face.content_sha256 != expected_sha256 {
                    return None;
                }
                if let Some(expected_model) = active_model_id {
                    if !models_compatible(&face.model_id, expected_model) {
                        return None;
                    }
                }
                let iou = bbox_iou(target, face.face_box.to_face_box());
                (iou >= IOU_MATCH).then_some((iou, face.id))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id);
        Ok(best)
    }

    /// Returns `true` if `FaceCache` already holds a cached enrolment embedding for
    /// `face_reference_id` matching `expected_sha256` (and compatible with `active_model_id` when
    /// supplied).
    pub(crate) fn has_cached_enrolment_embedding(
        &self,
        face_reference_id: &str,
        expected_sha256: &str,
        active_model_id: Option<&str>,
    ) -> Result<bool, VaultError> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT content_sha256, model_id
                 FROM cached_enrolment_embeddings
                 WHERE vault_id = ?1 AND face_reference_id = ?2",
                params![self.vault_id, face_reference_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((sha, model)) = row else {
            return Ok(false);
        };
        if sha != expected_sha256 {
            return Ok(false);
        }
        if let Some(expected_model) = active_model_id {
            if !models_compatible(&model, expected_model) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Derives resumable job progress for `activity_id` from the activity's live `classroom_photos`,
    /// `cached_photo_state`, and `local_face_jobs.cursor_photo_id` (Photo Coverage `ADR-0006`).
    pub(crate) fn derive_activity_job_progress(
        &self,
        vault: &Vault,
        activity_id: &str,
        active_model_id: &str,
    ) -> Result<ActivityFaceJobProgress, VaultError> {
        let (progress, _) = self.derive_activity_job_progress_and_pending_ids(
            vault,
            activity_id,
            active_model_id,
        )?;
        Ok(progress)
    }

    /// Derives both [`ActivityFaceJobProgress`] and the full ordered list of pending photo IDs
    /// (starting immediately after `cursor_photo_id` and wrapping around) using a single batch
    /// `cached_photo_state` query.
    pub(crate) fn derive_activity_job_progress_and_pending_ids(
        &self,
        vault: &Vault,
        activity_id: &str,
        active_model_id: &str,
    ) -> Result<(ActivityFaceJobProgress, Vec<String>), VaultError> {
        let active_model_id = validate_model_id(active_model_id)?;
        let photos = vault.list_classroom_photos_for_activity(activity_id)?;
        let job = self.get_local_face_job(activity_id)?;
        let available_ids: Vec<String> = photos
            .iter()
            .filter(|p| p.file_state == PhotoFileState::Available)
            .map(|p| p.id.clone())
            .collect();
        let states_by_id = self.load_cached_photo_states_map(&available_ids)?;

        let mut total_photos = 0usize;
        let mut analysed_photos = 0usize;
        let mut unreadable_photos = 0usize;
        let mut pending_photos = 0usize;
        let mut stale_model_photos = 0usize;
        let mut pending_indices: Vec<usize> = Vec::new();

        for (idx, photo) in photos.iter().enumerate() {
            if photo.file_state != PhotoFileState::Available {
                continue;
            }
            total_photos += 1;
            let state = states_by_id.get(&photo.id);
            match state {
                Some(s) if s.content_sha256 == photo.content_sha256 => match s.face_state {
                    PhotoFaceState::Analysed => {
                        if s.analysed_model
                            .as_deref()
                            .is_some_and(|m| models_compatible(m, active_model_id))
                        {
                            analysed_photos += 1;
                        } else {
                            stale_model_photos += 1;
                            pending_photos += 1;
                            pending_indices.push(idx);
                        }
                    }
                    PhotoFaceState::Unreadable => {
                        unreadable_photos += 1;
                    }
                    PhotoFaceState::Pending => {
                        pending_photos += 1;
                        pending_indices.push(idx);
                    }
                },
                _ => {
                    pending_photos += 1;
                    pending_indices.push(idx);
                }
            }
        }

        // Order pending photos starting after `cursor_photo_id` (wrapping to earlier pending
        // photos if any were added before the cursor).
        let ordered_pending_ids: Vec<String> = if pending_indices.is_empty() {
            Vec::new()
        } else if let Some(cursor_id) = job.as_ref().and_then(|j| j.cursor_photo_id.as_deref()) {
            if let Some(cursor_pos) = photos.iter().position(|p| p.id == cursor_id) {
                let split = pending_indices
                    .iter()
                    .position(|&idx| idx > cursor_pos)
                    .unwrap_or(0);
                pending_indices[split..]
                    .iter()
                    .chain(pending_indices[..split].iter())
                    .map(|&idx| photos[idx].id.clone())
                    .collect()
            } else {
                pending_indices
                    .iter()
                    .map(|&idx| photos[idx].id.clone())
                    .collect()
            }
        } else {
            pending_indices
                .iter()
                .map(|&idx| photos[idx].id.clone())
                .collect()
        };

        let next_photo_id = ordered_pending_ids.first().cloned();

        let progress = ActivityFaceJobProgress {
            activity_id: activity_id.to_string(),
            job,
            total_photos,
            analysed_photos,
            unreadable_photos,
            pending_photos,
            stale_model_photos,
            completed_photos: analysed_photos + unreadable_photos,
            next_photo_id,
        };
        Ok((progress, ordered_pending_ids))
    }

    /// Resets `cached_photo_state` and `local_face_jobs` for every **Photo Activity** on which
    /// `student_id` is currently rostered (used when a student opts in to `face_consent` or adds a
    /// non-duplicate Reference Gallery entry).
    pub(crate) fn reset_analysis_for_student_activities(
        &mut self,
        vault: &Vault,
        student_id: &str,
        reason: Option<&str>,
    ) -> Result<AnalysisResetResult, VaultError> {
        let activity_ids = list_activity_ids_for_student(vault, student_id)?;
        if activity_ids.is_empty() {
            return Ok(AnalysisResetResult::default());
        }
        let mut photo_ids = Vec::new();
        let mut seen_photos = HashSet::new();
        for act_id in &activity_ids {
            for photo in vault.list_classroom_photos_for_activity(act_id)? {
                if seen_photos.insert(photo.id.clone()) {
                    photo_ids.push(photo.id);
                }
            }
        }

        let now = Utc::now().to_rfc3339();
        let msg = reason
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Analysis reset for updated student face consent or reference gallery");

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut reset_photo_count = 0usize;
        for photo_id in &photo_ids {
            let updated = tx.execute(
                "UPDATE cached_photo_state
                 SET face_state = 'pending',
                     unreadable_reason = NULL,
                     analysed_model = NULL,
                     updated_at = ?3
                 WHERE vault_id = ?1 AND photo_id = ?2 AND face_state != 'pending'",
                params![self.vault_id, photo_id, now],
            )?;
            reset_photo_count += updated;
        }
        for act_id in &activity_ids {
            tx.execute(
                "INSERT INTO local_face_jobs (vault_id, activity_id, status, cursor_photo_id, message, updated_at)
                 VALUES (?1, ?2, 'pending', NULL, ?3, ?4)
                 ON CONFLICT(vault_id, activity_id) DO UPDATE SET
                     status = 'pending',
                     cursor_photo_id = NULL,
                     message = excluded.message,
                     updated_at = excluded.updated_at",
                params![self.vault_id, act_id, msg, now],
            )?;
        }
        tx.commit()?;

        Ok(AnalysisResetResult {
            reset_activity_ids: activity_ids,
            reset_photo_count,
        })
    }

    /// Assembles per-student deduplicated/capped [`StudentGallery`] lists for all opted-in
    /// rostered students on `activity_id`, strictly refusing any cached embedding produced by a
    /// different `model_id`.
    pub(crate) fn build_activity_galleries_strict(
        &self,
        vault: &Vault,
        activity_id: &str,
        active_model_id: &str,
    ) -> Result<Vec<StudentGallery>, VaultError> {
        let consented_students = vault.list_consented_students_for_activity(activity_id)?;
        if consented_students.is_empty() {
            return Ok(Vec::new());
        }

        let refs = vault.list_face_references_for_activity_roster(activity_id)?;

        // Preload all enrolment embeddings and referenced photo faces in two batch queries
        // instead of executing N+1 per-student/per-reference SQLite queries.
        let mut enrol_ref_ids: Vec<String> = Vec::new();
        let mut ref_photo_ids_set: HashSet<String> = HashSet::new();
        for fref in &refs {
            if fref.enrolment_sha256.is_some() {
                enrol_ref_ids.push(fref.id.clone());
            } else if let Some(ref pid) = fref.photo_id {
                ref_photo_ids_set.insert(pid.clone());
            }
        }
        let enrol_cache = self.load_cached_enrolment_embeddings_map(&enrol_ref_ids)?;
        let ref_photo_ids: Vec<String> = ref_photo_ids_set.into_iter().collect();
        let photo_faces_cache = self.list_cached_photo_faces_by_photo(&ref_photo_ids, false)?;
        let mut photo_sha_cache: HashMap<String, Option<String>> = HashMap::new();
        for pid in &ref_photo_ids {
            let sha = vault
                .get_classroom_photo(pid)
                .ok()
                .map(|p| p.content_sha256);
            photo_sha_cache.insert(pid.clone(), sha);
        }

        let mut refs_by_student: HashMap<String, Vec<FaceReference>> = HashMap::new();
        for fref in refs {
            refs_by_student
                .entry(fref.student_id.clone())
                .or_default()
                .push(fref);
        }

        let mut galleries = Vec::with_capacity(consented_students.len());
        for student in consented_students {
            let student_refs = refs_by_student.remove(&student.id).unwrap_or_default();
            let raw_embeddings = Self::resolve_reference_embeddings_from_maps(
                &student_refs,
                active_model_id,
                &enrol_cache,
                &photo_sha_cache,
                &photo_faces_cache,
            )?;
            let embeddings = deduplicate_and_cap_gallery(raw_embeddings, |e| e.as_slice());
            galleries.push(StudentGallery {
                student_id: student.id,
                consented: true,
                embeddings,
            });
        }
        Ok(galleries)
    }

    /// Resolves cached embeddings for `refs` under `active_model_id`, refusing to mix embeddings
    /// produced by any incompatible `model_id`.
    pub(crate) fn collect_reference_embeddings_strict(
        &self,
        vault: &Vault,
        refs: &[FaceReference],
        active_model_id: &str,
    ) -> Result<Vec<Vec<f32>>, VaultError> {
        let mut enrol_ref_ids: Vec<String> = Vec::new();
        let mut ref_photo_ids_set: HashSet<String> = HashSet::new();
        for fref in refs {
            if fref.enrolment_sha256.is_some() {
                enrol_ref_ids.push(fref.id.clone());
            } else if let Some(ref pid) = fref.photo_id {
                ref_photo_ids_set.insert(pid.clone());
            }
        }
        let enrol_cache = self.load_cached_enrolment_embeddings_map(&enrol_ref_ids)?;
        let ref_photo_ids: Vec<String> = ref_photo_ids_set.into_iter().collect();
        let photo_faces_cache = self.list_cached_photo_faces_by_photo(&ref_photo_ids, false)?;
        let mut photo_sha_cache: HashMap<String, Option<String>> = HashMap::new();
        for pid in &ref_photo_ids {
            let sha = vault
                .get_classroom_photo(pid)
                .ok()
                .map(|p| p.content_sha256);
            photo_sha_cache.insert(pid.clone(), sha);
        }
        Self::resolve_reference_embeddings_from_maps(
            refs,
            active_model_id,
            &enrol_cache,
            &photo_sha_cache,
            &photo_faces_cache,
        )
    }

    fn resolve_reference_embeddings_from_maps(
        refs: &[FaceReference],
        active_model_id: &str,
        enrol_cache: &HashMap<String, CachedEnrolmentEmbedding>,
        photo_sha_cache: &HashMap<String, Option<String>>,
        photo_faces_cache: &HashMap<String, Vec<CachedPhotoFace>>,
    ) -> Result<Vec<Vec<f32>>, VaultError> {
        let mut embeddings = Vec::new();

        for fref in refs {
            if let Some(ref enrol_sha) = fref.enrolment_sha256 {
                if let Some(row) = enrol_cache.get(&fref.id) {
                    if !models_compatible(&row.model_id, active_model_id) {
                        return Err(VaultError::Validation(format!(
                            "Incompatible face model version in FaceCache: expected '{active_model_id}', found '{}' for enrolment reference '{}'. Run model rebuild reset before scoring.",
                            row.model_id, fref.id
                        )));
                    }
                    if row.content_sha256 == *enrol_sha {
                        embeddings.push(row.embedding.clone());
                    }
                }
            } else if let Some(ref photo_id) = fref.photo_id {
                let Some(expected_sha) = photo_sha_cache.get(photo_id).and_then(|s| s.as_deref()) else {
                    continue;
                };
                let Some(faces) = photo_faces_cache.get(photo_id) else {
                    continue;
                };
                let target_box = fref.face_box.to_face_box();
                let mut best_match: Option<(f32, &CachedPhotoFace)> = None;
                for face in faces {
                    if face.content_sha256 != expected_sha {
                        continue;
                    }
                    if !models_compatible(&face.model_id, active_model_id) {
                        return Err(VaultError::Validation(format!(
                            "Incompatible face model version in FaceCache: expected '{active_model_id}', found '{}' on photo '{}'. Run model rebuild reset before scoring.",
                            face.model_id, photo_id
                        )));
                    }
                    let iou = bbox_iou(target_box, face.face_box.to_face_box());
                    if iou >= IOU_MATCH
                        && best_match.is_none_or(|(best_iou, _)| iou > best_iou)
                    {
                        best_match = Some((iou, face));
                    }
                }
                if let Some((_, matched_face)) = best_match {
                    embeddings.push(matched_face.embedding.clone());
                }
            }
        }

        Ok(embeddings)
    }

    pub(crate) fn clear_photo_cache_entry(&mut self, photo_id: &str) -> Result<(), VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM cached_photo_faces WHERE vault_id = ?1 AND photo_id = ?2",
            params![self.vault_id, photo_id],
        )?;
        tx.execute(
            "DELETE FROM cached_photo_state WHERE vault_id = ?1 AND photo_id = ?2",
            params![self.vault_id, photo_id],
        )?;
        tx.commit()?;
        Ok(())
    }
}

pub(crate) fn list_activity_ids_for_student(
    vault: &Vault,
    student_id: &str,
) -> Result<Vec<String>, VaultError> {
    let mut stmt = vault.conn.prepare(
        "SELECT activity_id
         FROM activity_rosters
         WHERE student_id = ?1
         ORDER BY activity_id ASC",
    )?;
    let rows = stmt.query_map(params![student_id], |row| row.get::<_, String>(0))?;
    let mut unique = BTreeSet::new();
    for row in rows {
        unique.insert(row?);
    }
    Ok(unique.into_iter().collect())
}

fn list_consented_photo_references_for_photo(
    vault: &Vault,
    photo_id: &str,
) -> Result<Vec<FaceReference>, VaultError> {
    let mut stmt = vault.conn.prepare(
        "SELECT fr.id, fr.student_id, fr.photo_id,
                fr.enrolment_relative_path, fr.enrolment_sha256, fr.enrolment_size_bytes,
                fr.box_x, fr.box_y, fr.box_w, fr.box_h, fr.added_at
         FROM face_references fr
         INNER JOIN students s ON s.id = fr.student_id
         WHERE fr.photo_id = ?1 AND s.face_consent = 1
         ORDER BY fr.added_at ASC, fr.id ASC",
    )?;
    let rows = stmt.query_map(params![photo_id], |row| {
        Ok(FaceReference {
            id: row.get(0)?,
            student_id: row.get(1)?,
            photo_id: row.get(2)?,
            enrolment_relative_path: row.get(3)?,
            enrolment_sha256: row.get(4)?,
            enrolment_size_bytes: row.get(5)?,
            face_box: NormalizedFaceBox {
                x: row.get(6)?,
                y: row.get(7)?,
                w: row.get(8)?,
                h: row.get(9)?,
            },
            added_at: row.get(10)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(VaultError::from)
}
