use std::collections::{HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use crate::vault::print_types::{estimate_file_page_count, PrintSettings, PrintSettingsPatch};
use serde::{Deserialize, Serialize};

use crate::vault::prep::{compute_prep_print_state, WeekAssetPrepRecord};
use crate::vault::timetable::{
    format_iso_date, normalize_week_start_date, resolve_week_start_date, weekday_name,
    TimetableItemTarget, TimetableSlot, TimetableWeekRow,
};
use crate::vault::{Asset, AssetKind, Vault, VaultError};

/// Query input for resolving a Vault print batch from a Timetable week, Timetable day, Timetable Unscheduled Tray, Lesson, Asset Group, or Asset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ResolvePrintBatchInput {
    #[serde(rename_all = "camelCase")]
    TimetableWeek {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        week_start_date: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        include_unscheduled: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    TimetableDay {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        week_start_date: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        weekday: Option<u8>,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        date: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    TimetableUnscheduled {
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        week_start_date: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Lesson {
        lesson_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        week_start_date: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    AssetGroup {
        group_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        week_start_date: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Asset {
        asset_id: String,
        #[serde(default)]
        #[cfg_attr(feature = "specta", specta(optional))]
        week_start_date: Option<String>,
    },
}

/// Prep-aware print classification for a resolved printable item in a batch.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum PrepPrintState {
    NeedsPrint,
    AlreadyPrinted,
    AlreadyMade,
    NoPrintNeeded,
}

/// Slot context badge attached to a deduplicated Asset in a Timetable day print batch.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrintBatchSlotContext {
    pub week_row_id: String,
    pub weekday: u8,
    pub time_label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_label: Option<String>,
}

/// A printable Vault Asset resolved for batch printing with its effective print settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPrintBatchItem {
    pub asset_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    pub kind: AssetKind,
    pub absolute_path: String,
    pub estimated_pages: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_overrides: Option<PrintSettingsPatch>,
    pub effective_print_settings: PrintSettings,
    #[serde(default)]
    pub slot_contexts: Vec<PrintBatchSlotContext>,
    pub prep_print_state: PrepPrintState,
    pub default_checked: bool,
}

/// Classification of a Vault Asset that cannot be directly printed in a batch.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum SkippedVaultAssetReason {
    MissingFile,
    NonPrintableKind,
}

/// A Vault Asset surfaced in the "Skipped / Print manually" section.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SkippedPrintBatchItem {
    pub asset_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    pub kind: AssetKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absolute_path: Option<String>,
    pub file_exists: bool,
    pub reason_kind: SkippedVaultAssetReason,
    pub reason: String,
    #[serde(default)]
    pub slot_contexts: Vec<PrintBatchSlotContext>,
}

/// Resolved print batch collected from a Timetable day, Lesson, Asset Group, or single Asset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ResolvedVaultPrintBatch {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week_start_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekday: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub is_day_off: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_off_reason: Option<String>,
    pub printable_items: Vec<ResolvedPrintBatchItem>,
    pub skipped_items: Vec<SkippedPrintBatchItem>,
}

fn format_slot_time_label(row: &TimetableWeekRow, slot: &TimetableSlot) -> String {
    if let Some(ref override_time) = slot.time_override {
        let trimmed = override_time.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    match row.end_time.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(end) => format!("{}–{end}", row.start_time),
        None => row.start_time.clone(),
    }
}

fn build_slot_context(row: &TimetableWeekRow, slot: &TimetableSlot) -> PrintBatchSlotContext {
    PrintBatchSlotContext {
        week_row_id: row.id.clone(),
        weekday: slot.weekday,
        time_label: format_slot_time_label(row, slot),
        slot_label: slot.effective_label.clone(),
    }
}

/// Classifies a single Vault `Asset` into either a printable item or a skipped item.
pub fn classify_vault_asset_for_print(
    vault: &Vault,
    asset: &Asset,
    slot_contexts: Vec<PrintBatchSlotContext>,
) -> Result<ResolvedPrintBatchItem, SkippedPrintBatchItem> {
    classify_vault_asset_for_print_with_prep(vault, asset, slot_contexts, None)
}

