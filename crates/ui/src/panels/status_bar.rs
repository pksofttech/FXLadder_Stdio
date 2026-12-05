use egui::{Color32, CornerRadius, Margin, RichText, Ui};
use fxladder_core::SimState;
use crate::app::{CanvasApp, WorkMode};

pub fn render(ui: &mut Ui, app: &mut CanvasApp) {
    let palette = app.theme.palette();
    let pill_alpha = if app.theme.is_light() { 28 } else { 36 };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;

        // --- LEFT ZONE ---
        // 1. Compact Colored Mode Pill
        let (pill_text, pill_fg, pill_tooltip): (&str, Color32, Option<String>) =
            match app.work_mode {
                WorkMode::Edit => ("EDIT", palette.accent_heading, None),
                WorkMode::Simulator => match app.doc.simulator.state {
                    SimState::Running => ("● SIM RUN", palette.accent_ok, None),
                    SimState::Step => ("SIM STEP", palette.accent_warn, None),
                    SimState::Stopped => ("SIM PAUSED", palette.accent_heading, None),
                },
                WorkMode::OnlineDebug => {
                    if !app.is_hw_online_connected() {
                        (
                            "ONLINE · OFFLINE",
                            palette.accent_warn,
                            Some("Disconnected — auto-reconnecting...".to_string()),
                        )
                    } else if app.plc_remote_running {
                        let active_baud = app
                            .plc_conn
                            .state()
                            .connected_info()
                            .map(|i| i.baud)
                            .unwrap_or_else(|| crate::serial::parse_baud(&app.baud_rate));
                        (
                            "● ONLINE · RUN",
                            palette.accent_ok,
                            Some(format!("{} ({} 7E1)", app.plc_target().mcu_name(), active_baud)),
                        )
                    } else {
                        (
                            "ONLINE · STOP",
                            palette.accent_warn,
                            Some(format!("{} STOPPED", app.plc_target().mcu_name())),
                        )
                    }
                }
            };

        let pill_bg =
            Color32::from_rgba_unmultiplied(pill_fg.r(), pill_fg.g(), pill_fg.b(), pill_alpha);
        let pill_resp = egui::Frame::NONE
            .fill(pill_bg)
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::symmetric(6, 1))
            .show(ui, |ui| {
                ui.label(RichText::new(pill_text).size(11.0).strong().color(pill_fg));
            })
            .response;
        if let Some(tip) = pill_tooltip {
            pill_resp.on_hover_text(tip);
        }

        // 2. Clickable Target PLC Series Pill (FX3U ↔ FX1N) + Live PLC Connection Segment
        let target = app.plc_target();
        let series = target.to_series();
        let next_target = target.toggle();
        let series_fg = match target {
            crate::target::PlcTarget::Fx3u => palette.accent_heading,
            crate::target::PlcTarget::Fx1n => palette.accent_warn,
        };
        let series_bg =
            Color32::from_rgba_unmultiplied(series_fg.r(), series_fg.g(), series_fg.b(), pill_alpha);
        let series_btn = egui::Button::new(
            RichText::new(target.mcu_name())
                .monospace()
                .strong()
                .size(10.5)
                .color(series_fg),
        )
        .fill(series_bg)
        .stroke(egui::Stroke::new(0.8, series_fg.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(3))
        .min_size(egui::vec2(38.0, 16.0));
        let series_tip = format!(
            "Target PLC: {}\nX0..X{:o} · Y0..Y{:o} · M0..M{} · T0..T{} · C0..C{} · D0..D{}\nClick (or right-click) to switch to {}",
            target.display_label(),
            series.max_x_index(),
            series.max_y_index(),
            series.max_m_index(),
            series.max_t_index(),
            series.max_c_index(),
            series.max_d_index(),
            next_target.mcu_name(),
        );
        let series_resp = ui
            .add(series_btn)
            .on_hover_text(series_tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if series_resp.clicked() || series_resp.secondary_clicked() {
            app.set_plc_target(next_target);
        }

        let (hw_text, hw_color, hw_tooltip) = match app.plc_conn.state() {
            crate::plc_connection::PlcConnectionState::Connected(info) => (
                format!(
                    "● {} · {} @ {} · {}",
                    target.mcu_name(),
                    info.port,
                    info.baud,
                    info.status.label()
                ),
                if info.status.is_running() {
                    palette.accent_ok
                } else {
                    palette.accent_warn
                },
                format!(
                    "Connected: {} ({})\nModel ID: {} (D8001={}) | Mode: {} | Latency: {} ms\nSpec: {}\nClick to open PLC Connection Setup",
                    info.identity.short_label(),
                    target.link_description(),
                    info.model_id_hex,
                    info.identity.d8001,
                    info.status.label(),
                    info.latency_ms,
                    info.identity.spec_summary,
                ),
            ),
            crate::plc_connection::PlcConnectionState::Reconnecting {
                port_hint,
                baud,
                attempt,
                last_error,
            } => (
                format!("◌ Reconnecting (#{})...", attempt),
                palette.accent_warn,
                format!(
                    "Reconnecting to {} @ {} 7E1\nLast error: {}\nClick to open PLC Connection Setup",
                    port_hint, baud, last_error
                ),
            ),
            crate::plc_connection::PlcConnectionState::Connecting { port_hint, baud } => (
                "◌ Connecting...".to_string(),
                palette.accent_warn,
                format!(
                    "Connecting to {} @ {} 7E1...\nClick to open PLC Connection Setup",
                    port_hint, baud
                ),
            ),
            crate::plc_connection::PlcConnectionState::Error(err) => (
                format!(
                    "○ Disconnected · {} @ {}",
                    app.com_port_display(),
                    app.baud_rate
                ),
                palette.accent_danger,
                format!(
                    "Connection error: {}\nClick to open PLC Connection Setup",
                    err
                ),
            ),
            crate::plc_connection::PlcConnectionState::Disconnected => (
                format!(
                    "○ Disconnected · {} @ {}",
                    app.com_port_display(),
                    app.baud_rate
                ),
                palette.rung_text_dim,
                format!(
                    "{}\n{}\nClick to open PLC Connection Setup",
                    app.doc.program.hardware,
                    target.link_description()
                ),
            ),
        };
        let hw_resp = ui
            .add(
                egui::Label::new(RichText::new(hw_text).size(11.0).color(hw_color))
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(hw_tooltip)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hw_resp.clicked() {
            app.open_plc_connection_dialog();
        }

        // 2b. Clickable PKS Factory Simulator Status Pill (Simulator mode or active bridge)
        let pks_running = app.factory_io_bridge.is_running();
        if app.work_mode == WorkMode::Simulator || pks_running {
            let (pks_connected, pks_status, pks_tx, pks_rx, pks_err, pks_lat) = app
                .factory_io_bridge
                .shared()
                .lock()
                .map(|g| {
                    (
                        g.connected,
                        g.status_text.clone(),
                        g.tx_count,
                        g.rx_count,
                        g.error_count,
                        g.latency_ms,
                    )
                })
                .unwrap_or((false, "Disconnected".to_string(), 0, 0, 0, 0));

            let (pks_text, pks_fg) = if pks_running && pks_connected {
                (
                    format!("● PKS Sim :{} · {}ms", app.factory_io_cfg.port, pks_lat),
                    palette.accent_ok,
                )
            } else if pks_running {
                (
                    format!("◌ PKS Sim :{}", app.factory_io_cfg.port),
                    palette.accent_warn,
                )
            } else {
                ("○ PKS Sim".to_string(), palette.rung_text_dim)
            };

            let pks_bg = Color32::from_rgba_unmultiplied(
                pks_fg.r(),
                pks_fg.g(),
                pks_fg.b(),
                if pks_running { pill_alpha } else { pill_alpha / 2 },
            );
            let pks_btn = egui::Button::new(
                RichText::new(pks_text)
                    .monospace()
                    .strong()
                    .size(10.5)
                    .color(pks_fg),
            )
            .fill(pks_bg)
            .stroke(egui::Stroke::new(0.8, pks_fg.gamma_multiply(0.55)))
            .corner_radius(CornerRadius::same(3))
            .min_size(egui::vec2(62.0, 16.0));

            let active_role = app
                .factory_io_bridge
                .active_role()
                .unwrap_or(app.factory_io_cfg.role);
            let pks_tip = format!(
                "PKS Factory Simulator — Modbus TCP Bridge ({})\nEndpoint: {}:{} (Unit {})\nStatus: {}\nTX: {} · RX: {} · Err: {} · Latency: {} ms\nClick to open PKS Factory Simulator Bridge",
                active_role.short_label(),
                app.factory_io_cfg.host,
                app.factory_io_cfg.port,
                app.factory_io_cfg.unit_id,
                pks_status,
                pks_tx,
                pks_rx,
                pks_err,
                pks_lat,
            );

            if ui
                .add(pks_btn)
                .on_hover_text(pks_tip)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                app.show_factory_io_dialog = true;
            }
        }

        // 3. Scan & Cycle Readout (non-Edit modes only)
        if app.work_mode != WorkMode::Edit {
            let (scan_cnt, cycle_ms) = if app.online_mode && app.online_target_hw {
                let sc = if app.is_hw_online_connected() {
                    app.latest_snapshot
                        .as_ref()
                        .map_or(0, |s| s.scan_count as u64)
                } else {
                    0
                };
                (sc, 10u32) // Deterministic 10ms scan cycle on hardware (SCAN_CYCLE_MS)
            } else {
                (app.doc.simulator.scan_count, app.doc.simulator.cycle_time_ms)
            };
            ui.label(RichText::new("·").size(11.0).color(palette.rung_text_dim));
            ui.label(
                RichText::new(format!("Scans: {} · {}ms", scan_cnt, cycle_ms))
                    .size(11.0)
                    .color(palette.rung_text_dim),
            );
        }

        // 4. Accumulator Readout (active Simulator or Online)
        if app.online_mode || app.doc.simulator.is_active() {
            let (acc_b, acc_w) = if app.online_mode && app.online_target_hw {
                if app.is_hw_online_connected() {
                    if let Some(snap) = app.latest_snapshot.as_ref() {
                        (snap.acc_bool, snap.acc_word)
                    } else {
                        (false, 0)
                    }
                } else {
                    (false, 0)
                }
            } else {
                (app.doc.simulator.acc_bool, app.doc.simulator.acc_word)
            };
            ui.label(RichText::new("·").size(11.0).color(palette.rung_text_dim));
            ui.label(
                RichText::new(format!("ACC: {} | {}", u8::from(acc_b), acc_w))
                    .monospace()
                    .size(11.0)
                    .color(if acc_b {
                        palette.accent_ok
                    } else {
                        palette.accent_heading
                    }),
            );
        }

        // --- RIGHT ZONE ---
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // 1. Compact Zoom Micro-Controls: [Fit] [−] [100%] [+]
            let micro_btn = |text: &str| {
                egui::Button::new(
                    RichText::new(text)
                        .monospace()
                        .size(11.0)
                        .color(palette.text_primary),
                )
                .fill(palette.card_bg)
                .stroke(egui::Stroke::new(0.8, palette.card_border))
                .corner_radius(CornerRadius::same(3))
                .min_size(egui::vec2(18.0, 16.0))
            };

            if ui
                .add(micro_btn("+"))
                .on_hover_text("Zoom in (Ctrl + =)")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                let next = app.canvas.target_zoom * 1.15;
                app.canvas.set_target_zoom(next, None);
            }

            let zoom_resp = ui
                .add(
                    egui::Label::new(
                        RichText::new(format!("{:.0}%", app.canvas.zoom * 100.0))
                            .monospace()
                            .size(11.0)
                            .color(palette.text_primary),
                    )
                    .sense(egui::Sense::click()),
                )
                .on_hover_text("Click to reset zoom & pan (100%)")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if zoom_resp.clicked() {
                app.canvas.reset_view();
            }

            if ui
                .add(micro_btn("−"))
                .on_hover_text("Zoom out (Ctrl + -)")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                let next = app.canvas.target_zoom / 1.15;
                app.canvas.set_target_zoom(next, None);
            }

            if ui
                .add(micro_btn("Fit"))
                .on_hover_text("Fit L1–L2 width to viewport (or double-click middle mouse button)")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                let sz = app.canvas.last_viewport_size;
                app.canvas.fit_width_to_viewport(&app.doc, sz);
            }

            ui.label(RichText::new("·").size(11.0).color(palette.rung_text_dim));

            // 2. Clickable Mouse Wheel Mode Pill
            let wheel_pill = egui::Button::new(
                RichText::new(app.mouse_wheel_mode.short_label())
                    .size(11.0)
                    .color(palette.text_primary),
            )
            .fill(palette.card_bg)
            .stroke(egui::Stroke::new(0.8, palette.card_border))
            .corner_radius(CornerRadius::same(3))
            .min_size(egui::vec2(0.0, 16.0));
            let wheel_resp = ui
                .add(wheel_pill)
                .on_hover_text(
                    "Mouse Wheel Mode (click to switch)\n\
                     • PLC/IDE: Wheel = Scroll, Shift+Wheel = Pan H, Ctrl+Wheel = Zoom\n\
                     • CAD: Wheel = Zoom, Shift+Wheel = Scroll\n\
                     • Middle/Right Drag or Space+Drag = Pan\n\
                     • Middle Double-Click = Fit Width / Reset 100%",
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if wheel_resp.clicked() {
                let next_mode = app.mouse_wheel_mode.toggle();
                app.set_mouse_wheel_mode(next_mode);
            }

            // 3. Active Tool
            ui.label(RichText::new("·").size(11.0).color(palette.rung_text_dim));
            ui.label(
                RichText::new(app.active_tool.name())
                    .size(11.0)
                    .color(palette.rung_text_dim),
            );

            // 4. Selected Network
            if let Some(r_idx) = app.doc.selected_rung_idx {
                ui.label(RichText::new("·").size(11.0).color(palette.rung_text_dim));
                ui.label(
                    RichText::new(format!("Network #{:02}", r_idx + 1))
                        .size(11.0)
                        .color(palette.rung_text_dim),
                );
            }
        });
    });
}
