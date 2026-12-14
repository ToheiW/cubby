use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, Local, NaiveDate};
use nucleo_matcher::pattern::{Atom, AtomKind, CaseMatching, Normalization};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::{Deserialize, Serialize};

use super::{
    format_iso_date, normalize_week_start_date, AssetKind, ListAssetsInput, ListLessonsInput,
    Vault, VaultError,
};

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

struct SecondaryField<'a> {
    text: &'a str,
    hint: String,
    /// Lower priority wins when choosing which secondary hint to surface.
    priority: u8,
}

struct MatchEvaluation {
    tier: u8,
    title_score: u32,
    secondary_score: u32,
    title_match_indices: Vec<u32>,
    match_hint: Option<String>,
}

fn normalize_whitespace_lower(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn compare_due_dates(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(da), Some(db)) => da.cmp(db),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

struct CompiledQuery {
    trimmed: String,
    normalized_lower: String,
    atoms: Vec<Atom>,
}

impl CompiledQuery {
    fn new(raw: &str) -> Self {
        let trimmed = raw.trim().to_string();
        let normalized_lower = normalize_whitespace_lower(&trimmed);
        let atoms = trimmed
            .split_whitespace()
            .map(|token| {
                Atom::new(
                    token,
                    CaseMatching::Ignore,
                    Normalization::Smart,
                    AtomKind::Fuzzy,
                    false,
                )
            })
            .collect();
        Self {
            trimmed,
            normalized_lower,
            atoms,
        }
    }

    fn is_empty(&self) -> bool {
        self.atoms.is_empty()
    }
}

fn evaluate_candidate(
    query: &CompiledQuery,
    primary_title: &str,
    secondary_fields: &[SecondaryField<'_>],
    matcher: &mut Matcher,
    utf32_buf: &mut Vec<char>,
    indices_scratch: &mut Vec<u32>,
) -> Option<MatchEvaluation> {
    if query.is_empty() {
        return None;
    }

    let mut title_match_indices: Vec<u32> = Vec::new();
    let mut title_score: u32 = 0;
    let mut secondary_score: u32 = 0;
    let mut title_matched_count: usize = 0;
    let mut best_hint: Option<(u8, u16, String)> = None;

    for atom in &query.atoms {
        indices_scratch.clear();
        let haystack = Utf32Str::new(primary_title, utf32_buf);
        if let Some(score) = atom.indices(haystack, matcher, indices_scratch) {
            title_matched_count += 1;
            title_score = title_score.saturating_add(u32::from(score));
            title_match_indices.extend(indices_scratch.iter().copied());
            continue;
        }

        // Token did not match primary_title: must match at least one secondary field (AND semantics).
        let mut token_best: Option<(u8, u16, &str)> = None;
        for field in secondary_fields {
            if field.text.trim().is_empty() {
                continue;
            }
            let field_haystack = Utf32Str::new(field.text, utf32_buf);
            if let Some(score) = atom.score(field_haystack, matcher) {
                let replace = match token_best {
                    None => true,
                    Some((best_prio, best_score, _)) => {
                        field.priority < best_prio
                            || (field.priority == best_prio && score > best_score)
                    }
                };
                if replace {
                    token_best = Some((field.priority, score, field.hint.as_str()));
                }
            }
        }

        let (prio, score, hint) = token_best?;
        secondary_score = secondary_score.saturating_add(u32::from(score));
        let replace_hint = match &best_hint {
            None => true,
            Some((cur_prio, cur_score, _)) => {
                prio < *cur_prio || (prio == *cur_prio && score > *cur_score)
            }
        };
        if replace_hint {
            best_hint = Some((prio, score, hint.to_string()));
        }
    }

    title_match_indices.sort_unstable();
    title_match_indices.dedup();

    let all_in_title = title_matched_count == query.atoms.len();
    let title_normalized = normalize_whitespace_lower(primary_title);
    let tier = if all_in_title {
        if title_normalized == query.normalized_lower {
            5
        } else if title_normalized.starts_with(&query.normalized_lower) {
            4
        } else if title_normalized.contains(&query.normalized_lower) {
            3
        } else {
            2
        }
    } else if title_matched_count > 0 {
        1
    } else {
        0
    };

    let match_hint = if all_in_title {
        None
    } else {
        best_hint.map(|(_, _, hint)| hint)
    };

    Some(MatchEvaluation {
        tier,
        title_score,
        secondary_score,
        title_match_indices,
        match_hint,
    })
}

fn asset_kind_keyword(kind: AssetKind) -> (&'static str, &'static str) {
    match kind {
        AssetKind::Pdf => ("pdf", "Kind: PDF"),
        AssetKind::Office => ("office", "Kind: Office"),
        AssetKind::Image => ("image", "Kind: Image"),
        AssetKind::Audio => ("audio", "Kind: Audio"),
        AssetKind::Text => ("text note", "Kind: Text"),
        AssetKind::Other => ("other file", "Kind: File"),
    }
}

fn resolve_theme_names(theme_ids: &[String], theme_map: &HashMap<String, String>) -> Vec<String> {
    theme_ids
        .iter()
        .filter_map(|id| theme_map.get(id).cloned())
        .collect()
}

fn short_month_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

fn full_month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

fn format_week_range(monday: NaiveDate) -> String {
    let sunday = monday + Duration::days(6);
    if monday.year() == sunday.year() {
        format!(
            "{} {} – {} {}, {}",
            short_month_name(monday.month()),
            monday.day(),
            short_month_name(sunday.month()),
            sunday.day(),
            sunday.year()
        )
    } else {
        format!(
            "{} {}, {} – {} {}, {}",
            short_month_name(monday.month()),
            monday.day(),
            monday.year(),
            short_month_name(sunday.month()),
            sunday.day(),
            sunday.year()
        )
    }
}

fn format_week_of_label(monday: NaiveDate) -> String {
    format!(
        "Week of {} {}, {}",
        short_month_name(monday.month()),
        monday.day(),
        monday.year()
    )
}

fn build_week_date_aliases(monday: NaiveDate) -> String {
    let sunday = monday + Duration::days(6);
    let mut parts = vec![
        format_iso_date(monday),
        format!("{:04}-{:02}", monday.year(), monday.month()),
        format!("{} {}", full_month_name(monday.month()), monday.year()),
        format!("{} {}", short_month_name(monday.month()), monday.year()),
        format_week_range(monday),
    ];
    if sunday.month() != monday.month() || sunday.year() != monday.year() {
        parts.push(format!("{:04}-{:02}", sunday.year(), sunday.month()));
        parts.push(format!(
            "{} {}",
            full_month_name(sunday.month()),
            sunday.year()
        ));
        parts.push(format!(
            "{} {}",
            short_month_name(sunday.month()),
            sunday.year()
        ));
    }
    parts.join(" ")
}

fn truncate_single_line(raw: &str, max_chars: usize) -> String {
    let collapsed = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = collapsed.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn resolve_today(override_today: Option<&str>) -> Result<NaiveDate, VaultError> {
    match override_today.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
            VaultError::Validation(format!(
                "Invalid today date '{raw}': expected YYYY-MM-DD."
            ))
        }),
        None => Ok(Local::now().date_naive()),
    }
}

