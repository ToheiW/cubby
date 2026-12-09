use crate::app::PrintBatchApp;
use crate::formatting::{
    duplex_mode_label, format_profile_tooltip, format_short_job_id, paper_size_label,
    paper_source_label, plural, scaling_mode_short_label, truncate_label,
};
use crate::presets::LocalPrintPreset;
use crate::state::{skipped_item_for_path, BatchRow};
use cubby_print::{
    classify_input_path, BatchItemOutcome, BatchItemStatus, ColorMode, DuplexMode, InputFileKind,
    PaperSize, PaperSource, PrintSettings, ScalingMode,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    tag::Tag,
    tooltip::Tooltip,
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::{
    div, px, AppContext as _, ClickEvent, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window,
};
use std::path::{Path, PathBuf};

impl PrintBatchApp {
    // -------------------------------------------------------------------------
    // Row Input Entities & Programmatic Synchronization
    // -------------------------------------------------------------------------

    pub(crate) fn create_row_inputs(
        &mut self,
        row: &BatchRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = row.id.clone();

        let initial_range = row.settings.page_range.clone().unwrap_or_default();
        let range_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("e.g. 1-3,5")
                .default_value(initial_range)
        });
        let row_id_for_range = id.clone();
        let range_sub = cx.subscribe(&range_input, move |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                if this.syncing_row_inputs || this.is_busy() {
                    return;
                }
                let value = input.read(cx).value().to_string();
                let unchanged = this.rows.iter().find(|r| r.id == row_id_for_range).is_some_and(
                    |r| {
                        r.settings.page_range.as_deref().unwrap_or("") == value.trim()
                            && r.page_range_error.is_none()
                    },
                );
                if unchanged {
                    return;
                }
                this.set_row_page_range(&row_id_for_range, &value, cx);
            } else if matches!(event, InputEvent::Focus) {
                this.selected_row_id = Some(row_id_for_range.clone());
                cx.notify();
            }
        });
        self.row_range_inputs
            .insert(id.clone(), (range_input, range_sub));

        let initial_copies = row.copies_raw.clone();
        let copies_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1")
                .default_value(initial_copies)
        });
        let row_id_for_copies = id.clone();
        let copies_sub = cx.subscribe_in(
            &copies_input,
            window,
            move |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Focus => {
                    this.selected_row_id = Some(row_id_for_copies.clone());
                    cx.notify();
                }
                InputEvent::Change => {
                    if this.syncing_row_inputs || this.is_busy() {
                        return;
                    }
                    let raw = input.read(cx).value().to_string();
                    let unchanged = this
                        .rows
                        .iter()
                        .find(|r| r.id == row_id_for_copies)
                        .is_some_and(|r| r.copies_raw == raw);
                    if unchanged {
                        return;
                    }
                    this.set_row_copies_raw(&row_id_for_copies, &raw, cx);
                }
                InputEvent::Blur => {
                    if this.is_busy() {
                        return;
                    }
                    if let Some(row) = this.rows.iter().find(|r| r.id == row_id_for_copies) {
                        // Only canonicalize whitespace when valid; never snap invalid input back to a stale valid number.
                        if row.copies_error.is_none() {
                            let canonical = row.settings.copies.to_string();
                            if input.read(cx).value().as_ref() != canonical {
                                this.syncing_row_inputs = true;
                                input.update(cx, |state, cx| {
                                    state.set_value(canonical, window, cx);
                                });
                                this.syncing_row_inputs = false;
                            }
                        }
                    }
                }
                InputEvent::PressEnter { .. } => {}
            },
        );
        self.row_copies_inputs.insert(id, (copies_input, copies_sub));
    }

    pub(crate) fn sync_row_copies_input(
        &mut self,
        row_id: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(input) = self.row_copies_inputs.get(row_id).map(|(i, _)| i.clone()) {
            if input.read(cx).value().as_ref() != text {
                let next = text.to_string();
                self.syncing_row_inputs = true;
                input.update(cx, |state, cx| {
                    state.set_value(next, window, cx);
                });
                self.syncing_row_inputs = false;
            }
        }
    }

    fn sync_row_range_input(
        &mut self,
        row_id: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(input) = self.row_range_inputs.get(row_id).map(|(i, _)| i.clone()) {
            if input.read(cx).value().as_ref() != text {
                let next = text.to_string();
                self.syncing_row_inputs = true;
                input.update(cx, |state, cx| {
                    state.set_value(next, window, cx);
                });
                self.syncing_row_inputs = false;
            }
        }
    }

    // -------------------------------------------------------------------------
    // File Management (Drag-and-drop, File Picker, CLI, Reorder, Remove, Undo)
    // -------------------------------------------------------------------------

    /// Adds arbitrary local file paths (from Finder drag-and-drop, file picker, or CLI args).
    /// Missing or unsupported files are immediately classified into `skipped_items`.
    pub fn add_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        for path in paths {
            let id = format!("row-{}", self.next_row_seq);
            self.next_row_seq += 1;

            if !path.is_file() {
                self.skipped_items.push(skipped_item_for_path(id, path));
                continue;
            }

            let kind = classify_input_path(path);
            if matches!(kind, InputFileKind::Unsupported) {
                self.skipped_items.push(skipped_item_for_path(id, path));
                continue;
            }

            let mut row = BatchRow::from_printable_path(id.clone(), path, kind);
            if self.default_grayscale {
                row.settings.color_mode = ColorMode::Grayscale;
            }
            self.create_row_inputs(&row, window, cx);
            if self.selected_row_id.is_none() {
                self.selected_row_id = Some(id);
            }
            self.rows.push(row);
        }

        self.last_removed_row = None;
        self.clear_stale_submission_state();
        cx.notify();
    }

    /// Launches the native macOS file picker (`cx.prompt_for_paths`) and adds chosen files.
    pub fn open_file_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Select files to print".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await {
                let _ = this.update_in(cx, |app, window, cx| {
                    app.add_paths(&paths, window, cx);
                });
            }
        })
        .detach();
    }

    pub fn remove_row(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if idx < self.rows.len() {
            let removed = self.rows.remove(idx);
            self.row_range_inputs.remove(&removed.id);
            self.row_copies_inputs.remove(&removed.id);
            if self.selected_row_id.as_deref() == Some(removed.id.as_str()) {
                let next_idx = idx.min(self.rows.len().saturating_sub(1));
                self.selected_row_id = self.rows.get(next_idx).map(|r| r.id.clone());
            }
            let label = removed.label.clone();
            self.last_removed_row = Some((idx, removed));
            self.banner_error = None;
            self.banner_message = Some(format!("Removed '{label}'"));
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn undo_remove_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some((idx, row)) = self.last_removed_row.take() {
            let insert_at = idx.min(self.rows.len());
            let row_id = row.id.clone();
            self.create_row_inputs(&row, window, cx);
            self.rows.insert(insert_at, row);
            self.selected_row_id = Some(row_id);
            self.banner_message = None;
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn set_all_rows_included(&mut self, included: bool, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        for row in &mut self.rows {
            row.included = included;
        }
        self.clear_stale_submission_state();
        cx.notify();
    }

    pub fn clear_submitted_rows(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let removed_ids: Vec<String> = self
            .rows
            .iter()
            .filter(|r| {
                r.outcome
                    .as_ref()
                    .is_some_and(|o| o.status == BatchItemStatus::Submitted)
            })
            .map(|r| r.id.clone())
            .collect();
        if removed_ids.is_empty() {
            return;
        }
        let count = removed_ids.len();
        self.rows.retain(|r| !removed_ids.contains(&r.id));
        for id in &removed_ids {
            self.row_range_inputs.remove(id);
            self.row_copies_inputs.remove(id);
        }
        if let Some(ref sel) = self.selected_row_id {
            if !self.rows.iter().any(|r| &r.id == sel) {
                self.selected_row_id = self.rows.first().map(|r| r.id.clone());
            }
        }
        self.last_removed_row = None;
        self.banner_error = None;
        self.banner_message = Some(format!(
            "Cleared {} sent {}",
            count,
            if count == 1 { "file" } else { "files" }
        ));
        self.clear_stale_submission_state();
        cx.notify();
    }

    pub fn clear_all_rows(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() || self.rows.is_empty() {
            return;
        }
        self.rows.clear();
        self.row_range_inputs.clear();
        self.row_copies_inputs.clear();
        self.selected_row_id = None;
        self.last_removed_row = None;
        self.banner_error = None;
        self.banner_message = None;
        self.clear_stale_submission_state();
        cx.notify();
    }

    pub fn select_prev_row(&mut self, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let next_idx = match self
            .selected_row_id
            .as_deref()
            .and_then(|id| self.rows.iter().position(|r| r.id == id))
        {
            Some(idx) if idx > 0 => idx - 1,
            Some(idx) => idx,
            None => 0,
        };
        self.selected_row_id = Some(self.rows[next_idx].id.clone());
        cx.notify();
    }

    pub fn select_next_row(&mut self, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let next_idx = match self
            .selected_row_id
            .as_deref()
            .and_then(|id| self.rows.iter().position(|r| r.id == id))
        {
            Some(idx) if idx + 1 < self.rows.len() => idx + 1,
            Some(idx) => idx,
            None => 0,
        };
        self.selected_row_id = Some(self.rows[next_idx].id.clone());
        cx.notify();
    }

    pub fn remove_selected_row(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(idx) = self
            .selected_row_id
            .as_deref()
            .and_then(|id| self.rows.iter().position(|r| r.id == id))
        {
            self.remove_row(idx, cx);
        }
    }

    pub fn move_row_up(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if idx > 0 && idx < self.rows.len() {
            self.rows.swap(idx - 1, idx);
            self.selected_row_id = Some(self.rows[idx - 1].id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn move_row_down(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if idx + 1 < self.rows.len() {
            self.rows.swap(idx, idx + 1);
            self.selected_row_id = Some(self.rows[idx + 1].id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_included(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            row.included = !row.included;
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn select_row(&mut self, row_id: String, cx: &mut Context<Self>) {
        self.selected_row_id = Some(row_id);
        cx.notify();
    }

    // -------------------------------------------------------------------------
    // Per-Row Print Settings & Print Profiles
    // -------------------------------------------------------------------------

    pub fn toggle_row_paper_size(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.paper_size = match row.settings.paper_size {
                PaperSize::A4 => PaperSize::A3,
                PaperSize::A3 => PaperSize::A4,
            };
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_paper_source(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.paper_source = match row.settings.paper_source {
                PaperSource::Auto => PaperSource::BypassTray,
                PaperSource::BypassTray => PaperSource::Auto,
            };
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn adjust_row_copies(&mut self, idx: usize, delta: i32, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            let next = (i32::from(row.settings.copies) + delta).clamp(1, 999) as u16;
            row.set_copies(next);
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    fn adjust_row_copies_with_sync(
        &mut self,
        idx: usize,
        delta: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        self.adjust_row_copies(idx, delta, cx);
        if let Some(row) = self.rows.get(idx) {
            let row_id = row.id.clone();
            let text = row.copies_raw.clone();
            self.sync_row_copies_input(&row_id, &text, window, cx);
        }
    }

    pub fn set_row_copies(&mut self, idx: usize, copies: u16, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            row.set_copies(copies);
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn set_row_copies_raw(&mut self, row_id: &str, raw: &str, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == row_id) {
            row.set_copies_raw(raw);
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn set_batch_grayscale(&mut self, grayscale: bool, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.default_grayscale = grayscale;
        let mode = if grayscale {
            ColorMode::Grayscale
        } else {
            ColorMode::Color
        };
        for row in &mut self.rows {
            row.settings.color_mode = mode;
        }
        self.clear_stale_submission_state();
        cx.notify();
    }

    pub fn set_row_grayscale(&mut self, idx: usize, grayscale: bool, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.color_mode = if grayscale {
                ColorMode::Grayscale
            } else {
                ColorMode::Color
            };
            self.selected_row_id = Some(row.id.clone());
            if !self.is_batch_grayscale() {
                self.default_grayscale = false;
            }
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_color(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let next_grayscale = self
            .rows
            .get(idx)
            .map(|row| row.settings.color_mode != ColorMode::Grayscale);
        if let Some(grayscale) = next_grayscale {
            self.set_row_grayscale(idx, grayscale, cx);
        }
    }

    pub fn cycle_row_duplex(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.duplex_mode = match row.settings.duplex_mode {
                DuplexMode::OneSided => DuplexMode::TwoSidedLongEdge,
                DuplexMode::TwoSidedLongEdge => DuplexMode::TwoSidedShortEdge,
                DuplexMode::TwoSidedShortEdge => DuplexMode::OneSided,
            };
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_scaling(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.scaling_mode = match row.settings.scaling_mode {
                ScalingMode::ActualSize => ScalingMode::FitToPage,
                ScalingMode::FitToPage => ScalingMode::ActualSize,
            };
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn set_row_page_range(&mut self, row_id: &str, raw: &str, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == row_id) {
            row.set_page_range(raw);
            self.selected_row_id = Some(row.id.clone());
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn set_apply_profile_to_all(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.apply_profile_to_all = all;
        cx.notify();
    }

    /// Applies a Print Profile chip to either the selected file or all checked files,
    /// depending on `apply_profile_to_all`.
    pub fn apply_local_preset(
        &mut self,
        preset_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let Some(preset) = self.local_presets.get(preset_idx).cloned() else {
            return;
        };

        let target_ids: Vec<String> = if self.apply_profile_to_all {
            self.rows
                .iter()
                .filter(|r| r.included)
                .map(|r| r.id.clone())
                .collect()
        } else if let Some(ref selected_id) = self.selected_row_id {
            if self.rows.iter().any(|r| &r.id == selected_id) {
                vec![selected_id.clone()]
            } else {
                self.rows
                    .iter()
                    .filter(|r| r.included)
                    .map(|r| r.id.clone())
                    .collect()
            }
        } else {
            self.rows
                .iter()
                .filter(|r| r.included)
                .map(|r| r.id.clone())
                .collect()
        };

        if target_ids.is_empty() {
            return;
        }

        let mut last_target_label = String::new();
        let mut inputs_to_sync: Vec<(String, String, String)> = Vec::new();
        for row in &mut self.rows {
            if target_ids.contains(&row.id) {
                last_target_label = row.label.clone();
                let preserved_range = row.settings.page_range.clone();
                let preserved_range_error = row.page_range_error.clone();
                row.settings = preset.settings.clone();
                row.set_copies(row.settings.copies);
                if row.settings.page_range.is_none() {
                    row.settings.page_range = preserved_range;
                    row.page_range_error = preserved_range_error;
                } else {
                    let raw = row.settings.page_range.clone().unwrap_or_default();
                    row.set_page_range(&raw);
                }
                inputs_to_sync.push((
                    row.id.clone(),
                    row.settings.page_range.clone().unwrap_or_default(),
                    row.copies_raw.clone(),
                ));
            }
        }

        for (row_id, range_text, copies_text) in inputs_to_sync {
            self.sync_row_range_input(&row_id, &range_text, window, cx);
            self.sync_row_copies_input(&row_id, &copies_text, window, cx);
        }

        if !self.is_batch_grayscale() {
            self.default_grayscale = false;
        }

        let target_desc = if target_ids.len() == 1 {
            last_target_label
        } else {
            plural(target_ids.len() as u64, "file", "files")
        };

        self.last_removed_row = None;
        self.clear_stale_submission_state();
        self.banner_error = None;
        self.banner_message = Some(format!("Applied profile '{}' to {target_desc}", preset.name));
        cx.notify();
    }

    pub fn set_save_profile_input_text(
        &mut self,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let val = text.into();
        self.save_profile_input.update(cx, |state, cx| {
            state.set_value(val, window, cx);
        });
    }

    pub fn save_profile_from_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let name = self.save_profile_input.read(cx).value().to_string();
        let selected_settings = self
            .selected_row_id
            .as_deref()
            .and_then(|id| self.rows.iter().find(|r| r.id == id))
            .or_else(|| self.rows.first())
            .map(|r| {
                let mut s = r.settings.clone();
                // Reusable Print Profiles never capture a file-specific page range.
                s.page_range = None;
                s
            });

        let Some(settings) = selected_settings else {
            self.banner_error = Some("Add a file before saving a print profile".to_string());
            cx.notify();
            return;
        };

        match self.save_local_preset(name, settings, cx) {
            Ok(()) => {
                self.show_save_profile_input = false;
                self.save_profile_input.update(cx, |state, cx| {
                    state.set_value(String::new(), window, cx);
                });
                cx.notify();
            }
            Err(err) => {
                self.banner_error = Some(err);
                cx.notify();
            }
        }
    }

    /// Saves a new or updated Print Profile chip to the out-of-Vault local store.
    pub fn save_local_preset(
        &mut self,
        name: String,
        settings: PrintSettings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Profile name must not be empty".to_string());
        }
        if let Some(existing) = self
            .local_presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
        {
            existing.settings = settings;
        } else {
            self.local_presets.push(LocalPrintPreset {
                id: format!("preset-{}", &uuid::Uuid::new_v4().to_string()[..8]),
                name: trimmed.to_string(),
                settings,
            });
        }
        self.deps.preset_store.save(&self.local_presets)?;
        self.last_removed_row = None;
        self.banner_error = None;
        self.banner_message = Some(format!("Saved profile '{trimmed}'"));
        cx.notify();
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Skipped Items ("Open in Default App")
    // -------------------------------------------------------------------------

    pub fn open_skipped_in_default_app(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(item) = self.skipped_items.get(idx) else {
            return;
        };
        if !item.file_exists {
            self.banner_error = Some(format!("Cannot open missing file: {}", item.label));
            cx.notify();
            return;
        }
        match self
            .deps
            .file_opener
            .open_in_default_app(Path::new(&item.source_path))
        {
            Ok(()) => {
                self.last_removed_row = None;
                self.banner_error = None;
                self.banner_message = Some(format!("Opened '{}' in default app", item.label));
            }
            Err(err) => {
                self.banner_error = Some(err);
            }
        }
        cx.notify();
    }

    pub fn dismiss_skipped_item(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.skipped_items.len() {
            self.skipped_items.remove(idx);
            cx.notify();
        }
    }

    // -------------------------------------------------------------------------
    // Rendering: Print Profiles Bar, Batch Table & Skipped Section
    // -------------------------------------------------------------------------

    pub(crate) fn render_preset_chips_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let summary = self.summary();
        let has_rows = !self.rows.is_empty();
        let is_busy = self.is_busy();
        let selected_label = self
            .selected_row_id
            .as_deref()
            .and_then(|id| self.rows.iter().find(|r| r.id == id))
            .map(|r| truncate_label(&r.label, 22));

        let scope_selected_label = match selected_label {
            Some(ref name) => format!("Selected ({name})"),
            None => "Selected".to_string(),
        };
        let scope_all_label = format!("All Checked ({})", summary.included_files);

        let selected_scope_btn = Button::new("profile-scope-selected")
            .xsmall()
            .disabled(is_busy)
            .label(scope_selected_label)
            .tooltip("Apply Print Profiles to the selected file only")
            .on_click(cx.listener(|this, _, _, cx| {
                this.set_apply_profile_to_all(false, cx);
            }));
        let selected_scope_btn = if !self.apply_profile_to_all {
            selected_scope_btn.info().outline()
        } else {
            selected_scope_btn.ghost()
        };

        let all_scope_btn = Button::new("profile-scope-all")
            .xsmall()
            .disabled(is_busy)
            .label(scope_all_label)
            .tooltip("Apply Print Profiles to all checked files at once")
            .on_click(cx.listener(|this, _, _, cx| {
                this.set_apply_profile_to_all(true, cx);
            }));
        let all_scope_btn = if self.apply_profile_to_all {
            all_scope_btn.info().outline()
        } else {
            all_scope_btn.ghost()
        };

        let mut bar = div()
            .flex_shrink_0()
            .w_full()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(theme.muted_foreground)
                                    .child("Print Profiles:"),
                            )
                            .children(self.local_presets.iter().enumerate().map(|(idx, preset)| {
                                Button::new(SharedString::from(format!("preset-chip-{idx}")))
                                    .xsmall()
                                    .ghost()
                                    .disabled(!has_rows || is_busy)
                                    .label(preset.name.clone())
                                    .tooltip(format_profile_tooltip(preset))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.apply_local_preset(idx, window, cx);
                                    }))
                            }))
                            .child(
                                Button::new("save-profile-toggle-btn")
                                    .xsmall()
                                    .ghost()
                                    .disabled(!has_rows || is_busy)
                                    .icon(IconName::Plus)
                                    .label("Save Profile")
                                    .tooltip(
                                        "Save the selected file's settings as a reusable Print Profile",
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_save_profile_input =
                                            !this.show_save_profile_input;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Apply to:"),
                                    )
                                    .child(selected_scope_btn)
                                    .child(all_scope_btn),
                            )
                            .child(
                                Checkbox::new("batch-grayscale-chk")
                                    .checked(self.is_batch_grayscale())
                                    .disabled(is_busy)
                                    .label("Grayscale")
                                    .tooltip("Switch all files and newly added files to Grayscale")
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.set_batch_grayscale(*checked, cx);
                                    })),
                            ),
                    ),
            );

        if self.show_save_profile_input {
            bar = bar.child(
                div()
                    .id("save-profile-bar")
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Save selected file settings as:"),
                    )
                    .child(
                        div()
                            .w(px(200.))
                            .child(Input::new(&self.save_profile_input).xsmall().disabled(is_busy)),
                    )
                    .child(
                        Button::new("save-profile-confirm-btn")
                            .xsmall()
                            .disabled(is_busy)
                            .label("Save")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_profile_from_input(window, cx);
                            })),
                    )
                    .child(
                        Button::new("save-profile-cancel-btn")
                            .xsmall()
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_save_profile_input = false;
                                cx.notify();
                            })),
                    ),
            );
        }

        bar
    }

    fn render_batch_utility_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_busy = self.is_busy();
        let total = self.rows.len();
        let included = self.rows.iter().filter(|r| r.included).count();
        let all_selected = total > 0 && included == total;
        let some_selected = included > 0 && included < total;
        let submitted_count = self
            .rows
            .iter()
            .filter(|r| {
                r.outcome
                    .as_ref()
                    .is_some_and(|o| o.status == BatchItemStatus::Submitted)
            })
            .count();

        let mut right_actions = div().flex().items_center().gap_1();
        if submitted_count > 0 {
            right_actions = right_actions.child(
                Button::new("clear-submitted-btn")
                    .xsmall()
                    .ghost()
                    .disabled(is_busy)
                    .label(format!("Clear Submitted ({submitted_count})"))
                    .tooltip("Remove files that were already sent to the printer")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clear_submitted_rows(cx);
                    })),
            );
        }
        right_actions = right_actions.child(
            Button::new("clear-all-btn")
                .xsmall()
                .ghost()
                .disabled(is_busy)
                .label("Clear All")
                .tooltip("Remove all files from the batch")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clear_all_rows(cx);
                })),
        );

        div()
            .id("batch-utility-strip")
            .flex_shrink_0()
            .w_full()
            .px_4()
            .py_1p5()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.35))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                Checkbox::new("select-all-chk")
                    .checked(all_selected)
                    .indeterminate(some_selected)
                    .disabled(is_busy)
                    .label(format!("{included} of {total} selected"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.set_all_rows_included(*checked, cx);
                    })),
            )
            .child(right_actions)
    }

    pub(crate) fn render_batch_table(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_busy = self.is_busy();

        if self.rows.is_empty() {
            return div()
                .id("empty-dropzone")
                .test_support()
                .flex_1()
                .min_h_0()
                .w_full()
                .p_6()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .max_w(px(460.))
                        .w_full()
                        .px_8()
                        .py_8()
                        .rounded(px(12.))
                        .border_2()
                        .border_dashed()
                        .border_color(theme.border)
                        .bg(theme.secondary.opacity(0.3))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(
                            Icon::new(IconName::FileText)
                                .size(px(28.))
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child("Drop files here to print"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("PDF, Word, PowerPoint, Excel, and images"),
                        )
                        .child(
                            Button::new("empty-choose-files-btn")
                                .small()
                                .primary()
                                .disabled(is_busy)
                                .icon(IconName::FolderOpen)
                                .label("Choose Files…")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_file_picker(window, cx);
                                })),
                        ),
                );
        }

        let row_count = self.rows.len();
        let rows_list = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.rows.iter().enumerate().map(|(idx, row)| {
                let is_selected = self.selected_row_id.as_deref() == Some(row.id.as_str());
                let row_id = row.id.clone();

                let paper_label = paper_size_label(row.settings.paper_size);
                let tray_label = paper_source_label(row.settings.paper_source);
                let duplex_label = duplex_mode_label(row.settings.duplex_mode);
                let scaling_label = scaling_mode_short_label(row.settings.scaling_mode);

                let page_meta = if row.page_count_known {
                    format!(
                        "{} • {}",
                        plural(row.base_page_count, "page", "pages"),
                        plural(row.estimated_sheets(), "sheet", "sheets")
                    )
                } else {
                    format!(
                        "? pages • ≥{} (calculated on print)",
                        plural(row.estimated_sheets(), "sheet", "sheets")
                    )
                };

                let mut card = div()
                    .id(SharedString::from(format!("batch-row-{idx}")))
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if is_selected {
                        theme.primary
                    } else {
                        theme.border
                    })
                    .bg(if !row.included {
                        theme.secondary.opacity(0.25)
                    } else if is_selected {
                        theme.secondary.opacity(0.6)
                    } else {
                        theme.background
                    })
                    .flex()
                    .flex_col()
                    .gap_2()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_row(row_id.clone(), cx);
                    }));

                if !row.included {
                    card = card.opacity(0.55);
                }

                // Strictly 2 justify_between children: left metadata group + right reorder/remove actions
                let mut left_meta = div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_shrink_0().child(
                            Checkbox::new(SharedString::from(format!("row-{idx}-include")))
                                .checked(row.included)
                                .disabled(is_busy)
                                .accessibility_label(format!("Include {}", row.label))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_row_included(idx, cx);
                                })),
                        ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_medium()
                            .text_color(theme.foreground)
                            .child(row.label.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(Tag::secondary().xsmall().child(row.kind_badge())),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(page_meta),
                    );

                if let Some(outcome) = &row.outcome {
                    left_meta = left_meta
                        .child(div().flex_shrink_0().child(render_outcome_tag(idx, outcome)));
                }

                let header = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(left_meta)
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-up")))
                                    .xsmall()
                                    .ghost()
                                    .disabled(is_busy || idx == 0)
                                    .icon(IconName::ArrowUp)
                                    .accessibility_label("Move file up")
                                    .tooltip("Move file up in print order")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.move_row_up(idx, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-down")))
                                    .xsmall()
                                    .ghost()
                                    .disabled(is_busy || idx + 1 >= row_count)
                                    .icon(IconName::ArrowDown)
                                    .accessibility_label("Move file down")
                                    .tooltip("Move file down in print order")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.move_row_down(idx, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-remove")))
                                    .xsmall()
                                    .ghost()
                                    .disabled(is_busy)
                                    .icon(IconName::Close)
                                    .accessibility_label("Remove file")
                                    .tooltip("Remove file from batch")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_row(idx, cx);
                                    })),
                            ),
                    );

                card = card.child(header);

                // Row controls with explicit micro-labels and subtle exception highlights
                let paper_btn = Button::new(SharedString::from(format!("row-{idx}-paper")))
                    .xsmall()
                    .disabled(is_busy)
                    .label(paper_label)
                    .tooltip("Toggle paper size (A4 / A3)")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_row_paper_size(idx, cx);
                    }));
                let paper_btn = if row.settings.paper_size == PaperSize::A3 {
                    paper_btn.info().outline()
                } else {
                    paper_btn
                };

                let tray_btn = Button::new(SharedString::from(format!("row-{idx}-tray")))
                    .xsmall()
                    .disabled(is_busy)
                    .label(tray_label)
                    .tooltip("Toggle paper tray (Auto Tray / Bypass Tray)")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_row_paper_source(idx, cx);
                    }));
                let tray_btn = if row.settings.paper_source == PaperSource::BypassTray {
                    tray_btn.warning().outline()
                } else {
                    tray_btn
                };

                let duplex_btn = Button::new(SharedString::from(format!("row-{idx}-duplex")))
                    .xsmall()
                    .disabled(is_busy)
                    .label(duplex_label)
                    .tooltip("Cycle sides (1-Sided / 2-Sided Long / 2-Sided Short)")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cycle_row_duplex(idx, cx);
                    }));
                let duplex_btn = if row.settings.duplex_mode != DuplexMode::OneSided {
                    duplex_btn.info().outline()
                } else {
                    duplex_btn
                };

                let scaling_btn = Button::new(SharedString::from(format!("row-{idx}-scaling")))
                    .xsmall()
                    .disabled(is_busy)
                    .label(scaling_label)
                    .tooltip("Toggle scaling (Actual Size / Fit to Page)")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_row_scaling(idx, cx);
                    }));

                let copies_unit = if row.settings.copies == 1 {
                    "copy"
                } else {
                    "copies"
                };

                let mut copies_control = div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("row-{idx}-copies-dec")))
                            .xsmall()
                            .ghost()
                            .disabled(is_busy || (row.copies_error.is_none() && row.settings.copies <= 1))
                            .icon(IconName::Minus)
                            .accessibility_label("Decrease copies")
                            .tooltip("Decrease copies (Shift-click for -5)")
                            .on_click(cx.listener(
                                move |this, event: &ClickEvent, window, cx| {
                                    let step = if event.modifiers().shift { -5 } else { -1 };
                                    this.adjust_row_copies_with_sync(idx, step, window, cx);
                                },
                            )),
                    );

                if let Some((copies_input, _)) = self.row_copies_inputs.get(&row.id) {
                    let mut input_wrap = div().w(px(48.)).rounded(px(6.));
                    if row.copies_error.is_some() {
                        input_wrap = input_wrap.border_1().border_color(theme.danger);
                    }
                    input_wrap = input_wrap.child(Input::new(copies_input).xsmall().disabled(is_busy));
                    copies_control = copies_control.child(input_wrap).child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(copies_unit),
                    );
                } else {
                    copies_control = copies_control.child(
                        div()
                            .px_1()
                            .text_xs()
                            .font_medium()
                            .child(plural(row.settings.copies, "copy", "copies")),
                    );
                }

                copies_control = copies_control.child(
                    Button::new(SharedString::from(format!("row-{idx}-copies-inc")))
                        .xsmall()
                        .ghost()
                        .disabled(is_busy || (row.copies_error.is_none() && row.settings.copies >= 999))
                        .icon(IconName::Plus)
                        .accessibility_label("Increase copies")
                        .tooltip("Increase copies (Shift-click for +5)")
                        .on_click(cx.listener(
                            move |this, event: &ClickEvent, window, cx| {
                                let step = if event.modifiers().shift { 5 } else { 1 };
                                this.adjust_row_copies_with_sync(idx, step, window, cx);
                            },
                        )),
                );

                let is_grayscale = row.settings.color_mode == ColorMode::Grayscale;
                let grayscale_control = div()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.))
                    .bg(if is_grayscale {
                        theme.secondary
                    } else {
                        theme.transparent
                    })
                    .child(
                        Checkbox::new(SharedString::from(format!("row-{idx}-grayscale")))
                            .checked(is_grayscale)
                            .disabled(is_busy)
                            .label("Grayscale")
                            .tooltip("Print this file in black and white")
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                this.set_row_grayscale(idx, *checked, cx);
                            })),
                    );

                let mut controls = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(control_group("Paper", paper_btn, theme.muted_foreground))
                    .child(control_group("Tray", tray_btn, theme.muted_foreground))
                    .child(control_group(
                        "Copies",
                        copies_control,
                        theme.muted_foreground,
                    ))
                    .child(grayscale_control)
                    .child(control_group("Sides", duplex_btn, theme.muted_foreground))
                    .child(control_group(
                        "Scale",
                        scaling_btn,
                        theme.muted_foreground,
                    ));

                if let Some((input_state, _)) = self.row_range_inputs.get(&row.id) {
                    let mut range_wrap = div().w(px(110.)).rounded(px(6.));
                    if row.page_range_error.is_some() {
                        range_wrap = range_wrap.border_1().border_color(theme.danger);
                    }
                    range_wrap = range_wrap.child(Input::new(input_state).xsmall().disabled(is_busy));
                    controls = controls.child(control_group(
                        "Pages:",
                        range_wrap,
                        theme.muted_foreground,
                    ));
                }

                card = card.child(controls);

                if let Some(err) = &row.copies_error {
                    card = card.child(
                        div()
                            .id(SharedString::from(format!("row-{idx}-copies-error")))
                            .test_support()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .xsmall()
                                    .text_color(theme.danger),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(err.clone()),
                            ),
                    );
                }

                if let Some(err) = &row.page_range_error {
                    card = card.child(
                        div()
                            .id(SharedString::from(format!("row-{idx}-range-error")))
                            .test_support()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .xsmall()
                                    .text_color(theme.danger),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(err.clone()),
                            ),
                    );
                }

                if let Some(outcome) = &row.outcome {
                    if outcome.status == BatchItemStatus::Failed {
                        if let Some(err) = &outcome.error {
                            card = card.child(
                                div()
                                    .w_full()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.))
                                    .bg(theme.danger.opacity(0.08))
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(format!("Print failed: {err}")),
                            );
                        }
                    }
                }

                card
            }))
            .overflow_y_scrollbar()
            .id("batch-table");

        div()
            .id("batch-table-container")
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(self.render_batch_utility_strip(cx))
            .child(rows_list)
    }

    pub(crate) fn render_skipped_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let skipped_list = div()
            .max_h(px(140.))
            .w_full()
            .px_4()
            .pb_2()
            .flex()
            .flex_col()
            .gap_1p5()
            .children(self.skipped_items.iter().enumerate().map(|(idx, item)| {
                div()
                    .id(SharedString::from(format!("skipped-row-{idx}")))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(px(240.))
                                    .truncate()
                                    .text_xs()
                                    .font_medium()
                                    .child(item.label.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(item.reason.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(SharedString::from(format!("skipped-{idx}-open")))
                                    .xsmall()
                                    .disabled(!item.file_exists)
                                    .icon(IconName::ExternalLink)
                                    .label("Open in Default App")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_skipped_in_default_app(idx, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("skipped-{idx}-dismiss")))
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Close)
                                    .accessibility_label("Dismiss skipped file")
                                    .tooltip("Dismiss from skipped list")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.dismiss_skipped_item(idx, cx);
                                    })),
                            ),
                    )
            }))
            .overflow_y_scrollbar()
            .id("skipped-list");

        div()
            .id("skipped-section")
            .flex_shrink_0()
            .w_full()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.warning.opacity(0.06))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .px_4()
                    .pt_2()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .xsmall()
                            .text_color(theme.warning),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.warning)
                            .child(format!(
                                "Skipped / Print manually ({})",
                                self.skipped_items.len()
                            )),
                    ),
            )
            .child(skipped_list)
    }
}

fn control_group(
    label: &'static str,
    control: impl IntoElement,
    label_color: gpui_kit::Hsla,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(div().text_xs().text_color(label_color).child(label))
        .child(control)
}

fn render_outcome_tag(idx: usize, outcome: &BatchItemOutcome) -> impl IntoElement {
    match outcome.status {
        BatchItemStatus::Submitted => {
            let (label, full_tooltip) = match &outcome.cups_job_id {
                Some(id) => (
                    format!("Sent ({})", format_short_job_id(id)),
                    Some(format!("CUPS Job ID: {id}")),
                ),
                None => ("Sent".to_string(), None),
            };
            let mut wrapper = div()
                .id(SharedString::from(format!("row-{idx}-outcome")))
                .child(Tag::success().xsmall().child(label));
            if let Some(tip) = full_tooltip {
                wrapper =
                    wrapper.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
            }
            wrapper
        }
        BatchItemStatus::Failed => div()
            .id(SharedString::from(format!("row-{idx}-outcome")))
            .child(Tag::danger().xsmall().child("Failed")),
        BatchItemStatus::Unsent => div()
            .id(SharedString::from(format!("row-{idx}-outcome")))
            .child(Tag::warning().xsmall().child("Remaining")),
    }
}
