use crate::app::PrintBatchApp;
use crate::formatting::{plural, printer_state_label};
use crate::state::{PrinterSetupDraft, SetupFieldErrors};
use cubby_print::{
    list_macos_presets_with_auth, query_printer_status, validate_ipp_uri, DriverDialect,
    MacOsPresetInfo, PresetAuthInspection, PresetAuthStatus, PrinterConfig, PrinterStatus,
    DEFAULT_IPP_TIMEOUT,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    tag::Tag,
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::{
    div, px, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Styled as _, Subscription, TestSupportExt as _, Window,
};
use std::sync::Arc;

/// Input entities for the built-in Printer Setup panel.
pub(crate) struct SetupInputs {
    pub(crate) name: Entity<InputState>,
    pub(crate) cups_queue: Entity<InputState>,
    pub(crate) ipp_uri: Entity<InputState>,
    pub(crate) macos_preset: Entity<InputState>,
    pub(crate) max_copies: Entity<InputState>,
    pub(crate) max_sheets: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

pub(crate) fn build_setup_inputs(
    draft: &PrinterSetupDraft,
    window: &mut Window,
    cx: &mut Context<PrintBatchApp>,
) -> SetupInputs {
    let name = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("e.g. Staff Room Copier")
            .default_value(draft.name.clone())
    });
    let cups_queue = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("e.g. KONICA_MINOLTA_bizhub_C458")
            .default_value(draft.cups_queue.clone())
    });
    let ipp_uri = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("http://192.168.1.50:631/ipp")
            .default_value(draft.ipp_uri.clone())
    });
    let macos_preset = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Optional saved print dialog setting")
            .default_value(draft.macos_preset_name.clone())
    });
    let max_copies = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("100")
            .default_value(draft.max_copies_raw.clone())
    });
    let max_sheets = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("500")
            .default_value(draft.max_sheets_raw.clone())
    });

    let mut subs = Vec::new();
    subs.push(cx.subscribe(&name, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let value = input.read(cx).value().to_string();
            if this.setup_draft.name != value {
                this.setup_draft.name = value;
                this.setup_feedback = None;
                cx.notify();
            }
        }
    }));
    subs.push(cx.subscribe(&cups_queue, |this, input, event: &InputEvent, cx| match event {
        InputEvent::Change => {
            let value = input.read(cx).value().to_string();
            if this.setup_draft.cups_queue != value {
                this.setup_draft.cups_queue = value;
                this.setup_feedback = None;
                cx.notify();
            }
        }
        InputEvent::Blur | InputEvent::PressEnter { .. } => {
            this.refresh_presets_for_draft_queue(cx);
        }
        InputEvent::Focus => {}
    }));
    subs.push(cx.subscribe(&ipp_uri, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let value = input.read(cx).value().to_string();
            if this.setup_draft.ipp_uri != value {
                this.setup_draft.ipp_uri = value;
                this.setup_feedback = None;
                this.cancel_setup_ipp_test();
                cx.notify();
            }
        }
    }));
    subs.push(cx.subscribe(&macos_preset, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let value = input.read(cx).value().to_string();
            if this.setup_draft.macos_preset_name != value {
                this.setup_draft.macos_preset_name = value;
                this.setup_feedback = None;
                cx.notify();
            }
        }
    }));
    subs.push(cx.subscribe(&max_copies, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let raw = input.read(cx).value().to_string();
            if this.setup_draft.max_copies_raw != raw {
                this.setup_draft.max_copies_raw = raw;
                this.setup_feedback = None;
                cx.notify();
            }
        }
    }));
    subs.push(cx.subscribe(&max_sheets, |this, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            let raw = input.read(cx).value().to_string();
            if this.setup_draft.max_sheets_raw != raw {
                this.setup_draft.max_sheets_raw = raw;
                this.setup_feedback = None;
                cx.notify();
            }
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

impl PrintBatchApp {
    // -------------------------------------------------------------------------
    // Printer Setup Inspection Accessors
    // -------------------------------------------------------------------------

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

    pub fn setup_field_errors(&self) -> SetupFieldErrors {
        self.setup_draft.validate()
    }

    pub fn is_editing_saved_printer(&self) -> bool {
        self.printers.iter().any(|p| p.id == self.setup_draft.id)
    }

    pub fn is_setup_draft_dirty(&self) -> bool {
        match self.printers.iter().find(|p| p.id == self.setup_draft.id) {
            Some(saved) => PrinterSetupDraft::from_config(saved) != self.setup_draft,
            None => true,
        }
    }

    pub fn is_confirming_delete_printer(&self) -> bool {
        self.confirm_delete_printer_id.as_deref() == Some(self.setup_draft.id.as_str())
    }

    pub fn is_testing_setup_ipp(&self) -> bool {
        self.is_testing_setup_ipp
    }

    pub fn is_discovering_setup(&self) -> bool {
        self.is_discovering_setup
    }

    pub fn setup_feedback(&self) -> Option<&Result<String, String>> {
        self.setup_feedback.as_ref()
    }

    pub fn is_setup_advanced_expanded(&self) -> bool {
        self.show_setup_advanced || self.setup_draft.validate().has_advanced_error()
    }

    fn is_editing_sole_default_printer(&self) -> bool {
        self.printers
            .iter()
            .find(|p| p.id == self.setup_draft.id)
            .is_some_and(|p| p.is_default)
    }

    // -------------------------------------------------------------------------
    // Shared Setup Draft & IPP Test Helpers
    // -------------------------------------------------------------------------

    pub(crate) fn cancel_setup_ipp_test(&mut self) {
        self.setup_test_status = None;
        self.is_testing_setup_ipp = false;
        self.setup_test_seq = self.setup_test_seq.wrapping_add(1);
    }

    pub(crate) fn reset_setup_draft(
        &mut self,
        draft: PrinterSetupDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.setup_draft = draft;
        self.show_setup_advanced = self.setup_draft.has_non_default_advanced();
        self.confirm_delete_printer_id = None;
        self.setup_feedback = None;
        self.cancel_setup_ipp_test();
        self.sync_setup_inputs_from_draft(window, cx);
    }

    // -------------------------------------------------------------------------
    // Printer Setup Actions & State Management
    // -------------------------------------------------------------------------

    pub fn toggle_printer_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.show_printer_setup = !self.show_printer_setup;
        if self.show_printer_setup {
            let active = self.active_printer().clone();
            self.reset_setup_draft(PrinterSetupDraft::from_config(&active), window, cx);
            self.refresh_setup_discovery(cx);
        } else {
            self.confirm_delete_printer_id = None;
            self.setup_feedback = None;
            self.cancel_setup_ipp_test();
        }
        cx.notify();
    }

    pub fn refresh_setup_discovery(&mut self, cx: &mut Context<Self>) {
        self.setup_discovery_seq = self.setup_discovery_seq.wrapping_add(1);
        let seq = self.setup_discovery_seq;

        if !self.deps.run_io_async {
            match self.deps.runtime.list_cups_queues() {
                Ok(queues) => {
                    self.discovered_queues = queues;
                }
                Err(err) => {
                    self.discovered_queues.clear();
                    self.setup_feedback =
                        Some(Err(format!("Could not scan printers on this Mac: {err}")));
                }
            }
            self.is_discovering_setup = false;
            self.refresh_presets_for_draft_queue(cx);
            return;
        }

        let runtime = Arc::clone(&self.deps.runtime);
        self.is_discovering_setup = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { runtime.list_cups_queues() })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.setup_discovery_seq == seq {
                    match result {
                        Ok(queues) => {
                            app.discovered_queues = queues;
                        }
                        Err(err) => {
                            app.discovered_queues.clear();
                            app.setup_feedback =
                                Some(Err(format!("Could not scan printers on this Mac: {err}")));
                        }
                    }
                    app.is_discovering_setup = false;
                    cx.notify();
                }
            });
        })
        .detach();

        self.refresh_presets_for_draft_queue(cx);
    }

    pub fn refresh_presets_for_draft_queue(&mut self, cx: &mut Context<Self>) {
        self.setup_presets_seq = self.setup_presets_seq.wrapping_add(1);
        let seq = self.setup_presets_seq;
        let queue = self.setup_draft.cups_queue.trim().to_string();

        if queue.is_empty() {
            self.discovered_presets.clear();
            self.discovered_presets_info.clear();
            cx.notify();
            return;
        }

        if !self.deps.run_io_async {
            match list_macos_presets_with_auth(self.deps.runtime.as_ref(), &queue) {
                Ok(presets) => {
                    self.discovered_presets = presets.iter().map(|p| p.name.clone()).collect();
                    self.discovered_presets_info = presets;
                }
                Err(err) => {
                    self.discovered_presets.clear();
                    self.discovered_presets_info.clear();
                    self.setup_feedback = Some(Err(format!(
                        "Could not read macOS print dialog settings: {err}"
                    )));
                }
            }
            cx.notify();
            return;
        }

        let runtime = Arc::clone(&self.deps.runtime);
        let queue_for_bg = queue.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    list_macos_presets_with_auth(runtime.as_ref(), &queue_for_bg)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.setup_presets_seq == seq && app.setup_draft.cups_queue.trim() == queue {
                    match result {
                        Ok(presets) => {
                            app.discovered_presets =
                                presets.iter().map(|p| p.name.clone()).collect();
                            app.discovered_presets_info = presets;
                        }
                        Err(err) => {
                            app.discovered_presets.clear();
                            app.discovered_presets_info.clear();
                            app.setup_feedback = Some(Err(format!(
                                "Could not read macOS print dialog settings: {err}"
                            )));
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn start_new_printer_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_setup_draft(PrinterSetupDraft::new_blank(), window, cx);
        self.setup_presets_seq = self.setup_presets_seq.wrapping_add(1);
        self.discovered_presets.clear();
        self.discovered_presets_info.clear();
        cx.notify();
    }

    pub fn load_printer_into_draft(
        &mut self,
        printer_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(printer) = self.printers.iter().find(|p| p.id == printer_id).cloned() {
            self.reset_setup_draft(PrinterSetupDraft::from_config(&printer), window, cx);
            self.refresh_presets_for_draft_queue(cx);
            cx.notify();
        }
    }

    pub fn discard_setup_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(saved) = self
            .printers
            .iter()
            .find(|p| p.id == self.setup_draft.id)
            .cloned()
        {
            if PrinterSetupDraft::from_config(&saved) != self.setup_draft {
                self.reset_setup_draft(PrinterSetupDraft::from_config(&saved), window, cx);
                self.refresh_presets_for_draft_queue(cx);
            } else {
                self.confirm_delete_printer_id = None;
                self.setup_feedback = None;
                self.cancel_setup_ipp_test();
                self.show_printer_setup = false;
            }
        } else {
            let active = self.active_printer().clone();
            self.reset_setup_draft(PrinterSetupDraft::from_config(&active), window, cx);
            self.refresh_presets_for_draft_queue(cx);
        }
        cx.notify();
    }

    pub fn select_draft_queue(&mut self, queue: String, window: &mut Window, cx: &mut Context<Self>) {
        self.setup_draft.cups_queue = queue.clone();
        if self.setup_draft.name.trim().is_empty() {
            self.setup_draft.name = queue.replace('_', " ");
        }
        self.setup_feedback = None;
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
        self.setup_feedback = None;
        self.sync_setup_inputs_from_draft(window, cx);
        cx.notify();
    }

    pub fn update_setup_draft(
        &mut self,
        updater: impl FnOnce(&mut PrinterSetupDraft),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev_queue = self.setup_draft.cups_queue.clone();
        let prev_ipp_uri = self.setup_draft.ipp_uri.clone();

        updater(&mut self.setup_draft);

        self.setup_feedback = None;
        if self.setup_draft.ipp_uri != prev_ipp_uri {
            self.cancel_setup_ipp_test();
        }
        if self.setup_draft.validate().has_advanced_error() {
            self.show_setup_advanced = true;
        }
        self.sync_setup_inputs_from_draft(window, cx);
        if self.setup_draft.cups_queue != prev_queue {
            self.refresh_presets_for_draft_queue(cx);
        }
        cx.notify();
    }

    pub fn test_setup_connection(&mut self, cx: &mut Context<Self>) {
        let ipp_uri = self.setup_draft.ipp_uri.trim().to_string();
        if ipp_uri.is_empty() {
            self.setup_test_status =
                Some(Err("Enter a Printer Status Address to test.".to_string()));
            cx.notify();
            return;
        }
        if let Err(err) = validate_ipp_uri(&ipp_uri) {
            let msg = err.to_string();
            let clean = msg.strip_prefix("IPP error: ").unwrap_or(&msg).to_string();
            self.setup_test_status = Some(Err(clean));
            cx.notify();
            return;
        }

        let probe_name = if !self.setup_draft.name.trim().is_empty() {
            self.setup_draft.name.trim().to_string()
        } else if !self.setup_draft.cups_queue.trim().is_empty() {
            self.setup_draft.cups_queue.trim().to_string()
        } else {
            "Printer".to_string()
        };
        let probe_config = PrinterConfig {
            id: self.setup_draft.id.clone(),
            name: probe_name,
            cups_queue: self.setup_draft.cups_queue.trim().to_string(),
            ipp_uri: Some(ipp_uri),
            macos_preset_name: None,
            driver_dialect: self.setup_draft.driver_dialect,
            is_default: self.setup_draft.is_default,
            max_copies_per_item: self.setup_draft.max_copies_per_item(),
            max_total_sheets_per_batch: self.setup_draft.max_total_sheets_per_batch(),
        };

        self.setup_test_seq = self.setup_test_seq.wrapping_add(1);
        let seq = self.setup_test_seq;

        if !self.deps.run_io_async {
            self.is_testing_setup_ipp = false;
            self.setup_test_status = Some(
                query_printer_status(
                    self.deps.runtime.as_ref(),
                    &probe_config,
                    DEFAULT_IPP_TIMEOUT,
                )
                .map_err(|e| e.to_string()),
            );
            cx.notify();
            return;
        }

        let runtime = Arc::clone(&self.deps.runtime);
        self.is_testing_setup_ipp = true;
        self.setup_test_status = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    query_printer_status(runtime.as_ref(), &probe_config, DEFAULT_IPP_TIMEOUT)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.setup_test_seq == seq {
                    app.is_testing_setup_ipp = false;
                    app.setup_test_status = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn save_setup_printer(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let config = match self.setup_draft.to_config() {
            Ok(c) => c,
            Err(err) => {
                if self.setup_draft.validate().has_advanced_error() {
                    self.show_setup_advanced = true;
                }
                self.setup_feedback = Some(Err(err.clone()));
                cx.notify();
                return Err(err);
            }
        };

        let existing_printer = self.printers.iter().find(|p| p.id == config.id);
        let was_new_printer = existing_printer.is_none();
        let was_already_default = existing_printer.is_some_and(|p| p.is_default);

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

        let saved = match self.deps.printer_store.save(&updated) {
            Ok(saved) => saved,
            Err(err) => {
                let msg = err.to_string();
                self.setup_feedback = Some(Err(msg.clone()));
                cx.notify();
                return Err(msg);
            }
        };

        self.printers = saved;
        if let Some(saved_printer) = self.printers.iter().find(|p| p.id == config.id).cloned() {
            self.setup_draft = PrinterSetupDraft::from_config(&saved_printer);
        }

        let active_missing = !self.printers.iter().any(|p| p.id == self.active_printer_id);
        if was_new_printer || (config.is_default && !was_already_default) || active_missing {
            self.active_printer_id = config.id.clone();
        }

        self.confirm_delete_printer_id = None;
        let saved_name = self.setup_draft.name.clone();
        self.setup_feedback = Some(Ok(format!("Saved '{saved_name}'")));

        if self.active_printer_id == config.id {
            self.refresh_printer_status(cx);
        }
        cx.notify();
        Ok(())
    }

    pub fn save_setup_printer_in_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.save_setup_printer(cx)?;
        self.sync_setup_inputs_from_draft(window, cx);
        Ok(())
    }

    pub fn request_delete_setup_printer(&mut self, cx: &mut Context<Self>) {
        if !self.is_editing_saved_printer() {
            self.setup_feedback = Some(Err("Save this printer before deleting.".to_string()));
            cx.notify();
            return;
        }
        if self.printers.len() <= 1 {
            self.setup_feedback = Some(Err(
                "At least one printer configuration must remain.".to_string(),
            ));
            cx.notify();
            return;
        }
        self.setup_feedback = None;
        self.confirm_delete_printer_id = Some(self.setup_draft.id.clone());
        cx.notify();
    }

    pub fn cancel_delete_setup_printer(&mut self, cx: &mut Context<Self>) {
        if self.confirm_delete_printer_id.is_some() {
            self.confirm_delete_printer_id = None;
            cx.notify();
        }
    }

    pub fn delete_setup_printer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_editing_saved_printer() {
            self.setup_feedback = Some(Err("Save this printer before deleting.".to_string()));
            self.confirm_delete_printer_id = None;
            cx.notify();
            return;
        }
        if self.printers.len() <= 1 {
            self.setup_feedback = Some(Err(
                "At least one printer configuration must remain.".to_string(),
            ));
            self.confirm_delete_printer_id = None;
            cx.notify();
            return;
        }

        let target_id = self.setup_draft.id.clone();
        let deleted_name = self
            .printers
            .iter()
            .find(|p| p.id == target_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "printer".to_string());

        let remaining: Vec<PrinterConfig> = self
            .printers
            .iter()
            .filter(|p| p.id != target_id)
            .cloned()
            .collect();

        self.confirm_delete_printer_id = None;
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
                self.reset_setup_draft(PrinterSetupDraft::from_config(&active), window, cx);
                self.refresh_presets_for_draft_queue(cx);
                self.setup_feedback = Some(Ok(format!("Deleted '{deleted_name}'")));
                self.refresh_printer_status(cx);
            }
            Err(err) => {
                self.setup_feedback = Some(Err(err.to_string()));
            }
        }
        cx.notify();
    }

    pub(crate) fn sync_setup_inputs_from_draft(&self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = &self.setup_draft;
        sync_input_if_changed(&self.setup_inputs.name, &draft.name, window, cx);
        sync_input_if_changed(&self.setup_inputs.cups_queue, &draft.cups_queue, window, cx);
        sync_input_if_changed(&self.setup_inputs.ipp_uri, &draft.ipp_uri, window, cx);
        sync_input_if_changed(
            &self.setup_inputs.macos_preset,
            &draft.macos_preset_name,
            window,
            cx,
        );
        sync_input_if_changed(
            &self.setup_inputs.max_copies,
            &draft.max_copies_raw,
            window,
            cx,
        );
        sync_input_if_changed(
            &self.setup_inputs.max_sheets,
            &draft.max_sheets_raw,
            window,
            cx,
        );
    }

    // -------------------------------------------------------------------------
    // Dedicated Scrollable Printer Setup Panel
    // -------------------------------------------------------------------------

    pub(crate) fn render_printer_setup_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let draft = &self.setup_draft;
        let errors = draft.validate();
        let is_saved_printer = self.is_editing_saved_printer();
        let is_dirty = self.is_setup_draft_dirty();
        let is_sole_default = self.is_editing_sole_default_printer();
        let advanced_expanded = self.show_setup_advanced || errors.has_advanced_error();
        let delete_disabled = !is_saved_printer || self.printers.len() <= 1;

        let delete_tooltip = if !is_saved_printer {
            "Save this printer before deleting"
        } else if self.printers.len() <= 1 {
            "At least one printer configuration must remain"
        } else {
            "Delete this saved printer configuration"
        };

        let mut heading_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_base()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .child("Printer Setup"),
            );

        if !is_saved_printer {
            heading_row = heading_row.child(
                div()
                    .id("setup-dirty-tag")
                    .test_support()
                    .child(Tag::warning().xsmall().child("New printer")),
            );
        } else if is_dirty {
            heading_row = heading_row.child(
                div()
                    .id("setup-dirty-tag")
                    .test_support()
                    .child(Tag::warning().xsmall().child("Unsaved changes")),
            );
        }

        let top_header = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(heading_row)
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Saved on this Mac and shared with Cubby"),
                    ),
            )
            .child(
                Button::new("setup-back-btn")
                    .small()
                    .ghost()
                    .icon(IconName::ArrowLeft)
                    .label("Back to Print Queue")
                    .tooltip("Return to the print queue (Esc)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_printer_setup(window, cx);
                    })),
            );

        // Saved printers selector row + New / Delete
        let selector_row = div()
            .w_full()
            .pt_2()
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
                    .gap_1p5()
                    .children(self.printers.iter().enumerate().map(|(idx, p)| {
                        let pid = p.id.clone();
                        let selected = p.id == draft.id;
                        let label = if p.is_default {
                            format!("{} (Default)", p.name)
                        } else {
                            p.name.clone()
                        };
                        let btn = Button::new(SharedString::from(format!(
                            "setup-select-printer-{idx}"
                        )))
                        .xsmall()
                        .label(label)
                        .tooltip(format!("Edit '{}' ({})", p.name, p.cups_queue))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.load_printer_into_draft(&pid, window, cx);
                        }));
                        if selected {
                            btn.info().outline()
                        } else {
                            btn.ghost()
                        }
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("setup-new-btn")
                            .xsmall()
                            .outline()
                            .icon(IconName::Plus)
                            .label("New Printer")
                            .tooltip("Create a new saved printer configuration")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start_new_printer_draft(window, cx);
                            })),
                    )
                    .child(
                        Button::new("setup-delete-btn")
                            .xsmall()
                            .danger()
                            .disabled(delete_disabled)
                            .label("Delete")
                            .tooltip(delete_tooltip)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.request_delete_setup_printer(cx);
                            })),
                    ),
            );

        let mut content = div()
            .w_full()
            .max_w(px(860.))
            .px_5()
            .py_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(top_header)
            .child(selector_row);

        // Two-step inline delete confirmation strip
        if self.is_confirming_delete_printer() {
            let target_label = if !draft.name.trim().is_empty() {
                draft.name.trim().to_string()
            } else if !draft.cups_queue.trim().is_empty() {
                draft.cups_queue.trim().to_string()
            } else {
                "this printer".to_string()
            };
            content = content.child(
                div()
                    .id("setup-delete-confirm-bar")
                    .test_support()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(theme.danger.opacity(0.08))
                    .border_1()
                    .border_color(theme.danger.opacity(0.4))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .xsmall()
                                    .text_color(theme.danger),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(theme.danger)
                                    .child(format!(
                                        "Delete '{target_label}' from shared macOS printer config?"
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("setup-cancel-delete-btn")
                                    .xsmall()
                                    .ghost()
                                    .label("Cancel")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_delete_setup_printer(cx);
                                    })),
                            )
                            .child(
                                Button::new("setup-confirm-delete-btn")
                                    .xsmall()
                                    .danger()
                                    .label("Confirm Delete")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.delete_setup_printer(window, cx);
                                    })),
                            ),
                    ),
            );
        }

        // ---------------------------------------------------------------------
        // Section 1: Printer & Queue
        // ---------------------------------------------------------------------
        let mut queue_discovery = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Detected printers on this Mac:"),
                    )
                    .child(
                        Button::new("setup-refresh-discovery-btn")
                            .xsmall()
                            .ghost()
                            .icon(IconName::RefreshCw)
                            .loading(self.is_discovering_setup)
                            .disabled(self.is_discovering_setup)
                            .label(if self.is_discovering_setup {
                                "Scanning…"
                            } else {
                                "Re-scan Mac"
                            })
                            .tooltip(
                                "Re-scan printers and print dialog settings installed on this Mac",
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_setup_discovery(cx);
                            })),
                    ),
            );

        if self.discovered_queues.is_empty() {
            queue_discovery = queue_discovery.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("No printers found on this Mac — add one in System Settings → Printers & Scanners, then click Re-scan Mac."),
            );
        } else {
            let current_queue = draft.cups_queue.trim();
            queue_discovery = queue_discovery.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .children(self.discovered_queues.iter().enumerate().map(|(idx, q)| {
                        let queue = q.clone();
                        let is_selected = current_queue == q.as_str();
                        let btn =
                            Button::new(SharedString::from(format!("setup-queue-chip-{idx}")))
                                .xsmall()
                                .label(q.clone())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_draft_queue(queue.clone(), window, cx);
                                }));
                        if is_selected {
                            btn.info().outline()
                        } else {
                            btn.ghost()
                        }
                    })),
            );
        }

        let default_chk_disabled = is_sole_default && draft.is_default;
        let default_chk_tooltip = if default_chk_disabled {
            "Select another printer as default to change this"
        } else {
            "Use this printer automatically when Cubby Print opens"
        };

        let section_printer = div()
            .w_full()
            .pt_4()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .child("Printer & Queue"),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_4()
                    .child(setup_input_field(
                        "Display Name",
                        &self.setup_inputs.name,
                        250.,
                        None,
                        None,
                        None,
                        theme,
                    ))
                    .child(setup_input_field(
                        "macOS Printer Queue *",
                        &self.setup_inputs.cups_queue,
                        300.,
                        errors.cups_queue.as_deref(),
                        Some("setup-error-cups-queue"),
                        None,
                        theme,
                    )),
            )
            .child(queue_discovery)
            .child(
                Checkbox::new("setup-default-chk")
                    .checked(draft.is_default)
                    .disabled(default_chk_disabled)
                    .label("Default printer")
                    .tooltip(default_chk_tooltip)
                    .on_click(cx.listener(move |this, checked: &bool, window, cx| {
                        if this.is_editing_sole_default_printer() && !*checked {
                            return;
                        }
                        let is_def = *checked;
                        this.update_setup_draft(|d| d.is_default = is_def, window, cx);
                    })),
            );

        content = content.child(section_printer);

        // ---------------------------------------------------------------------
        // Section 2: School Authentication (optional)
        // ---------------------------------------------------------------------
        let mut section_auth = div()
            .w_full()
            .pt_4()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_2p5()
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .text_color(theme.foreground)
                    .child("School Authentication (optional)"),
            )
            .child(setup_input_field(
                "macOS Driver Auth Setup (optional)",
                &self.setup_inputs.macos_preset,
                340.,
                None,
                None,
                Some("Reuses saved school copier login or PIN credentials from the macOS Print dialog."),
                theme,
            ));

        if !self.discovered_presets.is_empty() {
            let current_preset = draft.macos_preset_name.trim();
            let none_btn = Button::new("setup-preset-none")
                .xsmall()
                .label("None")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.select_draft_preset(None, window, cx);
                }));
            let none_btn = if current_preset.is_empty() {
                none_btn.info().outline()
            } else {
                none_btn.ghost()
            };

            section_auth = section_auth.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Available macOS print dialog settings:"),
                    )
                    .child(none_btn)
                    .children(self.discovered_presets.iter().enumerate().map(|(idx, p)| {
                        let preset = p.clone();
                        let is_selected = current_preset == p.as_str();
                        let info = self.discovered_presets_info.iter().find(|i| i.name == *p);
                        let (chip_label, chip_tooltip) = if draft.driver_dialect
                            == DriverDialect::KonicaMinoltaC458
                        {
                            match info.map(|i| i.auth.status) {
                                Some(PresetAuthStatus::Ready) => (
                                    format!("{p} ✓"),
                                    info.map(|i| i.auth.summary.clone())
                                        .unwrap_or_else(|| "Auth ready".to_string()),
                                ),
                                Some(_) => (
                                    format!("{p} ⚠"),
                                    info.map(|i| i.auth.summary.clone())
                                        .unwrap_or_else(|| "Missing auth settings".to_string()),
                                ),
                                None => (p.clone(), format!("Use saved preset '{p}'")),
                            }
                        } else {
                            (p.clone(), format!("Use saved preset '{p}'"))
                        };
                        let btn =
                            Button::new(SharedString::from(format!("setup-preset-chip-{idx}")))
                                .xsmall()
                                .label(chip_label)
                                .tooltip(chip_tooltip)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_draft_preset(Some(preset.clone()), window, cx);
                                }));
                        if is_selected {
                            btn.info().outline()
                        } else {
                            btn.ghost()
                        }
                    })),
            );
        } else if !draft.cups_queue.trim().is_empty() {
            section_auth = section_auth.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        "No saved macOS print dialog settings found for this printer (optional).",
                    ),
            );
        }

        if let Some(auth_diag) =
            draft_auth_diagnostic(draft, &self.discovered_presets_info)
        {
            let is_ready = auth_diag.is_ready();
            let is_hard = auth_diag.is_hard_error();
            let tone = if is_ready {
                theme.success
            } else if is_hard {
                theme.danger
            } else {
                theme.warning
            };
            let icon = if is_ready {
                IconName::CircleCheck
            } else {
                IconName::TriangleAlert
            };
            let mut body_col = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_medium()
                        .text_color(tone)
                        .child(auth_diag.summary),
                );
            for hint in auth_diag.fix_hints {
                body_col = body_col.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("• {hint}")),
                );
            }
            section_auth = section_auth.child(
                div()
                    .id("setup-auth-status-card")
                    .test_support()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(tone.opacity(0.10))
                    .border_1()
                    .border_color(tone.opacity(0.4))
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(Icon::new(icon).xsmall().text_color(tone))
                    .child(body_col),
            );
        }

        content = content.child(section_auth);

        // ---------------------------------------------------------------------
        // Section 3: Advanced & Safety Limits (collapsible progressive disclosure)
        // ---------------------------------------------------------------------
        let dialect_short = match draft.driver_dialect {
            DriverDialect::KonicaMinoltaC458 => "Konica Minolta C458",
            DriverDialect::GenericCups => "Standard macOS (CUPS)",
        };
        let dialect_hint = match draft.driver_dialect {
            DriverDialect::KonicaMinoltaC458 => {
                "Enables school copier bypass tray and authentication options"
            }
            DriverDialect::GenericCups => {
                "Standard macOS print options for home or general printers"
            }
        };
        let collapsed_summary = format!(
            "{dialect_short} • Max {} / {}",
            plural(draft.max_copies_per_item(), "copy", "copies"),
            plural(draft.max_total_sheets_per_batch(), "sheet", "sheets"),
        );

        let mut advanced_header_left = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                Button::new("setup-advanced-toggle-btn")
                    .xsmall()
                    .ghost()
                    .icon(if advanced_expanded {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .label("Advanced & Safety Limits")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_setup_advanced = !this.show_setup_advanced;
                        cx.notify();
                    })),
            );
        if !advanced_expanded {
            advanced_header_left = advanced_header_left.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(collapsed_summary),
            );
        }

        let mut section_advanced = div()
            .w_full()
            .pt_4()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(advanced_header_left),
            );

        if advanced_expanded {
            let driver_control = div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_medium()
                        .text_color(theme.foreground)
                        .child("Driver Compatibility"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("setup-dialect-btn")
                                .xsmall()
                                .outline()
                                .icon(IconName::Settings)
                                .label(dialect_short)
                                .tooltip("Use Konica Minolta C458 for the school copier (bypass tray & auth). Use Standard macOS for other printers.")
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
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(dialect_hint),
                        ),
                );

            let safety_limits = div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_start()
                        .gap_4()
                        .child(setup_input_field(
                            "Max Copies per Item",
                            &self.setup_inputs.max_copies,
                            160.,
                            errors.max_copies.as_deref(),
                            Some("setup-error-max-copies"),
                            None,
                            theme,
                        ))
                        .child(setup_input_field(
                            "Max Sheets per Batch",
                            &self.setup_inputs.max_sheets,
                            170.,
                            errors.max_sheets.as_deref(),
                            Some("setup-error-max-sheets"),
                            None,
                            theme,
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(
                            "Warns and asks for confirmation before printing unusually large batches.",
                        ),
                );

            section_advanced = section_advanced
                .child(driver_control)
                .child(setup_input_field(
                    "Printer Status Address (optional)",
                    &self.setup_inputs.ipp_uri,
                    360.,
                    errors.ipp_uri.as_deref(),
                    Some("setup-error-ipp-uri"),
                    Some("Used to check paper, toner, and errors before printing. Leave blank to skip live checks."),
                    theme,
                ))
                .child(safety_limits);
        }

        content = content.child(section_advanced);

        // ---------------------------------------------------------------------
        // Sticky Setup Footer: Test Result + Panel Feedback + Action Bar
        // ---------------------------------------------------------------------
        let mut footer_inner = div()
            .w_full()
            .max_w(px(860.))
            .flex()
            .flex_col()
            .gap_2();

        // Live Status Test Result Banner (#setup-test-result)
        if let Some(test_res) = &self.setup_test_status {
            let (msg, is_ok) = format_setup_test_result(test_res);
            let tone = if is_ok { theme.success } else { theme.danger };
            let icon = if is_ok {
                IconName::CircleCheck
            } else {
                IconName::TriangleAlert
            };
            footer_inner = footer_inner.child(
                div()
                    .id("setup-test-result")
                    .test_support()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(tone.opacity(0.10))
                    .border_1()
                    .border_color(tone.opacity(0.4))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Icon::new(icon).xsmall().text_color(tone))
                    .child(div().flex_1().min_w_0().text_xs().text_color(tone).child(msg)),
            );
        }

        // Panel-Scoped Feedback Banner
        if let Some(feedback) = &self.setup_feedback {
            let (msg, is_ok) = match feedback {
                Ok(m) => (m.clone(), true),
                Err(e) => (e.clone(), false),
            };
            let tone = if is_ok { theme.success } else { theme.danger };
            let icon = if is_ok {
                IconName::CircleCheck
            } else {
                IconName::TriangleAlert
            };
            footer_inner = footer_inner.child(
                div()
                    .id("setup-feedback-banner")
                    .test_support()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(6.))
                    .bg(tone.opacity(0.10))
                    .border_1()
                    .border_color(tone.opacity(0.4))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Icon::new(icon).xsmall().text_color(tone))
                            .child(div().flex_1().min_w_0().text_xs().text_color(tone).child(msg)),
                    )
                    .child(
                        Button::new("setup-dismiss-feedback-btn")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .accessibility_label("Dismiss setup message")
                            .tooltip("Dismiss")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.setup_feedback = None;
                                cx.notify();
                            })),
                    ),
            );
        }

        // Bottom Action Bar (Always visible, wraps gracefully)
        let has_ipp_uri = !draft.ipp_uri.trim().is_empty();
        let can_test_ipp = has_ipp_uri && errors.ipp_uri.is_none() && !self.is_testing_setup_ipp;
        let test_tooltip = if !has_ipp_uri {
            "Enter a Printer Status Address to test"
        } else if errors.ipp_uri.is_some() {
            "Fix the Printer Status Address before testing"
        } else {
            "Check live paper, toner, and queue status at this address"
        };

        let discard_label = if !is_saved_printer {
            "Cancel"
        } else if is_dirty {
            "Discard"
        } else {
            "Close"
        };
        let discard_tooltip = if !is_saved_printer {
            "Cancel new printer draft and return to saved printer"
        } else if is_dirty {
            "Discard unsaved edits to this printer"
        } else {
            "Close Printer Setup (Esc)"
        };

        let save_disabled = errors.has_any();
        let save_tooltip = if save_disabled {
            "Fix highlighted field errors before saving"
        } else {
            "Save printer configuration (⌘S)"
        };

        let action_bar = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                Button::new("setup-test-btn")
                    .small()
                    .outline()
                    .loading(self.is_testing_setup_ipp)
                    .disabled(!can_test_ipp)
                    .label(if self.is_testing_setup_ipp {
                        "Testing…"
                    } else {
                        "Test Status Connection"
                    })
                    .tooltip(test_tooltip)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.test_setup_connection(cx);
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("setup-discard-btn")
                            .small()
                            .ghost()
                            .label(discard_label)
                            .tooltip(discard_tooltip)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.discard_setup_draft(window, cx);
                            })),
                    )
                    .child(
                        Button::new("setup-save-btn")
                            .small()
                            .primary()
                            .disabled(save_disabled)
                            .label("Save Printer")
                            .tooltip(save_tooltip)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let _ = this.save_setup_printer_in_window(window, cx);
                            })),
                    ),
            );

        footer_inner = footer_inner.child(action_bar);

        let setup_footer = div()
            .flex_shrink_0()
            .w_full()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(footer_inner);

        let scroll_body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(content)
            .overflow_y_scrollbar()
            .id("printer-setup-scroll");

        div()
            .id("printer-setup-panel")
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(scroll_body)
            .child(setup_footer)
    }
}

