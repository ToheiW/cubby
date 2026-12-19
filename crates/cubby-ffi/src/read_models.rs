//! Coarse read-model builders mapping `cubby-core` Vault queries to UniFFI DTOs (`ADR-0005`).

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, Local, NaiveDate};
use cubby_core::vault::{
    resolve_week_start_iso, Asset, AssetGroup, AssetKind, CalendarEvent, CalendarTodo,
    CommandPaletteSearchInput, InboxItem, LessonSummary, ListAssetsInput, ListLessonsInput,
    PrepChecklistPlacedItemSummary, PropItem, Tag, Theme, TimetableItemTarget,
    TimetablePlacedItem, TimetableWeek, TimetableWeekPrepChecklist, Vault,
    OVERSIZED_INBOX_WARNING_BYTES,
};

use crate::error::CubbyFfiError;
use crate::models::{
    AssetDetailView, CalendarMonthView, InboxView, LessonDetailView, LibraryView,
    MobileAssetGroupSummary, MobileAssetSummary, MobileCalendarDayMarker,
    MobileCalendarEvent, MobileCalendarTodo, MobileDayReadiness, MobileInboxItem,
    MobileLessonSummary, MobileMorningProp, MobileOversizedInboxWarning, MobilePrepChecklistItem,
    MobilePrepChecklistPlacement, MobilePrepStepState, MobilePropItem, MobileSearchAssetGroupHit,
    MobileSearchAssetHit,
    MobileSearchCalendarEventHit, MobileSearchInboxHit, MobileSearchLessonHit, MobileSearchTagHit,
    MobileSearchThemeHit, MobileSearchTimetableWeekHit, MobileSearchTodoHit, MobileSyncPeerInfo,
    MobileTag, MobileTheme, MobileTimetableDay, MobileTimetableItemKind,
    MobileTimetablePlacedItem, MobileTimetableRow, MobileTimetableSlot, MobileTodaySlot,
    PrepChecklistView, SearchView, SyncStatusView, TimetableWeekView, TodayView,
};

fn u32_saturating(val: usize) -> u32 {
    u32::try_from(val).unwrap_or(u32::MAX)
}

fn weekday_name(weekday: u8) -> &'static str {
    match weekday {
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        7 => "Sunday",
        _ => "Unknown",
    }
}

fn parse_or_today_date(date_override: Option<&str>) -> Result<NaiveDate, CubbyFfiError> {
    match date_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
            CubbyFfiError::Validation {
                message: format!("Invalid ISO date (expected YYYY-MM-DD): '{raw}'"),
            }
        }),
        None => Ok(Local::now().date_naive()),
    }
}

fn resolve_local_file_path(
    vault: &Vault,
    relative_path: Option<&str>,
    is_missing: bool,
) -> Option<String> {
    if is_missing {
        return None;
    }
    relative_path.map(|rel| vault.root().join(rel).to_string_lossy().into_owned())
}

pub(crate) fn map_tag(tag: Tag) -> MobileTag {
    MobileTag {
        id: tag.id,
        name: tag.name,
    }
}

pub(crate) fn map_theme(theme: Theme) -> MobileTheme {
    MobileTheme {
        id: theme.id,
        name: theme.name,
        icon: theme.icon,
        color: theme.color,
        sort_order: theme.sort_order,
        lesson_count: u32_saturating(theme.lesson_count),
        asset_count: u32_saturating(theme.asset_count),
    }
}

pub(crate) fn map_prop(prop: PropItem) -> MobilePropItem {
    MobilePropItem {
        id: prop.id,
        lesson_id: prop.lesson_id,
        label: prop.label,
        sort_order: prop.sort_order,
    }
}

pub(crate) fn map_asset(vault: &Vault, asset: Asset) -> MobileAssetSummary {
    let local_file_path =
        resolve_local_file_path(vault, asset.relative_path.as_deref(), asset.is_missing);
    MobileAssetSummary {
        id: asset.id,
        group_id: asset.group_id,
        title: asset.title,
        notes_markdown: asset.notes_markdown,
        filename: asset.filename,
        relative_path: asset.relative_path,
        local_file_path,
        mime_type: asset.mime_type,
        kind: asset.kind.into(),
        size_bytes: asset.size_bytes,
        is_missing: asset.is_missing,
        theme_ids: asset.theme_ids,
        tags: asset.tags.into_iter().map(map_tag).collect(),
        lesson_ids: asset.lesson_ids,
        prep_steps: asset.prep_steps,
        prep_no_prep_needed: asset.prep_no_prep_needed,
        already_made: asset.already_made,
        created_at: asset.created_at,
        updated_at: asset.updated_at,
    }
}

