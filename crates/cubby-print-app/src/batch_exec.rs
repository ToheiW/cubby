use crate::app::PrintBatchApp;
use crate::formatting::{format_print_error, plural};
use crate::state::BatchRow;
use cubby_print::{
    prepare_batch, submit_batch, BatchItemStatus, BatchPlan, BatchSubmitReport,
    PrepareBatchOptions, PrintError, PrinterPreflightDiagnostics, SubmitBatchOptions,
    DEFAULT_IPP_TIMEOUT,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    spinner::Spinner,
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::{
    div, px, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    TestSupportExt as _,
};
use std::sync::Arc;

impl PrintBatchApp {
    // -------------------------------------------------------------------------
    // Two-Phase Prepare & Submit + Preflight Override + Retry Remaining
    // -------------------------------------------------------------------------

    /// Runs Phase 1 (`prepare_batch`) on all checked rows, surfacing Office conversion failures
    /// into `skipped_items`, gating on IPP preflight unless `override_preflight` is true, and
    /// running Phase 2 (`submit_batch`) sequentially with halt-on-error.
    pub fn print_batch(&mut self, override_preflight: bool, cx: &mut Context<Self>) {
        self.print_batch_with_options(override_preflight, false, cx);
    }

    /// Explicitly overrides per-file copy or per-batch sheet safety limits and prints.
    pub fn override_safety_cap_and_print(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.pending_safety_cap_override = false;
        self.print_batch_with_options(false, true, cx);
    }

    fn print_batch_with_options(
        &mut self,
        override_preflight: bool,
        override_safety_caps: bool,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        self.last_removed_row = None;
        self.banner_error = None;
        self.banner_message = None;
        self.pending_preflight_plan = None;
        self.pending_safety_cap_override = false;
        self.retry_plan = None;

        if self.has_invalid_copies() {
            self.banner_error = Some("Fix invalid copy count before printing".to_string());
            cx.notify();
            return;
        }

        if self.has_invalid_page_ranges() {
            self.banner_error = Some("Fix invalid page range before printing".to_string());
            cx.notify();
            return;
        }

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
            override_safety_caps,
            skip_preflight: false,
            office_cache: Some(self.deps.office_cache.clone()),
        };

        if !self.deps.run_io_async {
            let result =
                prepare_batch(self.deps.runtime.as_ref(), &printer, &inputs, &prepare_opts);
            self.handle_prepared_result(result, override_preflight, cx);
            return;
        }

        let runtime = Arc::clone(&self.deps.runtime);
        self.submitting_phase = Some("Preparing batch…".to_string());
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    prepare_batch(runtime.as_ref(), &printer, &inputs, &prepare_opts)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.submitting_phase = None;
                app.handle_prepared_result(result, override_preflight, cx);
            });
        })
        .detach();
    }

    fn handle_prepared_result(
        &mut self,
        result: Result<BatchPlan, PrintError>,
        override_preflight: bool,
        cx: &mut Context<Self>,
    ) {
        let plan = match result {
            Ok(plan) => plan,
            Err(err) => {
                if matches!(err, PrintError::SafetyCapExceeded(_)) {
                    self.pending_safety_cap_override = true;
                }
                self.banner_error = Some(format_print_error(&err));
                cx.notify();
                return;
            }
        };

        if let Some(status) = plan.printer_status.clone() {
            self.printer_status = Some(status);
        }
        if let Some(auth) = plan.auth_inspection.clone() {
            self.active_preflight = Some(PrinterPreflightDiagnostics {
                auth,
                cups_queue: plan.cups_queue_state.clone(),
            });
        }

        // Surface any newly skipped items (e.g. Office conversion failures or files deleted after drop)
        if !plan.skipped_items.is_empty() {
            let skipped_ids: Vec<String> =
                plan.skipped_items.iter().map(|s| s.id.clone()).collect();
            for skipped in &plan.skipped_items {
                if !self.skipped_items.iter().any(|s| s.id == skipped.id) {
                    self.skipped_items.push(skipped.clone());
                }
            }
            self.rows.retain(|r| !skipped_ids.contains(&r.id));
            for id in &skipped_ids {
                self.row_range_inputs.remove(id);
                self.row_copies_inputs.remove(id);
            }
            if let Some(ref sel) = self.selected_row_id {
                if !self.rows.iter().any(|r| &r.id == sel) {
                    self.selected_row_id = self.rows.first().map(|r| r.id.clone());
                }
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
            let reasons = plan.preflight_blocking_reasons();
            let reason = if reasons.is_empty() {
                "the printer reported a blocking error".to_string()
            } else {
                reasons.join("; ")
            };
            let hints = plan.preflight_fix_hints();
            let full_message = if hints.is_empty() {
                format!("Printer check stopped batch: {reason}")
            } else {
                format!(
                    "Printer check stopped batch: {reason} How to fix: {}",
                    hints.join(" ")
                )
            };
            self.pending_preflight_plan = Some(plan);
            self.banner_error = Some(full_message);
            cx.notify();
            return;
        }

        self.execute_submit_plan(plan, override_preflight, false, cx);
    }

    /// Explicitly overrides a blocked IPP preflight check and submits the already-prepared plan.
    pub fn override_preflight_and_print(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let Some(plan) = self.pending_preflight_plan.take() else {
            return;
        };
        self.execute_submit_plan(plan, true, false, cx);
    }

    /// Resubmits only the `Failed` and `Unsent` items from a halted batch without duplicating
    /// already-`Submitted` jobs.
    pub fn retry_remaining(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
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

        if !self.deps.run_io_async {
            let result = submit_batch(self.deps.runtime.as_ref(), &plan, &submit_opts);
            self.apply_submit_result(plan, result, merge_into_existing, cx);
            return;
        }

        let runtime = Arc::clone(&self.deps.runtime);
        let plan_for_bg = plan.clone();
        self.submitting_phase = Some(format!("Sending to {}…", plan.printer.name));
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { submit_batch(runtime.as_ref(), &plan_for_bg, &submit_opts) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.submitting_phase = None;
                app.apply_submit_result(plan, result, merge_into_existing, cx);
            });
        })
        .detach();
    }

    fn apply_submit_result(
        &mut self,
        plan: BatchPlan,
        result: Result<BatchSubmitReport, PrintError>,
        merge_into_existing: bool,
        cx: &mut Context<Self>,
    ) {
        match result {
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
                        "Batch stopped: {submitted_count} sent, {failed_count} failed, {unsent_count} remaining. Use Retry Remaining to continue."
                    ));
                    self.banner_message = None;
                } else {
                    self.banner_error = None;
                    self.banner_message = Some(format!(
                        "Sent {} to {}",
                        plural(submitted_count as u64, "print job", "print jobs"),
                        report.printer_name
                    ));
                }

                self.last_plan = Some(plan);
                self.last_report = Some(report);
                self.retry_plan = next_retry;
            }
            Err(err) => {
                self.banner_error = Some(format_print_error(&err));
            }
        }
        cx.notify();
    }

    pub(crate) fn clear_stale_submission_state(&mut self) {
        self.pending_preflight_plan = None;
        self.pending_safety_cap_override = false;
        self.retry_plan = None;
    }

    // -------------------------------------------------------------------------
    // Footer Rendering
    // -------------------------------------------------------------------------

    pub(crate) fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let summary = self.summary();
        let printer = self.active_printer();
        let has_invalid_copies = self.has_invalid_copies();
        let has_invalid_ranges = self.has_invalid_page_ranges();
        let has_invalid_inputs = has_invalid_copies || has_invalid_ranges;
        let is_busy = self.is_busy();

        let exceeding_copy_row = self.rows.iter().find(|r| {
            r.included && r.copies_error.is_none() && r.settings.copies > printer.max_copies_per_item
        });
        let exceeds_sheet_cap = summary.total_estimated_sheets > printer.max_total_sheets_per_batch;
        let exceeds_safety_cap = exceeding_copy_row.is_some() || exceeds_sheet_cap;

        let mut footer = div()
            .flex_shrink_0()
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
                    .px_3()
                    .py_1p5()
                    .rounded(px(6.))
                    .bg(theme.danger.opacity(0.10))
                    .border_1()
                    .border_color(theme.danger.opacity(0.4))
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
                                    .child(err.clone()),
                            ),
                    )
                    .child(
                        Button::new("dismiss-error-banner-btn")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .accessibility_label("Dismiss error")
                            .tooltip("Dismiss")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dismiss_banners(cx);
                            })),
                    ),
            );
        } else if let Some(msg) = &self.banner_message {
            let mut right_banner_actions = div().flex_shrink_0().flex().items_center().gap_1();
            if self.last_removed_row.is_some() {
                right_banner_actions = right_banner_actions.child(
                    Button::new("undo-remove-btn")
                        .xsmall()
                        .ghost()
                        .disabled(is_busy)
                        .icon(IconName::Undo2)
                        .label("Undo")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.undo_remove_row(window, cx);
                        })),
                );
            }
            right_banner_actions = right_banner_actions.child(
                Button::new("dismiss-status-banner-btn")
                    .xsmall()
                    .ghost()
                    .icon(IconName::Close)
                    .accessibility_label("Dismiss message")
                    .tooltip("Dismiss")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dismiss_banners(cx);
                    })),
            );

            footer = footer.child(
                div()
                    .id("footer-status-banner")
                    .px_3()
                    .py_1p5()
                    .rounded(px(6.))
                    .bg(theme.success.opacity(0.10))
                    .border_1()
                    .border_color(theme.success.opacity(0.4))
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
                            .child(
                                Icon::new(IconName::CircleCheck)
                                    .xsmall()
                                    .text_color(theme.success),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(theme.success)
                                    .child(msg.clone()),
                            ),
                    )
                    .child(right_banner_actions),
            );
        }

        if has_invalid_copies {
            footer = footer.child(
                div()
                    .id("footer-invalid-copies-warning")
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .xsmall()
                            .text_color(theme.danger),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.danger)
                            .child("Fix invalid copy count before printing"),
                    ),
            );
        } else if has_invalid_ranges {
            footer = footer.child(
                div()
                    .id("footer-invalid-range-warning")
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .xsmall()
                            .text_color(theme.danger),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.danger)
                            .child("Fix invalid page range before printing"),
                    ),
            );
        } else if exceeds_safety_cap {
            let cap_warning = if let Some(row) = exceeding_copy_row {
                format!(
                    "'{}' requests {} (limit: {} per file)",
                    row.label,
                    plural(row.settings.copies, "copy", "copies"),
                    plural(printer.max_copies_per_item, "copy", "copies")
                )
            } else {
                format!(
                    "Batch estimates {} (limit: {} per batch)",
                    plural(summary.total_estimated_sheets, "sheet", "sheets"),
                    plural(printer.max_total_sheets_per_batch, "sheet", "sheets")
                )
            };
            footer = footer.child(
                div()
                    .id("footer-safety-cap-warning")
                    .test_support()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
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
                                    .text_color(theme.warning)
                                    .child(cap_warning),
                            ),
                    )
                    .child(
                        Button::new("adjust-safety-limit-btn")
                            .xsmall()
                            .ghost()
                            .disabled(is_busy)
                            .label("Adjust Limit")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_printer_setup_if_closed(window, cx);
                            })),
                    ),
            );
        }

        let mut actions = div().flex_shrink_0().flex().items_center().gap_2();

        if let Some(phase) = &self.submitting_phase {
            actions = actions.child(
                div()
                    .id("submitting-phase-indicator")
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(Spinner::new().xsmall())
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(phase.clone()),
                    ),
            );
        }

        if self.pending_safety_cap_override {
            actions = actions.child(
                Button::new("override-safety-cap-btn")
                    .small()
                    .warning()
                    .disabled(is_busy || has_invalid_inputs)
                    .label("Print Anyway (Exceeds Limit)")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.override_safety_cap_and_print(cx);
                    })),
            );
        }

        if self.pending_preflight_plan.is_some() {
            actions = actions.child(
                Button::new("override-preflight-btn")
                    .small()
                    .warning()
                    .disabled(is_busy)
                    .label("Print Anyway")
                    .tooltip("Submit batch despite the printer status warning")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.override_preflight_and_print(cx);
                    })),
            );
        }

        if let Some(retry) = &self.retry_plan {
            let remaining = retry.items.len();
            actions = actions.child(
                Button::new("retry-remaining-btn")
                    .small()
                    .warning()
                    .disabled(is_busy)
                    .label(format!("Retry Remaining ({remaining})"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.retry_remaining(cx);
                    })),
            );
        }

        let print_label = if is_busy {
            "Printing…".to_string()
        } else {
            format!("Print Batch ({})", summary.included_files)
        };

        actions = actions.child(
            Button::new("print-batch-btn")
                .small()
                .primary()
                .loading(is_busy)
                .disabled(summary.included_files == 0 || has_invalid_inputs || is_busy)
                .label(print_label)
                .tooltip("Print checked files to active printer (⌘P)")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.print_batch(false, cx);
                })),
        );

        let office_suffix = if summary.has_unknown_office_pages {
            " (+ Office docs)"
        } else {
            ""
        };
        let summary_text = format!(
            "{} • {} • {} • ~{}{office_suffix}",
            printer.name,
            plural(summary.included_files as u64, "file", "files"),
            plural(summary.total_copies, "copy", "copies"),
            plural(summary.total_estimated_sheets, "sheet", "sheets"),
        );

        footer = footer.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .id("batch-summary-bar")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_medium()
                        .text_color(if exceeds_safety_cap {
                            theme.warning
                        } else {
                            theme.muted_foreground
                        })
                        .child(summary_text),
                )
                .child(actions),
        );

        footer
    }
}
