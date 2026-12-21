//! Typed domain mutations on `Vault`, including atomic staged Share Extension Inbox ingestion
//! and generated A4 PDF Asset creation (`ADR-0005`, `ADR-0016`).

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use chrono::Local;
use cubby_core::vault::{
    CreateCalendarEventInput, CreateCalendarTodoInput, CreateFileAssetFromBytesInput,
    DeleteCalendarEventInput, FileInboxItemsInput, SetCalendarTodoCompletedInput,
    SetWeekAssetPrepStepInput, ToggleWeekAssetPrepStepInput, UpdateAssetInput,
    UpdateAssetPrepConfigInput, UpdateCalendarEventInput, UpdateCalendarTodoInput,
    UpdateLessonInput, Vault,
};
use uuid::Uuid;

use crate::error::CubbyFfiError;
use crate::models::{
    AssetDetailView, CreateMobileEventInput, CreateMobileTodoInput, LessonDetailView,
    MobileAssetReplacementPreflight, MobileAssetReplacementSource, MobileAssetSummary,
    MobileCalendarEvent, MobileCalendarTodo, MobileFileInboxInput, MobileInboxItem,
    MobileReplaceAssetFileResult, PrepChecklistView, SaveGeneratedPdfAssetInput,
    UpdateMobileEventInput, UpdateMobileTodoInput,
};
use crate::read_models::{
    build_asset_detail_view, build_lesson_detail_view, build_prep_checklist_view, map_asset,
    map_calendar_event, map_calendar_todo, map_inbox_item,
};

fn split_filename(filename: &str) -> (&str, Option<&str>) {
    if let Some(dot_idx) = filename.rfind('.') {
        if dot_idx > 0 && dot_idx + 1 < filename.len() {
            return (&filename[..dot_idx], Some(&filename[dot_idx + 1..]));
        }
    }
    (filename, None)
}

const INBOX_IGNORED_PARTIAL_EXTENSIONS: &[&str] = &["crdownload", "download", "part", "tmp"];

fn is_inbox_ignored_filename(filename: &str) -> bool {
    if filename.starts_with('.') || filename.starts_with("~$") {
        return true;
    }
    if let Some(ext) = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
    {
        if INBOX_IGNORED_PARTIAL_EXTENSIONS.contains(&ext.as_str()) {
            return true;
        }
    }
    false
}

fn sanitize_staged_filename(raw: &str) -> Result<String, CubbyFfiError> {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(raw)
        .trim();
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != '\\' && *c != '\0')
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err(CubbyFfiError::Validation {
            message: format!("Invalid staged filename: '{raw}'"),
        });
    }
    if is_inbox_ignored_filename(trimmed) {
        return Err(CubbyFfiError::Validation {
            message: format!(
                "Staged filename '{trimmed}' is ignored by Inbox scanning (temporary or Office lock file)"
            ),
        });
    }
    Ok(trimmed.to_string())
}

