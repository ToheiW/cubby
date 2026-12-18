//! Export helpers for Classroom Photo Coverage.
//!
//! - [`Vault::copy_classroom_photos_into_folder`] (`copy_into`): copies a teacher's single-album
//!   parent selection into a destination folder, preserving original filenames with `-2`, `-3`
//!   collision suffixes and reporting any missing sources cleanly.
//! - [`Vault::export_semester_photo_reports`] (`copy_reports`): exports Semester Photo Reports into
//!   `<ChosenFolder>/<Safe Student Name>/<Safe Student Name> <Safe Activity Name> 1.<ext>`,
//!   merging existing folders, overwriting matching filenames, skipping missing source files, and
//!   returning a warnings-first per-student summary.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::vault::{PhotoFileState, Vault, VaultError};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PhotoReportExportScope {
    Done,
    Ready,
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ExportSemesterPhotoReportsInput {
    pub class_id: String,
    pub semester_id: String,
    pub scope: PhotoReportExportScope,
    pub destination_dir: String,
    // Desktop sends an empty list first. None preserves legacy and archive exports.
    pub approved_replacements: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentPhotoReportExportSummary {
    pub student_id: String,
    pub student_name: String,
    pub folder_name: String,
    pub folder_path: String,
    pub copied_count: usize,
    pub missing_filenames: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ExportSemesterPhotoReportsResult {
    pub destination_dir: String,
    pub scope: PhotoReportExportScope,
    // If nonempty the export was paused before copying any files.
    pub conflicts: Vec<String>,
    pub exported_student_count: usize,
    pub total_copied_count: usize,
    pub total_missing_count: usize,
    pub student_summaries: Vec<StudentPhotoReportExportSummary>,
    pub first_copied_path: Option<String>,
}

/// Sanitizes a student or activity name for safe cross-platform folder/file naming,
/// replacing forbidden path characters and falling back when empty or dot-only.
pub fn safe_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '.' || c == '_' || c.is_whitespace()) {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn photo_extension(original_filename: &str, relative_path: &str) -> Option<String> {
    let from_orig = Path::new(original_filename)
        .extension()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw = from_orig.or_else(|| {
        Path::new(relative_path)
            .extension()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })?;
    let cleaned: String = raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CopyPhotosIntoFolderInput {
    pub photo_ids: Vec<String>,
    pub destination_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CopyPhotosIntoFolderResult {
    pub destination_dir: String,
    pub copied_count: usize,
    pub copied_paths: Vec<String>,
    pub missing_filenames: Vec<String>,
}

fn sanitize_export_filename(raw: &str) -> (String, Option<String>) {
    let leaf = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("photo");

    let cleaned: String = leaf
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            _ => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.');
    if cleaned.is_empty() {
        return ("photo".to_string(), None);
    }

    let p = Path::new(cleaned);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("photo")
        .to_string();
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    (stem, ext)
}

pub(in crate::vault) fn next_available_destination_path(
    dest_dir: &Path,
    original_filename: &str,
) -> PathBuf {
    let (stem, ext) = sanitize_export_filename(original_filename);
    let make_name = |suffix: Option<usize>| match (suffix, &ext) {
        (None, Some(e)) => format!("{stem}.{e}"),
        (None, None) => stem.clone(),
        (Some(n), Some(e)) => format!("{stem}-{n}.{e}"),
        (Some(n), None) => format!("{stem}-{n}"),
    };

    let first = dest_dir.join(make_name(None));
    if !first.exists() {
        return first;
    }
    let mut counter = 2usize;
    loop {
        let candidate = dest_dir.join(make_name(Some(counter)));
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

impl Vault {
    /// Copies the selected **Classroom Photos** into `destination_dir` (`copy_into`), keeping
    /// original filenames with `-2`, `-3` collision suffixes and listing any missing source files.
    pub fn copy_classroom_photos_into_folder(
        &self,
        photo_ids: &[String],
        destination_dir: &Path,
    ) -> Result<CopyPhotosIntoFolderResult, VaultError> {
        if photo_ids.is_empty() {
            return Err(VaultError::Validation(
                "Select at least one photo to export.".to_string(),
            ));
        }

        if destination_dir.exists() && !destination_dir.is_dir() {
            return Err(VaultError::Validation(format!(
                "Export destination is not a folder: '{}'",
                destination_dir.display()
            )));
        }
        fs::create_dir_all(destination_dir)?;
        let canon_dest = fs::canonicalize(destination_dir)?;

        let mut copied_paths = Vec::new();
        let mut missing_filenames = Vec::new();

        for photo_id in photo_ids {
            let photo = self.get_classroom_photo(photo_id)?;
            let Some(source_path) = self.resolve_classroom_photo_path(&photo.id)? else {
                missing_filenames.push(photo.original_filename);
                continue;
            };
            let target_path = next_available_destination_path(&canon_dest, &photo.original_filename);
            fs::copy(&source_path, &target_path)?;
            copied_paths.push(target_path.to_string_lossy().into_owned());
        }

        Ok(CopyPhotosIntoFolderResult {
            destination_dir: canon_dest.to_string_lossy().into_owned(),
            copied_count: copied_paths.len(),
            copied_paths,
            missing_filenames,
        })
    }

    /// Exports **Semester Photo Reports** (`copy_reports`) for `scope` into `destination_dir`:
    /// `<ChosenFolder>/<Safe Student Name>/<Safe Student Name> <Safe Activity Name> 1.<ext>`.
    /// Merges existing student folders, overwrites matching filenames, skips and lists missing
    /// source files, and returns per-student summaries sorted warnings-first.
    pub fn export_semester_photo_reports(
        &self,
        input: ExportSemesterPhotoReportsInput,
    ) -> Result<ExportSemesterPhotoReportsResult, VaultError> {
        let dest_path = Path::new(input.destination_dir.trim());
        if input.destination_dir.trim().is_empty() {
            return Err(VaultError::Validation(
                "Destination folder is required for exporting semester photo reports.".to_string(),
            ));
        }
        if dest_path.exists() && !dest_path.is_dir() {
            return Err(VaultError::Validation(format!(
                "Export destination is not a folder: '{}'",
                dest_path.display()
            )));
        }

        let _ = self.get_class(&input.class_id)?;
        let _ = self.get_semester(&input.semester_id)?;
        let students = self.list_students(&input.class_id, true)?;
        let student_by_id: HashMap<String, crate::vault::Student> =
            students.into_iter().map(|s| (s.id.clone(), s)).collect();
        let reports = self.list_class_semester_photo_reports(&input.class_id, &input.semester_id)?;

        let selected_reports: Vec<_> = reports
            .into_iter()
            .filter(|report| {
                if report.activities.is_empty() {
                    return false;
                }
                match input.scope {
                    PhotoReportExportScope::Done => report.is_done,
                    PhotoReportExportScope::Ready => report.is_ready,
                    PhotoReportExportScope::All => true,
                }
            })
            .collect();

        if selected_reports.is_empty() {
            return Err(VaultError::Validation(
                "No student reports match the selected export scope.".to_string(),
            ));
        }

        fs::create_dir_all(dest_path)?;
        let canon_dest = fs::canonicalize(dest_path)?;

        let mut copies = Vec::new();
        let mut conflicts = Vec::new();
        let mut student_summaries = Vec::with_capacity(selected_reports.len());
        let mut total_copied_count = 0usize;
        let mut total_missing_count = 0usize;
        let mut first_copied_path: Option<String> = None;

        for report in selected_reports {
            let student = student_by_id
                .get(&report.student_id)
                .ok_or_else(|| VaultError::NotFound(format!("Student not found: {}", report.student_id)))?;
            let raw_student_name = if student.full_name.trim().is_empty() {
                &student.short_name
            } else {
                &student.full_name
            };
            let folder_name = safe_name(raw_student_name, "Student");
            let student_dir = canon_dest.join(&folder_name);
            if student_dir.is_symlink() {
                return Err(VaultError::Validation(format!("Choose a different export folder. {folder_name} is a symbolic link.")));
            }

            let mut copied_count = 0usize;
            let mut missing_filenames = Vec::new();
            let mut warnings = Vec::new();

            for group in &report.activities {
                let activity_safe = safe_name(&group.activity_name, "Activity");
                for (idx, photo_id) in group.photo_ids.iter().enumerate() {
                    let photo = self.get_classroom_photo(photo_id)?;
                    if photo.file_state == PhotoFileState::Pruned {
                        missing_filenames.push(photo.original_filename.clone());
                        warnings.push(format!(
                            "Photo '{}' from '{}' was archived externally (pruned) and skipped.",
                            photo.original_filename, group.activity_name
                        ));
                        continue;
                    }
                    let Some(source_path) = self.resolve_classroom_photo_path(&photo.id)? else {
                        missing_filenames.push(photo.original_filename.clone());
                        warnings.push(format!(
                            "Missing photo '{}' from '{}'.",
                            photo.original_filename, group.activity_name
                        ));
                        continue;
                    };
                    let order_num = idx + 1;
                    let filename = match photo_extension(&photo.original_filename, &photo.relative_path) {
                        Some(ext) => format!("{folder_name} {activity_safe} {order_num}.{ext}"),
                        None => format!("{folder_name} {activity_safe} {order_num}"),
                    };
                    let target_path = student_dir.join(&filename);
                    if target_path.is_symlink() || (target_path.exists() && !target_path.is_file()) {
                        return Err(VaultError::Validation(format!("Choose a different export folder. Cannot replace {filename}.")));
                    }
                    let exists = target_path.try_exists()?;
                    if exists {
                        conflicts.push(target_path.to_string_lossy().into_owned());
                    }
                    copies.push((source_path, target_path.clone(), exists));
                    if first_copied_path.is_none() {
                        first_copied_path = Some(target_path.to_string_lossy().into_owned());
                    }
                    copied_count += 1;
                }
            }

            total_copied_count += copied_count;
            total_missing_count += missing_filenames.len();
            student_summaries.push(StudentPhotoReportExportSummary {
                student_id: student.id.clone(),
                student_name: raw_student_name.to_string(),
                folder_name,
                folder_path: student_dir.to_string_lossy().into_owned(),
                copied_count,
                missing_filenames,
                warnings,
            });
        }

        // Recompute on confirmation so a new conflict cannot inherit a previous approval.
        conflicts.sort();
        conflicts.dedup();
        if !conflicts.is_empty()
            && input.approved_replacements.as_ref().is_some_and(|paths| paths != &conflicts)
        {
            return Ok(ExportSemesterPhotoReportsResult {
                destination_dir: canon_dest.to_string_lossy().into_owned(),
                scope: input.scope,
                conflicts,
                exported_student_count: 0,
                total_copied_count: 0,
                total_missing_count: 0,
                student_summaries: Vec::new(),
                first_copied_path: None,
            });
        }
        for summary in &student_summaries {
            fs::create_dir_all(&summary.folder_path)?;
        }
        for (source, target, exists) in copies {
            if input.approved_replacements.is_some() && !exists {
                let mut original = fs::File::open(source)?;
                let mut output = fs::File::create_new(&target)?;
                std::io::copy(&mut original, &mut output)?;
            } else {
                fs::copy(source, target)?;
            }
        }

        // Warnings-first sorting while preserving alphabetical student order within each group.
        student_summaries.sort_by(|a, b| {
            let a_clean = a.warnings.is_empty() && a.missing_filenames.is_empty();
            let b_clean = b.warnings.is_empty() && b.missing_filenames.is_empty();
            a_clean
                .cmp(&b_clean)
                .then_with(|| a.student_name.to_lowercase().cmp(&b.student_name.to_lowercase()))
        });

        Ok(ExportSemesterPhotoReportsResult {
            destination_dir: canon_dest.to_string_lossy().into_owned(),
            scope: input.scope,
            conflicts: Vec::new(),
            exported_student_count: student_summaries.len(),
            total_copied_count,
            total_missing_count,
            student_summaries,
            first_copied_path,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        ActivityCategory, CreateClassInput, CreatePhotoActivityInput, CreateSemesterInput,
        ImportClassroomPhotoBytesInput,
    };

    #[test]
    fn copy_into_preserves_original_filenames_adds_collision_suffixes_and_reports_missing() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let dest_dir = dir.path().join("ParentAlbumExport");
        fs::create_dir_all(&dest_dir).expect("mkdir dest");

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
        let act = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id,
                semester_id: sem.id,
                name: "Leaf Rubbings".to_string(),
                activity_date: "2026-10-12".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("act");

        // Pre-populate dest_dir with IMG_001.jpg to verify collision handling against existing files too
        fs::write(dest_dir.join("IMG_001.jpg"), b"existing-file").expect("write existing");

        let p1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "IMG_001.jpg".to_string(),
                bytes: b"photo-one".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p1");
        let p2 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "IMG_001.jpg".to_string(),
                bytes: b"photo-two".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p2");
        let p3 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "group_shot.png".to_string(),
                bytes: b"photo-three".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p3");
        let p_missing = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "missing.jpg".to_string(),
                bytes: b"will-vanish".to_vec(),
                activity_id: Some(act.id.clone()),
                captured_at: None,
            })
            .expect("p_missing");
        fs::remove_file(vault.classroom_photo_absolute_path(&p_missing)).expect("unlink missing");

        // Empty selection is rejected
        assert!(matches!(
            vault.copy_classroom_photos_into_folder(&[], &dest_dir),
            Err(VaultError::Validation(_))
        ));

        let result = vault
            .copy_classroom_photos_into_folder(
                &[
                    p1.id.clone(),
                    p2.id.clone(),
                    p3.id.clone(),
                    p_missing.id.clone(),
                ],
                &dest_dir,
            )
            .expect("copy_into");

        assert_eq!(result.copied_count, 3);
        assert_eq!(result.missing_filenames, vec!["missing.jpg".to_string()]);
        assert_eq!(fs::read(dest_dir.join("IMG_001.jpg")).unwrap(), b"existing-file");
        assert_eq!(fs::read(dest_dir.join("IMG_001-2.jpg")).unwrap(), b"photo-one");
        assert_eq!(fs::read(dest_dir.join("IMG_001-3.jpg")).unwrap(), b"photo-two");
        assert_eq!(fs::read(dest_dir.join("group_shot.png")).unwrap(), b"photo-three");
    }

    #[test]
    fn copy_reports_writes_exact_student_folders_filenames_merges_overwrites_and_sorts_warnings_first() {
        use crate::vault::{
            CreateStudentInput, SelectPhotoForReportInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let dest_dir = dir.path().join("SemesterReportExport");
        fs::create_dir_all(&dest_dir).expect("mkdir dest");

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

        // Student A: Done, clean, with forbidden chars in name -> sanitized
        let amy = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Amy: Chen/Wu".to_string(),
                short_name: "Amy".to_string(),
                ..Default::default()
            })
            .expect("amy");
        // Student B: Ready (not Done), has a missing source photo -> should sort FIRST in warnings-first summary
        let ben = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "...".to_string(),
                short_name: "Ben".to_string(),
                ..Default::default()
            })
            .expect("ben");
        // Student C: NotReady (only 1 photo selected) -> excluded from Done & Ready scopes, included in All
        let cara = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Cara Lin".to_string(),
                short_name: "Cara".to_string(),
                ..Default::default()
            })
            .expect("cara");

        let eng = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Show & Tell: Fall/1".to_string(),
                activity_date: "2026-10-01".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("eng");
        let art = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Leaf Art".to_string(),
                activity_date: "2026-10-05".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("art");

        let mut make_photo = |act_id: &str, name: &str, body: &[u8]| {
            vault
                .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                    filename: name.to_string(),
                    bytes: body.to_vec(),
                    activity_id: Some(act_id.to_string()),
                    captured_at: None,
                })
                .expect("import")
        };

        let e1 = make_photo(&eng.id, "e1.jpg", b"eng-1");
        let e2 = make_photo(&eng.id, "e2.png", b"eng-2");
        let a1 = make_photo(&art.id, "a1.jpg", b"art-1");
        let a2 = make_photo(&art.id, "a2.heic", b"art-2");
        let missing_photo = make_photo(&art.id, "vanished.jpg", b"gone");

        // Amy selects e1, e2 (English) + a1, a2 (Art) -> Ready & Done
        for p in [&e1, &e2, &a1, &a2] {
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: amy.id.clone(),
                    photo_id: p.id.clone(),
                    confirm_fourth_photo: false,
                })
                .expect("select amy");
        }
        vault
            .set_photo_report_done(&amy.id, &sem.id, true)
            .expect("amy done");

        // Ben selects e1, e2 (English) + a1, missing_photo (Art) -> Ready (not Done)
        for p in [&e1, &e2, &a1, &missing_photo] {
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: ben.id.clone(),
                    photo_id: p.id.clone(),
                    confirm_fourth_photo: false,
                })
                .expect("select ben");
        }
        // Delete the physical file for `missing_photo` on disk without removing DB row
        fs::remove_file(vault.classroom_photo_absolute_path(&missing_photo))
            .expect("unlink missing_photo");

        // Cara selects only e1 -> NotReady
        vault
            .select_photo_for_report(SelectPhotoForReportInput {
                student_id: cara.id.clone(),
                photo_id: e1.id.clone(),
                confirm_fourth_photo: false,
            })
            .expect("select cara");

        // Pre-populate Amy's folder with an unrelated file (must be preserved on merge)
        // AND a colliding report filename (must be overwritten)
        let expected_amy_folder = safe_name(&amy.full_name, "Student");
        assert_eq!(expected_amy_folder, "Amy_ Chen_Wu");
        let expected_ben_folder = safe_name(&ben.full_name, "Student");
        assert_eq!(expected_ben_folder, "Student");
        let expected_eng_name = safe_name(&eng.name, "Activity");
        assert_eq!(expected_eng_name, "Show & Tell_ Fall_1");

        let amy_dir = dest_dir.join(&expected_amy_folder);
        fs::create_dir_all(&amy_dir).expect("mkdir amy");
        fs::write(amy_dir.join("keep_me.txt"), b"unrelated-existing").expect("keep_me");
        fs::write(
            amy_dir.join(format!("{expected_amy_folder} {expected_eng_name} 1.jpg")),
            b"stale-version",
        )
        .expect("stale file");

        // 1. Scope = Done -> only Amy
        let mut request = ExportSemesterPhotoReportsInput {
            class_id: class.id.clone(),
            semester_id: sem.id.clone(),
            scope: PhotoReportExportScope::Done,
            approved_replacements: Some(Vec::new()),
            destination_dir: dest_dir.to_string_lossy().into_owned(),
        };
        let paused = vault.export_semester_photo_reports(request.clone()).unwrap();
        assert_eq!(paused.conflicts.len(), 1);
        assert_eq!(paused.total_copied_count, 0);
        assert_eq!(fs::read(&paused.conflicts[0]).unwrap(), b"stale-version");
        assert_eq!(fs::read_dir(&amy_dir).unwrap().count(), 2);
        request.approved_replacements = Some(paused.conflicts);
        let done_res = vault
            .export_semester_photo_reports(request)
            .expect("export done");
        assert_eq!(done_res.exported_student_count, 1);
        assert_eq!(done_res.total_copied_count, 4);
        assert_eq!(done_res.total_missing_count, 0);
        assert_eq!(fs::read(amy_dir.join("keep_me.txt")).unwrap(), b"unrelated-existing");
        assert_eq!(
            fs::read(amy_dir.join(format!("{expected_amy_folder} {expected_eng_name} 1.jpg"))).unwrap(),
            b"eng-1"
        );
        assert_eq!(
            fs::read(amy_dir.join(format!("{expected_amy_folder} {expected_eng_name} 2.png"))).unwrap(),
            b"eng-2"
        );
        assert_eq!(
            fs::read(amy_dir.join(format!("{expected_amy_folder} Leaf Art 1.jpg"))).unwrap(),
            b"art-1"
        );
        assert_eq!(
            fs::read(amy_dir.join(format!("{expected_amy_folder} Leaf Art 2.heic"))).unwrap(),
            b"art-2"
        );
        assert!(!dest_dir.join(&expected_ben_folder).exists());

        // 2. Scope = Ready -> Amy and Ben; Ben has missing_photo warning so Ben is sorted FIRST!
        let ready_res = vault
            .export_semester_photo_reports(ExportSemesterPhotoReportsInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                scope: PhotoReportExportScope::Ready,
                approved_replacements: None,
                destination_dir: dest_dir.to_string_lossy().into_owned(),
            })
            .expect("export ready");
        assert_eq!(ready_res.exported_student_count, 2);
        assert_eq!(ready_res.total_copied_count, 7);
        assert_eq!(ready_res.total_missing_count, 1);
        assert_eq!(ready_res.student_summaries[0].student_id, ben.id);
        assert_eq!(
            ready_res.student_summaries[0].missing_filenames,
            vec!["vanished.jpg".to_string()]
        );
        assert!(!ready_res.student_summaries[0].warnings.is_empty());
        assert_eq!(ready_res.student_summaries[1].student_id, amy.id);
        assert!(ready_res.student_summaries[1].warnings.is_empty());

        let ben_dir = dest_dir.join(&expected_ben_folder);
        assert_eq!(
            fs::read(ben_dir.join(format!("{expected_ben_folder} {expected_eng_name} 1.jpg"))).unwrap(),
            b"eng-1"
        );
        assert_eq!(
            fs::read(ben_dir.join(format!("{expected_ben_folder} Leaf Art 1.jpg"))).unwrap(),
            b"art-1"
        );
        assert!(!dest_dir.join("Cara Lin").exists());

        // 3. Scope = All -> includes Cara too
        let all_res = vault
            .export_semester_photo_reports(ExportSemesterPhotoReportsInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                scope: PhotoReportExportScope::All,
                approved_replacements: None,
                destination_dir: dest_dir.to_string_lossy().into_owned(),
            })
            .expect("export all");
        assert_eq!(all_res.exported_student_count, 3);
        assert_eq!(
            fs::read(dest_dir.join("Cara Lin").join(format!("Cara Lin {expected_eng_name} 1.jpg")))
                .unwrap(),
            b"eng-1"
        );
    }

    #[test]
    fn copy_reports_warns_gracefully_for_pruned_report_selection_without_failing() {
        use crate::vault::{CreateStudentInput, SelectPhotoForReportInput};

        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let dest_dir = dir.path().join("PrunedReportExport");
        fs::create_dir_all(&dest_dir).expect("mkdir dest");

        let mut vault = Vault::create(&vault_root).expect("create vault");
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
        let amy = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Amy Lin".to_string(),
                short_name: "Amy".to_string(),
                ..Default::default()
            })
            .expect("amy");
        let ben = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Ben Park".to_string(),
                short_name: "Ben".to_string(),
                ..Default::default()
            })
            .expect("ben");

        let eng = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Phonics".to_string(),
                activity_date: "2025-10-01".to_string(),
                category: Some(ActivityCategory::English),
                ..Default::default()
            })
            .expect("eng");
        let art = vault
            .create_photo_activity(CreatePhotoActivityInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                name: "Leaf Art".to_string(),
                activity_date: "2025-10-05".to_string(),
                category: Some(ActivityCategory::Art),
                ..Default::default()
            })
            .expect("art");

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
        let a1 = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "a1.jpg".to_string(),
                bytes: b"art-1".to_vec(),
                activity_id: Some(art.id.clone()),
                captured_at: None,
            })
            .expect("a1");
        let a_pruned = vault
            .import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
                filename: "pruned_art.jpg".to_string(),
                bytes: b"art-pruned".to_vec(),
                activity_id: Some(art.id.clone()),
                captured_at: None,
            })
            .expect("a_pruned");

        // Amy has all non-pruned photos; Ben includes `a_pruned`.
        for p in [&e1, &e2, &a1] {
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: amy.id.clone(),
                    photo_id: p.id.clone(),
                    confirm_fourth_photo: false,
                })
                .expect("select amy");
        }
        for p in [&e1, &a_pruned] {
            vault
                .select_photo_for_report(SelectPhotoForReportInput {
                    student_id: ben.id.clone(),
                    photo_id: p.id.clone(),
                    confirm_fourth_photo: false,
                })
                .expect("select ben");
        }

        // Prune `a_pruned` (DB flag + file removed).
        vault
            .conn()
            .execute(
                "UPDATE classroom_photos SET file_pruned = 1 WHERE id = ?1",
                rusqlite::params![a_pruned.id],
            )
            .expect("mark a_pruned");
        fs::remove_file(vault.classroom_photo_absolute_path(&a_pruned))
            .expect("unlink a_pruned");

        let res = vault
            .export_semester_photo_reports(ExportSemesterPhotoReportsInput {
                class_id: class.id.clone(),
                semester_id: sem.id.clone(),
                scope: PhotoReportExportScope::All,
                approved_replacements: None,
                destination_dir: dest_dir.to_string_lossy().into_owned(),
            })
            .expect("copy_reports must succeed with warning for pruned photo");

        assert_eq!(res.exported_student_count, 2);
        assert_eq!(res.total_copied_count, 4);
        assert_eq!(res.total_missing_count, 1);

        // Ben has the pruned warning so Ben sorts FIRST ahead of Amy.
        assert_eq!(res.student_summaries[0].student_id, ben.id);
        assert_eq!(res.student_summaries[0].copied_count, 1);
        assert_eq!(
            res.student_summaries[0].missing_filenames,
            vec!["pruned_art.jpg".to_string()]
        );
        assert_eq!(res.student_summaries[0].warnings.len(), 1);
        let warning_lower = res.student_summaries[0].warnings[0].to_lowercase();
        assert!(
            warning_lower.contains("pruned") || warning_lower.contains("archived externally"),
            "expected pruned/archived-externally warning, got: {}",
            res.student_summaries[0].warnings[0]
        );
        assert_eq!(res.student_summaries[1].student_id, amy.id);
        assert!(res.student_summaries[1].warnings.is_empty());
        assert_eq!(res.student_summaries[1].copied_count, 3);
    }
}
