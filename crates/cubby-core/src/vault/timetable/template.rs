use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use super::{
    normalize_optional_text, validate_time_hhmm, validate_weekday, SaveScheduleTemplateInput,
    ScheduleTemplate, ScheduleTemplateRow, ScheduleTemplateSlot, DEFAULT_ACTIVE_WEEKDAYS,
};
use crate::vault::{Vault, VaultError};

fn parse_active_weekdays(raw: &str) -> Vec<u8> {
    let parsed: Vec<u8> = serde_json::from_str(raw).unwrap_or_default();
    let mut set = BTreeSet::new();
    for day in parsed {
        if (1..=7).contains(&day) {
            set.insert(day);
        }
    }
    if set.is_empty() {
        DEFAULT_ACTIVE_WEEKDAYS.to_vec()
    } else {
        set.into_iter().collect()
    }
}

pub(super) fn get_schedule_template_with_conn(
    conn: &Connection,
) -> Result<ScheduleTemplate, VaultError> {
    let config: Option<(String, String)> = conn
        .query_row(
            "SELECT active_weekdays, updated_at FROM schedule_template_config WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    let (active_weekdays, updated_at) = match config {
        Some((raw_days, updated)) => (parse_active_weekdays(&raw_days), Some(updated)),
        None => (DEFAULT_ACTIVE_WEEKDAYS.to_vec(), None),
    };

    struct RawRow {
        id: String,
        start_time: String,
        end_time: Option<String>,
        default_label: Option<String>,
        sort_order: i64,
    }

    let raw_rows: Vec<RawRow> = {
        let mut stmt = conn.prepare(
            "SELECT id, start_time, end_time, default_label, sort_order
             FROM schedule_template_rows
             ORDER BY sort_order ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(RawRow {
                id: row.get(0)?,
                start_time: row.get(1)?,
                end_time: row.get(2)?,
                default_label: row.get(3)?,
                sort_order: row.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    let mut slot_map: HashMap<(String, u8), (Option<String>, bool)> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT template_row_id, weekday, label_override, no_plan_needed
             FROM schedule_template_slots",
        )?;
        let rows = stmt.query_map([], |row| {
            let row_id: String = row.get(0)?;
            let weekday: u8 = row.get(1)?;
            let label_override: Option<String> = row.get(2)?;
            let no_plan_needed: i64 = row.get(3)?;
            Ok((row_id, weekday, label_override, no_plan_needed != 0))
        })?;
        for entry in rows {
            let (row_id, weekday, label_override, no_plan_needed) = entry?;
            slot_map.insert((row_id, weekday), (label_override, no_plan_needed));
        }
    }

    let rows = raw_rows
        .into_iter()
        .map(|row| {
            let slots = active_weekdays
                .iter()
                .map(|&weekday| {
                    let (label_override, no_plan_needed) = slot_map
                        .get(&(row.id.clone(), weekday))
                        .cloned()
                        .unwrap_or((None, false));
                    ScheduleTemplateSlot {
                        weekday,
                        label_override,
                        no_plan_needed,
                    }
                })
                .collect();

            ScheduleTemplateRow {
                id: row.id,
                start_time: row.start_time,
                end_time: row.end_time,
                default_label: row.default_label,
                sort_order: row.sort_order,
                slots,
            }
        })
        .collect();

    Ok(ScheduleTemplate {
        active_weekdays,
        rows,
        updated_at,
    })
}

impl Vault {
    pub fn get_schedule_template(&self) -> Result<ScheduleTemplate, VaultError> {
        get_schedule_template_with_conn(&self.conn)
    }

    pub fn save_schedule_template(
        &mut self,
        input: SaveScheduleTemplateInput,
    ) -> Result<ScheduleTemplate, VaultError> {
        let mut weekday_set = BTreeSet::new();
        for weekday in input.active_weekdays {
            weekday_set.insert(validate_weekday(weekday)?);
        }
        if weekday_set.is_empty() {
            return Err(VaultError::Validation(
                "Schedule Template must have at least one active weekday.".to_string(),
            ));
        }
        let active_weekdays: Vec<u8> = weekday_set.into_iter().collect();

        struct ValidatedRow {
            requested_id: Option<String>,
            start_time: String,
            end_time: Option<String>,
            default_label: Option<String>,
            slots: BTreeMap<u8, (Option<String>, bool)>,
        }

        let mut seen_requested_ids = HashSet::new();
        let mut validated_rows = Vec::with_capacity(input.rows.len());
        for (idx, row) in input.rows.into_iter().enumerate() {
            let requested_id = normalize_optional_text(row.id);
            if let Some(ref id) = requested_id {
                if !seen_requested_ids.insert(id.clone()) {
                    return Err(VaultError::Validation(format!(
                        "Duplicate Schedule Template row id '{id}'."
                    )));
                }
            }

            let start_time =
                validate_time_hhmm(&row.start_time, &format!("Row {} start time", idx + 1))?;
            let end_time = match normalize_optional_text(row.end_time) {
                Some(raw_end) => Some(validate_time_hhmm(
                    &raw_end,
                    &format!("Row {} end time", idx + 1),
                )?),
                None => None,
            };
            let default_label = normalize_optional_text(row.default_label);

            let mut slots = BTreeMap::new();
            for slot in row.slots {
                let weekday = validate_weekday(slot.weekday)?;
                let label_override = normalize_optional_text(slot.label_override);
                if label_override.is_some() || slot.no_plan_needed {
                    slots.insert(weekday, (label_override, slot.no_plan_needed));
                } else {
                    slots.remove(&weekday);
                }
            }

            validated_rows.push(ValidatedRow {
                requested_id,
                start_time,
                end_time,
                default_label,
                slots,
            });
        }

        let now = Utc::now().to_rfc3339();
        let active_weekdays_json = serde_json::to_string(&active_weekdays)?;

        let tx = self.conn.transaction()?;

        tx.execute(
            "INSERT INTO schedule_template_config (id, active_weekdays, updated_at)
             VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET active_weekdays = excluded.active_weekdays, updated_at = excluded.updated_at",
            params![active_weekdays_json, now],
        )?;

        let existing_ids: HashSet<String> = {
            let mut stmt = tx.prepare("SELECT id FROM schedule_template_rows")?;
            let ids = stmt.query_map([], |row| row.get::<_, String>(0))?;
            ids.collect::<Result<HashSet<_>, _>>()?
        };

        let mut kept_ids = HashSet::new();
        for (sort_idx, row) in validated_rows.into_iter().enumerate() {
            let sort_order = sort_idx as i64;
            let row_id = match row.requested_id {
                Some(existing) if existing_ids.contains(&existing) => {
                    tx.execute(
                        "UPDATE schedule_template_rows
                         SET start_time = ?1, end_time = ?2, default_label = ?3, sort_order = ?4, updated_at = ?5
                         WHERE id = ?6",
                        params![
                            row.start_time,
                            row.end_time,
                            row.default_label,
                            sort_order,
                            now,
                            existing
                        ],
                    )?;
                    existing
                }
                _ => {
                    let new_id = Uuid::new_v4().to_string();
                    tx.execute(
                        "INSERT INTO schedule_template_rows (id, start_time, end_time, default_label, sort_order, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![
                            new_id,
                            row.start_time,
                            row.end_time,
                            row.default_label,
                            sort_order,
                            now,
                            now
                        ],
                    )?;
                    new_id
                }
            };

            kept_ids.insert(row_id.clone());

            tx.execute(
                "DELETE FROM schedule_template_slots WHERE template_row_id = ?1",
                params![row_id],
            )?;
            for (weekday, (label_override, no_plan_needed)) in row.slots {
                tx.execute(
                    "INSERT INTO schedule_template_slots (template_row_id, weekday, label_override, no_plan_needed)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![row_id, weekday, label_override, i64::from(no_plan_needed)],
                )?;
            }
        }

        for old_id in existing_ids {
            if !kept_ids.contains(&old_id) {
                tx.execute(
                    "DELETE FROM schedule_template_rows WHERE id = ?1",
                    params![old_id],
                )?;
            }
        }

        tx.commit()?;
        self.get_schedule_template()
    }
}