fn sync_input_if_changed(
    input: &Entity<InputState>,
    target: &str,
    window: &mut Window,
    cx: &mut Context<PrintBatchApp>,
) {
    if input.read(cx).value().as_ref() != target {
        let next = target.to_string();
        input.update(cx, |s, cx| {
            s.set_value(next, window, cx);
        });
    }
}

fn setup_input_field(
    label: &'static str,
    state: &Entity<InputState>,
    width: f32,
    error: Option<&str>,
    error_id: Option<&'static str>,
    helper: Option<&'static str>,
    theme: &gpui_kit::component::Theme,
) -> impl IntoElement {
    let mut input_wrap = div().w_full().rounded(px(6.));
    if error.is_some() {
        input_wrap = input_wrap.border_1().border_color(theme.danger);
    }
    input_wrap = input_wrap.child(Input::new(state).xsmall());

    let mut field = div()
        .w(px(width))
        .max_w_full()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_medium()
                .text_color(theme.foreground)
                .child(label),
        )
        .child(input_wrap);

    if let Some(err_msg) = error {
        let err_row = div()
            .flex()
            .items_start()
            .gap_1()
            .child(
                Icon::new(IconName::TriangleAlert)
                    .xsmall()
                    .text_color(theme.danger),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(err_msg.to_string()),
            );
        if let Some(id) = error_id {
            field = field.child(err_row.id(id).test_support());
        } else {
            field = field.child(err_row);
        }
    } else if let Some(hint) = helper {
        field = field.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(hint),
        );
    }

    field
}

