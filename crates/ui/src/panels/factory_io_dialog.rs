//! PKS Factory Simulator — Dual-Role Modbus TCP Bridge Configuration & Live Monitor Dialog.

use std::time::Duration;

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Ui, Vec2, Window};

use crate::app::{CanvasApp, WorkMode};
use crate::modbus_tcp::{
    offset_plc_device, validate_plc_device_range, BridgePreset, FactoryIoConfig, FactoryIoShared,
    ModbusMapKind, ModbusMappingRule, ModbusTcpRole, MAX_FACTORY_IO_AI, MAX_FACTORY_IO_AO,
    MAX_FACTORY_IO_DI, MAX_FACTORY_IO_DO,
};
use crate::panels::dialog_style::{
    dialog_section_card, dialog_status_banner, dialog_window_frame, draw_dialog_header_closable,
    primary_button, secondary_button, segmented_tabs, DialogAccent,
};
use crate::theme::ThemePalette;

fn format_octal_range(prefix: char, count: usize) -> String {
    if count == 0 {
        "Disabled".to_string()
    } else if count == 1 {
        format!("{}0", prefix)
    } else {
        format!("{}0..{}{:o}", prefix, prefix, count - 1)
    }
}

fn format_word_range(base: u16, count: usize) -> String {
    if count == 0 {
        "Disabled".to_string()
    } else if count == 1 {
        format!("D{}", base)
    } else {
        format!("D{}..D{}", base, base as usize + count - 1)
    }
}

fn format_modbus_range(base: u16, count: usize) -> String {
    if count == 0 {
        "—".to_string()
    } else if count == 1 {
        format!("{}", base)
    } else {
        format!("{}..{}", base, base as usize + count - 1)
    }
}

fn draw_quick_chip(ui: &mut Ui, palette: ThemePalette, label: &str, selected: bool) -> bool {
    let chip = egui::Button::new(
        RichText::new(label)
            .monospace()
            .size(10.5)
            .color(if selected {
                palette.accent_heading
            } else {
                palette.text_primary
            }),
    )
    .fill(if selected {
        palette.tab_selected_bg
    } else {
        palette.card_bg
    })
    .stroke(Stroke::new(
        1.0,
        if selected {
            palette.accent_heading
        } else {
            palette.card_border
        },
    ))
    .corner_radius(CornerRadius::same(3));
    ui.add(chip).clicked()
}

fn draw_led_strip(
    ui: &mut Ui,
    palette: ThemePalette,
    label: &str,
    prefix: char,
    bits: &[bool],
    count: usize,
    on_fill: Color32,
) {
    if count == 0 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
        ui.label(
            RichText::new(label)
                .monospace()
                .strong()
                .size(10.5)
                .color(palette.rung_text_dim),
        );
        for (i, &val) in bits.iter().take(count).enumerate() {
            let tag = format!("{}{:o}", prefix, i);
            let (bg, fg, border) = if val {
                (on_fill, Color32::WHITE, on_fill)
            } else {
                (palette.card_bg, palette.rung_text_dim, palette.card_border)
            };
            egui::Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(CornerRadius::same(3))
                .inner_margin(Margin::symmetric(4, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(tag).monospace().strong().size(9.5).color(fg));
                });
        }
    });
}

fn draw_live_status_banner(
    ui: &mut Ui,
    palette: ThemePalette,
    accent: DialogAccent,
    title: &str,
    detail: &str,
    show_reset: bool,
) -> bool {
    let accent_col = accent.color(palette);
    let mut reset_clicked = false;
    let resp = egui::Frame::NONE
        .fill(accent_col.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, accent_col.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin {
            left: 13,
            right: 10,
            top: 7,
            bottom: 7,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .strong()
                                .size(11.5)
                                .color(accent_col),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(detail)
                                .monospace()
                                .size(10.0)
                                .color(palette.text_primary),
                        )
                        .wrap(),
                    );
                });
                if show_reset {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = egui::Button::new(
                            RichText::new("Reset Stats")
                                .size(10.0)
                                .color(palette.text_primary),
                        )
                        .fill(palette.card_bg)
                        .stroke(Stroke::new(1.0, palette.card_border))
                        .corner_radius(CornerRadius::same(3));
                        if ui
                            .add(btn)
                            .on_hover_text("Reset TX / RX / Error counters")
                            .clicked()
                        {
                            reset_clicked = true;
                        }
                    });
                }
            });
        });

    let r = resp.response.rect;
    let stripe_rect = egui::Rect::from_min_max(r.min, egui::pos2(r.min.x + 3.0, r.max.y));
    ui.painter().rect_filled(
        stripe_rect,
        CornerRadius {
            nw: 5,
            sw: 5,
            ne: 0,
            se: 0,
        },
        accent_col,
    );
    reset_clicked
}

