use std::collections::{HashMap, HashSet};

use chrono::{Duration, NaiveDate};
use nucleo_matcher::Matcher;

use super::super::{
    format_iso_date, normalize_week_start_date, ListAssetsInput, ListLessonsInput, Theme,
    Vault, VaultError,
};
use super::matching::{
    asset_kind_keyword, build_week_date_aliases, compare_due_dates, evaluate_candidate,
    format_week_of_label, format_week_range, resolve_theme_names, truncate_single_line,
    CompiledQuery, SecondaryField,
};
use super::{
    CommandPaletteAssetGroupHit, CommandPaletteAssetHit, CommandPaletteCalendarEventHit,
    CommandPaletteInboxHit, CommandPaletteLessonHit, CommandPaletteObservationHit,
    CommandPaletteStudentHit, CommandPaletteTagHit, CommandPaletteThemeHit,
    CommandPaletteTimetableWeekHit, CommandPaletteTodoHit,
};

impl Vault {
    pub(super) fn load_all_props_by_lesson(
        &self,
    ) -> Result<HashMap<String, Vec<String>>, VaultError> {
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

    pub(super) fn load_materialized_timetable_weeks(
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

    pub(super) fn search_lessons(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        theme_map: &HashMap<String, String>,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<Vec<CommandPaletteLessonHit>, VaultError> {
        let lessons = self.list_lessons(ListLessonsInput::default())?;
        let props_by_lesson = self.load_all_props_by_lesson()?;
        let mut scored_lessons: Vec<(u8, u32, u32, CommandPaletteLessonHit)> = Vec::new();
        for lesson in lessons {
            let theme_names = resolve_theme_names(&lesson.theme_ids, theme_map);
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
                compiled,
                &lesson.title,
                &secondary,
                matcher,
                utf32_buf,
                indices_scratch,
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
        Ok(scored_lessons
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect())
    }

    pub(super) fn search_assets(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        theme_map: &HashMap<String, String>,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<Vec<CommandPaletteAssetHit>, VaultError> {
        let assets = self.list_assets(ListAssetsInput::default())?;
        let mut scored_assets: Vec<(u8, u32, u32, CommandPaletteAssetHit)> = Vec::new();
        for asset in assets {
            let theme_names = resolve_theme_names(&asset.theme_ids, theme_map);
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
                compiled,
                &asset.title,
                &secondary,
                matcher,
                utf32_buf,
                indices_scratch,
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
        Ok(scored_assets
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect())
    }

    pub(super) fn search_asset_groups(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        theme_map: &HashMap<String, String>,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<Vec<CommandPaletteAssetGroupHit>, VaultError> {
        let groups = self.list_asset_groups(ListAssetsInput::default())?;
        let mut scored_groups: Vec<(u8, u32, u32, CommandPaletteAssetGroupHit)> = Vec::new();
        for group in groups {
            let theme_names = resolve_theme_names(&group.theme_ids, theme_map);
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
                compiled,
                &group.title,
                &secondary,
                matcher,
                utf32_buf,
                indices_scratch,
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
        Ok(scored_groups
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect())
    }

    pub(super) fn search_themes(
        themes: Vec<Theme>,
        compiled: &CompiledQuery,
        limit: usize,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Vec<CommandPaletteThemeHit> {
        let mut scored_themes: Vec<(u8, u32, i64, CommandPaletteThemeHit)> = Vec::new();
        for theme in themes {
            if let Some(eval) = evaluate_candidate(
                compiled,
                &theme.name,
                &[],
                matcher,
                utf32_buf,
                indices_scratch,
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
        scored_themes
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect()
    }

    pub(super) fn search_tags(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<Vec<CommandPaletteTagHit>, VaultError> {
        let tags = self.list_tags()?;
        let mut scored_tags: Vec<(u8, u32, CommandPaletteTagHit)> = Vec::new();
        for tag in tags {
            if let Some(eval) = evaluate_candidate(
                compiled,
                &tag.name,
                &[],
                matcher,
                utf32_buf,
                indices_scratch,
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
        Ok(scored_tags
            .into_iter()
            .take(limit)
            .map(|(_, _, hit)| hit)
            .collect())
    }

    pub(super) fn search_calendar_events(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<(Vec<CommandPaletteCalendarEventHit>, HashMap<String, String>), VaultError> {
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
                compiled,
                &event.title,
                &secondary,
                matcher,
                utf32_buf,
                indices_scratch,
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
        let hits = scored_events
            .into_iter()
            .take(limit)
            .map(|(_, _, _, _, hit)| hit)
            .collect();
        Ok((hits, event_title_by_id))
    }

    pub(super) fn search_calendar_todos(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        event_title_by_id: &HashMap<String, String>,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<Vec<CommandPaletteTodoHit>, VaultError> {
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
                compiled,
                &todo.title,
                &secondary,
                matcher,
                utf32_buf,
                indices_scratch,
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
        Ok(scored_todos
            .into_iter()
            .take(limit)
            .map(|(_, _, _, _, _, hit)| hit)
            .collect())
    }

    pub(super) fn search_inbox_items(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<Vec<CommandPaletteInboxHit>, VaultError> {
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
                compiled,
                &item.filename,
                &secondary,
                matcher,
                utf32_buf,
                indices_scratch,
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
        Ok(scored_inbox
            .into_iter()
            .take(limit)
            .map(|(_, _, _, hit)| hit)
            .collect())
    }

    pub(super) fn search_timetable_weeks(
        &self,
        compiled: &CompiledQuery,
        today: NaiveDate,
        limit: usize,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<Vec<CommandPaletteTimetableWeekHit>, VaultError> {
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
                compiled,
                &cand.label,
                &secondary,
                matcher,
                utf32_buf,
                indices_scratch,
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
        Ok(scored_weeks
            .into_iter()
            .take(limit)
            .map(|(_, _, _, _, hit)| hit)
            .collect())
    }

    pub(super) fn search_students_and_observations(
        &self,
        compiled: &CompiledQuery,
        limit: usize,
        matcher: &mut Matcher,
        utf32_buf: &mut Vec<char>,
        indices_scratch: &mut Vec<u32>,
    ) -> Result<(Vec<CommandPaletteStudentHit>, Vec<CommandPaletteObservationHit>), VaultError> {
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
                    compiled,
                    &student.full_name,
                    &secondary,
                    matcher,
                    utf32_buf,
                    indices_scratch,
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
                    compiled,
                    &preview_text,
                    &secondary,
                    matcher,
                    utf32_buf,
                    indices_scratch,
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

        Ok((student_hits, observation_hits))
    }
}
