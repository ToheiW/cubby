use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::classroom_roster::{
    normalize_optional_text, normalize_required_text, validate_iso_date,
};
use crate::vault::photo_coverage::photos::{compute_photo_file_state, PhotoFileState};
use crate::vault::photo_coverage::tags_and_reports::insert_photo_report_notice_in_tx;
use crate::vault::photo_coverage::ActivityCategory;
use crate::vault::{ClassroomMediaTarget, Vault, VaultError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoActivity {
    pub id: String,
    pub class_id: String,
    pub semester_id: String,
    pub name: String,
    pub description: Option<String>,
    pub cover_relative_path: Option<String>,
    pub cover_sha256: Option<String>,
    pub activity_date: String,
    pub category: Option<ActivityCategory>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreatePhotoActivityInput {
    pub class_id: String,
    pub semester_id: String,
    pub name: String,
    pub activity_date: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub description: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub category: Option<ActivityCategory>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdatePhotoActivityInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub description: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_description: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub activity_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub category: Option<ActivityCategory>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_category: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ListPhotoActivitiesFilter {
    pub class_id: String,
    pub semester_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub category: Option<ActivityCategory>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityRosterEntry {
    pub activity_id: String,
    pub student_id: String,
    pub photo_count: i64,
    pub tagged_photo_count: i64,
    pub is_photographed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncTagCountsResult {
    pub activity_id: String,
    pub updated_student_count: usize,
    pub roster: Vec<ActivityRosterEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ActivityCoverageSummary {
    pub activity_id: String,
    pub rostered_count: usize,
    pub photographed_count: usize,
    pub total_photo_count: i64,
    pub unphotographed_student_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SemesterStudentCoverageEntry {
    pub student_id: String,
    pub rostered_activity_count: usize,
    pub photographed_activity_count: usize,
    pub total_photo_count: i64,
    pub english_photographed_count: usize,
    pub ib_photographed_count: usize,
    pub art_photographed_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DeletePhotoActivityResult {
    pub unassigned_photo_count: usize,
    pub cleared_tag_count: usize,
    pub dropped_selection_count: usize,
    pub reset_done_student_ids: Vec<String>,
    pub notice_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoActivitySummary {
    pub activity: PhotoActivity,
    pub fallback_cover_relative_path: Option<String>,
    pub photo_count: usize,
    pub rostered_count: usize,
    pub photographed_count: usize,
    pub missing_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoActivitiesOverviewInput {
    pub class_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub preferred_semester_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub category: Option<ActivityCategory>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub as_of_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoActivitiesOverview {
    pub semesters: Vec<crate::vault::Semester>,
    pub active_semester: Option<crate::vault::Semester>,
    pub activities: Vec<PhotoActivitySummary>,
    pub unassigned_photos: Vec<crate::vault::ClassroomPhoto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PhotoActivityDetail {
    pub activity: PhotoActivity,
    pub roster: Vec<ActivityRosterEntry>,
    pub photos: Vec<crate::vault::ClassroomPhoto>,
    pub tags: Vec<crate::vault::PhotoTag>,
    pub report_selections: Vec<crate::vault::PhotoReportSelection>,
    pub coverage: ActivityCoverageSummary,
}

pub(super) fn map_photo_activity_row(row: &Row<'_>) -> rusqlite::Result<PhotoActivity> {
    let category_raw: Option<String> = row.get(8)?;
    let category = match category_raw {
        Some(raw) => Some(ActivityCategory::from_db(&raw).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(
                8,
                rusqlite::types::Type::Text,
                Box::new(err),
            )
        })?),
        None => None,
    };
    Ok(PhotoActivity {
        id: row.get(0)?,
        class_id: row.get(1)?,
        semester_id: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        cover_relative_path: row.get(5)?,
        cover_sha256: row.get(6)?,
        activity_date: row.get(7)?,
        category,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

pub(super) fn load_photo_activity_in_conn(
    conn: &rusqlite::Connection,
    activity_id: &str,
) -> Result<PhotoActivity, VaultError> {
    conn.query_row(
        "SELECT id, class_id, semester_id, name, description,
                cover_relative_path, cover_sha256, activity_date, category,
                created_at, updated_at
         FROM photo_activities
         WHERE id = ?1",
        params![activity_id],
        map_photo_activity_row,
    )
    .optional()?
    .ok_or_else(|| VaultError::NotFound(format!("Photo activity not found: {activity_id}")))
}

fn load_activity_roster_in_conn(
    conn: &rusqlite::Connection,
    activity_id: &str,
) -> Result<Vec<ActivityRosterEntry>, VaultError> {
    let mut stmt = conn.prepare(
        "SELECT ar.activity_id,
                ar.student_id,
                ar.photo_count,
                (
                    SELECT COUNT(*)
                    FROM photo_tags pt
                    INNER JOIN classroom_photos cp ON cp.id = pt.photo_id
                    WHERE cp.activity_id = ar.activity_id
                      AND pt.student_id = ar.student_id
                ) AS tagged_photo_count
         FROM activity_rosters ar
         INNER JOIN students s ON s.id = ar.student_id
         WHERE ar.activity_id = ?1
         ORDER BY s.short_name COLLATE NOCASE ASC, s.full_name COLLATE NOCASE ASC, ar.student_id ASC",
    )?;
    let rows = stmt.query_map(params![activity_id], |row| {
        let photo_count: i64 = row.get(2)?;
        Ok(ActivityRosterEntry {
            activity_id: row.get(0)?,
            student_id: row.get(1)?,
            photo_count,
            tagged_photo_count: row.get(3)?,
            is_photographed: photo_count > 0,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(VaultError::from)
}

fn validate_category_change_against_reports(
    tx: &rusqlite::Connection,
    activity: &PhotoActivity,
    new_category: Option<ActivityCategory>,
) -> Result<(), VaultError> {
    if activity.category == new_category {
        return Ok(());
    }

    // Find every student currently using this activity in a Photo Report Selection.
    let mut stmt = tx.prepare(
        "SELECT DISTINCT prs.student_id, s.short_name
         FROM photo_report_selections prs
         INNER JOIN classroom_photos cp ON cp.id = prs.photo_id
         INNER JOIN students s ON s.id = prs.student_id
         WHERE cp.activity_id = ?1
         ORDER BY s.short_name COLLATE NOCASE ASC",
    )?;
    let used_students: Vec<(String, String)> = stmt
        .query_map(params![activity.id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;

    if used_students.is_empty() {
        return Ok(());
    }

    let Some(target_cat) = new_category else {
        return Err(VaultError::Validation(format!(
            "Cannot clear category on photo activity '{}' because it is used in {} student photo report(s).",
            activity.name,
            used_students.len()
        )));
    };

    // Check whether any student using this activity also uses another activity in the same semester
    // that already has `target_cat`, which would violate the two-different-categories rule.
    let mut conflict_stmt = tx.prepare(
        "SELECT pa.name
         FROM photo_report_selections prs
         INNER JOIN classroom_photos cp ON cp.id = prs.photo_id
         INNER JOIN photo_activities pa ON pa.id = cp.activity_id
         WHERE prs.student_id = ?1
           AND pa.semester_id = ?2
           AND pa.id != ?3
           AND pa.category = ?4
         LIMIT 1",
    )?;
    for (student_id, short_name) in used_students {
        let conflicting_activity: Option<String> = conflict_stmt
            .query_row(
                params![student_id, activity.semester_id, activity.id, target_cat.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(other_name) = conflicting_activity {
            return Err(VaultError::Validation(format!(
                "Cannot change photo activity '{}' category to {} because {}'s semester report already uses '{}' in {}.",
                activity.name,
                target_cat.label(),
                short_name,
                other_name,
                target_cat.label()
            )));
        }
    }

    Ok(())
}

impl Vault {
    /// Creates a **Photo Activity** scoped to `(class_id, semester_id)` and automatically
    /// snapshots all currently active **Students** of that **Class** into `activity_rosters`
    /// with `photo_count = 0`.
    pub fn create_photo_activity(
        &mut self,
        input: CreatePhotoActivityInput,
    ) -> Result<PhotoActivity, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let _ = self.get_semester(&input.semester_id)?;
        let name = normalize_required_text("Photo activity name", &input.name)?;
        let activity_date = validate_iso_date("Photo activity date", &input.activity_date)?;
        let description = normalize_optional_text(input.description);
        let category_str = input.category.map(|c| c.as_str());
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO photo_activities (
                id, class_id, semester_id, name, description,
                cover_relative_path, cover_sha256, activity_date, category,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, ?6, ?7, ?8, ?9)",
            params![
                id,
                input.class_id,
                input.semester_id,
                name,
                description,
                activity_date,
                category_str,
                now,
                now
            ],
        )?;

        // Snapshot all active students of the class into `activity_rosters` at photo_count = 0.
        let mut active_stmt = tx.prepare(
            "SELECT id FROM students WHERE class_id = ?1 AND active = 1 ORDER BY id ASC",
        )?;
        let active_student_ids: Vec<String> = active_stmt
            .query_map(params![input.class_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(active_stmt);

        for student_id in active_student_ids {
            tx.execute(
                "INSERT INTO activity_rosters (activity_id, student_id, photo_count)
                 VALUES (?1, ?2, 0)",
                params![id, student_id],
            )?;
        }

        tx.commit()?;
        self.get_photo_activity(&id)
    }

    pub fn get_photo_activity(&self, activity_id: &str) -> Result<PhotoActivity, VaultError> {
        load_photo_activity_in_conn(&self.conn, activity_id)
    }

    pub fn list_photo_activities(
        &self,
        filter: ListPhotoActivitiesFilter,
    ) -> Result<Vec<PhotoActivity>, VaultError> {
        let _ = self.get_class(&filter.class_id)?;
        let _ = self.get_semester(&filter.semester_id)?;

        match filter.category {
            Some(category) => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, class_id, semester_id, name, description,
                            cover_relative_path, cover_sha256, activity_date, category,
                            created_at, updated_at
                     FROM photo_activities
                     WHERE class_id = ?1 AND semester_id = ?2 AND category = ?3
                     ORDER BY activity_date DESC, created_at DESC, name COLLATE NOCASE ASC",
                )?;
                let rows = stmt.query_map(
                    params![filter.class_id, filter.semester_id, category.as_str()],
                    map_photo_activity_row,
                )?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(VaultError::from)
            }
            None => {
                let mut stmt = self.conn.prepare(
                    "SELECT id, class_id, semester_id, name, description,
                            cover_relative_path, cover_sha256, activity_date, category,
                            created_at, updated_at
                     FROM photo_activities
                     WHERE class_id = ?1 AND semester_id = ?2
                     ORDER BY activity_date DESC, created_at DESC, name COLLATE NOCASE ASC",
                )?;
                let rows = stmt.query_map(
                    params![filter.class_id, filter.semester_id],
                    map_photo_activity_row,
                )?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(VaultError::from)
            }
        }
    }

    /// Updates a **Photo Activity**'s metadata, refusing any category change that would make an
    /// activity used in a student's **Photo Report Selection** uncategorised or collide with the
    /// student's other selected **Report Activity**'s category.
    pub fn update_photo_activity(
        &mut self,
        input: UpdatePhotoActivityInput,
    ) -> Result<PhotoActivity, VaultError> {
        let existing = self.get_photo_activity(&input.id)?;
        let name = match input.name {
            Some(raw) => normalize_required_text("Photo activity name", &raw)?,
            None => existing.name.clone(),
        };
        let description = if input.clear_description {
            None
        } else if input.description.is_some() {
            normalize_optional_text(input.description)
        } else {
            existing.description.clone()
        };
        let activity_date = match input.activity_date {
            Some(raw) => validate_iso_date("Photo activity date", &raw)?,
            None => existing.activity_date.clone(),
        };
        let category = if input.clear_category {
            None
        } else if input.category.is_some() {
            input.category
        } else {
            existing.category
        };
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_category_change_against_reports(&tx, &existing, category)?;
        tx.execute(
            "UPDATE photo_activities
             SET name = ?2, description = ?3, activity_date = ?4, category = ?5, updated_at = ?6
             WHERE id = ?1",
            params![
                existing.id,
                name,
                description,
                activity_date,
                category.map(|c| c.as_str()),
                now
            ],
        )?;
        tx.commit()?;

        self.get_photo_activity(&existing.id)
    }

    /// Copies `source_path` into `<vault>/classroom_photos/covers/<activity_id>/<token>/<filename>`,
    /// verifies size & SHA-256, updates the activity record, and routes any replaced cover through
    /// [`TrashAdapter`] after commit.
    pub fn set_photo_activity_cover_from_file(
        &mut self,
        activity_id: &str,
        source_path: &Path,
    ) -> Result<PhotoActivity, VaultError> {
        let existing = self.get_photo_activity(activity_id)?;
        let old_cover = existing.cover_relative_path.clone();

        let (_media, updated) = self.copy_and_verify_classroom_media_with_rollback(
            source_path,
            ClassroomMediaTarget::Cover {
                activity_id: activity_id.to_string(),
                token: Uuid::new_v4().to_string(),
            },
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "UPDATE photo_activities
                     SET cover_relative_path = ?2, cover_sha256 = ?3, updated_at = ?4
                     WHERE id = ?1",
                    params![activity_id, media.relative_path, media.sha256, now],
                )?;
                vault.get_photo_activity(activity_id)
            })?;

        if let Some(old_path) = old_cover {
            if updated.cover_relative_path.as_deref() != Some(old_path.as_str()) {
                let _ = self.delete_managed_classroom_media(&old_path)?;
            }
        }
        Ok(updated)
    }

    /// Writes `bytes` into `<vault>/classroom_photos/covers/<activity_id>/<token>/<filename>`,
    /// verifies size & SHA-256, updates the activity record, and routes any replaced cover through
    /// [`TrashAdapter`] after commit.
    pub fn set_photo_activity_cover_from_bytes(
        &mut self,
        activity_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<PhotoActivity, VaultError> {
        let existing = self.get_photo_activity(activity_id)?;
        let old_cover = existing.cover_relative_path.clone();
        let target = ClassroomMediaTarget::Cover {
            activity_id: activity_id.to_string(),
            token: Uuid::new_v4().to_string(),
        };

        let (_media, updated) = self.write_and_verify_classroom_media_bytes_with_rollback(
            filename,
            bytes,
            target,
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "UPDATE photo_activities
                     SET cover_relative_path = ?2, cover_sha256 = ?3, updated_at = ?4
                     WHERE id = ?1",
                    params![activity_id, media.relative_path, media.sha256, now],
                )?;
                vault.get_photo_activity(activity_id)
            },
        )?;

        if let Some(old_path) = old_cover {
            if updated.cover_relative_path.as_deref() != Some(old_path.as_str()) {
                let _ = self.delete_managed_classroom_media(&old_path)?;
            }
        }
        Ok(updated)
    }

    /// Copies an existing **Classroom Photo**'s managed file into `<vault>/classroom_photos/covers/`
    /// so deleting or moving the photo later never breaks the activity cover.
    pub fn set_photo_activity_cover_from_photo(
        &mut self,
        activity_id: &str,
        photo_id: &str,
    ) -> Result<PhotoActivity, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let Some(photo_path) = self.resolve_classroom_photo_path(photo_id)? else {
            return Err(VaultError::Validation(format!(
                "Classroom photo file is missing on disk for photo '{photo_id}'."
            )));
        };
        self.set_photo_activity_cover_from_file(activity_id, &photo_path)
    }

    fn first_available_activity_photo_relative_path(
        &self,
        activity_id: &str,
    ) -> Result<Option<String>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT relative_path
             FROM classroom_photos
             WHERE activity_id = ?1 AND file_pruned = 0
             ORDER BY COALESCE(captured_at, created_at) ASC, created_at ASC, id ASC",
        )?;
        let mut rows = stmt.query(params![activity_id])?;
        while let Some(row) = rows.next()? {
            let relative_path: String = row.get(0)?;
            if compute_photo_file_state(&self.root, &relative_path, false)
                == PhotoFileState::Available
            {
                return Ok(Some(relative_path));
            }
        }
        Ok(None)
    }

    /// Loads the desktop `Photo Activities` overview: all **Semesters**, the silently auto-selected
    /// active unarchived **Semester**, summarized **Photo Activities** for `(class_id, active_semester)`,
    /// and all **Unassigned** **Classroom Photos**.
    pub fn get_photo_activities_overview(
        &self,
        input: PhotoActivitiesOverviewInput,
    ) -> Result<PhotoActivitiesOverview, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let semesters = self.list_semesters(true)?;
        let active_semester = self.resolve_selected_semester(
            &semesters,
            input.preferred_semester_id.as_deref(),
            input.as_of_date.as_deref(),
        )?;
        let unassigned_photos = self.list_unassigned_classroom_photos()?;

        let Some(ref sem) = active_semester else {
            return Ok(PhotoActivitiesOverview {
                semesters,
                active_semester: None,
                activities: Vec::new(),
                unassigned_photos,
            });
        };

        let raw_activities = self.list_photo_activities(ListPhotoActivitiesFilter {
            class_id: input.class_id,
            semester_id: sem.id.clone(),
            category: input.category,
        })?;

        let mut activities = Vec::with_capacity(raw_activities.len());
        for activity in raw_activities {
            let photo_count: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM classroom_photos WHERE activity_id = ?1",
                params![activity.id],
                |row| row.get(0),
            )?;
            let fallback_cover_relative_path = if activity.cover_relative_path.is_none() {
                self.first_available_activity_photo_relative_path(&activity.id)?
            } else {
                None
            };
            let coverage = self.get_activity_coverage(&activity.id)?;
            let missing_count = coverage
                .rostered_count
                .saturating_sub(coverage.photographed_count);
            activities.push(PhotoActivitySummary {
                activity,
                fallback_cover_relative_path,
                photo_count: photo_count.max(0) as usize,
                rostered_count: coverage.rostered_count,
                photographed_count: coverage.photographed_count,
                missing_count,
            });
        }

        Ok(PhotoActivitiesOverview {
            semesters,
            active_semester,
            activities,
            unassigned_photos,
        })
    }

    /// Loads the full two-pane **Photo Activity** workspace state: activity metadata, **Activity Roster**
    /// with manual and tagged counts, ordered **Classroom Photos**, all **Photo Tags**, and coverage summary.
    pub fn get_photo_activity_detail(
        &self,
        activity_id: &str,
    ) -> Result<PhotoActivityDetail, VaultError> {
        let activity = self.get_photo_activity(activity_id)?;
        let roster = self.list_activity_roster(activity_id)?;
        let photos = self.list_classroom_photos_for_activity(activity_id)?;
        let tags = self.list_photo_tags_for_activity(activity_id)?;
        let report_selections = self.list_photo_report_selections_for_activity(activity_id)?;
        let coverage = self.get_activity_coverage(activity_id)?;
        Ok(PhotoActivityDetail {
            activity,
            roster,
            photos,
            tags,
            report_selections,
            coverage,
        })
    }

    /// Clears a **Photo Activity**'s managed cover and routes the removed file through [`TrashAdapter`].
    pub fn clear_photo_activity_cover(
        &mut self,
        activity_id: &str,
    ) -> Result<PhotoActivity, VaultError> {
        let existing = self.get_photo_activity(activity_id)?;
        let old_cover = existing.cover_relative_path.clone();
        if old_cover.is_none() && existing.cover_sha256.is_none() {
            return Ok(existing);
        }

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE photo_activities
             SET cover_relative_path = NULL, cover_sha256 = NULL, updated_at = ?2
             WHERE id = ?1",
            params![activity_id, now],
        )?;

        if let Some(old_path) = old_cover {
            let _ = self.delete_managed_classroom_media(&old_path)?;
        }
        self.get_photo_activity(activity_id)
    }

    pub fn list_activity_roster(
        &self,
        activity_id: &str,
    ) -> Result<Vec<ActivityRosterEntry>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        load_activity_roster_in_conn(&self.conn, activity_id)
    }

    /// Updates an activity's **Activity Roster**, preserving existing manual `photo_count` values
    /// for kept students and initializing newly added students at `photo_count = 0`.
    pub fn update_activity_roster(
        &mut self,
        activity_id: &str,
        student_ids: &[String],
    ) -> Result<Vec<ActivityRosterEntry>, VaultError> {
        let activity = self.get_photo_activity(activity_id)?;

        // Deduplicate & validate every student belongs to the activity's class.
        let mut desired: HashSet<String> = HashSet::new();
        let mut ordered_desired: Vec<String> = Vec::new();
        for student_id in student_ids {
            let trimmed = student_id.trim();
            if trimmed.is_empty() {
                continue;
            }
            if desired.insert(trimmed.to_string()) {
                let student = self.get_student(trimmed)?;
                if student.class_id != activity.class_id {
                    return Err(VaultError::Validation(format!(
                        "Student '{}' does not belong to class '{}'.",
                        student.id, activity.class_id
                    )));
                }
                ordered_desired.push(student.id);
            }
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let mut existing_stmt = tx.prepare(
            "SELECT student_id FROM activity_rosters WHERE activity_id = ?1",
        )?;
        let existing_ids: HashSet<String> = existing_stmt
            .query_map(params![activity_id], |row| row.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        drop(existing_stmt);

        // Remove students no longer on the roster.
        for old_id in existing_ids.difference(&desired) {
            tx.execute(
                "DELETE FROM activity_rosters WHERE activity_id = ?1 AND student_id = ?2",
                params![activity_id, old_id],
            )?;
        }

        // Insert newly added students at photo_count = 0; kept students retain their existing row & photo_count.
        for new_id in &ordered_desired {
            if !existing_ids.contains(new_id) {
                tx.execute(
                    "INSERT INTO activity_rosters (activity_id, student_id, photo_count)
                     VALUES (?1, ?2, 0)",
                    params![activity_id, new_id],
                )?;
            }
        }

        tx.commit()?;
        self.list_activity_roster(activity_id)
    }

    /// Updates a rostered student's manual `photo_count` directly.
    pub fn set_photo_count(
        &mut self,
        activity_id: &str,
        student_id: &str,
        photo_count: i64,
    ) -> Result<ActivityRosterEntry, VaultError> {
        if photo_count < 0 {
            return Err(VaultError::Validation(format!(
                "Photo count cannot be negative, got {photo_count}."
            )));
        }
        let _ = self.get_photo_activity(activity_id)?;

        let updated_rows = self.conn.execute(
            "UPDATE activity_rosters
             SET photo_count = ?3
             WHERE activity_id = ?1 AND student_id = ?2",
            params![activity_id, student_id, photo_count],
        )?;
        if updated_rows == 0 {
            return Err(VaultError::NotFound(format!(
                "Student '{student_id}' is not on the roster for photo activity '{activity_id}'."
            )));
        }

        self.list_activity_roster(activity_id)?
            .into_iter()
            .find(|e| e.student_id == student_id)
            .ok_or_else(|| {
                VaultError::NotFound(format!(
                    "Roster entry missing after update for student '{student_id}'."
                ))
            })
    }

    /// *Sync count*: raises each rostered student's `photo_count` up to their tagged photo count
    /// in this **Photo Activity**, never lowering a higher manual `photo_count`.
    pub fn apply_tag_counts(
        &mut self,
        activity_id: &str,
    ) -> Result<SyncTagCountsResult, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let entries = load_activity_roster_in_conn(&tx, activity_id)?;
        let mut updated_student_count = 0usize;
        for entry in entries {
            if entry.tagged_photo_count > entry.photo_count {
                tx.execute(
                    "UPDATE activity_rosters
                     SET photo_count = ?3
                     WHERE activity_id = ?1 AND student_id = ?2",
                    params![activity_id, entry.student_id, entry.tagged_photo_count],
                )?;
                updated_student_count += 1;
            }
        }

        tx.commit()?;

        let roster = self.list_activity_roster(activity_id)?;
        Ok(SyncTagCountsResult {
            activity_id: activity_id.to_string(),
            updated_student_count,
            roster,
        })
    }

    pub fn get_activity_coverage(
        &self,
        activity_id: &str,
    ) -> Result<ActivityCoverageSummary, VaultError> {
        let roster = self.list_activity_roster(activity_id)?;
        let rostered_count = roster.len();
        let photographed_count = roster.iter().filter(|r| r.is_photographed).count();
        let total_photo_count = roster.iter().map(|r| r.photo_count).sum();
        let unphotographed_student_ids = roster
            .iter()
            .filter(|r| !r.is_photographed)
            .map(|r| r.student_id.clone())
            .collect();

        Ok(ActivityCoverageSummary {
            activity_id: activity_id.to_string(),
            rostered_count,
            photographed_count,
            total_photo_count,
            unphotographed_student_ids,
        })
    }

    pub fn get_semester_coverage(
        &self,
        class_id: &str,
        semester_id: &str,
    ) -> Result<Vec<SemesterStudentCoverageEntry>, VaultError> {
        let _ = self.get_class(class_id)?;
        let _ = self.get_semester(semester_id)?;

        let students = self.list_students(class_id, true)?;
        let mut entries: HashMap<String, SemesterStudentCoverageEntry> = students
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    SemesterStudentCoverageEntry {
                        student_id: s.id.clone(),
                        rostered_activity_count: 0,
                        photographed_activity_count: 0,
                        total_photo_count: 0,
                        english_photographed_count: 0,
                        ib_photographed_count: 0,
                        art_photographed_count: 0,
                    },
                )
            })
            .collect();

        let mut stmt = self.conn.prepare(
            "SELECT ar.student_id, ar.photo_count, pa.category
             FROM activity_rosters ar
             INNER JOIN photo_activities pa ON pa.id = ar.activity_id
             WHERE pa.class_id = ?1 AND pa.semester_id = ?2",
        )?;
        let rows = stmt.query_map(params![class_id, semester_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (student_id, photo_count, category_raw) = row?;
            if let Some(entry) = entries.get_mut(&student_id) {
                entry.rostered_activity_count += 1;
                entry.total_photo_count += photo_count;
                if photo_count > 0 {
                    entry.photographed_activity_count += 1;
                    if let Some(raw) = category_raw {
                        match ActivityCategory::from_db(&raw)? {
                            ActivityCategory::English => entry.english_photographed_count += 1,
                            ActivityCategory::Ib => entry.ib_photographed_count += 1,
                            ActivityCategory::Art => entry.art_photographed_count += 1,
                        }
                    }
                }
            }
        }

        Ok(students
            .into_iter()
            .filter_map(|s| entries.remove(&s.id))
            .collect())
    }

    /// Non-destructively deletes a **Photo Activity**:
    /// - Moves its **Classroom Photos** to **Unassigned** (`activity_id = NULL`) without trashing
    ///   their photo files on disk.
    /// - Clears activity-scoped **Photo Tags**, face rejections, and face dismissals on those photos.
    /// - Drops affected **Photo Report Selections**, resets affected **Done** sign-offs, and writes
    ///   a dismissible report notice when any report selection was affected.
    /// - Routes the activity's own managed cover image (if any) through [`TrashAdapter`].
    pub fn delete_photo_activity(
        &mut self,
        activity_id: &str,
    ) -> Result<DeletePhotoActivityResult, VaultError> {
        let activity = self.get_photo_activity(activity_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Collect affected report selections before clearing them.
        let mut affected_stmt = tx.prepare(
            "SELECT DISTINCT prs.student_id, s.short_name
             FROM photo_report_selections prs
             INNER JOIN classroom_photos cp ON cp.id = prs.photo_id
             INNER JOIN students s ON s.id = prs.student_id
             WHERE cp.activity_id = ?1
             ORDER BY s.short_name COLLATE NOCASE ASC, prs.student_id ASC",
        )?;
        let affected_students: Vec<(String, String)> = affected_stmt
            .query_map(params![activity_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(affected_stmt);

        let cleared_tag_count = tx.execute(
            "DELETE FROM photo_tags
             WHERE photo_id IN (SELECT id FROM classroom_photos WHERE activity_id = ?1)",
            params![activity_id],
        )?;
        tx.execute(
            "DELETE FROM face_rejections
             WHERE photo_id IN (SELECT id FROM classroom_photos WHERE activity_id = ?1)",
            params![activity_id],
        )?;
        tx.execute(
            "DELETE FROM face_dismissals
             WHERE photo_id IN (SELECT id FROM classroom_photos WHERE activity_id = ?1)",
            params![activity_id],
        )?;
        let dropped_selection_count = tx.execute(
            "DELETE FROM photo_report_selections
             WHERE photo_id IN (SELECT id FROM classroom_photos WHERE activity_id = ?1)",
            params![activity_id],
        )?;

        let mut reset_done_student_ids = Vec::new();
        for (student_id, _) in &affected_students {
            let cleared = tx.execute(
                "DELETE FROM photo_report_done WHERE student_id = ?1 AND semester_id = ?2",
                params![student_id, activity.semester_id],
            )?;
            if cleared > 0 {
                reset_done_student_ids.push(student_id.clone());
            }
        }

        let notice_id = if dropped_selection_count > 0 {
            let names: Vec<&str> = affected_students.iter().map(|(_, n)| n.as_str()).collect();
            let message = format!(
                "Deleted photo activity '{}' (removed {} photo report selection(s) for {}).",
                activity.name,
                dropped_selection_count,
                names.join(", ")
            );
            Some(insert_photo_report_notice_in_tx(&tx, &message, &now)?)
        } else {
            None
        };

        // Collect affected photo IDs before unassigning so FaceCache can reset non-reference
        // photo entries and clear the deleted activity's local_face_jobs post-commit.
        let unassigned_photo_ids: Vec<String> = {
            let mut stmt =
                tx.prepare("SELECT id FROM classroom_photos WHERE activity_id = ?1")?;
            let rows = stmt.query_map(params![activity_id], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        // Explicitly unassign photos BEFORE deleting the activity so sync update triggers fire cleanly.
        let unassigned_photo_count = tx.execute(
            "UPDATE classroom_photos
             SET activity_id = NULL, updated_at = ?2
             WHERE activity_id = ?1",
            params![activity_id, now],
        )?;

        tx.execute("DELETE FROM photo_activities WHERE id = ?1", params![activity_id])?;
        tx.commit()?;

        // Trash only the activity's own cover file (if any); classroom photo files stay untouched!
        if let Some(cover_rel) = activity.cover_relative_path {
            let _ = self.delete_managed_classroom_media(&cover_rel)?;
        }

        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let _ = cache.delete_activity_face_job(activity_id)?;
            for photo_id in &unassigned_photo_ids {
                cache.reset_photo_after_activity_change(photo_id, true)?;
            }
        }

        Ok(DeletePhotoActivityResult {
            unassigned_photo_count,
            cleared_tag_count,
            dropped_selection_count,
            reset_done_student_ids,
            notice_id,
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
        compute_bytes_sha256, CreateClassInput, CreateSemesterInput, CreateStudentInput,
    };

    #[test]
    fn photo_activity_crud_managed_covers_roster_snapshot_and_manual_photo_counts() {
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
                academic_year: Some("2026-27".to_string()),
                ..Default::default()
            })
            .expect("class");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                start_date: Some("2026-09-01".to_string()),
                end_date: Some("2027-01-31".to_string()),
            })
            .expect("semester");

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
        let archived_stu = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Sam Former".to_string(),
                short_name: "Sam".to_string(),
                ..Default::default()
            })
            .expect("sam");
        vault
            .set_student_active(&archived_stu.id, false)
            .expect("deactivate sam");

        // Creating an activity automatically snapshots ONLY active students at photo_count = 0.
        let activity = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "  Autumn Leaf Painting  ".to_string(),
                activity_date: "2026-10-12".to_string(),
                description: Some("Outdoor watercolour session".to_string()),
                category: Some(ActivityCategory::Art),
            })
            .expect("create activity");
        assert_eq!(activity.name, "Autumn Leaf Painting");
        assert_eq!(activity.category, Some(ActivityCategory::Art));
        assert_eq!(
            activity.description.as_deref(),
            Some("Outdoor watercolour session")
        );

        let roster = vault.list_activity_roster(&activity.id).expect("roster");
        assert_eq!(roster.len(), 2);
        assert!(roster.iter().all(|r| r.photo_count == 0 && !r.is_photographed));
        assert!(roster.iter().any(|r| r.student_id == mia.id));
        assert!(roster.iter().any(|r| r.student_id == leo.id));
        assert!(!roster.iter().any(|r| r.student_id == archived_stu.id));

        // Semester delete guard refuses deletion while activity exists.
        assert!(matches!(
            vault.delete_semester(&sem.id),
            Err(VaultError::Validation(_))
        ));

        // Managed cover set, replace (old -> Trash), clear (-> Trash).
        let cover1 = src_dir.join("leaf_cover_v1.jpg");
        fs::write(&cover1, b"cover-bytes-v1").expect("write cover1");
        let activity = vault
            .set_photo_activity_cover_from_file(&activity.id, &cover1)
            .expect("set cover1");
        let cover1_rel = activity.cover_relative_path.clone().expect("cover1 path");
        assert!(cover1_rel.starts_with(&format!("classroom_photos/covers/{}/", activity.id)));
        assert_eq!(
            activity.cover_sha256.as_deref(),
            Some(compute_bytes_sha256(b"cover-bytes-v1").as_str())
        );
        assert!(vault_root.join(&cover1_rel).is_file());

        let activity = vault
            .set_photo_activity_cover_from_bytes(&activity.id, "leaf_v2.webp", b"cover-bytes-v2")
            .expect("replace cover");
        let cover2_rel = activity.cover_relative_path.clone().expect("cover2 path");
        assert_ne!(cover1_rel, cover2_rel);
        assert!(!vault_root.join(&cover1_rel).exists());
        assert!(vault_root.join(&cover2_rel).is_file());
        assert_eq!(trash.trashed_paths().len(), 1);
        assert!(trash.trashed_paths()[0].ends_with("leaf_cover_v1.jpg"));

        let activity = vault
            .clear_photo_activity_cover(&activity.id)
            .expect("clear cover");
        assert!(activity.cover_relative_path.is_none());
        assert!(activity.cover_sha256.is_none());
        assert_eq!(trash.trashed_paths().len(), 2);

        // Manual photo counts & negative validation.
        assert!(matches!(
            vault.set_photo_count(&activity.id, &mia.id, -1),
            Err(VaultError::Validation(_))
        ));
        let mia_row = vault
            .set_photo_count(&activity.id, &mia.id, 4)
            .expect("set mia count");
        assert_eq!(mia_row.photo_count, 4);
        assert!(mia_row.is_photographed);

        // Updating roster preserves existing manual counts for kept students, initializes new ones at 0.
        let zoe = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Zoe Lin".to_string(),
                short_name: "Zoe".to_string(),
                ..Default::default()
            })
            .expect("zoe");
        let updated_roster = vault
            .update_activity_roster(&activity.id, &[mia.id.clone(), zoe.id.clone()])
            .expect("update roster");
        assert_eq!(updated_roster.len(), 2);
        let mia_after = updated_roster
            .iter()
            .find(|r| r.student_id == mia.id)
            .expect("mia kept");
        assert_eq!(mia_after.photo_count, 4);
        let zoe_after = updated_roster
            .iter()
            .find(|r| r.student_id == zoe.id)
            .expect("zoe added");
        assert_eq!(zoe_after.photo_count, 0);
        assert!(!zoe_after.is_photographed);

        // Activity & semester coverage summaries reflect manual counts.
        let cov = vault
            .get_activity_coverage(&activity.id)
            .expect("activity coverage");
        assert_eq!(cov.rostered_count, 2);
        assert_eq!(cov.photographed_count, 1);
        assert_eq!(cov.total_photo_count, 4);
        assert_eq!(cov.unphotographed_student_ids, vec![zoe.id.clone()]);

        let sem_cov = vault
            .get_semester_coverage(&class.id, &sem.id)
            .expect("semester coverage");
        let mia_sem = sem_cov.iter().find(|e| e.student_id == mia.id).expect("mia sem");
        assert_eq!(mia_sem.rostered_activity_count, 1);
        assert_eq!(mia_sem.photographed_activity_count, 1);
        assert_eq!(mia_sem.total_photo_count, 4);
        assert_eq!(mia_sem.art_photographed_count, 1);
        assert_eq!(mia_sem.english_photographed_count, 0);
    }

    #[test]
    fn photo_activities_overview_uses_first_available_photo_as_fallback_cover() {
        use crate::vault::ImportClassroomPhotoBytesInput;

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let trash = Arc::new(FakeTrashAdapter::default());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(trash);

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                academic_year: Some("2026-27".to_string()),
                ..Default::default()
            })
            .expect("class");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                start_date: Some("2026-09-01".to_string()),
                end_date: Some("2027-01-31".to_string()),
            })
            .expect("semester");
        let activity = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Fruit Tasting".to_string(),
                activity_date: "2026-10-12".to_string(),
                description: None,
                category: Some(ActivityCategory::Ib),
            })
            .expect("activity");

        let overview_empty = vault
            .get_photo_activities_overview(PhotoActivitiesOverviewInput {
                class_id: class.id.clone(),
                preferred_semester_id: Some(sem.id.clone()),
                ..Default::default()
            })
            .expect("overview empty");
        assert_eq!(overview_empty.activities.len(), 1);
        assert_eq!(overview_empty.activities[0].activity.cover_relative_path, None);
        assert_eq!(overview_empty.activities[0].fallback_cover_relative_path, None);

        // Import two photos with explicit captured_at so photo_first sorts before photo_second.
        let photo_second = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "second.jpg".to_string(),
                bytes: b"second-photo-bytes".to_vec(),
                activity_id: Some(activity.id.clone()),
                captured_at: Some("2026-10-12T10:05:00Z".to_string()),
            })
            .expect("photo_second");
        let photo_first = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "first.jpg".to_string(),
                bytes: b"first-photo-bytes".to_vec(),
                activity_id: Some(activity.id.clone()),
                captured_at: Some("2026-10-12T10:00:00Z".to_string()),
            })
            .expect("photo_first");

        let overview_fallback = vault
            .get_photo_activities_overview(PhotoActivitiesOverviewInput {
                class_id: class.id.clone(),
                preferred_semester_id: Some(sem.id.clone()),
                ..Default::default()
            })
            .expect("overview fallback");
        assert_eq!(
            overview_fallback.activities[0]
                .fallback_cover_relative_path
                .as_deref(),
            Some(photo_first.relative_path.as_str())
        );

        // Choosing an explicit cover suppresses the fallback path.
        vault
            .set_photo_activity_cover_from_bytes(&activity.id, "explicit.jpg", b"explicit-cover")
            .expect("set explicit cover");
        let overview_explicit = vault
            .get_photo_activities_overview(PhotoActivitiesOverviewInput {
                class_id: class.id.clone(),
                preferred_semester_id: Some(sem.id.clone()),
                ..Default::default()
            })
            .expect("overview explicit");
        assert!(overview_explicit.activities[0]
            .activity
            .cover_relative_path
            .is_some());
        assert_eq!(
            overview_explicit.activities[0].fallback_cover_relative_path,
            None
        );

        // Clearing the explicit cover falls back to the first available photo again.
        vault
            .clear_photo_activity_cover(&activity.id)
            .expect("clear cover");
        // Removing the first photo's file on disk (offloaded) skips to the second photo.
        fs::remove_file(vault_root.join(&photo_first.relative_path)).expect("remove first file");
        let overview_after_offload = vault
            .get_photo_activities_overview(PhotoActivitiesOverviewInput {
                class_id: class.id.clone(),
                preferred_semester_id: Some(sem.id.clone()),
                ..Default::default()
            })
            .expect("overview after offload");
        assert_eq!(
            overview_after_offload.activities[0]
                .fallback_cover_relative_path
                .as_deref(),
            Some(photo_second.relative_path.as_str())
        );

        // Marking the remaining photo pruned leaves no fallback cover.
        vault
            .conn
            .execute(
                "UPDATE classroom_photos SET file_pruned = 1 WHERE id = ?1",
                params![photo_second.id],
            )
            .expect("mark pruned");
        let overview_pruned = vault
            .get_photo_activities_overview(PhotoActivitiesOverviewInput {
                class_id: class.id,
                preferred_semester_id: Some(sem.id),
                ..Default::default()
            })
            .expect("overview pruned");
        assert_eq!(overview_pruned.activities[0].fallback_cover_relative_path, None);
    }
}
