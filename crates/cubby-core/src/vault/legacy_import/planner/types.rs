use std::path::PathBuf;

use crate::vault::legacy_import::{
    GalleryOverflowTrim, LegacyImportCounts, LegacyImportPreview, LegacyImportWarning,
    StudentMatchPlanRow,
};
use crate::vault::photo_coverage::{ActivityCategory, NormalizedFaceBox, PhotoTagSource};

// ============================================================================
// Planned Entities (consumed by both Preview and Executor)
// ============================================================================

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedClass {
    pub id: String,
    pub name: String,
    pub academic_year: Option<String>,
    pub coverage_radar_target: i64,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
    pub seed_starter_sections: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedStudent {
    pub id: String,
    pub class_id: String,
    pub full_name: String,
    pub short_name: String,
    pub aliases_json: String,
    pub pronouns: Option<String>,
    pub avatar_color: String,
    pub active: bool,
    pub face_consent: bool,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
    /// When `already_exists == true`, whether to upgrade `face_consent` from 0 to 1.
    pub upgrade_existing_face_consent: bool,
    /// Optional Photo Coverage avatar file to copy & attach (skipped if student already has one).
    pub avatar_to_copy: Option<PlannedMediaCopy>,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedMediaCopy {
    pub source_path: PathBuf,
    pub safe_filename: String,
    pub token: String,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedLearningDomain {
    pub id: String,
    pub name: String,
    pub color_token: String,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedObservation {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub context_text: Option<String>,
    pub observed_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub student_ids: Vec<String>,
    pub domain_ids: Vec<String>,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedUnsortedNote {
    pub id: String,
    pub class_id: String,
    pub raw_text: String,
    pub source: String,
    pub captured_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedMonthlyReport {
    pub id: String,
    pub class_id: String,
    pub student_id: String,
    pub period_start: String,
    pub period_end: String,
    pub period_label: Option<String>,
    pub status: String,
    pub draft_text: String,
    pub teacher_edited: bool,
    pub created_at: String,
    pub updated_at: String,
    pub observation_ids: Vec<String>,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedCollationGroup {
    pub id: String,
    pub monthly_report_id: String,
    pub student_id: String,
    pub group_type: String,
    pub summary_text: Option<String>,
    pub teacher_edited: bool,
    pub created_at: String,
    pub updated_at: String,
    pub observation_ids: Vec<String>,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedCollationOverride {
    pub monthly_report_id: String,
    pub observation_id: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedSemester {
    pub id: String,
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedPhotoActivity {
    pub id: String,
    pub class_id: String,
    pub semester_id: String,
    pub name: String,
    pub description: Option<String>,
    pub activity_date: String,
    pub category: Option<ActivityCategory>,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
    pub cover_to_copy: Option<PlannedMediaCopy>,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedActivityRoster {
    pub activity_id: String,
    pub student_id: String,
    pub photo_count: i64,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedClassroomPhoto {
    pub id: String,
    pub activity_id: Option<String>,
    pub source_path: PathBuf,
    pub safe_filename: String,
    pub original_filename: String,
    pub captured_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedPhotoTag {
    pub photo_id: String,
    pub student_id: String,
    pub source: PhotoTagSource,
    pub face_box: Option<NormalizedFaceBox>,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedPhotoReportSelection {
    pub student_id: String,
    pub photo_id: String,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedPhotoReportDone {
    pub student_id: String,
    pub semester_id: String,
    pub signed_off_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedPhotoReportNotice {
    pub id: String,
    pub message: String,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) enum PlannedFaceReferenceKind {
    Photo {
        photo_id: String,
    },
    Enrolment {
        source_path: PathBuf,
        safe_filename: String,
        size_bytes: u64,
    },
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedFaceReference {
    pub id: String,
    pub student_id: String,
    pub kind: PlannedFaceReferenceKind,
    pub face_box: NormalizedFaceBox,
    pub added_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedFaceRejection {
    pub id: String,
    pub photo_id: String,
    pub student_id: String,
    pub face_box: NormalizedFaceBox,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(in crate::vault::legacy_import) struct PlannedFaceDismissal {
    pub id: String,
    pub photo_id: String,
    pub face_box: NormalizedFaceBox,
    pub created_at: String,
    pub already_exists: bool,
}

pub(in crate::vault::legacy_import) struct LegacyImportPlan {
    pub fieldnotes_fingerprint: Option<String>,
    pub photo_coverage_fingerprint: Option<String>,
    pub target_class_id: String,
    pub target_class_name: String,
    pub target_class_is_new: bool,
    pub student_matches: Vec<StudentMatchPlanRow>,
    pub counts: LegacyImportCounts,
    pub estimated_copied_media_bytes: u64,
    pub legacy_face_consent_student_count: usize,
    pub effective_preserve_face_consent: bool,
    pub default_preserve_face_consent: bool,
    pub gallery_overflow_trims: Vec<GalleryOverflowTrim>,
    pub photovault_inbox_image_count: usize,
    pub photovault_inbox_bytes: u64,
    pub warnings: Vec<LegacyImportWarning>,

    // Ordered execution payload
    pub classes: Vec<PlannedClass>,
    pub students: Vec<PlannedStudent>,
    pub learning_domains: Vec<PlannedLearningDomain>,
    pub observations: Vec<PlannedObservation>,
    pub unsorted_notes: Vec<PlannedUnsortedNote>,
    pub monthly_reports: Vec<PlannedMonthlyReport>,
    pub collation_groups: Vec<PlannedCollationGroup>,
    pub collation_overrides: Vec<PlannedCollationOverride>,
    pub semesters: Vec<PlannedSemester>,
    pub photo_activities: Vec<PlannedPhotoActivity>,
    pub activity_rosters: Vec<PlannedActivityRoster>,
    pub classroom_photos: Vec<PlannedClassroomPhoto>,
    pub photo_tags: Vec<PlannedPhotoTag>,
    pub photo_report_selections: Vec<PlannedPhotoReportSelection>,
    pub photo_report_done: Vec<PlannedPhotoReportDone>,
    pub photo_report_notices: Vec<PlannedPhotoReportNotice>,
    pub face_references: Vec<PlannedFaceReference>,
    pub face_rejections: Vec<PlannedFaceRejection>,
    pub face_dismissals: Vec<PlannedFaceDismissal>,
}

impl LegacyImportPlan {
    pub(in crate::vault::legacy_import) fn to_preview(&self) -> LegacyImportPreview {
        LegacyImportPreview {
            fieldnotes_fingerprint: self.fieldnotes_fingerprint.clone(),
            photo_coverage_fingerprint: self.photo_coverage_fingerprint.clone(),
            target_class_id: self.target_class_id.clone(),
            target_class_name: self.target_class_name.clone(),
            target_class_is_new: self.target_class_is_new,
            student_matches: self.student_matches.clone(),
            counts: self.counts.clone(),
            estimated_copied_media_bytes: self.estimated_copied_media_bytes,
            legacy_face_consent_student_count: self.legacy_face_consent_student_count,
            effective_preserve_face_consent: self.effective_preserve_face_consent,
            default_preserve_face_consent: self.default_preserve_face_consent,
            gallery_overflow_trims: self.gallery_overflow_trims.clone(),
            photovault_inbox_image_count: self.photovault_inbox_image_count,
            photovault_inbox_bytes: self.photovault_inbox_bytes,
            warnings: self.warnings.clone(),
        }
    }
}
