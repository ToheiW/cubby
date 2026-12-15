use std::collections::HashMap;
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{params, TransactionBehavior};

use crate::vault::classroom_media::ClassroomMediaTarget;
use crate::vault::fieldnotes::seed_starter_report_sections_in_tx;
use crate::vault::legacy_import::planner::{LegacyImportPlan, PlannedFaceReferenceKind};
use crate::vault::legacy_import::LegacyImportResult;
use crate::vault::sync::{
    compute_file_sha256, validate_classroom_photo_relative_path, verify_ancestors_no_symlinks,
};
use crate::vault::{Vault, VaultError};

struct StagedFile {
    relative_path: String,
    sha256: String,
    size_bytes: i64,
}

fn stage_media_file(
    vault: &Vault,
    source_path: &Path,
    safe_filename: &str,
    target: &ClassroomMediaTarget,
    staged_paths: &mut Vec<String>,
) -> Result<StagedFile, VaultError> {
    let source_meta = fs::metadata(source_path)
        .map_err(|_| VaultError::InvalidSourceFile(source_path.to_path_buf()))?;
    if !source_meta.is_file() {
        return Err(VaultError::InvalidSourceFile(source_path.to_path_buf()));
    }
    let expected_size = source_meta.len();

    let relative_path = target.build_relative_path(safe_filename)?;
    let (_, clean_rel) = validate_classroom_photo_relative_path(&relative_path)?;
    verify_ancestors_no_symlinks(vault.root(), &clean_rel)?;

    let classroom_root = vault.classroom_photos_dir();
    fs::create_dir_all(&classroom_root)?;
    let dest_path = vault.root().join(&clean_rel);
    let parent_dir = dest_path.parent().ok_or_else(|| {
        VaultError::Validation(format!(
            "Invalid classroom media destination path: '{relative_path}'"
        ))
    })?;
    fs::create_dir_all(parent_dir)?;

    let canon_root = fs::canonicalize(&classroom_root)?;
    let canon_parent = fs::canonicalize(parent_dir)?;
    if !canon_parent.starts_with(&canon_root) || canon_parent == canon_root {
        return Err(VaultError::Validation(format!(
            "Classroom media destination escapes classroom_photos/: '{relative_path}'"
        )));
    }

    let canonical_dest = canon_parent.join(safe_filename);
    if let Ok(meta) = fs::symlink_metadata(&canonical_dest) {
        if meta.file_type().is_symlink() {
            return Err(VaultError::Validation(format!(
                "Refusing to overwrite symlink at classroom media path: '{relative_path}'"
            )));
        }
    }

    fs::copy(source_path, &canonical_dest)?;
    // Record immediately so any subsequent error cleans it up.
    staged_paths.push(relative_path.clone());

    let dest_meta = fs::metadata(&canonical_dest)?;
    if !dest_meta.is_file() || dest_meta.len() != expected_size {
        return Err(VaultError::Io(std::io::Error::other(format!(
            "Copied classroom media size verification failed for '{}'",
            source_path.display()
        ))));
    }

    let sha256 = compute_file_sha256(&canonical_dest)?;
    Ok(StagedFile {
        relative_path,
        sha256,
        size_bytes: dest_meta.len() as i64,
    })
}

fn cleanup_staged_media(vault: &Vault, staged_paths: &[String]) {
    for rel in staged_paths.iter().rev() {
        let _ = vault.rollback_classroom_media(rel);
    }
}

pub(super) fn execute_import_plan(
    vault: &mut Vault,
    plan: &LegacyImportPlan,
) -> Result<LegacyImportResult, VaultError> {
    let mut staged_paths: Vec<String> = Vec::new();

    match execute_import_plan_inner(
        vault,
        plan,
        &mut staged_paths,
        #[cfg(test)]
        None,
    ) {
        Ok(result) => Ok(result),
        Err(err) => {
            cleanup_staged_media(vault, &staged_paths);
            Err(err)
        }
    }
}

