use std::collections::HashSet;

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use super::slots::{ensure_week_day_exists_in_tx, resolve_week_row_id_in_tx};
use super::tray::{list_unscheduled_item_ids_in_tx, write_unscheduled_sort_orders_in_tx};
use super::weeks::ensure_week_materialized_in_tx;
use super::{
    format_iso_date, normalize_optional_text, normalize_week_start_date, validate_time_hhmm,
    validate_weekday, HideTimetableWeekRowInput, ReorderTimetableWeekRowsInput,
    RestoreTimetableWeekRowInput, SetTimetableDayOffInput, TimetableWeek,
    ToggleTimetableExtraDayInput, UpsertTimetableWeekRowInput,
};
use crate::vault::{Vault, VaultError};

impl Vault {
    pub fn set_timetable_day_off(
        &mut self,
        input: SetTimetableDayOffInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let weekday = validate_weekday(input.weekday)?;
        let reason = if input.is_day_off {
            normalize_optional_text(input.reason)
        } else {
            None
        };
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
        ensure_week_day_exists_in_tx(&tx, &week_start_iso, weekday)?;

        tx.execute(
            "UPDATE timetable_week_days
             SET is_day_off = ?1, day_off_reason = ?2
             WHERE week_start_date = ?3 AND weekday = ?4",
            params![i64::from(input.is_day_off), reason, week_start_iso, weekday],
        )?;

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }

