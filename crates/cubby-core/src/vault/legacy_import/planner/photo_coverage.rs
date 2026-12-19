use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use rusqlite::params;

use super::student_matching::{
    normalize_match_key, pair_exists, row_exists_by_id, sanitize_single_filename,
};
use super::types::{
    PlannedActivityRoster, PlannedClassroomPhoto, PlannedFaceDismissal, PlannedFaceReference,
    PlannedFaceReferenceKind, PlannedFaceRejection, PlannedMediaCopy, PlannedPhotoActivity,
    PlannedPhotoReportDone, PlannedPhotoReportNotice, PlannedPhotoReportSelection, PlannedPhotoTag,
    PlannedSemester,
};
use crate::face_matcher::GALLERY_CAP;
use crate::vault::legacy_import::readers::{
    resolve_legacy_relative_file, LoadedPhotoCoverage, ResolvedLegacyFile,
};
use crate::vault::legacy_import::{
    deterministic_legacy_id, GalleryOverflowTrim, LegacyImportCounts, LegacyImportWarning,
    LegacyImportWarningKind,
};
use crate::vault::photo_coverage::{ActivityCategory, NormalizedFaceBox, PhotoTagSource};
use crate::vault::sync::compute_file_sha256;
use crate::vault::{Vault, VaultError};

// ============================================================================
// Photo Coverage & Biometric Separation Planning
// ============================================================================

fn map_legacy_category(
    raw_name: Option<&str>,
    activity_name: &str,
    warnings: &mut Vec<LegacyImportWarning>,
) -> Option<ActivityCategory> {
    let trimmed = raw_name.map(str::trim).filter(|s| !s.is_empty())?;
    match trimmed.to_ascii_lowercase().as_str() {
        "english" => Some(ActivityCategory::English),
        "ib" => Some(ActivityCategory::Ib),
        "art" => Some(ActivityCategory::Art),
        _ => {
            warnings.push(LegacyImportWarning {
                kind: LegacyImportWarningKind::UnknownActivityCategory,
                message: format!(
                    "Photo activity '{}' has unrecognized legacy category '{}'; imported with no category.",
                    activity_name, trimmed
                ),
            });
            None
        }
    }
}

fn normalize_photo_tag_source(raw: &str) -> PhotoTagSource {
    match raw.trim().to_ascii_lowercase().as_str() {
        "manual" => PhotoTagSource::Manual,
        "face chip" | "face_chip" => PhotoTagSource::FaceChip,
        "review queue" | "review_queue" => PhotoTagSource::ReviewQueue,
        "backfill" => PhotoTagSource::Backfill,
        "was a face tag" | "was_a_face_tag" => PhotoTagSource::WasAFaceTag,
        _ => PhotoTagSource::Manual,
    }
}

fn valid_face_box(
    bx: Option<f64>,
    by: Option<f64>,
    bw: Option<f64>,
    bh: Option<f64>,
) -> Option<NormalizedFaceBox> {
    let (Some(x), Some(y), Some(w), Some(h)) = (bx, by, bw, bh) else {
        return None;
    };
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return None;
    }
    let clamped_x = x.clamp(0.0, 1.0);
    let clamped_y = y.clamp(0.0, 1.0);
    let clamped_w = w.clamp(0.0, 1.0);
    let clamped_h = h.clamp(0.0, 1.0);
    if clamped_w <= 0.0 || clamped_h <= 0.0 {
        return None;
    }
    Some(NormalizedFaceBox::new(
        clamped_x, clamped_y, clamped_w, clamped_h,
    ))
}