pub(crate) fn map_asset_group(vault: &Vault, group: AssetGroup) -> MobileAssetGroupSummary {
    let cover_local_file_path = group.cover_asset.as_ref().and_then(|cover| {
        resolve_local_file_path(vault, cover.relative_path.as_deref(), cover.is_missing)
    });
    MobileAssetGroupSummary {
        id: group.id,
        title: group.title,
        notes_markdown: group.notes_markdown,
        cover_asset_id: group.cover_asset_id,
        cover_local_file_path,
        assets: group
            .assets
            .into_iter()
            .map(|a| map_asset(vault, a))
            .collect(),
        theme_ids: group.theme_ids,
        tags: group.tags.into_iter().map(map_tag).collect(),
        lesson_ids: group.lesson_ids,
        has_missing_files: group.has_missing_files,
        created_at: group.created_at,
        updated_at: group.updated_at,
    }
}

pub(crate) fn map_lesson_summary(vault: &Vault, lesson: LessonSummary) -> MobileLessonSummary {
    let cover_local_file_path = lesson.cover_asset.as_ref().and_then(|cover| {
        resolve_local_file_path(vault, cover.relative_path.as_deref(), cover.is_missing)
    });
    MobileLessonSummary {
        id: lesson.id,
        title: lesson.title,
        aims_markdown: lesson.aims_markdown,
        cover_asset_id: lesson.cover_asset_id,
        cover_local_file_path,
        theme_ids: lesson.theme_ids,
        tags: lesson.tags.into_iter().map(map_tag).collect(),
        reflection_count: u32::try_from(lesson.reflection_count.max(0)).unwrap_or(u32::MAX),
        created_at: lesson.created_at,
        updated_at: lesson.updated_at,
    }
}

pub(crate) fn map_calendar_event(event: CalendarEvent) -> MobileCalendarEvent {
    MobileCalendarEvent {
        id: event.id,
        title: event.title,
        start_date: event.start_date,
        end_date: event.end_date,
        start_time: event.start_time,
        end_time: event.end_time,
        color: event.color,
        notes: event.notes,
        created_at: event.created_at,
        updated_at: event.updated_at,
    }
}

pub(crate) fn map_calendar_todo(
    todo: CalendarTodo,
    event_titles: &HashMap<String, String>,
    today_iso: &str,
) -> MobileCalendarTodo {
    let is_completed = todo.completed_at.is_some();
    let is_overdue = !is_completed
        && todo
            .due_date
            .as_deref()
            .is_some_and(|due| due < today_iso);
    let event_title = todo
        .event_id
        .as_ref()
        .and_then(|id| event_titles.get(id).cloned());
    MobileCalendarTodo {
        id: todo.id,
        title: todo.title,
        notes: todo.notes,
        due_date: todo.due_date,
        event_id: todo.event_id,
        event_title,
        completed_at: todo.completed_at,
        is_completed,
        is_overdue,
        sort_order: todo.sort_order,
        created_at: todo.created_at,
        updated_at: todo.updated_at,
    }
}

pub(crate) fn map_inbox_item(vault: &Vault, item: InboxItem) -> MobileInboxItem {
    let local_file_path = vault
        .inbox_dir()
        .join(&item.relative_path)
        .to_string_lossy()
        .into_owned();
    MobileInboxItem {
        relative_path: item.relative_path,
        local_file_path,
        filename: item.filename,
        subfolder: item.subfolder,
        title_suggestion: item.title_suggestion,
        mime_type: item.mime_type,
        kind: item.kind.into(),
        size_bytes: item.size_bytes,
        modified_at: item.modified_at,
    }
}