pub fn render(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.show_factory_io_dialog {
        return;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.show_factory_io_dialog = false;
        return;
    }

    let is_running = app.factory_io_bridge.is_running();
    if is_running {
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    let snap: FactoryIoShared = app
        .factory_io_bridge
        .shared()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();

    let palette = app.theme.palette();
    let mut close_clicked = false;
    let mut toggle_bridge = false;
    let mut restart_bridge = false;
    let mut run_probe = false;
    let mut reset_stats = false;
    let mut reset_defaults = false;
    let mut start_sim_now = false;
    let mut config_changed = false;
    let mut clear_probe = false;

    let max_w = (ctx.content_rect().width() - 32.0).max(560.0);
    let target_w = 680.0_f32.min(max_w);
    let scroll_max_h = (ctx.content_rect().height() - 210.0).clamp(240.0, 480.0);

    Window::new("PKS Factory Simulator — Modbus TCP Bridge")
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_window_frame(palette, DialogAccent::Blue))
        .min_width(target_w)
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 7.0);

            // 1. Pinned Dialog Header
            if draw_dialog_header_closable(
                ui,
                palette,
                DialogAccent::Blue,
                "PKS SIM",
                "PKS Factory Simulator Bridge",
                Some("Dual-Role Modbus TCP Bridge for Mitsubishi FX Local Simulator (default 127.0.0.1:1502)"),
            ) {
                close_clicked = true;
            }

            // 2. Pinned Live Status Banner
            let active_role = app
                .factory_io_bridge
                .active_role()
                .unwrap_or(app.factory_io_cfg.role);
            let (banner_accent, banner_title, banner_detail) = if is_running && snap.connected {
                let peer = snap
                    .peer_addr
                    .clone()
                    .unwrap_or_else(|| format!("{}:{}", app.factory_io_cfg.host, app.factory_io_cfg.port));
                if let Some(ref err) = snap.last_error {
                    (
                        DialogAccent::Orange,
                        format!("● Connected ({}) — {}", active_role.short_label(), peer),
                        format!(
                            "TX: {}  ·  RX: {}  ·  Err: {}  ·  Latency: {} ms  ·  ⚠ {}",
                            snap.tx_count, snap.rx_count, snap.error_count, snap.latency_ms, err
                        ),
                    )
                } else {
                    (
                        DialogAccent::Green,
                        format!("● Connected ({}) — {}", active_role.short_label(), peer),
                        format!(
                            "TX: {}  ·  RX: {}  ·  Err: {}  ·  Latency: {} ms",
                            snap.tx_count, snap.rx_count, snap.error_count, snap.latency_ms
                        ),
                    )
                }
            } else if is_running && snap.listening {
                (
                    DialogAccent::Orange,
                    format!("◌ {}", snap.status_text),
                    format!(
                        "Waiting for Modbus TCP Client  ·  TX: {}  ·  RX: {}  ·  Err: {}",
                        snap.tx_count, snap.rx_count, snap.error_count
                    ),
                )
            } else if let Some(ref err) = snap.last_error {
                if is_running {
                    (
                        DialogAccent::Orange,
                        format!("◌ {}", snap.status_text),
                        format!("Err: {}  ·  Last error: {}", snap.error_count, err),
                    )
                } else {
                    (
                        DialogAccent::Red,
                        "✕ Bridge Error".to_string(),
                        format!("Err: {}  ·  {}", snap.error_count, err),
                    )
                }
            } else if is_running {
                (
                    DialogAccent::Orange,
                    format!("◌ {}", snap.status_text),
                    format!(
                        "Attempting Modbus TCP handshake...  ·  TX: {}  ·  RX: {}  ·  Err: {}",
                        snap.tx_count, snap.rx_count, snap.error_count
                    ),
                )
            } else {
                (
                    DialogAccent::Blue,
                    "○ Disconnected".to_string(),
                    format!(
                        "Ready ({}) — {}:{} (Unit {})  ·  Click {} to start bridge.",
                        app.factory_io_cfg.role.short_label(),
                        app.factory_io_cfg.host,
                        app.factory_io_cfg.port,
                        app.factory_io_cfg.unit_id,
                        match app.factory_io_cfg.role {
                            ModbusTcpRole::Client => "Connect",
                            ModbusTcpRole::Server => "Start Server",
                        }
                    ),
                )
            };

            let show_reset =
                is_running || snap.tx_count > 0 || snap.rx_count > 0 || snap.error_count > 0;
            if draw_live_status_banner(
                ui,
                palette,
                banner_accent,
                &banner_title,
                &banner_detail,
                show_reset,
            ) {
                reset_stats = true;
            }

            // Inline warning strip when bridge is active while local Simulator is Stopped
            if is_running && !app.doc.simulator.is_running() && !app.doc.simulator.is_step() {
                let warn_col = DialogAccent::Orange.color(palette);
                egui::Frame::NONE
                    .fill(warn_col.gamma_multiply(0.14))
                    .stroke(Stroke::new(1.0, warn_col.gamma_multiply(0.60)))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    "⚠ Local Simulator is STOPPED — outputs (Y / AO) are held OFF",
                                )
                                .strong()
                                .size(11.0)
                                .color(warn_col),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let run_btn = egui::Button::new(
                                        RichText::new("▶ Run Simulator")
                                            .strong()
                                            .size(10.5)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(DialogAccent::Green.button_fill(palette))
                                    .stroke(Stroke::new(1.0, palette.accent_ok))
                                    .corner_radius(CornerRadius::same(4));
                                    if ui.add(run_btn).clicked() {
                                        start_sim_now = true;
                                    }
                                },
                            );
                        });
                    });
            }

            // 3. Segmented 3-Tab Bar
            let custom_cnt = app.factory_io_cfg.custom_mappings.len();
            let mapping_tab_label = if custom_cnt > 0 {
                format!("I/O Mapping ({})", custom_cnt)
            } else {
                "I/O Mapping".to_string()
            };
            let monitor_live = is_running && snap.connected;
            let monitor_tab_label = if monitor_live {
                "● Live Monitor"
            } else {
                "Live Monitor"
            };
            let tabs = [
                (0u8, "Connection", None),
                (1u8, mapping_tab_label.as_str(), None),
                (
                    2u8,
                    monitor_tab_label,
                    if monitor_live {
                        Some(palette.accent_ok)
                    } else {
                        None
                    },
                ),
            ];
            segmented_tabs(ui, palette, &tabs, &mut app.factory_io_dialog_tab);

            // 4. Scrollable Tab Body (keeps Header + Footer pinned)
            egui::ScrollArea::vertical()
                .id_salt("pks_factory_sim_dialog_scroll")
                .max_height(scroll_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    match app.factory_io_dialog_tab {
                        0 => render_connection_tab(
                            ui,
                            app,
                            palette,
                            is_running,
                            &mut config_changed,
                            &mut clear_probe,
                        ),
                        1 => render_mapping_tab(
                            ui,
                            app,
                            palette,
                            is_running,
                            &mut config_changed,
                            &mut clear_probe,
                        ),
                        _ => render_live_monitor_tab(
                            ui,
                            app,
                            palette,
                            is_running,
                            &snap,
                            &mut toggle_bridge,
                        ),
                    }
                });

            ui.separator();

            // 5. Pinned Footer Action Bar (standardized: secondary actions left, [Close] [Primary CTA] right)
            ui.horizontal(|ui| {
                let test_enabled = !(is_running && active_role == ModbusTcpRole::Server);
                let test_tip = if !test_enabled {
                    "Server is already bound to this port — stop server first to probe port availability"
                } else {
                    match app.factory_io_cfg.role {
                        ModbusTcpRole::Client => {
                            "Send a 1-shot Modbus TCP handshake to verify connectivity and latency"
                        }
                        ModbusTcpRole::Server => {
                            "Check whether the configured bind address and port are free"
                        }
                    }
                };
                if ui
                    .add_enabled(test_enabled, secondary_button("Test", palette, 68.0))
                    .on_hover_text(test_tip)
                    .clicked()
                {
                    run_probe = true;
                }

                if is_running {
                    if ui
                        .add(secondary_button("Apply & Reconnect", palette, 128.0))
                        .on_hover_text("Restart the Modbus TCP bridge with current settings")
                        .clicked()
                    {
                        restart_bridge = true;
                    }
                } else if ui
                    .add(secondary_button("Reset Defaults", palette, 108.0))
                    .on_hover_text("Restore default PKS Factory Simulator settings (127.0.0.1:1502)")
                    .clicked()
                {
                    reset_defaults = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (cta_label, cta_accent) = if is_running {
                        match active_role {
                            ModbusTcpRole::Client => ("Disconnect", DialogAccent::Red),
                            ModbusTcpRole::Server => ("Stop Server", DialogAccent::Red),
                        }
                    } else {
                        match app.factory_io_cfg.role {
                            ModbusTcpRole::Client => ("Connect", DialogAccent::Blue),
                            ModbusTcpRole::Server => ("Start Server", DialogAccent::Blue),
                        }
                    };
                    if ui
                        .add(primary_button(cta_label, palette, cta_accent, 114.0))
                        .clicked()
                    {
                        toggle_bridge = true;
                    }

                    if ui.add(secondary_button("Close", palette, 72.0)).clicked() {
                        close_clicked = true;
                    }
                });
            });
        });

    if clear_probe {
        app.factory_io_probe_result = None;
    }
    if reset_defaults {
        app.factory_io_cfg = FactoryIoConfig::default();
        app.factory_io_probe_result = None;
        config_changed = true;
    }
    if config_changed {
        app.save_settings();
    }
    if reset_stats {
        app.factory_io_bridge.reset_counters();
    }
    if start_sim_now {
        if app.work_mode != WorkMode::Simulator {
            app.set_work_mode(WorkMode::Simulator);
        }
        app.doc.start_simulation();
    }
    if run_probe {
        app.run_factory_io_probe();
        app.factory_io_dialog_tab = 0;
    }
    if restart_bridge {
        app.restart_factory_io_bridge();
    } else if toggle_bridge {
        app.toggle_factory_io_bridge();
    }
    if close_clicked {
        app.show_factory_io_dialog = false;
    }
}

