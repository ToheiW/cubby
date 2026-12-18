//! Classroom Storage accounting, Mac **Semester** archive export, Mac **Pruned Photo**
//! reclamation, and mobile **Offloaded Photo** safety guards (`ADR-0019`, `ADR-0020`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::vault::classroom_media::prune_empty_classroom_media_dirs;
use crate::vault::face_cache::sqlite_files_disk_size_bytes;
use crate::vault::photo_coverage::next_available_destination_path;
use crate::vault::sync::{
    validate_classroom_photo_relative_path, verify_ancestors_no_symlinks, ClassroomMediaKind,
    CLASSROOM_MEDIA_AVATARS_SUBDIR, CLASSROOM_MEDIA_COVERS_SUBDIR,
    CLASSROOM_MEDIA_ENROLMENTS_SUBDIR,
};
use crate::vault::{
    safe_name, ExportSemesterPhotoReportsInput, FaceCache, PhotoReportExportScope, Vault,
    VaultError, VAULT_ASSETS_DIRNAME, VAULT_CLASSROOM_PHOTOS_DIRNAME, VAULT_DB_FILENAME,
    VAULT_INBOX_DIRNAME,
};

/// Per-**Semester** storage and photo availability breakdown returned by
/// [`Vault::classroom_storage_summary`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SemesterStorageSummary {
    pub semester_id: String,
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub archived: bool,
    pub activity_count: usize,
    pub total_photo_count: usize,
    pub on_disk_photo_count: usize,
    pub offloaded_photo_count: usize,
    pub pruned_photo_count: usize,
    pub on_disk_bytes: u64,
    pub report_selected_photo_count: usize,
    pub report_selected_on_disk_bytes: u64,
}

/// Complete Classroom & Vault storage breakdown for Mac and iPhone Settings (`ADR-0020`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClassroomStorageSummary {
    pub semesters: Vec<SemesterStorageSummary>,
    pub unassigned_photo_count: usize,
    pub unassigned_bytes: u64,
    pub avatars_bytes: u64,
    pub covers_bytes: u64,
    pub enrolments_bytes: u64,
    pub assets_bytes: u64,
    pub inbox_bytes: u64,
    pub vault_db_bytes: u64,
    pub face_cache_bytes: u64,
    pub total_vault_bytes: u64,
}

/// Summary returned by [`Vault::export_semester_archive`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ExportSemesterArchiveResult {
    pub semester_id: String,
    pub semester_name: String,
    pub destination_dir: String,
    pub exported_photo_count: usize,
    pub exported_bytes: u64,
    pub exported_report_photo_count: usize,
    pub missing_filenames: Vec<String>,
    pub warnings: Vec<String>,
}

/// Scope for Mac **Pruned Photo** reclamation on an archived **Semester** (`ADR-0020`).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PruneSemesterScope {
    #[default]
    AllPhotos,
    KeepReportSelections,
}

/// Authoritative preview counts, byte sizes, and photo-backed `face_references` counts for
/// both prune scopes in [`Vault::preview_prune_semester_photos`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PruneSemesterPreview {
    pub semester_id: String,
    pub semester_name: String,
    pub archived: bool,
    pub all_photos_count: usize,
    pub all_photos_bytes: u64,
    pub all_photo_backed_face_reference_count: usize,
    pub unselected_photos_count: usize,
    pub unselected_photos_bytes: u64,
    pub unselected_photo_backed_face_reference_count: usize,
    pub report_selected_photo_count: usize,
    pub report_selected_on_disk_bytes: u64,
}

/// Summary returned by [`Vault::prune_semester_photos`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PruneSemesterPhotosResult {
    pub semester_id: String,
    pub scope: PruneSemesterScope,
    pub pruned_photo_count: usize,
    pub trashed_file_count: usize,
    pub bytes_reclaimed: u64,
    pub removed_face_reference_count: usize,
    pub purged_face_cache_count: usize,
    pub warnings: Vec<String>,
}

/// Reason why mobile local offloading is currently blocked (`ADR-0020`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum MobileOffloadBlockReason {
    NotPaired,
    UnpushedSyncOps,
    UnuploadedLocalPhotos,
}

/// Safety-guard verdict returned by [`Vault::check_mobile_offload_eligibility`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MobileOffloadEligibility {
    pub eligible: bool,
    pub reasons: Vec<MobileOffloadBlockReason>,
    pub unpushed_op_count: usize,
    pub unuploaded_photo_count: usize,
    pub message: Option<String>,
}

/// Summary returned by [`Vault::offload_archived_semester_photos`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct OffloadArchivedPhotosResult {
    pub offloaded_photo_count: usize,
    pub bytes_reclaimed: u64,
    pub skipped_missing_count: usize,
}

impl Vault {
    /// Computes the full Classroom & Vault disk-usage breakdown, automatically including the
    /// attached device-local `FaceCache` size when attached (or `0` when detached).
    pub fn classroom_storage_summary(&self) -> Result<ClassroomStorageSummary, VaultError> {
        let face_cache_path = match self.face_cache {
            Some(ref cache_arc) => {
                let cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
                Some(cache.db_path().to_path_buf())
            }
            None => None,
        };
        self.classroom_storage_summary_with_face_cache_path(face_cache_path.as_deref())
    }

