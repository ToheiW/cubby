use crate::opener::{FileOpener, MacOsFileOpener};
use crate::presets::{LocalPrintPreset, LocalPrintPresetStore};
use crate::state::{
    compute_batch_summary, skipped_item_for_path, BatchRow, BatchSummary, PrinterSetupDraft,
};
use cubby_print::{
    classify_input_path, list_macos_presets, prepare_batch, query_printer_status, submit_batch,
    BatchItemOutcome, BatchItemStatus, BatchPlan, BatchSubmitReport, ColorMode, DriverDialect,
    DuplexMode, InputFileKind, LocalPrinterConfigStore, MacOsPrintRuntime, OfficePdfCache,
    PaperSize, PaperSource, PrepareBatchOptions, PrintRuntime, PrintSettings, PrinterConfig,
    PrinterState, PrinterStatus, ScalingMode, SkippedBatchItem, SubmitBatchOptions,
    DEFAULT_IPP_TIMEOUT,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    tag::Tag,
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _,
};
use gpui_kit::{
    div, px, AppContext as _, Context, Entity, ExternalPaths, InteractiveElement as _,
    IntoElement, ParentElement as _, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// External dependencies injected into [`PrintBatchApp`].
///
/// Production uses [`PrintAppDeps::production`]; headless tests inject a fake [`PrintRuntime`],
/// temp stores, and a fake [`FileOpener`].
#[derive(Clone)]
pub struct PrintAppDeps {
    pub runtime: Arc<dyn PrintRuntime>,
    pub printer_store: LocalPrinterConfigStore,
    pub preset_store: LocalPrintPresetStore,
    pub office_cache: OfficePdfCache,
    pub file_opener: Arc<dyn FileOpener>,
}

impl PrintAppDeps {
    pub fn production() -> Self {
        Self {
            runtime: Arc::new(MacOsPrintRuntime),
            printer_store: LocalPrinterConfigStore::default_location(),
            preset_store: LocalPrintPresetStore::default_location(),
            office_cache: OfficePdfCache::default_location(),
            file_opener: Arc::new(MacOsFileOpener),
        }
    }
}

/// Input entities for the built-in Printer Setup panel.
struct SetupInputs {
    name: Entity<InputState>,
    cups_queue: Entity<InputState>,
    ipp_uri: Entity<InputState>,
    macos_preset: Entity<InputState>,
    max_copies: Entity<InputState>,
    max_sheets: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

/// Standalone `gpui` + `gpui-kit` batch-printing desktop application view.
pub struct PrintBatchApp {
    deps: PrintAppDeps,
    printers: Vec<PrinterConfig>,
    active_printer_id: String,
    printer_status: Option<PrinterStatus>,
    status_error: Option<String>,
    local_presets: Vec<LocalPrintPreset>,
    rows: Vec<BatchRow>,
    row_range_inputs: HashMap<String, (Entity<InputState>, Subscription)>,
    selected_row_id: Option<String>,
    skipped_items: Vec<SkippedBatchItem>,
    last_plan: Option<BatchPlan>,
    last_report: Option<BatchSubmitReport>,
    pending_preflight_plan: Option<BatchPlan>,
    retry_plan: Option<BatchPlan>,
    banner_message: Option<String>,
    banner_error: Option<String>,
    show_printer_setup: bool,
    setup_draft: PrinterSetupDraft,
    setup_inputs: SetupInputs,
    discovered_queues: Vec<String>,
    discovered_presets: Vec<String>,
    setup_test_status: Option<Result<PrinterStatus, String>>,
    next_row_seq: usize,
}

impl PrintBatchApp {
    /// Creates the production app backed by macOS CUPS/IPP, shared Application Support config,
    /// and optional CLI launch file paths.
    pub fn new(initial_paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_deps(PrintAppDeps::production(), initial_paths, window, cx)
    }

    /// Creates the app with injected dependencies (for headless `#[gpui_kit::test]` suites).
    pub fn new_with_deps(
        deps: PrintAppDeps,
        initial_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut startup_errors = Vec::new();
        let mut printers = match deps.printer_store.load() {
            Ok(loaded) => loaded,
            Err(err) => {
                startup_errors.push(format!("Failed to load printer configuration: {err}"));
                Vec::new()
            }
        };
        if printers.is_empty() {
            printers.push(PrinterConfig::default_c458());
        }
        let active_printer = printers
            .iter()
            .find(|p| p.is_default)
            .or_else(|| printers.first())
            .cloned()
            .unwrap_or_else(PrinterConfig::default_c458);
        let active_printer_id = active_printer.id.clone();

        let local_presets = match deps.preset_store.load_or_default() {
            Ok(loaded) => loaded,
            Err(err) => {
                startup_errors.push(format!("Failed to load local presets: {err}"));
                LocalPrintPreset::built_in_defaults()
            }
        };
        let initial_banner_error = if startup_errors.is_empty() {
            None
        } else {
            Some(startup_errors.join(" | "))
        };

        let setup_draft = PrinterSetupDraft::from_config(&active_printer);
        let setup_inputs = build_setup_inputs(&setup_draft, window, cx);

        let mut app = Self {
            deps,
            printers,
            active_printer_id,
            printer_status: None,
            status_error: None,
            local_presets,
            rows: Vec::new(),
            row_range_inputs: HashMap::new(),
            selected_row_id: None,
            skipped_items: Vec::new(),
            last_plan: None,
            last_report: None,
            pending_preflight_plan: None,
            retry_plan: None,
            banner_message: None,
            banner_error: initial_banner_error,
            show_printer_setup: false,
            setup_draft,
            setup_inputs,
            discovered_queues: Vec::new(),
            discovered_presets: Vec::new(),
            setup_test_status: None,
            next_row_seq: 1,
        };

        app.refresh_printer_status(cx);
        if !initial_paths.is_empty() {
            app.add_paths(&initial_paths, window, cx);
        }
        app
    }

    // -------------------------------------------------------------------------
    // Public state inspection accessors (used by tests and UI rendering)
    // -------------------------------------------------------------------------

    pub fn printers(&self) -> &[PrinterConfig] {
        &self.printers
    }

    pub fn active_printer(&self) -> &PrinterConfig {
        self.printers
            .iter()
            .find(|p| p.id == self.active_printer_id)
            .or_else(|| self.printers.first())
            .expect("at least one printer config is always present")
    }

    pub fn printer_status(&self) -> Option<&PrinterStatus> {
        self.printer_status.as_ref()
    }

    pub fn local_presets(&self) -> &[LocalPrintPreset] {
        &self.local_presets
    }

    pub fn rows(&self) -> &[BatchRow] {
        &self.rows
    }

    pub fn skipped_items(&self) -> &[SkippedBatchItem] {
        &self.skipped_items
    }

    pub fn summary(&self) -> BatchSummary {
        compute_batch_summary(&self.rows)
    }

    pub fn last_report(&self) -> Option<&BatchSubmitReport> {
        self.last_report.as_ref()
    }

    pub fn has_pending_preflight_override(&self) -> bool {
        self.pending_preflight_plan.is_some()
    }

    pub fn has_retry_remaining(&self) -> bool {
        self.retry_plan.is_some()
    }

    pub fn is_printer_setup_open(&self) -> bool {
        self.show_printer_setup
    }

    pub fn setup_draft(&self) -> &PrinterSetupDraft {
        &self.setup_draft
    }

    pub fn discovered_queues(&self) -> &[String] {
        &self.discovered_queues
    }

    pub fn discovered_presets(&self) -> &[String] {
        &self.discovered_presets
    }

    pub fn setup_test_status(&self) -> Option<&Result<PrinterStatus, String>> {
        self.setup_test_status.as_ref()
    }

    pub fn banner_error(&self) -> Option<&str> {
        self.banner_error.as_deref()
    }

    pub fn banner_message(&self) -> Option<&str> {
        self.banner_message.as_deref()
    }

    // -------------------------------------------------------------------------
    // File Management (Drag-and-drop, File Picker, CLI, Reorder, Remove)
    // -------------------------------------------------------------------------

    /// Adds arbitrary local file paths (from Finder drag-and-drop, file picker, or CLI args).
    /// Missing or unsupported files are immediately classified into `skipped_items`.
    pub fn add_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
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

            let row = BatchRow::from_printable_path(id.clone(), path, kind);
            let input_state = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 1-3,5"));
            let row_id_for_sub = id.clone();
            let sub = cx.subscribe(&input_state, move |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = input.read(cx).value().to_string();
                    this.set_row_page_range(&row_id_for_sub, &value, cx);
                }
            });
            self.row_range_inputs
                .insert(id.clone(), (input_state, sub));
            if self.selected_row_id.is_none() {
                self.selected_row_id = Some(id);
            }
            self.rows.push(row);
        }

        self.clear_stale_submission_state();
        cx.notify();
    }

    /// Launches the native macOS file picker (`cx.prompt_for_paths`) and adds chosen files.
    pub fn open_file_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        if idx < self.rows.len() {
            let removed = self.rows.remove(idx);
            self.row_range_inputs.remove(&removed.id);
            if self.selected_row_id.as_deref() == Some(removed.id.as_str()) {
                self.selected_row_id = self.rows.first().map(|r| r.id.clone());
            }
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn move_row_up(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx > 0 && idx < self.rows.len() {
            self.rows.swap(idx - 1, idx);
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn move_row_down(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx + 1 < self.rows.len() {
            self.rows.swap(idx, idx + 1);
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_included(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.included = !row.included;
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn select_row(&mut self, row_id: String, cx: &mut Context<Self>) {
        self.selected_row_id = Some(row_id);
        cx.notify();
    }

    // -------------------------------------------------------------------------
    // Per-Row Print Settings & Quick Local Preset Chips
    // -------------------------------------------------------------------------

    pub fn toggle_row_paper_size(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.paper_size = match row.settings.paper_size {
                PaperSize::A4 => PaperSize::A3,
                PaperSize::A3 => PaperSize::A4,
            };
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_paper_source(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.paper_source = match row.settings.paper_source {
                PaperSource::Auto => PaperSource::BypassTray,
                PaperSource::BypassTray => PaperSource::Auto,
            };
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn adjust_row_copies(&mut self, idx: usize, delta: i32, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            let next = (i32::from(row.settings.copies) + delta).clamp(1, 999) as u16;
            row.settings.copies = next;
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn set_row_copies(&mut self, idx: usize, copies: u16, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.copies = copies.clamp(1, 999);
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_color(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.color_mode = match row.settings.color_mode {
                ColorMode::Grayscale => ColorMode::Color,
                ColorMode::Color => ColorMode::Grayscale,
            };
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn cycle_row_duplex(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.duplex_mode = match row.settings.duplex_mode {
                DuplexMode::OneSided => DuplexMode::TwoSidedLongEdge,
                DuplexMode::TwoSidedLongEdge => DuplexMode::TwoSidedShortEdge,
                DuplexMode::TwoSidedShortEdge => DuplexMode::OneSided,
            };
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn toggle_row_scaling(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(idx) {
            row.settings.scaling_mode = match row.settings.scaling_mode {
                ScalingMode::ActualSize => ScalingMode::FitToPage,
                ScalingMode::FitToPage => ScalingMode::ActualSize,
            };
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    pub fn set_row_page_range(&mut self, row_id: &str, raw: &str, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.id == row_id) {
            row.set_page_range(raw);
            self.clear_stale_submission_state();
            cx.notify();
        }
    }

    /// Applies a quick local preset chip to the currently selected row, or to all checked rows
    /// if no single row is selected.
    pub fn apply_local_preset(
        &mut self,
        preset_idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(preset) = self.local_presets.get(preset_idx).cloned() else {
            return;
        };

        let target_ids: Vec<String> = if let Some(ref selected_id) = self.selected_row_id {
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

        for row in &mut self.rows {
            if target_ids.contains(&row.id) {
                let preserved_range = row.settings.page_range.clone();
                row.settings = preset.settings.clone();
                if row.settings.page_range.is_none() {
                    row.settings.page_range = preserved_range;
                }
                if let Some((input, _)) = self.row_range_inputs.get(&row.id) {
                    let text = row.settings.page_range.clone().unwrap_or_default();
                    input.update(cx, |state, cx| {
                        state.set_value(text, window, cx);
                    });
                }
            }
        }

        self.clear_stale_submission_state();
        self.banner_message = Some(format!("Applied preset '{}'", preset.name));
        cx.notify();
    }

    /// Saves a new or updated local preset chip to the out-of-Vault local preset store.
    pub fn save_local_preset(
        &mut self,
        name: String,
        settings: PrintSettings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Preset name must not be empty".to_string());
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
        self.banner_message = Some(format!("Saved local preset '{trimmed}'"));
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
    // Printer Switcher, Live IPP Telemetry & Built-In Printer Setup Panel
    // -------------------------------------------------------------------------

    pub fn switch_printer(&mut self, printer_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(printer) = self.printers.iter().find(|p| p.id == printer_id).cloned() {
            self.active_printer_id = printer.id.clone();
            self.setup_draft = PrinterSetupDraft::from_config(&printer);
            self.sync_setup_inputs_from_draft(window, cx);
            self.clear_stale_submission_state();
            self.refresh_printer_status(cx);
            cx.notify();
        }
    }

    pub fn refresh_printer_status(&mut self, cx: &mut Context<Self>) {
        let printer = self.active_printer().clone();
        if printer.ipp_uri.is_none() {
            self.printer_status = None;
            self.status_error = None;
            cx.notify();
            return;
        }
        match query_printer_status(self.deps.runtime.as_ref(), &printer, DEFAULT_IPP_TIMEOUT) {
            Ok(status) => {
                self.printer_status = Some(status);
                self.status_error = None;
            }
            Err(err) => {
                self.printer_status = None;
                self.status_error = Some(err.to_string());
            }
        }
        cx.notify();
    }

    pub fn toggle_printer_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_printer_setup = !self.show_printer_setup;
        if self.show_printer_setup {
            let active = self.active_printer().clone();
            self.setup_draft = PrinterSetupDraft::from_config(&active);
            self.sync_setup_inputs_from_draft(window, cx);
            self.refresh_setup_discovery(cx);
            self.setup_test_status = None;
        }
        cx.notify();
    }

    pub fn refresh_setup_discovery(&mut self, cx: &mut Context<Self>) {
        match self.deps.runtime.list_cups_queues() {
            Ok(queues) => {
                self.discovered_queues = queues;
            }
            Err(err) => {
                self.discovered_queues.clear();
                self.banner_error = Some(format!("Failed to list CUPS queues: {err}"));
            }
        }
        self.refresh_presets_for_draft_queue(cx);
    }

    pub fn refresh_presets_for_draft_queue(&mut self, cx: &mut Context<Self>) {
        let queue = self.setup_draft.cups_queue.trim().to_string();
        if queue.is_empty() {
            self.discovered_presets.clear();
        } else {
            match list_macos_presets(self.deps.runtime.as_ref(), &queue) {
                Ok(presets) => {
                    self.discovered_presets = presets;
                }
                Err(err) => {
                    self.discovered_presets.clear();
                    self.banner_error = Some(format!("Failed to load macOS presets: {err}"));
                }
            }
        }
        cx.notify();
    }

    pub fn start_new_printer_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_draft = PrinterSetupDraft::new_blank();
        self.sync_setup_inputs_from_draft(window, cx);
        self.discovered_presets.clear();
        self.setup_test_status = None;
        cx.notify();
    }

    pub fn load_printer_into_draft(
        &mut self,
        printer_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(printer) = self.printers.iter().find(|p| p.id == printer_id).cloned() {
            self.setup_draft = PrinterSetupDraft::from_config(&printer);
            self.sync_setup_inputs_from_draft(window, cx);
            self.refresh_presets_for_draft_queue(cx);
            self.setup_test_status = None;
            cx.notify();
        }
    }

    pub fn select_draft_queue(&mut self, queue: String, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_draft.cups_queue = queue.clone();
        if self.setup_draft.name.trim().is_empty() {
            self.setup_draft.name = queue.replace('_', " ");
        }
        self.sync_setup_inputs_from_draft(window, cx);
        self.refresh_presets_for_draft_queue(cx);
        cx.notify();
    }

    pub fn select_draft_preset(
        &mut self,
        preset: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.setup_draft.macos_preset_name = preset.unwrap_or_default();
        self.sync_setup_inputs_from_draft(window, cx);
        cx.notify();
    }

    pub fn update_setup_draft(
        &mut self,
        updater: impl FnOnce(&mut PrinterSetupDraft),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        updater(&mut self.setup_draft);
        self.sync_setup_inputs_from_draft(window, cx);
        self.refresh_presets_for_draft_queue(cx);
        cx.notify();
    }

    pub fn test_setup_connection(&mut self, cx: &mut Context<Self>) {
        let config = match self.setup_draft.to_config() {
            Ok(c) => c,
            Err(err) => {
                self.setup_test_status = Some(Err(err));
                cx.notify();
                return;
            }
        };
        if config.ipp_uri.is_none() {
            self.setup_test_status = Some(Err("No IPP URI configured for this printer".to_string()));
            cx.notify();
            return;
        }
        self.setup_test_status = Some(
            query_printer_status(self.deps.runtime.as_ref(), &config, DEFAULT_IPP_TIMEOUT)
                .map_err(|e| e.to_string()),
        );
        cx.notify();
    }

    pub fn save_setup_printer(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let config = self.setup_draft.to_config()?;
        let mut updated = self.printers.clone();
        if config.is_default {
            for printer in &mut updated {
                printer.is_default = false;
            }
        }
        if let Some(existing) = updated.iter_mut().find(|p| p.id == config.id) {
            *existing = config.clone();
        } else {
            updated.push(config.clone());
        }

        let saved = self
            .deps
            .printer_store
            .save(&updated)
            .map_err(|e| e.to_string())?;
        self.printers = saved;
        self.active_printer_id = config.id;
        self.banner_error = None;
        self.banner_message = Some(format!("Saved printer '{}'", config.name));
        self.refresh_printer_status(cx);
        cx.notify();
        Ok(())
    }

    pub fn delete_setup_printer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.printers.len() <= 1 {
            self.banner_error = Some("At least one printer configuration must remain".to_string());
            cx.notify();
            return;
        }
        let target_id = self.setup_draft.id.clone();
        let remaining: Vec<PrinterConfig> = self
            .printers
            .iter()
            .filter(|p| p.id != target_id)
            .cloned()
            .collect();
        match self.deps.printer_store.save(&remaining) {
            Ok(saved) => {
                self.printers = saved;
                let active = self
                    .printers
                    .iter()
                    .find(|p| p.is_default)
                    .or_else(|| self.printers.first())
                    .cloned()
                    .unwrap_or_else(PrinterConfig::default_c458);
                self.active_printer_id = active.id.clone();
                self.setup_draft = PrinterSetupDraft::from_config(&active);
                self.sync_setup_inputs_from_draft(window, cx);
                self.banner_error = None;
                self.banner_message = Some("Deleted printer".to_string());
                self.refresh_printer_status(cx);
            }
            Err(err) => {
                self.banner_error = Some(err.to_string());
            }
        }
        cx.notify();
    }

    fn sync_setup_inputs_from_draft(&self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = &self.setup_draft;
        self.setup_inputs.name.update(cx, |s, cx| {
            s.set_value(draft.name.clone(), window, cx);
        });
        self.setup_inputs.cups_queue.update(cx, |s, cx| {
            s.set_value(draft.cups_queue.clone(), window, cx);
        });
        self.setup_inputs.ipp_uri.update(cx, |s, cx| {
            s.set_value(draft.ipp_uri.clone(), window, cx);
        });
        self.setup_inputs.macos_preset.update(cx, |s, cx| {
            s.set_value(draft.macos_preset_name.clone(), window, cx);
        });
        self.setup_inputs.max_copies.update(cx, |s, cx| {
            s.set_value(draft.max_copies_per_item.to_string(), window, cx);
        });
        self.setup_inputs.max_sheets.update(cx, |s, cx| {
            s.set_value(draft.max_total_sheets_per_batch.to_string(), window, cx);
        });
    }

    // -------------------------------------------------------------------------
    // Two-Phase Prepare & Submit + Preflight Override + Retry Remaining
    // -------------------------------------------------------------------------

    /// Runs Phase 1 (`prepare_batch`) on all checked rows, surfacing Office conversion failures
    /// into `skipped_items`, gating on IPP preflight unless `override_preflight` is true, and
    /// running Phase 2 (`submit_batch`) sequentially with halt-on-error.
    pub fn print_batch(&mut self, override_preflight: bool, cx: &mut Context<Self>) {
        self.banner_error = None;
        self.banner_message = None;
        self.pending_preflight_plan = None;
        self.retry_plan = None;

        let inputs: Vec<_> = self
            .rows
            .iter()
            .filter(|r| r.included)
            .map(BatchRow::to_batch_input)
            .collect();

        if inputs.is_empty() {
            self.banner_error = Some("No checked files to print".to_string());
            cx.notify();
            return;
        }

        let printer = self.active_printer().clone();
        let prepare_opts = PrepareBatchOptions {
            ipp_timeout: DEFAULT_IPP_TIMEOUT,
            override_safety_caps: false,
            skip_preflight: false,
            office_cache: Some(self.deps.office_cache.clone()),
        };

        let plan = match prepare_batch(self.deps.runtime.as_ref(), &printer, &inputs, &prepare_opts)
        {
            Ok(plan) => plan,
            Err(err) => {
                self.banner_error = Some(err.to_string());
                cx.notify();
                return;
            }
        };

        if let Some(status) = plan.printer_status.clone() {
            self.printer_status = Some(status);
        }

        // Surface any newly skipped items (e.g. Office conversion failures or files deleted after drop)
        if !plan.skipped_items.is_empty() {
            let skipped_ids: Vec<String> = plan.skipped_items.iter().map(|s| s.id.clone()).collect();
            for skipped in &plan.skipped_items {
                if !self.skipped_items.iter().any(|s| s.id == skipped.id) {
                    self.skipped_items.push(skipped.clone());
                }
            }
            self.rows.retain(|r| !skipped_ids.contains(&r.id));
            for id in &skipped_ids {
                self.row_range_inputs.remove(id);
            }
        }

        if plan.items.is_empty() {
            self.banner_error = Some(
                "No printable files remained after preparation (see Skipped / Print manually)"
                    .to_string(),
            );
            cx.notify();
            return;
        }

        if plan.preflight_blocked && !override_preflight {
            let reason = plan
                .printer_status
                .as_ref()
                .map(|s| s.blocking_errors.join("; "))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Printer preflight reported blocking errors".to_string());
            self.pending_preflight_plan = Some(plan);
            self.banner_error = Some(format!("Preflight blocked: {reason}"));
            cx.notify();
            return;
        }

        self.execute_submit_plan(plan, override_preflight, false, cx);
    }

    /// Explicitly overrides a blocked IPP preflight check and submits the already-prepared plan.
    pub fn override_preflight_and_print(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.pending_preflight_plan.take() else {
            return;
        };
        self.execute_submit_plan(plan, true, false, cx);
    }

    /// Resubmits only the `Failed` and `Unsent` items from a halted batch without duplicating
    /// already-`Submitted` jobs.
    pub fn retry_remaining(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.retry_plan.take() else {
            return;
        };
        let override_preflight = plan.preflight_blocked;
        self.execute_submit_plan(plan, override_preflight, true, cx);
    }

    fn execute_submit_plan(
        &mut self,
        plan: BatchPlan,
        override_preflight: bool,
        merge_into_existing: bool,
        cx: &mut Context<Self>,
    ) {
        let submit_opts = SubmitBatchOptions { override_preflight };
        match submit_batch(self.deps.runtime.as_ref(), &plan, &submit_opts) {
            Ok(report) => {
                if !merge_into_existing {
                    for row in &mut self.rows {
                        row.outcome = None;
                    }
                }
                for outcome in &report.outcomes {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.id == outcome.id) {
                        row.outcome = Some(outcome.clone());
                    }
                }

                let next_retry = report.retry_plan(&plan);
                let submitted_count = report
                    .outcomes
                    .iter()
                    .filter(|o| o.status == BatchItemStatus::Submitted)
                    .count();
                let failed_count = report
                    .outcomes
                    .iter()
                    .filter(|o| o.status == BatchItemStatus::Failed)
                    .count();
                let unsent_count = report
                    .outcomes
                    .iter()
                    .filter(|o| o.status == BatchItemStatus::Unsent)
                    .count();

                if report.halted_on_error {
                    self.banner_error = Some(format!(
                        "Batch halted: {submitted_count} submitted, {failed_count} failed, {unsent_count} unsent. Use Retry Remaining to continue."
                    ));
                    self.banner_message = None;
                } else {
                    self.banner_error = None;
                    self.banner_message = Some(format!(
                        "Submitted {submitted_count} print job(s) to {}",
                        report.printer_name
                    ));
                }

                self.last_plan = Some(plan);
                self.last_report = Some(report);
                self.retry_plan = next_retry;
            }
            Err(err) => {
                self.banner_error = Some(err.to_string());
            }
        }
        cx.notify();
    }

    fn clear_stale_submission_state(&mut self) {
        self.pending_preflight_plan = None;
        self.retry_plan = None;
    }

    // -------------------------------------------------------------------------
    // Rendering Helpers
    // -------------------------------------------------------------------------

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let active_id = self.active_printer_id.clone();

        div()
            .w_full()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("Cubby Batch Printer"),
                    )
                    .child(
                        div().flex().items_center().gap_1().children(
                            self.printers.iter().enumerate().map(|(idx, printer)| {
                                let is_active = printer.id == active_id;
                                let pid = printer.id.clone();
                                let btn = Button::new(SharedString::from(format!(
                                    "printer-switch-{idx}"
                                )))
                                .xsmall()
                                .label(printer.name.clone())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.switch_printer(&pid, window, cx);
                                }));
                                if is_active {
                                    btn.primary()
                                } else {
                                    btn.ghost()
                                }
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("refresh-ipp-btn")
                            .small()
                            .ghost()
                            .label("Refresh Status")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_printer_status(cx);
                            })),
                    )
                    .child(
                        Button::new("toggle-setup-btn")
                            .small()
                            .label(if self.show_printer_setup {
                                "Close Setup"
                            } else {
                                "Printer Setup"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_printer_setup(window, cx);
                            })),
                    )
                    .child(
                        Button::new("add-files-btn")
                            .small()
                            .primary()
                            .label("Add Files…")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_file_picker(window, cx);
                            })),
                    ),
            )
    }

    fn render_telemetry_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let mut bar = div()
            .id("ipp-telemetry-bar")
            .w_full()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_2();

        if let Some(status) = &self.printer_status {
            let (state_label, state_tag) = if !status.reachable {
                ("Offline", Tag::danger().small())
            } else {
                match status.state {
                    PrinterState::Idle => ("Idle", Tag::success().small()),
                    PrinterState::Processing => ("Printing", Tag::info().small()),
                    PrinterState::Stopped => ("Stopped", Tag::danger().small()),
                    PrinterState::Unknown => ("Unknown", Tag::secondary().small()),
                }
            };

            let mut top_row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(state_tag.child(state_label))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("Queue: {} job(s)", status.queued_job_count)),
                );

            // Paper trays summary
            for tray in &status.input_trays {
                let pct = match (tray.level, tray.max_capacity) {
                    (Some(lvl), Some(max)) if lvl >= 0 && max > 0 => {
                        format!("{}%", ((lvl as f32 / max as f32) * 100.0).round() as i32)
                    }
                    (Some(lvl), _) if lvl >= 0 => format!("{lvl}"),
                    _ => "OK".to_string(),
                };
                top_row = top_row.child(
                    Tag::secondary()
                        .xsmall()
                        .child(format!("{}: {pct}", tray.name)),
                );
            }

            // Toner / marker bars (first 4 toner supplies)
            for (marker_idx, marker) in status.markers.iter().take(4).enumerate() {
                if let Some(level) = marker.level.filter(|l| *l >= 0) {
                    let pct = level.clamp(0, 100) as f32;
                    top_row = top_row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{}: {}%", marker.name, level)),
                            )
                            .child(
                                div().w(px(48.)).child(
                                    Progress::new(SharedString::from(format!(
                                        "marker-progress-{marker_idx}"
                                    )))
                                    .value(pct),
                                ),
                            ),
                    );
                }
            }

            bar = bar.child(top_row);

            if !status.blocking_errors.is_empty() {
                bar = bar.child(
                    div()
                        .id("ipp-blocking-banner")
                        .test_support()
                        .px_3()
                        .py_1()
                        .rounded(px(6.))
                        .bg(theme.danger.opacity(0.12))
                        .border_1()
                        .border_color(theme.danger)
                        .text_xs()
                        .text_color(theme.danger)
                        .child(format!("Blocked: {}", status.blocking_errors.join(" • "))),
                );
            }

            if !status.warnings.is_empty() {
                bar = bar.child(
                    div()
                        .id("ipp-warning-banner")
                        .test_support()
                        .px_3()
                        .py_1()
                        .rounded(px(6.))
                        .bg(theme.warning.opacity(0.12))
                        .border_1()
                        .border_color(theme.warning)
                        .text_xs()
                        .text_color(theme.warning)
                        .child(format!("Warnings: {}", status.warnings.join(" • "))),
                );
            }
        } else if let Some(err) = &self.status_error {
            bar = bar.child(
                div()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(format!("IPP status error: {err}")),
            );
        } else {
            bar = bar.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("No IPP status URI configured — preflight telemetry disabled for this printer."),
            );
        }

        bar
    }

    fn render_printer_setup_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let draft = &self.setup_draft;

        let mut panel = div()
            .id("printer-setup-panel")
            .test_support()
            .w_full()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.5))
            .flex()
            .flex_col()
            .gap_3();

        // Top row: Saved printers selector + Add New / Delete
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .child("Printer Setup (Shared Out-of-Vault Config)"),
                        )
                        .children(self.printers.iter().enumerate().map(|(idx, p)| {
                            let pid = p.id.clone();
                            let selected = p.id == draft.id;
                            let btn = Button::new(SharedString::from(format!(
                                "setup-select-printer-{idx}"
                            )))
                            .xsmall()
                            .label(if p.is_default {
                                format!("{} ★", p.name)
                            } else {
                                p.name.clone()
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.load_printer_into_draft(&pid, window, cx);
                            }));
                            if selected {
                                btn.primary()
                            } else {
                                btn.ghost()
                            }
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("setup-new-btn")
                                .xsmall()
                                .label("+ New Printer")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.start_new_printer_draft(window, cx);
                                })),
                        )
                        .child(
                            Button::new("setup-delete-btn")
                                .xsmall()
                                .danger()
                                .disabled(self.printers.len() <= 1)
                                .label("Delete")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.delete_setup_printer(window, cx);
                                })),
                        ),
                ),
        );

        // Form fields grid
        panel = panel.child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(labeled_input("Display Name", &self.setup_inputs.name, 200.))
                .child(labeled_input(
                    "CUPS Queue",
                    &self.setup_inputs.cups_queue,
                    220.,
                ))
                .child(labeled_input(
                    "Saved macOS Print Preset",
                    &self.setup_inputs.macos_preset,
                    200.,
                ))
                .child(labeled_input(
                    "IPP Telemetry URI (optional)",
                    &self.setup_inputs.ipp_uri,
                    240.,
                ))
                .child(labeled_input(
                    "Max Copies/Item",
                    &self.setup_inputs.max_copies,
                    110.,
                ))
                .child(labeled_input(
                    "Max Sheets/Batch",
                    &self.setup_inputs.max_sheets,
                    120.,
                )),
        );

        // Discovered CUPS queues chips
        if !self.discovered_queues.is_empty() {
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Detected CUPS queues:"),
                    )
                    .children(self.discovered_queues.iter().enumerate().map(|(idx, q)| {
                        let queue = q.clone();
                        Button::new(SharedString::from(format!("setup-queue-chip-{idx}")))
                            .xsmall()
                            .ghost()
                            .label(q.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_draft_queue(queue.clone(), window, cx);
                            }))
                    })),
            );
        }

        // Discovered macOS Print Presets chips
        if !self.discovered_presets.is_empty() {
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Saved macOS presets:"),
                    )
                    .child(
                        Button::new("setup-preset-none")
                            .xsmall()
                            .ghost()
                            .label("None")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.select_draft_preset(None, window, cx);
                            })),
                    )
                    .children(self.discovered_presets.iter().enumerate().map(|(idx, p)| {
                        let preset = p.clone();
                        Button::new(SharedString::from(format!("setup-preset-chip-{idx}")))
                            .xsmall()
                            .ghost()
                            .label(p.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_draft_preset(Some(preset.clone()), window, cx);
                            }))
                    })),
            );
        }

        // Dialect + Default + Test + Save actions
        let dialect_label = match draft.driver_dialect {
            DriverDialect::KonicaMinoltaC458 => "Dialect: Konica Minolta C458",
            DriverDialect::GenericCups => "Dialect: Generic CUPS",
        };
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("setup-dialect-btn")
                                .xsmall()
                                .label(dialect_label)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.update_setup_draft(
                                        |d| {
                                            d.driver_dialect = match d.driver_dialect {
                                                DriverDialect::KonicaMinoltaC458 => {
                                                    DriverDialect::GenericCups
                                                }
                                                DriverDialect::GenericCups => {
                                                    DriverDialect::KonicaMinoltaC458
                                                }
                                            };
                                        },
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Checkbox::new("setup-default-chk")
                                .checked(draft.is_default)
                                .label("Default printer")
                                .on_click(cx.listener(|this, checked: &bool, window, cx| {
                                    let is_def = *checked;
                                    this.update_setup_draft(
                                        |d| d.is_default = is_def,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("setup-test-btn")
                                .small()
                                .label("Test IPP Connection")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.test_setup_connection(cx);
                                })),
                        )
                        .child(
                            Button::new("setup-save-btn")
                                .small()
                                .primary()
                                .label("Save Printer")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Err(err) = this.save_setup_printer(cx) {
                                        this.banner_error = Some(err);
                                        cx.notify();
                                    }
                                })),
                        ),
                ),
        );

        if let Some(test_res) = &self.setup_test_status {
            let (msg, is_ok) = match test_res {
                Ok(status) if status.reachable && !status.is_blocked() => (
                    format!(
                        "Connected: {:?}, {} queued job(s), {} warning(s)",
                        status.state,
                        status.queued_job_count,
                        status.warnings.len()
                    ),
                    true,
                ),
                Ok(status) => (
                    format!("Printer reported issues: {}", status.blocking_errors.join("; ")),
                    false,
                ),
                Err(err) => (format!("Connection failed: {err}"), false),
            };
            panel = panel.child(
                div()
                    .id("setup-test-result")
                    .text_xs()
                    .text_color(if is_ok { theme.success } else { theme.danger })
                    .child(msg),
            );
        }

        panel
    }

    fn render_preset_chips_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .w_full()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(theme.muted_foreground)
                    .child("Quick Presets:"),
            )
            .children(self.local_presets.iter().enumerate().map(|(idx, preset)| {
                Button::new(SharedString::from(format!("preset-chip-{idx}")))
                    .xsmall()
                    .ghost()
                    .label(preset.name.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_local_preset(idx, window, cx);
                    }))
            }))
    }

    fn render_batch_table(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        if self.rows.is_empty() {
            return div()
                .id("empty-dropzone")
                .flex_1()
                .w_full()
                .p_8()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    div()
                        .text_base()
                        .font_medium()
                        .text_color(theme.foreground)
                        .child("Drop PDFs, images, or Office files from Finder"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Or click Add Files… in the header, or pass file paths on launch."),
                );
        }

        let row_count = self.rows.len();
        div()
            .id("batch-table")
            .flex_1()
            .w_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.rows.iter().enumerate().map(|(idx, row)| {
                let is_selected = self.selected_row_id.as_deref() == Some(row.id.as_str());
                let row_id = row.id.clone();

                let paper_label = match row.settings.paper_size {
                    PaperSize::A4 => "A4",
                    PaperSize::A3 => "A3",
                };
                let tray_label = match row.settings.paper_source {
                    PaperSource::Auto => "Auto Tray",
                    PaperSource::BypassTray => "Bypass Tray",
                };
                let color_label = match row.settings.color_mode {
                    ColorMode::Grayscale => "Grayscale",
                    ColorMode::Color => "Color",
                };
                let duplex_label = match row.settings.duplex_mode {
                    DuplexMode::OneSided => "1-Sided",
                    DuplexMode::TwoSidedLongEdge => "2-Sided Long",
                    DuplexMode::TwoSidedShortEdge => "2-Sided Short",
                };
                let scaling_label = match row.settings.scaling_mode {
                    ScalingMode::ActualSize => "Actual",
                    ScalingMode::FitToPage => "Fit",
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
                    .bg(if is_selected {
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

                // Row top: checkbox, filename, kind badge, sheet estimate, reorder/remove
                let mut header = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Checkbox::new(SharedString::from(format!("row-{idx}-include")))
                                    .checked(row.included)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_row_included(idx, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .text_color(theme.foreground)
                                    .child(row.label.clone()),
                            )
                            .child(Tag::secondary().xsmall().child(row.kind_badge()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!(
                                        "{}p • {} sheet(s)",
                                        row.base_page_count,
                                        row.estimated_sheets()
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-up")))
                                    .xsmall()
                                    .ghost()
                                    .disabled(idx == 0)
                                    .label("↑")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.move_row_up(idx, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-down")))
                                    .xsmall()
                                    .ghost()
                                    .disabled(idx + 1 >= row_count)
                                    .label("↓")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.move_row_down(idx, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-remove")))
                                    .xsmall()
                                    .ghost()
                                    .label("✕")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_row(idx, cx);
                                    })),
                            ),
                    );

                if let Some(outcome) = &row.outcome {
                    header = header.child(render_outcome_tag(outcome));
                }

                card = card.child(header);

                // Row controls: Paper, Tray, Copies, Color, Duplex, Page Range, Scaling
                let mut controls = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("row-{idx}-paper")))
                            .xsmall()
                            .label(paper_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_row_paper_size(idx, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("row-{idx}-tray")))
                            .xsmall()
                            .label(tray_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_row_paper_source(idx, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-copies-dec")))
                                    .xsmall()
                                    .ghost()
                                    .label("-")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.adjust_row_copies(idx, -1, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .px_1()
                                    .text_xs()
                                    .font_medium()
                                    .child(format!("{}x", row.settings.copies)),
                            )
                            .child(
                                Button::new(SharedString::from(format!("row-{idx}-copies-inc")))
                                    .xsmall()
                                    .ghost()
                                    .label("+")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.adjust_row_copies(idx, 1, cx);
                                    })),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("row-{idx}-color")))
                            .xsmall()
                            .label(color_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_row_color(idx, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("row-{idx}-duplex")))
                            .xsmall()
                            .label(duplex_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cycle_row_duplex(idx, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("row-{idx}-scaling")))
                            .xsmall()
                            .label(scaling_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_row_scaling(idx, cx);
                            })),
                    );

                if let Some((input_state, _)) = self.row_range_inputs.get(&row.id) {
                    controls = controls.child(div().w(px(110.)).child(Input::new(input_state).xsmall()));
                }

                card = card.child(controls);

                if let Some(err) = &row.page_range_error {
                    card = card.child(
                        div()
                            .text_xs()
                            .text_color(theme.danger)
                            .child(err.clone()),
                    );
                }

                card
            }))
    }

    fn render_skipped_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .id("skipped-section")
            .w_full()
            .px_4()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.warning.opacity(0.06))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(theme.warning)
                    .child(format!(
                        "Skipped / Print manually ({})",
                        self.skipped_items.len()
                    )),
            )
            .children(self.skipped_items.iter().enumerate().map(|(idx, item)| {
                div()
                    .id(SharedString::from(format!("skipped-row-{idx}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().font_medium().child(item.label.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(item.reason.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new(SharedString::from(format!("skipped-{idx}-open")))
                                    .xsmall()
                                    .disabled(!item.file_exists)
                                    .label("Open in Default App")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_skipped_in_default_app(idx, cx);
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!("skipped-{idx}-dismiss")))
                                    .xsmall()
                                    .ghost()
                                    .label("✕")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.dismiss_skipped_item(idx, cx);
                                    })),
                            ),
                    )
            }))
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let summary = self.summary();

        let mut footer = div()
            .w_full()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .flex()
            .flex_col()
            .gap_2();

        if let Some(err) = &self.banner_error {
            footer = footer.child(
                div()
                    .id("footer-error-banner")
                    .text_xs()
                    .text_color(theme.danger)
                    .child(err.clone()),
            );
        } else if let Some(msg) = &self.banner_message {
            footer = footer.child(
                div()
                    .id("footer-status-banner")
                    .text_xs()
                    .text_color(theme.success)
                    .child(msg.clone()),
            );
        }

        let mut actions = div().flex().items_center().gap_2();

        if self.pending_preflight_plan.is_some() {
            actions = actions.child(
                Button::new("override-preflight-btn")
                    .small()
                    .warning()
                    .label("Print Anyway (Override Preflight)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.override_preflight_and_print(cx);
                    })),
            );
        }

        if self.retry_plan.is_some() {
            actions = actions.child(
                Button::new("retry-remaining-btn")
                    .small()
                    .warning()
                    .label("Retry Remaining")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.retry_remaining(cx);
                    })),
            );
        }

        actions = actions.child(
            Button::new("print-batch-btn")
                .small()
                .primary()
                .disabled(summary.included_files == 0)
                .label(format!("Print Batch ({})", summary.included_files))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.print_batch(false, cx);
                })),
        );

        footer = footer.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("batch-summary-bar")
                        .text_xs()
                        .font_medium()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "{} file(s) • {} total copies • ~{} sheet(s)",
                            summary.included_files,
                            summary.total_copies,
                            summary.total_estimated_sheets
                        )),
                )
                .child(actions),
        );

        footer
    }
}