fn map_placed_item(
    vault: &Vault,
    item: TimetablePlacedItem,
    placed_prep: &HashMap<String, &PrepChecklistPlacedItemSummary>,
    enrich_lesson_assets: bool,
) -> MobileTimetablePlacedItem {
    let (is_ready, remaining_prep_count) = placed_prep
        .get(&item.id)
        .map(|summary| (summary.is_ready, u32_saturating(summary.remaining_total_count)))
        .unwrap_or((true, 0));

    match item.target {
        TimetableItemTarget::Lesson {
            lesson,
            prop_labels,
            ..
        } => {
            let mut lesson_audio_assets = Vec::new();
            let mut lesson_preview_assets = Vec::new();
            if enrich_lesson_assets {
                if let Ok(detail) = vault.get_lesson(&lesson.id) {
                    let mut seen_ids = HashSet::new();
                    let all_assets = detail
                        .assets
                        .into_iter()
                        .chain(detail.asset_groups.into_iter().flat_map(|g| g.assets));
                    for asset in all_assets {
                        if !seen_ids.insert(asset.id.clone()) || asset.is_missing {
                            continue;
                        }
                        if asset.kind == AssetKind::Audio {
                            lesson_audio_assets.push(map_asset(vault, asset));
                        } else if asset.kind != AssetKind::Text {
                            lesson_preview_assets.push(map_asset(vault, asset));
                        }
                    }
                }
            }
            let summary = map_lesson_summary(vault, lesson);
            MobileTimetablePlacedItem {
                id: item.id,
                sort_order: item.sort_order,
                item_kind: MobileTimetableItemKind::Lesson,
                target_id: summary.id.clone(),
                title: summary.title.clone(),
                prop_labels,
                asset_kind: None,
                local_file_path: summary.cover_local_file_path.clone(),
                is_missing: false,
                is_ready,
                remaining_prep_count,
                lesson: Some(summary),
                asset: None,
                asset_group: None,
                lesson_audio_assets,
                lesson_preview_assets,
            }
        }
        TimetableItemTarget::Asset { asset } => {
            let mapped = map_asset(vault, asset);
            MobileTimetablePlacedItem {
                id: item.id,
                sort_order: item.sort_order,
                item_kind: MobileTimetableItemKind::Asset,
                target_id: mapped.id.clone(),
                title: mapped.title.clone(),
                prop_labels: Vec::new(),
                asset_kind: Some(mapped.kind),
                local_file_path: mapped.local_file_path.clone(),
                is_missing: mapped.is_missing,
                is_ready,
                remaining_prep_count,
                lesson: None,
                asset: Some(mapped),
                asset_group: None,
                lesson_audio_assets: Vec::new(),
                lesson_preview_assets: Vec::new(),
            }
        }
        TimetableItemTarget::AssetGroup { group } => {
            let mapped = map_asset_group(vault, group);
            MobileTimetablePlacedItem {
                id: item.id,
                sort_order: item.sort_order,
                item_kind: MobileTimetableItemKind::AssetGroup,
                target_id: mapped.id.clone(),
                title: mapped.title.clone(),
                prop_labels: Vec::new(),
                asset_kind: None,
                local_file_path: mapped.cover_local_file_path.clone(),
                is_missing: mapped.has_missing_files,
                is_ready,
                remaining_prep_count,
                lesson: None,
                asset: None,
                asset_group: Some(mapped),
                lesson_audio_assets: Vec::new(),
                lesson_preview_assets: Vec::new(),
            }
        }
    }
}

fn build_day_readiness_list(
    week: &TimetableWeek,
    checklist: &TimetableWeekPrepChecklist,
    today_iso: &str,
) -> Vec<MobileDayReadiness> {
    let day_off_reasons: HashMap<u8, Option<String>> = week
        .days
        .iter()
        .map(|d| (d.weekday, d.day_off_reason.clone()))
        .collect();

    let mut slot_item_counts: HashMap<u8, u32> = HashMap::new();
    for row in &week.rows {
        if row.is_hidden {
            continue;
        }
        for slot in &row.slots {
            *slot_item_counts.entry(slot.weekday).or_insert(0) += u32_saturating(slot.items.len());
        }
    }

    checklist
        .days
        .iter()
        .map(|day| MobileDayReadiness {
            weekday: day.weekday,
            day_name: day.day_name.clone(),
            date: day.date.clone(),
            is_today: day.date == today_iso,
            is_day_off: day.is_day_off,
            day_off_reason: day_off_reasons.get(&day.weekday).cloned().flatten(),
            total_assets: u32_saturating(day.total_assets),
            ready_assets: u32_saturating(day.ready_assets),
            remaining_print_count: u32_saturating(day.remaining_print_count),
            remaining_other_prep_count: u32_saturating(day.remaining_other_prep_count),
            remaining_total_count: u32_saturating(day.remaining_total_count),
            is_ready: day.is_ready,
            slot_item_count: *slot_item_counts.get(&day.weekday).unwrap_or(&0),
        })
        .collect()
}

