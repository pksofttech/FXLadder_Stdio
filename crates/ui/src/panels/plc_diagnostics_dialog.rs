use egui::{RichText, Window};
use fxladder_core::FxDiagnostics;

use crate::app::CanvasApp;
use crate::panels::dialog_style::{self, DialogAccent};

pub fn render(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.show_plc_diagnostics {
        return;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.show_plc_diagnostics = false;
        return;
    }

    let palette = app.theme.palette();
    let mut trigger_refresh = false;
    let mut close_clicked = false;
    let target_mcu = app.plc_target().mcu_name();

    let has_error = app
        .plc_diagnostics
        .as_ref()
        .is_some_and(FxDiagnostics::has_any_error);
    let accent = if has_error {
        DialogAccent::Red
    } else {
        DialogAccent::Blue
    };

    let max_w = (ctx.content_rect().width() - 32.0).max(500.0);
    let target_w = 560.0_f32.min(max_w);

    Window::new("PLC Diagnostics — D8004 / D8060–D8067")
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_style::dialog_window_frame(palette, accent))
        .min_width(target_w)
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            let connected_info = app.plc_conn.state().connected_info().cloned();
            let model_title = match &connected_info {
                Some(info) => format!("{} PLC Diagnostics & Error Codes", info.identity.series_name),
                None => format!("{} PLC Diagnostics & Error Codes", target_mcu),
            };
            let header_sub = match &connected_info {
                Some(info) => {
                    let wdt_suffix = info
                        .identity
                        .watchdog_ms
                        .map(|ms| format!(" · WDT {} ms", ms))
                        .unwrap_or_default();
                    format!(
                        "{}{} · D8004 (Error Flag) & D8060–D8067 (Error Codes)",
                        info.identity.short_label(),
                        wdt_suffix
                    )
                }
                None => {
                    "Special Data Registers D8004 (Error Flag) & D8060–D8067 (Error Codes)"
                        .to_string()
                }
            };

            if dialog_style::draw_dialog_header_closable(
                ui,
                palette,
                accent,
                "DIAGNOSTICS",
                &model_title,
                Some(&header_sub),
            ) {
                close_clicked = true;
            }

            if let Some(info) = &connected_info {
                let wdt_str = info
                    .identity
                    .watchdog_ms
                    .map(|ms| format!("  ·  WDT: {} ms", ms))
                    .unwrap_or_default();
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Hardware: {}{}  ·  {}",
                            info.identity.short_label(),
                            wdt_str,
                            info.identity.spec_summary
                        ))
                        .monospace()
                        .size(10.0)
                        .color(palette.rung_text_dim),
                    )
                    .wrap(),
                );
            }

            // 1. Overall Health Banner
            match app.plc_diagnostics.as_ref() {
                Some(diag) if !diag.has_any_error() => {
                    dialog_style::dialog_status_banner(
                        ui,
                        palette,
                        DialogAccent::Green,
                        "PLC Healthy — No Active Errors",
                        Some("All diagnostic registers (D8004, D8060–D8067) report 0 (Normal)."),
                    );
                }
                Some(diag) => {
                    let active = diag.active_errors();
                    let summary = format!(
                        "{} diagnostic register(s) report non-zero error codes.",
                        active.len()
                    );
                    dialog_style::dialog_status_banner(
                        ui,
                        palette,
                        DialogAccent::Red,
                        "PLC Fault Detected",
                        Some(&summary),
                    );
                }
                None => {
                    let hint = format!(
                        "Click Refresh from PLC to read D8004 and D8060–D8067 from the {} PLC.",
                        target_mcu
                    );
                    dialog_style::dialog_status_banner(
                        ui,
                        palette,
                        DialogAccent::Blue,
                        "Not Read Yet",
                        Some(&hint),
                    );
                }
            }

            // 2. Active Error List (when faults exist)
            if let Some(diag) = app.plc_diagnostics.as_ref() {
                let active = diag.active_errors();
                if !active.is_empty() {
                    dialog_style::dialog_section_card(ui, palette, Some("Active Errors"), |ui| {
                        egui::Grid::new("fx_diag_active_errors_grid")
                            .num_columns(3)
                            .striped(true)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("REG")
                                        .strong()
                                        .size(10.5)
                                        .color(palette.rung_text_dim),
                                );
                                ui.label(
                                    RichText::new("CODE")
                                        .strong()
                                        .size(10.5)
                                        .color(palette.rung_text_dim),
                                );
                                ui.label(
                                    RichText::new("DESCRIPTION")
                                        .strong()
                                        .size(10.5)
                                        .color(palette.rung_text_dim),
                                );
                                ui.end_row();

                                for (reg, code, desc) in active {
                                    ui.label(
                                        RichText::new(reg)
                                            .monospace()
                                            .strong()
                                            .size(11.0)
                                            .color(palette.accent_danger),
                                    );
                                    ui.label(
                                        RichText::new(format!("{}", code))
                                            .monospace()
                                            .strong()
                                            .size(11.0)
                                            .color(palette.accent_danger),
                                    );
                                    ui.label(
                                        RichText::new(desc)
                                            .size(11.0)
                                            .color(palette.text_primary),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
                }
            }

            // 3. Full Register Table (D8004, D8060..D8067)
            dialog_style::dialog_section_card(
                ui,
                palette,
                Some("Diagnostic Register Table"),
                |ui| {
                    let diag = app.plc_diagnostics.clone().unwrap_or_default();
                    let has_data = app.plc_diagnostics.is_some();
                    let rows: [(&str, &str, u16); 8] = [
                        ("D8004", "Error Occurrence Flag / M-code", diag.error_flag_d8004),
                        ("D8060", "I/O Configuration Error", diag.io_error_d8060),
                        ("D8061", "PLC Hardware Error", diag.hw_error_d8061),
                        ("D8063", "Serial Communication Error", diag.comm_error_d8063),
                        ("D8064", "Parameter Error", diag.param_error_d8064),
                        ("D8065", "Syntax Error", diag.syntax_error_d8065),
                        ("D8066", "Circuit / Ladder Error", diag.circuit_error_d8066),
                        ("D8067", "Operation / Execution Error", diag.op_error_d8067),
                    ];

                    egui::Grid::new("fx_diag_register_table")
                        .num_columns(4)
                        .striped(true)
                        .spacing([12.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("REGISTER")
                                    .strong()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("FUNCTION")
                                    .strong()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("VALUE")
                                    .strong()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("STATUS")
                                    .strong()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            ui.end_row();

                            for (reg, func, val) in rows {
                                let is_err = has_data && val != 0;
                                ui.label(
                                    RichText::new(reg)
                                        .monospace()
                                        .strong()
                                        .size(11.0)
                                        .color(palette.accent_heading),
                                );
                                ui.label(
                                    RichText::new(func)
                                        .size(11.0)
                                        .color(palette.text_primary),
                                );
                                let val_text = if has_data {
                                    format!("{}", val)
                                } else {
                                    "-".to_string()
                                };
                                let val_color = if !has_data {
                                    palette.rung_text_dim
                                } else if is_err {
                                    palette.accent_danger
                                } else {
                                    palette.accent_ok
                                };
                                ui.label(
                                    RichText::new(val_text)
                                        .monospace()
                                        .strong()
                                        .size(11.0)
                                        .color(val_color),
                                );
                                let status_text = if !has_data {
                                    "-"
                                } else {
                                    FxDiagnostics::decode_error_code(val)
                                };
                                ui.label(
                                    RichText::new(status_text)
                                        .size(10.5)
                                        .color(if is_err {
                                            palette.accent_danger
                                        } else {
                                            palette.rung_text_dim
                                        }),
                                );
                                ui.end_row();
                            }
                        });
                },
            );

            // 4. Operation status banner (connection/read feedback)
            if !app.plc_diagnostics_status.is_empty() {
                let is_err_msg = app.plc_diagnostics_status.starts_with("Failed")
                    || app.plc_diagnostics_status.contains("error");
                dialog_style::dialog_status_banner(
                    ui,
                    palette,
                    if is_err_msg {
                        DialogAccent::Red
                    } else {
                        DialogAccent::Green
                    },
                    if is_err_msg {
                        "Read Error"
                    } else {
                        "Diagnostics Status"
                    },
                    Some(&app.plc_diagnostics_status),
                );
            }

            // 5. Action Row (standardized: [Close] [Primary CTA] right-aligned)
            ui.separator();
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let refresh_btn = dialog_style::primary_button(
                        "Refresh from PLC",
                        palette,
                        DialogAccent::Blue,
                        148.0,
                    );
                    if ui
                        .add(refresh_btn)
                        .on_hover_text(format!(
                            "Read D8004 and D8060–D8067 from the connected {} PLC",
                            target_mcu
                        ))
                        .clicked()
                    {
                        trigger_refresh = true;
                    }

                    if ui
                        .add(dialog_style::secondary_button("Close", palette, 76.0))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });

    if close_clicked {
        app.show_plc_diagnostics = false;
    }

    if trigger_refresh {
        app.refresh_plc_diagnostics();
    }
}
