use std::collections::HashMap;

use chrono::{Duration, NaiveDate, Utc};
use rusqlite::{params, params_from_iter, types::Value as SqlValue, Connection, OptionalExtension, Transaction};
use uuid::Uuid;

use super::slots::load_slot_items_by_slot;
use super::template::get_schedule_template_with_conn;
use super::tray::load_unscheduled_items;
use super::{
    compute_template_fingerprint, date_for_weekday, format_iso_date, normalize_optional_text,
    normalize_week_start_date, resolve_week_start_date, weekday_name, ListTimetableWeeksInput,
    ListTimetableWeeksResult, SetTimetableWeekNoteInput, TimetableDayOffSummary,
    TimetableItemKind, TimetableOverviewSummary, TimetableSlot, TimetableSnapshot, TimetableWeek,
    TimetableWeekDay, TimetableWeekRow, TimetableWeekSummary,
};
use crate::vault::{Vault, VaultError};

const DEFAULT_LIST_WEEKS_LIMIT: usize = 25;
const MAX_LIST_WEEKS_LIMIT: usize = 100;

pub(super) fn week_has_content(conn: &Connection, week_start_iso: &str) -> Result<bool, VaultError> {
    let has_slot_items: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM timetable_slot_items WHERE week_start_date = ?1)",
        params![week_start_iso],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;
    if has_slot_items {
        return Ok(true);
    }

    let has_unscheduled_items: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM timetable_unscheduled_items WHERE week_start_date = ?1)",
        params![week_start_iso],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;
    if has_unscheduled_items {
        return Ok(true);
    }

    let has_freeform_notes: bool = conn.query_row(
        "SELECT EXISTS(
            SELECT 1
            FROM timetable_week_slots s
            INNER JOIN timetable_week_rows r ON r.id = s.week_row_id
            WHERE r.week_start_date = ?1
              AND s.freeform_note IS NOT NULL
              AND TRIM(s.freeform_note) <> ''
        )",
        params![week_start_iso],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;
    Ok(has_freeform_notes)
}

