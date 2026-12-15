use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, Utc};
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use crate::face_matcher::GALLERY_CAP;
use crate::vault::classroom_roster::{
    normalize_optional_text, normalize_required_text, Student, DEFAULT_STUDENT_AVATAR_COLOR,
};
use crate::vault::legacy_import::readers::{
    resolve_legacy_relative_file, LoadedFieldNotes, LoadedLegacySources, LoadedPhotoCoverage,
    ResolvedLegacyFile,
};
use crate::vault::legacy_import::{
    deterministic_legacy_id, GalleryOverflowTrim, LegacyImportCounts, LegacyImportInput,
    LegacyImportPreview, LegacyImportTargetClass, LegacyImportWarning, LegacyImportWarningKind,
    StudentMappingTarget, StudentMatchPlanRow, StudentMatchResolution,
    LEGACY_IMPORT_UUID_NAMESPACE,
};
use crate::vault::photo_coverage::{ActivityCategory, NormalizedFaceBox, PhotoTagSource};
use crate::vault::sync::compute_file_sha256;
use crate::vault::{Vault, VaultError};

// ============================================================================
// Planned Entities (consumed by both Preview and Executor)
// ============================================================================

#[derive(Debug, Clone)]
pub(super) struct PlannedClass {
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
pub(super) struct PlannedStudent {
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
pub(super) struct PlannedMediaCopy {
    pub source_path: PathBuf,
    pub safe_filename: String,
    pub token: String,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedLearningDomain {
    pub id: String,
    pub name: String,
    pub color_token: String,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedObservation {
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
pub(super) struct PlannedUnsortedNote {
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
pub(super) struct PlannedMonthlyReport {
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
pub(super) struct PlannedCollationGroup {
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
pub(super) struct PlannedCollationOverride {
    pub monthly_report_id: String,
    pub observation_id: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedSemester {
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
pub(super) struct PlannedPhotoActivity {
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
pub(super) struct PlannedActivityRoster {
    pub activity_id: String,
    pub student_id: String,
    pub photo_count: i64,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedClassroomPhoto {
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
pub(super) struct PlannedPhotoTag {
    pub photo_id: String,
    pub student_id: String,
    pub source: PhotoTagSource,
    pub face_box: Option<NormalizedFaceBox>,
    pub created_at: String,
    pub updated_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedPhotoReportSelection {
    pub student_id: String,
    pub photo_id: String,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedPhotoReportDone {
    pub student_id: String,
    pub semester_id: String,
    pub signed_off_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedPhotoReportNotice {
    pub id: String,
    pub message: String,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) enum PlannedFaceReferenceKind {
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
pub(super) struct PlannedFaceReference {
    pub id: String,
    pub student_id: String,
    pub kind: PlannedFaceReferenceKind,
    pub face_box: NormalizedFaceBox,
    pub added_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedFaceRejection {
    pub id: String,
    pub photo_id: String,
    pub student_id: String,
    pub face_box: NormalizedFaceBox,
    pub created_at: String,
    pub already_exists: bool,
}

#[derive(Debug, Clone)]
pub(super) struct PlannedFaceDismissal {
    pub id: String,
    pub photo_id: String,
    pub face_box: NormalizedFaceBox,
    pub created_at: String,
    pub already_exists: bool,
}

pub(super) struct LegacyImportPlan {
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
    pub(super) fn to_preview(&self) -> LegacyImportPreview {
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

// ============================================================================
// Name Normalization & Helpers
// ============================================================================

fn normalize_match_key(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub(super) fn sanitize_single_filename(raw: &str, fallback: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(raw)
        .trim();
    let cleaned: String = base
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn convert_month_to_period(
    raw_month: &str,
    warnings: &mut Vec<LegacyImportWarning>,
) -> (String, String, Option<String>) {
    let trimmed = raw_month.trim();
    if let Some((y_str, m_str)) = trimmed.split_once('-') {
        if y_str.len() == 4 && m_str.len() == 2 {
            if let (Ok(year), Ok(month)) = (y_str.parse::<i32>(), m_str.parse::<u32>()) {
                if (1..=12).contains(&month) {
                    if let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) {
                        let next_first = if month == 12 {
                            NaiveDate::from_ymd_opt(year + 1, 1, 1)
                        } else {
                            NaiveDate::from_ymd_opt(year, month + 1, 1)
                        };
                        if let Some(last) = next_first.and_then(|d| d.pred_opt()) {
                            let month_name = match month {
                                1 => "January",
                                2 => "February",
                                3 => "March",
                                4 => "April",
                                5 => "May",
                                6 => "June",
                                7 => "July",
                                8 => "August",
                                9 => "September",
                                10 => "October",
                                11 => "November",
                                12 => "December",
                                _ => "",
                            };
                            return (
                                first.format("%Y-%m-%d").to_string(),
                                last.format("%Y-%m-%d").to_string(),
                                Some(format!("{month_name} {year:04}")),
                            );
                        }
                    }
                }
            }
        }
    }

    if NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_ok() {
        warnings.push(LegacyImportWarning {
            kind: LegacyImportWarningKind::InvalidMonthFormat,
            message: format!(
                "Unexpected FieldNotes report month format '{trimmed}'; preserved as single-day window."
            ),
        });
        return (
            trimmed.to_string(),
            trimmed.to_string(),
            Some(trimmed.to_string()),
        );
    }

    warnings.push(LegacyImportWarning {
        kind: LegacyImportWarningKind::InvalidMonthFormat,
        message: format!(
            "Unrecognized FieldNotes report month '{trimmed}'; defaulted window to 2026-01-01."
        ),
    });
    let label = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    };
    ("2026-01-01".to_string(), "2026-01-01".to_string(), label)
}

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

fn row_exists_by_id(vault: &Vault, table: &str, id: &str) -> Result<bool, VaultError> {
    let sql = format!("SELECT 1 FROM {table} WHERE id = ?1 LIMIT 1");
    Ok(vault
        .conn
        .query_row(&sql, params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

fn pair_exists(
    vault: &Vault,
    table: &str,
    col_a: &str,
    val_a: &str,
    col_b: &str,
    val_b: &str,
) -> Result<bool, VaultError> {
    let sql = format!("SELECT 1 FROM {table} WHERE {col_a} = ?1 AND {col_b} = ?2 LIMIT 1");
    Ok(vault
        .conn
        .query_row(&sql, params![val_a, val_b], |_| Ok(()))
        .optional()?
        .is_some())
}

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
    // 1. Target Class & FieldNotes Classes Resolution
    // ------------------------------------------------------------------------
    let mut planned_classes: Vec<PlannedClass> = Vec::new();
    let mut fn_class_id_map: HashMap<String, String> = HashMap::new();

    let (target_class_id, target_class_name, target_class_is_new) = match &input.target_class {
        LegacyImportTargetClass::CreateFromFieldNotes => {
            let Some(ref fn_data) = loaded.fieldnotes else {
                return Err(VaultError::Validation(
                    "Target class 'CreateFromFieldNotes' requires a FieldNotes database."
                        .to_string(),
                ));
            };
            let mut active_target: Option<(String, String, bool)> = None;
            for cls in &fn_data.classes {
                let mapped_id =
                    deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "classes", &cls.id);
                let already_exists = row_exists_by_id(vault, "classes", &mapped_id)?;
                if already_exists {
                    counts.classes.already_imported_skipped += 1;
                } else {
                    counts.classes.new_count += 1;
                }
                fn_class_id_map.insert(cls.id.clone(), mapped_id.clone());
                if cls.id == fn_data.active_class_id {
                    active_target = Some((mapped_id.clone(), cls.name.clone(), !already_exists));
                }
                planned_classes.push(PlannedClass {
                    id: mapped_id,
                    name: cls.name.clone(),
                    academic_year: cls.academic_year.clone(),
                    coverage_radar_target: fn_data.coverage_radar_target,
                    archived: cls.archived,
                    created_at: cls.created_at.clone(),
                    updated_at: cls.updated_at.clone(),
                    already_exists,
                    seed_starter_sections: !already_exists,
                });
            }
            active_target.ok_or_else(|| {
                VaultError::Validation("FieldNotes database has no active class.".to_string())
            })?
        }
        LegacyImportTargetClass::CreateNew {
            name,
            academic_year,
        } => {
            let clean_name = normalize_required_text("Target class name", name)?;
            let clean_year = normalize_optional_text(academic_year.clone());
            let fp_seed = format!(
                "{}:{}",
                loaded
                    .fieldnotes
                    .as_ref()
                    .map(|f| f.fingerprint.as_str())
                    .unwrap_or(""),
                loaded
                    .photo_coverage
                    .as_ref()
                    .map(|p| p.fingerprint.as_str())
                    .unwrap_or("")
            );
            let target_id = Uuid::new_v5(
                &LEGACY_IMPORT_UUID_NAMESPACE,
                format!("legacy-target-class:{fp_seed}:{}", normalize_match_key(&clean_name))
                    .as_bytes(),
            )
            .to_string();
            let already_exists = row_exists_by_id(vault, "classes", &target_id)?;
            if already_exists {
                counts.classes.already_imported_skipped += 1;
            } else {
                counts.classes.new_count += 1;
            }
            let radar_target = loaded
                .fieldnotes
                .as_ref()
                .map(|f| f.coverage_radar_target)
                .unwrap_or(crate::vault::DEFAULT_COVERAGE_RADAR_TARGET);
            planned_classes.push(PlannedClass {
                id: target_id.clone(),
                name: clean_name.clone(),
                academic_year: clean_year,
                coverage_radar_target: radar_target,
                archived: false,
                created_at: now.clone(),
                updated_at: now.clone(),
                already_exists,
                seed_starter_sections: !already_exists,
            });

            if let Some(ref fn_data) = loaded.fieldnotes {
                for cls in &fn_data.classes {
                    if cls.id == fn_data.active_class_id {
                        fn_class_id_map.insert(cls.id.clone(), target_id.clone());
                    } else {
                        let mapped_id = deterministic_legacy_id(
                            "fieldnotes",
                            &fn_data.fingerprint,
                            "classes",
                            &cls.id,
                        );
                        let exists = row_exists_by_id(vault, "classes", &mapped_id)?;
                        if exists {
                            counts.classes.already_imported_skipped += 1;
                        } else {
                            counts.classes.new_count += 1;
                        }
                        fn_class_id_map.insert(cls.id.clone(), mapped_id.clone());
                        planned_classes.push(PlannedClass {
                            id: mapped_id,
                            name: cls.name.clone(),
                            academic_year: cls.academic_year.clone(),
                            coverage_radar_target: fn_data.coverage_radar_target,
                            archived: cls.archived,
                            created_at: cls.created_at.clone(),
                            updated_at: cls.updated_at.clone(),
                            already_exists: exists,
                            seed_starter_sections: !exists,
                        });
                    }
                }
            }
            (target_id, clean_name, !already_exists)
        }
        LegacyImportTargetClass::ExistingClass { class_id } => {
            let existing_class = vault.get_class(class_id)?;
            counts.classes.already_imported_skipped += 1;
            if let Some(ref fn_data) = loaded.fieldnotes {
                for cls in &fn_data.classes {
                    if cls.id == fn_data.active_class_id {
                        fn_class_id_map.insert(cls.id.clone(), existing_class.id.clone());
                    } else {
                        let mapped_id = deterministic_legacy_id(
                            "fieldnotes",
                            &fn_data.fingerprint,
                            "classes",
                            &cls.id,
                        );
                        let exists = row_exists_by_id(vault, "classes", &mapped_id)?;
                        if exists {
                            counts.classes.already_imported_skipped += 1;
                        } else {
                            counts.classes.new_count += 1;
                        }
                        fn_class_id_map.insert(cls.id.clone(), mapped_id.clone());
                        planned_classes.push(PlannedClass {
                            id: mapped_id,
                            name: cls.name.clone(),
                            academic_year: cls.academic_year.clone(),
                            coverage_radar_target: fn_data.coverage_radar_target,
                            archived: cls.archived,
                            created_at: cls.created_at.clone(),
                            updated_at: cls.updated_at.clone(),
                            already_exists: exists,
                            seed_starter_sections: !exists,
                        });
                    }
                }
            }
            (existing_class.id, existing_class.name, false)
        }
    };

    // Detect whether Photo Coverage has already been imported before so re-runs do not overwrite
    // post-import edits (such as cleared avatars or revoked face_consent) on existing students.
    let pc_already_partially_imported = if let Some(ref pc) = loaded.photo_coverage {
        let mut found = false;
        for act in &pc.activities {
            let act_id = deterministic_legacy_id("photocoverage", &pc.fingerprint, "activities", &act.id);
            if row_exists_by_id(vault, "photo_activities", &act_id)? {
                found = true;
                break;
            }
        }
        if !found {
            for photo in &pc.photos {
                let ph_id = deterministic_legacy_id("photocoverage", &pc.fingerprint, "photos", &photo.id);
                if row_exists_by_id(vault, "classroom_photos", &ph_id)? {
                    found = true;
                    break;
                }
            }
        }
        if !found {
            for stu in &pc.students {
                let st_id = deterministic_legacy_id("photocoverage", &pc.fingerprint, "students", &stu.id);
                if row_exists_by_id(vault, "students", &st_id)? {
                    found = true;
                    break;
                }
            }
        }
        found
    } else {
        false
    };

    // ------------------------------------------------------------------------
    // 2. Unified Student Match Review (Target Class) + Secondary FieldNotes Classes
    // ------------------------------------------------------------------------
    let existing_target_students: Vec<Student> = if !target_class_is_new {
        vault.list_students(&target_class_id, true)?
    } else {
        Vec::new()
    };
    let existing_target_student_by_id: HashMap<String, Student> = existing_target_students
        .iter()
        .cloned()
        .map(|s| (s.id.clone(), s))
        .collect();

    let fn_target_students: Vec<&_> = loaded
        .fieldnotes
        .as_ref()
        .map(|fn_data| {
            fn_data
                .students
                .iter()
                .filter(|s| s.class_id == fn_data.active_class_id)
                .collect()
        })
        .unwrap_or_default();
    let fn_secondary_students: Vec<&_> = loaded
        .fieldnotes
        .as_ref()
        .map(|fn_data| {
            fn_data
                .students
                .iter()
                .filter(|s| s.class_id != fn_data.active_class_id)
                .collect()
        })
        .unwrap_or_default();

    let pc_students: Vec<&_> = loaded
        .photo_coverage
        .as_ref()
        .map(|pc| pc.students.iter().collect())
        .unwrap_or_default();

    // Validate manual StudentMappingOverrides
    let fn_target_by_id: HashMap<&str, &_> = fn_target_students
        .iter()
        .map(|s| (s.id.as_str(), *s))
        .collect();
    let pc_by_id: HashMap<&str, &_> = pc_students.iter().map(|s| (s.id.as_str(), *s)).collect();

    let mut seen_override_fn: HashSet<String> = HashSet::new();
    let mut seen_override_pc: HashSet<String> = HashSet::new();
    let mut seen_override_existing: HashSet<String> = HashSet::new();
    for ov in &input.student_mappings {
        if ov.fieldnotes_student_id.is_none() && ov.photo_coverage_student_id.is_none() {
            return Err(VaultError::Validation(
                "StudentMappingOverride must specify fieldnotes_student_id and/or photo_coverage_student_id."
                    .to_string(),
            ));
        }
        if let Some(ref fid) = ov.fieldnotes_student_id {
            if !fn_target_by_id.contains_key(fid.as_str()) {
                return Err(VaultError::Validation(format!(
                    "StudentMappingOverride references unknown FieldNotes target-class student ID '{fid}'."
                )));
            }
            if !seen_override_fn.insert(fid.clone()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate StudentMappingOverride for FieldNotes student ID '{fid}'."
                )));
            }
        }
        if let Some(ref pid) = ov.photo_coverage_student_id {
            if !pc_by_id.contains_key(pid.as_str()) {
                return Err(VaultError::Validation(format!(
                    "StudentMappingOverride references unknown Photo Coverage student ID '{pid}'."
                )));
            }
            if !seen_override_pc.insert(pid.clone()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate StudentMappingOverride for Photo Coverage student ID '{pid}'."
                )));
            }
        }
        if let Some(StudentMappingTarget::ExistingStudent { ref student_id }) = ov.target {
            if !existing_target_student_by_id.contains_key(student_id) {
                return Err(VaultError::Validation(format!(
                    "StudentMappingOverride targets student '{student_id}' which does not belong to target Class '{target_class_id}'."
                )));
            }
            if !seen_override_existing.insert(student_id.clone()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate StudentMappingOverride targeting existing student ID '{student_id}'."
                )));
            }
        }
    }

    // Build unified rows: (Option<fn_id>, Option<pc_id>, Option<StudentMappingTarget>, auto_matched, collision_warning)
    struct UnifiedPair {
        fn_id: Option<String>,
        pc_id: Option<String>,
        explicit_target: Option<StudentMappingTarget>,
        auto_matched: bool,
        collision_warning: Option<String>,
    }

    let mut unified_pairs: Vec<UnifiedPair> = Vec::new();
    let mut claimed_fn: HashSet<String> = HashSet::new();
    let mut claimed_pc: HashSet<String> = HashSet::new();

    // 2a. Apply explicit manual overrides first
    for ov in &input.student_mappings {
        if let Some(ref fid) = ov.fieldnotes_student_id {
            claimed_fn.insert(fid.clone());
        }
        if let Some(ref pid) = ov.photo_coverage_student_id {
            claimed_pc.insert(pid.clone());
        }
        unified_pairs.push(UnifiedPair {
            fn_id: ov.fieldnotes_student_id.clone(),
            pc_id: ov.photo_coverage_student_id.clone(),
            explicit_target: ov.target.clone(),
            auto_matched: false,
            collision_warning: None,
        });
    }

    // 2b. Auto-match remaining FieldNotes students with remaining Photo Coverage students
    // Build Photo Coverage key index over unclaimed students
    let mut pc_by_key: HashMap<String, Vec<String>> = HashMap::new();
    for pc_stu in &pc_students {
        if claimed_pc.contains(&pc_stu.id) {
            continue;
        }
        let key = normalize_match_key(&pc_stu.name);
        if !key.is_empty() {
            pc_by_key.entry(key).or_default().push(pc_stu.id.clone());
        }
    }

    // Also detect duplicate keys among unclaimed FieldNotes students
    let mut fn_key_counts: HashMap<String, usize> = HashMap::new();
    for fn_stu in &fn_target_students {
        if claimed_fn.contains(&fn_stu.id) {
            continue;
        }
        let mut keys = HashSet::new();
        keys.insert(normalize_match_key(&fn_stu.short_name));
        keys.insert(normalize_match_key(&fn_stu.full_name));
        if let Some(ref nick) = fn_stu.nickname {
            let nk = normalize_match_key(nick);
            if !nk.is_empty() {
                keys.insert(nk);
            }
        }
        for k in keys {
            if !k.is_empty() {
                *fn_key_counts.entry(k).or_insert(0) += 1;
            }
        }
    }

    for fn_stu in &fn_target_students {
        if claimed_fn.contains(&fn_stu.id) {
            continue;
        }
        let mut candidate_keys = Vec::new();
        let sk = normalize_match_key(&fn_stu.short_name);
        let fk = normalize_match_key(&fn_stu.full_name);
        if !sk.is_empty() {
            candidate_keys.push(sk);
        }
        if !fk.is_empty() && !candidate_keys.contains(&fk) {
            candidate_keys.push(fk);
        }
        if let Some(ref nick) = fn_stu.nickname {
            let nk = normalize_match_key(nick);
            if !nk.is_empty() && !candidate_keys.contains(&nk) {
                candidate_keys.push(nk);
            }
        }

        let mut matched_pc_id: Option<String> = None;
        let mut collision_warning: Option<String> = None;

        for key in &candidate_keys {
            if let Some(pc_candidates) = pc_by_key.get(key) {
                let available: Vec<&String> = pc_candidates
                    .iter()
                    .filter(|pid| !claimed_pc.contains(*pid))
                    .collect();
                if available.is_empty() {
                    continue;
                }
                let fn_ambiguous = fn_key_counts.get(key).copied().unwrap_or(0) > 1;
                if available.len() > 1 || fn_ambiguous {
                    let msg = format!(
                        "Ambiguous name match for FieldNotes student '{}' ('{}'); review and pair manually.",
                        fn_stu.full_name, fn_stu.short_name
                    );
                    collision_warning = Some(msg.clone());
                    warnings.push(LegacyImportWarning {
                        kind: LegacyImportWarningKind::NameCollision,
                        message: msg,
                    });
                    break;
                }
                matched_pc_id = Some(available[0].clone());
                break;
            }
        }

        claimed_fn.insert(fn_stu.id.clone());
        if let Some(ref pid) = matched_pc_id {
            claimed_pc.insert(pid.clone());
        }
        let is_auto = matched_pc_id.is_some();
        unified_pairs.push(UnifiedPair {
            fn_id: Some(fn_stu.id.clone()),
            pc_id: matched_pc_id,
            explicit_target: None,
            auto_matched: is_auto,
            collision_warning,
        });
    }

    // 2c. Remaining unmatched Photo Coverage students
    for pc_stu in &pc_students {
        if claimed_pc.contains(&pc_stu.id) {
            continue;
        }
        claimed_pc.insert(pc_stu.id.clone());
        unified_pairs.push(UnifiedPair {
            fn_id: None,
            pc_id: Some(pc_stu.id.clone()),
            explicit_target: None,
            auto_matched: false,
            collision_warning: None,
        });
    }

    // 2d. Resolve each UnifiedPair against existing Target Class Cubby students
    let mut existing_by_key: HashMap<String, Vec<String>> = HashMap::new();
    for stu in &existing_target_students {
        let mut keys = HashSet::new();
        keys.insert(normalize_match_key(&stu.short_name));
        keys.insert(normalize_match_key(&stu.full_name));
        for alias in &stu.aliases {
            let ak = normalize_match_key(alias);
            if !ak.is_empty() {
                keys.insert(ak);
            }
        }
        for k in keys {
            if !k.is_empty() {
                existing_by_key.entry(k).or_default().push(stu.id.clone());
            }
        }
    }

    let mut claimed_existing_student_ids: HashSet<String> = HashSet::new();
    let mut student_matches: Vec<StudentMatchPlanRow> = Vec::new();
    let mut planned_students: Vec<PlannedStudent> = Vec::new();
    let mut fn_student_id_map: HashMap<String, String> = HashMap::new();
    let mut pc_student_id_map: HashMap<String, String> = HashMap::new();
    let mut resolved_student_names: HashMap<String, String> = HashMap::new();
    let mut resolved_student_face_consent: HashMap<String, bool> = HashMap::new();

    for pair in unified_pairs {
        let fn_stu = pair
            .fn_id
            .as_deref()
            .and_then(|id| fn_target_by_id.get(id).copied());
        let pc_stu = pair
            .pc_id
            .as_deref()
            .and_then(|id| pc_by_id.get(id).copied());

        // Deterministic fallback UUID for this pair
        let deterministic_id = if let (Some(fn_data), Some(fs)) = (&loaded.fieldnotes, fn_stu) {
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "students", &fs.id)
        } else if let (Some(pc_data), Some(ps)) = (&loaded.photo_coverage, pc_stu) {
            deterministic_legacy_id("photocoverage", &pc_data.fingerprint, "students", &ps.id)
        } else {
            return Err(VaultError::Validation(
                "Internal import plan invariant violated: student match row has neither a FieldNotes nor a Photo Coverage source student."
                    .to_string(),
            ));
        };

        let student_label = fn_stu
            .map(|s| s.full_name.as_str())
            .or_else(|| pc_stu.map(|s| s.name.as_str()))
            .unwrap_or("Unknown");

        // Also check secondary deterministic ID (PC ID when both exist) in case PC was imported first
        let pc_deterministic_id = match (&loaded.photo_coverage, pc_stu) {
            (Some(pc_data), Some(ps)) => Some(deterministic_legacy_id(
                "photocoverage",
                &pc_data.fingerprint,
                "students",
                &ps.id,
            )),
            _ => None,
        };

        let mut collision_warning = pair.collision_warning;
        let mut auto_matched = pair.auto_matched;

        let (resolved_student_id, resolution, existing_student) = match &pair.explicit_target {
            Some(StudentMappingTarget::CreateNew) => {
                // Force create-new with a deterministic disambiguated ID if the base deterministic ID already exists in target Class
                if existing_target_student_by_id.contains_key(&deterministic_id) {
                    let candidate_id = Uuid::new_v5(
                        &LEGACY_IMPORT_UUID_NAMESPACE,
                        format!("create-new:{deterministic_id}").as_bytes(),
                    )
                    .to_string();
                    if let Some(existing) = existing_target_student_by_id.get(&candidate_id) {
                        (
                            existing.id.clone(),
                            StudentMatchResolution::AlreadyImported,
                            Some(existing.clone()),
                        )
                    } else if row_exists_by_id(vault, "students", &candidate_id)? {
                        return Err(VaultError::Validation(format!(
                            "Student '{student_label}' from this legacy database was already imported into a different Class. Select that Class as the import target instead."
                        )));
                    } else {
                        (candidate_id, StudentMatchResolution::CreateNew, None)
                    }
                } else if row_exists_by_id(vault, "students", &deterministic_id)? {
                    return Err(VaultError::Validation(format!(
                        "Student '{student_label}' from this legacy database was already imported into a different Class. Select that Class as the import target instead."
                    )));
                } else {
                    (
                        deterministic_id.clone(),
                        StudentMatchResolution::CreateNew,
                        None,
                    )
                }
            }
            Some(StudentMappingTarget::ExistingStudent { student_id }) => {
                let existing = existing_target_student_by_id
                    .get(student_id)
                    .ok_or_else(|| {
                        VaultError::Validation(format!(
                            "StudentMappingOverride targets student '{student_id}' which does not belong to target Class '{target_class_id}'."
                        ))
                    })?
                    .clone();
                claimed_existing_student_ids.insert(existing.id.clone());
                (
                    existing.id.clone(),
                    StudentMatchResolution::MatchExisting,
                    Some(existing),
                )
            }
            None => {
                // 1. Exact deterministic UUID match (idempotent re-run!)
                if let Some(existing) = existing_target_student_by_id.get(&deterministic_id) {
                    claimed_existing_student_ids.insert(existing.id.clone());
                    (
                        existing.id.clone(),
                        StudentMatchResolution::AlreadyImported,
                        Some(existing.clone()),
                    )
                } else if let Some(existing) = pc_deterministic_id
                    .as_deref()
                    .and_then(|pid| existing_target_student_by_id.get(pid))
                {
                    claimed_existing_student_ids.insert(existing.id.clone());
                    (
                        existing.id.clone(),
                        StudentMatchResolution::AlreadyImported,
                        Some(existing.clone()),
                    )
                } else {
                    // 2. Auto-match case-insensitively against existing Target Class Cubby students
                    let mut lookup_keys = Vec::new();
                    if let Some(fs) = fn_stu {
                        let sk = normalize_match_key(&fs.short_name);
                        let fk = normalize_match_key(&fs.full_name);
                        if !sk.is_empty() {
                            lookup_keys.push(sk);
                        }
                        if !fk.is_empty() && !lookup_keys.contains(&fk) {
                            lookup_keys.push(fk);
                        }
                        if let Some(ref nick) = fs.nickname {
                            let nk = normalize_match_key(nick);
                            if !nk.is_empty() && !lookup_keys.contains(&nk) {
                                lookup_keys.push(nk);
                            }
                        }
                    }
                    if let Some(ps) = pc_stu {
                        let pk = normalize_match_key(&ps.name);
                        if !pk.is_empty() && !lookup_keys.contains(&pk) {
                            lookup_keys.push(pk);
                        }
                    }

                    let mut found_existing: Option<Student> = None;
                    for key in &lookup_keys {
                        if let Some(cands) = existing_by_key.get(key) {
                            let avail: Vec<&String> = cands
                                .iter()
                                .filter(|id| !claimed_existing_student_ids.contains(*id))
                                .collect();
                            if avail.is_empty() {
                                continue;
                            }
                            if avail.len() > 1 {
                                let msg = format!(
                                    "Ambiguous match against existing Cubby students for key '{key}'; review manually."
                                );
                                collision_warning = Some(msg.clone());
                                warnings.push(LegacyImportWarning {
                                    kind: LegacyImportWarningKind::NameCollision,
                                    message: msg,
                                });
                                break;
                            }
                            if let Some(stu) = existing_target_student_by_id.get(avail[0]) {
                                found_existing = Some(stu.clone());
                                break;
                            }
                        }
                    }

                    if let Some(existing) = found_existing {
                        claimed_existing_student_ids.insert(existing.id.clone());
                        auto_matched = true;
                        (
                            existing.id.clone(),
                            StudentMatchResolution::MatchExisting,
                            Some(existing),
                        )
                    } else if row_exists_by_id(vault, "students", &deterministic_id)? {
                        return Err(VaultError::Validation(format!(
                            "Student '{student_label}' from this legacy database was already imported into a different Class. Select that Class as the import target instead."
                        )));
                    } else {
                        (
                            deterministic_id.clone(),
                            StudentMatchResolution::CreateNew,
                            None,
                        )
                    }
                }
            }
        };

        // Compute merged attributes
        let full_name = fn_stu
            .map(|s| s.full_name.clone())
            .or_else(|| pc_stu.map(|s| s.name.clone()))
            .unwrap_or_default();
        let short_name = fn_stu
            .map(|s| s.short_name.clone())
            .or_else(|| pc_stu.map(|s| s.name.clone()))
            .unwrap_or_default();
        let aliases: Vec<String> = fn_stu
            .and_then(|s| s.nickname.as_ref())
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .into_iter()
            .collect();
        let pronouns = fn_stu.and_then(|s| s.pronouns.clone());
        let avatar_color = fn_stu
            .map(|s| s.avatar_color.clone())
            .unwrap_or_else(|| DEFAULT_STUDENT_AVATAR_COLOR.to_string());
        // Active status: prefer FieldNotes if present (explicit archive respected), else Photo Coverage
        let active = fn_stu
            .map(|s| s.active)
            .or_else(|| pc_stu.map(|s| s.active))
            .unwrap_or(true);
        let pc_face_consent = pc_stu.map(|s| s.face_consent).unwrap_or(false);
        let already_exists = existing_student.is_some();

        let (resolved_face_consent, upgrade_existing_face_consent) =
            if let Some(ref existing) = existing_student {
                if existing.face_consent {
                    // Never downgrade an already-consented Cubby student
                    (true, false)
                } else if effective_preserve_face_consent
                    && pc_face_consent
                    && !pc_already_partially_imported
                {
                    (true, true)
                } else {
                    (false, false)
                }
            } else {
                (effective_preserve_face_consent && pc_face_consent, false)
            };

        let created_at = fn_stu
            .map(|s| s.created_at.clone())
            .or_else(|| pc_stu.map(|s| s.created_at.clone()))
            .unwrap_or_else(|| now.clone());
        let updated_at = fn_stu
            .map(|s| s.updated_at.clone())
            .or_else(|| pc_stu.map(|s| s.updated_at.clone()))
            .unwrap_or_else(|| created_at.clone());

        // Resolve optional student avatar from Photo Coverage (only if Cubby student doesn't already have one)
        let mut avatar_to_copy: Option<PlannedMediaCopy> = None;
        let mut pc_has_avatar = false;
        if let (Some(pc_data), Some(ps)) = (&loaded.photo_coverage, pc_stu) {
            if let Some(ref pic_rel) = ps.picture_path {
                match resolve_legacy_relative_file(&pc_data.photo_vault_dir, pic_rel) {
                    ResolvedLegacyFile::Present {
                        absolute_path,
                        size_bytes,
                        ..
                    } => {
                        pc_has_avatar = true;
                        let existing_has_avatar = existing_student
                            .as_ref()
                            .and_then(|s| s.avatar_relative_path.as_ref())
                            .is_some();
                        if existing_has_avatar || (already_exists && pc_already_partially_imported) {
                            counts.student_avatars.already_imported_skipped += 1;
                        } else {
                            let safe_filename = sanitize_single_filename(pic_rel, "avatar.jpg");
                            let token = deterministic_legacy_id(
                                "photocoverage",
                                &pc_data.fingerprint,
                                "avatar_token",
                                &ps.id,
                            );
                            counts.student_avatars.new_count += 1;
                            estimated_copied_media_bytes += size_bytes;
                            avatar_to_copy = Some(PlannedMediaCopy {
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
                                "Missing legacy avatar file '{}' for student '{}'; skipped avatar.",
                                pic_rel, ps.name
                            ),
                        });
                    }
                    ResolvedLegacyFile::UnsafePath(reason) => {
                        warnings.push(LegacyImportWarning {
                            kind: LegacyImportWarningKind::UnsafeSourcePath,
                            message: format!(
                                "Unsafe legacy avatar path for student '{}': {reason}",
                                ps.name
                            ),
                        });
                    }
                }
            }
        }

        if already_exists {
            counts.students.already_imported_skipped += 1;
        } else {
            counts.students.new_count += 1;
        }

        if let Some(fs) = fn_stu {
            fn_student_id_map.insert(fs.id.clone(), resolved_student_id.clone());
        }
        if let Some(ps) = pc_stu {
            pc_student_id_map.insert(ps.id.clone(), resolved_student_id.clone());
        }
        resolved_student_names.insert(
            resolved_student_id.clone(),
            existing_student
                .as_ref()
                .map(|s| s.full_name.clone())
                .unwrap_or_else(|| full_name.clone()),
        );
        resolved_student_face_consent.insert(resolved_student_id.clone(), resolved_face_consent);

        let aliases_json = serde_json::to_string(&aliases)?;
        let display_full_name = existing_student
            .as_ref()
            .map(|s| s.full_name.clone())
            .unwrap_or_else(|| full_name.clone());
        let display_short_name = existing_student
            .as_ref()
            .map(|s| s.short_name.clone())
            .unwrap_or_else(|| short_name.clone());
        let display_aliases = existing_student
            .as_ref()
            .map(|s| s.aliases.clone())
            .unwrap_or_else(|| aliases.clone());
        let display_pronouns = existing_student
            .as_ref()
            .map(|s| s.pronouns.clone())
            .unwrap_or_else(|| pronouns.clone());
        let display_avatar_color = existing_student
            .as_ref()
            .map(|s| s.avatar_color.clone())
            .unwrap_or_else(|| avatar_color.clone());
        let display_active = existing_student
            .as_ref()
            .map(|s| s.active)
            .unwrap_or(active);

        student_matches.push(StudentMatchPlanRow {
            fieldnotes_student_id: pair.fn_id,
            fieldnotes_full_name: fn_stu.map(|s| s.full_name.clone()),
            fieldnotes_short_name: fn_stu.map(|s| s.short_name.clone()),
            fieldnotes_pronouns: fn_stu.and_then(|s| s.pronouns.clone()),
            photo_coverage_student_id: pair.pc_id,
            photo_coverage_name: pc_stu.map(|s| s.name.clone()),
            photo_coverage_has_avatar: pc_has_avatar,
            photo_coverage_face_consent: pc_face_consent,
            resolved_student_id: resolved_student_id.clone(),
            resolved_full_name: display_full_name,
            resolved_short_name: display_short_name,
            resolved_aliases: display_aliases,
            resolved_pronouns: display_pronouns,
            resolved_avatar_color: display_avatar_color,
            resolved_active: display_active,
            resolved_face_consent,
            resolution,
            matched_existing_name: existing_student.as_ref().map(|s| s.full_name.clone()),
            auto_matched,
            collision_warning,
        });

        planned_students.push(PlannedStudent {
            id: resolved_student_id,
            class_id: target_class_id.clone(),
            full_name,
            short_name,
            aliases_json,
            pronouns,
            avatar_color,
            active,
            face_consent: resolved_face_consent,
            created_at,
            updated_at,
            already_exists,
            upgrade_existing_face_consent,
            avatar_to_copy,
        });
    }

    // 2e. Secondary (non-target) FieldNotes classes' students
    if let Some(ref fn_data) = loaded.fieldnotes {
        for fs in fn_secondary_students {
            let Some(mapped_class_id) = fn_class_id_map.get(&fs.class_id).cloned() else {
                continue;
            };
            let mapped_id =
                deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "students", &fs.id);
            let already_exists = row_exists_by_id(vault, "students", &mapped_id)?;
            if already_exists {
                counts.students.already_imported_skipped += 1;
            } else {
                counts.students.new_count += 1;
            }
            let aliases: Vec<String> = fs
                .nickname
                .as_ref()
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .into_iter()
                .collect();
            let aliases_json = serde_json::to_string(&aliases)?;
            fn_student_id_map.insert(fs.id.clone(), mapped_id.clone());
            resolved_student_names.insert(mapped_id.clone(), fs.full_name.clone());
            planned_students.push(PlannedStudent {
                id: mapped_id,
                class_id: mapped_class_id,
                full_name: fs.full_name.clone(),
                short_name: fs.short_name.clone(),
                aliases_json,
                pronouns: fs.pronouns.clone(),
                avatar_color: fs.avatar_color.clone(),
                active: fs.active,
                face_consent: false,
                created_at: fs.created_at.clone(),
                updated_at: fs.updated_at.clone(),
                already_exists,
                upgrade_existing_face_consent: false,
                avatar_to_copy: None,
            });
        }
    }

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
            &fn_class_id_map,
            &fn_student_id_map,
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
            &target_class_id,
            &pc_student_id_map,
            &resolved_student_names,
            &resolved_student_face_consent,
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
        target_class_id,
        target_class_name,
        target_class_is_new,
        student_matches,
        counts,
        estimated_copied_media_bytes,
        legacy_face_consent_student_count,
        effective_preserve_face_consent,
        default_preserve_face_consent,
        gallery_overflow_trims,
        photovault_inbox_image_count,
        photovault_inbox_bytes,
        warnings,
        classes: planned_classes,
        students: planned_students,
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

// ============================================================================
// FieldNotes Planning
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn plan_fieldnotes(
    vault: &Vault,
    fn_data: &LoadedFieldNotes,
    class_id_map: &HashMap<String, String>,
    student_id_map: &HashMap<String, String>,
    now: &str,
    counts: &mut LegacyImportCounts,
    warnings: &mut Vec<LegacyImportWarning>,
    planned_domains: &mut Vec<PlannedLearningDomain>,
    planned_observations: &mut Vec<PlannedObservation>,
    planned_unsorted_notes: &mut Vec<PlannedUnsortedNote>,
    planned_monthly_reports: &mut Vec<PlannedMonthlyReport>,
    planned_collation_groups: &mut Vec<PlannedCollationGroup>,
    planned_collation_overrides: &mut Vec<PlannedCollationOverride>,
) -> Result<(), VaultError> {
    // 1. Learning Domains (case-insensitive merge against Vault learning_domains)
    let existing_domains = vault.list_learning_domains()?;
    let mut existing_domain_by_key: HashMap<String, String> = existing_domains
        .into_iter()
        .map(|d| (normalize_match_key(&d.name), d.id))
        .collect();
    let mut fn_domain_id_map: HashMap<String, String> = HashMap::new();
    let mut planned_domain_keys: HashMap<String, String> = HashMap::new();

    for dom in &fn_data.domains {
        let key = normalize_match_key(&dom.name);
        if let Some(existing_id) = existing_domain_by_key.get(&key) {
            fn_domain_id_map.insert(dom.id.clone(), existing_id.clone());
            counts.learning_domains.already_imported_skipped += 1;
        } else if let Some(planned_id) = planned_domain_keys.get(&key) {
            fn_domain_id_map.insert(dom.id.clone(), planned_id.clone());
        } else {
            let mapped_id = deterministic_legacy_id(
                "fieldnotes",
                &fn_data.fingerprint,
                "domain_tags",
                &dom.id,
            );
            let exists = row_exists_by_id(vault, "learning_domains", &mapped_id)?;
            if exists {
                counts.learning_domains.already_imported_skipped += 1;
            } else {
                counts.learning_domains.new_count += 1;
            }
            existing_domain_by_key.insert(key.clone(), mapped_id.clone());
            planned_domain_keys.insert(key, mapped_id.clone());
            fn_domain_id_map.insert(dom.id.clone(), mapped_id.clone());
            planned_domains.push(PlannedLearningDomain {
                id: mapped_id,
                name: dom.name.clone(),
                color_token: dom.color_token.clone(),
                created_at: dom.created_at.clone(),
                already_exists: exists,
            });
        }
    }

    // Map legacy student -> mapped class_id for report synthesis
    let mut legacy_student_class_id: HashMap<String, String> = HashMap::new();
    for stu in &fn_data.students {
        if let Some(mapped_cls) = class_id_map.get(&stu.class_id) {
            legacy_student_class_id.insert(stu.id.clone(), mapped_cls.clone());
        }
    }

    // 2. Observations (preserving multi-student and 0-student whole-class links)
    let mut fn_obs_id_map: HashMap<String, String> = HashMap::new();
    for obs in &fn_data.observations {
        let Some(mapped_class_id) = class_id_map.get(&obs.class_id).cloned() else {
            continue;
        };
        let mapped_id =
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "observations", &obs.id);
        let already_exists = row_exists_by_id(vault, "observations", &mapped_id)?;
        if already_exists {
            counts.observations.already_imported_skipped += 1;
        } else {
            counts.observations.new_count += 1;
        }
        fn_obs_id_map.insert(obs.id.clone(), mapped_id.clone());

        let mut student_ids = Vec::new();
        let mut seen_s = HashSet::new();
        for sid in &obs.student_ids {
            if let Some(mapped_s) = student_id_map.get(sid) {
                if seen_s.insert(mapped_s.clone()) {
                    student_ids.push(mapped_s.clone());
                }
            }
        }
        let mut domain_ids = Vec::new();
        let mut seen_d = HashSet::new();
        for did in &obs.domain_ids {
            if let Some(mapped_d) = fn_domain_id_map.get(did) {
                if seen_d.insert(mapped_d.clone()) {
                    domain_ids.push(mapped_d.clone());
                }
            }
        }

        planned_observations.push(PlannedObservation {
            id: mapped_id,
            class_id: mapped_class_id,
            raw_text: obs.raw_text.clone(),
            is_quote: obs.is_quote,
            is_milestone: obs.is_milestone,
            starred: obs.starred,
            context_text: obs.context_text.clone(),
            observed_at: obs.observed_at.clone(),
            created_at: obs.created_at.clone(),
            updated_at: obs.updated_at.clone(),
            student_ids,
            domain_ids,
            already_exists,
        });
    }

    // 3. Unsorted Notes (unresolved inbox_items only; reader already filtered resolved_at IS NULL)
    for item in &fn_data.unsorted_notes {
        let Some(mapped_class_id) = class_id_map.get(&item.class_id).cloned() else {
            continue;
        };
        let mapped_id =
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "inbox_items", &item.id);
        let already_exists = row_exists_by_id(vault, "unsorted_notes", &mapped_id)?;
        if already_exists {
            counts.unsorted_notes.already_imported_skipped += 1;
        } else {
            counts.unsorted_notes.new_count += 1;
        }
        planned_unsorted_notes.push(PlannedUnsortedNote {
            id: mapped_id,
            class_id: mapped_class_id,
            raw_text: item.raw_text.clone(),
            source: item.source.clone(),
            captured_at: item.captured_at.clone(),
            created_at: item.created_at.clone(),
            updated_at: item.updated_at.clone(),
            already_exists,
        });
    }

    // 4. Monthly Reports + Orphan Collation Report Synthesis
    // Keyed by (legacy_student_id, month_trimmed) -> mapped monthly_report_id
    let mut report_id_by_student_month: HashMap<(String, String), String> = HashMap::new();

    for rep in &fn_data.reports {
        let Some(mapped_student_id) = student_id_map.get(&rep.student_id).cloned() else {
            continue;
        };
        let Some(mapped_class_id) = legacy_student_class_id.get(&rep.student_id).cloned() else {
            continue;
        };
        let mapped_id =
            deterministic_legacy_id("fieldnotes", &fn_data.fingerprint, "reports", &rep.id);
        let already_exists = row_exists_by_id(vault, "monthly_reports", &mapped_id)?;
        if already_exists {
            counts.monthly_reports.already_imported_skipped += 1;
        } else {
            counts.monthly_reports.new_count += 1;
        }
        let (period_start, period_end, period_label) =
            convert_month_to_period(&rep.month, warnings);
        report_id_by_student_month
            .insert((rep.student_id.clone(), rep.month.trim().to_string()), mapped_id.clone());

        let mut observation_ids = Vec::new();
        let mut seen_o = HashSet::new();
        for oid in &rep.observation_ids {
            if let Some(mapped_o) = fn_obs_id_map.get(oid) {
                if seen_o.insert(mapped_o.clone()) {
                    observation_ids.push(mapped_o.clone());
                }
            }
        }

        planned_monthly_reports.push(PlannedMonthlyReport {
            id: mapped_id,
            class_id: mapped_class_id,
            student_id: mapped_student_id,
            period_start,
            period_end,
            period_label,
            status: rep.status.clone(),
            draft_text: rep.draft_text.clone(),
            teacher_edited: rep.teacher_edited,
            created_at: rep.created_at.clone(),
            updated_at: rep.updated_at.clone(),
            observation_ids,
            already_exists,
        });
    }

    // Scan collation_groups & collation_observation_overrides for orphan (student_id, month) keys
    let mut orphan_keys: BTreeMap<(String, String), String> = BTreeMap::new();
    for cg in &fn_data.collation_groups {
        let key = (cg.student_id.clone(), cg.month.trim().to_string());
        if !report_id_by_student_month.contains_key(&key) {
            orphan_keys.entry(key).or_insert_with(|| cg.created_at.clone());
        }
    }
    for ov in &fn_data.collation_overrides {
        let key = (ov.student_id.clone(), ov.month.trim().to_string());
        if !report_id_by_student_month.contains_key(&key) {
            orphan_keys.entry(key).or_insert_with(|| now.to_string());
        }
    }

    for ((legacy_student_id, month), ts) in orphan_keys {
        let Some(mapped_student_id) = student_id_map.get(&legacy_student_id).cloned() else {
            continue;
        };
        let Some(mapped_class_id) = legacy_student_class_id.get(&legacy_student_id).cloned() else {
            continue;
        };
        let synth_key = format!("{legacy_student_id}:{month}");
        let mapped_id = deterministic_legacy_id(
            "fieldnotes",
            &fn_data.fingerprint,
            "synthesized_reports",
            &synth_key,
        );
        let already_exists = row_exists_by_id(vault, "monthly_reports", &mapped_id)?;
        if already_exists {
            counts.synthesized_monthly_reports.already_imported_skipped += 1;
        } else {
            counts.synthesized_monthly_reports.new_count += 1;
        }
        let (period_start, period_end, period_label) = convert_month_to_period(&month, warnings);
        report_id_by_student_month
            .insert((legacy_student_id, month), mapped_id.clone());

        planned_monthly_reports.push(PlannedMonthlyReport {
            id: mapped_id,
            class_id: mapped_class_id,
            student_id: mapped_student_id,
            period_start,
            period_end,
            period_label,
            status: "todo".to_string(),
            draft_text: String::new(),
            teacher_edited: false,
            created_at: ts.clone(),
            updated_at: ts,
            observation_ids: Vec::new(),
            already_exists,
        });
    }

    // 5. Collation Groups
    for cg in &fn_data.collation_groups {
        let Some(mapped_student_id) = student_id_map.get(&cg.student_id).cloned() else {
            continue;
        };
        let Some(mapped_report_id) = report_id_by_student_month
            .get(&(cg.student_id.clone(), cg.month.trim().to_string()))
            .cloned()
        else {
            continue;
        };
        let mapped_id = deterministic_legacy_id(
            "fieldnotes",
            &fn_data.fingerprint,
            "collation_groups",
            &cg.id,
        );
        let already_exists = row_exists_by_id(vault, "collation_groups", &mapped_id)?;
        if already_exists {
            counts.collation_groups.already_imported_skipped += 1;
        } else {
            counts.collation_groups.new_count += 1;
        }

        let mut observation_ids = Vec::new();
        let mut seen_o = HashSet::new();
        for oid in &cg.observation_ids {
            if let Some(mapped_o) = fn_obs_id_map.get(oid) {
                if seen_o.insert(mapped_o.clone()) {
                    observation_ids.push(mapped_o.clone());
                }
            }
        }

        planned_collation_groups.push(PlannedCollationGroup {
            id: mapped_id,
            monthly_report_id: mapped_report_id,
            student_id: mapped_student_id,
            group_type: cg.group_type.clone(),
            summary_text: cg.summary_text.clone(),
            teacher_edited: cg.teacher_edited,
            created_at: cg.created_at.clone(),
            updated_at: cg.updated_at.clone(),
            observation_ids,
            already_exists,
        });
    }

    // 6. Durable Collation Observation Overrides
    let mut seen_overrides: HashSet<(String, String)> = HashSet::new();
    for ov in &fn_data.collation_overrides {
        let Some(mapped_report_id) = report_id_by_student_month
            .get(&(ov.student_id.clone(), ov.month.trim().to_string()))
            .cloned()
        else {
            continue;
        };
        let Some(mapped_obs_id) = fn_obs_id_map.get(&ov.observation_id).cloned() else {
            continue;
        };
        if !seen_overrides.insert((mapped_report_id.clone(), mapped_obs_id.clone())) {
            continue;
        }
        let already_exists = pair_exists(
            vault,
            "collation_observation_overrides",
            "monthly_report_id",
            &mapped_report_id,
            "observation_id",
            &mapped_obs_id,
        )?;
        if already_exists {
            counts.collation_overrides.already_imported_skipped += 1;
        } else {
            counts.collation_overrides.new_count += 1;
        }
        planned_collation_overrides.push(PlannedCollationOverride {
            monthly_report_id: mapped_report_id,
            observation_id: mapped_obs_id,
            already_exists,
        });
    }

    Ok(())
}

// ============================================================================
// Photo Coverage & Biometric Separation Planning
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn plan_photo_coverage(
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