fn compare_legacy_id_desc(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<i64>(), b.parse::<i64>()) {
        (Ok(ai), Ok(bi)) => bi.cmp(&ai),
        _ => b.cmp(a),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan_photo_coverage(
    vault: &Vault,
    pc_data: &LoadedPhotoCoverage,
    target_class_id: &str,
    pc_student_id_map: &HashMap<String, String>,
    resolved_student_names: &HashMap<String, String>,
    resolved_student_face_consent: &HashMap<String, bool>,
    preserve_face_consent: bool,
    import_photovault_inbox: bool,
    now: &str,
    counts: &mut LegacyImportCounts,
    estimated_copied_media_bytes: &mut u64,
    gallery_overflow_trims: &mut Vec<GalleryOverflowTrim>,
    warnings: &mut Vec<LegacyImportWarning>,
    planned_semesters: &mut Vec<PlannedSemester>,
    planned_activities: &mut Vec<PlannedPhotoActivity>,
    planned_rosters: &mut Vec<PlannedActivityRoster>,
    planned_photos: &mut Vec<PlannedClassroomPhoto>,
    planned_tags: &mut Vec<PlannedPhotoTag>,
    planned_selections: &mut Vec<PlannedPhotoReportSelection>,
    planned_done: &mut Vec<PlannedPhotoReportDone>,
    planned_notices: &mut Vec<PlannedPhotoReportNotice>,
    planned_face_refs: &mut Vec<PlannedFaceReference>,
    planned_face_rejections: &mut Vec<PlannedFaceRejection>,
    planned_face_dismissals: &mut Vec<PlannedFaceDismissal>,
) -> Result<(), VaultError> {
    // 1. Semesters (case-insensitive match against existing Vault semesters)
    let existing_semesters = vault.list_semesters(true)?;
    let mut existing_sem_by_key: HashMap<String, String> = existing_semesters
        .into_iter()
        .map(|s| (normalize_match_key(&s.name), s.id))
        .collect();
    let mut pc_sem_id_map: HashMap<String, String> = HashMap::new();
    let mut planned_sem_keys: HashMap<String, String> = HashMap::new();

    for sem in &pc_data.semesters {
        let key = normalize_match_key(&sem.name);
        if let Some(existing_id) = existing_sem_by_key.get(&key) {
            pc_sem_id_map.insert(sem.id.clone(), existing_id.clone());
            counts.semesters.already_imported_skipped += 1;
        } else if let Some(planned_id) = planned_sem_keys.get(&key) {
            pc_sem_id_map.insert(sem.id.clone(), planned_id.clone());
        } else {
            let mapped_id = deterministic_legacy_id(
                "photocoverage",
                &pc_data.fingerprint,
                "semesters",
                &sem.id,
            );
            let already_exists = row_exists_by_id(vault, "semesters", &mapped_id)?;
            if already_exists {
                counts.semesters.already_imported_skipped += 1;
            } else {
                counts.semesters.new_count += 1;
            }
            existing_sem_by_key.insert(key.clone(), mapped_id.clone());
            planned_sem_keys.insert(key, mapped_id.clone());
            pc_sem_id_map.insert(sem.id.clone(), mapped_id.clone());

            // Ensure CHECK (start_date IS NULL OR end_date IS NULL OR end_date >= start_date)
            let (start_date, end_date) = match (&sem.start_date, &sem.end_date) {
                (Some(s), Some(e)) if e < s => (Some(s.clone()), Some(s.clone())),
                (s, e) => (s.clone(), e.clone()),
            };

            planned_semesters.push(PlannedSemester {
                id: mapped_id,
                name: sem.name.clone(),
                start_date,
                end_date,
                archived: sem.archived,
                created_at: sem.created_at.clone(),
                updated_at: sem.updated_at.clone(),
                already_exists,
            });
        }
    }

    // 2. Photo Activities + optional covers
    let mut pc_act_id_map: HashMap<String, String> = HashMap::new();
    let mut pc_act_dates: HashMap<String, String> = HashMap::new();
    for act in &pc_data.activities {
        let Some(mapped_sem_id) = pc_sem_id_map.get(&act.semester_id).cloned() else {
            continue;
        };
        let mapped_id = deterministic_legacy_id(
            "photocoverage",
            &pc_data.fingerprint,
            "activities",
            &act.id,
        );
        let already_exists = row_exists_by_id(vault, "photo_activities", &mapped_id)?;
        if already_exists {
            counts.photo_activities.already_imported_skipped += 1;
        } else {
            counts.photo_activities.new_count += 1;
        }
        let category = map_legacy_category(act.category_name.as_deref(), &act.name, warnings);

        let mut cover_to_copy = None;
        if let Some(ref pic_rel) = act.picture_path {
            match resolve_legacy_relative_file(&pc_data.photo_vault_dir, pic_rel) {
                ResolvedLegacyFile::Present {
                    absolute_path,
                    size_bytes,
                    ..
                } => {
                    if already_exists {
                        counts.activity_covers.already_imported_skipped += 1;
                    } else {
                        let safe_filename = sanitize_single_filename(pic_rel, "cover.jpg");
                        let token = deterministic_legacy_id(
                            "photocoverage",
                            &pc_data.fingerprint,
                            "cover_token",
                            &act.id,
                        );
                        counts.activity_covers.new_count += 1;
                        *estimated_copied_media_bytes += size_bytes;
                        cover_to_copy = Some(PlannedMediaCopy {
                            source_path: absolute_path,
                            safe_filename,
                            token,
                        });
                    }
                }
                ResolvedLegacyFile::Missing => {
                    warnings.push(LegacyImportWarning {
                        kind: LegacyImportWarningKind::MissingSourceFile,
                        message: format!(
                            "Missing legacy cover image '{}' for activity '{}'; skipped cover.",
                            pic_rel, act.name
                        ),
                    });
                }
                ResolvedLegacyFile::UnsafePath(reason) => {
                    warnings.push(LegacyImportWarning {
                        kind: LegacyImportWarningKind::UnsafeSourcePath,
                        message: format!(
                            "Unsafe legacy cover path for activity '{}': {reason}",
                            act.name
                        ),
                    });
                }
            }
        }

        pc_act_id_map.insert(act.id.clone(), mapped_id.clone());
        pc_act_dates.insert(act.id.clone(), act.date.clone());
        planned_activities.push(PlannedPhotoActivity {
            id: mapped_id,
            class_id: target_class_id.to_string(),
            semester_id: mapped_sem_id,
            name: act.name.clone(),
            description: act.description.clone(),
            activity_date: act.date.clone(),
            category,
            created_at: act.created_at.clone(),
            updated_at: act.updated_at.clone(),
            already_exists,
            cover_to_copy,
        });
    }

    // 3. Activity Rosters (exact manual photo_count values)
    let mut seen_rosters: HashSet<(String, String)> = HashSet::new();
    for r in &pc_data.roster {
        let Some(mapped_act_id) = pc_act_id_map.get(&r.activity_id).cloned() else {
            continue;
        };
        let Some(mapped_stu_id) = pc_student_id_map.get(&r.student_id).cloned() else {
            continue;
        };
        if !seen_rosters.insert((mapped_act_id.clone(), mapped_stu_id.clone())) {
            continue;
        }
        let already_exists = pair_exists(
            vault,
            "activity_rosters",
            "activity_id",
            &mapped_act_id,
            "student_id",
            &mapped_stu_id,
        )?;
        if already_exists {
            counts.activity_rosters.already_imported_skipped += 1;
        } else {
            counts.activity_rosters.new_count += 1;
        }
        planned_rosters.push(PlannedActivityRoster {
            activity_id: mapped_act_id,
            student_id: mapped_stu_id,
            photo_count: r.photo_count.max(0),
            already_exists,
        });
    }

    // Build index of existing classroom_photos by (activity_id, content_sha256) for duplicate detection
    let mut existing_photo_by_act_sha: HashMap<(Option<String>, String), String> = HashMap::new();
    {
        let mut stmt = vault
            .conn
            .prepare("SELECT id, activity_id, content_sha256 FROM classroom_photos")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for r in rows {
            let (id, act_id, sha) = r?;
            existing_photo_by_act_sha.insert((act_id, sha.to_ascii_lowercase()), id);
        }
    }

    // 4. Classroom Photos
    let mut pc_photo_id_map: HashMap<String, String> = HashMap::new();
    let mut skipped_photo_legacy_ids: HashSet<String> = HashSet::new();

    for photo in &pc_data.photos {
        let mapped_act_id = match photo.activity_id.as_deref() {
            Some(legacy_act_id) => match pc_act_id_map.get(legacy_act_id) {
                Some(id) => Some(id.clone()),
                None => {
                    skipped_photo_legacy_ids.insert(photo.id.clone());
                    continue;
                }
            },
            None => None,
        };

        let deterministic_photo_id = deterministic_legacy_id(
            "photocoverage",
            &pc_data.fingerprint,
            "photos",
            &photo.id,
        );

        match resolve_legacy_relative_file(&pc_data.photo_vault_dir, &photo.relative_path) {
            ResolvedLegacyFile::Present {
                absolute_path,
                size_bytes,
                mtime_iso,
            } => {
                // Check ID match first, then (activity_id, content_sha256) duplicate detection
                if row_exists_by_id(vault, "classroom_photos", &deterministic_photo_id)? {
                    counts.classroom_photos.already_imported_skipped += 1;
                    pc_photo_id_map.insert(photo.id.clone(), deterministic_photo_id);
                    continue;
                }

                let sha256 = compute_file_sha256(&absolute_path)?.to_ascii_lowercase();
                if let Some(existing_photo_id) =
                    existing_photo_by_act_sha.get(&(mapped_act_id.clone(), sha256.clone()))
                {
                    counts.classroom_photos.already_imported_skipped += 1;
                    pc_photo_id_map.insert(photo.id.clone(), existing_photo_id.clone());
                    continue;
                }

                counts.classroom_photos.new_count += 1;
                *estimated_copied_media_bytes += size_bytes;
                existing_photo_by_act_sha
                    .insert((mapped_act_id.clone(), sha256), deterministic_photo_id.clone());
                pc_photo_id_map.insert(photo.id.clone(), deterministic_photo_id.clone());

                let safe_filename = sanitize_single_filename(&photo.original_filename, "photo.jpg");
                let captured_at = photo.captured_at.clone().or_else(|| mtime_iso.clone());
                let created_at = photo
                    .created_at
                    .clone()
                    .or_else(|| {
                        photo
                            .activity_id
                            .as_deref()
                            .and_then(|aid| pc_act_dates.get(aid))
                            .map(|d| format!("{d}T00:00:00Z"))
                    })
                    .or_else(|| mtime_iso.clone())
                    .unwrap_or_else(|| now.to_string());
                let updated_at = photo
                    .updated_at
                    .clone()
                    .unwrap_or_else(|| created_at.clone());

                planned_photos.push(PlannedClassroomPhoto {
                    id: deterministic_photo_id,
                    activity_id: mapped_act_id,
                    source_path: absolute_path,
                    safe_filename,
                    original_filename: photo.original_filename.clone(),
                    captured_at,
                    created_at,
                    updated_at,
                    already_exists: false,
                });
            }
            ResolvedLegacyFile::Missing => {
                // If already imported previously into Vault, keep mapping without warning
                if row_exists_by_id(vault, "classroom_photos", &deterministic_photo_id)? {
                    counts.classroom_photos.already_imported_skipped += 1;
                    pc_photo_id_map.insert(photo.id.clone(), deterministic_photo_id);
                    continue;
                }
                skipped_photo_legacy_ids.insert(photo.id.clone());
                warnings.push(LegacyImportWarning {
                    kind: LegacyImportWarningKind::MissingSourceFile,
                    message: format!(
                        "Missing legacy photo file '{}' (photo ID {}); skipped photo and dependent tags/selections.",
                        photo.relative_path, photo.id
                    ),
                });
            }
            ResolvedLegacyFile::UnsafePath(reason) => {
                skipped_photo_legacy_ids.insert(photo.id.clone());
                warnings.push(LegacyImportWarning {
                    kind: LegacyImportWarningKind::UnsafeSourcePath,
                    message: format!(
                        "Rejected unsafe legacy photo path (photo ID {}): {reason}",
                        photo.id
                    ),
                });
            }
        }
    }

    // 4b. Optional PhotoVault/inbox/ images as Unassigned Classroom Photos
    if import_photovault_inbox {
        for inbox_img in &pc_data.inbox_images {
            let det_id = deterministic_legacy_id(
                "photocoverage",
                &pc_data.fingerprint,
                "inbox",
                &inbox_img.relative_path,
            );
            if row_exists_by_id(vault, "classroom_photos", &det_id)? {
                counts.unassigned_inbox_photos.already_imported_skipped += 1;
                continue;
            }
            let sha256 = compute_file_sha256(&inbox_img.absolute_path)?.to_ascii_lowercase();
            if existing_photo_by_act_sha.contains_key(&(None, sha256.clone())) {
                counts.unassigned_inbox_photos.already_imported_skipped += 1;
                continue;
            }
            counts.unassigned_inbox_photos.new_count += 1;
            *estimated_copied_media_bytes += inbox_img.size_bytes;
            existing_photo_by_act_sha.insert((None, sha256), det_id.clone());

            let safe_filename = sanitize_single_filename(&inbox_img.filename, "inbox_photo.jpg");
            let created_at = inbox_img
                .mtime_iso
                .clone()
                .unwrap_or_else(|| now.to_string());
            planned_photos.push(PlannedClassroomPhoto {
                id: det_id,
                activity_id: None,
                source_path: inbox_img.absolute_path.clone(),
                safe_filename,
                original_filename: inbox_img.filename.clone(),
                captured_at: inbox_img.mtime_iso.clone(),
                created_at: created_at.clone(),
                updated_at: created_at,
                already_exists: false,
            });
        }
    }

    // 5. Photo Tags (preserving provenance & normalized face boxes when preserve_face_consent=true,
    //    or demoting face-bound tags to 'was a face tag' with NULL face box when false)
    let mut seen_tags: HashSet<(String, String)> = HashSet::new();
    for tag in &pc_data.photo_tags {
        if skipped_photo_legacy_ids.contains(&tag.photo_id) {
            continue;
        }
        let Some(mapped_photo_id) = pc_photo_id_map.get(&tag.photo_id).cloned() else {
            continue;
        };
        let Some(mapped_student_id) = pc_student_id_map.get(&tag.student_id).cloned() else {
            continue;
        };
        if !seen_tags.insert((mapped_photo_id.clone(), mapped_student_id.clone())) {
            continue;
        }

        let already_exists = pair_exists(
            vault,
            "photo_tags",
            "photo_id",
            &mapped_photo_id,
            "student_id",
            &mapped_student_id,
        )?;
        if already_exists {
            counts.photo_tags.already_imported_skipped += 1;
        } else {
            counts.photo_tags.new_count += 1;
        }

        let base_source = normalize_photo_tag_source(&tag.source);
        let face_from_same_photo = tag
            .face_id
            .as_deref()
            .and_then(|fid| pc_data.faces.get(fid))
            .filter(|f| f.photo_id.as_deref() == Some(tag.photo_id.as_str()));

        let resolved_box = face_from_same_photo
            .and_then(|f| valid_face_box(f.box_x, f.box_y, f.box_w, f.box_h))
            .or_else(|| {
                tag.direct_box
                    .and_then(|(x, y, w, h)| valid_face_box(Some(x), Some(y), Some(w), Some(h)))
            });

        let student_consented = resolved_student_face_consent
            .get(&mapped_student_id)
            .copied()
            .unwrap_or(false);

        let is_face_bound = tag.face_id.is_some()
            || base_source.is_face_bound()
            || resolved_box.is_some();

        let (final_source, final_box) = if base_source == PhotoTagSource::WasAFaceTag {
            (PhotoTagSource::WasAFaceTag, None)
        } else if preserve_face_consent && student_consented {
            (base_source, resolved_box)
        } else if is_face_bound {
            (PhotoTagSource::WasAFaceTag, None)
        } else {
            (base_source, None)
        };

        planned_tags.push(PlannedPhotoTag {
            photo_id: mapped_photo_id,
            student_id: mapped_student_id,
            source: final_source,
            face_box: final_box,
            created_at: tag.created_at.clone(),
            updated_at: tag.updated_at.clone(),
            already_exists,
        });
    }

    // 6. Report Selections
    let mut seen_selections: HashSet<(String, String)> = HashSet::new();
    for sel in &pc_data.report_selections {
        if skipped_photo_legacy_ids.contains(&sel.photo_id) {
            continue;
        }
        let Some(mapped_student_id) = pc_student_id_map.get(&sel.student_id).cloned() else {
            continue;
        };
        let Some(mapped_photo_id) = pc_photo_id_map.get(&sel.photo_id).cloned() else {
            continue;
        };
        if !seen_selections.insert((mapped_student_id.clone(), mapped_photo_id.clone())) {
            continue;
        }
        let already_exists = pair_exists(
            vault,
            "photo_report_selections",
            "student_id",
            &mapped_student_id,
            "photo_id",
            &mapped_photo_id,
        )?;
        if already_exists {
            counts.photo_report_selections.already_imported_skipped += 1;
        } else {
            counts.photo_report_selections.new_count += 1;
        }
        planned_selections.push(PlannedPhotoReportSelection {
            student_id: mapped_student_id,
            photo_id: mapped_photo_id,
            created_at: sel.created_at.clone(),
            already_exists,
        });
    }

    // 7. Report Done Sign-offs
    let mut seen_done: HashSet<(String, String)> = HashSet::new();
    for d in &pc_data.report_done {
        let Some(mapped_student_id) = pc_student_id_map.get(&d.student_id).cloned() else {
            continue;
        };
        let Some(mapped_sem_id) = pc_sem_id_map.get(&d.semester_id).cloned() else {
            continue;
        };
        if !seen_done.insert((mapped_student_id.clone(), mapped_sem_id.clone())) {
            continue;
        }
        let already_exists = pair_exists(
            vault,
            "photo_report_done",
            "student_id",
            &mapped_student_id,
            "semester_id",
            &mapped_sem_id,
        )?;
        if already_exists {
            counts.photo_report_done.already_imported_skipped += 1;
        } else {
            counts.photo_report_done.new_count += 1;
        }
        planned_done.push(PlannedPhotoReportDone {
            student_id: mapped_student_id,
            semester_id: mapped_sem_id,
            signed_off_at: d.signed_off_at.clone(),
            already_exists,
        });
    }

    // 8. Report Notices
    for notice in &pc_data.report_notices {
        let mapped_id = deterministic_legacy_id(
            "photocoverage",
            &pc_data.fingerprint,
            "report_notices",
            &notice.id,
        );
        let already_exists = row_exists_by_id(vault, "photo_report_notices", &mapped_id)?;
        if already_exists {
            counts.photo_report_notices.already_imported_skipped += 1;
        } else {
            counts.photo_report_notices.new_count += 1;
        }
        planned_notices.push(PlannedPhotoReportNotice {
            id: mapped_id,
            message: notice.message.clone(),
            created_at: notice.created_at.clone(),
            already_exists,
        });
    }

    // 9. Biometric Metadata (ONLY when preserve_face_consent == true; NEVER raw embeddings!)
    if preserve_face_consent {
        // Consented legacy student IDs
        let consented_legacy_students: HashSet<&str> = pc_data
            .students
            .iter()
            .filter(|s| s.face_consent)
            .map(|s| s.id.as_str())
            .collect();

        // Group legacy face_references by mapped student_id
        struct RefCandidate {
            ref_id: String,
            legacy_face_id: String,
            is_enrolment: bool,
            added_at: String,
            kind: PlannedFaceReferenceKind,
            face_box: NormalizedFaceBox,
            already_exists: bool,
        }

        let mut refs_by_student: BTreeMap<String, Vec<RefCandidate>> = BTreeMap::new();

        for fref in &pc_data.face_references {
            if !consented_legacy_students.contains(fref.student_id.as_str()) {
                continue;
            }
            let Some(mapped_student_id) = pc_student_id_map.get(&fref.student_id).cloned() else {
                continue;
            };
            if !resolved_student_face_consent
                .get(&mapped_student_id)
                .copied()
                .unwrap_or(false)
            {
                continue;
            }
            let Some(face) = pc_data.faces.get(&fref.face_id) else {
                continue;
            };
            let Some(face_box) = valid_face_box(face.box_x, face.box_y, face.box_w, face.box_h)
            else {
                continue;
            };

            let ref_id = deterministic_legacy_id(
                "photocoverage",
                &pc_data.fingerprint,
                "face_references",
                &fref.legacy_key,
            );
            let already_exists = row_exists_by_id(vault, "face_references", &ref_id)?;

            // Enrolment-backed ref: faces.student_id IS NOT NULL + faces.source_path
            if face.student_id.is_some() {
                if let Some(ref src_rel) = face.source_path {
                    match resolve_legacy_relative_file(&pc_data.photo_vault_dir, src_rel) {
                        ResolvedLegacyFile::Present {
                            absolute_path,
                            size_bytes,
                            ..
                        } => {
                            let safe_filename =
                                sanitize_single_filename(src_rel, "enrolment.jpg");
                            refs_by_student
                                .entry(mapped_student_id)
                                .or_default()
                                .push(RefCandidate {
                                    ref_id,
                                    legacy_face_id: fref.face_id.clone(),
                                    is_enrolment: true,
                                    added_at: fref.added_at.clone(),
                                    kind: PlannedFaceReferenceKind::Enrolment {
                                        source_path: absolute_path,
                                        safe_filename,
                                        size_bytes,
                                    },
                                    face_box,
                                    already_exists,
                                });
                        }
                        ResolvedLegacyFile::Missing => {
                            if already_exists {
                                // Already present in Vault from prior run
                                refs_by_student
                                    .entry(mapped_student_id)
                                    .or_default()
                                    .push(RefCandidate {
                                        ref_id,
                                        legacy_face_id: fref.face_id.clone(),
                                        is_enrolment: true,
                                        added_at: fref.added_at.clone(),
                                        kind: PlannedFaceReferenceKind::Enrolment {
                                            source_path: PathBuf::new(),
                                            safe_filename: "enrolment.jpg".to_string(),
                                            size_bytes: 0,
                                        },
                                        face_box,
                                        already_exists: true,
                                    });
                            } else {
                                warnings.push(LegacyImportWarning {
                                    kind: LegacyImportWarningKind::MissingSourceFile,
                                    message: format!(
                                        "Missing legacy enrolment portrait '{}' (face ID {}); skipped reference.",
                                        src_rel, face.id
                                    ),
                                });
                            }
                        }
                        ResolvedLegacyFile::UnsafePath(reason) => {
                            warnings.push(LegacyImportWarning {
                                kind: LegacyImportWarningKind::UnsafeSourcePath,
                                message: format!(
                                    "Unsafe legacy enrolment path (face ID {}): {reason}",
                                    face.id
                                ),
                            });
                        }
                    }
                    continue;
                }
            }

            // Photo-backed ref: faces.photo_id IS NOT NULL
            if let Some(ref legacy_photo_id) = face.photo_id {
                if skipped_photo_legacy_ids.contains(legacy_photo_id) {
                    continue;
                }
                let Some(mapped_photo_id) = pc_photo_id_map.get(legacy_photo_id).cloned() else {
                    continue;
                };
                refs_by_student
                    .entry(mapped_student_id)
                    .or_default()
                    .push(RefCandidate {
                        ref_id,
                        legacy_face_id: fref.face_id.clone(),
                        is_enrolment: false,
                        added_at: fref.added_at.clone(),
                        kind: PlannedFaceReferenceKind::Photo {
                            photo_id: mapped_photo_id,
                        },
                        face_box,
                        already_exists,
                    });
            }
        }

        // Enforce GALLERY_CAP = 20 per student: enrolment portraits first, then newest photo refs
        for (mapped_student_id, mut candidates) in refs_by_student {
            candidates.sort_by(|a, b| {
                b.is_enrolment
                    .cmp(&a.is_enrolment)
                    .then_with(|| b.added_at.cmp(&a.added_at))
                    .then_with(|| compare_legacy_id_desc(&a.legacy_face_id, &b.legacy_face_id))
            });

            // Count pre-existing non-legacy references for this student
            let candidate_ids: HashSet<&str> =
                candidates.iter().map(|c| c.ref_id.as_str()).collect();
            let mut existing_other_refs: usize = 0;
            {
                let mut stmt = vault
                    .conn
                    .prepare("SELECT id FROM face_references WHERE student_id = ?1")?;
                let rows = stmt.query_map(params![&mapped_student_id], |row| {
                    row.get::<_, String>(0)
                })?;
                for r in rows {
                    let existing_id = r?;
                    if !candidate_ids.contains(existing_id.as_str()) {
                        existing_other_refs += 1;
                    }
                }
            }

            let legacy_total = candidates.len();
            let allowed_legacy_slots = GALLERY_CAP.saturating_sub(existing_other_refs);
            let kept_count = legacy_total.min(allowed_legacy_slots);
            let trimmed_count = legacy_total.saturating_sub(kept_count);

            if trimmed_count > 0 {
                let student_name = resolved_student_names
                    .get(&mapped_student_id)
                    .cloned()
                    .unwrap_or_else(|| mapped_student_id.clone());
                gallery_overflow_trims.push(GalleryOverflowTrim {
                    student_id: mapped_student_id.clone(),
                    student_name: student_name.clone(),
                    legacy_reference_count: legacy_total,
                    kept_reference_count: kept_count,
                    trimmed_count,
                });
                warnings.push(LegacyImportWarning {
                    kind: LegacyImportWarningKind::GalleryCapTrimmed,
                    message: format!(
                        "Student '{}' had {} legacy face references; kept {} (enrolments first, then newest photo refs) and trimmed {} to enforce GALLERY_CAP = {}.",
                        student_name, legacy_total, kept_count, trimmed_count, GALLERY_CAP
                    ),
                });
            }

            for cand in candidates.into_iter().take(kept_count) {
                if cand.already_exists {
                    counts.face_references.already_imported_skipped += 1;
                    if cand.is_enrolment {
                        counts.face_enrolments.already_imported_skipped += 1;
                    }
                } else {
                    counts.face_references.new_count += 1;
                    if let PlannedFaceReferenceKind::Enrolment { size_bytes, .. } = &cand.kind {
                        counts.face_enrolments.new_count += 1;
                        *estimated_copied_media_bytes += *size_bytes;
                    }
                }
                planned_face_refs.push(PlannedFaceReference {
                    id: cand.ref_id,
                    student_id: mapped_student_id.clone(),
                    kind: cand.kind,
                    face_box: cand.face_box,
                    added_at: cand.added_at,
                    already_exists: cand.already_exists,
                });
            }
        }

        // Face Rejections (joining faces where photo_id IS NOT NULL)
        for rej in &pc_data.face_rejections {
            let Some(mapped_student_id) = pc_student_id_map.get(&rej.student_id).cloned() else {
                continue;
            };
            let Some(face) = pc_data.faces.get(&rej.face_id) else {
                continue;
            };
            let Some(ref legacy_photo_id) = face.photo_id else {
                continue;
            };
            if skipped_photo_legacy_ids.contains(legacy_photo_id) {
                continue;
            }
            let Some(mapped_photo_id) = pc_photo_id_map.get(legacy_photo_id).cloned() else {
                continue;
            };
            let Some(face_box) = valid_face_box(face.box_x, face.box_y, face.box_w, face.box_h)
            else {
                continue;
            };
            let mapped_id = deterministic_legacy_id(
                "photocoverage",
                &pc_data.fingerprint,
                "face_rejections",
                &rej.legacy_key,
            );
            let already_exists = row_exists_by_id(vault, "face_rejections", &mapped_id)?;
            if already_exists {
                counts.face_rejections.already_imported_skipped += 1;
            } else {
                counts.face_rejections.new_count += 1;
            }
            planned_face_rejections.push(PlannedFaceRejection {
                id: mapped_id,
                photo_id: mapped_photo_id,
                student_id: mapped_student_id,
                face_box,
                created_at: rej.created_at.clone(),
                already_exists,
            });
        }

        // Face Dismissals (faces where photo_id IS NOT NULL AND dismissed = 1)
        for face in &pc_data.faces_ordered {
            if !face.dismissed {
                continue;
            }
            let Some(ref legacy_photo_id) = face.photo_id else {
                continue;
            };
            if skipped_photo_legacy_ids.contains(legacy_photo_id) {
                continue;
            }
            let Some(mapped_photo_id) = pc_photo_id_map.get(legacy_photo_id).cloned() else {
                continue;
            };
            let Some(face_box) = valid_face_box(face.box_x, face.box_y, face.box_w, face.box_h)
            else {
                continue;
            };
            let mapped_id = deterministic_legacy_id(
                "photocoverage",
                &pc_data.fingerprint,
                "face_dismissals",
                &face.id,
            );
            let already_exists = row_exists_by_id(vault, "face_dismissals", &mapped_id)?;
            if already_exists {
                counts.face_dismissals.already_imported_skipped += 1;
            } else {
                counts.face_dismissals.new_count += 1;
            }
            planned_face_dismissals.push(PlannedFaceDismissal {
                id: mapped_id,
                photo_id: mapped_photo_id,
                face_box,
                created_at: face.created_at.clone(),
                already_exists,
            });
        }
    }

    Ok(())
}