fn resolve_non_colliding_inbox_name(inbox_dir: &Path, filename: &str) -> String {
    if !inbox_dir.join(filename).exists() {
        return filename.to_string();
    }
    let (stem, ext) = split_filename(filename);
    for n in 2usize.. {
        let candidate = match ext {
            Some(ext) => format!("{stem}-{n}.{ext}"),
            None => format!("{stem}-{n}"),
        };
        if !inbox_dir.join(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!("unbounded collision suffix loop")
}

fn event_title_map(vault: &Vault) -> Result<HashMap<String, String>, CubbyFfiError> {
    Ok(vault
        .list_calendar_events()?
        .into_iter()
        .map(|ev| (ev.id, ev.title))
        .collect())
}

pub fn update_lesson(
    vault: &mut Vault,
    lesson_id: String,
    title: Option<String>,
    aims_markdown: Option<String>,
) -> Result<LessonDetailView, CubbyFfiError> {
    vault.update_lesson(UpdateLessonInput {
        id: lesson_id.clone(),
        title,
        aims_markdown,
    })?;
    build_lesson_detail_view(vault, &lesson_id)
}

pub fn update_asset(
    vault: &mut Vault,
    asset_id: String,
    title: Option<String>,
    notes_markdown: Option<String>,
) -> Result<AssetDetailView, CubbyFfiError> {
    vault.update_asset(UpdateAssetInput {
        id: asset_id.clone(),
        title,
        notes_markdown,
    })?;
    build_asset_detail_view(vault, &asset_id)
}

pub fn toggle_prep_step(
    vault: &mut Vault,
    week_start_date: String,
    asset_id: String,
    step: String,
) -> Result<PrepChecklistView, CubbyFfiError> {
    vault.toggle_week_asset_prep_step(ToggleWeekAssetPrepStepInput {
        week_start_date: week_start_date.clone(),
        asset_id,
        step,
    })?;
    build_prep_checklist_view(vault, Some(&week_start_date), None)
}

pub fn set_prep_step(
    vault: &mut Vault,
    week_start_date: String,
    asset_id: String,
    step: String,
    completed: bool,
) -> Result<PrepChecklistView, CubbyFfiError> {
    vault.set_week_asset_prep_step(SetWeekAssetPrepStepInput {
        week_start_date: week_start_date.clone(),
        asset_id,
        step,
        completed,
    })?;
    build_prep_checklist_view(vault, Some(&week_start_date), None)
}

pub fn set_asset_already_made(
    vault: &mut Vault,
    asset_id: String,
    already_made: bool,
) -> Result<AssetDetailView, CubbyFfiError> {
    vault.update_asset_prep_config(UpdateAssetPrepConfigInput {
        asset_id: asset_id.clone(),
        already_made: Some(already_made),
        ..Default::default()
    })?;
    build_asset_detail_view(vault, &asset_id)
}

pub fn toggle_calendar_todo(
    vault: &mut Vault,
    todo_id: String,
    completed: bool,
) -> Result<MobileCalendarTodo, CubbyFfiError> {
    let todo = vault.set_calendar_todo_completed(SetCalendarTodoCompletedInput {
        id: todo_id,
        completed,
    })?;
    let titles = event_title_map(vault)?;
    let today_iso = Local::now().date_naive().format("%Y-%m-%d").to_string();
    Ok(map_calendar_todo(todo, &titles, &today_iso))
}

pub fn create_calendar_todo(
    vault: &mut Vault,
    input: CreateMobileTodoInput,
) -> Result<MobileCalendarTodo, CubbyFfiError> {
    let todo = vault.create_calendar_todo(CreateCalendarTodoInput {
        title: input.title,
        notes: input.notes,
        due_date: input.due_date,
        event_id: input.event_id,
    })?;
    let titles = event_title_map(vault)?;
    let today_iso = Local::now().date_naive().format("%Y-%m-%d").to_string();
    Ok(map_calendar_todo(todo, &titles, &today_iso))
}

pub fn update_calendar_todo(
    vault: &mut Vault,
    input: UpdateMobileTodoInput,
) -> Result<MobileCalendarTodo, CubbyFfiError> {
    let todo = vault.update_calendar_todo(UpdateCalendarTodoInput {
        id: input.id,
        title: input.title,
        notes: input.notes,
        clear_notes: input.clear_notes,
        due_date: input.due_date,
        clear_due_date: input.clear_due_date,
        event_id: input.event_id,
        clear_event_id: input.clear_event_id,
    })?;
    let titles = event_title_map(vault)?;
    let today_iso = Local::now().date_naive().format("%Y-%m-%d").to_string();
    Ok(map_calendar_todo(todo, &titles, &today_iso))
}

pub fn delete_calendar_todo(vault: &mut Vault, todo_id: String) -> Result<(), CubbyFfiError> {
    vault.delete_calendar_todo(&todo_id)?;
    Ok(())
}

pub fn create_calendar_event(
    vault: &mut Vault,
    input: CreateMobileEventInput,
) -> Result<MobileCalendarEvent, CubbyFfiError> {
    let event = vault.create_calendar_event(CreateCalendarEventInput {
        title: input.title,
        start_date: input.start_date,
        end_date: input.end_date,
        start_time: input.start_time,
        end_time: input.end_time,
        color: input.color,
        notes: input.notes,
    })?;
    Ok(map_calendar_event(event))
}

pub fn update_calendar_event(
    vault: &mut Vault,
    input: UpdateMobileEventInput,
) -> Result<MobileCalendarEvent, CubbyFfiError> {
    let event = vault.update_calendar_event(UpdateCalendarEventInput {
        id: input.id,
        title: input.title,
        start_date: input.start_date,
        end_date: input.end_date,
        start_time: input.start_time,
        clear_start_time: input.clear_start_time,
        end_time: input.end_time,
        clear_end_time: input.clear_end_time,
        color: input.color,
        notes: input.notes,
        clear_notes: input.clear_notes,
    })?;
    Ok(map_calendar_event(event))
}

pub fn delete_calendar_event(
    vault: &mut Vault,
    event_id: String,
    delete_linked_todos: bool,
) -> Result<(), CubbyFfiError> {
    vault.delete_calendar_event(DeleteCalendarEventInput {
        id: event_id,
        delete_linked_todos,
    })?;
    Ok(())
}

pub fn file_inbox_items(
    vault: &mut Vault,
    input: MobileFileInboxInput,
) -> Result<Vec<MobileAssetSummary>, CubbyFfiError> {
    let result = vault.file_inbox_items(FileInboxItemsInput {
        relative_paths: input.relative_paths,
        title: input.title,
        notes_markdown: input.notes_markdown,
        theme_ids: input.theme_ids,
        tag_names: input.tag_names,
        lesson_id: input.lesson_id,
        group_id: input.group_id,
        create_group_title: input.create_group_title,
        allow_unassigned: input.allow_unassigned,
    })?;
    // Refresh sync_inbox_manifest so triaged Inbox removals sync cleanly to MacBook.
    vault.refresh_local_inbox_manifest()?;
    Ok(result
        .assets
        .into_iter()
        .map(|a| map_asset(vault, a))
        .collect())
}

pub fn trash_inbox_items(
    vault: &mut Vault,
    relative_paths: Vec<String>,
) -> Result<u32, CubbyFfiError> {
    let trashed = vault.trash_inbox_items(&relative_paths)?;
    vault.refresh_local_inbox_manifest()?;
    Ok(u32::try_from(trashed).unwrap_or(u32::MAX))
}

/// Atomically ingests a staged Share Extension file into `vault/inbox/` with a collision-safe
/// filename and refreshes `sync_inbox_manifest` so the file syncs cleanly to MacBook.
///
/// Streams in 64 KiB chunks into a hidden `.cubby-ingest-*.tmp` file inside `vault/inbox/`
/// (ignored by `ADR-0008` Inbox scanning) and atomically renames into place, verifying byte count
/// so partial writes never appear in `inbox/`. Leaves the staged source intact so iOS
/// `ShareStagingStore` can remove its staging folder idempotently after success.
pub fn ingest_staged_inbox_file(
    vault: &mut Vault,
    staged_path: String,
    suggested_filename: Option<String>,
) -> Result<MobileInboxItem, CubbyFfiError> {
    let src_path = PathBuf::from(staged_path.trim());
    let src_meta = fs::symlink_metadata(&src_path).map_err(|_| CubbyFfiError::Validation {
        message: format!("Staged file does not exist: {}", src_path.display()),
    })?;
    if src_meta.file_type().is_symlink() || !src_meta.is_file() {
        return Err(CubbyFfiError::Validation {
            message: format!("Staged path must be a regular file: {}", src_path.display()),
        });
    }

    let raw_name = match suggested_filename
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(name) => name.to_string(),
        None => src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| CubbyFfiError::Validation {
                message: format!("Unable to derive filename from staged path: {}", src_path.display()),
            })?
            .to_string(),
    };
    let clean_name = sanitize_staged_filename(&raw_name)?;

    let inbox_dir = vault.inbox_dir();
    fs::create_dir_all(&inbox_dir).map_err(|e| CubbyFfiError::Io {
        message: format!("Failed to ensure inbox directory: {e}"),
    })?;

    let final_name = resolve_non_colliding_inbox_name(&inbox_dir, &clean_name);
    let tmp_path = inbox_dir.join(format!(".cubby-ingest-{}.tmp", Uuid::new_v4()));
    let final_path = inbox_dir.join(&final_name);

    let expected_len = src_meta.len();
    let copy_res = (|| -> io::Result<u64> {
        let mut reader = File::open(&src_path)?;
        let mut writer = File::create(&tmp_path)?;
        let mut buf = [0u8; 64 * 1024];
        let mut written = 0u64;
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            written = written.saturating_add(n as u64);
        }
        writer.sync_all()?;
        Ok(written)
    })();

    match copy_res {
        Ok(written) if written == expected_len => {}
        Ok(written) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(CubbyFfiError::Io {
                message: format!(
                    "Staged file copy size mismatch (expected {expected_len} bytes, wrote {written})"
                ),
            });
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(CubbyFfiError::Io {
                message: format!("Failed to copy staged file into Inbox: {e}"),
            });
        }
    }

    if let Err(e) = fs::rename(&tmp_path, &final_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(CubbyFfiError::Io {
            message: format!("Failed to finalize staged Inbox file: {e}"),
        });
    }

    // Refresh sync_inbox_manifest so the newly ingested file receives an HLC + SHA-256 entry.
    if let Err(err) = vault.refresh_local_inbox_manifest() {
        let _ = fs::remove_file(&final_path);
        return Err(err.into());
    }

    let scanned = vault.scan_inbox()?;
    let Some(matched) = scanned
        .into_iter()
        .find(|it| it.relative_path == final_name)
    else {
        let _ = fs::remove_file(&final_path);
        return Err(CubbyFfiError::Validation {
            message: format!(
                "Staged filename '{final_name}' is ignored by Inbox scanning and cannot be ingested"
            ),
        });
    };
    Ok(map_inbox_item(vault, matched))
}

