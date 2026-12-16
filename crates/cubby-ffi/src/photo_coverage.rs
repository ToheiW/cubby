//! UniFFI Photo Coverage read models & mutations for iPhone `Class → Photos` and
//! `Class → Roster → Student Detail` (`ADR-0016`, Phase 3 Ticket 04).

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use chrono::{Datelike, NaiveDate};
use cubby_core::vault::sync::{
    validate_classroom_photo_relative_path, verify_ancestors_no_symlinks, ClassroomMediaKind,
    CLASSROOM_MEDIA_COVERS_SUBDIR, CLASSROOM_MEDIA_PHOTOS_SUBDIR,
};
use cubby_core::vault::{
    ActivityCategory, ClassroomPhoto, CreatePhotoActivityInput, CreateSemesterInput,
    ImportClassroomPhotoBytesInput, ImportClassroomPhotoInput, ListPhotoActivitiesFilter,
    PhotoActivity, PhotoFileState, PhotoReportStatus, PhotoTag, PhotoTagSource,
    SelectPhotoForReportInput, SelectPhotoForReportOutcome, Semester, Student,
    UpdatePhotoActivityInput, UpsertPhotoTagInput, Vault,
};

use crate::classroom::{
    map_class_summary, parse_or_today_date, resolve_student_avatar_local_path, u32_saturating,
    MobileClassSummary,
};
use crate::error::CubbyFfiError;
use crate::face_cache::MobileNormalizedFaceBox;

// ---------------------------------------------------------------------------
// UniFFI Value DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileActivityCategory {
    English,
    Ib,
    Art,
}

impl From<ActivityCategory> for MobileActivityCategory {
    fn from(value: ActivityCategory) -> Self {
        match value {
            ActivityCategory::English => Self::English,
            ActivityCategory::Ib => Self::Ib,
            ActivityCategory::Art => Self::Art,
        }
    }
}

