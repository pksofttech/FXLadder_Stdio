use egui::{Color32, CornerRadius, RichText, Stroke, Window};
use fxladder_core::{FxMemoryCapacity, FxParameterHeader, FX_PARAM_HEADER_LEN};

use crate::app::CanvasApp;
use crate::panels::dialog_style::{self, DialogAccent};

pub fn render_plc_parameter_dialog(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.show_plc_parameter_dialog {
        return;
    }

    if app.confirm_param_write_while_running.is_none()
        && ctx.input(|i| i.key_pressed(egui::Key::Escape))
    {
        app.show_plc_parameter_dialog = false;
        return;
    }

    let palette = app.theme.palette();
    let mut trigger_read = false;
    let mut trigger_write = false;
    let mut trigger_save_project = false;
    let mut trigger_backup = false;
    let mut trigger_restore = false;
    let mut trigger_reset = false;
    let mut trigger_baud_changed = false;
    let mut trigger_reconnect = false;
    let mut trigger_open_conn = false;
    let mut close_clicked = false;

    let validation_res = app.plc_param_draft.validate();
    let (val_err, val_warns) = match &validation_res {
        Ok(w) => (None, w.clone()),
        Err(e) => (Some(e.clone()), Vec::new()),
    };
    let can_write = val_err.is_none();

    let target_mcu = app.plc_target().mcu_name();
    let max_w = (ctx.content_rect().width() - 32.0).max(520.0);
    let target_w = 580.0_f32.min(max_w);

    Window::new(format!("PLC Parameter — {} (0x8000–0x805B)", target_mcu))
        .id(egui::Id::unique("plc_parameter_dialog_window"))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Orange))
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
                DialogAccent::Orange,
                &format!("{} PARAM", target_mcu),
                "PLC Parameter Header",
                Some("Memory Capacity & Latch Ranges · 0x8000–0x805B (92 bytes)"),
            ) {
                close_clicked = true;
            }

            if let Some(info) = app.plc_conn.state().connected_info().cloned() {
                dialog_style::dialog_section_card(
                    ui,
                    palette,
                    Some("Detected PLC Hardware (D8000–D8003)"),
                    |ui| {
                        let mem_steps = info
                            .identity
                            .memory_steps
                            .map(|s| format!("{} steps", s))
                            .unwrap_or_else(|| "N/A".to_string());
                        let wdt = info
                            .identity
                            .watchdog_ms
                            .map(|ms| format!("{} ms", ms))
                            .unwrap_or_else(|| "N/A".to_string());
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{}  ·  D8001={} ({})  ·  Mem: {} ({})  ·  WDT: {}",
                                    info.identity.short_label(),
                                    info.identity.d8001,
                                    info.model_id_hex,
                                    mem_steps,
                                    info.identity.memory_type_label(),
                                    wdt,
                                ))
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
                    },
                );
            }

            // 1. Memory Capacity & Project Title Card
            dialog_style::dialog_section_card(
                ui,
                palette,
                Some("PLC System & Memory Configuration"),
                |ui| {
                    egui::Grid::new("fx_param_system_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Memory Capacity")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            ui.horizontal(|ui| {
                                let cur_cap = app.plc_param_draft.memory_capacity();
                                let selected_label = match cur_cap {
                                    Some(c) => c.label().to_string(),
                                    None => format!(
                                        "Custom (0x{:02X})",
                                        app.plc_param_draft.memory_capacity_byte()
                                    ),
                                };
                                egui::ComboBox::from_id_salt("fx_param_mem_cap_combo")
                                    .width(170.0)
                                    .selected_text(selected_label)
                                    .show_ui(ui, |ui| {
                                        for cap in FxMemoryCapacity::ALL {
                                            let is_sel = cur_cap == Some(cap);
                                            if ui.selectable_label(is_sel, cap.label()).clicked() {
                                                app.plc_param_draft.set_memory_capacity(cap);
                                            }
                                        }
                                    });

                                if app.plc_target().to_series() == fxladder_core::FxSeries::Fx1n
                                    && app.plc_param_draft.memory_capacity_byte() > 0x02
                                {
                                    egui::Frame::NONE
                                        .fill(Color32::from_rgba_unmultiplied(241, 196, 15, 34))
                                        .stroke(Stroke::new(1.0, palette.accent_warn))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("⚠ > 2000 steps (Pico default)")
                                                    .size(10.0)
                                                    .strong()
                                                    .color(palette.accent_warn),
                                            );
                                        });
                                }
                            });
                            ui.end_row();

                            ui.label(
                                RichText::new("Project Title (15 ASCII)")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            let mut title_buf = app.plc_param_draft.project_title();
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut title_buf)
                                        .char_limit(15)
                                        .desired_width(220.0)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text(format!("FXLADDER_{}", target_mcu)),
                                )
                                .changed()
                            {
                                app.plc_param_draft.set_project_title(&title_buf);
                            }
                            ui.end_row();
                        });
                },
            );

            // 1b. Programming Port (COM1) Baud Rate Card
            dialog_style::dialog_section_card(
                ui,
                palette,
                Some("Programming Port (COM1) Baud Rate"),
                |ui| {
                    egui::Grid::new("fx_param_com1_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("COM1 Baud (7E1)")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for &b in crate::serial::FX_BAUD_LABELS {
                                        let hint = crate::serial::baud_rate_hint(
                                            crate::serial::parse_baud(b),
                                        );
                                        if ui
                                            .selectable_label(
                                                app.baud_rate == b,
                                                RichText::new(b).monospace().size(11.0),
                                            )
                                            .on_hover_text(format!("{} bps · 7-E-1 ({})", b, hint))
                                            .clicked()
                                        {
                                            app.baud_rate = b.to_string();
                                            trigger_baud_changed = true;
                                        }
                                    }
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "7-E-1 · {}",
                                        crate::serial::baud_rate_hint(crate::serial::parse_baud(
                                            &app.baud_rate
                                        ))
                                    ))
                                    .size(10.0)
                                    .color(palette.rung_text_dim),
                                );
                            });
                            ui.end_row();

                            ui.label(
                                RichText::new("Active Link")
                                    .size(11.5)
                                    .color(palette.text_primary),
                            );
                            let connected_info = app.plc_conn.state().connected_info().cloned();
                            ui.horizontal_wrapped(|ui| {
                                if let Some(ref info) = connected_info {
                                    let sel_baud = crate::serial::parse_baud(&app.baud_rate);
                                    if sel_baud == info.baud {
                                        ui.label(
                                            RichText::new(format!(
                                                "● {} @ {} 7E1",
                                                info.port, info.baud
                                            ))
                                            .monospace()
                                            .size(10.5)
                                            .color(palette.accent_ok),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(format!(
                                                "● {} @ {} → {} 7E1",
                                                info.port, info.baud, sel_baud
                                            ))
                                            .monospace()
                                            .size(10.5)
                                            .color(palette.accent_warn),
                                        );
                                        if ui
                                            .add(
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
                                    }
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "○ Disconnected · {} @ {} 7E1",
                                            app.com_port_display(),
                                            app.baud_rate
                                        ))
                                        .monospace()
                                        .size(10.5)
                                        .color(palette.rung_text_dim),
                                    );
                                    if ui.small_button("Connection Setup...").clicked() {
                                        trigger_open_conn = true;
                                    }
                                }
                            });
                            ui.end_row();

                            if connected_info.is_some() {
                                let d8120 = app
                                    .doc
                                    .simulator
                                    .registers
                                    .get("D8120")
                                    .copied()
                                    .map(|v| v as u16);
                                let d8121 = app
                                    .doc
                                    .simulator
                                    .registers
                                    .get("D8121")
                                    .copied()
                                    .map(|v| v as u16);
                                if let Some(fmt) = d8120 {
                                    ui.label(
                                        RichText::new("CH1 Comm (D8120)")
                                            .size(11.5)
                                            .color(palette.text_primary),
                                    );
                                    let stn_suffix = d8121
                                        .filter(|&s| s > 0)
                                        .map(|s| format!(" · Station {}", s))
                                        .unwrap_or_default();
                                    ui.label(
                                        RichText::new(format!(
                                            "0x{:04X} ({}){}",
                                            fmt,
                                            crate::serial::decode_fx_comm_format(fmt),
                                            stn_suffix
                                        ))
                                        .monospace()
                                        .size(10.5)
                                        .color(palette.text_primary),
                                    );
                                    ui.end_row();
                                }
                            }
                        });

                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(
                            "Programming Port baud rate is stored in FXLadder Studio settings (separate from the 92-byte 0x8000–0x805B Flash header).",
                        )
                        .size(10.0)
                        .color(palette.rung_text_dim),
                    );
                },
            );

            // 2. Latch / Retentive Ranges Card
            dialog_style::dialog_section_card(
                ui,
                palette,
                Some("Latch / Retentive Device Ranges"),
                |ui| {
                    egui::Grid::new("fx_param_latch_grid")
                        .num_columns(4)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Device")
                                    .strong()
                                    .size(11.0)
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Start")
                                    .strong()
                                    .size(11.0)
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("End")
                                    .strong()
                                    .size(11.0)
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Header Offset")
                                    .strong()
                                    .size(11.0)
                                    .color(palette.rung_text_dim),
                            );
                            ui.end_row();

                            // Latch M
                            let (mut m_s, mut m_e) = app.plc_param_draft.latch_m();
                            ui.label(RichText::new("Auxiliary Relay (M)").size(11.5));
                            let r1 = ui.add(
                                egui::DragValue::new(&mut m_s)
                                    .range(0..=3071)
                                    .prefix("M"),
                            );
                            let r2 = ui.add(
                                egui::DragValue::new(&mut m_e)
                                    .range(0..=3071)
                                    .prefix("M"),
                            );
                            ui.label(
                                RichText::new("0x8030–0x8033")
                                    .monospace()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            if r1.changed() || r2.changed() {
                                app.plc_param_draft.set_latch_m(m_s, m_e);
                            }
                            ui.end_row();

                            // Latch S
                            let (mut s_s, mut s_e) = app.plc_param_draft.latch_s();
                            ui.label(RichText::new("State Relay (S)").size(11.5));
                            let r1 = ui.add(
                                egui::DragValue::new(&mut s_s)
                                    .range(0..=999)
                                    .prefix("S"),
                            );
                            let r2 = ui.add(
                                egui::DragValue::new(&mut s_e)
                                    .range(0..=999)
                                    .prefix("S"),
                            );
                            ui.label(
                                RichText::new("0x8034–0x8037")
                                    .monospace()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            if r1.changed() || r2.changed() {
                                app.plc_param_draft.set_latch_s(s_s, s_e);
                            }
                            ui.end_row();

                            // Latch C (16-bit)
                            let (mut c16_s, mut c16_e) = app.plc_param_draft.latch_c16();
                            ui.label(RichText::new("Counter 16-bit (C)").size(11.5));
                            let r1 = ui.add(
                                egui::DragValue::new(&mut c16_s)
                                    .range(0..=199)
                                    .prefix("C"),
                            );
                            let r2 = ui.add(
                                egui::DragValue::new(&mut c16_e)
                                    .range(0..=199)
                                    .prefix("C"),
                            );
                            ui.label(
                                RichText::new("0x8038–0x803B")
                                    .monospace()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            if r1.changed() || r2.changed() {
                                app.plc_param_draft.set_latch_c16(c16_s, c16_e);
                            }
                            ui.end_row();

                            // Latch C (32-bit)
                            let (mut c32_s, mut c32_e) = app.plc_param_draft.latch_c32();
                            ui.label(RichText::new("Counter 32-bit (C)").size(11.5));
                            let r1 = ui.add(
                                egui::DragValue::new(&mut c32_s)
                                    .range(200..=255)
                                    .prefix("C"),
                            );
                            let r2 = ui.add(
                                egui::DragValue::new(&mut c32_e)
                                    .range(200..=255)
                                    .prefix("C"),
                            );
                            ui.label(
                                RichText::new("0x803C–0x803F")
                                    .monospace()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            if r1.changed() || r2.changed() {
                                app.plc_param_draft.set_latch_c32(c32_s, c32_e);
                            }
                            ui.end_row();

                            // Latch D
                            let (mut d_s, mut d_e) = app.plc_param_draft.latch_d();
                            ui.label(RichText::new("Data Register (D)").size(11.5));
                            let r1 = ui.add(
                                egui::DragValue::new(&mut d_s)
                                    .range(0..=7999)
                                    .prefix("D"),
                            );
                            let r2 = ui.add(
                                egui::DragValue::new(&mut d_e)
                                    .range(0..=7999)
                                    .prefix("D"),
                            );
                            ui.label(
                                RichText::new("0x8040–0x8043")
                                    .monospace()
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                            if r1.changed() || r2.changed() {
                                app.plc_param_draft.set_latch_d(d_s, d_e);
                            }
                            ui.end_row();
                        });
                },
            );

            // 3. Validation Warnings / Errors & Status Banner
            if let Some(ref err) = val_err {
                dialog_style::dialog_status_banner(
                    ui,
                    palette,
                    DialogAccent::Red,
                    "Validation Error",
                    Some(err),
                );
            } else {
                for w in &val_warns {
                    ui.label(
                        RichText::new(format!("⚠ {}", w))
                            .size(10.5)
                            .color(palette.accent_warn),
                    );
                }
            }

            if !app.plc_param_status.is_empty() {
                let (accent, title) = if app.plc_param_is_error {
                    (DialogAccent::Red, "Parameter Error")
                } else {
                    (DialogAccent::Green, "Parameter Status")
                };
                dialog_style::dialog_status_banner(
                    ui,
                    palette,
                    accent,
                    title,
                    Some(&app.plc_param_status),
                );
            }

            // 4. Collapsible 92-byte Hex Preview
            egui::CollapsingHeader::new(
                RichText::new(format!(
                    "92-Byte Parameter Header Hex Preview (0x8000–0x805B, {} bytes)",
                    FX_PARAM_HEADER_LEN
                ))
                .small()
                .strong()
                .color(palette.rung_text_dim),
            )
            .id_salt("plc_param_hex_preview")
            .default_open(false)
            .show(ui, |ui| {
                let mut hex_view = app.plc_param_draft.to_hex_string();
                egui::ScrollArea::vertical()
                    .max_height(110.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut hex_view)
                                .code_editor()
                                .interactive(false)
                                .desired_width(f32::INFINITY),
                        );
                    });
            });

            // 5. Backup / Restore / Project Utility Row
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Save to Project")
                    .on_hover_text("Store this PLC Parameter Header in the current Ladder project")
                    .clicked()
                {
                    trigger_save_project = true;
                }
                if ui
                    .button("Backup (.bin/.hex)")
                    .on_hover_text("Export 92-byte PLC Parameter Header to .bin or .hex file")
                    .clicked()
                {
                    trigger_backup = true;
                }
                if ui
                    .button("Restore (.bin/.hex)")
                    .on_hover_text("Import 92-byte PLC Parameter Header from .bin or .hex file")
                    .clicked()
                {
                    trigger_restore = true;
                }
                if ui
                    .button("Reset Default")
                    .on_hover_text("Reset draft to standard GX Works2 FX1N / FX3U default (2000 steps)")
                    .clicked()
                {
                    trigger_reset = true;
                }
            });

            // 6. Primary PLC Action Bar
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(dialog_style::secondary_button("Read from PLC", palette, 110.0))
                    .on_hover_text("Read 92-byte PLC Parameter Header from 0x8000–0x805B")
                    .clicked()
                {
                    trigger_read = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let write_btn = dialog_style::primary_button(
                        "Write to PLC",
                        palette,
                        DialogAccent::Orange,
                        122.0,
                    );

                    let hover = if can_write {
                        "Verify STOP mode, write 92-byte Parameter Header (preserving Ladder at 0x805C), commit Flash, and verify readback"
                    } else {
                        "Write disabled: fix validation error above first"
                    };

                    if ui
                        .add_enabled(can_write, write_btn)
                        .on_hover_text(hover)
                        .clicked()
                    {
                        trigger_write = true;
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
        app.show_plc_parameter_dialog = false;
    }

    if trigger_reset {
        app.plc_param_draft = FxParameterHeader::default_fx3u();
        app.plc_param_is_error = false;
        app.plc_param_status =
            "Reset draft to standard FX1N / FX3U default (2000 steps, 92 bytes).".to_string();
    }

    if trigger_save_project {
        match app.plc_param_draft.validate() {
            Ok(_) => {
                app.doc.program.fx_parameter_header = Some(app.plc_param_draft.clone());
                app.doc.is_dirty = true;
                app.plc_param_is_error = false;
                app.plc_param_status =
                    "Saved 92-byte PLC Parameter Header into project.".to_string();
            }
            Err(e) => {
                app.plc_param_is_error = true;
                app.plc_param_status = format!("Cannot save invalid parameter header: {}", e);
            }
        }
    }

    if trigger_backup {
        if let Some(path) = rfd::FileDialog::new()
            .set_title(format!("Backup {} PLC Parameter Header (0x8000–0x805B)", target_mcu))
            .set_file_name(format!("{}_param_0x8000.bin", target_mcu.to_ascii_lowercase()))
            .add_filter("Binary Parameter Header (*.bin)", &["bin"])
            .add_filter("Hex Parameter Header (*.hex)", &["hex", "txt"])
            .save_file()
        {
            let is_hex = path
                .extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| e.eq_ignore_ascii_case("hex") || e.eq_ignore_ascii_case("txt"));
            let res = if is_hex {
                std::fs::write(&path, app.plc_param_draft.to_hex_string())
            } else {
                std::fs::write(&path, app.plc_param_draft.to_bytes())
            };
            match res {
                Ok(()) => {
                    app.plc_param_is_error = false;
                    app.plc_param_status = format!(
                        "Backed up 92-byte PLC Parameter Header to {}",
                        path.display()
                    );
                }
                Err(e) => {
                    app.plc_param_is_error = true;
                    app.plc_param_status = format!("Backup failed: {}", e);
                }
            }
        }
    }

    if trigger_restore {
        if let Some(path) = rfd::FileDialog::new()
            .set_title(format!("Restore {} PLC Parameter Header (0x8000–0x805B)", target_mcu))
            .add_filter("FX Parameter Header (*.bin, *.hex)", &["bin", "hex", "txt"])
            .pick_file()
        {
            let is_hex = path
                .extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| e.eq_ignore_ascii_case("hex") || e.eq_ignore_ascii_case("txt"));
            let loaded = if is_hex {
                std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|s| FxParameterHeader::from_hex_string(&s))
            } else {
                std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| FxParameterHeader::from_bytes(&b))
            };
            match loaded {
                Ok(hdr) => {
                    app.plc_param_draft = hdr;
                    app.plc_param_is_error = false;
                    app.plc_param_status = format!(
                        "Restored 92-byte PLC Parameter Header from {}",
                        path.display()
                    );
                }
                Err(e) => {
                    app.plc_param_is_error = true;
                    app.plc_param_status = format!("Restore failed: {}", e);
                }
            }
        }
    }

    if trigger_read {
        app.read_plc_parameter_from_plc();
    }

    if trigger_write {
        app.execute_write_plc_parameter(false);
    }

    if trigger_baud_changed {
        app.save_settings();
    }

    if trigger_reconnect {
        app.connect_plc();
    }

    if trigger_open_conn {
        app.open_plc_connection_dialog();
    }
}