pub fn build_today_view(
    vault: &Vault,
    date_override: Option<&str>,
) -> Result<TodayView, CubbyFfiError> {
    let target_date = parse_or_today_date(date_override)?;
    let target_iso = target_date.format("%Y-%m-%d").to_string();
    let weekday = target_date.weekday().number_from_monday() as u8;
    let is_weekend = weekday >= 6;
    let week_monday = target_date - Duration::days((weekday - 1) as i64);
    let week_start_date = week_monday.format("%Y-%m-%d").to_string();
    let next_monday_date = (week_monday + Duration::days(7))
        .format("%Y-%m-%d")
        .to_string();

    let week = vault.get_timetable_week(&week_start_date)?;
    let checklist = vault.build_timetable_week_prep_checklist(&week)?;

    let day_info = week.days.iter().find(|d| d.weekday == weekday);
    let is_day_off = day_info.map(|d| d.is_day_off).unwrap_or(false);
    let day_off_reason = day_info.and_then(|d| d.day_off_reason.clone());

    let week_readiness_strip = build_day_readiness_list(&week, &checklist, &target_iso);
    let placed_prep: HashMap<String, &PrepChecklistPlacedItemSummary> = checklist
        .placed_items
        .iter()
        .map(|p| (p.placement_id.clone(), p))
        .collect();

    let calendar_events: Vec<MobileCalendarEvent> = vault
        .list_calendar_events_overlapping(&target_iso, &target_iso)?
        .into_iter()
        .map(map_calendar_event)
        .collect();

    let mut slots = Vec::new();
    let mut props_order: Vec<String> = Vec::new();
    let mut props_map: HashMap<String, (String, Vec<String>, Vec<String>)> = HashMap::new();

    for row in &week.rows {
        if row.is_hidden {
            continue;
        }
        let Some(slot) = row.slots.iter().find(|s| s.weekday == weekday) else {
            continue;
        };

        let mut mapped_items = Vec::with_capacity(slot.items.len());
        for placed in &slot.items {
            if let TimetableItemTarget::Lesson {
                ref lesson,
                ref prop_labels,
                ..
            } = placed.target
            {
                for label in prop_labels {
                    let trimmed = label.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let key = trimmed.to_lowercase();
                    let entry = props_map.entry(key.clone()).or_insert_with(|| {
                        props_order.push(key);
                        (trimmed.to_string(), Vec::new(), Vec::new())
                    });
                    if !entry.1.contains(&lesson.id) {
                        entry.1.push(lesson.id.clone());
                        entry.2.push(lesson.title.clone());
                    }
                }
            }
            mapped_items.push(map_placed_item(vault, placed.clone(), &placed_prep, true));
        }

        slots.push(MobileTodaySlot {
            week_row_id: row.id.clone(),
            start_time: row.start_time.clone(),
            end_time: row.end_time.clone(),
            time_override: slot.time_override.clone(),
            effective_label: slot.effective_label.clone(),
            effective_no_plan_needed: slot.effective_no_plan_needed,
            freeform_note: slot.freeform_note.clone(),
            items: mapped_items,
        });
    }

    let morning_props = props_order
        .into_iter()
        .filter_map(|key| props_map.remove(&key))
        .map(|(label, lesson_ids, lesson_titles)| MobileMorningProp {
            label,
            lesson_ids,
            lesson_titles,
        })
        .collect();

    Ok(TodayView {
        date: target_iso,
        weekday,
        day_name: weekday_name(weekday).to_string(),
        week_start_date,
        is_weekend,
        is_day_off,
        day_off_reason,
        next_monday_date,
        week_readiness_strip,
        prep_remaining_count: u32_saturating(checklist.remaining_total_count),
        prep_total_assets: u32_saturating(checklist.total_assets),
        prep_ready_assets: u32_saturating(checklist.ready_assets),
        calendar_events,
        morning_props,
        slots,
    })
}

