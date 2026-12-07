use std::time::Duration;

use egui::{Color32, CornerRadius, RichText, Stroke, Window};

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
    let mut close_clicked = false;
    let mut settings_changed = false;
    let mut trigger_refresh = false;
    let mut trigger_auto_scan = false;
    let mut trigger_test = false;
    let mut trigger_toggle_connect = false;
    let mut trigger_reconnect = false;

    let target = app.plc_target();
    let max_w = (ctx.content_rect().width() - 32.0).max(480.0);
    let target_w = 540.0_f32.min(max_w);

    Window::new(format!("PLC Connection Setup — {}", target.display_label()))
        .id(egui::Id::unique("plc_connection_setup_window"))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Blue))
        .min_width(target_w)
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            if dialog_style::draw_dialog_header_closable(
                ui,
                palette,
                DialogAccent::Blue,
                "PLC LINK",
                "PLC Connection Setup",
                Some(&format!("{} · Serial 7E1 Session", target.display_label())),
            ) {
                close_clicked = true;
            }

            // 1. Live Connection Status Banner
            let (banner_accent, title_line, detail_line) = match app.plc_conn.state() {
                PlcConnectionState::Connected(info) => (
                    DialogAccent::Green,
                    format!("● Connected — {} @ {} 7E1", info.port, info.baud),
                    Some(format!(
                        "{}  ·  ID: {} (D8001={})  ·  Mode: {}  ·  Latency: {} ms",
                        info.identity.short_label(),
                        info.model_id_hex,
                        info.identity.d8001,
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

            // 1b. Detected PLC Hardware & Spec Card (when connected)
            let mut switch_target_to: Option<crate::target::PlcTarget> = None;
            if let PlcConnectionState::Connected(info) = app.plc_conn.state() {
                dialog_style::dialog_section_card(
                    ui,
                    palette,
                    Some("Detected PLC Hardware & Spec"),
                    |ui| {
                        let wdt_str = info
                            .identity
                            .watchdog_ms
                            .map(|ms| format!("  ·  WDT: {} ms", ms))
                            .unwrap_or_default();
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{}{}  ·  Memory: {}",
                                    info.identity.short_label(),
                                    wdt_str,
                                    info.identity.memory_type_label(),
                                ))
                                .strong()
                                .size(11.0)
                                .color(palette.text_primary),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(&info.identity.spec_summary)
                                    .monospace()
                                    .size(10.0)
                                    .color(palette.rung_text_dim),
                            )
                            .wrap(),
                        );

                        if let Some(det) = info.identity.detected_series {
                            if det != target.to_series() {
                                let det_target = crate::target::PlcTarget::from_series(det);
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "⚠ Connected PLC is {} but project target is {}",
                                            det_target.mcu_name(),
                                            target.mcu_name()
                                        ))
                                        .size(10.5)
                                        .strong()
                                        .color(DialogAccent::Orange.color(palette)),
                                    );
                                    if ui
                                        .button(format!(
                                            "Switch Target to {}",
                                            det_target.mcu_name()
                                        ))
                                        .clicked()
                                    {
                                        switch_target_to = Some(det_target);
                                    }
                                });
                            }
                        }
                    },
                );
            }
            if let Some(new_target) = switch_target_to {
                app.set_plc_target(new_target);
                settings_changed = true;
            }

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
                                RichText::new("Programming Port Baud")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for &b in serial::FX_BAUD_LABELS {
                                        let hint = serial::baud_rate_hint(serial::parse_baud(b));
                                        if ui
                                            .selectable_label(
                                                app.baud_rate == b,
                                                RichText::new(b).monospace().size(11.0),
                                            )
                                            .on_hover_text(format!("{} bps · 7-E-1 ({})", b, hint))
                                            .clicked()
                                        {
                                            app.baud_rate = b.to_string();
                                            settings_changed = true;
                                        }
                                    }
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "7-E-1 (7 data, Even parity, 1 stop) · {}",
                                        serial::baud_rate_hint(serial::parse_baud(&app.baud_rate))
                                    ))
                                    .size(10.0)
                                    .color(palette.rung_text_dim),
                                );
                            });
                            ui.end_row();
                        });

                    if let PlcConnectionState::Connected(info) = app.plc_conn.state() {
                        let sel_baud = serial::parse_baud(&app.baud_rate);
                        let port_changed = !app.com_port.trim().is_empty()
                            && !serial::same_port(&info.port, &app.com_port);
                        if sel_baud != info.baud || port_changed {
                            ui.add_space(4.0);
                            egui::Frame::NONE
                                .fill(Color32::from_rgba_unmultiplied(230, 126, 34, 24))
                                .stroke(Stroke::new(1.0, palette.accent_warn))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "Active: {} @ {} 7E1  →  Selected: {} @ {} 7E1",
                                                info.port,
                                                info.baud,
                                                app.com_port_display(),
                                                sel_baud
                                            ))
                                            .monospace()
                                            .size(10.5)
                                            .color(palette.accent_warn),
                                        );
                                        if ui
                                            .add_enabled(
                                                !app.plc_conn_scan_in_progress,
                                                egui::Button::new(
                                                    RichText::new("Apply & Reconnect")
                                                        .size(10.5)
                                                        .strong(),
                                                )
                                                .corner_radius(CornerRadius::same(4)),
                                            )
                                            .clicked()
                                        {
                                            trigger_reconnect = true;
                                        }
                                    });
                                });
                        }
                    }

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
                    if ui
                        .checkbox(
                            &mut app.auto_switch_target,
                            RichText::new("Auto-switch Target PLC (FX1N / FX3U) on connect")
                                .size(11.5),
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
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "OK — {} detected on {} @ {} 7E1 | ID: {} (D8001={}) | Mode: {} | Latency: {} ms",
                                        probe.identity.short_label(),
                                        probe.port,
                                        probe.baud,
                                        probe.model_id_hex,
                                        probe.identity.d8001,
                                        probe.status.label(),
                                        probe.latency_ms
                                    ))
                                    .monospace()
                                    .size(10.5)
                                    .color(palette.accent_ok),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&probe.identity.spec_summary)
                                        .monospace()
                                        .size(10.0)
                                        .color(palette.rung_text_dim),
                                )
                                .wrap(),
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

            // 4. Primary Action Row (standardized: [Close] [Primary CTA] right-aligned)
            ui.separator();
            ui.horizontal(|ui| {
                let is_active = app.plc_conn.is_connected()
                    || app.plc_conn.state().is_connecting_or_reconnecting();
                let (btn_lbl, btn_accent) = if is_active {
                    ("Disconnect", DialogAccent::Red)
                } else {
                    ("Connect", DialogAccent::Blue)
                };

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !app.plc_conn_scan_in_progress,
                            dialog_style::primary_button(btn_lbl, palette, btn_accent, 124.0),
                        )
                        .clicked()
                    {
                        trigger_toggle_connect = true;
                    }

                    if ui
                        .add(dialog_style::secondary_button("Close", palette, 78.0))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });

    if close_clicked {
        app.show_plc_connection_dialog = false;
    }

    if settings_changed {
        app.save_settings();
    }

    if trigger_reconnect {
        app.connect_plc();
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
