use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::face_matcher::{
    bbox_iou, classify_face, cosine_similarity, deduplicate_and_cap_gallery,
    evaluate_gallery_admission, models_compatible, score_against_gallery, FaceBox,
    FaceClassification, FaceRejection as MatcherFaceRejection, GalleryAdmission, MatchCandidate,
    MatchContext, StudentGallery, FLOOR, GALLERY_CAP, IOU_MATCH,
};
use crate::vault::face_cache::store::validate_model_id;
use crate::vault::face_cache::{
    encode_normalized_embedding, ActivityFaceJobProgress, AnalysisResetResult, CachedPhotoFace,
    FaceCache,
};
use crate::vault::photo_coverage::{NormalizedFaceBox, PhotoTag};
use crate::vault::{Vault, VaultError};

/// A high-confidence suggestion chip (`ClearMatch`: score >= `FLOOR`, margin >= `MARGIN`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityFaceSuggestion {
    pub photo_id: String,
    pub face_id: String,
    pub face_box: NormalizedFaceBox,
    pub student_id: String,
    pub score: f32,
    pub margin: f32,
}

/// An ambiguous face routed to the activity's review queue (up to top 3 candidates).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityReviewQueueItem {
    pub photo_id: String,
    pub face_id: String,
    pub face_box: NormalizedFaceBox,
    pub candidates: Vec<MatchCandidate>,
}

/// Complete face-matching evaluation for a **Photo Activity**, combining synced `Vault` state
/// with device-local `FaceCache` embeddings via [`crate::face_matcher`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityFaceEvaluation {
    pub activity_id: String,
    pub model_id: String,
    pub consented_student_count: usize,
    pub suggestions: Vec<ActivityFaceSuggestion>,
    pub review_queue: Vec<ActivityReviewQueueItem>,
    pub job_progress: ActivityFaceJobProgress,
}

/// Summary returned by [`FaceCache::reset_for_model_version`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelRebuildResetResult {
    pub active_model_id: String,
    pub deleted_photo_face_count: usize,
    pub deleted_enrolment_embedding_count: usize,
    pub reset_photo_state_count: usize,
    pub reset_job_count: usize,
}

/// Summary returned when evaluating whether a newly added photo-backed reference triggers an
/// activity analysis reset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReferenceAdmissionResetResult {
    pub gallery_admission: GalleryAdmission,
    pub triggered_analysis_reset: bool,
    pub reset: AnalysisResetResult,
}