impl Render for PrintBatchApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        let mut root = div()
            .id("cubby-print-app-root")
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .flex()
            .flex_col()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.add_paths(paths.paths(), window, cx);
            }))
            .child(self.render_header(cx))
            .child(self.render_telemetry_bar(cx));

        if self.show_printer_setup {
            root = root.child(self.render_printer_setup_panel(cx));
        }

        root = root
            .child(self.render_preset_chips_bar(cx))
            .child(self.render_batch_table(cx));

        if !self.skipped_items.is_empty() {
            root = root.child(self.render_skipped_section(cx));
        }

        root.child(self.render_footer(cx))
    }
}

fn render_outcome_tag(outcome: &BatchItemOutcome) -> impl IntoElement {
    match outcome.status {
        BatchItemStatus::Submitted => {
            let label = match &outcome.cups_job_id {
                Some(id) => format!("Submitted ({id})"),
                None => "Submitted".to_string(),
            };
            Tag::success().xsmall().child(label)
        }
        BatchItemStatus::Failed => {
            let label = match &outcome.error {
                Some(err) => format!("Failed: {err}"),
                None => "Failed".to_string(),
            };
            Tag::danger().xsmall().child(label)
        }
        BatchItemStatus::Unsent => Tag::warning().xsmall().child("Unsent"),
    }
}