pub fn build_timetable_week_view(
    vault: &Vault,
    week_date: Option<&str>,
) -> Result<TimetableWeekView, CubbyFfiError> {
    let week_start_date = resolve_week_start_iso(week_date)?;
    let template = vault.get_schedule_template()?;
    let week = vault.get_timetable_week(&week_start_date)?;
    let checklist = vault.build_timetable_week_prep_checklist(&week)?;

    let placed_prep: HashMap<String, &PrepChecklistPlacedItemSummary> = checklist
        .placed_items
        .iter()
        .map(|p| (p.placement_id.clone(), p))
        .collect();
    let day_readiness: HashMap<u8, (u32, u32, u32, bool)> = checklist
        .days
        .iter()
        .map(|d| {
            (
                d.weekday,
                (
                    u32_saturating(d.total_assets),
                    u32_saturating(d.ready_assets),
                    u32_saturating(d.remaining_total_count),
                    d.is_ready,
                ),
            )
        })
        .collect();

    let days = week
        .days
        .into_iter()
        .map(|day| {
            let (total_assets, ready_assets, remaining_total_count, is_ready) = day_readiness
                .get(&day.weekday)
                .copied()
                .unwrap_or((0, 0, 0, true));
            MobileTimetableDay {
                weekday: day.weekday,
                day_name: weekday_name(day.weekday).to_string(),
                date: day.date,
                is_extra_day: day.is_extra_day,
                is_day_off: day.is_day_off,
                day_off_reason: day.day_off_reason,
                total_assets,
                ready_assets,
                remaining_total_count,
                is_ready,
            }
        })
        .collect();

    let rows = week
        .rows
        .into_iter()
        .map(|row| MobileTimetableRow {
            id: row.id,
            source_template_row_id: row.source_template_row_id,
            start_time: row.start_time,
            end_time: row.end_time,
            default_label: row.default_label,
            sort_order: row.sort_order,
            is_hidden: row.is_hidden,
            slots: row
                .slots
                .into_iter()
                .map(|slot| MobileTimetableSlot {
                    week_row_id: slot.week_row_id,
                    weekday: slot.weekday,
                    effective_label: slot.effective_label,
                    time_override: slot.time_override,
                    effective_no_plan_needed: slot.effective_no_plan_needed,
                    freeform_note: slot.freeform_note,
                    items: slot
                        .items
                        .into_iter()
                        .map(|it| map_placed_item(vault, it, &placed_prep, false))
                        .collect(),
                })
                .collect(),
        })
        .collect();

    let unscheduled_items = week
        .unscheduled_items
        .into_iter()
        .map(|it| map_placed_item(vault, it, &placed_prep, false))
        .collect();

    Ok(TimetableWeekView {
        week_start_date: week.week_start_date,
        note: week.note,
        is_materialized: week.is_materialized,
        has_schedule_template: !template.rows.is_empty(),
        days,
        rows,
        unscheduled_items,
        total_assets: u32_saturating(checklist.total_assets),
        ready_assets: u32_saturating(checklist.ready_assets),
        remaining_total_count: u32_saturating(checklist.remaining_total_count),
        is_week_ready: checklist.is_week_ready,
    })
}

pub fn build_prep_checklist_view(
    vault: &Vault,
    week_date: Option<&str>,
    today_override: Option<&str>,
) -> Result<PrepChecklistView, CubbyFfiError> {
    let week_start_date = resolve_week_start_iso(week_date)?;
    let today_iso = parse_or_today_date(today_override)?
        .format("%Y-%m-%d")
        .to_string();
    let week = vault.get_timetable_week(&week_start_date)?;
    let checklist = vault.build_timetable_week_prep_checklist(&week)?;
    let days = build_day_readiness_list(&week, &checklist, &today_iso);

    let items = checklist
        .items
        .into_iter()
        .map(|item| {
            let local_file_path = vault.get_asset(&item.asset_id).ok().and_then(|asset| {
                resolve_local_file_path(vault, asset.relative_path.as_deref(), asset.is_missing)
            });
            let mut source_titles = Vec::new();
            for p in &item.placements {
                if !source_titles.contains(&p.source_title) {
                    source_titles.push(p.source_title.clone());
                }
            }
            let placements = item
                .placements
                .into_iter()
                .map(|p| MobilePrepChecklistPlacement {
                    placement_id: p.placement_id,
                    weekday: p.weekday,
                    day_name: p.day_name,
                    time_label: p.time_label,
                    slot_label: p.slot_label,
                    source_kind: p.source_kind.into(),
                    source_id: p.source_id,
                    source_title: p.source_title,
                })
                .collect();
            MobilePrepChecklistItem {
                asset_id: item.asset_id,
                title: item.title,
                filename: item.filename,
                local_file_path,
                kind: item.kind.into(),
                is_missing: item.is_missing,
                already_made: item.already_made,
                prep_no_prep_needed: item.prep_no_prep_needed,
                steps: item
                    .steps
                    .into_iter()
                    .map(|s| MobilePrepStepState {
                        step: s.step,
                        label: s.label,
                        is_built_in: s.is_built_in,
                        is_week_only: s.is_week_only,
                        is_completed: s.is_completed,
                        satisfied_by_already_made: s.satisfied_by_already_made,
                    })
                    .collect(),
                is_ready: item.is_ready,
                needs_print: item.needs_print,
                remaining_step_count: u32_saturating(item.remaining_step_count),
                completed_step_count: u32_saturating(item.completed_step_count),
                total_step_count: u32_saturating(item.total_step_count),
                scheduled_weekdays: item.scheduled_weekdays,
                in_unscheduled_tray: item.in_unscheduled_tray,
                source_titles,
                placements,
            }
        })
        .collect();

    Ok(PrepChecklistView {
        week_start_date: checklist.week_start_date,
        items,
        days,
        total_assets: u32_saturating(checklist.total_assets),
        ready_assets: u32_saturating(checklist.ready_assets),
        remaining_print_count: u32_saturating(checklist.remaining_print_count),
        remaining_other_prep_count: u32_saturating(checklist.remaining_other_prep_count),
        remaining_total_count: u32_saturating(checklist.remaining_total_count),
        is_week_ready: checklist.is_week_ready,
    })
}