impl FaceCache {
    /// Combines synced `Vault` state (rostered consented students, `photo_tags`,
    /// `face_references`, `face_rejections`, `face_dismissals`) with device-local `FaceCache`
    /// embeddings via [`crate::face_matcher`] to compute an activity's suggestion chips
    /// (`ClearMatch`), top-3 review queue, and derived job progress.
    ///
    /// - Returns empty `suggestions` and `review_queue` immediately when zero rostered students
    ///   have `face_consent`.
    /// - Refuses to score mixed or incompatible `model_id` embeddings (returning
    ///   [`VaultError::Validation`]).
    pub(crate) fn evaluate_activity_faces(
        &self,
        vault: &Vault,
        activity_id: &str,
        active_model_id: &str,
    ) -> Result<ActivityFaceEvaluation, VaultError> {
        let active_model_id = validate_model_id(active_model_id)?;
        let _ = vault.get_photo_activity(activity_id)?;
        let job_progress =
            self.derive_activity_job_progress(vault, activity_id, active_model_id)?;

        let consented_students = vault.list_consented_students_for_activity(activity_id)?;
        if consented_students.is_empty() {
            return Ok(ActivityFaceEvaluation {
                activity_id: activity_id.to_string(),
                model_id: active_model_id.to_string(),
                consented_student_count: 0,
                suggestions: Vec::new(),
                review_queue: Vec::new(),
                job_progress,
            });
        }

        let consented_student_count = consented_students.len();
        let galleries =
            self.build_activity_galleries_strict(vault, activity_id, active_model_id)?;

        let photos = vault.list_classroom_photos_for_activity(activity_id)?;
        let photo_ids: Vec<String> = photos.iter().map(|p| p.id.clone()).collect();
        let cached_faces_by_photo = self.list_cached_photo_faces_by_photo(&photo_ids, false)?;
        let all_tags = vault.list_photo_tags_for_activity(activity_id)?;
        let all_rejections = vault.list_face_rejections_for_activity(activity_id)?;
        let all_dismissals = vault.list_face_dismissals_for_activity(activity_id)?;

        let mut tags_by_photo: HashMap<String, Vec<PhotoTag>> = HashMap::new();
        for tag in all_tags {
            tags_by_photo
                .entry(tag.photo_id.clone())
                .or_default()
                .push(tag);
        }

        let mut rejections_by_photo: HashMap<String, Vec<MatcherFaceRejection>> = HashMap::new();
        for rej in all_rejections {
            rejections_by_photo
                .entry(rej.photo_id)
                .or_default()
                .push(MatcherFaceRejection {
                    student_id: rej.student_id,
                    face_box: rej.face_box.to_face_box(),
                });
        }

        let mut dismissals_by_photo: HashMap<String, Vec<FaceBox>> = HashMap::new();
        for dis in all_dismissals {
            dismissals_by_photo
                .entry(dis.photo_id)
                .or_default()
                .push(dis.face_box.to_face_box());
        }

        let mut suggestions = Vec::new();
        let mut review_queue = Vec::new();

        for photo in &photos {
            let Some(cached_faces) = cached_faces_by_photo.get(&photo.id) else {
                continue;
            };
            if cached_faces.is_empty() {
                continue;
            }

            let photo_tags = tags_by_photo
                .get(&photo.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let tagged_student_ids: Vec<String> =
                photo_tags.iter().map(|t| t.student_id.clone()).collect();
            let bound_tag_boxes: Vec<FaceBox> = photo_tags
                .iter()
                .filter_map(|t| t.face_box.map(|b| b.to_face_box()))
                .collect();
            let unbound_tagged_student_ids: Vec<String> = photo_tags
                .iter()
                .filter(|t| t.face_box.is_none())
                .map(|t| t.student_id.clone())
                .collect();
            let rejections = rejections_by_photo
                .get(&photo.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let dismissed_boxes = dismissals_by_photo
                .get(&photo.id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);

            let ctx = MatchContext {
                already_tagged_student_ids: &tagged_student_ids,
                rejections,
                dismissed_boxes,
            };

            let mut unclaimed_faces: Vec<(FaceBox, &CachedPhotoFace)> = Vec::new();
            for face in cached_faces {
                if face.content_sha256 != photo.content_sha256 {
                    continue;
                }
                if !models_compatible(&face.model_id, active_model_id) {
                    return Err(VaultError::Validation(format!(
                        "Incompatible face model version in FaceCache: expected '{active_model_id}', found '{}' on photo '{}'. Run model rebuild reset before scoring.",
                        face.model_id, photo.id
                    )));
                }

                let face_box = face.face_box.to_face_box();
                // Skip face boxes already claimed by an accepted face-bound PhotoTag
                // or explicitly dismissed on this photo.
                if bound_tag_boxes
                    .iter()
                    .any(|&tag_box| bbox_iou(face_box, tag_box) >= IOU_MATCH)
                    || dismissed_boxes
                        .iter()
                        .any(|&dismissed| bbox_iou(face_box, dismissed) >= IOU_MATCH)
                {
                    continue;
                }

                unclaimed_faces.push((face_box, face));
            }

            let claimed_by_unbound = claimed_face_indices_for_unbound_tags(
                &unclaimed_faces,
                &unbound_tagged_student_ids,
                &galleries,
                &ctx,
            );

            for ((face_box, face), is_claimed) in
                unclaimed_faces.into_iter().zip(claimed_by_unbound)
            {
                if is_claimed {
                    continue;
                }

                match classify_face(face_box, &face.embedding, &galleries, &ctx) {
                    FaceClassification::ClearMatch { candidate, margin } => {
                        suggestions.push(ActivityFaceSuggestion {
                            photo_id: photo.id.clone(),
                            face_id: face.id.clone(),
                            face_box: face.face_box,
                            student_id: candidate.student_id,
                            score: candidate.score,
                            margin,
                        });
                    }
                    FaceClassification::ReviewQueue { candidates } => {
                        review_queue.push(ActivityReviewQueueItem {
                            photo_id: photo.id.clone(),
                            face_id: face.id.clone(),
                            face_box: face.face_box,
                            candidates,
                        });
                    }
                    FaceClassification::BelowFloor | FaceClassification::Dismissed => {}
                }
            }
        }

        Ok(ActivityFaceEvaluation {
            activity_id: activity_id.to_string(),
            model_id: active_model_id.to_string(),
            consented_student_count,
            suggestions,
            review_queue,
            job_progress,
        })
    }

    /// Returns `true` if `FaceCache` holds any cached photo faces, cached enrolment embeddings,
    /// or analysed photo states produced by a `model_id` incompatible with `active_model_id`.
    pub(crate) fn has_incompatible_model_embeddings(
        &self,
        active_model_id: &str,
    ) -> Result<bool, VaultError> {
        let active_model_id = validate_model_id(active_model_id)?;
        let incompatible_faces: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM cached_photo_faces WHERE vault_id = ?1 AND model_id != ?2",
            params![self.vault_id, active_model_id],
            |row| row.get(0),
        )?;
        if incompatible_faces > 0 {
            return Ok(true);
        }
        let incompatible_enrol: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM cached_enrolment_embeddings WHERE vault_id = ?1 AND model_id != ?2",
            params![self.vault_id, active_model_id],
            |row| row.get(0),
        )?;
        if incompatible_enrol > 0 {
            return Ok(true);
        }
        let incompatible_states: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM cached_photo_state
             WHERE vault_id = ?1 AND face_state = 'analysed'
               AND (analysed_model IS NULL OR analysed_model != ?2)",
            params![self.vault_id, active_model_id],
            |row| row.get(0),
        )?;
        Ok(incompatible_states > 0)
    }

    /// Invalidates all cached embeddings, analysis states, and resumable job cursors belonging to
    /// any model version other than `new_model_id`, recording `new_model_id` as the active model
    /// for a clean rebuild.
    pub(crate) fn reset_for_model_version(
        &mut self,
        new_model_id: &str,
    ) -> Result<ModelRebuildResetResult, VaultError> {
        let new_model_id = validate_model_id(new_model_id)?.to_string();
        let now = Utc::now().to_rfc3339();
        let rebuild_msg = format!("Model version changed to '{new_model_id}'; rebuild required");

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let deleted_photo_face_count = tx.execute(
            "DELETE FROM cached_photo_faces WHERE vault_id = ?1 AND model_id != ?2",
            params![self.vault_id, new_model_id],
        )?;
        let deleted_enrolment_embedding_count = tx.execute(
            "DELETE FROM cached_enrolment_embeddings WHERE vault_id = ?1 AND model_id != ?2",
            params![self.vault_id, new_model_id],
        )?;
        let reset_photo_state_count = tx.execute(
            "UPDATE cached_photo_state
             SET face_state = 'pending',
                 unreadable_reason = NULL,
                 analysed_model = NULL,
                 updated_at = ?3
             WHERE vault_id = ?1
               AND face_state != 'pending'
               AND (analysed_model IS NULL OR analysed_model != ?2)",
            params![self.vault_id, new_model_id, now],
        )?;
        let reset_job_count = tx.execute(
            "UPDATE local_face_jobs
             SET status = 'pending',
                 cursor_photo_id = NULL,
                 message = ?2,
                 updated_at = ?3
             WHERE vault_id = ?1",
            params![self.vault_id, rebuild_msg, now],
        )?;
        tx.execute(
            "INSERT INTO face_cache_meta (vault_id, active_model_id, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(vault_id) DO UPDATE SET
                 active_model_id = excluded.active_model_id,
                 updated_at = excluded.updated_at",
            params![self.vault_id, new_model_id, now],
        )?;

        tx.commit()?;

        Ok(ModelRebuildResetResult {
            active_model_id: new_model_id,
            deleted_photo_face_count,
            deleted_enrolment_embedding_count,
            reset_photo_state_count,
            reset_job_count,
        })
    }

    /// Resets cached photo analysis state and job cursors across every **Photo Activity** where
    /// `student_id` is rostered after the student opts into `face_consent`.
    #[cfg(test)]
    pub(crate) fn on_student_opt_in(
        &mut self,
        vault: &Vault,
        student_id: &str,
    ) -> Result<AnalysisResetResult, VaultError> {
        let student = vault.get_student(student_id)?;
        if !student.face_consent {
            return Err(VaultError::Validation(format!(
                "Cannot trigger opt-in analysis reset for student '{}' while face_consent is disabled.",
                student.short_name
            )));
        }
        self.reset_analysis_for_student_activities(
            vault,
            student_id,
            Some("Student opted into on-device face matching"),
        )
    }

    /// Evaluates whether a candidate photo-backed reference embedding for an opted-in student
    /// passes the 20-slot Reference Gallery cap (`GALLERY_CAP`) and near-duplicate threshold
    /// (`DUPLICATE_SIMILARITY = 0.97`) *before* inserting a synced `face_references` row.
    pub(crate) fn evaluate_photo_reference_admission(
        &self,
        vault: &Vault,
        student_id: &str,
        candidate_embedding: &[f32],
        model_id: &str,
    ) -> Result<GalleryAdmission, VaultError> {
        let model_id = validate_model_id(model_id)?;
        let student = vault.get_student(student_id)?;
        if !student.face_consent {
            return Err(VaultError::Validation(format!(
                "Cannot admit reference for student '{}' without face_consent enabled.",
                student.short_name
            )));
        }
        let existing_refs = vault.list_face_references_for_student(student_id)?;
        if existing_refs.len() >= GALLERY_CAP {
            return Ok(GalleryAdmission::SkipGalleryFull);
        }
        let (normalized, _) = encode_normalized_embedding(candidate_embedding)?;
        let existing_embeddings =
            self.collect_reference_embeddings_strict(vault, &existing_refs, model_id)?;
        let deduped = deduplicate_and_cap_gallery(existing_embeddings, |e| e.as_slice());
        Ok(evaluate_gallery_admission(&normalized, &deduped))
    }

    /// Evaluates whether a newly accepted photo-backed Reference Gallery entry is a non-duplicate
    /// addition (`GalleryAdmission::Admit`) against `student_id`'s other cached references under
    /// `model_id`, and resets rostered activity analysis when admitted.
    pub(crate) fn on_photo_reference_added(
        &mut self,
        vault: &Vault,
        student_id: &str,
        reference_id: &str,
        candidate_embedding: &[f32],
        model_id: &str,
    ) -> Result<ReferenceAdmissionResetResult, VaultError> {
        let model_id = validate_model_id(model_id)?;
        let student = vault.get_student(student_id)?;
        if !student.face_consent {
            return Err(VaultError::Validation(format!(
                "Cannot admit reference for student '{}' without face_consent enabled.",
                student.short_name
            )));
        }
        let (normalized, _) = encode_normalized_embedding(candidate_embedding)?;
        let other_refs: Vec<_> = vault
            .list_face_references_for_student(student_id)?
            .into_iter()
            .filter(|r| r.id != reference_id)
            .collect();
        let existing_embeddings =
            self.collect_reference_embeddings_strict(vault, &other_refs, model_id)?;
        let deduped = deduplicate_and_cap_gallery(existing_embeddings, |e| e.as_slice());
        let admission = evaluate_gallery_admission(&normalized, &deduped);

        if admission == GalleryAdmission::Admit {
            let reset = self.reset_analysis_for_student_activities(
                vault,
                student_id,
                Some("New non-duplicate photo face reference added"),
            )?;
            let triggered = !reset.reset_activity_ids.is_empty();
            Ok(ReferenceAdmissionResetResult {
                gallery_admission: admission,
                triggered_analysis_reset: triggered,
                reset,
            })
        } else {
            Ok(ReferenceAdmissionResetResult {
                gallery_admission: admission,
                triggered_analysis_reset: false,
                reset: AnalysisResetResult::default(),
            })
        }
    }
}

