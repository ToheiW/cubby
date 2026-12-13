use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use uuid::Uuid;

use super::tray::{locate_placement_in_tx, remove_located_placement_in_tx};
use super::weeks::ensure_week_materialized_in_tx;
use super::{
    format_iso_date, normalize_optional_text, normalize_week_start_date, validate_time_override,
    validate_weekday, AddTimetableSlotItemInput, TimetableItemKind, TimetableItemTarget,
    TimetablePlacedItem, TimetableSlotPatch, TimetableWeek, UpdateTimetableSlotInput,
};
use crate::vault::{LessonSummary, Vault, VaultError};

pub(super) struct RawPlacedItem {
    pub id: String,
    pub item_kind: TimetableItemKind,
    pub lesson_id: Option<String>,
    pub asset_id: Option<String>,
    pub asset_group_id: Option<String>,
    pub sort_order: i64,
}

pub(super) fn hydrate_raw_items(
    vault: &Vault,
    raw_rows: Vec<RawPlacedItem>,
) -> Result<Vec<TimetablePlacedItem>, VaultError> {
    if raw_rows.is_empty() {
        return Ok(Vec::new());
    }

    let mut lesson_ids = Vec::new();
    let mut asset_ids = Vec::new();
    let mut group_ids = Vec::new();
    for row in &raw_rows {
        match row.item_kind {
            TimetableItemKind::Lesson => {
                if let Some(id) = &row.lesson_id {
                    lesson_ids.push(id.clone());
                }
            }
            TimetableItemKind::Asset => {
                if let Some(id) = &row.asset_id {
                    asset_ids.push(id.clone());
                }
            }
            TimetableItemKind::AssetGroup => {
                if let Some(id) = &row.asset_group_id {
                    group_ids.push(id.clone());
                }
            }
        }
    }

    let lessons_by_id: HashMap<String, LessonSummary> = vault
        .get_lesson_summaries_by_ids(&lesson_ids)?
        .into_iter()
        .map(|l| (l.id.clone(), l))
        .collect();
    let lesson_id_refs: Vec<&str> = lessons_by_id.keys().map(String::as_str).collect();
    let props_by_lesson = vault.list_lessons_props_batch(&lesson_id_refs)?;
    let assets_by_id = vault.get_assets_by_ids(&asset_ids)?;
    let groups_by_id = vault.get_asset_groups_by_ids(&group_ids)?;

    let mut items = Vec::with_capacity(raw_rows.len());
    for row in raw_rows {
        let target = match row.item_kind {
            TimetableItemKind::Lesson => {
                let Some(lesson_id) = row.lesson_id.as_deref() else {
                    continue;
                };
                let Some(lesson) = lessons_by_id.get(lesson_id).cloned() else {
                    continue;
                };
                let prop_labels: Vec<String> = props_by_lesson
                    .get(lesson_id)
                    .map(|props| props.iter().map(|prop| prop.label.clone()).collect())
                    .unwrap_or_default();
                let prop_count = prop_labels.len();
                TimetableItemTarget::Lesson {
                    lesson,
                    prop_count,
                    prop_labels,
                }
            }
            TimetableItemKind::Asset => {
                let Some(asset_id) = row.asset_id.as_deref() else {
                    continue;
                };
                let Some(asset) = assets_by_id.get(asset_id).cloned() else {
                    continue;
                };
                TimetableItemTarget::Asset { asset }
            }
            TimetableItemKind::AssetGroup => {
                let Some(group_id) = row.asset_group_id.as_deref() else {
                    continue;
                };
                let Some(group) = groups_by_id.get(group_id).cloned() else {
                    continue;
                };
                TimetableItemTarget::AssetGroup { group }
            }
        };

        items.push(TimetablePlacedItem {
            id: row.id,
            sort_order: row.sort_order,
            target,
        });
    }

    Ok(items)
}

