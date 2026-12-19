//! Planning insights engine (`ADR-0021`, spec §3.1): pairs a **Class**'s **Class Pulse** with a
//! tightly capped, class-level recent delta of **Observations** and **Lesson Reflections**.
//!
//! Implemented once in the Rust core so Desktop, iPhone, Desktop MCP, and Embedded Mobile MCP
//! behave identically. Delta observations never expose per-**Student** IDs or names.

use std::cmp::Ordering;
use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::vault::class_pulse::ClassPulse;
use crate::vault::lesson_reflections::{
    format_relative_age, parse_planning_date, parse_planning_instant, LessonReflectionSignal,
    ListLessonReflectionsFilter,
};
use crate::vault::{ListObservationsFilter, Observation, Vault, VaultError};

pub const DEFAULT_OBSERVATION_WINDOW_DAYS: u32 = 21;
pub const MAX_OBSERVATION_WINDOW_DAYS: u32 = 60;
pub const DEFAULT_REFLECTION_WINDOW_DAYS: u32 = 30;
pub const MAX_REFLECTION_WINDOW_DAYS: u32 = 90;
pub const MAX_PLANNING_OBSERVATIONS: usize = 15;
pub const MAX_PLANNING_REFLECTIONS: usize = 8;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum PlanningInsightsMode {
    /// Only items newer than the **Class Pulse**'s `last_refreshed_at` (full window if never refreshed).
    #[default]
    Delta,
    /// The full observation/reflection windows, for refreshing the **Class Pulse**.
    Refresh,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PlanningInsightsInput {
    /// Target **Class**; defaults to the first active (non-archived) **Class**.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub class_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub mode: PlanningInsightsMode,
    /// Defaults to 21, capped at 60.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub observation_window_days: Option<u32>,
    /// Defaults to 30, capped at 90.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub reflection_window_days: Option<u32>,
    /// Skip the `include_in_planning` / untagged-observation noise filter.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub include_excluded_domains: bool,
    /// Optional RFC 3339 timestamp or `YYYY-MM-DD` override for deterministic windows.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub as_of: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum PlanningObservationScope {
    WholeClass,
    Individual,
}

/// Class-level framing of one recent **Observation** (no student IDs or names).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PlanningObservation {
    pub scope: PlanningObservationScope,
    pub relative_age: String,
    pub observed_at: String,
    /// Names of attached **Learning Domains**.
    pub domains: Vec<String>,
    pub is_milestone: bool,
    pub starred: bool,
    pub is_quote: bool,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PlanningReflection {
    pub id: String,
    pub lesson_id: String,
    pub lesson_title: String,
    pub taught_on: String,
    pub relative_age: String,
    pub signals: Vec<LessonReflectionSignal>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PlanningInsights {
    pub class_id: String,
    pub class_name: String,
    pub mode: PlanningInsightsMode,
    pub generated_at: String,
    pub class_pulse: Option<ClassPulse>,
    /// Cutoff applied in `delta` mode (the pulse's `last_refreshed_at`); `None` means full windows.
    pub delta_since: Option<String>,
    pub observation_window_days: u32,
    pub observation_window_start: String,
    pub reflection_window_days: u32,
    pub reflection_window_start: String,
    pub observations: Vec<PlanningObservation>,
    /// How many eligible observations were dropped by the cap.
    pub observations_truncated_count: usize,
    pub reflections: Vec<PlanningReflection>,
    /// How many eligible reflections were dropped by the cap.
    pub reflections_truncated_count: usize,
}

fn resolve_now(as_of: Option<&str>) -> Result<DateTime<Utc>, VaultError> {
    match as_of.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if let Ok(parsed) = DateTime::parse_from_rfc3339(raw) {
                return Ok(parsed.with_timezone(&Utc));
            }
            NaiveDate::parse_from_str(raw, "%Y-%m-%d")
                .ok()
                .filter(|d| d.format("%Y-%m-%d").to_string() == raw)
                .and_then(|d| d.and_hms_opt(12, 0, 0))
                .map(|naive| naive.and_utc())
                .ok_or_else(|| {
                    VaultError::Validation(format!(
                        "as_of must be an RFC 3339 timestamp or YYYY-MM-DD date, got '{raw}'."
                    ))
                })
        }
        None => Ok(Utc::now()),
    }
}

