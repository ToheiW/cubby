//! UniFFI **Lesson Reflection**, **Class Pulse**, and planning-insights read models and mutations
//! (`ADR-0021`). Thin DTO mappings over `cubby-core`; all rules (validation, `teacher_edited`
//! guard, staleness, delta windows, noise filtering) live in the Rust core.

use std::collections::HashMap;

use chrono::{Local, NaiveDate, Utc};
use cubby_core::vault::{
    format_relative_age, ClassPulse, ClassPulseEditSource, CreateLessonReflectionInput,
    LessonReflection, LessonReflectionCohortRelation, LessonReflectionSignal,
    ListLessonReflectionsFilter, PlanningInsights, PlanningInsightsInput, PlanningInsightsMode,
    PlanningObservation, PlanningObservationScope, PlanningReflection, PlanningThemeRef,
    UpdateLearningDomainInput, UpdateLessonReflectionInput, UpsertClassPulseInput, Vault,
};

use crate::classroom::{map_domain, MobileLearningDomain};
use crate::error::CubbyFfiError;

// ---------------------------------------------------------------------------
// Value DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileLessonReflectionSignal {
    WorkedWell,
    TooLong,
    TooHard,
    TooEasy,
    NeedsTweak,
}

impl From<LessonReflectionSignal> for MobileLessonReflectionSignal {
    fn from(value: LessonReflectionSignal) -> Self {
        match value {
            LessonReflectionSignal::WorkedWell => Self::WorkedWell,
            LessonReflectionSignal::TooLong => Self::TooLong,
            LessonReflectionSignal::TooHard => Self::TooHard,
            LessonReflectionSignal::TooEasy => Self::TooEasy,
            LessonReflectionSignal::NeedsTweak => Self::NeedsTweak,
        }
    }
}

impl From<MobileLessonReflectionSignal> for LessonReflectionSignal {
    fn from(value: MobileLessonReflectionSignal) -> Self {
        match value {
            MobileLessonReflectionSignal::WorkedWell => Self::WorkedWell,
            MobileLessonReflectionSignal::TooLong => Self::TooLong,
            MobileLessonReflectionSignal::TooHard => Self::TooHard,
            MobileLessonReflectionSignal::TooEasy => Self::TooEasy,
            MobileLessonReflectionSignal::NeedsTweak => Self::NeedsTweak,
        }
    }
}

/// How a reflection's linked **Class** relates to the **Class** being planned for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileReflectionCohortRelation {
    ActiveClass,
    OtherActiveClass,
    ArchivedClass,
    Unlinked,
}

impl From<LessonReflectionCohortRelation> for MobileReflectionCohortRelation {
    fn from(value: LessonReflectionCohortRelation) -> Self {
        match value {
            LessonReflectionCohortRelation::ActiveClass => Self::ActiveClass,
            LessonReflectionCohortRelation::OtherActiveClass => Self::OtherActiveClass,
            LessonReflectionCohortRelation::ArchivedClass => Self::ArchivedClass,
            LessonReflectionCohortRelation::Unlinked => Self::Unlinked,
        }
    }
}