pub(super) fn classify_vault_asset_for_print_with_prep(
    vault: &Vault,
    asset: &Asset,
    slot_contexts: Vec<PrintBatchSlotContext>,
    week_prep: Option<&WeekAssetPrepRecord>,
) -> Result<ResolvedPrintBatchItem, SkippedPrintBatchItem> {
    let disk_path = asset
        .relative_path
        .as_deref()
        .map(|rel| vault.root().join(rel));
    let file_exists = !asset.is_missing
        && disk_path
            .as_ref()
            .is_some_and(|path| path.is_file());
    let absolute_path = disk_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned());

    match asset.kind {
        AssetKind::Pdf | AssetKind::Image | AssetKind::Office => {
            if file_exists {
                let estimated_pages = disk_path
                    .as_deref()
                    .map(estimate_file_page_count)
                    .unwrap_or(1);
                let prep_print_state = compute_prep_print_state(asset, week_prep);
                let default_checked = prep_print_state == PrepPrintState::NeedsPrint;
                Ok(ResolvedPrintBatchItem {
                    asset_id: asset.id.clone(),
                    title: asset.title.clone(),
                    filename: asset.filename.clone(),
                    kind: asset.kind,
                    absolute_path: absolute_path.unwrap_or_default(),
                    estimated_pages,
                    print_profile_id: asset.print_profile_id.clone(),
                    print_overrides: asset.print_overrides.clone(),
                    effective_print_settings: asset.effective_print_settings.clone(),
                    slot_contexts,
                    prep_print_state,
                    default_checked,
                })
            } else {
                Err(SkippedPrintBatchItem {
                    asset_id: asset.id.clone(),
                    title: asset.title.clone(),
                    filename: asset.filename.clone(),
                    kind: asset.kind,
                    absolute_path,
                    file_exists: false,
                    reason_kind: SkippedVaultAssetReason::MissingFile,
                    reason: format!(
                        "Asset file is missing on disk ({})",
                        asset.filename.as_deref().unwrap_or(asset.title.as_str())
                    ),
                    slot_contexts,
                })
            }
        }
        AssetKind::Text => Err(SkippedPrintBatchItem {
            asset_id: asset.id.clone(),
            title: asset.title.clone(),
            filename: asset.filename.clone(),
            kind: asset.kind,
            absolute_path: None,
            file_exists: false,
            reason_kind: SkippedVaultAssetReason::NonPrintableKind,
            reason: "Text-only Asset cannot be batch printed directly.".to_string(),
            slot_contexts,
        }),
        AssetKind::Audio | AssetKind::Other => {
            let kind_label = match asset.kind {
                AssetKind::Audio => "Audio",
                AssetKind::Other => "Unsupported",
                _ => unreachable!(),
            };
            Err(SkippedPrintBatchItem {
                asset_id: asset.id.clone(),
                title: asset.title.clone(),
                filename: asset.filename.clone(),
                kind: asset.kind,
                absolute_path,
                file_exists,
                reason_kind: SkippedVaultAssetReason::NonPrintableKind,
                reason: format!("{kind_label} Asset cannot be batch printed directly."),
                slot_contexts,
            })
        }
    }
}

struct DeduplicatedAssetCollector {
    order: Vec<String>,
    assets: HashMap<String, Asset>,
    slot_contexts: HashMap<String, Vec<PrintBatchSlotContext>>,
}

impl DeduplicatedAssetCollector {
    fn new() -> Self {
        Self {
            order: Vec::new(),
            assets: HashMap::new(),
            slot_contexts: HashMap::new(),
        }
    }

    fn push(&mut self, asset: &Asset, context: Option<&PrintBatchSlotContext>) {
        if !self.assets.contains_key(&asset.id) {
            self.order.push(asset.id.clone());
            self.assets.insert(asset.id.clone(), asset.clone());
            self.slot_contexts.insert(asset.id.clone(), Vec::new());
        }
        if let Some(ctx) = context {
            let list = self.slot_contexts.entry(asset.id.clone()).or_default();
            if !list.iter().any(|existing| existing == ctx) {
                list.push(ctx.clone());
            }
        }
    }

    fn finish(
        mut self,
        vault: &Vault,
        week_prep_map: Option<&HashMap<String, WeekAssetPrepRecord>>,
    ) -> (Vec<ResolvedPrintBatchItem>, Vec<SkippedPrintBatchItem>) {
        let mut printable = Vec::new();
        let mut skipped = Vec::new();

        for asset_id in self.order {
            let Some(asset) = self.assets.remove(&asset_id) else {
                continue;
            };
            let contexts = self.slot_contexts.remove(&asset_id).unwrap_or_default();
            let week_prep = week_prep_map.and_then(|map| map.get(&asset_id));
            match classify_vault_asset_for_print_with_prep(vault, &asset, contexts, week_prep) {
                Ok(item) => printable.push(item),
                Err(item) => skipped.push(item),
            }
        }

        (printable, skipped)
    }
}