fn load_timetable_week_with_meta(
    vault: &Vault,
    monday: NaiveDate,
) -> Result<(TimetableWeek, Option<String>), VaultError> {
    let conn = &vault.conn;
    let week_start_iso = format_iso_date(monday);
    let week_meta: Option<(Option<String>, String)> = conn
        .query_row(
            "SELECT note, template_fingerprint FROM timetable_weeks WHERE week_start_date = ?1",
            params![week_start_iso],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    let Some((note, stored_fingerprint)) = week_meta else {
        // Untouched week: pure read-only projection from the live Schedule Template (ADR-0009)
        let template = get_schedule_template_with_conn(conn)?;
        let days: Vec<TimetableWeekDay> = template
            .active_weekdays
            .iter()
            .map(|&weekday| TimetableWeekDay {
                weekday,
                date: date_for_weekday(monday, weekday),
                is_extra_day: false,
                is_day_off: false,
                day_off_reason: None,
            })
            .collect();

        let rows: Vec<TimetableWeekRow> = template
            .rows
            .into_iter()
            .map(|row| {
                let default_label = row.default_label.clone();
                let slots = row
                    .slots
                    .into_iter()
                    .map(|slot| {
                        let effective_label = slot
                            .label_override
                            .clone()
                            .or_else(|| default_label.clone());
                        TimetableSlot {
                            week_row_id: row.id.clone(),
                            weekday: slot.weekday,
                            base_label: slot.label_override,
                            label_override: None,
                            effective_label,
                            time_override: None,
                            base_no_plan_needed: slot.no_plan_needed,
                            no_plan_needed_override: None,
                            effective_no_plan_needed: slot.no_plan_needed,
                            freeform_note: None,
                            items: Vec::new(),
                        }
                    })
                    .collect();

                TimetableWeekRow {
                    id: row.id.clone(),
                    source_template_row_id: Some(row.id),
                    start_time: row.start_time,
                    end_time: row.end_time,
                    default_label: row.default_label,
                    sort_order: row.sort_order,
                    is_hidden: false,
                    slots,
                }
            })
            .collect();

        return Ok((
            TimetableWeek {
                week_start_date: week_start_iso,
                note: None,
                is_materialized: false,
                days,
                rows,
                unscheduled_items: Vec::new(),
            },
            None,
        ));
    };

    // Materialized week snapshot
    let days: Vec<TimetableWeekDay> = {
        let mut stmt = conn.prepare(
            "SELECT weekday, is_extra_day, is_day_off, day_off_reason
             FROM timetable_week_days
             WHERE week_start_date = ?1
             ORDER BY weekday ASC",
        )?;
        let mapped = stmt.query_map(params![week_start_iso], |row| {
            let weekday: u8 = row.get(0)?;
            let is_extra_day: i64 = row.get(1)?;
            let is_day_off: i64 = row.get(2)?;
            let day_off_reason: Option<String> = row.get(3)?;
            Ok(TimetableWeekDay {
                weekday,
                date: date_for_weekday(monday, weekday),
                is_extra_day: is_extra_day != 0,
                is_day_off: is_day_off != 0,
                day_off_reason,
            })
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };

    struct RawWeekRow {
        id: String,
        source_template_row_id: Option<String>,
        start_time: String,
        end_time: Option<String>,
        default_label: Option<String>,
        sort_order: i64,
        is_hidden: bool,
    }

    let raw_rows: Vec<RawWeekRow> = {
        let mut stmt = conn.prepare(
            "SELECT id, source_template_row_id, start_time, end_time, default_label, sort_order, is_hidden
             FROM timetable_week_rows
             WHERE week_start_date = ?1
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let mapped = stmt.query_map(params![week_start_iso], |row| {
            let is_hidden: i64 = row.get(6)?;
            Ok(RawWeekRow {
                id: row.get(0)?,
                source_template_row_id: row.get(1)?,
                start_time: row.get(2)?,
                end_time: row.get(3)?,
                default_label: row.get(4)?,
                sort_order: row.get(5)?,
                is_hidden: is_hidden != 0,
            })
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };

    struct RawWeekSlot {
        base_label: Option<String>,
        label_override: Option<String>,
        time_override: Option<String>,
        base_no_plan_needed: bool,
        no_plan_needed_override: Option<bool>,
        freeform_note: Option<String>,
    }

    let mut slot_map: HashMap<(String, u8), RawWeekSlot> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT s.week_row_id, s.weekday, s.base_label, s.label_override, s.time_override,
                    s.base_no_plan_needed, s.no_plan_needed_override, s.freeform_note
             FROM timetable_week_slots s
             INNER JOIN timetable_week_rows r ON r.id = s.week_row_id
             WHERE r.week_start_date = ?1",
        )?;
        let mapped = stmt.query_map(params![week_start_iso], |row| {
            let week_row_id: String = row.get(0)?;
            let weekday: u8 = row.get(1)?;
            let base_label: Option<String> = row.get(2)?;
            let label_override: Option<String> = row.get(3)?;
            let time_override: Option<String> = row.get(4)?;
            let base_no_plan_needed: i64 = row.get(5)?;
            let no_plan_needed_override: Option<i64> = row.get(6)?;
            let freeform_note: Option<String> = row.get(7)?;
            Ok((
                (week_row_id, weekday),
                RawWeekSlot {
                    base_label,
                    label_override,
                    time_override,
                    base_no_plan_needed: base_no_plan_needed != 0,
                    no_plan_needed_override: no_plan_needed_override.map(|v| v != 0),
                    freeform_note,
                },
            ))
        })?;
        for entry in mapped {
            let (key, value) = entry?;
            slot_map.insert(key, value);
        }
    }

    let mut items_by_slot = load_slot_items_by_slot(vault, &week_start_iso)?;
    let unscheduled_items = load_unscheduled_items(vault, &week_start_iso)?;

    let rows: Vec<TimetableWeekRow> = raw_rows
        .into_iter()
        .map(|row| {
            let slots = days
                .iter()
                .map(|day| {
                    let stored = slot_map.remove(&(row.id.clone(), day.weekday));
                    let items = items_by_slot
                        .remove(&(row.id.clone(), day.weekday))
                        .unwrap_or_default();
                    let (
                        base_label,
                        label_override,
                        time_override,
                        base_no_plan_needed,
                        no_plan_needed_override,
                        freeform_note,
                    ) = match stored {
                        Some(s) => (
                            s.base_label,
                            s.label_override,
                            s.time_override,
                            s.base_no_plan_needed,
                            s.no_plan_needed_override,
                            s.freeform_note,
                        ),
                        None => (None, None, None, false, None, None),
                    };
                    let effective_label = label_override
                        .clone()
                        .or_else(|| base_label.clone())
                        .or_else(|| row.default_label.clone());
                    let effective_no_plan_needed =
                        no_plan_needed_override.unwrap_or(base_no_plan_needed);
                    TimetableSlot {
                        week_row_id: row.id.clone(),
                        weekday: day.weekday,
                        base_label,
                        label_override,
                        effective_label,
                        time_override,
                        base_no_plan_needed,
                        no_plan_needed_override,
                        effective_no_plan_needed,
                        freeform_note,
                        items,
                    }
                })
                .collect();

            TimetableWeekRow {
                id: row.id,
                source_template_row_id: row.source_template_row_id,
                start_time: row.start_time,
                end_time: row.end_time,
                default_label: row.default_label,
                sort_order: row.sort_order,
                is_hidden: row.is_hidden,
                slots,
            }
        })
        .collect();

    Ok((
        TimetableWeek {
            week_start_date: week_start_iso,
            note,
            is_materialized: true,
            days,
            rows,
            unscheduled_items,
        },
        Some(stored_fingerprint),
    ))
}

pub(in crate::vault::timetable) fn ensure_week_materialized_in_tx(
    tx: &Transaction<'_>,
    week_start_iso: &str,
) -> Result<(), VaultError> {
    let already_exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM timetable_weeks WHERE week_start_date = ?1)",
        params![week_start_iso],
        |row| row.get::<_, i64>(0).map(|v| v != 0),
    )?;
    if already_exists {
        return Ok(());
    }

    let template = get_schedule_template_with_conn(tx)?;
    let fingerprint = compute_template_fingerprint(&template);
    let now = Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO timetable_weeks (week_start_date, note, template_fingerprint, created_at, updated_at)
         VALUES (?1, NULL, ?2, ?3, ?4)",
        params![week_start_iso, fingerprint, now, now],
    )?;

    for weekday in &template.active_weekdays {
        tx.execute(
            "INSERT INTO timetable_week_days (week_start_date, weekday, is_extra_day, is_day_off, day_off_reason)
             VALUES (?1, ?2, 0, 0, NULL)",
            params![week_start_iso, weekday],
        )?;
    }

    for row in &template.rows {
        let week_row_id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO timetable_week_rows (id, week_start_date, source_template_row_id, start_time, end_time, default_label, sort_order, is_hidden, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
            params![
                week_row_id,
                week_start_iso,
                row.id,
                row.start_time,
                row.end_time,
                row.default_label,
                row.sort_order,
                now,
                now
            ],
        )?;

        for slot in &row.slots {
            tx.execute(
                "INSERT INTO timetable_week_slots (week_row_id, weekday, base_label, label_override, time_override, base_no_plan_needed, no_plan_needed_override, freeform_note)
                 VALUES (?1, ?2, ?3, NULL, NULL, ?4, NULL, NULL)",
                params![
                    week_row_id,
                    slot.weekday,
                    slot.label_override,
                    i64::from(slot.no_plan_needed)
                ],
            )?;
        }
    }

    Ok(())
}

impl Vault {
    pub fn get_timetable_overview_summary(&self) -> Result<TimetableOverviewSummary, VaultError> {
        let current_monday = resolve_week_start_date(None)?;
        let planned_week_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM timetable_weeks",
            [],
            |row| row.get(0),
        )?;
        let has_schedule_template: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schedule_template_rows)",
            [],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )?;
        Ok(TimetableOverviewSummary {
            current_week_start_date: format_iso_date(current_monday),
            planned_week_count: planned_week_count.max(0) as usize,
            has_schedule_template,
        })
    }

    pub fn list_timetable_weeks(
        &self,
        input: ListTimetableWeeksInput,
    ) -> Result<ListTimetableWeeksResult, VaultError> {
        let from_iso = match input.from_date.as_deref() {
            Some(raw) => Some(format_iso_date(normalize_week_start_date(raw)?)),
            None => None,
        };
        let to_iso = match input.to_date.as_deref() {
            Some(raw) => Some(format_iso_date(normalize_week_start_date(raw)?)),
            None => None,
        };

        let item_filter = match (input.item_kind, input.item_id) {
            (None, None) => None,
            (Some(kind), Some(id)) => {
                let trimmed = id.trim();
                if trimmed.is_empty() {
                    return Err(VaultError::Validation(
                        "item_id cannot be empty when filtering Timetable Weeks by item."
                            .to_string(),
                    ));
                }
                Some((kind, trimmed.to_string()))
            }
            _ => {
                return Err(VaultError::Validation(
                    "Both 'item_kind' and 'item_id' must be provided together when filtering Timetable Weeks by scheduled item."
                        .to_string(),
                ));
            }
        };

        let limit = match input.limit {
            Some(0) => {
                return Err(VaultError::Validation(
                    "limit must be between 1 and 100.".to_string(),
                ));
            }
            Some(n) if n > MAX_LIST_WEEKS_LIMIT => {
                return Err(VaultError::Validation(format!(
                    "limit must be between 1 and {MAX_LIST_WEEKS_LIMIT}, got {n}."
                )));
            }
            Some(n) => n,
            None => DEFAULT_LIST_WEEKS_LIMIT,
        };

        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<SqlValue> = Vec::new();

        if let Some(from) = from_iso {
            values.push(SqlValue::Text(from));
            clauses.push(format!("w.week_start_date >= ?{}", values.len()));
        }
        if let Some(to) = to_iso {
            values.push(SqlValue::Text(to));
            clauses.push(format!("w.week_start_date <= ?{}", values.len()));
        }
        if let Some((kind, item_id)) = item_filter {
            let id_col = match kind {
                TimetableItemKind::Lesson => "lesson_id",
                TimetableItemKind::Asset => "asset_id",
                TimetableItemKind::AssetGroup => "asset_group_id",
            };
            values.push(SqlValue::Text(kind.as_db_str().to_string()));
            let kind_idx = values.len();
            values.push(SqlValue::Text(item_id));
            let id_idx = values.len();
            clauses.push(format!(
                "(EXISTS (
                    SELECT 1 FROM timetable_slot_items si
                    WHERE si.week_start_date = w.week_start_date
                      AND si.item_kind = ?{kind_idx}
                      AND si.{id_col} = ?{id_idx}
                ) OR EXISTS (
                    SELECT 1 FROM timetable_unscheduled_items ui
                    WHERE ui.week_start_date = w.week_start_date
                      AND ui.item_kind = ?{kind_idx}
                      AND ui.{id_col} = ?{id_idx}
                ))"
            ));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };

        let count_sql = format!("SELECT COUNT(*) FROM timetable_weeks w {where_sql}");
        let total_count: i64 =
            self.conn
                .query_row(&count_sql, params_from_iter(values.iter()), |row| {
                    row.get(0)
                })?;

        let mut query_values = values;
        query_values.push(SqlValue::Integer(limit as i64));
        let limit_idx = query_values.len();

        let list_sql = format!(
            "SELECT
                w.week_start_date,
                w.note,
                w.updated_at,
                (SELECT COUNT(*) FROM timetable_slot_items si WHERE si.week_start_date = w.week_start_date) AS scheduled_count,
                (SELECT COUNT(*) FROM timetable_unscheduled_items ui WHERE ui.week_start_date = w.week_start_date) AS unscheduled_count
             FROM timetable_weeks w
             {where_sql}
             ORDER BY w.week_start_date DESC
             LIMIT ?{limit_idx}"
        );

        struct RawWeekSummary {
            week_start_date: String,
            note: Option<String>,
            updated_at: String,
            scheduled_item_count: usize,
            unscheduled_item_count: usize,
        }

        let raw_weeks: Vec<RawWeekSummary> = {
            let mut stmt = self.conn.prepare(&list_sql)?;
            let mapped = stmt.query_map(params_from_iter(query_values.iter()), |row| {
                let scheduled: i64 = row.get(3)?;
                let unscheduled: i64 = row.get(4)?;
                Ok(RawWeekSummary {
                    week_start_date: row.get(0)?,
                    note: row.get(1)?,
                    updated_at: row.get(2)?,
                    scheduled_item_count: scheduled.max(0) as usize,
                    unscheduled_item_count: unscheduled.max(0) as usize,
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let mut day_off_stmt = self.conn.prepare(
            "SELECT weekday, day_off_reason
             FROM timetable_week_days
             WHERE week_start_date = ?1 AND is_day_off = 1
             ORDER BY weekday ASC",
        )?;

        let mut weeks = Vec::with_capacity(raw_weeks.len());
        for raw in raw_weeks {
            let monday = normalize_week_start_date(&raw.week_start_date)?;
            let days_off: Vec<TimetableDayOffSummary> = day_off_stmt
                .query_map(params![&raw.week_start_date], |row| {
                    let weekday: u8 = row.get(0)?;
                    let reason: Option<String> = row.get(1)?;
                    Ok(TimetableDayOffSummary {
                        weekday,
                        day_name: weekday_name(weekday).to_string(),
                        date: date_for_weekday(monday, weekday),
                        reason,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;

            weeks.push(TimetableWeekSummary {
                week_start_date: raw.week_start_date,
                note: raw.note,
                scheduled_item_count: raw.scheduled_item_count,
                unscheduled_item_count: raw.unscheduled_item_count,
                days_off,
                updated_at: raw.updated_at,
            });
        }

        Ok(ListTimetableWeeksResult {
            weeks,
            total_count: total_count.max(0) as usize,
        })
    }

    pub fn get_timetable_week(&self, week_start_date: &str) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(week_start_date)?;
        let (week, _) = load_timetable_week_with_meta(self, monday)?;
        Ok(week)
    }

    pub fn get_timetable_week_with_template_differs(
        &self,
        week_start_date: Option<&str>,
    ) -> Result<(TimetableWeek, bool), VaultError> {
        let monday = resolve_week_start_date(week_start_date)?;
        let (week, stored_fingerprint) = load_timetable_week_with_meta(self, monday)?;
        let template_differs = if week.is_materialized {
            let template = get_schedule_template_with_conn(&self.conn)?;
            let current_fingerprint = compute_template_fingerprint(&template);
            stored_fingerprint.as_deref() != Some(current_fingerprint.as_str())
        } else {
            false
        };
        Ok((week, template_differs))
    }

    pub fn set_timetable_week_note(
        &mut self,
        input: SetTimetableWeekNoteInput,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(&input.week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let note = normalize_optional_text(input.note);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;
        ensure_week_materialized_in_tx(&tx, &week_start_iso)?;
        tx.execute(
            "UPDATE timetable_weeks SET note = ?1, updated_at = ?2 WHERE week_start_date = ?3",
            params![note, now, week_start_iso],
        )?;
        tx.commit()?;

        self.get_timetable_week(&week_start_iso)
    }

    pub(in crate::vault) fn get_timetable_snapshot(
        &self,
        week_start_date: Option<&str>,
    ) -> Result<TimetableSnapshot, VaultError> {
        let monday = resolve_week_start_date(week_start_date)?;
        let template = get_schedule_template_with_conn(&self.conn)?;
        let current_fingerprint = compute_template_fingerprint(&template);
        let (week, stored_fingerprint) = load_timetable_week_with_meta(self, monday)?;
        let template_differs = week.is_materialized
            && stored_fingerprint.as_deref() != Some(current_fingerprint.as_str());
        let prev_monday_iso = format_iso_date(monday - Duration::days(7));
        let previous_week_has_content = week_has_content(&self.conn, &prev_monday_iso)?;

        let (bundle_estimate, excluded_inactive_item_count) =
            self.estimate_timetable_week_bundle(&week)?;

        Ok(TimetableSnapshot {
            template,
            week,
            template_differs,
            previous_week_has_content,
            bundle_estimate,
            excluded_inactive_item_count,
        })
    }
}
