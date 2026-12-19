use crate::app::PrintBatchApp;
use crate::formatting::{plural, printer_state_label};
use crate::state::{PrinterSetupDraft, SetupFieldErrors};
use cubby_print::{
    DriverDialect, MacOsPresetInfo, PresetAuthInspection, PresetAuthStatus, PrinterStatus,
};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Input, InputState},
    scroll::ScrollableElement as _,
    tag::Tag,
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::{
    div, px, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, TestSupportExt as _,
};

impl PrintBatchApp {
    // -------------------------------------------------------------------------
    // Dedicated Scrollable Printer Setup Panel
    // -------------------------------------------------------------------------

    pub(crate) fn render_printer_setup_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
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

        let top_header = self.render_setup_header(is_saved_printer, is_dirty, &theme, cx);
        let selector_row =
            self.render_setup_selector_row(draft, delete_disabled, delete_tooltip, cx);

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
            content = content.child(self.render_setup_delete_confirm_bar(draft, &theme, cx));
        }

        content = content
            .child(self.render_setup_printer_section(draft, &errors, is_sole_default, &theme, cx))
            .child(self.render_setup_auth_section(draft, &theme, cx))
            .child(self.render_setup_advanced_section(
                draft,
                &errors,
                advanced_expanded,
                &theme,
                cx,
            ));

        let setup_footer =
            self.render_setup_footer(draft, &errors, is_saved_printer, is_dirty, &theme, cx);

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

    fn render_setup_header(
        &self,
        is_saved_printer: bool,
        is_dirty: bool,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
            )
    }

    fn render_setup_selector_row(
        &self,
        draft: &PrinterSetupDraft,
        delete_disabled: bool,
        delete_tooltip: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Saved printers selector row + New / Delete
        div()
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
            )
    }

    fn render_setup_delete_confirm_bar(
        &self,
        draft: &PrinterSetupDraft,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let target_label = if !draft.name.trim().is_empty() {
            draft.name.trim().to_string()
        } else if !draft.cups_queue.trim().is_empty() {
            draft.cups_queue.trim().to_string()
        } else {
            "this printer".to_string()
        };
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
            )
    }

    fn render_setup_printer_section(
        &self,
        draft: &PrinterSetupDraft,
        errors: &SetupFieldErrors,
        is_sole_default: bool,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

        div()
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
            )
    }

    fn render_setup_auth_section(
        &self,
        draft: &PrinterSetupDraft,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

        if let Some(auth_diag) = draft_auth_diagnostic(draft, &self.discovered_presets_info) {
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

        section_auth
    }

    fn render_setup_advanced_section(
        &self,
        draft: &PrinterSetupDraft,
        errors: &SetupFieldErrors,
        advanced_expanded: bool,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

        section_advanced
    }

    fn render_setup_footer(
        &self,
        draft: &PrinterSetupDraft,
        errors: &SetupFieldErrors,
        is_saved_printer: bool,
        is_dirty: bool,
        theme: &gpui_kit::component::Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

        div()
            .flex_shrink_0()
            .w_full()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(footer_inner)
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