/// Saves rendered A4 PDF bytes (from iOS `WKWebView` + `UIPrintPageRenderer`, Ticket 09) as a
/// first-class PDF **Asset** in the local Vault (computing SHA-256 + recording HLC outbox op).
pub fn save_generated_pdf_asset(
    vault: &mut Vault,
    input: SaveGeneratedPdfAssetInput,
) -> Result<MobileAssetSummary, CubbyFfiError> {
    let raw_name = input.filename.trim();
    if raw_name.is_empty() {
        return Err(CubbyFfiError::Validation {
            message: "PDF filename cannot be empty".to_string(),
        });
    }
    let pdf_filename = if raw_name.to_ascii_lowercase().ends_with(".pdf") {
        raw_name.to_string()
    } else {
        format!("{raw_name}.pdf")
    };
    if input.pdf_bytes.is_empty() {
        return Err(CubbyFfiError::Validation {
            message: "Generated PDF bytes cannot be empty".to_string(),
        });
    }

    let resolved_tag_names = if input.allow_new_tags {
        input.tag_names
    } else {
        vault.resolve_existing_tag_names(&input.tag_names)?
    };

    let asset = vault.create_file_asset_from_bytes(CreateFileAssetFromBytesInput {
        filename: pdf_filename,
        bytes: input.pdf_bytes,
        title: input.title,
        notes_markdown: input.notes_markdown,
        theme_ids: input.theme_ids,
        tag_names: resolved_tag_names,
        lesson_id: input.lesson_id,
        group_id: input.group_id,
    })?;
    Ok(map_asset(vault, asset))
}