/// Identifies unclaimed, non-dismissed faces on a photo that are already accounted
/// for by unbound `PhotoTag`s (`face_box: None`, such as manual tags or demoted
/// `was a face tag` tags) so they do not re-prompt with false matches against
/// other students.
fn claimed_face_indices_for_unbound_tags(
    unclaimed_faces: &[(FaceBox, &CachedPhotoFace)],
    unbound_tagged_student_ids: &[String],
    galleries: &[StudentGallery],
    ctx: &MatchContext<'_>,
) -> Vec<bool> {
    let mut claimed_faces = vec![false; unclaimed_faces.len()];
    if unbound_tagged_student_ids.is_empty() || unclaimed_faces.is_empty() {
        return claimed_faces;
    }

    // If every remaining unclaimed, non-dismissed face on the photo is already
    // accounted for by an unbound tag (e.g., 1 manual tag on a 1-face portrait),
    // suppress all of them — even if the tagged student lacks consent or embeddings.
    if unclaimed_faces.len() <= unbound_tagged_student_ids.len() {
        claimed_faces.fill(true);
        return claimed_faces;
    }

    // Multi-face photo with fewer unbound tags than unclaimed faces: greedily
    // match unbound tagged students to their best face (requiring score >= FLOOR
    // and at least as strong as the best untagged candidate on that face) so the
    // unbound student's face is suppressed while other faces still get suggestions.
    let best_untagged_scores: Vec<f32> = unclaimed_faces
        .iter()
        .map(|(face_box, face)| {
            score_against_gallery(*face_box, &face.embedding, galleries, ctx)
                .first()
                .map(|c| c.score)
                .unwrap_or(0.0)
        })
        .collect();

    let mut pairs: Vec<(usize, usize, f32)> = Vec::new();
    for (unbound_idx, student_id) in unbound_tagged_student_ids.iter().enumerate() {
        let student_embeddings: Vec<&[f32]> = galleries
            .iter()
            .filter(|g| g.consented && g.student_id == *student_id)
            .flat_map(|g| g.embeddings.iter().map(Vec::as_slice))
            .collect();
        if student_embeddings.is_empty() {
            continue;
        }

        for (face_idx, (face_box, face)) in unclaimed_faces.iter().enumerate() {
            let is_rejected = ctx.rejections.iter().any(|rej| {
                rej.student_id == *student_id && bbox_iou(*face_box, rej.face_box) >= IOU_MATCH
            });
            if is_rejected {
                continue;
            }

            let best_score = student_embeddings
                .iter()
                .map(|emb| cosine_similarity(&face.embedding, emb))
                .fold(f32::NEG_INFINITY, f32::max);

            if best_score.is_finite()
                && best_score >= FLOOR
                && best_score >= best_untagged_scores[face_idx]
            {
                pairs.push((unbound_idx, face_idx, best_score));
            }
        }
    }

    pairs.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
    });

    let mut used_unbound = vec![false; unbound_tagged_student_ids.len()];
    for (unbound_idx, face_idx, _score) in pairs {
        if !used_unbound[unbound_idx] && !claimed_faces[face_idx] {
            used_unbound[unbound_idx] = true;
            claimed_faces[face_idx] = true;
        }
    }

    claimed_faces
}
