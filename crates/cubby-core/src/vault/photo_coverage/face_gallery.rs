use std::path::Path;

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::face_matcher::{bbox_iou, IOU_MATCH};
use crate::vault::classroom_roster::map_student_row;
use crate::vault::photo_coverage::NormalizedFaceBox;
use crate::vault::{ClassroomMediaTarget, Student, Vault, VaultError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct FaceReference {
    pub id: String,
    pub student_id: String,
    pub photo_id: Option<String>,
    pub enrolment_relative_path: Option<String>,
    pub enrolment_sha256: Option<String>,
    pub enrolment_size_bytes: Option<i64>,
    pub face_box: NormalizedFaceBox,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AddPhotoFaceReferenceInput {
    pub student_id: String,
    pub photo_id: String,
    pub face_box: NormalizedFaceBox,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct FaceRejection {
    pub id: String,
    pub photo_id: String,
    pub student_id: String,
    pub face_box: NormalizedFaceBox,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AddFaceRejectionInput {
    pub photo_id: String,
    pub student_id: String,
    pub face_box: NormalizedFaceBox,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct FaceDismissal {
    pub id: String,
    pub photo_id: String,
    pub face_box: NormalizedFaceBox,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AddFaceDismissalInput {
    pub photo_id: String,
    pub face_box: NormalizedFaceBox,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ForgetFaceDataResult {
    pub student_id: String,
    pub deleted_reference_ids: Vec<String>,
    pub permanently_unlinked_enrolment_count: usize,
    pub demoted_tag_count: usize,
}

pub(crate) struct ForgetFaceDataTxOutput {
    pub deleted_reference_ids: Vec<String>,
    pub enrolment_paths: Vec<String>,
    pub demoted_tag_count: usize,
}

/// Atomically performs the SQLite portion of **Forget face data** for `student_id`:
/// - Collects and deletes all `face_references` for the student (returning their managed
///   `enrolment_relative_path`s for post-commit permanent unlink).
/// - Demotes all face-bound **Photo Tags** (`face chip`, `review queue`, `backfill`, or any tag
///   with a non-null face box) for the student to `was a face tag` and clears their face boxes.
/// - Never alters `activity_rosters.photo_count`, Coverage, `photo_report_selections`, or
///   `photo_report_done`.
pub(crate) fn forget_student_face_data_in_tx(
    tx: &rusqlite::Connection,
    student_id: &str,
    now: &str,
) -> Result<ForgetFaceDataTxOutput, VaultError> {
    let mut ref_stmt = tx.prepare(
        "SELECT id, enrolment_relative_path
         FROM face_references
         WHERE student_id = ?1
         ORDER BY added_at ASC, id ASC",
    )?;
    let refs: Vec<(String, Option<String>)> = ref_stmt
        .query_map(params![student_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(ref_stmt);

    let mut deleted_reference_ids = Vec::with_capacity(refs.len());
    let mut enrolment_paths = Vec::new();
    for (id, maybe_path) in refs {
        deleted_reference_ids.push(id);
        if let Some(path) = maybe_path {
            enrolment_paths.push(path);
        }
    }

    if !deleted_reference_ids.is_empty() {
        tx.execute(
            "DELETE FROM face_references WHERE student_id = ?1",
            params![student_id],
        )?;
    }

    let demoted_tag_count = tx.execute(
        "UPDATE photo_tags
         SET source = 'was a face tag',
             face_box_x = NULL,
             face_box_y = NULL,
             face_box_w = NULL,
             face_box_h = NULL,
             updated_at = ?2
         WHERE student_id = ?1
           AND (
               source IN ('face chip', 'review queue', 'backfill')
               OR face_box_x IS NOT NULL
           )",
        params![student_id, now],
    )?;

    Ok(ForgetFaceDataTxOutput {
        deleted_reference_ids,
        enrolment_paths,
        demoted_tag_count,
    })
}

fn map_face_reference_row(row: &Row<'_>) -> rusqlite::Result<FaceReference> {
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
}

fn load_face_reference_in_conn(
    conn: &rusqlite::Connection,
    reference_id: &str,
) -> Result<FaceReference, VaultError> {
    conn.query_row(
        "SELECT id, student_id, photo_id,
                enrolment_relative_path, enrolment_sha256, enrolment_size_bytes,
                box_x, box_y, box_w, box_h, added_at
         FROM face_references
         WHERE id = ?1",
        params![reference_id],
        map_face_reference_row,
    )
    .optional()?
    .ok_or_else(|| VaultError::NotFound(format!("Face reference not found: {reference_id}")))
}

fn map_face_rejection_row(row: &Row<'_>) -> rusqlite::Result<FaceRejection> {
    Ok(FaceRejection {
        id: row.get(0)?,
        photo_id: row.get(1)?,
        student_id: row.get(2)?,
        face_box: NormalizedFaceBox {
            x: row.get(3)?,
            y: row.get(4)?,
            w: row.get(5)?,
            h: row.get(6)?,
        },
        created_at: row.get(7)?,
    })
}

fn map_face_dismissal_row(row: &Row<'_>) -> rusqlite::Result<FaceDismissal> {
    Ok(FaceDismissal {
        id: row.get(0)?,
        photo_id: row.get(1)?,
        face_box: NormalizedFaceBox {
            x: row.get(2)?,
            y: row.get(3)?,
            w: row.get(4)?,
            h: row.get(5)?,
        },
        created_at: row.get(6)?,
    })
}

fn ensure_student_face_consent(student: &Student) -> Result<(), VaultError> {
    if !student.face_consent {
        return Err(VaultError::Validation(format!(
            "Cannot store face reference for student '{}' without face_consent enabled.",
            student.short_name
        )));
    }
    Ok(())
}

impl Vault {
    /// Adds a photo-backed **Reference Gallery** entry pointing to an accepted face box in a
    /// **Classroom Photo**. Requires `student.face_consent == true`.
    pub fn add_photo_face_reference(
        &mut self,
        input: AddPhotoFaceReferenceInput,
    ) -> Result<FaceReference, VaultError> {
        let student = self.get_student(&input.student_id)?;
        ensure_student_face_consent(&student)?;
        let _ = self.get_classroom_photo(&input.photo_id)?;
        input.face_box.validate()?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO face_references (
                id, student_id, photo_id,
                enrolment_relative_path, enrolment_sha256, enrolment_size_bytes,
                box_x, box_y, box_w, box_h, added_at
             ) VALUES (?1, ?2, ?3, NULL, NULL, NULL, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                input.student_id,
                input.photo_id,
                input.face_box.x,
                input.face_box.y,
                input.face_box.w,
                input.face_box.h,
                now
            ],
        )?;

        load_face_reference_in_conn(&self.conn, &id)
    }

    /// Copies and SHA-256-verifies a managed enrolment face image into
    /// `classroom_photos/enrolments/<face_ref_id>/<file>` and inserts a synced `face_references`
    /// row. Requires `student.face_consent == true`.
    pub fn add_enrolment_face_reference_from_file(
        &mut self,
        student_id: &str,
        source_path: &Path,
        face_box: NormalizedFaceBox,
    ) -> Result<FaceReference, VaultError> {
        let student = self.get_student(student_id)?;
        ensure_student_face_consent(&student)?;
        face_box.validate()?;

        let ref_id = Uuid::new_v4().to_string();
        let (_media, reference) = self.copy_and_verify_classroom_media_with_rollback(
            source_path,
            ClassroomMediaTarget::Enrolment {
                face_ref_id: ref_id.clone(),
            },
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "INSERT INTO face_references (
                        id, student_id, photo_id,
                        enrolment_relative_path, enrolment_sha256, enrolment_size_bytes,
                        box_x, box_y, box_w, box_h, added_at
                     ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        ref_id,
                        student_id,
                        media.relative_path,
                        media.sha256,
                        media.size_bytes,
                        face_box.x,
                        face_box.y,
                        face_box.w,
                        face_box.h,
                        now
                    ],
                )?;
                load_face_reference_in_conn(&vault.conn, &ref_id)
            })?;

        Ok(reference)
    }

    /// Writes and SHA-256-verifies managed enrolment face image bytes into
    /// `classroom_photos/enrolments/<face_ref_id>/<file>` and inserts a synced `face_references`
    /// row. Requires `student.face_consent == true`.
    pub fn add_enrolment_face_reference_from_bytes(
        &mut self,
        student_id: &str,
        filename: &str,
        bytes: &[u8],
        face_box: NormalizedFaceBox,
    ) -> Result<FaceReference, VaultError> {
        let student = self.get_student(student_id)?;
        ensure_student_face_consent(&student)?;
        face_box.validate()?;

        let ref_id = Uuid::new_v4().to_string();
        let target = ClassroomMediaTarget::Enrolment {
            face_ref_id: ref_id.clone(),
        };
        let (_media, reference) = self.write_and_verify_classroom_media_bytes_with_rollback(
            filename,
            bytes,
            target,
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "INSERT INTO face_references (
                        id, student_id, photo_id,
                        enrolment_relative_path, enrolment_sha256, enrolment_size_bytes,
                        box_x, box_y, box_w, box_h, added_at
                     ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        ref_id,
                        student_id,
                        media.relative_path,
                        media.sha256,
                        media.size_bytes,
                        face_box.x,
                        face_box.y,
                        face_box.w,
                        face_box.h,
                        now
                    ],
                )?;
                load_face_reference_in_conn(&vault.conn, &ref_id)
            },
        )?;

        Ok(reference)
    }

    pub fn get_face_reference(&self, reference_id: &str) -> Result<FaceReference, VaultError> {
        load_face_reference_in_conn(&self.conn, reference_id)
    }

    pub fn list_face_references_for_student(
        &self,
        student_id: &str,
    ) -> Result<Vec<FaceReference>, VaultError> {
        let _ = self.get_student(student_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, student_id, photo_id,
                    enrolment_relative_path, enrolment_sha256, enrolment_size_bytes,
                    box_x, box_y, box_w, box_h, added_at
             FROM face_references
             WHERE student_id = ?1
             ORDER BY added_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![student_id], map_face_reference_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn list_face_references_for_class(
        &self,
        class_id: &str,
    ) -> Result<Vec<FaceReference>, VaultError> {
        let _ = self.get_class(class_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT fr.id, fr.student_id, fr.photo_id,
                    fr.enrolment_relative_path, fr.enrolment_sha256, fr.enrolment_size_bytes,
                    fr.box_x, fr.box_y, fr.box_w, fr.box_h, fr.added_at
             FROM face_references fr
             INNER JOIN students s ON s.id = fr.student_id
             WHERE s.class_id = ?1
             ORDER BY fr.student_id ASC, fr.added_at ASC, fr.id ASC",
        )?;
        let rows = stmt.query_map(params![class_id], map_face_reference_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    /// Returns all **Reference Gallery** pointers for opted-in (`face_consent = 1`) **Students**
    /// on a **Photo Activity**'s roster.
    pub fn list_face_references_for_activity_roster(
        &self,
        activity_id: &str,
    ) -> Result<Vec<FaceReference>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT fr.id, fr.student_id, fr.photo_id,
                    fr.enrolment_relative_path, fr.enrolment_sha256, fr.enrolment_size_bytes,
                    fr.box_x, fr.box_y, fr.box_w, fr.box_h, fr.added_at
             FROM face_references fr
             INNER JOIN activity_rosters ar ON ar.student_id = fr.student_id
             INNER JOIN students s ON s.id = fr.student_id
             WHERE ar.activity_id = ?1 AND s.face_consent = 1
             ORDER BY fr.student_id ASC, fr.added_at ASC, fr.id ASC",
        )?;
        let rows = stmt.query_map(params![activity_id], map_face_reference_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    /// Returns all opted-in (`face_consent = 1`) **Students** currently on a **Photo Activity**'s
    /// **Activity Roster**.
    pub fn list_consented_students_for_activity(
        &self,
        activity_id: &str,
    ) -> Result<Vec<Student>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.class_id, s.full_name, s.short_name, s.aliases_json, s.pronouns,
                    s.avatar_color, s.avatar_relative_path, s.avatar_sha256,
                    s.active, s.face_consent, s.created_at, s.updated_at
             FROM students s
             INNER JOIN activity_rosters ar ON ar.student_id = s.id
             WHERE ar.activity_id = ?1 AND s.face_consent = 1
             ORDER BY s.short_name COLLATE NOCASE ASC, s.full_name COLLATE NOCASE ASC, s.id ASC",
        )?;
        let rows = stmt.query_map(params![activity_id], map_student_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    /// Deletes a single **Reference Gallery** entry. If enrolment-backed, permanently unlinks its
    /// managed file under `classroom_photos/enrolments/` without ever touching [`TrashAdapter`].
    pub fn delete_face_reference(&mut self, reference_id: &str) -> Result<(), VaultError> {
        let existing = self.get_face_reference(reference_id)?;
        self.conn.execute(
            "DELETE FROM face_references WHERE id = ?1",
            params![reference_id],
        )?;
        if let Some(enrol_path) = existing.enrolment_relative_path {
            let _ = self.delete_managed_classroom_media(&enrol_path)?;
        }
        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let _ = cache.delete_enrolment_embedding(reference_id)?;
            let _ = cache.delete_photo_reference_link(reference_id)?;
            let remaining: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM face_references WHERE student_id = ?1",
                params![existing.student_id],
                |row| row.get(0),
            )?;
            if remaining == 0 {
                let _ = cache.purge_student(&existing.student_id)?;
            }
        }
        Ok(())
    }

    /// Records a box-keyed rejection (`photo_id`, `student_id`, `face_box`), deduplicating if an
    /// existing rejection for the same `(photo_id, student_id)` already overlaps with
    /// `IoU >= IOU_MATCH` (`0.5`).
    pub fn add_face_rejection(
        &mut self,
        input: AddFaceRejectionInput,
    ) -> Result<FaceRejection, VaultError> {
        let _ = self.get_classroom_photo(&input.photo_id)?;
        let _ = self.get_student(&input.student_id)?;
        input.face_box.validate()?;

        let candidate_box = input.face_box.to_face_box();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut stmt = tx.prepare(
                "SELECT id, photo_id, student_id, box_x, box_y, box_w, box_h, created_at
                 FROM face_rejections
                 WHERE photo_id = ?1 AND student_id = ?2
                 ORDER BY created_at ASC, id ASC",
            )?;
            let existing: Vec<FaceRejection> = stmt
                .query_map(params![input.photo_id, input.student_id], map_face_rejection_row)?
                .collect::<Result<Vec<_>, _>>()?;
            for row in existing {
                if bbox_iou(row.face_box.to_face_box(), candidate_box) >= IOU_MATCH {
                    return Ok(row);
                }
            }
        }

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO face_rejections (id, photo_id, student_id, box_x, box_y, box_w, box_h, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                input.photo_id,
                input.student_id,
                input.face_box.x,
                input.face_box.y,
                input.face_box.w,
                input.face_box.h,
                now
            ],
        )?;
        tx.commit()?;

        Ok(FaceRejection {
            id,
            photo_id: input.photo_id,
            student_id: input.student_id,
            face_box: input.face_box,
            created_at: now,
        })
    }

    pub fn list_face_rejections_for_photo(
        &self,
        photo_id: &str,
    ) -> Result<Vec<FaceRejection>, VaultError> {
        let _ = self.get_classroom_photo(photo_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, photo_id, student_id, box_x, box_y, box_w, box_h, created_at
             FROM face_rejections
             WHERE photo_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![photo_id], map_face_rejection_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn list_face_rejections_for_activity(
        &self,
        activity_id: &str,
    ) -> Result<Vec<FaceRejection>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT fr.id, fr.photo_id, fr.student_id,
                    fr.box_x, fr.box_y, fr.box_w, fr.box_h, fr.created_at
             FROM face_rejections fr
             INNER JOIN classroom_photos cp ON cp.id = fr.photo_id
             WHERE cp.activity_id = ?1
             ORDER BY fr.photo_id ASC, fr.created_at ASC, fr.id ASC",
        )?;
        let rows = stmt.query_map(params![activity_id], map_face_rejection_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn delete_face_rejection(&mut self, rejection_id: &str) -> Result<bool, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM face_rejections WHERE id = ?1",
            params![rejection_id],
        )?;
        Ok(deleted > 0)
    }

    /// Records a box-keyed dismissal (`photo_id`, `face_box`), deduplicating if an existing
    /// dismissal on the same `photo_id` already overlaps with `IoU >= IOU_MATCH` (`0.5`).
    pub fn add_face_dismissal(
        &mut self,
        input: AddFaceDismissalInput,
    ) -> Result<FaceDismissal, VaultError> {
        let _ = self.get_classroom_photo(&input.photo_id)?;
        input.face_box.validate()?;

        let candidate_box = input.face_box.to_face_box();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut stmt = tx.prepare(
                "SELECT id, photo_id, box_x, box_y, box_w, box_h, created_at
                 FROM face_dismissals
                 WHERE photo_id = ?1
                 ORDER BY created_at ASC, id ASC",
            )?;
            let existing: Vec<FaceDismissal> = stmt
                .query_map(params![input.photo_id], map_face_dismissal_row)?
                .collect::<Result<Vec<_>, _>>()?;
            for row in existing {
                if bbox_iou(row.face_box.to_face_box(), candidate_box) >= IOU_MATCH {
                    return Ok(row);
                }
            }
        }

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO face_dismissals (id, photo_id, box_x, box_y, box_w, box_h, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                input.photo_id,
                input.face_box.x,
                input.face_box.y,
                input.face_box.w,
                input.face_box.h,
                now
            ],
        )?;
        tx.commit()?;

        Ok(FaceDismissal {
            id,
            photo_id: input.photo_id,
            face_box: input.face_box,
            created_at: now,
        })
    }

    pub fn list_face_dismissals_for_photo(
        &self,
        photo_id: &str,
    ) -> Result<Vec<FaceDismissal>, VaultError> {
        let _ = self.get_classroom_photo(photo_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, photo_id, box_x, box_y, box_w, box_h, created_at
             FROM face_dismissals
             WHERE photo_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![photo_id], map_face_dismissal_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn list_face_dismissals_for_activity(
        &self,
        activity_id: &str,
    ) -> Result<Vec<FaceDismissal>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT fd.id, fd.photo_id, fd.box_x, fd.box_y, fd.box_w, fd.box_h, fd.created_at
             FROM face_dismissals fd
             INNER JOIN classroom_photos cp ON cp.id = fd.photo_id
             WHERE cp.activity_id = ?1
             ORDER BY fd.photo_id ASC, fd.created_at ASC, fd.id ASC",
        )?;
        let rows = stmt.query_map(params![activity_id], map_face_dismissal_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn delete_face_dismissal(&mut self, dismissal_id: &str) -> Result<bool, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM face_dismissals WHERE id = ?1",
            params![dismissal_id],
        )?;
        Ok(deleted > 0)
    }

    /// **Forget face data** for a **Student** (`ADR-0019`):
    /// - Deletes all `face_references` for the student.
    /// - Permanently unlinks all managed enrolment files (`classroom_photos/enrolments/...`)
    ///   without ever touching [`TrashAdapter`].
    /// - Demotes all face-bound **Photo Tags** for the student to `was a face tag` (clearing face
    ///   boxes) while keeping manual tags, manual `photo_count`, **Coverage**, and **Photo Report
    ///   Selections** / **Done** untouched.
    pub fn forget_student_face_data(
        &mut self,
        student_id: &str,
    ) -> Result<ForgetFaceDataResult, VaultError> {
        let _ = self.get_student(student_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let tx_out = forget_student_face_data_in_tx(&tx, student_id, &now)?;
        tx.commit()?;

        let permanently_unlinked_enrolment_count = if tx_out.enrolment_paths.is_empty() {
            0
        } else {
            self.delete_managed_classroom_media_batch(&tx_out.enrolment_paths)?
                .permanently_unlinked_count
        };

        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let _ = cache.purge_student(student_id)?;
        }

        Ok(ForgetFaceDataResult {
            student_id: student_id.to_string(),
            deleted_reference_ids: tx_out.deleted_reference_ids,
            permanently_unlinked_enrolment_count,
            demoted_tag_count: tx_out.demoted_tag_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        compute_bytes_sha256, ActivityCategory, CreateClassInput, CreatePhotoActivityInput,
        CreateSemesterInput, CreateStudentInput, ImportClassroomPhotoBytesInput, PhotoReportStatus,
        PhotoTagSource, SelectPhotoForReportInput, UpsertPhotoTagInput,
    };

    #[test]
    fn reference_gallery_rejections_dismissals_and_forget_face_data_never_touch_trash_or_coverage() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let src_dir = dir.path().join("Sources");
        fs::create_dir_all(&src_dir).expect("mkdir sources");

        let trash = Arc::new(FakeTrashAdapter::default());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        let class = vault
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
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                ..Default::default()
            })
            .expect("mia");
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Park".to_string(),
                short_name: "Leo".to_string(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("leo");

        let eng = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Reading".to_string(),
                activity_date: "2026-10-01".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("eng");
        let ib = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Science".to_string(),
                activity_date: "2026-10-02".to_string(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("ib");

        let e1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "e1.jpg".to_string(),
                bytes: b"eng-1".to_vec(),
                activity_id: Some(eng.id.clone()),
                captured_at: None,
            })
            .expect("e1");
        let e2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "e2.jpg".to_string(),
                bytes: b"eng-2".to_vec(),
                activity_id: Some(eng.id.clone()),
                captured_at: None,
            })
            .expect("e2");
        let i1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "i1.jpg".to_string(),
                bytes: b"ib-1".to_vec(),
                activity_id: Some(ib.id.clone()),
                captured_at: None,
            })
            .expect("i1");
        let i2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "i2.jpg".to_string(),
                bytes: b"ib-2".to_vec(),
                activity_id: Some(ib.id.clone()),
                captured_at: None,
            })
            .expect("i2");

        // Mia starts with face_consent = false -> adding face references MUST be refused.
        assert!(matches!(
            vault.add_photo_face_reference(AddPhotoFaceReferenceInput {
                student_id: mia.id.clone(),
                photo_id: e1.id.clone(),
                face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.add_enrolment_face_reference_from_bytes(
                &mia.id,
                "mia_enrol.jpg",
                b"enrol-mia",
                NormalizedFaceBox::new(0.1, 0.1, 0.5, 0.5),
            ),
            Err(VaultError::Validation(_))
        ));

        // Only Leo is consented on the activity roster initially.
        let consented = vault
            .list_consented_students_for_activity(&eng.id)
            .expect("consented");
        assert_eq!(consented.len(), 1);
        assert_eq!(consented[0].id, leo.id);

        // Opt Mia in -> can now add photo-backed AND managed enrolment references.
        vault
            .set_student_face_consent(&mia.id, true)
            .expect("enable mia consent");
        let photo_ref = vault
            .add_photo_face_reference(AddPhotoFaceReferenceInput {
                student_id: mia.id.clone(),
                photo_id: e1.id.clone(),
                face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
            })
            .expect("add photo ref");
        assert_eq!(photo_ref.photo_id.as_deref(), Some(e1.id.as_str()));
        assert!(photo_ref.enrolment_relative_path.is_none());

        let enrol_src = src_dir.join("mia_crop_1.jpg");
        fs::write(&enrol_src, b"mia-enrol-bytes-1").expect("write enrol");
        let enrol_ref_1 = vault
            .add_enrolment_face_reference_from_file(
                &mia.id,
                &enrol_src,
                NormalizedFaceBox::new(0.15, 0.15, 0.6, 0.6),
            )
            .expect("add enrol ref 1");
        let enrol_path_1 = enrol_ref_1
            .enrolment_relative_path
            .clone()
            .expect("enrol path 1");
        assert_eq!(
            enrol_path_1,
            format!("classroom_photos/enrolments/{}/mia_crop_1.jpg", enrol_ref_1.id)
        );
        assert_eq!(
            enrol_ref_1.enrolment_sha256.as_deref(),
            Some(compute_bytes_sha256(b"mia-enrol-bytes-1").as_str())
        );
        assert!(vault_root.join(&enrol_path_1).is_file());

        let enrol_ref_2 = vault
            .add_enrolment_face_reference_from_bytes(
                &mia.id,
                "mia_crop_2.jpg",
                b"mia-enrol-bytes-2",
                NormalizedFaceBox::new(0.2, 0.2, 0.5, 0.5),
            )
            .expect("add enrol ref 2");
        let enrol_path_2 = enrol_ref_2
            .enrolment_relative_path
            .clone()
            .expect("enrol path 2");
        assert!(vault_root.join(&enrol_path_2).is_file());

        // Deleting a single enrolment reference permanently unlinks it and NEVER touches Trash!
        vault
            .delete_face_reference(&enrol_ref_1.id)
            .expect("delete enrol ref 1");
        assert!(!vault_root.join(&enrol_path_1).exists());
        assert!(
            trash.trashed_paths().is_empty(),
            "enrolment face deletion must NEVER touch TrashAdapter"
        );

        // Box-keyed rejections & dismissals (with IoU >= 0.5 deduplication).
        let rej1 = vault
            .add_face_rejection(AddFaceRejectionInput {
                photo_id: e1.id.clone(),
                student_id: leo.id.clone(),
                face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
            })
            .expect("rej1");
        let rej1_dup = vault
            .add_face_rejection(AddFaceRejectionInput {
                photo_id: e1.id.clone(),
                student_id: leo.id.clone(),
                face_box: NormalizedFaceBox::new(0.11, 0.11, 0.2, 0.2),
            })
            .expect("rej1 dup");
        assert_eq!(rej1.id, rej1_dup.id, "overlapping rejection must deduplicate");
        assert_eq!(
            vault
                .list_face_rejections_for_activity(&eng.id)
                .expect("act rej")
                .len(),
            1
        );

        let dis1 = vault
            .add_face_dismissal(AddFaceDismissalInput {
                photo_id: e1.id.clone(),
                face_box: NormalizedFaceBox::new(0.7, 0.1, 0.2, 0.2),
            })
            .expect("dis1");
        let dis1_dup = vault
            .add_face_dismissal(AddFaceDismissalInput {
                photo_id: e1.id.clone(),
                face_box: NormalizedFaceBox::new(0.71, 0.1, 0.2, 0.2),
            })
            .expect("dis1 dup");
        assert_eq!(dis1.id, dis1_dup.id, "overlapping dismissal must deduplicate");
        assert_eq!(
            vault
                .list_face_dismissals_for_activity(&eng.id)
                .expect("act dis")
                .len(),
            1
        );

        // Tag Mia with face-bound tags (face chip, review queue, backfill) + 1 manual tag,
        // set manual photo_count = 3, and build a Done semester photo report!
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: e1.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::FaceChip,
                face_box: Some(NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2)),
            })
            .expect("mia face chip");
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: e2.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::Manual,
                face_box: None,
            })
            .expect("mia manual");
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: i1.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::Backfill,
                face_box: Some(NormalizedFaceBox::new(0.3, 0.2, 0.2, 0.2)),
            })
            .expect("mia backfill");
        vault
            .set_photo_count(&eng.id, &mia.id, 3)
            .expect("mia eng count 3");
        for pid in [&e1.id, &e2.id, &i1.id, &i2.id] {
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: pid.clone(),
                    confirm_fourth_photo: false,
                })
                .expect("select report");
        }
        vault
            .set_photo_report_done(&mia.id, &sem.id, true)
            .expect("mia done");

        // Run Forget face data for Mia:
        let forgot = vault
            .forget_student_face_data(&mia.id)
            .expect("forget mia");
        assert_eq!(forgot.deleted_reference_ids.len(), 2); // photo_ref + enrol_ref_2
        assert_eq!(forgot.permanently_unlinked_enrolment_count, 1);
        assert_eq!(forgot.demoted_tag_count, 2); // e1 (face chip) + i1 (backfill); e2 (manual) untouched
        assert!(!vault_root.join(&enrol_path_2).exists());
        assert!(
            trash.trashed_paths().is_empty(),
            "Forget face data must NEVER touch TrashAdapter"
        );
        assert!(vault
            .list_face_references_for_student(&mia.id)
            .expect("refs")
            .is_empty());

        // Face-bound tags demoted to `was a face tag` with cleared boxes; manual tag stays `manual`.
        let e1_tag = vault
            .list_photo_tags_for_photo(&e1.id)
            .unwrap()
            .into_iter()
            .find(|t| t.student_id == mia.id)
            .unwrap();
        assert_eq!(e1_tag.source, PhotoTagSource::WasAFaceTag);
        assert!(e1_tag.face_box.is_none());
        let e2_tag = vault
            .list_photo_tags_for_photo(&e2.id)
            .unwrap()
            .into_iter()
            .find(|t| t.student_id == mia.id)
            .unwrap();
        assert_eq!(e2_tag.source, PhotoTagSource::Manual);
        let i1_tag = vault
            .list_photo_tags_for_photo(&i1.id)
            .unwrap()
            .into_iter()
            .find(|t| t.student_id == mia.id)
            .unwrap();
        assert_eq!(i1_tag.source, PhotoTagSource::WasAFaceTag);
        assert!(i1_tag.face_box.is_none());

        // Manual photo_count, Coverage, and Photo Report Selections / Done MUST remain untouched!
        let eng_roster = vault.list_activity_roster(&eng.id).unwrap();
        assert_eq!(
            eng_roster
                .iter()
                .find(|r| r.student_id == mia.id)
                .unwrap()
                .photo_count,
            3
        );
        let mia_rep = vault
            .get_student_semester_photo_report(&mia.id, &sem.id)
            .expect("mia report untouched");
        assert!(mia_rep.is_ready);
        assert!(mia_rep.is_done);
        assert_eq!(mia_rep.status, PhotoReportStatus::Done);

        // Disabling face_consent on Leo ALSO runs Forget face data automatically!
        let leo_enrol = vault
            .add_enrolment_face_reference_from_bytes(
                &leo.id,
                "leo_crop.jpg",
                b"leo-enrol",
                NormalizedFaceBox::new(0.1, 0.1, 0.5, 0.5),
            )
            .expect("leo enrol");
        let leo_enrol_path = leo_enrol.enrolment_relative_path.clone().unwrap();
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: e1.id.clone(),
                student_id: leo.id.clone(),
                source: PhotoTagSource::ReviewQueue,
                face_box: Some(NormalizedFaceBox::new(0.4, 0.1, 0.2, 0.2)),
            })
            .expect("leo review queue tag");
        let leo_updated = vault
            .set_student_face_consent(&leo.id, false)
            .expect("revoke leo consent");
        assert!(!leo_updated.face_consent);
        assert!(vault
            .list_face_references_for_student(&leo.id)
            .unwrap()
            .is_empty());
        assert!(!vault_root.join(&leo_enrol_path).exists());
        assert!(
            trash.trashed_paths().is_empty(),
            "revoking face_consent must permanently unlink enrolments without Trash"
        );
        let leo_tag = vault
            .list_photo_tags_for_photo(&e1.id)
            .unwrap()
            .into_iter()
            .find(|t| t.student_id == leo.id)
            .unwrap();
        assert_eq!(leo_tag.source, PhotoTagSource::WasAFaceTag);
        assert!(leo_tag.face_box.is_none());
    }
}