fn clamp_window(requested: Option<u32>, default: u32, max: u32) -> u32 {
    requested.unwrap_or(default).clamp(1, max)
}

/// Latest instant among the given stored timestamps/dates.
fn latest_instant(values: &[&str]) -> Option<DateTime<Utc>> {
    values.iter().filter_map(|v| parse_planning_instant(v)).max()
}

/// Noise filter (spec §3.1): tagged observations need ≥1 planning domain; untagged ones need to
/// be whole-Class, a milestone, or starred.
fn passes_domain_filter(observation: &Observation, include_in_planning: &HashMap<String, bool>) -> bool {
    if observation.domain_ids.is_empty() {
        return observation.student_ids.is_empty() || observation.is_milestone || observation.starred;
    }
    observation
        .domain_ids
        .iter()
        .any(|id| include_in_planning.get(id).copied().unwrap_or(true))
}

/// Priority ranking: whole-Class → milestone → starred → most recent `observed_at`.
fn rank_observations(a: &Observation, b: &Observation) -> Ordering {
    let key = |o: &Observation| (o.student_ids.is_empty(), o.is_milestone, o.starred);
    key(b)
        .cmp(&key(a))
        .then_with(|| {
            parse_planning_instant(&b.observed_at).cmp(&parse_planning_instant(&a.observed_at))
        })
        .then_with(|| b.created_at.cmp(&a.created_at))
        .then_with(|| a.id.cmp(&b.id))
}

