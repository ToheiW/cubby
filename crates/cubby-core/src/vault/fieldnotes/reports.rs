use std::collections::{HashMap, HashSet};

use chrono::{Duration, NaiveDate, Utc};
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::vault::classroom_roster::{normalize_optional_text, validate_iso_date, Student};
use crate::vault::fieldnotes::domains::{dedupe_ids, ReportSection};
use crate::vault::fieldnotes::observations::{
    load_observation_by_id, ListObservationsFilter, Observation,
};
use crate::vault::{Vault, VaultError};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum MonthlyReportStatus {
    #[default]
    Todo,
    Draft,
    Done,
}

impl MonthlyReportStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Draft => "draft",
            Self::Done => "done",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, VaultError> {
        match value {
            "todo" => Ok(Self::Todo),
            "draft" => Ok(Self::Draft),
            "done" => Ok(Self::Done),
            other => Err(VaultError::Validation(format!(
                "Invalid monthly report status: '{other}'."
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MonthlyReport {
    pub id: String,
    pub class_id: String,
    pub student_id: String,
    pub period_start: String,
    pub period_end: String,
    pub period_label: Option<String>,
    pub status: MonthlyReportStatus,
    pub draft_text: String,
    pub teacher_edited: bool,
    pub used_observation_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateMonthlyReportInput {
    pub class_id: String,
    pub student_id: String,
    pub period_start: String,
    pub period_end: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_label: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub status: Option<MonthlyReportStatus>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub draft_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub teacher_edited: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub used_observation_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateMonthlyReportInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_start: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_end: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_label: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_period_label: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub status: Option<MonthlyReportStatus>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub draft_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub teacher_edited: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub used_observation_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ListMonthlyReportsFilter {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub class_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub student_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub status: Option<MonthlyReportStatus>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_start: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_end: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CollationGroupType {
    Progression,
    DuplicateCluster,
}

impl CollationGroupType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Progression => "progression",
            Self::DuplicateCluster => "duplicate_cluster",
        }
    }

    pub fn from_db(value: &str) -> Result<Self, VaultError> {
        match value {
            "progression" => Ok(Self::Progression),
            "duplicate_cluster" => Ok(Self::DuplicateCluster),
            other => Err(VaultError::Validation(format!(
                "Invalid collation group type: '{other}'."
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CollationGroup {
    pub id: String,
    pub monthly_report_id: String,
    pub student_id: String,
    pub group_type: CollationGroupType,
    pub summary_text: Option<String>,
    pub teacher_edited: bool,
    pub observation_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateCollationGroupInput {
    pub monthly_report_id: String,
    pub group_type: CollationGroupType,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub summary_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub teacher_edited: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub observation_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateCollationGroupInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub group_type: Option<CollationGroupType>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub summary_text: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_summary_text: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub teacher_edited: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub observation_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReportCycleEntry {
    pub report_id: String,
    pub student_id: String,
    pub student_full_name: String,
    pub student_short_name: String,
    pub student_avatar_color: String,
    pub student_avatar_relative_path: Option<String>,
    pub student_active: bool,
    pub period_start: String,
    pub period_end: String,
    pub period_label: Option<String>,
    pub status: MonthlyReportStatus,
    pub teacher_edited: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReportCycleSummary {
    pub cycle_key: String,
    pub period_label: Option<String>,
    pub period_end: String,
    pub earliest_period_start: String,
    pub latest_period_end: String,
    pub todo_count: u32,
    pub draft_count: u32,
    pub done_count: u32,
    pub entries: Vec<ReportCycleEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentSuggestedReportStart {
    pub student_id: String,
    pub student_full_name: String,
    pub student_short_name: String,
    pub last_period_end: Option<String>,
    pub suggested_period_start: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClassReportCycles {
    pub class_id: String,
    pub cycles: Vec<ReportCycleSummary>,
    pub suggested_student_starts: Vec<StudentSuggestedReportStart>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentReportWindowOverride {
    pub student_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_start: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_end: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StartReportCycleInput {
    pub class_id: String,
    pub period_end: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub period_label: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub default_first_period_start: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub student_overrides: Vec<StudentReportWindowOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StartReportCycleResult {
    pub cycle_key: String,
    pub reports: Vec<MonthlyReport>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct QuotePreviousUsage {
    pub report_id: String,
    pub period_label: Option<String>,
    pub period_start: String,
    pub period_end: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReportObservationItem {
    pub observation: Observation,
    pub cited_in_report: bool,
    pub unfolded: bool,
    pub collation_group_ids: Vec<String>,
    pub used_in_previous_report: Option<QuotePreviousUsage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ReportSectionCollation {
    pub section: ReportSection,
    pub observations: Vec<ReportObservationItem>,
    pub collation_groups: Vec<CollationGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct MonthlyReportDetail {
    pub report: MonthlyReport,
    pub student: Student,
    pub sections: Vec<ReportSectionCollation>,
    pub unmapped_observations: Vec<ReportObservationItem>,
    pub unmapped_collation_groups: Vec<CollationGroup>,
    pub all_observations: Vec<ReportObservationItem>,
    pub collation_groups: Vec<CollationGroup>,
    pub unfolded_observation_ids: Vec<String>,
}

fn validate_period_window(start: &str, end: &str) -> Result<(String, String), VaultError> {
    let start_iso = validate_iso_date("period_start", start)?;
    let end_iso = validate_iso_date("period_end", end)?;
    if end_iso < start_iso {
        return Err(VaultError::Validation(format!(
            "period_end ({end_iso}) cannot be earlier than period_start ({start_iso})."
        )));
    }
    Ok((start_iso, end_iso))
}

fn validate_observations_belong_to_class(
    conn: &rusqlite::Connection,
    class_id: &str,
    observation_ids: &[String],
) -> Result<(), VaultError> {
    for obs_id in observation_ids {
        let obs_class: Option<String> = conn
            .query_row(
                "SELECT class_id FROM observations WHERE id = ?1",
                params![obs_id],
                |row| row.get(0),
            )
            .optional()?;
        match obs_class {
            None => {
                return Err(VaultError::NotFound(format!(
                    "Observation not found: {obs_id}"
                )));
            }
            Some(ref cid) if cid != class_id => {
                return Err(VaultError::Validation(format!(
                    "Observation '{obs_id}' does not belong to class '{class_id}'."
                )));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn load_monthly_report_by_id(
    conn: &rusqlite::Connection,
    report_id: &str,
) -> Result<MonthlyReport, VaultError> {
    let base = conn
        .query_row(
            "SELECT id, class_id, student_id, period_start, period_end, period_label,
                    status, draft_text, teacher_edited, created_at, updated_at
             FROM monthly_reports
             WHERE id = ?1",
            params![report_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, i64>(8)? != 0,
                    row.get::<_, String>(9)?,
                    row.get::<_, String>(10)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| VaultError::NotFound(format!("Monthly report not found: {report_id}")))?;

    let status = MonthlyReportStatus::from_db(&base.6)?;

    let used_observation_ids = {
        let mut stmt = conn.prepare(
            "SELECT ro.observation_id
             FROM report_observations ro
             INNER JOIN observations o ON o.id = ro.observation_id
             WHERE ro.report_id = ?1
             ORDER BY o.observed_at ASC, o.id ASC",
        )?;
        let rows = stmt.query_map(params![report_id], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    Ok(MonthlyReport {
        id: base.0,
        class_id: base.1,
        student_id: base.2,
        period_start: base.3,
        period_end: base.4,
        period_label: base.5,
        status,
        draft_text: base.7,
        teacher_edited: base.8,
        used_observation_ids,
        created_at: base.9,
        updated_at: base.10,
    })
}

fn load_collation_group_by_id(
    conn: &rusqlite::Connection,
    group_id: &str,
) -> Result<CollationGroup, VaultError> {
    let base = conn
        .query_row(
            "SELECT id, monthly_report_id, student_id, group_type, summary_text,
                    teacher_edited, created_at, updated_at
             FROM collation_groups
             WHERE id = ?1",
            params![group_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)? != 0,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| VaultError::NotFound(format!("Collation group not found: {group_id}")))?;

    let group_type = CollationGroupType::from_db(&base.3)?;

    let observation_ids = {
        let mut stmt = conn.prepare(
            "SELECT cgo.observation_id
             FROM collation_group_observations cgo
             INNER JOIN observations o ON o.id = cgo.observation_id
             WHERE cgo.group_id = ?1
             ORDER BY o.observed_at ASC, o.id ASC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    Ok(CollationGroup {
        id: base.0,
        monthly_report_id: base.1,
        student_id: base.2,
        group_type,
        summary_text: base.4,
        teacher_edited: base.5,
        observation_ids,
        created_at: base.6,
        updated_at: base.7,
    })
}

fn next_day_iso(iso_date: &str) -> Result<String, VaultError> {
    let parsed = NaiveDate::parse_from_str(iso_date, "%Y-%m-%d").map_err(|_| {
        VaultError::Validation(format!(
            "Stored period_end is not a valid ISO date: '{iso_date}'."
        ))
    })?;
    Ok((parsed + Duration::days(1))
        .format("%Y-%m-%d")
        .to_string())
}

fn subtract_days_iso(iso_date: &str, days: i64) -> Result<String, VaultError> {
    let parsed = NaiveDate::parse_from_str(iso_date, "%Y-%m-%d").map_err(|_| {
        VaultError::Validation(format!("Invalid ISO date: '{iso_date}'."))
    })?;
    Ok((parsed - Duration::days(days))
        .format("%Y-%m-%d")
        .to_string())
}

fn report_cycle_key(period_label: Option<&str>, period_end: &str) -> String {
    if let Some(label) = period_label.map(str::trim).filter(|s| !s.is_empty()) {
        format!("label:{}", label.to_lowercase())
    } else {
        format!("end:{period_end}")
    }
}

impl Vault {
    // ========================================================================
    // Monthly Reports & Window Derivation
    // ========================================================================

    /// Derives the default `period_start` for a student's next **Monthly Report** as
    /// `previous_period_end + 1 day` (ISO `YYYY-MM-DD`), or `None` if the student has no
    /// prior reports.
    pub fn suggest_next_report_period_start(
        &self,
        student_id: &str,
    ) -> Result<Option<String>, VaultError> {
        let _ = self.get_student(student_id)?;
        let latest_end: Option<String> = self
            .conn
            .query_row(
                "SELECT MAX(period_end) FROM monthly_reports WHERE student_id = ?1",
                params![student_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        match latest_end {
            Some(end) => Ok(Some(next_day_iso(&end)?)),
            None => Ok(None),
        }
    }

    /// Derives the default `period_start` for a class's next **Monthly Report** wave as
    /// `latest_class_period_end + 1 day` (ISO `YYYY-MM-DD`), or `None` if no reports exist.
    pub fn suggest_class_next_report_period_start(
        &self,
        class_id: &str,
    ) -> Result<Option<String>, VaultError> {
        let _ = self.get_class(class_id)?;
        let latest_end: Option<String> = self
            .conn
            .query_row(
                "SELECT MAX(period_end) FROM monthly_reports WHERE class_id = ?1",
                params![class_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        match latest_end {
            Some(end) => Ok(Some(next_day_iso(&end)?)),
            None => Ok(None),
        }
    }

    /// Derives the open **Coverage Radar** window start for a student as
    /// `latest_done_period_end + 1 day` (ISO `YYYY-MM-DD`), ignoring in-progress (`todo`/`draft`)
    /// reports so an open report cycle never resets coverage counts to zero.
    pub(crate) fn latest_completed_report_window_start(
        &self,
        student_id: &str,
    ) -> Result<Option<String>, VaultError> {
        let _ = self.get_student(student_id)?;
        let latest_end: Option<String> = self
            .conn
            .query_row(
                "SELECT MAX(period_end) FROM monthly_reports WHERE student_id = ?1 AND status = 'done'",
                params![student_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        match latest_end {
            Some(end) => Ok(Some(next_day_iso(&end)?)),
            None => Ok(None),
        }
    }

    /// Derives the open **Coverage Radar** window start for whole-class observations as
    /// `latest_done_class_period_end + 1 day` (ISO `YYYY-MM-DD`), ignoring in-progress
    /// (`todo`/`draft`) reports.
    pub(crate) fn latest_class_completed_report_window_start(
        &self,
        class_id: &str,
    ) -> Result<Option<String>, VaultError> {
        let _ = self.get_class(class_id)?;
        let latest_end: Option<String> = self
            .conn
            .query_row(
                "SELECT MAX(period_end) FROM monthly_reports WHERE class_id = ?1 AND status = 'done'",
                params![class_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        match latest_end {
            Some(end) => Ok(Some(next_day_iso(&end)?)),
            None => Ok(None),
        }
    }

    pub fn create_monthly_report(
        &mut self,
        input: CreateMonthlyReportInput,
    ) -> Result<MonthlyReport, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let student = self.get_student(&input.student_id)?;
        if student.class_id != input.class_id {
            return Err(VaultError::Validation(format!(
                "Student '{}' does not belong to class '{}'.",
                input.student_id, input.class_id
            )));
        }
        let (period_start, period_end) =
            validate_period_window(&input.period_start, &input.period_end)?;
        let period_label = normalize_optional_text(input.period_label);
        let status = input.status.unwrap_or_default();
        let draft_text = input.draft_text.unwrap_or_default();
        let teacher_edited = input.teacher_edited.unwrap_or(false);
        let used_obs = dedupe_ids(&input.used_observation_ids);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_observations_belong_to_class(&tx, &input.class_id, &used_obs)?;

        tx.execute(
            "INSERT INTO monthly_reports (
                id, class_id, student_id, period_start, period_end, period_label,
                status, draft_text, teacher_edited, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                input.class_id,
                input.student_id,
                period_start,
                period_end,
                period_label,
                status.as_str(),
                draft_text,
                if teacher_edited { 1 } else { 0 },
                now,
                now
            ],
        )?;
        for obs_id in &used_obs {
            tx.execute(
                "INSERT INTO report_observations (report_id, observation_id) VALUES (?1, ?2)",
                params![id, obs_id],
            )?;
        }
        tx.commit()?;

        load_monthly_report_by_id(&self.conn, &id)
    }

    pub fn get_monthly_report(&self, report_id: &str) -> Result<MonthlyReport, VaultError> {
        load_monthly_report_by_id(&self.conn, report_id)
    }

    pub fn list_monthly_reports(
        &self,
        filter: &ListMonthlyReportsFilter,
    ) -> Result<Vec<MonthlyReport>, VaultError> {
        let mut sql = String::from("SELECT id FROM monthly_reports WHERE 1 = 1");
        let mut bound: Vec<Value> = Vec::new();

        if let Some(ref class_id) = filter.class_id {
            sql.push_str(" AND class_id = ?");
            bound.push(Value::from(class_id.clone()));
        }
        if let Some(ref student_id) = filter.student_id {
            sql.push_str(" AND student_id = ?");
            bound.push(Value::from(student_id.clone()));
        }
        if let Some(status) = filter.status {
            sql.push_str(" AND status = ?");
            bound.push(Value::from(status.as_str().to_string()));
        }
        let start = match filter.period_start {
            Some(ref period_start) => Some(validate_iso_date("period_start", period_start)?),
            None => None,
        };
        let end = match filter.period_end {
            Some(ref period_end) => Some(validate_iso_date("period_end", period_end)?),
            None => None,
        };
        if let (Some(ref s), Some(ref e)) = (&start, &end) {
            if e < s {
                return Err(VaultError::Validation(format!(
                    "period_end ({e}) must be on or after period_start ({s})."
                )));
            }
        }
        if let Some(start) = start {
            sql.push_str(" AND period_end >= ?");
            bound.push(Value::from(start));
        }
        if let Some(end) = end {
            sql.push_str(" AND period_start <= ?");
            bound.push(Value::from(end));
        }

        sql.push_str(" ORDER BY period_end DESC, period_start DESC, created_at DESC, id DESC");

        let mut stmt = self.conn.prepare(&sql)?;
        let ids = stmt
            .query_map(params_from_iter(bound), |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;

        let mut reports = Vec::with_capacity(ids.len());
        for id in ids {
            reports.push(load_monthly_report_by_id(&self.conn, &id)?);
        }
        Ok(reports)
    }

    pub fn update_monthly_report(
        &mut self,
        input: UpdateMonthlyReportInput,
    ) -> Result<MonthlyReport, VaultError> {
        let existing = self.get_monthly_report(&input.id)?;
        let raw_start = input.period_start.unwrap_or(existing.period_start);
        let raw_end = input.period_end.unwrap_or(existing.period_end);
        let (period_start, period_end) = validate_period_window(&raw_start, &raw_end)?;

        let period_label = if input.clear_period_label {
            None
        } else if input.period_label.is_some() {
            normalize_optional_text(input.period_label)
        } else {
            existing.period_label
        };
        let status = input.status.unwrap_or(existing.status);
        let draft_text = input.draft_text.unwrap_or(existing.draft_text);
        let teacher_edited = input.teacher_edited.unwrap_or(existing.teacher_edited);
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        if let Some(ref new_used) = input.used_observation_ids {
            let deduped = dedupe_ids(new_used);
            validate_observations_belong_to_class(&tx, &existing.class_id, &deduped)?;
            tx.execute(
                "DELETE FROM report_observations WHERE report_id = ?1",
                params![existing.id],
            )?;
            for obs_id in &deduped {
                tx.execute(
                    "INSERT INTO report_observations (report_id, observation_id) VALUES (?1, ?2)",
                    params![existing.id, obs_id],
                )?;
            }
        }

        tx.execute(
            "UPDATE monthly_reports
             SET period_start = ?2, period_end = ?3, period_label = ?4,
                 status = ?5, draft_text = ?6, teacher_edited = ?7, updated_at = ?8
             WHERE id = ?1",
            params![
                existing.id,
                period_start,
                period_end,
                period_label,
                status.as_str(),
                draft_text,
                if teacher_edited { 1 } else { 0 },
                now
            ],
        )?;
        tx.commit()?;

        load_monthly_report_by_id(&self.conn, &existing.id)
    }

    pub fn set_monthly_report_observations(
        &mut self,
        report_id: &str,
        observation_ids: &[String],
    ) -> Result<MonthlyReport, VaultError> {
        self.update_monthly_report(UpdateMonthlyReportInput {
            id: report_id.to_string(),
            used_observation_ids: Some(observation_ids.to_vec()),
            ..Default::default()
        })
    }

    pub fn delete_monthly_report(&mut self, report_id: &str) -> Result<(), VaultError> {
        let _ = self.get_monthly_report(report_id)?;
        self.conn.execute(
            "DELETE FROM monthly_reports WHERE id = ?1",
            params![report_id],
        )?;
        Ok(())
    }

    // ========================================================================
    // Used Observation & Quote Reuse Prevention Queries
    // ========================================================================

    /// Returns IDs of verbatim **Quote** observations (`is_quote = 1`) already used in any
    /// **Monthly Report** for `student_id` (optionally excluding `exclude_report_id` when
    /// editing an existing report), so reports do not accidentally reuse the same Quote.
    pub fn list_used_quote_observation_ids(
        &self,
        student_id: &str,
        exclude_report_id: Option<&str>,
    ) -> Result<Vec<String>, VaultError> {
        let _ = self.get_student(student_id)?;
        let ids = match exclude_report_id {
            Some(excluded) => {
                let mut stmt = self.conn.prepare(
                    "SELECT DISTINCT ro.observation_id
                     FROM report_observations ro
                     INNER JOIN monthly_reports mr ON mr.id = ro.report_id
                     INNER JOIN observations o ON o.id = ro.observation_id
                     WHERE mr.student_id = ?1
                       AND mr.id != ?2
                       AND o.is_quote = 1
                     ORDER BY o.observed_at ASC, ro.observation_id ASC",
                )?;
                let rows =
                    stmt.query_map(params![student_id, excluded], |row| row.get::<_, String>(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            None => {
                let mut stmt = self.conn.prepare(
                    "SELECT DISTINCT ro.observation_id
                     FROM report_observations ro
                     INNER JOIN monthly_reports mr ON mr.id = ro.report_id
                     INNER JOIN observations o ON o.id = ro.observation_id
                     WHERE mr.student_id = ?1
                       AND o.is_quote = 1
                     ORDER BY o.observed_at ASC, ro.observation_id ASC",
                )?;
                let rows = stmt.query_map(params![student_id], |row| row.get::<_, String>(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };
        Ok(ids)
    }

    /// Returns verbatim **Quote** observations for `student_id` within `(period_start, period_end)`
    /// that have NOT been used in another **Monthly Report**.
    pub fn list_unused_quotes_for_student(
        &self,
        student_id: &str,
        period_start: &str,
        period_end: &str,
        exclude_report_id: Option<&str>,
    ) -> Result<Vec<Observation>, VaultError> {
        let _ = self.get_student(student_id)?;
        let (from, to) = validate_period_window(period_start, period_end)?;
        let ids = match exclude_report_id {
            Some(excluded) => {
                let mut stmt = self.conn.prepare(
                    "SELECT o.id
                     FROM observations o
                     INNER JOIN observation_students os ON os.observation_id = o.id
                     WHERE os.student_id = ?1
                       AND o.is_quote = 1
                       AND substr(o.observed_at, 1, 10) >= ?2
                       AND substr(o.observed_at, 1, 10) <= ?3
                       AND NOT EXISTS (
                           SELECT 1
                           FROM report_observations ro
                           INNER JOIN monthly_reports mr ON mr.id = ro.report_id
                           WHERE ro.observation_id = o.id
                             AND mr.student_id = ?1
                             AND mr.id != ?4
                       )
                     ORDER BY o.observed_at ASC, o.id ASC",
                )?;
                let rows = stmt.query_map(params![student_id, from, to, excluded], |row| {
                    row.get::<_, String>(0)
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
            None => {
                let mut stmt = self.conn.prepare(
                    "SELECT o.id
                     FROM observations o
                     INNER JOIN observation_students os ON os.observation_id = o.id
                     WHERE os.student_id = ?1
                       AND o.is_quote = 1
                       AND substr(o.observed_at, 1, 10) >= ?2
                       AND substr(o.observed_at, 1, 10) <= ?3
                       AND NOT EXISTS (
                           SELECT 1
                           FROM report_observations ro
                           INNER JOIN monthly_reports mr ON mr.id = ro.report_id
                           WHERE ro.observation_id = o.id
                             AND mr.student_id = ?1
                       )
                     ORDER BY o.observed_at ASC, o.id ASC",
                )?;
                let rows = stmt.query_map(params![student_id, from, to], |row| {
                    row.get::<_, String>(0)
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            }
        };

        let mut quotes = Vec::with_capacity(ids.len());
        for id in ids {
            quotes.push(load_observation_by_id(&self.conn, &id)?);
        }
        Ok(quotes)
    }

    // ========================================================================
    // Collation Groups & Durable Teacher Un-Fold Overrides
    // ========================================================================

    pub fn create_collation_group(
        &mut self,
        input: CreateCollationGroupInput,
    ) -> Result<CollationGroup, VaultError> {
        self.create_collation_group_clearing_overrides(input, &[])
    }

    /// Creates a **Collation Group** and clears the specified durable teacher unfold overrides
    /// inside a single atomic `IMMEDIATE` SQLite transaction.
    pub fn create_collation_group_clearing_overrides(
        &mut self,
        input: CreateCollationGroupInput,
        clear_override_observation_ids: &[String],
    ) -> Result<CollationGroup, VaultError> {
        let report = self.get_monthly_report(&input.monthly_report_id)?;
        let summary_text = normalize_optional_text(input.summary_text);
        let teacher_edited = input.teacher_edited.unwrap_or(false);
        let obs_ids = dedupe_ids(&input.observation_ids);
        let clear_ids = dedupe_ids(clear_override_observation_ids);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_observations_belong_to_class(&tx, &report.class_id, &obs_ids)?;
        validate_observations_belong_to_class(&tx, &report.class_id, &clear_ids)?;

        for obs_id in &clear_ids {
            tx.execute(
                "DELETE FROM collation_observation_overrides
                 WHERE monthly_report_id = ?1 AND observation_id = ?2",
                params![report.id, obs_id],
            )?;
        }

        tx.execute(
            "INSERT INTO collation_groups (
                id, monthly_report_id, student_id, group_type, summary_text,
                teacher_edited, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                report.id,
                report.student_id,
                input.group_type.as_str(),
                summary_text,
                if teacher_edited { 1 } else { 0 },
                now,
                now
            ],
        )?;
        for obs_id in &obs_ids {
            tx.execute(
                "INSERT INTO collation_group_observations (group_id, observation_id) VALUES (?1, ?2)",
                params![id, obs_id],
            )?;
        }
        tx.commit()?;

        load_collation_group_by_id(&self.conn, &id)
    }

    pub fn get_collation_group(&self, group_id: &str) -> Result<CollationGroup, VaultError> {
        load_collation_group_by_id(&self.conn, group_id)
    }

    pub fn list_collation_groups(
        &self,
        monthly_report_id: &str,
    ) -> Result<Vec<CollationGroup>, VaultError> {
        let _ = self.get_monthly_report(monthly_report_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id FROM collation_groups
             WHERE monthly_report_id = ?1
             ORDER BY created_at ASC, id ASC",
        )?;
        let ids = stmt
            .query_map(params![monthly_report_id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;

        let mut groups = Vec::with_capacity(ids.len());
        for id in ids {
            groups.push(load_collation_group_by_id(&self.conn, &id)?);
        }
        Ok(groups)
    }

    pub fn update_collation_group(
        &mut self,
        input: UpdateCollationGroupInput,
    ) -> Result<CollationGroup, VaultError> {
        self.update_collation_group_clearing_overrides(input, &[])
    }

    /// Updates a **Collation Group** and clears the specified durable teacher unfold overrides
    /// inside a single atomic `IMMEDIATE` SQLite transaction.
    pub fn update_collation_group_clearing_overrides(
        &mut self,
        input: UpdateCollationGroupInput,
        clear_override_observation_ids: &[String],
    ) -> Result<CollationGroup, VaultError> {
        let existing = self.get_collation_group(&input.id)?;
        let report = self.get_monthly_report(&existing.monthly_report_id)?;
        let group_type = input.group_type.unwrap_or(existing.group_type);
        let summary_text = if input.clear_summary_text {
            None
        } else if input.summary_text.is_some() {
            normalize_optional_text(input.summary_text)
        } else {
            existing.summary_text
        };
        let teacher_edited = input.teacher_edited.unwrap_or(existing.teacher_edited);
        let clear_ids = dedupe_ids(clear_override_observation_ids);
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_observations_belong_to_class(&tx, &report.class_id, &clear_ids)?;
        if let Some(ref new_obs) = input.observation_ids {
            let deduped = dedupe_ids(new_obs);
            validate_observations_belong_to_class(&tx, &report.class_id, &deduped)?;
            tx.execute(
                "DELETE FROM collation_group_observations WHERE group_id = ?1",
                params![existing.id],
            )?;
            for obs_id in &deduped {
                tx.execute(
                    "INSERT INTO collation_group_observations (group_id, observation_id) VALUES (?1, ?2)",
                    params![existing.id, obs_id],
                )?;
            }
        }
        for obs_id in &clear_ids {
            tx.execute(
                "DELETE FROM collation_observation_overrides
                 WHERE monthly_report_id = ?1 AND observation_id = ?2",
                params![report.id, obs_id],
            )?;
        }
        tx.execute(
            "UPDATE collation_groups
             SET group_type = ?2, summary_text = ?3, teacher_edited = ?4, updated_at = ?5
             WHERE id = ?1",
            params![
                existing.id,
                group_type.as_str(),
                summary_text,
                if teacher_edited { 1 } else { 0 },
                now
            ],
        )?;
        tx.commit()?;

        load_collation_group_by_id(&self.conn, &existing.id)
    }

    pub fn delete_collation_group(&mut self, group_id: &str) -> Result<(), VaultError> {
        let _ = self.get_collation_group(group_id)?;
        self.conn.execute(
            "DELETE FROM collation_groups WHERE id = ?1",
            params![group_id],
        )?;
        Ok(())
    }

    /// Sets or clears a durable teacher un-fold override for `observation_id` in `monthly_report_id`.
    pub fn set_collation_observation_override(
        &mut self,
        monthly_report_id: &str,
        observation_id: &str,
        unfolded: bool,
    ) -> Result<(), VaultError> {
        let report = self.get_monthly_report(monthly_report_id)?;
        validate_observations_belong_to_class(
            &self.conn,
            &report.class_id,
            &[observation_id.to_string()],
        )?;
        if unfolded {
            self.conn.execute(
                "INSERT OR IGNORE INTO collation_observation_overrides (monthly_report_id, observation_id)
                 VALUES (?1, ?2)",
                params![monthly_report_id, observation_id],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM collation_observation_overrides
                 WHERE monthly_report_id = ?1 AND observation_id = ?2",
                params![monthly_report_id, observation_id],
            )?;
        }
        Ok(())
    }

    pub fn list_collation_observation_overrides(
        &self,
        monthly_report_id: &str,
    ) -> Result<Vec<String>, VaultError> {
        let _ = self.get_monthly_report(monthly_report_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT coo.observation_id
             FROM collation_observation_overrides coo
             INNER JOIN observations o ON o.id = coo.observation_id
             WHERE coo.monthly_report_id = ?1
             ORDER BY o.observed_at ASC, coo.observation_id ASC",
        )?;
        let rows = stmt.query_map(params![monthly_report_id], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    // ========================================================================
    // Report Studio Read Models & Batch Cycle Initialization
    // ========================================================================

    /// Lists report cycles/history for a Class (grouped newest-first) together with
    /// each active Student's suggested next `period_start` (auto-chained to the day
    /// after their latest Monthly Report's `period_end`).
    pub fn list_class_report_cycles(&self, class_id: &str) -> Result<ClassReportCycles, VaultError> {
        let _ = self.get_class(class_id)?;
        let all_students = self.list_students(class_id, true)?;
        let student_by_id: HashMap<String, Student> = all_students
            .iter()
            .cloned()
            .map(|student| (student.id.clone(), student))
            .collect();

        let reports = self.list_monthly_reports(&ListMonthlyReportsFilter {
            class_id: Some(class_id.to_string()),
            ..Default::default()
        })?;

        let mut latest_end_by_student: HashMap<String, String> = HashMap::new();
        for report in &reports {
            latest_end_by_student
                .entry(report.student_id.clone())
                .and_modify(|existing| {
                    if report.period_end > *existing {
                        *existing = report.period_end.clone();
                    }
                })
                .or_insert_with(|| report.period_end.clone());
        }

        let mut suggested_student_starts = Vec::new();
        for student in all_students.iter().filter(|s| s.active) {
            let last_period_end = latest_end_by_student.get(&student.id).cloned();
            let suggested_period_start = match last_period_end.as_deref() {
                Some(end) => Some(next_day_iso(end)?),
                None => None,
            };
            suggested_student_starts.push(StudentSuggestedReportStart {
                student_id: student.id.clone(),
                student_full_name: student.full_name.clone(),
                student_short_name: student.short_name.clone(),
                last_period_end,
                suggested_period_start,
            });
        }

        struct CycleBucket {
            cycle_key: String,
            period_label: Option<String>,
            earliest_period_start: String,
            latest_period_end: String,
            latest_updated_at: String,
            todo_count: u32,
            draft_count: u32,
            done_count: u32,
            entries: Vec<ReportCycleEntry>,
        }

        let mut buckets: HashMap<String, CycleBucket> = HashMap::new();
        for report in reports {
            let Some(student) = student_by_id.get(&report.student_id) else {
                continue;
            };
            let key = report_cycle_key(report.period_label.as_deref(), &report.period_end);
            let entry = ReportCycleEntry {
                report_id: report.id.clone(),
                student_id: student.id.clone(),
                student_full_name: student.full_name.clone(),
                student_short_name: student.short_name.clone(),
                student_avatar_color: student.avatar_color.clone(),
                student_avatar_relative_path: student.avatar_relative_path.clone(),
                student_active: student.active,
                period_start: report.period_start.clone(),
                period_end: report.period_end.clone(),
                period_label: report.period_label.clone(),
                status: report.status,
                teacher_edited: report.teacher_edited,
                updated_at: report.updated_at.clone(),
            };
            let bucket = buckets.entry(key.clone()).or_insert_with(|| CycleBucket {
                cycle_key: key,
                period_label: report.period_label.clone(),
                earliest_period_start: report.period_start.clone(),
                latest_period_end: report.period_end.clone(),
                latest_updated_at: report.updated_at.clone(),
                todo_count: 0,
                draft_count: 0,
                done_count: 0,
                entries: Vec::new(),
            });
            if bucket.period_label.is_none() && report.period_label.is_some() {
                bucket.period_label = report.period_label.clone();
            }
            if report.period_start < bucket.earliest_period_start {
                bucket.earliest_period_start = report.period_start.clone();
            }
            if report.period_end > bucket.latest_period_end {
                bucket.latest_period_end = report.period_end.clone();
            }
            if report.updated_at > bucket.latest_updated_at {
                bucket.latest_updated_at = report.updated_at.clone();
            }
            match report.status {
                MonthlyReportStatus::Todo => bucket.todo_count += 1,
                MonthlyReportStatus::Draft => bucket.draft_count += 1,
                MonthlyReportStatus::Done => bucket.done_count += 1,
            }
            bucket.entries.push(entry);
        }

        let mut cycle_buckets: Vec<CycleBucket> = buckets.into_values().collect();
        cycle_buckets.sort_by(|a, b| {
            b.latest_period_end
                .cmp(&a.latest_period_end)
                .then_with(|| b.latest_updated_at.cmp(&a.latest_updated_at))
                .then_with(|| a.cycle_key.cmp(&b.cycle_key))
        });

        let cycles = cycle_buckets
            .into_iter()
            .map(|mut bucket| {
                bucket.entries.sort_by(|a, b| {
                    a.student_full_name
                        .to_lowercase()
                        .cmp(&b.student_full_name.to_lowercase())
                        .then_with(|| a.student_id.cmp(&b.student_id))
                        .then_with(|| b.period_end.cmp(&a.period_end))
                });
                ReportCycleSummary {
                    cycle_key: bucket.cycle_key,
                    period_label: bucket.period_label,
                    period_end: bucket.latest_period_end.clone(),
                    earliest_period_start: bucket.earliest_period_start,
                    latest_period_end: bucket.latest_period_end,
                    todo_count: bucket.todo_count,
                    draft_count: bucket.draft_count,
                    done_count: bucket.done_count,
                    entries: bucket.entries,
                }
            })
            .collect();

        Ok(ClassReportCycles {
            class_id: class_id.to_string(),
            cycles,
            suggested_student_starts,
        })
    }

    /// Batch-initializes a **Monthly Report** cycle for all active Students in a Class
    /// inside a single atomic SQLite transaction, auto-chaining each Student's
    /// `period_start` to the day after their previous Monthly Report's `period_end`
    /// (or `default_first_period_start` for first-ever reports) while honoring optional
    /// per-student date overrides.
    pub fn start_report_cycle(
        &mut self,
        input: StartReportCycleInput,
    ) -> Result<StartReportCycleResult, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let default_period_end = validate_iso_date("period_end", &input.period_end)?;
        let default_first_start = match input.default_first_period_start {
            Some(ref raw) if !raw.trim().is_empty() => {
                Some(validate_iso_date("default_first_period_start", raw)?)
            }
            _ => None,
        };
        let period_label = normalize_optional_text(input.period_label).or_else(|| {
            let fallback = NaiveDate::parse_from_str(&default_period_end, "%Y-%m-%d")
                .map(|d| d.format("%b %-d, %Y").to_string())
                .unwrap_or_else(|_| default_period_end.clone());
            Some(fallback)
        });

        let active_students = self.list_students(&input.class_id, false)?;
        if active_students.is_empty() {
            return Err(VaultError::Validation(
                "Add at least one active Student before starting a report cycle.".to_string(),
            ));
        }
        let active_student_ids: HashSet<&str> =
            active_students.iter().map(|s| s.id.as_str()).collect();

        let mut override_map: HashMap<String, StudentReportWindowOverride> = HashMap::new();
        for item in input.student_overrides {
            if !active_student_ids.contains(item.student_id.as_str()) {
                return Err(VaultError::Validation(format!(
                    "Student '{}' is not an active Student in class '{}'.",
                    item.student_id, input.class_id
                )));
            }
            override_map.insert(item.student_id.clone(), item);
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let mut created_ids = Vec::with_capacity(active_students.len());
        let mut latest_end_for_key = default_period_end.clone();

        for student in &active_students {
            let student_override = override_map.get(&student.id);
            let raw_end = student_override
                .and_then(|o| o.period_end.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(default_period_end.as_str());

            let raw_start = if let Some(custom_start) = student_override
                .and_then(|o| o.period_start.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                custom_start.to_string()
            } else {
                let latest_prev_end: Option<String> = tx
                    .query_row(
                        "SELECT MAX(period_end) FROM monthly_reports WHERE student_id = ?1",
                        params![student.id],
                        |row| row.get(0),
                    )
                    .optional()?
                    .flatten();
                match latest_prev_end {
                    Some(prev_end) => next_day_iso(&prev_end)?,
                    None => match default_first_start {
                        Some(ref start) => start.clone(),
                        None => subtract_days_iso(raw_end, 29)?,
                    },
                }
            };

            let period_start = validate_iso_date("period_start", &raw_start)?;
            let period_end = validate_iso_date("period_end", raw_end)?;
            if period_end < period_start {
                return Err(VaultError::Validation(format!(
                    "Invalid report window for {}: period_end ({period_end}) cannot be earlier than period_start ({period_start}). Adjust the cutoff date or override this Student's window.",
                    student.full_name
                )));
            }

            if period_end > latest_end_for_key {
                latest_end_for_key = period_end.clone();
            }

            let id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO monthly_reports (
                    id, class_id, student_id, period_start, period_end, period_label,
                    status, draft_text, teacher_edited, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id,
                    input.class_id,
                    student.id,
                    period_start,
                    period_end,
                    period_label,
                    MonthlyReportStatus::Todo.as_str(),
                    "",
                    0,
                    now,
                    now
                ],
            )?;
            created_ids.push(id);
        }

        tx.commit()?;

        let mut reports = Vec::with_capacity(created_ids.len());
        for id in created_ids {
            reports.push(load_monthly_report_by_id(&self.conn, &id)?);
        }

        let cycle_key = report_cycle_key(period_label.as_deref(), &latest_end_for_key);
        Ok(StartReportCycleResult { cycle_key, reports })
    }

    /// Returns a fully hydrated **Monthly Report** detail for **Report Studio**:
    /// report metadata & draft, Student, observations in the report window collated
    /// under configured **Report Sections** plus an **Unmapped / General** bucket,
    /// **Collation Groups**, durable unfold overrides, cited `report_observations`,
    /// and `used_in_previous_report` warnings for every previously cited **Quote**.
    pub fn get_monthly_report_detail(
        &self,
        report_id: &str,
    ) -> Result<MonthlyReportDetail, VaultError> {
        let report = self.get_monthly_report(report_id)?;
        let student = self.get_student(&report.student_id)?;
        let report_sections = self.list_report_sections(&report.class_id)?;
        let collation_groups = self.list_collation_groups(&report.id)?;
        let unfolded_observation_ids = self.list_collation_observation_overrides(&report.id)?;

        // Load all observations for this Student inside [period_start, period_end], chronological order.
        let mut window_observations = self.list_observations(&ListObservationsFilter {
            class_id: report.class_id.clone(),
            student_id: Some(report.student_id.clone()),
            date_from: Some(report.period_start.clone()),
            date_to: Some(report.period_end.clone()),
            ..Default::default()
        })?;
        window_observations
            .sort_by(|a, b| a.observed_at.cmp(&b.observed_at).then_with(|| a.id.cmp(&b.id)));

        let cited_set: HashSet<&str> = report
            .used_observation_ids
            .iter()
            .map(String::as_str)
            .collect();
        let unfolded_set: HashSet<&str> = unfolded_observation_ids
            .iter()
            .map(String::as_str)
            .collect();

        let mut group_ids_by_obs: HashMap<String, Vec<String>> = HashMap::new();
        for group in &collation_groups {
            for obs_id in &group.observation_ids {
                group_ids_by_obs
                    .entry(obs_id.clone())
                    .or_default()
                    .push(group.id.clone());
            }
        }

        // Previous Quote usage across OTHER Monthly Reports for this student.
        let mut quote_prev_usage: HashMap<String, QuotePreviousUsage> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT ro.observation_id, mr.id, mr.period_label, mr.period_start, mr.period_end
                 FROM report_observations ro
                 INNER JOIN monthly_reports mr ON mr.id = ro.report_id
                 INNER JOIN observations o ON o.id = ro.observation_id
                 WHERE mr.student_id = ?1
                   AND mr.id != ?2
                   AND o.is_quote = 1
                 ORDER BY mr.period_end DESC, mr.created_at DESC, mr.id DESC",
            )?;
            let rows = stmt.query_map(params![report.student_id, report.id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    QuotePreviousUsage {
                        report_id: row.get::<_, String>(1)?,
                        period_label: row.get::<_, Option<String>>(2)?,
                        period_start: row.get::<_, String>(3)?,
                        period_end: row.get::<_, String>(4)?,
                    },
                ))
            })?;
            for row in rows {
                let (obs_id, usage) = row?;
                quote_prev_usage.entry(obs_id).or_insert(usage);
            }
        }

        let all_observations: Vec<ReportObservationItem> = window_observations
            .into_iter()
            .map(|observation| {
                let cited_in_report = cited_set.contains(observation.id.as_str());
                let unfolded = unfolded_set.contains(observation.id.as_str());
                let obs_group_ids = group_ids_by_obs
                    .get(&observation.id)
                    .cloned()
                    .unwrap_or_default();
                let used_in_previous_report = if observation.is_quote {
                    quote_prev_usage.get(&observation.id).cloned()
                } else {
                    None
                };
                ReportObservationItem {
                    observation,
                    cited_in_report,
                    unfolded,
                    collation_group_ids: obs_group_ids,
                    used_in_previous_report,
                }
            })
            .collect();

        // Map observations into configured Report Sections by domain_ids;
        // any observation matching zero sections lands in Unmapped / General.
        let mut mapped_obs_ids: HashSet<String> = HashSet::new();
        let mut placed_group_ids: HashSet<String> = HashSet::new();
        let mut sections: Vec<ReportSectionCollation> = Vec::with_capacity(report_sections.len());

        for section in report_sections {
            let section_domains: HashSet<&str> =
                section.domain_ids.iter().map(String::as_str).collect();
            let mut section_obs = Vec::new();
            let mut section_obs_ids: HashSet<&str> = HashSet::new();

            if !section_domains.is_empty() {
                for item in &all_observations {
                    if item
                        .observation
                        .domain_ids
                        .iter()
                        .any(|did| section_domains.contains(did.as_str()))
                    {
                        mapped_obs_ids.insert(item.observation.id.clone());
                        section_obs_ids.insert(item.observation.id.as_str());
                        section_obs.push(item.clone());
                    }
                }
            }

            let section_groups: Vec<CollationGroup> = collation_groups
                .iter()
                .filter(|group| {
                    group
                        .observation_ids
                        .iter()
                        .any(|oid| section_obs_ids.contains(oid.as_str()))
                })
                .cloned()
                .collect();
            for group in &section_groups {
                placed_group_ids.insert(group.id.clone());
            }

            sections.push(ReportSectionCollation {
                section,
                observations: section_obs,
                collation_groups: section_groups,
            });
        }

        let unmapped_observations: Vec<ReportObservationItem> = all_observations
            .iter()
            .filter(|item| !mapped_obs_ids.contains(&item.observation.id))
            .cloned()
            .collect();
        let unmapped_obs_ids: HashSet<&str> = unmapped_observations
            .iter()
            .map(|item| item.observation.id.as_str())
            .collect();
        let unmapped_collation_groups: Vec<CollationGroup> = collation_groups
            .iter()
            .filter(|group| {
                group
                    .observation_ids
                    .iter()
                    .any(|oid| unmapped_obs_ids.contains(oid.as_str()))
                    || !placed_group_ids.contains(&group.id)
            })
            .cloned()
            .collect();

        Ok(MonthlyReportDetail {
            report,
            student,
            sections,
            unmapped_observations,
            unmapped_collation_groups,
            all_observations,
            collation_groups,
            unfolded_observation_ids,
        })
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{CreateClassInput, CreateObservationInput, CreateStudentInput};

    #[test]
    fn monthly_reports_period_windows_quote_reuse_and_collation_groups() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("create class");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                ..Default::default()
            })
            .expect("create Mia");

        // No prior report -> suggested start is None
        assert_eq!(
            vault
                .suggest_next_report_period_start(&mia.id)
                .expect("suggest initial"),
            None
        );

        let q1 = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "\"I can zip my jacket all by myself!\"".to_string(),
                student_ids: vec![mia.id.clone()],
                is_quote: true,
                observed_at: Some("2026-09-18T09:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("create q1");
        let q2 = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "\"We made a triangle bridge!\"".to_string(),
                student_ids: vec![mia.id.clone()],
                is_quote: true,
                observed_at: Some("2026-09-25T10:00:00Z".to_string()),
                ..Default::default()
            })
            .expect("create q2");
        let obs3 = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "Mia zipped her jacket independently again.".to_string(),
                student_ids: vec![mia.id.clone()],
                observed_at: Some("2026-09-28T08:45:00Z".to_string()),
                ..Default::default()
            })
            .expect("create obs3");

        // Invalid period window refused
        assert!(matches!(
            vault.create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: mia.id.clone(),
                period_start: "2026-09-30".to_string(),
                period_end: "2026-09-01".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        // Create September report using q1 & obs3
        let sep_report = vault
            .create_monthly_report(CreateMonthlyReportInput {
                class_id: class.id.clone(),
                student_id: mia.id.clone(),
                period_start: "2026-09-01".to_string(),
                period_end: "2026-09-29".to_string(),
                period_label: Some("September 2026".to_string()),
                status: Some(MonthlyReportStatus::Done),
                draft_text: "Mia showed wonderful independence this month.".to_string().into(),
                teacher_edited: Some(true),
                used_observation_ids: vec![q1.id.clone(), obs3.id.clone()],
            })
            .expect("create sep report");
        assert_eq!(sep_report.status, MonthlyReportStatus::Done);
        assert_eq!(sep_report.used_observation_ids.len(), 2);

        // Next suggested period_start is day after previous period_end (2026-09-30)
        assert_eq!(
            vault
                .suggest_next_report_period_start(&mia.id)
                .expect("suggest next"),
            Some("2026-09-30".to_string())
        );

        // Quote reuse prevention: q1 is reported as used; unused quotes in September returns only q2
        let used_quotes = vault
            .list_used_quote_observation_ids(&mia.id, None)
            .expect("used quotes");
        assert_eq!(used_quotes, vec![q1.id.clone()]);
        assert!(vault
            .list_used_quote_observation_ids(&mia.id, Some(&sep_report.id))
            .expect("exclude self")
            .is_empty());

        let unused = vault
            .list_unused_quotes_for_student(&mia.id, "2026-09-01", "2026-09-30", None)
            .expect("unused quotes");
        assert_eq!(unused.len(), 1);
        assert_eq!(unused[0].id, q2.id);

        // Collation Groups (progression + duplicate_cluster) and durable teacher un-fold overrides
        let prog = vault
            .create_collation_group(CreateCollationGroupInput {
                monthly_report_id: sep_report.id.clone(),
                group_type: CollationGroupType::Progression,
                summary_text: Some("Growing self-help confidence with zippers.".to_string()),
                teacher_edited: Some(false),
                observation_ids: vec![q1.id.clone(), obs3.id.clone()],
            })
            .expect("create progression");
        assert_eq!(prog.student_id, mia.id);
        assert_eq!(prog.observation_ids.len(), 2);

        let dup = vault
            .create_collation_group(CreateCollationGroupInput {
                monthly_report_id: sep_report.id.clone(),
                group_type: CollationGroupType::DuplicateCluster,
                summary_text: None,
                teacher_edited: None,
                observation_ids: vec![q2.id.clone()],
            })
            .expect("create duplicate cluster");
        assert_eq!(dup.group_type, CollationGroupType::DuplicateCluster);

        let prog = vault
            .update_collation_group(UpdateCollationGroupInput {
                id: prog.id.clone(),
                summary_text: Some("Teacher-edited progression summary.".to_string()),
                teacher_edited: Some(true),
                ..Default::default()
            })
            .expect("update progression");
        assert!(prog.teacher_edited);

        vault
            .set_collation_observation_override(&sep_report.id, &obs3.id, true)
            .expect("set unfold override");
        assert_eq!(
            vault
                .list_collation_observation_overrides(&sep_report.id)
                .expect("list overrides"),
            vec![obs3.id.clone()]
        );

        // Reopen Vault and confirm overrides & groups persist
        drop(vault);
        let mut reopened = Vault::open(&vault_root).expect("reopen vault");
        assert_eq!(
            reopened
                .list_collation_groups(&sep_report.id)
                .expect("list groups")
                .len(),
            2
        );
        assert_eq!(
            reopened
                .list_collation_observation_overrides(&sep_report.id)
                .expect("list overrides after reopen"),
            vec![obs3.id.clone()]
        );

        // Inverted date window in list_monthly_reports must return Validation error
        assert!(matches!(
            reopened.list_monthly_reports(&ListMonthlyReportsFilter {
                class_id: Some(class.id.clone()),
                period_start: Some("2026-09-25".to_string()),
                period_end: Some("2026-09-10".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        reopened
            .set_collation_observation_override(&sep_report.id, &obs3.id, false)
            .expect("clear override");
        assert!(reopened
            .list_collation_observation_overrides(&sep_report.id)
            .expect("empty overrides")
            .is_empty());
    }

    #[test]
    fn review_fixes_report_cycle_validation_unlabeled_grouping_and_out_of_window_groups() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("create vault");
        let class = vault
            .create_class_with_starter_sections(CreateClassInput {
                name: "K2 Bears".into(),
                academic_year: Some("2026-27".into()),
                coverage_radar_target: Some(3),
            })
            .expect("create class");
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Mia Chen".into(),
                short_name: "Mia".into(),
                ..Default::default()
            })
            .expect("create mia");
        let leo = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Leo Park".into(),
                short_name: "Leo".into(),
                ..Default::default()
            })
            .expect("create leo");

        // Finding 26: invalid ISO date in student override returns date-format error, not inverted-window error
        let bad_date = vault.start_report_cycle(StartReportCycleInput {
            class_id: class.id.clone(),
            period_end: "2026-04-30".into(),
            period_label: None,
            default_first_period_start: Some("2026-04-01".into()),
            student_overrides: vec![StudentReportWindowOverride {
                student_id: mia.id.clone(),
                period_start: Some("2026-02-30".into()),
                period_end: None,
            }],
        });
        let bad_msg = format!("{}", bad_date.expect_err("expected validation error"));
        assert!(
            !bad_msg.contains("cannot be earlier"),
            "invalid ISO date should not report inverted window: {bad_msg}"
        );

        // S5: unlabeled report cycle with per-student period_end override stays in ONE cycle
        let started = vault
            .start_report_cycle(StartReportCycleInput {
                class_id: class.id.clone(),
                period_end: "2026-04-30".into(),
                period_label: None,
                default_first_period_start: Some("2026-04-01".into()),
                student_overrides: vec![StudentReportWindowOverride {
                    student_id: leo.id.clone(),
                    period_start: None,
                    period_end: Some("2026-04-28".into()),
                }],
            })
            .expect("start unlabeled cycle");
        assert_eq!(started.reports.len(), 2);
        assert!(started.reports[0].period_label.is_some());
        assert_eq!(started.reports[0].period_label, started.reports[1].period_label);

        let cycles = vault
            .list_class_report_cycles(&class.id)
            .expect("list cycles");
        assert_eq!(cycles.cycles.len(), 1);
        assert_eq!(cycles.cycles[0].cycle_key, started.cycle_key);
        assert_eq!(cycles.cycles[0].entries.len(), 2);

        // Finding 28: out-of-window CollationGroup remains visible in unmapped_collation_groups
        let mia_report = started
            .reports
            .iter()
            .find(|r| r.student_id == mia.id)
            .expect("mia report");
        let old_obs = vault
            .create_observation(CreateObservationInput {
                class_id: class.id.clone(),
                raw_text: "March observation outside April window".into(),
                student_ids: vec![mia.id.clone()],
                observed_at: Some("2026-03-10T09:00:00Z".into()),
                ..Default::default()
            })
            .expect("old obs");
        let out_of_window_group = vault
            .create_collation_group(CreateCollationGroupInput {
                monthly_report_id: mia_report.id.clone(),
                group_type: CollationGroupType::Progression,
                summary_text: Some("Historical growth".into()),
                teacher_edited: Some(true),
                observation_ids: vec![old_obs.id.clone()],
            })
            .expect("create out-of-window group");
        let detail = vault
            .get_monthly_report_detail(&mia_report.id)
            .expect("detail");
        assert!(detail
            .unmapped_collation_groups
            .iter()
            .any(|g| g.id == out_of_window_group.id));
    }
}