fn format_setup_test_result(result: &Result<PrinterStatus, String>) -> (String, bool) {
    match result {
        Ok(status) if status.reachable && !status.is_blocked() => (
            format!(
                "Connected — {}, {}, {}",
                printer_state_label(status.state),
                plural(status.queued_job_count, "queued job", "queued jobs"),
                plural(status.warnings.len() as u64, "warning", "warnings"),
            ),
            true,
        ),
        Ok(status) => {
            if !status.blocking_errors.is_empty() {
                (
                    format!("Issue — {}", status.blocking_errors.join("; ")),
                    false,
                )
            } else if !status.reachable {
                (
                    "Issue — Printer is offline or unreachable".to_string(),
                    false,
                )
            } else {
                (
                    format!(
                        "Issue — Printer state is {}",
                        printer_state_label(status.state)
                    ),
                    false,
                )
            }
        }
        Err(err) => (format!("Connection failed — {err}"), false),
    }
}

fn draft_auth_diagnostic(
    draft: &PrinterSetupDraft,
    presets_info: &[MacOsPresetInfo],
) -> Option<PresetAuthInspection> {
    if draft.driver_dialect != DriverDialect::KonicaMinoltaC458 {
        return None;
    }
    let selected = draft.macos_preset_name.trim();
    let ready_names: Vec<&str> = presets_info
        .iter()
        .filter(|p| p.auth.status == PresetAuthStatus::Ready)
        .map(|p| p.name.as_str())
        .collect();

    if selected.is_empty() {
        let mut fix_hints = Vec::new();
        if !ready_names.is_empty() {
            let quoted = ready_names
                .iter()
                .map(|n| format!("'{n}'"))
                .collect::<Vec<_>>()
                .join(", ");
            fix_hints.push(format!(
                "Click a working preset above to select it (ready on this Mac: {quoted})."
            ));
        } else {
            fix_hints.push(
                "Open any PDF in Preview -> File -> Print -> select this printer -> Printer Options -> turn ON User Authentication (and ID&Print if used) -> Presets -> Save Current Settings as Preset, then click Re-scan Mac."
                    .to_string(),
            );
        }
        return Some(PresetAuthInspection {
            preset_name: None,
            status: PresetAuthStatus::MissingPreset,
            summary: "No auth preset selected — Konica Minolta copiers requiring User Authentication or ID&Print silently drop unauthenticated jobs.".to_string(),
            fix_hints,
            has_user_auth: false,
            has_account_track: false,
            has_name_server_auth: false,
            output_method: None,
            has_private_user_name: false,
            has_user_key: false,
            detected_auth_keys: Vec::new(),
        });
    }

    if let Some(found) = presets_info.iter().find(|p| p.name == selected) {
        let mut diag = found.auth.clone();
        if diag.has_problem() && !ready_names.is_empty() {
            let quoted = ready_names
                .iter()
                .map(|n| format!("'{n}'"))
                .collect::<Vec<_>>()
                .join(", ");
            diag.fix_hints.insert(
                0,
                format!("Switch to a working preset above: {quoted}."),
            );
        }
        return Some(diag);
    }

    if !draft.cups_queue.trim().is_empty() {
        let mut fix_hints = Vec::new();
        if !ready_names.is_empty() {
            let quoted = ready_names
                .iter()
                .map(|n| format!("'{n}'"))
                .collect::<Vec<_>>()
                .join(", ");
            fix_hints.push(format!("Select an existing ready preset above: {quoted}."));
        } else {
            fix_hints.push(
                "Click Re-scan Mac or verify the preset name in macOS Print dialog -> Presets."
                    .to_string(),
            );
        }
        return Some(PresetAuthInspection {
            preset_name: Some(selected.to_string()),
            status: PresetAuthStatus::PresetNotFound,
            summary: format!(
                "Preset '{selected}' was not found for queue '{}'.",
                draft.cups_queue.trim()
            ),
            fix_hints,
            has_user_auth: false,
            has_account_track: false,
            has_name_server_auth: false,
            output_method: None,
            has_private_user_name: false,
            has_user_key: false,
            detected_auth_keys: Vec::new(),
        });
    }

    None
}