pub fn build_calendar_month_view(
    vault: &Vault,
    year: i32,
    month: u32,
    today_override: Option<&str>,
) -> Result<CalendarMonthView, CubbyFfiError> {
    if !(1..=12).contains(&month) {
        return Err(CubbyFfiError::Validation {
            message: format!("Month must be between 1 and 12, got {month}"),
        });
    }
    let month_start = NaiveDate::from_ymd_opt(year, month, 1).ok_or_else(|| {
        CubbyFfiError::Validation {
            message: format!("Invalid year/month: {year}-{month:02}"),
        }
    })?;
    let next_month_start = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
    .ok_or_else(|| CubbyFfiError::Validation {
        message: format!("Invalid calendar range for {year}-{month:02}"),
    })?;
    let month_end = next_month_start - Duration::days(1);

    let month_start_iso = month_start.format("%Y-%m-%d").to_string();
    let month_end_iso = month_end.format("%Y-%m-%d").to_string();
    let today_iso = parse_or_today_date(today_override)?
        .format("%Y-%m-%d")
        .to_string();

    let events = vault.list_calendar_events_overlapping(&month_start_iso, &month_end_iso)?;
    let all_events = vault.list_calendar_events()?;
    let event_titles: HashMap<String, String> = all_events
        .into_iter()
        .map(|ev| (ev.id, ev.title))
        .collect();
    let raw_todos = vault.list_calendar_todos()?;

    let mapped_events: Vec<MobileCalendarEvent> =
        events.into_iter().map(map_calendar_event).collect();
    let mapped_todos: Vec<MobileCalendarTodo> = raw_todos
        .into_iter()
        .map(|todo| map_calendar_todo(todo, &event_titles, &today_iso))
        .collect();

    let mut day_markers = Vec::new();
    let mut cursor = month_start;
    while cursor <= month_end {
        let day_iso = cursor.format("%Y-%m-%d").to_string();
        let mut event_colors = Vec::new();
        let mut event_count = 0u32;
        for ev in &mapped_events {
            if ev.start_date.as_str() <= day_iso.as_str()
                && ev.end_date.as_str() >= day_iso.as_str()
            {
                event_count += 1;
                if !event_colors.contains(&ev.color) {
                    event_colors.push(ev.color.clone());
                }
            }
        }
        let mut open_todo_count = 0u32;
        let mut has_overdue_todo = false;
        for todo in &mapped_todos {
            if !todo.is_completed && todo.due_date.as_deref() == Some(day_iso.as_str()) {
                open_todo_count += 1;
                if todo.is_overdue {
                    has_overdue_todo = true;
                }
            }
        }
        if event_count > 0 || open_todo_count > 0 {
            day_markers.push(MobileCalendarDayMarker {
                date: day_iso,
                event_colors,
                event_count,
                open_todo_count,
                has_overdue_todo,
            });
        }
        cursor += Duration::days(1);
    }

    Ok(CalendarMonthView {
        year,
        month,
        today: today_iso,
        month_start_date: month_start_iso,
        month_end_date: month_end_iso,
        day_markers,
        events: mapped_events,
        todos: mapped_todos,
    })
}

