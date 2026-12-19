mod entities;
mod matching;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use nucleo_matcher::{Config, Matcher};
use serde::{Deserialize, Serialize};

use super::{AssetKind, ListAssetsInput, ListLessonsInput, Vault, VaultError};
use matching::{resolve_limit, resolve_theme_names, resolve_today, CompiledQuery};

pub const DEFAULT_COMMAND_PALETTE_LIMIT_PER_GROUP: u32 = 5;
pub const MAX_COMMAND_PALETTE_LIMIT_PER_GROUP: u32 = 25;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteSearchInput {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub limit_per_group: Option<u32>,
    /// Optional `YYYY-MM-DD` override for deterministic testing of relative Timetable Week jumps.
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(optional))]
    pub today: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteSearchResult {
    pub query: String,
    pub is_empty_query: bool,
    pub lessons: Vec<CommandPaletteLessonHit>,
    pub assets: Vec<CommandPaletteAssetHit>,
    pub asset_groups: Vec<CommandPaletteAssetGroupHit>,
    pub themes: Vec<CommandPaletteThemeHit>,
    pub tags: Vec<CommandPaletteTagHit>,
    pub calendar_events: Vec<CommandPaletteCalendarEventHit>,
    pub calendar_todos: Vec<CommandPaletteTodoHit>,
    pub inbox_items: Vec<CommandPaletteInboxHit>,
    pub timetable_weeks: Vec<CommandPaletteTimetableWeekHit>,
    pub students: Vec<CommandPaletteStudentHit>,
    pub observations: Vec<CommandPaletteObservationHit>,
}

