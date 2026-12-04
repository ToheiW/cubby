mod template;
mod weeks;

use chrono::{Datelike, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use super::VaultError;

pub const DEFAULT_ACTIVE_WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateSlot {
    pub weekday: u8,
    pub label_override: Option<String>,
    pub no_plan_needed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateRow {
    pub id: String,
    pub start_time: String,
    pub end_time: Option<String>,
    pub default_label: Option<String>,
    pub sort_order: i64,
    pub slots: Vec<ScheduleTemplateSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplate {
    pub active_weekdays: Vec<u8>,
    pub rows: Vec<ScheduleTemplateRow>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateSlotInput {
    pub weekday: u8,
    #[serde(default)]
    #[specta(optional)]
    pub label_override: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub no_plan_needed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleTemplateRowInput {
    #[serde(default)]
    #[specta(optional)]
    pub id: Option<String>,
    pub start_time: String,
    #[serde(default)]
    #[specta(optional)]
    pub end_time: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub default_label: Option<String>,
    #[serde(default)]
    #[specta(optional)]
    pub slots: Vec<ScheduleTemplateSlotInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveScheduleTemplateInput {
    pub active_weekdays: Vec<u8>,
    pub rows: Vec<ScheduleTemplateRowInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeekDay {
    pub weekday: u8,
    pub date: String,
    pub is_extra_day: bool,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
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
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableWeek {
    pub week_start_date: String,
    pub note: Option<String>,
    pub is_materialized: bool,
    pub days: Vec<TimetableWeekDay>,
    pub rows: Vec<TimetableWeekRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableSnapshot {
    pub template: ScheduleTemplate,
    pub week: TimetableWeek,
    pub template_differs: bool,
    pub previous_week_has_content: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SetTimetableWeekNoteInput {
    pub week_start_date: String,
    #[serde(default)]
    #[specta(optional)]
    pub note: Option<String>,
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

pub(super) fn validate_time_hhmm(raw: &str, field_name: &str) -> Result<String, VaultError> {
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

pub(super) fn normalize_week_start_date(raw: &str) -> Result<NaiveDate, VaultError> {
    let trimmed = raw.trim();
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        VaultError::Validation(format!(
            "Timetable week date must use YYYY-MM-DD format, got '{trimmed}'."
        ))
    })?;
    let offset = i64::from(date.weekday().num_days_from_monday());
    Ok(date - Duration::days(offset))
}

pub(super) fn resolve_week_start_date(raw: Option<&str>) -> Result<NaiveDate, VaultError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(value) => normalize_week_start_date(value),
        None => {
            let today = Local::now().date_naive();
            let offset = i64::from(today.weekday().num_days_from_monday());
            Ok(today - Duration::days(offset))
        }
    }
}

pub(super) fn format_iso_date(date: NaiveDate) -> String {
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
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::vault::Vault;

    fn sample_template_input() -> SaveScheduleTemplateInput {
        SaveScheduleTemplateInput {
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
                    end_time: None,
                    default_label: Some("IB".to_string()),
                    slots: vec![
                        ScheduleTemplateSlotInput {
                            weekday: 2,
                            label_override: Some("P.E.".to_string()),
                            no_plan_needed: true,
                        },
                        ScheduleTemplateSlotInput {
                            weekday: 3,
                            label_override: Some("Music".to_string()),
                            no_plan_needed: false,
                        },
                    ],
                },
            ],
        }
    }

    #[test]
    fn default_schedule_template_is_mon_to_fri_empty_and_read_only() {
        let dir = TempDir::new().expect("temp dir");
        let vault = Vault::create(&dir.path().join("DefaultTemplateVault")).expect("create vault");

        let template = vault
            .get_schedule_template()
            .expect("get default schedule template");
        assert_eq!(template.active_weekdays, vec![1, 2, 3, 4, 5]);
        assert!(template.rows.is_empty());
        assert_eq!(template.updated_at, None);

        let config_rows: i64 = vault
            .conn()
            .query_row("SELECT COUNT(*) FROM schedule_template_config", [], |r| {
                r.get(0)
            })
            .expect("count config");
        assert_eq!(config_rows, 0, "reading default template must not write to SQLite");
    }

    #[test]
    fn save_schedule_template_persists_weekdays_rows_slots_and_preserves_row_ids_on_reorder() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("TemplateCrudVault")).expect("create vault");

        let saved = vault
            .save_schedule_template(sample_template_input())
            .expect("save template");
        assert_eq!(saved.active_weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(saved.rows.len(), 2);
        assert!(saved.updated_at.is_some());

        let circle_id = saved.rows[0].id.clone();
        let ib_id = saved.rows[1].id.clone();
        assert_eq!(saved.rows[0].start_time, "08:30");
        assert_eq!(saved.rows[0].end_time.as_deref(), Some("09:00"));
        assert_eq!(saved.rows[0].default_label.as_deref(), Some("Circle Time"));
        assert_eq!(saved.rows[0].slots.len(), 5);

        // Verify per-weekday overrides on second row
        let tue_slot = saved.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 2)
            .expect("tuesday slot");
        assert_eq!(tue_slot.label_override.as_deref(), Some("P.E."));
        assert!(tue_slot.no_plan_needed);
        let wed_slot = saved.rows[1]
            .slots
            .iter()
            .find(|s| s.weekday == 3)
            .expect("wednesday slot");
        assert_eq!(wed_slot.label_override.as_deref(), Some("Music"));
        assert!(!wed_slot.no_plan_needed);

        // Reorder rows, edit existing row, add Saturday, and append a brand new row
        let updated = vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![6, 1, 2, 3, 4, 5, 1], // unsorted + dup -> normalized
                rows: vec![
                    ScheduleTemplateRowInput {
                        id: Some(ib_id.clone()),
                        start_time: "09:45".to_string(),
                        end_time: Some("10:30".to_string()),
                        default_label: Some("Inquiry".to_string()),
                        slots: vec![ScheduleTemplateSlotInput {
                            weekday: 6,
                            label_override: Some("Saturday Club".to_string()),
                            no_plan_needed: false,
                        }],
                    },
                    ScheduleTemplateRowInput {
                        id: Some(circle_id.clone()),
                        start_time: "08:45".to_string(),
                        end_time: None,
                        default_label: Some("Morning Circle".to_string()),
                        slots: vec![],
                    },
                    ScheduleTemplateRowInput {
                        id: None,
                        start_time: "14:00".to_string(),
                        end_time: Some("14:45".to_string()),
                        default_label: Some("Story Time".to_string()),
                        slots: vec![],
                    },
                ],
            })
            .expect("update template");

        assert_eq!(updated.active_weekdays, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(updated.rows.len(), 3);
        assert_eq!(updated.rows[0].id, ib_id, "existing row id preserved on reorder");
        assert_eq!(updated.rows[0].sort_order, 0);
        assert_eq!(updated.rows[0].start_time, "09:45");
        assert_eq!(updated.rows[1].id, circle_id, "existing row id preserved on reorder");
        assert_eq!(updated.rows[1].sort_order, 1);
        assert_eq!(updated.rows[1].end_time, None);
        assert_ne!(updated.rows[2].id, ib_id);
        assert_ne!(updated.rows[2].id, circle_id);
        assert_eq!(updated.rows[2].sort_order, 2);

        let sat_slot = updated.rows[0]
            .slots
            .iter()
            .find(|s| s.weekday == 6)
            .expect("saturday slot");
        assert_eq!(sat_slot.label_override.as_deref(), Some("Saturday Club"));
    }

    #[test]
    fn save_schedule_template_rejects_invalid_weekdays_times_and_duplicate_row_ids() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("TemplateValidationVault")).expect("create vault");

        let empty_days = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![],
            rows: vec![],
        });
        assert!(matches!(empty_days, Err(VaultError::Validation(_))));

        let bad_day = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 8],
            rows: vec![],
        });
        assert!(matches!(bad_day, Err(VaultError::Validation(_))));

        let bad_time = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2],
            rows: vec![ScheduleTemplateRowInput {
                id: None,
                start_time: "25:00".to_string(),
                end_time: None,
                default_label: None,
                slots: vec![],
            }],
        });
        assert!(matches!(bad_time, Err(VaultError::Validation(_))));

        let dup_id = vault.save_schedule_template(SaveScheduleTemplateInput {
            active_weekdays: vec![1, 2],
            rows: vec![
                ScheduleTemplateRowInput {
                    id: Some("same".to_string()),
                    start_time: "08:30".to_string(),
                    end_time: None,
                    default_label: None,
                    slots: vec![],
                },
                ScheduleTemplateRowInput {
                    id: Some("same".to_string()),
                    start_time: "09:30".to_string(),
                    end_time: None,
                    default_label: None,
                    slots: vec![],
                },
            ],
        });
        assert!(matches!(dup_id, Err(VaultError::Validation(_))));
    }

    #[test]
    fn untouched_week_projects_live_template_without_writes_and_materialized_week_isolates_snapshot() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault =
            Vault::create(&dir.path().join("LazySnapshotVault")).expect("create vault");

        let template_v1 = vault
            .save_schedule_template(sample_template_input())
            .expect("save v1 template");
        let row0_id = template_v1.rows[0].id.clone();
        let row1_id = template_v1.rows[1].id.clone();

        // Reading a Wednesday date normalizes to Monday 2026-03-09 without writing to SQLite
        let projected = vault
            .get_timetable_week("2026-03-11")
            .expect("project untouched week");
        assert_eq!(projected.week_start_date, "2026-03-09");
        assert!(!projected.is_materialized);
        assert_eq!(projected.note, None);
        assert_eq!(projected.days.len(), 5);
        assert_eq!(projected.days[0].date, "2026-03-09");
        assert_eq!(projected.days[4].date, "2026-03-13");
        assert_eq!(projected.rows.len(), 2);
        assert_eq!(
            projected.rows[1].slots[0].effective_label.as_deref(),
            Some("IB")
        );
        assert_eq!(
            projected.rows[1].slots[1].effective_label.as_deref(),
            Some("P.E.")
        );
        assert!(projected.rows[1].slots[1].effective_no_plan_needed);

        let persisted_weeks: i64 = vault
            .conn()
            .query_row("SELECT COUNT(*) FROM timetable_weeks", [], |r| r.get(0))
            .expect("count timetable_weeks");
        assert_eq!(
            persisted_weeks, 0,
            "reading an untouched week must not write rows to SQLite"
        );

        // Mutating week 2026-03-09 via set_timetable_week_note materializes its snapshot atomically
        let materialized = vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2026-03-11".to_string(),
                note: Some("  Spring Showcase Week  ".to_string()),
            })
            .expect("set week note");
        assert_eq!(materialized.week_start_date, "2026-03-09");
        assert!(materialized.is_materialized);
        assert_eq!(materialized.note.as_deref(), Some("Spring Showcase Week"));
        assert_eq!(materialized.rows.len(), 2);
        assert_eq!(
            materialized.rows[0].source_template_row_id.as_deref(),
            Some(row0_id.as_str())
        );
        assert_eq!(
            materialized.rows[1].source_template_row_id.as_deref(),
            Some(row1_id.as_str())
        );
        assert_ne!(
            materialized.rows[0].id, row0_id,
            "materialized week rows get distinct primary keys"
        );

        let snap_before_edit = vault
            .get_timetable_snapshot(Some("2026-03-09"))
            .expect("snapshot before template edit");
        assert!(!snap_before_edit.template_differs);
        assert!(!snap_before_edit.previous_week_has_content);

        // Edit the live Schedule Template for a new school year (different times, removed row, added Saturday)
        vault
            .save_schedule_template(SaveScheduleTemplateInput {
                active_weekdays: vec![1, 2, 3, 4, 5, 6],
                rows: vec![ScheduleTemplateRowInput {
                    id: Some(row0_id.clone()),
                    start_time: "08:00".to_string(),
                    end_time: Some("08:45".to_string()),
                    default_label: Some("New Year Arrival".to_string()),
                    slots: vec![],
                }],
            })
            .expect("save v2 template");

        // Untouched future week (2026-03-16) immediately inherits the updated Schedule Template
        let future_snap = vault
            .get_timetable_snapshot(Some("2026-03-16"))
            .expect("future untouched week");
        assert!(!future_snap.week.is_materialized);
        assert!(!future_snap.template_differs);
        assert_eq!(future_snap.week.days.len(), 6);
        assert_eq!(future_snap.week.rows.len(), 1);
        assert_eq!(future_snap.week.rows[0].start_time, "08:00");
        assert_eq!(
            future_snap.week.rows[0].default_label.as_deref(),
            Some("New Year Arrival")
        );

        // Materialized week (2026-03-09) stays isolated with its saved layout & flags template_differs
        let past_snap = vault
            .get_timetable_snapshot(Some("2026-03-09"))
            .expect("materialized week after template edit");
        assert!(past_snap.week.is_materialized);
        assert!(past_snap.template_differs);
        assert_eq!(past_snap.week.days.len(), 5);
        assert_eq!(past_snap.week.rows.len(), 2);
        assert_eq!(past_snap.week.rows[0].start_time, "08:30");
        assert_eq!(
            past_snap.week.rows[0].default_label.as_deref(),
            Some("Circle Time")
        );
        assert_eq!(
            past_snap.week.rows[1].slots[1].effective_label.as_deref(),
            Some("P.E.")
        );
        assert!(past_snap.week.rows[1].slots[1].effective_no_plan_needed);
        assert_eq!(
            past_snap.week.note.as_deref(),
            Some("Spring Showcase Week")
        );

        // Clearing note updates the existing materialized week cleanly without duplicating rows
        let cleared = vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2026-03-09".to_string(),
                note: Some("   ".to_string()),
            })
            .expect("clear note");
        assert_eq!(cleared.note, None);
        assert_eq!(cleared.rows.len(), 2);
    }
}