fn render_connection_tab(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    is_running: bool,
    config_changed: &mut bool,
    clear_probe: &mut bool,
) {
    // Card 1: Quick Presets
    dialog_section_card(ui, palette, Some("Quick Presets"), |ui| {
        let active_preset = app.factory_io_cfg.active_preset();
        ui.add_enabled_ui(!is_running, |ui| {
            ui.horizontal_wrapped(|ui| {
                let presets = [
                    (BridgePreset::PksFactorySim, "PKS Factory Sim ★"),
                    (BridgePreset::FxStandard, "FX Standard (24 DI / 16 DO)"),
                    (BridgePreset::ScadaHmi, "SCADA / HMI (M0 + D0)"),
                ];
                for (preset, label) in presets {
                    let selected = active_preset == Some(preset);
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .size(10.5)
                            .strong()
                            .color(if selected {
                                palette.accent_heading
                            } else {
                                palette.text_primary
                            }),
                    )
                    .fill(if selected {
                        palette.tab_selected_bg
                    } else {
                        palette.card_bg
                    })
                    .stroke(Stroke::new(
                        if selected { 1.2 } else { 1.0 },
                        if selected {
                            palette.accent_heading
                        } else {
                            palette.card_border
                        },
                    ))
                    .corner_radius(CornerRadius::same(4));
                    if ui.add(btn).clicked() {
                        match preset {
                            BridgePreset::PksFactorySim => {
                                app.factory_io_cfg.apply_preset_pks_factory_sim();
                            }
                            BridgePreset::FxStandard => {
                                app.factory_io_cfg.apply_preset_fx_standard();
                            }
                            BridgePreset::ScadaHmi => {
                                app.factory_io_cfg.apply_preset_scada_hmi();
                            }
                        }
                        *config_changed = true;
                        *clear_probe = true;
                    }
                }
            });
        });

        ui.add_space(4.0);
        let preset_summary = match active_preset {
            Some(BridgePreset::PksFactorySim) => {
                "Active: PKS Factory Simulator default — 16 DI (X0..X17), 16 DO (Y0..Y17), 8 AI (D100..D107), 8 AO (D200..D207) @ :1502"
            }
            Some(BridgePreset::FxStandard) => {
                "Active: FX Standard Full I/O — 24 DI (X0..X27), 16 DO (Y0..Y17), 8 AI (D100..D107), 8 AO (D200..D207)"
            }
            Some(BridgePreset::ScadaHmi) => {
                "Active: SCADA / HMI — Custom Coils 0..15 ↔ M0..M15 and Holding Registers 0..15 ↔ D0..D15"
            }
            None => "Custom I/O mapping configuration (edit counts or offsets in the I/O Mapping tab)",
        };
        ui.add(
            egui::Label::new(
                RichText::new(preset_summary)
                    .size(10.0)
                    .color(palette.rung_text_dim),
            )
            .wrap(),
        );
    });

    // Card 2: Connection & Role
    dialog_section_card(ui, palette, Some("Connection & Role"), |ui| {
        ui.add_enabled_ui(!is_running, |ui| {
            // Segmented Role Selector
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Bridge Role")
                        .size(11.5)
                        .color(palette.text_primary),
                );
                ui.add_space(6.0);
                for role in [ModbusTcpRole::Client, ModbusTcpRole::Server] {
                    let selected = app.factory_io_cfg.role == role;
                    let btn = egui::Button::new(
                        RichText::new(role.label())
                            .size(11.0)
                            .strong()
                            .color(if selected {
                                palette.text_primary
                            } else {
                                palette.rung_text_dim
                            }),
                    )
                    .fill(if selected {
                        palette.tab_selected_bg
                    } else {
                        palette.card_bg
                    })
                    .stroke(Stroke::new(
                        if selected { 1.2 } else { 1.0 },
                        if selected {
                            palette.accent_heading
                        } else {
                            palette.card_border
                        },
                    ))
                    .corner_radius(CornerRadius::same(4));
                    if ui.add(btn).clicked() && !selected {
                        app.factory_io_cfg.role = role;
                        *config_changed = true;
                        *clear_probe = true;
                    }
                }
            });

            // Direction diagram strip
            ui.add_space(4.0);
            let direction_text = match app.factory_io_cfg.role {
                ModbusTcpRole::Client => "FXLadder Studio (Client)  ──▶  PKS Factory Sim (Server)",
                ModbusTcpRole::Server => "PKS Factory Sim (Client)  ──▶  FXLadder Studio (Server)",
            };
            egui::Frame::NONE
                .fill(palette.card_bg)
                .stroke(Stroke::new(1.0, palette.card_border))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(direction_text)
                            .monospace()
                            .size(10.5)
                            .color(palette.accent_heading),
                    );
                });

            ui.add_space(6.0);

            egui::Grid::new("pks_factory_sim_conn_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .min_col_width(116.0)
                .show(ui, |ui| {
                    // Host / Bind Address
                    let host_label = match app.factory_io_cfg.role {
                        ModbusTcpRole::Client => "Server Host",
                        ModbusTcpRole::Server => "Bind Address",
                    };
                    ui.label(
                        RichText::new(host_label)
                            .size(11.5)
                            .color(palette.text_primary),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut app.factory_io_cfg.host)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text("127.0.0.1")
                                    .desired_width(160.0),
                            )
                            .changed()
                        {
                            *config_changed = true;
                            *clear_probe = true;
                        }
                        let host_chips: &[&str] = match app.factory_io_cfg.role {
                            ModbusTcpRole::Client => &["127.0.0.1", "localhost"],
                            ModbusTcpRole::Server => &["127.0.0.1", "localhost", "0.0.0.0"],
                        };
                        for &h in host_chips {
                            let is_cur = app.factory_io_cfg.host.trim() == h;
                            if draw_quick_chip(ui, palette, h, is_cur) && !is_cur {
                                app.factory_io_cfg.host = h.to_string();
                                *config_changed = true;
                                *clear_probe = true;
                            }
                        }
                    });
                    ui.end_row();

                    // TCP Port
                    ui.label(
                        RichText::new("TCP Port")
                            .size(11.5)
                            .color(palette.text_primary),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(
                                egui::DragValue::new(&mut app.factory_io_cfg.port)
                                    .range(1..=65535)
                                    .speed(1),
                            )
                            .changed()
                        {
                            *config_changed = true;
                            *clear_probe = true;
                        }
                        for &(chip_lbl, port_val) in
                            &[("1502", 1502u16), ("502", 502u16), ("5020", 5020u16)]
                        {
                            let is_cur = app.factory_io_cfg.port == port_val;
                            if draw_quick_chip(ui, palette, chip_lbl, is_cur) && !is_cur {
                                app.factory_io_cfg.port = port_val;
                                *config_changed = true;
                                *clear_probe = true;
                            }
                        }
                    });
                    ui.end_row();

                    // Unit ID
                    ui.label(
                        RichText::new("Unit ID (Slave)")
                            .size(11.5)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.unit_id)
                                .range(1..=247)
                                .speed(1),
                        )
                        .changed()
                    {
                        *config_changed = true;
                        *clear_probe = true;
                    }
                    ui.end_row();

                    // Poll Interval (Client mode)
                    if app.factory_io_cfg.role == ModbusTcpRole::Client {
                        ui.label(
                            RichText::new("Poll Interval")
                                .size(11.5)
                                .color(palette.text_primary),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.poll_interval_ms)
                                        .range(10..=500)
                                        .speed(5)
                                        .suffix(" ms"),
                                )
                                .changed()
                            {
                                *config_changed = true;
                            }
                            for &(lbl, ms) in &[("20ms", 20u64), ("50ms", 50u64), ("100ms", 100u64)]
                            {
                                let is_cur = app.factory_io_cfg.poll_interval_ms == ms;
                                if draw_quick_chip(ui, palette, lbl, is_cur) && !is_cur {
                                    app.factory_io_cfg.poll_interval_ms = ms;
                                    *config_changed = true;
                                }
                            }
                        });
                        ui.end_row();
                    }

                    // I/O Timeout
                    ui.label(
                        RichText::new("I/O Timeout")
                            .size(11.5)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.io_timeout_ms)
                                .range(100..=3000)
                                .speed(25)
                                .suffix(" ms"),
                        )
                        .changed()
                    {
                        *config_changed = true;
                        *clear_probe = true;
                    }
                    ui.end_row();

                    // Reconnect Delay (Client mode)
                    if app.factory_io_cfg.role == ModbusTcpRole::Client {
                        ui.label(
                            RichText::new("Reconnect Delay")
                                .size(11.5)
                                .color(palette.text_primary),
                        );
                        ui.add_enabled_ui(app.factory_io_cfg.auto_reconnect, |ui| {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.reconnect_delay_ms)
                                        .range(100..=5000)
                                        .speed(50)
                                        .suffix(" ms"),
                                )
                                .changed()
                            {
                                *config_changed = true;
                            }
                        });
                        ui.end_row();
                    }
                });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if ui
                    .checkbox(
                        &mut app.factory_io_cfg.auto_run_simulator,
                        RichText::new("Auto-start Simulator on Connect")
                            .size(11.0)
                            .color(palette.text_primary),
                    )
                    .on_hover_text(
                        "Automatically start the local PLC Simulator (F5) when connecting the bridge so Y/AO outputs update immediately",
                    )
                    .changed()
                {
                    *config_changed = true;
                }
                if ui
                    .checkbox(
                        &mut app.factory_io_cfg.auto_reconnect,
                        RichText::new("Auto-reconnect on disconnect")
                            .size(11.0)
                            .color(palette.text_primary),
                    )
                    .on_hover_text(
                        "Automatically retry TCP connection in Client mode if PKS Factory Simulator is restarted or temporarily offline",
                    )
                    .changed()
                {
                    *config_changed = true;
                }
            });
        });

        if is_running {
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Stop the bridge to edit settings (or click Apply & Reconnect to restart).",
                )
                .size(10.0)
                .italics()
                .color(palette.rung_text_dim),
            );
        }
    });

    // Inline Probe Result Banner
    if let Some(ref probe_res) = app.factory_io_probe_result {
        match probe_res {
            Ok(res) => {
                let title = if app.factory_io_cfg.role == ModbusTcpRole::Server {
                    format!("✓ Port Available — {}", res.endpoint)
                } else {
                    format!("✓ Probe OK — {} ({} ms)", res.endpoint, res.latency_ms)
                };
                dialog_status_banner(
                    ui,
                    palette,
                    DialogAccent::Green,
                    &title,
                    Some(res.detail.as_str()),
                );
            }
            Err(err) => {
                dialog_status_banner(
                    ui,
                    palette,
                    DialogAccent::Red,
                    "✕ Connection Probe Failed",
                    Some(err.as_str()),
                );
            }
        }
    }
}