/// Lesson search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `title`
/// (matching `Array.from(title)` in JavaScript for mixed ASCII, CJK, and emoji highlighting).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteLessonHit {
    pub id: String,
    pub title: String,
    pub theme_names: Vec<String>,
    pub updated_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Asset search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `title`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteAssetHit {
    pub id: String,
    pub title: String,
    pub kind: AssetKind,
    pub filename: Option<String>,
    pub is_missing: bool,
    pub group_id: Option<String>,
    pub already_made: bool,
    pub theme_names: Vec<String>,
    pub updated_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Asset Group search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `title`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteAssetGroupHit {
    pub id: String,
    pub title: String,
    pub asset_count: usize,
    pub has_missing_files: bool,
    pub theme_names: Vec<String>,
    pub updated_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Theme search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `name`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteThemeHit {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub lesson_count: usize,
    pub asset_count: usize,
    pub title_match_indices: Vec<u32>,
}

/// Tag search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `name`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteTagHit {
    pub id: String,
    pub name: String,
    pub title_match_indices: Vec<u32>,
}

/// Calendar Event search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `title`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteCalendarEventHit {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub end_date: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub color: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Todo search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `title`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteTodoHit {
    pub id: String,
    pub title: String,
    pub due_date: Option<String>,
    pub completed_at: Option<String>,
    pub event_id: Option<String>,
    pub event_title: Option<String>,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Inbox item search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `filename`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteInboxHit {
    pub relative_path: String,
    pub filename: String,
    pub subfolder: Option<String>,
    pub kind: AssetKind,
    pub size_bytes: i64,
    pub modified_at: String,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Timetable Week search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `label`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteTimetableWeekHit {
    pub week_start_date: String,
    pub label: String,
    pub note: Option<String>,
    pub is_materialized: bool,
    pub is_relative_jump: bool,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Active Student search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `full_name`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteStudentHit {
    pub id: String,
    pub class_id: String,
    pub class_name: String,
    pub full_name: String,
    pub short_name: String,
    pub aliases: Vec<String>,
    pub avatar_color: String,
    pub avatar_relative_path: Option<String>,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

/// Observation search hit. `title_match_indices` are 0-based Unicode scalar (`char`) indices into `preview_text`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CommandPaletteObservationHit {
    pub id: String,
    pub class_id: String,
    pub preview_text: String,
    pub observed_at: String,
    pub is_quote: bool,
    pub is_milestone: bool,
    pub starred: bool,
    pub student_names: Vec<String>,
    pub domain_names: Vec<String>,
    pub title_match_indices: Vec<u32>,
    pub match_hint: Option<String>,
}

impl Vault {
    pub fn search_command_palette(
        &self,
        input: CommandPaletteSearchInput,
    ) -> Result<CommandPaletteSearchResult, VaultError> {
        let limit = resolve_limit(input.limit_per_group)?;
        let today = resolve_today(input.today.as_deref())?;
        let compiled = CompiledQuery::new(&input.query);

        let themes = self.list_themes()?;
        let theme_map: HashMap<String, String> = themes
            .iter()
            .map(|t| (t.id.clone(), t.name.clone()))
            .collect();

        if compiled.is_empty() {
            let mut lessons = self.list_lessons(ListLessonsInput::default())?;
            lessons.sort_by(|a, b| {
                b.updated_at
                    .cmp(&a.updated_at)
                    .then_with(|| a.id.cmp(&b.id))
            });
            let lesson_hits = lessons
                .into_iter()
                .take(limit)
                .map(|lesson| CommandPaletteLessonHit {
                    id: lesson.id,
                    title: lesson.title,
                    theme_names: resolve_theme_names(&lesson.theme_ids, &theme_map),
                    updated_at: lesson.updated_at,
                    title_match_indices: Vec::new(),
                    match_hint: None,
                })
                .collect();

            let mut assets = self.list_assets(ListAssetsInput::default())?;
            assets.sort_by(|a, b| {
                b.updated_at
                    .cmp(&a.updated_at)
                    .then_with(|| a.id.cmp(&b.id))
            });
            let asset_hits = assets
                .into_iter()
                .take(limit)
                .map(|asset| CommandPaletteAssetHit {
                    id: asset.id,
                    title: asset.title,
                    kind: asset.kind,
                    filename: asset.filename,
                    is_missing: asset.is_missing,
                    group_id: asset.group_id,
                    already_made: asset.already_made,
                    theme_names: resolve_theme_names(&asset.theme_ids, &theme_map),
                    updated_at: asset.updated_at,
                    title_match_indices: Vec::new(),
                    match_hint: None,
                })
                .collect();

            return Ok(CommandPaletteSearchResult {
                query: compiled.trimmed,
                is_empty_query: true,
                lessons: lesson_hits,
                assets: asset_hits,
                asset_groups: Vec::new(),
                themes: Vec::new(),
                tags: Vec::new(),
                calendar_events: Vec::new(),
                calendar_todos: Vec::new(),
                inbox_items: Vec::new(),
                timetable_weeks: Vec::new(),
                students: Vec::new(),
                observations: Vec::new(),
            });
        }

        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut utf32_buf: Vec<char> = Vec::new();
        let mut indices_scratch: Vec<u32> = Vec::new();

        let lesson_hits = self.search_lessons(
            &compiled,
            limit,
            &theme_map,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let asset_hits = self.search_assets(
            &compiled,
            limit,
            &theme_map,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let asset_group_hits = self.search_asset_groups(
            &compiled,
            limit,
            &theme_map,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let theme_hits = Self::search_themes(
            themes,
            &compiled,
            limit,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        );
        let tag_hits = self.search_tags(
            &compiled,
            limit,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let (calendar_event_hits, event_title_by_id) = self.search_calendar_events(
            &compiled,
            limit,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let todo_hits = self.search_calendar_todos(
            &compiled,
            limit,
            &event_title_by_id,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let inbox_hits = self.search_inbox_items(
            &compiled,
            limit,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let timetable_week_hits = self.search_timetable_weeks(
            &compiled,
            today,
            limit,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;
        let (student_hits, observation_hits) = self.search_students_and_observations(
            &compiled,
            limit,
            &mut matcher,
            &mut utf32_buf,
            &mut indices_scratch,
        )?;

        Ok(CommandPaletteSearchResult {
            query: compiled.trimmed,
            is_empty_query: false,
            lessons: lesson_hits,
            assets: asset_hits,
            asset_groups: asset_group_hits,
            themes: theme_hits,
            tags: tag_hits,
            calendar_events: calendar_event_hits,
            calendar_todos: todo_hits,
            inbox_items: inbox_hits,
            timetable_weeks: timetable_week_hits,
            students: student_hits,
            observations: observation_hits,
        })
    }
}
