mod fieldnotes;
mod photo_coverage;
mod student_matching;
mod types;

use chrono::Utc;

use self::fieldnotes::plan_fieldnotes;
use self::photo_coverage::plan_photo_coverage;
use self::student_matching::resolve_classes_and_students;
pub(super) use self::types::*;
use crate::vault::legacy_import::readers::LoadedLegacySources;
use crate::vault::legacy_import::{
    GalleryOverflowTrim, LegacyImportCounts, LegacyImportInput, LegacyImportWarning,
};
use crate::vault::{Vault, VaultError};

// ============================================================================
// Main Planner
// ============================================================================

pub(super) fn build_import_plan(
    vault: &Vault,
    input: &LegacyImportInput,
    loaded: &LoadedLegacySources,
) -> Result<LegacyImportPlan, VaultError> {
    let now = Utc::now().to_rfc3339();
    let mut warnings: Vec<LegacyImportWarning> = Vec::new();
    let mut counts = LegacyImportCounts::default();
    let mut estimated_copied_media_bytes: u64 = 0;

    if let Some(ref pc) = loaded.photo_coverage {
        warnings.extend(pc.inbox_warnings.clone());
    }

    let legacy_face_consent_student_count = loaded
        .photo_coverage
        .as_ref()
        .map(|pc| pc.students.iter().filter(|s| s.face_consent).count())
        .unwrap_or(0);
    let default_preserve_face_consent = legacy_face_consent_student_count > 0;
    let effective_preserve_face_consent = input
        .preserve_face_consent
        .unwrap_or(default_preserve_face_consent);


    // ------------------------------------------------------------------------
    // 1 & 2. Target Class Resolution + Unified Student Match Review
    // ------------------------------------------------------------------------
    let resolved = resolve_classes_and_students(
        vault,
        input,
        loaded,
        effective_preserve_face_consent,
        &now,
        &mut counts,
        &mut estimated_copied_media_bytes,
        &mut warnings,
    )?;

    // ------------------------------------------------------------------------
    // 3. FieldNotes Translation Planning
    // ------------------------------------------------------------------------
    let mut planned_domains: Vec<PlannedLearningDomain> = Vec::new();
    let mut planned_observations: Vec<PlannedObservation> = Vec::new();
    let mut planned_unsorted_notes: Vec<PlannedUnsortedNote> = Vec::new();
    let mut planned_monthly_reports: Vec<PlannedMonthlyReport> = Vec::new();
    let mut planned_collation_groups: Vec<PlannedCollationGroup> = Vec::new();
    let mut planned_collation_overrides: Vec<PlannedCollationOverride> = Vec::new();

    if let Some(ref fn_data) = loaded.fieldnotes {
        plan_fieldnotes(
            vault,
            fn_data,
            &resolved.fn_class_id_map,
            &resolved.fn_student_id_map,
            &now,
            &mut counts,
            &mut warnings,
            &mut planned_domains,
            &mut planned_observations,
            &mut planned_unsorted_notes,
            &mut planned_monthly_reports,
            &mut planned_collation_groups,
            &mut planned_collation_overrides,
        )?;
    }

    // ------------------------------------------------------------------------
    // 4. Photo Coverage Translation & Biometric Separation Planning
    // ------------------------------------------------------------------------
    let mut planned_semesters: Vec<PlannedSemester> = Vec::new();
    let mut planned_activities: Vec<PlannedPhotoActivity> = Vec::new();
    let mut planned_rosters: Vec<PlannedActivityRoster> = Vec::new();
    let mut planned_photos: Vec<PlannedClassroomPhoto> = Vec::new();
    let mut planned_tags: Vec<PlannedPhotoTag> = Vec::new();
    let mut planned_selections: Vec<PlannedPhotoReportSelection> = Vec::new();
    let mut planned_done: Vec<PlannedPhotoReportDone> = Vec::new();
    let mut planned_notices: Vec<PlannedPhotoReportNotice> = Vec::new();
    let mut planned_face_refs: Vec<PlannedFaceReference> = Vec::new();
    let mut planned_face_rejections: Vec<PlannedFaceRejection> = Vec::new();
    let mut planned_face_dismissals: Vec<PlannedFaceDismissal> = Vec::new();
    let mut gallery_overflow_trims: Vec<GalleryOverflowTrim> = Vec::new();
    let mut photovault_inbox_image_count: usize = 0;
    let mut photovault_inbox_bytes: u64 = 0;

    if let Some(ref pc_data) = loaded.photo_coverage {
        photovault_inbox_image_count = pc_data.inbox_images.len();
        photovault_inbox_bytes = pc_data.inbox_images.iter().map(|i| i.size_bytes).sum();
        plan_photo_coverage(
            vault,
            pc_data,
            &resolved.target_class_id,
            &resolved.pc_student_id_map,
            &resolved.resolved_student_names,
            &resolved.resolved_student_face_consent,
            effective_preserve_face_consent,
            input.import_photovault_inbox,
            &now,
            &mut counts,
            &mut estimated_copied_media_bytes,
            &mut gallery_overflow_trims,
            &mut warnings,
            &mut planned_semesters,
            &mut planned_activities,
            &mut planned_rosters,
            &mut planned_photos,
            &mut planned_tags,
            &mut planned_selections,
            &mut planned_done,
            &mut planned_notices,
            &mut planned_face_refs,
            &mut planned_face_rejections,
            &mut planned_face_dismissals,
        )?;
    }

    Ok(LegacyImportPlan {
        fieldnotes_fingerprint: loaded.fieldnotes.as_ref().map(|f| f.fingerprint.clone()),
        photo_coverage_fingerprint: loaded
            .photo_coverage
            .as_ref()
            .map(|p| p.fingerprint.clone()),
        target_class_id: resolved.target_class_id,
        target_class_name: resolved.target_class_name,
        target_class_is_new: resolved.target_class_is_new,
        student_matches: resolved.student_matches,
        counts,
        estimated_copied_media_bytes,
        legacy_face_consent_student_count,
        effective_preserve_face_consent,
        default_preserve_face_consent,
        gallery_overflow_trims,
        photovault_inbox_image_count,
        photovault_inbox_bytes,
        warnings,
        classes: resolved.planned_classes,
        students: resolved.planned_students,
        learning_domains: planned_domains,
        observations: planned_observations,
        unsorted_notes: planned_unsorted_notes,
        monthly_reports: planned_monthly_reports,
        collation_groups: planned_collation_groups,
        collation_overrides: planned_collation_overrides,
        semesters: planned_semesters,
        photo_activities: planned_activities,
        activity_rosters: planned_rosters,
        classroom_photos: planned_photos,
        photo_tags: planned_tags,
        photo_report_selections: planned_selections,
        photo_report_done: planned_done,
        photo_report_notices: planned_notices,
        face_references: planned_face_refs,
        face_rejections: planned_face_rejections,
        face_dismissals: planned_face_dismissals,
    })
}