    pub fn toggle_timetable_extra_day(
        &mut self,
        input: ToggleTimetableExtraDayInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let weekday = validate_weekday(input.weekday)?;
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;

        let existing_is_extra: Option<i64> = tx
            .query_row(
                "SELECT is_extra_day FROM timetable_week_days WHERE week_start_date = ?1 AND weekday = ?2",
                params![week_start_iso, weekday],
                |row| row.get(0),
            )
            .optional()?;

        if input.enabled {
            if existing_is_extra.is_none() {
                tx.execute(
                    "INSERT INTO timetable_week_days (week_start_date, weekday, is_extra_day, is_day_off, day_off_reason)
                     VALUES (?1, ?2, 1, 0, NULL)",
                    params![week_start_iso, weekday],
                )?;
            }
        } else {
            match existing_is_extra {
                None => {}
                Some(0) => {
                    return Err(VaultError::Validation(
                        "Only temporary extra days can be removed; use Day Off for scheduled weekdays."
                            .to_string(),
                    ));
                }
                Some(_) => {
                    struct DisplacedItem {
                        id: String,
                        item_kind: String,
                        lesson_id: Option<String>,
                        asset_id: Option<String>,
                        asset_group_id: Option<String>,
                        created_at: String,
                    }

                    let displaced: Vec<DisplacedItem> = {
                        let mut stmt = tx.prepare(
                            "SELECT i.id, i.item_kind, i.lesson_id, i.asset_id, i.asset_group_id, i.created_at
                             FROM timetable_slot_items i
                             INNER JOIN timetable_week_rows r ON r.id = i.week_row_id
                             WHERE i.week_start_date = ?1 AND i.weekday = ?2
                             ORDER BY r.sort_order ASC, r.created_at ASC, r.id ASC,
                                      i.sort_order ASC, i.created_at ASC, i.id ASC",
                        )?;
                        let mapped = stmt.query_map(params![week_start_iso, weekday], |row| {
                            Ok(DisplacedItem {
                                id: row.get(0)?,
                                item_kind: row.get(1)?,
                                lesson_id: row.get(2)?,
                                asset_id: row.get(3)?,
                                asset_group_id: row.get(4)?,
                                created_at: row.get(5)?,
                            })
                        })?;
                        mapped.collect::<Result<Vec<_>, _>>()?
                    };

                    if !displaced.is_empty() {
                        let mut tray_ids = list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
                        let mut next_sort = tray_ids.len() as i64;
                        for item in displaced {
                            tx.execute(
                                "INSERT INTO timetable_unscheduled_items
                                 (id, week_start_date, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                                params![
                                    item.id,
                                    week_start_iso,
                                    item.item_kind,
                                    item.lesson_id,
                                    item.asset_id,
                                    item.asset_group_id,
                                    next_sort,
                                    item.created_at
                                ],
                            )?;
                            tray_ids.push(item.id);
                            next_sort += 1;
                        }
                        write_unscheduled_sort_orders_in_tx(&tx, &tray_ids)?;
                    }

                    tx.execute(
                        "DELETE FROM timetable_slot_items WHERE week_start_date = ?1 AND weekday = ?2",
                        params![week_start_iso, weekday],
                    )?;
                    tx.execute(
                        "DELETE FROM timetable_week_slots
                         WHERE weekday = ?1
                           AND week_row_id IN (SELECT id FROM timetable_week_rows WHERE week_start_date = ?2)",
                        params![weekday, week_start_iso],
                    )?;
                    tx.execute(
                        "DELETE FROM timetable_week_days WHERE week_start_date = ?1 AND weekday = ?2",
                        params![week_start_iso, weekday],
                    )?;
                }
            }
        }

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }

    pub fn upsert_timetable_week_row(
        &mut self,
        input: UpsertTimetableWeekRowInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let start_time = validate_time_hhmm(&input.start_time, "Row start time")?;
        let end_time = match normalize_optional_text(input.end_time) {
            Some(raw_end) => Some(validate_time_hhmm(&raw_end, "Row end time")?),
            None => None,
        };
        let default_label = normalize_optional_text(input.default_label);
        let requested_row_id = normalize_optional_text(input.row_id);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;

        if let Some(row_id) = requested_row_id {
            let resolved_id = resolve_week_row_id_in_tx(&tx, &week_start_iso, &row_id)?;
            tx.execute(
                "UPDATE timetable_week_rows
                 SET start_time = ?1, end_time = ?2, default_label = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![start_time, end_time, default_label, now, resolved_id],
            )?;
        } else {
            let next_sort: i64 = tx.query_row(
                "SELECT COALESCE(MAX(sort_order), -1) + 1
                 FROM timetable_week_rows
                 WHERE week_start_date = ?1",
                params![week_start_iso],
                |row| row.get(0),
            )?;
            let new_row_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO timetable_week_rows
                 (id, week_start_date, source_template_row_id, start_time, end_time, default_label, sort_order, is_hidden, created_at, updated_at)
                 VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, 0, ?7, ?8)",
                params![
                    new_row_id,
                    week_start_iso,
                    start_time,
                    end_time,
                    default_label,
                    next_sort,
                    now,
                    now
                ],
            )?;
        }

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }

    pub fn hide_timetable_week_row(
        &mut self,
        input: HideTimetableWeekRowInput,
    ) -> Result<TimetableWeek, VaultError> {
        self.set_timetable_week_row_hidden(&input.week_start_date, &input.row_id, true)
    }

    pub fn restore_timetable_week_row(
        &mut self,
        input: RestoreTimetableWeekRowInput,
    ) -> Result<TimetableWeek, VaultError> {
        self.set_timetable_week_row_hidden(&input.week_start_date, &input.row_id, false)
    }

    fn set_timetable_week_row_hidden(
        &mut self,
        week_start_date: &str,
        row_id: &str,
        is_hidden: bool,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
        let resolved_id = resolve_week_row_id_in_tx(&tx, &week_start_iso, row_id)?;

        tx.execute(
            "UPDATE timetable_week_rows
             SET is_hidden = ?1, updated_at = ?2
             WHERE id = ?3",
            params![i64::from(is_hidden), now, resolved_id],
        )?;

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }

    pub fn reorder_timetable_week_rows(
        &mut self,
        input: ReorderTimetableWeekRowsInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;

        let existing_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT id
                 FROM timetable_week_rows
                 WHERE week_start_date = ?1
                 ORDER BY sort_order ASC, created_at ASC, id ASC",
            )?;
            let rows = stmt.query_map(params![week_start_iso], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut seen = HashSet::new();
        let mut resolved_order = Vec::with_capacity(input.ordered_row_ids.len());
        for raw_id in &input.ordered_row_ids {
            let resolved_id = resolve_week_row_id_in_tx(&tx, &week_start_iso, raw_id)?;
            if !seen.insert(resolved_id.clone()) {
                return Err(VaultError::Validation(format!(
                    "Duplicate Timetable week row id in reorder request: {resolved_id}"
                )));
            }
            resolved_order.push(resolved_id);
        }

        // Splice reordered IDs back into the positions they occupied so any omitted hidden rows
        // retain their relative anchor position.
        let mut next_order = Vec::with_capacity(existing_ids.len());
        let mut replacement_iter = resolved_order.into_iter();
        for existing_id in &existing_ids {
            if seen.contains(existing_id) {
                if let Some(replacement) = replacement_iter.next() {
                    next_order.push(replacement);
                }
            } else {
                next_order.push(existing_id.clone());
            }
        }

        {
            let mut stmt = tx.prepare(
                "UPDATE timetable_week_rows
                 SET sort_order = ?1, updated_at = ?2
                 WHERE id = ?3",
            )?;
            for (idx, id) in next_order.iter().enumerate() {
                stmt.execute(params![idx as i64, now, id])?;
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