pub(super) fn load_slot_items_by_slot(
    vault: &Vault,
    week_start_iso: &str,
) -> Result<HashMap<(String, u8), Vec<TimetablePlacedItem>>, VaultError> {
    let mut slot_keys: HashMap<String, (String, u8)> = HashMap::new();
    let raw_rows: Vec<RawPlacedItem> = {
        let mut stmt = vault.conn.prepare(
            "SELECT id, week_row_id, weekday, item_kind, lesson_id, asset_id, asset_group_id, sort_order
             FROM timetable_slot_items
             WHERE week_start_date = ?1
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let mapped = stmt.query_map(params![week_start_iso], |row| {
            let id: String = row.get(0)?;
            let week_row_id: String = row.get(1)?;
            let weekday: u8 = row.get(2)?;
            let kind_str: String = row.get(3)?;
            let lesson_id: Option<String> = row.get(4)?;
            let asset_id: Option<String> = row.get(5)?;
            let asset_group_id: Option<String> = row.get(6)?;
            let sort_order: i64 = row.get(7)?;
            Ok((
                id,
                week_row_id,
                weekday,
                kind_str,
                lesson_id,
                asset_id,
                asset_group_id,
                sort_order,
            ))
        })?;
        let mut out = Vec::new();
        for entry in mapped {
            let (id, week_row_id, weekday, kind_str, lesson_id, asset_id, asset_group_id, sort_order) =
                entry?;
            slot_keys.insert(id.clone(), (week_row_id, weekday));
            out.push(RawPlacedItem {
                id,
                item_kind: TimetableItemKind::from_db_str(&kind_str)?,
                lesson_id,
                asset_id,
                asset_group_id,
                sort_order,
            });
        }
        out
    };

    let hydrated = hydrate_raw_items(vault, raw_rows)?;
    let mut by_slot: HashMap<(String, u8), Vec<TimetablePlacedItem>> = HashMap::new();
    for item in hydrated {
        if let Some(key) = slot_keys.remove(&item.id) {
            by_slot.entry(key).or_default().push(item);
        }
    }

    Ok(by_slot)
}

pub(super) fn resolve_week_row_id_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
    requested_row_id: &str,
) -> Result<String, VaultError> {
    let exact: Option<String> = tx
        .query_row(
            "SELECT id FROM timetable_week_rows WHERE week_start_date = ?1 AND id = ?2",
            params![week_start_iso, requested_row_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = exact {
        return Ok(id);
    }

    let by_source: Option<String> = tx
        .query_row(
            "SELECT id FROM timetable_week_rows WHERE week_start_date = ?1 AND source_template_row_id = ?2",
            params![week_start_iso, requested_row_id],
            |row| row.get(0),
        )
        .optional()?;
    by_source.ok_or_else(|| {
        VaultError::NotFound(format!(
            "Timetable week row not found in week {week_start_iso}: {requested_row_id}"
        ))
    })
}

pub(super) fn ensure_week_day_exists_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
    weekday: u8,
) -> Result<(), VaultError> {
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM timetable_week_days WHERE week_start_date = ?1 AND weekday = ?2)",
        params![week_start_iso, weekday],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(VaultError::NotFound(format!(
            "Weekday {weekday} is not active in Timetable week {week_start_iso}"
        )))
    }
}

pub(super) fn ensure_item_target_exists_in_tx(
    tx: &Transaction<'_>,
    item_kind: TimetableItemKind,
    item_id: &str,
) -> Result<(), VaultError> {
    let sql = match item_kind {
        TimetableItemKind::Lesson => "SELECT EXISTS(SELECT 1 FROM lessons WHERE id = ?1)",
        TimetableItemKind::Asset => "SELECT EXISTS(SELECT 1 FROM assets WHERE id = ?1)",
        TimetableItemKind::AssetGroup => "SELECT EXISTS(SELECT 1 FROM asset_groups WHERE id = ?1)",
    };
    let exists: bool = tx.query_row(sql, params![item_id], |row| {
        row.get::<_, i64>(0).map(|v| v != 0)
    })?;
    if exists {
        Ok(())
    } else {
        let label = match item_kind {
            TimetableItemKind::Lesson => "Lesson",
            TimetableItemKind::Asset => "Asset",
            TimetableItemKind::AssetGroup => "Asset Group",
        };
        Err(VaultError::NotFound(format!("{label} not found: {item_id}")))
    }
}

