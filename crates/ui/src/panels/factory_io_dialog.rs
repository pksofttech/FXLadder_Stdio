//! Industrial Dark Factory I/O — Modbus TCP Bridge Configuration & Live Monitor Dialog.

use std::time::Duration;

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Ui, Vec2, Window};

use crate::app::CanvasApp;
use crate::modbus_tcp::{
    FactoryIoShared, ModbusMapKind, ModbusMappingRule, ModbusTcpRole, MAX_FACTORY_IO_AI,
    MAX_FACTORY_IO_AO, MAX_FACTORY_IO_DI, MAX_FACTORY_IO_DO,
};
use crate::panels::dialog_style::{
    dialog_section_card, dialog_status_banner, dialog_window_frame, draw_dialog_header,
    primary_button, secondary_button, DialogAccent,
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
                .size(10.0)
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
    let mut open = app.show_factory_io_dialog;
    let mut close_clicked = false;
    let mut toggle_bridge = false;
    let mut config_changed = false;

    let max_w = (ctx.content_rect().width() - 32.0).max(540.0);
    let target_w = 640.0_f32.min(max_w);

    Window::new("Modbus TCP — Simulator Bridge")
        .order(egui::Order::Foreground)
        .open(&mut open)
        .frame(dialog_window_frame(palette, DialogAccent::Blue))
        .min_width(target_w)
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

            draw_dialog_header(
                ui,
                palette,
                DialogAccent::Blue,
                "MODBUS TCP",
                "Modbus TCP Simulator Bridge",
                Some("Synchronize Mitsubishi FX Local Simulator over Modbus TCP (default port 1502)"),
            );

            // Live Status Banner
            let (banner_accent, banner_title, banner_detail) = if is_running && snap.connected {
                let peer = snap
                    .peer_addr
                    .clone()
                    .unwrap_or_else(|| format!("{}:{}", app.factory_io_cfg.host, app.factory_io_cfg.port));
                let role_lbl = app
                    .factory_io_bridge
                    .active_role()
                    .unwrap_or(app.factory_io_cfg.role)
                    .short_label();
                (
                    DialogAccent::Green,
                    format!("● Connected ({}) — {}", role_lbl, peer),
                    Some(format!(
                        "TX: {}  ·  RX: {}  ·  Cycle Latency: {} ms",
                        snap.tx_count, snap.rx_count, snap.latency_ms
                    )),
                )
            } else if is_running && snap.listening {
                (
                    DialogAccent::Orange,
                    format!("◌ {}", snap.status_text),
                    Some(format!(
                        "Waiting for Modbus TCP Client to connect · TX: {} · RX: {}",
                        snap.tx_count, snap.rx_count
                    )),
                )
            } else if let Some(ref err) = snap.last_error {
                if is_running {
                    (
                        DialogAccent::Orange,
                        format!("◌ {}", snap.status_text),
                        Some(format!("Last error: {}", err)),
                    )
                } else {
                    (
                        DialogAccent::Red,
                        "✕ Bridge Error".to_string(),
                        Some(err.clone()),
                    )
                }
            } else if is_running {
                (
                    DialogAccent::Orange,
                    format!("◌ {}", snap.status_text),
                    Some("Attempting Modbus TCP handshake...".to_string()),
                )
            } else {
                (
                    DialogAccent::Blue,
                    "○ Disconnected".to_string(),
                    Some(format!(
                        "Ready ({}) — {}:{} · Click {} to start Simulator bridge.",
                        app.factory_io_cfg.role.short_label(),
                        app.factory_io_cfg.host,
                        app.factory_io_cfg.port,
                        match app.factory_io_cfg.role {
                            ModbusTcpRole::Client => "Connect",
                            ModbusTcpRole::Server => "Start Server",
                        }
                    )),
                )
            };

            dialog_status_banner(
                ui,
                palette,
                banner_accent,
                &banner_title,
                banner_detail.as_deref(),
            );

            // Card 1: Connection & Role
            dialog_section_card(ui, palette, Some("Connection & Role"), |ui| {
                ui.add_enabled_ui(!is_running, |ui| {
                    // Segmented Role selector
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Bridge Role")
                                .size(11.5)
                                .color(palette.text_primary),
                        );
                        ui.add_space(6.0);
                        for role in [ModbusTcpRole::Client, ModbusTcpRole::Server] {
                            let selected = app.factory_io_cfg.role == role;
                            let fill = if selected {
                                palette.tab_selected_bg
                            } else {
                                palette.card_bg
                            };
                            let stroke = if selected {
                                Stroke::new(1.2, palette.accent_heading)
                            } else {
                                Stroke::new(1.0, palette.card_border)
                            };
                            let text_col = if selected {
                                palette.text_primary
                            } else {
                                palette.rung_text_dim
                            };
                            let btn = egui::Button::new(
                                RichText::new(role.label())
                                    .size(11.0)
                                    .strong()
                                    .color(text_col),
                            )
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(4));
                            if ui.add(btn).clicked() && !selected {
                                app.factory_io_cfg.role = role;
                                config_changed = true;
                            }
                        }
                    });

                    ui.add_space(6.0);

                    egui::Grid::new("factory_io_conn_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .min_col_width(96.0)
                        .show(ui, |ui| {
                            let host_label = match app.factory_io_cfg.role {
                                ModbusTcpRole::Client => "Server Host",
                                ModbusTcpRole::Server => "Bind Address",
                            };
                            ui.label(
                                RichText::new(host_label)
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut app.factory_io_cfg.host)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text("127.0.0.1")
                                        .desired_width(180.0),
                                )
                                .changed()
                            {
                                config_changed = true;
                            }
                            ui.end_row();

                            ui.label(
                                RichText::new("TCP Port")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut app.factory_io_cfg.port)
                                            .range(1..=65535)
                                            .speed(1),
                                    )
                                    .changed()
                                {
                                    config_changed = true;
                                }
                                for &(chip_lbl, port_val) in &[("1502", 1502u16), ("502", 502u16)] {
                                    let is_cur = app.factory_io_cfg.port == port_val;
                                    let chip = egui::Button::new(
                                        RichText::new(chip_lbl)
                                            .monospace()
                                            .size(10.5)
                                            .color(if is_cur {
                                                palette.accent_heading
                                            } else {
                                                palette.text_primary
                                            }),
                                    )
                                    .fill(if is_cur {
                                        palette.tab_selected_bg
                                    } else {
                                        palette.card_bg
                                    })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if is_cur {
                                            palette.accent_heading
                                        } else {
                                            palette.card_border
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(3));
                                    if ui.add(chip).clicked() && !is_cur {
                                        app.factory_io_cfg.port = port_val;
                                        config_changed = true;
                                    }
                                }
                            });
                            ui.end_row();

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
                                config_changed = true;
                            }
                            ui.end_row();

                            if app.factory_io_cfg.role == ModbusTcpRole::Client {
                                ui.label(
                                    RichText::new("Poll Interval")
                                        .size(11.5)
                                        .color(palette.text_primary),
                                );
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut app.factory_io_cfg.poll_interval_ms)
                                            .range(10..=500)
                                            .speed(5)
                                            .suffix(" ms"),
                                    )
                                    .changed()
                                {
                                    config_changed = true;
                                }
                                ui.end_row();
                            }
                        });
                });

                if is_running {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Stop the active bridge to edit connection role or network endpoint.")
                            .size(10.0)
                            .italics()
                            .color(palette.rung_text_dim),
                    );
                }
            });

            // Card 2: Mitsubishi FX I/O Mapping & Presets
            dialog_section_card(ui, palette, Some("Mitsubishi FX I/O Mapping & Presets"), |ui| {
                ui.add_enabled_ui(!is_running, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let pks_btn = egui::Button::new(
                            RichText::new("PKS Factory Sim")
                                .size(10.5)
                                .strong()
                                .color(palette.accent_heading),
                        )
                        .fill(palette.tab_selected_bg)
                        .stroke(Stroke::new(1.0, palette.accent_heading))
                        .corner_radius(CornerRadius::same(4));
                        if ui.add(pks_btn).clicked() {
                            app.factory_io_cfg.apply_preset_pks_factory_sim();
                            config_changed = true;
                        }

                        let scada_btn = egui::Button::new(
                            RichText::new("SCADA / HMI (M0 + D0)")
                                .size(10.5)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .fill(palette.card_bg)
                        .stroke(Stroke::new(1.0, palette.card_border))
                        .corner_radius(CornerRadius::same(4));
                        if ui.add(scada_btn).clicked() {
                            app.factory_io_cfg.apply_preset_scada_hmi();
                            config_changed = true;
                        }

                        let full_btn = egui::Button::new(
                            RichText::new("FX Standard (24 DI / 16 DO)")
                                .size(10.5)
                                .color(palette.text_primary),
                        )
                        .fill(palette.card_bg)
                        .stroke(Stroke::new(1.0, palette.card_border))
                        .corner_radius(CornerRadius::same(4));
                        if ui.add(full_btn).clicked() {
                            app.factory_io_cfg.di_count = MAX_FACTORY_IO_DI;
                            app.factory_io_cfg.do_count = MAX_FACTORY_IO_DO;
                            app.factory_io_cfg.ai_count = MAX_FACTORY_IO_AI;
                            app.factory_io_cfg.ao_count = MAX_FACTORY_IO_AO;
                            app.factory_io_cfg.ai_reg_base = 100;
                            app.factory_io_cfg.ao_reg_base = 200;
                            config_changed = true;
                        }
                    });

                    ui.add_space(6.0);

                    egui::Grid::new("factory_io_mapping_grid")
                        .num_columns(4)
                        .spacing([10.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("DI (X) Count").size(11.0).color(palette.text_primary));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.di_count)
                                        .range(0..=MAX_FACTORY_IO_DI)
                                        .speed(1),
                                )
                                .changed()
                            {
                                config_changed = true;
                            }

                            ui.label(RichText::new("DO (Y) Count").size(11.0).color(palette.text_primary));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.do_count)
                                        .range(0..=MAX_FACTORY_IO_DO)
                                        .speed(1),
                                )
                                .changed()
                            {
                                config_changed = true;
                            }
                            ui.end_row();

                            ui.label(RichText::new("AI (D) Count").size(11.0).color(palette.text_primary));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.ai_count)
                                        .range(0..=MAX_FACTORY_IO_AI)
                                        .speed(1),
                                )
                                .changed()
                            {
                                config_changed = true;
                            }

                            ui.label(RichText::new("AI Base Reg").size(11.0).color(palette.text_primary));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.ai_reg_base)
                                        .range(0..=7990)
                                        .prefix("D")
                                        .speed(1),
                                )
                                .changed()
                            {
                                config_changed = true;
                            }
                            ui.end_row();

                            ui.label(RichText::new("AO (D) Count").size(11.0).color(palette.text_primary));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.ao_count)
                                        .range(0..=MAX_FACTORY_IO_AO)
                                        .speed(1),
                                )
                                .changed()
                            {
                                config_changed = true;
                            }

                            ui.label(RichText::new("AO Base Reg").size(11.0).color(palette.text_primary));
                            if ui
                                .add(
                                    egui::DragValue::new(&mut app.factory_io_cfg.ao_reg_base)
                                        .range(0..=7990)
                                        .prefix("D")
                                        .speed(1),
                                )
                                .changed()
                            {
                                config_changed = true;
                            }
                            ui.end_row();
                        });
                });

                ui.add_space(6.0);

                // Live Read-Only Mapping Summary
                let norm = app.factory_io_cfg.normalized();
                let di_range = format_octal_range('X', norm.di_count);
                let do_range = format_octal_range('Y', norm.do_count);
                let ai_range = format_word_range(norm.ai_reg_base, norm.ai_count);
                let ao_range = format_word_range(norm.ao_reg_base, norm.ao_count);

                let di_idx = if norm.di_count > 0 {
                    format!("0..{}", norm.di_count - 1)
                } else {
                    "—".to_string()
                };
                let do_idx = if norm.do_count > 0 {
                    format!("0..{}", norm.do_count - 1)
                } else {
                    "—".to_string()
                };
                let ai_idx = if norm.ai_count > 0 {
                    format!("0..{}", norm.ai_count - 1)
                } else {
                    "—".to_string()
                };
                let ao_idx = if norm.ao_count > 0 {
                    format!("0..{}", norm.ao_count - 1)
                } else {
                    "—".to_string()
                };

                egui::Frame::NONE
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0, palette.card_border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let summary_line = format!(
                            "DI {} → {}   |   COIL {} ← {}\nAI {} → {}   |   AO {} ← {}",
                            di_idx, di_range, do_idx, do_range, ai_idx, ai_range, ao_idx, ao_range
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
                                "Client Mode: Connects to Modbus TCP Server · Host {} · Port {} · Unit ID {}",
                                norm.host, norm.port, norm.unit_id
                            ),
                            ModbusTcpRole::Server => format!(
                                "Server Mode: Listens for Modbus TCP Client · Host {} · Port {} · Unit ID {} (Coils→X, Inputs←Y)",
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

                // Live LED preview rows while bridge is running
                if is_running {
                    ui.add_space(6.0);
                    draw_led_strip(
                        ui,
                        palette,
                        "IN (X):",
                        'X',
                        &snap.discrete_inputs,
                        norm.di_count,
                        Color32::from_rgb(21, 128, 61),
                    );
                    ui.add_space(2.0);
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

            // Card 3: Custom Register Mapping (HMI / SCADA)
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "Custom Register Mapping (HMI / SCADA) ({})",
                    app.factory_io_cfg.custom_mappings.len()
                ))
                .size(11.5)
                .strong()
                .color(palette.text_primary),
            )
            .id_salt("factory_io_custom_mapping_header")
            .default_open(!app.factory_io_cfg.custom_mappings.is_empty())
            .show(ui, |ui| {
                ui.add_enabled_ui(!is_running, |ui| {
                    let mut remove_idx: Option<usize> = None;
                    if app.factory_io_cfg.custom_mappings.is_empty() {
                        ui.label(
                            RichText::new("No custom rules. Click '+ Add Rule' or 'SCADA / HMI (M0 + D0)' preset above.")
                                .size(10.5)
                                .italics()
                                .color(palette.rung_text_dim),
                        );
                    } else {
                        egui::Grid::new("factory_io_custom_rules_grid")
                            .num_columns(7)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                for hdr in ["On", "Kind", "MB Addr", "Count", "PLC Dev", "Label", ""] {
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
                                        config_changed = true;
                                    }
                                    egui::ComboBox::from_id_salt(("custom_mb_kind", idx))
                                        .selected_text(rule.kind.label())
                                        .width(142.0)
                                        .show_ui(ui, |ui| {
                                            for kind in ModbusMapKind::ALL {
                                                if ui
                                                    .selectable_value(&mut rule.kind, kind, kind.label())
                                                    .changed()
                                                {
                                                    config_changed = true;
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
                                        config_changed = true;
                                    }
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut rule.count)
                                                .range(1..=125)
                                                .speed(1),
                                        )
                                        .changed()
                                    {
                                        config_changed = true;
                                    }
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut rule.plc_device)
                                                .font(egui::TextStyle::Monospace)
                                                .hint_text("M0 / D0")
                                                .desired_width(58.0),
                                        )
                                        .changed()
                                    {
                                        config_changed = true;
                                    }
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut rule.label)
                                                .hint_text("Description")
                                                .desired_width(120.0),
                                        )
                                        .changed()
                                    {
                                        config_changed = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×")
                                                    .strong()
                                                    .color(Color32::from_rgb(239, 68, 68)),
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
                        config_changed = true;
                    }
                    ui.add_space(4.0);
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
                        config_changed = true;
                    }
                });
            });

            ui.separator();

            // Footer Action Bar
            ui.horizontal(|ui| {
                let (cta_label, cta_accent) = if is_running {
                    match app.factory_io_bridge.active_role().unwrap_or(app.factory_io_cfg.role) {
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
                    .add(primary_button(cta_label, palette, cta_accent, 118.0))
                    .clicked()
                {
                    toggle_bridge = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(secondary_button("Close", palette, 78.0)).clicked() {
                        close_clicked = true;
                    }
                });
            });
        });

    if config_changed {
        app.save_settings();
    }
    if toggle_bridge {
        app.toggle_factory_io_bridge();
    }
    if close_clicked || !open {
        app.show_factory_io_dialog = false;
    }
}