impl Vault {
    /// Assembles **Class Pulse** + capped, class-level recent delta for AI planning.
    pub fn get_planning_insights(
        &self,
        input: PlanningInsightsInput,
    ) -> Result<PlanningInsights, VaultError> {
        let now = resolve_now(input.as_of.as_deref())?;
        let today = now.date_naive();
        let class_id = self
            .resolve_planning_class_id(input.class_id.as_deref())?
            .ok_or_else(|| {
                VaultError::NotFound(
                    "No active Class found in this Vault. Create a Class first.".to_string(),
                )
            })?;
        let class = self.get_class(&class_id)?;
        let class_pulse = self.get_class_pulse_at(&class_id, now)?;

        let delta_since = match input.mode {
            PlanningInsightsMode::Delta => class_pulse
                .as_ref()
                .and_then(|pulse| pulse.last_refreshed_at.clone()),
            PlanningInsightsMode::Refresh => None,
        };
        let cutoff = delta_since.as_deref().and_then(parse_planning_instant);

        let observation_window_days = clamp_window(
            input.observation_window_days,
            DEFAULT_OBSERVATION_WINDOW_DAYS,
            MAX_OBSERVATION_WINDOW_DAYS,
        );
        let reflection_window_days = clamp_window(
            input.reflection_window_days,
            DEFAULT_REFLECTION_WINDOW_DAYS,
            MAX_REFLECTION_WINDOW_DAYS,
        );
        let observation_window_start = (today - Duration::days(observation_window_days as i64))
            .format("%Y-%m-%d")
            .to_string();
        let reflection_window_start = (today - Duration::days(reflection_window_days as i64))
            .format("%Y-%m-%d")
            .to_string();

        // ---- Observations -------------------------------------------------------------
        let domains = self.list_learning_domains()?;
        let include_in_planning: HashMap<String, bool> = domains
            .iter()
            .map(|d| (d.id.clone(), d.include_in_planning))
            .collect();
        let domain_names: HashMap<String, String> = domains
            .into_iter()
            .map(|d| (d.id, d.name))
            .collect();

        let mut eligible_observations: Vec<Observation> = self
            .list_observations(&ListObservationsFilter {
                class_id: class_id.clone(),
                date_from: Some(observation_window_start.clone()),
                ..Default::default()
            })?
            .into_iter()
            .filter(|o| parse_planning_instant(&o.observed_at).is_none_or(|at| at <= now))
            .filter(|o| match cutoff {
                Some(cut) => latest_instant(&[&o.observed_at, &o.created_at, &o.updated_at])
                    .is_some_and(|at| at > cut),
                None => true,
            })
            .filter(|o| input.include_excluded_domains || passes_domain_filter(o, &include_in_planning))
            .collect();
        eligible_observations.sort_by(rank_observations);
        let observations_truncated_count =
            eligible_observations.len().saturating_sub(MAX_PLANNING_OBSERVATIONS);
        let observations = eligible_observations
            .into_iter()
            .take(MAX_PLANNING_OBSERVATIONS)
            .map(|o| PlanningObservation {
                scope: if o.student_ids.is_empty() {
                    PlanningObservationScope::WholeClass
                } else {
                    PlanningObservationScope::Individual
                },
                relative_age: parse_planning_date(&o.observed_at)
                    .map(|d| format_relative_age(d, today))
                    .unwrap_or_default(),
                domains: o
                    .domain_ids
                    .iter()
                    .filter_map(|id| domain_names.get(id).cloned())
                    .collect(),
                observed_at: o.observed_at,
                is_milestone: o.is_milestone,
                starred: o.starred,
                is_quote: o.is_quote,
                text: o.raw_text,
            })
            .collect();

        // ---- Lesson Reflections ------------------------------------------------------
        let today_str = today.format("%Y-%m-%d").to_string();
        let eligible_reflections: Vec<_> = self
            .list_lesson_reflections(&ListLessonReflectionsFilter {
                class_id: Some(class_id.clone()),
                taught_on_from: Some(reflection_window_start.clone()),
                ..Default::default()
            })?
            .into_iter()
            .filter(|r| r.taught_on <= today_str)
            .filter(|r| match cutoff {
                Some(cut) => latest_instant(&[&r.taught_on, &r.created_at, &r.updated_at])
                    .is_some_and(|at| at > cut),
                None => true,
            })
            .collect();
        let reflections_truncated_count =
            eligible_reflections.len().saturating_sub(MAX_PLANNING_REFLECTIONS);
        let kept: Vec<_> = eligible_reflections
            .into_iter()
            .take(MAX_PLANNING_REFLECTIONS)
            .collect();
        let lesson_ids: Vec<String> = kept.iter().map(|r| r.lesson_id.clone()).collect();
        let lesson_titles: HashMap<String, String> = self
            .get_lesson_summaries_by_ids(&lesson_ids)?
            .into_iter()
            .map(|l| (l.id, l.title))
            .collect();
        let reflections = kept
            .into_iter()
            .map(|r| PlanningReflection {
                lesson_title: lesson_titles.get(&r.lesson_id).cloned().unwrap_or_default(),
                relative_age: parse_planning_date(&r.taught_on)
                    .map(|d| format_relative_age(d, today))
                    .unwrap_or_default(),
                id: r.id,
                lesson_id: r.lesson_id,
                taught_on: r.taught_on,
                signals: r.signals,
                notes: r.notes,
            })
            .collect();

        Ok(PlanningInsights {
            class_id,
            class_name: class.name,
            mode: input.mode,
            generated_at: now.to_rfc3339(),
            class_pulse,
            delta_since,
            observation_window_days,
            observation_window_start,
            reflection_window_days,
            reflection_window_start,
            observations,
            observations_truncated_count,
            reflections,
            reflections_truncated_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::params;
    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        ClassPulseEditSource, CreateClassInput, CreateLessonInput, CreateLessonReflectionInput,
        CreateObservationInput, CreateStudentInput, CreateThemeInput, UpsertClassPulseInput,
    };

    const SELF_HELP: &str = "5f537db0-0c29-5563-8456-6cda29b3ed8a";
    const SOCIAL: &str = "5805aa54-5897-5ae9-8eb3-113501d1e441";
    const AS_OF: &str = "2026-12-18T12:00:00Z";

    struct Fixture {
        _dir: TempDir,
        vault: Vault,
        class_id: String,
        student_id: String,
        lesson_id: String,
    }

    fn fixture() -> Fixture {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");
        let class = vault
            .create_class(CreateClassInput {
                name: "K2 Bears".to_string(),
                ..Default::default()
            })
            .expect("class");
        let student = vault
            .create_student(CreateStudentInput {
                class_id: class.id.clone(),
                full_name: "Milos Novak".to_string(),
                short_name: "Milos".to_string(),
                ..Default::default()
            })
            .expect("student");
        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Bug Hunt".to_string(),
                ..Default::default()
            })
            .expect("lesson");
        Fixture {
            _dir: dir,
            vault,
            class_id: class.id,
            student_id: student.id,
            lesson_id: lesson.summary.id,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn observe(
        f: &mut Fixture,
        text: &str,
        observed_at: &str,
        individual: bool,
        domains: &[&str],
        milestone: bool,
        starred: bool,
    ) -> String {
        let obs = f
            .vault
            .create_observation(CreateObservationInput {
                class_id: f.class_id.clone(),
                raw_text: text.to_string(),
                student_ids: if individual { vec![f.student_id.clone()] } else { vec![] },
                domain_ids: domains.iter().map(|d| d.to_string()).collect(),
                is_milestone: milestone,
                starred,
                observed_at: Some(observed_at.to_string()),
                ..Default::default()
            })
            .expect("observation");
        // Pin created/updated so delta cutoffs are deterministic.
        f.vault
            .conn
            .execute(
                "UPDATE observations SET created_at = ?2, updated_at = ?2 WHERE id = ?1",
                params![obs.id, observed_at],
            )
            .unwrap();
        obs.id
    }

    fn texts(insights: &PlanningInsights) -> Vec<&str> {
        insights.observations.iter().map(|o| o.text.as_str()).collect()
    }

    #[test]
    fn noise_filter_ranking_window_and_class_level_framing() {
        let mut f = fixture();
        // Excluded: Self-Help only (routine care).
        observe(&mut f, "Milos eating nicely", "2026-12-17T09:00:00Z", true, &[SELF_HELP], false, false);
        // Included: Self-Help + Social (at least one planning domain).
        observe(&mut f, "Shared snack politely", "2026-12-16T09:00:00Z", true, &[SELF_HELP, SOCIAL], false, false);
        // Untagged individual, not milestone/starred -> excluded.
        observe(&mut f, "Untagged individual", "2026-12-17T10:00:00Z", true, &[], false, false);
        // Untagged but whole-Class / milestone / starred -> included.
        observe(&mut f, "Untagged whole class", "2026-12-10T09:00:00Z", false, &[], false, false);
        observe(&mut f, "Untagged milestone", "2026-12-12T09:00:00Z", true, &[], true, false);
        observe(&mut f, "Untagged starred", "2026-12-15T09:00:00Z", true, &[], false, true);
        // Outside the 21-day window.
        observe(&mut f, "Too old", "2026-11-20T09:00:00Z", false, &[SOCIAL], false, false);
        // Future-dated observation ignored.
        observe(&mut f, "Future", "2026-12-25T09:00:00Z", false, &[SOCIAL], false, false);

        let insights = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                as_of: Some(AS_OF.to_string()),
                ..Default::default()
            })
            .expect("insights");
        assert_eq!(insights.class_name, "K2 Bears");
        assert_eq!(insights.mode, PlanningInsightsMode::Delta);
        assert!(insights.class_pulse.is_none());
        assert_eq!(insights.delta_since, None);
        assert_eq!(insights.observation_window_start, "2026-11-27");
        assert_eq!(insights.reflection_window_start, "2026-11-18");
        assert_eq!(
            texts(&insights),
            vec![
                "Untagged whole class",
                "Untagged milestone",
                "Untagged starred",
                "Shared snack politely",
            ]
        );
        let whole = &insights.observations[0];
        assert_eq!(whole.scope, PlanningObservationScope::WholeClass);
        assert_eq!(whole.relative_age, "8 days ago");
        let shared = &insights.observations[3];
        assert_eq!(shared.scope, PlanningObservationScope::Individual);
        assert_eq!(shared.domains.len(), 2);
        assert_eq!(shared.relative_age, "2 days ago");

        // The serialized payload never carries student IDs or names.
        let json = serde_json::to_string(&insights).unwrap();
        assert!(!json.contains(&f.student_id));
        assert!(!json.contains("studentIds"));
        assert!(!json.contains("Novak"));

        // include_excluded_domains bypasses the noise filter (window still applies).
        let all = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                as_of: Some(AS_OF.to_string()),
                include_excluded_domains: true,
                ..Default::default()
            })
            .expect("all");
        assert_eq!(all.observations.len(), 6);

        // Toggling include_in_planning on Self-Help brings routine care back in.
        f.vault
            .update_learning_domain(crate::vault::UpdateLearningDomainInput {
                id: SELF_HELP.to_string(),
                include_in_planning: Some(true),
                ..Default::default()
            })
            .expect("toggle");
        let toggled = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                as_of: Some(AS_OF.to_string()),
                ..Default::default()
            })
            .expect("toggled");
        assert!(texts(&toggled).contains(&"Milos eating nicely"));

        // Window override (capped at 60) reaches older observations.
        let wide = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                as_of: Some(AS_OF.to_string()),
                observation_window_days: Some(500),
                ..Default::default()
            })
            .expect("wide");
        assert_eq!(wide.observation_window_days, 60);
        assert!(texts(&wide).contains(&"Too old"));
    }

    #[test]
    fn caps_truncation_delta_vs_refresh_and_reflections() {
        let mut f = fixture();
        for day in 0..20 {
            observe(
                &mut f,
                &format!("Whole class {day:02}"),
                &format!("2026-12-{:02}T09:00:00Z", day % 17 + 1),
                false,
                &[SOCIAL],
                false,
                false,
            );
        }
        let capped = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                as_of: Some(AS_OF.to_string()),
                ..Default::default()
            })
            .expect("capped");
        assert_eq!(capped.observations.len(), MAX_PLANNING_OBSERVATIONS);
        assert_eq!(capped.observations_truncated_count, 5);
        // Most-recent-first within equal priority.
        assert!(capped.observations[0].observed_at >= capped.observations[1].observed_at);

        // Reflections: class-scoped, 30-day window, cap 8, newest first.
        let other_class = f
            .vault
            .create_class(CreateClassInput {
                name: "K3 Owls".to_string(),
                ..Default::default()
            })
            .expect("other class");
        for day in 1..=10 {
            f.vault
                .create_lesson_reflection(CreateLessonReflectionInput {
                    lesson_id: f.lesson_id.clone(),
                    class_id: Some(f.class_id.clone()),
                    taught_on: Some(format!("2026-12-{day:02}")),
                    signals: vec![LessonReflectionSignal::TooLong],
                    ..Default::default()
                })
                .expect("reflection");
        }
        f.vault
            .create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: f.lesson_id.clone(),
                class_id: Some(other_class.id.clone()),
                taught_on: Some("2026-12-17".to_string()),
                notes: Some("Other cohort".to_string()),
                ..Default::default()
            })
            .expect("other reflection");
        f.vault
            .create_lesson_reflection(CreateLessonReflectionInput {
                lesson_id: f.lesson_id.clone(),
                class_id: Some(f.class_id.clone()),
                taught_on: Some("2026-10-01".to_string()),
                notes: Some("Too old".to_string()),
                ..Default::default()
            })
            .expect("old reflection");
        f.vault
            .conn
            .execute(
                "UPDATE lesson_reflections SET created_at = taught_on || 'T15:00:00Z', updated_at = taught_on || 'T15:00:00Z'",
                [],
            )
            .unwrap();

        let refresh = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                as_of: Some(AS_OF.to_string()),
                mode: PlanningInsightsMode::Refresh,
                ..Default::default()
            })
            .expect("refresh");
        assert_eq!(refresh.reflections.len(), MAX_PLANNING_REFLECTIONS);
        assert_eq!(refresh.reflections_truncated_count, 2);
        assert_eq!(refresh.reflections[0].taught_on, "2026-12-10");
        assert_eq!(refresh.reflections[0].lesson_title, "Bug Hunt");
        assert_eq!(refresh.reflections[0].relative_age, "8 days ago");
        assert!(refresh.reflections.iter().all(|r| r.notes != "Other cohort" && r.notes != "Too old"));

        // A pulse refreshed on 2026-12-09 narrows delta mode to newer items only.
        let theme = f
            .vault
            .create_theme(CreateThemeInput {
                name: "Insects".to_string(),
                ..Default::default()
            })
            .expect("theme");
        f.vault
            .upsert_class_pulse(UpsertClassPulseInput {
                class_id: f.class_id.clone(),
                body_markdown: Some("- Loves bugs".to_string()),
                current_theme_id: Some(theme.id.clone()),
                source: ClassPulseEditSource::AiRefresh,
                ..Default::default()
            })
            .expect("pulse");
        f.vault
            .conn
            .execute(
                "UPDATE class_pulses SET last_refreshed_at = '2026-12-09T23:00:00Z' WHERE class_id = ?1",
                params![f.class_id],
            )
            .unwrap();

        let delta = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                class_id: Some(f.class_id.clone()),
                as_of: Some(AS_OF.to_string()),
                ..Default::default()
            })
            .expect("delta");
        assert_eq!(delta.delta_since.as_deref(), Some("2026-12-09T23:00:00Z"));
        let pulse = delta.class_pulse.as_ref().expect("pulse present");
        assert_eq!(pulse.active_theme.as_ref().map(|t| t.name.as_str()), Some("Insects"));
        assert_eq!(pulse.age_days, 8);
        assert!(!pulse.is_stale);
        assert!(delta
            .observations
            .iter()
            .all(|o| o.observed_at.as_str() > "2026-12-09T23:00:00Z"));
        assert!(!delta.observations.is_empty());
        assert_eq!(delta.reflections.len(), 1);
        assert_eq!(delta.reflections[0].taught_on, "2026-12-10");
        assert_eq!(delta.reflections_truncated_count, 0);

        // An old observation edited after the cutoff resurfaces in delta mode.
        let old_id: String = f
            .vault
            .conn
            .query_row(
                "SELECT id FROM observations WHERE observed_at = '2026-12-01T09:00:00Z' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        f.vault
            .conn
            .execute(
                "UPDATE observations SET starred = 1, updated_at = '2026-12-12T00:00:00Z' WHERE id = ?1",
                params![old_id],
            )
            .unwrap();
        let resurfaced = f
            .vault
            .get_planning_insights(PlanningInsightsInput {
                as_of: Some(AS_OF.to_string()),
                ..Default::default()
            })
            .expect("resurfaced");
        assert_eq!(resurfaced.observations[0].observed_at, "2026-12-01T09:00:00Z");
        assert!(resurfaced.observations[0].starred);
    }

    #[test]
    fn class_resolution_defaults_to_first_active_class() {
        let dir = TempDir::new().expect("temp dir");
        let mut vault = Vault::create(&dir.path().join("Vault")).expect("vault");
        assert!(matches!(
            vault.get_planning_insights(PlanningInsightsInput::default()),
            Err(VaultError::NotFound(_))
        ));
        vault
            .create_class(CreateClassInput {
                name: "Zebras".to_string(),
                ..Default::default()
            })
            .unwrap();
        let bears = vault
            .create_class(CreateClassInput {
                name: "Bears".to_string(),
                ..Default::default()
            })
            .unwrap();
        let insights = vault
            .get_planning_insights(PlanningInsightsInput::default())
            .expect("insights");
        assert_eq!(insights.class_id, bears.id);
        assert!(matches!(
            vault.get_planning_insights(PlanningInsightsInput {
                class_id: Some("missing".to_string()),
                ..Default::default()
            }),
            Err(VaultError::NotFound(_))
        ));
        assert!(matches!(
            vault.get_planning_insights(PlanningInsightsInput {
                as_of: Some("not-a-date".to_string()),
                ..Default::default()
            }),
            Err(VaultError::Validation(_))
        ));
    }
}
