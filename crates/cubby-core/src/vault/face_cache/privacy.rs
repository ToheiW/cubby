use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::Utc;
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::vault::face_cache::{AnalysisResetResult, FaceCache};
use crate::vault::photo_coverage::PhotoFileState;
use crate::vault::sync::ApplySyncOpsResult;
use crate::vault::{Vault, VaultError};

/// Summary returned by per-student privacy purge and post-sync reconciliation operations.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct FaceCachePurgeResult {
    pub purged_student_ids: Vec<String>,
    pub deleted_photo_face_count: usize,
    pub deleted_enrolment_embedding_count: usize,
    pub deleted_orphaned_photo_state_count: usize,
}

/// Summary returned by [`FaceCache::clear_local_face_cache`] / [`Vault::clear_local_face_cache`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClearLocalFaceCacheResult {
    pub deleted_photo_face_count: usize,
    pub deleted_enrolment_embedding_count: usize,
    pub deleted_photo_state_count: usize,
    pub deleted_job_count: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub bytes_reclaimed: u64,
}

impl FaceCache {
    /// Immediately purges every cached photo face embedding and cached enrolment embedding
    /// associated with `student_id` in this `vault_id`, without affecting other opted-in
    /// students' independent cached embeddings (`ADR-0019`).
    pub(crate) fn purge_student(&mut self, student_id: &str) -> Result<FaceCachePurgeResult, VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // 1. Delete any cached_photo_faces row where `student_id` holds a photo-backed Reference
        //    Gallery link (`reference_id IS NOT NULL`) AND no other student holds a `reference_id
        //    IS NOT NULL` link on that face.
        let deleted_ref_faces = tx.execute(
            "DELETE FROM cached_photo_faces
             WHERE vault_id = ?1
               AND id IN (
                   SELECT face_id
                   FROM cached_photo_face_students
                   WHERE vault_id = ?1 AND student_id = ?2 AND reference_id IS NOT NULL
               )
               AND id NOT IN (
                   SELECT face_id
                   FROM cached_photo_face_students
                   WHERE vault_id = ?1 AND student_id != ?2 AND reference_id IS NOT NULL
               )",
            params![self.vault_id, student_id],
        )?;
        // 2. Remove all student links for `student_id` (tentative matches and any shared ref links).
        let deleted_links = tx.execute(
            "DELETE FROM cached_photo_face_students
             WHERE vault_id = ?1 AND student_id = ?2",
            params![self.vault_id, student_id],
        )?;
        // 3. Delete only `cached_photo_faces` rows in this vault that now have zero remaining
        //    `cached_photo_face_students` links, preserving other opted-in students' embeddings.
        let deleted_orphan_faces = tx.execute(
            "DELETE FROM cached_photo_faces
             WHERE vault_id = ?1
               AND id NOT IN (
                   SELECT DISTINCT face_id
                   FROM cached_photo_face_students
                   WHERE vault_id = ?1
               )",
            params![self.vault_id],
        )?;
        let deleted_photo_face_count = deleted_ref_faces + deleted_orphan_faces;
        let deleted_enrolment_embedding_count = tx.execute(
            "DELETE FROM cached_enrolment_embeddings
             WHERE vault_id = ?1 AND student_id = ?2",
            params![self.vault_id, student_id],
        )?;
        tx.commit()?;

        let purged_student_ids = if deleted_photo_face_count > 0
            || deleted_links > 0
            || deleted_enrolment_embedding_count > 0
        {
            vec![student_id.to_string()]
        } else {
            Vec::new()
        };