/// A dated post-teaching **Lesson Reflection**, annotated for planning (relative age, linked
/// **Class** name, cohort relation).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileLessonReflection {
    pub id: String,
    pub lesson_id: String,
    pub class_id: Option<String>,
    pub class_name: Option<String>,
    pub taught_on: String,
    pub relative_age: String,
    pub cohort_relation: MobileReflectionCohortRelation,
    pub signals: Vec<MobileLessonReflectionSignal>,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Latest reflections for one **Lesson** (default 2) plus the total count.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileLessonRecentReflections {
    pub lesson_id: String,
    pub recent_reflections: Vec<MobileLessonReflection>,
    pub total_reflection_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePlanningThemeRef {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
}

impl From<PlanningThemeRef> for MobilePlanningThemeRef {
    fn from(value: PlanningThemeRef) -> Self {
        Self {
            id: value.id,
            name: value.name,
            icon: value.icon,
            color: value.color,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobileClassPulse {
    pub class_id: String,
    pub current_theme_id: Option<String>,
    pub active_theme: Option<MobilePlanningThemeRef>,
    pub theme_focus_note: Option<String>,
    pub body_markdown: String,
    pub teacher_edited: bool,
    pub last_refreshed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Whole days since the last refresh (or `updated_at` when never refreshed).
    pub age_days: i64,
    /// `true` when `body_markdown` is non-empty and `age_days >= 21`.
    pub is_stale: bool,
}

impl From<ClassPulse> for MobileClassPulse {
    fn from(value: ClassPulse) -> Self {
        Self {
            class_id: value.class_id,
            current_theme_id: value.current_theme_id,
            active_theme: value.active_theme.map(Into::into),
            theme_focus_note: value.theme_focus_note,
            body_markdown: value.body_markdown,
            teacher_edited: value.teacher_edited,
            last_refreshed_at: value.last_refreshed_at,
            created_at: value.created_at,
            updated_at: value.updated_at,
            age_days: value.age_days,
            is_stale: value.is_stale,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobilePlanningInsightsMode {
    /// Only items newer than the **Class Pulse**'s last refresh.
    Delta,
    /// The full observation/reflection windows, for refreshing the **Class Pulse**.
    Refresh,
}

impl From<MobilePlanningInsightsMode> for PlanningInsightsMode {
    fn from(value: MobilePlanningInsightsMode) -> Self {
        match value {
            MobilePlanningInsightsMode::Delta => Self::Delta,
            MobilePlanningInsightsMode::Refresh => Self::Refresh,
        }
    }
}

impl From<PlanningInsightsMode> for MobilePlanningInsightsMode {
    fn from(value: PlanningInsightsMode) -> Self {
        match value {
            PlanningInsightsMode::Delta => Self::Delta,
            PlanningInsightsMode::Refresh => Self::Refresh,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobilePlanningObservationScope {
    WholeClass,
    Individual,
}

impl From<PlanningObservationScope> for MobilePlanningObservationScope {
    fn from(value: PlanningObservationScope) -> Self {
        match value {
            PlanningObservationScope::WholeClass => Self::WholeClass,
            PlanningObservationScope::Individual => Self::Individual,
        }
    }
}

/// Class-level framing of one recent **Observation** (no Student IDs or names).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePlanningObservation {
    pub scope: MobilePlanningObservationScope,
    pub relative_age: String,
    pub observed_at: String,
    pub domains: Vec<String>,
    pub is_milestone: bool,
    pub starred: bool,
    pub is_quote: bool,
    pub text: String,
}

impl From<PlanningObservation> for MobilePlanningObservation {
    fn from(value: PlanningObservation) -> Self {
        Self {
            scope: value.scope.into(),
            relative_age: value.relative_age,
            observed_at: value.observed_at,
            domains: value.domains,
            is_milestone: value.is_milestone,
            starred: value.starred,
            is_quote: value.is_quote,
            text: value.text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePlanningReflection {
    pub id: String,
    pub lesson_id: String,
    pub lesson_title: String,
    pub taught_on: String,
    pub relative_age: String,
    pub signals: Vec<MobileLessonReflectionSignal>,
    pub notes: String,
}

impl From<PlanningReflection> for MobilePlanningReflection {
    fn from(value: PlanningReflection) -> Self {
        Self {
            id: value.id,
            lesson_id: value.lesson_id,
            lesson_title: value.lesson_title,
            taught_on: value.taught_on,
            relative_age: value.relative_age,
            signals: value.signals.into_iter().map(Into::into).collect(),
            notes: value.notes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePlanningInsights {
    pub class_id: String,
    pub class_name: String,
    pub mode: MobilePlanningInsightsMode,
    pub generated_at: String,
    pub class_pulse: Option<MobileClassPulse>,
    pub delta_since: Option<String>,
    pub observation_window_days: u32,
    pub observation_window_start: String,
    pub reflection_window_days: u32,
    pub reflection_window_start: String,
    pub observations: Vec<MobilePlanningObservation>,
    pub observations_truncated_count: u32,
    pub reflections: Vec<MobilePlanningReflection>,
    pub reflections_truncated_count: u32,
}

impl From<PlanningInsights> for MobilePlanningInsights {
    fn from(value: PlanningInsights) -> Self {
        Self {
            class_id: value.class_id,
            class_name: value.class_name,
            mode: value.mode.into(),
            generated_at: value.generated_at,
            class_pulse: value.class_pulse.map(Into::into),
            delta_since: value.delta_since,
            observation_window_days: value.observation_window_days,
            observation_window_start: value.observation_window_start,
            reflection_window_days: value.reflection_window_days,
            reflection_window_start: value.reflection_window_start,
            observations: value.observations.into_iter().map(Into::into).collect(),
            observations_truncated_count: u32::try_from(value.observations_truncated_count)
                .unwrap_or(u32::MAX),
            reflections: value.reflections.into_iter().map(Into::into).collect(),
            reflections_truncated_count: u32::try_from(value.reflections_truncated_count)
                .unwrap_or(u32::MAX),
        }
    }
}

// ---------------------------------------------------------------------------
// Typed Inputs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CreateMobileLessonReflectionInput {
    pub lesson_id: String,
    /// Linked **Class**; `None` stores an unlinked reflection (callers pass the active **Class**).
    pub class_id: Option<String>,
    /// `YYYY-MM-DD`; defaults to today's local date.
    pub taught_on: Option<String>,
    pub signals: Vec<MobileLessonReflectionSignal>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpdateMobileLessonReflectionInput {
    pub id: String,
    pub class_id: Option<String>,
    pub clear_class_id: bool,
    pub taught_on: Option<String>,
    /// `None` preserves the stored signals; `Some(vec![])` clears them.
    pub signals: Option<Vec<MobileLessonReflectionSignal>>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MobilePlanningInsightsInput {
    pub class_id: Option<String>,
    pub mode: MobilePlanningInsightsMode,
    pub observation_window_days: Option<u32>,
    pub reflection_window_days: Option<u32>,
    pub include_excluded_domains: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MobileClassPulseEditSource {
    /// A direct teacher edit (sets `teacher_edited` when the body changes).
    Teacher,
    /// An AI refresh the teacher accepted (refused over a teacher-edited pulse unless confirmed).
    AiRefresh,
}

impl From<MobileClassPulseEditSource> for ClassPulseEditSource {
    fn from(value: MobileClassPulseEditSource) -> Self {
        match value {
            MobileClassPulseEditSource::Teacher => Self::Teacher,
            MobileClassPulseEditSource::AiRefresh => Self::AiRefresh,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UpsertMobileClassPulseInput {
    pub class_id: String,
    /// `None` keeps the current body.
    pub body_markdown: Option<String>,
    /// `None` preserves the pinned **Active Theme** unless `clear_current_theme`.
    pub current_theme_id: Option<String>,
    pub clear_current_theme: bool,
    /// `None` preserves the focus note unless `clear_theme_focus_note`.
    pub theme_focus_note: Option<String>,
    pub clear_theme_focus_note: bool,
    pub source: MobileClassPulseEditSource,
    pub overwrite_teacher_edited: bool,
}

// ---------------------------------------------------------------------------
// Mapping helpers
// ---------------------------------------------------------------------------

fn class_name_archived_map(vault: &Vault) -> Result<HashMap<String, (String, bool)>, CubbyFfiError> {
    Ok(vault
        .list_classes(true)?
        .into_iter()
        .map(|c| (c.id, (c.name, c.archived)))
        .collect())
}

fn active_class_id(vault: &Vault) -> Result<Option<String>, CubbyFfiError> {
    Ok(vault.list_classes(false)?.into_iter().next().map(|c| c.id))
}

fn map_reflection(
    reflection: LessonReflection,
    classes: &HashMap<String, (String, bool)>,
    active_class_id: Option<&str>,
    today: NaiveDate,
) -> MobileLessonReflection {
    let class = reflection
        .class_id
        .as_deref()
        .and_then(|id| classes.get(id));
    let cohort_relation = match (reflection.class_id.as_deref(), class) {
        (None, _) | (Some(_), None) => MobileReflectionCohortRelation::Unlinked,
        (Some(id), Some((_, archived))) => {
            if *archived {
                MobileReflectionCohortRelation::ArchivedClass
            } else if active_class_id == Some(id) {
                MobileReflectionCohortRelation::ActiveClass
            } else {
                MobileReflectionCohortRelation::OtherActiveClass
            }
        }
    };
    let relative_age = NaiveDate::parse_from_str(
        reflection.taught_on.get(..10).unwrap_or(&reflection.taught_on),
        "%Y-%m-%d",
    )
    .map(|d| format_relative_age(d, today))
    .unwrap_or_default();
    MobileLessonReflection {
        id: reflection.id,
        lesson_id: reflection.lesson_id,
        class_name: class.map(|(name, _)| name.clone()),
        class_id: reflection.class_id,
        taught_on: reflection.taught_on,
        relative_age,
        cohort_relation,
        signals: reflection.signals.into_iter().map(Into::into).collect(),
        notes: reflection.notes,
        created_at: reflection.created_at,
        updated_at: reflection.updated_at,
    }
}

fn map_single_reflection(
    vault: &Vault,
    reflection: LessonReflection,
) -> Result<MobileLessonReflection, CubbyFfiError> {
    let classes = class_name_archived_map(vault)?;
    let active = active_class_id(vault)?;
    Ok(map_reflection(
        reflection,
        &classes,
        active.as_deref(),
        Local::now().date_naive(),
    ))
}

/// Active **Class** **Class Pulse** for the Class tab workspace snapshot.
pub(crate) fn load_class_pulse(
    vault: &Vault,
    class_id: &str,
) -> Result<Option<MobileClassPulse>, CubbyFfiError> {
    Ok(vault
        .get_class_pulse_at(class_id, Utc::now())?
        .map(MobileClassPulse::from))
}

// ---------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------

/// Lists reflections newest first by **Lesson** and/or **Class** (at least one is required).
pub fn list_lesson_reflections(
    vault: &Vault,
    lesson_id: Option<String>,
    class_id: Option<String>,
    taught_on_from: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<MobileLessonReflection>, CubbyFfiError> {
    let rows = vault.list_lesson_reflections(&ListLessonReflectionsFilter {
        lesson_id,
        class_id,
        taught_on_from,
        limit,
    })?;
    let classes = class_name_archived_map(vault)?;
    let active = active_class_id(vault)?;
    let today = Local::now().date_naive();
    Ok(rows
        .into_iter()
        .map(|r| map_reflection(r, &classes, active.as_deref(), today))
        .collect())
}

pub fn get_lesson_recent_reflections(
    vault: &Vault,
    lesson_id: String,
    active_class_id: Option<String>,
    limit: Option<u32>,
    as_of_date: Option<String>,
) -> Result<MobileLessonRecentReflections, CubbyFfiError> {
    let recent = vault.get_lesson_recent_reflections(
        cubby_core::vault::LessonRecentReflectionsInput {
            lesson_id,
            active_class_id,
            limit,
            as_of_date,
        },
    )?;
    Ok(MobileLessonRecentReflections {
        lesson_id: recent.lesson_id,
        recent_reflections: recent
            .recent_reflections
            .into_iter()
            .map(|s| MobileLessonReflection {
                id: s.id,
                lesson_id: s.lesson_id,
                class_id: s.class_id,
                class_name: s.class_name,
                taught_on: s.taught_on,
                relative_age: s.relative_age,
                cohort_relation: s.cohort_relation.into(),
                signals: s.signals.into_iter().map(Into::into).collect(),
                notes: s.notes,
                created_at: s.created_at,
                updated_at: s.updated_at,
            })
            .collect(),
        total_reflection_count: recent.total_reflection_count,
    })
}

/// **Class Pulse** for `class_id`, or the first active **Class** when `None`.
pub fn get_class_pulse(
    vault: &Vault,
    class_id: Option<String>,
) -> Result<Option<MobileClassPulse>, CubbyFfiError> {
    let id = match class_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(id) => id,
        None => match active_class_id(vault)? {
            Some(id) => id,
            None => return Ok(None),
        },
    };
    Ok(vault.get_class_pulse(&id)?.map(MobileClassPulse::from))
}

pub fn get_planning_insights(
    vault: &Vault,
    input: MobilePlanningInsightsInput,
) -> Result<MobilePlanningInsights, CubbyFfiError> {
    Ok(vault
        .get_planning_insights(PlanningInsightsInput {
            class_id: input.class_id,
            mode: input.mode.into(),
            observation_window_days: input.observation_window_days,
            reflection_window_days: input.reflection_window_days,
            include_excluded_domains: input.include_excluded_domains,
            as_of: None,
        })?
        .into())
}

// ---------------------------------------------------------------------------
// Mutations
// ---------------------------------------------------------------------------

pub fn create_lesson_reflection(
    vault: &mut Vault,
    input: CreateMobileLessonReflectionInput,
) -> Result<MobileLessonReflection, CubbyFfiError> {
    let created = vault.create_lesson_reflection(CreateLessonReflectionInput {
        lesson_id: input.lesson_id,
        class_id: input.class_id,
        taught_on: input.taught_on,
        signals: input.signals.into_iter().map(Into::into).collect(),
        notes: input.notes,
    })?;
    map_single_reflection(vault, created)
}

pub fn update_lesson_reflection(
    vault: &mut Vault,
    input: UpdateMobileLessonReflectionInput,
) -> Result<MobileLessonReflection, CubbyFfiError> {
    let updated = vault.update_lesson_reflection(UpdateLessonReflectionInput {
        id: input.id,
        class_id: input.class_id,
        clear_class_id: input.clear_class_id,
        taught_on: input.taught_on,
        signals: input
            .signals
            .map(|signals| signals.into_iter().map(Into::into).collect()),
        notes: input.notes,
    })?;
    map_single_reflection(vault, updated)
}

pub fn delete_lesson_reflection(
    vault: &mut Vault,
    reflection_id: String,
) -> Result<(), CubbyFfiError> {
    vault.delete_lesson_reflection(&reflection_id)?;
    Ok(())
}

pub fn upsert_class_pulse(
    vault: &mut Vault,
    input: UpsertMobileClassPulseInput,
) -> Result<MobileClassPulse, CubbyFfiError> {
    Ok(vault
        .upsert_class_pulse(UpsertClassPulseInput {
            class_id: input.class_id,
            body_markdown: input.body_markdown,
            current_theme_id: input.current_theme_id,
            clear_current_theme: input.clear_current_theme,
            theme_focus_note: input.theme_focus_note,
            clear_theme_focus_note: input.clear_theme_focus_note,
            source: input.source.into(),
            overwrite_teacher_edited: input.overwrite_teacher_edited,
        })?
        .into())
}

/// Toggles whether **Observations** tagged with a **Learning Domain** feed AI planning.
pub fn set_learning_domain_include_in_planning(
    vault: &mut Vault,
    domain_id: String,
    include_in_planning: bool,
) -> Result<MobileLearningDomain, CubbyFfiError> {
    let updated = vault.update_learning_domain(UpdateLearningDomainInput {
        id: domain_id,
        include_in_planning: Some(include_in_planning),
        ..Default::default()
    })?;
    Ok(map_domain(updated))
}
