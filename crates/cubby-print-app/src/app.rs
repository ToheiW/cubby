use crate::opener::{FileOpener, MacOsFileOpener};
use crate::presets::{LocalPrintPreset, LocalPrintPresetStore};
use crate::setup::{build_setup_inputs, SetupInputs};
use crate::state::{compute_batch_summary, BatchRow, BatchSummary, PrinterSetupDraft};
use cubby_print::{
    BatchPlan, BatchSubmitReport, ColorMode, LocalPrinterConfigStore, MacOsPresetInfo,
    MacOsPrintRuntime, OfficePdfCache, PrintRuntime, PrinterConfig, PrinterPreflightDiagnostics,
    PrinterStatus, SkippedBatchItem,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::{
    div, px, App, AppContext as _, Context, Entity, ExternalPaths, FocusHandle,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

gpui_kit::actions!(
    cubby_print,
    [
        AddFiles,
        PrintBatch,
        RefreshStatus,
        ToggleSetup,
        SaveSetup,
        SelectPrevRow,
        SelectNextRow,
        RemoveSelectedRow,
        ClosePanel
    ]
);

/// Registers global keyboard shortcuts for the Cubby Print workspace.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-o", AddFiles, Some("CubbyPrintWorkspace")),
        KeyBinding::new("cmd-p", PrintBatch, Some("CubbyPrintWorkspace")),
        KeyBinding::new("cmd-r", RefreshStatus, Some("CubbyPrintWorkspace")),
        KeyBinding::new("cmd-,", ToggleSetup, Some("CubbyPrintWorkspace")),
        KeyBinding::new("cmd-s", SaveSetup, Some("CubbyPrintWorkspace")),
        KeyBinding::new("up", SelectPrevRow, Some("CubbyPrintWorkspace")),
        KeyBinding::new("down", SelectNextRow, Some("CubbyPrintWorkspace")),
        KeyBinding::new("backspace", RemoveSelectedRow, Some("CubbyPrintWorkspace")),
        KeyBinding::new("escape", ClosePanel, Some("CubbyPrintWorkspace")),
    ]);
}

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
    /// When true (production), IPP queries, Office conversion, discovery, and CUPS submission run
    /// on the background executor so the UI never freezes. Headless UI tests can set false for
    /// synchronous deterministic assertions or true to test async loading states.
    pub run_io_async: bool,
}

impl PrintAppDeps {
    pub fn production() -> Self {
        Self {
            runtime: Arc::new(MacOsPrintRuntime),
            printer_store: LocalPrinterConfigStore::default_location(),
            preset_store: LocalPrintPresetStore::default_location(),
            office_cache: OfficePdfCache::default_location(),
            file_opener: Arc::new(MacOsFileOpener),
            run_io_async: true,
        }
    }
}

