mod batch;
mod bundle;
mod overrides;
mod picker;
mod slots;
mod sync;
mod template;
mod tray;
mod weeks;

use chrono::{Datelike, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    Asset, AssetGroup, BundleSizeEstimate, LessonSummary, MissingAssetWarning,
    TimetableWeekPrepChecklist, VaultError,
};
pub(in crate::vault) use weeks::ensure_week_materialized_in_tx;

pub const DEFAULT_ACTIVE_WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateSlot {
    pub weekday: u8,
    pub label_override: Option<String>,
    pub no_plan_needed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateRow {
    pub id: String,
    pub start_time: String,
    pub end_time: Option<String>,
    pub default_label: Option<String>,
    pub sort_order: i64,
    pub slots: Vec<ScheduleTemplateSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplate {
    pub active_weekdays: Vec<u8>,
    pub rows: Vec<ScheduleTemplateRow>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateSlotInput {
    pub weekday: u8,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub label_override: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub no_plan_needed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateRowInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub id: Option<String>,
    pub start_time: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_time: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub default_label: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub slots: Vec<ScheduleTemplateSlotInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SaveScheduleTemplateInput {
    pub active_weekdays: Vec<u8>,
    pub rows: Vec<ScheduleTemplateRowInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeekDay {
    pub weekday: u8,
    pub date: String,
    pub is_extra_day: bool,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum TimetableItemKind {
    Lesson,
    Asset,
    AssetGroup,
}

impl TimetableItemKind {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Lesson => "lesson",
            Self::Asset => "asset",
            Self::AssetGroup => "asset_group",
        }
    }

    pub(super) const fn id_column(self) -> &'static str {
        match self {
            Self::Lesson => "lesson_id",
            Self::Asset => "asset_id",
            Self::AssetGroup => "asset_group_id",
        }
    }

    pub(super) fn fk_columns<'a>(
        self,
        id: &'a str,
    ) -> (Option<&'a str>, Option<&'a str>, Option<&'a str>) {
        match self {
            Self::Lesson => (Some(id), None, None),
            Self::Asset => (None, Some(id), None),
            Self::AssetGroup => (None, None, Some(id)),
        }
    }

    pub fn from_db_str(raw: &str) -> Result<Self, VaultError> {
        match raw {
            "lesson" => Ok(Self::Lesson),
            "asset" => Ok(Self::Asset),
            "asset_group" => Ok(Self::AssetGroup),
            other => Err(VaultError::Validation(format!(
                "Invalid Timetable item kind: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(
    tag = "itemKind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TimetableItemTarget {
    #[serde(rename_all = "camelCase")]
    Lesson {
        lesson: LessonSummary,
        prop_count: usize,
        prop_labels: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Asset {
        asset: Asset,
    },
    #[serde(rename_all = "camelCase")]
    AssetGroup {
        group: AssetGroup,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetablePlacedItem {
    pub id: String,
    pub sort_order: i64,
    pub target: TimetableItemTarget,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableSlot {
    pub week_row_id: String,
    pub weekday: u8,
    pub base_label: Option<String>,
    pub label_override: Option<String>,
    pub effective_label: Option<String>,
    pub time_override: Option<String>,
    pub base_no_plan_needed: bool,
    pub no_plan_needed_override: Option<bool>,
    pub effective_no_plan_needed: bool,
    pub freeform_note: Option<String>,
    pub items: Vec<TimetablePlacedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeekRow {
    pub id: String,
    pub source_template_row_id: Option<String>,
    pub start_time: String,
    pub end_time: Option<String>,
    pub default_label: Option<String>,
    pub sort_order: i64,
    pub is_hidden: bool,
    pub slots: Vec<TimetableSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeek {
    pub week_start_date: String,
    pub note: Option<String>,
    pub is_materialized: bool,
    pub days: Vec<TimetableWeekDay>,
    pub rows: Vec<TimetableWeekRow>,
    pub unscheduled_items: Vec<TimetablePlacedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableSnapshot {
    pub template: ScheduleTemplate,
    pub week: TimetableWeek,
    pub template_differs: bool,
    pub previous_week_has_content: bool,
    pub bundle_estimate: BundleSizeEstimate,
    pub excluded_inactive_item_count: usize,
    pub prep_checklist: TimetableWeekPrepChecklist,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableOverviewSummary {
    pub current_week_start_date: String,
    pub planned_week_count: usize,
    pub has_schedule_template: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableDayOffSummary {
    pub weekday: u8,
    pub day_name: String,
    pub date: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeekSummary {
    pub week_start_date: String,
    pub note: Option<String>,
    pub scheduled_item_count: usize,
    pub unscheduled_item_count: usize,
    pub days_off: Vec<TimetableDayOffSummary>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ListTimetableWeeksInput {
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub item_kind: Option<TimetableItemKind>,
    pub item_id: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ListTimetableWeeksResult {
    pub weeks: Vec<TimetableWeekSummary>,
    pub total_count: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LessonPrepPlacementSource {
    Scheduled,
    Unscheduled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LessonPropsEntry {
    pub lesson_id: String,
    pub lesson_title: String,
    pub placement_source: LessonPrepPlacementSource,
    pub props: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeduplicatedPropEntry {
    pub label: String,
    pub lesson_titles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetablePrepBundleEstimate {
    pub asset_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeekPrepSummary {
    pub props_by_lesson: Vec<LessonPropsEntry>,
    pub deduplicated_props: Vec<DeduplicatedPropEntry>,
    pub missing_assets: Vec<MissingAssetWarning>,
    pub excluded_inactive_item_count: usize,
    pub bundle_estimate: TimetablePrepBundleEstimate,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SetTimetableWeekNoteInput {
    pub week_start_date: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SetTimetableDayOffInput {
    pub week_start_date: String,
    pub weekday: u8,
    pub is_day_off: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ToggleTimetableExtraDayInput {
    pub week_start_date: String,
    pub weekday: u8,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpsertTimetableWeekRowInput {
    pub week_start_date: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub row_id: Option<String>,
    pub start_time: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_time: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub default_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct HideTimetableWeekRowInput {
    pub week_start_date: String,
    pub row_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct RestoreTimetableWeekRowInput {
    pub week_start_date: String,
    pub row_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReorderTimetableWeekRowsInput {
    pub week_start_date: String,
    pub ordered_row_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AddTimetableSlotItemInput {
    pub week_start_date: String,
    pub week_row_id: String,
    pub weekday: u8,
    pub item_kind: TimetableItemKind,
    pub item_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub target_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AddTimetableUnscheduledItemInput {
    pub week_start_date: String,
    pub item_kind: TimetableItemKind,
    pub item_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub target_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TimetablePlacementDestination {
    #[serde(rename_all = "camelCase")]
    Slot {
        week_row_id: String,
        weekday: u8,
    },
    Unscheduled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MoveTimetableItemInput {
    pub placement_id: String,
    pub destination: TimetablePlacementDestination,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub target_index: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateTimetableSlotInput {
    pub week_start_date: String,
    pub week_row_id: String,
    pub weekday: u8,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub freeform_note: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub label_override: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub time_override: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub no_plan_needed_override: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_no_plan_needed_override: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimetableWriteWarningCode {
    NoPlanNeededSlot,
    DayOff,
    HiddenRow,
    DuplicateInSlot,
    DuplicateInUnscheduledTray,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableWriteWarning {
    pub code: TimetableWriteWarningCode,
    pub message: String,
    pub operation_index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_row_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekday: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_kind: Option<TimetableItemKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TimetableBatchOperation {
    Add {
        destination: TimetablePlacementDestination,
        item_kind: TimetableItemKind,
        item_id: String,
        target_index: Option<usize>,
    },
    Move {
        placement_id: String,
        destination: TimetablePlacementDestination,
        target_index: Option<usize>,
    },
    Remove {
        placement_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTimetableItemsBatchInput {
    pub week_start_date: String,
    pub operations: Vec<TimetableBatchOperation>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableSlotPatch {
    pub week_row_id: String,
    pub weekday: u8,
    pub freeform_note: Option<String>,
    pub label_override: Option<String>,
    pub time_override: Option<String>,
    pub no_plan_needed_override: Option<bool>,
    pub clear_no_plan_needed_override: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateTimetableSlotsBatchInput {
    pub week_start_date: String,
    pub updates: Vec<TimetableSlotPatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableBatchMutationResult {
    pub week: TimetableWeek,
    pub template_differs: bool,
    pub warnings: Vec<TimetableWriteWarning>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableLibraryInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub item_kind: Option<TimetableItemKind>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub theme_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub tag_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub search_query: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableLibraryResult {
    pub items: Vec<TimetableItemTarget>,
}

/// Fixed UUIDv5 namespace for deterministic template-derived `timetable_week_rows` IDs
/// (`ADR-0015`, `ADR-0009`), ensuring two offline devices materializing the same Timetable Week
/// from the same Schedule Template generate identical row IDs.
pub const TIMETABLE_WEEK_ROW_UUID_NAMESPACE: Uuid = Uuid::from_bytes([
    0x7c, 0x3b, 0x9f, 0x10, 0x4e, 0x2a, 0x4d, 0x81, 0x9b, 0x62, 0x51, 0x8a, 0xd4, 0x3e, 0x71, 0x05,
]);

/// Derives a deterministic UUIDv5 row ID for a template-derived `timetable_week_rows` entry from
/// `(week_start_date, source_template_row_id)`.
pub fn deterministic_timetable_week_row_id(
    week_start_date: &str,
    source_template_row_id: &str,
) -> String {
    let name = format!("{week_start_date}\0{source_template_row_id}");
    Uuid::new_v5(&TIMETABLE_WEEK_ROW_UUID_NAMESPACE, name.as_bytes()).to_string()
}

pub(super) fn normalize_optional_text(raw: Option<String>) -> Option<String> {
    raw.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

pub(super) fn validate_weekday(weekday: u8) -> Result<u8, VaultError> {
    if (1..=7).contains(&weekday) {
        Ok(weekday)
    } else {
        Err(VaultError::Validation(format!(
            "Weekday must be between 1 (Monday) and 7 (Sunday), got {weekday}."
        )))
    }
}

pub(crate) fn validate_time_hhmm(raw: &str, field_name: &str) -> Result<String, VaultError> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return Err(VaultError::Validation(format!(
            "{field_name} must use HH:MM 24-hour format, got '{trimmed}'."
        )));
    }
    let hour: u32 = trimmed[0..2].parse().map_err(|_| {
        VaultError::Validation(format!(
            "{field_name} must use HH:MM 24-hour format, got '{trimmed}'."
        ))
    })?;
    let minute: u32 = trimmed[3..5].parse().map_err(|_| {
        VaultError::Validation(format!(
            "{field_name} must use HH:MM 24-hour format, got '{trimmed}'."
        ))
    })?;
    if hour > 23 || minute > 59 {
        return Err(VaultError::Validation(format!(
            "{field_name} must be a valid 24-hour time (00:00–23:59), got '{trimmed}'."
        )));
    }
    Ok(format!("{hour:02}:{minute:02}"))
}

pub(super) fn validate_time_override(raw: &str, field_name: &str) -> Result<String, VaultError> {
    let trimmed = raw.trim();
    if let Some((start_raw, end_raw)) = trimmed
        .split_once('–')
        .or_else(|| trimmed.split_once('-'))
    {
        let start = validate_time_hhmm(start_raw, field_name)?;
        let end = validate_time_hhmm(end_raw, field_name)?;
        return Ok(format!("{start}–{end}"));
    }
    validate_time_hhmm(trimmed, field_name)
}

pub(crate) fn weekday_name(weekday: u8) -> &'static str {
    match weekday {
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        7 => "Sunday",
        _ => "Day",
    }
}

pub(crate) fn normalize_week_start_date(raw: &str) -> Result<NaiveDate, VaultError> {
    let trimmed = raw.trim();
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        VaultError::Validation(format!(
            "Timetable week date must use YYYY-MM-DD format, got '{trimmed}'."
        ))
    })?;
    let offset = i64::from(date.weekday().num_days_from_monday());
    Ok(date - Duration::days(offset))
}

pub(crate) fn resolve_week_start_date(raw: Option<&str>) -> Result<NaiveDate, VaultError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(value) => normalize_week_start_date(value),
        None => {
            let today = Local::now().date_naive();
            let offset = i64::from(today.weekday().num_days_from_monday());
            Ok(today - Duration::days(offset))
        }
    }
}

pub(crate) fn format_iso_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub(super) fn date_for_weekday(monday: NaiveDate, weekday: u8) -> String {
    format_iso_date(monday + Duration::days(i64::from(weekday.saturating_sub(1))))
}

#[derive(Serialize)]
struct FingerprintPayload<'a> {
    active_weekdays: &'a [u8],
    rows: &'a [ScheduleTemplateRow],
}

pub(super) fn compute_template_fingerprint(template: &ScheduleTemplate) -> String {
    let payload = FingerprintPayload {
        active_weekdays: &template.active_weekdays,
        rows: &template.rows,
    };
    let serialized = serde_json::to_vec(&payload).unwrap_or_default();
    let digest = Sha256::digest(&serialized);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::vault::Vault;

    fn sample_template_input() -> SaveScheduleTemplateInput {
        SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2, 3, 4, 5],
            rows: vec![
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "08:30".to_string(),
                    end_time: Some("09:00".to_string()),
                    default_label: Some("Circle Time".to_string()),
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: None,
                    start_time: "10:30".to_string(),
                    end_time: None,
                    default_label: Some("IB".to_string()),
                    slots: vec![
                        ScheduleTemplateSlotInput {
                            weekday: 2,
                            label_override: Some("P.E.".to_string()),
                            no_plan_needed: true,
                        },
                        ScheduleTemplateSlotInput {
                            weekday: 3,
                            label_override: Some("Music".to_string()),
                            no_plan_needed: false,
                        },
                    ],
                },
            ],
        }
    }

    #[test]
    fn default_schedule_template_is_mon_to_fri_empty_and_read_only() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("DefaultTemplateVault")).expect("create vault");

        let template = vault
            .get_schedule_template()
            .expect("get default schedule template");
        assert_eq!(template.active_weekdays, vec![1, 2, 3, 4, 5]);
        assert!(template.rows.is_empty());
        assert_eq!(template.updated_at, None);

        let config_rows: i64 = vault
            .conn()
            .query_row("SELECT COUNT(*) FROM schedule_template_config", [], |r| {
                r.get(0)
            })
            .expect("count config");
        assert_eq!(config_rows, 0, "reading default template must not write to SQLite");
    }

    #[test]
    fn save_schedule_template_persists_weekdays_rows_slots_and_preserves_row_ids_on_reorder() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("TemplateCrudVault")).expect("create vault");

        let saved = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        assert_eq!(saved.active_weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(saved.rows.len(), 2);
        assert!(saved.updated_at.is_some());

        let circle_id = saved.rows[0].id.clone();
        let ib_id = saved.rows[1].id.clone();
        assert_eq!(saved.rows[0].start_time, "08:30");
        assert_eq!(saved.rows[0].end_time.as_deref(), Some("09:00"));
        assert_eq!(saved.rows[0].default_label.as_deref(), Some("Circle Time"));
        assert_eq!(saved.rows[0].slots.len(), 5);

        // Verify per-weekday overrides on second row
        let tue_slot = saved.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 2)
            .expect("tuesday slot");
        assert_eq!(tue_slot.label_override.as_deref(), Some("P.E."));
        assert!(tue_slot.no_plan_needed);
        let wed_slot = saved.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 3)
            .expect("wednesday slot");
        assert_eq!(wed_slot.label_override.as_deref(), Some("Music"));
        assert!(!wed_slot.no_plan_needed);

        // Reorder rows, edit existing row, add Saturday, and append a brand new row
        let updated = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![6, 1, 2, 3, 4, 5, 1], // unsorted + dup -> normalized
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: Some(ib_id.clone()),
                        start_time: "09:45".to_string(),
                        end_time: Some("10:30".to_string()),
                        default_label: Some("Inquiry".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 6,
                            label_override: Some("Saturday Club".to_string()),
                            no_plan_needed: false,
                        }],
                    },
                    ScheduleTemplateRowInput {
                        id: Some(circle_id.clone()),
                        start_time: "08:45".to_string(),
                        end_time: None,
                        default_label: Some("Morning Circle".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "14:00".to_string(),
                        end_time: Some("14:45".to_string()),
                        default_label: Some("Story Time".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("update template");

        assert_eq!(updated.active_weekdays, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(updated.rows.len(), 3);
        assert_eq!(updated.rows[0].id, ib_id, "existing row id preserved on reorder");
        assert_eq!(updated.rows[0].sort_order, 0);
        assert_eq!(updated.rows[0].start_time, "09:45");
        assert_eq!(updated.rows[1].id, circle_id, "existing row id preserved on reorder");
        assert_eq!(updated.rows[1].sort_order, 1);
        assert_eq!(updated.rows[1].end_time, None);
        assert_ne!(updated.rows[2].id, ib_id);
        assert_ne!(updated.rows[2].id, circle_id);
        assert_eq!(updated.rows[2].sort_order, 2);

        let sat_slot = updated.rows[0]
            .slots
            .iter()
            .find(|s| s.weekday == 6)
            .expect("saturday slot");
        assert_eq!(sat_slot.label_override.as_deref(), Some("Saturday Club"));
    }

    #[test]
    fn save_schedule_template_rejects_invalid_weekdays_times_and_duplicate_row_ids() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("TemplateValidationVault")).expect("create vault");

        let empty_days = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![],
            rows: vec![],
        });
        assert!(matches!(empty_days, Err(VaultError::Validation(_))));

        let bad_day = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 8],
            rows: vec![],
        });
        assert!(matches!(bad_day, Err(VaultError::Validation(_))));

        let bad_time = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2],
            rows: vec![ScheduleTemplateRowInput {
                id: None,
                start_time: "25:00".to_string(),
                end_time: None,
                default_label: None,
                slots: vec![],
            }],
        });
        assert!(matches!(bad_time, Err(VaultError::Validation(_))));

        let dup_id = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2],
            rows: vec![
                ScheduleTemplateRowInput {
                    id: Some("same".to_string()),
                    start_time: "08:30".to_string(),
                    end_time: None,
                    default_label: None,
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: Some("same".to_string()),
                    start_time: "09:30".to_string(),
                    end_time: None,
                    default_label: None,
                    slots: vec![],
                },
            ],
        });
        assert!(matches!(dup_id, Err(VaultError::Validation(_))));
    }

    #[test]
    fn untouched_week_projects_live_template_without_writes_and_materialized_week_isolates_snapshot() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("LazySnapshotVault")).expect("create vault");

        let template_v1 = vault
            .save_schedule_template(sample_template_input())
            .expect("save v1 template");
        let row0_id = template_v1.rows[0].id.clone();
        let row1_id = template_v1.rows[1].id.clone();

        // Reading a Wednesday date normalizes to Monday 2026-03-09 without writing to SQLite
        let projected = vault
            .get_timetable_week("2026-03-11")
            .expect("project untouched week");
        assert_eq!(projected.week_start_date, "2026-03-09");
        assert!(!projected.is_materialized);
        assert_eq!(projected.note, None);
        assert_eq!(projected.days.len(), 5);
        assert_eq!(projected.days[0].date, "2026-03-09");
        assert_eq!(projected.days[4].date, "2026-03-13");
        assert_eq!(projected.rows.len(), 2);
        assert_eq!(
            projected.rows[1].slots[0].effective_label.as_deref(),
            Some("IB")
        );
        assert_eq!(
            projected.rows[1].slots[1].effective_label.as_deref(),
            Some("P.E.")
        );
        assert!(projected.rows[1].slots[1].effective_no_plan_needed);

        let persisted_weeks: i64 = vault
            .conn()
            .query_row("SELECT COUNT(*) FROM timetable_weeks", [], |r| r.get(0))
            .expect("count timetable_weeks");
        assert_eq!(
            persisted_weeks, 0,
            "reading an untouched week must not write rows to SQLite"
        );

        // Mutating week 2026-03-09 via set_timetable_week_note materializes its snapshot atomically
        let materialized = vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2026-03-11".to_string(),
                note: Some("  Spring Showcase Week  ".to_string()),
            })
            .expect("set week note");
        assert_eq!(materialized.week_start_date, "2026-03-09");
        assert!(materialized.is_materialized);
        assert_eq!(materialized.note.as_deref(), Some("Spring Showcase Week"));
        assert_eq!(materialized.rows.len(), 2);
        assert_eq!(
            materialized.rows[0].source_template_row_id.as_deref(),
            Some(row0_id.as_str())
        );
        assert_eq!(
            materialized.rows[1].source_template_row_id.as_deref(),
            Some(row1_id.as_str())
        );
        assert_ne!(
            materialized.rows[0].id, row0_id,
            "materialized week rows get distinct primary keys"
        );

        let snap_before_edit = vault
            .get_timetable_snapshot(Some("2026-03-09"))
            .expect("snapshot before template edit");
        assert!(!snap_before_edit.template_differs);
        assert!(!snap_before_edit.previous_week_has_content);

        // Edit the live Schedule Template for a new school year (different times, removed row, added Saturday)
        vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5, 6],
                rows: vec![ScheduleTemplateRowInput {
                    id: Some(row0_id.clone()),
                    start_time: "08:00".to_string(),
                    end_time: Some("08:45".to_string()),
                    default_label: Some("New Year Arrival".to_string()),
                    slots: vec![],
                }],
            })
            .expect("save v2 template");

        // Untouched future week (2026-03-16) immediately inherits the updated Schedule Template
        let future_snap = vault
            .get_timetable_snapshot(Some("2026-03-16"))
            .expect("future untouched week");
        assert!(!future_snap.week.is_materialized);
        assert!(!future_snap.template_differs);
        assert_eq!(future_snap.week.days.len(), 6);
        assert_eq!(future_snap.week.rows.len(), 1);
        assert_eq!(future_snap.week.rows[0].start_time, "08:00");
        assert_eq!(
            future_snap.week.rows[0].default_label.as_deref(),
            Some("New Year Arrival")
        );

        // Materialized week (2026-03-09) stays isolated with its saved layout & flags template_differs
        let past_snap = vault
            .get_timetable_snapshot(Some("2026-03-09"))
            .expect("materialized week after template edit");
        assert!(past_snap.week.is_materialized);
        assert!(past_snap.template_differs);
        assert_eq!(past_snap.week.days.len(), 5);
        assert_eq!(past_snap.week.rows.len(), 2);
        assert_eq!(past_snap.week.rows[0].start_time, "08:30");
        assert_eq!(
            past_snap.week.rows[0].default_label.as_deref(),
            Some("Circle Time")
        );
        assert_eq!(
            past_snap.week.rows[1].slots[1].effective_label.as_deref(),
            Some("P.E.")
        );
        assert!(past_snap.week.rows[1].slots[1].effective_no_plan_needed);
        assert_eq!(
            past_snap.week.note.as_deref(),
            Some("Spring Showcase Week")
        );

        // Clearing note updates the existing materialized week cleanly without duplicating rows
        let cleared = vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2026-03-09".to_string(),
                note: Some("   ".to_string()),
            })
            .expect("clear note");
        assert_eq!(cleared.note, None);
        assert_eq!(cleared.rows.len(), 2);
    }

    #[test]
    fn add_timetable_slot_item_lazily_materializes_preserves_mixed_order_allows_no_plan_needed_and_reuse() {
        use crate::vault::{
            CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("SlotPlacementVault")).expect("create vault");

        let template = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        let circle_template_row_id = template.rows[0].id.clone();
        let ib_template_row_id = template.rows[1].id.clone();

        let theme = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create theme");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rainstorm Song".to_string(),
                theme_ids: vec![theme.id.clone()],
            })
            .expect("create lesson");
        vault
            .add_prop(&lesson.summary.id, "Rainstick")
            .expect("add prop 1");
        vault
            .add_prop(&lesson.summary.id, "Blue scarf")
            .expect("add prop 2");

        let song_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Hello Chant".to_string(),
                notes_markdown: "Clap twice".to_string(),
                theme_ids: Some(vec![theme.id.clone()]),
                ..Default::default()
            })
            .expect("create standalone asset");

        let member_a = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Craft Step 1".to_string(),
                ..Default::default()
            })
            .expect("member a");
        let member_b = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Craft Step 2".to_string(),
                ..Default::default()
            })
            .expect("member b");
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Rain Craft Kit".to_string()),
                asset_ids: vec![member_a.id.clone(), member_b.id.clone()],
                theme_ids: vec![theme.id.clone()],
                tag_names: vec![],
            })
            .expect("create group");

        // Untouched week starts unmaterialized
        let untouched = vault.get_timetable_week("2026-03-09").expect("untouched");
        assert!(!untouched.is_materialized);

        // 1. Adding a Lesson to an untouched week lazily materializes it (accepting projected template row id)
        let week_after_lesson = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-11".to_string(), // Wednesday normalizes to Monday 2026-03-09
                week_row_id: circle_template_row_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("add lesson to untouched week");
        assert_eq!(week_after_lesson.week_start_date, "2026-03-09");
        assert!(week_after_lesson.is_materialized);
        let materialized_circle_row_id = week_after_lesson.rows[0].id.clone();
        let materialized_ib_row_id = week_after_lesson.rows[1].id.clone();

        // 2. Append standalone Asset and Asset Group into the SAME Slot -> preserved mixed order
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: materialized_circle_row_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: song_asset.id.clone(),
                target_index: None,
            })
            .expect("add asset");
        let week_after_mix = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: materialized_circle_row_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: group.id.clone(),
                target_index: None,
            })
            .expect("add group");

        let mon_circle = &week_after_mix.rows[0].slots[0];
        assert_eq!(mon_circle.items.len(), 3);
        match &mon_circle.items[0].target {
            TimetableItemTarget::Lesson {
                lesson: l,
                prop_count,
                prop_labels,
            } => {
                assert_eq!(l.id, lesson.summary.id);
                assert_eq!(l.title, "Rainstorm Song");
                assert_eq!(l.theme_ids, vec![theme.id.clone()]);
                assert_eq!(*prop_count, 2);
                assert_eq!(prop_labels.len(), 2);
            }
            other => panic!("expected Lesson first, got {other:?}"),
        }
        match &mon_circle.items[1].target {
            TimetableItemTarget::Asset { asset: a } => {
                assert_eq!(a.id, song_asset.id);
                assert_eq!(a.title, "Hello Chant");
                assert_eq!(a.theme_ids, vec![theme.id.clone()]);
            }
            other => panic!("expected Asset second, got {other:?}"),
        }
        match &mon_circle.items[2].target {
            TimetableItemTarget::AssetGroup { group: g } => {
                assert_eq!(g.id, group.id);
                assert_eq!(g.title, "Rain Craft Kit");
                assert_eq!(g.assets.len(), 2);
                assert_eq!(g.theme_ids, vec![theme.id.clone()]);
            }
            other => panic!("expected AssetGroup third, got {other:?}"),
        }

        // 3. Placing into a "no plan needed" Slot (Tuesday P.E.) succeeds with zero blocking,
        //    and reusing the same Lesson / Asset / Asset Group across Slots & weeks does not duplicate Vault records
        let week_after_pe = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: materialized_ib_row_id,
                weekday: 2, // Tuesday P.E. (no_plan_needed = true)
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("add lesson to no_plan_needed slot");
        let tue_pe = &week_after_pe.rows[1].slots[1];
        assert!(tue_pe.effective_no_plan_needed);
        assert_eq!(tue_pe.items.len(), 1);

        let next_week = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-16".to_string(),
                week_row_id: ib_template_row_id,
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: song_asset.id.clone(),
                target_index: None,
            })
            .expect("reuse asset in next week");
        assert!(next_week.is_materialized);
        assert_eq!(next_week.rows[1].slots[0].items.len(), 1);

        // Vault record counts remain unchanged (1 Lesson, 1 standalone Asset + 1 Asset Group = 2 library items)
        let info = vault.info().expect("vault info");
        assert_eq!(info.lesson_count, 1);
        assert_eq!(info.asset_count, 2);
    }

    #[test]
    fn update_timetable_slot_freeform_note_lazily_materializes_and_remove_item_preserves_vault_records() {
        use crate::vault::{CreateLessonInput, CreateTextAssetInput};

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("SlotNotesAndRemoveVault")).expect("create vault");

        let template = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        let ib_template_row_id = template.rows[1].id.clone();

        // Untouched week -> adding freeform note on "no plan needed" Tuesday P.E. Slot lazily materializes
        let week_with_note = vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: ib_template_row_id,
                weekday: 2,
                freeform_note: Some("  Leo's Birthday  ".to_string()),
                ..Default::default()
            })
            .expect("set freeform note on untouched week");

        assert!(week_with_note.is_materialized);
        let tue_slot = &week_with_note.rows[1].slots[1];
        assert_eq!(tue_slot.effective_label.as_deref(), Some("P.E."));
        assert!(tue_slot.effective_no_plan_needed);
        assert_eq!(tue_slot.freeform_note.as_deref(), Some("Leo's Birthday"));

        // Omitting freeform_note preserves existing note
        let row1_id = week_with_note.rows[1].id.clone();
        let preserved = vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 2,
                ..Default::default()
            })
            .expect("noop update preserves note");
        assert_eq!(
            preserved.rows[1].slots[1].freeform_note.as_deref(),
            Some("Leo's Birthday")
        );

        // Clearing with whitespace removes freeform_note
        let cleared = vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 2,
                freeform_note: Some("   ".to_string()),
                ..Default::default()
            })
            .expect("clear freeform note");
        assert_eq!(cleared.rows[1].slots[1].freeform_note, None);

        // Place a Lesson and Asset, remove only the Lesson placement -> Lesson stays in Vault
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Welcome".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Birthday Chant".to_string(),
                ..Default::default()
            })
            .expect("create asset");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("add lesson");
        let week_two = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id,
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .expect("add asset");

        let lesson_placement_id = week_two.rows[1].slots[1].items[0].id.clone();
        vault
            .remove_timetable_item(&lesson_placement_id)
            .expect("remove lesson placement");

        let after_remove = vault
            .get_timetable_week("2026-03-09")
            .expect("reload week");
        assert_eq!(after_remove.rows[1].slots[1].items.len(), 1);
        assert!(matches!(
            &after_remove.rows[1].slots[1].items[0].target,
            TimetableItemTarget::Asset { asset: a } if a.id == asset.id
        ));

        // Underlying Lesson still exists in Vault
        let still_exists = vault
            .get_lesson(&lesson.summary.id)
            .expect("lesson remains in vault");
        assert_eq!(still_exists.summary.title, "Morning Welcome");

        // Removing nonexistent placement fails with NotFound
        let err = vault
            .remove_timetable_item("nonexistent-placement")
            .expect_err("missing placement should fail");
        assert!(matches!(err, VaultError::NotFound(_)));
    }

    #[test]
    fn deleting_or_ungrouping_vault_entities_cascades_slot_cleanup_and_grouping_standalone_asset_keeps_placement_valid() {
        use crate::vault::{CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput};

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("SlotCascadeVault")).expect("create vault");

        let template = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        let row0_id = template.rows[0].id.clone();

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Doomed Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        let doomed_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Doomed Song".to_string(),
                ..Default::default()
            })
            .expect("create doomed asset");
        let movable_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Standalone Story".to_string(),
                ..Default::default()
            })
            .expect("create movable asset");
        let group_to_delete = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Deleted Group".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group to delete");
        let group_to_ungroup = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Ungrouped Kit".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group to ungroup");
        let target_group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Destination Group".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create destination group");

        // Place across two different weeks
        for week in ["2026-03-09", "2026-03-16"] {
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: week.to_string(),
                    week_row_id: row0_id.clone(),
                    weekday: 1,
                    item_kind: TimetableItemKind::Lesson,
                    item_id: lesson.summary.id.clone(),
                    target_index: None,
                })
                .expect("place lesson");
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: week.to_string(),
                    week_row_id: row0_id.clone(),
                    weekday: 1,
                    item_kind: TimetableItemKind::Asset,
                    item_id: doomed_asset.id.clone(),
                    target_index: None,
                })
                .expect("place doomed asset");
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: week.to_string(),
                    week_row_id: row0_id.clone(),
                    weekday: 1,
                    item_kind: TimetableItemKind::AssetGroup,
                    item_id: group_to_delete.id.clone(),
                    target_index: None,
                })
                .expect("place deleted group");
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: week.to_string(),
                    week_row_id: row0_id.clone(),
                    weekday: 1,
                    item_kind: TimetableItemKind::AssetGroup,
                    item_id: group_to_ungroup.id.clone(),
                    target_index: None,
                })
                .expect("place ungrouped group");
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: week.to_string(),
                    week_row_id: row0_id.clone(),
                    weekday: 1,
                    item_kind: TimetableItemKind::Asset,
                    item_id: movable_asset.id.clone(),
                    target_index: None,
                })
                .expect("place movable asset");
        }

        // Delete Lesson, delete Asset, delete Asset Group, ungroup Asset Group
        vault
            .delete_lesson(&lesson.summary.id)
            .expect("delete lesson");
        vault
            .delete_asset(&doomed_asset.id)
            .expect("delete asset");
        vault
            .delete_asset_group(&group_to_delete.id, false)
            .expect("delete asset group");
        vault
            .ungroup_asset_group(&group_to_ungroup.id)
            .expect("ungroup asset group");

        // Move standalone Asset into Destination Group
        vault
            .add_assets_to_group(&target_group.id, &[movable_asset.id.clone()])
            .expect("move standalone asset into group");

        // Both weeks should contain ONLY the movable_asset placement, cleanly hydrated with its new group_id
        for week_iso in ["2026-03-09", "2026-03-16"] {
            let week = vault.get_timetable_week(week_iso).expect("load week");
            let items = &week.rows[0].slots[0].items;
            assert_eq!(items.len(), 1, "expected only movable asset in {week_iso}");
            match &items[0].target {
                TimetableItemTarget::Asset { asset } => {
                    assert_eq!(asset.id, movable_asset.id);
                    assert_eq!(asset.group_id.as_deref(), Some(target_group.id.as_str()));
                }
                other => panic!("expected Asset, got {other:?}"),
            }
        }

        // Verify zero ghost rows remain in SQLite
        let raw_count: i64 = vault
            .conn()
            .query_row("SELECT COUNT(*) FROM timetable_slot_items", [], |r| r.get(0))
            .expect("count raw slot items");
        assert_eq!(raw_count, 2);
    }

    #[test]
    fn get_timetable_library_items_searches_and_filters_lessons_standalone_assets_and_groups() {
        use crate::vault::{
            CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput, CreateThemeInput,
        };

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("TimetablePickerVault")).expect("create vault");

        let weather = vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                icon: "sun".to_string(),
                color: "sky".to_string(),
            })
            .expect("create weather theme");
        let music = vault
            .create_theme(CreateThemeInput {
                name: "Music".to_string(),
                icon: "music".to_string(),
                color: "violet".to_string(),
            })
            .expect("create music theme");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Day Circle".to_string(),
                theme_ids: vec![weather.id.clone()],
            })
            .expect("create lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Songs")
            .expect("attach tag to lesson");
        vault
            .add_prop(&lesson.summary.id, "Umbrella")
            .expect("add prop");

        let standalone_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Sunny Greeting Chant".to_string(),
                theme_ids: Some(vec![music.id.clone()]),
                tag_names: vec!["Songs".to_string()],
                ..Default::default()
            })
            .expect("create standalone asset");

        let grouped_member = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Cloud Template Page 1".to_string(),
                ..Default::default()
            })
            .expect("create grouped member");

        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Rain Craft Bundle".to_string()),
                asset_ids: vec![grouped_member.id.clone()],
                theme_ids: vec![weather.id.clone()],
                tag_names: vec!["Crafts".to_string()],
            })
            .expect("create group");

        let songs_tag_id = standalone_asset.tags[0].id.clone();

        // Unfiltered returns Lesson (with prop_count=1), standalone Asset, and Asset Group — NOT grouped member
        let all = vault
            .get_timetable_library_items(TimetableLibraryInput::default())
            .expect("all items");
        assert_eq!(all.items.len(), 3);
        assert!(all.items.iter().any(|item| matches!(
            item,
            TimetableItemTarget::Lesson { lesson: l, prop_count: 1, .. } if l.id == lesson.summary.id
        )));
        assert!(all.items.iter().any(|item| matches!(
            item,
            TimetableItemTarget::Asset { asset: a } if a.id == standalone_asset.id
        )));
        assert!(all.items.iter().any(|item| matches!(
            item,
            TimetableItemTarget::AssetGroup { group: g } if g.id == group.id && g.assets.len() == 1
        )));

        // Filter by item_kind
        let only_assets = vault
            .get_timetable_library_items(TimetableLibraryInput {
                item_kind: Some(TimetableItemKind::Asset),
                ..Default::default()
            })
            .expect("only assets");
        assert_eq!(only_assets.items.len(), 1);

        // Filter by theme_id
        let weather_items = vault
            .get_timetable_library_items(TimetableLibraryInput {
                theme_id: Some(weather.id.clone()),
                ..Default::default()
            })
            .expect("weather items");
        assert_eq!(weather_items.items.len(), 2); // Rainy Day Circle + Rain Craft Bundle

        // Filter by tag_id
        let songs_items = vault
            .get_timetable_library_items(TimetableLibraryInput {
                tag_id: Some(songs_tag_id.clone()),
                ..Default::default()
            })
            .expect("songs items");
        assert_eq!(songs_items.items.len(), 2); // Rainy Day Circle + Sunny Greeting Chant

        // Search text across Lessons, standalone Assets, and Asset Groups
        let rain_search = vault
            .get_timetable_library_items(TimetableLibraryInput {
                search_query: Some("Rain".to_string()),
                ..Default::default()
            })
            .expect("search rain");
        assert_eq!(rain_search.items.len(), 2);

        // Combined filter: item_kind + theme_id + tag_id + search_query
        let combined = vault
            .get_timetable_library_items(TimetableLibraryInput {
                item_kind: Some(TimetableItemKind::Lesson),
                theme_id: Some(weather.id.clone()),
                tag_id: Some(songs_tag_id.clone()),
                search_query: Some("Rain".to_string()),
            })
            .expect("combined filter");
        assert_eq!(combined.items.len(), 1);
        assert!(matches!(
            &combined.items[0],
            TimetableItemTarget::Lesson { lesson: l, .. } if l.id == lesson.summary.id
        ));

        // Combined filter with non-matching kind returns empty
        let combined_empty = vault
            .get_timetable_library_items(TimetableLibraryInput {
                item_kind: Some(TimetableItemKind::Asset),
                theme_id: Some(weather.id),
                tag_id: Some(songs_tag_id),
                search_query: Some("Rain".to_string()),
            })
            .expect("combined empty");
        assert!(combined_empty.items.is_empty());
    }

    #[test]
    fn unscheduled_tray_lazily_materializes_week_preserves_order_removes_and_cascades_deletes() {
        use crate::vault::{CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput};

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("UnscheduledTrayVault")).expect("create vault");

        vault
            .save_schedule_template(sample_template_input())
            .expect("save template");

        // Untouched week returns empty unscheduled_items and does not materialize
        let untouched = vault
            .get_timetable_week("2026-03-11")
            .expect("read untouched week");
        assert!(!untouched.is_materialized);
        assert!(untouched.unscheduled_items.is_empty());

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Backup Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .add_prop(&lesson.summary.id, "Shaker")
            .expect("add prop");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Rainy Chant".to_string(),
                ..Default::default()
            })
            .expect("create asset");
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft Backup Kit".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("create group");

        // Adding to Unscheduled Tray on untouched week lazily materializes it
        let week_one = vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-11".to_string(), // Wed normalizes to Mon 2026-03-09
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("add lesson to tray");
        assert!(week_one.is_materialized);
        assert_eq!(week_one.week_start_date, "2026-03-09");
        assert_eq!(week_one.unscheduled_items.len(), 1);
        assert!(matches!(
            &week_one.unscheduled_items[0].target,
            TimetableItemTarget::Lesson { lesson: l, prop_count: 1, .. } if l.id == lesson.summary.id
        ));

        // Append Asset, then insert AssetGroup at index 1
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .expect("append asset to tray");
        let week_three = vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::AssetGroup,
                item_id: group.id.clone(),
                target_index: Some(1),
            })
            .expect("insert group at index 1");

        assert_eq!(week_three.unscheduled_items.len(), 3);
        assert!(matches!(
            &week_three.unscheduled_items[0].target,
            TimetableItemTarget::Lesson { lesson: l, .. } if l.id == lesson.summary.id
        ));
        assert!(matches!(
            &week_three.unscheduled_items[1].target,
            TimetableItemTarget::AssetGroup { group: g } if g.id == group.id
        ));
        assert!(matches!(
            &week_three.unscheduled_items[2].target,
            TimetableItemTarget::Asset { asset: a } if a.id == asset.id
        ));

        // Removing a tray placement removes only the placement (Vault entity survives)
        let group_placement_id = week_three.unscheduled_items[1].id.clone();
        vault
            .remove_timetable_item(&group_placement_id)
            .expect("remove group from tray");
        let after_remove = vault
            .get_timetable_week("2026-03-09")
            .expect("reload after remove");
        assert_eq!(after_remove.unscheduled_items.len(), 2);
        assert!(vault.get_asset_group(&group.id).is_ok());

        // Re-add group and verify ON DELETE CASCADE when entities are deleted/ungrouped
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::AssetGroup,
                item_id: group.id.clone(),
                target_index: None,
            })
            .expect("re-add group to tray");
        vault
            .delete_lesson(&lesson.summary.id)
            .expect("delete lesson");
        vault.delete_asset(&asset.id).expect("delete asset");
        vault
            .ungroup_asset_group(&group.id)
            .expect("ungroup group");

        let after_cascade = vault
            .get_timetable_week("2026-03-09")
            .expect("reload after cascade");
        assert!(after_cascade.unscheduled_items.is_empty());
        let raw_tray_rows: i64 = vault
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM timetable_unscheduled_items",
                [],
                |r| r.get(0),
            )
            .expect("count tray rows");
        assert_eq!(raw_tray_rows, 0);
    }

    #[test]
    fn move_timetable_item_handles_reorders_cross_slot_slot_to_tray_tray_to_slot_and_preserves_ids() {
        use crate::vault::{CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput};

        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("TimetableMoveVault")).expect("create vault");

        let template = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        let row0_tpl = template.rows[0].id.clone();
        let row1_tpl = template.rows[1].id.clone();

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Circle Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson");
        let song = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Hello Song".to_string(),
                ..Default::default()
            })
            .expect("song");
        let craft = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft Kit".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("group");

        // Place Lesson then Song in Monday row0, then insert Craft at index 1 -> [Lesson, Craft, Song]
        let w1 = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_tpl,
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("add lesson");
        let row0_id = w1.rows[0].id.clone();
        let row1_id = w1.rows[1].id.clone();

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: song.id.clone(),
                target_index: None,
            })
            .expect("add song");
        let w3 = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: craft.id.clone(),
                target_index: Some(1),
            })
            .expect("insert craft at index 1");

        let mon0_ids: Vec<String> = w3.rows[0].slots[0]
            .items
            .iter()
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(mon0_ids.len(), 3);
        let (lesson_pid, craft_pid, song_pid) =
            (mon0_ids[0].clone(), mon0_ids[1].clone(), mon0_ids[2].clone());

        // 1. Reorder within same Slot: move Lesson (idx 0) to idx 2 -> [Craft, Song, Lesson]
        let after_slot_reorder = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: lesson_pid.clone(),
                destination: TimetablePlacementDestination::Slot {
                    week_row_id: row0_id.clone(),
                    weekday: 1,
                },
                target_index: Some(2),
            })
            .expect("reorder within slot");
        let reordered_ids: Vec<&str> = after_slot_reorder.rows[0].slots[0]
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect();
        assert_eq!(
            reordered_ids,
            vec![craft_pid.as_str(), song_pid.as_str(), lesson_pid.as_str()]
        );
        assert_eq!(
            after_slot_reorder.rows[0].slots[0]
                .items
                .iter()
                .map(|i| i.sort_order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2]
        );

        // 2. Move Song from Mon row0 -> Wed row1 (different day & different row)
        let after_cross_slot = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: song_pid.clone(),
                destination: TimetablePlacementDestination::Slot {
                    week_row_id: row1_id.clone(),
                    weekday: 3,
                },
                target_index: None,
            })
            .expect("move between slots");
        assert_eq!(
            after_cross_slot.rows[0].slots[0]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![craft_pid.as_str(), lesson_pid.as_str()]
        );
        assert_eq!(
            after_cross_slot.rows[1].slots[2]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![song_pid.as_str()]
        );

        // 3. Move Craft & Lesson from Mon row0 -> Unscheduled Tray (preserving placement IDs)
        vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: craft_pid.clone(),
                destination: TimetablePlacementDestination::Unscheduled,
                target_index: None,
            })
            .expect("move craft to tray");
        let after_to_tray = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: lesson_pid.clone(),
                destination: TimetablePlacementDestination::Unscheduled,
                target_index: Some(0), // insert before Craft -> [Lesson, Craft]
            })
            .expect("move lesson to tray index 0");
        assert!(after_to_tray.rows[0].slots[0].items.is_empty());
        assert_eq!(
            after_to_tray
                .unscheduled_items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson_pid.as_str(), craft_pid.as_str()]
        );

        // 4. Reorder within Unscheduled Tray: move Craft (idx 1) to idx 0 -> [Craft, Lesson]
        let after_tray_reorder = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: craft_pid.clone(),
                destination: TimetablePlacementDestination::Unscheduled,
                target_index: Some(0),
            })
            .expect("reorder within tray");
        assert_eq!(
            after_tray_reorder
                .unscheduled_items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![craft_pid.as_str(), lesson_pid.as_str()]
        );

        // 5. Move Craft from Unscheduled Tray -> Wed row1 at index 0 (before Song) -> [Craft, Song]
        let after_tray_to_slot = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: craft_pid.clone(),
                destination: TimetablePlacementDestination::Slot {
                    week_row_id: row1_tpl, // also accepts source_template_row_id
                    weekday: 3,
                },
                target_index: Some(0),
            })
            .expect("move from tray to slot");
        assert_eq!(
            after_tray_to_slot
                .unscheduled_items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson_pid.as_str()]
        );
        assert_eq!(
            after_tray_to_slot.rows[1].slots[2]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![craft_pid.as_str(), song_pid.as_str()]
        );

        // 6. Invalid destination fails atomically without removing source placement
        let err = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: lesson_pid.clone(),
                destination: TimetablePlacementDestination::Slot {
                    week_row_id: "nonexistent-row".to_string(),
                    weekday: 1,
                },
                target_index: None,
            })
            .expect_err("invalid destination row should fail");
        assert!(matches!(err, VaultError::NotFound(_)));
        let still_intact = vault
            .get_timetable_week("2026-03-09")
            .expect("reload intact week");
        assert_eq!(
            still_intact
                .unscheduled_items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![lesson_pid.as_str()]
        );

        // Nonexistent placement fails with NotFound
        let missing_err = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: "missing-placement".to_string(),
                destination: TimetablePlacementDestination::Unscheduled,
                target_index: None,
            })
            .expect_err("missing placement should fail");
        assert!(matches!(missing_err, VaultError::NotFound(_)));
    }

    #[test]
    fn set_timetable_day_off_lazily_materializes_preserves_items_and_notes_and_isolates_template_and_other_weeks() {
        use crate::vault::{CreateLessonInput, CreateTextAssetInput};

        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("DayOffVault")).expect("create vault");

        let template_before = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");

        // 1. Marking Day Off on an untouched week lazily materializes it with trimmed reason
        let mon_off = vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-11".to_string(), // Wed normalizes to Mon 2026-03-09
                weekday: 1,
                is_day_off: true,
                reason: Some("  National Day  ".to_string()),
            })
            .expect("mark monday day off");
        assert!(mon_off.is_materialized);
        assert_eq!(mon_off.week_start_date, "2026-03-09");
        assert!(mon_off.days[0].is_day_off);
        assert_eq!(mon_off.days[0].day_off_reason.as_deref(), Some("National Day"));
        assert!(!mon_off.days[1].is_day_off);

        // Template and adjacent week remain untouched
        assert_eq!(vault.get_schedule_template().expect("tpl"), template_before);
        let next_week = vault
            .get_timetable_week("2026-03-16")
            .expect("next week");
        assert!(!next_week.is_materialized);
        assert!(!next_week.days[0].is_day_off);

        // 2. Pre-placed items and freeform notes on Tuesday survive Day Off and remain movable
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Craft".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson");
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Hello Chant".to_string(),
                ..Default::default()
            })
            .expect("asset");

        let row0_id = mon_off.rows[0].id.clone();
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("add lesson to tuesday");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .expect("add asset to tuesday");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_id.clone(),
                weekday: 2,
                freeform_note: Some("Assembly note".to_string()),
                ..Default::default()
            })
            .expect("set note on tuesday");

        let tue_off = vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("Teacher Prep".to_string()),
            })
            .expect("mark tuesday day off");
        assert!(tue_off.days[1].is_day_off);
        assert_eq!(tue_off.days[1].day_off_reason.as_deref(), Some("Teacher Prep"));
        assert_eq!(tue_off.rows[0].slots[1].items.len(), 2);
        assert_eq!(
            tue_off.rows[0].slots[1].freeform_note.as_deref(),
            Some("Assembly note")
        );

        // Items on Day Off can still be dragged to an active day or Unscheduled Tray
        let lesson_pid = tue_off.rows[0].slots[1].items[0].id.clone();
        let asset_pid = tue_off.rows[0].slots[1].items[1].id.clone();
        vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: lesson_pid,
                destination: TimetablePlacementDestination::Slot {
                    week_row_id: row0_id.clone(),
                    weekday: 3,
                },
                target_index: None,
            })
            .expect("move lesson off day off to wednesday");
        let after_moves = vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: asset_pid,
                destination: TimetablePlacementDestination::Unscheduled,
                target_index: None,
            })
            .expect("move asset off day off to tray");
        assert!(after_moves.rows[0].slots[1].items.is_empty());
        assert_eq!(after_moves.rows[0].slots[2].items.len(), 1);
        assert_eq!(after_moves.unscheduled_items.len(), 1);

        // 3. Updating reason and toggling Day Off back off clears reason
        let updated_reason = vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("   ".to_string()),
            })
            .expect("clear reason while still day off");
        assert!(updated_reason.days[1].is_day_off);
        assert_eq!(updated_reason.days[1].day_off_reason, None);

        let cleared = vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 1,
                is_day_off: false,
                reason: Some("Ignored when false".to_string()),
            })
            .expect("clear monday day off");
        assert!(!cleared.days[0].is_day_off);
        assert_eq!(cleared.days[0].day_off_reason, None);

        // 4. Inactive weekday (Saturday) rejected with NotFound
        let inactive_err = vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 6,
                is_day_off: true,
                reason: None,
            })
            .expect_err("inactive weekday should fail");
        assert!(matches!(inactive_err, VaultError::NotFound(_)));
    }

    #[test]
    fn toggle_timetable_extra_day_activates_weekend_and_safely_moves_items_to_unscheduled_tray_when_disabled() {
        use crate::vault::{CreateAssetGroupInput, CreateLessonInput, CreateTextAssetInput};

        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("ExtraDayVault")).expect("create vault");

        let template_before = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");

        // 1. Activate Saturday on an untouched week -> lazily materializes with Saturday as extra day
        let with_sat = vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: "2026-03-10".to_string(), // Tue normalizes to Mon 2026-03-09
                weekday: 6,
                enabled: true,
            })
            .expect("enable saturday extra day");
        assert!(with_sat.is_materialized);
        assert_eq!(with_sat.week_start_date, "2026-03-09");
        assert_eq!(
            with_sat.days.iter().map(|d| d.weekday).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5, 6]
        );
        let sat = with_sat.days.last().expect("saturday");
        assert_eq!(sat.weekday, 6);
        assert_eq!(sat.date, "2026-03-14");
        assert!(sat.is_extra_day);
        assert!(!sat.is_day_off);

        // Template and next week remain Mon–Fri
        assert_eq!(vault.get_schedule_template().expect("tpl"), template_before);
        let next_week = vault.get_timetable_week("2026-03-16").expect("next week");
        assert!(!next_week.is_materialized);
        assert_eq!(
            next_week.days.iter().map(|d| d.weekday).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );

        // 2. Seed existing tray item + two items + freeform note on Saturday
        let tray_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Existing Backup".to_string(),
                ..Default::default()
            })
            .expect("tray asset");
        let sat_lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Make-Up Circle".to_string(),
                theme_ids: vec![],
            })
            .expect("sat lesson");
        let sat_group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Saturday Craft Kit".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("sat group");

        let row0_id = with_sat.rows[0].id.clone();
        let row1_id = with_sat.rows[1].id.clone();

        let after_tray = vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: tray_asset.id.clone(),
                target_index: None,
            })
            .expect("seed tray");
        let tray_pid = after_tray.unscheduled_items[0].id.clone();

        let after_sat_lesson = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_id.clone(),
                weekday: 6,
                item_kind: TimetableItemKind::Lesson,
                item_id: sat_lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("place sat lesson");
        let sat_lesson_pid = after_sat_lesson.rows[0].slots[5].items[0].id.clone();

        let after_sat_group = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 6,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: sat_group.id.clone(),
                target_index: None,
            })
            .expect("place sat group");
        let sat_group_pid = after_sat_group.rows[1].slots[5].items[0].id.clone();

        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_id.clone(),
                weekday: 6,
                freeform_note: Some("Make-up day note".to_string()),
                ..Default::default()
            })
            .expect("sat note");

        // 3. Disable Saturday -> Saturday removed and its items move safely into Unscheduled Tray
        let without_sat = vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 6,
                enabled: false,
            })
            .expect("disable saturday extra day");
        assert_eq!(
            without_sat.days.iter().map(|d| d.weekday).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        assert_eq!(
            without_sat
                .unscheduled_items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            vec![tray_pid.as_str(), sat_lesson_pid.as_str(), sat_group_pid.as_str()]
        );
        assert_eq!(
            without_sat
                .unscheduled_items
                .iter()
                .map(|i| i.sort_order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2]
        );

        // Re-enabling Saturday starts clean without stale notes
        let re_enabled = vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 6,
                enabled: true,
            })
            .expect("re-enable saturday");
        assert_eq!(re_enabled.rows[0].slots[5].freeform_note, None);
        assert!(re_enabled.rows[0].slots[5].items.is_empty());

        // 4. Attempting to disable a non-extra template weekday (Monday) fails with Validation
        let err = vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 1,
                enabled: false,
            })
            .expect_err("cannot disable non-extra template weekday");
        assert!(matches!(err, VaultError::Validation(_)));
    }

    #[test]
    fn update_timetable_slot_overrides_label_time_no_plan_needed_and_resets_cleanly_for_week_only() {
        use crate::vault::CreateLessonInput;

        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("SlotOverrideVault")).expect("create vault");

        let template_before = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        let ib_tpl_row_id = template_before.rows[1].id.clone();

        // 1. Override Tuesday P.E. (base_label="P.E.", base_no_plan_needed=true) on an untouched week
        let overridden = vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: ib_tpl_row_id.clone(),
                weekday: 2,
                freeform_note: Some("Rainy indoor switch".to_string()),
                label_override: Some("  Indoor Craft  ".to_string()),
                time_override: Some("11:00".to_string()),
                no_plan_needed_override: Some(false),
                clear_no_plan_needed_override: false,
            })
            .expect("override tuesday slot");
        assert!(overridden.is_materialized);
        let tue = &overridden.rows[1].slots[1];
        assert_eq!(tue.base_label.as_deref(), Some("P.E."));
        assert_eq!(tue.label_override.as_deref(), Some("Indoor Craft"));
        assert_eq!(tue.effective_label.as_deref(), Some("Indoor Craft"));
        assert_eq!(tue.time_override.as_deref(), Some("11:00"));
        assert!(tue.base_no_plan_needed);
        assert_eq!(tue.no_plan_needed_override, Some(false));
        assert!(!tue.effective_no_plan_needed);
        assert_eq!(tue.freeform_note.as_deref(), Some("Rainy indoor switch"));

        // 2. Time override supports HH:MM-HH:MM range normalized to en-dash and rejects invalid times
        let row1_id = overridden.rows[1].id.clone();
        let range_overridden = vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 3,
                time_override: Some("11:00-11:45".to_string()),
                no_plan_needed_override: Some(true),
                ..Default::default()
            })
            .expect("override wednesday with range and no-plan-needed");
        let wed = &range_overridden.rows[1].slots[2];
        assert_eq!(wed.time_override.as_deref(), Some("11:00–11:45"));
        assert_eq!(wed.effective_label.as_deref(), Some("Music"));
        assert!(wed.effective_no_plan_needed);

        let bad_time = vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 3,
                time_override: Some("25:99".to_string()),
                ..Default::default()
            })
            .expect_err("invalid time override should fail");
        assert!(matches!(bad_time, VaultError::Validation(_)));

        // 3. Soft constraint: placing a Lesson into an overridden "no plan needed" Slot still succeeds
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Assembly Song".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson");
        let with_lesson = vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id,
                target_index: None,
            })
            .expect("place lesson into no-plan-needed slot");
        assert_eq!(with_lesson.rows[1].slots[2].items.len(), 1);

        // 4. Clearing overrides reverts Tuesday back to row/slot default while preserving freeform_note
        let reset = vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id,
                weekday: 2,
                freeform_note: None,
                label_override: Some("".to_string()),
                time_override: Some("".to_string()),
                no_plan_needed_override: None,
                clear_no_plan_needed_override: true,
            })
            .expect("reset tuesday overrides");
        let tue_reset = &reset.rows[1].slots[1];
        assert_eq!(tue_reset.label_override, None);
        assert_eq!(tue_reset.effective_label.as_deref(), Some("P.E."));
        assert_eq!(tue_reset.time_override, None);
        assert_eq!(tue_reset.no_plan_needed_override, None);
        assert!(tue_reset.effective_no_plan_needed);
        assert_eq!(
            tue_reset.freeform_note.as_deref(),
            Some("Rainy indoor switch")
        );

        // 5. Template and other weeks remain untouched
        assert_eq!(vault.get_schedule_template().expect("tpl"), template_before);
        let next_week = vault.get_timetable_week("2026-03-16").expect("next week");
        assert!(!next_week.is_materialized);
        assert_eq!(next_week.rows[1].slots[2].time_override, None);
        assert!(!next_week.rows[1].slots[2].effective_no_plan_needed);
    }

    #[test]
    fn week_row_overrides_support_add_edit_reorder_and_non_destructive_hide_restore() {
        use crate::vault::CreateLessonInput;

        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("WeekRowVault")).expect("create vault");

        let template_before = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");

        // 1. Add a week-only row on an untouched week -> lazily materializes
        let with_showcase = vault
            .upsert_timetable_week_row(UpsertTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: None,
                start_time: "15:00".to_string(),
                end_time: Some("16:00".to_string()),
                default_label: Some("  Parent Showcase  ".to_string()),
            })
            .expect("add week-only row");
        assert!(with_showcase.is_materialized);
        assert_eq!(with_showcase.rows.len(), 3);
        let circle_id = with_showcase.rows[0].id.clone();
        let ib_id = with_showcase.rows[1].id.clone();
        let showcase_id = with_showcase.rows[2].id.clone();
        assert_eq!(with_showcase.rows[2].source_template_row_id, None);
        assert_eq!(with_showcase.rows[2].start_time, "15:00");
        assert_eq!(with_showcase.rows[2].end_time.as_deref(), Some("16:00"));
        assert_eq!(
            with_showcase.rows[2].default_label.as_deref(),
            Some("Parent Showcase")
        );
        assert_eq!(
            with_showcase.rows[2].slots[0].effective_label.as_deref(),
            Some("Parent Showcase")
        );

        // 2. Place a Lesson and freeform note in Circle Time row, then edit the row's time & default label
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Welcome Song".to_string(),
                theme_ids: vec![],
            })
            .expect("lesson");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: circle_id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("place lesson in circle row");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: circle_id.clone(),
                weekday: 1,
                freeform_note: Some("Bring parent sign-in sheet".to_string()),
                ..Default::default()
            })
            .expect("set note in circle row");

        let edited = vault
            .upsert_timetable_week_row(UpsertTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: Some(circle_id.clone()),
                start_time: "08:45".to_string(),
                end_time: Some("09:15".to_string()),
                default_label: Some("Morning Gathering".to_string()),
            })
            .expect("edit circle row");
        assert_eq!(edited.rows[0].start_time, "08:45");
        assert_eq!(edited.rows[0].end_time.as_deref(), Some("09:15"));
        assert_eq!(
            edited.rows[0].default_label.as_deref(),
            Some("Morning Gathering")
        );
        assert_eq!(
            edited.rows[0].slots[0].effective_label.as_deref(),
            Some("Morning Gathering")
        );
        assert_eq!(edited.rows[0].slots[0].items.len(), 1);
        assert_eq!(
            edited.rows[0].slots[0].freeform_note.as_deref(),
            Some("Bring parent sign-in sheet")
        );

        // Invalid time rejected
        let bad_time = vault
            .upsert_timetable_week_row(UpsertTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: None,
                start_time: "99:00".to_string(),
                end_time: None,
                default_label: None,
            })
            .expect_err("invalid row time should fail");
        assert!(matches!(bad_time, VaultError::Validation(_)));

        // 3. Hide Circle Time row -> non-destructive (is_hidden=true, items & note preserved)
        let hidden = vault
            .hide_timetable_week_row(HideTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: circle_id.clone(),
            })
            .expect("hide circle row");
        assert!(hidden.rows[0].is_hidden);
        assert_eq!(hidden.rows[0].slots[0].items.len(), 1);
        assert_eq!(
            hidden.rows[0].slots[0].freeform_note.as_deref(),
            Some("Bring parent sign-in sheet")
        );

        // 4. Reorder visible rows [showcase, ib] while circle is hidden -> circle stays at index 0
        let reordered = vault
            .reorder_timetable_week_rows(ReorderTimetableWeekRowsInput {
                week_start_date: "2026-03-09".to_string(),
                ordered_row_ids: vec![showcase_id.clone(), ib_id.clone()],
            })
            .expect("reorder visible rows");
        assert_eq!(
            reordered.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec![circle_id.as_str(), showcase_id.as_str(), ib_id.as_str()]
        );
        assert_eq!(
            reordered.rows.iter().map(|r| r.sort_order).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );

        // Duplicate row ID rejected
        let dup_err = vault
            .reorder_timetable_week_rows(ReorderTimetableWeekRowsInput {
                week_start_date: "2026-03-09".to_string(),
                ordered_row_ids: vec![showcase_id.clone(), showcase_id.clone()],
            })
            .expect_err("duplicate row id should fail");
        assert!(matches!(dup_err, VaultError::Validation(_)));

        // 5. Restore Circle Time row -> visible again with preserved Lesson and freeform note
        let restored = vault
            .restore_timetable_week_row(RestoreTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: circle_id.clone(),
            })
            .expect("restore circle row");
        assert!(!restored.rows[0].is_hidden);
        assert_eq!(restored.rows[0].slots[0].items.len(), 1);
        assert_eq!(
            restored.rows[0].slots[0].freeform_note.as_deref(),
            Some("Bring parent sign-in sheet")
        );

        // 6. Template and adjacent week remain completely untouched
        assert_eq!(vault.get_schedule_template().expect("tpl"), template_before);
        let next_week = vault.get_timetable_week("2026-03-16").expect("next week");
        assert!(!next_week.is_materialized);
        assert_eq!(next_week.rows.len(), 2);
        assert_eq!(next_week.rows[0].start_time, "08:30");
        assert_eq!(next_week.rows[0].default_label.as_deref(), Some("Circle Time"));
    }
}
