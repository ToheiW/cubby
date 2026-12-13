use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{Duration, Utc};
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use super::slots::{list_slot_item_ids_in_tx, write_slot_sort_orders_in_tx};
use super::template::get_schedule_template_with_conn;
use super::tray::{list_unscheduled_item_ids_in_tx, write_unscheduled_sort_orders_in_tx};
use super::weeks::{ensure_week_materialized_in_tx, week_has_content};
use super::{
    compute_template_fingerprint, deterministic_timetable_week_row_id, format_iso_date,
    normalize_optional_text, normalize_week_start_date, TimetableWeek,
};
use crate::vault::{Vault, VaultError};

struct DisplacedSlotItem {
    id: String,
    week_row_id: String,
    weekday: u8,
    item_kind: String,
    lesson_id: Option<String>,
    asset_id: Option<String>,
    asset_group_id: Option<String>,
    created_at: String,
}

impl Vault {
    pub fn apply_schedule_template_to_week(
        &mut self,
        week_start_date: &str,
    ) -> Result<TimetableWeek, VaultError> {
        let monday = normalize_week_start_date(week_start_date)?;
        let week_start_iso = format_iso_date(monday);
        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;

        let is_materialized: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM timetable_weeks WHERE week_start_date = ?1)",
            params![week_start_iso],
            |row| row.get::<_, i64>(0).map(|v| v != 0),
        )?;
        if !is_materialized {
            tx.commit()?;
            return self.get_timetable_week(&week_start_iso);
        }

        let template = get_schedule_template_with_conn(&tx)?;
        let current_fingerprint = compute_template_fingerprint(&template);
        let template_weekday_set: HashSet<u8> = template.active_weekdays.iter().copied().collect();

        let existing_days: Vec<(u8, bool)> = {
            let mut stmt = tx.prepare(
                "SELECT weekday, is_extra_day
                 FROM timetable_week_days
                 WHERE week_start_date = ?1
                 ORDER BY weekday ASC",
            )?;
            let mapped = stmt.query_map(params![week_start_iso], |row| {
                let weekday: u8 = row.get(0)?;
                let is_extra: i64 = row.get(1)?;
                Ok((weekday, is_extra != 0))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let existing_weekday_set: HashSet<u8> = existing_days.iter().map(|(d, _)| *d).collect();
        let mut removed_weekdays: HashSet<u8> = HashSet::new();
        let mut final_weekday_set: BTreeSet<u8> = template.active_weekdays.iter().copied().collect();
        for &(weekday, is_extra_day) in &existing_days {
            if is_extra_day {
                final_weekday_set.insert(weekday);
            } else if !template_weekday_set.contains(&weekday) {
                removed_weekdays.insert(weekday);
            }
        }
        let final_weekdays: Vec<u8> = final_weekday_set.into_iter().collect();

        let existing_rows: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT id, source_template_row_id
                 FROM timetable_week_rows
                 WHERE week_start_date = ?1
                 ORDER BY sort_order ASC, created_at ASC, id ASC",
            )?;
            let mapped = stmt.query_map(params![week_start_iso], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let template_row_id_set: HashSet<&str> =
            template.rows.iter().map(|r| r.id.as_str()).collect();
        let mut matched_by_template_id: HashMap<String, String> = HashMap::new();
        let mut removed_row_ids: HashSet<String> = HashSet::new();
        let mut week_only_row_ids: Vec<String> = Vec::new();

        for (row_id, source_tid) in existing_rows {
            match source_tid {
                Some(tid) if template_row_id_set.contains(tid.as_str()) => {
                    matched_by_template_id.entry(tid).or_insert(row_id);
                }
                Some(_) => {
                    removed_row_ids.insert(row_id);
                }
                None => {
                    week_only_row_ids.push(row_id);
                }
            }
        }

        // Move any items sitting on removed template rows or removed non-extra weekdays safely
        // into the Unscheduled Tray in one unified pass (never double-moving intersection items).
        if !removed_weekdays.is_empty() || !removed_row_ids.is_empty() {
            let all_slot_items: Vec<DisplacedSlotItem> = {
                let mut stmt = tx.prepare(
                    "SELECT i.id, i.week_row_id, i.weekday, i.item_kind,
                            i.lesson_id, i.asset_id, i.asset_group_id, i.created_at
                     FROM timetable_slot_items i
                     INNER JOIN timetable_week_rows r ON r.id = i.week_row_id
                     WHERE i.week_start_date = ?1
                     ORDER BY r.sort_order ASC, r.created_at ASC, r.id ASC,
                              i.weekday ASC, i.sort_order ASC, i.created_at ASC, i.id ASC",
                )?;
                let mapped = stmt.query_map(params![week_start_iso], |row| {
                    Ok(DisplacedSlotItem {
                        id: row.get(0)?,
                        week_row_id: row.get(1)?,
                        weekday: row.get(2)?,
                        item_kind: row.get(3)?,
                        lesson_id: row.get(4)?,
                        asset_id: row.get(5)?,
                        asset_group_id: row.get(6)?,
                        created_at: row.get(7)?,
                    })
                })?;
                mapped.collect::<Result<Vec<_>, _>>()?
            };

            let displaced: Vec<DisplacedSlotItem> = all_slot_items
                .into_iter()
                .filter(|item| {
                    removed_weekdays.contains(&item.weekday)
                        || removed_row_ids.contains(&item.week_row_id)
                })
                .collect();

            if !displaced.is_empty() {
                let mut tray_ids = list_unscheduled_item_ids_in_tx(&tx, &week_start_iso)?;
                let mut next_sort = tray_ids.len() as i64;
                for item in displaced {
                    tx.execute(
                        "DELETE FROM timetable_slot_items WHERE id = ?1",
                        params![item.id],
                    )?;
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
        }

        // Remove non-extra weekdays no longer in the Schedule Template
        for &weekday in &removed_weekdays {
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

        // Add newly active template weekdays and normalize existing template weekdays (preserving Day Off)
        for &weekday in &template.active_weekdays {
            if existing_weekday_set.contains(&weekday) {
                tx.execute(
                    "UPDATE timetable_week_days
                     SET is_extra_day = 0
                     WHERE week_start_date = ?1 AND weekday = ?2",
                    params![week_start_iso, weekday],
                )?;
            } else {
                tx.execute(
                    "INSERT INTO timetable_week_days
                     (week_start_date, weekday, is_extra_day, is_day_off, day_off_reason)
                     VALUES (?1, ?2, 0, 0, NULL)",
                    params![week_start_iso, weekday],
                )?;
            }
        }

        // Delete template rows removed from the Schedule Template
        for row_id in &removed_row_ids {
            tx.execute(
                "DELETE FROM timetable_week_rows WHERE id = ?1",
                params![row_id],
            )?;
        }

        // Update matched template rows and insert newly added template rows
        for (sort_idx, t_row) in template.rows.iter().enumerate() {
            let sort_order = sort_idx as i64;
            let template_slots_by_day: HashMap<u8, (Option<&str>, bool)> = t_row
                .slots
                .iter()
                .map(|s| (s.weekday, (s.label_override.as_deref(), s.no_plan_needed)))
                .collect();

            let week_row_id = if let Some(existing_id) = matched_by_template_id.get(&t_row.id) {
                tx.execute(
                    "UPDATE timetable_week_rows
                     SET start_time = ?1, end_time = ?2, default_label = ?3, sort_order = ?4, updated_at = ?5
                     WHERE id = ?6",
                    params![
                        t_row.start_time,
                        t_row.end_time,
                        t_row.default_label,
                        sort_order,
                        now,
                        existing_id
                    ],
                )?;
                existing_id.clone()
            } else {
                let new_row_id = deterministic_timetable_week_row_id(&week_start_iso, &t_row.id);
                tx.execute(
                    "INSERT INTO timetable_week_rows
                     (id, week_start_date, source_template_row_id, start_time, end_time, default_label, sort_order, is_hidden, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
                    params![
                        new_row_id,
                        week_start_iso,
                        t_row.id,
                        t_row.start_time,
                        t_row.end_time,
                        t_row.default_label,
                        sort_order,
                        now,
                        now
                    ],
                )?;
                new_row_id
            };

            for &weekday in &final_weekdays {
                let (base_label, base_no_plan) = template_slots_by_day
                    .get(&weekday)
                    .copied()
                    .unwrap_or((None, false));
                tx.execute(
                    "INSERT INTO timetable_week_slots
                     (week_row_id, weekday, base_label, label_override, time_override, base_no_plan_needed, no_plan_needed_override, freeform_note)
                     VALUES (?1, ?2, ?3, NULL, NULL, ?4, NULL, NULL)
                     ON CONFLICT(week_row_id, weekday) DO UPDATE SET
                       base_label = excluded.base_label,
                       base_no_plan_needed = excluded.base_no_plan_needed",
                    params![week_row_id, weekday, base_label, i64::from(base_no_plan)],
                )?;
            }
        }

        // Preserve week-only rows after the synced template rows in their existing relative order
        for (offset, row_id) in week_only_row_ids.iter().enumerate() {
            let sort_order = (template.rows.len() + offset) as i64;
            tx.execute(
                "UPDATE timetable_week_rows
                 SET sort_order = ?1, updated_at = ?2
                 WHERE id = ?3",
                params![sort_order, now, row_id],
            )?;
        }

        tx.execute(
            "UPDATE timetable_weeks
             SET template_fingerprint = ?1, updated_at = ?2
             WHERE week_start_date = ?3",
            params![current_fingerprint, now, week_start_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&week_start_iso)
    }

    pub fn copy_previous_timetable_week(
        &mut self,
        week_start_date: &str,
    ) -> Result<TimetableWeek, VaultError> {
        let target_monday = normalize_week_start_date(week_start_date)?;
        let source_week_iso = format_iso_date(target_monday - Duration::days(7));
        let target_week_iso = format_iso_date(target_monday);
        self.copy_timetable_week(&source_week_iso, &target_week_iso)
    }

    pub fn copy_timetable_week(
        &mut self,
        source_week_date: &str,
        target_week_date: &str,
    ) -> Result<TimetableWeek, VaultError> {
        let source_monday = normalize_week_start_date(source_week_date)?;
        let target_monday = normalize_week_start_date(target_week_date)?;
        let source_week_iso = format_iso_date(source_monday);
        let target_week_iso = format_iso_date(target_monday);

        if source_week_iso == target_week_iso {
            return Err(VaultError::Validation(format!(
                "Source and target Timetable Weeks must be different (both normalize to {target_week_iso})."
            )));
        }

        let now = Utc::now().to_rfc3339();

        let tx = self.conn.transaction()?;

        if !week_has_content(&tx, &source_week_iso)? {
            return Err(VaultError::Validation(format!(
                "Source Timetable Week ({source_week_iso}) has no scheduled items, Slot notes, or Unscheduled Tray items to copy."
            )));
        }

        // Lazily materialize target week if untouched; never copies prior Day Off flags or week notes
        ensure_week_materialized_in_tx(&tx, &target_week_iso)?;

        let target_weekdays: HashSet<u8> = {
            let mut stmt = tx.prepare(
                "SELECT weekday FROM timetable_week_days WHERE week_start_date = ?1",
            )?;
            let mapped = stmt.query_map(params![target_week_iso], |row| row.get::<_, u8>(0))?;
            mapped.collect::<Result<HashSet<_>, _>>()?
        };

        let target_rows: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT id, source_template_row_id
                 FROM timetable_week_rows
                 WHERE week_start_date = ?1
                 ORDER BY sort_order ASC, created_at ASC, id ASC",
            )?;
            let mapped = stmt.query_map(params![target_week_iso], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let source_rows: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT id, source_template_row_id
                 FROM timetable_week_rows
                 WHERE week_start_date = ?1
                 ORDER BY sort_order ASC, created_at ASC, id ASC",
            )?;
            let mapped = stmt.query_map(params![source_week_iso], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        // Match rows: Pass 1 by source_template_row_id, Pass 2 by unclaimed fallback row index
        let mut target_by_template_id: HashMap<&str, &str> = HashMap::new();
        for (target_id, source_tid) in &target_rows {
            if let Some(tid) = source_tid.as_deref() {
                target_by_template_id
                    .entry(tid)
                    .or_insert(target_id.as_str());
            }
        }

        let mut row_map: HashMap<String, String> = HashMap::new();
        let mut claimed_targets: HashSet<String> = HashSet::new();

        for (source_id, source_tid) in &source_rows {
            if let Some(tid) = source_tid.as_deref() {
                if let Some(&target_id) = target_by_template_id.get(tid) {
                    if claimed_targets.insert(target_id.to_string()) {
                        row_map.insert(source_id.clone(), target_id.to_string());
                    }
                }
            }
        }

        for (idx, (source_id, _)) in source_rows.iter().enumerate() {
            if row_map.contains_key(source_id) {
                continue;
            }
            if let Some((candidate_id, _)) = target_rows.get(idx) {
                if claimed_targets.insert(candidate_id.clone()) {
                    row_map.insert(source_id.clone(), candidate_id.clone());
                }
            }
        }

        struct CopiedItemPayload {
            item_kind: String,
            lesson_id: Option<String>,
            asset_id: Option<String>,
            asset_group_id: Option<String>,
        }

        struct SourceSlotItem {
            week_row_id: String,
            weekday: u8,
            payload: CopiedItemPayload,
        }

        let source_slot_items: Vec<SourceSlotItem> = {
            let mut stmt = tx.prepare(
                "SELECT i.week_row_id, i.weekday, i.item_kind, i.lesson_id, i.asset_id, i.asset_group_id
                 FROM timetable_slot_items i
                 INNER JOIN timetable_week_rows r ON r.id = i.week_row_id
                 WHERE i.week_start_date = ?1
                 ORDER BY r.sort_order ASC, r.created_at ASC, r.id ASC,
                          i.weekday ASC, i.sort_order ASC, i.created_at ASC, i.id ASC",
            )?;
            let mapped = stmt.query_map(params![source_week_iso], |row| {
                Ok(SourceSlotItem {
                    week_row_id: row.get(0)?,
                    weekday: row.get(1)?,
                    payload: CopiedItemPayload {
                        item_kind: row.get(2)?,
                        lesson_id: row.get(3)?,
                        asset_id: row.get(4)?,
                        asset_group_id: row.get(5)?,
                    },
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let mut overflow_items: Vec<CopiedItemPayload> = Vec::new();
        let mut slot_ids_cache: HashMap<(String, u8), Vec<String>> = HashMap::new();

        for item in source_slot_items {
            let matched_target = row_map
                .get(&item.week_row_id)
                .filter(|_| target_weekdays.contains(&item.weekday))
                .cloned();

            if let Some(target_row_id) = matched_target {
                let slot_key = (target_row_id.clone(), item.weekday);
                let ids = match slot_ids_cache.entry(slot_key) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        let existing = list_slot_item_ids_in_tx(
                            &tx,
                            &target_week_iso,
                            &target_row_id,
                            item.weekday,
                        )?;
                        entry.insert(existing)
                    }
                };
                let new_id = Uuid::new_v4().to_string();
                let next_sort = ids.len() as i64;
                tx.execute(
                    "INSERT INTO timetable_slot_items
                     (id, week_start_date, week_row_id, weekday, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        new_id,
                        target_week_iso,
                        target_row_id,
                        item.weekday,
                        item.payload.item_kind,
                        item.payload.lesson_id,
                        item.payload.asset_id,
                        item.payload.asset_group_id,
                        next_sort,
                        now
                    ],
                )?;
                ids.push(new_id);
            } else {
                overflow_items.push(item.payload);
            }
        }

        for ids in slot_ids_cache.values() {
            write_slot_sort_orders_in_tx(&tx, ids)?;
        }

        // Copy Slot freeform notes into matching Slots
        let source_notes: Vec<(String, u8, String)> = {
            let mut stmt = tx.prepare(
                "SELECT s.week_row_id, s.weekday, s.freeform_note
                 FROM timetable_week_slots s
                 INNER JOIN timetable_week_rows r ON r.id = s.week_row_id
                 WHERE r.week_start_date = ?1
                   AND s.freeform_note IS NOT NULL
                   AND TRIM(s.freeform_note) <> ''
                 ORDER BY r.sort_order ASC, r.created_at ASC, r.id ASC, s.weekday ASC",
            )?;
            let mapped = stmt.query_map(params![source_week_iso], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, u8>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        for (source_row_id, weekday, raw_note) in source_notes {
            let Some(source_note) = normalize_optional_text(Some(raw_note)) else {
                continue;
            };
            let Some(target_row_id) = row_map.get(&source_row_id) else {
                continue;
            };
            if !target_weekdays.contains(&weekday) {
                continue;
            }

            let existing_note: Option<String> = tx
                .query_row(
                    "SELECT freeform_note
                     FROM timetable_week_slots
                     WHERE week_row_id = ?1 AND weekday = ?2",
                    params![target_row_id, weekday],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten()
                .and_then(|n| normalize_optional_text(Some(n)));

            let merged_note = match existing_note {
                None => source_note,
                Some(existing) if existing == source_note => existing,
                Some(existing) => format!("{existing}\n{source_note}"),
            };

            tx.execute(
                "INSERT INTO timetable_week_slots
                 (week_row_id, weekday, base_label, label_override, time_override, base_no_plan_needed, no_plan_needed_override, freeform_note)
                 VALUES (?1, ?2, NULL, NULL, NULL, 0, NULL, ?3)
                 ON CONFLICT(week_row_id, weekday) DO UPDATE SET
                   freeform_note = excluded.freeform_note",
                params![target_row_id, weekday, merged_note],
            )?;
        }

        // Copy prior Unscheduled Tray items alongside any overflow items
        let source_unscheduled: Vec<CopiedItemPayload> = {
            let mut stmt = tx.prepare(
                "SELECT item_kind, lesson_id, asset_id, asset_group_id
                 FROM timetable_unscheduled_items
                 WHERE week_start_date = ?1
                 ORDER BY sort_order ASC, created_at ASC, id ASC",
            )?;
            let mapped = stmt.query_map(params![source_week_iso], |row| {
                Ok(CopiedItemPayload {
                    item_kind: row.get(0)?,
                    lesson_id: row.get(1)?,
                    asset_id: row.get(2)?,
                    asset_group_id: row.get(3)?,
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let to_tray: Vec<CopiedItemPayload> = overflow_items
            .into_iter()
            .chain(source_unscheduled)
            .collect();

        if !to_tray.is_empty() {
            let mut tray_ids = list_unscheduled_item_ids_in_tx(&tx, &target_week_iso)?;
            let mut next_sort = tray_ids.len() as i64;
            for item in to_tray {
                let new_id = Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO timetable_unscheduled_items
                     (id, week_start_date, item_kind, lesson_id, asset_id, asset_group_id, sort_order, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        new_id,
                        target_week_iso,
                        item.item_kind,
                        item.lesson_id,
                        item.asset_id,
                        item.asset_group_id,
                        next_sort,
                        now
                    ],
                )?;
                tray_ids.push(new_id);
                next_sort += 1;
            }
            write_unscheduled_sort_orders_in_tx(&tx, &tray_ids)?;
        }

        tx.execute(
            "UPDATE timetable_weeks SET updated_at = ?1 WHERE week_start_date = ?2",
            params![now, target_week_iso],
        )?;

        tx.commit()?;
        self.get_timetable_week(&target_week_iso)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use crate::vault::{
        AddTimetableSlotItemInput, AddTimetableUnscheduledItemInput, CreateAssetGroupInput,
        CreateLessonInput, CreateTextAssetInput, SaveScheduleTemplateInput,
        ScheduleTemplateRowInput, ScheduleTemplateSlotInput, SetTimetableDayOffInput,
        SetTimetableWeekNoteInput, TimetableItemKind, TimetableItemTarget,
        ToggleTimetableExtraDayInput, UpdateTimetableSlotInput, UpsertTimetableWeekRowInput, Vault,
    };

    fn seed_three_row_template(vault: &mut Vault) -> crate::vault::ScheduleTemplate {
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
                        start_time: "10:30".to_string(),
                        end_time: Some("11:15".to_string()),
                        default_label: Some("IB".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 2,
                            label_override: Some("P.E.".to_string()),
                            no_plan_needed: true,
                        }],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "14:00".to_string(),
                        end_time: None,
                        default_label: Some("Music".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("save initial 3-row template")
    }

    fn target_title(target: &TimetableItemTarget) -> &str {
        match target {
            TimetableItemTarget::Lesson { lesson, .. } => &lesson.title,
            TimetableItemTarget::Asset { asset } => &asset.title,
            TimetableItemTarget::AssetGroup { group } => &group.title,
        }
    }

    #[test]
    fn apply_schedule_template_updates_matching_rows_preserves_overrides_and_moves_removed_items_to_tray() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("ApplyTemplateSyncVault")).expect("vault");

        let template_v1 = seed_three_row_template(&mut vault);
        let row0_tid = template_v1.rows[0].id.clone(); // Circle Time -> will be edited & moved to index 1
        let row1_tid = template_v1.rows[1].id.clone(); // IB -> will be kept & moved to index 0
        let row2_tid = template_v1.rows[2].id.clone(); // Music -> will be REMOVED

        let l_keep = vault
            .create_lesson(CreateLessonInput {
                title: "Kept Circle Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("l_keep");
        let l_removed_row = vault
            .create_lesson(CreateLessonInput {
                title: "Removed Row Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("l_removed_row");
        let a_removed_day = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Removed Friday Asset".to_string(),
                notes_markdown: "Friday song".to_string(),
                ..Default::default()
            })
            .expect("a_removed_day");
        let a_intersection = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Intersection Asset".to_string(),
                notes_markdown: "Both removed row and removed Friday".to_string(),
                ..Default::default()
            })
            .expect("a_intersection");
        let a_extra_day = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Extra Saturday Asset".to_string(),
                notes_markdown: "Stays on extra Saturday".to_string(),
                ..Default::default()
            })
            .expect("a_extra_day");
        let a_existing_tray = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Existing Tray Backup".to_string(),
                notes_markdown: "Already in tray".to_string(),
                ..Default::default()
            })
            .expect("a_existing_tray");
        let g_week_only = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Week-Only Craft Group".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("g_week_only");

        let week = "2026-03-09";
        // Populate week 2026-03-09 with note, Day Off on Monday, extra Saturday, week-only row, overrides, and items
        vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: week.to_string(),
                note: Some("Spring Theme Week".to_string()),
            })
            .expect("week note");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: week.to_string(),
                weekday: 1,
                is_day_off: true,
                reason: Some("Staff Prep".to_string()),
            })
            .expect("monday day off");
        vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: week.to_string(),
                weekday: 6,
                enabled: true,
            })
            .expect("extra saturday");

        // Add week-only row
        let week_after_extra_row = vault
            .upsert_timetable_week_row(UpsertTimetableWeekRowInput {
                week_start_date: week.to_string(),
                row_id: None,
                start_time: "15:30".to_string(),
                end_time: Some("16:00".to_string()),
                default_label: Some("Parent Showcase".to_string()),
            })
            .expect("week-only row");
        let week_only_row_id = week_after_extra_row
            .rows
            .iter()
            .find(|r| r.source_template_row_id.is_none())
            .expect("week-only row exists")
            .id
            .clone();

        // Item + explicit Slot override + freeform note on Row 0 Monday (matched row)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: l_keep.summary.id.clone(),
                target_index: None,
            })
            .expect("add kept lesson");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                freeform_note: Some("Leo's Birthday".to_string()),
                label_override: Some("Special Welcome".to_string()),
                time_override: Some("08:40".to_string()),
                no_plan_needed_override: Some(true),
                clear_no_plan_needed_override: false,
            })
            .expect("slot overrides on row 0 mon");

        // Item on Row 0 Friday (Friday will be removed as non-extra weekday)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 5,
                item_kind: TimetableItemKind::Asset,
                item_id: a_removed_day.id.clone(),
                target_index: None,
            })
            .expect("add friday asset");

        // Item on Row 2 Wednesday (Row 2 will be removed from template)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week.to_string(),
                week_row_id: row2_tid.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::Lesson,
                item_id: l_removed_row.summary.id.clone(),
                target_index: None,
            })
            .expect("add removed row lesson");

        // Item on Row 2 Friday (BOTH removed row AND removed weekday -> must move to tray ONCE)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week.to_string(),
                week_row_id: row2_tid.clone(),
                weekday: 5,
                item_kind: TimetableItemKind::Asset,
                item_id: a_intersection.id.clone(),
                target_index: None,
            })
            .expect("add intersection asset");

        // Item on Row 0 Extra Saturday (Saturday is extra day -> must stay on Saturday!)
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 6,
                item_kind: TimetableItemKind::Asset,
                item_id: a_extra_day.id.clone(),
                target_index: None,
            })
            .expect("add extra sat asset");

        // Item on week-only row Tuesday -> must be preserved
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: week.to_string(),
                week_row_id: week_only_row_id.clone(),
                weekday: 2,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: g_week_only.id.clone(),
                target_index: None,
            })
            .expect("add week-only group");

        // Existing Unscheduled Tray item
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: week.to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: a_existing_tray.id.clone(),
                target_index: None,
            })
            .expect("add existing tray item");

        // Now edit the live Schedule Template:
        // - Remove Friday (5), add Sunday (7) -> active_weekdays = [1, 2, 3, 4, 7]
        // - Reorder: Row 1 (IB) first (update Tue slot from P.E. no_plan=true to Art no_plan=false)
        // - Row 0 (Circle Time) second with updated time 08:15-08:50 and default_label "Morning Circle"
        // - Remove Row 2 (Music)
        // - Add brand new Row 3 (11:30 Story Time)
        let template_v2 = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 7],
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: Some(row1_tid.clone()),
                        start_time: "09:30".to_string(),
                        end_time: Some("10:15".to_string()),
                        default_label: Some("Inquiry".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 2,
                            label_override: Some("Art Studio".to_string()),
                            no_plan_needed: false,
                        }],
                    },
                    ScheduleTemplateRowInput {
                        id: Some(row0_tid.clone()),
                        start_time: "08:15".to_string(),
                        end_time: Some("08:50".to_string()),
                        default_label: Some("Morning Circle".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 3,
                            label_override: Some("Library Visit".to_string()),
                            no_plan_needed: true,
                        }],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "11:30".to_string(),
                        end_time: Some("12:00".to_string()),
                        default_label: Some("Story Time".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("save v2 template");
        let new_story_tid = template_v2.rows[2].id.clone();

        // Snapshot before sync MUST report template_differs = true and NOT auto-overwrite week
        let snap_before = vault
            .get_timetable_snapshot(Some(week))
            .expect("snapshot before apply");
        assert!(snap_before.template_differs);
        assert_eq!(snap_before.week.days.len(), 6); // Mon..Fri + extra Sat

        // Apply current schedule
        let synced = vault
            .apply_schedule_template_to_week(week)
            .expect("apply schedule template");

        // Snapshot after sync MUST report template_differs = false
        let snap_after = vault
            .get_timetable_snapshot(Some(week))
            .expect("snapshot after apply");
        assert!(!snap_after.template_differs);

        // Week note preserved
        assert_eq!(synced.note.as_deref(), Some("Spring Theme Week"));

        // Days: Mon, Tue, Wed, Thu (template), Sat (preserved extra day), Sun (new template day); Friday removed
        let weekdays: Vec<u8> = synced.days.iter().map(|d| d.weekday).collect();
        assert_eq!(weekdays, vec![1, 2, 3, 4, 6, 7]);
        let mon = synced.days.iter().find(|d| d.weekday == 1).unwrap();
        assert!(mon.is_day_off, "existing Day Off flag preserved");
        assert_eq!(mon.day_off_reason.as_deref(), Some("Staff Prep"));
        let sat = synced.days.iter().find(|d| d.weekday == 6).unwrap();
        assert!(sat.is_extra_day, "existing extra Saturday preserved");
        let sun = synced.days.iter().find(|d| d.weekday == 7).unwrap();
        assert!(!sun.is_extra_day);
        assert!(!sun.is_day_off);

        // Rows: 3 template rows in new template order + 1 preserved week-only row = 4 rows
        assert_eq!(synced.rows.len(), 4);
        assert_eq!(
            synced.rows[0].source_template_row_id.as_deref(),
            Some(row1_tid.as_str())
        );
        assert_eq!(synced.rows[0].start_time, "09:30");
        assert_eq!(synced.rows[0].default_label.as_deref(), Some("Inquiry"));
        let row0_tue = synced.rows[0]
            .slots
            .iter()
            .find(|s| s.weekday == 2)
            .unwrap();
        assert_eq!(row0_tue.base_label.as_deref(), Some("Art Studio"));
        assert_eq!(row0_tue.effective_label.as_deref(), Some("Art Studio"));
        assert!(!row0_tue.base_no_plan_needed);
        assert!(!row0_tue.effective_no_plan_needed);

        // Second row is matched Circle Time -> Morning Circle
        assert_eq!(
            synced.rows[1].source_template_row_id.as_deref(),
            Some(row0_tid.as_str())
        );
        assert_eq!(synced.rows[1].start_time, "08:15");
        assert_eq!(synced.rows[1].end_time.as_deref(), Some("08:50"));
        assert_eq!(
            synced.rows[1].default_label.as_deref(),
            Some("Morning Circle")
        );
        // Monday slot kept its Lesson, freeform note, AND explicit overrides
        let circle_mon = synced.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 1)
            .unwrap();
        assert_eq!(circle_mon.items.len(), 1);
        assert_eq!(target_title(&circle_mon.items[0].target), "Kept Circle Lesson");
        assert_eq!(circle_mon.freeform_note.as_deref(), Some("Leo's Birthday"));
        assert_eq!(circle_mon.label_override.as_deref(), Some("Special Welcome"));
        assert_eq!(circle_mon.effective_label.as_deref(), Some("Special Welcome"));
        assert_eq!(circle_mon.time_override.as_deref(), Some("08:40"));
        assert_eq!(circle_mon.no_plan_needed_override, Some(true));
        assert!(circle_mon.effective_no_plan_needed);

        // Wednesday slot on Morning Circle got new template base_label & base_no_plan_needed
        let circle_wed = synced.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 3)
            .unwrap();
        assert_eq!(circle_wed.base_label.as_deref(), Some("Library Visit"));
        assert!(circle_wed.base_no_plan_needed);
        assert!(circle_wed.effective_no_plan_needed);

        // Extra Saturday kept its placed item on matched row!
        let circle_sat = synced.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 6)
            .unwrap();
        assert_eq!(circle_sat.items.len(), 1);
        assert_eq!(
            target_title(&circle_sat.items[0].target),
            "Extra Saturday Asset"
        );

        // Third row is brand new Story Time template row
        assert_eq!(
            synced.rows[2].source_template_row_id.as_deref(),
            Some(new_story_tid.as_str())
        );
        assert_eq!(synced.rows[2].start_time, "11:30");
        assert_eq!(synced.rows[2].default_label.as_deref(), Some("Story Time"));

        // Fourth row is preserved week-only row with its Asset Group
        assert_eq!(synced.rows[3].id, week_only_row_id);
        assert_eq!(synced.rows[3].source_template_row_id, None);
        let showcase_tue = synced.rows[3]
            .slots
            .iter()
            .find(|s| s.weekday == 2)
            .unwrap();
        assert_eq!(showcase_tue.items.len(), 1);
        assert_eq!(
            target_title(&showcase_tue.items[0].target),
            "Week-Only Craft Group"
        );

        // Unscheduled Tray contains existing tray item + 3 displaced items (each moved ONCE)
        let tray_titles: Vec<&str> = synced
            .unscheduled_items
            .iter()
            .map(|item| target_title(&item.target))
            .collect();
        assert_eq!(tray_titles.len(), 4);
        assert_eq!(tray_titles[0], "Existing Tray Backup");
        assert!(tray_titles.contains(&"Removed Friday Asset"));
        assert!(tray_titles.contains(&"Removed Row Lesson"));
        assert!(tray_titles.contains(&"Intersection Asset"));
    }

    #[test]
    fn apply_schedule_template_on_untouched_week_leaves_it_unmaterialized() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("ApplyUntouchedVault")).expect("vault");
        seed_three_row_template(&mut vault);

        let result = vault
            .apply_schedule_template_to_week("2026-03-16")
            .expect("apply on untouched week");
        assert!(!result.is_materialized);
        assert_eq!(result.rows.len(), 3);
    }

    #[test]
    fn previous_week_has_content_detects_items_notes_and_tray_and_ignores_day_off_or_week_note_only()
    {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("PrevHasContentVault")).expect("vault");
        let template = seed_three_row_template(&mut vault);
        let row0_tid = template.rows[0].id.clone();

        let prev_week = "2026-03-09";
        let target_week = "2026-03-16";

        // Untouched previous week -> false
        assert!(
            !vault
                .get_timetable_snapshot(Some(target_week))
                .expect("snap")
                .previous_week_has_content
        );

        // Week note + Day Off only -> still false
        vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: prev_week.to_string(),
                note: Some("Holiday Week".to_string()),
            })
            .expect("week note");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: prev_week.to_string(),
                weekday: 1,
                is_day_off: true,
                reason: Some("National Day".to_string()),
            })
            .expect("day off");
        assert!(
            !vault
                .get_timetable_snapshot(Some(target_week))
                .expect("snap")
                .previous_week_has_content
        );

        // Slot freeform note -> true
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 2,
                freeform_note: Some("Bring aprons".to_string()),
                ..Default::default()
            })
            .expect("set note");
        assert!(
            vault
                .get_timetable_snapshot(Some(target_week))
                .expect("snap")
                .previous_week_has_content
        );

        // Clearing Slot freeform note -> back to false
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row0_tid,
                weekday: 2,
                freeform_note: Some("".to_string()),
                ..Default::default()
            })
            .expect("clear note");
        assert!(
            !vault
                .get_timetable_snapshot(Some(target_week))
                .expect("snap")
                .previous_week_has_content
        );

        // Unscheduled Tray item -> true
        let asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Backup Rhyme".to_string(),
                notes_markdown: "Clap twice".to_string(),
                ..Default::default()
            })
            .expect("asset");
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: prev_week.to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: asset.id,
                target_index: None,
            })
            .expect("add tray");
        assert!(
            vault
                .get_timetable_snapshot(Some(target_week))
                .expect("snap")
                .previous_week_has_content
        );
    }

    #[test]
    fn copy_previous_week_matches_rows_overflows_unmatched_and_extra_day_items_and_omits_day_off() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("CopyPrevWeekVault")).expect("vault");
        let template_v1 = seed_three_row_template(&mut vault);
        let row0_tid = template_v1.rows[0].id.clone(); // Circle Time
        let row1_tid = template_v1.rows[1].id.clone(); // IB
        let row2_tid = template_v1.rows[2].id.clone(); // Music (will be removed before target week!)

        let l_circle = vault
            .create_lesson(CreateLessonInput {
                title: "Morning Greeting Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("l_circle");
        let a_song = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Hello Song Asset".to_string(),
                notes_markdown: "Sing loudly".to_string(),
                ..Default::default()
            })
            .expect("a_song");
        let g_craft = vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Spring Craft Group".to_string()),
                asset_ids: vec![],
                theme_ids: vec![],
                tag_names: vec![],
            })
            .expect("g_craft");
        let l_removed_row = vault
            .create_lesson(CreateLessonInput {
                title: "Old Music Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("l_removed_row");
        let a_extra_sat = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Saturday Make-up Song".to_string(),
                notes_markdown: "Sat only".to_string(),
                ..Default::default()
            })
            .expect("a_extra_sat");
        let a_tray = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Prior Tray Backup".to_string(),
                notes_markdown: "Rainy day game".to_string(),
                ..Default::default()
            })
            .expect("a_tray");

        let prev_week = "2026-03-09";
        let target_week = "2026-03-16";

        // Populate previous week:
        // - Week note (should NOT be copied)
        // - Monday Day Off with reason (should NOT be copied)
        // - Extra Saturday with an Asset (should overflow to target Unscheduled Tray since target is Mon-Fri)
        // - Row 0 Mon: Lesson + Asset + freeform note
        // - Row 1 Wed: Asset Group + freeform note
        // - Row 2 Tue: Lesson (Row 2 will be removed from template before copying to target -> overflow to Tray!)
        // - Unscheduled Tray: Prior Tray Backup
        vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: prev_week.to_string(),
                note: Some("Last Week Note".to_string()),
            })
            .expect("prev week note");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: prev_week.to_string(),
                weekday: 1,
                is_day_off: true,
                reason: Some("Public Holiday".to_string()),
            })
            .expect("prev mon day off");
        vault
            .toggle_timetable_extra_day(ToggleTimetableExtraDayInput {
                week_start_date: prev_week.to_string(),
                weekday: 6,
                enabled: true,
            })
            .expect("prev extra sat");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: l_circle.summary.id.clone(),
                target_index: None,
            })
            .expect("add row0 mon lesson");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Asset,
                item_id: a_song.id.clone(),
                target_index: None,
            })
            .expect("add row0 mon song");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                freeform_note: Some("Bring cushions".to_string()),
                ..Default::default()
            })
            .expect("row0 mon note");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row1_tid.clone(),
                weekday: 3,
                item_kind: TimetableItemKind::AssetGroup,
                item_id: g_craft.id.clone(),
                target_index: None,
            })
            .expect("add row1 wed group");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row1_tid.clone(),
                weekday: 3,
                freeform_note: Some("Wear smocks".to_string()),
                ..Default::default()
            })
            .expect("row1 wed note");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row2_tid,
                weekday: 2,
                item_kind: TimetableItemKind::Lesson,
                item_id: l_removed_row.summary.id.clone(),
                target_index: None,
            })
            .expect("add row2 tue lesson");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: prev_week.to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 6,
                item_kind: TimetableItemKind::Asset,
                item_id: a_extra_sat.id.clone(),
                target_index: None,
            })
            .expect("add extra sat asset");

        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: prev_week.to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: a_tray.id.clone(),
                target_index: None,
            })
            .expect("add prior tray item");

        // Now edit template before touching target_week:
        // Reorder Row 1 (IB) before Row 0 (Circle Time), and remove Row 2 (Music).
        // Untouched target_week inherits [Row 1, Row 0] on Mon..Fri.
        vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5],
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: Some(row1_tid.clone()),
                        start_time: "09:00".to_string(),
                        end_time: None,
                        default_label: Some("IB".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: Some(row0_tid.clone()),
                        start_time: "08:30".to_string(),
                        end_time: None,
                        default_label: Some("Circle Time".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("update template before copy");

        // Target week is untouched prior to copy
        let before = vault.get_timetable_week(target_week).expect("before");
        assert!(!before.is_materialized);

        // Copy from previous week (passing Wednesday 2026-03-18 to verify Monday normalization)
        let copied = vault
            .copy_previous_timetable_week("2026-03-18")
            .expect("copy previous week");
        assert_eq!(copied.week_start_date, target_week);
        assert!(copied.is_materialized);

        // Week note & Day Off flags were NOT copied!
        assert_eq!(copied.note, None);
        assert_eq!(copied.days.len(), 5);
        for day in &copied.days {
            assert!(!day.is_day_off, "prior Day Off must not be copied");
            assert_eq!(day.day_off_reason, None);
        }

        // Row matching by source_template_row_id worked across reordered rows:
        // Target Row 0 is IB (row1_tid), Target Row 1 is Circle Time (row0_tid)
        assert_eq!(
            copied.rows[0].source_template_row_id.as_deref(),
            Some(row1_tid.as_str())
        );
        let target_ib_wed = copied.rows[0]
            .slots
            .iter()
            .find(|s| s.weekday == 3)
            .unwrap();
        assert_eq!(target_ib_wed.items.len(), 1);
        assert_eq!(
            target_title(&target_ib_wed.items[0].target),
            "Spring Craft Group"
        );
        assert_eq!(target_ib_wed.freeform_note.as_deref(), Some("Wear smocks"));

        assert_eq!(
            copied.rows[1].source_template_row_id.as_deref(),
            Some(row0_tid.as_str())
        );
        let target_circle_mon = copied.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 1)
            .unwrap();
        let mon_titles: Vec<&str> = target_circle_mon
            .items
            .iter()
            .map(|i| target_title(&i.target))
            .collect();
        assert_eq!(
            mon_titles,
            vec!["Morning Greeting Lesson", "Hello Song Asset"]
        );
        assert_eq!(
            target_circle_mon.freeform_note.as_deref(),
            Some("Bring cushions")
        );

        // Unscheduled Tray received: overflow from removed Row 2 + overflow from inactive extra Saturday + prior tray item
        let tray_titles: Vec<&str> = copied
            .unscheduled_items
            .iter()
            .map(|i| target_title(&i.target))
            .collect();
        assert_eq!(tray_titles.len(), 3);
        assert!(tray_titles.contains(&"Old Music Lesson"));
        assert!(tray_titles.contains(&"Saturday Make-up Song"));
        assert!(tray_titles.contains(&"Prior Tray Backup"));

        // Previous week remains intact and unmodified (distinct placement IDs)
        let prev_after = vault.get_timetable_week(prev_week).expect("prev after");
        assert!(prev_after.days[0].is_day_off);
        assert_eq!(prev_after.note.as_deref(), Some("Last Week Note"));
    }

    #[test]
    fn copy_previous_week_rejects_empty_source_and_preserves_existing_target_content() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("CopyEmptyAndMergeVault")).expect("vault");
        let template = seed_three_row_template(&mut vault);
        let row0_tid = template.rows[0].id.clone();

        // Empty previous week -> validation error and target remains unmaterialized
        let err = vault
            .copy_previous_timetable_week("2026-03-16")
            .expect_err("empty previous week should fail");
        assert!(matches!(err, crate::vault::VaultError::Validation(_)));
        assert!(
            !vault
                .get_timetable_week("2026-03-16")
                .expect("still untouched")
                .is_materialized
        );

        // Populate previous week + pre-populate target week with its own item, note, and Day Off
        let l_prev = vault
            .create_lesson(CreateLessonInput {
                title: "Prev Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("l_prev");
        let l_existing = vault
            .create_lesson(CreateLessonInput {
                title: "Existing Target Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("l_existing");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: l_prev.summary.id,
                target_index: None,
            })
            .expect("prev item");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-09".to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                freeform_note: Some("Prev note".to_string()),
                ..Default::default()
            })
            .expect("prev note");

        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2026-03-16".to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: l_existing.summary.id,
                target_index: None,
            })
            .expect("target item");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2026-03-16".to_string(),
                week_row_id: row0_tid,
                weekday: 1,
                freeform_note: Some("Target note".to_string()),
                ..Default::default()
            })
            .expect("target note");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2026-03-16".to_string(),
                weekday: 5,
                is_day_off: true,
                reason: Some("Target Friday Off".to_string()),
            })
            .expect("target friday day off");

        let merged = vault
            .copy_previous_timetable_week("2026-03-16")
            .expect("copy into existing target week");

        let mon_slot = merged.rows[0]
            .slots
            .iter()
            .find(|s| s.weekday == 1)
            .unwrap();
        let titles: Vec<&str> = mon_slot
            .items
            .iter()
            .map(|i| target_title(&i.target))
            .collect();
        assert_eq!(titles, vec!["Existing Target Lesson", "Prev Lesson"]);
        assert_eq!(
            mon_slot.freeform_note.as_deref(),
            Some("Target note\nPrev note")
        );

        let fri = merged.days.iter().find(|d| d.weekday == 5).unwrap();
        assert!(fri.is_day_off);
        assert_eq!(fri.day_off_reason.as_deref(), Some("Target Friday Off"));
    }

    #[test]
    fn copy_timetable_week_copies_historical_week_and_rejects_same_or_empty_source() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("CopyHistoricalVault")).expect("vault");
        let template = seed_three_row_template(&mut vault);
        let row0_tid = template.rows[0].id.clone();

        // Rejects identical normalized source and target weeks (Tuesday & Friday of same week)
        let same_week_err = vault
            .copy_timetable_week("2026-03-10", "2026-03-13")
            .expect_err("identical normalized weeks must be rejected");
        assert!(matches!(same_week_err, crate::vault::VaultError::Validation(_)));
        assert!(
            !vault
                .get_timetable_week("2026-03-09")
                .expect("untouched")
                .is_materialized
        );

        // Rejects empty historical source week and leaves target unmaterialized
        let empty_err = vault
            .copy_timetable_week("2025-11-10", "2026-03-16")
            .expect_err("empty source week must be rejected");
        assert!(matches!(empty_err, crate::vault::VaultError::Validation(_)));
        assert!(
            !vault
                .get_timetable_week("2026-03-16")
                .expect("target stays untouched")
                .is_materialized
        );

        // Seed a historical week (2025-11-10) with scheduled Lesson, Slot note, Unscheduled Tray item,
        // Day Off, and week note
        let rain_lesson = vault
            .create_lesson(CreateLessonInput {
                title: "November Rain Lesson".to_string(),
                theme_ids: vec![],
            })
            .expect("rain lesson");
        let backup_asset = vault
            .create_text_asset(CreateTextAssetInput {
                title: "Weather Song Sheet".to_string(),
                notes_markdown: "Sing together.".to_string(),
                theme_ids: None,
                tag_names: vec![],
                lesson_id: None,
                group_id: None,
            })
            .expect("backup asset");

        vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2025-11-10".to_string(),
                note: Some("November Weather Theme".to_string()),
            })
            .expect("source week note");
        vault
            .set_timetable_day_off(SetTimetableDayOffInput {
                week_start_date: "2025-11-10".to_string(),
                weekday: 3,
                is_day_off: true,
                reason: Some("Historical Holiday".to_string()),
            })
            .expect("source day off");
        vault
            .add_timetable_slot_item(AddTimetableSlotItemInput {
                week_start_date: "2025-11-10".to_string(),
                week_row_id: row0_tid.clone(),
                weekday: 1,
                item_kind: TimetableItemKind::Lesson,
                item_id: rain_lesson.summary.id.clone(),
                target_index: None,
            })
            .expect("source slot item");
        vault
            .update_timetable_slot(UpdateTimetableSlotInput {
                week_start_date: "2025-11-10".to_string(),
                week_row_id: row0_tid,
                weekday: 1,
                freeform_note: Some("Bring umbrellas".to_string()),
                ..Default::default()
            })
            .expect("source slot note");
        vault
            .add_timetable_unscheduled_item(AddTimetableUnscheduledItemInput {
                week_start_date: "2025-11-10".to_string(),
                item_kind: TimetableItemKind::Asset,
                item_id: backup_asset.id,
                target_index: None,
            })
            .expect("source tray item");

        // Copy using mid-week dates for both source (Wed 2025-11-12) and target (Thu 2026-03-19)
        let copied = vault
            .copy_timetable_week("2025-11-12", "2026-03-19")
            .expect("copy historical week");
        assert_eq!(copied.week_start_date, "2026-03-16");
        assert!(copied.is_materialized);
        assert_eq!(copied.note, None);
        assert!(copied.days.iter().all(|d| !d.is_day_off));

        let mon_slot = copied.rows[0]
            .slots
            .iter()
            .find(|s| s.weekday == 1)
            .unwrap();
        assert_eq!(mon_slot.items.len(), 1);
        assert_eq!(target_title(&mon_slot.items[0].target), "November Rain Lesson");
        assert_eq!(mon_slot.freeform_note.as_deref(), Some("Bring umbrellas"));

        assert_eq!(copied.unscheduled_items.len(), 1);
        assert_eq!(
            target_title(&copied.unscheduled_items[0].target),
            "Weather Song Sheet"
        );
    }
}
