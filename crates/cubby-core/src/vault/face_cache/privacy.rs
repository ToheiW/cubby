use std::collections::{BTreeSet, HashSet};

use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::vault::face_cache::FaceCache;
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

impl FaceCache {
    /// Immediately purges every cached photo face embedding and cached enrolment embedding
    /// associated with `student_id` in this `vault_id`, without affecting other opted-in
    /// students' independent cached embeddings (`ADR-0019`).
    pub fn purge_student(&mut self, student_id: &str) -> Result<FaceCachePurgeResult, VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let deleted_photo_face_count = tx.execute(
            "DELETE FROM cached_photo_faces
             WHERE vault_id = ?1
               AND id IN (
                   SELECT face_id
                   FROM cached_photo_face_students
                   WHERE vault_id = ?1 AND student_id = ?2
               )",
            params![self.vault_id, student_id],
        )?;
        let deleted_enrolment_embedding_count = tx.execute(
            "DELETE FROM cached_enrolment_embeddings
             WHERE vault_id = ?1 AND student_id = ?2",
            params![self.vault_id, student_id],
        )?;
        tx.commit()?;

        let purged_student_ids =
            if deleted_photo_face_count > 0 || deleted_enrolment_embedding_count > 0 {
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
    pub fn delete_enrolment_embedding(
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

    /// Reconciles `FaceCache` immediately after [`Vault::apply_remote_ops`]:
    /// - Purges cached photo faces and enrolment embeddings for every student in
    ///   `apply_result.face_purge_student_ids`.
    /// - Removes cached enrolment embeddings for `apply_result.deleted_face_reference_ids`.
    /// - Clears cached photo faces/states for `apply_result.deleted_classroom_photo_ids`.
    /// - Runs a full [`FaceCache::reconcile_privacy_with_vault`] sweep to catch any remaining
    ///   unconsented, missing, or zero-reference students or orphaned photo entries.
    /// - Resets activity analysis for any student who newly opted into `face_consent` remotely.
    pub fn reconcile_after_sync(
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
        }

        for photo_id in &apply_result.deleted_classroom_photo_ids {
            let (faces_del, states_del) = self.delete_photo_cache_rows_counted(photo_id)?;
            deleted_photo_face_count += faces_del;
            deleted_orphaned_photo_state_count += states_del;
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
    pub fn reconcile_privacy_with_vault(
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

        // Remove any enrolment embedding whose face_reference_id no longer exists in Vault.
        let cached_ref_ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT face_reference_id FROM cached_enrolment_embeddings WHERE vault_id = ?1",
            )?;
            let rows = stmt.query_map(params![self.vault_id], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if !cached_ref_ids.is_empty() {
            let live_refs = list_all_vault_face_reference_ids(vault)?;
            for ref_id in cached_ref_ids {
                if !live_refs.contains(&ref_id) && self.delete_enrolment_embedding(&ref_id)? {
                    deleted_enrolment_embedding_count += 1;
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

        Ok(FaceCachePurgeResult {
            purged_student_ids: purged_students.into_iter().collect(),
            deleted_photo_face_count,
            deleted_enrolment_embedding_count,
            deleted_orphaned_photo_state_count,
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
    let mut stmt = vault.conn.prepare("SELECT id FROM classroom_photos")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.collect::<Result<HashSet<_>, _>>()
        .map_err(VaultError::from)
}
