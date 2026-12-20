use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::classroom_roster::normalize_optional_text;
use crate::vault::photo_coverage::activities::load_photo_activity_in_conn;
use crate::vault::photo_coverage::tags_and_reports::{
    insert_photo_report_notice_in_tx, PhotoTagSource,
};
use crate::vault::sync::{compute_bytes_sha256, compute_file_sha256};
use crate::vault::{ClassroomMediaTarget, Vault, VaultError};

/// Availability state of a **Classroom Photo**'s backing image file on this device (`ADR-0020`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PhotoFileState {
    /// Local image file exists on disk inside `<vault>/classroom_photos/photos/`.
    #[default]
    Available,
    /// `file_pruned == false` in `vault.db`, but the local image file is absent on disk
    /// (for example, offloaded on iPhone for an archived **Semester** or not yet synced).
    Offloaded,
    /// `file_pruned == true` in `vault.db`: intentionally pruned Vault-wide after external archive.
    Pruned,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClassroomPhoto {
    pub id: String,
    pub activity_id: Option<String>,
    pub relative_path: String,
    pub content_sha256: String,
    pub size_bytes: i64,
    pub original_filename: String,
    pub captured_at: Option<String>,
    pub file_pruned: bool,
    pub file_state: PhotoFileState,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ImportClassroomPhotoInput {
    pub source_path: PathBuf,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub activity_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub captured_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ImportClassroomPhotoBytesInput {
    pub filename: String,
    pub bytes: Vec<u8>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub activity_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub captured_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MoveClassroomPhotoResult {
    pub photo: ClassroomPhoto,
    #[serde(default)]
    pub skipped_as_duplicate: bool,
    pub retained_tag_student_ids: Vec<String>,
    pub demoted_tag_student_ids: Vec<String>,
    pub removed_tag_student_ids: Vec<String>,
    pub dropped_selection_student_ids: Vec<String>,
    pub reset_done_student_ids: Vec<String>,
    pub notice_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DeleteClassroomPhotoResult {
    pub dropped_selection_student_ids: Vec<String>,
    pub reset_done_student_ids: Vec<String>,
    pub notice_id: Option<String>,
    pub trashed_file: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SkippedClassroomPhotoImport {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ImportClassroomPhotosResult {
    pub imported: Vec<ClassroomPhoto>,
    pub skipped: Vec<SkippedClassroomPhotoImport>,
}

const SUPPORTED_CLASSROOM_PHOTO_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp", "tif", "tiff",
];

fn is_supported_photo_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .is_some_and(|ext| SUPPORTED_CLASSROOM_PHOTO_EXTS.contains(&ext.as_str()))
}

pub(crate) fn compute_photo_file_state(
    vault_root: &Path,
    relative_path: &str,
    file_pruned: bool,
) -> PhotoFileState {
    if file_pruned {
        return PhotoFileState::Pruned;
    }
    if crate::vault::blob_store::resolve_existing_contained_file(
        vault_root,
        crate::vault::blob_store::VaultPathScope::ClassroomPhoto,
        relative_path,
    )
    .is_some()
    {
        PhotoFileState::Available
    } else {
        PhotoFileState::Offloaded
    }
}

pub(super) fn map_classroom_photo_row(
    vault_root: &Path,
    row: &Row<'_>,
) -> rusqlite::Result<ClassroomPhoto> {
    let relative_path: String = row.get(2)?;
    let file_pruned: bool = row.get::<_, i64>(7)? != 0;
    let file_state = compute_photo_file_state(vault_root, &relative_path, file_pruned);
    Ok(ClassroomPhoto {
        id: row.get(0)?,
        activity_id: row.get(1)?,
        relative_path,
        content_sha256: row.get(3)?,
        size_bytes: row.get(4)?,
        original_filename: row.get(5)?,
        captured_at: row.get(6)?,
        file_pruned,
        file_state,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub(super) fn load_classroom_photo_in_conn(
    conn: &rusqlite::Connection,
    vault_root: &Path,
    photo_id: &str,
) -> Result<ClassroomPhoto, VaultError> {
    conn.query_row(
        "SELECT id, activity_id, relative_path, content_sha256, size_bytes,
                original_filename, captured_at, file_pruned, created_at, updated_at
         FROM classroom_photos
         WHERE id = ?1",
        params![photo_id],
        |row| map_classroom_photo_row(vault_root, row),
    )
    .optional()?
    .ok_or_else(|| VaultError::NotFound(format!("Classroom photo not found: {photo_id}")))
}

fn find_duplicate_photo_id_in_activity(
    conn: &rusqlite::Connection,
    activity_id: &str,
    content_sha256: &str,
    exclude_photo_id: Option<&str>,
) -> Result<Option<String>, VaultError> {
    let existing = match exclude_photo_id {
        Some(exclude_id) => conn
            .query_row(
                "SELECT id
                 FROM classroom_photos
                 WHERE activity_id = ?1
                   AND content_sha256 = ?2
                   AND id != ?3
                 LIMIT 1",
                params![activity_id, content_sha256, exclude_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?,
        None => conn
            .query_row(
                "SELECT id
                 FROM classroom_photos
                 WHERE activity_id = ?1
                   AND content_sha256 = ?2
                 LIMIT 1",
                params![activity_id, content_sha256],
                |row| row.get::<_, String>(0),
            )
            .optional()?,
    };
    Ok(existing)
}

impl Vault {
    /// Copies and SHA-256-verifies a photo file into `classroom_photos/photos/<photo_id>/<file>`
    /// attached to a **Photo Activity** or left **Unassigned** (`activity_id: None`).
    ///
    /// Rejects with [`VaultError::DuplicatePhotoInActivity`] when `activity_id` is `Some` and the
    /// target **Photo Activity** already contains a photo with the same SHA-256 content.
    pub fn import_classroom_photo_from_file(
        &mut self,
        input: ImportClassroomPhotoInput,
    ) -> Result<ClassroomPhoto, VaultError> {
        if let Some(ref act_id) = input.activity_id {
            let _ = self.get_photo_activity(act_id)?;
            let source_meta = fs::metadata(&input.source_path)
                .map_err(|_| VaultError::InvalidSourceFile(input.source_path.clone()))?;
            if !source_meta.is_file() {
                return Err(VaultError::InvalidSourceFile(input.source_path.clone()));
            }
            let sha256 = compute_file_sha256(&input.source_path)?;
            if let Some(existing_photo_id) =
                find_duplicate_photo_id_in_activity(&self.conn, act_id, &sha256, None)?
            {
                return Err(VaultError::DuplicatePhotoInActivity {
                    activity_id: act_id.clone(),
                    existing_photo_id,
                });
            }
        }
        let captured_at = normalize_optional_text(input.captured_at);
        let photo_id = Uuid::new_v4().to_string();
        let activity_id = input.activity_id;

        let (_media, photo) = self.copy_and_verify_classroom_media_with_rollback(
            &input.source_path,
            ClassroomMediaTarget::Photo {
                photo_id: photo_id.clone(),
            },
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "INSERT INTO classroom_photos (
                        id, activity_id, relative_path, content_sha256, size_bytes,
                        original_filename, captured_at, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        photo_id,
                        activity_id,
                        media.relative_path,
                        media.sha256,
                        media.size_bytes,
                        media.original_filename,
                        captured_at,
                        now,
                        now
                    ],
                )?;
                load_classroom_photo_in_conn(&vault.conn, &vault.root, &photo_id)
            })?;

        Ok(photo)
    }

    /// Writes and SHA-256-verifies photo bytes into `classroom_photos/photos/<photo_id>/<file>`
    /// attached to a **Photo Activity** or left **Unassigned** (`activity_id: None`).
    ///
    /// Rejects with [`VaultError::DuplicatePhotoInActivity`] when `activity_id` is `Some` and the
    /// target **Photo Activity** already contains a photo with the same SHA-256 content.
    pub fn import_classroom_photo_from_bytes(
        &mut self,
        input: ImportClassroomPhotoBytesInput,
    ) -> Result<ClassroomPhoto, VaultError> {
        if let Some(ref act_id) = input.activity_id {
            let _ = self.get_photo_activity(act_id)?;
            let sha256 = compute_bytes_sha256(&input.bytes);
            if let Some(existing_photo_id) =
                find_duplicate_photo_id_in_activity(&self.conn, act_id, &sha256, None)?
            {
                return Err(VaultError::DuplicatePhotoInActivity {
                    activity_id: act_id.clone(),
                    existing_photo_id,
                });
            }
        }
        let captured_at = normalize_optional_text(input.captured_at);
        let photo_id = Uuid::new_v4().to_string();
        let activity_id = input.activity_id;
        let target = ClassroomMediaTarget::Photo {
            photo_id: photo_id.clone(),
        };

        let (_media, photo) = self.write_and_verify_classroom_media_bytes_with_rollback(
            &input.filename,
            &input.bytes,
            target,
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "INSERT INTO classroom_photos (
                        id, activity_id, relative_path, content_sha256, size_bytes,
                        original_filename, captured_at, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        photo_id,
                        activity_id,
                        media.relative_path,
                        media.sha256,
                        media.size_bytes,
                        media.original_filename,
                        captured_at,
                        now,
                        now
                    ],
                )?;
                load_classroom_photo_in_conn(&vault.conn, &vault.root, &photo_id)
            },
        )?;

        Ok(photo)
    }

    pub fn get_classroom_photo(&self, photo_id: &str) -> Result<ClassroomPhoto, VaultError> {
        load_classroom_photo_in_conn(&self.conn, &self.root, photo_id)
    }

    pub fn list_classroom_photos_for_activity(
        &self,
        activity_id: &str,
    ) -> Result<Vec<ClassroomPhoto>, VaultError> {
        let _ = self.get_photo_activity(activity_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, activity_id, relative_path, content_sha256, size_bytes,
                    original_filename, captured_at, file_pruned, created_at, updated_at
             FROM classroom_photos
             WHERE activity_id = ?1
             ORDER BY COALESCE(captured_at, created_at) ASC, created_at ASC, id ASC",
        )?;
        let vault_root = self.root.as_path();
        let rows = stmt.query_map(params![activity_id], |row| {
            map_classroom_photo_row(vault_root, row)
        })?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn list_unassigned_classroom_photos(&self) -> Result<Vec<ClassroomPhoto>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, activity_id, relative_path, content_sha256, size_bytes,
                    original_filename, captured_at, file_pruned, created_at, updated_at
             FROM classroom_photos
             WHERE activity_id IS NULL
             ORDER BY COALESCE(captured_at, created_at) DESC, created_at DESC, id ASC",
        )?;
        let vault_root = self.root.as_path();
        let rows = stmt.query_map([], |row| map_classroom_photo_row(vault_root, row))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn classroom_photo_absolute_path(&self, photo: &ClassroomPhoto) -> PathBuf {
        self.root.join(Path::new(&photo.relative_path))
    }

    /// Moves a **Classroom Photo** to another **Photo Activity** or to **Unassigned** (`None`):
    /// - Leaves the photo file completely untouched on disk.
    /// - When moving to another activity: retains tags for students on the destination roster
    ///   (demoting face-bound tags to `was a face tag` and clearing face boxes) and drops tags for
    ///   students not on the destination roster.
    /// - When moving to **Unassigned**: clears all tags on the photo.
    /// - Clears activity-scoped face rejections and dismissals on the photo.
    /// - Drops any prior **Photo Report Selections**, resets affected **Done** sign-offs, and
    ///   writes a dismissible report notice.
    pub fn move_classroom_photo(
        &mut self,
        photo_id: &str,
        destination_activity_id: Option<&str>,
    ) -> Result<MoveClassroomPhotoResult, VaultError> {
        let existing = self.get_classroom_photo(photo_id)?;
        if existing.activity_id.as_deref() == destination_activity_id {
            return Ok(MoveClassroomPhotoResult {
                photo: existing,
                skipped_as_duplicate: false,
                retained_tag_student_ids: Vec::new(),
                demoted_tag_student_ids: Vec::new(),
                removed_tag_student_ids: Vec::new(),
                dropped_selection_student_ids: Vec::new(),
                reset_done_student_ids: Vec::new(),
                notice_id: None,
            });
        }

        let dest_activity = match destination_activity_id {
            Some(dest_id) => Some(self.get_photo_activity(dest_id)?),
            None => None,
        };
        if let Some(ref dest) = dest_activity {
            if find_duplicate_photo_id_in_activity(
                &self.conn,
                &dest.id,
                &existing.content_sha256,
                Some(&existing.id),
            )?
            .is_some()
            {
                return Ok(MoveClassroomPhotoResult {
                    photo: existing,
                    skipped_as_duplicate: true,
                    retained_tag_student_ids: Vec::new(),
                    demoted_tag_student_ids: Vec::new(),
                    removed_tag_student_ids: Vec::new(),
                    dropped_selection_student_ids: Vec::new(),
                    reset_done_student_ids: Vec::new(),
                    notice_id: None,
                });
            }
        }
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Update assignment without touching the managed file on disk.
        tx.execute(
            "UPDATE classroom_photos
             SET activity_id = ?2, updated_at = ?3
             WHERE id = ?1",
            params![photo_id, destination_activity_id, now],
        )?;

        // Reconcile existing tags against destination roster.
        let mut tags_stmt = tx.prepare(
            "SELECT student_id, source, face_box_x IS NOT NULL
             FROM photo_tags
             WHERE photo_id = ?1
             ORDER BY student_id ASC",
        )?;
        let existing_tags: Vec<(String, String, bool)> = tags_stmt
            .query_map(params![photo_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? != 0,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(tags_stmt);

        let mut retained_tag_student_ids = Vec::new();
        let mut demoted_tag_student_ids = Vec::new();
        let mut removed_tag_student_ids = Vec::new();

        if let Some(ref dest) = dest_activity {
            let mut roster_stmt = tx.prepare(
                "SELECT student_id FROM activity_rosters WHERE activity_id = ?1",
            )?;
            let dest_roster: HashSet<String> = roster_stmt
                .query_map(params![dest.id], |row| row.get::<_, String>(0))?
                .collect::<Result<HashSet<_>, _>>()?;
            drop(roster_stmt);

            for (student_id, source_raw, has_face_box) in existing_tags {
                if dest_roster.contains(&student_id) {
                    retained_tag_student_ids.push(student_id.clone());
                    let source = PhotoTagSource::from_db(&source_raw)?;
                    if source.is_face_bound() || has_face_box {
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
                        demoted_tag_student_ids.push(student_id);
                    }
                } else {
                    tx.execute(
                        "DELETE FROM photo_tags WHERE photo_id = ?1 AND student_id = ?2",
                        params![photo_id, student_id],
                    )?;
                    removed_tag_student_ids.push(student_id);
                }
            }
        } else {
            for (student_id, _, _) in existing_tags {
                tx.execute(
                    "DELETE FROM photo_tags WHERE photo_id = ?1 AND student_id = ?2",
                    params![photo_id, student_id],
                )?;
                removed_tag_student_ids.push(student_id);
            }
        }

        // Clear activity-scoped face state.
        tx.execute(
            "DELETE FROM face_rejections WHERE photo_id = ?1",
            params![photo_id],
        )?;
        tx.execute(
            "DELETE FROM face_dismissals WHERE photo_id = ?1",
            params![photo_id],
        )?;

        // Drop prior report selections, reset affected Done sign-offs, and write a dismissible notice.
        let dest_label = match dest_activity {
            Some(ref d) => format!("'{}'", d.name),
            None => "Unassigned".to_string(),
        };
        let (dropped_selection_student_ids, reset_done_student_ids, notice_id) =
            clear_photo_report_selections_in_tx(
                &tx,
                photo_id,
                existing.activity_id.as_deref(),
                &now,
                |old_activity_name, names| {
                    format!(
                        "Moved '{}' from '{}' to {} (removed photo report selection(s) for {}).",
                        existing.original_filename, old_activity_name, dest_label, names
                    )
                },
            )?;

        let updated = load_classroom_photo_in_conn(&tx, &self.root, photo_id)?;
        tx.commit()?;

        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            cache.reset_photo_after_activity_change(photo_id, updated.activity_id.is_none())?;
        }

        Ok(MoveClassroomPhotoResult {
            photo: updated,
            skipped_as_duplicate: false,
            retained_tag_student_ids,
            demoted_tag_student_ids,
            removed_tag_student_ids,
            dropped_selection_student_ids,
            reset_done_student_ids,
            notice_id,
        })
    }

    /// Deletes a **Classroom Photo** from the **Vault**, cleaning up affected report selections /
    /// **Done** sign-offs (with a dismissible notice) and routing the managed photo file through
    /// [`TrashAdapter`] after commit.
    pub fn delete_classroom_photo(
        &mut self,
        photo_id: &str,
    ) -> Result<DeleteClassroomPhotoResult, VaultError> {
        let existing = self.get_classroom_photo(photo_id)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let (dropped_selection_student_ids, reset_done_student_ids, notice_id) =
            clear_photo_report_selections_in_tx(
                &tx,
                photo_id,
                existing.activity_id.as_deref(),
                &now,
                |old_activity_name, names| {
                    format!(
                        "Deleted photo '{}' from '{}' (removed photo report selection(s) for {}).",
                        existing.original_filename, old_activity_name, names
                    )
                },
            )?;

        // Collect students who held photo-backed `face_references` on this photo BEFORE
        // `ON DELETE CASCADE` removes them, so we can purge any student who ends up with zero
        // remaining references post-commit.
        let affected_ref_student_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT DISTINCT student_id FROM face_references WHERE photo_id = ?1",
            )?;
            let rows = stmt.query_map(params![photo_id], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        tx.execute("DELETE FROM classroom_photos WHERE id = ?1", params![photo_id])?;
        tx.commit()?;

        let trashed_file = self.delete_managed_classroom_media(&existing.relative_path)?;

        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let _ = cache.clear_photo_cache_entry(photo_id)?;
            for student_id in &affected_ref_student_ids {
                let remaining: i64 = self.conn.query_row(
                    "SELECT COUNT(*) FROM face_references WHERE student_id = ?1",
                    params![student_id],
                    |row| row.get(0),
                )?;
                if remaining == 0 {
                    let _ = cache.purge_student(student_id)?;
                }
            }
        }

        Ok(DeleteClassroomPhotoResult {
            dropped_selection_student_ids,
            reset_done_student_ids,
            notice_id,
            trashed_file,
        })
    }

    /// Batch-imports local image files into `classroom_photos/photos/` for an optional
    /// **Photo Activity** (or **Unassigned**), skipping unsupported or unreadable paths with
    /// structured reasons while importing every valid photo.
    pub fn import_classroom_photos_from_files(
        &mut self,
        source_paths: &[PathBuf],
        activity_id: Option<&str>,
    ) -> Result<ImportClassroomPhotosResult, VaultError> {
        if let Some(act_id) = activity_id {
            let _ = self.get_photo_activity(act_id)?;
        }

        let mut imported = Vec::new();
        let mut skipped = Vec::new();
        for path in source_paths {
            let display = path.to_string_lossy().into_owned();
            if !path.is_file() {
                skipped.push(SkippedClassroomPhotoImport {
                    path: display,
                    reason: "Not a readable file.".to_string(),
                });
                continue;
            }
            if !is_supported_photo_extension(path) {
                skipped.push(SkippedClassroomPhotoImport {
                    path: display,
                    reason: "Unsupported file type (expected an image).".to_string(),
                });
                continue;
            }
            match self.import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: path.clone(),
                activity_id: activity_id.map(str::to_string),
                captured_at: None,
            }) {
                Ok(photo) => imported.push(photo),
                Err(VaultError::DuplicatePhotoInActivity { .. }) => {
                    skipped.push(SkippedClassroomPhotoImport {
                        path: display,
                        reason: "Already in this Photo Activity.".to_string(),
                    })
                }
                Err(err) => skipped.push(SkippedClassroomPhotoImport {
                    path: display,
                    reason: err.to_string(),
                }),
            }
        }

        Ok(ImportClassroomPhotosResult { imported, skipped })
    }

    /// Batch-moves **Classroom Photos** to another **Photo Activity** or to **Unassigned** (`None`).
    pub fn move_classroom_photos(
        &mut self,
        photo_ids: &[String],
        destination_activity_id: Option<&str>,
    ) -> Result<Vec<MoveClassroomPhotoResult>, VaultError> {
        if let Some(dest_id) = destination_activity_id {
            let _ = self.get_photo_activity(dest_id)?;
        }
        let mut results = Vec::with_capacity(photo_ids.len());
        for photo_id in photo_ids {
            results.push(self.move_classroom_photo(photo_id, destination_activity_id)?);
        }
        Ok(results)
    }

    /// Batch-deletes **Classroom Photos**, routing each file through [`TrashAdapter`].
    pub fn delete_classroom_photos(
        &mut self,
        photo_ids: &[String],
    ) -> Result<Vec<DeleteClassroomPhotoResult>, VaultError> {
        let mut results = Vec::with_capacity(photo_ids.len());
        for photo_id in photo_ids {
            results.push(self.delete_classroom_photo(photo_id)?);
        }
        Ok(results)
    }
}

fn clear_photo_report_selections_in_tx<F>(
    tx: &rusqlite::Transaction<'_>,
    photo_id: &str,
    old_activity_id: Option<&str>,
    now: &str,
    build_notice_message: F,
) -> Result<(Vec<String>, Vec<String>, Option<String>), VaultError>
where
    F: FnOnce(&str, &str) -> String,
{
    let mut dropped_selection_student_ids = Vec::new();
    let mut reset_done_student_ids = Vec::new();
    let mut notice_id = None;

    if let Some(old_act_id) = old_activity_id {
        let old_activity = load_photo_activity_in_conn(tx, old_act_id)?;
        let mut sel_stmt = tx.prepare(
            "SELECT prs.student_id, s.short_name
             FROM photo_report_selections prs
             INNER JOIN students s ON s.id = prs.student_id
             WHERE prs.photo_id = ?1
             ORDER BY s.short_name COLLATE NOCASE ASC, prs.student_id ASC",
        )?;
        let affected: Vec<(String, String)> = sel_stmt
            .query_map(params![photo_id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(sel_stmt);

        if !affected.is_empty() {
            tx.execute(
                "DELETE FROM photo_report_selections WHERE photo_id = ?1",
                params![photo_id],
            )?;
            for (student_id, _) in &affected {
                dropped_selection_student_ids.push(student_id.clone());
                let cleared = tx.execute(
                    "DELETE FROM photo_report_done WHERE student_id = ?1 AND semester_id = ?2",
                    params![student_id, old_activity.semester_id],
                )?;
                if cleared > 0 {
                    reset_done_student_ids.push(student_id.clone());
                }
            }
            let names: Vec<&str> = affected.iter().map(|(_, n)| n.as_str()).collect();
            let message = build_notice_message(&old_activity.name, &names.join(", "));
            notice_id = Some(insert_photo_report_notice_in_tx(tx, &message, now)?);
        }
    }

    Ok((dropped_selection_student_ids, reset_done_student_ids, notice_id))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        CreateStudentInput, NormalizedFaceBox, PhotoReportStatus, PhotoTagSource,
        SelectPhotoForReportInput, UpsertPhotoTagInput,
    };

    #[test]
    fn non_destructive_activity_delete_photo_moves_and_trash_routed_photo_delete() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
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
                ..Default::default()
            })
            .expect("leo");
        let zoe = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Zoe Lin".to_string(),
                short_name: "Zoe".to_string(),
                ..Default::default()
            })
            .expect("zoe");

        let eng = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Phonics Circle".to_string(),
                activity_date: "2026-10-01".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("eng");
        let ib = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Magnet Lab".to_string(),
                activity_date: "2026-10-03".to_string(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("ib");
        let art = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Leaf Prints".to_string(),
                activity_date: "2026-10-05".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("art");
        // Put only Mia & Leo on `art` roster (exclude Zoe) so moving a photo from `eng` -> `art` drops Zoe's tag!
        vault
            .update_activity_roster(&art.id, &[mia.id.clone(), leo.id.clone()])
            .expect("narrow art roster");

        // Add cover to `ib` so we verify deleting `ib` trashes ONLY its cover and NEVER its classroom photos!
        let ib = vault
            .set_photo_activity_cover_from_bytes(&ib.id, "magnet_cover.jpg", b"cover-ib")
            .expect("set ib cover");
        let ib_cover_rel = ib.cover_relative_path.clone().expect("cover rel");

        let e1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "e1.jpg".to_string(),
                bytes: b"eng-photo-1".to_vec(),
                activity_id: Some(eng.id.clone()),
                captured_at: None,
            })
            .expect("e1");
        let e2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "e2.jpg".to_string(),
                bytes: b"eng-photo-2".to_vec(),
                activity_id: Some(eng.id.clone()),
                captured_at: None,
            })
            .expect("e2");
        let i1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "i1.jpg".to_string(),
                bytes: b"ib-photo-1".to_vec(),
                activity_id: Some(ib.id.clone()),
                captured_at: None,
            })
            .expect("i1");
        let i2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "i2.jpg".to_string(),
                bytes: b"ib-photo-2".to_vec(),
                activity_id: Some(ib.id.clone()),
                captured_at: None,
            })
            .expect("i2");

        // Tag e1 with: Mia (face chip + box), Leo (manual), Zoe (review queue + box).
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: e1.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::FaceChip,
                face_box: Some(NormalizedFaceBox::new(0.1, 0.2, 0.2, 0.25)),
            })
            .expect("tag mia e1");
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: e1.id.clone(),
                student_id: leo.id.clone(),
                source: PhotoTagSource::Manual,
                face_box: None,
            })
            .expect("tag leo e1");
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: e1.id.clone(),
                student_id: zoe.id.clone(),
                source: PhotoTagSource::ReviewQueue,
                face_box: Some(NormalizedFaceBox::new(0.5, 0.2, 0.2, 0.25)),
            })
            .expect("tag zoe e1");
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: i1.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::Backfill,
                face_box: Some(NormalizedFaceBox::new(0.2, 0.2, 0.2, 0.2)),
            })
            .expect("tag mia i1");

        // Make Mia's semester report Ready (2 eng + 2 ib) and sign off Done!
        for pid in [&e1.id, &e2.id, &i1.id, &i2.id] {
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: mia.id.clone(),
                    photo_id: pid.clone(),
                    confirm_fourth_photo: false,
                })
                .expect("select report photo");
        }
        vault
            .set_photo_report_done(&mia.id, &sem.id, true)
            .expect("mark mia done");

        // 1. Move e1 from `eng` -> `art`:
        //    - File on disk MUST remain completely untouched at the exact same relative path!
        //    - Mia (on art roster, face chip) retained & demoted to `was a face tag` with face_box cleared.
        //    - Leo (on art roster, manual) retained as `manual`.
        //    - Zoe (NOT on art roster) tag dropped.
        //    - Mia's prior report selection on e1 dropped, Done reset, dismissible notice written.
        let e1_abs = vault_root.join(&e1.relative_path);
        let moved = vault
            .move_classroom_photo(&e1.id, Some(&art.id))
            .expect("move e1 to art");
        assert_eq!(moved.photo.activity_id.as_deref(), Some(art.id.as_str()));
        assert_eq!(moved.photo.relative_path, e1.relative_path);
        assert!(e1_abs.is_file(), "moving photo must leave file untouched on disk");
        assert!(trash.trashed_paths().is_empty());
        assert_eq!(moved.demoted_tag_student_ids, vec![mia.id.clone()]);
        assert_eq!(moved.removed_tag_student_ids, vec![zoe.id.clone()]);
        assert_eq!(moved.dropped_selection_student_ids, vec![mia.id.clone()]);
        assert_eq!(moved.reset_done_student_ids, vec![mia.id.clone()]);
        let move_notice_id = moved.notice_id.clone().expect("move report notice");

        let e1_tags = vault.list_photo_tags_for_photo(&e1.id).expect("e1 tags");
        assert_eq!(e1_tags.len(), 2);
        let mia_e1_tag = e1_tags.iter().find(|t| t.student_id == mia.id).unwrap();
        assert_eq!(mia_e1_tag.source, PhotoTagSource::WasAFaceTag);
        assert!(mia_e1_tag.face_box.is_none());
        let leo_e1_tag = e1_tags.iter().find(|t| t.student_id == leo.id).unwrap();
        assert_eq!(leo_e1_tag.source, PhotoTagSource::Manual);

        let mia_rep_after_move = vault
            .get_student_semester_photo_report(&mia.id, &sem.id)
            .expect("mia rep after move");
        assert!(!mia_rep_after_move.is_done);
        assert_eq!(mia_rep_after_move.status, PhotoReportStatus::NotReady);
        assert_eq!(vault.list_photo_report_notices().expect("notices").len(), 1);
        assert!(vault.dismiss_photo_report_notice(&move_notice_id).expect("dismiss"));
        assert!(vault.list_photo_report_notices().expect("notices").is_empty());

        // Move e1 to Unassigned -> file untouched, all tags dropped.
        let unassigned_move = vault
            .move_classroom_photo(&e1.id, None)
            .expect("move e1 to unassigned");
        assert!(unassigned_move.photo.activity_id.is_none());
        assert!(e1_abs.is_file());
        assert!(vault.list_photo_tags_for_photo(&e1.id).expect("no tags").is_empty());

        // Re-ready & sign off Mia (using e2 + another eng photo + i1 + i2) to test non-destructive activity delete!
        let e3 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "e3.jpg".to_string(),
                bytes: b"eng-photo-3".to_vec(),
                activity_id: Some(eng.id.clone()),
                captured_at: None,
            })
            .expect("e3");
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: e3.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select e3");
        vault
            .set_photo_report_done(&mia.id, &sem.id, true)
            .expect("mark done before ib delete");

        // 2. Non-destructive delete of `ib` activity:
        //    - Moves i1 & i2 to Unassigned WITHOUT trashing i1/i2 files!
        //    - Trashes `ib`'s cover file via TrashAdapter.
        //    - Clears activity tags on i1/i2.
        //    - Drops affected report selections, resets Done, writes dismissible notice.
        let i1_abs = vault_root.join(&i1.relative_path);
        let i2_abs = vault_root.join(&i2.relative_path);
        let del_act = vault.delete_photo_activity(&ib.id).expect("delete ib");
        assert_eq!(del_act.unassigned_photo_count, 2);
        assert_eq!(del_act.cleared_tag_count, 1);
        assert_eq!(del_act.dropped_selection_count, 2);
        assert_eq!(del_act.reset_done_student_ids, vec![mia.id.clone()]);
        assert!(del_act.notice_id.is_some());
        assert!(i1_abs.is_file(), "deleting activity must NOT trash photo files");
        assert!(i2_abs.is_file(), "deleting activity must NOT trash photo files");
        assert!(!vault_root.join(&ib_cover_rel).exists(), "activity cover trashed");
        assert_eq!(trash.trashed_paths().len(), 1);
        assert!(trash.trashed_paths()[0].ends_with("magnet_cover.jpg"));
        assert!(vault.get_classroom_photo(&i1.id).unwrap().activity_id.is_none());
        assert!(vault.list_photo_tags_for_photo(&i1.id).unwrap().is_empty());
        let mia_rep_after_del = vault
            .get_student_semester_photo_report(&mia.id, &sem.id)
            .expect("mia rep after ib delete");
        assert!(!mia_rep_after_del.is_done);
        assert_eq!(mia_rep_after_del.activities.len(), 1);
        assert_eq!(vault.list_photo_report_notices().expect("notices").len(), 1);

        // 3. Deleting a Classroom Photo routes its file through TrashAdapter!
        let del_photo = vault.delete_classroom_photo(&i1.id).expect("delete i1");
        assert!(del_photo.trashed_file);
        assert!(!i1_abs.exists());
        assert_eq!(trash.trashed_paths().len(), 2);
        assert!(trash.trashed_paths().iter().any(|p| p.ends_with("i1.jpg")));
        assert!(matches!(
            vault.get_classroom_photo(&i1.id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn photo_file_state_reflects_available_offloaded_and_pruned_and_preserves_pruned_across_moves_and_deletes() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let trash = Arc::new(FakeTrashAdapter::default());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(trash);

        let class = vault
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
            .expect("sem");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                ..Default::default()
            })
            .expect("mia");
        let act1 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Leaf Prints".to_string(),
                activity_date: "2025-10-05".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("act1");
        let act2 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Story Time".to_string(),
                activity_date: "2025-10-08".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("act2");

        let p_avail = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "avail.jpg".to_string(),
                bytes: b"available-bytes".to_vec(),
                activity_id: Some(act1.id.clone()),
                captured_at: None,
            })
            .expect("p_avail");
        let p_offload = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "offload.jpg".to_string(),
                bytes: b"offload-bytes".to_vec(),
                activity_id: Some(act1.id.clone()),
                captured_at: None,
            })
            .expect("p_offload");
        let p_pruned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "pruned.jpg".to_string(),
                bytes: b"pruned-bytes".to_vec(),
                activity_id: Some(act1.id.clone()),
                captured_at: None,
            })
            .expect("p_pruned");

        // Freshly imported photos are Available.
        assert!(!p_avail.file_pruned);
        assert_eq!(p_avail.file_state, PhotoFileState::Available);

        // Simulate local offload on `p_offload` (unlink file, leave file_pruned = 0).
        std::fs::remove_file(vault.classroom_photo_absolute_path(&p_offload))
            .expect("unlink offloaded");
        // Simulate Vault-wide prune on `p_pruned` (file_pruned = 1 and file absent).
        vault
            .conn()
            .execute(
                "UPDATE classroom_photos SET file_pruned = 1 WHERE id = ?1",
                params![p_pruned.id],
            )
            .expect("mark pruned");
        std::fs::remove_file(vault.classroom_photo_absolute_path(&p_pruned))
            .expect("unlink pruned");

        // Verify read models: get_classroom_photo, list_classroom_photos_for_activity,
        // get_photo_activity_detail, and get_student_photo_report_picker.
        let loaded_avail = vault.get_classroom_photo(&p_avail.id).expect("get avail");
        let loaded_offload = vault
            .get_classroom_photo(&p_offload.id)
            .expect("get offload");
        let loaded_pruned = vault.get_classroom_photo(&p_pruned.id).expect("get pruned");

        assert_eq!(loaded_avail.file_state, PhotoFileState::Available);
        assert!(!loaded_avail.file_pruned);
        assert_eq!(loaded_offload.file_state, PhotoFileState::Offloaded);
        assert!(!loaded_offload.file_pruned);
        assert_eq!(loaded_pruned.file_state, PhotoFileState::Pruned);
        assert!(loaded_pruned.file_pruned);
        assert!(vault
            .resolve_classroom_photo_path(&p_pruned.id)
            .expect("resolve pruned")
            .is_none());

        let json_val = serde_json::to_value(&loaded_pruned).expect("serialize pruned");
        assert_eq!(json_val["filePruned"], serde_json::json!(true));
        assert_eq!(json_val["fileState"], serde_json::json!("pruned"));
        let json_offload = serde_json::to_value(&loaded_offload).expect("serialize offloaded");
        assert_eq!(json_offload["fileState"], serde_json::json!("offloaded"));

        let detail = vault.get_photo_activity_detail(&act1.id).expect("detail");
        assert_eq!(
            detail
                .photos
                .iter()
                .find(|p| p.id == p_avail.id)
                .unwrap()
                .file_state,
            PhotoFileState::Available
        );
        assert_eq!(
            detail
                .photos
                .iter()
                .find(|p| p.id == p_offload.id)
                .unwrap()
                .file_state,
            PhotoFileState::Offloaded
        );
        assert_eq!(
            detail
                .photos
                .iter()
                .find(|p| p.id == p_pruned.id)
                .unwrap()
                .file_state,
            PhotoFileState::Pruned
        );

        let picker = vault
            .get_student_photo_report_picker(&mia.id, &sem.id)
            .expect("picker");
        let picker_act1 = picker
            .activities
            .iter()
            .find(|a| a.activity.id == act1.id)
            .expect("picker act1");
        assert_eq!(
            picker_act1
                .photos
                .iter()
                .find(|p| p.photo.id == p_pruned.id)
                .unwrap()
                .photo
                .file_state,
            PhotoFileState::Pruned
        );

        // Move pruned photo `act1` -> `act2`: preserves `file_pruned = 1` and `PhotoFileState::Pruned`.
        let moved = vault
            .move_classroom_photo(&p_pruned.id, Some(&act2.id))
            .expect("move pruned to act2");
        assert!(moved.photo.file_pruned);
        assert_eq!(moved.photo.file_state, PhotoFileState::Pruned);
        assert_eq!(moved.photo.activity_id.as_deref(), Some(act2.id.as_str()));

        // Non-destructive delete of `act2` leaves `p_pruned` Unassigned with `file_pruned = 1`.
        vault
            .delete_photo_activity(&act2.id)
            .expect("delete act2");
        let unassigned = vault.list_unassigned_classroom_photos().expect("unassigned");
        let pruned_unassigned = unassigned
            .iter()
            .find(|p| p.id == p_pruned.id)
            .expect("pruned photo survived activity delete as unassigned");
        assert!(pruned_unassigned.file_pruned);
        assert_eq!(pruned_unassigned.file_state, PhotoFileState::Pruned);

        // Deleting a pruned photo row succeeds cleanly when its file is already absent on disk.
        let del = vault
            .delete_classroom_photo(&p_pruned.id)
            .expect("delete pruned photo row");
        assert!(!del.trashed_file);
        assert!(matches!(
            vault.get_classroom_photo(&p_pruned.id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn prevents_duplicate_photos_in_same_activity_on_import_and_move() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let src_dir = dir.path().join("Sources");
        std::fs::create_dir_all(&src_dir).expect("mkdir sources");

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
        let act_a = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Leaf Prints".to_string(),
                activity_date: "2026-10-05".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("act_a");
        let act_b = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Phonics Circle".to_string(),
                activity_date: "2026-10-06".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("act_b");

        let file_one = src_dir.join("leaf_1.jpg");
        let file_one_renamed = src_dir.join("leaf_1_copy.jpg");
        let file_two = src_dir.join("leaf_2.jpg");
        std::fs::write(&file_one, b"same-leaf-photo-bytes").expect("write file_one");
        std::fs::write(&file_one_renamed, b"same-leaf-photo-bytes").expect("write copy");
        std::fs::write(&file_two, b"distinct-leaf-photo-bytes").expect("write file_two");

        // 1. Single-file import into act_a succeeds, then identical bytes (even renamed) fails.
        let p1 = vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: file_one.clone(),
                activity_id: Some(act_a.id.clone()),
                captured_at: None,
            })
            .expect("first import");

        let dup_file_err = vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: file_one_renamed.clone(),
                activity_id: Some(act_a.id.clone()),
                captured_at: None,
            })
            .expect_err("duplicate file import in same activity must fail");
        assert!(matches!(
            dup_file_err,
            VaultError::DuplicatePhotoInActivity {
                ref activity_id,
                ref existing_photo_id
            } if activity_id == &act_a.id && existing_photo_id == &p1.id
        ));

        // 2. Bytes import with identical content into act_a also fails with DuplicatePhotoInActivity.
        let dup_bytes_err = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "from_bytes.jpg".to_string(),
                bytes: b"same-leaf-photo-bytes".to_vec(),
                activity_id: Some(act_a.id.clone()),
                captured_at: None,
            })
            .expect_err("duplicate bytes import in same activity must fail");
        assert!(matches!(
            dup_bytes_err,
            VaultError::DuplicatePhotoInActivity { .. }
        ));

        // 3. Same photo content IS allowed in a different activity (act_b) and in Unassigned (None).
        let p1_in_b = vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: file_one.clone(),
                activity_id: Some(act_b.id.clone()),
                captured_at: None,
            })
            .expect("same photo in different activity succeeds");
        assert_eq!(p1_in_b.activity_id.as_deref(), Some(act_b.id.as_str()));

        let u1 = vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: file_one.clone(),
                activity_id: None,
                captured_at: None,
            })
            .expect("same photo in Unassigned succeeds");
        let u2 = vault
            .import_classroom_photo_from_file(ImportClassroomPhotoInput {
                source_path: file_one_renamed.clone(),
                activity_id: None,
                captured_at: None,
            })
            .expect("second copy in Unassigned succeeds");

        // 4. Batch file import skips both already-present and within-batch duplicates.
        let batch = vault
            .import_classroom_photos_from_files(
                &[file_one.clone(), file_two.clone(), file_two.clone()],
                Some(&act_a.id),
            )
            .expect("batch import");
        assert_eq!(batch.imported.len(), 1);
        assert_eq!(batch.imported[0].original_filename, "leaf_2.jpg");
        assert_eq!(batch.skipped.len(), 2);
        assert!(batch
            .skipped
            .iter()
            .all(|s| s.reason == "Already in this Photo Activity."));

        // 5. Moving a photo into an activity that already has an identical copy is skipped
        //    non-destructively (source photo, tags, and report selections stay untouched).
        vault
            .upsert_photo_tag(UpsertPhotoTagInput {
                photo_id: p1_in_b.id.clone(),
                student_id: mia.id.clone(),
                source: PhotoTagSource::Manual,
                face_box: None,
            })
            .expect("tag p1_in_b");
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: p1_in_b.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select p1_in_b");

        let skipped_move = vault
            .move_classroom_photo(&p1_in_b.id, Some(&act_a.id))
            .expect("move duplicate returns skipped result");
        assert!(skipped_move.skipped_as_duplicate);
        assert_eq!(
            skipped_move.photo.activity_id.as_deref(),
            Some(act_b.id.as_str())
        );
        assert!(skipped_move.dropped_selection_student_ids.is_empty());
        assert!(skipped_move.removed_tag_student_ids.is_empty());
        assert_eq!(
            vault.get_classroom_photo(&p1_in_b.id).unwrap().activity_id.as_deref(),
            Some(act_b.id.as_str())
        );

        // 6. Batch move of two identical Unassigned photos into a fresh activity moves the first
        //    and skips the second as duplicate.
        let act_c = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Music Time".to_string(),
                activity_date: "2026-10-07".to_string(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("act_c");
        let batch_move = vault
            .move_classroom_photos(&[u1.id.clone(), u2.id.clone()], Some(&act_c.id))
            .expect("batch move");
        assert_eq!(batch_move.len(), 2);
        assert!(!batch_move[0].skipped_as_duplicate);
        assert_eq!(batch_move[0].photo.activity_id.as_deref(), Some(act_c.id.as_str()));
        assert!(batch_move[1].skipped_as_duplicate);
        assert_eq!(batch_move[1].photo.activity_id, None);
    }
}