/// Links an existing Vault **Asset** to a **Lesson** without creating a duplicate, optionally
/// unioning the **Lesson**'s **Themes** onto the **Asset** (when ungrouped per `ADR-0006`) while
/// preserving all existing metadata (title, notes, Tags, existing Themes, print defaults, prep
/// config, and other Lesson links).
pub fn link_asset_to_lesson(
    vault: &mut Vault,
    asset_id: String,
    lesson_id: String,
    inherit_lesson_themes: bool,
) -> Result<MobileAssetSummary, CubbyFfiError> {
    let trimmed_asset = asset_id.trim();
    if trimmed_asset.is_empty() {
        return Err(CubbyFfiError::Validation {
            message: "Asset ID cannot be empty".to_string(),
        });
    }
    let trimmed_lesson = lesson_id.trim();
    if trimmed_lesson.is_empty() {
        return Err(CubbyFfiError::Validation {
            message: "Lesson ID cannot be empty".to_string(),
        });
    }

    let _ = vault.link_assets_to_lesson_with_theme_inheritance(
        trimmed_lesson,
        &[trimmed_asset.to_string()],
        inherit_lesson_themes,
    )?;
    let updated = vault.get_asset(trimmed_asset)?;
    Ok(map_asset(vault, updated))
}

pub fn inspect_asset_replacement(
    vault: &mut Vault,
    asset_id: String,
    source: MobileAssetReplacementSource,
) -> Result<MobileAssetReplacementPreflight, CubbyFfiError> {
    let preflight = vault.inspect_asset_replacement(&asset_id, source.into())?;
    Ok(MobileAssetReplacementPreflight {
        asset_id: preflight.asset_id,
        title: preflight.title,
        current_filename: preflight.current_filename,
        current_mime_type: preflight.current_mime_type,
        current_kind: preflight.current_kind.into(),
        current_size_bytes: preflight.current_size_bytes,
        current_content_sha256: preflight.current_content_sha256,
        current_is_missing: preflight.current_is_missing,
        already_made: preflight.already_made,
        group_id: preflight.group_id,
        group_title: preflight.group_title,
        proposed: preflight.proposed.into(),
        is_identical_to_current: preflight.is_identical_to_current,
        affected_lessons: preflight
            .affected_lessons
            .into_iter()
            .map(Into::into)
            .collect(),
        active_timetable_week_starts: preflight.active_timetable_week_starts,
        completed_prep_week_starts: preflight.completed_prep_week_starts,
        matching_other_assets: preflight
            .matching_other_assets
            .into_iter()
            .map(Into::into)
            .collect(),
    })
}

pub fn replace_asset_file(
    vault: &mut Vault,
    asset_id: String,
    source: MobileAssetReplacementSource,
    reset_prep_progress: bool,
) -> Result<MobileReplaceAssetFileResult, CubbyFfiError> {
    let res = vault.replace_asset_file(&asset_id, source.into(), reset_prep_progress)?;
    Ok(MobileReplaceAssetFileResult {
        asset: map_asset(vault, res.asset),
        unchanged: res.unchanged,
        previous_filename: res.previous_filename,
        previous_relative_path: res.previous_relative_path,
        cleared_already_made: res.cleared_already_made,
        reset_prep_week_starts: res.reset_prep_week_starts,
        affected_lessons: res.affected_lessons.into_iter().map(Into::into).collect(),
    })
}