impl Vault {
    /// Resolves a single ISO date (`YYYY-MM-DD`) on the Timetable into a deduplicated print batch.
    pub fn resolve_timetable_date_print_batch(
        &self,
        date: &str,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        let trimmed = date.trim();
        let parsed = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
            VaultError::Validation(format!(
                "Invalid date '{trimmed}': expected ISO format YYYY-MM-DD."
            ))
        })?;
        let weekday = parsed.weekday().number_from_monday() as u8;
        let monday = normalize_week_start_date(trimmed)?;
        let week_start_iso = format_iso_date(monday);
        self.resolve_timetable_day_print_batch(&week_start_iso, weekday)
    }

    /// Resolves a Timetable day (`week_start_date` + ISO `weekday` 1..=7) into a deduplicated print batch.
    ///
    /// Respects Days Off and hidden rows, excludes the Unscheduled Tray, walks active Slots
    /// chronologically (row `sort_order` ASC -> item `sort_order` ASC), expands Lessons
    /// (direct Assets + linked Asset Groups), direct Asset Groups, and direct Assets,
    /// deduplicates by Asset ID preserving first-appearance order while aggregating Slot badges,
    /// and classifies printable vs skipped Assets.
    pub fn resolve_timetable_day_print_batch(
        &self,
        week_start_date: &str,
        weekday: u8,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        if !(1..=7).contains(&weekday) {
            return Err(VaultError::Validation(format!(
                "Invalid weekday {weekday}: expected 1 (Monday) through 7 (Sunday)."
            )));
        }

        let monday = normalize_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let target_date = format_iso_date(monday + chrono::Duration::days(i64::from(weekday - 1)));
        let day_label = weekday_name(weekday).to_string();
        let title = format!("{day_label} ({target_date})");

        let week = self.get_timetable_week(&week_start_iso)?;
        let day = week.days.iter().find(|d| d.weekday == weekday);

        let Some(day) = day else {
            return Ok(ResolvedVaultPrintBatch {
                title,
                week_start_date: Some(week_start_iso),
                weekday: Some(weekday),
                day_name: Some(day_label),
                date: Some(target_date),
                is_day_off: true,
                day_off_reason: Some("Inactive weekday on Timetable".to_string()),
                printable_items: Vec::new(),
                skipped_items: Vec::new(),
            });
        };

        if day.is_day_off {
            return Ok(ResolvedVaultPrintBatch {
                title,
                week_start_date: Some(week_start_iso),
                weekday: Some(weekday),
                day_name: Some(day_label),
                date: Some(day.date.clone()),
                is_day_off: true,
                day_off_reason: day.day_off_reason.clone(),
                printable_items: Vec::new(),
                skipped_items: Vec::new(),
            });
        }

        // First pass: gather unique Lesson IDs referenced in active Slots for this day
        // so we can batch-load full LessonDetails in a single Vault call.
        let mut lesson_ids = Vec::new();
        let mut seen_lesson_ids = HashSet::new();
        for row in &week.rows {
            if row.is_hidden {
                continue;
            }
            let Some(slot) = row.slots.iter().find(|s| s.weekday == weekday) else {
                continue;
            };
            for item in &slot.items {
                if let TimetableItemTarget::Lesson { lesson, .. } = &item.target {
                    if seen_lesson_ids.insert(lesson.id.clone()) {
                        lesson_ids.push(lesson.id.clone());
                    }
                }
            }
        }

        let loaded_lessons = self.get_lessons_batch(&lesson_ids, false)?;
        let lessons_by_id: HashMap<&str, _> = loaded_lessons
            .iter()
            .map(|detail| (detail.summary.id.as_str(), detail))
            .collect();

        // Second pass: walk active rows/slots chronologically and deduplicate Assets.
        let mut collector = DeduplicatedAssetCollector::new();
        for row in &week.rows {
            if row.is_hidden {
                continue;
            }
            let Some(slot) = row.slots.iter().find(|s| s.weekday == weekday) else {
                continue;
            };
            let ctx = build_slot_context(row, slot);
            for item in &slot.items {
                match &item.target {
                    TimetableItemTarget::Lesson { lesson, .. } => {
                        if let Some(detail) = lessons_by_id.get(lesson.id.as_str()) {
                            for asset in &detail.assets {
                                collector.push(asset, Some(&ctx));
                            }
                            for group in &detail.asset_groups {
                                for asset in &group.assets {
                                    collector.push(asset, Some(&ctx));
                                }
                            }
                        }
                    }
                    TimetableItemTarget::AssetGroup { group } => {
                        for asset in &group.assets {
                            collector.push(asset, Some(&ctx));
                        }
                    }
                    TimetableItemTarget::Asset { asset } => {
                        collector.push(asset, Some(&ctx));
                    }
                }
            }
        }

        let week_prep_map = self.load_week_asset_prep_map(&week_start_iso)?;
        let (printable_items, skipped_items) = collector.finish(self, Some(&week_prep_map));

        Ok(ResolvedVaultPrintBatch {
            title,
            week_start_date: Some(week_start_iso),
            weekday: Some(weekday),
            day_name: Some(day_label),
            date: Some(day.date.clone()),
            is_day_off: false,
            day_off_reason: None,
            printable_items,
            skipped_items,
        })
    }

    /// Resolves an entire Timetable Week into a deduplicated print batch.
    ///
    /// Respects Days Off and hidden rows, walks active weekdays chronologically
    /// (weekday ASC -> row `sort_order` ASC -> item `sort_order` ASC), optionally
    /// appends Unscheduled Tray items when `include_unscheduled` is true, and
    /// annotates each printable item with its per-week Prep Checklist state.
    pub fn resolve_timetable_week_print_batch(
        &self,
        week_start_date: Option<&str>,
        include_unscheduled: bool,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        let monday = resolve_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let title = format!("Week of {week_start_iso}");
        let week = self.get_timetable_week(&week_start_iso)?;

        let mut lesson_ids = Vec::new();
        let mut seen_lesson_ids = HashSet::new();

        for day in &week.days {
            if day.is_day_off {
                continue;
            }
            for row in &week.rows {
                if row.is_hidden {
                    continue;
                }
                let Some(slot) = row.slots.iter().find(|s| s.weekday == day.weekday) else {
                    continue;
                };
                for item in &slot.items {
                    if let TimetableItemTarget::Lesson { lesson, .. } = &item.target {
                        if seen_lesson_ids.insert(lesson.id.clone()) {
                            lesson_ids.push(lesson.id.clone());
                        }
                    }
                }
            }
        }
        if include_unscheduled {
            for item in &week.unscheduled_items {
                if let TimetableItemTarget::Lesson { lesson, .. } = &item.target {
                    if seen_lesson_ids.insert(lesson.id.clone()) {
                        lesson_ids.push(lesson.id.clone());
                    }
                }
            }
        }

        let loaded_lessons = self.get_lessons_batch(&lesson_ids, false)?;
        let lessons_by_id: HashMap<&str, _> = loaded_lessons
            .iter()
            .map(|detail| (detail.summary.id.as_str(), detail))
            .collect();

        let mut collector = DeduplicatedAssetCollector::new();
        for day in &week.days {
            if day.is_day_off {
                continue;
            }
            for row in &week.rows {
                if row.is_hidden {
                    continue;
                }
                let Some(slot) = row.slots.iter().find(|s| s.weekday == day.weekday) else {
                    continue;
                };
                let ctx = build_slot_context(row, slot);
                for item in &slot.items {
                    match &item.target {
                        TimetableItemTarget::Lesson { lesson, .. } => {
                            if let Some(detail) = lessons_by_id.get(lesson.id.as_str()) {
                                for asset in &detail.assets {
                                    collector.push(asset, Some(&ctx));
                                }
                                for group in &detail.asset_groups {
                                    for asset in &group.assets {
                                        collector.push(asset, Some(&ctx));
                                    }
                                }
                            }
                        }
                        TimetableItemTarget::AssetGroup { group } => {
                            for asset in &group.assets {
                                collector.push(asset, Some(&ctx));
                            }
                        }
                        TimetableItemTarget::Asset { asset } => {
                            collector.push(asset, Some(&ctx));
                        }
                    }
                }
            }
        }

        if include_unscheduled {
            for item in &week.unscheduled_items {
                match &item.target {
                    TimetableItemTarget::Lesson { lesson, .. } => {
                        if let Some(detail) = lessons_by_id.get(lesson.id.as_str()) {
                            for asset in &detail.assets {
                                collector.push(asset, None);
                            }
                            for group in &detail.asset_groups {
                                for asset in &group.assets {
                                    collector.push(asset, None);
                                }
                            }
                        }
                    }
                    TimetableItemTarget::AssetGroup { group } => {
                        for asset in &group.assets {
                            collector.push(asset, None);
                        }
                    }
                    TimetableItemTarget::Asset { asset } => {
                        collector.push(asset, None);
                    }
                }
            }
        }

        let week_prep_map = self.load_week_asset_prep_map(&week_start_iso)?;
        let (printable_items, skipped_items) = collector.finish(self, Some(&week_prep_map));

        Ok(ResolvedVaultPrintBatch {
            title,
            week_start_date: Some(week_start_iso),
            weekday: None,
            day_name: None,
            date: None,
            is_day_off: false,
            day_off_reason: None,
            printable_items,
            skipped_items,
        })
    }

    /// Resolves only the Unscheduled Tray of a Timetable Week into a deduplicated print batch.
    ///
    /// Preserves tray ordering, expands Lessons and Asset Groups, deduplicates Assets,
    /// and annotates each printable item with its per-week Prep Checklist state.
    pub fn resolve_timetable_unscheduled_print_batch(
        &self,
        week_start_date: Option<&str>,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        let monday = resolve_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let week = self.get_timetable_week(&week_start_iso)?;

        let mut lesson_ids = Vec::new();
        let mut seen_lesson_ids = HashSet::new();
        for item in &week.unscheduled_items {
            if let TimetableItemTarget::Lesson { lesson, .. } = &item.target {
                if seen_lesson_ids.insert(lesson.id.clone()) {
                    lesson_ids.push(lesson.id.clone());
                }
            }
        }

        let loaded_lessons = self.get_lessons_batch(&lesson_ids, false)?;
        let lessons_by_id: HashMap<&str, _> = loaded_lessons
            .iter()
            .map(|detail| (detail.summary.id.as_str(), detail))
            .collect();

        let mut collector = DeduplicatedAssetCollector::new();
        for item in &week.unscheduled_items {
            match &item.target {
                TimetableItemTarget::Lesson { lesson, .. } => {
                    if let Some(detail) = lessons_by_id.get(lesson.id.as_str()) {
                        for asset in &detail.assets {
                            collector.push(asset, None);
                        }
                        for group in &detail.asset_groups {
                            for asset in &group.assets {
                                collector.push(asset, None);
                            }
                        }
                    }
                }
                TimetableItemTarget::AssetGroup { group } => {
                    for asset in &group.assets {
                        collector.push(asset, None);
                    }
                }
                TimetableItemTarget::Asset { asset } => {
                    collector.push(asset, None);
                }
            }
        }

        let week_prep_map = self.load_week_asset_prep_map(&week_start_iso)?;
        let (printable_items, skipped_items) = collector.finish(self, Some(&week_prep_map));

        Ok(ResolvedVaultPrintBatch {
            title: "Unscheduled Tray".to_string(),
            week_start_date: Some(week_start_iso),
            weekday: None,
            day_name: None,
            date: None,
            is_day_off: false,
            day_off_reason: None,
            printable_items,
            skipped_items,
        })
    }

    fn load_optional_week_prep(
        &self,
        week_start_date: Option<&str>,
    ) -> Result<(Option<String>, Option<HashMap<String, WeekAssetPrepRecord>>), VaultError> {
        match week_start_date
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let monday = normalize_week_start_date(raw)?;
                let week_start_iso = format_iso_date(monday);
                let map = self.load_week_asset_prep_map(&week_start_iso)?;
                Ok((Some(week_start_iso), Some(map)))
            }
            None => Ok((None, None)),
        }
    }

    /// Resolves a single Lesson (its direct Assets and linked Asset Groups' members) into a print batch.
    pub fn resolve_lesson_print_batch(
        &self,
        lesson_id: &str,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        self.resolve_lesson_print_batch_for_week(lesson_id, None)
    }

    /// Resolves a single Lesson into a print batch, optionally applying a Timetable Week's prep state.
    pub fn resolve_lesson_print_batch_for_week(
        &self,
        lesson_id: &str,
        week_start_date: Option<&str>,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        let (normalized_week, week_prep_map) = self.load_optional_week_prep(week_start_date)?;
        let detail = self.get_lesson(lesson_id)?;
        let mut collector = DeduplicatedAssetCollector::new();
        for asset in &detail.assets {
            collector.push(asset, None);
        }
        for group in &detail.asset_groups {
            for asset in &group.assets {
                collector.push(asset, None);
            }
        }
        let (printable_items, skipped_items) = collector.finish(self, week_prep_map.as_ref());
        Ok(ResolvedVaultPrintBatch {
            title: detail.summary.title,
            week_start_date: normalized_week,
            weekday: None,
            day_name: None,
            date: None,
            is_day_off: false,
            day_off_reason: None,
            printable_items,
            skipped_items,
        })
    }

    /// Resolves a single Asset Group's member Assets into a print batch.
    pub fn resolve_asset_group_print_batch(
        &self,
        group_id: &str,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        self.resolve_asset_group_print_batch_for_week(group_id, None)
    }

    /// Resolves a single Asset Group into a print batch, optionally applying a Timetable Week's prep state.
    pub fn resolve_asset_group_print_batch_for_week(
        &self,
        group_id: &str,
        week_start_date: Option<&str>,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        let (normalized_week, week_prep_map) = self.load_optional_week_prep(week_start_date)?;
        let group = self.get_asset_group(group_id)?;
        let mut collector = DeduplicatedAssetCollector::new();
        for asset in &group.assets {
            collector.push(asset, None);
        }
        let (printable_items, skipped_items) = collector.finish(self, week_prep_map.as_ref());
        Ok(ResolvedVaultPrintBatch {
            title: group.title,
            week_start_date: normalized_week,
            weekday: None,
            day_name: None,
            date: None,
            is_day_off: false,
            day_off_reason: None,
            printable_items,
            skipped_items,
        })
    }

    /// Resolves a single Asset into a print batch.
    pub fn resolve_asset_print_batch(
        &self,
        asset_id: &str,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        self.resolve_asset_print_batch_for_week(asset_id, None)
    }

    /// Resolves a single Asset into a print batch, optionally applying a Timetable Week's prep state.
    pub fn resolve_asset_print_batch_for_week(
        &self,
        asset_id: &str,
        week_start_date: Option<&str>,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        let (normalized_week, week_prep_map) = self.load_optional_week_prep(week_start_date)?;
        let asset = self.get_asset(asset_id)?;
        let mut collector = DeduplicatedAssetCollector::new();
        collector.push(&asset, None);
        let (printable_items, skipped_items) = collector.finish(self, week_prep_map.as_ref());
        Ok(ResolvedVaultPrintBatch {
            title: asset.title,
            week_start_date: normalized_week,
            weekday: None,
            day_name: None,
            date: None,
            is_day_off: false,
            day_off_reason: None,
            printable_items,
            skipped_items,
        })
    }

    /// Resolves a print batch for any supported entry point (Timetable week, Timetable day, Lesson, Asset Group, or Asset).
    pub fn resolve_print_batch(
        &self,
        input: ResolvePrintBatchInput,
    ) -> Result<ResolvedVaultPrintBatch, VaultError> {
        match input {
            ResolvePrintBatchInput::TimetableWeek {
                week_start_date,
                include_unscheduled,
            } => self.resolve_timetable_week_print_batch(
                week_start_date.as_deref(),
                include_unscheduled.unwrap_or(false),
            ),
            ResolvePrintBatchInput::TimetableDay {
                week_start_date,
                weekday,
                date,
            } => {
                if let Some(raw_date) = date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    self.resolve_timetable_date_print_batch(raw_date)
                } else if let (Some(ws), Some(wd)) = (
                    week_start_date
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                    weekday,
                ) {
                    self.resolve_timetable_day_print_batch(ws, wd)
                } else {
                    Err(VaultError::Validation(
                        "Timetable day print resolution requires either `date` or `weekStartDate` + `weekday`."
                            .to_string(),
                    ))
                }
            }
            ResolvePrintBatchInput::TimetableUnscheduled { week_start_date } => {
                self.resolve_timetable_unscheduled_print_batch(week_start_date.as_deref())
            }
            ResolvePrintBatchInput::Lesson {
                lesson_id,
                week_start_date,
            } => self.resolve_lesson_print_batch_for_week(&lesson_id, week_start_date.as_deref()),
            ResolvePrintBatchInput::AssetGroup {
                group_id,
                week_start_date,
            } => self
                .resolve_asset_group_print_batch_for_week(&group_id, week_start_date.as_deref()),
            ResolvePrintBatchInput::Asset {
                asset_id,
                week_start_date,
            } => self.resolve_asset_print_batch_for_week(&asset_id, week_start_date.as_deref()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::vault::print_types::{
        ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettingsPatch,
    };
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
        CreateLessonInput, CreatePrintProfileInput, CreateTextAssetInput,
        HideTimetableWeekRowInput, ImportFileAssetsInput, SaveScheduleTemplateInput,
        ScheduleTemplateRowInput, SetTimetableDayOffInput, TimetableItemKind,
        UpdateAssetPrintSettingsInput,
    };

    #[test]
    fn resolves_timetable_day_chronologically_with_dedup_badges_profiles_and_exclusions() {
        let dir = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&dir.path().join("PrintBatchVault")).expect("create vault");

        // Configure a 3-row Schedule Template (Mon..Fri)
        vault
            .save_schedule_template(SaveScheduleTemplateInput {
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
                        start_time: "10:00".to_string(),
                        end_time: Some("10:45".to_string()),
                        default_label: Some("Workshop".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "13:00".to_string(),
                        end_time: None,
                        default_label: Some("Hidden Afternoon".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("save template");

        // Create files: PDF, PNG, DOCX, MP3, and a PDF that we'll later delete (missing),
        // plus an unscheduled PDF and a hidden-row PDF.
        let pdf_a = dir.path().join("worksheet.pdf");
        let img_b = dir.path().join("poster.png");
        let docx_c = dir.path().join("handout.docx");
        let mp3_d = dir.path().join("song.mp3");
        let missing_e = dir.path().join("missing.pdf");
        let unscheduled_f = dir.path().join("unscheduled.pdf");
        let hidden_g = dir.path().join("hidden.pdf");
        fs::write(&pdf_a, b"%PDF-1.4\n/Type /Page\n").unwrap();
        fs::write(&img_b, b"png").unwrap();
        fs::write(&docx_c, b"docx").unwrap();
        fs::write(&mp3_d, b"mp3").unwrap();
        fs::write(&missing_e, b"%PDF-1.4\n/Type /Page\n").unwrap();
        fs::write(&unscheduled_f, b"%PDF-1.4\n/Type /Page\n").unwrap();
        fs::write(&hidden_g, b"%PDF-1.4\n/Type /Page\n").unwrap();

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    pdf_a.to_string_lossy().into_owned(),
                    img_b.to_string_lossy().into_owned(),
                    docx_c.to_string_lossy().into_owned(),
                    mp3_d.to_string_lossy().into_owned(),
                    missing_e.to_string_lossy().into_owned(),
                    unscheduled_f.to_string_lossy().into_owned(),
                    hidden_g.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .expect("import assets");
        let a_pdf = &imported.assets[0];
        let b_img = &imported.assets[1];
        let c_docx = &imported.assets[2];
        let d_audio = &imported.assets[3];
        let e_missing = &imported.assets[4];
        let f_unscheduled = &imported.assets[5];
        let g_hidden = &imported.assets[6];

        // Delete missing_e from disk inside Vault
        fs::remove_file(
            vault
                .root()
                .join(e_missing.relative_path.as_deref().unwrap()),
        )
        .unwrap();

        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Circle Chant".to_string(),
                notes_markdown: "Chant words".to_string(),
                theme_ids: None,
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("text asset");

        // Create a Print Profile and attach to a_pdf with BypassTray override
        let profile = vault
            .create_print_profile(CreatePrintProfileInput {
                name: "Class Worksheet".to_string(),
                paper_size: PaperSize::A4,
                paper_source: PaperSource::Auto,
                copies: 20,
                color_mode: ColorMode::Grayscale,
                duplex_mode: DuplexMode::TwoSidedLongEdge,
                ..Default::default()
            })
            .expect("create profile");
        vault
            .update_asset_print_settings(UpdateAssetPrintSettingsInput {
                asset_id: a_pdf.id.clone(),
                print_profile_id: Some(profile.id.clone()),
                print_overrides: Some(PrintSettingsPatch {
                    paper_source: Some(PaperSource::BypassTray),
                    ..Default::default()
                }),
            })
            .expect("update print settings");

        // Group containing c_docx and d_audio
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft Kit".to_string()),
                theme_ids: vec![],
                tag_names: vec![],
                asset_ids: vec![c_docx.id.clone(), d_audio.id.clone()],
            })
            .expect("create group");

        // Lesson containing a_pdf, text_asset, and group
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Rainy Day".to_string(),
                theme_ids: vec![],
            })
            .expect("create lesson");
        vault
            .link_assets_to_lesson(
                &lesson.summary.id,
                &[a_pdf.id.clone(), text_asset.id.clone()],
            )
            .unwrap();
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
            .unwrap();

        let week_start = "2026-03-09"; // Monday
        let week = vault.get_timetable_week(week_start).unwrap();
        let row0 = week.rows[0].id.clone();
        let row1 = week.rows[1].id.clone();
        let row2 = week.rows[2].id.clone();

        // Schedule on Tuesday (weekday = 2, date = 2026-03-10):
        // Row 0 (Circle Time): lesson (a_pdf, text_asset, c_docx, d_audio)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row0.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .unwrap();
        // Row 1 (Workshop): a_pdf again (should dedup with 2 Slot badges!), b_img, e_missing
        for asset_id in [&a_pdf.id, &b_img.id, &e_missing.id] {
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: week_start.to_string(),
                    week_row_id: row1.clone(),
                    weekday: 2,
                    item_kind: TimetableItemKind::Asset,
                    item_id: asset_id.clone(),
                    target_index: None,
                })
                .unwrap();
        }
        // Row 2 (Hidden): g_hidden -> then hide row 2
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row2.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: g_hidden.id.clone(),
                target_index: None,
            })
            .unwrap();
        vault
            .hide_timetable_week_row(HideTimetableWeekRowInput {
                week_start_date: week_start.to_string(),
                row_id: row2,
            })
            .unwrap();
        // Unscheduled Tray: f_unscheduled (must be excluded)
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: week_start.to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: f_unscheduled.id.clone(),
                target_index: None,
            })
            .unwrap();

        // Resolve via ISO date 2026-03-10 (Tuesday)
        let batch = vault
            .resolve_timetable_date_print_batch("2026-03-10")
            .expect("resolve tuesday");

        assert!(!batch.is_day_off);
        assert_eq!(batch.date.as_deref(), Some("2026-03-10"));
        assert_eq!(batch.weekday, Some(2));
        assert_eq!(batch.day_name.as_deref(), Some("Tuesday"));

        // Printable items: a_pdf, c_docx, b_img (deduped, chronological, excluding hidden & unscheduled)
        let printable_ids: Vec<&str> = batch
            .printable_items
            .iter()
            .map(|i| i.asset_id.as_str())
            .collect();
        assert_eq!(
            printable_ids,
            vec![a_pdf.id.as_str(), c_docx.id.as_str(), b_img.id.as_str()]
        );

        // a_pdf has 2 Slot badges (Circle Time + Workshop) and resolved effective print settings
        let a_item = &batch.printable_items[0];
        assert_eq!(a_item.slot_contexts.len(), 2);
        assert_eq!(a_item.slot_contexts[0].slot_label.as_deref(), Some("Circle Time"));
        assert_eq!(a_item.slot_contexts[0].time_label, "08:30–09:00");
        assert_eq!(a_item.slot_contexts[1].slot_label.as_deref(), Some("Workshop"));
        assert_eq!(a_item.effective_print_settings.copies, 20);
        assert_eq!(a_item.effective_print_settings.paper_source, PaperSource::BypassTray);
        assert_eq!(a_item.effective_print_settings.duplex_mode, DuplexMode::TwoSidedLongEdge);
        assert_eq!(a_item.effective_print_settings.color_mode, ColorMode::Grayscale);

        // Skipped items: text_asset, d_audio, e_missing
        let skipped_ids: Vec<&str> = batch
            .skipped_items
            .iter()
            .map(|i| i.asset_id.as_str())
            .collect();
        assert_eq!(
            skipped_ids,
            vec![text_asset.id.as_str(), d_audio.id.as_str(), e_missing.id.as_str()]
        );
        assert_eq!(batch.skipped_items[0].reason_kind, SkippedVaultAssetReason::NonPrintableKind);
        assert_eq!(batch.skipped_items[1].reason_kind, SkippedVaultAssetReason::NonPrintableKind);
        assert!(batch.skipped_items[1].file_exists);
        assert_eq!(batch.skipped_items[2].reason_kind, SkippedVaultAssetReason::MissingFile);
        assert!(!batch.skipped_items[2].file_exists);

        // Mark Tuesday as Day Off -> returns empty batch with is_day_off = true
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: week_start.to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("Field Trip".to_string()),
            })
            .unwrap();
        let day_off_batch = vault
            .resolve_timetable_date_print_batch("2026-03-10")
            .expect("resolve day off");
        assert!(day_off_batch.is_day_off);
        assert_eq!(day_off_batch.day_off_reason.as_deref(), Some("Field Trip"));
        assert!(day_off_batch.printable_items.is_empty());
        assert!(day_off_batch.skipped_items.is_empty());
    }

    #[test]
    fn resolves_timetable_week_and_week_scoped_batches_with_prep_print_states_and_day_off_exclusion() {
        use crate::vault::{SetWeekAssetPrepStepInput, UpdateAssetPrepConfigInput};

        let dir = TempDir::new().expect("tempdir");
        let mut vault = Vault::create(&dir.path().join("WeekPrintPrepVault")).expect("vault");

        vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3],
                rows: vec![ScheduleTemplateRowInput {
                    id: None,
                    start_time: "09:00".to_string(),
                    end_time: Some("09:45".to_string()),
                    default_label: Some("Morning".to_string()),
                    slots: vec![],
                }],
            })
            .unwrap();

        let p_needs = dir.path().join("needs_print.pdf");
        let p_printed = dir.path().join("already_printed.pdf");
        let p_made = dir.path().join("already_made.png");
        let p_noprep = dir.path().join("no_prep.pdf");
        let p_dayoff = dir.path().join("day_off.pdf");
        let p_tray = dir.path().join("tray.pdf");
        for p in [&p_needs, &p_printed, &p_made, &p_noprep, &p_dayoff, &p_tray] {
            fs::write(p, b"%PDF-1.4\n/Type /Page\n").unwrap();
        }

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    p_needs.to_string_lossy().into_owned(),
                    p_printed.to_string_lossy().into_owned(),
                    p_made.to_string_lossy().into_owned(),
                    p_noprep.to_string_lossy().into_owned(),
                    p_dayoff.to_string_lossy().into_owned(),
                    p_tray.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .unwrap();
        let a_needs = &imported.assets[0];
        let a_printed = &imported.assets[1];
        let a_made = &imported.assets[2];
        let a_noprep = &imported.assets[3];
        let a_dayoff = &imported.assets[4];
        let a_tray = &imported.assets[5];

        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: a_made.id.clone(),
                already_made: Some(true),
                ..Default::default()
            })
            .unwrap();
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: a_noprep.id.clone(),
                prep_no_prep_needed: Some(true),
                ..Default::default()
            })
            .unwrap();

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Mixed Lesson".to_string(),
                theme_ids: vec![],
            })
            .unwrap();
        vault
            .link_assets_to_lesson(
                &lesson.summary.id,
                &[a_needs.id.clone(), a_printed.id.clone()],
            )
            .unwrap();

        let week_start = "2026-03-09";
        let week = vault.get_timetable_week(week_start).unwrap();
        let row0 = week.rows[0].id.clone();

        // Mon: lesson (a_needs, a_printed)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row0.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .unwrap();
        // Tue (Day Off): a_dayoff
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row0.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: a_dayoff.id.clone(),
                target_index: None,
            })
            .unwrap();
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: week_start.to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("Holiday".to_string()),
            })
            .unwrap();
        // Wed: a_made, a_noprep, and a_needs again (dedup!)
        for aid in [&a_made.id, &a_noprep.id, &a_needs.id] {
            vault
                .add_timetable_slot_item(AddTimetableSlotItemInput {
                    week_start_date: week_start.to_string(),
                    week_row_id: row0.clone(),
                    weekday: 3,
                    item_kind: TimetableItemKind::Asset,
                    item_id: aid.clone(),
                    target_index: None,
                })
                .unwrap();
        }
        // Unscheduled tray: a_tray
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: week_start.to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: a_tray.id.clone(),
                target_index: None,
            })
            .unwrap();

        // Mark a_printed as printed for week 2026-03-09
        vault
            .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                week_start_date: week_start.to_string(),
                asset_id: a_printed.id.clone(),
                step: "print".to_string(),
                completed: true,
            })
            .unwrap();

        // 1. TimetableWeek without unscheduled -> excludes Day Off and Tray
        let week_batch = vault
            .resolve_print_batch(ResolvePrintBatchInput::TimetableWeek {
                week_start_date: Some(week_start.to_string()),
                include_unscheduled: Some(false),
            })
            .expect("resolve week batch");
        assert_eq!(week_batch.week_start_date.as_deref(), Some("2026-03-09"));
        assert!(!week_batch.is_day_off);
        let states: Vec<(&str, PrepPrintState, bool)> = week_batch
            .printable_items
            .iter()
            .map(|i| (i.asset_id.as_str(), i.prep_print_state, i.default_checked))
            .collect();
        assert_eq!(
            states,
            vec![
                (a_needs.id.as_str(), PrepPrintState::NeedsPrint, true),
                (a_printed.id.as_str(), PrepPrintState::AlreadyPrinted, false),
                (a_made.id.as_str(), PrepPrintState::AlreadyMade, false),
                (a_noprep.id.as_str(), PrepPrintState::NoPrintNeeded, false),
            ]
        );
        // a_needs was scheduled on Mon and Wed -> 2 Slot contexts
        assert_eq!(week_batch.printable_items[0].slot_contexts.len(), 2);

        // 2. TimetableWeek with include_unscheduled: true -> appends a_tray
        let week_with_tray = vault
            .resolve_print_batch(ResolvePrintBatchInput::TimetableWeek {
                week_start_date: Some(week_start.to_string()),
                include_unscheduled: Some(true),
            })
            .expect("resolve week batch with tray");
        assert_eq!(week_with_tray.printable_items.len(), 5);
        assert_eq!(week_with_tray.printable_items[4].asset_id, a_tray.id);
        assert_eq!(
            week_with_tray.printable_items[4].prep_print_state,
            PrepPrintState::NeedsPrint
        );
        assert!(week_with_tray.printable_items[4].default_checked);

        // 3. Lesson with week_start_date sees AlreadyPrinted on a_printed; without week_start_date sees NeedsPrint
        let lesson_with_week = vault
            .resolve_print_batch(ResolvePrintBatchInput::Lesson {
                lesson_id: lesson.summary.id.clone(),
                week_start_date: Some("2026-03-11".to_string()), // normalizes to 2026-03-09
            })
            .unwrap();
        assert_eq!(
            lesson_with_week.week_start_date.as_deref(),
            Some("2026-03-09")
        );
        assert_eq!(
            lesson_with_week.printable_items[1].prep_print_state,
            PrepPrintState::AlreadyPrinted
        );
        assert!(!lesson_with_week.printable_items[1].default_checked);

        let lesson_no_week = vault
            .resolve_print_batch(ResolvePrintBatchInput::Lesson {
                lesson_id: lesson.summary.id.clone(),
                week_start_date: None,
            })
            .unwrap();
        assert_eq!(lesson_no_week.week_start_date, None);
        assert_eq!(
            lesson_no_week.printable_items[1].prep_print_state,
            PrepPrintState::NeedsPrint
        );
        assert!(lesson_no_week.printable_items[1].default_checked);

        // 4. TimetableUnscheduled resolves ONLY Unscheduled Tray items with week prep state
        let tray_batch = vault
            .resolve_print_batch(ResolvePrintBatchInput::TimetableUnscheduled {
                week_start_date: Some("2026-03-11".to_string()),
            })
            .expect("resolve unscheduled tray batch");
        assert_eq!(tray_batch.title, "Unscheduled Tray");
        assert_eq!(tray_batch.week_start_date.as_deref(), Some("2026-03-09"));
        assert!(!tray_batch.is_day_off);
        assert_eq!(tray_batch.printable_items.len(), 1);
        assert_eq!(tray_batch.printable_items[0].asset_id, a_tray.id);
        assert_eq!(
            tray_batch.printable_items[0].prep_print_state,
            PrepPrintState::NeedsPrint
        );
        assert!(tray_batch.printable_items[0].default_checked);

        // Marking the tray asset printed flips it to AlreadyPrinted on re-resolve
        vault
            .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                week_start_date: week_start.to_string(),
                asset_id: a_tray.id.clone(),
                step: "print".to_string(),
                completed: true,
            })
            .unwrap();
        let tray_batch_after = vault
            .resolve_print_batch(ResolvePrintBatchInput::TimetableUnscheduled {
                week_start_date: Some(week_start.to_string()),
            })
            .expect("resolve unscheduled tray batch after print");
        assert_eq!(
            tray_batch_after.printable_items[0].prep_print_state,
            PrepPrintState::AlreadyPrinted
        );
        assert!(!tray_batch_after.printable_items[0].default_checked);
    }
}