pub fn build_search_view(
    vault: &Vault,
    query: &str,
    limit_per_group: Option<u32>,
    today_override: Option<&str>,
) -> Result<SearchView, CubbyFfiError> {
    let result = vault.search_command_palette(CommandPaletteSearchInput {
        query: query.to_string(),
        limit_per_group,
        today: today_override.map(ToOwned::to_owned),
    })?;

    Ok(SearchView {
        query: result.query,
        is_empty_query: result.is_empty_query,
        lessons: result
            .lessons
            .into_iter()
            .map(|h| MobileSearchLessonHit {
                id: h.id,
                title: h.title,
                theme_names: h.theme_names,
                updated_at: h.updated_at,
                title_match_indices: h.title_match_indices,
                match_hint: h.match_hint,
            })
            .collect(),
        assets: result
            .assets
            .into_iter()
            .map(|h| {
                let local_file_path = vault.get_asset(&h.id).ok().and_then(|asset| {
                    resolve_local_file_path(vault, asset.relative_path.as_deref(), asset.is_missing)
                });
                MobileSearchAssetHit {
                    id: h.id,
                    title: h.title,
                    kind: h.kind.into(),
                    filename: h.filename,
                    local_file_path,
                    is_missing: h.is_missing,
                    group_id: h.group_id,
                    already_made: h.already_made,
                    theme_names: h.theme_names,
                    updated_at: h.updated_at,
                    title_match_indices: h.title_match_indices,
                    match_hint: h.match_hint,
                }
            })
            .collect(),
        asset_groups: result
            .asset_groups
            .into_iter()
            .map(|h| MobileSearchAssetGroupHit {
                id: h.id,
                title: h.title,
                asset_count: u32_saturating(h.asset_count),
                has_missing_files: h.has_missing_files,
                theme_names: h.theme_names,
                updated_at: h.updated_at,
                title_match_indices: h.title_match_indices,
                match_hint: h.match_hint,
            })
            .collect(),
        themes: result
            .themes
            .into_iter()
            .map(|h| MobileSearchThemeHit {
                id: h.id,
                name: h.name,
                icon: h.icon,
                color: h.color,
                lesson_count: u32_saturating(h.lesson_count),
                asset_count: u32_saturating(h.asset_count),
                title_match_indices: h.title_match_indices,
            })
            .collect(),
        tags: result
            .tags
            .into_iter()
            .map(|h| MobileSearchTagHit {
                id: h.id,
                name: h.name,
                title_match_indices: h.title_match_indices,
            })
            .collect(),
        calendar_events: result
            .calendar_events
            .into_iter()
            .map(|h| MobileSearchCalendarEventHit {
                id: h.id,
                title: h.title,
                start_date: h.start_date,
                end_date: h.end_date,
                start_time: h.start_time,
                end_time: h.end_time,
                color: h.color,
                title_match_indices: h.title_match_indices,
                match_hint: h.match_hint,
            })
            .collect(),
        calendar_todos: result
            .calendar_todos
            .into_iter()
            .map(|h| MobileSearchTodoHit {
                id: h.id,
                title: h.title,
                due_date: h.due_date,
                completed_at: h.completed_at,
                event_id: h.event_id,
                event_title: h.event_title,
                title_match_indices: h.title_match_indices,
                match_hint: h.match_hint,
            })
            .collect(),
        inbox_items: result
            .inbox_items
            .into_iter()
            .map(|h| {
                let local_file_path = vault
                    .inbox_dir()
                    .join(&h.relative_path)
                    .to_string_lossy()
                    .into_owned();
                MobileSearchInboxHit {
                    relative_path: h.relative_path,
                    local_file_path,
                    filename: h.filename,
                    subfolder: h.subfolder,
                    kind: h.kind.into(),
                    size_bytes: h.size_bytes,
                    modified_at: h.modified_at,
                    title_match_indices: h.title_match_indices,
                    match_hint: h.match_hint,
                }
            })
            .collect(),
        timetable_weeks: result
            .timetable_weeks
            .into_iter()
            .map(|h| MobileSearchTimetableWeekHit {
                week_start_date: h.week_start_date,
                label: h.label,
                note: h.note,
                is_materialized: h.is_materialized,
                is_relative_jump: h.is_relative_jump,
                title_match_indices: h.title_match_indices,
                match_hint: h.match_hint,
            })
            .collect(),
    })
}

pub fn build_library_view(vault: &Vault) -> Result<LibraryView, CubbyFfiError> {
    let inbox_count = u32_saturating(vault.scan_inbox()?.len());
    let themes = vault.list_themes()?.into_iter().map(map_theme).collect();
    let tags = vault.list_tags()?.into_iter().map(map_tag).collect();
    let assets = vault
        .list_assets(ListAssetsInput::default())?
        .into_iter()
        .map(|a| map_asset(vault, a))
        .collect();
    let asset_groups = vault
        .list_asset_groups(ListAssetsInput::default())?
        .into_iter()
        .map(|g| map_asset_group(vault, g))
        .collect();
    let lessons = vault
        .list_lessons(ListLessonsInput::default())?
        .into_iter()
        .map(|l| map_lesson_summary(vault, l))
        .collect();

    Ok(LibraryView {
        inbox_count,
        themes,
        tags,
        assets,
        asset_groups,
        lessons,
    })
}

