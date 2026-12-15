use std::collections::{HashMap, HashSet};

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::photo_coverage::activities::load_photo_activity_in_conn;
use crate::vault::photo_coverage::photos::load_classroom_photo_in_conn;
use crate::vault::photo_coverage::{ActivityCategory, NormalizedFaceBox};
use crate::vault::{Vault, VaultError};

pub const REPORT_REQUIRED_ACTIVITY_COUNT: usize = 2;
pub const REPORT_MIN_PHOTOS_PER_ACTIVITY: usize = 2;
pub const REPORT_MAX_PHOTOS_PER_ACTIVITY: usize = 3;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum PhotoTagSource {
    #[default]
    #[serde(rename = "manual")]
    Manual,
    #[serde(rename = "face chip")]
    FaceChip,
    #[serde(rename = "review queue")]
    ReviewQueue,
    #[serde(rename = "backfill")]
    Backfill,
    #[serde(rename = "was a face tag")]
    WasAFaceTag,
}

impl PhotoTagSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::FaceChip => "face chip",
            Self::ReviewQueue => "review queue",
            Self::Backfill => "backfill",
            Self::WasAFaceTag => "was a face tag",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, VaultError> {
        match value {
            "manual" => Ok(Self::Manual),
            "face chip" => Ok(Self::FaceChip),
            "review queue" => Ok(Self::ReviewQueue),
            "backfill" => Ok(Self::Backfill),
            "was a face tag" => Ok(Self::WasAFaceTag),
            other => Err(VaultError::Validation(format!(
                "Invalid photo tag source: '{other}'."
            ))),
        }
    }

    pub fn is_face_bound(&self) -> bool {
        matches!(self, Self::FaceChip | Self::ReviewQueue | Self::Backfill)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoTag {
    pub photo_id: String,
    pub student_id: String,
    pub source: PhotoTagSource,
    pub face_box: Option<NormalizedFaceBox>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpsertPhotoTagInput {
    pub photo_id: String,
    pub student_id: String,
    #[serde(default)]
    pub source: PhotoTagSource,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub face_box: Option<NormalizedFaceBox>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PhotoReportStatus {
    NotReady,
    Ready,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoReportActivityGroup {
    pub activity_id: String,
    pub activity_name: String,
    pub activity_date: String,
    pub category: ActivityCategory,
    pub photo_ids: Vec<String>,
    pub meets_photo_count: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentSemesterPhotoReport {
    pub student_id: String,
    pub semester_id: String,
    pub activities: Vec<PhotoReportActivityGroup>,
    pub is_ready: bool,
    pub is_done: bool,
    pub signed_off_at: Option<String>,
    pub status: PhotoReportStatus,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SelectPhotoForReportInput {
    pub student_id: String,
    pub photo_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub confirm_fourth_photo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "outcome", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SelectPhotoForReportOutcome {
    #[serde(rename_all = "camelCase")]
    Selected {
        report: StudentSemesterPhotoReport,
        cleared_done: bool,
    },
    #[serde(rename_all = "camelCase")]
    AlreadySelected {
        report: StudentSemesterPhotoReport,
    },
    #[serde(rename_all = "camelCase")]
    NeedsFourthPhotoConfirmation {
        activity_id: String,
        current_count: usize,
        report: StudentSemesterPhotoReport,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DeselectPhotoForReportResult {
    pub removed: bool,
    pub cleared_done: bool,
    pub report: Option<StudentSemesterPhotoReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoReportNotice {
    pub id: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoReportSelection {
    pub student_id: String,
    pub photo_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SemesterPhotoReportCategoryCounts {
    pub english: usize,
    pub ib: usize,
    pub art: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SemesterPhotoReportStudentEntry {
    pub student: crate::vault::Student,
    pub report: StudentSemesterPhotoReport,
    pub tagged_counts: SemesterPhotoReportCategoryCounts,
    pub selected_counts: SemesterPhotoReportCategoryCounts,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UsedReportActivitySummary {
    pub activity_id: String,
    pub activity_name: String,
    pub activity_date: String,
    pub category: ActivityCategory,
    pub student_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SemesterPhotoReportsOverviewInput {
    pub class_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub preferred_semester_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub as_of_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SemesterPhotoReportsOverview {
    pub semesters: Vec<crate::vault::Semester>,
    pub active_semester: Option<crate::vault::Semester>,
    pub total_students: usize,
    pub ready_count: usize,
    pub done_count: usize,
    pub ready_not_done_count: usize,
    pub not_ready_count: usize,
    pub with_one_photo_count: usize,
    pub students: Vec<SemesterPhotoReportStudentEntry>,
    pub used_activities: Vec<UsedReportActivitySummary>,
    pub notices: Vec<PhotoReportNotice>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentReportPickerPhoto {
    pub photo: crate::vault::ClassroomPhoto,
    pub is_tagged: bool,
    pub is_selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentReportPickerActivity {
    pub activity: crate::vault::PhotoActivity,
    pub tagged_photo_count: usize,
    pub selected_photo_count: usize,
    pub photos: Vec<StudentReportPickerPhoto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentPhotoReportPickerDetail {
    pub student: crate::vault::Student,
    pub semester: crate::vault::Semester,
    pub report: StudentSemesterPhotoReport,
    pub activities: Vec<StudentReportPickerActivity>,
}

fn map_photo_tag_row(row: &Row<'_>) -> rusqlite::Result<PhotoTag> {
    let source_raw: String = row.get(2)?;
    let source = PhotoTagSource::from_db(&source_raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(err))
    })?;
    let bx: Option<f64> = row.get(3)?;
    let by: Option<f64> = row.get(4)?;
    let bw: Option<f64> = row.get(5)?;
    let bh: Option<f64> = row.get(6)?;
    let face_box = match (bx, by, bw, bh) {
        (Some(x), Some(y), Some(w), Some(h)) => Some(NormalizedFaceBox { x, y, w, h }),
        _ => None,
    };
    Ok(PhotoTag {
        photo_id: row.get(0)?,
        student_id: row.get(1)?,
        source,
        face_box,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn load_photo_tag_in_conn(
    conn: &rusqlite::Connection,
    photo_id: &str,
    student_id: &str,
) -> Result<Option<PhotoTag>, VaultError> {
    conn.query_row(
        "SELECT photo_id, student_id, source,
                face_box_x, face_box_y, face_box_w, face_box_h,
                created_at, updated_at
         FROM photo_tags
         WHERE photo_id = ?1 AND student_id = ?2",
        params![photo_id, student_id],
        map_photo_tag_row,
    )
    .optional()
    .map_err(VaultError::from)
}

impl Vault {
    /// Adds or updates a **Photo Tag** for a **Student** on a **Classroom Photo**.
    ///
    /// - Refuses tagging **Unassigned** photos (`activity_id IS NULL`).
    /// - Requires the student to be on the photo's **Activity Roster**.
    /// - Never auto-bumps `activity_rosters.photo_count`.
    pub fn upsert_photo_tag(&mut self, input: UpsertPhotoTagInput) -> Result<PhotoTag, VaultError> {
        let photo = self.get_classroom_photo(&input.photo_id)?;
        let Some(activity_id) = photo.activity_id else {
            return Err(VaultError::Validation(
                "Cannot tag an unassigned classroom photo. Assign it to a photo activity first."
                    .to_string(),
            ));
        };
        let _ = self.get_student(&input.student_id)?;

        if let Some(ref face_box) = input.face_box {
            face_box.validate()?;
            if input.source == PhotoTagSource::WasAFaceTag {
                return Err(VaultError::Validation(
                    "A 'was a face tag' photo tag cannot carry a face box.".to_string(),
                ));
            }
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let on_roster: i64 = tx.query_row(
            "SELECT COUNT(*) FROM activity_rosters WHERE activity_id = ?1 AND student_id = ?2",
            params![activity_id, input.student_id],
            |row| row.get(0),
        )?;
        if on_roster == 0 {
            return Err(VaultError::Validation(format!(
                "Student '{}' is not on the roster for photo activity '{activity_id}'.",
                input.student_id
            )));
        }

        let now = Utc::now().to_rfc3339();
        let (bx, by, bw, bh) = match input.face_box {
            Some(b) => (Some(b.x), Some(b.y), Some(b.w), Some(b.h)),
            None => (None, None, None, None),
        };
        tx.execute(
            "INSERT INTO photo_tags (
                photo_id, student_id, source,
                face_box_x, face_box_y, face_box_w, face_box_h,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(photo_id, student_id) DO UPDATE SET
                source = excluded.source,
                face_box_x = excluded.face_box_x,
                face_box_y = excluded.face_box_y,
                face_box_w = excluded.face_box_w,
                face_box_h = excluded.face_box_h,
                updated_at = excluded.updated_at",
            params![
                input.photo_id,
                input.student_id,
                input.source.as_str(),
                bx,
                by,
                bw,
                bh,
                now,
                now
            ],
        )?;
        tx.commit()?;

        load_photo_tag_in_conn(&self.conn, &input.photo_id, &input.student_id)?.ok_or_else(|| {
            VaultError::NotFound(format!(
                "Photo tag missing after upsert for ({}, {}).",
                input.photo_id, input.student_id
            ))
        })
    }

    pub fn remove_photo_tag(
        &mut self,
        photo_id: &str,
        student_id: &str,
    ) -> Result<bool, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM photo_tags WHERE photo_id = ?1 AND student_id = ?2",
            params![photo_id, student_id],
        )?;
        Ok(deleted > 0)
    }

    /// Demotes a face-bound **Photo Tag** (or any tag carrying a face box) to `was a face tag`
    /// and clears its normalized face box. Manual tags without a face box are returned unchanged.
    pub fn demote_photo_tag_to_was_face_tag(
        &mut self,
        photo_id: &str,
        student_id: &str,
    ) -> Result<Option<PhotoTag>, VaultError> {
        let Some(existing) = load_photo_tag_in_conn(&self.conn, photo_id, student_id)? else {
            return Ok(None);
        };
        if !existing.source.is_face_bound() && existing.face_box.is_none() {
            return Ok(Some(existing));
        }

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE photo_tags
             SET source = 'was a face tag',
                 face_box_x = NULL,
                 face_box_y = NULL,
                 face_box_w = NULL,
                 face_box_h = NULL,
                 updated_at = ?3
             WHERE photo_id = ?1 AND student_id = ?2",
            params![photo_id, student_id, now],
        )?;
        load_photo_tag_in_conn(&self.conn, photo_id, student_id)
    }

    /// Atomically applies all IoU face re-attachments and demotions computed during photo
    /// re-analysis inside a single `BEGIN IMMEDIATE` transaction without re-validating
    /// `activity_rosters` membership (so preserved tags for students removed from a roster
    /// re-attach cleanly instead of aborting re-analysis).
    pub(crate) fn apply_face_tag_reattachments(
        &mut self,
        photo_id: &str,
        reattached: &[(String, NormalizedFaceBox)],
        demoted: &[String],
    ) -> Result<(), VaultError> {
        if reattached.is_empty() && demoted.is_empty() {
            return Ok(());
        }
        for (_, face_box) in reattached {
            face_box.validate()?;
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        for (student_id, face_box) in reattached {
            tx.execute(
                "UPDATE photo_tags
                 SET face_box_x = ?3,
                     face_box_y = ?4,
                     face_box_w = ?5,
                     face_box_h = ?6,
                     updated_at = ?7
                 WHERE photo_id = ?1 AND student_id = ?2",
                params![
                    photo_id,
                    student_id,
                    face_box.x,
                    face_box.y,
                    face_box.w,
                    face_box.h,
                    now
                ],
            )?;
        }

        for student_id in demoted {
            tx.execute(
                "UPDATE photo_tags
                 SET source = 'was a face tag',
                     face_box_x = NULL,
                     face_box_y = NULL,
                     face_box_w = NULL,
                     face_box_h = NULL,
                     updated_at = ?3
                 WHERE photo_id = ?1 AND student_id = ?2",
                params![photo_id, student_id, now],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    pub fn list_photo_tags_for_photo(&self, photo_id: &str) -> Result<Vec<PhotoTag>, VaultError> {
        let _ = self.get_classroom_photo(photo_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT pt.photo_id, pt.student_id, pt.source,
                    pt.face_box_x, pt.face_box_y, pt.face_box_w, pt.face_box_h,
                    pt.created_at, pt.updated_at
             FROM photo_tags pt
             INNER JOIN students s ON s.id = pt.student_id
             WHERE pt.photo_id = ?1
             ORDER BY s.short_name COLLATE NOCASE ASC, pt.student_id ASC",
        )?;
        let rows = stmt.query_map(params![photo_id], map_photo_tag_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn list_photo_tags_for_activity(
        &self,
        activity_id: &str,
    ) -> Result<Vec<PhotoTag>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT pt.photo_id, pt.student_id, pt.source,
                    pt.face_box_x, pt.face_box_y, pt.face_box_w, pt.face_box_h,
                    pt.created_at, pt.updated_at
             FROM photo_tags pt
             INNER JOIN classroom_photos cp ON cp.id = pt.photo_id
             INNER JOIN students s ON s.id = pt.student_id
             WHERE cp.activity_id = ?1
             ORDER BY pt.photo_id ASC, s.short_name COLLATE NOCASE ASC, pt.student_id ASC",
        )?;
        let rows = stmt.query_map(params![activity_id], map_photo_tag_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn select_photo_for_report(
        &mut self,
        input: SelectPhotoForReportInput,
    ) -> Result<SelectPhotoForReportOutcome, VaultError> {
        let student = self.get_student(&input.student_id)?;
        let photo = self.get_classroom_photo(&input.photo_id)?;
        let Some(activity_id) = photo.activity_id else {
            return Err(VaultError::Validation(
                "Cannot select an unassigned classroom photo for a semester photo report."
                    .to_string(),
            ));
        };
        let activity = self.get_photo_activity(&activity_id)?;
        if activity.class_id != student.class_id {
            return Err(VaultError::Validation(format!(
                "Student '{}' does not belong to the class of photo activity '{}'.",
                student.id, activity.id
            )));
        }
        let Some(category) = activity.category else {
            return Err(VaultError::Validation(format!(
                "Cannot select photos from uncategorised photo activity '{}' for a semester photo report.",
                activity.name
            )));
        };

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current_report =
            build_student_semester_photo_report_in_conn(&tx, &student.id, &activity.semester_id)?;

        // Idempotent if already selected (do not clear Done).
        if current_report
            .activities
            .iter()
            .any(|g| g.photo_ids.iter().any(|pid| pid == &photo.id))
        {
            return Ok(SelectPhotoForReportOutcome::AlreadySelected {
                report: current_report,
            });
        }

        if let Some(existing_group) = current_report
            .activities
            .iter()
            .find(|g| g.activity_id == activity.id)
        {
            let current_count = existing_group.photo_ids.len();
            if current_count >= REPORT_MAX_PHOTOS_PER_ACTIVITY && !input.confirm_fourth_photo {
                return Ok(SelectPhotoForReportOutcome::NeedsFourthPhotoConfirmation {
                    activity_id: activity.id,
                    current_count,
                    report: current_report,
                });
            }
        } else {
            if current_report.activities.len() >= REPORT_REQUIRED_ACTIVITY_COUNT {
                return Err(VaultError::Validation(format!(
                    "Student '{}' already has {} report activities selected in this semester.",
                    student.short_name, REPORT_REQUIRED_ACTIVITY_COUNT
                )));
            }
            if let Some(same_cat) = current_report
                .activities
                .iter()
                .find(|g| g.category == category)
            {
                return Err(VaultError::Validation(format!(
                    "Student '{}' already has a {} report activity ('{}') selected in this semester; report activities must come from two different categories.",
                    student.short_name,
                    category.label(),
                    same_cat.activity_name
                )));
            }
        }

        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO photo_report_selections (student_id, photo_id, created_at)
             VALUES (?1, ?2, ?3)",
            params![student.id, photo.id, now],
        )?;
        let cleared_done = tx.execute(
            "DELETE FROM photo_report_done WHERE student_id = ?1 AND semester_id = ?2",
            params![student.id, activity.semester_id],
        )? > 0;

        let report =
            build_student_semester_photo_report_in_conn(&tx, &student.id, &activity.semester_id)?;
        tx.commit()?;

        Ok(SelectPhotoForReportOutcome::Selected {
            report,
            cleared_done,
        })
    }

    pub fn deselect_photo_for_report(
        &mut self,
        student_id: &str,
        photo_id: &str,
    ) -> Result<DeselectPhotoForReportResult, VaultError> {
        let _ = self.get_student(student_id)?;
        let photo = load_classroom_photo_in_conn(&self.conn, &self.root, photo_id)?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let removed = tx.execute(
            "DELETE FROM photo_report_selections WHERE student_id = ?1 AND photo_id = ?2",
            params![student_id, photo_id],
        )? > 0;

        let mut cleared_done = false;
        let report = if let Some(ref activity_id) = photo.activity_id {
            let activity = load_photo_activity_in_conn(&tx, activity_id)?;
            if removed {
                cleared_done = tx.execute(
                    "DELETE FROM photo_report_done WHERE student_id = ?1 AND semester_id = ?2",
                    params![student_id, activity.semester_id],
                )? > 0;
            }
            Some(build_student_semester_photo_report_in_conn(
                &tx,
                student_id,
                &activity.semester_id,
            )?)
        } else {
            None
        };
        tx.commit()?;

        Ok(DeselectPhotoForReportResult {
            removed,
            cleared_done,
            report,
        })
    }

    pub fn get_student_semester_photo_report(
        &self,
        student_id: &str,
        semester_id: &str,
    ) -> Result<StudentSemesterPhotoReport, VaultError> {
        let _ = self.get_student(student_id)?;
        let _ = self.get_semester(semester_id)?;
        build_student_semester_photo_report_in_conn(&self.conn, student_id, semester_id)
    }

    pub fn list_class_semester_photo_reports(
        &self,
        class_id: &str,
        semester_id: &str,
    ) -> Result<Vec<StudentSemesterPhotoReport>, VaultError> {
        let _ = self.get_class(class_id)?;
        let _ = self.get_semester(semester_id)?;
        let students = self.list_students(class_id, true)?;
        let mut reports = Vec::with_capacity(students.len());
        for student in students {
            reports.push(build_student_semester_photo_report_in_conn(
                &self.conn,
                &student.id,
                semester_id,
            )?);
        }
        Ok(reports)
    }

    pub fn set_photo_report_done(
        &mut self,
        student_id: &str,
        semester_id: &str,
        done: bool,
    ) -> Result<StudentSemesterPhotoReport, VaultError> {
        let _ = self.get_student(student_id)?;
        let _ = self.get_semester(semester_id)?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if done {
            let report = build_student_semester_photo_report_in_conn(&tx, student_id, semester_id)?;
            if !report.is_ready {
                return Err(VaultError::Validation(
                    "Cannot mark photo report Done until it is Ready (two report activities from different categories with 2-3 selected photos each).".to_string(),
                ));
            }
            let now = Utc::now().to_rfc3339();
            tx.execute(
                "INSERT INTO photo_report_done (student_id, semester_id, signed_off_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(student_id, semester_id) DO UPDATE SET
                    signed_off_at = excluded.signed_off_at",
                params![student_id, semester_id, now],
            )?;
        } else {
            tx.execute(
                "DELETE FROM photo_report_done WHERE student_id = ?1 AND semester_id = ?2",
                params![student_id, semester_id],
            )?;
        }
        let updated = build_student_semester_photo_report_in_conn(&tx, student_id, semester_id)?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn list_photo_report_notices(&self) -> Result<Vec<PhotoReportNotice>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, message, created_at
             FROM photo_report_notices
             ORDER BY created_at DESC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(PhotoReportNotice {
                id: row.get(0)?,
                message: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn dismiss_photo_report_notice(&mut self, notice_id: &str) -> Result<bool, VaultError> {
        let deleted = self.conn.execute(
            "DELETE FROM photo_report_notices WHERE id = ?1",
            params![notice_id],
        )?;
        Ok(deleted > 0)
    }

    pub fn dismiss_all_photo_report_notices(&mut self) -> Result<usize, VaultError> {
        let deleted = self.conn.execute("DELETE FROM photo_report_notices", [])?;
        Ok(deleted)
    }

    pub fn list_photo_report_selections_for_activity(
        &self,
        activity_id: &str,
    ) -> Result<Vec<PhotoReportSelection>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT prs.student_id, prs.photo_id, prs.created_at
             FROM photo_report_selections prs
             INNER JOIN classroom_photos cp ON cp.id = prs.photo_id
             WHERE cp.activity_id = ?1
             ORDER BY prs.created_at ASC, prs.photo_id ASC, prs.student_id ASC",
        )?;
        let rows = stmt.query_map(params![activity_id], |row| {
            Ok(PhotoReportSelection {
                student_id: row.get(0)?,
                photo_id: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn get_semester_photo_reports_overview(
        &self,
        input: SemesterPhotoReportsOverviewInput,
    ) -> Result<SemesterPhotoReportsOverview, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let semesters = self.list_semesters(true)?;
        let active_semester = self.resolve_selected_semester(
            &semesters,
            input.preferred_semester_id.as_deref(),
            input.as_of_date.as_deref(),
        )?;
        let notices = self.list_photo_report_notices()?;

        let Some(ref sem) = active_semester else {
            return Ok(SemesterPhotoReportsOverview {
                semesters,
                active_semester: None,
                total_students: 0,
                ready_count: 0,
                done_count: 0,
                ready_not_done_count: 0,
                not_ready_count: 0,
                with_one_photo_count: 0,
                students: Vec::new(),
                used_activities: Vec::new(),
                notices,
            });
        };

        let active_students = self.list_students(&input.class_id, true)?;
        let mut tagged_map: HashMap<String, SemesterPhotoReportCategoryCounts> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT pt.student_id, pa.category, COUNT(DISTINCT pt.photo_id)
                 FROM photo_tags pt
                 INNER JOIN classroom_photos cp ON cp.id = pt.photo_id
                 INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                 WHERE pa.class_id = ?1
                   AND pa.semester_id = ?2
                   AND pa.category IS NOT NULL
                 GROUP BY pt.student_id, pa.category",
            )?;
            let rows = stmt.query_map(params![input.class_id, sem.id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows {
                let (student_id, cat_raw, count_raw) = row?;
                let count = count_raw.max(0) as usize;
                let entry = tagged_map.entry(student_id).or_default();
                match ActivityCategory::from_db(&cat_raw)? {
                    ActivityCategory::English => entry.english = count,
                    ActivityCategory::Ib => entry.ib = count,
                    ActivityCategory::Art => entry.art = count,
                }
            }
        }

        let mut ready_count = 0usize;
        let mut done_count = 0usize;
        let mut ready_not_done_count = 0usize;
        let mut not_ready_count = 0usize;
        let mut with_one_photo_count = 0usize;
        let mut used_map: HashMap<String, UsedReportActivitySummary> = HashMap::new();
        let mut students = Vec::with_capacity(active_students.len());

        for student in active_students {
            let report = build_student_semester_photo_report_in_conn(&self.conn, &student.id, &sem.id)?;
            if report.is_done {
                done_count += 1;
            }
            if report.is_ready {
                ready_count += 1;
                if !report.is_done {
                    ready_not_done_count += 1;
                }
            } else {
                not_ready_count += 1;
            }
            if report.activities.iter().any(|g| g.photo_ids.len() == 1) {
                with_one_photo_count += 1;
            }

            let mut selected_counts = SemesterPhotoReportCategoryCounts::default();
            for group in &report.activities {
                match group.category {
                    ActivityCategory::English => selected_counts.english += group.photo_ids.len(),
                    ActivityCategory::Ib => selected_counts.ib += group.photo_ids.len(),
                    ActivityCategory::Art => selected_counts.art += group.photo_ids.len(),
                }
                used_map
                    .entry(group.activity_id.clone())
                    .and_modify(|u| u.student_count += 1)
                    .or_insert_with(|| UsedReportActivitySummary {
                        activity_id: group.activity_id.clone(),
                        activity_name: group.activity_name.clone(),
                        activity_date: group.activity_date.clone(),
                        category: group.category,
                        student_count: 1,
                    });
            }

            let tagged_counts = tagged_map.remove(&student.id).unwrap_or_default();
            students.push(SemesterPhotoReportStudentEntry {
                student,
                report,
                tagged_counts,
                selected_counts,
            });
        }

        let mut used_activities: Vec<UsedReportActivitySummary> = used_map.into_values().collect();
        used_activities.sort_by(|a, b| {
            b.student_count
                .cmp(&a.student_count)
                .then_with(|| b.activity_date.cmp(&a.activity_date))
                .then_with(|| {
                    a.activity_name
                        .to_lowercase()
                        .cmp(&b.activity_name.to_lowercase())
                })
        });

        let total_students = students.len();
        Ok(SemesterPhotoReportsOverview {
            semesters,
            active_semester,
            total_students,
            ready_count,
            done_count,
            ready_not_done_count,
            not_ready_count,
            with_one_photo_count,
            students,
            used_activities,
            notices,
        })
    }

    pub fn get_student_photo_report_picker(
        &self,
        student_id: &str,
        semester_id: &str,
    ) -> Result<StudentPhotoReportPickerDetail, VaultError> {
        let student = self.get_student(student_id)?;
        let semester = self.get_semester(semester_id)?;
        let report = build_student_semester_photo_report_in_conn(&self.conn, &student.id, &semester.id)?;

        let selected_photo_ids: HashSet<String> = report
            .activities
            .iter()
            .flat_map(|g| g.photo_ids.iter().cloned())
            .collect();

        let tagged_photo_ids: HashSet<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT pt.photo_id
                 FROM photo_tags pt
                 INNER JOIN classroom_photos cp ON cp.id = pt.photo_id
                 INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                 WHERE pt.student_id = ?1
                   AND pa.class_id = ?2
                   AND pa.semester_id = ?3
                   AND pa.category IS NOT NULL",
            )?;
            let rows = stmt.query_map(params![student.id, student.class_id, semester.id], |row| {
                row.get::<_, String>(0)
            })?;
            rows.collect::<Result<HashSet<_>, _>>()?
        };

        let all_activities = self.list_photo_activities(crate::vault::ListPhotoActivitiesFilter {
            class_id: student.class_id.clone(),
            semester_id: semester.id.clone(),
            category: None,
        })?;

        let mut activities = Vec::new();
        for activity in all_activities {
            if activity.category.is_none() {
                continue;
            }
            let raw_photos = self.list_classroom_photos_for_activity(&activity.id)?;
            let mut tagged_photo_count = 0usize;
            let mut selected_photo_count = 0usize;
            let mut photos = Vec::with_capacity(raw_photos.len());
            for photo in raw_photos {
                let is_tagged = tagged_photo_ids.contains(&photo.id);
                let is_selected = selected_photo_ids.contains(&photo.id);
                if is_tagged {
                    tagged_photo_count += 1;
                }
                if is_selected {
                    selected_photo_count += 1;
                }
                photos.push(StudentReportPickerPhoto {
                    photo,
                    is_tagged,
                    is_selected,
                });
            }
            activities.push(StudentReportPickerActivity {
                activity,
                tagged_photo_count,
                selected_photo_count,
                photos,
            });
        }

        Ok(StudentPhotoReportPickerDetail {
            student,
            semester,
            report,
            activities,
        })
    }
}

pub(super) fn insert_photo_report_notice_in_tx(
    tx: &rusqlite::Connection,
    message: &str,
    now: &str,
) -> Result<String, VaultError> {
    let id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO photo_report_notices (id, message, created_at)
         VALUES (?1, ?2, ?3)",
        params![id, message, now],
    )?;
    Ok(id)
}

fn build_student_semester_photo_report_in_conn(
    conn: &rusqlite::Connection,
    student_id: &str,
    semester_id: &str,
) -> Result<StudentSemesterPhotoReport, VaultError> {
    let mut stmt = conn.prepare(
        "SELECT pa.id, pa.name, pa.activity_date, pa.category, prs.photo_id
         FROM photo_report_selections prs
         INNER JOIN classroom_photos cp ON cp.id = prs.photo_id
         INNER JOIN photo_activities pa ON pa.id = cp.activity_id
         WHERE prs.student_id = ?1
           AND pa.semester_id = ?2
           AND pa.category IS NOT NULL
         ORDER BY pa.activity_date ASC, pa.created_at ASC, pa.id ASC, prs.created_at ASC, prs.photo_id ASC",
    )?;
    let rows = stmt.query_map(params![student_id, semester_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;

    let mut group_order: Vec<String> = Vec::new();
    let mut group_map: HashMap<String, PhotoReportActivityGroup> = HashMap::new();
    for row in rows {
        let (act_id, act_name, act_date, cat_raw, photo_id) = row?;
        let category = ActivityCategory::from_db(&cat_raw)?;
        if let Some(group) = group_map.get_mut(&act_id) {
            group.photo_ids.push(photo_id);
        } else {
            group_order.push(act_id.clone());
            group_map.insert(
                act_id.clone(),
                PhotoReportActivityGroup {
                    activity_id: act_id,
                    activity_name: act_name,
                    activity_date: act_date,
                    category,
                    photo_ids: vec![photo_id],
                    meets_photo_count: false,
                },
            );
        }
    }

    let mut activities = Vec::with_capacity(group_order.len());
    let mut distinct_categories: HashSet<ActivityCategory> = HashSet::new();
    for act_id in group_order {
        if let Some(mut group) = group_map.remove(&act_id) {
            let count = group.photo_ids.len();
            group.meets_photo_count =
                (REPORT_MIN_PHOTOS_PER_ACTIVITY..=REPORT_MAX_PHOTOS_PER_ACTIVITY).contains(&count);
            distinct_categories.insert(group.category);
            activities.push(group);
        }
    }

    let is_ready = activities.len() == REPORT_REQUIRED_ACTIVITY_COUNT
        && distinct_categories.len() == REPORT_REQUIRED_ACTIVITY_COUNT
        && activities.iter().all(|g| g.meets_photo_count);

    let signed_off_at: Option<String> = conn
        .query_row(
            "SELECT signed_off_at
             FROM photo_report_done
             WHERE student_id = ?1 AND semester_id = ?2",
            params![student_id, semester_id],
            |row| row.get(0),
        )
        .optional()?;
    let is_done = signed_off_at.is_some();
    let status = if is_done {
        PhotoReportStatus::Done
    } else if is_ready {
        PhotoReportStatus::Ready
    } else {
        PhotoReportStatus::NotReady
    };

    Ok(StudentSemesterPhotoReport {
        student_id: student_id.to_string(),
        semester_id: semester_id.to_string(),
        activities,
        is_ready,
        is_done,
        signed_off_at,
        status,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        compute_bytes_sha256, ActivityCategory, CreateClassInput, CreatePhotoActivityInput,
        CreateSemesterInput, CreateStudentInput, ImportClassroomPhotoBytesInput,
        ImportClassroomPhotoInput, VAULT_ASSETS_DIRNAME, VAULT_INBOX_DIRNAME,
    };

    #[test]
    fn classroom_photo_import_tagging_provenance_and_upward_only_sync_count() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let src_dir = dir.path().join("Sources");
        fs::create_dir_all(&src_dir).expect("mkdir sources");

        let mut vault = Vault::create(&vault_root).expect("create vault");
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
                ..Default::default()
            })
            .expect("leo");

        let activity = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Story Time".to_string(),
                activity_date: "2026-10-15".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("activity");

        // Import assigned photo from file & SHA-256 verify inside classroom_photos/photos/<id>/
        let src_p1 = src_dir.join("story_01.jpg");
        fs::write(&src_p1, b"jpeg-story-01").expect("write p1");
        let p1 = vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: src_p1,
                activity_id: Some(activity.id.clone()),
                captured_at: Some("2026-10-15T09:30:00Z".to_string()),
            })
            .expect("import p1");
        assert_eq!(p1.activity_id.as_deref(), Some(activity.id.as_str()));
        assert_eq!(
            p1.relative_path,
            format!("classroom_photos/photos/{}/story_01.jpg", p1.id)
        );
        assert_eq!(p1.content_sha256, compute_bytes_sha256(b"jpeg-story-01"));
        assert!(vault_root.join(&p1.relative_path).is_file());

        // Import second assigned photo from bytes & third Unassigned photo.
        let p2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "story_02.jpg".to_string(),
                bytes: b"jpeg-story-02".to_vec(),
                activity_id: Some(activity.id.clone()),
                captured_at: None,
            })
            .expect("import p2");
        let unassigned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "unassigned.jpg".to_string(),
                bytes: b"jpeg-unassigned".to_vec(),
                activity_id: None,
                captured_at: None,
            })
            .expect("import unassigned");
        assert!(unassigned.activity_id.is_none());
        assert_eq!(
            vault
                .list_classroom_photos_for_activity(&activity.id)
                .expect("act photos")
                .len(),
            2
        );
        assert_eq!(
            vault
                .list_unassigned_classroom_photos()
                .expect("unassigned photos")
                .len(),
            1
        );

        // Isolation from assets/ and inbox/.
        assert!(fs::read_dir(vault_root.join(VAULT_ASSETS_DIRNAME))
            .unwrap()
            .next()
            .is_none());
        assert!(fs::read_dir(vault_root.join(VAULT_INBOX_DIRNAME))
            .unwrap()
            .next()
            .is_none());

        // Refusing tags on Unassigned photo.
        assert!(matches!(
            vault.upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: unassigned.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::Manual,
                face_box: None,
            }),
            Err(VaultError::Validation(_))
        ));

        // Add manual & face-provenance tags (with optional normalized face box).
        let tag_mia_1 = vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: p1.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::FaceChip,
                face_box: Some(NormalizedFaceBox::new(0.1, 0.2, 0.25, 0.3)),
            })
            .expect("tag mia p1");
        assert_eq!(tag_mia_1.source, PhotoTagSource::FaceChip);
        assert_eq!(
            tag_mia_1.face_box,
            Some(NormalizedFaceBox::new(0.1, 0.2, 0.25, 0.3))
        );

        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: p2.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::ReviewQueue,
                face_box: Some(NormalizedFaceBox::new(0.4, 0.1, 0.2, 0.2)),
            })
            .expect("tag mia p2");

        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: p1.id.clone(),
                student_id: leo.id.clone(),
                source: PhotoTagSource::Manual,
                face_box: None,
            })
            .expect("tag leo p1");

        // CRITICAL INVARIANT: Tagging NEVER auto-bumps manual photo_count!
        let roster_before = vault
            .list_activity_roster(&activity.id)
            .expect("roster before");
        let mia_before = roster_before.iter().find(|r| r.student_id == mia.id).unwrap();
        let leo_before = roster_before.iter().find(|r| r.student_id == leo.id).unwrap();
        assert_eq!(mia_before.photo_count, 0);
        assert_eq!(mia_before.tagged_photo_count, 2);
        assert!(!mia_before.is_photographed);
        assert_eq!(leo_before.photo_count, 0);
        assert_eq!(leo_before.tagged_photo_count, 1);

        // Manually raise Leo's count to 5 (above his 1 tag); Mia stays at 0 (below her 2 tags).
        vault
            .set_photo_count(&activity.id, &leo.id, 5)
            .expect("set leo 5");

        // Sync count (`apply_tag_counts`) raises Mia 0 -> 2 and NEVER lowers Leo from 5 to 1!
        let synced = vault.apply_tag_counts(&activity.id).expect("apply tag counts");
        assert_eq!(synced.updated_student_count, 1);
        let mia_after = synced
            .roster
            .iter()
            .find(|r| r.student_id == mia.id)
            .unwrap();
        let leo_after = synced
            .roster
            .iter()
            .find(|r| r.student_id == leo.id)
            .unwrap();
        assert_eq!(mia_after.photo_count, 2);
        assert!(mia_after.is_photographed);
        assert_eq!(leo_after.photo_count, 5);
        assert_eq!(leo_after.tagged_photo_count, 1);
    }

    #[test]
    fn semester_photo_reports_enforce_two_categories_readiness_fourth_photo_signal_done_clearing_and_category_guard() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");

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

        let eng1 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Phonics Games".to_string(),
                activity_date: "2026-10-01".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("eng1");
        let eng2 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Reading Circle".to_string(),
                activity_date: "2026-10-05".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("eng2");
        let ib1 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Water Inquiry".to_string(),
                activity_date: "2026-10-10".to_string(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("ib1");
        let art1 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Clay Sculpting".to_string(),
                activity_date: "2026-10-12".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("art1");
        let uncat = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Birthday Party".to_string(),
                activity_date: "2026-10-15".to_string(),
                category: None,
                ..Default::default()
            })
            .expect("uncat");

        let mut make_photo = |act: Option<&str>, name: &str| {
            vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: name.to_string(),
                    bytes: name.as_bytes().to_vec(),
                    activity_id: act.map(str::to_string),
                    captured_at: None,
                })
                .expect("import photo")
        };

        let e1 = make_photo(Some(&eng1.id), "e1.jpg");
        let e2 = make_photo(Some(&eng1.id), "e2.jpg");
        let e3 = make_photo(Some(&eng1.id), "e3.jpg");
        let e4 = make_photo(Some(&eng1.id), "e4.jpg");
        let e_other = make_photo(Some(&eng2.id), "e_other.jpg");
        let i1 = make_photo(Some(&ib1.id), "i1.jpg");
        let i2 = make_photo(Some(&ib1.id), "i2.jpg");
        let a1 = make_photo(Some(&art1.id), "a1.jpg");
        let u1 = make_photo(Some(&uncat.id), "u1.jpg");
        let unassigned = make_photo(None, "unassigned.jpg");

        // Refuses Unassigned and uncategorised activity photos.
        assert!(matches!(
            vault.select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: unassigned.id.clone(),
                confirm_fourth_photo: false,
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: u1.id.clone(),
                confirm_fourth_photo: false,
            }),
            Err(VaultError::Validation(_))
        ));

        // Select 2 English photos -> NotReady (only 1 activity so far).
        let _ = vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: e1.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select e1");
        let _ = vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: e2.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select e2");

        // Refuses a second activity in the SAME category (English).
        assert!(matches!(
            vault.select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: e_other.id.clone(),
                confirm_fourth_photo: false,
            }),
            Err(VaultError::Validation(_))
        ));

        // Cannot mark Done while NotReady.
        assert!(matches!(
            vault.set_photo_report_done(&mia.id, &sem.id, true),
            Err(VaultError::Validation(_))
        ));

        // Select 1 IB photo -> still NotReady (IB has only 1).
        let _ = vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: i1.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select i1");
        let rep = vault
            .get_student_semester_photo_report(&mia.id, &sem.id)
            .expect("rep");
        assert!(!rep.is_ready);
        assert_eq!(rep.status, PhotoReportStatus::NotReady);

        // Refuses a 3rd activity (Art) when 2 activities are already selected.
        assert!(matches!(
            vault.select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: a1.id.clone(),
                confirm_fourth_photo: false,
            }),
            Err(VaultError::Validation(_))
        ));

        // Select 2nd IB photo -> NOW Ready (2 English + 2 IB)!
        let _ = vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: i2.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select i2");
        let rep = vault
            .get_student_semester_photo_report(&mia.id, &sem.id)
            .expect("rep ready");
        assert!(rep.is_ready);
        assert_eq!(rep.status, PhotoReportStatus::Ready);

        // Sign off Done -> status becomes Done.
        let rep_done = vault
            .set_photo_report_done(&mia.id, &sem.id, true)
            .expect("mark done");
        assert!(rep_done.is_done);
        assert_eq!(rep_done.status, PhotoReportStatus::Done);

        // Selecting a 3rd English photo stays Ready AND automatically clears Done!
        let out3 = vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: e3.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select e3");
        match out3 {
            SelectPhotoForReportOutcome::Selected { report, cleared_done } => {
                assert!(cleared_done, "any selection change must clear Done");
                assert!(report.is_ready);
                assert!(!report.is_done);
                assert_eq!(report.status, PhotoReportStatus::Ready);
            }
            other => panic!("expected Selected, got {other:?}"),
        }

        // Mark Done again, then attempt selecting 4th English photo WITHOUT confirmation -> signals confirmation and preserves Done!
        vault
            .set_photo_report_done(&mia.id, &sem.id, true)
            .expect("mark done again");
        let out4_unconfirmed = vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: e4.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select e4 unconfirmed");
        match out4_unconfirmed {
            SelectPhotoForReportOutcome::NeedsFourthPhotoConfirmation {
                activity_id,
                current_count,
                report,
            } => {
                assert_eq!(activity_id, eng1.id);
                assert_eq!(current_count, 3);
                assert!(report.is_done, "unconfirmed 4th photo must NOT clear Done");
            }
            other => panic!("expected NeedsFourthPhotoConfirmation, got {other:?}"),
        }

        // Retrying WITH confirm_fourth_photo = true inserts 4th photo, clears Done, and drops Ready until trimmed back to 2-3.
        let out4_confirmed = vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: e4.id.clone(),
                confirm_fourth_photo: true,
            })
            .expect("select e4 confirmed");
        match out4_confirmed {
            SelectPhotoForReportOutcome::Selected { report, cleared_done } => {
                assert!(cleared_done);
                assert!(!report.is_done);
                assert!(!report.is_ready, "4 photos in an activity is outside 2-3 target");
            }
            other => panic!("expected Selected, got {other:?}"),
        }

        // Deselect 4th photo -> back to 3 English + 2 IB -> Ready again!
        let desel = vault
            .deselect_photo_for_report(&mia.id, &e4.id)
            .expect("deselect e4");
        assert!(desel.removed);
        assert!(desel.report.as_ref().unwrap().is_ready);

        // Category-change guard on used activities:
        // 1. Clearing category on eng1 (used in Mia's report) -> REFUSED.
        assert!(matches!(
            vault.update_photo_activity(crate::vault::UpdatePhotoActivityInput {
                id: eng1.id.clone(),
                clear_category: true,
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        // 2. Changing eng1 category to IB (collides with ib1 in Mia's report) -> REFUSED.
        assert!(matches!(
            vault.update_photo_activity(crate::vault::UpdatePhotoActivityInput {
                id: eng1.id.clone(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        // 3. Changing eng1 category to Art (unused by Mia) -> ALLOWED and report stays Ready!
        let updated_eng1 = vault
            .update_photo_activity(crate::vault::UpdatePhotoActivityInput {
                id: eng1.id.clone(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("change eng1 to Art");
        assert_eq!(updated_eng1.category, Some(ActivityCategory::Art));
        let rep_after_cat = vault
            .get_student_semester_photo_report(&mia.id, &sem.id)
            .expect("rep after cat");
        assert!(rep_after_cat.is_ready);
    }
}
