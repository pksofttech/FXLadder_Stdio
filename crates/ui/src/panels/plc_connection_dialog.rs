use std::time::Duration;

use egui::{CornerRadius, RichText, Window};

use crate::app::CanvasApp;
use crate::panels::dialog_style::{self, DialogAccent};
use crate::plc_connection::PlcConnectionState;
use crate::serial;

pub fn render_plc_connection_dialog(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.show_plc_connection_dialog {
        return;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.show_plc_connection_dialog = false;
        return;
    }

    if app.plc_conn_scan_in_progress || app.plc_conn.state().is_connecting_or_reconnecting() {
        ctx.request_repaint_after(Duration::from_millis(120));
    }

    let palette = app.theme.palette();
    let mut open = app.show_plc_connection_dialog;
    let mut close_clicked = false;
    let mut settings_changed = false;
    let mut trigger_refresh = false;
    let mut trigger_auto_scan = false;
    let mut trigger_test = false;
    let mut trigger_toggle_connect = false;

    let target = app.plc_target();
    let max_w = (ctx.content_rect().width() - 32.0).max(480.0);
    let target_w = 540.0_f32.min(max_w);

    Window::new(format!("PLC Connection Setup — {}", target.display_label()))
        .id(egui::Id::unique("plc_connection_setup_window"))
        .order(egui::Order::Foreground)
        .open(&mut open)
        .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Blue))
        .min_width(target_w)
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            dialog_style::draw_dialog_header(
                ui,
                palette,
                DialogAccent::Blue,
                "PLC LINK",
                "PLC Connection Setup",
                Some(&format!("{} · Serial 7E1 Session", target.display_label())),
            );

            // 1. Live Connection Status Banner
            let (banner_accent, title_line, detail_line) = match app.plc_conn.state() {
                PlcConnectionState::Connected(info) => (
                    DialogAccent::Green,
                    format!("● Connected — {} @ {} 7E1", info.port, info.baud),
                    Some(format!(
                        "Model ID: {}  ·  PLC Mode: {}  ·  Latency: {} ms",
                        info.model_id_hex,
                        info.status.label(),
                        info.latency_ms
                    )),
                ),
                PlcConnectionState::Connecting { port_hint, baud } => (
                    DialogAccent::Orange,
                    format!("◌ Connecting to {} @ {} 7E1...", port_hint, baud),
                    None,
                ),
                PlcConnectionState::Reconnecting {
                    port_hint,
                    baud,
                    attempt,
                    last_error,
                } => (
                    DialogAccent::Orange,
                    format!(
                        "◌ Reconnecting (#{}) to {} @ {} 7E1...",
                        attempt, port_hint, baud
                    ),
                    Some(last_error.clone()),
                ),
                PlcConnectionState::Error(err) => (
                    DialogAccent::Red,
                    "✕ Connection Error".to_string(),
                    Some(err.clone()),
                ),
                PlcConnectionState::Disconnected => (
                    DialogAccent::Blue,
                    "○ Disconnected".to_string(),
                    Some(format!(
                        "Click Connect to establish a persistent {} serial session.",
                        target.mcu_name()
                    )),
                ),
            };

            dialog_style::dialog_status_banner(
                ui,
                palette,
                banner_accent,
                &title_line,
                detail_line.as_deref(),
            );

            // 2. Serial Port & Protocol Settings Card
            dialog_style::dialog_section_card(
                ui,
                palette,
                Some("Serial Port & Protocol Settings"),
                |ui| {
                    let ports = serial::list_ports_cached(Duration::from_millis(1200));

                    egui::Grid::new("plc_conn_settings_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Target PLC")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            let mut chosen_target = target;
                            egui::ComboBox::from_id_salt("plc_conn_target_series_combo")
                                .width(220.0)
                                .selected_text(target.display_label())
                                .show_ui(ui, |ui| {
                                    for candidate in crate::target::PlcTarget::ALL {
                                        let s = candidate.to_series();
                                        let lbl = format!(
                                            "{} (X0..X{:o}, M0..M{}, T0..T{})",
                                            candidate.display_label(),
                                            s.max_x_index(),
                                            s.max_m_index(),
                                            s.max_t_index(),
                                        );
                                        if ui
                                            .selectable_label(chosen_target == candidate, lbl)
                                            .clicked()
                                        {
                                            chosen_target = candidate;
                                        }
                                    }
                                });
                            if chosen_target != target {
                                app.set_plc_target(chosen_target);
                                settings_changed = true;
                            }
                            ui.end_row();

                            ui.label(
                                RichText::new("Serial Port")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            ui.horizontal(|ui| {
                                let selected_text = if app.com_port.trim().is_empty() {
                                    "Auto-Detect".to_string()
                                } else {
                                    app.com_port.clone()
                                };
                                egui::ComboBox::from_id_salt("plc_conn_port_combo")
                                    .width(195.0)
                                    .selected_text(selected_text)
                                    .show_ui(ui, |ui| {
                                        if ui
                                            .selectable_value(
                                                &mut app.com_port,
                                                String::new(),
                                                "Auto-Detect",
                                            )
                                            .changed()
                                        {
                                            settings_changed = true;
                                        }
                                        ui.separator();
                                        for p in &ports {
                                            let disp = p.display();
                                            if ui
                                                .selectable_value(
                                                    &mut app.com_port,
                                                    p.name.clone(),
                                                    disp,
                                                )
                                                .changed()
                                            {
                                                settings_changed = true;
                                            }
                                        }
                                    });

                                if ui
                                    .button("Refresh")
                                    .on_hover_text("Re-enumerate available serial ports")
                                    .clicked()
                                {
                                    trigger_refresh = true;
                                }

                                let scan_lbl = if app.plc_conn_scan_in_progress {
                                    "Scanning..."
                                } else {
                                    "Auto-Detect PLC"
                                };
                                if ui
                                    .add_enabled(
                                        !app.plc_conn_scan_in_progress,
                                        egui::Button::new(scan_lbl),
                                    )
                                    .on_hover_text(
                                        "Scan all serial ports across 38400/9600/19200/57600/115200 7E1 to find Mitsubishi FX1N / FX3U",
                                    )
                                    .clicked()
                                {
                                    trigger_auto_scan = true;
                                }
                            });
                            ui.end_row();

                            ui.label(
                                RichText::new("Baud Rate")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("plc_conn_baud_combo")
                                    .width(100.0)
                                    .selected_text(&app.baud_rate)
                                    .show_ui(ui, |ui| {
                                        for &b in serial::FX_BAUD_LABELS {
                                            if ui
                                                .selectable_value(
                                                    &mut app.baud_rate,
                                                    b.to_string(),
                                                    b,
                                                )
                                                .changed()
                                            {
                                                settings_changed = true;
                                            }
                                        }
                                    });
                                ui.label(
                                    RichText::new("7-E-1 (7 data, Even parity, 1 stop, No flow)")
                                        .size(10.5)
                                        .color(palette.rung_text_dim),
                                );
                            });
                            ui.end_row();
                        });

                    ui.add_space(4.0);
                    if ui
                        .checkbox(
                            &mut app.auto_reconnect,
                            RichText::new("Auto-Reconnect on disconnect / PLC reset").size(11.5),
                        )
                        .changed()
                    {
                        settings_changed = true;
                    }
                },
            );

            // 3. Connection Test Card
            dialog_style::dialog_section_card(ui, palette, None, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Connection Test")
                            .strong()
                            .size(11.0)
                            .color(palette.accent_heading),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !app.plc_conn_scan_in_progress,
                                egui::Button::new("Connection Test")
                                    .corner_radius(CornerRadius::same(4)),
                            )
                            .on_hover_text(
                                "Send FX ENQ handshake + read Model ID + read RUN/STOP status",
                            )
                            .clicked()
                        {
                            trigger_test = true;
                        }
                    });
                });

                if let Some(ref res) = app.plc_conn_test_result {
                    ui.add_space(4.0);
                    match res {
                        Ok(probe) => {
                            ui.label(
                                RichText::new(format!(
                                    "OK — FX PLC detected on {} @ {} 7E1 | Model: {} | Mode: {} | Latency: {} ms",
                                    probe.port,
                                    probe.baud,
                                    probe.model_id_hex,
                                    probe.status.label(),
                                    probe.latency_ms
                                ))
                                .monospace()
                                .size(10.5)
                                .color(palette.accent_ok),
                            );
                        }
                        Err(err) => {
                            ui.label(
                                RichText::new(format!("Test Failed: {}", err))
                                    .monospace()
                                    .size(10.5)
                                    .color(palette.accent_danger),
                            );
                        }
                    }
                }
            });

            // 4. Primary Action Row
            ui.separator();
            ui.horizontal(|ui| {
                let is_active = app.plc_conn.is_connected()
                    || app.plc_conn.state().is_connecting_or_reconnecting();
                let (btn_lbl, btn_accent) = if is_active {
                    ("Disconnect", DialogAccent::Red)
                } else {
                    ("Connect", DialogAccent::Blue)
                };

                if ui
                    .add_enabled(
                        !app.plc_conn_scan_in_progress,
                        dialog_style::primary_button(btn_lbl, palette, btn_accent, 124.0),
                    )
                    .clicked()
                {
                    trigger_toggle_connect = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(dialog_style::secondary_button("Close", palette, 78.0))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });

    if close_clicked || !open {
        app.show_plc_connection_dialog = false;
    }

    if settings_changed {
        app.save_settings();
    }

    if trigger_refresh {
        let _ = serial::list_ports_cached(Duration::ZERO);
    }

    if trigger_auto_scan {
        app.start_plc_auto_scan();
    }

    if trigger_test {
        app.run_plc_connection_test();
    }

    if trigger_toggle_connect {
        app.toggle_plc_connection();
    }
}