fn render_mapping_tab(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    is_running: bool,
    config_changed: &mut bool,
    clear_probe: &mut bool,
) {
    // Card 1: Standard Mitsubishi FX I/O Mapping
    dialog_section_card(ui, palette, Some("Standard Mitsubishi FX I/O Mapping"), |ui| {
        ui.add_enabled_ui(!is_running, |ui| {
            egui::Grid::new("pks_factory_sim_mapping_grid")
                .num_columns(4)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("DI (X) Count")
                            .size(11.0)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.di_count)
                                .range(0..=MAX_FACTORY_IO_DI)
                                .speed(1),
                        )
                        .changed()
                    {
                        *config_changed = true;
                        *clear_probe = true;
                    }

                    ui.label(
                        RichText::new("DO (Y) Count")
                            .size(11.0)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.do_count)
                                .range(0..=MAX_FACTORY_IO_DO)
                                .speed(1),
                        )
                        .changed()
                    {
                        *config_changed = true;
                    }
                    ui.end_row();

                    ui.label(
                        RichText::new("AI (D) Count")
                            .size(11.0)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.ai_count)
                                .range(0..=MAX_FACTORY_IO_AI)
                                .speed(1),
                        )
                        .changed()
                    {
                        *config_changed = true;
                        *clear_probe = true;
                    }

                    ui.label(
                        RichText::new("AI PLC Base")
                            .size(11.0)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.ai_reg_base)
                                .range(0..=7990)
                                .prefix("D")
                                .speed(1),
                        )
                        .changed()
                    {
                        *config_changed = true;
                    }
                    ui.end_row();

                    ui.label(
                        RichText::new("AO (D) Count")
                            .size(11.0)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.ao_count)
                                .range(0..=MAX_FACTORY_IO_AO)
                                .speed(1),
                        )
                        .changed()
                    {
                        *config_changed = true;
                    }

                    ui.label(
                        RichText::new("AO PLC Base")
                            .size(11.0)
                            .color(palette.text_primary),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut app.factory_io_cfg.ao_reg_base)
                                .range(0..=7990)
                                .prefix("D")
                                .speed(1),
                        )
                        .changed()
                    {
                        *config_changed = true;
                    }
                    ui.end_row();
                });

            ui.add_space(6.0);

            let has_nonzero_mb_base = app.factory_io_cfg.di_modbus_base != 0
                || app.factory_io_cfg.do_modbus_base != 0
                || app.factory_io_cfg.ai_modbus_base != 0
                || app.factory_io_cfg.ao_modbus_base != 0;

            egui::CollapsingHeader::new(
                RichText::new("Advanced Modbus Start Addresses")
                    .size(10.5)
                    .strong()
                    .color(palette.rung_text_dim),
            )
            .id_salt("pks_factory_sim_mb_base_offsets")
            .default_open(has_nonzero_mb_base)
            .show(ui, |ui| {
                egui::Grid::new("pks_factory_sim_mb_base_grid")
                    .num_columns(4)
                    .spacing([12.0, 5.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("DI MB Base")
                                .size(10.5)
                                .color(palette.text_primary),
                        );
                        if ui
                            .add(
                                egui::DragValue::new(&mut app.factory_io_cfg.di_modbus_base)
                                    .range(0..=65500)
                                    .speed(1),
                            )
                            .changed()
                        {
                            *config_changed = true;
                            *clear_probe = true;
                        }

                        ui.label(
                            RichText::new("DO MB Base")
                                .size(10.5)
                                .color(palette.text_primary),
                        );
                        if ui
                            .add(
                                egui::DragValue::new(&mut app.factory_io_cfg.do_modbus_base)
                                    .range(0..=65500)
                                    .speed(1),
                            )
                            .changed()
                        {
                            *config_changed = true;
                        }
                        ui.end_row();

                        ui.label(
                            RichText::new("AI MB Base")
                                .size(10.5)
                                .color(palette.text_primary),
                        );
                        if ui
                            .add(
                                egui::DragValue::new(&mut app.factory_io_cfg.ai_modbus_base)
                                    .range(0..=65500)
                                    .speed(1),
                            )
                            .changed()
                        {
                            *config_changed = true;
                            *clear_probe = true;
                        }

                        ui.label(
                            RichText::new("AO MB Base")
                                .size(10.5)
                                .color(palette.text_primary),
                        );
                        if ui
                            .add(
                                egui::DragValue::new(&mut app.factory_io_cfg.ao_modbus_base)
                                    .range(0..=65500)
                                    .speed(1),
                            )
                            .changed()
                        {
                            *config_changed = true;
                        }
                        ui.end_row();
                    });
            });
        });

        ui.add_space(6.0);

        // Live Read-Only Mapping Summary Box
        let norm = app.factory_io_cfg.normalized();
        let di_range = format_octal_range('X', norm.di_count);
        let do_range = format_octal_range('Y', norm.do_count);
        let ai_range = format_word_range(norm.ai_reg_base, norm.ai_count);
        let ao_range = format_word_range(norm.ao_reg_base, norm.ao_count);

        let di_mb = format_modbus_range(norm.di_modbus_base, norm.di_count);
        let do_mb = format_modbus_range(norm.do_modbus_base, norm.do_count);
        let ai_mb = format_modbus_range(norm.ai_modbus_base, norm.ai_count);
        let ao_mb = format_modbus_range(norm.ao_modbus_base, norm.ao_count);

        egui::Frame::NONE
            .fill(palette.card_bg)
            .stroke(Stroke::new(1.0, palette.card_border))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let summary_line = format!(
                    "DI [{}] → {}   |   DO [{}] ← {}\nAI [{}] → {}   |   AO [{}] ← {}",
                    di_mb, di_range, do_mb, do_range, ai_mb, ai_range, ao_mb, ao_range
                );
                ui.label(
                    RichText::new(summary_line)
                        .monospace()
                        .size(10.5)
                        .color(palette.text_primary),
                );
                ui.add_space(3.0);
                let hint = match norm.role {
                    ModbusTcpRole::Client => format!(
                        "Client Mode ({}:{}, Unit {}): FC02 DI→X · FC04 AI→D · FC0F Y→Coils · FC10 D→Holding",
                        norm.host, norm.port, norm.unit_id
                    ),
                    ModbusTcpRole::Server => format!(
                        "Server Mode ({}:{}, Unit {}): Coils→X · DiscreteIn←Y · Holding→AI · InputReg←AO",
                        norm.host, norm.port, norm.unit_id
                    ),
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(hint)
                            .size(10.0)
                            .color(palette.rung_text_dim),
                    )
                    .wrap(),
                );
            });

        if is_running {
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Stop the bridge to edit settings (or click Apply & Reconnect to restart).",
                )
                .size(10.0)
                .italics()
                .color(palette.rung_text_dim),
            );
        }
    });

    // Card 2: Custom Register Mapping (HMI / SCADA)
    dialog_section_card(
        ui,
        palette,
        Some(&format!(
            "Custom Register Mapping (HMI / SCADA) — {} rule(s)",
            app.factory_io_cfg.custom_mappings.len()
        )),
        |ui| {
            ui.add_enabled_ui(!is_running, |ui| {
                let mut remove_idx: Option<usize> = None;
                if app.factory_io_cfg.custom_mappings.is_empty() {
                    ui.label(
                        RichText::new(
                            "No custom rules. Click '+ Add Rule' below or select the 'SCADA / HMI (M0 + D0)' preset.",
                        )
                        .size(10.5)
                        .italics()
                        .color(palette.rung_text_dim),
                    );
                } else {
                    egui::Grid::new("pks_factory_sim_custom_rules_grid")
                        .num_columns(8)
                        .spacing([6.0, 4.0])
                        .show(ui, |ui| {
                            for hdr in ["On", "Kind", "MB Addr", "Cnt", "PLC Dev", "Range", "Label", ""]
                            {
                                ui.label(
                                    RichText::new(hdr)
                                        .size(10.0)
                                        .strong()
                                        .color(palette.rung_text_dim),
                                );
                            }
                            ui.end_row();

                            for (idx, rule) in
                                app.factory_io_cfg.custom_mappings.iter_mut().enumerate()
                            {
                                if ui.checkbox(&mut rule.enabled, "").changed() {
                                    *config_changed = true;
                                }
                                egui::ComboBox::from_id_salt(("pks_custom_mb_kind", idx))
                                    .selected_text(rule.kind.label())
                                    .width(126.0)
                                    .show_ui(ui, |ui| {
                                        for kind in ModbusMapKind::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut rule.kind,
                                                    kind,
                                                    kind.label(),
                                                )
                                                .changed()
                                            {
                                                *config_changed = true;
                                            }
                                        }
                                    });
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut rule.modbus_addr)
                                            .range(0..=65535)
                                            .speed(1),
                                    )
                                    .changed()
                                {
                                    *config_changed = true;
                                }
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut rule.count)
                                            .range(1..=125)
                                            .speed(1),
                                    )
                                    .changed()
                                {
                                    *config_changed = true;
                                }
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut rule.plc_device)
                                            .font(egui::TextStyle::Monospace)
                                            .hint_text("M0 / D0")
                                            .desired_width(52.0),
                                    )
                                    .changed()
                                {
                                    *config_changed = true;
                                }

                                // Live validation badge
                                match validate_plc_device_range(&rule.plc_device, rule.count) {
                                    Ok(range_str) => {
                                        ui.label(
                                            RichText::new(range_str)
                                                .monospace()
                                                .size(10.0)
                                                .color(palette.accent_ok),
                                        );
                                    }
                                    Err(err_msg) => {
                                        ui.label(
                                            RichText::new("⚠ Invalid")
                                                .strong()
                                                .size(10.0)
                                                .color(palette.accent_danger),
                                        )
                                        .on_hover_text(err_msg);
                                    }
                                }

                                if ui
                                    .add(
                                        egui::TextEdit::singleline(&mut rule.label)
                                            .hint_text("Description")
                                            .desired_width(96.0),
                                    )
                                    .changed()
                                {
                                    *config_changed = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×")
                                                .strong()
                                                .color(palette.accent_danger),
                                        )
                                        .fill(palette.card_bg)
                                        .stroke(Stroke::new(1.0, palette.card_border)),
                                    )
                                    .on_hover_text("Delete mapping rule")
                                    .clicked()
                                {
                                    remove_idx = Some(idx);
                                }
                                ui.end_row();
                            }
                        });
                }

                if let Some(idx) = remove_idx {
                    app.factory_io_cfg.custom_mappings.remove(idx);
                    *config_changed = true;
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let add_btn = egui::Button::new(
                        RichText::new("+ Add Rule")
                            .size(10.5)
                            .strong()
                            .color(palette.accent_heading),
                    )
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0, palette.accent_heading))
                    .corner_radius(CornerRadius::same(4));
                    if ui.add(add_btn).clicked() {
                        app.factory_io_cfg.custom_mappings.push(ModbusMappingRule {
                            enabled: true,
                            kind: ModbusMapKind::HoldingRegister,
                            modbus_addr: 0,
                            count: 8,
                            plc_device: "D0".to_string(),
                            label: "Custom Regs".to_string(),
                        });
                        *config_changed = true;
                    }

                    let add_ir_btn = egui::Button::new(
                        RichText::new("+ Input Reg (FC04)")
                            .size(10.5)
                            .strong()
                            .color(palette.accent_ok),
                    )
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0, palette.accent_ok))
                    .corner_radius(CornerRadius::same(4));
                    if ui.add(add_ir_btn).clicked() {
                        let (next_mb, next_dev) = if let Some(last) = app
                            .factory_io_cfg
                            .custom_mappings
                            .iter()
                            .rev()
                            .find(|r| r.kind == ModbusMapKind::InputRegister)
                        {
                            let mb = last.modbus_addr.saturating_add(last.count);
                            let dev = offset_plc_device(&last.plc_device, last.count as usize)
                                .filter(|d| d.starts_with('D'))
                                .unwrap_or_else(|| "D110".to_string());
                            (mb, dev)
                        } else {
                            (10, "D110".to_string())
                        };
                        app.factory_io_cfg.custom_mappings.push(ModbusMappingRule {
                            enabled: true,
                            kind: ModbusMapKind::InputRegister,
                            modbus_addr: next_mb,
                            count: 1,
                            plc_device: next_dev,
                            label: "Input Reg (FC04)".to_string(),
                        });
                        *config_changed = true;
                    }

                    if !app.factory_io_cfg.custom_mappings.is_empty() {
                        let clear_btn = egui::Button::new(
                            RichText::new("Clear All")
                                .size(10.5)
                                .color(palette.accent_danger),
                        )
                        .fill(palette.card_bg)
                        .stroke(Stroke::new(1.0, palette.accent_danger.gamma_multiply(0.55)))
                        .corner_radius(CornerRadius::same(4));
                        if ui.add(clear_btn).clicked() {
                            app.factory_io_cfg.custom_mappings.clear();
                            *config_changed = true;
                        }
                    }
                });
            });
        },
    );
}