impl From<MobileActivityCategory> for ActivityCategory {
    fn from(value: MobileActivityCategory) -> Self {
        match value {
            MobileActivityCategory::English => Self::English,
            MobileActivityCategory::Ib => Self::Ib,
            MobileActivityCategory::Art => Self::Art,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobilePhotoTagSource {
    Manual,
    FaceChip,
    ReviewQueue,
    Backfill,
    WasAFaceTag,
}

impl From<PhotoTagSource> for MobilePhotoTagSource {
    fn from(value: PhotoTagSource) -> Self {
        match value {
            PhotoTagSource::Manual => Self::Manual,
            PhotoTagSource::FaceChip => Self::FaceChip,
            PhotoTagSource::ReviewQueue => Self::ReviewQueue,
            PhotoTagSource::Backfill => Self::Backfill,
            PhotoTagSource::WasAFaceTag => Self::WasAFaceTag,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobilePhotoReportStatus {
    NotReady,
    Ready,
    Done,
}

impl From<PhotoReportStatus> for MobilePhotoReportStatus {
    fn from(value: PhotoReportStatus) -> Self {
        match value {
            PhotoReportStatus::NotReady => Self::NotReady,
            PhotoReportStatus::Ready => Self::Ready,
            PhotoReportStatus::Done => Self::Done,
        }
    }
}

/// Local file availability state for a **Classroom Photo** (`ADR-0020`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobilePhotoFileState {
    Available,
    Offloaded,
    Pruned,
}

impl From<PhotoFileState> for MobilePhotoFileState {
    fn from(value: PhotoFileState) -> Self {
        match value {
            PhotoFileState::Available => Self::Available,
            PhotoFileState::Offloaded => Self::Offloaded,
            PhotoFileState::Pruned => Self::Pruned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSemester {
    pub id: String,
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CreateMobileSemesterInput {
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePhotoActivitySummary {
    pub id: String,
    pub class_id: String,
    pub semester_id: String,
    pub name: String,
    pub description: Option<String>,
    pub activity_date: String,
    pub category: Option<MobileActivityCategory>,
    /// Absolute path under `<vault>/classroom_photos/covers/` when a managed cover is set and present.
    pub cover_local_path: Option<String>,
    /// Absolute path of the first available activity photo when no explicit cover is set.
    pub fallback_photo_local_path: Option<String>,
    pub photo_count: u32,
    pub rostered_count: u32,
    pub photographed_count: u32,
    pub missing_count: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePhotoActivityRef {
    pub id: String,
    pub name: String,
    pub activity_date: String,
    pub category: Option<MobileActivityCategory>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobilePhotoTag {
    pub photo_id: String,
    pub student_id: String,
    pub student_short_name: String,
    pub student_full_name: String,
    pub source: MobilePhotoTagSource,
    pub face_box: Option<MobileNormalizedFaceBox>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileClassroomPhoto {
    pub id: String,
    pub activity_id: Option<String>,
    /// Absolute path under `<vault>/classroom_photos/photos/` when present on disk.
    pub local_file_path: Option<String>,
    pub is_missing: bool,
    pub file_state: MobilePhotoFileState,
    pub file_pruned: bool,
    pub original_filename: String,
    pub size_bytes: i64,
    pub captured_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub tags: Vec<MobilePhotoTag>,
    /// Student IDs for whom this photo is selected for the semester photo report (`★ Report`).
    pub report_selected_student_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileActivityRosterStudent {
    pub activity_id: String,
    pub student_id: String,
    pub full_name: String,
    pub short_name: String,
    pub avatar_color: String,
    pub avatar_local_path: Option<String>,
    pub photo_count: u32,
    pub tagged_photo_count: u32,
    pub is_photographed: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ClassPhotosView {
    pub active_classes: Vec<MobileClassSummary>,
    pub selected_class: Option<MobileClassSummary>,
    pub today: String,
    pub suggested_semester_name: String,
    pub semesters: Vec<MobileSemester>,
    pub selected_semester: Option<MobileSemester>,
    pub activities: Vec<MobilePhotoActivitySummary>,
    pub unassigned_count: u32,
    pub unassigned_photos: Vec<MobileClassroomPhoto>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PhotoActivityDetailView {
    pub activity: MobilePhotoActivitySummary,
    pub roster: Vec<MobileActivityRosterStudent>,
    pub photos: Vec<MobileClassroomPhoto>,
    pub available_activities: Vec<MobilePhotoActivityRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileStudentPhotoSummary {
    pub face_consent: bool,
    pub face_reference_count: u32,
    pub semester_id: Option<String>,
    pub semester_name: Option<String>,
    pub english_photographed_count: u32,
    pub ib_photographed_count: u32,
    pub art_photographed_count: u32,
    pub english_report_selected_count: u32,
    pub ib_report_selected_count: u32,
    pub art_report_selected_count: u32,
    pub report_status: Option<MobilePhotoReportStatus>,
}

// ---------------------------------------------------------------------------
// Mutation Inputs & Results
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CreateMobilePhotoActivityInput {
    pub class_id: String,
    pub semester_id: String,
    pub name: String,
    pub activity_date: String,
    pub description: Option<String>,
    pub category: Option<MobileActivityCategory>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateMobilePhotoActivityInput {
    pub id: String,
    pub name: Option<String>,
    pub activity_date: Option<String>,
    pub category: Option<MobileActivityCategory>,
    pub clear_category: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportMobileClassroomPhotoInput {
    pub source_path: String,
    pub captured_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportMobileClassroomPhotoBytesInput {
    pub filename: String,
    pub bytes: Vec<u8>,
    pub captured_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileMoveClassroomPhotosResult {
    pub moved_count: u32,
    pub skipped_duplicate_count: u32,
    pub retained_tag_count: u32,
    pub demoted_tag_count: u32,
    pub removed_tag_count: u32,
    pub dropped_selection_count: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileSyncTagCountsResult {
    pub activity_id: String,
    pub updated_student_count: u32,
    pub detail: PhotoActivityDetailView,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MobileSelectPhotoForReportOutcome {
    Selected {
        cleared_done: bool,
    },
    AlreadySelected,
    NeedsFourthPhotoConfirmation {
        activity_id: String,
        current_count: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileDeselectPhotoForReportResult {
    pub removed: bool,
    pub cleared_done: bool,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

pub(crate) fn suggest_default_semester_name(today: NaiveDate) -> String {
    let year = today.year();
    let month = today.month();
    if month >= 8 {
        let next_two = (year + 1).rem_euclid(100);
        format!("{year}–{next_two:02} Fall")
    } else if month == 1 {
        let prev = year - 1;
        let curr_two = year.rem_euclid(100);
        format!("{prev}–{curr_two:02} Fall")
    } else {
        let prev = year - 1;
        let curr_two = year.rem_euclid(100);
        format!("{prev}–{curr_two:02} Spring")
    }
}

fn parse_optional_iso(raw: Option<&str>) -> Option<NaiveDate> {
    raw.and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
}

/// Silently resolves the active unarchived **Semester** by today's date (falling back to the
/// most recent unarchived **Semester**).
pub(crate) fn resolve_active_semester(semesters: &[Semester], today: NaiveDate) -> Option<Semester> {
    // 1. Prefer an unarchived semester whose [start_date, end_date] contains `today` (with both
    //    bounds specified first, then half-bounded). `list_semesters(false)` already orders by
    //    `start_date DESC`, so the first match is the most recent matching semester.
    if let Some(exact) = semesters.iter().find(|sem| {
        match (
            parse_optional_iso(sem.start_date.as_deref()),
            parse_optional_iso(sem.end_date.as_deref()),
        ) {
            (Some(start), Some(end)) => start <= today && today <= end,
            _ => false,
        }
    }) {
        return Some(exact.clone());
    }

    if let Some(half_bounded) = semesters.iter().find(|sem| {
        match (
            parse_optional_iso(sem.start_date.as_deref()),
            parse_optional_iso(sem.end_date.as_deref()),
        ) {
            (Some(start), None) => start <= today,
            (None, Some(end)) => today <= end,
            _ => false,
        }
    }) {
        return Some(half_bounded.clone());
    }

    semesters.first().cloned()
}

fn map_semester(sem: Semester) -> MobileSemester {
    MobileSemester {
        id: sem.id,
        name: sem.name,
        start_date: sem.start_date,
        end_date: sem.end_date,
        archived: sem.archived,
        created_at: sem.created_at,
        updated_at: sem.updated_at,
    }
}

fn resolve_managed_media_path(
    vault: &Vault,
    relative_path: &str,
    expected_kind: ClassroomMediaKind,
) -> Option<String> {
    let (media_kind, clean_rel) = validate_classroom_photo_relative_path(relative_path).ok()?;
    if media_kind != expected_kind {
        return None;
    }
    if verify_ancestors_no_symlinks(vault.root(), &clean_rel).is_err() {
        return None;
    }
    let candidate = vault.root().join(&clean_rel);
    let meta = fs::symlink_metadata(&candidate).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let subspace = match expected_kind {
        ClassroomMediaKind::Photo => CLASSROOM_MEDIA_PHOTOS_SUBDIR,
        ClassroomMediaKind::Cover => CLASSROOM_MEDIA_COVERS_SUBDIR,
        ClassroomMediaKind::Avatar | ClassroomMediaKind::Enrolment => return None,
    };
    let subspace_root = vault.root().join("classroom_photos").join(subspace);
    let canon_root = fs::canonicalize(&subspace_root).ok()?;
    let canon_file = fs::canonicalize(&candidate).ok()?;
    if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
        return None;
    }
    Some(canon_file.to_string_lossy().into_owned())
}

fn build_photo_activity_summary(
    vault: &Vault,
    activity: PhotoActivity,
) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
    let coverage = vault.get_activity_coverage(&activity.id)?;
    let photos = vault.list_classroom_photos_for_activity(&activity.id)?;
    let cover_local_path = activity
        .cover_relative_path
        .as_deref()
        .and_then(|rel| resolve_managed_media_path(vault, rel, ClassroomMediaKind::Cover));
    let fallback_photo_local_path = if cover_local_path.is_none() {
        photos.iter().find_map(|photo| {
            if photo.file_pruned {
                return None;
            }
            resolve_managed_media_path(vault, &photo.relative_path, ClassroomMediaKind::Photo)
        })
    } else {
        None
    };

    let rostered_count = u32_saturating(coverage.rostered_count);
    let photographed_count = u32_saturating(coverage.photographed_count);
    let missing_count = u32_saturating(coverage.unphotographed_student_ids.len());

    Ok(MobilePhotoActivitySummary {
        id: activity.id,
        class_id: activity.class_id,
        semester_id: activity.semester_id,
        name: activity.name,
        description: activity.description,
        activity_date: activity.activity_date,
        category: activity.category.map(Into::into),
        cover_local_path,
        fallback_photo_local_path,
        photo_count: u32_saturating(photos.len()),
        rostered_count,
        photographed_count,
        missing_count,
        created_at: activity.created_at,
        updated_at: activity.updated_at,
    })
}

fn map_photo_tag(
    tag: PhotoTag,
    students_by_id: &HashMap<String, (String, String)>,
) -> MobilePhotoTag {
    let (short_name, full_name) = students_by_id
        .get(&tag.student_id)
        .cloned()
        .unwrap_or_else(|| (tag.student_id.clone(), tag.student_id.clone()));
    MobilePhotoTag {
        photo_id: tag.photo_id,
        student_id: tag.student_id,
        student_short_name: short_name,
        student_full_name: full_name,
        source: tag.source.into(),
        face_box: tag.face_box.map(Into::into),
    }
}

fn map_classroom_photo(
    vault: &Vault,
    photo: ClassroomPhoto,
    tags: Vec<MobilePhotoTag>,
    report_selected_student_ids: Vec<String>,
) -> MobileClassroomPhoto {
    let mut file_state = MobilePhotoFileState::from(photo.file_state);
    let local_file_path = if file_state == MobilePhotoFileState::Available {
        match resolve_managed_media_path(vault, &photo.relative_path, ClassroomMediaKind::Photo) {
            Some(path) => Some(path),
            None => {
                file_state = MobilePhotoFileState::Offloaded;
                None
            }
        }
    } else {
        None
    };
    let is_missing = file_state != MobilePhotoFileState::Available;
    MobileClassroomPhoto {
        id: photo.id,
        activity_id: photo.activity_id,
        local_file_path,
        is_missing,
        file_state,
        file_pruned: photo.file_pruned,
        original_filename: photo.original_filename,
        size_bytes: photo.size_bytes,
        captured_at: photo.captured_at,
        created_at: photo.created_at,
        updated_at: photo.updated_at,
        tags,
        report_selected_student_ids,
    }
}

fn build_report_selection_map_for_activity(
    vault: &Vault,
    class_id: &str,
    semester_id: &str,
    activity_id: &str,
) -> Result<HashMap<String, Vec<String>>, CubbyFfiError> {
    let reports = vault.list_class_semester_photo_reports(class_id, semester_id)?;
    let mut by_photo: HashMap<String, Vec<String>> = HashMap::new();
    for report in reports {
        for group in report.activities {
            if group.activity_id == activity_id {
                for pid in group.photo_ids {
                    by_photo.entry(pid).or_default().push(report.student_id.clone());
                }
            }
        }
    }
    Ok(by_photo)
}

pub(crate) fn student_name_lookup(
    vault: &Vault,
    class_id: &str,
) -> Result<HashMap<String, (String, String)>, CubbyFfiError> {
    let students = vault.list_students(class_id, true)?;
    Ok(students
        .into_iter()
        .map(|s| {
            let short = if s.short_name.trim().is_empty() {
                s.full_name.clone()
            } else {
                s.short_name
            };
            (s.id, (short, s.full_name))
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Coarse Read Models
// ---------------------------------------------------------------------------

pub fn build_class_photos_view(
    vault: &Vault,
    requested_class_id: Option<&str>,
    requested_semester_id: Option<&str>,
    today_override: Option<&str>,
) -> Result<ClassPhotosView, CubbyFfiError> {
    let today_date = parse_or_today_date(today_override)?;
    let today_iso = today_date.format("%Y-%m-%d").to_string();
    let suggested_semester_name = suggest_default_semester_name(today_date);

    let raw_active_classes = vault.list_classes(false)?;
    let mut active_classes = Vec::with_capacity(raw_active_classes.len());
    for class in raw_active_classes {
        active_classes.push(map_class_summary(vault, class)?);
    }

    let selected_class = requested_class_id
        .and_then(|req| active_classes.iter().find(|c| c.id == req).cloned())
        .or_else(|| active_classes.first().cloned());

    let raw_semesters = vault.list_semesters(true)?;
    let unarchived_semesters: Vec<Semester> = raw_semesters
        .iter()
        .filter(|s| !s.archived)
        .cloned()
        .collect();
    let selected_semester_raw = requested_semester_id
        .and_then(|req| raw_semesters.iter().find(|s| s.id == req).cloned())
        .or_else(|| resolve_active_semester(&unarchived_semesters, today_date))
        .or_else(|| raw_semesters.first().cloned());

    let semesters: Vec<MobileSemester> = raw_semesters.into_iter().map(map_semester).collect();
    let selected_semester = selected_semester_raw.map(map_semester);

    let raw_unassigned = vault.list_unassigned_classroom_photos()?;
    let unassigned_photos: Vec<MobileClassroomPhoto> = raw_unassigned
        .into_iter()
        .map(|photo| map_classroom_photo(vault, photo, vec![], vec![]))
        .collect();
    let unassigned_count = u32_saturating(unassigned_photos.len());

    let activities = match (&selected_class, &selected_semester) {
        (Some(cls), Some(sem)) => {
            let raw_activities = vault.list_photo_activities(ListPhotoActivitiesFilter {
                class_id: cls.id.clone(),
                semester_id: sem.id.clone(),
                category: None,
            })?;
            let mut summaries = Vec::with_capacity(raw_activities.len());
            for act in raw_activities {
                summaries.push(build_photo_activity_summary(vault, act)?);
            }
            summaries
        }
        _ => vec![],
    };

    Ok(ClassPhotosView {
        active_classes,
        selected_class,
        today: today_iso,
        suggested_semester_name,
        semesters,
        selected_semester,
        activities,
        unassigned_count,
        unassigned_photos,
    })
}

pub fn build_photo_activity_detail_view(
    vault: &Vault,
    activity_id: &str,
) -> Result<PhotoActivityDetailView, CubbyFfiError> {
    let raw_activity = vault.get_photo_activity(activity_id)?;
    let class_id = raw_activity.class_id.clone();
    let semester_id = raw_activity.semester_id.clone();

    let all_students = vault.list_students(&class_id, true)?;
    let students_by_id: HashMap<String, Student> = all_students
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();
    let student_names: HashMap<String, (String, String)> = students_by_id
        .iter()
        .map(|(id, s)| {
            let short = if s.short_name.trim().is_empty() {
                s.full_name.clone()
            } else {
                s.short_name.clone()
            };
            (id.clone(), (short, s.full_name.clone()))
        })
        .collect();

    let raw_roster = vault.list_activity_roster(activity_id)?;
    let mut roster: Vec<MobileActivityRosterStudent> = raw_roster
        .into_iter()
        .map(|entry| {
            let student = students_by_id.get(&entry.student_id);
            let full_name = student
                .map(|s| s.full_name.clone())
                .unwrap_or_else(|| entry.student_id.clone());
            let short_name = student
                .map(|s| {
                    if s.short_name.trim().is_empty() {
                        s.full_name.clone()
                    } else {
                        s.short_name.clone()
                    }
                })
                .unwrap_or_else(|| full_name.clone());
            let avatar_color = student
                .map(|s| s.avatar_color.clone())
                .unwrap_or_else(|| "blue".to_string());
            let avatar_local_path =
                student.and_then(|s| resolve_student_avatar_local_path(vault, s));
            let photo_count = u32::try_from(entry.photo_count.max(0)).unwrap_or(u32::MAX);
            let tagged_photo_count =
                u32::try_from(entry.tagged_photo_count.max(0)).unwrap_or(u32::MAX);
            MobileActivityRosterStudent {
                activity_id: entry.activity_id,
                student_id: entry.student_id,
                full_name,
                short_name,
                avatar_color,
                avatar_local_path,
                photo_count,
                tagged_photo_count,
                is_photographed: entry.is_photographed,
            }
        })
        .collect();

    // Missing-first ordering: unphotographed students (photo_count == 0) surfaced first.
    roster.sort_by(|a, b| {
        a.is_photographed
            .cmp(&b.is_photographed)
            .then_with(|| a.short_name.to_lowercase().cmp(&b.short_name.to_lowercase()))
            .then_with(|| a.full_name.to_lowercase().cmp(&b.full_name.to_lowercase()))
            .then_with(|| a.student_id.cmp(&b.student_id))
    });

    let all_tags = vault.list_photo_tags_for_activity(activity_id)?;
    let mut tags_by_photo: HashMap<String, Vec<MobilePhotoTag>> = HashMap::new();
    for tag in all_tags {
        tags_by_photo
            .entry(tag.photo_id.clone())
            .or_default()
            .push(map_photo_tag(tag, &student_names));
    }

    let report_selections_by_photo =
        build_report_selection_map_for_activity(vault, &class_id, &semester_id, activity_id)?;

    let raw_photos = vault.list_classroom_photos_for_activity(activity_id)?;
    let photos: Vec<MobileClassroomPhoto> = raw_photos
        .into_iter()
        .map(|photo| {
            let pid = photo.id.clone();
            let tags = tags_by_photo.remove(&pid).unwrap_or_default();
            let report_selected = report_selections_by_photo
                .get(&pid)
                .cloned()
                .unwrap_or_default();
            map_classroom_photo(vault, photo, tags, report_selected)
        })
        .collect();

    let available_activities: Vec<MobilePhotoActivityRef> = vault
        .list_photo_activities(ListPhotoActivitiesFilter {
            class_id,
            semester_id,
            category: None,
        })?
        .into_iter()
        .map(|act| MobilePhotoActivityRef {
            id: act.id,
            name: act.name,
            activity_date: act.activity_date,
            category: act.category.map(Into::into),
        })
        .collect();

    let activity = build_photo_activity_summary(vault, raw_activity)?;

    Ok(PhotoActivityDetailView {
        activity,
        roster,
        photos,
        available_activities,
    })
}

pub fn build_student_photo_summary(
    vault: &Vault,
    student: &Student,
    today_date: NaiveDate,
) -> Result<MobileStudentPhotoSummary, CubbyFfiError> {
    let refs = vault.list_face_references_for_student(&student.id)?;
    let face_reference_count = u32_saturating(refs.len());

    let unarchived_semesters = vault.list_semesters(false)?;
    let active_semester = resolve_active_semester(&unarchived_semesters, today_date);

    let Some(sem) = active_semester else {
        return Ok(MobileStudentPhotoSummary {
            face_consent: student.face_consent,
            face_reference_count,
            semester_id: None,
            semester_name: None,
            english_photographed_count: 0,
            ib_photographed_count: 0,
            art_photographed_count: 0,
            english_report_selected_count: 0,
            ib_report_selected_count: 0,
            art_report_selected_count: 0,
            report_status: None,
        });
    };

    let coverage_entries = vault.get_semester_coverage(&student.class_id, &sem.id)?;
    let coverage = coverage_entries
        .into_iter()
        .find(|entry| entry.student_id == student.id);

    let report = vault.get_student_semester_photo_report(&student.id, &sem.id)?;
    let mut english_selected = 0usize;
    let mut ib_selected = 0usize;
    let mut art_selected = 0usize;
    for group in &report.activities {
        match group.category {
            ActivityCategory::English => english_selected += group.photo_ids.len(),
            ActivityCategory::Ib => ib_selected += group.photo_ids.len(),
            ActivityCategory::Art => art_selected += group.photo_ids.len(),
        }
    }

    Ok(MobileStudentPhotoSummary {
        face_consent: student.face_consent,
        face_reference_count,
        semester_id: Some(sem.id),
        semester_name: Some(sem.name),
        english_photographed_count: coverage
            .as_ref()
            .map(|c| u32_saturating(c.english_photographed_count))
            .unwrap_or(0),
        ib_photographed_count: coverage
            .as_ref()
            .map(|c| u32_saturating(c.ib_photographed_count))
            .unwrap_or(0),
        art_photographed_count: coverage
            .as_ref()
            .map(|c| u32_saturating(c.art_photographed_count))
            .unwrap_or(0),
        english_report_selected_count: u32_saturating(english_selected),
        ib_report_selected_count: u32_saturating(ib_selected),
        art_report_selected_count: u32_saturating(art_selected),
        report_status: Some(report.status.into()),
    })
}

pub fn list_unassigned_classroom_photos(
    vault: &Vault,
) -> Result<Vec<MobileClassroomPhoto>, CubbyFfiError> {
    let raw = vault.list_unassigned_classroom_photos()?;
    Ok(raw
        .into_iter()
        .map(|photo| map_classroom_photo(vault, photo, vec![], vec![]))
        .collect())
}

// ---------------------------------------------------------------------------
// Mutations
// ---------------------------------------------------------------------------

pub fn create_semester(
    vault: &mut Vault,
    input: CreateMobileSemesterInput,
) -> Result<MobileSemester, CubbyFfiError> {
    let sem = vault.create_semester(CreateSemesterInput {
        name: input.name,
        start_date: input.start_date,
        end_date: input.end_date,
    })?;
    Ok(map_semester(sem))
}

pub fn create_photo_activity(
    vault: &mut Vault,
    input: CreateMobilePhotoActivityInput,
) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
    let activity = vault.create_photo_activity(CreatePhotoActivityInput {
        class_id: input.class_id,
        semester_id: input.semester_id,
        name: input.name,
        activity_date: input.activity_date,
        description: input.description,
        category: input.category.map(Into::into),
    })?;
    build_photo_activity_summary(vault, activity)
}

pub fn update_photo_activity(
    vault: &mut Vault,
    input: UpdateMobilePhotoActivityInput,
) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
    let activity = vault.update_photo_activity(UpdatePhotoActivityInput {
        id: input.id,
        name: input.name,
        description: None,
        clear_description: false,
        activity_date: input.activity_date,
        category: input.category.map(Into::into),
        clear_category: input.clear_category,
    })?;
    build_photo_activity_summary(vault, activity)
}

pub fn set_photo_activity_cover_from_photo(
    vault: &mut Vault,
    activity_id: String,
    photo_id: String,
) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
    let photo = vault.get_classroom_photo(&photo_id)?;
    let local_path = resolve_managed_media_path(vault, &photo.relative_path, ClassroomMediaKind::Photo)
        .ok_or_else(|| CubbyFfiError::Validation {
            message: format!(
                "Cannot set cover from photo '{}' because its file is not present on this device yet.",
                photo.original_filename
            ),
        })?;
    let updated =
        vault.set_photo_activity_cover_from_file(&activity_id, &PathBuf::from(local_path))?;
    build_photo_activity_summary(vault, updated)
}

pub fn set_photo_activity_cover_from_file(
    vault: &mut Vault,
    activity_id: String,
    source_path: String,
) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
    let updated =
        vault.set_photo_activity_cover_from_file(&activity_id, &PathBuf::from(source_path))?;
    build_photo_activity_summary(vault, updated)
}

pub fn set_photo_activity_cover_from_bytes(
    vault: &mut Vault,
    activity_id: String,
    filename: String,
    bytes: Vec<u8>,
) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
    let updated = vault.set_photo_activity_cover_from_bytes(&activity_id, &filename, &bytes)?;
    build_photo_activity_summary(vault, updated)
}

pub fn clear_photo_activity_cover(
    vault: &mut Vault,
    activity_id: String,
) -> Result<MobilePhotoActivitySummary, CubbyFfiError> {
    let updated = vault.clear_photo_activity_cover(&activity_id)?;
    build_photo_activity_summary(vault, updated)
}

pub fn import_classroom_photos_from_files(
    vault: &mut Vault,
    activity_id: Option<String>,
    items: Vec<ImportMobileClassroomPhotoInput>,
) -> Result<Vec<MobileClassroomPhoto>, CubbyFfiError> {
    let mut imported = Vec::with_capacity(items.len());
    for item in items {
        match vault.import_classroom_photo_from_file(ImportClassroomPhotoInput {
            source_path: PathBuf::from(item.source_path),
            activity_id: activity_id.clone(),
            captured_at: item.captured_at,
        }) {
            Ok(photo) => imported.push(map_classroom_photo(vault, photo, vec![], vec![])),
            Err(cubby_core::vault::VaultError::DuplicatePhotoInActivity { .. }) => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(imported)
}

pub fn import_classroom_photos_from_bytes(
    vault: &mut Vault,
    activity_id: Option<String>,
    items: Vec<ImportMobileClassroomPhotoBytesInput>,
) -> Result<Vec<MobileClassroomPhoto>, CubbyFfiError> {
    let mut imported = Vec::with_capacity(items.len());
    for item in items {
        match vault.import_classroom_photo_from_bytes(ImportClassroomPhotoBytesInput {
            filename: item.filename,
            bytes: item.bytes,
            activity_id: activity_id.clone(),
            captured_at: item.captured_at,
        }) {
            Ok(photo) => imported.push(map_classroom_photo(vault, photo, vec![], vec![])),
            Err(cubby_core::vault::VaultError::DuplicatePhotoInActivity { .. }) => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(imported)
}

pub fn move_classroom_photos(
    vault: &mut Vault,
    photo_ids: Vec<String>,
    destination_activity_id: Option<String>,
) -> Result<MobileMoveClassroomPhotosResult, CubbyFfiError> {
    let mut moved_count = 0usize;
    let mut skipped_duplicate_count = 0usize;
    let mut retained_tag_count = 0usize;
    let mut demoted_tag_count = 0usize;
    let mut removed_tag_count = 0usize;
    let mut dropped_selection_count = 0usize;

    for photo_id in photo_ids {
        let res = vault.move_classroom_photo(&photo_id, destination_activity_id.as_deref())?;
        if res.skipped_as_duplicate {
            skipped_duplicate_count += 1;
            continue;
        }
        moved_count += 1;
        retained_tag_count += res.retained_tag_student_ids.len();
        demoted_tag_count += res.demoted_tag_student_ids.len();
        removed_tag_count += res.removed_tag_student_ids.len();
        dropped_selection_count += res.dropped_selection_student_ids.len();
    }

    Ok(MobileMoveClassroomPhotosResult {
        moved_count: u32_saturating(moved_count),
        skipped_duplicate_count: u32_saturating(skipped_duplicate_count),
        retained_tag_count: u32_saturating(retained_tag_count),
        demoted_tag_count: u32_saturating(demoted_tag_count),
        removed_tag_count: u32_saturating(removed_tag_count),
        dropped_selection_count: u32_saturating(dropped_selection_count),
    })
}

pub fn delete_classroom_photos(
    vault: &mut Vault,
    photo_ids: Vec<String>,
) -> Result<u32, CubbyFfiError> {
    let mut deleted = 0usize;
    for photo_id in photo_ids {
        let _ = vault.delete_classroom_photo(&photo_id)?;
        deleted += 1;
    }
    Ok(u32_saturating(deleted))
}

pub fn set_activity_student_photo_count(
    vault: &mut Vault,
    activity_id: String,
    student_id: String,
    photo_count: u32,
) -> Result<PhotoActivityDetailView, CubbyFfiError> {
    let _ = vault.set_photo_count(&activity_id, &student_id, i64::from(photo_count))?;
    build_photo_activity_detail_view(vault, &activity_id)
}

pub fn sync_activity_tag_counts(
    vault: &mut Vault,
    activity_id: String,
) -> Result<MobileSyncTagCountsResult, CubbyFfiError> {
    let result = vault.apply_tag_counts(&activity_id)?;
    let detail = build_photo_activity_detail_view(vault, &activity_id)?;
    Ok(MobileSyncTagCountsResult {
        activity_id: result.activity_id,
        updated_student_count: u32_saturating(result.updated_student_count),
        detail,
    })
}

pub fn set_classroom_photo_tag(
    vault: &mut Vault,
    photo_id: String,
    student_id: String,
    tagged: bool,
) -> Result<MobileClassroomPhoto, CubbyFfiError> {
    if tagged {
        let _ = vault.upsert_photo_tag(UpsertPhotoTagInput {
            photo_id: photo_id.clone(),
            student_id,
            source: PhotoTagSource::Manual,
            face_box: None,
        })?;
    } else {
        let _ = vault.remove_photo_tag(&photo_id, &student_id)?;
    }

    build_classroom_photo_dto(vault, &photo_id)
}

pub(crate) fn build_classroom_photo_dto(
    vault: &Vault,
    photo_id: &str,
) -> Result<MobileClassroomPhoto, CubbyFfiError> {
    let photo = vault.get_classroom_photo(photo_id)?;
    let (tags, report_selected) = if let Some(ref act_id) = photo.activity_id {
        let activity = vault.get_photo_activity(act_id)?;
        let student_names = student_name_lookup(vault, &activity.class_id)?;
        let raw_tags = vault.list_photo_tags_for_photo(&photo.id)?;
        let mapped_tags = raw_tags
            .into_iter()
            .map(|t| map_photo_tag(t, &student_names))
            .collect();
        let selections = build_report_selection_map_for_activity(
            vault,
            &activity.class_id,
            &activity.semester_id,
            &activity.id,
        )?;
        let selected = selections.get(&photo.id).cloned().unwrap_or_default();
        (mapped_tags, selected)
    } else {
        (vec![], vec![])
    };

    Ok(map_classroom_photo(vault, photo, tags, report_selected))
}

pub fn select_photo_for_report(
    vault: &mut Vault,
    student_id: String,
    photo_id: String,
    confirm_fourth_photo: bool,
) -> Result<MobileSelectPhotoForReportOutcome, CubbyFfiError> {
    let outcome = vault.select_photo_for_report(SelectPhotoForReportInput {
        student_id,
        photo_id,
        confirm_fourth_photo,
    })?;
    Ok(match outcome {
        SelectPhotoForReportOutcome::Selected { cleared_done, .. } => {
            MobileSelectPhotoForReportOutcome::Selected { cleared_done }
        }
        SelectPhotoForReportOutcome::AlreadySelected { .. } => {
            MobileSelectPhotoForReportOutcome::AlreadySelected
        }
        SelectPhotoForReportOutcome::NeedsFourthPhotoConfirmation {
            activity_id,
            current_count,
            ..
        } => MobileSelectPhotoForReportOutcome::NeedsFourthPhotoConfirmation {
            activity_id,
            current_count: u32_saturating(current_count),
        },
    })
}

pub fn deselect_photo_for_report(
    vault: &mut Vault,
    student_id: String,
    photo_id: String,
) -> Result<MobileDeselectPhotoForReportResult, CubbyFfiError> {
    let result = vault.deselect_photo_for_report(&student_id, &photo_id)?;
    Ok(MobileDeselectPhotoForReportResult {
        removed: result.removed,
        cleared_done: result.cleared_done,
    })
}
