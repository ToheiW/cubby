use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::vault::print_batch::PrepPrintState;
use crate::vault::timetable::{
    ensure_week_materialized_in_tx, format_iso_date, normalize_week_start_date,
    resolve_week_start_date, weekday_name, TimetableItemKind, TimetableItemTarget, TimetableSlot,
    TimetableWeek, TimetableWeekRow,
};
use crate::vault::{Asset, AssetKind, Vault, VaultError};

pub const PREP_STEP_PRINT: &str = "print";
pub const PREP_STEP_LAMINATE: &str = "laminate";
pub const PREP_STEP_CUT: &str = "cut";
pub const MAX_PREP_STEP_LEN: usize = 80;
pub const MAX_PREP_STEPS_PER_ASSET: usize = 32;
pub const MAX_PREP_BATCH_UPDATES: usize = 200;

pub const fn is_printable_asset_kind(kind: AssetKind) -> bool {
    matches!(kind, AssetKind::Pdf | AssetKind::Image | AssetKind::Office)
}

pub fn normalize_prep_step(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    match collapsed.to_ascii_lowercase().as_str() {
        PREP_STEP_PRINT => Some(PREP_STEP_PRINT.to_string()),
        PREP_STEP_LAMINATE => Some(PREP_STEP_LAMINATE.to_string()),
        PREP_STEP_CUT => Some(PREP_STEP_CUT.to_string()),
        _ => Some(collapsed),
    }
}

pub fn validate_prep_step(raw: &str) -> Result<String, VaultError> {
    let norm = normalize_prep_step(raw)
        .ok_or_else(|| VaultError::Validation("Prep Step cannot be empty.".to_string()))?;
    if norm.chars().count() > MAX_PREP_STEP_LEN {
        return Err(VaultError::Validation(format!(
            "Prep Step cannot exceed {MAX_PREP_STEP_LEN} characters."
        )));
    }
    Ok(norm)
}

pub fn prep_step_label(step: &str) -> String {
    match step {
        PREP_STEP_PRINT => "Print".to_string(),
        PREP_STEP_LAMINATE => "Laminate".to_string(),
        PREP_STEP_CUT => "Cut".to_string(),
        custom => custom.to_string(),
    }
}

pub fn is_built_in_prep_step(step: &str) -> bool {
    matches!(step, PREP_STEP_PRINT | PREP_STEP_LAMINATE | PREP_STEP_CUT)
}

fn canonicalize_step_order(steps: Vec<String>) -> Vec<String> {
    let mut has_print = false;
    let mut has_laminate = false;
    let mut has_cut = false;
    let mut custom = Vec::new();
    for step in steps {
        match step.as_str() {
            PREP_STEP_PRINT => has_print = true,
            PREP_STEP_LAMINATE => has_laminate = true,
            PREP_STEP_CUT => has_cut = true,
            _ => custom.push(step),
        }
    }
    let mut ordered = Vec::with_capacity(custom.len() + 3);
    if has_print {
        ordered.push(PREP_STEP_PRINT.to_string());
    }
    if has_laminate {
        ordered.push(PREP_STEP_LAMINATE.to_string());
    }
    if has_cut {
        ordered.push(PREP_STEP_CUT.to_string());
    }
    ordered.extend(custom);
    ordered
}

pub fn dedup_prep_steps(steps: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in steps {
        let Some(norm) = normalize_prep_step(&raw) else {
            continue;
        };
        let key = norm.to_lowercase();
        if seen.insert(key) {
            out.push(norm);
        }
    }
    canonicalize_step_order(out)
}

fn validate_and_dedup_prep_steps(steps: Vec<String>) -> Result<Vec<String>, VaultError> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in steps {
        let Some(norm) = normalize_prep_step(&raw) else {
            continue;
        };
        if norm.chars().count() > MAX_PREP_STEP_LEN {
            return Err(VaultError::Validation(format!(
                "Prep Step cannot exceed {MAX_PREP_STEP_LEN} characters."
            )));
        }
        let key = norm.to_lowercase();
        if seen.insert(key) {
            out.push(norm);
        }
    }
    let ordered = canonicalize_step_order(out);
    if ordered.len() > MAX_PREP_STEPS_PER_ASSET {
        return Err(VaultError::Validation(format!(
            "An Asset cannot have more than {MAX_PREP_STEPS_PER_ASSET} Prep Steps."
        )));
    }
    Ok(ordered)
}

pub fn resolve_week_start_iso(week_date: Option<&str>) -> Result<String, VaultError> {
    let monday = resolve_week_start_date(week_date)?;
    Ok(format_iso_date(monday))
}

fn contains_step_ci(list: &[String], step: &str) -> bool {
    let target = step.to_lowercase();
    list.iter().any(|existing| existing.to_lowercase() == target)
}

fn remove_step_ci(list: &mut Vec<String>, step: &str) {
    let target = step.to_lowercase();
    list.retain(|existing| existing.to_lowercase() != target);
}

fn add_step_ci(list: &mut Vec<String>, step: &str) {
    if !contains_step_ci(list, step) {
        list.push(step.to_string());
    }
}

pub(super) fn parse_steps_json(raw: Option<&str>) -> Result<Option<Vec<String>>, VaultError> {
    let Some(json) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let parsed: Vec<String> = serde_json::from_str(json)?;
    Ok(Some(dedup_prep_steps(parsed)))
}

pub(super) fn resolve_asset_prep_steps(
    kind: AssetKind,
    prep_steps_json: Option<&str>,
    prep_no_prep_needed: bool,
) -> Result<Vec<String>, VaultError> {
    if prep_no_prep_needed {
        return Ok(Vec::new());
    }
    match parse_steps_json(prep_steps_json)? {
        Some(custom_steps) => Ok(custom_steps),
        None => {
            if is_printable_asset_kind(kind) {
                Ok(vec![PREP_STEP_PRINT.to_string()])
            } else {
                Ok(Vec::new())
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct WeekAssetPrepRecord {
    pub completed_steps: Vec<String>,
    pub extra_steps: Vec<String>,
    pub removed_steps: Vec<String>,
}

/// Input for updating reusable Prep Step configuration and Already Made flag on an Asset.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateAssetPrepConfigInput {
    pub asset_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub prep_steps: Option<Vec<String>>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub reset_prep_steps_to_default: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub prep_no_prep_needed: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub already_made: Option<bool>,
}

/// Input for explicitly setting a Prep Step's completed state for a (Timetable Week, Asset) pair.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SetWeekAssetPrepStepInput {
    pub week_start_date: String,
    pub asset_id: String,
    pub step: String,
    pub completed: bool,
}

/// Input for toggling a Prep Step's completed state for a (Timetable Week, Asset) pair.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ToggleWeekAssetPrepStepInput {
    pub week_start_date: String,
    pub asset_id: String,
    pub step: String,
}

/// Input for adding or removing one-off per-Timetable Week Prep Steps for an Asset.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateWeekAssetPrepStepsInput {
    pub week_start_date: String,
    pub asset_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub add_steps: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub remove_steps: Vec<String>,
}

/// Single item in a transactional batch Prep Step update for a Timetable Week.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct WeekAssetPrepStepUpdate {
    pub asset_id: String,
    pub step: String,
    pub completed: bool,
}

/// Input for transactionally setting multiple Prep Steps on a Timetable Week.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SetWeekAssetPrepStepsBatchInput {
    pub week_start_date: String,
    pub updates: Vec<WeekAssetPrepStepUpdate>,
}

/// Input for marking the `print` Prep Step completed for a batch of Assets on a Timetable Week.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MarkWeekAssetsPrintedInput {
    pub week_start_date: String,
    pub asset_ids: Vec<String>,
}

/// Result of marking `print` Prep Step completed for a batch of Assets, including which Asset IDs were newly marked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MarkWeekAssetsPrintedResult {
    pub checklist: TimetableWeekPrepChecklist,
    pub marked_asset_ids: Vec<String>,
}

/// Effective state of a single Prep Step on a Timetable Week's Prep Checklist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrepStepState {
    pub step: String,
    pub label: String,
    pub is_built_in: bool,
    pub is_week_only: bool,
    pub is_completed: bool,
    pub satisfied_by_already_made: bool,
}

/// Slot or Unscheduled Tray placement referencing a printable Asset on a Timetable Week.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrepChecklistPlacementRef {
    pub placement_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekday: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week_row_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_label: Option<String>,
    pub source_kind: TimetableItemKind,
    pub source_id: String,
    pub source_title: String,
}

/// Deduplicated printable Asset entry on a Timetable Week's Prep Checklist.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrepChecklistAssetItem {
    pub asset_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    pub kind: AssetKind,
    pub is_missing: bool,
    pub already_made: bool,
    pub prep_no_prep_needed: bool,
    pub steps: Vec<PrepStepState>,
    pub removed_default_steps: Vec<String>,
    pub is_ready: bool,
    pub needs_print: bool,
    pub remaining_step_count: usize,
    pub completed_step_count: usize,
    pub total_step_count: usize,
    pub scheduled_weekdays: Vec<u8>,
    pub in_unscheduled_tray: bool,
    pub placements: Vec<PrepChecklistPlacementRef>,
}