fn render_live_monitor_tab(
    ui: &mut Ui,
    app: &CanvasApp,
    palette: ThemePalette,
    is_running: bool,
    snap: &FactoryIoShared,
    toggle_bridge: &mut bool,
) {
    if !is_running {
        dialog_section_card(ui, palette, Some("Live I/O Monitor"), |ui| {
            ui.label(
                RichText::new("The Modbus TCP bridge is currently disconnected.")
                    .strong()
                    .size(11.5)
                    .color(palette.text_primary),
            );
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "Start the bridge ({} @ {}:{}) to monitor live Digital Inputs (X), Digital Outputs (Y), Analog Registers (AI/AO), and Custom SCADA mappings in real time.",
                        app.factory_io_cfg.role.short_label(),
                        app.factory_io_cfg.host,
                        app.factory_io_cfg.port
                    ))
                    .size(10.5)
                    .color(palette.rung_text_dim),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            let cta = match app.factory_io_cfg.role {
                ModbusTcpRole::Client => "Connect",
                ModbusTcpRole::Server => "Start Server",
            };
            if ui
                .add(primary_button(cta, palette, DialogAccent::Blue, 120.0))
                .clicked()
            {
                *toggle_bridge = true;
            }
        });
        return;
    }

    let norm = app.factory_io_cfg.normalized();

    // Card 1: Digital I/O LED Strips
    dialog_section_card(ui, palette, Some("Digital I/O (X Inputs & Y Outputs)"), |ui| {
        if norm.di_count == 0 && norm.do_count == 0 {
            ui.label(
                RichText::new("Digital I/O counts are set to 0.")
                    .size(10.5)
                    .italics()
                    .color(palette.rung_text_dim),
            );
        } else {
            draw_led_strip(
                ui,
                palette,
                "IN (X):",
                'X',
                &snap.discrete_inputs,
                norm.di_count,
                Color32::from_rgb(21, 128, 61),
            );
            if norm.di_count > 0 && norm.do_count > 0 {
                ui.add_space(5.0);
            }
            draw_led_strip(
                ui,
                palette,
                "OUT(Y):",
                'Y',
                &snap.coils,
                norm.do_count,
                Color32::from_rgb(2, 132, 199),
            );
        }
    });

    // Card 2: Analog Registers (AI & AO)
    dialog_section_card(
        ui,
        palette,
        Some("Analog Registers (AI Input Regs & AO Output Regs)"),
        |ui| {
            if norm.ai_count == 0 && norm.ao_count == 0 {
                ui.label(
                    RichText::new("Analog I/O counts are set to 0.")
                        .size(10.5)
                        .italics()
                        .color(palette.rung_text_dim),
                );
            } else {
                ui.columns(2, |cols| {
                    // AI column
                    cols[0].label(
                        RichText::new(format!(
                            "AI Inputs ({})",
                            format_word_range(norm.ai_reg_base, norm.ai_count)
                        ))
                        .strong()
                        .size(10.5)
                        .color(palette.accent_ok),
                    );
                    cols[0].add_space(3.0);
                    if norm.ai_count == 0 {
                        cols[0].label(
                            RichText::new("Disabled")
                                .size(10.0)
                                .italics()
                                .color(palette.rung_text_dim),
                        );
                    } else {
                        egui::Grid::new("pks_live_ai_grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([10.0, 3.0])
                            .show(&mut cols[0], |ui| {
                                for h in ["Device", "MB", "Signed", "Hex"] {
                                    ui.label(
                                        RichText::new(h)
                                            .size(9.5)
                                            .strong()
                                            .color(palette.rung_text_dim),
                                    );
                                }
                                ui.end_row();
                                for i in 0..norm.ai_count {
                                    let val = snap.input_regs[i]
                                        .clamp(i16::MIN as i32, i16::MAX as i32)
                                        as i16;
                                    ui.label(
                                        RichText::new(format!(
                                            "D{}",
                                            norm.ai_reg_base as usize + i
                                        ))
                                        .monospace()
                                        .strong()
                                        .size(10.0)
                                        .color(palette.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}",
                                            norm.ai_modbus_base as usize + i
                                        ))
                                        .monospace()
                                        .size(10.0)
                                        .color(palette.rung_text_dim),
                                    );
                                    ui.label(
                                        RichText::new(format!("{}", val))
                                            .monospace()
                                            .size(10.0)
                                            .color(if val != 0 {
                                                palette.accent_ok
                                            } else {
                                                palette.text_primary
                                            }),
                                    );
                                    ui.label(
                                        RichText::new(format!("0x{:04X}", val as u16))
                                            .monospace()
                                            .size(10.0)
                                            .color(palette.rung_text_dim),
                                    );
                                    ui.end_row();
                                }
                            });
                    }

                    // AO column
                    cols[1].label(
                        RichText::new(format!(
                            "AO Outputs ({})",
                            format_word_range(norm.ao_reg_base, norm.ao_count)
                        ))
                        .strong()
                        .size(10.5)
                        .color(palette.accent_heading),
                    );
                    cols[1].add_space(3.0);
                    if norm.ao_count == 0 {
                        cols[1].label(
                            RichText::new("Disabled")
                                .size(10.0)
                                .italics()
                                .color(palette.rung_text_dim),
                        );
                    } else {
                        egui::Grid::new("pks_live_ao_grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([10.0, 3.0])
                            .show(&mut cols[1], |ui| {
                                for h in ["Device", "MB", "Signed", "Hex"] {
                                    ui.label(
                                        RichText::new(h)
                                            .size(9.5)
                                            .strong()
                                            .color(palette.rung_text_dim),
                                    );
                                }
                                ui.end_row();
                                for i in 0..norm.ao_count {
                                    let val = snap.holding_regs[i]
                                        .clamp(i16::MIN as i32, i16::MAX as i32)
                                        as i16;
                                    ui.label(
                                        RichText::new(format!(
                                            "D{}",
                                            norm.ao_reg_base as usize + i
                                        ))
                                        .monospace()
                                        .strong()
                                        .size(10.0)
                                        .color(palette.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}",
                                            norm.ao_modbus_base as usize + i
                                        ))
                                        .monospace()
                                        .size(10.0)
                                        .color(palette.rung_text_dim),
                                    );
                                    ui.label(
                                        RichText::new(format!("{}", val))
                                            .monospace()
                                            .size(10.0)
                                            .color(if val != 0 {
                                                palette.accent_heading
                                            } else {
                                                palette.text_primary
                                            }),
                                    );
                                    ui.label(
                                        RichText::new(format!("0x{:04X}", val as u16))
                                            .monospace()
                                            .size(10.0)
                                            .color(palette.rung_text_dim),
                                    );
                                    ui.end_row();
                                }
                            });
                    }
                });
            }
        },
    );

    // Card 3: Custom Mapping Live Values (when configured)
    let active_role = app.factory_io_bridge.active_role().unwrap_or(norm.role);
    let active_custom: Vec<&ModbusMappingRule> = norm
        .custom_mappings
        .iter()
        .filter(|r| r.enabled && r.count > 0)
        .collect();
    if !active_custom.is_empty() {
        dialog_section_card(ui, palette, Some("Custom Mapping Live Values"), |ui| {
            for rule in active_custom {
                let range_lbl = validate_plc_device_range(&rule.plc_device, rule.count)
                    .unwrap_or_else(|_| rule.plc_device.clone());
                let title = if rule.label.trim().is_empty() {
                    format!(
                        "{} @ MB {} → {}",
                        rule.kind.label(),
                        rule.modbus_addr,
                        range_lbl
                    )
                } else {
                    format!(
                        "{} — {} @ MB {} ({})",
                        rule.label,
                        rule.kind.label(),
                        rule.modbus_addr,
                        range_lbl
                    )
                };
                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(10.5)
                        .color(palette.text_primary),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                    let cnt = (rule.count as usize).min(32);
                    for i in 0..cnt {
                        let Some(dev) = offset_plc_device(&rule.plc_device, i) else {
                            continue;
                        };
                        match rule.kind {
                            ModbusMapKind::DiscreteInput => {
                                let bit = if active_role == ModbusTcpRole::Client {
                                    snap.custom_bits_in
                                        .get(&dev)
                                        .or_else(|| snap.custom_bits_out.get(&dev))
                                } else {
                                    snap.custom_bits_out
                                        .get(&dev)
                                        .or_else(|| snap.custom_bits_in.get(&dev))
                                }
                                .copied()
                                .unwrap_or(false);
                                let on_col = Color32::from_rgb(21, 128, 61);
                                let (bg, fg, border) = if bit {
                                    (on_col, Color32::WHITE, on_col)
                                } else {
                                    (palette.card_bg, palette.rung_text_dim, palette.card_border)
                                };
                                egui::Frame::NONE
                                    .fill(bg)
                                    .stroke(Stroke::new(1.0, border))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::symmetric(4, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(dev)
                                                .monospace()
                                                .strong()
                                                .size(9.5)
                                                .color(fg),
                                        );
                                    });
                            }
                            ModbusMapKind::Coil => {
                                let bit = snap
                                    .custom_bits_out
                                    .get(&dev)
                                    .or_else(|| snap.custom_bits_in.get(&dev))
                                    .copied()
                                    .unwrap_or(false);
                                let on_col = Color32::from_rgb(21, 128, 61);
                                let (bg, fg, border) = if bit {
                                    (on_col, Color32::WHITE, on_col)
                                } else {
                                    (palette.card_bg, palette.rung_text_dim, palette.card_border)
                                };
                                egui::Frame::NONE
                                    .fill(bg)
                                    .stroke(Stroke::new(1.0, border))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::symmetric(4, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(dev)
                                                .monospace()
                                                .strong()
                                                .size(9.5)
                                                .color(fg),
                                        );
                                    });
                            }
                            ModbusMapKind::InputRegister => {
                                let word = if active_role == ModbusTcpRole::Client {
                                    snap.custom_words_in
                                        .get(&dev)
                                        .or_else(|| snap.custom_words_out.get(&dev))
                                } else {
                                    snap.custom_words_out
                                        .get(&dev)
                                        .or_else(|| snap.custom_words_in.get(&dev))
                                }
                                .copied()
                                .unwrap_or(0);
                                egui::Frame::NONE
                                    .fill(palette.card_bg)
                                    .stroke(Stroke::new(1.0, palette.card_border))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("{}={}", dev, word))
                                                .monospace()
                                                .size(9.5)
                                                .color(if word != 0 {
                                                    palette.accent_ok
                                                } else {
                                                    palette.text_primary
                                                }),
                                        );
                                    })
                                    .response
                                    .on_hover_text(format!(
                                        "FC04 IR{} → {} = {} (0x{:04X})",
                                        rule.modbus_addr as usize + i,
                                        dev,
                                        word,
                                        word as u16
                                    ));
                            }
                            ModbusMapKind::HoldingRegister => {
                                let word = snap
                                    .custom_words_out
                                    .get(&dev)
                                    .or_else(|| snap.custom_words_in.get(&dev))
                                    .copied()
                                    .unwrap_or(0);
                                egui::Frame::NONE
                                    .fill(palette.card_bg)
                                    .stroke(Stroke::new(1.0, palette.card_border))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("{}={}", dev, word))
                                                .monospace()
                                                .size(9.5)
                                                .color(if word != 0 {
                                                    palette.accent_heading
                                                } else {
                                                    palette.text_primary
                                                }),
                                        );
                                    })
                                    .response
                                    .on_hover_text(format!(
                                        "HR{} → {} = {} (0x{:04X})",
                                        rule.modbus_addr as usize + i,
                                        dev,
                                        word,
                                        word as u16
                                    ));
                            }
                        }
                    }
                    if rule.count as usize > 32 {
                        ui.label(
                            RichText::new(format!("+{} more", rule.count as usize - 32))
                                .size(9.5)
                                .italics()
                                .color(palette.rung_text_dim),
                        );
                    }
                });
                ui.add_space(4.0);
            }
        });
    }
}