/// Standalone `gpui` + `gpui-kit` batch-printing desktop application view.
pub struct PrintBatchApp {
    pub(crate) deps: PrintAppDeps,
    focus_handle: FocusHandle,
    pub(crate) printers: Vec<PrinterConfig>,
    pub(crate) active_printer_id: String,
    pub(crate) printer_status: Option<PrinterStatus>,
    pub(crate) active_preflight: Option<PrinterPreflightDiagnostics>,
    pub(crate) status_error: Option<String>,
    pub(crate) telemetry_expanded: bool,
    pub(crate) is_refreshing_status: bool,
    pub(crate) status_refresh_seq: u64,
    pub(crate) submitting_phase: Option<String>,
    pub(crate) local_presets: Vec<LocalPrintPreset>,
    pub(crate) apply_profile_to_all: bool,
    pub(crate) show_save_profile_input: bool,
    pub(crate) save_profile_input: Entity<InputState>,
    _save_profile_sub: Subscription,
    pub(crate) rows: Vec<BatchRow>,
    pub(crate) row_range_inputs: HashMap<String, (Entity<InputState>, Subscription)>,
    pub(crate) row_copies_inputs: HashMap<String, (Entity<InputState>, Subscription)>,
    pub(crate) syncing_row_inputs: bool,
    pub(crate) selected_row_id: Option<String>,
    pub(crate) last_removed_row: Option<(usize, BatchRow)>,
    pub(crate) skipped_items: Vec<SkippedBatchItem>,
    pub(crate) last_plan: Option<BatchPlan>,
    pub(crate) last_report: Option<BatchSubmitReport>,
    pub(crate) pending_preflight_plan: Option<BatchPlan>,
    pub(crate) pending_safety_cap_override: bool,
    pub(crate) retry_plan: Option<BatchPlan>,
    pub(crate) banner_message: Option<String>,
    pub(crate) banner_error: Option<String>,
    pub(crate) show_printer_setup: bool,
    pub(crate) show_setup_advanced: bool,
    pub(crate) setup_draft: PrinterSetupDraft,
    pub(crate) setup_inputs: SetupInputs,
    pub(crate) discovered_queues: Vec<String>,
    pub(crate) discovered_presets: Vec<String>,
    pub(crate) discovered_presets_info: Vec<MacOsPresetInfo>,
    pub(crate) is_discovering_setup: bool,
    pub(crate) setup_discovery_seq: u64,
    pub(crate) setup_presets_seq: u64,
    pub(crate) setup_test_status: Option<Result<PrinterStatus, String>>,
    pub(crate) is_testing_setup_ipp: bool,
    pub(crate) setup_test_seq: u64,
    pub(crate) confirm_delete_printer_id: Option<String>,
    pub(crate) setup_feedback: Option<Result<String, String>>,
    pub(crate) next_row_seq: usize,
    pub(crate) default_grayscale: bool,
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
                startup_errors.push(format!("Failed to load print profiles: {err}"));
                LocalPrintPreset::built_in_defaults()
            }
        };
        let initial_banner_error = if startup_errors.is_empty() {
            None
        } else {
            Some(startup_errors.join(" | "))
        };

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let save_profile_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Profile name…"));
        let save_profile_sub = cx.subscribe_in(
            &save_profile_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save_profile_from_input(window, cx);
                }
            },
        );

        let setup_draft = PrinterSetupDraft::from_config(&active_printer);
        let setup_inputs = build_setup_inputs(&setup_draft, window, cx);

        let mut app = Self {
            deps,
            focus_handle,
            printers,
            active_printer_id,
            printer_status: None,
            active_preflight: None,
            status_error: None,
            telemetry_expanded: false,
            is_refreshing_status: false,
            status_refresh_seq: 0,
            submitting_phase: None,
            local_presets,
            apply_profile_to_all: false,
            show_save_profile_input: false,
            save_profile_input,
            _save_profile_sub: save_profile_sub,
            rows: Vec::new(),
            row_range_inputs: HashMap::new(),
            row_copies_inputs: HashMap::new(),
            syncing_row_inputs: false,
            selected_row_id: None,
            last_removed_row: None,
            skipped_items: Vec::new(),
            last_plan: None,
            last_report: None,
            pending_preflight_plan: None,
            pending_safety_cap_override: false,
            retry_plan: None,
            banner_message: None,
            banner_error: initial_banner_error,
            show_printer_setup: false,
            show_setup_advanced: setup_draft.has_non_default_advanced(),
            setup_draft,
            setup_inputs,
            discovered_queues: Vec::new(),
            discovered_presets: Vec::new(),
            discovered_presets_info: Vec::new(),
            is_discovering_setup: false,
            setup_discovery_seq: 0,
            setup_presets_seq: 0,
            setup_test_status: None,
            is_testing_setup_ipp: false,
            setup_test_seq: 0,
            confirm_delete_printer_id: None,
            setup_feedback: None,
            next_row_seq: 1,
            default_grayscale: false,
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

    pub fn active_preflight(&self) -> Option<&PrinterPreflightDiagnostics> {
        self.active_preflight.as_ref()
    }

    pub fn discovered_presets_info(&self) -> &[MacOsPresetInfo] {
        &self.discovered_presets_info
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

    pub fn has_pending_safety_cap_override(&self) -> bool {
        self.pending_safety_cap_override
    }

    pub fn has_retry_remaining(&self) -> bool {
        self.retry_plan.is_some()
    }

    pub fn is_refreshing_status(&self) -> bool {
        self.is_refreshing_status
    }

    pub fn submitting_phase(&self) -> Option<&str> {
        self.submitting_phase.as_deref()
    }

    pub fn is_busy(&self) -> bool {
        self.submitting_phase.is_some()
    }

    pub fn has_invalid_page_ranges(&self) -> bool {
        self.rows
            .iter()
            .any(|r| r.included && r.page_range_error.is_some())
    }

    pub fn has_invalid_copies(&self) -> bool {
        self.rows
            .iter()
            .any(|r| r.included && r.copies_error.is_some())
    }

    pub fn has_invalid_row_inputs(&self) -> bool {
        self.has_invalid_page_ranges() || self.has_invalid_copies()
    }

    pub fn apply_profile_to_all(&self) -> bool {
        self.apply_profile_to_all
    }

    pub fn selected_row_id(&self) -> Option<&str> {
        self.selected_row_id.as_deref()
    }

    pub fn can_undo_remove(&self) -> bool {
        self.last_removed_row.is_some()
    }

    pub fn banner_error(&self) -> Option<&str> {
        self.banner_error.as_deref()
    }

    pub fn banner_message(&self) -> Option<&str> {
        self.banner_message.as_deref()
    }

    /// Returns whether the batch-level Grayscale toggle is currently checked.
    pub fn is_batch_grayscale(&self) -> bool {
        if self.rows.is_empty() {
            self.default_grayscale
        } else {
            self.rows
                .iter()
                .all(|row| row.settings.color_mode == ColorMode::Grayscale)
        }
    }

    /// Returns whether newly added files will default to Grayscale.
    pub fn default_grayscale(&self) -> bool {
        self.default_grayscale
    }

    // -------------------------------------------------------------------------
    // Top-Level Workspace Coordination
    // -------------------------------------------------------------------------

    pub fn switch_printer(&mut self, printer_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        if let Some(printer) = self.printers.iter().find(|p| p.id == printer_id).cloned() {
            self.active_printer_id = printer.id.clone();
            self.reset_setup_draft(PrinterSetupDraft::from_config(&printer), window, cx);
            if self.show_printer_setup {
                self.refresh_presets_for_draft_queue(cx);
            }
            self.clear_stale_submission_state();
            self.refresh_printer_status(cx);
            cx.notify();
        }
    }

    pub fn handle_close_panel(&mut self, cx: &mut Context<Self>) {
        if self.show_save_profile_input {
            self.show_save_profile_input = false;
            cx.notify();
        } else if self.show_printer_setup {
            if self.confirm_delete_printer_id.is_some() {
                self.confirm_delete_printer_id = None;
                cx.notify();
            } else {
                self.show_printer_setup = false;
                self.setup_feedback = None;
                self.cancel_setup_ipp_test();
                cx.notify();
            }
        } else if self.banner_error.is_some() || self.banner_message.is_some() {
            self.banner_error = None;
            self.banner_message = None;
            self.last_removed_row = None;
            cx.notify();
        }
    }

    pub fn dismiss_banners(&mut self, cx: &mut Context<Self>) {
        self.banner_error = None;
        self.banner_message = None;
        self.last_removed_row = None;
        cx.notify();
    }

    pub(crate) fn open_printer_setup_if_closed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        if !self.show_printer_setup {
            self.toggle_printer_setup(window, cx);
        }
        self.show_setup_advanced = true;
        cx.notify();
    }

    // -------------------------------------------------------------------------
    // Header Rendering
    // -------------------------------------------------------------------------

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let active_id = self.active_printer_id.clone();
        let is_busy = self.is_busy();

        div()
            .flex_shrink_0()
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
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_base()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("Cubby Print"),
                    )
                    .child(
                        div().flex().flex_wrap().items_center().gap_1().min_w_0().children(
                            self.printers.iter().enumerate().map(|(idx, printer)| {
                                let is_active = printer.id == active_id;
                                let pid = printer.id.clone();
                                let tooltip_text = format!(
                                    "{} (CUPS queue: {})",
                                    printer.name, printer.cups_queue
                                );
                                let btn = Button::new(SharedString::from(format!(
                                    "printer-switch-{idx}"
                                )))
                                .xsmall()
                                .disabled(is_busy)
                                .max_w(px(180.))
                                .label(printer.name.clone())
                                .tooltip(tooltip_text)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.switch_printer(&pid, window, cx);
                                }));
                                if is_active {
                                    btn.info().outline()
                                } else {
                                    btn.ghost()
                                }
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("refresh-ipp-btn")
                            .small()
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .loading(self.is_refreshing_status)
                            .disabled(self.is_refreshing_status || is_busy)
                            .label("Refresh")
                            .tooltip("Refresh live printer status (⌘R)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_printer_status(cx);
                            })),
                    )
                    .child({
                        let btn = Button::new("toggle-setup-btn")
                            .small()
                            .disabled(is_busy)
                            .icon(IconName::Settings)
                            .label(if self.show_printer_setup {
                                "Close Setup"
                            } else {
                                "Printer Setup"
                            })
                            .tooltip("Configure printers and safety limits (⌘,)")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_printer_setup(window, cx);
                            }));
                        if self.show_printer_setup {
                            btn.info().outline()
                        } else {
                            btn
                        }
                    })
                    .child(
                        Button::new("add-files-btn")
                            .small()
                            .disabled(is_busy)
                            .icon(IconName::Plus)
                            .label("Add Files…")
                            .tooltip("Add files to batch (⌘O)")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_file_picker(window, cx);
                            })),
                    ),
            )
    }
}