fn labeled_input(label: &'static str, state: &Entity<InputState>, width: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().font_medium().child(label))
        .child(Input::new(state).xsmall())
}

fn build_setup_inputs(
    draft: &PrinterSetupDraft,
    window: &mut Window,
    cx: &mut Context<PrintBatchApp>,
) -> SetupInputs {
    let name = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Printer display name")
            .default_value(draft.name.clone())
    });
    let cups_queue = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("KONICA_MINOLTA_bizhub_C458")
            .default_value(draft.cups_queue.clone())
    });
    let ipp_uri = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("http://192.168.48.255:631/ipp")
            .default_value(draft.ipp_uri.clone())
    });
    let macos_preset = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Saved macOS Print Preset")
            .default_value(draft.macos_preset_name.clone())
    });
    let max_copies = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("100")
            .default_value(draft.max_copies_per_item.to_string())
    });
    let max_sheets = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("500")
            .default_value(draft.max_total_sheets_per_batch.to_string())
    });

    let mut subs = Vec::new();
    subs.push(cx.subscribe(&name, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            this.setup_draft.name = input.read(cx).value().to_string();
        }
    }));
    subs.push(cx.subscribe(&cups_queue, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            this.setup_draft.cups_queue = input.read(cx).value().to_string();
            this.refresh_presets_for_draft_queue(cx);
        }
    }));
    subs.push(cx.subscribe(&ipp_uri, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            this.setup_draft.ipp_uri = input.read(cx).value().to_string();
        }
    }));
    subs.push(cx.subscribe(&macos_preset, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            this.setup_draft.macos_preset_name = input.read(cx).value().to_string();
        }
    }));
    subs.push(cx.subscribe(&max_copies, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let raw = input.read(cx).value().trim().to_string();
            match raw.parse::<u16>() {
                Ok(val) if (1..=999).contains(&val) => {
                    this.setup_draft.max_copies_per_item = val;
                    this.banner_error = None;
                }
                _ => {
                    this.banner_error = Some(
                        "Max copies per item must be a whole number between 1 and 999.".to_string(),
                    );
                }
            }
            cx.notify();
        }
    }));
    subs.push(cx.subscribe(&max_sheets, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let raw = input.read(cx).value().trim().to_string();
            match raw.parse::<u32>() {
                Ok(val) if val >= 1 => {
                    this.setup_draft.max_total_sheets_per_batch = val;
                    this.banner_error = None;
                }
                _ => {
                    this.banner_error = Some(
                        "Max total sheets per batch must be a positive whole number.".to_string(),
                    );
                }
            }
            cx.notify();
        }
    }));

    SetupInputs {
        name,
        cups_queue,
        ipp_uri,
        macos_preset,
        max_copies,
        max_sheets,
        _subscriptions: subs,
    }
}
