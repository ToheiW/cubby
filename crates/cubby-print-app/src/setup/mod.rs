mod panel;

use crate::app::PrintBatchApp;
use crate::state::{PrinterSetupDraft, SetupFieldErrors};
use cubby_print::{
    list_macos_presets_with_auth, query_printer_status, validate_ipp_uri, PrinterConfig,
    PrinterStatus, DEFAULT_IPP_TIMEOUT,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};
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

    pub(super) fn is_editing_sole_default_printer(&self) -> bool {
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