        Ok(FaceCachePurgeResult {
            purged_student_ids,
            deleted_photo_face_count,
            deleted_enrolment_embedding_count,
            deleted_orphaned_photo_state_count: 0,
        })
    }

    /// Removes a single cached enrolment embedding for `face_reference_id`.
    pub(crate) fn delete_enrolment_embedding(
        &mut self,
        face_reference_id: &str,
    ) -> Result<bool, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM cached_enrolment_embeddings
             WHERE vault_id = ?1 AND face_reference_id = ?2",
            params![self.vault_id, face_reference_id],
        )?;
        Ok(deleted > 0)
    }

    /// Removes `cached_photo_face_students` links referencing a deleted photo-backed
    /// `FaceReference` and prunes any `cached_photo_faces` rows left with zero remaining links.
    pub(crate) fn delete_photo_reference_link(
        &mut self,
        face_reference_id: &str,
    ) -> Result<usize, VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let deleted_links = tx.execute(
            "DELETE FROM cached_photo_face_students
             WHERE vault_id = ?1 AND reference_id = ?2",
            params![self.vault_id, face_reference_id],
        )?;
        let deleted_faces = if deleted_links > 0 {
            tx.execute(
                "DELETE FROM cached_photo_faces
                 WHERE vault_id = ?1
                   AND id NOT IN (
                       SELECT DISTINCT face_id
                       FROM cached_photo_face_students
                       WHERE vault_id = ?1
                   )",
                params![self.vault_id],
            )?
        } else {
            0
        };
        tx.commit()?;
        Ok(deleted_faces)
    }

    /// Resets a photo's cached analysis after its `activity_id` changes (move or activity delete),
    /// while preserving `cached_photo_faces` rows that back an accepted photo-backed
    /// **Reference Gallery** entry (`reference_id IS NOT NULL`).
    pub(crate) fn reset_photo_after_activity_change(
        &mut self,
        photo_id: &str,
        is_unassigned: bool,
    ) -> Result<(), VaultError> {
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM cached_photo_face_students
             WHERE vault_id = ?1
               AND reference_id IS NULL
               AND face_id IN (
                   SELECT id FROM cached_photo_faces
                   WHERE vault_id = ?1 AND photo_id = ?2
               )",
            params![self.vault_id, photo_id],
        )?;
        tx.execute(
            "DELETE FROM cached_photo_faces
             WHERE vault_id = ?1
               AND photo_id = ?2
               AND id NOT IN (
                   SELECT DISTINCT face_id
                   FROM cached_photo_face_students
                   WHERE vault_id = ?1
               )",
            params![self.vault_id, photo_id],
        )?;
        if is_unassigned {
            tx.execute(
                "DELETE FROM cached_photo_state
                 WHERE vault_id = ?1 AND photo_id = ?2",
                params![self.vault_id, photo_id],
            )?;
        } else {
            tx.execute(
                "UPDATE cached_photo_state
                 SET face_state = 'pending',
                     unreadable_reason = NULL,
                     analysed_model = NULL,
                     updated_at = ?3
                 WHERE vault_id = ?1 AND photo_id = ?2",
                params![self.vault_id, photo_id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes the device-local face job entry for a deleted `PhotoActivity`.
    pub(crate) fn delete_activity_face_job(&mut self, activity_id: &str) -> Result<bool, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM local_face_jobs
             WHERE vault_id = ?1 AND activity_id = ?2",
            params![self.vault_id, activity_id],
        )?;
        Ok(deleted > 0)
    }

    /// Purges all cached faces and photo analysis state rows for a batch of `photo_ids`
    /// in this `vault_id`.
    pub(crate) fn purge_photos(&mut self, photo_ids: &[String]) -> Result<FaceCachePurgeResult, VaultError> {
        if photo_ids.is_empty() {
            return Ok(FaceCachePurgeResult::default());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut deleted_photo_face_count = 0usize;
        let mut deleted_orphaned_photo_state_count = 0usize;
        for photo_id in photo_ids {
            deleted_photo_face_count += tx.execute(
                "DELETE FROM cached_photo_faces WHERE vault_id = ?1 AND photo_id = ?2",
                params![self.vault_id, photo_id],
            )?;
            deleted_orphaned_photo_state_count += tx.execute(
                "DELETE FROM cached_photo_state WHERE vault_id = ?1 AND photo_id = ?2",
                params![self.vault_id, photo_id],
            )?;
        }
        tx.commit()?;
        Ok(FaceCachePurgeResult {
            purged_student_ids: Vec::new(),
            deleted_photo_face_count,
            deleted_enrolment_embedding_count: 0,
            deleted_orphaned_photo_state_count,
        })
    }

    /// Purges all device-local cached face embeddings, photo analysis states, and local face jobs
    /// for this `vault_id` and compacts the SQLite file with `VACUUM` (`ADR-0019`, `ADR-0020`).
    ///
    /// Has zero impact on `vault.db`, `students.face_consent`, or synced `face_references`.
    pub(crate) fn clear_local_face_cache(&mut self) -> Result<ClearLocalFaceCacheResult, VaultError> {
        let bytes_before = self.disk_size_bytes()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // `cached_photo_face_students` cascades via `ON DELETE CASCADE` on `cached_photo_faces`.
        let deleted_photo_face_count = tx.execute(
            "DELETE FROM cached_photo_faces WHERE vault_id = ?1",
            params![self.vault_id],
        )?;
        let deleted_enrolment_embedding_count = tx.execute(
            "DELETE FROM cached_enrolment_embeddings WHERE vault_id = ?1",
            params![self.vault_id],
        )?;
        let deleted_photo_state_count = tx.execute(
            "DELETE FROM cached_photo_state WHERE vault_id = ?1",
            params![self.vault_id],
        )?;
        let deleted_job_count = tx.execute(
            "DELETE FROM local_face_jobs WHERE vault_id = ?1",
            params![self.vault_id],
        )?;
        tx.commit()?;

        // Checkpoint WAL, compact pages with VACUUM, and truncate WAL so on-disk bytes drop immediately.
        let _ = self
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");

        let bytes_after = self.disk_size_bytes()?;
        Ok(ClearLocalFaceCacheResult {
            deleted_photo_face_count,
            deleted_enrolment_embedding_count,
            deleted_photo_state_count,
            deleted_job_count,
            bytes_before,
            bytes_after,
            bytes_reclaimed: bytes_before.saturating_sub(bytes_after),
        })
    }

    /// Reconciles `FaceCache` immediately after [`Vault::apply_remote_ops`]:
    /// - Purges cached photo faces and enrolment embeddings for every student in
    ///   `apply_result.face_purge_student_ids`.
    /// - Removes cached enrolment embeddings for `apply_result.deleted_face_reference_ids`.
    /// - Clears cached photo faces/states for `apply_result.deleted_classroom_photo_ids`.
    /// - Runs a full [`FaceCache::reconcile_privacy_with_vault`] sweep to catch any remaining
    ///   unconsented, missing, or zero-reference students or orphaned photo entries.
    /// - Resets activity analysis for any student who newly opted into `face_consent` remotely.
    pub(crate) fn reconcile_after_sync(
        &mut self,
        vault: &Vault,
        apply_result: &ApplySyncOpsResult,
    ) -> Result<FaceCachePurgeResult, VaultError> {
        let mut purged_students: BTreeSet<String> = BTreeSet::new();
        let mut deleted_photo_face_count = 0usize;
        let mut deleted_enrolment_embedding_count = 0usize;
        let mut deleted_orphaned_photo_state_count = 0usize;

        for student_id in &apply_result.face_purge_student_ids {
            let step = self.purge_student(student_id)?;
            for sid in step.purged_student_ids {
                purged_students.insert(sid);
            }
            deleted_photo_face_count += step.deleted_photo_face_count;
            deleted_enrolment_embedding_count += step.deleted_enrolment_embedding_count;
        }

        for ref_id in &apply_result.deleted_face_reference_ids {
            if self.delete_enrolment_embedding(ref_id)? {
                deleted_enrolment_embedding_count += 1;
            }
            deleted_photo_face_count += self.delete_photo_reference_link(ref_id)?;
        }

        for photo_id in &apply_result.deleted_classroom_photo_ids {
            let (faces_del, states_del) = self.delete_photo_cache_rows_counted(photo_id)?;
            deleted_photo_face_count += faces_del;
            deleted_orphaned_photo_state_count += states_del;
        }

        for photo_id in &apply_result.pruned_classroom_photo_ids {
            let (faces_del, states_del) = self.delete_photo_cache_rows_counted(photo_id)?;
            deleted_photo_face_count += faces_del;
            deleted_orphaned_photo_state_count += states_del;
        }

        for (photo_id, is_unassigned) in &apply_result.moved_classroom_photo_ids {
            self.reset_photo_after_activity_change(photo_id, *is_unassigned)?;
        }

        let sweep = self.reconcile_privacy_with_vault(vault)?;
        for sid in sweep.purged_student_ids {
            purged_students.insert(sid);
        }
        deleted_photo_face_count += sweep.deleted_photo_face_count;
        deleted_enrolment_embedding_count += sweep.deleted_enrolment_embedding_count;
        deleted_orphaned_photo_state_count += sweep.deleted_orphaned_photo_state_count;

        for student_id in &apply_result.face_opt_in_student_ids {
            if let Ok(student) = vault.get_student(student_id) {
                if student.face_consent {
                    let _ = self.reset_analysis_for_student_activities(
                        vault,
                        student_id,
                        Some("Student opted into face matching via peer sync"),
                    )?;
                }
            }
        }

        Ok(FaceCachePurgeResult {
            purged_student_ids: purged_students.into_iter().collect(),
            deleted_photo_face_count,
            deleted_enrolment_embedding_count,
            deleted_orphaned_photo_state_count,
        })
    }

    /// Reconciles all cached biometric entries in `FaceCache` against live `Vault` state:
    /// - Purges any student who no longer exists, has `face_consent = 0`, or holds zero synced
    ///   `face_references` (for example after **Forget face data**).
    /// - Deletes any `cached_enrolment_embeddings` whose `face_references` row was removed.
    /// - Deletes any `cached_photo_faces` / `cached_photo_state` whose `classroom_photos` row was
    ///   deleted.
    pub(crate) fn reconcile_privacy_with_vault(
        &mut self,
        vault: &Vault,
    ) -> Result<FaceCachePurgeResult, VaultError> {
        let cached_student_ids = self.list_all_cached_student_ids()?;
        let mut purged_students: BTreeSet<String> = BTreeSet::new();
        let mut deleted_photo_face_count = 0usize;
        let mut deleted_enrolment_embedding_count = 0usize;
        let mut deleted_orphaned_photo_state_count = 0usize;

        for student_id in cached_student_ids {
            let allowed = is_student_eligible_for_cached_biometrics(vault, &student_id)?;
            if !allowed {
                let step = self.purge_student(&student_id)?;
                for sid in step.purged_student_ids {
                    purged_students.insert(sid);
                }
                deleted_photo_face_count += step.deleted_photo_face_count;
                deleted_enrolment_embedding_count += step.deleted_enrolment_embedding_count;
            }
        }

        // Remove any enrolment embedding or photo-reference link whose face_reference_id no
        // longer exists in Vault.
        let cached_enrol_ref_ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT face_reference_id FROM cached_enrolment_embeddings WHERE vault_id = ?1",
            )?;
            let rows = stmt.query_map(params![self.vault_id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let cached_photo_ref_ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT reference_id FROM cached_photo_face_students
                 WHERE vault_id = ?1 AND reference_id IS NOT NULL",
            )?;
            let rows = stmt.query_map(params![self.vault_id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if !cached_enrol_ref_ids.is_empty() || !cached_photo_ref_ids.is_empty() {
            let live_refs = list_all_vault_face_reference_ids(vault)?;
            for ref_id in cached_enrol_ref_ids {
                if !live_refs.contains(&ref_id) && self.delete_enrolment_embedding(&ref_id)? {
                    deleted_enrolment_embedding_count += 1;
                }
            }
            for ref_id in cached_photo_ref_ids {
                if !live_refs.contains(&ref_id) {
                    deleted_photo_face_count += self.delete_photo_reference_link(&ref_id)?;
                }
            }
        }

        // Remove any cached faces / photo state whose classroom_photo no longer exists in Vault.
        let cached_photo_ids = self.list_all_cached_photo_ids()?;
        if !cached_photo_ids.is_empty() {
            let live_photos = list_all_vault_photo_ids(vault)?;
            for photo_id in cached_photo_ids {
                if !live_photos.contains(&photo_id) {
                    let (faces_del, states_del) = self.delete_photo_cache_rows_counted(&photo_id)?;
                    deleted_photo_face_count += faces_del;
                    deleted_orphaned_photo_state_count += states_del;
                }
            }
        }

        // Prune orphaned `local_face_jobs` whose `photo_activities` row was deleted (e.g. via
        // `delete_photo_activity`, `delete_class`, or remote sync).
        let cached_job_activity_ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT activity_id FROM local_face_jobs WHERE vault_id = ?1",
            )?;
            let rows = stmt.query_map(params![self.vault_id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if !cached_job_activity_ids.is_empty() {
            let live_activities = list_all_vault_activity_ids(vault)?;
            for activity_id in cached_job_activity_ids {
                if !live_activities.contains(&activity_id) {
                    let _ = self.delete_activity_face_job(&activity_id)?;
                }
            }
        }

        Ok(FaceCachePurgeResult {
            purged_student_ids: purged_students.into_iter().collect(),
            deleted_photo_face_count,
            deleted_enrolment_embedding_count,
            deleted_orphaned_photo_state_count,
        })
    }

    /// Finds consented students who hold at least one synced `face_references` entry (enrolment
    /// or `Available` photo-backed) that is not yet hydrated in this `FaceCache` under
    /// `active_model_id`, using a single SQL JOIN over `face_references` + `students`.
    pub(crate) fn find_students_with_unhydrated_references(
        &self,
        vault: &Vault,
        active_model_id: &str,
    ) -> Result<Vec<String>, VaultError> {
        let mut stmt = vault.conn.prepare(
            "SELECT fr.id, fr.student_id, fr.photo_id, fr.enrolment_sha256
             FROM face_references fr
             INNER JOIN students s ON s.id = fr.student_id
             WHERE s.face_consent = 1
             ORDER BY fr.student_id ASC, fr.id ASC",
        )?;
        let rows: Vec<(String, String, Option<String>, Option<String>)> = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut photo_sha_cache: HashMap<String, Option<String>> = HashMap::new();
        let mut students = BTreeSet::new();
        for (ref_id, student_id, photo_id, enrol_sha) in rows {
            if students.contains(&student_id) {
                continue;
            }
            if let Some(expected_sha) = enrol_sha {
                if !self.has_cached_enrolment_embedding(
                    &ref_id,
                    &expected_sha,
                    Some(active_model_id),
                )? {
                    students.insert(student_id);
                }
            } else if let Some(ref photo_id) = photo_id {
                let expected_sha = if let Some(cached) = photo_sha_cache.get(photo_id) {
                    cached.clone()
                } else {
                    let sha = vault
                        .get_classroom_photo(photo_id)
                        .ok()
                        .filter(|p| p.file_state == PhotoFileState::Available)
                        .map(|p| p.content_sha256);
                    photo_sha_cache.insert(photo_id.clone(), sha.clone());
                    sha
                };
                if let Some(expected_sha) = expected_sha {
                    if !self.has_linked_photo_reference_face(
                        &ref_id,
                        photo_id,
                        &expected_sha,
                        active_model_id,
                    )? {
                        students.insert(student_id);
                    }
                }
            }
        }
        Ok(students.into_iter().collect())
    }

    /// Resets `cached_photo_state` (only for already-`analysed` photos) and resets matching
    /// `local_face_jobs` (preserving `Paused` jobs) for activities where `student_id` is rostered.
    pub(crate) fn reset_analysis_for_student_activities_if_analysed(
        &mut self,
        vault: &Vault,
        student_id: &str,
        reason: &str,
    ) -> Result<AnalysisResetResult, VaultError> {
        let activity_ids = crate::vault::face_cache::store::list_activity_ids_for_student(
            vault,
            student_id,
        )?;
        if activity_ids.is_empty() {
            return Ok(AnalysisResetResult::default());
        }
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut reset_activity_ids = Vec::new();
        let mut reset_photo_count = 0usize;
        for act_id in &activity_ids {
            let photos = vault.list_classroom_photos_for_activity(act_id)?;
            let mut act_had_reset = false;
            for photo in photos {
                let updated = tx.execute(
                    "UPDATE cached_photo_state
                     SET face_state = 'pending',
                         unreadable_reason = NULL,
                         analysed_model = NULL,
                         updated_at = ?3
                     WHERE vault_id = ?1 AND photo_id = ?2 AND face_state = 'analysed'",
                    params![self.vault_id, photo.id, now],
                )?;
                if updated > 0 {
                    reset_photo_count += updated;
                    act_had_reset = true;
                }
            }
            if act_had_reset {
                tx.execute(
                    "INSERT INTO local_face_jobs (vault_id, activity_id, status, cursor_photo_id, message, updated_at)
                     VALUES (?1, ?2, 'pending', NULL, ?3, ?4)
                     ON CONFLICT(vault_id, activity_id) DO UPDATE SET
                         status = CASE WHEN local_face_jobs.status = 'paused' THEN 'paused' ELSE 'pending' END,
                         cursor_photo_id = NULL,
                         message = excluded.message,
                         updated_at = excluded.updated_at",
                    params![self.vault_id, act_id, reason, now],
                )?;
                reset_activity_ids.push(act_id.clone());
            }
        }
        tx.commit()?;
        Ok(AnalysisResetResult {
            reset_activity_ids,
            reset_photo_count,
        })
    }

    fn delete_photo_cache_rows_counted(&mut self, photo_id: &str) -> Result<(usize, usize), VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let faces_del = tx.execute(
            "DELETE FROM cached_photo_faces WHERE vault_id = ?1 AND photo_id = ?2",
            params![self.vault_id, photo_id],
        )?;
        let states_del = tx.execute(
            "DELETE FROM cached_photo_state WHERE vault_id = ?1 AND photo_id = ?2",
            params![self.vault_id, photo_id],
        )?;
        tx.commit()?;
        Ok((faces_del, states_del))
    }

    fn list_all_cached_student_ids(&self) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT student_id FROM cached_photo_face_students WHERE vault_id = ?1
             UNION
             SELECT DISTINCT student_id FROM cached_enrolment_embeddings WHERE vault_id = ?1
             ORDER BY student_id ASC",
        )?;
        let rows = stmt.query_map(params![self.vault_id], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    fn list_all_cached_photo_ids(&self) -> Result<Vec<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT photo_id FROM cached_photo_faces WHERE vault_id = ?1
             UNION
             SELECT DISTINCT photo_id FROM cached_photo_state WHERE vault_id = ?1
             ORDER BY photo_id ASC",
        )?;
        let rows = stmt.query_map(params![self.vault_id], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }
}

fn is_student_eligible_for_cached_biometrics(
    vault: &Vault,
    student_id: &str,
) -> Result<bool, VaultError> {
    let consent: Option<i64> = {
        use rusqlite::OptionalExtension;
        vault
            .conn
            .query_row(
                "SELECT face_consent FROM students WHERE id = ?1",
                params![student_id],
                |row| row.get(0),
            )
            .optional()?
    };
    if consent != Some(1) {
        return Ok(false);
    }
    let ref_count: i64 = vault.conn.query_row(
        "SELECT COUNT(*) FROM face_references WHERE student_id = ?1",
        params![student_id],
        |row| row.get(0),
    )?;
    Ok(ref_count > 0)
}

fn list_all_vault_face_reference_ids(vault: &Vault) -> Result<HashSet<String>, VaultError> {
    let mut stmt = vault.conn.prepare("SELECT id FROM face_references")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.collect::<Result<HashSet<_>, _>>()
        .map_err(VaultError::from)
}

fn list_all_vault_photo_ids(vault: &Vault) -> Result<HashSet<String>, VaultError> {
    let mut stmt = vault
        .conn
        .prepare("SELECT id FROM classroom_photos WHERE file_pruned = 0")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.collect::<Result<HashSet<_>, _>>()
        .map_err(VaultError::from)
}

fn list_all_vault_activity_ids(vault: &Vault) -> Result<HashSet<String>, VaultError> {
    let mut stmt = vault.conn.prepare("SELECT id FROM photo_activities")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.collect::<Result<HashSet<_>, _>>()
        .map_err(VaultError::from)
}

impl Vault {
    /// Clears and compacts the attached device-local `FaceCache` (`VACUUM`) without touching
    /// `vault.db`, `face_consent`, or synced **Reference Galleries**.
    pub fn clear_local_face_cache(&self) -> Result<ClearLocalFaceCacheResult, VaultError> {
        let Some(ref cache_arc) = self.face_cache else {
            return Ok(ClearLocalFaceCacheResult::default());
        };
        let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
        cache.clear_local_face_cache()
    }
}
