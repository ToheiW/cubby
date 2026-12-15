//! UniFFI Classroom Storage summary, mobile offload guard/action, and local `FaceCache`
//! clearing exports (`ADR-0019`, `ADR-0020`).

use cubby_core::vault::{
    ClassroomStorageSummary, ClearLocalFaceCacheResult, MobileOffloadBlockReason as CoreBlockReason,
    MobileOffloadEligibility as CoreOffloadEligibility, OffloadArchivedPhotosResult,
    SemesterStorageSummary, Vault,
};

use crate::classroom::u32_saturating;
use crate::error::CubbyFfiError;

// ---------------------------------------------------------------------------
// UniFFI Value DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileSemesterStorageSummary {
    pub semester_id: String,
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub archived: bool,
    pub activity_count: u32,
    pub total_photo_count: u32,
    pub on_disk_photo_count: u32,
    pub offloaded_photo_count: u32,
    pub pruned_photo_count: u32,
    pub on_disk_bytes: u64,
    pub report_selected_photo_count: u32,
    pub report_selected_on_disk_bytes: u64,
}

impl From<SemesterStorageSummary> for MobileSemesterStorageSummary {
    fn from(value: SemesterStorageSummary) -> Self {
        Self {
            semester_id: value.semester_id,
            name: value.name,
            start_date: value.start_date,
            end_date: value.end_date,
            archived: value.archived,
            activity_count: u32_saturating(value.activity_count),
            total_photo_count: u32_saturating(value.total_photo_count),
            on_disk_photo_count: u32_saturating(value.on_disk_photo_count),
            offloaded_photo_count: u32_saturating(value.offloaded_photo_count),
            pruned_photo_count: u32_saturating(value.pruned_photo_count),
            on_disk_bytes: value.on_disk_bytes,
            report_selected_photo_count: u32_saturating(value.report_selected_photo_count),
            report_selected_on_disk_bytes: value.report_selected_on_disk_bytes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileClassroomStorageSummary {
    pub semesters: Vec<MobileSemesterStorageSummary>,
    pub unassigned_photo_count: u32,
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

impl From<ClassroomStorageSummary> for MobileClassroomStorageSummary {
    fn from(value: ClassroomStorageSummary) -> Self {
        Self {
            semesters: value.semesters.into_iter().map(Into::into).collect(),
            unassigned_photo_count: u32_saturating(value.unassigned_photo_count),
            unassigned_bytes: value.unassigned_bytes,
            avatars_bytes: value.avatars_bytes,
            covers_bytes: value.covers_bytes,
            enrolments_bytes: value.enrolments_bytes,
            assets_bytes: value.assets_bytes,
            inbox_bytes: value.inbox_bytes,
            vault_db_bytes: value.vault_db_bytes,
            face_cache_bytes: value.face_cache_bytes,
            total_vault_bytes: value.total_vault_bytes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileOffloadBlockReason {
    NotPaired,
    UnpushedSyncOps,
    UnuploadedLocalPhotos,
}

impl From<CoreBlockReason> for MobileOffloadBlockReason {
    fn from(value: CoreBlockReason) -> Self {
        match value {
            CoreBlockReason::NotPaired => Self::NotPaired,
            CoreBlockReason::UnpushedSyncOps => Self::UnpushedSyncOps,
            CoreBlockReason::UnuploadedLocalPhotos => Self::UnuploadedLocalPhotos,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileOffloadEligibility {
    pub eligible: bool,
    pub reasons: Vec<MobileOffloadBlockReason>,
    pub unpushed_op_count: u32,
    pub unuploaded_photo_count: u32,
    pub message: Option<String>,
}

impl From<CoreOffloadEligibility> for MobileOffloadEligibility {
    fn from(value: CoreOffloadEligibility) -> Self {
        Self {
            eligible: value.eligible,
            reasons: value.reasons.into_iter().map(Into::into).collect(),
            unpushed_op_count: u32_saturating(value.unpushed_op_count),
            unuploaded_photo_count: u32_saturating(value.unuploaded_photo_count),
            message: value.message,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileOffloadArchivedPhotosResult {
    pub offloaded_photo_count: u32,
    pub bytes_reclaimed: u64,
    pub skipped_missing_count: u32,
}

impl From<OffloadArchivedPhotosResult> for MobileOffloadArchivedPhotosResult {
    fn from(value: OffloadArchivedPhotosResult) -> Self {
        Self {
            offloaded_photo_count: u32_saturating(value.offloaded_photo_count),
            bytes_reclaimed: value.bytes_reclaimed,
            skipped_missing_count: u32_saturating(value.skipped_missing_count),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileClearLocalFaceCacheResult {
    pub deleted_photo_face_count: u32,
    pub deleted_enrolment_embedding_count: u32,
    pub deleted_photo_state_count: u32,
    pub deleted_job_count: u32,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub bytes_reclaimed: u64,
}

impl From<ClearLocalFaceCacheResult> for MobileClearLocalFaceCacheResult {
    fn from(value: ClearLocalFaceCacheResult) -> Self {
        Self {
            deleted_photo_face_count: u32_saturating(value.deleted_photo_face_count),
            deleted_enrolment_embedding_count: u32_saturating(
                value.deleted_enrolment_embedding_count,
            ),
            deleted_photo_state_count: u32_saturating(value.deleted_photo_state_count),
            deleted_job_count: u32_saturating(value.deleted_job_count),
            bytes_before: value.bytes_before,
            bytes_after: value.bytes_after,
            bytes_reclaimed: value.bytes_reclaimed,
        }
    }
}

// ---------------------------------------------------------------------------
// Vault Bridges
// ---------------------------------------------------------------------------

pub fn classroom_storage_summary(
    vault: &Vault,
) -> Result<MobileClassroomStorageSummary, CubbyFfiError> {
    Ok(vault.classroom_storage_summary()?.into())
}

pub fn check_mobile_offload_eligibility(
    vault: &Vault,
) -> Result<MobileOffloadEligibility, CubbyFfiError> {
    Ok(vault.check_mobile_offload_eligibility()?.into())
}

pub fn offload_archived_semester_photos(
    vault: &Vault,
    semester_id: Option<String>,
) -> Result<MobileOffloadArchivedPhotosResult, CubbyFfiError> {
    Ok(vault.offload_archived_semester_photos(semester_id)?.into())
}

pub fn clear_local_face_cache(
    vault: &Vault,
) -> Result<MobileClearLocalFaceCacheResult, CubbyFfiError> {
    Ok(vault.clear_local_face_cache()?.into())
}
