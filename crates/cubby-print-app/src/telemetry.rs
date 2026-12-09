use crate::app::PrintBatchApp;
use crate::formatting::{normalize_marker_pct, printer_state_label};
use cubby_print::{
    inspect_printer_preflight, query_printer_status, PresetAuthStatus, PrintError, PrinterState,
    PrinterStatus, DEFAULT_IPP_TIMEOUT,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    progress::Progress,
    spinner::Spinner,
    tag::Tag,
    tooltip::Tooltip,
    ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::{
    div, px, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
};
use std::sync::Arc;

impl PrintBatchApp {
    pub fn refresh_printer_status(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let printer = self.active_printer().clone();
        self.status_refresh_seq = self.status_refresh_seq.wrapping_add(1);
        let seq = self.status_refresh_seq;

        if printer.ipp_uri.is_none() {
            self.is_refreshing_status = false;
            self.printer_status = None;
            self.status_error = None;
            if !self.deps.run_io_async {
                self.active_preflight =
                    inspect_printer_preflight(self.deps.runtime.as_ref(), &printer).ok();
                cx.notify();
            } else {
                let runtime = Arc::clone(&self.deps.runtime);
                let printer_id = printer.id.clone();
                cx.spawn(async move |this, cx| {
                    let preflight = cx
                        .background_executor()
                        .spawn(async move {
                            inspect_printer_preflight(runtime.as_ref(), &printer).ok()
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        if app.status_refresh_seq == seq && app.active_printer_id == printer_id {
                            app.active_preflight = preflight;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            return;
        }

        if !self.deps.run_io_async {
            let preflight = inspect_printer_preflight(self.deps.runtime.as_ref(), &printer).ok();
            let result =
                query_printer_status(self.deps.runtime.as_ref(), &printer, DEFAULT_IPP_TIMEOUT);
            self.active_preflight = preflight;
            self.apply_status_result(result);
            self.is_refreshing_status = false;
            cx.notify();
            return;
        }

        let runtime = Arc::clone(&self.deps.runtime);
        let printer_id = printer.id.clone();
        self.is_refreshing_status = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let (preflight, result) = cx
                .background_executor()
                .spawn(async move {
                    let preflight = inspect_printer_preflight(runtime.as_ref(), &printer).ok();
                    let status =
                        query_printer_status(runtime.as_ref(), &printer, DEFAULT_IPP_TIMEOUT);
                    (preflight, status)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.status_refresh_seq == seq && app.active_printer_id == printer_id {
                    app.active_preflight = preflight;
                    app.apply_status_result(result);
                    app.is_refreshing_status = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn apply_status_result(&mut self, result: Result<PrinterStatus, PrintError>) {
        match result {
            Ok(status) => {
                self.printer_status = Some(status);
                self.status_error = None;
            }
            Err(err) => {
                self.printer_status = None;
                self.status_error = Some(err.to_string());
            }
        }
    }

    pub(crate) fn render_telemetry_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let mut bar = div()
            .id("ipp-telemetry-bar")
            .flex_shrink_0()
            .w_full()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_2();

        if self.is_refreshing_status && self.printer_status.is_none() {
            bar = bar.child(
                div()
                    .id("ipp-loading-status")
                    .test_support()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Spinner::new().xsmall())
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "Checking {} status…",
                                self.active_printer().name
                            )),
                    ),
            );
            return bar;
        }

        if let Some(status) = &self.printer_status {
            let (state_label, state_tag) = if !status.reachable {
                ("Offline", Tag::danger().small())
            } else {
                let label = printer_state_label(status.state);
                let tag = match status.state {
                    PrinterState::Idle => Tag::success().small(),
                    PrinterState::Processing => Tag::info().small(),
                    PrinterState::Stopped => Tag::danger().small(),
                    PrinterState::Unknown => Tag::secondary().small(),
                };
                (label, tag)
            };

            let has_low_tray = status.input_trays.iter().any(|tray| {
                matches!(
                    (tray.level, tray.max_capacity),
                    (Some(lvl), Some(max)) if lvl >= 0 && max > 0 && ((lvl as f32 / max as f32) * 100.0) < 20.0
                )
            });
            let has_low_marker = status
                .markers
                .iter()
                .take(4)
                .any(|m| normalize_marker_pct(m).is_some_and(|pct| pct < 15.0));
            let has_supplies = !status.input_trays.is_empty() || !status.markers.is_empty();
            let show_details = self.telemetry_expanded || has_low_tray || has_low_marker;

            let mut summary_left = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(state_tag.child(state_label))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("{} in queue", status.queued_job_count)),
                );

            if !show_details {
                if !status.input_trays.is_empty() {
                    summary_left = summary_left.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("• Trays OK"),
                    );
                }
                if !status.markers.is_empty() {
                    summary_left = summary_left.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("• Toner OK"),
                    );
                }
            }

            let mut top_row = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(summary_left);

            if has_supplies && !(has_low_tray || has_low_marker) {
                top_row = top_row.child(
                    Button::new("telemetry-details-toggle")
                        .xsmall()
                        .ghost()
                        .icon(if self.telemetry_expanded {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .label(if self.telemetry_expanded {
                            "Hide Details"
                        } else {
                            "Details"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.telemetry_expanded = !this.telemetry_expanded;
                            cx.notify();
                        })),
                );
            }

            bar = bar.child(top_row);

            if show_details && has_supplies {
                let mut supplies_row = div()
                    .id("ipp-supplies-details")
                    .test_support()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3();

                for tray in &status.input_trays {
                    let pct_num = match (tray.level, tray.max_capacity) {
                        (Some(lvl), Some(max)) if lvl >= 0 && max > 0 => {
                            Some((((lvl as f32 / max as f32) * 100.0).round() as i32).clamp(0, 100))
                        }
                        _ => None,
                    };
                    let pct = match (pct_num, tray.level) {
                        (Some(p), _) => format!("{p}%"),
                        (None, Some(lvl)) if lvl >= 0 => format!("{lvl}"),
                        _ => "OK".to_string(),
                    };
                    let is_low = pct_num.is_some_and(|p| p < 20);
                    let tag = if is_low {
                        Tag::warning().xsmall()
                    } else {
                        Tag::secondary().xsmall()
                    };
                    supplies_row = supplies_row.child(tag.child(format!("{}: {pct}", tray.name)));
                }

                for (marker_idx, marker) in status.markers.iter().take(4).enumerate() {
                    if let Some(pct) = normalize_marker_pct(marker) {
                        let is_critical = pct < 5.0;
                        let is_low = pct < 15.0;
                        let text_color = if is_critical {
                            theme.danger
                        } else if is_low {
                            theme.warning
                        } else {
                            theme.muted_foreground
                        };
                        let mut progress = Progress::new(SharedString::from(format!(
                            "marker-progress-{marker_idx}"
                        )))
                        .value(pct);
                        if is_critical {
                            progress = progress.color(theme.danger);
                        } else if is_low {
                            progress = progress.color(theme.warning);
                        }
                        supplies_row = supplies_row.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("marker-label-{marker_idx}")))
                                        .test_support()
                                        .text_xs()
                                        .text_color(text_color)
                                        .child(format!("{}: {}%", marker.name, pct as u32)),
                                )
                                .child(div().w(px(48.)).child(progress)),
                        );
                    }
                }

                bar = bar.child(supplies_row);
            }

            if !status.blocking_errors.is_empty() {
                bar = bar.child(
                    div()
                        .id("ipp-blocking-banner")
                        .test_support()
                        .px_3()
                        .py_1()
                        .rounded(px(6.))
                        .bg(theme.danger.opacity(0.10))
                        .border_1()
                        .border_color(theme.danger.opacity(0.45))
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
                                .text_color(theme.danger)
                                .child(format!("Blocked: {}", status.blocking_errors.join(" • "))),
                        ),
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
                        .bg(theme.warning.opacity(0.10))
                        .border_1()
                        .border_color(theme.warning.opacity(0.45))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(IconName::TriangleAlert)
                                .xsmall()
                                .text_color(theme.warning),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.warning)
                                .child(format!("Warnings: {}", status.warnings.join(" • "))),
                        ),
                );
            }
        } else if let Some(err) = &self.status_error {
            let err_detail = err.clone();
            bar = bar.child(
                div()
                    .id("ipp-offline-notice")
                    .flex()
                    .items_center()
                    .gap_2()
                    .tooltip(move |window, cx| {
                        Tooltip::new(format!("Details: {err_detail}")).build(window, cx)
                    })
                    .child(Icon::new(IconName::Info).xsmall().text_color(theme.warning))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "Couldn't reach {} — check school Wi-Fi or try Refresh.",
                                self.active_printer().name
                            )),
                    ),
            );
        } else {
            bar = bar.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Live printer status not set up (configure in Printer Setup)."),
            );
        }

        if let Some(preflight) = &self.active_preflight {
            if preflight.auth.has_problem() {
                let is_hard = preflight.auth.is_hard_error();
                let tone = if is_hard { theme.danger } else { theme.warning };
                let heading = match preflight.auth.status {
                    PresetAuthStatus::MissingPreset => "Missing school copier auth preset",
                    PresetAuthStatus::PresetNotFound => "Saved macOS auth preset not found",
                    PresetAuthStatus::NoAuthSettings => "Selected preset has no authentication settings",
                    PresetAuthStatus::AuthDisabled => "Authentication is turned off in selected preset",
                    PresetAuthStatus::IncompleteCredentials => "Incomplete authentication credentials in preset",
                    _ => "Authentication setup issue",
                };
                let mut detail_col = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(tone)
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(tone)
                            .child(preflight.auth.summary.clone()),
                    );
                for hint in &preflight.auth.fix_hints {
                    detail_col = detail_col.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("• {hint}")),
                    );
                }
                bar = bar.child(
                    div()
                        .id("auth-preflight-banner")
                        .test_support()
                        .px_3()
                        .py_2()
                        .rounded(px(6.))
                        .bg(tone.opacity(0.10))
                        .border_1()
                        .border_color(tone.opacity(0.45))
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_start()
                                .gap_2()
                                .child(
                                    Icon::new(IconName::TriangleAlert)
                                        .xsmall()
                                        .text_color(tone),
                                )
                                .child(detail_col),
                        )
                        .child(
                            Button::new("open-setup-from-auth-banner-btn")
                                .xsmall()
                                .outline()
                                .label("Fix in Printer Setup")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_printer_setup_if_closed(window, cx);
                                })),
                        ),
                );
            }

            if let Some(queue) = &preflight.cups_queue {
                if queue.is_blocked() {
                    let mut detail_col = div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(theme.danger)
                                .child(queue.blocking_errors.join(" • ")),
                        );
                    for hint in &queue.fix_hints {
                        detail_col = detail_col.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("• {hint}")),
                        );
                    }
                    bar = bar.child(
                        div()
                            .id("cups-queue-preflight-banner")
                            .test_support()
                            .px_3()
                            .py_2()
                            .rounded(px(6.))
                            .bg(theme.danger.opacity(0.10))
                            .border_1()
                            .border_color(theme.danger.opacity(0.45))
                            .flex()
                            .items_start()
                            .gap_2()
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .xsmall()
                                    .text_color(theme.danger),
                            )
                            .child(detail_col),
                    );
                }
            }
        }

        bar
    }
}