impl Render for PrintBatchApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let drop_bg = theme.primary.opacity(0.06);
        let drop_border = theme.primary;

        let mut root = div()
            .id("cubby-print-app-root")
            .key_context("CubbyPrintWorkspace")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &AddFiles, window, cx| {
                if !this.show_printer_setup && !this.is_busy() {
                    this.open_file_picker(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PrintBatch, _, cx| {
                if !this.show_printer_setup && !this.is_busy() {
                    this.print_batch(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &RefreshStatus, _, cx| {
                if !this.is_busy() {
                    this.refresh_printer_status(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSetup, window, cx| {
                if !this.is_busy() {
                    this.toggle_printer_setup(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SaveSetup, window, cx| {
                if this.show_printer_setup {
                    let _ = this.save_setup_printer_in_window(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectPrevRow, _, cx| {
                if !this.show_printer_setup {
                    this.select_prev_row(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectNextRow, _, cx| {
                if !this.show_printer_setup {
                    this.select_next_row(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &RemoveSelectedRow, _, cx| {
                if !this.show_printer_setup && !this.is_busy() {
                    this.remove_selected_row(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ClosePanel, _, cx| {
                this.handle_close_panel(cx);
            }))
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.bg(drop_bg).border_2().border_color(drop_border)
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if !this.is_busy() {
                    this.add_paths(paths.paths(), window, cx);
                }
            }))
            .child(self.render_header(cx))
            .child(self.render_telemetry_bar(cx));

        if self.show_printer_setup {
            return root.child(self.render_printer_setup_panel(cx));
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
