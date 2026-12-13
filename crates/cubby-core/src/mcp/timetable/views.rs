use std::collections::HashMap;

use serde::Serialize;

use crate::vault::{
    weekday_name, PrepChecklistDaySummary, TimetablePlacedItem, TimetableWeek, TimetableWeekDay,
    TimetableWeekPrepChecklist, TimetableWeekPrepSummary, TimetableWeekRow, TimetableWriteWarning,
};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpDayPrepReadiness {
    pub total_assets: usize,
    pub ready_assets: usize,
    pub remaining_print_count: usize,
    pub remaining_other_prep_count: usize,
    pub remaining_total_count: usize,
    pub is_ready: bool,
}

impl From<&PrepChecklistDaySummary> for McpDayPrepReadiness {
    fn from(day: &PrepChecklistDaySummary) -> Self {
        Self {
            total_assets: day.total_assets,
            ready_assets: day.ready_assets,
            remaining_print_count: day.remaining_print_count,
            remaining_other_prep_count: day.remaining_other_prep_count,
            remaining_total_count: day.remaining_total_count,
            is_ready: day.is_ready,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpWeekPrepReadiness {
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

impl From<&TimetableWeekPrepChecklist> for McpWeekPrepReadiness {
    fn from(c: &TimetableWeekPrepChecklist) -> Self {
        Self {
            total_scheduled_assets: c.total_scheduled_assets,
            ready_scheduled_assets: c.ready_scheduled_assets,
            remaining_scheduled_print_count: c.remaining_scheduled_print_count,
            remaining_scheduled_other_prep_count: c.remaining_scheduled_other_prep_count,
            remaining_scheduled_total_count: c.remaining_scheduled_total_count,
            total_unscheduled_assets: c.total_unscheduled_assets,
            ready_unscheduled_assets: c.ready_unscheduled_assets,
            remaining_unscheduled_print_count: c.remaining_unscheduled_print_count,
            remaining_unscheduled_other_prep_count: c.remaining_unscheduled_other_prep_count,
            remaining_unscheduled_total_count: c.remaining_unscheduled_total_count,
            total_assets: c.total_assets,
            ready_assets: c.ready_assets,
            remaining_print_count: c.remaining_print_count,
            remaining_other_prep_count: c.remaining_other_prep_count,
            remaining_total_count: c.remaining_total_count,
            is_week_ready: c.is_week_ready,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpTimetableWeekDay {
    pub weekday: u8,
    pub day_name: String,
    pub date: String,
    pub is_extra_day: bool,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prep_readiness: Option<McpDayPrepReadiness>,
}

impl From<TimetableWeekDay> for McpTimetableWeekDay {
    fn from(day: TimetableWeekDay) -> Self {
        Self {
            weekday: day.weekday,
            day_name: weekday_name(day.weekday).to_string(),
            date: day.date,
            is_extra_day: day.is_extra_day,
            is_day_off: day.is_day_off,
            day_off_reason: day.day_off_reason,
            prep_readiness: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpTimetableWeekView {
    pub week_start_date: String,
    pub note: Option<String>,
    pub is_materialized: bool,
    pub template_differs: bool,
    pub days: Vec<McpTimetableWeekDay>,
    pub rows: Vec<TimetableWeekRow>,
    pub unscheduled_items: Vec<TimetablePlacedItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prep_readiness: Option<McpWeekPrepReadiness>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prep_summary: Option<TimetableWeekPrepSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prep_checklist: Option<TimetableWeekPrepChecklist>,
}

impl McpTimetableWeekView {
    pub fn from_week(
        week: TimetableWeek,
        template_differs: bool,
        prep_summary: Option<TimetableWeekPrepSummary>,
    ) -> Self {
        let days = week
            .days
            .into_iter()
            .map(McpTimetableWeekDay::from)
            .collect();
        Self {
            week_start_date: week.week_start_date,
            note: week.note,
            is_materialized: week.is_materialized,
            template_differs,
            days,
            rows: week.rows,
            unscheduled_items: week.unscheduled_items,
            prep_readiness: None,
            prep_summary,
            prep_checklist: None,
        }
    }

    pub fn from_week_with_prep(
        week: TimetableWeek,
        template_differs: bool,
        prep_summary: Option<TimetableWeekPrepSummary>,
        prep_checklist: TimetableWeekPrepChecklist,
        include_full_checklist: bool,
    ) -> Self {
        let day_readiness_by_weekday: HashMap<u8, McpDayPrepReadiness> = prep_checklist
            .days
            .iter()
            .filter(|d| !d.is_day_off)
            .map(|d| (d.weekday, McpDayPrepReadiness::from(d)))
            .collect();

        let days = week
            .days
            .into_iter()
            .map(|day| {
                let mut view_day = McpTimetableWeekDay::from(day);
                if !view_day.is_day_off {
                    view_day.prep_readiness = day_readiness_by_weekday.get(&view_day.weekday).cloned();
                }
                view_day
            })
            .collect();

        let week_readiness = Some(McpWeekPrepReadiness::from(&prep_checklist));
        let full_checklist = if include_full_checklist {
            Some(prep_checklist)
        } else {
            None
        };

        Self {
            week_start_date: week.week_start_date,
            note: week.note,
            is_materialized: week.is_materialized,
            template_differs,
            days,
            rows: week.rows,
            unscheduled_items: week.unscheduled_items,
            prep_readiness: week_readiness,
            prep_summary,
            prep_checklist: full_checklist,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpTimetableWeekMutationResponse {
    pub week: McpTimetableWeekView,
    pub warnings: Vec<TimetableWriteWarning>,
}
