use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use cubby_print::{estimate_file_page_count, PrintSettings, PrintSettingsPatch};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::vault::{
    format_iso_date, normalize_week_start_date, weekday_name, Asset, AssetKind, LessonDetail,
    TimetableItemTarget, TimetableSlot, TimetableWeekRow, Vault, VaultError,
};

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ResolvePrintBatchInput {
    #[serde(rename_all = "camelCase")]
    TimetableDay {
        #[serde(default)]
        #[specta(optional)]
        week_start_date: Option<String>,
        #[serde(default)]
        #[specta(optional)]
        weekday: Option<u8>,
        #[serde(default)]
        #[specta(optional)]
        date: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Lesson {
        lesson_id: String,
    },
    #[serde(rename_all = "camelCase")]
    AssetGroup {
        group_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Asset {
        asset_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrintBatchSlotBadge {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPrintBatchItem {
    pub asset_id: String,
    pub title: String,
    pub filename: Option<String>,
    pub kind: AssetKind,
    pub file_path: String,
    pub estimated_pages: u32,
    pub print_profile_id: Option<String>,
    pub print_overrides: Option<PrintSettingsPatch>,
    pub effective_print_settings: PrintSettings,
    pub slot_badges: Vec<PrintBatchSlotBadge>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ResolvedPrintBatchSkippedReason {
    NonPrintableKind,
    MissingFile,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPrintBatchSkippedItem {
    pub asset_id: String,
    pub title: String,
    pub filename: Option<String>,
    pub kind: AssetKind,
    pub file_path: Option<String>,
    pub file_exists: bool,
    pub reason_kind: ResolvedPrintBatchSkippedReason,
    pub reason: String,
    pub slot_badges: Vec<PrintBatchSlotBadge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPrintBatch {
    pub title: String,
    pub subtitle: Option<String>,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
    pub items: Vec<ResolvedPrintBatchItem>,
    pub skipped_items: Vec<ResolvedPrintBatchSkippedItem>,
}

struct BatchCollector<'a> {
    vault: &'a Vault,
    order: Vec<String>,
    assets_by_id: HashMap<String, Asset>,
    badges_by_id: HashMap<String, Vec<PrintBatchSlotBadge>>,
}

impl<'a> BatchCollector<'a> {
    fn new(vault: &'a Vault) -> Self {
        Self {
            vault,
            order: Vec::new(),
            assets_by_id: HashMap::new(),
            badges_by_id: HashMap::new(),
        }
    }

    fn push_asset(&mut self, asset: &Asset, badge: Option<PrintBatchSlotBadge>) {
        if !self.assets_by_id.contains_key(&asset.id) {
            self.order.push(asset.id.clone());
            self.assets_by_id.insert(asset.id.clone(), asset.clone());
            self.badges_by_id.insert(asset.id.clone(), Vec::new());
        }
        if let Some(badge) = badge {
            let badges = self.badges_by_id.entry(asset.id.clone()).or_default();
            if !badges.contains(&badge) {
                badges.push(badge);
            }
        }
    }

    fn push_lesson(&mut self, lesson: &LessonDetail, badge: Option<PrintBatchSlotBadge>) {
        for asset in &lesson.assets {
            self.push_asset(asset, badge.clone());
        }
        for group in &lesson.asset_groups {
            for asset in &group.assets {
                self.push_asset(asset, badge.clone());
            }
        }
    }

    fn finish(
        mut self,
        title: String,
        subtitle: Option<String>,
    ) -> ResolvedPrintBatch {
        let mut items = Vec::new();
        let mut skipped_items = Vec::new();

        for asset_id in self.order {
            let Some(asset) = self.assets_by_id.remove(&asset_id) else {
                continue;
            };
            let slot_badges = self.badges_by_id.remove(&asset_id).unwrap_or_default();

            let disk_path = asset
                .relative_path
                .as_deref()
                .map(|rel| self.vault.root().join(rel));
            let file_exists = !asset.is_missing
                && disk_path
                    .as_ref()
                    .is_some_and(|path| path.is_file());
            let file_path_str = disk_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned());

            let is_printable_kind = matches!(
                asset.kind,
                AssetKind::Pdf | AssetKind::Image | AssetKind::Office
            );

            if !is_printable_kind {
                let reason = match asset.kind {
                    AssetKind::Text => "Text-only Asset cannot be batch printed.".to_string(),
                    AssetKind::Audio => "Audio Asset cannot be batch printed.".to_string(),
                    AssetKind::Other => {
                        "Unsupported file format cannot be batch printed.".to_string()
                    }
                    AssetKind::Pdf | AssetKind::Image | AssetKind::Office => unreachable!(),
                };
                skipped_items.push(ResolvedPrintBatchSkippedItem {
                    asset_id: asset.id,
                    title: asset.title,
                    filename: asset.filename,
                    kind: asset.kind,
                    file_path: file_path_str,
                    file_exists,
                    reason_kind: ResolvedPrintBatchSkippedReason::NonPrintableKind,
                    reason,
                    slot_badges,
                });
                continue;
            }

            if !file_exists {
                skipped_items.push(ResolvedPrintBatchSkippedItem {
                    asset_id: asset.id,
                    title: asset.title,
                    filename: asset.filename,
                    kind: asset.kind,
                    file_path: file_path_str,
                    file_exists: false,
                    reason_kind: ResolvedPrintBatchSkippedReason::MissingFile,
                    reason: "Asset file is missing from disk.".to_string(),
                    slot_badges,
                });
                continue;
            }

            let resolved_disk_path = disk_path.expect("file_exists guarantees disk_path");
            let estimated_pages = estimate_file_page_count(&resolved_disk_path);

            items.push(ResolvedPrintBatchItem {
                asset_id: asset.id,
                title: asset.title,
                filename: asset.filename,
                kind: asset.kind,
                file_path: resolved_disk_path.to_string_lossy().into_owned(),
                estimated_pages,
                print_profile_id: asset.print_profile_id,
                print_overrides: asset.print_overrides,
                effective_print_settings: asset.effective_print_settings,
                slot_badges,
            });
        }

        ResolvedPrintBatch {
            title,
            subtitle,
            is_day_off: false,
            day_off_reason: None,
            items,
            skipped_items,
        }
    }
}

fn format_slot_time_label(row: &TimetableWeekRow, slot: &TimetableSlot) -> Option<String> {
    if let Some(override_time) = slot
        .time_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(override_time.to_string());
    }
    let start = row.start_time.trim();
    if start.is_empty() {
        return None;
    }
    match row
        .end_time
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(end) => Some(format!("{start}–{end}")),
        None => Some(start.to_string()),
    }
}

fn build_slot_badge(
    row: &TimetableWeekRow,
    slot: &TimetableSlot,
    source_label: Option<String>,
) -> PrintBatchSlotBadge {
    let time_label = format_slot_time_label(row, slot);
    let label = slot
        .effective_label
        .as_deref()
        .or(row.default_label.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| time_label.clone())
        .unwrap_or_else(|| "Slot".to_string());

    PrintBatchSlotBadge {
        label,
        time_label,
        source_label,
    }
}

fn resolve_target_week_and_weekday(
    week_start_date: Option<&str>,
    weekday: Option<u8>,
    date: Option<&str>,
) -> Result<(String, u8, String), VaultError> {
    if let Some(raw_date) = date.map(str::trim).filter(|s| !s.is_empty()) {
        let parsed = NaiveDate::parse_from_str(raw_date, "%Y-%m-%d").map_err(|_| {
            VaultError::Validation(format!(
                "Invalid ISO date '{raw_date}'. Expected YYYY-MM-DD."
            ))
        })?;
        let monday = normalize_week_start_date(raw_date)?;
        let derived_weekday = parsed.weekday().number_from_monday() as u8;
        return Ok((
            format_iso_date(monday),
            derived_weekday,
            format_iso_date(parsed),
        ));
    }

    let Some(raw_week_start) = week_start_date.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(VaultError::Validation(
            "Timetable day print resolution requires either `date` or `weekStartDate` + `weekday`."
                .to_string(),
        ));
    };
    let Some(day_num) = weekday else {
        return Err(VaultError::Validation(
            "Timetable day print resolution requires `weekday` (1..=7) when `weekStartDate` is provided."
                .to_string(),
        ));
    };
    if !(1..=7).contains(&day_num) {
        return Err(VaultError::Validation(format!(
            "Invalid weekday {day_num}. Expected 1 (Monday) through 7 (Sunday)."
        )));
    }

    let monday = normalize_week_start_date(raw_week_start)?;
    let target_date = monday + Duration::days(i64::from(day_num - 1));
    Ok((
        format_iso_date(monday),
        day_num,
        format_iso_date(target_date),
    ))
}

impl Vault {
    pub fn resolve_print_batch(
        &self,
        input: ResolvePrintBatchInput,
    ) -> Result<ResolvedPrintBatch, VaultError> {
        match input {
            ResolvePrintBatchInput::TimetableDay {
                week_start_date,
                weekday,
                date,
            } => self.resolve_timetable_day_print_batch(
                week_start_date.as_deref(),
                weekday,
                date.as_deref(),
            ),
            ResolvePrintBatchInput::Lesson { lesson_id } => {
                self.resolve_lesson_print_batch(&lesson_id)
            }
            ResolvePrintBatchInput::AssetGroup { group_id } => {
                self.resolve_asset_group_print_batch(&group_id)
            }
            ResolvePrintBatchInput::Asset { asset_id } => self.resolve_asset_print_batch(&asset_id),
        }
    }

    pub fn resolve_timetable_day_print_batch(
        &self,
        week_start_date: Option<&str>,
        weekday: Option<u8>,
        date: Option<&str>,
    ) -> Result<ResolvedPrintBatch, VaultError> {
        let (week_start_iso, target_weekday, target_date_iso) =
            resolve_target_week_and_weekday(week_start_date, weekday, date)?;
        let week = self.get_timetable_week(&week_start_iso)?;
        let day_title = format!("{} ({})", weekday_name(target_weekday), target_date_iso);

        let Some(day) = week.days.iter().find(|d| d.weekday == target_weekday) else {
            return Ok(ResolvedPrintBatch {
                title: day_title,
                subtitle: Some(format!("Week of {week_start_iso}")),
                is_day_off: false,
                day_off_reason: None,
                items: Vec::new(),
                skipped_items: Vec::new(),
            });
        };

        if day.is_day_off {
            return Ok(ResolvedPrintBatch {
                title: day_title,
                subtitle: Some(format!("Week of {week_start_iso}")),
                is_day_off: true,
                day_off_reason: day.day_off_reason.clone(),
                items: Vec::new(),
                skipped_items: Vec::new(),
            });
        }

        // Gather all unique scheduled Lesson IDs in active rows for this day.
        let mut seen_lesson_ids = HashSet::new();
        let mut lesson_ids = Vec::new();
        for row in &week.rows {
            if row.is_hidden {
                continue;
            }
            let Some(slot) = row.slots.iter().find(|s| s.weekday == target_weekday) else {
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

        let lessons_by_id: HashMap<String, LessonDetail> = self
            .get_lessons_batch(&lesson_ids, false)?
            .into_iter()
            .map(|detail| (detail.summary.id.clone(), detail))
            .collect();

        let mut collector = BatchCollector::new(self);

        // Chronological walk: row sort_order ASC -> slot item sort_order ASC.
        // Excludes hidden rows and excludes week.unscheduled_items.
        for row in &week.rows {
            if row.is_hidden {
                continue;
            }
            let Some(slot) = row.slots.iter().find(|s| s.weekday == target_weekday) else {
                continue;
            };
            for item in &slot.items {
                match &item.target {
                    TimetableItemTarget::Lesson { lesson, .. } => {
                        if let Some(detail) = lessons_by_id.get(&lesson.id) {
                            let badge =
                                build_slot_badge(row, slot, Some(detail.summary.title.clone()));
                            collector.push_lesson(detail, Some(badge));
                        }
                    }
                    TimetableItemTarget::AssetGroup { group } => {
                        let badge = build_slot_badge(row, slot, Some(group.title.clone()));
                        for asset in &group.assets {
                            collector.push_asset(asset, Some(badge.clone()));
                        }
                    }
                    TimetableItemTarget::Asset { asset } => {
                        let badge = build_slot_badge(row, slot, None);
                        collector.push_asset(asset, Some(badge));
                    }
                }
            }
        }

        Ok(collector.finish(day_title, Some(format!("Week of {week_start_iso}"))))
    }

    pub fn resolve_lesson_print_batch(
        &self,
        lesson_id: &str,
    ) -> Result<ResolvedPrintBatch, VaultError> {
        let detail = self.get_lesson(lesson_id)?;
        let mut collector = BatchCollector::new(self);
        collector.push_lesson(&detail, None);
        Ok(collector.finish(detail.summary.title, Some("Lesson".to_string())))
    }

    pub fn resolve_asset_group_print_batch(
        &self,
        group_id: &str,
    ) -> Result<ResolvedPrintBatch, VaultError> {
        let group = self.get_asset_group(group_id)?;
        let mut collector = BatchCollector::new(self);
        for asset in &group.assets {
            collector.push_asset(asset, None);
        }
        Ok(collector.finish(group.title, Some("Asset Group".to_string())))
    }

    pub fn resolve_asset_print_batch(
        &self,
        asset_id: &str,
    ) -> Result<ResolvedPrintBatch, VaultError> {
        let asset = self.get_asset(asset_id)?;
        let mut collector = BatchCollector::new(self);
        collector.push_asset(&asset, None);
        Ok(collector.finish(asset.title, Some("Asset".to_string())))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use cubby_print::{
        ColorMode, DuplexMode, PaperSize, PaperSource, PrintSettingsPatch, ScalingMode,
    };
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
        CreateLessonInput, CreatePrintProfileInput, CreateTextAssetInput,
        HideTimetableWeekRowInput, ImportFileAssetsInput, SaveScheduleTemplateInput,
        ScheduleTemplateRowInput, ScheduleTemplateSlotInput, SetTimetableDayOffInput,
        TimetableItemKind, UpdateAssetPrintSettingsInput,
    };

    fn write_sample_pdf(dir: &TempDir, name: &str, pages: usize) -> String {
        let path = dir.path().join(name);
        let mut content = String::from("%PDF-1.4\n1 0 obj << /Type /Pages /Count ");
        content.push_str(&pages.to_string());
        content.push_str(" >> endobj\n");
        for i in 0..pages {
            content.push_str(&format!("{} 0 obj << /Type /Page >> endobj\n", i + 2));
        }
        fs::write(&path, content.as_bytes()).expect("write sample pdf");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn resolves_timetable_day_deduplicating_assets_with_slot_badges_and_exclusions() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("PrintBatchVault")).expect("create vault");

        // Configure a 2-row schedule template (Monday..Friday)
        vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5],
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "09:00".to_string(),
                        end_time: Some("10:00".to_string()),
                        default_label: Some("Morning Circle".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 2,
                            label_override: Some("Phonics".to_string()),
                            no_plan_needed: false,
                        }],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "10:30".to_string(),
                        end_time: Some("11:30".to_string()),
                        default_label: Some("Craft".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "13:00".to_string(),
                        end_time: None,
                        default_label: Some("Hidden Row".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("save schedule template");

        // Create a Print Profile and import Assets
        let worksheet_profile = vault
            .create_print_profile(CreatePrintProfileInput {
                name: "Class Worksheet".to_string(),
                paper_size: PaperSize::A4,
                paper_source: PaperSource::Auto,
                copies: 20,
                color_mode: ColorMode::Grayscale,
                duplex_mode: DuplexMode::TwoSidedLongEdge,
                scaling_mode: ScalingMode::ActualSize,
            })
            .expect("create profile");

        let shared_pdf_path = write_sample_pdf(&dir, "shared_sheet.pdf", 2);
        let group_img_path = dir.path().join("poster.png");
        fs::write(&group_img_path, b"png-bytes").expect("write png");
        let office_path = dir.path().join("slides.docx");
        fs::write(&office_path, b"docx-bytes").expect("write docx");
        let audio_path = dir.path().join("song.mp3");
        fs::write(&audio_path, b"mp3-bytes").expect("write mp3");
        let missing_pdf_path = write_sample_pdf(&dir, "missing.pdf", 1);
        let hidden_pdf_path = write_sample_pdf(&dir, "hidden.pdf", 1);
        let tray_pdf_path = write_sample_pdf(&dir, "tray.pdf", 1);

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    shared_pdf_path,
                    group_img_path.to_string_lossy().into_owned(),
                    office_path.to_string_lossy().into_owned(),
                    audio_path.to_string_lossy().into_owned(),
                    missing_pdf_path,
                    hidden_pdf_path,
                    tray_pdf_path,
                ],
                ..Default::default()
            })
            .expect("import file assets");
        let shared_pdf = &imported.assets[0];
        let group_img = &imported.assets[1];
        let office_doc = &imported.assets[2];
        let audio_asset = &imported.assets[3];
        let missing_pdf = &imported.assets[4];
        let hidden_pdf = &imported.assets[5];
        let tray_pdf = &imported.assets[6];

        // Link shared_pdf to Class Worksheet profile with BypassTray override
        vault
            .update_asset_print_settings(UpdateAssetPrintSettingsInput {
                asset_id: shared_pdf.id.clone(),
                print_profile_id: Some(worksheet_profile.id.clone()),
                print_overrides: Some(PrintSettingsPatch {
                    paper_source: Some(PaperSource::BypassTray),
                    ..Default::default()
                }),
            })
            .expect("update asset print settings");

        // Delete missing_pdf's file on disk to simulate a missing Asset
        let missing_disk = vault
            .root()
            .join(missing_pdf.relative_path.as_deref().unwrap());
        fs::remove_file(&missing_disk).expect("remove missing asset file");

        let text_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Circle Time Song Lyrics".to_string(),
                notes_markdown: "Sing loudly".to_string(),
                ..Default::default()
            })
            .expect("create text asset");

        let craft_group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Craft Pack".to_string()),
                asset_ids: vec![group_img.id.clone(), office_doc.id.clone()],
                ..Default::default()
            })
            .expect("create asset group");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Phonics Fun".to_string(),
                ..Default::default()
            })
            .expect("create lesson");
        vault
            .link_assets_to_lesson(
                &lesson.summary.id,
                &[
                    shared_pdf.id.clone(),
                    audio_asset.id.clone(),
                    text_asset.id.clone(),
                ],
            )
            .expect("link assets to lesson");
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[craft_group.id.clone()])
            .expect("link group to lesson");

        // Materialize week 2026-03-09 (Monday) -> Tuesday is 2026-03-10 (weekday 2)
        let week = vault.get_timetable_week("2026-03-09").expect("get week");
        let row1_id = week.rows[0].id.clone();
        let row2_id = week.rows[1].id.clone();
        let row3_id = week.rows[2].id.clone();

        // Slot 1 (Tuesday 09:00 Phonics): Lesson "Phonics Fun"
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row1_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Lesson,
                item_id: lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("schedule lesson in slot 1");

        // Slot 2 (Tuesday 10:30 Craft): direct shared_pdf (duplicate!) + missing_pdf
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row2_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: shared_pdf.id.clone(),
                target_index: None,
            })
            .expect("schedule shared_pdf in slot 2");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row2_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: missing_pdf.id.clone(),
                target_index: None,
            })
            .expect("schedule missing_pdf in slot 2");

        // Slot 3 (Tuesday 13:00 Hidden Row): hidden_pdf, then hide row3
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row3_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::Asset,
                item_id: hidden_pdf.id.clone(),
                target_index: None,
            })
            .expect("schedule hidden_pdf in row 3");
        vault
            .hide_timetable_week_row(HideTimetableWeekRowInput {
                week_start_date: "2026-03-09".to_string(),
                row_id: row3_id,
            })
            .expect("hide row 3");

        // Unscheduled Tray: tray_pdf (must be excluded from Print Day)
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2026-03-09".to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: tray_pdf.id.clone(),
                target_index: None,
            })
            .expect("add tray_pdf to unscheduled tray");

        // Resolve via ISO date ("2026-03-10" == Tuesday of 2026-03-09)
        let batch_by_date = vault
            .resolve_print_batch(ResolvePrintBatchInput::TimetableDay {
                week_start_date: None,
                weekday: None,
                date: Some("2026-03-10".to_string()),
            })
            .expect("resolve by date");

        // Resolve via week_start_date + weekday must yield identical result
        let batch_by_weekday = vault
            .resolve_print_batch(ResolvePrintBatchInput::TimetableDay {
                week_start_date: Some("2026-03-09".to_string()),
                weekday: Some(2),
                date: None,
            })
            .expect("resolve by week_start_date + weekday");
        assert_eq!(batch_by_date, batch_by_weekday);

        assert!(!batch_by_date.is_day_off);
        // Printable order: shared_pdf (deduplicated), group_img, office_doc.
        // Excluded: hidden_pdf (hidden row), tray_pdf (unscheduled tray).
        let printable_ids: Vec<&str> = batch_by_date
            .items
            .iter()
            .map(|i| i.asset_id.as_str())
            .collect();
        assert_eq!(
            printable_ids,
            vec![
                shared_pdf.id.as_str(),
                group_img.id.as_str(),
                office_doc.id.as_str()
            ]
        );

        // shared_pdf carries BOTH Slot badges (Phonics + Craft) and resolved Print Profile + override
        let resolved_shared = &batch_by_date.items[0];
        assert_eq!(resolved_shared.estimated_pages, 2);
        assert_eq!(resolved_shared.effective_print_settings.copies, 20);
        assert_eq!(
            resolved_shared.effective_print_settings.paper_source,
            PaperSource::BypassTray
        );
        assert_eq!(resolved_shared.slot_badges.len(), 2);
        assert_eq!(resolved_shared.slot_badges[0].label, "Phonics");
        assert_eq!(
            resolved_shared.slot_badges[0].source_label.as_deref(),
            Some("Phonics Fun")
        );
        assert_eq!(resolved_shared.slot_badges[1].label, "Craft");
        assert_eq!(resolved_shared.slot_badges[1].source_label, None);

        // Skipped items: audio_asset (exists), text_asset (no file), missing_pdf (missing)
        let skipped_ids: Vec<&str> = batch_by_date
            .skipped_items
            .iter()
            .map(|s| s.asset_id.as_str())
            .collect();
        assert_eq!(
            skipped_ids,
            vec![
                audio_asset.id.as_str(),
                text_asset.id.as_str(),
                missing_pdf.id.as_str()
            ]
        );
        assert!(batch_by_date.skipped_items[0].file_exists);
        assert_eq!(
            batch_by_date.skipped_items[0].reason_kind,
            ResolvedPrintBatchSkippedReason::NonPrintableKind
        );
        assert!(!batch_by_date.skipped_items[1].file_exists);
        assert_eq!(
            batch_by_date.skipped_items[1].reason_kind,
            ResolvedPrintBatchSkippedReason::NonPrintableKind
        );
        assert!(!batch_by_date.skipped_items[2].file_exists);
        assert_eq!(
            batch_by_date.skipped_items[2].reason_kind,
            ResolvedPrintBatchSkippedReason::MissingFile
        );

        // Mark Tuesday as a Day Off -> returns empty items with is_day_off = true
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-09".to_string(),
                weekday: 2,
                is_day_off: true,
                reason: Some("Field Trip".to_string()),
            })
            .expect("mark day off");
        let day_off_batch = vault
            .resolve_timetable_day_print_batch(Some("2026-03-09"), Some(2), None)
            .expect("resolve day off");
        assert!(day_off_batch.is_day_off);
        assert_eq!(day_off_batch.day_off_reason.as_deref(), Some("Field Trip"));
        assert!(day_off_batch.items.is_empty());
        assert!(day_off_batch.skipped_items.is_empty());

        // Lesson, Asset Group, and Asset single-entity resolution
        let lesson_batch = vault
            .resolve_lesson_print_batch(&lesson.summary.id)
            .expect("resolve lesson");
        assert_eq!(lesson_batch.items.len(), 3);
        assert_eq!(lesson_batch.skipped_items.len(), 2);

        let group_batch = vault
            .resolve_asset_group_print_batch(&craft_group.id)
            .expect("resolve group");
        assert_eq!(group_batch.items.len(), 2);
        assert!(group_batch.skipped_items.is_empty());

        let single_batch = vault
            .resolve_asset_print_batch(&shared_pdf.id)
            .expect("resolve single asset");
        assert_eq!(single_batch.items.len(), 1);
        assert_eq!(single_batch.items[0].effective_print_settings.copies, 20);
    }
}