    /// Computes the full Classroom & Vault disk-usage breakdown, measuring an optional explicit
    /// `face_cache_db_path` (`face_cache.db` + `-wal` + `-shm`) outside the **Vault**.
    pub fn classroom_storage_summary_with_face_cache_path(
        &self,
        face_cache_db_path: Option<&Path>,
    ) -> Result<ClassroomStorageSummary, VaultError> {
        let semesters_meta = self.list_semesters(true)?;

        // Precompute activity counts per semester.
        let mut activity_counts: HashMap<String, usize> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT semester_id, COUNT(*)
                 FROM photo_activities
                 GROUP BY semester_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (sem_id, count) = row?;
                activity_counts.insert(sem_id, count.max(0) as usize);
            }
        }

        // Precompute set of distinct photo_ids referenced in photo_report_selections.
        let mut report_selected_photo_ids: HashSet<String> = HashSet::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT DISTINCT photo_id FROM photo_report_selections")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for row in rows {
                report_selected_photo_ids.insert(row?);
            }
        }

        // Initialize per-semester accumulators.
        let mut sem_index: HashMap<String, usize> = HashMap::with_capacity(semesters_meta.len());
        let mut semesters: Vec<SemesterStorageSummary> = Vec::with_capacity(semesters_meta.len());
        for (idx, sem) in semesters_meta.into_iter().enumerate() {
            let activity_count = activity_counts.get(&sem.id).copied().unwrap_or(0);
            sem_index.insert(sem.id.clone(), idx);
            semesters.push(SemesterStorageSummary {
                semester_id: sem.id,
                name: sem.name,
                start_date: sem.start_date,
                end_date: sem.end_date,
                archived: sem.archived,
                activity_count,
                total_photo_count: 0,
                on_disk_photo_count: 0,
                offloaded_photo_count: 0,
                pruned_photo_count: 0,
                on_disk_bytes: 0,
                report_selected_photo_count: 0,
                report_selected_on_disk_bytes: 0,
            });
        }

        let mut unassigned_photo_count = 0usize;
        let mut unassigned_bytes = 0u64;

        // Scan all classroom_photos once, attributing each to its Semester or Unassigned.
        {
            let mut stmt = self.conn.prepare(
                "SELECT cp.id, cp.relative_path, cp.file_pruned, pa.semester_id
                 FROM classroom_photos cp
                 LEFT JOIN photo_activities pa ON pa.id = cp.activity_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? != 0,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?;
            for row in rows {
                let (photo_id, relative_path, file_pruned, semester_id) = row?;
                match semester_id.and_then(|sid| sem_index.get(&sid).copied()) {
                    Some(idx) => {
                        let entry = &mut semesters[idx];
                        entry.total_photo_count += 1;
                        let is_selected = report_selected_photo_ids.contains(&photo_id);
                        if is_selected {
                            entry.report_selected_photo_count += 1;
                        }
                        if file_pruned {
                            entry.pruned_photo_count += 1;
                        } else if let Some(file_len) =
                            photo_on_disk_bytes(&self.root, &relative_path)
                        {
                            entry.on_disk_photo_count += 1;
                            entry.on_disk_bytes = entry.on_disk_bytes.saturating_add(file_len);
                            if is_selected {
                                entry.report_selected_on_disk_bytes = entry
                                    .report_selected_on_disk_bytes
                                    .saturating_add(file_len);
                            }
                        } else {
                            entry.offloaded_photo_count += 1;
                        }
                    }
                    None => {
                        unassigned_photo_count += 1;
                        if !file_pruned {
                            if let Some(file_len) =
                                photo_on_disk_bytes(&self.root, &relative_path)
                            {
                                unassigned_bytes = unassigned_bytes.saturating_add(file_len);
                            }
                        }
                    }
                }
            }
        }

        let classroom_root = self.root.join(VAULT_CLASSROOM_PHOTOS_DIRNAME);
        let avatars_bytes =
            directory_regular_files_bytes(&classroom_root.join(CLASSROOM_MEDIA_AVATARS_SUBDIR))?;
        let covers_bytes =
            directory_regular_files_bytes(&classroom_root.join(CLASSROOM_MEDIA_COVERS_SUBDIR))?;
        let enrolments_bytes =
            directory_regular_files_bytes(&classroom_root.join(CLASSROOM_MEDIA_ENROLMENTS_SUBDIR))?;
        let assets_bytes = directory_regular_files_bytes(&self.root.join(VAULT_ASSETS_DIRNAME))?;
        let inbox_bytes = directory_regular_files_bytes(&self.root.join(VAULT_INBOX_DIRNAME))?;
        let vault_db_bytes = sqlite_files_disk_size_bytes(&self.root.join(VAULT_DB_FILENAME))?;
        let face_cache_bytes = match face_cache_db_path {
            Some(path) => FaceCache::disk_size_bytes_at(path)?,
            None => 0,
        };

        let semesters_on_disk_bytes: u64 = semesters
            .iter()
            .fold(0u64, |acc, s| acc.saturating_add(s.on_disk_bytes));
        let total_vault_bytes = semesters_on_disk_bytes
            .saturating_add(unassigned_bytes)
            .saturating_add(avatars_bytes)
            .saturating_add(covers_bytes)
            .saturating_add(enrolments_bytes)
            .saturating_add(assets_bytes)
            .saturating_add(inbox_bytes)
            .saturating_add(vault_db_bytes);

        Ok(ClassroomStorageSummary {
            semesters,
            unassigned_photo_count,
            unassigned_bytes,
            avatars_bytes,
            covers_bytes,
            enrolments_bytes,
            assets_bytes,
            inbox_bytes,
            vault_db_bytes,
            face_cache_bytes,
            total_vault_bytes,
        })
    }

    /// Exports all non-pruned photos in `semester_id` into
    /// `<destination_dir>/<Safe Semester Name>/<Safe Activity Name>/<original_filename>`
    /// (applying `-2`/`-3` per-activity collision suffixes and listing missing source files),
    /// and optionally exports **Semester Photo Reports** into `<Safe Semester Name>/Semester Reports/`.
    pub fn export_semester_archive(
        &self,
        semester_id: &str,
        destination_dir: &Path,
        include_semester_reports: bool,
    ) -> Result<ExportSemesterArchiveResult, VaultError> {
        if destination_dir.as_os_str().is_empty() {
            return Err(VaultError::Validation(
                "Destination folder is required for exporting a semester archive.".to_string(),
            ));
        }
        if destination_dir.exists() && !destination_dir.is_dir() {
            return Err(VaultError::Validation(format!(
                "Export destination is not a folder: '{}'",
                destination_dir.display()
            )));
        }

        let semester = self.get_semester(semester_id)?;
        let safe_semester = safe_name(&semester.name, "Semester");
        let semester_dest = destination_dir.join(&safe_semester);
        if semester_dest.exists() && !semester_dest.is_dir() {
            return Err(VaultError::Validation(format!(
                "Semester archive target is not a folder: '{}'",
                semester_dest.display()
            )));
        }
        fs::create_dir_all(&semester_dest)?;
        let canon_semester_dest = fs::canonicalize(&semester_dest)?;

        // Load all non-pruned photos in this semester ordered deterministically by activity & photo.
        let rows: Vec<(String, String, String, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT pa.id, pa.name, cp.id, cp.original_filename
                 FROM photo_activities pa
                 INNER JOIN classroom_photos cp ON cp.activity_id = pa.id
                 WHERE pa.semester_id = ?1
                   AND cp.file_pruned = 0
                 ORDER BY pa.activity_date ASC, pa.name COLLATE NOCASE ASC, pa.id ASC,
                          cp.created_at ASC, cp.id ASC",
            )?;
            let mapped = stmt.query_map(params![semester_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let mut exported_photo_count = 0usize;
        let mut exported_bytes = 0u64;
        let mut missing_filenames = Vec::new();
        let mut warnings = Vec::new();

        for (_activity_id, activity_name, photo_id, original_filename) in rows {
            let Some(source_path) = self.resolve_classroom_photo_path(&photo_id)? else {
                missing_filenames.push(original_filename.clone());
                warnings.push(format!(
                    "Missing photo '{original_filename}' from '{activity_name}'."
                ));
                continue;
            };
            let safe_activity = safe_name(&activity_name, "Activity");
            let activity_dir = canon_semester_dest.join(&safe_activity);
            fs::create_dir_all(&activity_dir)?;
            let target_path = next_available_destination_path(&activity_dir, &original_filename);
            let bytes_copied = fs::copy(&source_path, &target_path)?;
            exported_photo_count += 1;
            exported_bytes = exported_bytes.saturating_add(bytes_copied);
        }

        let mut exported_report_photo_count = 0usize;
        if include_semester_reports {
            let report_classes: Vec<(String, String)> = {
                let mut stmt = self.conn.prepare(
                    "SELECT DISTINCT c.id, c.name
                     FROM photo_report_selections prs
                     INNER JOIN classroom_photos cp ON cp.id = prs.photo_id
                     INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                     INNER JOIN classes c ON c.id = pa.class_id
                     INNER JOIN students s ON s.id = prs.student_id AND s.class_id = c.id
                     WHERE pa.semester_id = ?1
                       AND pa.category IS NOT NULL
                     ORDER BY c.name COLLATE NOCASE ASC, c.id ASC",
                )?;
                let mapped = stmt.query_map(params![semester_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                mapped.collect::<Result<Vec<_>, _>>()?
            };

            if !report_classes.is_empty() {
                let reports_root = canon_semester_dest.join("Semester Reports");
                let multi_class = report_classes.len() > 1;
                for (class_id, class_name) in report_classes {
                    let target_dir = if multi_class {
                        reports_root.join(safe_name(&class_name, "Class"))
                    } else {
                        reports_root.clone()
                    };
                    let report_res = self.export_semester_photo_reports(
                        ExportSemesterPhotoReportsInput {
                            class_id,
                            semester_id: semester_id.to_string(),
                            scope: PhotoReportExportScope::All,
                            approved_replacements: None,
                            destination_dir: target_dir.to_string_lossy().into_owned(),
                        },
                    )?;
                    exported_report_photo_count += report_res.total_copied_count;
                    for student_summary in report_res.student_summaries {
                        for missing in student_summary.missing_filenames {
                            missing_filenames.push(missing);
                        }
                        for warning in student_summary.warnings {
                            warnings.push(warning);
                        }
                    }
                }
            }
        }

        Ok(ExportSemesterArchiveResult {
            semester_id: semester.id,
            semester_name: semester.name,
            destination_dir: canon_semester_dest.to_string_lossy().into_owned(),
            exported_photo_count,
            exported_bytes,
            exported_report_photo_count,
            missing_filenames,
            warnings,
        })
    }

    /// Computes exact target photo counts, on-disk reclaimable bytes, and photo-backed
    /// `face_references` counts for both prune scopes on `semester_id`.
    pub fn preview_prune_semester_photos(
        &self,
        semester_id: &str,
    ) -> Result<PruneSemesterPreview, VaultError> {
        let semester = self.get_semester(semester_id)?;

        let mut report_selected_photo_ids: HashSet<String> = HashSet::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT DISTINCT photo_id FROM photo_report_selections")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for row in rows {
                report_selected_photo_ids.insert(row?);
            }
        }

        let mut photo_ref_counts: HashMap<String, usize> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT photo_id, COUNT(*)
                 FROM face_references
                 WHERE photo_id IS NOT NULL AND enrolment_relative_path IS NULL
                 GROUP BY photo_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (photo_id, count) = row?;
                photo_ref_counts.insert(photo_id, count.max(0) as usize);
            }
        }

        let mut all_photos_count = 0usize;
        let mut all_photos_bytes = 0u64;
        let mut all_photo_backed_face_reference_count = 0usize;
        let mut unselected_photos_count = 0usize;
        let mut unselected_photos_bytes = 0u64;
        let mut unselected_photo_backed_face_reference_count = 0usize;
        let mut report_selected_photo_count = 0usize;
        let mut report_selected_on_disk_bytes = 0u64;

        {
            let mut stmt = self.conn.prepare(
                "SELECT cp.id, cp.relative_path
                 FROM classroom_photos cp
                 INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                 WHERE pa.semester_id = ?1
                   AND cp.file_pruned = 0",
            )?;
            let rows = stmt.query_map(params![semester_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (photo_id, rel_path) = row?;
                let bytes = photo_on_disk_bytes(&self.root, &rel_path).unwrap_or(0);
                let ref_count = photo_ref_counts.get(&photo_id).copied().unwrap_or(0);
                let is_selected = report_selected_photo_ids.contains(&photo_id);

                all_photos_count += 1;
                all_photos_bytes = all_photos_bytes.saturating_add(bytes);
                all_photo_backed_face_reference_count += ref_count;

                if is_selected {
                    report_selected_photo_count += 1;
                    report_selected_on_disk_bytes =
                        report_selected_on_disk_bytes.saturating_add(bytes);
                } else {
                    unselected_photos_count += 1;
                    unselected_photos_bytes = unselected_photos_bytes.saturating_add(bytes);
                    unselected_photo_backed_face_reference_count += ref_count;
                }
            }
        }

        Ok(PruneSemesterPreview {
            semester_id: semester.id,
            semester_name: semester.name,
            archived: semester.archived,
            all_photos_count,
            all_photos_bytes,
            all_photo_backed_face_reference_count,
            unselected_photos_count,
            unselected_photos_bytes,
            unselected_photo_backed_face_reference_count,
            report_selected_photo_count,
            report_selected_on_disk_bytes,
        })
    }

    /// Prunes raw image files for an archived **Semester** on Mac (`ADR-0020`), moving pruned
    /// files to reversible Trash, marking `classroom_photos.file_pruned = 1` with bumped
    /// `updated_at` so HLC sync replicates the tombstone, deleting only photo-backed
    /// `face_references` for pruned photos, and purging their entries from the attached `FaceCache`.
    pub fn prune_semester_photos(
        &mut self,
        semester_id: &str,
        scope: PruneSemesterScope,
    ) -> Result<PruneSemesterPhotosResult, VaultError> {
        let semester = self.get_semester(semester_id)?;
        if !semester.archived {
            return Err(VaultError::Validation(format!(
                "Cannot prune photos for active semester '{}'. Archive the semester first.",
                semester.name
            )));
        }

        // Select target non-pruned photos in this semester's activities (never matching Unassigned).
        let targets: Vec<(String, String, String)> = {
            let sql = match scope {
                PruneSemesterScope::AllPhotos => {
                    "SELECT cp.id, cp.relative_path, cp.original_filename
                     FROM classroom_photos cp
                     INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                     WHERE pa.semester_id = ?1
                       AND cp.file_pruned = 0
                     ORDER BY cp.created_at ASC, cp.id ASC"
                }
                PruneSemesterScope::KeepReportSelections => {
                    "SELECT cp.id, cp.relative_path, cp.original_filename
                     FROM classroom_photos cp
                     INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                     WHERE pa.semester_id = ?1
                       AND cp.file_pruned = 0
                       AND NOT EXISTS (
                           SELECT 1
                           FROM photo_report_selections prs
                           WHERE prs.photo_id = cp.id
                       )
                     ORDER BY cp.created_at ASC, cp.id ASC"
                }
            };
            let mut stmt = self.conn.prepare(sql)?;
            let rows = stmt.query_map(params![semester_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        if targets.is_empty() {
            return Ok(PruneSemesterPhotosResult {
                semester_id: semester.id,
                scope,
                pruned_photo_count: 0,
                trashed_file_count: 0,
                bytes_reclaimed: 0,
                removed_face_reference_count: 0,
                purged_face_cache_count: 0,
                warnings: Vec::new(),
            });
        }

        // Pre-measure existing on-disk bytes for each target before trashing.
        let mut existing_rel_paths: Vec<String> = Vec::new();
        let mut expected_reclaimed_bytes = 0u64;
        let mut warnings = Vec::new();
        for (_photo_id, rel_path, original_filename) in &targets {
            match photo_on_disk_bytes(&self.root, rel_path) {
                Some(len) => {
                    existing_rel_paths.push(rel_path.clone());
                    expected_reclaimed_bytes = expected_reclaimed_bytes.saturating_add(len);
                }
                None => {
                    warnings.push(format!(
                        "Photo '{original_filename}' was already missing on disk and was marked pruned."
                    ));
                }
            }
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let mut pruned_photo_ids: Vec<String> = Vec::with_capacity(targets.len());
        let mut removed_face_reference_count = 0usize;
        let mut affected_ref_student_ids: HashSet<String> = HashSet::new();

        for (photo_id, _rel_path, _original_filename) in &targets {
            let updated = tx.execute(
                "UPDATE classroom_photos
                 SET file_pruned = 1, updated_at = ?2
                 WHERE id = ?1 AND file_pruned = 0",
                params![photo_id, now],
            )?;
            if updated > 0 {
                pruned_photo_ids.push(photo_id.clone());
            }

            // Record any students who held photo-backed references on this photo before deleting.
            {
                let mut stmt = tx.prepare(
                    "SELECT DISTINCT student_id
                     FROM face_references
                     WHERE photo_id = ?1 AND enrolment_relative_path IS NULL",
                )?;
                let student_rows = stmt.query_map(params![photo_id], |row| row.get::<_, String>(0))?;
                for student_id in student_rows {
                    affected_ref_student_ids.insert(student_id?);
                }
            }

            // Delete ONLY photo-backed face_references (never enrolment portraits).
            removed_face_reference_count += tx.execute(
                "DELETE FROM face_references
                 WHERE photo_id = ?1 AND enrolment_relative_path IS NULL",
                params![photo_id],
            )?;
        }

        tx.commit()?;

        // Purge pruned photos from the attached device-local FaceCache immediately after commit
        // (preserving enrolment embeddings) so cache cleanup runs even if TrashAdapter fails.
        let mut purged_face_cache_count = 0usize;
        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let purge = cache.purge_photos(&pruned_photo_ids)?;
            purged_face_cache_count =
                purge.deleted_photo_face_count + purge.deleted_orphaned_photo_state_count;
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

        // Move pruned Mac files to reversible Trash via TrashAdapter & remove empty `<photo_id>/` dirs.
        let trashed_file_count = if existing_rel_paths.is_empty() {
            0
        } else {
            self.delete_managed_classroom_media_batch(&existing_rel_paths)?
                .trashed_count
        };
        let bytes_reclaimed = if trashed_file_count > 0 {
            expected_reclaimed_bytes
        } else {
            0
        };

        Ok(PruneSemesterPhotosResult {
            semester_id: semester.id,
            scope,
            pruned_photo_count: pruned_photo_ids.len(),
            trashed_file_count,
            bytes_reclaimed,
            removed_face_reference_count,
            purged_face_cache_count,
            warnings,
        })
    }

    /// Evaluates whether this device can safely offload local archived-**Semester** photo files
    /// without risking data loss (`ADR-0020`): requires at least one paired peer in `sync_peers`,
    /// zero unpushed `sync_outbox` ops, and zero unuploaded local `classroom_photos`.
    pub fn check_mobile_offload_eligibility(&self) -> Result<MobileOffloadEligibility, VaultError> {
        let peers = self.list_sync_peers()?;
        if peers.is_empty() {
            let unpushed_op_count = self.pending_unsynced_edit_count(None)?;
            let unuploaded_photo_count = count_unuploaded_local_photos(&self.conn, 0)?;
            return Ok(MobileOffloadEligibility {
                eligible: false,
                reasons: vec![MobileOffloadBlockReason::NotPaired],
                unpushed_op_count,
                unuploaded_photo_count,
                message: Some(
                    "Pair and sync with your MacBook before offloading archived photos."
                        .to_string(),
                ),
            });
        }

        // Highest pushed watermark across paired peers (typically the single paired MacBook).
        let max_pushed_seq = peers
            .iter()
            .map(|p| p.last_pushed_seq)
            .max()
            .unwrap_or(0);

        let unpushed_op_count: usize = {
            let count: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM sync_outbox WHERE seq > ?1",
                params![max_pushed_seq],
                |row| row.get(0),
            )?;
            count.max(0) as usize
        };
        let unuploaded_photo_count = count_unuploaded_local_photos(&self.conn, max_pushed_seq)?;

        let mut reasons = Vec::new();
        if unpushed_op_count > 0 {
            reasons.push(MobileOffloadBlockReason::UnpushedSyncOps);
        }
        if unuploaded_photo_count > 0 {
            reasons.push(MobileOffloadBlockReason::UnuploadedLocalPhotos);
        }

        let eligible = reasons.is_empty();
        let message = if eligible {
            None
        } else if unuploaded_photo_count > 0 {
            Some(format!(
                "Sync with your MacBook first: {unuploaded_photo_count} local photo(s) and {unpushed_op_count} change(s) have not been uploaded yet."
            ))
        } else {
            Some(format!(
                "Sync with your MacBook first: {unpushed_op_count} local change(s) have not been pushed yet."
            ))
        };

        Ok(MobileOffloadEligibility {
            eligible,
            reasons,
            unpushed_op_count,
            unuploaded_photo_count,
            message,
        })
    }

    /// Unlinks local `classroom_photos/photos/...` files for archived **Semesters** (either one
    /// specific archived semester or all archived semesters when `semester_id` is `None`),
    /// without mutating `vault.db` or emitting any sync ops (`ADR-0020`).
    pub fn offload_archived_semester_photos(
        &self,
        semester_id: Option<String>,
    ) -> Result<OffloadArchivedPhotosResult, VaultError> {
        let eligibility = self.check_mobile_offload_eligibility()?;
        if !eligibility.eligible {
            return Err(VaultError::Validation(eligibility.message.unwrap_or_else(
                || "Cannot offload photos until this device is paired and fully synced.".to_string(),
            )));
        }

        if let Some(ref sem_id) = semester_id {
            let sem = self.get_semester(sem_id)?;
            if !sem.archived {
                return Err(VaultError::Validation(format!(
                    "Cannot offload photos for active semester '{}'. Archive the semester on MacBook first.",
                    sem.name
                )));
            }
        }

        // Select non-pruned classroom_photos attached to activities in archived semesters only.
        // Naturally excludes Unassigned (activity_id IS NULL), avatars/, covers/, enrolments/.
        let relative_paths: Vec<String> = match semester_id.as_deref() {
            Some(sem_id) => {
                let mut stmt = self.conn.prepare(
                    "SELECT cp.relative_path
                     FROM classroom_photos cp
                     INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                     INNER JOIN semesters s ON s.id = pa.semester_id
                     WHERE cp.file_pruned = 0
                       AND s.archived = 1
                       AND s.id = ?1
                     ORDER BY cp.relative_path ASC",
                )?;
                let rows = stmt.query_map(params![sem_id], |row| row.get::<_, String>(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            None => {
                let mut stmt = self.conn.prepare(
                    "SELECT cp.relative_path
                     FROM classroom_photos cp
                     INNER JOIN photo_activities pa ON pa.id = cp.activity_id
                     INNER JOIN semesters s ON s.id = pa.semester_id
                     WHERE cp.file_pruned = 0
                       AND s.archived = 1
                     ORDER BY cp.relative_path ASC",
                )?;
                let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };

        let mut offloaded_photo_count = 0usize;
        let mut bytes_reclaimed = 0u64;
        let mut skipped_missing_count = 0usize;

        let photos_root = self
            .root
            .join(VAULT_CLASSROOM_PHOTOS_DIRNAME)
            .join(crate::vault::CLASSROOM_MEDIA_PHOTOS_SUBDIR);
        let mut cached_canon_root: Option<std::path::PathBuf> = None;

        for rel in relative_paths {
            let (kind, clean_rel) = validate_classroom_photo_relative_path(&rel)?;
            if kind != ClassroomMediaKind::Photo {
                continue;
            }
            verify_ancestors_no_symlinks(&self.root, &clean_rel)?;
            let candidate = self.root.join(&clean_rel);
            let meta = match fs::symlink_metadata(&candidate) {
                Ok(m) => m,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    skipped_missing_count += 1;
                    continue;
                }
                Err(err) => return Err(VaultError::Io(err)),
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                skipped_missing_count += 1;
                continue;
            }

            let canon_root = match cached_canon_root {
                Some(ref root) => root,
                None => cached_canon_root.insert(fs::canonicalize(&photos_root)?),
            };
            let canon_file = fs::canonicalize(&candidate)?;
            if !canon_file.starts_with(canon_root) || canon_file == *canon_root {
                return Err(VaultError::Validation(format!(
                    "Refusing to offload path outside classroom_photos/photos/: '{rel}'"
                )));
            }

            let file_len = meta.len();
            match fs::remove_file(&canon_file) {
                Ok(()) => {
                    offloaded_photo_count += 1;
                    bytes_reclaimed = bytes_reclaimed.saturating_add(file_len);
                    if let Some(parent) = canon_file.parent() {
                        prune_empty_classroom_media_dirs(
                            &self.root,
                            ClassroomMediaKind::Photo,
                            parent,
                        );
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    skipped_missing_count += 1;
                }
                Err(err) => return Err(VaultError::Io(err)),
            }
        }

        Ok(OffloadArchivedPhotosResult {
            offloaded_photo_count,
            bytes_reclaimed,
            skipped_missing_count,
        })
    }
}

fn count_unuploaded_local_photos(
    conn: &rusqlite::Connection,
    pushed_watermark: i64,
) -> Result<usize, VaultError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT pk_json)
         FROM sync_outbox
         WHERE seq > ?1
           AND table_name = 'classroom_photos'
           AND op != 'delete'",
        params![pushed_watermark],
        |row| row.get(0),
    )?;
    Ok(count.max(0) as usize)
}

/// Returns `Some(file_bytes)` if `relative_path` is a valid non-symlink file inside
/// `<vault>/classroom_photos/photos/`, or `None` if absent.
fn photo_on_disk_bytes(vault_root: &Path, relative_path: &str) -> Option<u64> {
    let (kind, clean_rel) = validate_classroom_photo_relative_path(relative_path).ok()?;
    if kind != ClassroomMediaKind::Photo {
        return None;
    }
    verify_ancestors_no_symlinks(vault_root, &clean_rel).ok()?;
    let full = vault_root.join(&clean_rel);
    let meta = fs::symlink_metadata(&full).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    Some(meta.len())
}

/// Recursively sums byte lengths of all regular (non-symlink) files under `dir`, returning `0`
/// if `dir` does not exist.
fn directory_regular_files_bytes(dir: &Path) -> Result<u64, VaultError> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(VaultError::Io(err)),
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Ok(0);
    }

    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(iter) => iter,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(VaultError::Io(err)),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let entry_meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(VaultError::Io(err)),
            };
            if entry_meta.file_type().is_symlink() {
                continue;
            }
            if entry_meta.is_dir() {
                stack.push(path);
            } else if entry_meta.is_file() {
                total = total.saturating_add(entry_meta.len());
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        ActivityCategory, AddToInboxInput, CreateClassInput, CreateFileAssetFromBytesInput,
        CreatePhotoActivityInput, CreateSemesterInput, CreateStudentInput,
        DetectedFaceObservation, ImportClassroomPhotoBytesInput, NormalizedFaceBox,
        RecordPhotoAnalysisInput, SelectPhotoForReportInput, UpdateSemesterInput,
        UpdateStudentInput,
    };

    #[test]
    fn classroom_storage_summary_accounts_semesters_states_categories_and_face_cache() {
        let vault_dir = TempDir::new().expect("vault temp dir");
        let cache_dir = TempDir::new().expect("cache temp dir");
        let vault_root = vault_dir.path().join("Vault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let cache_db = cache_dir.path().join("face_cache.db");
        let cache_arc = Arc::new(Mutex::new(
            FaceCache::open_for_vault(&cache_db, &vault).expect("open cache"),
        ));
        vault
            .set_face_cache(Some(cache_arc.clone()))
            .expect("attach cache");

        let class = vault
            .create_class(CreateClassInput {
                name: "Sunflowers".into(),
                academic_year: Some("2025-2026".into()),
                coverage_radar_target: None,
            })
            .expect("create class");
        let sem_active = vault
            .create_semester(CreateSemesterInput {
                name: "Spring 2026".into(),
                start_date: Some("2026-02-01".into()),
                end_date: Some("2026-06-30".into()),
            })
            .expect("create active semester");
        let sem_archived = vault
            .create_semester(CreateSemesterInput {
                name: "Fall 2025".into(),
                start_date: Some("2025-09-01".into()),
                end_date: Some("2025-12-20".into()),
            })
            .expect("create archived semester");
        vault
            .update_semester(UpdateSemesterInput {
                id: sem_archived.id.clone(),
                archived: Some(true),
                ..Default::default()
            })
            .expect("archive semester");

        let mut mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".into(),
                short_name: "Mia".into(),
                ..Default::default()
            })
            .expect("create student");
        mia = vault
            .update_student(UpdateStudentInput {
                id: mia.id.clone(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("opt in student");

        // Avatar (100 bytes) & Enrolment portrait (250 bytes)
        let avatar_bytes = vec![0xABu8; 100];
        vault
            .set_student_avatar_from_bytes(&mia.id, "mia.jpg", &avatar_bytes)
            .expect("set avatar");
        let enrol_bytes = vec![0xCDu8; 250];
        vault
            .add_enrolment_face_reference_from_bytes(
                &mia.id,
                "enrol.jpg",
                &enrol_bytes,
                NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
            )
            .expect("add enrolment");

        // Activities & Cover (300 bytes)
        let act_active = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem_active.id.clone(),
                name: "Garden".into(),
                activity_date: "2026-03-01".into(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("create active activity");
        let cover_bytes = vec![0xEFu8; 300];
        vault
            .set_photo_activity_cover_from_bytes(&act_active.id, "cover.jpg", &cover_bytes)
            .expect("set cover");

        let act_archived = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem_archived.id.clone(),
                name: "Harvest".into(),
                activity_date: "2025-10-15".into(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("create archived activity");

        // Active semester: 1 on-disk photo (1000 bytes), selected for report
        let p_active = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act_active.id.clone()),
                filename: "active1.jpg".into(),
                bytes: vec![1u8; 1000],
                captured_at: None,
            })
            .expect("import p_active");
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: p_active.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select p_active");

        // Archived semester: 1 on-disk (2000 bytes, report-selected), 1 offloaded (file removed on disk), 1 pruned (file_pruned=1)
        let p_arch_disk = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act_archived.id.clone()),
                filename: "arch_disk.jpg".into(),
                bytes: vec![2u8; 2000],
                captured_at: None,
            })
            .expect("import p_arch_disk");
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: p_arch_disk.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select p_arch_disk");

        let p_arch_offloaded = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act_archived.id.clone()),
                filename: "arch_offloaded.jpg".into(),
                bytes: vec![3u8; 1500],
                captured_at: None,
            })
            .expect("import p_arch_offloaded");
        fs::remove_file(vault.root().join(&p_arch_offloaded.relative_path))
            .expect("simulate offloaded file");

        let p_arch_pruned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act_archived.id.clone()),
                filename: "arch_pruned.jpg".into(),
                bytes: vec![4u8; 1800],
                captured_at: None,
            })
            .expect("import p_arch_pruned");
        vault
            .conn
            .execute(
                "UPDATE classroom_photos SET file_pruned = 1 WHERE id = ?1",
                params![p_arch_pruned.id],
            )
            .expect("mark pruned");
        fs::remove_file(vault.root().join(&p_arch_pruned.relative_path))
            .expect("remove pruned file");

        // Unassigned photo (500 bytes)
        let _p_unassigned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: None,
                filename: "loose.jpg".into(),
                bytes: vec![5u8; 500],
                captured_at: None,
            })
            .expect("import unassigned");

        // Asset (400 bytes) & Inbox (600 bytes)
        vault
            .create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
                filename: "worksheet.pdf".into(),
                bytes: vec![6u8; 400],
                title: Some("Worksheet".into()),
                ..Default::default()
            })
            .expect("create asset");
        let inbox_src = vault_dir.path().join("note.txt");
        fs::write(&inbox_src, vec![7u8; 600]).expect("write inbox src");
        vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![inbox_src.to_string_lossy().into_owned()],
            })
            .expect("add to inbox");

        // Populate FaceCache
        {
            let mut cache = cache_arc.lock().unwrap();
            let mut vec_a = vec![0.0_f32; 128];
            vec_a[0] = 1.0;
            cache
                .record_photo_analysis(
                    &mut vault,
                    RecordPhotoAnalysisInput {
                        photo_id: p_active.id.clone(),
                        model_id: "cubby-face-v1".into(),
                        faces: vec![DetectedFaceObservation {
                            face_box: NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
                            score: 0.99,
                            sharpness: 90.0,
                            frontal: true,
                            pixel_width: 100.0,
                            embedding: vec_a,
                        }],
                    },
                )
                .expect("record face analysis");
        }

        let summary = vault
            .classroom_storage_summary()
            .expect("classroom_storage_summary");

        assert_eq!(summary.semesters.len(), 2);
        // Active semester comes first (archived ASC).
        let s0 = &summary.semesters[0];
        assert_eq!(s0.semester_id, sem_active.id);
        assert!(!s0.archived);
        assert_eq!(s0.activity_count, 1);
        assert_eq!(s0.total_photo_count, 1);
        assert_eq!(s0.on_disk_photo_count, 1);
        assert_eq!(s0.offloaded_photo_count, 0);
        assert_eq!(s0.pruned_photo_count, 0);
        assert_eq!(s0.on_disk_bytes, 1000);
        assert_eq!(s0.report_selected_photo_count, 1);
        assert_eq!(s0.report_selected_on_disk_bytes, 1000);

        let s1 = &summary.semesters[1];
        assert_eq!(s1.semester_id, sem_archived.id);
        assert!(s1.archived);
        assert_eq!(s1.activity_count, 1);
        assert_eq!(s1.total_photo_count, 3);
        assert_eq!(s1.on_disk_photo_count, 1);
        assert_eq!(s1.offloaded_photo_count, 1);
        assert_eq!(s1.pruned_photo_count, 1);
        assert_eq!(s1.on_disk_bytes, 2000);
        assert_eq!(s1.report_selected_photo_count, 1);
        assert_eq!(s1.report_selected_on_disk_bytes, 2000);

        assert_eq!(summary.unassigned_photo_count, 1);
        assert_eq!(summary.unassigned_bytes, 500);
        assert_eq!(summary.avatars_bytes, 100);
        assert_eq!(summary.covers_bytes, 300);
        assert_eq!(summary.enrolments_bytes, 250);
        assert_eq!(summary.assets_bytes, 400);
        assert_eq!(summary.inbox_bytes, 600);
        assert!(summary.vault_db_bytes > 0);
        assert!(summary.face_cache_bytes > 0);
        assert_eq!(
            summary.total_vault_bytes,
            1000 + 2000 + 500 + 100 + 300 + 250 + 400 + 600 + summary.vault_db_bytes
        );
    }

    #[test]
    fn export_semester_archive_writes_layout_collisions_reports_and_missing_warnings() {
        let vault_dir = TempDir::new().expect("vault temp dir");
        let export_dir = TempDir::new().expect("export temp dir");
        let mut vault = Vault::create(&vault_dir.path().join("Vault")).expect("create vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "Sunflowers".into(),
                academic_year: Some("2025-2026".into()),
                coverage_radar_target: None,
            })
            .expect("create class");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "Fall / 2025".into(),
                start_date: Some("2025-09-01".into()),
                end_date: Some("2025-12-20".into()),
            })
            .expect("create semester");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".into(),
                short_name: "Mia".into(),
                ..Default::default()
            })
            .expect("create student");
        let act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Clay: Sculpting".into(),
                activity_date: "2025-10-01".into(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("create activity");

        // Two photos with identical original_filename -> collision suffix `-2`
        let p1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "IMG_001.jpg".into(),
                bytes: b"first-photo-bytes".to_vec(),
                captured_at: None,
            })
            .expect("import p1");
        let _p2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "IMG_001.jpg".into(),
                bytes: b"second-photo-bytes-longer".to_vec(),
                captured_at: None,
            })
            .expect("import p2");

        // Missing non-pruned source -> warning + missing_filenames
        let p_missing = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "missing.jpg".into(),
                bytes: b"gone".to_vec(),
                captured_at: None,
            })
            .expect("import p_missing");
        fs::remove_file(vault.root().join(&p_missing.relative_path)).expect("remove missing");

        // Pruned photo -> silently skipped (not exported, not a missing-source warning)
        let p_pruned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "already_pruned.jpg".into(),
                bytes: b"pruned".to_vec(),
                captured_at: None,
            })
            .expect("import p_pruned");
        vault
            .conn
            .execute(
                "UPDATE classroom_photos SET file_pruned = 1 WHERE id = ?1",
                params![p_pruned.id],
            )
            .expect("mark pruned");
        fs::remove_file(vault.root().join(&p_pruned.relative_path)).expect("remove pruned");

        // Select p1 for Mia's semester photo report
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: p1.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select p1");

        let res = vault
            .export_semester_archive(&sem.id, export_dir.path(), true)
            .expect("export_semester_archive");

        assert_eq!(res.semester_id, sem.id);
        assert_eq!(res.semester_name, "Fall / 2025");
        assert_eq!(res.exported_photo_count, 2);
        assert_eq!(
            res.exported_bytes,
            (b"first-photo-bytes".len() + b"second-photo-bytes-longer".len()) as u64
        );
        assert_eq!(res.exported_report_photo_count, 1);
        assert_eq!(res.missing_filenames, vec!["missing.jpg".to_string()]);
        assert_eq!(res.warnings.len(), 1);

        let sem_root = PathBuf::from(&res.destination_dir);
        assert_eq!(
            sem_root.file_name().and_then(|s| s.to_str()),
            Some("Fall _ 2025")
        );
        let act_dir = sem_root.join("Clay_ Sculpting");
        assert!(act_dir.join("IMG_001.jpg").is_file());
        assert!(act_dir.join("IMG_001-2.jpg").is_file());

        // Semester Reports exported cleanly
        let report_file = sem_root
            .join("Semester Reports")
            .join("Mia Chen")
            .join("Mia Chen Clay_ Sculpting 1.jpg");
        assert!(report_file.is_file());
        assert_eq!(fs::read(&report_file).expect("read report"), b"first-photo-bytes");

        // Exporting with include_semester_reports = false omits Semester Reports/
        let export_no_reports = TempDir::new().expect("export no reports dir");
        let res2 = vault
            .export_semester_archive(&sem.id, export_no_reports.path(), false)
            .expect("export without reports");
        assert_eq!(res2.exported_photo_count, 2);
        assert_eq!(res2.exported_report_photo_count, 0);
        assert!(!PathBuf::from(&res2.destination_dir)
            .join("Semester Reports")
            .exists());
    }

    #[test]
    fn prune_semester_photos_refuses_active_and_handles_both_scopes_with_trash_and_face_cache() {
        use crate::vault::trash::FakeTrashAdapter;
        use crate::vault::{
            AddPhotoFaceReferenceInput, PhotoFileState, PhotoTagSource,
            StoreEnrolmentEmbeddingInput, UpsertPhotoTagInput,
        };

        let vault_dir = TempDir::new().expect("vault temp dir");
        let cache_dir = TempDir::new().expect("cache temp dir");
        let trash = Arc::new(FakeTrashAdapter::default());
        let mut vault = Vault::create(&vault_dir.path().join("Vault"))
            .expect("create vault")
            .with_trash_adapter(trash.clone());
        let cache_db = cache_dir.path().join("face_cache.db");
        let cache_arc = Arc::new(Mutex::new(
            FaceCache::open_for_vault(&cache_db, &vault).expect("open cache"),
        ));
        vault
            .set_face_cache(Some(cache_arc.clone()))
            .expect("attach cache");

        let class = vault
            .create_class(CreateClassInput {
                name: "Sunflowers".into(),
                academic_year: Some("2025-2026".into()),
                coverage_radar_target: None,
            })
            .expect("create class");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "Fall 2025".into(),
                start_date: Some("2025-09-01".into()),
                end_date: Some("2025-12-20".into()),
            })
            .expect("create semester");
        let mut mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".into(),
                short_name: "Mia".into(),
                ..Default::default()
            })
            .expect("create mia");
        mia = vault
            .update_student(UpdateStudentInput {
                id: mia.id.clone(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("opt in mia");

        let act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Blocks".into(),
                activity_date: "2025-10-10".into(),
                category: Some(ActivityCategory::Ib),
                ..Default::default()
            })
            .expect("create activity");
        vault
            .update_activity_roster(&act.id, &[mia.id.clone()])
            .expect("set roster");

        let p_selected = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "selected.jpg".into(),
                bytes: vec![10u8; 1200],
                captured_at: None,
            })
            .expect("import selected");
        let p_unselected = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act.id.clone()),
                filename: "unselected.jpg".into(),
                bytes: vec![20u8; 2500],
                captured_at: None,
            })
            .expect("import unselected");
        let p_unassigned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: None,
                filename: "unassigned.jpg".into(),
                bytes: vec![30u8; 900],
                captured_at: None,
            })
            .expect("import unassigned");

        // Tag Mia on both activity photos & select p_selected for report.
        for pid in [&p_selected.id, &p_unselected.id] {
            vault
                .upsert_photo_tag(UpsertPhotoTagInput {
                    photo_id: pid.clone(),
                    student_id: mia.id.clone(),
                    source: PhotoTagSource::Manual,
                    face_box: None,
                })
                .expect("tag mia");
        }
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: p_selected.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select p_selected");

        // Add enrolment portrait + photo-backed reference on p_unselected.
        let box1 = NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2);
        let enrol_ref = vault
            .add_enrolment_face_reference_from_bytes(&mia.id, "enrol.jpg", b"enrolment-img", box1)
            .expect("add enrolment ref");
        let _photo_ref = vault
            .add_photo_face_reference(AddPhotoFaceReferenceInput {
                student_id: mia.id.clone(),
                photo_id: p_unselected.id.clone(),
                face_box: box1,
            })
            .expect("add photo ref");

        // Seed FaceCache for both enrolment and p_unselected.
        {
            let mut cache = cache_arc.lock().unwrap();
            let mut vec_a = vec![0.0_f32; 128];
            vec_a[0] = 1.0;
            cache
                .store_enrolment_embedding(
                    &vault,
                    StoreEnrolmentEmbeddingInput {
                        face_reference_id: enrol_ref.id.clone(),
                        model_id: "cubby-face-v1".into(),
                        embedding: vec_a.clone(),
                    },
                )
                .expect("store enrol emb");
            cache
                .record_photo_analysis(
                    &mut vault,
                    RecordPhotoAnalysisInput {
                        photo_id: p_unselected.id.clone(),
                        model_id: "cubby-face-v1".into(),
                        faces: vec![DetectedFaceObservation {
                            face_box: box1,
                            score: 0.99,
                            sharpness: 88.0,
                            frontal: true,
                            pixel_width: 110.0,
                            embedding: vec_a,
                        }],
                    },
                )
                .expect("record photo analysis");
        }

        // 1. Active semester MUST be refused.
        let err = vault
            .prune_semester_photos(&sem.id, PruneSemesterScope::AllPhotos)
            .expect_err("must refuse active semester");
        assert!(matches!(err, VaultError::Validation(_)));

        // Archive the semester.
        vault
            .update_semester(UpdateSemesterInput {
                id: sem.id.clone(),
                archived: Some(true),
                ..Default::default()
            })
            .expect("archive semester");

        let outbox_before = vault.latest_outbox_seq().expect("outbox before");

        // 2. KeepReportSelections prunes only p_unselected.
        let res_keep = vault
            .prune_semester_photos(&sem.id, PruneSemesterScope::KeepReportSelections)
            .expect("prune KeepReportSelections");
        assert_eq!(res_keep.pruned_photo_count, 1);
        assert_eq!(res_keep.trashed_file_count, 1);
        assert_eq!(res_keep.bytes_reclaimed, 2500);
        assert_eq!(res_keep.removed_face_reference_count, 1);
        assert!(res_keep.purged_face_cache_count >= 1);

        // Verify FakeTrashAdapter received only p_unselected (never enrolments/ or unassigned).
        let trashed_paths = trash.trashed_paths();
        assert_eq!(trashed_paths.len(), 1);
        assert!(trashed_paths[0].ends_with("unselected.jpg"));
        // Empty <photo_id>/ folder cleaned up.
        assert!(!vault
            .root()
            .join(&p_unselected.relative_path)
            .parent()
            .unwrap()
            .exists());
        // Selected, unassigned, and enrolment files remain intact on disk.
        assert!(vault.root().join(&p_selected.relative_path).is_file());
        assert!(vault.root().join(&p_unassigned.relative_path).is_file());
        assert!(vault
            .root()
            .join(enrol_ref.enrolment_relative_path.as_ref().unwrap())
            .is_file());

        // DB state: p_unselected is Pruned, p_selected is Available, sync_outbox recorded update.
        assert_eq!(
            vault.get_classroom_photo(&p_unselected.id).unwrap().file_state,
            PhotoFileState::Pruned
        );
        assert_eq!(
            vault.get_classroom_photo(&p_selected.id).unwrap().file_state,
            PhotoFileState::Available
        );
        let outbox_after = vault.list_sync_outbox_since(outbox_before).unwrap();
        assert!(outbox_after.iter().any(|op| {
            op.table_name == "classroom_photos"
                && op.row_json.as_deref().is_some_and(|j| j.contains("\"file_pruned\":1"))
        }));

        // Enrolment ref, face_consent, photo_tags, activity_rosters, report_selections preserved.
        assert!(vault.get_student(&mia.id).unwrap().face_consent);
        let remaining_refs = vault.list_face_references_for_student(&mia.id).unwrap();
        assert_eq!(remaining_refs.len(), 1);
        assert_eq!(remaining_refs[0].id, enrol_ref.id);
        assert_eq!(
            vault
                .list_photo_tags_for_photo(&p_unselected.id)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            vault.get_photo_activity_detail(&act.id).unwrap().roster.len(),
            1
        );

        // FaceCache purged p_unselected while keeping Mia's enrolment embedding intact.
        {
            let cache = cache_arc.lock().unwrap();
            assert!(cache.list_cached_photo_faces(&p_unselected.id).unwrap().is_empty());
            assert!(cache.get_cached_photo_state(&p_unselected.id).unwrap().is_none());
            assert!(cache
                .get_cached_enrolment_embedding(&enrol_ref.id)
                .unwrap()
                .is_some());
        }

        // 3. AllPhotos now prunes p_selected too, keeping photo_report_selections intact.
        let res_all = vault
            .prune_semester_photos(&sem.id, PruneSemesterScope::AllPhotos)
            .expect("prune AllPhotos");
        assert_eq!(res_all.pruned_photo_count, 1);
        assert_eq!(res_all.trashed_file_count, 1);
        assert_eq!(res_all.bytes_reclaimed, 1200);
        assert_eq!(
            vault.get_classroom_photo(&p_selected.id).unwrap().file_state,
            PhotoFileState::Pruned
        );
        // Unassigned photo still untouched!
        assert!(vault.root().join(&p_unassigned.relative_path).is_file());
        // Report selection still preserved in DB.
        let report_count: i64 = vault
            .conn
            .query_row("SELECT COUNT(*) FROM photo_report_selections", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(report_count, 1);
    }

    #[test]
    fn mobile_offload_guard_refuses_unpaired_and_unsynced_then_offloads_archived_only() {
        use crate::vault::PhotoFileState;

        let vault_dir = TempDir::new().expect("vault temp dir");
        let mut vault = Vault::create(&vault_dir.path().join("Vault")).expect("create vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "Sunflowers".into(),
                academic_year: Some("2025-2026".into()),
                coverage_radar_target: None,
            })
            .expect("create class");
        let sem_active = vault
            .create_semester(CreateSemesterInput {
                name: "Spring 2026".into(),
                start_date: Some("2026-02-01".into()),
                end_date: Some("2026-06-30".into()),
            })
            .expect("create active sem");
        let sem_arch_1 = vault
            .create_semester(CreateSemesterInput {
                name: "Fall 2025".into(),
                start_date: Some("2025-09-01".into()),
                end_date: Some("2025-12-20".into()),
            })
            .expect("create arch1");
        let sem_arch_2 = vault
            .create_semester(CreateSemesterInput {
                name: "Spring 2025".into(),
                start_date: Some("2025-02-01".into()),
                end_date: Some("2025-06-30".into()),
            })
            .expect("create arch2");
        for sid in [&sem_arch_1.id, &sem_arch_2.id] {
            vault
                .update_semester(UpdateSemesterInput {
                    id: sid.clone(),
                    archived: Some(true),
                    ..Default::default()
                })
                .expect("archive");
        }

        let mut mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".into(),
                short_name: "Mia".into(),
                ..Default::default()
            })
            .expect("create mia");
        mia = vault
            .update_student(UpdateStudentInput {
                id: mia.id.clone(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("opt in mia");
        let avatar_path = vault
            .set_student_avatar_from_bytes(&mia.id, "mia.jpg", b"avatar")
            .expect("set avatar")
            .avatar_relative_path
            .unwrap();
        let enrol_path = vault
            .add_enrolment_face_reference_from_bytes(
                &mia.id,
                "enrol.jpg",
                b"enrol",
                NormalizedFaceBox::new(0.1, 0.1, 0.2, 0.2),
            )
            .expect("add enrol")
            .enrolment_relative_path
            .unwrap();

        let act_active = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem_active.id.clone(),
                name: "Active".into(),
                activity_date: "2026-03-01".into(),
                ..Default::default()
            })
            .expect("act active");
        let act_arch_1 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem_arch_1.id.clone(),
                name: "Arch1".into(),
                activity_date: "2025-10-01".into(),
                ..Default::default()
            })
            .expect("act arch1");
        let cover_path = vault
            .set_photo_activity_cover_from_bytes(&act_arch_1.id, "cover.jpg", b"cover")
            .expect("set cover")
            .cover_relative_path
            .unwrap();
        let act_arch_2 = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem_arch_2.id.clone(),
                name: "Arch2".into(),
                activity_date: "2025-04-01".into(),
                ..Default::default()
            })
            .expect("act arch2");

        let p_active = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act_active.id.clone()),
                filename: "active.jpg".into(),
                bytes: vec![1u8; 800],
                captured_at: None,
            })
            .expect("p_active");
        let p_arch_1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act_arch_1.id.clone()),
                filename: "arch1.jpg".into(),
                bytes: vec![2u8; 1400],
                captured_at: None,
            })
            .expect("p_arch_1");
        let p_arch_2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: Some(act_arch_2.id.clone()),
                filename: "arch2.jpg".into(),
                bytes: vec![3u8; 1600],
                captured_at: None,
            })
            .expect("p_arch_2");
        let p_unassigned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                activity_id: None,
                filename: "loose.jpg".into(),
                bytes: vec![4u8; 500],
                captured_at: None,
            })
            .expect("p_unassigned");

        // 1. Unpaired -> refused with NotPaired.
        let elig_unpaired = vault
            .check_mobile_offload_eligibility()
            .expect("check unpaired");
        assert!(!elig_unpaired.eligible);
        assert!(elig_unpaired
            .reasons
            .contains(&MobileOffloadBlockReason::NotPaired));
        assert!(matches!(
            vault.offload_archived_semester_photos(None),
            Err(VaultError::Validation(_))
        ));

        // 2. Paired but unpushed ops & unuploaded local photos -> refused.
        vault
            .upsert_sync_peer("mac-peer-1", "Teacher MacBook")
            .expect("pair peer");
        let elig_unsynced = vault
            .check_mobile_offload_eligibility()
            .expect("check unsynced");
        assert!(!elig_unsynced.eligible);
        assert!(elig_unsynced
            .reasons
            .contains(&MobileOffloadBlockReason::UnpushedSyncOps));
        assert!(elig_unsynced
            .reasons
            .contains(&MobileOffloadBlockReason::UnuploadedLocalPhotos));
        assert!(elig_unsynced.unpushed_op_count > 0);
        assert!(elig_unsynced.unuploaded_photo_count >= 4);
        assert!(matches!(
            vault.offload_archived_semester_photos(None),
            Err(VaultError::Validation(_))
        ));

        // 3. Mark all outbox ops pushed -> eligible.
        let latest_seq = vault.latest_outbox_seq().expect("latest seq");
        vault
            .update_sync_peer_cursors("mac-peer-1", None, Some(latest_seq))
            .expect("mark pushed");
        let elig_ok = vault
            .check_mobile_offload_eligibility()
            .expect("check eligible");
        assert!(elig_ok.eligible);
        assert!(elig_ok.reasons.is_empty());
        assert_eq!(elig_ok.unpushed_op_count, 0);
        assert_eq!(elig_ok.unuploaded_photo_count, 0);

        // Active semester explicitly requested -> refused.
        assert!(matches!(
            vault.offload_archived_semester_photos(Some(sem_active.id.clone())),
            Err(VaultError::Validation(_))
        ));

        // 4. Offload one archived semester (sem_arch_1) only.
        let res1 = vault
            .offload_archived_semester_photos(Some(sem_arch_1.id.clone()))
            .expect("offload sem_arch_1");
        assert_eq!(res1.offloaded_photo_count, 1);
        assert_eq!(res1.bytes_reclaimed, 1400);
        assert_eq!(res1.skipped_missing_count, 0);
        assert!(!vault.root().join(&p_arch_1.relative_path).exists());
        assert!(!vault
            .root()
            .join(&p_arch_1.relative_path)
            .parent()
            .unwrap()
            .exists());
        assert_eq!(
            vault.get_classroom_photo(&p_arch_1.id).unwrap().file_state,
            PhotoFileState::Offloaded
        );
        // sem_arch_2 still on disk until None is called.
        assert!(vault.root().join(&p_arch_2.relative_path).is_file());

        // 5. Offload all archived semesters (None): offloads p_arch_2, skips already-offloaded p_arch_1.
        let res_all = vault
            .offload_archived_semester_photos(None)
            .expect("offload all archived");
        assert_eq!(res_all.offloaded_photo_count, 1);
        assert_eq!(res_all.bytes_reclaimed, 1600);
        assert_eq!(res_all.skipped_missing_count, 1);
        assert!(!vault.root().join(&p_arch_2.relative_path).exists());
        assert_eq!(
            vault.get_classroom_photo(&p_arch_2.id).unwrap().file_state,
            PhotoFileState::Offloaded
        );

        // Active photo, unassigned photo, avatar, cover, enrolment, and sync_outbox untouched!
        assert!(vault.root().join(&p_active.relative_path).is_file());
        assert!(vault.root().join(&p_unassigned.relative_path).is_file());
        assert!(vault.root().join(&avatar_path).is_file());
        assert!(vault.root().join(&cover_path).is_file());
        assert!(vault.root().join(&enrol_path).is_file());
        assert_eq!(vault.latest_outbox_seq().unwrap(), latest_seq);
    }

    #[test]
    fn preview_prune_semester_photos_reports_exact_counts_bytes_and_face_refs_for_both_scopes() {
        use crate::vault::{
            AddPhotoFaceReferenceInput, NormalizedFaceBox, SelectPhotoForReportInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("PrunePreviewVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let cls = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Maya Chen".to_string(),
                short_name: "Maya".to_string(),
                face_consent: Some(true),
                ..Default::default()
            })
            .expect("mia");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                ..Default::default()
            })
            .expect("sem");
        let act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: cls.id.clone(),
                semester_id: sem.id.clone(),
                name: "Art Studio".to_string(),
                activity_date: "2026-10-01".to_string(),
                category: Some(ActivityCategory::Art),
                description: None,
            })
            .expect("act");

        let p_sel = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "selected.jpg".to_string(),
                bytes: vec![1u8; 2500],
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p_sel");
        let p_unsel = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "unselected.jpg".to_string(),
                bytes: vec![2u8; 4000],
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p_unsel");

        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: p_sel.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select p_sel");

        // Enrolment portrait (must NOT be counted as photo-backed face reference to delete)
        let enrol_src = dir.path().join("enrol.jpg");
        fs::write(&enrol_src, vec![3u8; 900]).expect("enrol");
        let _enrol_ref = vault
            .add_enrolment_face_reference_from_file(
                &mia.id,
                &enrol_src,
                NormalizedFaceBox {
                    x: 0.1,
                    y: 0.1,
                    w: 0.5,
                    h: 0.5,
                },
            )
            .expect("enrol ref");

        // Photo-backed face references: 1 on p_sel, 1 on p_unsel
        let _sel_ref = vault
            .add_photo_face_reference(AddPhotoFaceReferenceInput {
                student_id: mia.id.clone(),
                photo_id: p_sel.id.clone(),
                face_box: NormalizedFaceBox {
                    x: 0.1,
                    y: 0.1,
                    w: 0.2,
                    h: 0.2,
                },
            })
            .expect("sel ref");
        let _unsel_ref = vault
            .add_photo_face_reference(AddPhotoFaceReferenceInput {
                student_id: mia.id.clone(),
                photo_id: p_unsel.id.clone(),
                face_box: NormalizedFaceBox {
                    x: 0.2,
                    y: 0.2,
                    w: 0.2,
                    h: 0.2,
                },
            })
            .expect("unsel ref");

        let preview = vault
            .preview_prune_semester_photos(&sem.id)
            .expect("preview");
        assert_eq!(preview.semester_id, sem.id);
        assert_eq!(preview.semester_name, "2026-27 Fall");
        assert!(!preview.archived);
        assert_eq!(preview.all_photos_count, 2);
        assert_eq!(preview.all_photos_bytes, 6500);
        assert_eq!(preview.all_photo_backed_face_reference_count, 2);
        assert_eq!(preview.unselected_photos_count, 1);
        assert_eq!(preview.unselected_photos_bytes, 4000);
        assert_eq!(preview.unselected_photo_backed_face_reference_count, 1);
        assert_eq!(preview.report_selected_photo_count, 1);
        assert_eq!(preview.report_selected_on_disk_bytes, 2500);
    }

    #[test]
    fn export_semester_archive_ignores_uncategorized_only_report_selections_without_aborting() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
        let cls = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: cls.id.clone(),
                full_name: "Maya Chen".to_string(),
                short_name: "Maya".to_string(),
                ..Default::default()
            })
            .expect("student");
        let sem = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                ..Default::default()
            })
            .expect("sem");
        let uncategorized_act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: cls.id.clone(),
                semester_id: sem.id.clone(),
                name: "Legacy Uncategorized Event".to_string(),
                activity_date: "2026-10-01".to_string(),
                category: Some(ActivityCategory::Art),
                description: None,
            })
            .expect("uncategorized act");
        let photo = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "legacy.jpg".to_string(),
                bytes: vec![9u8; 1024],
                activity_id: Some(uncategorized_act.id.clone()),
                captured_at: None,
            })
            .expect("photo");
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: mia.id.clone(),
                photo_id: photo.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select photo");
        // Simulate a legacy uncategorized activity carrying a report selection (`category IS NULL`).
        vault
            .conn
            .execute(
                "UPDATE photo_activities SET category = NULL WHERE id = ?1",
                params![uncategorized_act.id],
            )
            .expect("clear category");

        let dest = dir.path().join("ArchiveExport");
        fs::create_dir_all(&dest).expect("mkdir dest");
        let exported = vault
            .export_semester_archive(&sem.id, &dest, true)
            .expect("export archive must succeed without aborting on uncategorized-only report selections");
        assert_eq!(exported.exported_photo_count, 1);
        assert_eq!(exported.exported_report_photo_count, 0);
        assert!(std::path::PathBuf::from(&exported.destination_dir)
            .join("Legacy Uncategorized Event")
            .join("legacy.jpg")
            .exists());
    }
}
