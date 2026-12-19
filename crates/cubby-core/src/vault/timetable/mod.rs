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
mod tests;