fn resolve_limit(raw: Option<u32>) -> Result<usize, VaultError> {
    match raw {
        None => Ok(DEFAULT_COMMAND_PALETTE_LIMIT_PER_GROUP as usize),
        Some(0) => Err(VaultError::Validation(format!(
            "limit_per_group must be between 1 and {MAX_COMMAND_PALETTE_LIMIT_PER_GROUP}."
        ))),
        Some(n) if n > MAX_COMMAND_PALETTE_LIMIT_PER_GROUP => Err(VaultError::Validation(format!(
            "limit_per_group must be between 1 and {MAX_COMMAND_PALETTE_LIMIT_PER_GROUP}, got {n}."
        ))),
        Some(n) => Ok(n as usize),
    }
}

impl Vault {
    fn load_all_props_by_lesson(&self) -> Result<HashMap<String, Vec<String>>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT lesson_id, label
             FROM props
             ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for row in rows {
            let (lesson_id, label) = row?;
            map.entry(lesson_id).or_default().push(label);
        }
        Ok(map)
    }

    fn load_materialized_timetable_weeks(
        &self,
    ) -> Result<Vec<(String, Option<String>, String)>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT week_start_date, note, updated_at
             FROM timetable_weeks
             ORDER BY week_start_date DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut weeks = Vec::new();
        for row in rows {
            weeks.push(row?);
        }
        Ok(weeks)
    }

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

        // 1. Lessons
        let lessons = self.list_lessons(ListLessonsInput::default())?;
        let props_by_lesson = self.load_all_props_by_lesson()?;
        let mut scored_lessons: Vec<(u8, u32, u32, CommandPaletteLessonHit)> = Vec::new();
        for lesson in lessons {
            let theme_names = resolve_theme_names(&lesson.theme_ids, &theme_map);
            let props = props_by_lesson.get(&lesson.id);
            let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
            if let Some(prop_labels) = props {
                for label in prop_labels {
                    secondary.push(SecondaryField {
                        text: label.as_str(),
                        hint: format!("Prop: {label}"),
                        priority: 1,
                    });
                }
            }
            for tag in &lesson.tags {
                secondary.push(SecondaryField {
                    text: tag.name.as_str(),
                    hint: format!("Tag: {}", tag.name),
                    priority: 2,
                });
            }
            for theme_name in &theme_names {
                secondary.push(SecondaryField {
                    text: theme_name.as_str(),
                    hint: format!("Theme: {theme_name}"),
                    priority: 2,
                });
            }
            if !lesson.aims_markdown.trim().is_empty() {
                secondary.push(SecondaryField {
                    text: lesson.aims_markdown.as_str(),
                    hint: "Aims".to_string(),
                    priority: 4,
                });
            }

            if let Some(eval) = evaluate_candidate(
                &compiled,
                &lesson.title,
                &secondary,
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_lessons.push((
                    eval.tier,
                    eval.title_score,
                    eval.secondary_score,
                    CommandPaletteLessonHit {
                        id: lesson.id,
                        title: lesson.title,
                        theme_names,
                        updated_at: lesson.updated_at,
                        title_match_indices: eval.title_match_indices,
                        match_hint: eval.match_hint,
                    },
                ));
            }
        }
        scored_lessons.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.updated_at.cmp(&a.3.updated_at))
                .then_with(|| a.3.id.cmp(&b.3.id))
        });
        let lesson_hits: Vec<CommandPaletteLessonHit> = scored_lessons
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect();

        // 2. Standalone Assets
        let assets = self.list_assets(ListAssetsInput::default())?;
        let mut scored_assets: Vec<(u8, u32, u32, CommandPaletteAssetHit)> = Vec::new();
        for asset in assets {
            let theme_names = resolve_theme_names(&asset.theme_ids, &theme_map);
            let (kind_kw, kind_hint) = asset_kind_keyword(asset.kind);
            let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
            if let Some(filename) = asset.filename.as_deref() {
                secondary.push(SecondaryField {
                    text: filename,
                    hint: format!("File: {filename}"),
                    priority: 1,
                });
            }
            for tag in &asset.tags {
                secondary.push(SecondaryField {
                    text: tag.name.as_str(),
                    hint: format!("Tag: {}", tag.name),
                    priority: 2,
                });
            }
            for theme_name in &theme_names {
                secondary.push(SecondaryField {
                    text: theme_name.as_str(),
                    hint: format!("Theme: {theme_name}"),
                    priority: 2,
                });
            }
            secondary.push(SecondaryField {
                text: kind_kw,
                hint: kind_hint.to_string(),
                priority: 3,
            });
            if asset.already_made {
                secondary.push(SecondaryField {
                    text: "already made",
                    hint: "Already Made".to_string(),
                    priority: 3,
                });
            }
            if !asset.notes_markdown.trim().is_empty() {
                secondary.push(SecondaryField {
                    text: asset.notes_markdown.as_str(),
                    hint: "Notes".to_string(),
                    priority: 4,
                });
            }

            if let Some(eval) = evaluate_candidate(
                &compiled,
                &asset.title,
                &secondary,
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_assets.push((
                    eval.tier,
                    eval.title_score,
                    eval.secondary_score,
                    CommandPaletteAssetHit {
                        id: asset.id,
                        title: asset.title,
                        kind: asset.kind,
                        filename: asset.filename,
                        is_missing: asset.is_missing,
                        group_id: asset.group_id,
                        already_made: asset.already_made,
                        theme_names,
                        updated_at: asset.updated_at,
                        title_match_indices: eval.title_match_indices,
                        match_hint: eval.match_hint,
                    },
                ));
            }
        }
        scored_assets.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.updated_at.cmp(&a.3.updated_at))
                .then_with(|| a.3.id.cmp(&b.3.id))
        });
        let asset_hits: Vec<CommandPaletteAssetHit> = scored_assets
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect();

        // 3. Asset Groups
        let groups = self.list_asset_groups(ListAssetsInput::default())?;
        let mut scored_groups: Vec<(u8, u32, u32, CommandPaletteAssetGroupHit)> = Vec::new();
        for group in groups {
            let theme_names = resolve_theme_names(&group.theme_ids, &theme_map);
            let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
            for member in &group.assets {
                if let Some(filename) = member.filename.as_deref() {
                    secondary.push(SecondaryField {
                        text: filename,
                        hint: format!("Contains: {filename}"),
                        priority: 1,
                    });
                }
                secondary.push(SecondaryField {
                    text: member.title.as_str(),
                    hint: format!("Contains: {}", member.title),
                    priority: 1,
                });
                if !member.notes_markdown.trim().is_empty() {
                    secondary.push(SecondaryField {
                        text: member.notes_markdown.as_str(),
                        hint: format!("Contains: {}", member.title),
                        priority: 3,
                    });
                }
            }
            for tag in &group.tags {
                secondary.push(SecondaryField {
                    text: tag.name.as_str(),
                    hint: format!("Tag: {}", tag.name),
                    priority: 2,
                });
            }
            for theme_name in &theme_names {
                secondary.push(SecondaryField {
                    text: theme_name.as_str(),
                    hint: format!("Theme: {theme_name}"),
                    priority: 2,
                });
            }
            if !group.notes_markdown.trim().is_empty() {
                secondary.push(SecondaryField {
                    text: group.notes_markdown.as_str(),
                    hint: "Notes".to_string(),
                    priority: 4,
                });
            }

            if let Some(eval) = evaluate_candidate(
                &compiled,
                &group.title,
                &secondary,
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_groups.push((
                    eval.tier,
                    eval.title_score,
                    eval.secondary_score,
                    CommandPaletteAssetGroupHit {
                        id: group.id,
                        title: group.title,
                        asset_count: group.assets.len(),
                        has_missing_files: group.has_missing_files,
                        theme_names,
                        updated_at: group.updated_at,
                        title_match_indices: eval.title_match_indices,
                        match_hint: eval.match_hint,
                    },
                ));
            }
        }
        scored_groups.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.updated_at.cmp(&a.3.updated_at))
                .then_with(|| a.3.id.cmp(&b.3.id))
        });
        let asset_group_hits: Vec<CommandPaletteAssetGroupHit> = scored_groups
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect();

        // 4. Themes
        let mut scored_themes: Vec<(u8, u32, i64, CommandPaletteThemeHit)> = Vec::new();
        for theme in themes {
            if let Some(eval) = evaluate_candidate(
                &compiled,
                &theme.name,
                &[],
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_themes.push((
                    eval.tier,
                    eval.title_score,
                    theme.sort_order,
                    CommandPaletteThemeHit {
                        id: theme.id,
                        name: theme.name,
                        icon: theme.icon,
                        color: theme.color,
                        lesson_count: theme.lesson_count,
                        asset_count: theme.asset_count,
                        title_match_indices: eval.title_match_indices,
                    },
                ));
            }
        }
        scored_themes.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.3.id.cmp(&b.3.id))
        });
        let theme_hits: Vec<CommandPaletteThemeHit> = scored_themes
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect();

        // 5. Tags
        let tags = self.list_tags()?;
        let mut scored_tags: Vec<(u8, u32, CommandPaletteTagHit)> = Vec::new();
        for tag in tags {
            if let Some(eval) = evaluate_candidate(
                &compiled,
                &tag.name,
                &[],
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_tags.push((
                    eval.tier,
                    eval.title_score,
                    CommandPaletteTagHit {
                        id: tag.id,
                        name: tag.name,
                        title_match_indices: eval.title_match_indices,
                    },
                ));
            }
        }
        scored_tags.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.name.to_lowercase().cmp(&b.2.name.to_lowercase()))
                .then_with(|| a.2.id.cmp(&b.2.id))
        });
        let tag_hits: Vec<CommandPaletteTagHit> = scored_tags
            .into_iter()
            .take(limit)
            .map(|(_, _, hit)| hit)
            .collect();

        // 6. Calendar Events
        let events = self.list_calendar_events()?;
        let event_title_by_id: HashMap<String, String> = events
            .iter()
            .map(|e| (e.id.clone(), e.title.clone()))
            .collect();
        let mut scored_events: Vec<(u8, u32, u32, String, CommandPaletteCalendarEventHit)> =
            Vec::new();
        for event in events {
            let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
            secondary.push(SecondaryField {
                text: event.start_date.as_str(),
                hint: format!("Date: {}", event.start_date),
                priority: 2,
            });
            if event.end_date != event.start_date {
                secondary.push(SecondaryField {
                    text: event.end_date.as_str(),
                    hint: format!("Date: {} – {}", event.start_date, event.end_date),
                    priority: 2,
                });
            }
            if let Some(notes) = event.notes.as_deref().filter(|s| !s.trim().is_empty()) {
                secondary.push(SecondaryField {
                    text: notes,
                    hint: "Notes".to_string(),
                    priority: 4,
                });
            }

            if let Some(eval) = evaluate_candidate(
                &compiled,
                &event.title,
                &secondary,
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_events.push((
                    eval.tier,
                    eval.title_score,
                    eval.secondary_score,
                    event.updated_at,
                    CommandPaletteCalendarEventHit {
                        id: event.id,
                        title: event.title,
                        start_date: event.start_date,
                        end_date: event.end_date,
                        start_time: event.start_time,
                        end_time: event.end_time,
                        color: event.color,
                        title_match_indices: eval.title_match_indices,
                        match_hint: eval.match_hint,
                    },
                ));
            }
        }
        scored_events.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.4.start_date.cmp(&a.4.start_date))
                .then_with(|| b.3.cmp(&a.3))
                .then_with(|| a.4.id.cmp(&b.4.id))
        });
        let calendar_event_hits: Vec<CommandPaletteCalendarEventHit> = scored_events
            .into_iter()
            .take(limit)
            .map(|(_, _, _, _, hit)| hit)
            .collect();

        // 7. Calendar Todos (open strictly prioritized ahead of completed)
        let todos = self.list_calendar_todos()?;
        let mut scored_todos: Vec<(bool, u8, u32, u32, String, CommandPaletteTodoHit)> = Vec::new();
        for todo in todos {
            let is_open = todo.completed_at.is_none();
            let event_title = todo
                .event_id
                .as_ref()
                .and_then(|eid| event_title_by_id.get(eid).cloned());
            let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
            if let Some(ref ev_title) = event_title {
                secondary.push(SecondaryField {
                    text: ev_title.as_str(),
                    hint: format!("Event: {ev_title}"),
                    priority: 1,
                });
            }
            if let Some(due_date) = todo.due_date.as_deref() {
                secondary.push(SecondaryField {
                    text: due_date,
                    hint: format!("Due: {due_date}"),
                    priority: 2,
                });
            }
            if let Some(notes) = todo.notes.as_deref().filter(|s| !s.trim().is_empty()) {
                secondary.push(SecondaryField {
                    text: notes,
                    hint: "Notes".to_string(),
                    priority: 4,
                });
            }

            if let Some(eval) = evaluate_candidate(
                &compiled,
                &todo.title,
                &secondary,
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_todos.push((
                    is_open,
                    eval.tier,
                    eval.title_score,
                    eval.secondary_score,
                    todo.updated_at,
                    CommandPaletteTodoHit {
                        id: todo.id,
                        title: todo.title,
                        due_date: todo.due_date,
                        completed_at: todo.completed_at,
                        event_id: todo.event_id,
                        event_title,
                        title_match_indices: eval.title_match_indices,
                        match_hint: eval.match_hint,
                    },
                ));
            }
        }
        scored_todos.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.cmp(&a.3))
                .then_with(|| compare_due_dates(a.5.due_date.as_deref(), b.5.due_date.as_deref()))
                .then_with(|| b.4.cmp(&a.4))
                .then_with(|| a.5.id.cmp(&b.5.id))
        });
        let todo_hits: Vec<CommandPaletteTodoHit> = scored_todos
            .into_iter()
            .take(limit)
            .map(|(_, _, _, _, _, hit)| hit)
            .collect();

        // 8. Inbox items (live filesystem scan)
        let inbox_items = self.scan_inbox()?;
        let mut scored_inbox: Vec<(u8, u32, u32, CommandPaletteInboxHit)> = Vec::new();
        for item in inbox_items {
            let (kind_kw, kind_hint) = asset_kind_keyword(item.kind);
            let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
            if let Some(subfolder) = item.subfolder.as_deref() {
                secondary.push(SecondaryField {
                    text: subfolder,
                    hint: format!("Folder: {subfolder}"),
                    priority: 1,
                });
            }
            secondary.push(SecondaryField {
                text: kind_kw,
                hint: kind_hint.to_string(),
                priority: 3,
            });

            if let Some(eval) = evaluate_candidate(
                &compiled,
                &item.filename,
                &secondary,
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_inbox.push((
                    eval.tier,
                    eval.title_score,
                    eval.secondary_score,
                    CommandPaletteInboxHit {
                        relative_path: item.relative_path,
                        filename: item.filename,
                        subfolder: item.subfolder,
                        kind: item.kind,
                        size_bytes: item.size_bytes,
                        modified_at: item.modified_at,
                        title_match_indices: eval.title_match_indices,
                        match_hint: eval.match_hint,
                    },
                ));
            }
        }
        scored_inbox.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.modified_at.cmp(&a.3.modified_at))
                .then_with(|| a.3.relative_path.cmp(&b.3.relative_path))
        });
        let inbox_hits: Vec<CommandPaletteInboxHit> = scored_inbox
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect();

        // 9. Timetable Weeks (smart relative jumps + materialized weeks + direct ISO date jump)
        let materialized_rows = self.load_materialized_timetable_weeks()?;
        let materialized_map: HashMap<String, Option<String>> = materialized_rows
            .iter()
            .map(|(start, note, _)| (start.clone(), note.clone()))
            .collect();

        let this_monday = normalize_week_start_date(&format_iso_date(today))?;
        let next_monday = this_monday + Duration::days(7);
        let last_monday = this_monday - Duration::days(7);

        struct WeekCandidate {
            week_start_date: String,
            label: String,
            note: Option<String>,
            is_materialized: bool,
            is_relative_jump: bool,
            relative_aliases: &'static str,
            date_aliases: String,
            direct_date_hint: Option<String>,
        }

        let mut seen_week_starts: HashSet<String> = HashSet::new();
        let mut week_candidates: Vec<WeekCandidate> = Vec::new();

        for (monday, prefix, aliases) in [
            (this_monday, "This Week", "this week current week today"),
            (next_monday, "Next Week", "next week"),
            (last_monday, "Last Week", "last week previous week"),
        ] {
            let iso = format_iso_date(monday);
            seen_week_starts.insert(iso.clone());
            let is_materialized = materialized_map.contains_key(&iso);
            let note = materialized_map.get(&iso).cloned().flatten();
            week_candidates.push(WeekCandidate {
                week_start_date: iso,
                label: format!("{prefix} · {}", format_week_range(monday)),
                note,
                is_materialized,
                is_relative_jump: true,
                relative_aliases: aliases,
                date_aliases: build_week_date_aliases(monday),
                direct_date_hint: None,
            });
        }

        for (iso, note, _) in materialized_rows {
            if !seen_week_starts.insert(iso.clone()) {
                continue;
            }
            let Ok(monday) = NaiveDate::parse_from_str(&iso, "%Y-%m-%d") else {
                continue;
            };
            week_candidates.push(WeekCandidate {
                week_start_date: iso,
                label: format_week_of_label(monday),
                note,
                is_materialized: true,
                is_relative_jump: false,
                relative_aliases: "",
                date_aliases: build_week_date_aliases(monday),
                direct_date_hint: None,
            });
        }

        // If the query is an exact YYYY-MM-DD date whose Monday is not already listed, offer a jump.
        if let Ok(parsed_date) = NaiveDate::parse_from_str(&compiled.trimmed, "%Y-%m-%d") {
            let target_monday = normalize_week_start_date(&format_iso_date(parsed_date))?;
            let target_iso = format_iso_date(target_monday);
            if seen_week_starts.insert(target_iso.clone()) {
                week_candidates.push(WeekCandidate {
                    week_start_date: target_iso,
                    label: format_week_of_label(target_monday),
                    note: None,
                    is_materialized: false,
                    is_relative_jump: false,
                    relative_aliases: "",
                    date_aliases: format!(
                        "{} {}",
                        build_week_date_aliases(target_monday),
                        compiled.trimmed
                    ),
                    direct_date_hint: Some(format!("Date: {}", compiled.trimmed)),
                });
            }
        }

        let mut scored_weeks: Vec<(u8, bool, u32, u32, CommandPaletteTimetableWeekHit)> = Vec::new();
        for cand in week_candidates {
            let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
            if let Some(note) = cand.note.as_deref().filter(|s| !s.trim().is_empty()) {
                secondary.push(SecondaryField {
                    text: note,
                    hint: format!("Note: {}", truncate_single_line(note, 48)),
                    priority: 1,
                });
            }
            if !cand.relative_aliases.is_empty() {
                secondary.push(SecondaryField {
                    text: cand.relative_aliases,
                    hint: format!("Week: {}", cand.week_start_date),
                    priority: 2,
                });
            }
            secondary.push(SecondaryField {
                text: cand.date_aliases.as_str(),
                hint: cand
                    .direct_date_hint
                    .clone()
                    .unwrap_or_else(|| format!("Week: {}", cand.week_start_date)),
                priority: 2,
            });

            if let Some(eval) = evaluate_candidate(
                &compiled,
                &cand.label,
                &secondary,
                &mut matcher,
                &mut utf32_buf,
                &mut indices_scratch,
            ) {
                scored_weeks.push((
                    eval.tier,
                    cand.is_relative_jump,
                    eval.title_score,
                    eval.secondary_score,
                    CommandPaletteTimetableWeekHit {
                        week_start_date: cand.week_start_date,
                        label: cand.label,
                        note: cand.note,
                        is_materialized: cand.is_materialized,
                        is_relative_jump: cand.is_relative_jump,
                        title_match_indices: eval.title_match_indices,
                        match_hint: eval.match_hint,
                    },
                ));
            }
        }
        scored_weeks.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.cmp(&a.3))
                .then_with(|| b.4.week_start_date.cmp(&a.4.week_start_date))
        });
        let timetable_week_hits: Vec<CommandPaletteTimetableWeekHit> = scored_weeks
            .into_iter()
            .take(limit)
            .map(|(_, _, _, _, hit)| hit)
            .collect();

        // 10. Active Classroom Students & Observations (non-archived Classes)
        let active_classes = self.list_classes(false)?;
        let domains = self.list_learning_domains()?;
        let domain_name_by_id: HashMap<String, String> = domains
            .into_iter()
            .map(|d| (d.id, d.name))
            .collect();

        let mut student_name_by_id: HashMap<String, String> = HashMap::new();
        let mut scored_students: Vec<(u8, u32, u32, CommandPaletteStudentHit)> = Vec::new();
        let mut scored_observations: Vec<(u8, u32, u32, String, CommandPaletteObservationHit)> =
            Vec::new();

        for class in &active_classes {
            let class_students = self.list_students(&class.id, true)?;
            for s in &class_students {
                student_name_by_id.insert(s.id.clone(), s.short_name.clone());
            }

            for student in class_students.into_iter().filter(|s| s.active) {
                let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
                secondary.push(SecondaryField {
                    text: student.short_name.as_str(),
                    hint: format!("@{}", student.short_name),
                    priority: 1,
                });
                for alias in &student.aliases {
                    secondary.push(SecondaryField {
                        text: alias.as_str(),
                        hint: format!("Alias: {alias}"),
                        priority: 1,
                    });
                }
                secondary.push(SecondaryField {
                    text: class.name.as_str(),
                    hint: format!("Class: {}", class.name),
                    priority: 3,
                });

                if let Some(eval) = evaluate_candidate(
                    &compiled,
                    &student.full_name,
                    &secondary,
                    &mut matcher,
                    &mut utf32_buf,
                    &mut indices_scratch,
                ) {
                    scored_students.push((
                        eval.tier,
                        eval.title_score,
                        eval.secondary_score,
                        CommandPaletteStudentHit {
                            id: student.id,
                            class_id: student.class_id,
                            class_name: class.name.clone(),
                            full_name: student.full_name,
                            short_name: student.short_name,
                            aliases: student.aliases,
                            avatar_color: student.avatar_color,
                            avatar_relative_path: student.avatar_relative_path,
                            title_match_indices: eval.title_match_indices,
                            match_hint: eval.match_hint,
                        },
                    ));
                }
            }
        }

        // Bulk-load observations, observation_students, and observation_domains across all
        // active (non-archived) classes in 3 queries instead of 1 + 3N.
        if !active_classes.is_empty() {
            let mut obs_student_ids: HashMap<String, Vec<String>> = HashMap::new();
            {
                let mut stmt = self.conn.prepare(
                    "SELECT os.observation_id, os.student_id
                     FROM observation_students os
                     INNER JOIN observations o ON o.id = os.observation_id
                     INNER JOIN classes c ON c.id = o.class_id
                     WHERE c.archived = 0
                     ORDER BY os.observation_id ASC, os.student_id ASC",
                )?;
                let rows = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (obs_id, sid) = row?;
                    obs_student_ids.entry(obs_id).or_default().push(sid);
                }
            }

            let mut obs_domain_ids: HashMap<String, Vec<String>> = HashMap::new();
            {
                let mut stmt = self.conn.prepare(
                    "SELECT od.observation_id, od.domain_id
                     FROM observation_domains od
                     INNER JOIN observations o ON o.id = od.observation_id
                     INNER JOIN classes c ON c.id = o.class_id
                     WHERE c.archived = 0
                     ORDER BY od.observation_id ASC, od.domain_id ASC",
                )?;
                let rows = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (obs_id, did) = row?;
                    obs_domain_ids.entry(obs_id).or_default().push(did);
                }
            }

            let mut obs_stmt = self.conn.prepare(
                "SELECT o.id, o.class_id, o.raw_text, o.is_quote, o.is_milestone,
                        o.starred, o.context_text, o.observed_at
                 FROM observations o
                 INNER JOIN classes c ON c.id = o.class_id
                 WHERE c.archived = 0
                 ORDER BY o.observed_at DESC, o.created_at DESC, o.id DESC",
            )?;
            let obs_rows = obs_stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)? != 0,
                    row.get::<_, i64>(4)? != 0,
                    row.get::<_, i64>(5)? != 0,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, String>(7)?,
                ))
            })?;

            for row in obs_rows {
                let (
                    obs_id,
                    obs_class_id,
                    raw_text,
                    is_quote,
                    is_milestone,
                    starred,
                    context_text,
                    observed_at,
                ) = row?;
                let preview_text = truncate_single_line(&raw_text, 120);
                let student_names: Vec<String> = obs_student_ids
                    .get(&obs_id)
                    .map(|ids| {
                        ids.iter()
                            .filter_map(|sid| student_name_by_id.get(sid).cloned())
                            .collect()
                    })
                    .unwrap_or_default();
                let domain_names: Vec<String> = obs_domain_ids
                    .get(&obs_id)
                    .map(|ids| {
                        ids.iter()
                            .filter_map(|did| domain_name_by_id.get(did).cloned())
                            .collect()
                    })
                    .unwrap_or_default();

                let mut secondary: Vec<SecondaryField<'_>> = Vec::new();
                for name in &student_names {
                    secondary.push(SecondaryField {
                        text: name.as_str(),
                        hint: format!("Student: {name}"),
                        priority: 1,
                    });
                }
                for dname in &domain_names {
                    secondary.push(SecondaryField {
                        text: dname.as_str(),
                        hint: format!("Domain: {dname}"),
                        priority: 2,
                    });
                }
                if let Some(context) = context_text.as_deref().filter(|s| !s.trim().is_empty()) {
                    secondary.push(SecondaryField {
                        text: context,
                        hint: format!("Context: {}", truncate_single_line(context, 40)),
                        priority: 2,
                    });
                }
                if is_quote {
                    secondary.push(SecondaryField {
                        text: "quote",
                        hint: "Quote".to_string(),
                        priority: 3,
                    });
                }
                if is_milestone {
                    secondary.push(SecondaryField {
                        text: "milestone",
                        hint: "Milestone".to_string(),
                        priority: 3,
                    });
                }
                if raw_text.len() > preview_text.len() {
                    secondary.push(SecondaryField {
                        text: raw_text.as_str(),
                        hint: "Observation".to_string(),
                        priority: 4,
                    });
                }

                if let Some(eval) = evaluate_candidate(
                    &compiled,
                    &preview_text,
                    &secondary,
                    &mut matcher,
                    &mut utf32_buf,
                    &mut indices_scratch,
                ) {
                    scored_observations.push((
                        eval.tier,
                        eval.title_score,
                        eval.secondary_score,
                        observed_at.clone(),
                        CommandPaletteObservationHit {
                            id: obs_id,
                            class_id: obs_class_id,
                            preview_text,
                            observed_at,
                            is_quote,
                            is_milestone,
                            starred,
                            student_names,
                            domain_names,
                            title_match_indices: eval.title_match_indices,
                            match_hint: eval.match_hint,
                        },
                    ));
                }
            }
        }

        scored_students.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.3.short_name.to_lowercase().cmp(&b.3.short_name.to_lowercase()))
                .then_with(|| a.3.id.cmp(&b.3.id))
        });
        let student_hits: Vec<CommandPaletteStudentHit> = scored_students
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect();

        scored_observations.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.cmp(&a.3))
                .then_with(|| a.4.id.cmp(&b.4.id))
        });
        let observation_hits: Vec<CommandPaletteObservationHit> = scored_observations
            .into_iter()
            .take(limit)
            .map(|(_, _, _, _, hit)| hit)
            .collect();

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

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::vault::{
        AddToInboxInput, CreateAssetGroupInput, CreateCalendarEventInput, CreateCalendarTodoInput,
        CreateLessonInput, CreateTextAssetInput, CreateThemeInput, ImportFileAssetsInput,
        SetCalendarTodoCompletedInput, SetTimetableWeekNoteInput, UpdateAssetInput,
        UpdateAssetPrepConfigInput, UpdateLessonInput,
    };

    fn create_test_vault() -> (TempDir, Vault) {
        let dir = TempDir::new().expect("create temp dir");
        let vault = Vault::create(&dir.path().join("SearchVault")).expect("create vault");
        (dir, vault)
    }

    #[test]
    fn empty_query_returns_recently_updated_lessons_and_assets_only() {
        let (_dir, mut vault) = create_test_vault();
        for i in 1..=6 {
            vault
                .create_lesson(CreateLessonInput {
                    title: format!("Lesson {i}"),
                    ..Default::default()
                })
                .expect("create lesson");
            vault
                .create_text_asset(CreateTextAssetInput {
                    title: format!("Note Asset {i}"),
                    notes_markdown: "details".to_string(),
                    ..Default::default()
                })
                .expect("create asset");
        }
        vault
            .create_theme(CreateThemeInput {
                name: "Weather".to_string(),
                ..Default::default()
            })
            .expect("create theme");

        let res = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "   ".to_string(),
                limit_per_group: Some(4),
                today: Some("2026-12-12".to_string()),
            })
            .expect("empty search");

        assert!(res.is_empty_query);
        assert_eq!(res.lessons.len(), 4);
        assert_eq!(res.assets.len(), 4);
        assert!(res.lessons.iter().all(|l| l.title_match_indices.is_empty() && l.match_hint.is_none()));
        assert!(res.assets.iter().all(|a| a.title_match_indices.is_empty() && a.match_hint.is_none()));
        assert!(res.asset_groups.is_empty());
        assert!(res.themes.is_empty());
        assert!(res.tags.is_empty());
        assert!(res.calendar_events.is_empty());
        assert!(res.calendar_todos.is_empty());
        assert!(res.inbox_items.is_empty());
        assert!(res.timetable_weeks.is_empty());
    }

    #[test]
    fn fuzzy_subsequence_cjk_and_char_indices_are_accurate() {
        let (_dir, mut vault) = create_test_vault();
        vault
            .create_text_asset(CreateTextAssetInput {
                title: "Senses Flashcards".to_string(),
                ..Default::default()
            })
            .expect("create flashcards");
        vault
            .create_lesson(CreateLessonInput {
                title: "天气预报课堂活动".to_string(),
                ..Default::default()
            })
            .expect("create cjk lesson");

        // Fuzzy subsequence matching ("snfl" -> "Senses Flashcards")
        let fuzzy = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "snfl".to_string(),
                ..Default::default()
            })
            .expect("fuzzy search");
        assert_eq!(fuzzy.assets.len(), 1);
        assert_eq!(fuzzy.assets[0].title, "Senses Flashcards");
        let chars: Vec<char> = fuzzy.assets[0].title.chars().collect();
        let matched: String = fuzzy.assets[0]
            .title_match_indices
            .iter()
            .map(|&idx| chars[idx as usize].to_ascii_lowercase())
            .collect();
        assert_eq!(matched, "snfl");
        assert_eq!(fuzzy.assets[0].match_hint, None);

        // CJK matching returns exact Unicode scalar indices matching JS Array.from()
        let cjk = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "天气".to_string(),
                ..Default::default()
            })
            .expect("cjk search");
        assert_eq!(cjk.lessons.len(), 1);
        assert_eq!(cjk.lessons[0].title, "天气预报课堂活动");
        assert_eq!(cjk.lessons[0].title_match_indices, vec![0, 1]);
        assert_eq!(cjk.lessons[0].match_hint, None);
    }

    #[test]
    fn multi_token_and_matching_and_secondary_match_hints() {
        let (dir, mut vault) = create_test_vault();
        let theme = vault
            .create_theme(CreateThemeInput {
                name: "The Senses".to_string(),
                ..Default::default()
            })
            .expect("create theme");

        let lesson = vault
            .create_lesson(CreateLessonInput {
                title: "Listening Walk".to_string(),
                theme_ids: vec![theme.id.clone()],
                ..Default::default()
            })
            .expect("create lesson");
        vault
            .attach_tag_to_lesson(&lesson.summary.id, "Music")
            .expect("add tag");
        vault
            .add_prop(&lesson.summary.id, "tambourine")
            .expect("add prop");

        let pdf_src = dir.path().join("senses_chart.pdf");
        fs::write(&pdf_src, b"%PDF-1.4\n%%EOF").expect("write pdf");
        let imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![pdf_src.to_string_lossy().into_owned()],
                theme_ids: vec![theme.id.clone()],
                ..Default::default()
            })
            .expect("import pdf");
        let pdf_asset_id = imported.assets[0].id.clone();
        vault
            .update_asset(UpdateAssetInput {
                id: pdf_asset_id.clone(),
                title: Some("Senses Chart".to_string()),
                notes_markdown: None,
            })
            .expect("rename pdf asset");
        vault
            .update_asset_prep_config(UpdateAssetPrepConfigInput {
                asset_id: pdf_asset_id.clone(),
                prep_steps: None,
                reset_prep_steps_to_default: false,
                prep_no_prep_needed: None,
                already_made: Some(true),
            })
            .expect("mark already made");

        let hat_src = dir.path().join("mitten.pdf");
        fs::write(&hat_src, b"%PDF-1.4\n%%EOF").expect("write mitten pdf");
        let hat_imported = vault
            .import_file_assets(ImportFileAssetsInput {
                source_paths: vec![hat_src.to_string_lossy().into_owned()],
                ..Default::default()
            })
            .expect("import mitten");
        let hat_asset_id = hat_imported.assets[0].id.clone();
        vault
            .create_asset_group(CreateAssetGroupInput {
                title: Some("Snowman Craft".to_string()),
                asset_ids: vec![hat_asset_id.clone()],
                ..Default::default()
            })
            .expect("create group");

        // Multi-token AND across title + secondary filename/kind ("senses pdf")
        let multi = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "senses pdf".to_string(),
                ..Default::default()
            })
            .expect("multi search");
        assert_eq!(multi.assets.len(), 1);
        assert_eq!(multi.assets[0].id, pdf_asset_id);
        assert!(multi.assets[0].already_made);
        assert_eq!(
            multi.assets[0].match_hint.as_deref(),
            Some("File: senses_chart.pdf")
        );

        // Tag search returns matching Tag with highlight indices
        let tag_search = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "mus".to_string(),
                ..Default::default()
            })
            .expect("tag search");
        assert_eq!(tag_search.tags.len(), 1);
        assert_eq!(tag_search.tags[0].name, "Music");
        assert_eq!(tag_search.tags[0].title_match_indices, vec![0, 1, 2]);

        // Lesson matched via Prop produces "Prop: tambourine" hint
        let prop_search = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "tambourine".to_string(),
                ..Default::default()
            })
            .expect("prop search");
        assert_eq!(prop_search.lessons.len(), 1);
        assert_eq!(prop_search.lessons[0].title, "Listening Walk");
        assert_eq!(
            prop_search.lessons[0].match_hint.as_deref(),
            Some("Prop: tambourine")
        );
        assert!(prop_search.lessons[0].title_match_indices.is_empty());

        // Asset Group matched via member filename produces "Contains: mitten.pdf" hint
        let group_search = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "mitten.pdf".to_string(),
                ..Default::default()
            })
            .expect("group search");
        assert_eq!(group_search.asset_groups.len(), 1);
        assert_eq!(group_search.asset_groups[0].title, "Snowman Craft");
        assert_eq!(
            group_search.asset_groups[0].match_hint.as_deref(),
            Some("Contains: mitten.pdf")
        );
        // Grouped member asset is exclusive to its Asset Group (ADR-0006), not duplicated in standalone assets
        assert!(group_search.assets.is_empty());
        assert!(!group_search.assets.iter().any(|a| a.id == hat_asset_id));
    }

    #[test]
    fn ranking_prefers_exact_then_prefix_then_substring_then_secondary() {
        let (_dir, mut vault) = create_test_vault();
        let secondary = vault
            .create_lesson(CreateLessonInput {
                title: "Outdoor Walk".to_string(),
                ..Default::default()
            })
            .expect("create secondary");
        vault
            .update_lesson(UpdateLessonInput {
                id: secondary.summary.id,
                aims_markdown: Some("Explore weather patterns outside".to_string()),
                ..Default::default()
            })
            .expect("update aims");

        vault
            .create_lesson(CreateLessonInput {
                title: "Autumn Weather Songs".to_string(),
                ..Default::default()
            })
            .expect("create substring");
        vault
            .create_lesson(CreateLessonInput {
                title: "Weather Flashcards".to_string(),
                ..Default::default()
            })
            .expect("create prefix");
        vault
            .create_lesson(CreateLessonInput {
                title: "Weather".to_string(),
                ..Default::default()
            })
            .expect("create exact");

        let res = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "weather".to_string(),
                ..Default::default()
            })
            .expect("rank search");
        let titles: Vec<&str> = res.lessons.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Weather",
                "Weather Flashcards",
                "Autumn Weather Songs",
                "Outdoor Walk"
            ]
        );
        assert_eq!(res.lessons[3].match_hint.as_deref(), Some("Aims"));
    }

    #[test]
    fn todos_prioritize_open_ahead_of_completed_and_link_events() {
        let (_dir, vault) = create_test_vault();
        let event = vault
            .create_calendar_event(CreateCalendarEventInput {
                title: "Christmas Performance".to_string(),
                start_date: "2026-12-18".to_string(),
                end_date: Some("2026-12-18".to_string()),
                ..Default::default()
            })
            .expect("create event");

        let completed = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Costumes".to_string(),
                event_id: Some(event.id.clone()),
                ..Default::default()
            })
            .expect("create completed todo");
        vault
            .set_calendar_todo_completed(SetCalendarTodoCompletedInput {
                id: completed.id.clone(),
                completed: true,
            })
            .expect("complete todo");

        vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Order Costumes for Class".to_string(),
                due_date: Some("2026-12-14".to_string()),
                event_id: Some(event.id.clone()),
                ..Default::default()
            })
            .expect("create open todo");

        // Even though "Costumes" is an exact title match, it is completed so the open Todo ranks first!
        let res = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "Costumes".to_string(),
                ..Default::default()
            })
            .expect("search todos");
        assert_eq!(res.calendar_todos.len(), 2);
        assert_eq!(res.calendar_todos[0].title, "Order Costumes for Class");
        assert!(res.calendar_todos[0].completed_at.is_none());
        assert_eq!(
            res.calendar_todos[0].event_title.as_deref(),
            Some("Christmas Performance")
        );
        assert_eq!(res.calendar_todos[1].title, "Costumes");
        assert!(res.calendar_todos[1].completed_at.is_some());

        // Matching by linked Calendar Event title surfaces the Todo with Event hint
        let by_event = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "Christmas".to_string(),
                ..Default::default()
            })
            .expect("search event");
        assert_eq!(by_event.calendar_events.len(), 1);
        assert_eq!(by_event.calendar_todos.len(), 2);
        assert_eq!(
            by_event.calendar_todos[0].match_hint.as_deref(),
            Some("Event: Christmas Performance")
        );
    }

    #[test]
    fn inbox_timetable_weeks_themes_tags_and_limit_capping() {
        let (dir, mut vault) = create_test_vault();

        // Inbox file inside a subfolder
        let folder = dir.path().join("SpringWeek");
        fs::create_dir_all(&folder).expect("create subfolder");
        let inbox_file = folder.join("butterfly_craft.pdf");
        fs::write(&inbox_file, b"%PDF-1.4\n%%EOF").expect("write inbox pdf");
        vault
            .add_to_inbox(AddToInboxInput {
                source_paths: vec![folder.to_string_lossy().into_owned()],
            })
            .expect("add to inbox");

        let inbox_res = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "SpringWeek".to_string(),
                today: Some("2026-12-12".to_string()),
                ..Default::default()
            })
            .expect("search inbox");
        assert_eq!(inbox_res.inbox_items.len(), 1);
        assert_eq!(inbox_res.inbox_items[0].filename, "butterfly_craft.pdf");
        assert_eq!(
            inbox_res.inbox_items[0].match_hint.as_deref(),
            Some("Folder: SpringWeek")
        );

        // Timetable Week: materialized week note + relative "next week" + direct ISO date
        vault
            .set_timetable_week_note(SetTimetableWeekNoteInput {
                week_start_date: "2025-10-13".to_string(),
                note: Some("Spirit Week costumes and parade".to_string()),
            })
            .expect("set week note");

        let next_week = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "next week".to_string(),
                today: Some("2026-12-12".to_string()),
                ..Default::default()
            })
            .expect("search next week");
        assert!(!next_week.timetable_weeks.is_empty());
        assert_eq!(next_week.timetable_weeks[0].week_start_date, "2026-12-14");
        assert!(next_week.timetable_weeks[0].is_relative_jump);

        let by_note = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "Spirit Week".to_string(),
                today: Some("2026-12-12".to_string()),
                ..Default::default()
            })
            .expect("search week note");
        assert_eq!(by_note.timetable_weeks.len(), 1);
        assert_eq!(by_note.timetable_weeks[0].week_start_date, "2025-10-13");
        assert!(by_note.timetable_weeks[0].is_materialized);
        assert_eq!(
            by_note.timetable_weeks[0].match_hint.as_deref(),
            Some("Note: Spirit Week costumes and parade")
        );

        let by_month = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "Oct 2025".to_string(),
                today: Some("2026-12-12".to_string()),
                ..Default::default()
            })
            .expect("search week month");
        assert_eq!(by_month.timetable_weeks.len(), 1);
        assert_eq!(by_month.timetable_weeks[0].week_start_date, "2025-10-13");

        let by_iso = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "2026-03-18".to_string(),
                today: Some("2026-12-12".to_string()),
                ..Default::default()
            })
            .expect("search exact iso date");
        assert_eq!(by_iso.timetable_weeks.len(), 1);
        assert_eq!(by_iso.timetable_weeks[0].week_start_date, "2026-03-16");
        assert!(!by_iso.timetable_weeks[0].is_materialized);

        // Limit capping + Themes & Tags
        for i in 1..=8 {
            vault
                .create_theme(CreateThemeInput {
                    name: format!("Art Unit {i}"),
                    ..Default::default()
                })
                .expect("create theme");
        }
        let capped = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "Art".to_string(),
                limit_per_group: Some(3),
                today: Some("2026-12-12".to_string()),
            })
            .expect("capped search");
        assert_eq!(capped.themes.len(), 3);

        // Invalid limit returns validation error
        assert!(vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "Art".to_string(),
                limit_per_group: Some(0),
                today: None,
            })
            .is_err());
    }

    #[test]
    fn internal_whitespace_preserves_exact_prefix_and_substring_tiers() {
        let (_dir, mut vault) = create_test_vault();
        vault
            .create_lesson(CreateLessonInput {
                title: "Song of Weather".to_string(),
                ..Default::default()
            })
            .expect("create reordered");
        vault
            .create_lesson(CreateLessonInput {
                title: "Autumn Weather Song".to_string(),
                ..Default::default()
            })
            .expect("create substring");
        vault
            .create_lesson(CreateLessonInput {
                title: "Weather Songbook".to_string(),
                ..Default::default()
            })
            .expect("create prefix");
        vault
            .create_lesson(CreateLessonInput {
                title: "Weather Song".to_string(),
                ..Default::default()
            })
            .expect("create exact");

        let res = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "  weather   song  ".to_string(),
                ..Default::default()
            })
            .expect("search with extra internal spaces");

        let titles: Vec<&str> = res.lessons.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Weather Song",
                "Weather Songbook",
                "Autumn Weather Song",
                "Song of Weather",
            ]
        );
    }

    #[test]
    fn todos_tie_break_by_earliest_due_date_before_undated() {
        let (_dir, vault) = create_test_vault();
        let later = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Permission Slips".to_string(),
                due_date: Some("2026-12-20".to_string()),
                ..Default::default()
            })
            .expect("create later due todo");
        let earliest = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Permission Slips".to_string(),
                due_date: Some("2026-12-10".to_string()),
                ..Default::default()
            })
            .expect("create earliest due todo");
        let undated = vault
            .create_calendar_todo(CreateCalendarTodoInput {
                title: "Permission Slips".to_string(),
                due_date: None,
                ..Default::default()
            })
            .expect("create undated todo");

        let res = vault
            .search_command_palette(CommandPaletteSearchInput {
                query: "Permission Slips".to_string(),
                ..Default::default()
            })
            .expect("search tied todos");

        let ordered_ids: Vec<&str> = res.calendar_todos.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ordered_ids,
            vec![earliest.id.as_str(), later.id.as_str(), undated.id.as_str()]
        );
    }
}
