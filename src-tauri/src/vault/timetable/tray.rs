use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use uuid::Uuid;

use super::slots::{
    ensure_item_target_exists_in_tx, ensure_week_day_exists_in_tx, hydrate_raw_items,
    list_slot_item_ids_in_tx, resolve_week_row_id_in_tx, write_slot_sort_orders_in_tx,
    RawPlacedItem,
};
use super::weeks::ensure_week_materialized_in_tx;
use super::{
    format_iso_date, normalize_week_start_date, validate_weekday, AddTimetableUnscheduledItemInput,
    MoveTimetableItemInput, TimetableItemKind, TimetablePlacedItem, TimetablePlacementDestination,
    TimetableWeek,
};
use crate::vault::{Vault, VaultError};

pub(super) fn load_unscheduled_items(
    vault: &Vault,
    week_start_iso: &str,
) -> Result<Vec<TimetablePlacedItem>, VaultError> {
    let raw_rows: Vec<RawPlacedItem> = {
        let mut stmt = vault.conn.prepare(
            "SELECT id, item_kind, lesson_id, asset_id, asset_group_id, sort_order
             FROM timetable_unscheduled_items
             WHERE week_start_date = ?1
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let mapped = stmt.query_map(params![week_start_iso], |row| {
            let id: String = row.get(0)?;
            let kind_str: String = row.get(1)?;
            let lesson_id: Option<String> = row.get(2)?;
            let asset_id: Option<String> = row.get(3)?;
            let asset_group_id: Option<String> = row.get(4)?;
            let sort_order: i64 = row.get(5)?;
            Ok((id, kind_str, lesson_id, asset_id, asset_group_id, sort_order))
        })?;
        let mut out = Vec::new();
        for entry in mapped {
            let (id, kind_str, lesson_id, asset_id, asset_group_id, sort_order) = entry?;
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

    hydrate_raw_items(vault, raw_rows)
}

pub(super) fn list_unscheduled_item_ids_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
) -> Result<Vec<String>, VaultError> {
    let mut stmt = tx.prepare(
        "SELECT id
         FROM timetable_unscheduled_items
         WHERE week_start_date = ?1
         ORDER BY sort_order ASC, created_at ASC, id ASC",
    )?;
    let rows = stmt.query_map(params![week_start_iso], |row| row.get::<_, String>(0))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub(super) fn write_unscheduled_sort_orders_in_tx(
    tx: &Transaction<'_>,
    ordered_ids: &[String],
) -> Result<(), VaultError> {
    let mut stmt =
        tx.prepare("UPDATE timetable_unscheduled_items SET sort_order = ?1 WHERE id = ?2")?;
    for (idx, id) in ordered_ids.iter().enumerate() {
        stmt.execute(params![idx as i64, id])?;
    }
    Ok(())
}

enum SourceLocation {
    Slot {
        week_row_id: String,
        weekday: u8,
    },
    Unscheduled,
}

struct LocatedPlacement {
    id: String,
    week_start_date: String,
    source: SourceLocation,
    item_kind: String,
    lesson_id: Option<String>,
    asset_id: Option<String>,
    asset_group_id: Option<String>,
    created_at: String,
}

fn locate_placement_in_tx(
    tx: &Transaction<'_>,
    placement_id: &str,
) -> Result<LocatedPlacement, VaultError> {
    let slot_row: Option<(
        String,
        String,
        u8,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    )> = tx
        .query_row(
            "SELECT week_start_date, week_row_id, weekday, item_kind, lesson_id, asset_id, asset_group_id, created_at
             FROM timetable_slot_items
             WHERE id = ?1",
            params![placement_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            },
        )
        .optional()?;

    if let Some((
        week_start_date,
        week_row_id,
        weekday,
        item_kind,
        lesson_id,
        asset_id,
        asset_group_id,
        created_at,
    )) = slot_row
    {
        return Ok(LocatedPlacement {
            id: placement_id.to_string(),
            week_start_date,
            source: SourceLocation::Slot {
                week_row_id,
                weekday,
            },
            item_kind,
            lesson_id,
            asset_id,
            asset_group_id,
            created_at,
        });
    }

    let tray_row: Option<(
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    )> = tx
        .query_row(
            "SELECT week_start_date, item_kind, lesson_id, asset_id, asset_group_id, created_at
             FROM timetable_unscheduled_items
             WHERE id = ?1",
            params![placement_id],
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

    if let Some((week_start_date, item_kind, lesson_id, asset_id, asset_group_id, created_at)) =
        tray_row
    {
        return Ok(LocatedPlacement {
            id: placement_id.to_string(),
            week_start_date,
            source: SourceLocation::Unscheduled,
            item_kind,
            lesson_id,
            asset_id,
            asset_group_id,
            created_at,
        });
    }

    Err(VaultError::NotFound(format!(
        "Timetable placement not found: {placement_id}"
    )))
}

impl Vault {
    pub fn add_timetable_unscheduled_item(
        &mut self,
        input: AddTimetableUnscheduledItemInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let now = Utc::now().to_rfc3339();
        let placement_id = Uuid::new_v4().to_string();

        let tx = self.conn.transaction()?;
        ensure_item_target_exists_in_tx(&tx, input.item_kind, &input.item_id)?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;

        let mut existing_ids = list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
        let insert_at = input
            .target_index
            .map(|idx| idx.min(existing_ids.len()))
            .unwrap_or(existing_ids.len());

        let (lesson_id, asset_id, asset_group_id) = match input.item_kind {
            TimetableItemKind::Lesson => (Some(input.item_id.as_str()), None, None),
            TimetableItemKind::Asset => (None, Some(input.item_id.as_str()), None),
            TimetableItemKind::AssetGroup => (None, None, Some(input.item_id.as_str())),
        };

        tx.execute(
            "INSERT INTO timetable_unscheduled_items
             (id, week_start_date, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                placement_id,
                week_start_iso,
                input.item_kind.as_db_str(),
                lesson_id,
                asset_id,
                asset_group_id,
                insert_at as i64,
                now
            ],
        )?;

        existing_ids.insert(insert_at, placement_id);
        write_unscheduled_sort_orders_in_tx(&tx, &existing_ids)?;

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }

    pub fn move_timetable_item(
        &mut self,
        input: MoveTimetableItemInput,
    ) -> Result<TimetableWeek, VaultError> {
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;

        let located = locate_placement_in_tx(&tx, &input.placement_id)?;
        let week_start_iso = located.week_start_date.clone();

        match (located.source, input.destination) {
            (
                SourceLocation::Slot {
                    week_row_id: src_row_id,
                    weekday: src_weekday,
                },
                TimetablePlacementDestination::Slot {
                    week_row_id: dest_row_req,
                    weekday: dest_weekday_raw,
                },
            ) => {
                let dest_weekday = validate_weekday(dest_weekday_raw)?;
                let dest_row_id =
                    resolve_week_row_id_in_tx(&tx, &week_start_iso, &dest_row_req)?;
                ensure_week_day_exists_in_tx(&tx, &week_start_iso, dest_weekday)?;

                if src_row_id == dest_row_id && src_weekday == dest_weekday {
                    let mut ids =
                        list_slot_item_ids_in_tx(&tx, &week_start_iso, &src_row_id, src_weekday)?;
                    ids.retain(|id| id != &located.id);
                    let insert_at = input
                        .target_index
                        .map(|idx| idx.min(ids.len()))
                        .unwrap_or(ids.len());
                    ids.insert(insert_at, located.id);
                    write_slot_sort_orders_in_tx(&tx, &ids)?;
                } else {
                    let mut src_ids =
                        list_slot_item_ids_in_tx(&tx, &week_start_iso, &src_row_id, src_weekday)?;
                    src_ids.retain(|id| id != &located.id);

                    let mut dest_ids =
                        list_slot_item_ids_in_tx(&tx, &week_start_iso, &dest_row_id, dest_weekday)?;
                    dest_ids.retain(|id| id != &located.id);
                    let insert_at = input
                        .target_index
                        .map(|idx| idx.min(dest_ids.len()))
                        .unwrap_or(dest_ids.len());

                    tx.execute(
                        "UPDATE timetable_slot_items
                         SET week_row_id = ?1, weekday = ?2, sort_order = ?3
                         WHERE id = ?4",
                        params![dest_row_id, dest_weekday, insert_at as i64, located.id],
                    )?;

                    dest_ids.insert(insert_at, located.id);
                    write_slot_sort_orders_in_tx(&tx, &src_ids)?;
                    write_slot_sort_orders_in_tx(&tx, &dest_ids)?;
                }
            }
            (
                SourceLocation::Slot {
                    week_row_id: src_row_id,
                    weekday: src_weekday,
                },
                TimetablePlacementDestination::Unscheduled,
            ) => {
                let mut src_ids =
                    list_slot_item_ids_in_tx(&tx, &week_start_iso, &src_row_id, src_weekday)?;
                src_ids.retain(|id| id != &located.id);

                let mut dest_ids = list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
                dest_ids.retain(|id| id != &located.id);
                let insert_at = input
                    .target_index
                    .map(|idx| idx.min(dest_ids.len()))
                    .unwrap_or(dest_ids.len());

                tx.execute(
                    "DELETE FROM timetable_slot_items WHERE id = ?1",
                    params![located.id],
                )?;
                tx.execute(
                    "INSERT INTO timetable_unscheduled_items
                     (id, week_start_date, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        located.id,
                        week_start_iso,
                        located.item_kind,
                        located.lesson_id,
                        located.asset_id,
                        located.asset_group_id,
                        insert_at as i64,
                        located.created_at
                    ],
                )?;

                dest_ids.insert(insert_at, located.id);
                write_slot_sort_orders_in_tx(&tx, &src_ids)?;
                write_unscheduled_sort_orders_in_tx(&tx, &dest_ids)?;
            }
            (
                SourceLocation::Unscheduled,
                TimetablePlacementDestination::Slot {
                    week_row_id: dest_row_req,
                    weekday: dest_weekday_raw,
                },
            ) => {
                let dest_weekday = validate_weekday(dest_weekday_raw)?;
                let dest_row_id =
                    resolve_week_row_id_in_tx(&tx, &week_start_iso, &dest_row_req)?;
                ensure_week_day_exists_in_tx(&tx, &week_start_iso, dest_weekday)?;

                let mut src_ids = list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
                src_ids.retain(|id| id != &located.id);

                let mut dest_ids =
                    list_slot_item_ids_in_tx(&tx, &week_start_iso, &dest_row_id, dest_weekday)?;
                dest_ids.retain(|id| id != &located.id);
                let insert_at = input
                    .target_index
                    .map(|idx| idx.min(dest_ids.len()))
                    .unwrap_or(dest_ids.len());

                tx.execute(
                    "DELETE FROM timetable_unscheduled_items WHERE id = ?1",
                    params![located.id],
                )?;
                tx.execute(
                    "INSERT INTO timetable_slot_items
                     (id, week_start_date, week_row_id, weekday, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        located.id,
                        week_start_iso,
                        dest_row_id,
                        dest_weekday,
                        located.item_kind,
                        located.lesson_id,
                        located.asset_id,
                        located.asset_group_id,
                        insert_at as i64,
                        located.created_at
                    ],
                )?;

                dest_ids.insert(insert_at, located.id);
                write_unscheduled_sort_orders_in_tx(&tx, &src_ids)?;
                write_slot_sort_orders_in_tx(&tx, &dest_ids)?;
            }
            (SourceLocation::Unscheduled, TimetablePlacementDestination::Unscheduled) => {
                let mut ids = list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
                ids.retain(|id| id != &located.id);
                let insert_at = input
                    .target_index
                    .map(|idx| idx.min(ids.len()))
                    .unwrap_or(ids.len());
                ids.insert(insert_at, located.id);
                write_unscheduled_sort_orders_in_tx(&tx, &ids)?;
            }
        }

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }
}