/// Day-level Prep Checklist summary for a single weekday on a Timetable Week.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrepChecklistDaySummary {
    pub weekday: u8,
    pub day_name: String,
    pub date: String,
    pub is_day_off: bool,
    pub total_assets: usize,
    pub ready_assets: usize,
    pub remaining_print_count: usize,
    pub remaining_other_prep_count: usize,
    pub remaining_total_count: usize,
    pub is_ready: bool,
    pub asset_ids: Vec<String>,
}

/// Per-placement readiness summary for a Lesson, Asset Group, or Asset chip on the Timetable grid or Unscheduled Tray.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PrepChecklistPlacedItemSummary {
    pub placement_id: String,
    pub item_kind: TimetableItemKind,
    pub item_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekday: Option<u8>,
    pub total_assets: usize,
    pub ready_assets: usize,
    pub remaining_print_count: usize,
    pub remaining_other_prep_count: usize,
    pub remaining_total_count: usize,
    pub all_already_made: bool,
    pub all_no_prep_needed: bool,
    pub is_ready: bool,
    pub asset_ids: Vec<String>,
}

/// Complete Prep Checklist readiness state for a Timetable Week.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeekPrepChecklist {
    pub week_start_date: String,
    pub items: Vec<PrepChecklistAssetItem>,
    pub scheduled_asset_ids: Vec<String>,
    pub unscheduled_asset_ids: Vec<String>,
    pub days: Vec<PrepChecklistDaySummary>,
    pub placed_items: Vec<PrepChecklistPlacedItemSummary>,
    pub total_scheduled_assets: usize,
    pub ready_scheduled_assets: usize,
    pub remaining_scheduled_print_count: usize,
    pub remaining_scheduled_other_prep_count: usize,
    pub remaining_scheduled_total_count: usize,
    pub total_unscheduled_assets: usize,
    pub ready_unscheduled_assets: usize,
    pub remaining_unscheduled_print_count: usize,
    pub remaining_unscheduled_other_prep_count: usize,
    pub remaining_unscheduled_total_count: usize,
    pub total_assets: usize,
    pub ready_assets: usize,
    pub remaining_print_count: usize,
    pub remaining_other_prep_count: usize,
    pub remaining_total_count: usize,
    pub is_week_ready: bool,
}

pub(super) fn compute_effective_week_steps(
    asset: &Asset,
    week_prep: Option<&WeekAssetPrepRecord>,
) -> Vec<PrepStepState> {
    let removed = week_prep.map(|w| w.removed_steps.as_slice()).unwrap_or(&[]);
    let extra = week_prep.map(|w| w.extra_steps.as_slice()).unwrap_or(&[]);
    let completed = week_prep
        .map(|w| w.completed_steps.as_slice())
        .unwrap_or(&[]);

    let mut steps = Vec::new();
    let mut seen_ci = HashSet::new();

    for step in &asset.prep_steps {
        if contains_step_ci(removed, step) {
            continue;
        }
        if seen_ci.insert(step.to_lowercase()) {
            let is_completed = asset.already_made || contains_step_ci(completed, step);
            steps.push(PrepStepState {
                label: prep_step_label(step),
                is_built_in: is_built_in_prep_step(step),
                is_week_only: false,
                is_completed,
                satisfied_by_already_made: asset.already_made,
                step: step.clone(),
            });
        }
    }

    for step in extra {
        if seen_ci.insert(step.to_lowercase()) {
            let is_completed = asset.already_made || contains_step_ci(completed, step);
            steps.push(PrepStepState {
                label: prep_step_label(step),
                is_built_in: is_built_in_prep_step(step),
                is_week_only: true,
                is_completed,
                satisfied_by_already_made: asset.already_made,
                step: step.clone(),
            });
        }
    }

    steps
}

pub(super) fn compute_prep_print_state(
    asset: &Asset,
    week_prep: Option<&WeekAssetPrepRecord>,
) -> PrepPrintState {
    if asset.already_made {
        return PrepPrintState::AlreadyMade;
    }
    let steps = compute_effective_week_steps(asset, week_prep);
    let Some(print_step) = steps.iter().find(|s| s.step == PREP_STEP_PRINT) else {
        return PrepPrintState::NoPrintNeeded;
    };
    if print_step.is_completed {
        PrepPrintState::AlreadyPrinted
    } else {
        PrepPrintState::NeedsPrint
    }
}

fn format_slot_time_label(row: &TimetableWeekRow, slot: &TimetableSlot) -> String {
    if let Some(ref override_time) = slot.time_override {
        let trimmed = override_time.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    match row
        .end_time
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(end) => format!("{}–{end}", row.start_time),
        None => row.start_time.clone(),
    }
}

fn item_remaining_other_prep_count(item: &PrepChecklistAssetItem) -> usize {
    if item.already_made {
        return 0;
    }
    item.steps
        .iter()
        .filter(|s| s.step != PREP_STEP_PRINT && !s.is_completed)
        .count()
}

