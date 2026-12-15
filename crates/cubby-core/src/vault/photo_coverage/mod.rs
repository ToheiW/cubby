//! Photo Coverage domain operations: **Photo Activities**, **Activity Rosters**,
//! **Classroom Photos**, **Photo Tags**, **Semester Photo Reports** (**Photo Report Selections**,
//! **Done** sign-offs, and dismissible notices), **Reference Gallery** pointers, box-keyed face
//! rejections/dismissals, and **Forget face data**.

mod activities;
mod export;
mod face_gallery;
mod photos;
mod tags_and_reports;

use serde::{Deserialize, Serialize};

use crate::face_matcher::FaceBox;
use crate::vault::VaultError;

pub use activities::{
    ActivityCoverageSummary, ActivityRosterEntry, CreatePhotoActivityInput,
    DeletePhotoActivityResult, ListPhotoActivitiesFilter, PhotoActivitiesOverview,
    PhotoActivitiesOverviewInput, PhotoActivity, PhotoActivityDetail, PhotoActivitySummary,
    SemesterStudentCoverageEntry, SyncTagCountsResult, UpdatePhotoActivityInput,
};
pub(in crate::vault) use export::next_available_destination_path;
pub use export::{
    safe_name, CopyPhotosIntoFolderInput, CopyPhotosIntoFolderResult,
    ExportSemesterPhotoReportsInput, ExportSemesterPhotoReportsResult, PhotoReportExportScope,
    StudentPhotoReportExportSummary,
};
pub(crate) use face_gallery::forget_student_face_data_in_tx;
pub use face_gallery::{
    AddFaceDismissalInput, AddFaceRejectionInput, AddPhotoFaceReferenceInput, FaceDismissal,
    FaceReference, FaceRejection, ForgetFaceDataResult,
};
pub use photos::{
    ClassroomPhoto, DeleteClassroomPhotoResult, ImportClassroomPhotoBytesInput,
    ImportClassroomPhotoInput, ImportClassroomPhotosResult, MoveClassroomPhotoResult,
    PhotoFileState, SkippedClassroomPhotoImport,
};
pub use tags_and_reports::{
    DeselectPhotoForReportResult, PhotoReportActivityGroup, PhotoReportNotice, PhotoReportSelection,
    PhotoReportStatus, PhotoTag, PhotoTagSource, SelectPhotoForReportInput,
    SelectPhotoForReportOutcome, SemesterPhotoReportCategoryCounts,
    SemesterPhotoReportStudentEntry, SemesterPhotoReportsOverview,
    SemesterPhotoReportsOverviewInput, StudentPhotoReportPickerDetail, StudentReportPickerActivity,
    StudentReportPickerPhoto, StudentSemesterPhotoReport, UpsertPhotoTagInput,
    UsedReportActivitySummary, REPORT_MAX_PHOTOS_PER_ACTIVITY, REPORT_MIN_PHOTOS_PER_ACTIVITY,
    REPORT_REQUIRED_ACTIVITY_COUNT,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ActivityCategory {
    English,
    Ib,
    Art,
}

impl ActivityCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::English => "english",
            Self::Ib => "ib",
            Self::Art => "art",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, VaultError> {
        match value {
            "english" => Ok(Self::English),
            "ib" => Ok(Self::Ib),
            "art" => Ok(Self::Art),
            other => Err(VaultError::Validation(format!(
                "Invalid photo activity category: '{other}'."
            ))),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Ib => "IB",
            Self::Art => "Art",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct NormalizedFaceBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl NormalizedFaceBox {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn validate(&self) -> Result<(), VaultError> {
        let all_finite =
            self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite();
        if !all_finite {
            return Err(VaultError::Validation(
                "Face box coordinates must be finite numbers.".to_string(),
            ));
        }
        if self.x < 0.0 || self.x > 1.0 || self.y < 0.0 || self.y > 1.0 {
            return Err(VaultError::Validation(
                "Normalized face box origin (x, y) must be within [0.0, 1.0].".to_string(),
            ));
        }
        if self.w <= 0.0 || self.w > 1.0 || self.h <= 0.0 || self.h > 1.0 {
            return Err(VaultError::Validation(
                "Normalized face box dimensions (w, h) must be within (0.0, 1.0].".to_string(),
            ));
        }
        Ok(())
    }

    pub fn to_face_box(&self) -> FaceBox {
        FaceBox::new(self.x as f32, self.y as f32, self.w as f32, self.h as f32)
    }

    pub fn from_face_box(b: FaceBox) -> Self {
        Self {
            x: b.x as f64,
            y: b.y as f64,
            w: b.w as f64,
            h: b.h as f64,
        }
    }
}

impl From<FaceBox> for NormalizedFaceBox {
    fn from(b: FaceBox) -> Self {
        Self::from_face_box(b)
    }
}

impl From<NormalizedFaceBox> for FaceBox {
    fn from(b: NormalizedFaceBox) -> Self {
        b.to_face_box()
    }
}