pub(super) fn list_slot_item_ids_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
    week_row_id: &str,
    weekday: u8,
) -> Result<Vec<String>, VaultError> {
    let mut stmt = tx.prepare(
        "SELECT id
         FROM timetable_slot_items
         WHERE week_start_date = ?1 AND week_row_id = ?2 AND weekday = ?3
         ORDER BY sort_order ASC, created_at ASC, id ASC",
    )?;
    let rows = stmt.query_map(params![week_start_iso, week_row_id, weekday], |row| {
        row.get::<_, String>(0)
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub(super) fn write_slot_sort_orders_in_tx(
    tx: &Transaction<'_>,
    ordered_ids: &[String],
) -> Result<(), VaultError> {
    let mut stmt = tx.prepare("UPDATE timetable_slot_items SET sort_order = ?1 WHERE id = ?2")?;
    for (idx, id) in ordered_ids.iter().enumerate() {
        stmt.execute(params![idx as i64, id])?;
    }
    Ok(())
}

pub(super) fn insert_slot_item_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
    resolved_row_id: &str,
    weekday: u8,
    item_kind: TimetableItemKind,
    item_id: &str,
    target_index: Option<usize>,
    now: &str,
) -> Result<String, VaultError> {
    let placement_id = Uuid::new_v4().to_string();
    let mut existing_ids =
        list_slot_item_ids_in_tx(tx, week_start_iso, resolved_row_id, weekday)?;
    let insert_at = target_index
        .map(|idx| idx.min(existing_ids.len()))
        .unwrap_or(existing_ids.len());
    let (lesson_id, asset_id, asset_group_id) = item_kind.fk_columns(item_id);

    tx.execute(
        "INSERT INTO timetable_slot_items
         (id, week_start_date, week_row_id, weekday, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            placement_id,
            week_start_iso,
            resolved_row_id,
            weekday,
            item_kind.as_db_str(),
            lesson_id,
            asset_id,
            asset_group_id,
            insert_at as i64,
            now
        ],
    )?;

    existing_ids.insert(insert_at, placement_id.clone());
    write_slot_sort_orders_in_tx(tx, &existing_ids)?;
    Ok(placement_id)
}

pub(super) struct SlotPatchFields<'a> {
    pub freeform_note: Option<&'a str>,
    pub label_override: Option<&'a str>,
    pub time_override: Option<&'a str>,
    pub no_plan_needed_override: Option<bool>,
    pub clear_no_plan_needed_override: bool,
}

impl<'a> From<&'a UpdateTimetableSlotInput> for SlotPatchFields<'a> {
    fn from(input: &'a UpdateTimetableSlotInput) -> Self {
        Self {
            freeform_note: input.freeform_note.as_deref(),
            label_override: input.label_override.as_deref(),
            time_override: input.time_override.as_deref(),
            no_plan_needed_override: input.no_plan_needed_override,
            clear_no_plan_needed_override: input.clear_no_plan_needed_override,
        }
    }
}

impl<'a> From<&'a TimetableSlotPatch> for SlotPatchFields<'a> {
    fn from(patch: &'a TimetableSlotPatch) -> Self {
        Self {
            freeform_note: patch.freeform_note.as_deref(),
            label_override: patch.label_override.as_deref(),
            time_override: patch.time_override.as_deref(),
            no_plan_needed_override: patch.no_plan_needed_override,
            clear_no_plan_needed_override: patch.clear_no_plan_needed_override,
        }
    }
}