#[cfg(test)]
pub(super) fn execute_import_plan_with_fault(
    vault: &mut Vault,
    plan: &LegacyImportPlan,
    fault_injection: Option<&str>,
) -> Result<LegacyImportResult, VaultError> {
    let mut staged_paths: Vec<String> = Vec::new();

    match execute_import_plan_inner(vault, plan, &mut staged_paths, fault_injection) {
        Ok(result) => Ok(result),
        Err(err) => {
            cleanup_staged_media(vault, &staged_paths);
            Err(err)
        }
    }
}

fn execute_import_plan_inner(
    vault: &mut Vault,
    plan: &LegacyImportPlan,
    staged_paths: &mut Vec<String>,
    #[cfg(test)] fault_injection: Option<&str>,
) -> Result<LegacyImportResult, VaultError> {
    let now = Utc::now().to_rfc3339();
    let mut copied_media_files: usize = 0;
    let mut copied_media_bytes: u64 = 0;

    // ------------------------------------------------------------------------
    // Phase 1: Stage & SHA-256 verify all new media files before SQLite commit
    // ------------------------------------------------------------------------
    let mut staged_avatars: HashMap<String, StagedFile> = HashMap::new();
    for stu in &plan.students {
        if let Some(ref media) = stu.avatar_to_copy {
            let staged = stage_media_file(
                vault,
                &media.source_path,
                &media.safe_filename,
                &ClassroomMediaTarget::Avatar {
                    student_id: stu.id.clone(),
                    token: media.token.clone(),
                },
                staged_paths,
            )?;
            copied_media_files += 1;
            copied_media_bytes += staged.size_bytes as u64;
            staged_avatars.insert(stu.id.clone(), staged);
        }
    }

    let mut staged_covers: HashMap<String, StagedFile> = HashMap::new();
    for act in &plan.photo_activities {
        if let Some(ref media) = act.cover_to_copy {
            let staged = stage_media_file(
                vault,
                &media.source_path,
                &media.safe_filename,
                &ClassroomMediaTarget::Cover {
                    activity_id: act.id.clone(),
                    token: media.token.clone(),
                },
                staged_paths,
            )?;
            copied_media_files += 1;
            copied_media_bytes += staged.size_bytes as u64;
            staged_covers.insert(act.id.clone(), staged);
        }
    }

    let mut staged_photos: HashMap<String, StagedFile> = HashMap::new();
    for photo in &plan.classroom_photos {
        if photo.already_exists {
            continue;
        }
        let staged = stage_media_file(
            vault,
            &photo.source_path,
            &photo.safe_filename,
            &ClassroomMediaTarget::Photo {
                photo_id: photo.id.clone(),
            },
            staged_paths,
        )?;
        copied_media_files += 1;
        copied_media_bytes += staged.size_bytes as u64;
        staged_photos.insert(photo.id.clone(), staged);
    }

    let mut staged_enrolments: HashMap<String, StagedFile> = HashMap::new();
    for fref in &plan.face_references {
        if fref.already_exists {
            continue;
        }
        if let PlannedFaceReferenceKind::Enrolment {
            ref source_path,
            ref safe_filename,
            ..
        } = fref.kind
        {
            let staged = stage_media_file(
                vault,
                source_path,
                safe_filename,
                &ClassroomMediaTarget::Enrolment {
                    face_ref_id: fref.id.clone(),
                },
                staged_paths,
            )?;
            copied_media_files += 1;
            copied_media_bytes += staged.size_bytes as u64;
            staged_enrolments.insert(fref.id.clone(), staged);
        }
    }

    // ------------------------------------------------------------------------
    // Phase 2: Single Atomic SQLite Transaction (normal HLC triggers active)
    // ------------------------------------------------------------------------
    let tx = vault
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;

    // 1. Classes + starter Report Sections for newly created Classes
    for cls in &plan.classes {
        if cls.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                cls.id,
                cls.name,
                cls.academic_year,
                cls.coverage_radar_target,
                if cls.archived { 1 } else { 0 },
                cls.created_at,
                cls.updated_at,
            ],
        )?;
        if cls.seed_starter_sections {
            seed_starter_report_sections_in_tx(&tx, &cls.id, &cls.created_at)?;
        }
    }

    // 2. Learning Domains
    for dom in &plan.learning_domains {
        if dom.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO learning_domains (id, name, color_token, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![dom.id, dom.name, dom.color_token, dom.created_at],
        )?;
    }

    // 3. Students (create new, or minimally backfill missing avatar / consent upgrade on existing)
    for stu in &plan.students {
        let staged_avatar = staged_avatars.get(&stu.id);
        if !stu.already_exists {
            tx.execute(
                "INSERT INTO students (
                     id, class_id, full_name, short_name, aliases_json, pronouns,
                     avatar_color, avatar_relative_path, avatar_sha256,
                     active, face_consent, created_at, updated_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    stu.id,
                    stu.class_id,
                    stu.full_name,
                    stu.short_name,
                    stu.aliases_json,
                    stu.pronouns,
                    stu.avatar_color,
                    staged_avatar.map(|s| s.relative_path.as_str()),
                    staged_avatar.map(|s| s.sha256.as_str()),
                    if stu.active { 1 } else { 0 },
                    if stu.face_consent { 1 } else { 0 },
                    stu.created_at,
                    stu.updated_at,
                ],
            )?;
        } else if staged_avatar.is_some() || stu.upgrade_existing_face_consent {
            if let Some(av) = staged_avatar {
                tx.execute(
                    "UPDATE students
                     SET avatar_relative_path = COALESCE(avatar_relative_path, ?2),
                         avatar_sha256 = COALESCE(avatar_sha256, ?3),
                         face_consent = CASE WHEN ?4 = 1 THEN 1 ELSE face_consent END,
                         updated_at = ?5
                     WHERE id = ?1",
                    params![
                        stu.id,
                        av.relative_path,
                        av.sha256,
                        if stu.upgrade_existing_face_consent { 1 } else { 0 },
                        now,
                    ],
                )?;
            } else if stu.upgrade_existing_face_consent {
                tx.execute(
                    "UPDATE students
                     SET face_consent = 1, updated_at = ?2
                     WHERE id = ?1 AND face_consent = 0",
                    params![stu.id, now],
                )?;
            }
        }
    }

    // 4. Observations + links
    for obs in &plan.observations {
        if obs.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO observations (
                 id, class_id, raw_text, is_quote, is_milestone, starred,
                 context_text, observed_at, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                obs.id,
                obs.class_id,
                obs.raw_text,
                if obs.is_quote { 1 } else { 0 },
                if obs.is_milestone { 1 } else { 0 },
                if obs.starred { 1 } else { 0 },
                obs.context_text,
                obs.observed_at,
                obs.created_at,
                obs.updated_at,
            ],
        )?;
        for sid in &obs.student_ids {
            tx.execute(
                "INSERT OR IGNORE INTO observation_students (observation_id, student_id)
                 VALUES (?1, ?2)",
                params![obs.id, sid],
            )?;
        }
        for did in &obs.domain_ids {
            tx.execute(
                "INSERT OR IGNORE INTO observation_domains (observation_id, domain_id)
                 VALUES (?1, ?2)",
                params![obs.id, did],
            )?;
        }
    }

    // 5. Unsorted Notes
    for note in &plan.unsorted_notes {
        if note.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO unsorted_notes (id, class_id, raw_text, source, captured_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                note.id,
                note.class_id,
                note.raw_text,
                note.source,
                note.captured_at,
                note.created_at,
                note.updated_at,
            ],
        )?;
    }

    // 6. Monthly Reports (both real and synthesized orphan reports) + report_observations
    for rep in &plan.monthly_reports {
        if rep.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO monthly_reports (
                 id, class_id, student_id, period_start, period_end, period_label,
                 status, draft_text, teacher_edited, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                rep.id,
                rep.class_id,
                rep.student_id,
                rep.period_start,
                rep.period_end,
                rep.period_label,
                rep.status,
                rep.draft_text,
                if rep.teacher_edited { 1 } else { 0 },
                rep.created_at,
                rep.updated_at,
            ],
        )?;
        for oid in &rep.observation_ids {
            tx.execute(
                "INSERT OR IGNORE INTO report_observations (report_id, observation_id)
                 VALUES (?1, ?2)",
                params![rep.id, oid],
            )?;
        }
    }

    // 7. Collation Groups + collation_group_observations
    for cg in &plan.collation_groups {
        if cg.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO collation_groups (
                 id, monthly_report_id, student_id, group_type, summary_text,
                 teacher_edited, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                cg.id,
                cg.monthly_report_id,
                cg.student_id,
                cg.group_type,
                cg.summary_text,
                if cg.teacher_edited { 1 } else { 0 },
                cg.created_at,
                cg.updated_at,
            ],
        )?;
        for oid in &cg.observation_ids {
            tx.execute(
                "INSERT OR IGNORE INTO collation_group_observations (group_id, observation_id)
                 VALUES (?1, ?2)",
                params![cg.id, oid],
            )?;
        }
    }

    // 8. Collation Observation Overrides
    for ov in &plan.collation_overrides {
        if ov.already_exists {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO collation_observation_overrides (monthly_report_id, observation_id)
             VALUES (?1, ?2)",
            params![ov.monthly_report_id, ov.observation_id],
        )?;
    }

    // 9. Semesters
    for sem in &plan.semesters {
        if sem.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                sem.id,
                sem.name,
                sem.start_date,
                sem.end_date,
                if sem.archived { 1 } else { 0 },
                sem.created_at,
                sem.updated_at,
            ],
        )?;
    }

    // 10. Photo Activities
    for act in &plan.photo_activities {
        if act.already_exists {
            continue;
        }
        let staged_cover = staged_covers.get(&act.id);
        tx.execute(
            "INSERT INTO photo_activities (
                 id, class_id, semester_id, name, description,
                 cover_relative_path, cover_sha256, activity_date, category,
                 created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                act.id,
                act.class_id,
                act.semester_id,
                act.name,
                act.description,
                staged_cover.map(|c| c.relative_path.as_str()),
                staged_cover.map(|c| c.sha256.as_str()),
                act.activity_date,
                act.category.map(|c| c.as_str()),
                act.created_at,
                act.updated_at,
            ],
        )?;
    }

    // 11. Activity Rosters
    for r in &plan.activity_rosters {
        if r.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO activity_rosters (activity_id, student_id, photo_count)
             VALUES (?1, ?2, ?3)",
            params![r.activity_id, r.student_id, r.photo_count],
        )?;
    }

    // 12. Classroom Photos (relying on SQLite default for `file_pruned` when migration 0011 is present)
    for photo in &plan.classroom_photos {
        if photo.already_exists {
            continue;
        }
        let staged = staged_photos.get(&photo.id).ok_or_else(|| {
            VaultError::Validation(format!("Missing staged file for photo '{}'", photo.id))
        })?;
        tx.execute(
            "INSERT INTO classroom_photos (
                 id, activity_id, relative_path, content_sha256, size_bytes,
                 original_filename, captured_at, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                photo.id,
                photo.activity_id,
                staged.relative_path,
                staged.sha256,
                staged.size_bytes,
                photo.original_filename,
                photo.captured_at,
                photo.created_at,
                photo.updated_at,
            ],
        )?;
    }

    // 13. Photo Tags
    for tag in &plan.photo_tags {
        if tag.already_exists {
            continue;
        }
        let (bx, by, bw, bh) = match tag.face_box {
            Some(b) => (Some(b.x), Some(b.y), Some(b.w), Some(b.h)),
            None => (None, None, None, None),
        };
        tx.execute(
            "INSERT INTO photo_tags (
                 photo_id, student_id, source,
                 face_box_x, face_box_y, face_box_w, face_box_h,
                 created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                tag.photo_id,
                tag.student_id,
                tag.source.as_str(),
                bx,
                by,
                bw,
                bh,
                tag.created_at,
                tag.updated_at,
            ],
        )?;
    }

    // 14. Photo Report Selections
    for sel in &plan.photo_report_selections {
        if sel.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO photo_report_selections (student_id, photo_id, created_at)
             VALUES (?1, ?2, ?3)",
            params![sel.student_id, sel.photo_id, sel.created_at],
        )?;
    }

    // 15. Photo Report Done Sign-offs
    for d in &plan.photo_report_done {
        if d.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO photo_report_done (student_id, semester_id, signed_off_at)
             VALUES (?1, ?2, ?3)",
            params![d.student_id, d.semester_id, d.signed_off_at],
        )?;
    }

    // 16. Photo Report Notices
    for notice in &plan.photo_report_notices {
        if notice.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO photo_report_notices (id, message, created_at)
             VALUES (?1, ?2, ?3)",
            params![notice.id, notice.message, notice.created_at],
        )?;
    }

    // 17. Face References (NEVER raw ONNX embeddings — pointers & enrolment portraits only)
    for fref in &plan.face_references {
        if fref.already_exists {
            continue;
        }
        match &fref.kind {
            PlannedFaceReferenceKind::Photo { photo_id } => {
                tx.execute(
                    "INSERT INTO face_references (
                         id, student_id, photo_id,
                         enrolment_relative_path, enrolment_sha256, enrolment_size_bytes,
                         box_x, box_y, box_w, box_h, added_at
                     )
                     VALUES (?1, ?2, ?3, NULL, NULL, NULL, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        fref.id,
                        fref.student_id,
                        photo_id,
                        fref.face_box.x,
                        fref.face_box.y,
                        fref.face_box.w,
                        fref.face_box.h,
                        fref.added_at,
                    ],
                )?;
            }
            PlannedFaceReferenceKind::Enrolment { .. } => {
                let staged = staged_enrolments.get(&fref.id).ok_or_else(|| {
                    VaultError::Validation(format!(
                        "Missing staged enrolment file for face reference '{}'",
                        fref.id
                    ))
                })?;
                tx.execute(
                    "INSERT INTO face_references (
                         id, student_id, photo_id,
                         enrolment_relative_path, enrolment_sha256, enrolment_size_bytes,
                         box_x, box_y, box_w, box_h, added_at
                     )
                     VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        fref.id,
                        fref.student_id,
                        staged.relative_path,
                        staged.sha256,
                        staged.size_bytes,
                        fref.face_box.x,
                        fref.face_box.y,
                        fref.face_box.w,
                        fref.face_box.h,
                        fref.added_at,
                    ],
                )?;
            }
        }
    }

    // 18. Face Rejections
    for rej in &plan.face_rejections {
        if rej.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO face_rejections (id, photo_id, student_id, box_x, box_y, box_w, box_h, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                rej.id,
                rej.photo_id,
                rej.student_id,
                rej.face_box.x,
                rej.face_box.y,
                rej.face_box.w,
                rej.face_box.h,
                rej.created_at,
            ],
        )?;
    }

    // 19. Face Dismissals
    for dis in &plan.face_dismissals {
        if dis.already_exists {
            continue;
        }
        tx.execute(
            "INSERT INTO face_dismissals (id, photo_id, box_x, box_y, box_w, box_h, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                dis.id,
                dis.photo_id,
                dis.face_box.x,
                dis.face_box.y,
                dis.face_box.w,
                dis.face_box.h,
                dis.created_at,
            ],
        )?;
    }

    #[cfg(test)]
    if let Some("before_commit") = fault_injection {
        return Err(VaultError::Io(std::io::Error::other(
            "Injected failure before SQLite commit",
        )));
    }

    tx.commit()?;

    Ok(LegacyImportResult {
        target_class_id: plan.target_class_id.clone(),
        target_class_name: plan.target_class_name.clone(),
        fieldnotes_fingerprint: plan.fieldnotes_fingerprint.clone(),
        photo_coverage_fingerprint: plan.photo_coverage_fingerprint.clone(),
        effective_preserve_face_consent: plan.effective_preserve_face_consent,
        counts: plan.counts.clone(),
        copied_media_files,
        copied_media_bytes,
        gallery_overflow_trims: plan.gallery_overflow_trims.clone(),
        warnings: plan.warnings.clone(),
    })
}