pub fn build_lesson_detail_view(
    vault: &Vault,
    lesson_id: &str,
) -> Result<LessonDetailView, CubbyFfiError> {
    let detail = vault.get_lesson(lesson_id)?;
    let all_themes: HashMap<String, MobileTheme> = vault
        .list_themes()?
        .into_iter()
        .map(|t| (t.id.clone(), map_theme(t)))
        .collect();
    let themes = detail
        .summary
        .theme_ids
        .iter()
        .filter_map(|id| all_themes.get(id).cloned())
        .collect();

    Ok(LessonDetailView {
        summary: map_lesson_summary(vault, detail.summary),
        props: detail.props.into_iter().map(map_prop).collect(),
        assets: detail
            .assets
            .into_iter()
            .map(|a| map_asset(vault, a))
            .collect(),
        asset_groups: detail
            .asset_groups
            .into_iter()
            .map(|g| map_asset_group(vault, g))
            .collect(),
        themes,
    })
}

pub fn build_asset_detail_view(
    vault: &Vault,
    asset_id: &str,
) -> Result<AssetDetailView, CubbyFfiError> {
    let asset = vault.get_asset(asset_id)?;
    let all_themes: HashMap<String, MobileTheme> = vault
        .list_themes()?
        .into_iter()
        .map(|t| (t.id.clone(), map_theme(t)))
        .collect();
    let themes = asset
        .theme_ids
        .iter()
        .filter_map(|id| all_themes.get(id).cloned())
        .collect();
    let linked_lessons = vault
        .list_asset_lessons(asset_id)?
        .into_iter()
        .map(|l| map_lesson_summary(vault, l))
        .collect();

    Ok(AssetDetailView {
        asset: map_asset(vault, asset),
        themes,
        linked_lessons,
    })
}

pub fn build_inbox_view(vault: &Vault) -> Result<InboxView, CubbyFfiError> {
    let scanned = vault.scan_inbox()?;
    let mut total_size_bytes = 0u64;
    let mut oversized_warnings = Vec::new();
    let mut items = Vec::with_capacity(scanned.len());

    for item in scanned {
        let size_u64 = item.size_bytes.max(0) as u64;
        total_size_bytes = total_size_bytes.saturating_add(size_u64);
        if size_u64 > OVERSIZED_INBOX_WARNING_BYTES {
            oversized_warnings.push(MobileOversizedInboxWarning {
                relative_path: item.relative_path.clone(),
                size_bytes: size_u64,
                threshold_bytes: OVERSIZED_INBOX_WARNING_BYTES,
            });
        }
        items.push(map_inbox_item(vault, item));
    }

    Ok(InboxView {
        total_count: u32_saturating(items.len()),
        items,
        total_size_bytes,
        oversized_warnings,
    })
}

pub fn build_sync_status_view(
    vault: &Vault,
    peer_device_id: Option<&str>,
) -> Result<SyncStatusView, CubbyFfiError> {
    let meta = vault.sync_meta()?;
    let latest_outbox_seq = vault.latest_outbox_seq()?;
    let peers = vault.list_sync_peers()?;

    let effective_peer = peer_device_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            peers
                .iter()
                .max_by(|a, b| a.last_synced_at.cmp(&b.last_synced_at))
                .map(|p| p.peer_device_id.as_str())
        });

    let pending_unsynced_edit_count =
        u32_saturating(vault.pending_unsynced_edit_count(effective_peer)?);

    let last_synced_at = peers
        .iter()
        .filter_map(|p| p.last_synced_at.as_ref())
        .max()
        .cloned();

    let vault_name = vault
        .root()
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Vault")
        .to_string();

    Ok(SyncStatusView {
        vault_path: vault.root().to_string_lossy().into_owned(),
        vault_name,
        device_id: meta.device_id,
        vault_id: meta.vault_id,
        last_hlc: meta.last_hlc,
        latest_outbox_seq,
        pending_unsynced_edit_count,
        peers: peers
            .into_iter()
            .map(|p| MobileSyncPeerInfo {
                peer_device_id: p.peer_device_id,
                peer_name: p.peer_name,
                last_pulled_seq: p.last_pulled_seq,
                last_pushed_seq: p.last_pushed_seq,
                last_synced_at: p.last_synced_at,
                paired_at: p.paired_at,
            })
            .collect(),
        last_synced_at,
    })
}