pub(super) fn apply_slot_patch_in_tx(
    tx: &Transaction<'_>,
    resolved_row_id: &str,
    weekday: u8,
    patch: &SlotPatchFields<'_>,
) -> Result<(), VaultError> {
    let validated_time_override = match patch.time_override {
        Some(raw) => match normalize_optional_text(Some(raw.to_string())) {
            Some(t) => Some(Some(validate_time_override(&t, "Slot time override")?)),
            None => Some(None),
        },
        None => None,
    };

    let existing: Option<(
        Option<String>,
        Option<String>,
        Option<String>,
        i64,
        Option<i64>,
        Option<String>,
    )> = tx
        .query_row(
            "SELECT base_label, label_override, time_override, base_no_plan_needed, no_plan_needed_override, freeform_note
             FROM timetable_week_slots
             WHERE week_row_id = ?1 AND weekday = ?2",
            params![resolved_row_id, weekday],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?;

    let (
        base_label,
        mut label_override,
        mut time_override,
        base_no_plan_needed,
        mut no_plan_needed_override,
        mut freeform_note,
    ) = existing.unwrap_or((None, None, None, 0, None, None));

    if let Some(raw_note) = patch.freeform_note {
        freeform_note = normalize_optional_text(Some(raw_note.to_string()));
    }
    if let Some(raw_label) = patch.label_override {
        label_override = normalize_optional_text(Some(raw_label.to_string()));
    }
    if let Some(next_time) = validated_time_override {
        time_override = next_time;
    }
    if patch.clear_no_plan_needed_override {
        no_plan_needed_override = None;
    } else if let Some(next_flag) = patch.no_plan_needed_override {
        no_plan_needed_override = Some(i64::from(next_flag));
    }

    tx.execute(
        "INSERT INTO timetable_week_slots
         (week_row_id, weekday, base_label, label_override, time_override, base_no_plan_needed, no_plan_needed_override, freeform_note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(week_row_id, weekday) DO UPDATE SET
           label_override = excluded.label_override,
           time_override = excluded.time_override,
           no_plan_needed_override = excluded.no_plan_needed_override,
           freeform_note = excluded.freeform_note",
        params![
            resolved_row_id,
            weekday,
            base_label,
            label_override,
            time_override,
            base_no_plan_needed,
            no_plan_needed_override,
            freeform_note
        ],
    )?;

    Ok(())
}

impl Vault {
    pub fn add_timetable_slot_item(
        &mut self,
        input: AddTimetableSlotItemInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let weekday = validate_weekday(input.weekday)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_item_target_exists_in_tx(&tx, input.item_kind, &input.item_id)?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
        let resolved_row_id =
            resolve_week_row_id_in_tx(&tx, &week_start_iso, &input.week_row_id)?;
        ensure_week_day_exists_in_tx(&tx, &week_start_iso, weekday)?;

        insert_slot_item_in_tx(
            &tx,
            &week_start_iso,
            &resolved_row_id,
            weekday,
            input.item_kind,
            &input.item_id,
            input.target_index,
            &now,
        )?;

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }

    pub fn remove_timetable_item(&mut self, placement_id: &str) -> Result<(), VaultError> {
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;

        let located = locate_placement_in_tx(&tx, placement_id)?;
        let affected_week = located.week_start_date.clone();
        remove_located_placement_in_tx(&tx, &located)?;

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, affected_week],
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn update_timetable_slot(
        &mut self,
        input: UpdateTimetableSlotInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let weekday = validate_weekday(input.weekday)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
        let resolved_row_id =
            resolve_week_row_id_in_tx(&tx, &week_start_iso, &input.week_row_id)?;
        ensure_week_day_exists_in_tx(&tx, &week_start_iso, weekday)?;

        let patch = SlotPatchFields::from(&input);
        apply_slot_patch_in_tx(&tx, &resolved_row_id, weekday, &patch)?;

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }
}
