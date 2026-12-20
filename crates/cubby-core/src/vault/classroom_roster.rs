//! Shared Classroom Hub roster & periods: **Classes**, **Students**, and **Semesters**.
//!
//! Used by both FieldNotes (`vault::fieldnotes`) and Photo Coverage (Ticket 06).

use std::collections::HashSet;
use std::path::Path;

use chrono::{Local, NaiveDate, Utc};
use rusqlite::{params, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::quick_capture::QuickCaptureStudent;
use crate::vault::class_pulse::ClassPulse;
use crate::vault::fieldnotes::{
    seed_starter_report_sections_in_tx, LearningDomain, ListMonthlyReportsFilter,
    ListObservationsFilter, MonthlyReport, Observation, ReportSection,
};
use crate::vault::{ClassroomMediaTarget, Vault, VaultError};

pub const DEFAULT_COVERAGE_RADAR_TARGET: i64 = 3;
pub const DEFAULT_STUDENT_AVATAR_COLOR: &str = "blue";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Class {
    pub id: String,
    pub name: String,
    pub academic_year: Option<String>,
    pub coverage_radar_target: i64,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateClassInput {
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub academic_year: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub coverage_radar_target: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateClassInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub academic_year: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_academic_year: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub coverage_radar_target: Option<i64>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Student {
    pub id: String,
    pub class_id: String,
    pub full_name: String,
    pub short_name: String,
    pub aliases: Vec<String>,
    pub pronouns: Option<String>,
    pub avatar_color: String,
    pub avatar_relative_path: Option<String>,
    pub avatar_sha256: Option<String>,
    pub active: bool,
    pub face_consent: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl Student {
    pub fn to_quick_capture_student(&self) -> QuickCaptureStudent {
        QuickCaptureStudent {
            id: self.id.clone(),
            short_name: self.short_name.clone(),
            full_name: self.full_name.clone(),
            aliases: self.aliases.clone(),
            active: self.active,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateStudentInput {
    pub class_id: String,
    pub full_name: String,
    pub short_name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub aliases: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub pronouns: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub avatar_color: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub face_consent: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateStudentInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub full_name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub short_name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub aliases: Option<Vec<String>>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub pronouns: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_pronouns: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub avatar_color: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub active: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub face_consent: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Semester {
    pub id: String,
    pub name: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateSemesterInput {
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub start_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct UpdateSemesterInput {
    pub id: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub start_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_start_date: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub end_date: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub clear_end_date: bool,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct InitialStudentDraft {
    pub full_name: String,
    pub short_name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub pronouns: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub avatar_color: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateClassWithStudentsInput {
    pub name: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub academic_year: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub coverage_radar_target: Option<i64>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub initial_students: Vec<InitialStudentDraft>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CreateClassWithStudentsResult {
    pub class: Class,
    pub students: Vec<Student>,
    pub report_sections: Vec<ReportSection>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClassroomWorkspaceInput {
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub preferred_class_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub as_of_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentWindowCount {
    pub student_id: String,
    pub observation_count: usize,
    pub window_start: String,
    pub window_end: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentFaceReferenceCount {
    pub student_id: String,
    pub reference_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentFaceReferenceItem {
    pub id: String,
    pub student_id: String,
    pub photo_id: Option<String>,
    pub photo_relative_path: Option<String>,
    pub enrolment_relative_path: Option<String>,
    pub face_box: crate::vault::photo_coverage::NormalizedFaceBox,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ClassroomWorkspace {
    pub classes: Vec<Class>,
    pub active_class: Option<Class>,
    pub students: Vec<Student>,
    pub student_window_counts: Vec<StudentWindowCount>,
    pub student_face_reference_counts: Vec<StudentFaceReferenceCount>,
    pub learning_domains: Vec<LearningDomain>,
    pub report_sections: Vec<ReportSection>,
    pub unsorted_notes_count: usize,
    /// The active **Class**'s **Class Pulse** (`ADR-0021`), if one exists.
    pub class_pulse: Option<ClassPulse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct StudentInspectorDetail {
    pub student: Student,
    pub observations: Vec<Observation>,
    pub monthly_reports: Vec<MonthlyReport>,
    pub face_references: Vec<StudentFaceReferenceItem>,
    pub window_observation_count: usize,
    pub window_start: String,
    pub window_end: String,
}

pub(crate) fn normalize_required_text(label: &str, value: &str) -> Result<String, VaultError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation(format!("{label} cannot be empty.")));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

pub(crate) fn validate_iso_date(label: &str, value: &str) -> Result<String, VaultError> {
    let trimmed = value.trim();
    let parsed = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        VaultError::Validation(format!(
            "{label} must be an ISO date (YYYY-MM-DD), got '{trimmed}'."
        ))
    })?;
    if parsed.format("%Y-%m-%d").to_string() != trimmed {
        return Err(VaultError::Validation(format!(
            "{label} must be a canonical 10-character ISO date (YYYY-MM-DD), got '{trimmed}'."
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_optional_date_range(
    start_date: Option<String>,
    end_date: Option<String>,
) -> Result<(Option<String>, Option<String>), VaultError> {
    let start = match normalize_optional_text(start_date) {
        Some(raw) => Some(validate_iso_date("Semester start date", &raw)?),
        None => None,
    };
    let end = match normalize_optional_text(end_date) {
        Some(raw) => Some(validate_iso_date("Semester end date", &raw)?),
        None => None,
    };
    if let (Some(ref s), Some(ref e)) = (&start, &end) {
        if e < s {
            return Err(VaultError::Validation(format!(
                "Semester end date ({e}) cannot be earlier than start date ({s})."
            )));
        }
    }
    Ok((start, end))
}

fn validate_coverage_radar_target(target: i64) -> Result<i64, VaultError> {
    if target < 1 {
        return Err(VaultError::Validation(format!(
            "Coverage radar target must be at least 1, got {target}."
        )));
    }
    Ok(target)
}

fn normalize_aliases(aliases: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    for raw in aliases {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            normalized.push(trimmed.to_string());
        }
    }
    normalized
}

fn map_class_row(row: &Row<'_>) -> rusqlite::Result<Class> {
    Ok(Class {
        id: row.get(0)?,
        name: row.get(1)?,
        academic_year: row.get(2)?,
        coverage_radar_target: row.get(3)?,
        archived: row.get::<_, i64>(4)? != 0,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

pub(crate) fn map_student_row(row: &Row<'_>) -> rusqlite::Result<Student> {
    let aliases_json: String = row.get(4)?;
    let aliases: Vec<String> = serde_json::from_str(&aliases_json).unwrap_or_default();
    Ok(Student {
        id: row.get(0)?,
        class_id: row.get(1)?,
        full_name: row.get(2)?,
        short_name: row.get(3)?,
        aliases,
        pronouns: row.get(5)?,
        avatar_color: row.get(6)?,
        avatar_relative_path: row.get(7)?,
        avatar_sha256: row.get(8)?,
        active: row.get::<_, i64>(9)? != 0,
        face_consent: row.get::<_, i64>(10)? != 0,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn map_semester_row(row: &Row<'_>) -> rusqlite::Result<Semester> {
    Ok(Semester {
        id: row.get(0)?,
        name: row.get(1)?,
        start_date: row.get(2)?,
        end_date: row.get(3)?,
        archived: row.get::<_, i64>(4)? != 0,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn ensure_unique_student_short_name(
    conn: &rusqlite::Connection,
    class_id: &str,
    short_name: &str,
    exclude_student_id: Option<&str>,
) -> Result<(), VaultError> {
    let needle = short_name.to_lowercase();
    let mut stmt = conn.prepare("SELECT id, short_name FROM students WHERE class_id = ?1")?;
    let rows = stmt.query_map(params![class_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (existing_id, existing_short) = row?;
        if exclude_student_id.is_some_and(|ex| ex == existing_id) {
            continue;
        }
        if existing_short.trim().to_lowercase() == needle {
            return Err(VaultError::Validation(format!(
                "A student with short name '{short_name}' already exists in this class."
            )));
        }
    }
    Ok(())
}

impl Vault {
    // ========================================================================
    // Classes
    // ========================================================================

    /// Returns `true` if this Vault contains any Classroom Hub user data (any Class, Semester,
    /// Classroom Photo, Photo Report Notice, or non-starter Learning Domain).
    pub fn has_classroom_hub_data(&self) -> Result<bool, VaultError> {
        let count: i64 = self.conn.query_row(
            "SELECT
                (SELECT COUNT(*) FROM classes)
                + (SELECT COUNT(*) FROM semesters)
                + (SELECT COUNT(*) FROM classroom_photos)
                + (SELECT COUNT(*) FROM photo_report_notices)
                + (SELECT COUNT(*) FROM learning_domains
                   WHERE id NOT IN (
                       '5f537db0-0c29-5563-8456-6cda29b3ed8a',
                       '5805aa54-5897-5ae9-8eb3-113501d1e441',
                       '3753e9ee-a2a0-5690-bfdc-e5e00c0d731a',
                       'a9862a85-2085-585c-9df7-d4165a7f718d',
                       '42125dc2-8947-5a05-ad23-a18a4bfec547',
                       '763eda1b-1f76-59d8-a136-92abe6c7d7e8'
                   ))",
            [],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn create_class(&mut self, input: CreateClassInput) -> Result<Class, VaultError> {
        let name = normalize_required_text("Class name", &input.name)?;
        let academic_year = normalize_optional_text(input.academic_year);
        let target = validate_coverage_radar_target(
            input
                .coverage_radar_target
                .unwrap_or(DEFAULT_COVERAGE_RADAR_TARGET),
        )?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
            params![id, name, academic_year, target, now, now],
        )?;

        self.get_class(&id)
    }

    /// Creates a **Class** and atomically seeds its editable starter **Report Sections**
    /// mapped to the pre-seeded **Learning Domains** so **Report Studio** works out of the box.
    pub fn create_class_with_starter_sections(
        &mut self,
        input: CreateClassInput,
    ) -> Result<Class, VaultError> {
        let result = self.create_class_with_students(CreateClassWithStudentsInput {
            name: input.name,
            academic_year: input.academic_year,
            coverage_radar_target: input.coverage_radar_target,
            initial_students: Vec::new(),
        })?;
        Ok(result.class)
    }

    /// Atomically creates a **Class**, seeds starter **Report Sections**, and creates any
    /// initial **Students** in a single transaction (rolling back cleanly on validation errors).
    pub fn create_class_with_students(
        &mut self,
        input: CreateClassWithStudentsInput,
    ) -> Result<CreateClassWithStudentsResult, VaultError> {
        let name = normalize_required_text("Class name", &input.name)?;
        let academic_year = normalize_optional_text(input.academic_year);
        let target = validate_coverage_radar_target(
            input
                .coverage_radar_target
                .unwrap_or(DEFAULT_COVERAGE_RADAR_TARGET),
        )?;

        let class_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO classes (id, name, academic_year, coverage_radar_target, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
            params![class_id, name, academic_year, target, now, now],
        )?;
        seed_starter_report_sections_in_tx(&tx, &class_id, &now)?;

        for student in input.initial_students {
            let full_name = normalize_required_text("Student full name", &student.full_name)?;
            let short_name = normalize_required_text("Student short name", &student.short_name)?;
            let pronouns = normalize_optional_text(student.pronouns);
            let avatar_color = normalize_optional_text(student.avatar_color)
                .unwrap_or_else(|| DEFAULT_STUDENT_AVATAR_COLOR.to_string());
            let student_id = Uuid::new_v4().to_string();
            ensure_unique_student_short_name(&tx, &class_id, &short_name, None)?;
            tx.execute(
                "INSERT INTO students (
                    id, class_id, full_name, short_name, aliases_json, pronouns,
                    avatar_color, avatar_relative_path, avatar_sha256,
                    active, face_consent, created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, '[]', ?5, ?6, NULL, NULL, 1, 0, ?7, ?8)",
                params![
                    student_id,
                    class_id,
                    full_name,
                    short_name,
                    pronouns,
                    avatar_color,
                    now,
                    now
                ],
            )?;
        }

        tx.commit()?;

        let class = self.get_class(&class_id)?;
        let students = self.list_students(&class_id, true)?;
        let report_sections = self.list_report_sections(&class_id)?;
        Ok(CreateClassWithStudentsResult {
            class,
            students,
            report_sections,
        })
    }

    pub fn count_active_classroom_unsorted_notes(&self) -> Result<usize, VaultError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*)
             FROM unsorted_notes un
             INNER JOIN classes c ON c.id = un.class_id
             WHERE c.archived = 0",
            [],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    fn resolve_as_of_date(as_of_date: Option<&str>) -> Result<NaiveDate, VaultError> {
        match as_of_date.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => {
                let iso = validate_iso_date("as_of_date", raw)?;
                NaiveDate::parse_from_str(&iso, "%Y-%m-%d").map_err(|_| {
                    VaultError::Validation(format!("Invalid ISO date: '{raw}'."))
                })
            }
            None => Ok(Local::now().date_naive()),
        }
    }

    fn compute_student_open_window_count(
        &self,
        class_id: &str,
        student_id: &str,
        today: NaiveDate,
    ) -> Result<StudentWindowCount, VaultError> {
        let window_end = today.format("%Y-%m-%d").to_string();
        let window_start = self.resolve_student_window_start(
            student_id,
            crate::vault::CoverageRadarWindow::SinceLastReport,
            today,
        )?;

        let count: i64 = self.conn.query_row(
            "SELECT COUNT(DISTINCT o.id)
             FROM observations o
             INNER JOIN observation_students os ON os.observation_id = o.id
             WHERE o.class_id = ?1
               AND os.student_id = ?2
               AND substr(o.observed_at, 1, 10) >= ?3
               AND substr(o.observed_at, 1, 10) <= ?4",
            params![class_id, student_id, window_start, window_end],
            |row| row.get(0),
        )?;

        Ok(StudentWindowCount {
            student_id: student_id.to_string(),
            observation_count: count.max(0) as usize,
            window_start,
            window_end,
        })
    }

    /// Loads the desktop **Classroom** workspace state with silent active-**Class** auto-selection
    /// (picking `preferred_class_id` when active, otherwise the first active non-archived Class).
    pub fn get_classroom_workspace(
        &self,
        input: ClassroomWorkspaceInput,
    ) -> Result<ClassroomWorkspace, VaultError> {
        let today = Self::resolve_as_of_date(input.as_of_date.as_deref())?;
        let classes = self.list_classes(true)?;
        let learning_domains = self.list_learning_domains()?;

        let active_class = input
            .preferred_class_id
            .as_deref()
            .and_then(|pref| classes.iter().find(|c| !c.archived && c.id == pref))
            .or_else(|| classes.iter().find(|c| !c.archived))
            .cloned();

        let Some(ref active) = active_class else {
            return Ok(ClassroomWorkspace {
                classes,
                active_class: None,
                students: Vec::new(),
                student_window_counts: Vec::new(),
                student_face_reference_counts: Vec::new(),
                learning_domains,
                report_sections: Vec::new(),
                unsorted_notes_count: 0,
                class_pulse: None,
            });
        };

        let students = self.list_students(&active.id, true)?;
        let mut student_window_counts = Vec::with_capacity(students.len());
        for student in &students {
            student_window_counts.push(self.compute_student_open_window_count(
                &active.id,
                &student.id,
                today,
            )?);
        }
        let class_refs = self.list_face_references_for_class(&active.id)?;
        let mut ref_count_map: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for fref in class_refs {
            *ref_count_map.entry(fref.student_id).or_insert(0) += 1;
        }
        let student_face_reference_counts = students
            .iter()
            .map(|student| StudentFaceReferenceCount {
                student_id: student.id.clone(),
                reference_count: ref_count_map.get(&student.id).copied().unwrap_or(0),
            })
            .collect();
        let report_sections = self.list_report_sections(&active.id)?;
        let unsorted_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM unsorted_notes WHERE class_id = ?1",
            params![active.id],
            |row| row.get(0),
        )?;
        let class_pulse = self.get_class_pulse_at(&active.id, chrono::Utc::now())?;

        Ok(ClassroomWorkspace {
            classes,
            active_class,
            students,
            student_window_counts,
            student_face_reference_counts,
            learning_domains,
            report_sections,
            unsorted_notes_count: unsorted_count.max(0) as usize,
            class_pulse,
        })
    }

    /// Loads hydrated **Student Inspector** history: profile, full **Observation** history,
    /// full **Monthly Report** history, **Reference Gallery** items, and current open-window
    /// observation count.
    pub fn get_student_inspector_detail(
        &self,
        student_id: &str,
        as_of_date: Option<&str>,
    ) -> Result<StudentInspectorDetail, VaultError> {
        let today = Self::resolve_as_of_date(as_of_date)?;
        let student = self.get_student(student_id)?;
        let observations = self.list_observations(&ListObservationsFilter {
            class_id: student.class_id.clone(),
            student_id: Some(student.id.clone()),
            ..Default::default()
        })?;
        let monthly_reports = self.list_monthly_reports(&ListMonthlyReportsFilter {
            student_id: Some(student.id.clone()),
            ..Default::default()
        })?;
        let raw_refs = self.list_face_references_for_student(&student.id)?;
        let mut face_references = Vec::with_capacity(raw_refs.len());
        for fref in raw_refs {
            let photo_relative_path = match fref.photo_id.as_deref() {
                Some(pid) => self
                    .get_classroom_photo(pid)
                    .ok()
                    .map(|p| p.relative_path),
                None => None,
            };
            face_references.push(StudentFaceReferenceItem {
                id: fref.id,
                student_id: fref.student_id,
                photo_id: fref.photo_id,
                photo_relative_path,
                enrolment_relative_path: fref.enrolment_relative_path,
                face_box: fref.face_box,
                added_at: fref.added_at,
            });
        }
        let window = self.compute_student_open_window_count(&student.class_id, &student.id, today)?;

        Ok(StudentInspectorDetail {
            student,
            observations,
            monthly_reports,
            face_references,
            window_observation_count: window.observation_count,
            window_start: window.window_start,
            window_end: window.window_end,
        })
    }

    pub fn get_class(&self, class_id: &str) -> Result<Class, VaultError> {
        self.conn
            .query_row(
                "SELECT id, name, academic_year, coverage_radar_target, archived, created_at, updated_at
                 FROM classes
                 WHERE id = ?1",
                params![class_id],
                map_class_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Class not found: {class_id}")))
    }

    pub fn list_classes(&self, include_archived: bool) -> Result<Vec<Class>, VaultError> {
        let sql = if include_archived {
            "SELECT id, name, academic_year, coverage_radar_target, archived, created_at, updated_at
             FROM classes
             ORDER BY archived ASC, name COLLATE NOCASE ASC, created_at ASC"
        } else {
            "SELECT id, name, academic_year, coverage_radar_target, archived, created_at, updated_at
             FROM classes
             WHERE archived = 0
             ORDER BY name COLLATE NOCASE ASC, created_at ASC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], map_class_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn update_class(&mut self, input: UpdateClassInput) -> Result<Class, VaultError> {
        let existing = self.get_class(&input.id)?;
        let name = match input.name {
            Some(raw) => normalize_required_text("Class name", &raw)?,
            None => existing.name,
        };
        let academic_year = if input.clear_academic_year {
            None
        } else if input.academic_year.is_some() {
            normalize_optional_text(input.academic_year)
        } else {
            existing.academic_year
        };
        let target = match input.coverage_radar_target {
            Some(val) => validate_coverage_radar_target(val)?,
            None => existing.coverage_radar_target,
        };
        let archived = input.archived.unwrap_or(existing.archived);
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "UPDATE classes
             SET name = ?2, academic_year = ?3, coverage_radar_target = ?4, archived = ?5, updated_at = ?6
             WHERE id = ?1",
            params![
                input.id,
                name,
                academic_year,
                target,
                if archived { 1 } else { 0 },
                now
            ],
        )?;

        self.get_class(&input.id)
    }

    pub fn set_class_archived(
        &mut self,
        class_id: &str,
        archived: bool,
    ) -> Result<Class, VaultError> {
        self.update_class(UpdateClassInput {
            id: class_id.to_string(),
            archived: Some(archived),
            ..Default::default()
        })
    }

    pub fn delete_class(&mut self, class_id: &str) -> Result<(), VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: Option<String> = tx
            .query_row(
                "SELECT id FROM classes WHERE id = ?1",
                params![class_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(VaultError::NotFound(format!("Class not found: {class_id}")));
        }

        let mut media_paths = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT avatar_relative_path FROM students
                 WHERE class_id = ?1 AND avatar_relative_path IS NOT NULL",
            )?;
            for row in stmt.query_map(params![class_id], |r| r.get::<_, String>(0))? {
                media_paths.push(row?);
            }
        }
        {
            let mut stmt = tx.prepare(
                "SELECT cover_relative_path FROM photo_activities
                 WHERE class_id = ?1 AND cover_relative_path IS NOT NULL",
            )?;
            for row in stmt.query_map(params![class_id], |r| r.get::<_, String>(0))? {
                media_paths.push(row?);
            }
        }
        {
            let mut stmt = tx.prepare(
                "SELECT fr.enrolment_relative_path
                 FROM face_references fr
                 INNER JOIN students s ON s.id = fr.student_id
                 WHERE s.class_id = ?1 AND fr.enrolment_relative_path IS NOT NULL",
            )?;
            for row in stmt.query_map(params![class_id], |r| r.get::<_, String>(0))? {
                media_paths.push(row?);
            }
        }

        let mut student_ids = Vec::new();
        {
            let mut stmt = tx.prepare("SELECT id FROM students WHERE class_id = ?1")?;
            for row in stmt.query_map(params![class_id], |r| r.get::<_, String>(0))? {
                student_ids.push(row?);
            }
        }

        tx.execute("DELETE FROM classes WHERE id = ?1", params![class_id])?;
        tx.commit()?;

        if !media_paths.is_empty() {
            let _ = self.delete_managed_classroom_media_batch(&media_paths)?;
        }
        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            for sid in &student_ids {
                let _ = cache.purge_student(sid)?;
            }
        }
        Ok(())
    }

    // ========================================================================
    // Students
    // ========================================================================

    pub fn create_student(&mut self, input: CreateStudentInput) -> Result<Student, VaultError> {
        let _ = self.get_class(&input.class_id)?;
        let full_name = normalize_required_text("Student full name", &input.full_name)?;
        let short_name = normalize_required_text("Student short name", &input.short_name)?;
        let aliases = normalize_aliases(input.aliases);
        let aliases_json = serde_json::to_string(&aliases)?;
        let pronouns = normalize_optional_text(input.pronouns);
        let avatar_color = normalize_optional_text(input.avatar_color)
            .unwrap_or_else(|| DEFAULT_STUDENT_AVATAR_COLOR.to_string());
        let face_consent = input.face_consent.unwrap_or(false);
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_unique_student_short_name(&tx, &input.class_id, &short_name, None)?;
        tx.execute(
            "INSERT INTO students (
                id, class_id, full_name, short_name, aliases_json, pronouns,
                avatar_color, avatar_relative_path, avatar_sha256,
                active, face_consent, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, NULL, 1, ?8, ?9, ?10)",
            params![
                id,
                input.class_id,
                full_name,
                short_name,
                aliases_json,
                pronouns,
                avatar_color,
                if face_consent { 1 } else { 0 },
                now,
                now
            ],
        )?;
        tx.commit()?;

        self.get_student(&id)
    }

    pub fn get_student(&self, student_id: &str) -> Result<Student, VaultError> {
        self.conn
            .query_row(
                "SELECT id, class_id, full_name, short_name, aliases_json, pronouns,
                        avatar_color, avatar_relative_path, avatar_sha256,
                        active, face_consent, created_at, updated_at
                 FROM students
                 WHERE id = ?1",
                params![student_id],
                map_student_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Student not found: {student_id}")))
    }

    pub fn list_students(
        &self,
        class_id: &str,
        include_inactive: bool,
    ) -> Result<Vec<Student>, VaultError> {
        let _ = self.get_class(class_id)?;
        let sql = if include_inactive {
            "SELECT id, class_id, full_name, short_name, aliases_json, pronouns,
                    avatar_color, avatar_relative_path, avatar_sha256,
                    active, face_consent, created_at, updated_at
             FROM students
             WHERE class_id = ?1
             ORDER BY active DESC, short_name COLLATE NOCASE ASC, full_name COLLATE NOCASE ASC, created_at ASC"
        } else {
            "SELECT id, class_id, full_name, short_name, aliases_json, pronouns,
                    avatar_color, avatar_relative_path, avatar_sha256,
                    active, face_consent, created_at, updated_at
             FROM students
             WHERE class_id = ?1 AND active = 1
             ORDER BY short_name COLLATE NOCASE ASC, full_name COLLATE NOCASE ASC, created_at ASC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map(params![class_id], map_student_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    pub fn update_student(&mut self, input: UpdateStudentInput) -> Result<Student, VaultError> {
        let existing = self.get_student(&input.id)?;
        let full_name = match input.full_name {
            Some(raw) => normalize_required_text("Student full name", &raw)?,
            None => existing.full_name,
        };
        let short_name = match input.short_name {
            Some(raw) => normalize_required_text("Student short name", &raw)?,
            None => existing.short_name,
        };
        let aliases = match input.aliases {
            Some(list) => normalize_aliases(list),
            None => existing.aliases,
        };
        let aliases_json = serde_json::to_string(&aliases)?;
        let pronouns = if input.clear_pronouns {
            None
        } else if input.pronouns.is_some() {
            normalize_optional_text(input.pronouns)
        } else {
            existing.pronouns
        };
        let avatar_color = match input.avatar_color {
            Some(raw) => normalize_optional_text(Some(raw))
                .unwrap_or_else(|| DEFAULT_STUDENT_AVATAR_COLOR.to_string()),
            None => existing.avatar_color,
        };
        let active = input.active.unwrap_or(existing.active);
        let face_consent = input.face_consent.unwrap_or(existing.face_consent);
        let disabling_face_consent = input.face_consent == Some(false);
        let opting_in_face_consent = !existing.face_consent && face_consent;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure_unique_student_short_name(&tx, &existing.class_id, &short_name, Some(&existing.id))?;
        tx.execute(
            "UPDATE students
             SET full_name = ?2, short_name = ?3, aliases_json = ?4, pronouns = ?5,
                 avatar_color = ?6, active = ?7, face_consent = ?8, updated_at = ?9
             WHERE id = ?1",
            params![
                existing.id,
                full_name,
                short_name,
                aliases_json,
                pronouns,
                avatar_color,
                if active { 1 } else { 0 },
                if face_consent { 1 } else { 0 },
                now
            ],
        )?;
        let enrol_paths_to_unlink = if disabling_face_consent {
            crate::vault::photo_coverage::forget_student_face_data_in_tx(&tx, &existing.id, &now)?
                .enrolment_paths
        } else {
            Vec::new()
        };
        tx.commit()?;

        if !enrol_paths_to_unlink.is_empty() {
            let _ = self.delete_managed_classroom_media_batch(&enrol_paths_to_unlink)?;
        }
        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            if disabling_face_consent {
                let _ = cache.purge_student(&existing.id)?;
            } else if opting_in_face_consent {
                let _ = cache.reset_analysis_for_student_activities(
                    self,
                    &existing.id,
                    Some("Student opted into on-device face matching"),
                )?;
            }
        }

        self.get_student(&existing.id)
    }

    pub fn set_student_active(
        &mut self,
        student_id: &str,
        active: bool,
    ) -> Result<Student, VaultError> {
        self.update_student(UpdateStudentInput {
            id: student_id.to_string(),
            active: Some(active),
            ..Default::default()
        })
    }

    pub fn set_student_face_consent(
        &mut self,
        student_id: &str,
        face_consent: bool,
    ) -> Result<Student, VaultError> {
        self.update_student(UpdateStudentInput {
            id: student_id.to_string(),
            face_consent: Some(face_consent),
            ..Default::default()
        })
    }

    /// Copies `source_path` into `<vault>/classroom_photos/avatars/<student_id>/<token>/<filename>`,
    /// verifies its size & SHA-256, updates the student record, and routes any previous avatar
    /// file through [`TrashAdapter`] after the SQLite transaction commits.
    pub fn set_student_avatar_from_file(
        &mut self,
        student_id: &str,
        source_path: &Path,
    ) -> Result<Student, VaultError> {
        let existing = self.get_student(student_id)?;
        let old_avatar_path = existing.avatar_relative_path.clone();

        let (_media, updated) = self.copy_and_verify_classroom_media_with_rollback(
            source_path,
            ClassroomMediaTarget::Avatar {
                student_id: student_id.to_string(),
                token: Uuid::new_v4().to_string(),
            },
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "UPDATE students
                     SET avatar_relative_path = ?2, avatar_sha256 = ?3, updated_at = ?4
                     WHERE id = ?1",
                    params![student_id, media.relative_path, media.sha256, now],
                )?;
                vault.get_student(student_id)
            })?;

        if let Some(old_path) = old_avatar_path {
            if updated.avatar_relative_path.as_deref() != Some(old_path.as_str()) {
                let _ = self.delete_managed_classroom_media(&old_path)?;
            }
        }
        Ok(updated)
    }

    /// Writes `bytes` into `<vault>/classroom_photos/avatars/<student_id>/<token>/<filename>`,
    /// verifies its size & SHA-256, updates the student record, and routes any previous avatar
    /// file through [`TrashAdapter`] after commit.
    pub fn set_student_avatar_from_bytes(
        &mut self,
        student_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<Student, VaultError> {
        let existing = self.get_student(student_id)?;
        let old_avatar_path = existing.avatar_relative_path.clone();
        let target = crate::vault::ClassroomMediaTarget::Avatar {
            student_id: student_id.to_string(),
            token: Uuid::new_v4().to_string(),
        };

        let (_media, updated) = self.write_and_verify_classroom_media_bytes_with_rollback(
            filename,
            bytes,
            target,
            |vault, media| {
                let now = Utc::now().to_rfc3339();
                vault.conn.execute(
                    "UPDATE students
                     SET avatar_relative_path = ?2, avatar_sha256 = ?3, updated_at = ?4
                     WHERE id = ?1",
                    params![student_id, media.relative_path, media.sha256, now],
                )?;
                vault.get_student(student_id)
            },
        )?;

        if let Some(old_path) = old_avatar_path {
            if updated.avatar_relative_path.as_deref() != Some(old_path.as_str()) {
                let _ = self.delete_managed_classroom_media(&old_path)?;
            }
        }
        Ok(updated)
    }

    /// Clears a student's managed avatar and routes the removed avatar file through [`TrashAdapter`].
    pub fn clear_student_avatar(&mut self, student_id: &str) -> Result<Student, VaultError> {
        let existing = self.get_student(student_id)?;
        let old_avatar_path = existing.avatar_relative_path.clone();
        if old_avatar_path.is_none() && existing.avatar_sha256.is_none() {
            return Ok(existing);
        }

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE students
             SET avatar_relative_path = NULL, avatar_sha256 = NULL, updated_at = ?2
             WHERE id = ?1",
            params![student_id, now],
        )?;

        if let Some(old_path) = old_avatar_path {
            let _ = self.delete_managed_classroom_media(&old_path)?;
        }
        self.get_student(student_id)
    }

    pub fn delete_student(&mut self, student_id: &str) -> Result<(), VaultError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let avatar_opt: Option<Option<String>> = tx
            .query_row(
                "SELECT avatar_relative_path FROM students WHERE id = ?1",
                params![student_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(avatar) = avatar_opt else {
            return Err(VaultError::NotFound(format!(
                "Student not found: {student_id}"
            )));
        };

        let mut media_paths = Vec::new();
        if let Some(avatar) = avatar {
            media_paths.push(avatar);
        }
        {
            let mut stmt = tx.prepare(
                "SELECT enrolment_relative_path FROM face_references
                 WHERE student_id = ?1 AND enrolment_relative_path IS NOT NULL",
            )?;
            for row in stmt.query_map(params![student_id], |r| r.get::<_, String>(0))? {
                media_paths.push(row?);
            }
        }

        tx.execute("DELETE FROM students WHERE id = ?1", params![student_id])?;
        tx.commit()?;

        if !media_paths.is_empty() {
            let _ = self.delete_managed_classroom_media_batch(&media_paths)?;
        }
        if let Some(ref cache_arc) = self.face_cache {
            let mut cache = cache_arc.lock().map_err(|_| VaultError::LockPoisoned)?;
            let _ = cache.purge_student(student_id)?;
        }
        Ok(())
    }

    // ========================================================================
    // Semesters
    // ========================================================================

    pub fn create_semester(&mut self, input: CreateSemesterInput) -> Result<Semester, VaultError> {
        let name = normalize_required_text("Semester name", &input.name)?;
        let (start_date, end_date) = validate_optional_date_range(input.start_date, input.end_date)?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO semesters (id, name, start_date, end_date, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
            params![id, name, start_date, end_date, now, now],
        )?;

        self.get_semester(&id)
    }

    pub fn get_semester(&self, semester_id: &str) -> Result<Semester, VaultError> {
        self.conn
            .query_row(
                "SELECT id, name, start_date, end_date, archived, created_at, updated_at
                 FROM semesters
                 WHERE id = ?1",
                params![semester_id],
                map_semester_row,
            )
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("Semester not found: {semester_id}")))
    }

    pub fn list_semesters(&self, include_archived: bool) -> Result<Vec<Semester>, VaultError> {
        let sql = if include_archived {
            "SELECT id, name, start_date, end_date, archived, created_at, updated_at
             FROM semesters
             ORDER BY archived ASC,
                      CASE WHEN start_date IS NULL THEN 1 ELSE 0 END ASC,
                      start_date DESC,
                      name COLLATE NOCASE ASC,
                      created_at ASC"
        } else {
            "SELECT id, name, start_date, end_date, archived, created_at, updated_at
             FROM semesters
             WHERE archived = 0
             ORDER BY CASE WHEN start_date IS NULL THEN 1 ELSE 0 END ASC,
                      start_date DESC,
                      name COLLATE NOCASE ASC,
                      created_at ASC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], map_semester_row)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(VaultError::from)
    }

    /// Quietly resolves the active unarchived **Semester**:
    /// 1. `preferred_semester_id` if it matches an unarchived **Semester**.
    /// 2. An unarchived **Semester** whose `[start_date, end_date]` range covers `as_of_date`
    ///    (defaulting to local today), preferring bounded ranges over open-ended ones.
    /// 3. Fallback to the latest unarchived **Semester** (latest `start_date`, then latest `created_at`).
    pub fn resolve_active_semester(
        &self,
        preferred_semester_id: Option<&str>,
        as_of_date: Option<&str>,
    ) -> Result<Option<Semester>, VaultError> {
        let today = Self::resolve_as_of_date(as_of_date)?;
        let active_semesters = self.list_semesters(false)?;
        Ok(resolve_active_semester_from_list(
            &active_semesters,
            preferred_semester_id,
            today,
        ))
    }

    /// Resolves the selected **Semester** for desktop browsing views (mirroring iOS):
    /// 1. An explicitly requested `preferred_semester_id` even if that **Semester** is archived.
    /// 2. Otherwise the active unarchived **Semester** for `as_of_date`.
    /// 3. Otherwise (when every **Semester** in the Vault is archived) the first listed **Semester**.
    pub fn resolve_selected_semester(
        &self,
        semesters: &[Semester],
        preferred_semester_id: Option<&str>,
        as_of_date: Option<&str>,
    ) -> Result<Option<Semester>, VaultError> {
        let today = Self::resolve_as_of_date(as_of_date)?;
        Ok(resolve_selected_semester_from_list(
            semesters,
            preferred_semester_id,
            today,
        ))
    }

    pub fn update_semester(&mut self, input: UpdateSemesterInput) -> Result<Semester, VaultError> {
        let existing = self.get_semester(&input.id)?;
        let name = match input.name {
            Some(raw) => normalize_required_text("Semester name", &raw)?,
            None => existing.name,
        };
        let raw_start = if input.clear_start_date {
            None
        } else if input.start_date.is_some() {
            input.start_date
        } else {
            existing.start_date
        };
        let raw_end = if input.clear_end_date {
            None
        } else if input.end_date.is_some() {
            input.end_date
        } else {
            existing.end_date
        };
        let (start_date, end_date) = validate_optional_date_range(raw_start, raw_end)?;
        let archived = input.archived.unwrap_or(existing.archived);
        let now = Utc::now().to_rfc3339();

        self.conn.execute(
            "UPDATE semesters
             SET name = ?2, start_date = ?3, end_date = ?4, archived = ?5, updated_at = ?6
             WHERE id = ?1",
            params![
                input.id,
                name,
                start_date,
                end_date,
                if archived { 1 } else { 0 },
                now
            ],
        )?;

        self.get_semester(&input.id)
    }

    pub fn set_semester_archived(
        &mut self,
        semester_id: &str,
        archived: bool,
    ) -> Result<Semester, VaultError> {
        self.update_semester(UpdateSemesterInput {
            id: semester_id.to_string(),
            archived: Some(archived),
            ..Default::default()
        })
    }

    /// Deletes a **Semester**, refusing deletion while any **Photo Activities** belong to it.
    pub fn delete_semester(&mut self, semester_id: &str) -> Result<(), VaultError> {
        let _ = self.get_semester(semester_id)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let activity_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM photo_activities WHERE semester_id = ?1",
            params![semester_id],
            |row| row.get(0),
        )?;
        if activity_count > 0 {
            return Err(VaultError::Validation(format!(
                "Cannot delete semester '{semester_id}' while {activity_count} photo activit{} belong to it.",
                if activity_count == 1 { "y" } else { "ies" }
            )));
        }
        tx.execute("DELETE FROM semesters WHERE id = ?1", params![semester_id])?;
        tx.commit()?;
        Ok(())
    }
}

pub(in crate::vault) fn resolve_selected_semester_from_list(
    semesters: &[Semester],
    preferred_semester_id: Option<&str>,
    today: NaiveDate,
) -> Option<Semester> {
    if let Some(pref) = preferred_semester_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(found) = semesters.iter().find(|s| s.id == pref) {
            return Some(found.clone());
        }
    }

    resolve_active_semester_from_list(semesters, None, today)
        .or_else(|| semesters.first().cloned())
}

pub(in crate::vault) fn resolve_active_semester_from_list(
    semesters: &[Semester],
    preferred_semester_id: Option<&str>,
    today: NaiveDate,
) -> Option<Semester> {
    let unarchived: Vec<&Semester> = semesters.iter().filter(|s| !s.archived).collect();
    if unarchived.is_empty() {
        return None;
    }

    if let Some(pref) = preferred_semester_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(found) = unarchived.iter().find(|s| s.id == pref) {
            return Some((*found).clone());
        }
    }

    let today_iso = today.format("%Y-%m-%d").to_string();

    let bounded_match = unarchived
        .iter()
        .copied()
        .filter(|s| {
            matches!(
                (&s.start_date, &s.end_date),
                (Some(start), Some(end)) if start.as_str() <= today_iso.as_str() && today_iso.as_str() <= end.as_str()
            )
        })
        .max_by(|a, b| {
            a.start_date
                .cmp(&b.start_date)
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
    if let Some(found) = bounded_match {
        return Some(found.clone());
    }

    let open_ended_match = unarchived
        .iter()
        .copied()
        .filter(|s| {
            let has_bound = s.start_date.is_some() || s.end_date.is_some();
            let after_start = s
                .start_date
                .as_deref()
                .map_or(true, |start| start <= today_iso.as_str());
            let before_end = s
                .end_date
                .as_deref()
                .map_or(true, |end| today_iso.as_str() <= end);
            has_bound && after_start && before_end
        })
        .max_by(|a, b| {
            a.start_date
                .cmp(&b.start_date)
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
    if let Some(found) = open_ended_match {
        return Some(found.clone());
    }

    unarchived
        .into_iter()
        .max_by(|a, b| {
            a.start_date
                .is_some()
                .cmp(&b.start_date.is_some())
                .then_with(|| a.start_date.cmp(&b.start_date))
                .then_with(|| a.created_at.cmp(&b.created_at))
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::trash::FakeTrashAdapter;
    use crate::vault::compute_bytes_sha256;

    #[test]
    fn classes_students_and_semesters_crud_validation_avatars_and_reopen_persistence() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("Vault");
        let src_dir = dir.path().join("Sources");
        fs::create_dir_all(&src_dir).expect("mkdir sources");

        let trash = Arc::new(FakeTrashAdapter::default());
        let mut vault = Vault::create(&vault_root)
            .expect("create vault")
            .with_trash_adapter(trash.clone());

        // 1. Class CRUD + archiving + coverage_radar_target validation
        assert!(matches!(
            vault.create_class(CreateClassInput {
                name: "   ".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            vault.create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                coverage_radar_target: Some(0),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));

        let class_a = vault
            .create_class(CreateClassInput {
                name: "  K2 Bears  ".to_string(),
                academic_year: Some("2026-2027".to_string()),
                coverage_radar_target: None,
            })
            .expect("create class A");
        assert_eq!(class_a.name, "K2 Bears");
        assert_eq!(class_a.coverage_radar_target, 3);
        assert!(!class_a.archived);

        let class_b = vault
            .create_class(CreateClassInput {
                name: "K1 Cubs".to_string(),
                academic_year: Some("2025-2026".to_string()),
                coverage_radar_target: Some(5),
            })
            .expect("create class B");
        let class_b = vault
            .set_class_archived(&class_b.id, true)
            .expect("archive class B");
        assert!(class_b.archived);
        assert_eq!(vault.list_classes(false).expect("active classes").len(), 1);
        assert_eq!(vault.list_classes(true).expect("all classes").len(), 2);

        // 2. Student CRUD + per-class case-insensitive short_name uniqueness + aliases + face_consent
        let mia = vault
            .create_student(CreateStudentInput {
                class_id: class_a.id.clone(),
                full_name: "Mia Chen".to_string(),
                short_name: "Mia".to_string(),
                aliases: vec![
                    "  Mimi ".to_string(),
                    "mimi".to_string(),
                    "小美".to_string(),
                    "".to_string(),
                ],
                pronouns: Some("she/her".to_string()),
                avatar_color: None,
                face_consent: None,
            })
            .expect("create Mia");
        assert!(mia.active);
        assert!(!mia.face_consent, "face_consent must default to false (opt-in)");
        assert_eq!(mia.avatar_color, "blue");
        assert_eq!(mia.aliases, vec!["Mimi".to_string(), "小美".to_string()]);

        // Duplicate short_name in same class (different case) must fail
        assert!(matches!(
            vault.create_student(CreateStudentInput {
                class_id: class_a.id.clone(),
                full_name: "Mia Park".to_string(),
                short_name: "mIa".to_string(),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
        // Same short_name in a DIFFERENT class is allowed
        let other_mia = vault
            .create_student(CreateStudentInput {
                class_id: class_b.id.clone(),
                full_name: "Mia Park".to_string(),
                short_name: "Mia".to_string(),
                ..Default::default()
            })
            .expect("same short_name in another class");
        assert_eq!(other_mia.short_name, "Mia");

        // Toggle active & face_consent
        let mia = vault
            .set_student_face_consent(&mia.id, true)
            .expect("opt-in consent");
        assert!(mia.face_consent);
        let mia = vault
            .set_student_active(&mia.id, false)
            .expect("archive student");
        assert!(!mia.active);
        assert!(vault.list_students(&class_a.id, false).expect("active").is_empty());
        assert_eq!(vault.list_students(&class_a.id, true).expect("all").len(), 1);
        let mia = vault
            .set_student_active(&mia.id, true)
            .expect("reactivate student");

        // 3. Managed avatar copy, replace (old -> Trash), clear (-> Trash)
        let avatar1 = src_dir.join("mia_v1.png");
        let avatar2 = src_dir.join("mia_v2.png");
        fs::write(&avatar1, b"avatar-v1-bytes").expect("write avatar1");
        fs::write(&avatar2, b"avatar-v2-bytes").expect("write avatar2");

        let mia = vault
            .set_student_avatar_from_file(&mia.id, &avatar1)
            .expect("set avatar v1");
        let path1 = mia.avatar_relative_path.clone().expect("avatar1 path");
        assert!(path1.starts_with(&format!("classroom_photos/avatars/{}/", mia.id)));
        assert_eq!(
            mia.avatar_sha256.as_deref(),
            Some(compute_bytes_sha256(b"avatar-v1-bytes").as_str())
        );
        assert!(vault_root.join(&path1).is_file());

        let mia = vault
            .set_student_avatar_from_file(&mia.id, &avatar2)
            .expect("replace avatar v2");
        let path2 = mia.avatar_relative_path.clone().expect("avatar2 path");
        assert_ne!(path1, path2);
        assert!(vault_root.join(&path2).is_file());
        assert!(!vault_root.join(&path1).exists());
        assert_eq!(trash.trashed_paths().len(), 1);

        let mia = vault.clear_student_avatar(&mia.id).expect("clear avatar");
        assert!(mia.avatar_relative_path.is_none());
        assert!(mia.avatar_sha256.is_none());
        assert!(!vault_root.join(&path2).exists());
        assert_eq!(trash.trashed_paths().len(), 2);

        // 4. Semesters CRUD + archived + delete guard while photo_activities exist
        assert!(matches!(
            vault.create_semester(CreateSemesterInput {
                name: "Bad Dates".to_string(),
                start_date: Some("2026-12-01".to_string()),
                end_date: Some("2026-09-01".to_string()),
            }),
            Err(VaultError::Validation(_))
        ));

        let fall = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                start_date: Some("2026-09-01".to_string()),
                end_date: Some("2027-01-20".to_string()),
            })
            .expect("create fall semester");
        let spring = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Spring".to_string(),
                start_date: Some("2027-02-01".to_string()),
                end_date: Some("2027-06-30".to_string()),
            })
            .expect("create spring semester");
        let spring = vault
            .set_semester_archived(&spring.id, true)
            .expect("archive spring");
        assert!(spring.archived);
        assert_eq!(vault.list_semesters(false).expect("active sems").len(), 1);
        assert_eq!(vault.list_semesters(true).expect("all sems").len(), 2);

        // Attach a photo_activity to `fall` and verify delete_semester refuses deletion
        vault
            .conn()
            .execute(
                "INSERT INTO photo_activities (id, class_id, semester_id, name, activity_date, created_at, updated_at)
                 VALUES ('act-1', ?1, ?2, 'Autumn Walk', '2026-10-12', '2026-10-12T00:00:00Z', '2026-10-12T00:00:00Z')",
                params![class_a.id, fall.id],
            )
            .expect("insert activity");
        assert!(matches!(
            vault.delete_semester(&fall.id),
            Err(VaultError::Validation(_))
        ));
        // Spring has no photo_activities, so deletion succeeds
        vault.delete_semester(&spring.id).expect("delete empty semester");

        // 5. Reopen persistence
        drop(vault);
        let reopened = Vault::open(&vault_root).expect("reopen vault");
        assert_eq!(reopened.get_class(&class_a.id).expect("get class").name, "K2 Bears");
        assert_eq!(reopened.get_student(&mia.id).expect("get student").full_name, "Mia Chen");
        assert_eq!(reopened.get_semester(&fall.id).expect("get sem").name, "2026-27 Fall");
        assert!(matches!(
            reopened.get_semester(&spring.id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn resolve_active_semester_picks_date_match_preferred_and_latest_unarchived_fallback() {
        let dir = TempDir::new().expect("temp dir");
        let vault_root = dir.path().join("SemesterResolveVault");
        let mut vault = Vault::create(&vault_root).expect("create vault");

        // Zero semesters -> None
        assert_eq!(
            vault
                .resolve_active_semester(None, Some("2026-10-15"))
                .expect("zero sems"),
            None
        );

        let fall = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Fall".to_string(),
                start_date: Some("2026-09-01".to_string()),
                end_date: Some("2027-01-20".to_string()),
            })
            .expect("fall");
        let spring = vault
            .create_semester(CreateSemesterInput {
                name: "2026-27 Spring".to_string(),
                start_date: Some("2027-02-01".to_string()),
                end_date: Some("2027-06-30".to_string()),
            })
            .expect("spring");
        let archived_fall = vault
            .create_semester(CreateSemesterInput {
                name: "2025-26 Fall".to_string(),
                start_date: Some("2026-09-01".to_string()),
                end_date: Some("2027-01-20".to_string()),
            })
            .expect("archived fall");
        let archived_fall = vault
            .set_semester_archived(&archived_fall.id, true)
            .expect("archive");

        // Date inside Fall -> picks Fall (never archived)
        assert_eq!(
            vault
                .resolve_active_semester(None, Some("2026-10-15"))
                .expect("fall match")
                .map(|s| s.id),
            Some(fall.id.clone())
        );

        // Date inside Spring -> picks Spring
        assert_eq!(
            vault
                .resolve_active_semester(None, Some("2027-03-10"))
                .expect("spring match")
                .map(|s| s.id),
            Some(spring.id.clone())
        );

        // Date in summer gap after Spring -> falls back to latest unarchived (Spring)
        assert_eq!(
            vault
                .resolve_active_semester(None, Some("2027-07-15"))
                .expect("gap fallback")
                .map(|s| s.id),
            Some(spring.id.clone())
        );

        // Preferred unarchived semester wins over date match
        assert_eq!(
            vault
                .resolve_active_semester(Some(&fall.id), Some("2027-03-10"))
                .expect("preferred")
                .map(|s| s.id),
            Some(fall.id.clone())
        );

        // Archived or unknown preferred semester falls back to date match
        assert_eq!(
            vault
                .resolve_active_semester(Some(&archived_fall.id), Some("2026-10-15"))
                .expect("archived pref ignored")
                .map(|s| s.id),
            Some(fall.id.clone())
        );
        assert_eq!(
            vault
                .resolve_active_semester(Some("missing-id"), Some("2027-03-10"))
                .expect("unknown pref ignored")
                .map(|s| s.id),
            Some(spring.id.clone())
        );

        // Browsing overviews resolve explicitly requested archived semesters while defaulting to active
        let cls = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let _archived_act = vault
            .create_photo_activity(crate::vault::CreatePhotoActivityInput {
                class_id: cls.id.clone(),
                semester_id: archived_fall.id.clone(),
                name: "Archived Autumn".to_string(),
                activity_date: "2025-10-12".to_string(),
                ..Default::default()
            })
            .expect("archived activity");

        let default_overview = vault
            .get_photo_activities_overview(crate::vault::PhotoActivitiesOverviewInput {
                class_id: cls.id.clone(),
                preferred_semester_id: None,
                category: None,
                as_of_date: Some("2026-10-15".to_string()),
            })
            .expect("default overview");
        assert_eq!(default_overview.semesters.len(), 3);
        assert_eq!(
            default_overview.active_semester.as_ref().map(|s| s.id.as_str()),
            Some(fall.id.as_str())
        );

        let archived_overview = vault
            .get_photo_activities_overview(crate::vault::PhotoActivitiesOverviewInput {
                class_id: cls.id.clone(),
                preferred_semester_id: Some(archived_fall.id.clone()),
                category: None,
                as_of_date: Some("2026-10-15".to_string()),
            })
            .expect("archived overview");
        assert_eq!(
            archived_overview.active_semester.as_ref().map(|s| s.id.as_str()),
            Some(archived_fall.id.as_str())
        );
        assert_eq!(archived_overview.activities.len(), 1);
        assert_eq!(archived_overview.activities[0].activity.name, "Archived Autumn");

        let archived_reports = vault
            .get_semester_photo_reports_overview(crate::vault::SemesterPhotoReportsOverviewInput {
                class_id: cls.id.clone(),
                preferred_semester_id: Some(archived_fall.id.clone()),
                as_of_date: Some("2026-10-15".to_string()),
            })
            .expect("archived reports overview");
        assert_eq!(
            archived_reports.active_semester.as_ref().map(|s| s.id.as_str()),
            Some(archived_fall.id.as_str())
        );

        // When every semester is archived, browsing views fall back to the first archived semester
        vault.set_semester_archived(&fall.id, true).expect("archive fall");
        vault.set_semester_archived(&spring.id, true).expect("archive spring");
        let all_archived_overview = vault
            .get_photo_activities_overview(crate::vault::PhotoActivitiesOverviewInput {
                class_id: cls.id.clone(),
                preferred_semester_id: None,
                category: None,
                as_of_date: Some("2026-10-15".to_string()),
            })
            .expect("all archived overview");
        assert!(all_archived_overview.active_semester.is_some());
        assert!(all_archived_overview.active_semester.unwrap().archived);
    }
}