fn load_week_asset_prep_record_in_tx(
    conn: &rusqlite::Connection,
    week_start_iso: &str,
    asset_id: &str,
) -> Result<WeekAssetPrepRecord, VaultError> {
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT completed_steps_json, extra_steps_json, removed_steps_json
             FROM timetable_week_asset_prep
             WHERE week_start_date = ?1 AND asset_id = ?2",
            params![week_start_iso, asset_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;

    let Some((completed_json, extra_json, removed_json)) = row else {
        return Ok(WeekAssetPrepRecord::default());
    };

    Ok(WeekAssetPrepRecord {
        completed_steps: parse_steps_json(Some(&completed_json))?.unwrap_or_default(),
        extra_steps: parse_steps_json(Some(&extra_json))?.unwrap_or_default(),
        removed_steps: parse_steps_json(Some(&removed_json))?.unwrap_or_default(),
    })
}

fn save_week_asset_prep_record_in_tx(
    tx: &rusqlite::Transaction<'_>,
    week_start_iso: &str,
    asset_id: &str,
    record: &WeekAssetPrepRecord,
    now: &str,
) -> Result<(), VaultError> {
    let completed_json = serde_json::to_string(&record.completed_steps)?;
    let extra_json = serde_json::to_string(&record.extra_steps)?;
    let removed_json = serde_json::to_string(&record.removed_steps)?;

    tx.execute(
        "INSERT INTO timetable_week_asset_prep (
            week_start_date, asset_id, completed_steps_json, extra_steps_json, removed_steps_json, updated_at
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(week_start_date, asset_id) DO UPDATE SET
            completed_steps_json = excluded.completed_steps_json,
            extra_steps_json = excluded.extra_steps_json,
            removed_steps_json = excluded.removed_steps_json,
            updated_at = excluded.updated_at",
        params![
            week_start_iso,
            asset_id,
            completed_json,
            extra_json,
            removed_json,
            now
        ],
    )?;
    Ok(())
}

impl Vault {
    pub(super) fn load_week_asset_prep_map(
        &self,
        week_start_iso: &str,
    ) -> Result<HashMap<String, WeekAssetPrepRecord>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT asset_id, completed_steps_json, extra_steps_json, removed_steps_json
             FROM timetable_week_asset_prep
             WHERE week_start_date = ?1",
        )?;
        let rows = stmt.query_map(params![week_start_iso], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;

        let mut map = HashMap::new();
        for row in rows {
            let (asset_id, completed_json, extra_json, removed_json) = row?;
            map.insert(
                asset_id,
                WeekAssetPrepRecord {
                    completed_steps: parse_steps_json(Some(&completed_json))?.unwrap_or_default(),
                    extra_steps: parse_steps_json(Some(&extra_json))?.unwrap_or_default(),
                    removed_steps: parse_steps_json(Some(&removed_json))?.unwrap_or_default(),
                },
            );
        }
        Ok(map)
    }

    pub fn update_asset_prep_config(
        &mut self,
        input: UpdateAssetPrepConfigInput,
    ) -> Result<Asset, VaultError> {
        let _ = self.get_asset(&input.asset_id)?;

        let (current_steps_json, current_no_prep, current_already_made): (
            Option<String>,
            bool,
            bool,
        ) = self.conn.query_row(
            "SELECT prep_steps_json, prep_no_prep_needed, already_made
             FROM assets
             WHERE id = ?1",
            params![input.asset_id],
            |row| {
                let no_prep: i64 = row.get(1)?;
                let already_made: i64 = row.get(2)?;
                Ok((row.get(0)?, no_prep != 0, already_made != 0))
            },
        )?;

        let mut explicit_steps_provided_non_empty = false;
        let next_steps_json = if input.reset_prep_steps_to_default {
            None
        } else if let Some(raw_steps) = input.prep_steps {
            let normalized = validate_and_dedup_prep_steps(raw_steps)?;
            explicit_steps_provided_non_empty = !normalized.is_empty();
            Some(serde_json::to_string(&normalized)?)
        } else {
            current_steps_json
        };

        let next_no_prep = match input.prep_no_prep_needed {
            Some(v) => v,
            None => {
                if explicit_steps_provided_non_empty || input.reset_prep_steps_to_default {
                    false
                } else {
                    current_no_prep
                }
            }
        };
        let next_already_made = input.already_made.unwrap_or(current_already_made);
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "UPDATE assets
             SET prep_steps_json = ?1,
                 prep_no_prep_needed = ?2,
                 already_made = ?3,
                 updated_at = ?4
             WHERE id = ?5",
            params![
                next_steps_json,
                i64::from(next_no_prep),
                i64::from(next_already_made),
                now,
                input.asset_id
            ],
        )?;

        self.get_asset(&input.asset_id)
    }

    pub fn load_week_prep_print_states(
        &self,
        assets: &[&Asset],
        week_start_date: Option<&str>,
    ) -> Result<HashMap<String, PrepPrintState>, VaultError> {
        let week_prep_map = match week_start_date.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => {
                let week_start_iso = format_iso_date(normalize_week_start_date(raw)?);
                Some(self.load_week_asset_prep_map(&week_start_iso)?)
            }
            None => None,
        };
        let mut states = HashMap::with_capacity(assets.len());
        for asset in assets {
            let week_prep = week_prep_map.as_ref().and_then(|map| map.get(&asset.id));
            states.insert(
                asset.id.clone(),
                compute_prep_print_state(asset, week_prep),
            );
        }
        Ok(states)
    }

    pub fn get_timetable_week_prep_checklist(
        &self,
        week_start_date: Option<&str>,
    ) -> Result<TimetableWeekPrepChecklist, VaultError> {
        let monday = resolve_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let week = self.get_timetable_week(&week_start_iso)?;
        self.build_timetable_week_prep_checklist(&week)
    }

    pub fn build_timetable_week_prep_checklist(
        &self,
        week: &TimetableWeek,
    ) -> Result<TimetableWeekPrepChecklist, VaultError> {
        let week_prep_map = self.load_week_asset_prep_map(&week.week_start_date)?;

        // Gather all unique Lesson IDs referenced in active non-day-off Slots or the Unscheduled Tray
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

        // Accumulate deduplicated printable Assets in chronological order, then Unscheduled Tray
        struct AssetAccum {
            asset: Asset,
            scheduled_weekdays: BTreeSet<u8>,
            in_unscheduled_tray: bool,
            placements: Vec<PrepChecklistPlacementRef>,
        }

        let mut asset_order: Vec<String> = Vec::new();
        let mut asset_accums: HashMap<String, AssetAccum> = HashMap::new();
        let mut scheduled_asset_ids: Vec<String> = Vec::new();
        let mut seen_scheduled_assets: HashSet<String> = HashSet::new();
        let mut unscheduled_asset_ids: Vec<String> = Vec::new();
        let mut seen_unscheduled_assets: HashSet<String> = HashSet::new();
        let mut day_asset_ids: HashMap<u8, Vec<String>> = HashMap::new();
        let mut day_seen_assets: HashMap<u8, HashSet<String>> = HashMap::new();

        struct RawPlacedItem {
            placement_id: String,
            item_kind: TimetableItemKind,
            item_id: String,
            title: String,
            weekday: Option<u8>,
            printable_asset_ids: Vec<String>,
        }
        let mut raw_placed_items: Vec<RawPlacedItem> = Vec::new();

        let record_asset = |asset: &Asset,
                            weekday: Option<u8>,
                            placement_ref: PrepChecklistPlacementRef,
                            asset_order: &mut Vec<String>,
                            asset_accums: &mut HashMap<String, AssetAccum>,
                            scheduled_asset_ids: &mut Vec<String>,
                            seen_scheduled_assets: &mut HashSet<String>,
                            unscheduled_asset_ids: &mut Vec<String>,
                            seen_unscheduled_assets: &mut HashSet<String>,
                            day_asset_ids: &mut HashMap<u8, Vec<String>>,
                            day_seen_assets: &mut HashMap<u8, HashSet<String>>| {
            let entry = match asset_accums.entry(asset.id.clone()) {
                std::collections::hash_map::Entry::Occupied(occ) => occ.into_mut(),
                std::collections::hash_map::Entry::Vacant(vac) => {
                    asset_order.push(asset.id.clone());
                    vac.insert(AssetAccum {
                        asset: asset.clone(),
                        scheduled_weekdays: BTreeSet::new(),
                        in_unscheduled_tray: false,
                        placements: Vec::new(),
                    })
                }
            };
            if let Some(wd) = weekday {
                entry.scheduled_weekdays.insert(wd);
                if seen_scheduled_assets.insert(asset.id.clone()) {
                    scheduled_asset_ids.push(asset.id.clone());
                }
                if day_seen_assets
                    .entry(wd)
                    .or_default()
                    .insert(asset.id.clone())
                {
                    day_asset_ids.entry(wd).or_default().push(asset.id.clone());
                }
            } else {
                entry.in_unscheduled_tray = true;
                if seen_unscheduled_assets.insert(asset.id.clone()) {
                    unscheduled_asset_ids.push(asset.id.clone());
                }
            }
            entry.placements.push(placement_ref);
        };

        // Helper closure to expand a TimetablePlacedItem's printable Assets in stable order
        let expand_printable_assets = |target: &TimetableItemTarget| -> (TimetableItemKind, String, String, Vec<Asset>) {
            match target {
                TimetableItemTarget::Lesson { lesson, .. } => {
                    let mut out = Vec::new();
                    let mut seen = HashSet::new();
                    if let Some(detail) = lessons_by_id.get(lesson.id.as_str()) {
                        for asset in &detail.assets {
                            if is_printable_asset_kind(asset.kind) && seen.insert(asset.id.clone())
                            {
                                out.push(asset.clone());
                            }
                        }
                        for group in &detail.asset_groups {
                            for asset in &group.assets {
                                if is_printable_asset_kind(asset.kind)
                                    && seen.insert(asset.id.clone())
                                {
                                    out.push(asset.clone());
                                }
                            }
                        }
                    }
                    (
                        TimetableItemKind::Lesson,
                        lesson.id.clone(),
                        lesson.title.clone(),
                        out,
                    )
                }
                TimetableItemTarget::AssetGroup { group } => {
                    let mut out = Vec::new();
                    let mut seen = HashSet::new();
                    for asset in &group.assets {
                        if is_printable_asset_kind(asset.kind) && seen.insert(asset.id.clone()) {
                            out.push(asset.clone());
                        }
                    }
                    (
                        TimetableItemKind::AssetGroup,
                        group.id.clone(),
                        group.title.clone(),
                        out,
                    )
                }
                TimetableItemTarget::Asset { asset } => {
                    let out = if is_printable_asset_kind(asset.kind) {
                        vec![asset.clone()]
                    } else {
                        Vec::new()
                    };
                    (
                        TimetableItemKind::Asset,
                        asset.id.clone(),
                        asset.title.clone(),
                        out,
                    )
                }
            }
        };

        // 1. Walk active non-day-off weekdays chronologically
        for day in &week.days {
            if day.is_day_off {
                continue;
            }
            let day_label = weekday_name(day.weekday).to_string();
            for row in &week.rows {
                if row.is_hidden {
                    continue;
                }
                let Some(slot) = row.slots.iter().find(|s| s.weekday == day.weekday) else {
                    continue;
                };
                let time_label = format_slot_time_label(row, slot);
                for placed in &slot.items {
                    let (source_kind, source_id, source_title, printable_assets) =
                        expand_printable_assets(&placed.target);
                    let printable_ids: Vec<String> =
                        printable_assets.iter().map(|a| a.id.clone()).collect();
                    for asset in &printable_assets {
                        record_asset(
                            asset,
                            Some(day.weekday),
                            PrepChecklistPlacementRef {
                                placement_id: placed.id.clone(),
                                weekday: Some(day.weekday),
                                day_name: Some(day_label.clone()),
                                week_row_id: Some(row.id.clone()),
                                time_label: Some(time_label.clone()),
                                slot_label: slot.effective_label.clone(),
                                source_kind,
                                source_id: source_id.clone(),
                                source_title: source_title.clone(),
                            },
                            &mut asset_order,
                            &mut asset_accums,
                            &mut scheduled_asset_ids,
                            &mut seen_scheduled_assets,
                            &mut unscheduled_asset_ids,
                            &mut seen_unscheduled_assets,
                            &mut day_asset_ids,
                            &mut day_seen_assets,
                        );
                    }
                    raw_placed_items.push(RawPlacedItem {
                        placement_id: placed.id.clone(),
                        item_kind: source_kind,
                        item_id: source_id,
                        title: source_title,
                        weekday: Some(day.weekday),
                        printable_asset_ids: printable_ids,
                    });
                }
            }
        }

        // 2. Walk Unscheduled Tray items
        for placed in &week.unscheduled_items {
            let (source_kind, source_id, source_title, printable_assets) =
                expand_printable_assets(&placed.target);
            let printable_ids: Vec<String> =
                printable_assets.iter().map(|a| a.id.clone()).collect();
            for asset in &printable_assets {
                record_asset(
                    asset,
                    None,
                    PrepChecklistPlacementRef {
                        placement_id: placed.id.clone(),
                        weekday: None,
                        day_name: None,
                        week_row_id: None,
                        time_label: None,
                        slot_label: None,
                        source_kind,
                        source_id: source_id.clone(),
                        source_title: source_title.clone(),
                    },
                    &mut asset_order,
                    &mut asset_accums,
                    &mut scheduled_asset_ids,
                    &mut seen_scheduled_assets,
                    &mut unscheduled_asset_ids,
                    &mut seen_unscheduled_assets,
                    &mut day_asset_ids,
                    &mut day_seen_assets,
                );
            }
            raw_placed_items.push(RawPlacedItem {
                placement_id: placed.id.clone(),
                item_kind: source_kind,
                item_id: source_id,
                title: source_title,
                weekday: None,
                printable_asset_ids: printable_ids,
            });
        }

        // 3. Build final PrepChecklistAssetItem entries
        let mut items: Vec<PrepChecklistAssetItem> = Vec::with_capacity(asset_order.len());
        let mut items_by_id: HashMap<String, usize> = HashMap::with_capacity(asset_order.len());

        for asset_id in asset_order {
            let Some(accum) = asset_accums.remove(&asset_id) else {
                continue;
            };
            let week_prep = week_prep_map.get(&asset_id);
            let steps = compute_effective_week_steps(&accum.asset, week_prep);
            let removed_default_steps: Vec<String> = match week_prep {
                Some(wp) if !wp.removed_steps.is_empty() => accum
                    .asset
                    .prep_steps
                    .iter()
                    .filter(|s| contains_step_ci(&wp.removed_steps, s))
                    .cloned()
                    .collect(),
                _ => Vec::new(),
            };
            let total_step_count = steps.len();
            let completed_step_count = steps.iter().filter(|s| s.is_completed).count();

            let (is_ready, needs_print, remaining_step_count) = if accum.asset.already_made {
                (true, false, 0)
            } else {
                let remaining = total_step_count - completed_step_count;
                let needs_print = steps
                    .iter()
                    .any(|s| s.step == PREP_STEP_PRINT && !s.is_completed);
                (remaining == 0, needs_print, remaining)
            };

            let idx = items.len();
            items_by_id.insert(asset_id.clone(), idx);
            items.push(PrepChecklistAssetItem {
                asset_id,
                title: accum.asset.title,
                filename: accum.asset.filename,
                kind: accum.asset.kind,
                is_missing: accum.asset.is_missing,
                already_made: accum.asset.already_made,
                prep_no_prep_needed: accum.asset.prep_no_prep_needed,
                steps,
                removed_default_steps,
                is_ready,
                needs_print,
                remaining_step_count,
                completed_step_count,
                total_step_count,
                scheduled_weekdays: accum.scheduled_weekdays.into_iter().collect(),
                in_unscheduled_tray: accum.in_unscheduled_tray,
                placements: accum.placements,
            });
        }

        // 4. Build per-weekday summaries
        let mut days = Vec::with_capacity(week.days.len());
        for day in &week.days {
            let day_label = weekday_name(day.weekday).to_string();
            if day.is_day_off {
                days.push(PrepChecklistDaySummary {
                    weekday: day.weekday,
                    day_name: day_label,
                    date: day.date.clone(),
                    is_day_off: true,
                    total_assets: 0,
                    ready_assets: 0,
                    remaining_print_count: 0,
                    remaining_other_prep_count: 0,
                    remaining_total_count: 0,
                    is_ready: true,
                    asset_ids: Vec::new(),
                });
                continue;
            }
            let asset_ids = day_asset_ids.remove(&day.weekday).unwrap_or_default();
            let mut ready_assets = 0usize;
            let mut remaining_print_count = 0usize;
            let mut remaining_other_prep_count = 0usize;
            for aid in &asset_ids {
                if let Some(&idx) = items_by_id.get(aid) {
                    let item = &items[idx];
                    if item.is_ready {
                        ready_assets += 1;
                    }
                    if item.needs_print {
                        remaining_print_count += 1;
                    }
                    remaining_other_prep_count += item_remaining_other_prep_count(item);
                }
            }
            let remaining_total_count = remaining_print_count + remaining_other_prep_count;
            days.push(PrepChecklistDaySummary {
                weekday: day.weekday,
                day_name: day_label,
                date: day.date.clone(),
                is_day_off: false,
                total_assets: asset_ids.len(),
                ready_assets,
                remaining_print_count,
                remaining_other_prep_count,
                remaining_total_count,
                is_ready: remaining_total_count == 0,
                asset_ids,
            });
        }

        // 5. Build per-placement chip readiness summaries
        let mut placed_items = Vec::with_capacity(raw_placed_items.len());
        for raw in raw_placed_items {
            let total_assets = raw.printable_asset_ids.len();
            let mut ready_assets = 0usize;
            let mut remaining_print_count = 0usize;
            let mut remaining_other_prep_count = 0usize;
            let mut all_already_made = total_assets > 0;
            let mut all_no_prep_needed = total_assets > 0;

            for aid in &raw.printable_asset_ids {
                if let Some(&idx) = items_by_id.get(aid) {
                    let item = &items[idx];
                    if item.is_ready {
                        ready_assets += 1;
                    }
                    if item.needs_print {
                        remaining_print_count += 1;
                    }
                    remaining_other_prep_count += item_remaining_other_prep_count(item);
                    if !item.already_made {
                        all_already_made = false;
                    }
                    if !(item.prep_no_prep_needed && item.steps.is_empty()) {
                        all_no_prep_needed = false;
                    }
                }
            }
            let remaining_total_count = remaining_print_count + remaining_other_prep_count;
            placed_items.push(PrepChecklistPlacedItemSummary {
                placement_id: raw.placement_id,
                item_kind: raw.item_kind,
                item_id: raw.item_id,
                title: raw.title,
                weekday: raw.weekday,
                total_assets,
                ready_assets,
                remaining_print_count,
                remaining_other_prep_count,
                remaining_total_count,
                all_already_made,
                all_no_prep_needed,
                is_ready: remaining_total_count == 0,
                asset_ids: raw.printable_asset_ids,
            });
        }

        // 6. Compute scheduled, unscheduled, and combined week-wide totals
        let summarize_ids = |ids: &[String]| -> (usize, usize, usize, usize, usize) {
            let total = ids.len();
            let mut ready = 0usize;
            let mut rem_print = 0usize;
            let mut rem_other = 0usize;
            for aid in ids {
                if let Some(&idx) = items_by_id.get(aid) {
                    let item = &items[idx];
                    if item.is_ready {
                        ready += 1;
                    }
                    if item.needs_print {
                        rem_print += 1;
                    }
                    rem_other += item_remaining_other_prep_count(item);
                }
            }
            (total, ready, rem_print, rem_other, rem_print + rem_other)
        };

        let (
            total_scheduled_assets,
            ready_scheduled_assets,
            remaining_scheduled_print_count,
            remaining_scheduled_other_prep_count,
            remaining_scheduled_total_count,
        ) = summarize_ids(&scheduled_asset_ids);

        let (
            total_unscheduled_assets,
            ready_unscheduled_assets,
            remaining_unscheduled_print_count,
            remaining_unscheduled_other_prep_count,
            remaining_unscheduled_total_count,
        ) = summarize_ids(&unscheduled_asset_ids);

        let all_ids: Vec<String> = items.iter().map(|i| i.asset_id.clone()).collect();
        let (
            total_assets,
            ready_assets,
            remaining_print_count,
            remaining_other_prep_count,
            remaining_total_count,
        ) = summarize_ids(&all_ids);

        Ok(TimetableWeekPrepChecklist {
            week_start_date: week.week_start_date.clone(),
            items,
            scheduled_asset_ids,
            unscheduled_asset_ids,
            days,
            placed_items,
            total_scheduled_assets,
            ready_scheduled_assets,
            remaining_scheduled_print_count,
            remaining_scheduled_other_prep_count,
            remaining_scheduled_total_count,
            total_unscheduled_assets,
            ready_unscheduled_assets,
            remaining_unscheduled_print_count,
            remaining_unscheduled_other_prep_count,
            remaining_unscheduled_total_count,
            total_assets,
            ready_assets,
            remaining_print_count,
            remaining_other_prep_count,
            remaining_total_count,
            is_week_ready: remaining_total_count == 0,
        })
    }

    pub fn set_week_asset_prep_step(
        &mut self,
        input: SetWeekAssetPrepStepInput,
    ) -> Result<TimetableWeekPrepChecklist, VaultError> {
        let update = WeekAssetPrepStepUpdate {
            asset_id: input.asset_id,
            step: input.step,
            completed: input.completed,
        };
        self.set_week_asset_prep_steps_batch(&input.week_start_date, &[update])
    }

    pub fn set_week_asset_prep_steps_batch(
        &mut self,
        week_start_date: &str,
        updates: &[WeekAssetPrepStepUpdate],
    ) -> Result<TimetableWeekPrepChecklist, VaultError> {
        if updates.len() > MAX_PREP_BATCH_UPDATES {
            return Err(VaultError::Validation(format!(
                "Cannot update more than {MAX_PREP_BATCH_UPDATES} Prep Steps in a single batch."
            )));
        }
        let monday = normalize_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);

        if updates.is_empty() {
            return self.get_timetable_week_prep_checklist(Some(&week_start_iso));
        }

        // Validate all entries upfront before any SQLite writes
        let mut normalized_updates = Vec::with_capacity(updates.len());
        let mut unique_asset_ids = Vec::new();
        let mut seen_asset_ids = HashSet::new();
        for update in updates {
            let asset_id = update.asset_id.trim();
            if asset_id.is_empty() {
                return Err(VaultError::Validation(
                    "Asset ID cannot be empty.".to_string(),
                ));
            }
            let step = validate_prep_step(&update.step)?;
            if seen_asset_ids.insert(asset_id.to_string()) {
                unique_asset_ids.push(asset_id.to_string());
            }
            normalized_updates.push((asset_id.to_string(), step, update.completed));
        }

        let existing_assets = self.get_assets_by_ids(&unique_asset_ids)?;
        for asset_id in &unique_asset_ids {
            if !existing_assets.contains_key(asset_id) {
                return Err(VaultError::NotFound(format!(
                    "Asset not found: {asset_id}"
                )));
            }
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        let mut materialized = false;
        let mut records_cache: HashMap<String, (WeekAssetPrepRecord, WeekAssetPrepRecord)> =
            HashMap::new();

        for (asset_id, step, completed) in normalized_updates {
            let (_, current) = match records_cache.entry(asset_id.clone()) {
                std::collections::hash_map::Entry::Occupied(occ) => occ.into_mut(),
                std::collections::hash_map::Entry::Vacant(vac) => {
                    let loaded =
                        load_week_asset_prep_record_in_tx(&tx, &week_start_iso, &asset_id)?;
                    vac.insert((loaded.clone(), loaded))
                }
            };
            if completed {
                add_step_ci(&mut current.completed_steps, &step);
            } else {
                remove_step_ci(&mut current.completed_steps, &step);
            }
        }

        for (asset_id, (original, updated)) in records_cache {
            if updated != original {
                if !materialized {
                    ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
                    materialized = true;
                }
                save_week_asset_prep_record_in_tx(&tx, &week_start_iso, &asset_id, &updated, &now)?;
            }
        }

        tx.commit()?;
        self.get_timetable_week_prep_checklist(Some(&week_start_iso))
    }

    pub fn toggle_week_asset_prep_step(
        &mut self,
        input: ToggleWeekAssetPrepStepInput,
    ) -> Result<TimetableWeekPrepChecklist, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let step = validate_prep_step(&input.step)?;
        let _ = self.get_asset(&input.asset_id)?;

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
        let mut record =
            load_week_asset_prep_record_in_tx(&tx, &week_start_iso, &input.asset_id)?;
        if contains_step_ci(&record.completed_steps, &step) {
            remove_step_ci(&mut record.completed_steps, &step);
        } else {
            add_step_ci(&mut record.completed_steps, &step);
        }
        save_week_asset_prep_record_in_tx(&tx, &week_start_iso, &input.asset_id, &record, &now)?;
        tx.commit()?;

        self.get_timetable_week_prep_checklist(Some(&week_start_iso))
    }

    pub fn update_week_asset_prep_steps(
        &mut self,
        input: UpdateWeekAssetPrepStepsInput,
    ) -> Result<TimetableWeekPrepChecklist, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let asset = self.get_asset(&input.asset_id)?;

        let add_steps = validate_and_dedup_prep_steps(input.add_steps)?;
        let remove_steps = validate_and_dedup_prep_steps(input.remove_steps)?;
        if add_steps.is_empty() && remove_steps.is_empty() {
            return self.get_timetable_week_prep_checklist(Some(&week_start_iso));
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        let original = load_week_asset_prep_record_in_tx(&tx, &week_start_iso, &input.asset_id)?;
        let mut record = original.clone();

        for step in &add_steps {
            remove_step_ci(&mut record.removed_steps, step);
            if !contains_step_ci(&asset.prep_steps, step) {
                add_step_ci(&mut record.extra_steps, step);
            }
        }

        for step in &remove_steps {
            remove_step_ci(&mut record.extra_steps, step);
            if contains_step_ci(&asset.prep_steps, step) {
                add_step_ci(&mut record.removed_steps, step);
            }
        }

        let effective_count = compute_effective_week_steps(&asset, Some(&record)).len();
        if effective_count > MAX_PREP_STEPS_PER_ASSET {
            return Err(VaultError::Validation(format!(
                "An Asset cannot have more than {MAX_PREP_STEPS_PER_ASSET} Prep Steps."
            )));
        }

        if record != original {
            ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
            save_week_asset_prep_record_in_tx(
                &tx,
                &week_start_iso,
                &input.asset_id,
                &record,
                &now,
            )?;
        }
        tx.commit()?;

        self.get_timetable_week_prep_checklist(Some(&week_start_iso))
    }

    pub fn mark_week_assets_printed(
        &mut self,
        input: MarkWeekAssetsPrintedInput,
    ) -> Result<TimetableWeekPrepChecklist, VaultError> {
        self.mark_week_assets_printed_with_report(input)
            .map(|result| result.checklist)
    }

    pub fn mark_week_assets_printed_with_report(
        &mut self,
        input: MarkWeekAssetsPrintedInput,
    ) -> Result<MarkWeekAssetsPrintedResult, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);

        let mut unique_ids = Vec::new();
        let mut seen = HashSet::new();
        for raw_id in input.asset_ids {
            let trimmed = raw_id.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                unique_ids.push(trimmed.to_string());
            }
        }

        if unique_ids.is_empty() {
            return Ok(MarkWeekAssetsPrintedResult {
                checklist: self.get_timetable_week_prep_checklist(Some(&week_start_iso))?,
                marked_asset_ids: Vec::new(),
            });
        }

        let assets_by_id = self.get_assets_by_ids(&unique_ids)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        let mut materialized = false;
        let mut marked_asset_ids = Vec::new();

        for asset_id in &unique_ids {
            let Some(asset) = assets_by_id.get(asset_id) else {
                continue;
            };
            if asset.already_made {
                continue;
            }
            let mut record = load_week_asset_prep_record_in_tx(&tx, &week_start_iso, asset_id)?;
            let effective_steps = compute_effective_week_steps(asset, Some(&record));
            if !effective_steps.iter().any(|s| s.step == PREP_STEP_PRINT) {
                continue;
            }
            if !contains_step_ci(&record.completed_steps, PREP_STEP_PRINT) {
                if !materialized {
                    ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
                    materialized = true;
                }
                add_step_ci(&mut record.completed_steps, PREP_STEP_PRINT);
                save_week_asset_prep_record_in_tx(&tx, &week_start_iso, asset_id, &record, &now)?;
                marked_asset_ids.push(asset_id.clone());
            }
        }

        tx.commit()?;
        let checklist = self.get_timetable_week_prep_checklist(Some(&week_start_iso))?;
        Ok(MarkWeekAssetsPrintedResult {
            checklist,
            marked_asset_ids,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rusqlite::Connection;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
        CreateLessonInput, CreateTextAssetInput, HideTimetableWeekRowInput, ImportFileAssetsInput,
        MoveTimetableItemInput, NavSelection, SaveScheduleTemplateInput, ScheduleTemplateRowInput,
        SetTimetableDayOffInput, TimetablePlacementDestination, VaultSnapshotInput,
        VAULT_ASSETS_DIRNAME, VAULT_DB_FILENAME,
    };

    fn seed_two_row_template(vault: &mut Vault) {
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
                        default_label: Some("Craft".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("save template");
    }

    #[test]
    fn migrates_v6_vault_to_v7_prep_checklist_idempotently() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("LegacyV6Vault");
        fs::create_dir_all(vault_root.join(VAULT_ASSETS_DIRNAME).join("a_pdf")).expect("pdf dir");
        fs::write(
            vault_root
                .join(VAULT_ASSETS_DIRNAME)
                .join("a_pdf")
                .join("sheet.pdf"),
            b"%PDF-1.4 sheet",
        )
        .expect("write pdf");
        let db_path = vault_root.join(VAULT_DB_FILENAME);

        {
            let conn = Connection::open(&db_path).expect("open raw v6");
            conn.pragma_update(None, "foreign_keys", "OFF")
                .expect("fk off");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("schema_migrations");
            conn.execute_batch(include_str!("migrations/0001_initial.sql"))
                .expect("v1");
            conn.execute_batch(include_str!("migrations/0002_reusable_assets.sql"))
                .expect("v2");
            conn.execute_batch(include_str!("migrations/0003_asset_groups.sql"))
                .expect("v3");
            conn.execute_batch(include_str!("migrations/0004_office_asset_kind.sql"))
                .expect("v4");
            conn.execute_batch(include_str!("migrations/0005_weekly_timetable.sql"))
                .expect("v5");
            conn.execute_batch(include_str!("migrations/0006_print_profiles.sql"))
                .expect("v6");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at)
                 VALUES (1, '2026-01-01T00:00:00Z'),
                        (2, '2026-01-02T00:00:00Z'),
                        (3, '2026-01-03T00:00:00Z'),
                        (4, '2026-01-04T00:00:00Z'),
                        (5, '2026-01-05T00:00:00Z'),
                        (6, '2026-01-06T00:00:00Z')",
                [],
            )
            .expect("record v1..v6");
            conn.pragma_update(None, "foreign_keys", "ON")
                .expect("fk on");

            conn.execute(
                "INSERT INTO assets (id, title, notes_markdown, filename, relative_path, mime_type, kind, size_bytes, created_at, updated_at)
                 VALUES ('a_pdf', 'Weather Sheet', '', 'sheet.pdf', 'assets/a_pdf/sheet.pdf', 'application/pdf', 'pdf', 14, '2026-01-06T00:00:00Z', '2026-01-06T00:00:00Z'),
                        ('a_txt', 'Circle Chant', 'Sing loud', NULL, NULL, 'text/markdown', 'text', 0, '2026-01-06T00:00:00Z', '2026-01-06T00:00:00Z')",
                [],
            )
            .expect("insert v6 assets");
        }

        let vault = Vault::open(&vault_root).expect("open and migrate v6 -> v7");
        let version = vault.migration_version().expect("version");
        assert!(version >= 7);
        assert!(vault.foreign_keys_enabled().expect("fk enabled"));

        let pdf = vault.get_asset("a_pdf").expect("get pdf");
        assert_eq!(pdf.prep_steps, vec!["print".to_string()]);
        assert!(!pdf.prep_no_prep_needed);
        assert!(!pdf.already_made);
        assert!(pdf.prep_applies_by_default);

        let txt = vault.get_asset("a_txt").expect("get txt");
        assert!(txt.prep_steps.is_empty());
        assert!(!txt.prep_no_prep_needed);
        assert!(!txt.already_made);
        assert!(!txt.prep_applies_by_default);

        drop(vault);
        let reopened = Vault::open(&vault_root).expect("reopen v7");
        assert_eq!(reopened.migration_version().expect("version"), version);
    }

    #[test]
    fn asset_prep_config_normalizes_steps_preserves_completed_steps_and_never_auto_flips_already_made() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("PrepConfigVault")).expect("create vault");
        seed_two_row_template(&mut vault);

        let pdf_path = dir.path().join("flashcards.pdf");
        fs::write(&pdf_path, b"%PDF-1.4 cards").unwrap();
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_path.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import");
        let asset = &imported.assets[0];
        assert_eq!(asset.prep_steps, vec!["print".to_string()]);

        let week_start = "2026-03-09";
        let week = vault.get_timetable_week(week_start).unwrap();
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: week.rows[0].id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .unwrap();

        // Mark Print completed on week 2026-03-09
        let checklist = vault
            .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                week_start_date: week_start.to_string(),
                asset_id: asset.id.clone(),
                step: "Print".to_string(),
                completed: true,
            })
            .expect("set print completed");
        assert!(checklist.is_week_ready);
        assert_eq!(checklist.items.len(), 1);
        assert!(checklist.items[0].is_ready);
        // Already Made must NEVER auto-flip!
        let reloaded = vault.get_asset(&asset.id).unwrap();
        assert!(!reloaded.already_made);

        // Add Laminate, Cut, and custom step with duplicates/mixed case to the Asset
        let updated = vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                prep_steps: Some(vec![
                    "PRINT".to_string(),
                    "  Laminate ".to_string(),
                    "cut".to_string(),
                    "laminate".to_string(),
                    "  Ring bind  ".to_string(),
                    "   ".to_string(),
                ]),
                ..Default::default()
            })
            .expect("update prep config");
        assert_eq!(
            updated.prep_steps,
            vec!["print", "laminate", "cut", "Ring bind"]
        );

        // Existing completed "print" step stays completed, while new steps show as remaining!
        let after_add = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .expect("checklist after add");
        let item = &after_add.items[0];
        assert!(!item.is_ready);
        assert!(!item.needs_print);
        assert_eq!(item.completed_step_count, 1);
        assert_eq!(item.remaining_step_count, 3);
        assert!(item.steps[0].is_completed);
        assert!(!item.steps[1].is_completed);
        assert!(!item.steps[2].is_completed);
        assert!(!item.steps[3].is_completed);

        // Opt-out as no-prep-needed -> empty steps, ready
        let no_prep = vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                prep_no_prep_needed: Some(true),
                ..Default::default()
            })
            .expect("set no prep");
        assert!(no_prep.prep_no_prep_needed);
        assert!(no_prep.prep_steps.is_empty());

        let checklist_no_prep = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .unwrap();
        assert!(checklist_no_prep.items[0].is_ready);
        assert!(!checklist_no_prep.items[0].needs_print);

        // Reset to default restores ["print"] and clears prep_no_prep_needed
        let reset = vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                reset_prep_steps_to_default: true,
                ..Default::default()
            })
            .expect("reset");
        assert!(!reset.prep_no_prep_needed);
        assert_eq!(reset.prep_steps, vec!["print"]);
    }

    #[test]
    fn weekly_prep_checklist_dedups_skips_day_off_tracks_tray_and_does_not_copy_across_weeks() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("WeeklyPrepVault")).expect("create vault");
        seed_two_row_template(&mut vault);

        let pdf_ws = dir.path().join("worksheet.pdf");
        let img_cards = dir.path().join("flashcards.png");
        let docx_dayoff = dir.path().join("dayoff.docx");
        let pdf_tray = dir.path().join("tray_sheet.pdf");
        let pdf_hidden = dir.path().join("hidden.pdf");
        fs::write(&pdf_ws, b"%PDF-1.4 ws").unwrap();
        fs::write(&img_cards, b"png-cards").unwrap();
        fs::write(&docx_dayoff, b"docx").unwrap();
        fs::write(&pdf_tray, b"%PDF-1.4 tray").unwrap();
        fs::write(&pdf_hidden, b"%PDF-1.4 hidden").unwrap();

        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    pdf_ws.to_string_lossy().into_owned(),
                    img_cards.to_string_lossy().into_owned(),
                    docx_dayoff.to_string_lossy().into_owned(),
                    pdf_tray.to_string_lossy().into_owned(),
                    pdf_hidden.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .expect("import");
        let a_ws = &imported.assets[0];
        let a_cards = &imported.assets[1];
        let a_dayoff = &imported.assets[2];
        let a_tray = &imported.assets[3];
        let a_hidden = &imported.assets[4];

        let a_text = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Morning Song".to_string(),
                notes_markdown: "Lyrics".to_string(),
                ..Default::default()
            })
            .expect("text asset");

        // Mark flashcards as Already Made with [print, laminate, cut]
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: a_cards.id.clone(),
                prep_steps: Some(vec!["print".into(), "laminate".into(), "cut".into()]),
                already_made: Some(true),
                ..Default::default()
            })
            .unwrap();

        // Give worksheet [print, cut]
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: a_ws.id.clone(),
                prep_steps: Some(vec!["print".into(), "cut".into()]),
                ..Default::default()
            })
            .unwrap();

        // Group containing a_cards + a_text; Lesson containing a_ws + group
        let group = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Cards Kit".to_string()),
                asset_ids: vec![a_cards.id.clone(), a_text.id.clone()],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .unwrap();
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Weather Intro".to_string(),
                theme_ids: vec![],
            })
            .unwrap();
        vault
            .link_assets_to_lesson(&lesson.summary.id, &[a_ws.id.clone()])
            .unwrap();
        vault
            .link_asset_groups_to_lesson(&lesson.summary.id, &[group.id.clone()])
            .unwrap();

        let week_start = "2026-03-09";
        let week = vault.get_timetable_week(week_start).unwrap();
        let row0 = week.rows[0].id.clone();
        let row1 = week.rows[1].id.clone();

        // Monday Row 0: lesson (a_ws + a_cards + a_text)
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
        // Wednesday Row 0: direct a_ws again (must dedup across Mon + Wed!)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row0.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::Asset,
                item_id: a_ws.id.clone(),
                target_index: None,
            })
            .unwrap();
        // Tuesday Row 0: a_dayoff, then mark Tuesday as Day Off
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
        // Row 1 Monday: a_hidden, then hide Row 1
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: row1.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: a_hidden.id.clone(),
                target_index: None,
            })
            .unwrap();
        vault
            .hide_timetable_week_row(HideTimetableWeekRowInput {
                week_start_date: week_start.to_string(),
                row_id: row1,
            })
            .unwrap();
        // Unscheduled Tray: a_tray
        let week_with_tray = vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: week_start.to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: a_tray.id.clone(),
                target_index: None,
            })
            .unwrap();
        let tray_placement_id = week_with_tray.unscheduled_items[0].id.clone();

        let checklist = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .expect("checklist");

        // Only a_ws, a_cards, a_tray appear (no a_text, no a_dayoff, no a_hidden)
        let item_ids: Vec<&str> = checklist.items.iter().map(|i| i.asset_id.as_str()).collect();
        assert_eq!(
            item_ids,
            vec![a_ws.id.as_str(), a_cards.id.as_str(), a_tray.id.as_str()]
        );

        // a_ws is deduplicated across Monday and Wednesday
        let ws_item = &checklist.items[0];
        assert_eq!(ws_item.scheduled_weekdays, vec![1, 3]);
        assert!(!ws_item.in_unscheduled_tray);
        assert_eq!(ws_item.placements.len(), 2);
        assert!(ws_item.needs_print);
        assert_eq!(ws_item.remaining_step_count, 2);

        // a_cards is Already Made -> ready with 0 remaining
        let cards_item = &checklist.items[1];
        assert!(cards_item.already_made);
        assert!(cards_item.is_ready);
        assert!(!cards_item.needs_print);
        assert_eq!(cards_item.remaining_step_count, 0);

        // Day summaries: Monday has 2 assets (1 ready, 1 needs print + 1 cut), Tuesday (Day Off) has 0
        let mon = checklist.days.iter().find(|d| d.weekday == 1).unwrap();
        assert_eq!(mon.total_assets, 2);
        assert_eq!(mon.ready_assets, 1);
        assert_eq!(mon.remaining_print_count, 1);
        assert_eq!(mon.remaining_other_prep_count, 1);
        assert_eq!(mon.remaining_total_count, 2);
        assert!(!mon.is_ready);

        let tue = checklist.days.iter().find(|d| d.weekday == 2).unwrap();
        assert!(tue.is_day_off);
        assert_eq!(tue.total_assets, 0);
        assert_eq!(tue.remaining_total_count, 0);
        assert!(tue.is_ready);

        // Placed item summary for Monday Lesson chip
        let lesson_chip = checklist
            .placed_items
            .iter()
            .find(|p| p.item_kind == TimetableItemKind::Lesson)
            .unwrap();
        assert_eq!(lesson_chip.total_assets, 2);
        assert_eq!(lesson_chip.ready_assets, 1);
        assert_eq!(lesson_chip.remaining_print_count, 1);
        assert_eq!(lesson_chip.remaining_other_prep_count, 1);
        assert!(!lesson_chip.is_ready);

        // Check off a_tray while in Unscheduled Tray, then move it to Thursday Slot -> progress preserved!
        let after_tray_check = vault
            .toggle_week_asset_prep_step(ToggleWeekAssetPrepStepInput {
                week_start_date: week_start.to_string(),
                asset_id: a_tray.id.clone(),
                step: "print".to_string(),
            })
            .unwrap();
        let tray_item = after_tray_check
            .items
            .iter()
            .find(|i| i.asset_id == a_tray.id)
            .unwrap();
        assert!(tray_item.is_ready);
        assert!(tray_item.in_unscheduled_tray);

        vault
            .move_timetable_item(MoveTimetableItemInput {
                placement_id: tray_placement_id,
                destination: TimetablePlacementDestination::Slot {
                    week_row_id: row0.clone(),
                    weekday: 4,
                },
                target_index: None,
            })
            .unwrap();

        let after_move = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .unwrap();
        let moved_item = after_move
            .items
            .iter()
            .find(|i| i.asset_id == a_tray.id)
            .unwrap();
        assert!(moved_item.is_ready, "drag from tray into Slot must preserve completion");
        assert_eq!(moved_item.scheduled_weekdays, vec![4]);
        assert!(!moved_item.in_unscheduled_tray);

        // One-off week-only Prep Step add/remove does not affect Asset defaults
        let after_week_override = vault
            .update_week_asset_prep_steps(UpdateWeekAssetPrepStepsInput {
                week_start_date: week_start.to_string(),
                asset_id: a_ws.id.clone(),
                add_steps: vec!["Staple packets".to_string()],
                remove_steps: vec!["cut".to_string()],
            })
            .unwrap();
        let ws_overridden = after_week_override
            .items
            .iter()
            .find(|i| i.asset_id == a_ws.id)
            .unwrap();
        assert_eq!(
            ws_overridden
                .steps
                .iter()
                .map(|s| (s.step.as_str(), s.is_week_only))
                .collect::<Vec<_>>(),
            vec![("print", false), ("Staple packets", true)]
        );
        assert_eq!(vault.get_asset(&a_ws.id).unwrap().prep_steps, vec!["print", "cut"]);

        // mark_week_assets_printed marks print on a_ws, skips already_made a_cards
        let after_batch_print = vault
            .mark_week_assets_printed(MarkWeekAssetsPrintedInput {
                week_start_date: week_start.to_string(),
                asset_ids: vec![a_ws.id.clone(), a_cards.id.clone()],
            })
            .unwrap();
        let ws_printed = after_batch_print
            .items
            .iter()
            .find(|i| i.asset_id == a_ws.id)
            .unwrap();
        assert!(!ws_printed.needs_print);
        assert_eq!(ws_printed.remaining_step_count, 1); // Staple packets remains

        // Copy week 2026-03-09 -> 2026-03-16: prep completion & overrides are NOT copied, only Already Made stays ready
        vault
            .copy_timetable_week(week_start, "2026-03-16")
            .expect("copy week");
        let next_week_checklist = vault
            .get_timetable_week_prep_checklist(Some("2026-03-16"))
            .unwrap();
        let next_ws = next_week_checklist
            .items
            .iter()
            .find(|i| i.asset_id == a_ws.id)
            .unwrap();
        assert!(next_ws.needs_print, "copied week must start fresh");
        assert_eq!(next_ws.remaining_step_count, 2); // Asset defaults [print, cut], not Staple packets
        let next_cards = next_week_checklist
            .items
            .iter()
            .find(|i| i.asset_id == a_cards.id)
            .unwrap();
        assert!(next_cards.is_ready, "Already Made remains ready across future weeks");

        // VaultSnapshot includes live prep_checklist when viewing Timetable
        let snapshot = vault
            .get_vault_snapshot(VaultSnapshotInput {
                nav_selection: NavSelection::Timetable,
                timetable_week_start: Some("2026-03-16".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            snapshot.timetable.unwrap().prep_checklist,
            next_week_checklist
        );
    }

    #[test]
    fn toggling_prep_on_untouched_week_materializes_week_with_fk_integrity() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("UntouchedWeekPrepVault")).expect("vault");

        let pdf_path = dir.path().join("sheet.pdf");
        fs::write(&pdf_path, b"%PDF-1.4").unwrap();
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_path.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .unwrap();
        let asset_id = imported.assets[0].id.clone();

        // Week 2026-04-06 has never been touched; normalize_week_start_date normalizes Wednesday 2026-04-08 -> 2026-04-06
        let checklist = vault
            .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                week_start_date: "2026-04-08".to_string(),
                asset_id,
                step: "print".to_string(),
                completed: true,
            })
            .expect("toggle on untouched week must materialize cleanly");
        assert_eq!(checklist.week_start_date, "2026-04-06");
        let week = vault.get_timetable_week("2026-04-06").unwrap();
        assert!(week.is_materialized);
    }

    #[test]
    fn already_made_projects_completed_steps_and_clearing_restores_prior_week_checkmarks() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("AlreadyMadeRestoreVault")).expect("vault");
        seed_two_row_template(&mut vault);

        let pdf = dir.path().join("cards.pdf");
        fs::write(&pdf, b"%PDF-1.4 cards").unwrap();
        let asset = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .unwrap()
            .assets
            .remove(0);

        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                prep_steps: Some(vec!["print".into(), "laminate".into(), "cut".into()]),
                ..Default::default()
            })
            .unwrap();

        let week_start = "2026-03-09";
        let week = vault.get_timetable_week(week_start).unwrap();
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: week.rows[0].id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .unwrap();

        // Check off only "print" for this week
        vault
            .set_week_asset_prep_step(SetWeekAssetPrepStepInput {
                week_start_date: week_start.to_string(),
                asset_id: asset.id.clone(),
                step: "print".to_string(),
                completed: true,
            })
            .unwrap();

        // Flip Already Made ON -> all steps project is_completed = true, satisfied_by_already_made = true
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                already_made: Some(true),
                ..Default::default()
            })
            .unwrap();

        let made_checklist = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .unwrap();
        let made_item = &made_checklist.items[0];
        assert!(made_item.already_made);
        assert!(made_item.is_ready);
        assert_eq!(made_item.total_step_count, 3);
        assert_eq!(made_item.completed_step_count, 3);
        assert_eq!(made_item.remaining_step_count, 0);
        assert!(made_item
            .steps
            .iter()
            .all(|s| s.is_completed && s.satisfied_by_already_made));

        // Flip Already Made OFF -> raw week checkmarks ("print" only) are restored!
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                already_made: Some(false),
                ..Default::default()
            })
            .unwrap();

        let restored = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .unwrap();
        let restored_item = &restored.items[0];
        assert!(!restored_item.already_made);
        assert!(!restored_item.is_ready);
        assert_eq!(restored_item.completed_step_count, 1);
        assert_eq!(restored_item.remaining_step_count, 2);
        assert!(restored_item.steps[0].is_completed && !restored_item.steps[0].satisfied_by_already_made);
        assert!(!restored_item.steps[1].is_completed);
        assert!(!restored_item.steps[2].is_completed);
    }

    #[test]
    fn enforces_canonical_ordering_whitespace_collapse_limits_removed_default_steps_and_lazy_materialization() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("ValidationPrepVault")).expect("vault");
        seed_two_row_template(&mut vault);

        let pdf = dir.path().join("craft.pdf");
        fs::write(&pdf, b"%PDF-1.4 craft").unwrap();
        let asset = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .unwrap()
            .assets
            .remove(0);

        // Whitespace collapsing + canonical built-in ordering (print, laminate, cut before custom)
        let updated = vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                prep_steps: Some(vec![
                    "Hole   punch".to_string(),
                    "cut".to_string(),
                    "  hole punch ".to_string(),
                    "Laminate".to_string(),
                    "PRINT".to_string(),
                    "Fold in  half".to_string(),
                ]),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            updated.prep_steps,
            vec!["print", "laminate", "cut", "Hole punch", "Fold in half"]
        );

        // Exceeding MAX_PREP_STEP_LEN (80 chars) is rejected
        let too_long = "x".repeat(MAX_PREP_STEP_LEN + 1);
        assert!(matches!(
            vault.update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                prep_steps: Some(vec![too_long]),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Exceeding MAX_PREP_STEPS_PER_ASSET (32) is rejected
        let too_many: Vec<String> = (0..=MAX_PREP_STEPS_PER_ASSET)
            .map(|i| format!("Step {i}"))
            .collect();
        assert!(matches!(
            vault.update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                prep_steps: Some(too_many),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Untouched week stays unmaterialized on no-op update_week_asset_prep_steps and no-op mark_week_assets_printed
        let untouched_week = "2026-05-04";
        vault
            .update_week_asset_prep_steps(UpdateWeekAssetPrepStepsInput {
                week_start_date: untouched_week.to_string(),
                asset_id: asset.id.clone(),
                add_steps: vec!["   ".to_string()],
                remove_steps: vec![],
            })
            .unwrap();
        assert!(!vault.get_timetable_week(untouched_week).unwrap().is_materialized);

        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                already_made: Some(true),
                ..Default::default()
            })
            .unwrap();
        let report = vault
            .mark_week_assets_printed_with_report(MarkWeekAssetsPrintedInput {
                week_start_date: untouched_week.to_string(),
                asset_ids: vec![asset.id.clone()],
            })
            .unwrap();
        assert!(report.marked_asset_ids.is_empty());
        assert!(!vault.get_timetable_week(untouched_week).unwrap().is_materialized);

        // Clear already_made, schedule asset, remove a default step for this week -> surfaces in removed_default_steps, then restore
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: asset.id.clone(),
                already_made: Some(false),
                ..Default::default()
            })
            .unwrap();
        let week_start = "2026-03-09";
        let week = vault.get_timetable_week(week_start).unwrap();
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: week.rows[0].id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id.clone(),
                target_index: None,
            })
            .unwrap();

        let after_skip = vault
            .update_week_asset_prep_steps(UpdateWeekAssetPrepStepsInput {
                week_start_date: week_start.to_string(),
                asset_id: asset.id.clone(),
                add_steps: vec![],
                remove_steps: vec!["laminate".to_string()],
            })
            .unwrap();
        assert_eq!(
            after_skip.items[0].removed_default_steps,
            vec!["laminate".to_string()]
        );

        let after_restore = vault
            .update_week_asset_prep_steps(UpdateWeekAssetPrepStepsInput {
                week_start_date: week_start.to_string(),
                asset_id: asset.id.clone(),
                add_steps: vec!["laminate".to_string()],
                remove_steps: vec![],
            })
            .unwrap();
        assert!(after_restore.items[0].removed_default_steps.is_empty());
        assert!(after_restore.items[0]
            .steps
            .iter()
            .any(|s| s.step == "laminate"));
    }

    #[test]
    fn cascades_on_asset_delete_dedups_slot_plus_tray_and_applies_batch_atomically() {
        use std::sync::Arc;
        use crate::vault::trash::FakeTrashAdapter;

        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("CascadeBatchVault"))
            .expect("vault")
            .with_trash_adapter(Arc::new(FakeTrashAdapter::new()));
        seed_two_row_template(&mut vault);

        let pdf_a = dir.path().join("shared.pdf");
        let pdf_b = dir.path().join("second.pdf");
        fs::write(&pdf_a, b"%PDF-1.4 a").unwrap();
        fs::write(&pdf_b, b"%PDF-1.4 b").unwrap();
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![
                    pdf_a.to_string_lossy().into_owned(),
                    pdf_b.to_string_lossy().into_owned(),
                ],
                ..Default::default()
            })
            .unwrap();
        let a = &imported.assets[0];
        let b = &imported.assets[1];

        let week_start = "2026-03-09";
        let week = vault.get_timetable_week(week_start).unwrap();
        // Place `a` in BOTH Monday Slot AND Unscheduled Tray simultaneously
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week_start.to_string(),
                week_row_id: week.rows[0].id.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: a.id.clone(),
                target_index: None,
            })
            .unwrap();
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: week_start.to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: a.id.clone(),
                target_index: None,
            })
            .unwrap();

        let checklist = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .unwrap();
        assert_eq!(checklist.items.len(), 1, "must not double-count Slot + Tray");
        assert_eq!(checklist.total_assets, 1);
        assert_eq!(checklist.remaining_print_count, 1);
        assert_eq!(checklist.items[0].scheduled_weekdays, vec![1]);
        assert!(checklist.items[0].in_unscheduled_tray);

        // Atomic batch update: invalid 2nd entry must roll back / never commit 1st entry
        let err = vault.set_week_asset_prep_steps_batch(
            week_start,
            &[
                WeekAssetPrepStepUpdate {
                    asset_id: a.id.clone(),
                    step: "print".to_string(),
                    completed: true,
                },
                WeekAssetPrepStepUpdate {
                    asset_id: "nonexistent-asset".to_string(),
                    step: "print".to_string(),
                    completed: true,
                },
            ],
        );
        assert!(matches!(err, Err(VaultError::NotFound(_))));
        let after_failed_batch = vault
            .get_timetable_week_prep_checklist(Some(week_start))
            .unwrap();
        assert!(
            after_failed_batch.items[0].needs_print,
            "failed batch must not partially commit"
        );

        // Valid batch update commits both assets in one transaction
        let report = vault
            .mark_week_assets_printed_with_report(MarkWeekAssetsPrintedInput {
                week_start_date: week_start.to_string(),
                asset_ids: vec![a.id.clone(), b.id.clone()],
            })
            .unwrap();
        assert_eq!(report.marked_asset_ids, vec![a.id.clone(), b.id.clone()]);

        // Re-running mark_week_assets_printed_with_report returns empty marked_asset_ids
        let second_report = vault
            .mark_week_assets_printed_with_report(MarkWeekAssetsPrintedInput {
                week_start_date: week_start.to_string(),
                asset_ids: vec![a.id.clone(), b.id.clone()],
            })
            .unwrap();
        assert!(second_report.marked_asset_ids.is_empty());

        // load_week_prep_print_states & resolve_week_start_iso
        assert_eq!(
            resolve_week_start_iso(Some("2026-03-11")).unwrap(),
            "2026-03-09"
        );
        let states = vault
            .load_week_prep_print_states(&[a, b], Some(week_start))
            .unwrap();
        assert_eq!(states.get(&a.id), Some(&PrepPrintState::AlreadyPrinted));
        assert_eq!(states.get(&b.id), Some(&PrepPrintState::AlreadyPrinted));

        // Deleting Asset `a` cascades and removes its `timetable_week_asset_prep` row
        vault.delete_asset(&a.id).expect("delete asset");
        let remaining_rows: i64 = vault
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM timetable_week_asset_prep WHERE asset_id = ?1",
                params![a.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(remaining_rows, 0, "ON DELETE CASCADE must remove prep rows");
    }
}

