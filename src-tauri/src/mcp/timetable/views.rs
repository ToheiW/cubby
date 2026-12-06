use serde::Serialize;

use crate::mcp::timetable::parsing::weekday_display_name;
use crate::vault::{
    TimetablePlacedItem, TimetableWeek, TimetableWeekDay, TimetableWeekPrepSummary,
    TimetableWeekRow, TimetableWriteWarning,
};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpTimetableWeekDay {
    pub weekday: u8,
    pub day_name: String,
    pub date: String,
    pub is_extra_day: bool,
    pub is_day_off: bool,
    pub day_off_reason: Option<String>,
}

impl From<TimetableWeekDay> for McpTimetableWeekDay {
    fn from(day: TimetableWeekDay) -> Self {
        Self {
            weekday: day.weekday,
            day_name: weekday_display_name(day.weekday).to_string(),
            date: day.date,
            is_extra_day: day.is_extra_day,
            is_day_off: day.is_day_off,
            day_off_reason: day.day_off_reason,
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
    pub prep_summary: Option<TimetableWeekPrepSummary>,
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
            prep_summary,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpTimetableWeekMutationResponse {
    pub week: McpTimetableWeekView,
    pub warnings: Vec<TimetableWriteWarning>,
}
