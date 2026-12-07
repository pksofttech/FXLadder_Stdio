use egui::{Color32, CornerRadius, RichText, Stroke, Ui, Vec2};
use crate::app::{CanvasApp, WatchDisplayFormat, WorkMode};
use crate::canvas::ToastKind;
use crate::theme::ThemePalette;
use fxladder_core::{
    CoilMode, ContactMode, FxFuncOp, FxFuncParams, TypeTag,
};

/// Typed tabs for the Right Panel, preserving wire-compatible `u8` IDs with `app.right_panel_tab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightPanelTab {
    Props,
    Io,
    Sys,
    Watch,
    XRef,
}

impl RightPanelTab {
    pub fn from_u8(id: u8) -> Self {
        match id {
            0 => Self::Props,
            2 => Self::Io,
            3 => Self::Sys,
            4 => Self::Watch,
            5 => Self::XRef,
            _ => Self::Props,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Props => 0,
            Self::Io => 2,
            Self::Sys => 3,
            Self::Watch => 4,
            Self::XRef => 5,
        }
    }
}

fn rp_card(palette: ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
}

pub fn render_collapsed_rail(ui: &mut Ui, app: &mut CanvasApp) {
    let palette = app.theme.palette();
    let has_forces = !app.doc.simulator.forced_bits.is_empty();

    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().button_padding = Vec2::new(2.0, 2.0);

        let expand_btn = egui::Button::new(
            RichText::new("«")
                .strong()
                .size(13.0)
                .color(palette.text_primary),
        )
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .min_size(Vec2::new(26.0, 24.0))
        .corner_radius(CornerRadius::same(4));

        if ui
            .add(expand_btn)
            .on_hover_text("Expand Right Panel (Ctrl+Shift+B)")
            .clicked()
        {
            app.toggle_right_panel();
        }

        ui.separator();

        let active_tab = RightPanelTab::from_u8(app.right_panel_tab);
        let quick_tabs: [(&str, RightPanelTab, Color32, &str); 5] = [
            ("Prp", RightPanelTab::Props, palette.accent_heading, "Open Properties Inspector"),
            (
                "I/O",
                RightPanelTab::Io,
                if has_forces {
                    palette.accent_warn
                } else {
                    palette.accent_heading
                },
                "Open I/O Monitor",
            ),
            (
                "Sys",
                RightPanelTab::Sys,
                palette.accent_heading,
                "Open Special Relays & Registers",
            ),
            ("Wch", RightPanelTab::Watch, palette.accent_heading, "Open Watch Table"),
            (
                "XRef",
                RightPanelTab::XRef,
                palette.accent_heading,
                "Open Cross-Reference & Used Devices",
            ),
        ];

        for (label, tab, accent, tooltip) in quick_tabs {
            let is_active = active_tab == tab;
            let fill = if is_active {
                palette.tab_selected_bg
            } else {
                palette.pill_bg
            };
            let stroke = if is_active {
                Stroke::new(1.0, accent)
            } else if tab == RightPanelTab::Io && has_forces {
                Stroke::new(1.0, palette.accent_warn)
            } else {
                Stroke::new(1.0, palette.card_border)
            };
            let text_col = if is_active {
                palette.text_primary
            } else if tab == RightPanelTab::Io && has_forces {
                palette.accent_warn
            } else {
                palette.rung_text_dim
            };

            let btn = egui::Button::new(
                RichText::new(label)
                    .monospace()
                    .strong()
                    .size(9.5)
                    .color(text_col),
            )
            .fill(fill)
            .stroke(stroke)
            .min_size(Vec2::new(28.0, 24.0))
            .corner_radius(CornerRadius::same(4));

            if ui.add(btn).on_hover_text(tooltip).clicked() {
                app.right_panel_tab = tab.to_u8();
                app.show_right_panel = true;
                app.save_settings();
            }
        }
    });
}

pub fn render(ui: &mut Ui, app: &mut CanvasApp) {
    let palette = app.theme.palette();
    let sim_active = app.doc.simulator.is_active();

    // -------------------------------------------------------------------------
    // Top Navigation: Theme-Aware Compact Segmented Tab Bar
    // -------------------------------------------------------------------------
    let has_elem_sel = app.doc.selected_element_id.is_some() || !app.doc.selected_element_ids.is_empty();
    let has_rung_sel = app.doc.selected_rung_idx.is_some();
    let has_forces = !app.doc.simulator.forced_bits.is_empty();
    let in_count = app.doc.program.io_mappings.iter().filter(|m| m.is_input).count();
    let out_count = app.doc.program.io_mappings.iter().filter(|m| !m.is_input).count();
    let watch_count = app.watch_rows.len();

    let active_tab = RightPanelTab::from_u8(app.right_panel_tab);
    let narrow_panel = ui.available_width() < 298.0;

    egui::Frame::new()
        .fill(if palette.is_light() {
            Color32::from_rgb(228, 233, 241)
        } else {
            palette.pill_bg
        })
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, palette.card_border.gamma_multiply(0.6)))
        .inner_margin(egui::Margin::symmetric(2, 2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = if narrow_panel { 1.5 } else { 2.0 };
            ui.spacing_mut().button_padding = if narrow_panel {
                Vec2::new(3.5, 2.5)
            } else {
                Vec2::new(4.5, 3.0)
            };
            let font_sz = if narrow_panel { 10.0 } else { 10.5 };

            let tab_btn = |ui: &mut Ui,
                           label: &str,
                           active: bool,
                           accent: Color32,
                           inactive_tint: Option<Color32>,
                           hover: &str|
             -> bool {
                let fill = if active {
                    palette.tab_selected_bg
                } else {
                    Color32::TRANSPARENT
                };
                let stroke = if active {
                    Stroke::new(1.0, accent)
                } else {
                    Stroke::NONE
                };
                let text_col = if active {
                    palette.text_primary
                } else {
                    inactive_tint.unwrap_or(palette.rung_text_dim)
                };
                let btn = egui::Button::new(
                    RichText::new(label).size(font_sz).strong().color(text_col),
                )
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(4));
                ui.add(btn).on_hover_text(hover).clicked()
            };

            ui.horizontal(|ui| {
                if tab_btn(
                    ui,
                    "Props",
                    active_tab == RightPanelTab::Props,
                    palette.accent_heading,
                    if has_elem_sel || has_rung_sel {
                        Some(palette.accent_heading)
                    } else {
                        None
                    },
                    "Element & Network Properties",
                ) {
                    app.right_panel_tab = RightPanelTab::Props.to_u8();
                }

                let io_accent = if has_forces {
                    palette.accent_warn
                } else {
                    palette.accent_heading
                };
                let io_hover = format!(
                    "I/O Monitor ({} In / {} Out, Process Image)",
                    in_count, out_count
                );
                if tab_btn(
                    ui,
                    "I/O",
                    active_tab == RightPanelTab::Io,
                    io_accent,
                    if has_forces { Some(palette.accent_warn) } else { None },
                    &io_hover,
                ) {
                    app.right_panel_tab = RightPanelTab::Io.to_u8();
                }

                if tab_btn(
                    ui,
                    "Sys",
                    active_tab == RightPanelTab::Sys,
                    palette.accent_heading,
                    None,
                    "FX3U Special Relays (M8000–M8031) & Special Registers (D8000–D8031)",
                ) {
                    app.right_panel_tab = RightPanelTab::Sys.to_u8();
                }

                let watch_label = if narrow_panel {
                    format!("Wch({})", watch_count)
                } else {
                    format!("Watch ({})", watch_count)
                };
                if tab_btn(
                    ui,
                    &watch_label,
                    active_tab == RightPanelTab::Watch,
                    palette.accent_heading,
                    None,
                    "Real-time Data Watch Table",
                ) {
                    app.right_panel_tab = RightPanelTab::Watch.to_u8();
                }

                if tab_btn(
                    ui,
                    "XRef",
                    active_tab == RightPanelTab::XRef,
                    palette.accent_heading,
                    None,
                    "Cross-Reference & Used Devices (Double-Coil Check)",
                ) {
                    app.right_panel_tab = RightPanelTab::XRef.to_u8();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let collapse_btn = egui::Button::new(
                        RichText::new("»")
                            .strong()
                            .size(11.5)
                            .color(palette.text_primary),
                    )
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0, palette.card_border))
                    .min_size(Vec2::new(18.0, 20.0))
                    .corner_radius(CornerRadius::same(4));
                    if ui
                        .add(collapse_btn)
                        .on_hover_text("Collapse Right Panel (Ctrl+Shift+B)")
                        .clicked()
                    {
                        app.toggle_right_panel();
                    }
                });
            });
        });

    ui.add_space(3.0);
    ui.separator();

    // -------------------------------------------------------------------------
    // PKS Factory Simulator Control Bar (Dual-Role Modbus TCP Bridge)
    // -------------------------------------------------------------------------
    if app.work_mode == WorkMode::Simulator {
        let fio_running = app.factory_io_bridge.is_running();
        let (fio_connected, fio_listening, fio_status_detail, fio_tx, fio_rx, fio_err, fio_lat) =
            app.factory_io_bridge
                .shared()
                .lock()
                .map(|g| {
                    (
                        g.connected,
                        g.listening,
                        g.status_text.clone(),
                        g.tx_count,
                        g.rx_count,
                        g.error_count,
                        g.latency_ms,
                    )
                })
                .unwrap_or((false, false, "Disconnected".to_string(), 0, 0, 0, 0));
        let active_role = app
            .factory_io_bridge
            .active_role()
            .unwrap_or(app.factory_io_cfg.role);
        let (led_col, status_tag) = if fio_running && fio_connected {
            (
                palette.accent_ok,
                format!(":{} · {}ms", app.factory_io_cfg.port, fio_lat),
            )
        } else if fio_running && fio_listening {
            (
                palette.accent_warn,
                format!("Listen :{}", app.factory_io_cfg.port),
            )
        } else if fio_running {
            (
                palette.accent_warn,
                format!("Sync :{}", app.factory_io_cfg.port),
            )
        } else {
            (
                palette.accent_heading,
                format!("{} :{}", active_role.short_label(), app.factory_io_cfg.port),
            )
        };
        let border_col = if fio_running {
            led_col.gamma_multiply(0.65)
        } else if app.show_factory_io_dialog {
            palette.accent_heading.gamma_multiply(0.65)
        } else {
            palette.card_border
        };
        let tooltip = format!(
            "PKS Factory Simulator — Modbus TCP Bridge ({})\nEndpoint: {}:{} (Unit {})\nStatus: {}\nTX: {} · RX: {} · Err: {} · Latency: {} ms\nClick to configure & monitor",
            active_role.short_label(),
            app.factory_io_cfg.host,
            app.factory_io_cfg.port,
            app.factory_io_cfg.unit_id,
            fio_status_detail,
            fio_tx,
            fio_rx,
            fio_err,
            fio_lat
        );
        let mut open_modbus_dialog = false;
        let mut toggle_modbus_bridge = false;

        egui::Frame::new()
            .fill(palette.pill_bg)
            .stroke(Stroke::new(1.0, border_col))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.spacing_mut().button_padding = Vec2::new(6.0, 2.5);

                    let mut modbus_job = egui::text::LayoutJob::default();
                    modbus_job.append(
                        "● ",
                        0.0,
                        egui::text::TextFormat {
                            font_id: egui::FontId::proportional(10.0),
                            color: led_col,
                            ..Default::default()
                        },
                    );
                    modbus_job.append(
                        "PKS Factory Sim",
                        0.0,
                        egui::text::TextFormat {
                            font_id: egui::FontId::proportional(11.0),
                            color: palette.text_primary,
                            ..Default::default()
                        },
                    );

                    let mode_btn = egui::Button::new(modbus_job)
                        .fill(if app.show_factory_io_dialog {
                            palette.tab_selected_bg
                        } else {
                            palette.card_bg
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if fio_running || app.show_factory_io_dialog {
                                led_col.gamma_multiply(0.8)
                            } else {
                                palette.card_border
                            },
                        ))
                        .corner_radius(CornerRadius::same(4));

                    if ui.add(mode_btn).on_hover_text(&tooltip).clicked() {
                        open_modbus_dialog = true;
                    }

                    ui.label(
                        RichText::new(status_tag)
                            .monospace()
                            .size(9.5)
                            .color(if fio_running {
                                led_col
                            } else {
                                palette.rung_text_dim
                            }),
                    )
                    .on_hover_text(&tooltip);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (action_lbl, action_bg, action_tip) = if fio_running {
                            (
                                "Disconnect",
                                Color32::from_rgb(185, 28, 28),
                                "Stop PKS Factory Simulator Modbus TCP bridge",
                            )
                        } else {
                            (
                                "Connect",
                                Color32::from_rgb(3, 105, 161),
                                "Start PKS Factory Simulator Modbus TCP bridge",
                            )
                        };
                        let toggle_btn = egui::Button::new(
                            RichText::new(action_lbl)
                                .size(10.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(action_bg)
                        .corner_radius(CornerRadius::same(3));
                        if ui.add(toggle_btn).on_hover_text(action_tip).clicked() {
                            toggle_modbus_bridge = true;
                        }
                    });
                });
            });
        ui.add_space(4.0);

        if open_modbus_dialog {
            app.show_factory_io_dialog = true;
        }
        if toggle_modbus_bridge {
            app.toggle_factory_io_bridge();
        }
    }

    // -------------------------------------------------------------------------
    // Tab Contents
    // -------------------------------------------------------------------------
    match RightPanelTab::from_u8(app.right_panel_tab) {
        RightPanelTab::Props => render_element_inspector(ui, app, palette, sim_active),
        RightPanelTab::Io => render_io_ports(ui, app, palette, sim_active),
        RightPanelTab::Sys => render_special_registers(ui, app, palette, sim_active),
        RightPanelTab::Watch => render_watch_table(ui, app, palette, sim_active),
        RightPanelTab::XRef => render_cross_reference(ui, app, palette, sim_active),
    }
}

// =============================================================================
// TAB 0: PROPERTY INSPECTOR
// =============================================================================
fn render_element_inspector(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    sim_active: bool,
) {
    let initial_elem = app.doc.selected_element().cloned();
    let initial_comment = app.doc.selected_rung_idx
        .and_then(|i| app.doc.program.rungs.get(i))
        .map(|r| r.comment.clone());

    egui::ScrollArea::vertical()
        .id_salt("element_inspector_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut open_full_dialog = false;
            let mut deleted = false;
            let mut toggle_multi_mode = false;
            let mut clear_multi_sel = false;
            let mut new_contact_mode: Option<ContactMode> = None;
            let mut new_coil_mode: Option<CoilMode> = None;
            let mut quick_assign: Option<(String, String)> = None;
            let mut set_preset: Option<i32> = None;
            let mut toggle_input_var: Option<String> = None;
            let mut add_to_watch: Option<(String, String)> = None;
            let mut plot_in_chart: Option<String> = None;
            let plc_series = app.plc_target().to_series();
            let already_watched = initial_elem.as_ref().is_some_and(|el| {
                let n = el.name.trim();
                !n.is_empty()
                    && app
                        .watch_rows
                        .iter()
                        .any(|r| r.address.eq_ignore_ascii_case(n))
            });

            // Precompute live simulator readout for selected FxFunc before mutable borrow of elem
            let live_fx_readout: Option<String> = if sim_active {
                app.doc.selected_element().and_then(|el| {
                    if el.element_type != TypeTag::FxFunc {
                        return None;
                    }
                    let fx = el.fx_func.as_ref()?;
                    let dest = fx.primary_dest().trim();
                    let du = dest.to_ascii_uppercase();
                    if matches!(fx.op, FxFuncOp::Cmp | FxFuncOp::Zcp) {
                        if let Some(rest) = du.strip_prefix('M') {
                            if let Ok(base) = rest.parse::<usize>() {
                                let b0 = u8::from(app.doc.simulator.get_var_value(&format!("M{}", base)));
                                let b1 = u8::from(app.doc.simulator.get_var_value(&format!("M{}", base + 1)));
                                let b2 = u8::from(app.doc.simulator.get_var_value(&format!("M{}", base + 2)));
                                return Some(format!(
                                    "M{}={}  M{}={}  M{}={}",
                                    base, b0, base + 1, b1, base + 2, b2
                                ));
                            }
                        }
                    }
                    if du.starts_with('D') {
                        let val = app.doc.simulator.read_word(dest);
                        return Some(format!("{} = {}", dest, val));
                    }
                    Some(format!(
                        "{} = {}",
                        dest,
                        if app.doc.simulator.get_var_value(dest) { "ON (1)" } else { "OFF (0)" }
                    ))
                })
            } else {
                None
            };

            let mut addr_auto_resolve: Option<String> = None;

            if app.doc.selected_element_ids.len() > 1 {
                // Multi-Element Selection Mode
                rp_card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let count = app.doc.selected_element_ids.len();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Multi-Selection ({} elements)", count))
                                .color(palette.accent_heading)
                                .strong(),
                        );
                    });
                    ui.separator();

                    let mut tags = Vec::new();
                    for &id in &app.doc.selected_element_ids {
                        if let Some(el) = app.doc.element_by_id(id) {
                            tags.push(format!("{} ({})", el.name, el.element_type.display_name()));
                        }
                    }
                    ui.label(
                        RichText::new(tags.join(", "))
                            .monospace()
                            .small()
                            .color(palette.text_primary),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(RichText::new("Invert Mode (NO ↔ NC)").color(palette.accent_warn))
                            .clicked()
                        {
                            toggle_multi_mode = true;
                        }
                        if ui
                            .button(
                                RichText::new(format!("Delete All ({})", count))
                                    .color(palette.accent_danger),
                            )
                            .clicked()
                        {
                            deleted = true;
                        }
                        if ui.button("Clear Selection (Esc)").clicked() {
                            clear_multi_sel = true;
                        }
                    });
                });
            } else if let Some(elem) = app.doc.selected_element_mut() {
                // Single Element Selected

                // 1. Header Card: Type Badge & Status
                rp_card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let func_col = if palette.is_light() {
                            Color32::from_rgb(112, 42, 188)
                        } else {
                            Color32::from_rgb(180, 110, 240)
                        };
                        let (type_color, type_title) = match elem.element_type {
                            TypeTag::Contact => (palette.accent_heading, "CONTACT"),
                            TypeTag::Coil => (palette.accent_ok, "COIL"),
                            TypeTag::Ton => (palette.accent_warn, "TIMER"),
                            TypeTag::Ctu => (palette.accent_warn, "COUNTER"),
                            TypeTag::FxFunc => (func_col, "FX3U FNC"),
                            _ => (palette.rung_text_dim, "ELEMENT"),
                        };

                        let badge_frame = egui::Frame::new()
                            .fill(type_color.gamma_multiply(0.15))
                            .stroke(Stroke::new(1.0, type_color))
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(egui::Margin::symmetric(5, 2));

                        badge_frame.show(ui, |ui| {
                            ui.label(RichText::new(type_title).color(type_color).size(10.5).strong());
                        });

                        ui.label(RichText::new(format!("#{}", elem.id)).monospace().small().color(palette.rung_text_dim));

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(
                                    RichText::new("Edit…")
                                        .color(palette.accent_heading)
                                        .small(),
                                )
                                .on_hover_text("Open Full Element Configuration Dialog (Enter)")
                                .clicked()
                            {
                                open_full_dialog = true;
                            }
                            if sim_active {
                                let is_on = elem.is_done;
                                let status_badge = if is_on {
                                    RichText::new("● ACTIVE").color(palette.accent_ok).size(10.5).strong()
                                } else {
                                    RichText::new("○ OFF").color(palette.rung_text_dim).size(10.5)
                                };
                                ui.label(status_badge);
                            }
                        });
                    });
                });

                ui.add_space(4.0);

                // 2. Identification Card (FX3U Address, Symbol, Remark)
                rp_card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("FX3U Address & Symbol").strong().size(11.5).color(palette.accent_heading));
                    ui.separator();

                    egui::Grid::new("elem_id_grid")
                        .num_columns(2)
                        .spacing([8.0, 6.0])
                        .min_col_width(72.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new("FX3U Address:").color(palette.text_primary));
                            let field_w = (ui.available_width() - 4.0).max(115.0);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut elem.name)
                                    .hint_text("e.g. X0, Y0, M0, T0, C0, D0")
                                    .desired_width(field_w)
                            );
                            if resp.changed() {
                                elem.name = elem.name.to_ascii_uppercase();
                                if elem.element_type != TypeTag::FxFunc {
                                    if let Some(sr) =
                                        fxladder_core::lookup_special_register(&elem.name)
                                    {
                                        elem.symbol = sr.tag.to_string();
                                    } else {
                                        if fxladder_core::FX_SPECIAL_REGISTERS
                                            .iter()
                                            .any(|s| s.tag == elem.symbol)
                                        {
                                            elem.symbol.clear();
                                        }
                                        addr_auto_resolve = Some(elem.name.clone());
                                    }
                                }
                            }
                            ui.end_row();

                            ui.label(RichText::new("Symbol:").color(palette.text_primary));
                            let field_w = (ui.available_width() - 4.0).max(115.0);
                            let is_fx_func = elem.element_type == TypeTag::FxFunc;
                            let special_reg = fxladder_core::lookup_special_register(&elem.name);
                            if is_fx_func {
                                let mut sr_ops: Vec<&'static fxladder_core::SpecialRegisterInfo> =
                                    Vec::new();
                                if let Some(ref fx) = elem.fx_func {
                                    for arg in fx.active_args() {
                                        if let Some(sr) =
                                            fxladder_core::lookup_special_register(arg.trim())
                                        {
                                            if !sr_ops
                                                .iter()
                                                .any(|existing| existing.address == sr.address)
                                            {
                                                sr_ops.push(sr);
                                            }
                                        }
                                    }
                                }
                                let resp = egui::Frame::new()
                                    .fill(palette.pill_bg)
                                    .stroke(Stroke::new(1.0, palette.card_border))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(6, 3))
                                    .show(ui, |ui| {
                                        ui.set_min_width((field_w - 12.0).max(95.0));
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            if !sr_ops.is_empty() {
                                                ui.label(
                                                    RichText::new("AUTO")
                                                        .small()
                                                        .strong()
                                                        .color(palette.rung_text_dim),
                                                );
                                                let summary = sr_ops
                                                    .iter()
                                                    .map(|sr| format!("{}:{}", sr.address, sr.tag))
                                                    .collect::<Vec<_>>()
                                                    .join(" · ");
                                                ui.label(
                                                    RichText::new(summary)
                                                        .monospace()
                                                        .small()
                                                        .strong()
                                                        .color(palette.text_primary),
                                                );
                                            } else {
                                                let mnemonic = elem
                                                    .fx_func
                                                    .as_ref()
                                                    .map(|f| f.op.mnemonic())
                                                    .unwrap_or(elem.symbol.as_str());
                                                ui.label(
                                                    RichText::new("FNC")
                                                        .small()
                                                        .strong()
                                                        .color(palette.rung_text_dim),
                                                );
                                                ui.label(
                                                    RichText::new(mnemonic)
                                                        .monospace()
                                                        .small()
                                                        .strong()
                                                        .color(palette.text_primary),
                                                );
                                            }
                                        });
                                    })
                                    .response;
                                if !sr_ops.is_empty() {
                                    let hover = sr_ops
                                        .iter()
                                        .map(|sr| {
                                            format!(
                                                "{} ({}) — {}",
                                                sr.address, sr.name, sr.description
                                            )
                                        })
                                        .collect::<Vec<_>>()
                                        .join("\n");
                                    resp.on_hover_text(hover);
                                } else {
                                    resp.on_hover_text(
                                        "Instruction mnemonic is fixed by the selected FX3U function.",
                                    );
                                }
                            } else if let Some(sr) = special_reg {
                                if elem.symbol != sr.tag {
                                    elem.symbol = sr.tag.to_string();
                                }
                                egui::Frame::new()
                                    .fill(palette.accent_heading.gamma_multiply(0.10))
                                    .stroke(Stroke::new(
                                        1.0,
                                        palette.accent_heading.gamma_multiply(0.45),
                                    ))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(6, 3))
                                    .show(ui, |ui| {
                                        ui.set_min_width((field_w - 12.0).max(95.0));
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            ui.label(
                                                RichText::new("SYS")
                                                    .small()
                                                    .strong()
                                                    .color(palette.accent_heading),
                                            );
                                            ui.label(
                                                RichText::new(sr.tag)
                                                    .monospace()
                                                    .strong()
                                                    .color(palette.text_primary),
                                            );
                                        });
                                    })
                                    .response
                                    .on_hover_text(format!(
                                        "{} ({}) — {}\nSystem tag is fixed automatically. Edit Remark for local notes.",
                                        sr.address, sr.name, sr.description
                                    ));
                            } else {
                                ui.add(
                                    egui::TextEdit::singleline(&mut elem.symbol)
                                        .hint_text("e.g. START_PB")
                                        .desired_width(field_w),
                                );
                            }
                            ui.end_row();

                            ui.label(RichText::new("Remark:").color(palette.text_primary));
                            let field_w = (ui.available_width() - 4.0).max(115.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut elem.comment)
                                    .hint_text("Description...")
                                    .desired_width(field_w)
                            );
                            ui.end_row();
                        });
                });

                ui.add_space(4.0);

                // 3. Mode & Specific Parameters Card
                rp_card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match elem.element_type {
                        TypeTag::Contact => {
                            ui.label(RichText::new("Contact Mode").strong().size(11.5).color(palette.accent_heading));
                            ui.separator();

                            egui::Grid::new("contact_mode_grid")
                                .num_columns(2)
                                .spacing([6.0, 6.0])
                                .show(ui, |ui| {
                                    let is_no = elem.contact_mode == ContactMode::NormallyOpen;
                                    if ui
                                        .selectable_label(is_no, "NO [ ]")
                                        .on_hover_text("Normally Open Contact")
                                        .clicked()
                                        && !is_no
                                    {
                                        new_contact_mode = Some(ContactMode::NormallyOpen);
                                    }

                                    let is_nc = elem.contact_mode == ContactMode::NormallyClosed;
                                    if ui
                                        .selectable_label(is_nc, "NC [/]")
                                        .on_hover_text("Normally Closed Contact")
                                        .clicked()
                                        && !is_nc
                                    {
                                        new_contact_mode = Some(ContactMode::NormallyClosed);
                                    }
                                    ui.end_row();

                                    let is_rising = elem.contact_mode == ContactMode::RisingEdge;
                                    if ui
                                        .selectable_label(is_rising, "LDP [↑]")
                                        .on_hover_text("Rising Edge Contact (0 -> 1)")
                                        .clicked()
                                        && !is_rising
                                    {
                                        new_contact_mode = Some(ContactMode::RisingEdge);
                                    }

                                    let is_falling = elem.contact_mode == ContactMode::FallingEdge;
                                    if ui
                                        .selectable_label(is_falling, "LDF [↓]")
                                        .on_hover_text("Falling Edge Contact (1 -> 0)")
                                        .clicked()
                                        && !is_falling
                                    {
                                        new_contact_mode = Some(ContactMode::FallingEdge);
                                    }
                                    ui.end_row();
                                });
                        }
                        TypeTag::Coil => {
                            ui.label(RichText::new("Coil Mode").strong().size(11.5).color(palette.accent_heading));
                            ui.separator();

                            egui::Grid::new("coil_mode_grid")
                                .num_columns(3)
                                .spacing([6.0, 6.0])
                                .show(ui, |ui| {
                                    let is_norm = elem.coil_mode == CoilMode::Normal;
                                    if ui
                                        .selectable_label(is_norm, "OUT ( )")
                                        .on_hover_text("Normal Output Coil (OUT)")
                                        .clicked()
                                        && !is_norm
                                    {
                                        new_coil_mode = Some(CoilMode::Normal);
                                    }

                                    let is_set = elem.coil_mode == CoilMode::SetLatch;
                                    if ui
                                        .selectable_label(is_set, "SET (S)")
                                        .on_hover_text("Set Latch Coil (SET)")
                                        .clicked()
                                        && !is_set
                                    {
                                        new_coil_mode = Some(CoilMode::SetLatch);
                                    }

                                    let is_rst = elem.coil_mode == CoilMode::ResetUnlatch;
                                    if ui
                                        .selectable_label(is_rst, "RST (R)")
                                        .on_hover_text("Reset Unlatch Coil (RST)")
                                        .clicked()
                                        && !is_rst
                                    {
                                        new_coil_mode = Some(CoilMode::ResetUnlatch);
                                    }
                                    ui.end_row();
                                });
                        }
                        TypeTag::Ton => {
                            ui.label(RichText::new("On-Delay Timer (TON)").strong().size(11.5).color(palette.accent_heading));
                            ui.separator();

                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Preset (PT):").color(palette.text_primary));
                                ui.add(
                                    egui::DragValue::new(&mut elem.preset_value)
                                        .range(10..=600000)
                                        .speed(50)
                                        .suffix(" ms"),
                                );
                                let sec = elem.preset_value as f32 / 1000.0;
                                ui.label(RichText::new(format!("({:.2}s)", sec)).small().color(palette.rung_text_dim));
                            });

                            ui.add_space(4.0);
                            ui.label(RichText::new("Quick Presets:").small().color(palette.rung_text_dim));
                            ui.horizontal_wrapped(|ui| {
                                for &(label, ms) in &[
                                    ("100ms", 100),
                                    ("500ms", 500),
                                    ("1.0s", 1000),
                                    ("2.0s", 2000),
                                    ("3.0s", 3000),
                                    ("5.0s", 5000),
                                    ("10s", 10000),
                                ] {
                                    if ui.small_button(label).clicked() {
                                        set_preset = Some(ms);
                                    }
                                }
                            });

                            if sim_active {
                                ui.add_space(4.0);
                                let progress = if elem.preset_value > 0 {
                                    (elem.current_accum as f32 / elem.preset_value as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                ui.add(
                                    egui::ProgressBar::new(progress)
                                        .text(format!("{}/{} ms", elem.current_accum, elem.preset_value))
                                        .animate(sim_active && !elem.is_done),
                                );
                            }
                        }
                        TypeTag::Ctu => {
                            ui.label(RichText::new("Up Counter (CTU)").strong().size(11.5).color(palette.accent_heading));
                            ui.separator();

                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Preset (PV):").color(palette.text_primary));
                                ui.add(
                                    egui::DragValue::new(&mut elem.preset_value)
                                        .range(1..=10000)
                                        .speed(1),
                                );
                            });

                            ui.add_space(4.0);
                            ui.label(RichText::new("Quick Presets:").small().color(palette.rung_text_dim));
                            ui.horizontal_wrapped(|ui| {
                                for &pv in &[1, 3, 5, 10, 20, 50, 100] {
                                    if ui.small_button(format!("{}", pv)).clicked() {
                                        set_preset = Some(pv);
                                    }
                                }
                            });

                            if sim_active {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("Live Count: {} / PV: {}", elem.current_accum, elem.preset_value))
                                        .strong()
                                        .color(if elem.is_done { palette.accent_ok } else { palette.accent_warn }),
                                );
                            }
                        }
                        TypeTag::FxFunc => {
                            let fx = elem
                                .fx_func
                                .get_or_insert_with(|| FxFuncParams::new(FxFuncOp::Mov));
                            let header = if fx.op.is_inline_compare() {
                                "FX3U Contact Compare (LD/AND/OR)"
                            } else {
                                "FX3U Applied Instruction (FNC)"
                            };
                            ui.label(
                                RichText::new(header)
                                    .strong()
                                    .size(11.5)
                                    .color(palette.accent_heading),
                            );
                            ui.separator();

                            let cur_op = fx.op;
                            let mut chosen_op = cur_op;
                            egui::ComboBox::from_id_salt("fx_func_op_combo")
                                .width(ui.available_width().max(160.0))
                                .selected_text(format!(
                                    "{} — {}",
                                    cur_op.display_label(),
                                    cur_op.category().label()
                                ))
                                .show_ui(ui, |ui| {
                                    let mut cat_labels: Vec<&'static str> = Vec::new();
                                    for op in FxFuncOp::ALL {
                                        let lbl = op.category().label();
                                        if !cat_labels.contains(&lbl) {
                                            cat_labels.push(lbl);
                                        }
                                    }
                                    for (c_idx, cat_lbl) in cat_labels.into_iter().enumerate() {
                                        if c_idx > 0 {
                                            ui.separator();
                                        }
                                        ui.label(
                                            RichText::new(cat_lbl)
                                                .small()
                                                .strong()
                                                .color(palette.accent_heading),
                                        );
                                        for op in FxFuncOp::ALL
                                            .iter()
                                            .copied()
                                            .filter(|o| o.category().label() == cat_lbl)
                                        {
                                            let supported = plc_series.supports_fx_func(op);
                                            let lbl = if supported {
                                                format!(
                                                    "{} — {}",
                                                    op.display_label(),
                                                    op.description()
                                                )
                                            } else {
                                                format!(
                                                    "{} — {} [FX3U]",
                                                    op.display_label(),
                                                    op.description()
                                                )
                                            };
                                            ui.add_enabled_ui(supported, |ui| {
                                                if ui
                                                    .selectable_label(chosen_op == op, lbl)
                                                    .clicked()
                                                {
                                                    chosen_op = op;
                                                }
                                            });
                                        }
                                    }
                                });

                            if chosen_op != cur_op {
                                let preserve_args =
                                    cur_op.is_inline_compare() && chosen_op.is_inline_compare();
                                fx.op = chosen_op;
                                if !preserve_args {
                                    let defs = chosen_op.default_args();
                                    fx.args = [
                                        defs[0].to_string(),
                                        defs[1].to_string(),
                                        defs[2].to_string(),
                                        defs[3].to_string(),
                                        defs[4].to_string(),
                                    ];
                                }
                                let dest = fx.primary_dest().to_string();
                                elem.name = dest.clone();
                                elem.target_reg = dest;
                                elem.symbol = chosen_op.mnemonic().to_string();
                            }

                            ui.add_space(4.0);
                            let labels = fx.op.operand_labels();
                            let defs = fx.op.default_args();
                            let arity = fx.op.arity();
                            let primary_idx = fx.op.primary_dest_arg_index();

                            egui::Grid::new("fx_func_operands_grid")
                                .num_columns(2)
                                .spacing([8.0, 4.0])
                                .show(ui, |ui| {
                                    for idx in 0..arity {
                                        ui.label(
                                            RichText::new(labels[idx])
                                                .small()
                                                .color(palette.text_primary),
                                        );
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut fx.args[idx])
                                                        .hint_text(defs[idx])
                                                        .font(egui::TextStyle::Monospace)
                                                        .desired_width(110.0),
                                                )
                                                .changed()
                                            {
                                                fx.args[idx] = fx.args[idx].to_ascii_uppercase();
                                                if idx == primary_idx {
                                                    let d = fx.args[idx].trim().to_string();
                                                    elem.name = d.clone();
                                                    elem.target_reg = d;
                                                }
                                            }
                                            if let Some(sr) =
                                                fxladder_core::lookup_special_register(
                                                    fx.args[idx].trim(),
                                                )
                                            {
                                                egui::Frame::new()
                                                    .fill(
                                                        palette
                                                            .accent_heading
                                                            .gamma_multiply(0.14),
                                                    )
                                                    .stroke(Stroke::new(
                                                        1.0,
                                                        palette
                                                            .accent_heading
                                                            .gamma_multiply(0.5),
                                                    ))
                                                    .corner_radius(CornerRadius::same(3))
                                                    .inner_margin(egui::Margin::symmetric(4, 1))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(sr.tag)
                                                                .monospace()
                                                                .small()
                                                                .strong()
                                                                .color(palette.accent_heading),
                                                        );
                                                    })
                                                    .response
                                                    .on_hover_text(format!(
                                                        "{} ({}) — {}",
                                                        sr.address, sr.name, sr.description
                                                    ));
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });

                            ui.add_space(4.0);
                            egui::Frame::NONE
                                .fill(palette.pill_bg)
                                .stroke(Stroke::new(1.0, palette.accent_heading.gamma_multiply(0.5)))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("[ {} ]", fx.format_instruction()))
                                            .monospace()
                                            .strong()
                                            .size(11.5)
                                            .color(palette.accent_heading),
                                    );
                                });
                            ui.label(
                                RichText::new(fx.op.description())
                                    .small()
                                    .color(palette.rung_text_dim),
                            );
                            if let Some(ref live) = live_fx_readout {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(format!("Live: {}", live))
                                        .monospace()
                                        .small()
                                        .strong()
                                        .color(palette.accent_ok),
                                );
                            }
                        }
                        _ => {
                            ui.label(RichText::new("No special parameters").small().color(palette.rung_text_dim));
                        }
                    }
                });

                ui.add_space(4.0);

                // 4. Quick FX3U Address Assign Pills (1-Click)
                rp_card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Quick FX3U Address Assign (1-Click)").small().color(palette.rung_text_dim));
                    ui.separator();

                    ui.horizontal_wrapped(|ui| {
                        let presets: &[(&str, &str)] = match elem.element_type {
                            TypeTag::Coil => &[
                                ("Y0", "MOTOR_RUN"),
                                ("Y1", "LAMP_RUN"),
                                ("Y2", "ALARM_BUZZ"),
                                ("Y3", "LAMP_FAULT"),
                                ("M0", "FLAG_READY"),
                                ("M1", "FLAG_AUTO"),
                                ("M2", "FLAG_ERROR"),
                            ],
                            TypeTag::Ton => &[
                                ("T0", "TIMER_DELAY"),
                                ("T1", "TIMER_PULSE"),
                                ("T2", "TIMER_CYCLE"),
                                ("T3", "TIMER_SAFETY"),
                            ],
                            TypeTag::Ctu => &[
                                ("C0", "COUNTER_PART"),
                                ("C1", "COUNTER_BATCH"),
                                ("C2", "COUNTER_CYCLE"),
                            ],
                            _ => &[
                                ("X0", "START_PB"),
                                ("X1", "STOP_PB"),
                                ("X2", "SENS_LIMIT"),
                                ("X3", "EMERGENCY"),
                                ("Y0", "MOTOR_RUN"),
                                ("M0", "FLAG_READY"),
                                ("M8013", "CLK_1S"),
                                ("T0", "T0_DONE"),
                                ("C0", "C0_DONE"),
                            ],
                        };

                        for &(addr, sym) in presets {
                            let is_cur = elem.name == addr;
                            if ui
                                .selectable_label(is_cur, RichText::new(addr).monospace().small())
                                .clicked()
                                && !is_cur
                            {
                                quick_assign = Some((addr.to_string(), sym.to_string()));
                            }
                        }
                    });
                });

                ui.add_space(6.0);

                // 5. Action Control Bar
                let elem_addr_clean = elem.name.trim().to_string();
                let elem_sym_clean = elem.symbol.trim().to_string();
                ui.horizontal_wrapped(|ui| {
                    if !elem_addr_clean.is_empty() {
                        let watch_lbl = if already_watched {
                            "✓ Watched"
                        } else {
                            "+ Watch"
                        };
                        if ui
                            .button(
                                RichText::new(watch_lbl)
                                    .color(if already_watched {
                                        palette.accent_ok
                                    } else {
                                        palette.accent_heading
                                    })
                                    .small(),
                            )
                            .on_hover_text("Add this device to the Watch Table")
                            .clicked()
                        {
                            add_to_watch = Some((elem_addr_clean.clone(), elem_sym_clean));
                        }

                        if ui
                            .button(
                                RichText::new("~ Plot")
                                    .color(palette.accent_heading)
                                    .small(),
                            )
                            .on_hover_text("Monitor this signal in the Timing Chart")
                            .clicked()
                        {
                            plot_in_chart = Some(elem_addr_clean.clone());
                        }
                    }

                    if sim_active && elem_addr_clean.starts_with('X') {
                        if ui
                            .button(RichText::new("Toggle (Space)").color(palette.accent_ok).small())
                            .clicked()
                        {
                            toggle_input_var = Some(elem_addr_clean);
                        }
                    }

                    if ui
                        .button(RichText::new("Delete (Del)").color(palette.accent_danger).small())
                        .clicked()
                    {
                        deleted = true;
                    }
                });
            } else if let Some(r_idx) = app.doc.selected_rung_idx {
                // Active Network (Rung) Selected (No element selected)
                if let Some(rung) = app.doc.program.rungs.get_mut(r_idx) {
                    rp_card(palette).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Active Network #{:02}", r_idx + 1))
                                    .color(palette.accent_heading)
                                    .strong(),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if sim_active {
                                    let status_badge = if rung.is_energized {
                                        RichText::new("● ENERGIZED").color(palette.accent_ok).size(10.5).strong()
                                    } else {
                                        RichText::new("○ DE-ENERGIZED").color(palette.rung_text_dim).size(10.5)
                                    };
                                    ui.label(status_badge);
                                }
                            });
                        });
                        ui.separator();

                        ui.label(RichText::new("Network Title / Comment:").color(palette.text_primary));
                        let comment_resp = ui.add(
                            egui::TextEdit::multiline(&mut rung.comment)
                                .desired_rows(3)
                                .hint_text("Enter description for this network...\n(Press Enter for new line)")
                                .desired_width(f32::INFINITY),
                        );
                        let focus_flag_id = egui::Id::unique("canvas_focus_rung_comment");
                        if ui.ctx().data(|d| d.get_temp::<bool>(focus_flag_id)).unwrap_or(false) {
                            comment_resp.request_focus();
                            ui.ctx().data_mut(|d| d.insert_temp(focus_flag_id, false));
                        }

                        ui.add_space(4.0);
                        ui.label(RichText::new(format!("Elements: {} in series / parallel", rung.elements.len())).small().color(palette.rung_text_dim));
                    });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Tip: Click any contact or coil inside this network to view its element properties.")
                            .small()
                            .color(palette.rung_text_dim),
                    );
                }
            } else {
                // Nothing Selected: Concise Project Overview Card
                let total_elems: usize = app.doc.program.rungs.iter().map(|r| r.elements.len()).sum();
                let mcu_name = app.plc_target().mcu_name();
                rp_card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&app.doc.program.title)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!("MCU: {}", mcu_name))
                            .small()
                            .monospace()
                            .color(palette.accent_heading),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} networks · {} elements",
                            app.doc.program.rungs.len(),
                            total_elems
                        ))
                        .small()
                        .color(palette.rung_text_dim),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Select an element or network on canvas to inspect.")
                            .small()
                            .color(palette.rung_text_dim),
                    );
                });
            }

            // Apply Mutations
            let mut discrete_undo_pushed = false;
            if let Some(cm) = new_contact_mode {
                app.doc.push_undo_snapshot();
                discrete_undo_pushed = true;
                if let Some(elem) = app.doc.selected_element_mut() {
                    elem.contact_mode = cm;
                    app.doc.is_dirty = true;
                }
            }
            if let Some(cm) = new_coil_mode {
                app.doc.push_undo_snapshot();
                discrete_undo_pushed = true;
                if let Some(elem) = app.doc.selected_element_mut() {
                    elem.coil_mode = cm;
                    app.doc.is_dirty = true;
                }
            }
            if let Some((addr, fallback_sym)) = quick_assign {
                app.doc.push_undo_snapshot();
                discrete_undo_pushed = true;
                let is_special = fxladder_core::lookup_special_register(&addr).is_some();
                let existing_sym = app
                    .doc
                    .resolve_symbol_for_address(&addr)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&addr));
                let effective_sym = fxladder_core::lookup_special_register(&addr)
                    .map(|sr| sr.tag.to_string())
                    .or(existing_sym.clone())
                    .unwrap_or(fallback_sym);
                if let Some(elem) = app.doc.selected_element_mut() {
                    elem.name = addr.clone();
                    elem.symbol = effective_sym.clone();
                    app.doc.is_dirty = true;
                }
                // Only seed GlobalSymbolTable when the address had no existing user symbol
                if !is_special && existing_sym.is_none() {
                    app.doc.set_global_symbol(&addr, &effective_sym, None);
                }
            }
            if let Some(val) = set_preset {
                app.doc.push_undo_snapshot();
                discrete_undo_pushed = true;
                if let Some(elem) = app.doc.selected_element_mut() {
                    elem.preset_value = val;
                    app.doc.is_dirty = true;
                }
            }
            if let Some((w_addr, w_sym)) = add_to_watch {
                app.add_watch_row(&w_addr, &w_sym, WatchDisplayFormat::Auto);
                app.canvas.show_toast(
                    ToastKind::Success,
                    format!("Added {} to Watch Table", w_addr),
                    ui.input(|i| i.time),
                );
            }
            if let Some(p_addr) = plot_in_chart {
                app.timing_chart.add_channel(&p_addr);
                app.timing_chart.open = true;
            }
            if let Some(v) = toggle_input_var {
                app.doc.toggle_input(&v);
            }
            if toggle_multi_mode {
                app.doc.toggle_selected_elements_mode();
            }
            if clear_multi_sel {
                app.doc.clear_element_selection();
            }
            if deleted {
                app.doc.delete_selected_element();
            }
            if open_full_dialog {
                app.open_config_for_selected();
            }

            let did_addr_auto_resolve = addr_auto_resolve.is_some();
            if let Some(new_addr) = addr_auto_resolve {
                let resolved = app.doc.resolve_symbol_for_address(&new_addr);
                if let Some(sym) = resolved {
                    if !sym.is_empty() {
                        if let Some(elem) = app.doc.selected_element_mut() {
                            elem.symbol = sym;
                        }
                    }
                }
            }

            // Detect inline DragValue / TextEdit changes and push one undo snapshot per edit session
            let undo_session_id = egui::Id::unique("rp_inline_undo_session");
            let editing_active =
                ui.ctx().egui_wants_keyboard_input() || ui.input(|i| i.pointer.any_down());
            if !editing_active {
                ui.ctx().data_mut(|d| d.insert_temp(undo_session_id, false));
            }
            let mut session_undo_pushed = ui
                .ctx()
                .data(|d| d.get_temp::<bool>(undo_session_id))
                .unwrap_or(false);

            if let Some(ref init_el) = initial_elem {
                let curr_clone = app.doc.selected_element().cloned();
                if let Some(curr_el) = curr_clone {
                    if &curr_el != init_el {
                        if !discrete_undo_pushed && !session_undo_pushed {
                            if let Some(slot) = app.doc.selected_element_mut() {
                                *slot = init_el.clone();
                            }
                            app.doc.push_undo_snapshot();
                            if let Some(slot) = app.doc.selected_element_mut() {
                                *slot = curr_el.clone();
                            }
                            session_undo_pushed = true;
                            ui.ctx().data_mut(|d| d.insert_temp(undo_session_id, true));
                        }
                        app.doc.is_dirty = true;
                        if curr_el.element_type != TypeTag::FxFunc
                            && !did_addr_auto_resolve
                            && fxladder_core::lookup_special_register(&curr_el.name).is_none()
                            && (curr_el.symbol != init_el.symbol
                                || curr_el.comment != init_el.comment)
                        {
                            app.doc.set_global_symbol(
                                &curr_el.name,
                                &curr_el.symbol,
                                Some(&curr_el.comment),
                            );
                        }
                    }
                }
            }
            if let Some(ref init_c) = initial_comment {
                if let Some(r_idx) = app.doc.selected_rung_idx {
                    let curr_c = app.doc.program.rungs.get(r_idx).map(|r| r.comment.clone());
                    if let Some(curr_c) = curr_c {
                        if &curr_c != init_c {
                            if !session_undo_pushed {
                                if let Some(rung) = app.doc.program.rungs.get_mut(r_idx) {
                                    rung.comment = init_c.clone();
                                }
                                app.doc.push_undo_snapshot();
                                if let Some(rung) = app.doc.program.rungs.get_mut(r_idx) {
                                    rung.comment = curr_c;
                                }
                                ui.ctx().data_mut(|d| d.insert_temp(undo_session_id, true));
                            }
                            app.doc.is_dirty = true;
                        }
                    }
                }
            }
        });
}

// =============================================================================
// TAB 2: I/O PORTS & HARDWARE MONITOR
// =============================================================================

/// Parse a Mitsubishi FX1N / FX3U octal I/O address (`X0..X377`, `Y0..Y377`)
/// into its 0-based bit index. Returns `None` for invalid octal digits (e.g. `X8`, `Y18`) or wrong prefix.
pub(crate) fn parse_fx_io_bit_index(addr: &str, is_input: bool) -> Option<usize> {
    let trimmed = addr.trim().to_ascii_uppercase();
    let expected_prefix = if is_input { 'X' } else { 'Y' };
    let rest = trimmed.strip_prefix(expected_prefix)?;
    if !rest.is_empty() && rest.chars().all(|c| ('0'..='7').contains(&c)) {
        usize::from_str_radix(rest, 8).ok()
    } else {
        None
    }
}

/// Return the smallest non-negative bit index not currently used by an I/O mapping of the same direction.
pub(crate) fn next_available_io_index(
    io_mappings: &[fxladder_core::IOPortMapping],
    is_input: bool,
) -> usize {
    let used: std::collections::HashSet<usize> = io_mappings
        .iter()
        .filter(|m| m.is_input == is_input)
        .filter_map(|m| {
            parse_fx_io_bit_index(&m.plc_address, is_input)
                .or_else(|| parse_fx_io_bit_index(&m.iec_address, is_input))
        })
        .collect();
    (0..).find(|n| !used.contains(n)).unwrap_or(0)
}

/// Check whether `symbol` is already assigned to another I/O mapping or another address in `GlobalSymbolTable`.
pub(crate) fn is_io_symbol_duplicated(
    io_mappings: &[fxladder_core::IOPortMapping],
    symbols: &fxladder_core::GlobalSymbolTable,
    symbol: &str,
    self_iec: &str,
    self_plc: &str,
    self_global_idx: usize,
) -> bool {
    let sym = symbol.trim();
    if sym.is_empty() {
        return false;
    }
    if io_mappings
        .iter()
        .enumerate()
        .any(|(idx, m)| idx != self_global_idx && m.symbol.trim().eq_ignore_ascii_case(sym))
    {
        return true;
    }
    let has_iec = !self_iec.trim().is_empty();
    let has_plc = !self_plc.trim().is_empty();
    if !has_iec && !has_plc {
        return false;
    }
    let taken_vs_iec = if has_iec {
        symbols.is_symbol_taken_by_other(sym, self_iec)
    } else {
        true
    };
    let taken_vs_plc = if has_plc {
        symbols.is_symbol_taken_by_other(sym, self_plc)
    } else {
        true
    };
    taken_vs_iec && taken_vs_plc
}

fn render_io_ports(ui: &mut Ui, app: &mut CanvasApp, palette: ThemePalette, sim_active: bool) {
    let target = app.plc_target();
    let series = target.to_series();
    let target_mcu = target.mcu_name();
    let max_x_idx = series.max_x_index() as usize;
    let max_y_idx = series.max_y_index() as usize;
    let max_m_idx = series.max_m_index() as usize;
    let max_t_idx = series.max_t_index() as usize;
    let max_c_idx = series.max_c_index() as usize;
    let max_d_idx = series.max_d_index() as usize;
    let max_in = target.max_input_count();
    let max_out = target.max_output_count();
    let can_sim_toggle = app.work_mode == WorkMode::Simulator && sim_active;
    let in_count = app
        .doc
        .program
        .io_mappings
        .iter()
        .filter(|m| m.is_input)
        .count();
    let out_count = app
        .doc
        .program
        .io_mappings
        .iter()
        .filter(|m| !m.is_input)
        .count();

    let mut toggle_port_var: Option<String> = None;
    let mut requested_io_counts: Option<(usize, usize)> = None;
    let mut clear_all_forces = false;
    let mut force_action: Option<(u8, Option<bool>)> = None;
    let mut write_word_val: Option<(usize, i32)> = None;

    egui::ScrollArea::vertical()
        .id_salt("io_ports_monitor_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Active Forces Warning Banner
            if !app.doc.simulator.forced_bits.is_empty() {
                egui::Frame::new()
                    .fill(if palette.is_light() {
                        Color32::from_rgb(254, 243, 199)
                    } else {
                        Color32::from_rgba_unmultiplied(230, 126, 34, 30)
                    })
                    .stroke(Stroke::new(1.0, palette.accent_warn))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "ACTIVE FORCES: {} override(s)",
                                    app.doc.simulator.forced_bits.len()
                                ))
                                .strong()
                                .size(11.0)
                                .color(palette.accent_warn),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let rel_btn = egui::Button::new(
                                    RichText::new("Release All Forces")
                                        .size(10.5)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(192, 57, 43));
                                if ui.add(rel_btn).clicked() {
                                    clear_all_forces = true;
                                }
                            });
                        });
                    });
                ui.add_space(3.0);
            }

            // I/O Points Configuration Card (Board Preset + Custom In/Out Counts)
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let matched_preset = crate::target::FX_IO_PRESETS
                    .iter()
                    .find(|p| p.inputs == in_count && p.outputs == out_count);
                let combo_label = match matched_preset {
                    Some(p) => p.label.to_string(),
                    None => format!("Custom ({} / {})", in_count, out_count),
                };

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("I/O Points")
                            .strong()
                            .size(11.0)
                            .color(palette.accent_heading),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("io_board_preset_combo")
                            .selected_text(RichText::new(combo_label).size(10.5))
                            .width(142.0)
                            .show_ui(ui, |ui| {
                                for preset in &crate::target::FX_IO_PRESETS {
                                    let selected =
                                        preset.inputs == in_count && preset.outputs == out_count;
                                    if ui.selectable_label(selected, preset.label).clicked()
                                        && !selected
                                    {
                                        requested_io_counts =
                                            Some((preset.inputs, preset.outputs));
                                    }
                                }
                            });
                    });
                });

                ui.add_space(3.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let mut edit_in = in_count;
                    let mut edit_out = out_count;

                    ui.label(
                        RichText::new("In (X):")
                            .strong()
                            .size(10.5)
                            .color(palette.accent_warn),
                    );
                    ui.add_enabled_ui(in_count > 0, |ui| {
                        if ui
                            .small_button("-")
                            .on_hover_text("Decrease digital inputs by 1")
                            .clicked()
                        {
                            edit_in = in_count.saturating_sub(1);
                        }
                    });
                    ui.add_sized(
                        egui::vec2(40.0, 18.0),
                        egui::DragValue::new(&mut edit_in)
                            .range(0..=max_in)
                            .speed(0.2),
                    )
                    .on_hover_text(format!("Digital Input count (0–{})", max_in));
                    ui.add_enabled_ui(in_count < max_in, |ui| {
                        if ui
                            .small_button("+")
                            .on_hover_text("Increase digital inputs by 1")
                            .clicked()
                        {
                            edit_in = (in_count + 1).min(max_in);
                        }
                    });

                    ui.add_space(6.0);

                    ui.label(
                        RichText::new("Out (Y):")
                            .strong()
                            .size(10.5)
                            .color(palette.accent_ok),
                    );
                    ui.add_enabled_ui(out_count > 0, |ui| {
                        if ui
                            .small_button("-")
                            .on_hover_text("Decrease digital outputs by 1")
                            .clicked()
                        {
                            edit_out = out_count.saturating_sub(1);
                        }
                    });
                    ui.add_sized(
                        egui::vec2(40.0, 18.0),
                        egui::DragValue::new(&mut edit_out)
                            .range(0..=max_out)
                            .speed(0.2),
                    )
                    .on_hover_text(format!("Digital Output count (0–{})", max_out));
                    ui.add_enabled_ui(out_count < max_out, |ui| {
                        if ui
                            .small_button("+")
                            .on_hover_text("Increase digital outputs by 1")
                            .clicked()
                        {
                            edit_out = (out_count + 1).min(max_out);
                        }
                    });

                    if edit_in != in_count || edit_out != out_count {
                        requested_io_counts = Some((edit_in, edit_out));
                    }
                });
            });

            ui.add_space(4.0);

            // Digital Inputs Accordion
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let in_header = if in_count > 0 {
                    let top_bit = app
                        .doc
                        .program
                        .io_mappings
                        .iter()
                        .filter(|m| m.is_input)
                        .filter_map(|m| {
                            parse_fx_io_bit_index(&m.plc_address, true)
                                .or_else(|| parse_fx_io_bit_index(&m.iec_address, true))
                        })
                        .max()
                        .unwrap_or(in_count - 1);
                    format!("Digital Inputs (X0–X{:o}) [{}]", top_bit, in_count)
                } else {
                    "Digital Inputs [0]".to_string()
                };
                egui::CollapsingHeader::new(
                    RichText::new(in_header)
                        .strong()
                        .color(palette.accent_warn),
                )
                .id_salt("io_digital_inputs_acc")
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(in_count < max_in, |ui| {
                                if ui
                                    .small_button(RichText::new("+ Input").color(palette.accent_warn))
                                    .on_hover_text(format!(
                                        "Add a new {} Digital Input (max {})",
                                        target_mcu, max_in
                                    ))
                                    .clicked()
                                {
                                    requested_io_counts = Some((in_count + 1, out_count));
                                }
                            });
                            ui.add_enabled_ui(in_count > 0, |ui| {
                                if ui
                                    .small_button(RichText::new("- Input").color(palette.rung_text_dim))
                                    .on_hover_text("Remove the last Digital Input row")
                                    .clicked()
                                {
                                    requested_io_counts =
                                        Some((in_count.saturating_sub(1), out_count));
                                }
                            });
                        });
                    });
                    ui.add_space(2.0);

                    let mut input_sym_changed: Option<(String, String, String, String)> = None;
                    let io_snapshot = app.doc.program.io_mappings.clone();

                    egui::Grid::new("input_ports_grid")
                        .striped(true)
                        .num_columns(4)
                        .spacing([5.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("STATUS").strong().small().color(palette.rung_text_dim));
                            ui.label(RichText::new("FORCE").strong().small().color(palette.rung_text_dim));
                            ui.label(RichText::new("ADDR").strong().small().color(palette.rung_text_dim));
                            ui.label(RichText::new("SYMBOL").strong().small().color(palette.rung_text_dim));
                            ui.end_row();

                            let mut row_idx = 0usize;
                            for (global_idx, io) in app
                                .doc
                                .program
                                .io_mappings
                                .iter_mut()
                                .enumerate()
                                .filter(|(_, m)| m.is_input)
                            {
                                let cur_row = row_idx;
                                row_idx += 1;
                                let parsed_bit = parse_fx_io_bit_index(&io.plc_address, true);
                                let bit_idx = parsed_bit
                                    .or_else(|| parse_fx_io_bit_index(&io.iec_address, true))
                                    .unwrap_or(cur_row);
                                if io.iec_address.is_empty() {
                                    io.iec_address = format!("X{:o}", bit_idx);
                                }
                                let iec_addr = io.iec_address.clone();
                                let state = app.doc.simulator.get_var_value(&iec_addr);
                                let btn_bg = if state {
                                    Color32::from_rgb(28, 140, 62)
                                } else if app.theme.is_light() {
                                    Color32::from_rgb(228, 234, 244)
                                } else {
                                    Color32::from_rgb(32, 38, 50)
                                };
                                let btn_fg = if state {
                                    Color32::WHITE
                                } else {
                                    palette.text_primary
                                };

                                let btn = egui::Button::new(
                                    RichText::new(if state { "● ON" } else { "○ OFF" })
                                        .size(11.0)
                                        .color(btn_fg),
                                )
                                .min_size(Vec2::new(44.0, 20.0))
                                .fill(btn_bg);

                                if ui
                                    .add_enabled(can_sim_toggle, btn)
                                    .on_hover_text(format!("{} [{}] (Pin {}) — Click to toggle ON/OFF", io.symbol, iec_addr, io.hw_pin))
                                    .on_disabled_hover_text(if app.work_mode == WorkMode::Edit {
                                        "Start Simulator (F5) to toggle inputs"
                                    } else {
                                        "Use Force menu to override bits in Online / Stopped mode"
                                    })
                                    .clicked()
                                {
                                    toggle_port_var = Some(iec_addr.clone());
                                }

                                // FORCE Column
                                if bit_idx >= 32 {
                                    ui.add_enabled(
                                        false,
                                        egui::Button::new(RichText::new("Force").size(10.5))
                                            .min_size(Vec2::new(42.0, 20.0)),
                                    )
                                    .on_disabled_hover_text(
                                        "Force override supports X0–X37 (32 pts)",
                                    );
                                } else {
                                    let vm_addr = bit_idx as u8;
                                    let is_forced = app.doc.simulator.is_bit_forced(vm_addr);
                                    if let Some(forced_val) = is_forced {
                                        let f_btn = egui::Button::new(
                                            RichText::new(if forced_val { "F: 1" } else { "F: 0" })
                                                .size(10.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(211, 84, 0))
                                        .min_size(Vec2::new(42.0, 20.0));
                                        if ui
                                            .add(f_btn)
                                            .on_hover_text(
                                                "Bit is FORCED. Click to RELEASE force override.",
                                            )
                                            .clicked()
                                        {
                                            force_action = Some((vm_addr, None));
                                        }
                                    } else {
                                        ui.menu_button("Force", |ui| {
                                            if ui.button("Force ON (1)").clicked() {
                                                force_action = Some((vm_addr, Some(true)));
                                                ui.close();
                                            }
                                            if ui.button("Force OFF (0)").clicked() {
                                                force_action = Some((vm_addr, Some(false)));
                                                ui.close();
                                            }
                                        })
                                        .response
                                        .on_hover_text("Force override Input ON/OFF");
                                    }
                                }

                                let valid_bit = parsed_bit.is_some_and(|b| b <= max_x_idx);
                                let addr_color = if valid_bit {
                                    palette.accent_warn
                                } else {
                                    palette.accent_danger
                                };
                                let addr_hover = if valid_bit {
                                    format!(
                                        "{} Octal Input Address (X0–X{:o}) | Pin: {}",
                                        target_mcu, max_x_idx, io.hw_pin
                                    )
                                } else {
                                    format!(
                                        "Invalid {} octal address (expected X0–X{:o}, octal digits 0–7)",
                                        target_mcu, max_x_idx
                                    )
                                };
                                if ui
                                    .add_sized(
                                        egui::vec2(78.0, 20.0),
                                        egui::TextEdit::singleline(&mut io.plc_address)
                                            .font(egui::TextStyle::Monospace)
                                            .text_color(addr_color)
                                            .desired_width(78.0),
                                    )
                                    .on_hover_text(addr_hover)
                                    .changed()
                                {
                                    app.doc.is_dirty = true;
                                    if let Some(new_bit) = parse_fx_io_bit_index(&io.plc_address, true) {
                                        io.iec_address = format!("X{:o}", new_bit);
                                        input_sym_changed = Some((
                                            io.iec_address.clone(),
                                            io.plc_address.clone(),
                                            io.symbol.clone(),
                                            io.description.clone(),
                                        ));
                                    }
                                }

                                let is_dup = is_io_symbol_duplicated(
                                    &io_snapshot,
                                    &app.doc.program.symbols,
                                    &io.symbol,
                                    &io.iec_address,
                                    &io.plc_address,
                                    global_idx,
                                );
                                let sym_w = (ui.available_width() - 4.0).max(70.0);
                                let mut sym_edit =
                                    egui::TextEdit::singleline(&mut io.symbol).desired_width(sym_w);
                                if is_dup {
                                    sym_edit = sym_edit.text_color(palette.accent_danger);
                                }
                                let mut sym_resp = ui.add(sym_edit);
                                if is_dup {
                                    sym_resp = sym_resp.on_hover_text(format!(
                                        "⚠ Duplicate symbol '{}' — already assigned to another address",
                                        io.symbol.trim()
                                    ));
                                }
                                if sym_resp.changed() {
                                    app.doc.is_dirty = true;
                                    input_sym_changed = Some((
                                        io.iec_address.clone(),
                                        io.plc_address.clone(),
                                        io.symbol.clone(),
                                        io.description.clone(),
                                    ));
                                }
                                if sym_resp.lost_focus() && io.symbol.trim().is_empty() {
                                    let plc = io.plc_address.trim().to_ascii_uppercase();
                                    io.symbol = if plc.is_empty() {
                                        io.iec_address.clone()
                                    } else {
                                        plc
                                    };
                                    app.doc.is_dirty = true;
                                    input_sym_changed = Some((
                                        io.iec_address.clone(),
                                        io.plc_address.clone(),
                                        io.symbol.clone(),
                                        io.description.clone(),
                                    ));
                                }
                                ui.end_row();
                            }
                        });

                    if let Some((iec_addr, plc_addr, new_sym, desc)) = input_sym_changed {
                        app.doc.set_global_symbol(&iec_addr, &new_sym, Some(&desc));
                        if !plc_addr.is_empty() {
                            app.doc.set_global_symbol(&plc_addr, &new_sym, Some(&desc));
                        }
                    }
                });
            });

            ui.add_space(4.0);

            // Digital Outputs Accordion
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let out_header = if out_count > 0 {
                    let top_bit = app
                        .doc
                        .program
                        .io_mappings
                        .iter()
                        .filter(|m| !m.is_input)
                        .filter_map(|m| {
                            parse_fx_io_bit_index(&m.plc_address, false)
                                .or_else(|| parse_fx_io_bit_index(&m.iec_address, false))
                        })
                        .max()
                        .unwrap_or(out_count - 1);
                    format!("Digital Outputs (Y0–Y{:o}) [{}]", top_bit, out_count)
                } else {
                    "Digital Outputs [0]".to_string()
                };
                egui::CollapsingHeader::new(
                    RichText::new(out_header)
                        .strong()
                        .color(palette.accent_ok),
                )
                .id_salt("io_digital_outputs_acc")
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(out_count < max_out, |ui| {
                                if ui
                                    .small_button(RichText::new("+ Output").color(palette.accent_ok))
                                    .on_hover_text(format!(
                                        "Add a new {} Digital Output (max {})",
                                        target_mcu, max_out
                                    ))
                                    .clicked()
                                {
                                    requested_io_counts = Some((in_count, out_count + 1));
                                }
                            });
                            ui.add_enabled_ui(out_count > 0, |ui| {
                                if ui
                                    .small_button(RichText::new("- Output").color(palette.rung_text_dim))
                                    .on_hover_text("Remove the last Digital Output row")
                                    .clicked()
                                {
                                    requested_io_counts =
                                        Some((in_count, out_count.saturating_sub(1)));
                                }
                            });
                        });
                    });
                    ui.add_space(2.0);

                    let mut output_sym_changed: Option<(String, String, String, String)> = None;
                    let io_snapshot = app.doc.program.io_mappings.clone();

                    egui::Grid::new("output_ports_grid")
                        .striped(true)
                        .num_columns(4)
                        .spacing([5.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("LED").strong().small().color(palette.rung_text_dim));
                            ui.label(RichText::new("FORCE").strong().small().color(palette.rung_text_dim));
                            ui.label(RichText::new("ADDR").strong().small().color(palette.rung_text_dim));
                            ui.label(RichText::new("SYMBOL").strong().small().color(palette.rung_text_dim));
                            ui.end_row();

                            let mut row_idx = 0usize;
                            for (global_idx, io) in app
                                .doc
                                .program
                                .io_mappings
                                .iter_mut()
                                .enumerate()
                                .filter(|(_, m)| !m.is_input)
                            {
                                let cur_row = row_idx;
                                row_idx += 1;
                                let parsed_bit = parse_fx_io_bit_index(&io.plc_address, false);
                                let bit_idx = parsed_bit
                                    .or_else(|| parse_fx_io_bit_index(&io.iec_address, false))
                                    .unwrap_or(cur_row);
                                if io.iec_address.is_empty() {
                                    io.iec_address = format!("Y{:o}", bit_idx);
                                }
                                let iec_addr = io.iec_address.clone();
                                let state = app.doc.simulator.get_var_value(&iec_addr);
                                let badge = if state { "● ON" } else { "○ OFF" };
                                let led_color = if state {
                                    palette.wire_energized
                                } else {
                                    palette.rung_text_dim
                                };

                                ui.label(
                                    RichText::new(badge)
                                        .monospace()
                                        .size(11.0)
                                        .color(led_color),
                                )
                                .on_hover_text(format!("{} [{}] (Pin {})", io.symbol, iec_addr, io.hw_pin));

                                // FORCE Column
                                if bit_idx >= 32 {
                                    ui.add_enabled(
                                        false,
                                        egui::Button::new(RichText::new("Force").size(10.5))
                                            .min_size(Vec2::new(42.0, 20.0)),
                                    )
                                    .on_disabled_hover_text(
                                        "Force override supports Y0–Y37 (32 pts)",
                                    );
                                } else {
                                    let vm_addr = 0x20u8 + (bit_idx as u8);
                                    let is_forced = app.doc.simulator.is_bit_forced(vm_addr);
                                    if let Some(forced_val) = is_forced {
                                        let f_btn = egui::Button::new(
                                            RichText::new(if forced_val { "F: 1" } else { "F: 0" })
                                                .size(10.5)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(211, 84, 0))
                                        .min_size(Vec2::new(42.0, 20.0));
                                        if ui
                                            .add(f_btn)
                                            .on_hover_text(
                                                "Output is FORCED. Click to RELEASE force override.",
                                            )
                                            .clicked()
                                        {
                                            force_action = Some((vm_addr, None));
                                        }
                                    } else {
                                        ui.menu_button("Force", |ui| {
                                            if ui.button("Force ON (1)").clicked() {
                                                force_action = Some((vm_addr, Some(true)));
                                                ui.close();
                                            }
                                            if ui.button("Force OFF (0)").clicked() {
                                                force_action = Some((vm_addr, Some(false)));
                                                ui.close();
                                            }
                                        })
                                        .response
                                        .on_hover_text("Force override Output ON/OFF");
                                    }
                                }

                                let valid_bit = parsed_bit.is_some_and(|b| b <= max_y_idx);
                                let addr_color = if valid_bit {
                                    palette.accent_ok
                                } else {
                                    palette.accent_danger
                                };
                                let addr_hover = if valid_bit {
                                    format!(
                                        "{} Octal Output Address (Y0–Y{:o}) | Pin: {}",
                                        target_mcu, max_y_idx, io.hw_pin
                                    )
                                } else {
                                    format!(
                                        "Invalid {} octal address (expected Y0–Y{:o}, octal digits 0–7)",
                                        target_mcu, max_y_idx
                                    )
                                };
                                if ui
                                    .add_sized(
                                        egui::vec2(78.0, 20.0),
                                        egui::TextEdit::singleline(&mut io.plc_address)
                                            .font(egui::TextStyle::Monospace)
                                            .text_color(addr_color)
                                            .desired_width(78.0),
                                    )
                                    .on_hover_text(addr_hover)
                                    .changed()
                                {
                                    app.doc.is_dirty = true;
                                    if let Some(new_bit) = parse_fx_io_bit_index(&io.plc_address, false) {
                                        io.iec_address = format!("Y{:o}", new_bit);
                                        output_sym_changed = Some((
                                            io.iec_address.clone(),
                                            io.plc_address.clone(),
                                            io.symbol.clone(),
                                            io.description.clone(),
                                        ));
                                    }
                                }

                                let is_dup = is_io_symbol_duplicated(
                                    &io_snapshot,
                                    &app.doc.program.symbols,
                                    &io.symbol,
                                    &io.iec_address,
                                    &io.plc_address,
                                    global_idx,
                                );
                                let sym_w = (ui.available_width() - 4.0).max(70.0);
                                let mut sym_edit =
                                    egui::TextEdit::singleline(&mut io.symbol).desired_width(sym_w);
                                if is_dup {
                                    sym_edit = sym_edit.text_color(palette.accent_danger);
                                }
                                let mut sym_resp = ui.add(sym_edit);
                                if is_dup {
                                    sym_resp = sym_resp.on_hover_text(format!(
                                        "⚠ Duplicate symbol '{}' — already assigned to another address",
                                        io.symbol.trim()
                                    ));
                                }
                                if sym_resp.changed() {
                                    app.doc.is_dirty = true;
                                    output_sym_changed = Some((
                                        io.iec_address.clone(),
                                        io.plc_address.clone(),
                                        io.symbol.clone(),
                                        io.description.clone(),
                                    ));
                                }
                                if sym_resp.lost_focus() && io.symbol.trim().is_empty() {
                                    let plc = io.plc_address.trim().to_ascii_uppercase();
                                    io.symbol = if plc.is_empty() {
                                        io.iec_address.clone()
                                    } else {
                                        plc
                                    };
                                    app.doc.is_dirty = true;
                                    output_sym_changed = Some((
                                        io.iec_address.clone(),
                                        io.plc_address.clone(),
                                        io.symbol.clone(),
                                        io.description.clone(),
                                    ));
                                }
                                ui.end_row();
                            }
                        });

                    if let Some((iec_addr, plc_addr, new_sym, desc)) = output_sym_changed {
                        app.doc.set_global_symbol(&iec_addr, &new_sym, Some(&desc));
                        if !plc_addr.is_empty() {
                            app.doc.set_global_symbol(&plc_addr, &new_sym, Some(&desc));
                        }
                    }
                });
            });

            ui.add_space(4.0);

            // Live Process Image Accordion (M0–M63, D0.., T, C, ACC)
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let pi_header = if app.online_mode {
                    RichText::new("Process Image (M, D, T, C) · ● LIVE")
                        .strong()
                        .color(palette.accent_ok)
                } else {
                    RichText::new("Process Image (M, D, T, C)")
                        .strong()
                        .color(palette.accent_heading)
                };
                egui::CollapsingHeader::new(pi_header)
                    .id_salt("io_process_image_acc")
                    .default_open(false)
                    .show(ui, |ui| {
                        // 1. Accumulator row
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("ACC:").strong().small().color(palette.rung_text_dim));
                            let acc_b = app.doc.simulator.acc_bool;
                            let acc_w = app.doc.simulator.acc_word;
                            ui.label(
                                RichText::new(format!("Bit = {}", u8::from(acc_b)))
                                    .monospace()
                                    .small()
                                    .color(if acc_b { palette.accent_ok } else { palette.text_primary }),
                            );
                            ui.separator();
                            ui.label(
                                RichText::new(format!("Word = {}", acc_w))
                                    .monospace()
                                    .small()
                                    .color(palette.accent_heading),
                            );
                        });

                        ui.add_space(3.0);

                        // 2. Internal Relays (paged 8-bit block: M<base>..M<base+7>)
                        let m_base_id = egui::Id::unique("pi_m_base_offset");
                        let mut m_base = ui
                            .ctx()
                            .data(|d| d.get_temp::<usize>(m_base_id))
                            .unwrap_or(0)
                            .min(max_m_idx.saturating_sub(7));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Relays (M{}–M{}):", m_base, m_base + 7))
                                    .small()
                                    .color(palette.rung_text_dim),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_enabled_ui(m_base + 8 <= max_m_idx, |ui| {
                                    if ui.small_button("▶").on_hover_text("Next 8 M relays").clicked() {
                                        m_base = (m_base + 8).min(max_m_idx.saturating_sub(7));
                                        ui.ctx().data_mut(|d| d.insert_temp(m_base_id, m_base));
                                    }
                                });
                                ui.add_enabled_ui(m_base > 0, |ui| {
                                    if ui.small_button("◀").on_hover_text("Previous 8 M relays").clicked() {
                                        m_base = m_base.saturating_sub(8);
                                        ui.ctx().data_mut(|d| d.insert_temp(m_base_id, m_base));
                                    }
                                });
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            for offset in 0..8 {
                                let i = m_base + offset;
                                let addr = format!("M{}", i);
                                let vm_m_addr = if i < 64 { Some(0x40u8 + (i as u8)) } else { None };
                                let m_forced = vm_m_addr.and_then(|a| app.doc.simulator.is_bit_forced(a));
                                let m_on = app.doc.simulator.get_var_value(&addr);

                                let (col, txt) = if let Some(f_val) = m_forced {
                                    (
                                        if m_on {
                                            Color32::WHITE
                                        } else {
                                            palette.accent_warn
                                        },
                                        format!("M{}:{} F:{}", i, u8::from(m_on), if f_val { 1 } else { 0 }),
                                    )
                                } else {
                                    (
                                        if m_on {
                                            Color32::WHITE
                                        } else {
                                            palette.rung_text_dim
                                        },
                                        format!("M{}:{}", i, u8::from(m_on)),
                                    )
                                };

                                let resp = ui.add_enabled(
                                    can_sim_toggle,
                                    egui::Button::selectable(m_on, RichText::new(txt).monospace().size(10.5).color(col)),
                                );
                                if resp.clicked() {
                                    toggle_port_var = Some(addr.clone());
                                }
                                if let Some(m_addr) = vm_m_addr {
                                    resp.context_menu(|ui| {
                                        ui.label(RichText::new(format!("Internal Relay M{}", i)).strong());
                                        if ui.button("Force ON (1)").clicked() {
                                            force_action = Some((m_addr, Some(true)));
                                            ui.close();
                                        }
                                        if ui.button("Force OFF (0)").clicked() {
                                            force_action = Some((m_addr, Some(false)));
                                            ui.close();
                                        }
                                        if m_forced.is_some() {
                                            if ui.button("Release Force").clicked() {
                                                force_action = Some((m_addr, None));
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                            }
                        });

                        ui.add_space(4.0);

                        // 3. Timers (T) / Counters (C) / Data Registers (D) with block pager
                        let tcd_base_id = egui::Id::unique("pi_tcd_base_offset");
                        let mut tcd_base = ui
                            .ctx()
                            .data(|d| d.get_temp::<usize>(tcd_base_id))
                            .unwrap_or(0)
                            .min(max_d_idx.saturating_sub(3));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Block #{}–#{}", tcd_base, tcd_base + 3))
                                    .small()
                                    .color(palette.rung_text_dim),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_enabled_ui(tcd_base + 4 <= max_d_idx, |ui| {
                                    if ui.small_button("▶").on_hover_text("Next 4 T/C/D devices").clicked() {
                                        tcd_base = (tcd_base + 4).min(max_d_idx.saturating_sub(3));
                                        ui.ctx().data_mut(|d| d.insert_temp(tcd_base_id, tcd_base));
                                    }
                                });
                                ui.add_enabled_ui(tcd_base > 0, |ui| {
                                    if ui.small_button("◀").on_hover_text("Previous 4 T/C/D devices").clicked() {
                                        tcd_base = tcd_base.saturating_sub(4);
                                        ui.ctx().data_mut(|d| d.insert_temp(tcd_base_id, tcd_base));
                                    }
                                });
                                if tcd_base > 0 && ui.small_button("0").on_hover_text("Reset offset to 0").clicked() {
                                    tcd_base = 0;
                                    ui.ctx().data_mut(|d| d.insert_temp(tcd_base_id, 0usize));
                                }
                            });
                        });

                        egui::Grid::new("live_tc_d_grid")
                            .striped(true)
                            .num_columns(3)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("TIMERS (T)").strong().small().color(palette.rung_text_dim));
                                ui.label(RichText::new("COUNTERS (C)").strong().small().color(palette.rung_text_dim));
                                ui.label(RichText::new(format!("DATA (D{}–D{})", tcd_base, tcd_base + 3)).strong().small().color(palette.rung_text_dim));
                                ui.end_row();

                                for offset in 0..4 {
                                    let i = tcd_base + offset;
                                    if i <= max_t_idx {
                                        let (t_cv, t_q) = app
                                            .doc
                                            .simulator
                                            .timers
                                            .get(&format!("T{}", i))
                                            .copied()
                                            .unwrap_or((0, false));
                                        let t_col = if t_q { palette.accent_ok } else { palette.text_primary };
                                        ui.label(
                                            RichText::new(format!("T{}: {}ms ({})", i, t_cv, u8::from(t_q)))
                                                .monospace()
                                                .size(10.0)
                                                .color(t_col),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").small().color(palette.rung_text_dim));
                                    }

                                    if i <= max_c_idx {
                                        let (c_cv, c_q, _) = app
                                            .doc
                                            .simulator
                                            .counters
                                            .get(&format!("C{}", i))
                                            .copied()
                                            .unwrap_or((0, false, false));
                                        let c_col = if c_q { palette.accent_ok } else { palette.text_primary };
                                        ui.label(
                                            RichText::new(format!("C{}: {} ({})", i, c_cv, u8::from(c_q)))
                                                .monospace()
                                                .size(10.0)
                                                .color(c_col),
                                        );
                                    } else {
                                        ui.label(RichText::new("—").small().color(palette.rung_text_dim));
                                    }

                                    let mw_val = app
                                        .doc
                                        .simulator
                                        .registers
                                        .get(&format!("D{}", i))
                                        .copied()
                                        .unwrap_or(0);

                                    let buf_id = egui::Id::unique(("pi_d_write_buf", i));
                                    let btn_resp = ui.menu_button(
                                        RichText::new(format!("D{}: {}", i, mw_val))
                                            .monospace()
                                            .size(10.0)
                                            .color(if mw_val != 0 {
                                                palette.accent_heading
                                            } else {
                                                palette.text_primary
                                            }),
                                        |ui| {
                                            ui.label(RichText::new(format!("Direct Write to D{}", i)).strong());
                                            let mut edit_val = ui
                                                .ctx()
                                                .data(|d| d.get_temp::<i32>(buf_id))
                                                .unwrap_or(mw_val);
                                            ui.horizontal(|ui| {
                                                let dv = ui.add(egui::DragValue::new(&mut edit_val).speed(1.0));
                                                if dv.changed() {
                                                    ui.ctx().data_mut(|d| d.insert_temp(buf_id, edit_val));
                                                }
                                                let enter_commit = dv.lost_focus()
                                                    && ui.input(|inp| inp.key_pressed(egui::Key::Enter));
                                                if ui.button("Write").clicked() || enter_commit {
                                                    write_word_val = Some((i, edit_val));
                                                    ui.ctx().data_mut(|d| d.remove::<i32>(buf_id));
                                                    ui.close();
                                                }
                                            });
                                        },
                                    )
                                    .response;
                                    if btn_resp.clicked() {
                                        ui.ctx().data_mut(|d| d.insert_temp(buf_id, mw_val));
                                    }
                                    btn_resp.on_hover_text(format!("D{} — Click to direct write register value", i));

                                    ui.end_row();
                                }
                            });
                    });
            });

        });

    if let Some((new_in, new_out)) = requested_io_counts {
        app.set_io_counts(new_in, new_out);
    }
    if clear_all_forces {
        app.clear_all_forces();
    }
    if let Some((addr, maybe_val)) = force_action {
        if let Some(val) = maybe_val {
            app.force_bit(addr, val);
        } else {
            app.unforce_bit(addr);
        }
    }
    if let Some((reg_idx, val)) = write_word_val {
        if reg_idx <= usize::from(u8::MAX) {
            app.write_word_register(reg_idx as u8, val);
        } else {
            app.doc.simulator.write_word(&format!("D{}", reg_idx), val);
        }
    }
    if let Some(var) = toggle_port_var {
        app.doc.toggle_input(&var);
    }
}

// =============================================================================
// TAB 3: SPECIAL REGISTERS & SYSTEM RELAYS (M8000+ / D8000+)
// =============================================================================
#[derive(Clone, Copy)]
struct SpecialRegisterCardItem {
    addr: &'static str,
    tag: &'static str,
    name: &'static str,
    category_id: u8, // 1: Flags, 2: Clocks, 3: Diagnostics, 4: System, 5: Latch, 6: RTC, 7: Serial, 8: Motion
    desc: &'static str,
    is_bit: bool,
    default_hint: &'static str,
}

const RETAIN_RANGE_CARDS: &[SpecialRegisterCardItem] = &[
    SpecialRegisterCardItem {
        addr: "M64..M95",
        tag: "RETAIN_M",
        name: "Latch Bit Relays",
        category_id: 5,
        desc: "32 RETAIN Bit Relays preserved across STOP/RUN cycles",
        is_bit: true,
        default_hint: "Retentive",
    },
    SpecialRegisterCardItem {
        addr: "D96..D127",
        tag: "RETAIN_D",
        name: "Latch Word Registers",
        category_id: 5,
        desc: "32 RETAIN Word Registers preserved across STOP/RUN cycles",
        is_bit: false,
        default_hint: "Retentive",
    },
];

/// Live value of `D8007` (RETAIN save count) if the simulator / online snapshot provides it.
fn retain_save_count(app: &CanvasApp) -> Option<i32> {
    app.doc.simulator.registers.get("D8007").copied()
}

/// Compact 1-line strip describing the RETAIN area and showing `D8007` (save count).
fn render_retain_info(ui: &mut Ui, app: &CanvasApp, palette: ThemePalette) {
    let hover_info = "Retained Memory (Local Simulator)\n\
        Bits M64..M95 and Data Registers D96..D127.\n\
        Preserved across STOP/RUN cycles in the Local Simulator.\n\
        D8007: number of RETAIN saves.";

    let resp = egui::Frame::new()
        .fill(palette.accent_ok.gamma_multiply(0.08))
        .stroke(Stroke::new(1.0, palette.accent_ok.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("RETAIN: M64..M95 / D96..D127")
                        .monospace()
                        .size(10.5)
                        .strong()
                        .color(palette.accent_ok),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let txt = match retain_save_count(app) {
                        Some(v) => format!("D8007 = {}", v),
                        None => "D8007 = —".to_string(),
                    };
                    ui.label(
                        RichText::new(txt)
                            .monospace()
                            .size(10.5)
                            .strong()
                            .color(palette.accent_heading),
                    );
                });
            });
        });
    resp.response.on_hover_text(hover_info);
}

fn render_special_registers(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    sim_active: bool,
) {
    let selected_meta = app.doc.selected_element_id.and_then(|id| {
        app.doc.element_by_id(id).map(|el| (id, el.element_type, el.name.clone()))
    });
    let mut assign_address: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("special_registers_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());

                // Header
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Special Register References")
                            .color(palette.accent_heading)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if sim_active {
                            ui.label(
                                RichText::new("● LIVE")
                                    .color(palette.accent_ok)
                                    .size(10.0)
                                    .strong(),
                            );
                        } else {
                            ui.label(
                                RichText::new("○ IDLE")
                                    .color(palette.rung_text_dim)
                                    .size(10.0),
                            );
                        }
                    });
                });

                ui.label(
                    RichText::new(format!("{} Special Relays (M8000+) & Special Registers (D8000+)", app.plc_target().mcu_name()))
                        .small()
                        .color(palette.rung_text_dim),
                );

                ui.separator();

                // Selected Element Target Banner
                if let Some((sel_id, sel_type, sel_name)) = &selected_meta {
                    let banner_frame = egui::Frame::new()
                        .fill(palette.accent_heading.gamma_multiply(0.12))
                        .stroke(Stroke::new(1.0, palette.accent_heading.gamma_multiply(0.5)))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(6, 4));

                    banner_frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Target: #{} [{}]", sel_id, sel_type.display_name()))
                                    .color(palette.accent_heading)
                                    .small()
                                    .strong(),
                            );
                            let cur_str = if sel_name.is_empty() { "-" } else { sel_name.as_str() };
                            ui.label(
                                RichText::new(format!("(\"{}\")", cur_str))
                                    .color(palette.text_primary)
                                    .small()
                                    .monospace(),
                            );
                        });
                        ui.label(
                            RichText::new("Click \"Use\" on any register below to assign directly.")
                                .small()
                                .color(palette.rung_text_dim),
                        );
                    });
                    ui.add_space(2.0);
                }

                // Category Filter Bar
                ui.horizontal_wrapped(|ui| {
                    for (cat_id, lbl) in [
                        (0u8, "All"),
                        (1u8, "Flags"),
                        (2u8, "Clocks"),
                        (3u8, "Diag"),
                        (4u8, "System"),
                        (5u8, "Latch"),
                        (6u8, "RTC"),
                        (7u8, "Serial"),
                        (8u8, "Motion"),
                    ] {
                        if ui
                            .selectable_label(app.special_reg_filter_cat == cat_id, RichText::new(lbl).small())
                            .clicked()
                        {
                            app.special_reg_filter_cat = cat_id;
                        }
                    }
                });

                // Search Bar
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.special_reg_filter_text)
                            .hint_text("Filter M8000, RTC_SEC, D8120, Scan...")
                            .desired_width(ui.available_width() - 28.0),
                    );
                    if !app.special_reg_filter_text.is_empty() {
                        if ui.small_button("×").on_hover_text("Clear filter").clicked() {
                            app.special_reg_filter_text.clear();
                        }
                    }
                });
            });

            ui.add_space(4.0);

            // RETAIN (Flash-retained memory) explanation + live SD7 save counter
            render_retain_info(ui, app, palette);

            ui.add_space(4.0);

            // Filter items
            let query = app.special_reg_filter_text.trim().to_uppercase();
            let cat_filter = app.special_reg_filter_cat;

            let filtered_items: Vec<SpecialRegisterCardItem> = fxladder_core::FX_SPECIAL_REGISTERS
                .iter()
                .map(|sr| SpecialRegisterCardItem {
                    addr: sr.address,
                    tag: sr.tag,
                    name: sr.name,
                    category_id: sr.category.filter_id(),
                    desc: sr.description,
                    is_bit: sr.is_bit,
                    default_hint: sr.default_hint,
                })
                .chain(RETAIN_RANGE_CARDS.iter().copied())
                .filter(|item| {
                    if cat_filter != 0 && item.category_id != cat_filter {
                        return false;
                    }
                    if !query.is_empty() {
                        let match_addr = item.addr.to_uppercase().contains(&query);
                        let match_tag = item.tag.to_uppercase().contains(&query);
                        let match_name = item.name.to_uppercase().contains(&query);
                        let match_desc = item.desc.to_uppercase().contains(&query);
                        if !match_addr && !match_tag && !match_name && !match_desc {
                            return false;
                        }
                    }
                    true
                })
                .collect();

            if filtered_items.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(16.0);
                    ui.label(RichText::new("No special registers match filter").color(palette.rung_text_dim));
                    ui.add_space(16.0);
                });
            } else {
                for item in filtered_items {
                    let primary_fx = if item.addr.contains("..") {
                        item.addr.split("..").next().unwrap_or(item.addr)
                    } else {
                        item.addr
                    };
                    egui::Frame::new()
                        .fill(if palette.is_light() {
                            Color32::from_rgb(245, 247, 250)
                        } else {
                            palette.card_bg
                        })
                        .stroke(Stroke::new(1.0, palette.card_border.gamma_multiply(0.7)))
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            // Compact Row 1: Address + Tag + Actions & Live Value
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let badge_color = if item.is_bit {
                                    palette.accent_ok
                                } else {
                                    palette.accent_heading
                                };
                                egui::Frame::new()
                                    .fill(badge_color.gamma_multiply(0.15))
                                    .stroke(Stroke::new(1.0, badge_color.gamma_multiply(0.6)))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(egui::Margin::symmetric(4, 1))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(item.addr).monospace().small().strong().color(badge_color));
                                    });

                                ui.label(
                                    RichText::new(item.tag)
                                        .monospace()
                                        .size(10.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if ui
                                        .small_button("📋")
                                        .on_hover_text(format!("Copy '{}' to clipboard", primary_fx))
                                        .clicked()
                                    {
                                        ui.ctx().copy_text(primary_fx.to_string());
                                    }
                                    if selected_meta.is_some() {
                                        if ui
                                            .small_button(RichText::new("Use").color(palette.accent_heading))
                                            .on_hover_text(format!("Assign '{}' to selected element", primary_fx))
                                            .clicked()
                                        {
                                            assign_address = Some(primary_fx.to_string());
                                        }
                                    }

                                    // Live Value or default hint
                                    if sim_active {
                                        if item.is_bit && !item.addr.contains("..") {
                                            let is_on = app.doc.simulator.get_var_value(item.addr);
                                            let (badge_txt, badge_col) = if is_on {
                                                ("● ON", palette.accent_ok)
                                            } else {
                                                ("○ OFF", palette.rung_text_dim)
                                            };
                                            ui.label(RichText::new(badge_txt).small().strong().color(badge_col));
                                        } else if !item.is_bit && !item.addr.contains("..") {
                                            let reg_val = app.doc.simulator.registers.get(item.addr).copied();
                                            if let Some(v) = reg_val {
                                                let formatted = match item.addr {
                                                    "D8000" => format!("{} ms", v),
                                                    "D8010" | "D8011" | "D8012" => format!("{} µs", v),
                                                    "D8004" | "D8005" => format!("{}", v),
                                                    "D8006" => format!("{:.1} °C", (v as f32) / 10.0),
                                                    "D8007" => format!("{} saves", v),
                                                    _ => format!("{}", v),
                                                };
                                                ui.label(RichText::new(formatted).monospace().small().strong().color(palette.accent_heading));
                                            } else {
                                                ui.label(RichText::new(item.default_hint).small().color(palette.rung_text_dim));
                                            }
                                        } else {
                                            ui.label(RichText::new(item.default_hint).small().color(palette.rung_text_dim));
                                        }
                                    } else {
                                        ui.label(RichText::new(item.default_hint).small().color(palette.rung_text_dim));
                                    }
                                });
                            });

                            // Compact Row 2: Name — Description (truncated with full hover tooltip)
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{} — {}", item.name, item.desc))
                                        .size(9.5)
                                        .color(palette.rung_text_dim),
                                )
                                .truncate(),
                            )
                            .on_hover_text(format!("{} [{}]\n{}", item.addr, item.name, item.desc));
                        });

                    ui.add_space(2.0);
                }
            }

            ui.add_space(4.0);

            // Memory Architecture Legend (Folded by default)
            let target = app.plc_target();
            let s = target.to_series();
            egui::CollapsingHeader::new(
                RichText::new(format!("{} Device Map Reference", target.mcu_name()))
                    .small()
                    .strong()
                    .color(palette.rung_text_dim),
            )
            .id_salt("sys_mem_arch_legend")
            .default_open(false)
            .show(ui, |ui| {
                rp_card(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("{} Device Ranges:", target.mcu_name()))
                            .small()
                            .strong()
                            .color(palette.text_primary),
                    );
                    egui::Grid::new("mem_legend_grid")
                        .num_columns(2)
                        .spacing([6.0, 3.0])
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("X0..X{:o}:", s.max_x_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Digital Inputs ({} Octal)",
                                    s.max_x_index() + 1
                                ))
                                .small()
                                .color(palette.text_primary),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(format!("Y0..Y{:o}:", s.max_y_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Digital Outputs ({} Octal)",
                                    s.max_y_index() + 1
                                ))
                                .small()
                                .color(palette.text_primary),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(format!("M0..M{}:", s.max_m_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Internal Relays (M64..M95 Sim RETAIN)")
                                    .small()
                                    .color(palette.text_primary),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new("M8000..M8255:")
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Special Relays (M8000 RUN, M8013 1s)")
                                    .small()
                                    .color(palette.accent_heading),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(format!("S0..S{}:", s.max_s_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("State Relays (STL Step Ladder)")
                                    .small()
                                    .color(palette.text_primary),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(format!("T0..T{}:", s.max_t_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Timers (K1..K32767)")
                                    .small()
                                    .color(palette.text_primary),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(format!("C0..C{}:", s.max_c_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Counters (C0..C199 16-bit, C200..C255 32-bit)")
                                    .small()
                                    .color(palette.text_primary),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(format!("D0..D{}:", s.max_d_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Data Registers + D8000..D8255 (Special)")
                                    .small()
                                    .color(palette.text_primary),
                            );
                            ui.end_row();

                            ui.label(
                                RichText::new(format!("P0..P{}:", s.max_p_index()))
                                    .small()
                                    .monospace()
                                    .color(palette.rung_text_dim),
                            );
                            ui.label(
                                RichText::new("Pointers (CJ / CALL Labels)")
                                    .small()
                                    .color(palette.text_primary),
                            );
                            ui.end_row();
                        });
                });
            });
        });

    // Apply any pending address assignment to selected element
    if let Some(addr) = assign_address {
        app.doc.push_undo_snapshot();
        let auto_tag = app.doc.resolve_symbol_for_address(&addr);
        let sr_info = fxladder_core::lookup_special_register(&addr);
        if let Some(elem) = app.doc.selected_element_mut() {
            if elem.element_type == TypeTag::FxFunc {
                if let Some(ref mut fx) = elem.fx_func {
                    let arity = fx.op.arity();
                    let primary_idx = fx.op.primary_dest_arg_index();
                    let target_slot = if arity == 1 {
                        0
                    } else if arity >= 2
                        && sr_info.is_some_and(|s| s.is_writable_config)
                        && !matches!(
                            fx.op,
                            FxFuncOp::Cmp
                                | FxFuncOp::Dcmp
                                | FxFuncOp::Zcp
                                | FxFuncOp::CmpEq
                                | FxFuncOp::CmpGt
                                | FxFuncOp::CmpLt
                                | FxFuncOp::CmpNe
                                | FxFuncOp::CmpLe
                                | FxFuncOp::CmpGe
                        )
                    {
                        primary_idx
                    } else {
                        0
                    };
                    if target_slot < fx.args.len() {
                        fx.args[target_slot] = addr.clone();
                    }
                    if target_slot == primary_idx {
                        elem.name = addr.clone();
                        elem.target_reg = addr;
                    }
                }
            } else {
                elem.name = addr;
                if let Some(tag) = auto_tag {
                    elem.symbol = tag;
                }
            }
            app.doc.is_dirty = true;
        }
    }
}

// =============================================================================
// TAB 4: REAL-TIME DATA WATCH TABLE & REGISTER MONITOR
// =============================================================================
fn render_watch_table(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    sim_active: bool,
) {
    let live_hw_write = app.work_mode == WorkMode::OnlineDebug && app.plc_conn.is_connected();
    let mut remove_idx: Option<usize> = None;
    let mut write_action: Option<(usize, String)> = None;
    let mut hw_force_action: Option<(String, bool)> = None;
    let mut hw_word_action: Option<(String, String)> = None;
    let mut plot_addr_action: Option<String> = None;
    let mut add_preset_kind: Option<u8> = None;
    let mut import_used_devices = false;
    let mut clear_all_watch = false;

    egui::ScrollArea::vertical()
        .id_salt("watch_table_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Compact 1-row Toolbar: Find + Clear + Presets
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if live_hw_write {
                    ui.horizontal(|ui| {
                        let amber = Color32::from_rgb(245, 158, 11);
                        egui::Frame::NONE
                            .fill(amber.gamma_multiply(0.18))
                            .stroke(Stroke::new(1.0, amber.gamma_multiply(0.65)))
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("LIVE HW WRITE")
                                        .monospace()
                                        .strong()
                                        .size(9.5)
                                        .color(amber),
                                );
                            });
                        ui.label(
                            RichText::new("M/Y Force ON/OFF & D-register writes target hardware PLC")
                                .size(10.0)
                                .color(palette.rung_text_dim),
                        );
                    });
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let has_filter = !app.watch_filter_text.is_empty();
                    let right_controls_w = if has_filter { 134.0 } else { 114.0 };
                    let find_w = (ui.available_width() - right_controls_w).max(56.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut app.watch_filter_text)
                            .hint_text("Filter...")
                            .desired_width(find_w),
                    );
                    if has_filter && ui.small_button("×").on_hover_text("Clear filter").clicked() {
                        app.watch_filter_text.clear();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(RichText::new("Clear").color(palette.accent_danger))
                            .on_hover_text("Clear all watched rows")
                            .clicked()
                        {
                            clear_all_watch = true;
                        }

                        ui.menu_button("+ Add", |ui| {
                            if ui.button("+ Import Used Program Devices").clicked() {
                                import_used_devices = true;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("+ Digital Inputs (X0–X7)").clicked() {
                                add_preset_kind = Some(1);
                                ui.close();
                            }
                            if ui.button("+ Digital Outputs (Y0–Y7)").clicked() {
                                add_preset_kind = Some(2);
                                ui.close();
                            }
                            if ui.button("+ Retained Variables (M64..M71, D96..D103)").clicked() {
                                add_preset_kind = Some(4);
                                ui.close();
                            }
                            if ui.button("+ Special Registers (D8000, D8010..D8012)").clicked() {
                                add_preset_kind = Some(5);
                                ui.close();
                            }
                        });
                    });
                });
            });

            ui.add_space(4.0);

            // Responsive Table of watched rows (fits default 330px width without mandatory horizontal scroll)
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let avail_w = ui.available_width();
                let filter_lc = app.watch_filter_text.trim().to_lowercase();
                let sym_w = (avail_w - 234.0).clamp(48.0, 125.0);
                let write_w = if avail_w >= 330.0 { 42.0 } else { 34.0 };

                egui::Grid::new("watch_table_grid")
                    .striped(true)
                    .num_columns(6)
                    .spacing([3.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("ADDR").strong().size(9.5).color(palette.rung_text_dim));
                        ui.label(RichText::new("SYM").strong().size(9.5).color(palette.rung_text_dim));
                        ui.label(RichText::new("FMT").strong().size(9.5).color(palette.rung_text_dim));
                        ui.label(RichText::new("VALUE").strong().size(9.5).color(palette.rung_text_dim));
                        ui.label(RichText::new("WRITE").strong().size(9.5).color(palette.rung_text_dim));
                        ui.label(RichText::new("").size(9.5));
                        ui.end_row();

                        for idx in 0..app.watch_rows.len() {
                            let (matches_filter, addr, symbol, format, edit_buf) = {
                                let row = &app.watch_rows[idx];
                                let matches = filter_lc.is_empty()
                                    || row.address.to_lowercase().contains(&filter_lc)
                                    || row.symbol.to_lowercase().contains(&filter_lc);
                                (matches, row.address.clone(), row.symbol.clone(), row.format, row.edit_buffer.clone())
                            };

                            if !matches_filter {
                                continue;
                            }

                            // Col 1: Address
                            ui.label(
                                RichText::new(&addr)
                                    .monospace()
                                    .strong()
                                    .size(10.5)
                                    .color(palette.accent_heading),
                            );

                            // Col 2: Symbol (adaptive width with full tooltip)
                            let mut sym_edit = symbol.clone();
                            let sym_res = ui.add_sized(
                                egui::vec2(sym_w, 18.0),
                                egui::TextEdit::singleline(&mut sym_edit).desired_width(sym_w),
                            );
                            if sym_res.changed() {
                                app.watch_rows[idx].symbol = sym_edit.clone();
                                app.save_settings();
                            }
                            if !symbol.is_empty() {
                                sym_res.on_hover_text(&symbol);
                            }

                            // Col 3: Compact Format selector
                            let fmt_text = match format {
                                WatchDisplayFormat::Auto => "A",
                                WatchDisplayFormat::Dec => "D",
                                WatchDisplayFormat::Hex => "H",
                                WatchDisplayFormat::Bin => "B",
                                WatchDisplayFormat::Bool => "0/1",
                            };
                            ui.menu_button(RichText::new(fmt_text).monospace().size(9.5), |ui| {
                                for &(f, label) in &[
                                    (WatchDisplayFormat::Auto, "Auto"),
                                    (WatchDisplayFormat::Dec, "Dec"),
                                    (WatchDisplayFormat::Hex, "Hex (0x)"),
                                    (WatchDisplayFormat::Bin, "Bin (0b)"),
                                    (WatchDisplayFormat::Bool, "Bool (ON/OFF)"),
                                ] {
                                    if ui.selectable_label(format == f, label).clicked() {
                                        app.watch_rows[idx].format = f;
                                        app.save_settings();
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Display format (Auto / Dec / Hex / Bin / Bool)");

                            // Col 4: Live Value
                            let (val_txt, is_bit, val_col) = app.evaluate_watch_value(&addr, format);
                            if is_bit && sim_active {
                                let short_val = if val_txt.contains("ON") {
                                    "● ON"
                                } else if val_txt.contains("OFF") {
                                    "○ OFF"
                                } else {
                                    val_txt.as_str()
                                };
                                if ui
                                    .small_button(RichText::new(short_val).strong().size(10.0).color(val_col))
                                    .on_hover_text(format!("{} — Click to toggle in simulation", val_txt))
                                    .clicked()
                                {
                                    app.doc.toggle_input(&addr);
                                }
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&val_txt)
                                            .monospace()
                                            .strong()
                                            .size(10.0)
                                            .color(val_col),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&val_txt);
                            }

                            // Col 5: Write / Modify field & button
                            let upper_addr = addr.trim().to_ascii_uppercase();
                            let is_hw_forceable_bit = live_hw_write
                                && (upper_addr.starts_with('M')
                                    || upper_addr.starts_with('Y'))
                                && fxladder_core::fx_force_bit_address(&upper_addr)
                                    .is_some();
                            let is_hw_writable_d = live_hw_write
                                && upper_addr.strip_prefix('D').is_some_and(|s| {
                                    !s.is_empty()
                                        && s.chars().all(|c| c.is_ascii_digit())
                                        && s.parse::<u16>().is_ok_and(|n| n <= 7999)
                                });

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if is_hw_forceable_bit {
                                    if ui
                                        .small_button(
                                            RichText::new("1")
                                                .strong()
                                                .size(10.0)
                                                .color(palette.accent_ok),
                                        )
                                        .on_hover_text(format!(
                                            "Force {} ON on connected PLC",
                                            upper_addr
                                        ))
                                        .clicked()
                                    {
                                        hw_force_action = Some((upper_addr.clone(), true));
                                    }
                                    if ui
                                        .small_button(
                                            RichText::new("0")
                                                .strong()
                                                .size(10.0)
                                                .color(palette.accent_danger),
                                        )
                                        .on_hover_text(format!(
                                            "Force {} OFF on connected PLC",
                                            upper_addr
                                        ))
                                        .clicked()
                                    {
                                        hw_force_action = Some((upper_addr.clone(), false));
                                    }
                                } else {
                                    let mut buf = edit_buf;
                                    let edit_res = ui.add_sized(
                                        egui::vec2(write_w, 18.0),
                                        egui::TextEdit::singleline(&mut buf)
                                            .desired_width(write_w),
                                    );
                                    if edit_res.changed() {
                                        app.watch_rows[idx].edit_buffer = buf.clone();
                                    }
                                    let enter_pressed = edit_res.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    let btn_color = if is_hw_writable_d {
                                        Color32::from_rgb(245, 158, 11)
                                    } else {
                                        palette.accent_ok
                                    };
                                    if ui
                                        .small_button(RichText::new("↵").strong().color(btn_color))
                                        .on_hover_text("Write value (Enter)")
                                        .clicked()
                                        || enter_pressed
                                    {
                                        if is_hw_writable_d {
                                            hw_word_action = Some((upper_addr, buf));
                                        } else {
                                            write_action = Some((idx, buf));
                                        }
                                    }
                                }
                            });

                            // Col 6: Plot in Timing Chart + Delete
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if ui
                                    .small_button(RichText::new("~").strong().color(palette.accent_heading))
                                    .on_hover_text(format!("Plot {} in Timing Chart", addr))
                                    .clicked()
                                {
                                    plot_addr_action = Some(addr.clone());
                                }
                                if ui
                                    .small_button(RichText::new("×").color(palette.rung_text_dim))
                                    .on_hover_text("Remove row")
                                    .clicked()
                                {
                                    remove_idx = Some(idx);
                                }
                            });

                            ui.end_row();
                        }
                    });
            });

            ui.add_space(4.0);

            // Add new variable footer card
            rp_card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Add Variable").strong().small().color(palette.accent_heading));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(RichText::new("+ Import Used").color(palette.accent_heading))
                            .on_hover_text("Import all devices used in the active Ladder program")
                            .clicked()
                        {
                            import_used_devices = true;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let addr_resp = ui.add_sized(
                        egui::vec2(76.0, 20.0),
                        egui::TextEdit::singleline(&mut app.watch_new_addr)
                            .hint_text("X0, D0...")
                            .desired_width(76.0),
                    );
                    let sym_w_add = (ui.available_width() - 56.0).max(60.0);
                    let sym_resp = ui.add_sized(
                        egui::vec2(sym_w_add, 20.0),
                        egui::TextEdit::singleline(&mut app.watch_new_symbol)
                            .hint_text("Symbol (opt.)")
                            .desired_width(sym_w_add),
                    );
                    let enter_add = (addr_resp.lost_focus() || sym_resp.lost_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(RichText::new("+ Add").strong().color(palette.accent_ok)).clicked()
                        || enter_add
                    {
                        let a = app.watch_new_addr.trim().to_string();
                        let s = app.watch_new_symbol.trim().to_string();
                        if !a.is_empty() {
                            let resolved_sym = if s.is_empty() {
                                app.doc
                                    .resolve_symbol_for_address(&a)
                                    .unwrap_or_default()
                            } else {
                                s
                            };
                            app.add_watch_row(&a, &resolved_sym, WatchDisplayFormat::Auto);
                            app.watch_new_addr.clear();
                            app.watch_new_symbol.clear();
                        }
                    }
                });

                // Quick add chips
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Quick Add:").small().color(palette.rung_text_dim));
                    for &chip in &["X0", "Y0", "M0", "M8013", "T0", "C0", "D0", "D1", "D8010", "D8006"] {
                        if ui.small_button(RichText::new(chip).monospace().size(10.0)).clicked() {
                            app.add_watch_row(chip, "", WatchDisplayFormat::Auto);
                        }
                    }
                });
            });
        });

    if let Some(idx) = remove_idx {
        if idx < app.watch_rows.len() {
            app.watch_rows.remove(idx);
            app.save_settings();
        }
    }
    if let Some((idx, val_str)) = write_action {
        match app.write_watch_row(idx, &val_str) {
            Ok(()) => {
                if let Some(row) = app.watch_rows.get_mut(idx) {
                    row.edit_buffer.clear();
                }
            }
            Err(err) => {
                app.canvas.show_toast(
                    ToastKind::Warning,
                    format!("Watch write error: {}", err),
                    ui.input(|i| i.time),
                );
            }
        }
    }
    if let Some((addr, state)) = hw_force_action {
        app.online_force_bit(&addr, state);
    }
    if let Some((addr, val_str)) = hw_word_action {
        let trimmed = val_str.trim();
        let parsed = if let Some(hex) = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
        {
            i32::from_str_radix(hex, 16).ok()
        } else if let Some(bin) = trimmed
            .strip_prefix("0b")
            .or_else(|| trimmed.strip_prefix("0B"))
        {
            i32::from_str_radix(bin, 2).ok()
        } else {
            trimmed.parse::<i32>().ok()
        };
        if let Some(n) = parsed {
            let clamped = n.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            app.online_write_word(&addr, clamped);
        } else if !trimmed.is_empty() {
            app.canvas.show_toast(
                ToastKind::Warning,
                format!("Invalid value '{}' for {}", trimmed, addr),
                ui.input(|i| i.time),
            );
        }
    }
    if let Some(p_addr) = plot_addr_action {
        app.timing_chart.add_channel(&p_addr);
        app.timing_chart.open = true;
    }
    if import_used_devices {
        let xref = fxladder_core::build_cross_reference(&app.doc.program);
        let before = app.watch_rows.len();
        for entry in &xref.entries {
            app.add_watch_row(&entry.address, &entry.symbol, WatchDisplayFormat::Auto);
        }
        let added = app.watch_rows.len().saturating_sub(before);
        app.canvas.show_toast(
            ToastKind::Info,
            if added > 0 {
                format!("Imported {} device(s) into Watch Table", added)
            } else {
                "All program devices are already in Watch Table".to_string()
            },
            ui.input(|i| i.time),
        );
    }
    if clear_all_watch {
        app.watch_rows.clear();
        app.save_settings();
    }
    if let Some(kind) = add_preset_kind {
        match kind {
            1 => {
                for i in 0..8 {
                    app.add_watch_row(&format!("X{:o}", i), &format!("INPUT_X{:o}", i), WatchDisplayFormat::Bool);
                }
            }
            2 => {
                for i in 0..8 {
                    app.add_watch_row(&format!("Y{:o}", i), &format!("OUTPUT_Y{:o}", i), WatchDisplayFormat::Bool);
                }
            }
            4 => {
                for i in 64..72 {
                    app.add_watch_row(&format!("M{}", i), &format!("LATCH_M{}", i), WatchDisplayFormat::Bool);
                }
                for i in 96..104 {
                    app.add_watch_row(&format!("D{}", i), &format!("LATCH_D{}", i), WatchDisplayFormat::Dec);
                }
            }
            5 => {
                app.add_watch_row("D8000", "WATCHDOG_MS", WatchDisplayFormat::Dec);
                app.add_watch_row("D8001", "PLC_TYPE_VER", WatchDisplayFormat::Dec);
                app.add_watch_row("D8010", "SCAN_TIME_CUR", WatchDisplayFormat::Dec);
                app.add_watch_row("D8011", "SCAN_TIME_MIN", WatchDisplayFormat::Dec);
                app.add_watch_row("D8012", "SCAN_TIME_MAX", WatchDisplayFormat::Dec);
                app.add_watch_row("D8004", "ERR_REG_CODE", WatchDisplayFormat::Dec);
                app.add_watch_row("D8006", "CPU_TEMP_C01", WatchDisplayFormat::Auto);
                app.add_watch_row("D8007", "RETAIN_SAVE_COUNT", WatchDisplayFormat::Dec);
            }
            _ => {}
        }
    }
}

// =============================================================================
// TAB 5: CROSS-REFERENCE & USED DEVICES
// =============================================================================
fn render_cross_reference(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    sim_active: bool,
) {
    let report = fxladder_core::build_cross_reference(&app.doc.program);
    let total_devices = report.entries.len();

    // Header summary
    rp_card(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Cross-Reference")
                    .strong()
                    .size(12.0)
                    .color(palette.accent_heading),
            );
            ui.label(
                RichText::new(format!("{} devices", total_devices))
                    .monospace()
                    .size(10.5)
                    .color(palette.rung_text_dim),
            );
            if report.double_coil_count > 0 {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(220, 38, 38, 36))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(220, 38, 38)))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("⚠ {} Double Coil", report.double_coil_count))
                                .strong()
                                .size(10.0)
                                .color(Color32::from_rgb(239, 68, 68)),
                        );
                    });
            }
        });
    });

    ui.add_space(4.0);

    // Search box
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.xref_filter)
                .desired_width(ui.available_width() - 28.0)
                .hint_text("Filter address or symbol…"),
        );
        if !app.xref_filter.is_empty() && ui.small_button("✕").on_hover_text("Clear filter").clicked()
        {
            app.xref_filter.clear();
        }
    });

    ui.add_space(4.0);

    // Category filter chips (including S State Relays & P Pointers)
    let categories: [(&str, u8); 10] = [
        ("All", 0),
        ("X", 1),
        ("Y", 2),
        ("M", 3),
        ("S", 8),
        ("T", 4),
        ("C", 5),
        ("D", 6),
        ("P", 9),
        ("⚠ Double", 7),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
        for (label, cat_id) in categories {
            let active = app.xref_category == cat_id;
            let is_double_chip = cat_id == 7;
            let accent = if is_double_chip && report.double_coil_count > 0 {
                Color32::from_rgb(239, 68, 68)
            } else {
                palette.accent_heading
            };
            let fill = if active {
                palette.tab_selected_bg
            } else {
                palette.pill_bg
            };
            let stroke = if active {
                Stroke::new(1.0, accent)
            } else {
                Stroke::new(1.0, palette.card_border)
            };
            let text_col = if active {
                palette.text_primary
            } else if is_double_chip && report.double_coil_count > 0 {
                Color32::from_rgb(239, 68, 68)
            } else {
                palette.rung_text_dim
            };
            let btn = egui::Button::new(RichText::new(label).size(10.0).strong().color(text_col))
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(4));
            if ui.add(btn).clicked() {
                app.xref_category = cat_id;
            }
        }
    });

    ui.add_space(4.0);

    let filter_q = app.xref_filter.trim().to_ascii_lowercase();
    let mut jump_target: Option<(usize, u64)> = None;
    let mut xref_watch: Option<(String, String)> = None;
    let mut xref_plot: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("cross_ref_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut shown = 0usize;
            for entry in &report.entries {
                // Category filter
                let cat_match = match app.xref_category {
                    1 => entry.device_class == "X",
                    2 => entry.device_class == "Y",
                    3 => entry.device_class == "M",
                    4 => entry.device_class == "T",
                    5 => entry.device_class == "C",
                    6 => entry.device_class == "D",
                    7 => entry.has_double_coil,
                    8 => entry.device_class == "S",
                    9 => entry.device_class == "P",
                    _ => true,
                };
                if !cat_match {
                    continue;
                }

                // Text filter
                if !filter_q.is_empty() {
                    let addr_hit = entry.address.to_ascii_lowercase().contains(&filter_q);
                    let sym_hit = entry.symbol.to_ascii_lowercase().contains(&filter_q);
                    if !addr_hit && !sym_hit {
                        continue;
                    }
                }

                shown += 1;
                let mut card = rp_card(palette);
                if entry.has_double_coil {
                    card = card.stroke(Stroke::new(1.2, Color32::from_rgb(220, 38, 38)));
                }

                card.show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    // Top row: Address, Symbol, Live Value (in Sim/Online), R/W counts, Quick Watch/Plot
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&entry.address)
                                .monospace()
                                .strong()
                                .size(12.0)
                                .color(palette.text_primary),
                        );

                        if !entry.symbol.is_empty() {
                            ui.label(
                                RichText::new(&entry.symbol)
                                    .size(10.5)
                                    .color(palette.accent_heading),
                            );
                        }

                        if sim_active && entry.device_class != "P" {
                            let (live_txt, _, live_col) =
                                app.evaluate_watch_value(&entry.address, WatchDisplayFormat::Auto);
                            let compact_live = if live_txt.contains("ON") {
                                "● ON"
                            } else if live_txt.contains("OFF") {
                                "○ OFF"
                            } else {
                                live_txt.as_str()
                            };
                            ui.label(
                                RichText::new(compact_live)
                                    .monospace()
                                    .strong()
                                    .size(9.5)
                                    .color(live_col),
                            );
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            if entry.device_class != "P" {
                                if ui
                                    .small_button(RichText::new("~").strong().color(palette.accent_heading))
                                    .on_hover_text(format!("Plot {} in Timing Chart", entry.address))
                                    .clicked()
                                {
                                    xref_plot = Some(entry.address.clone());
                                }
                                if ui
                                    .small_button(RichText::new("+W").size(9.5).color(palette.accent_ok))
                                    .on_hover_text(format!("Add {} to Watch Table", entry.address))
                                    .clicked()
                                {
                                    xref_watch = Some((entry.address.clone(), entry.symbol.clone()));
                                }
                            }

                            if entry.has_double_coil {
                                egui::Frame::new()
                                    .fill(Color32::from_rgb(185, 28, 28))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(egui::Margin::symmetric(4, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("DOUBLE COIL")
                                                .strong()
                                                .size(9.0)
                                                .color(Color32::WHITE),
                                        );
                                    });
                            }

                            egui::Frame::new()
                                .fill(palette.pill_bg)
                                .stroke(Stroke::new(1.0, palette.card_border))
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(egui::Margin::symmetric(4, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "R:{} W:{}",
                                            entry.read_count, entry.write_count
                                        ))
                                        .monospace()
                                        .size(9.5)
                                        .color(palette.rung_text_dim),
                                    );
                                });
                        });
                    });

                    ui.add_space(3.0);

                    // Bottom row: clickable usage badges
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                        for usage in &entry.usages {
                            let (bg, border, fg) = match usage.access {
                                fxladder_core::AccessKind::Read => {
                                    if palette.is_light() {
                                        (
                                            Color32::from_rgb(219, 234, 254),
                                            Color32::from_rgb(59, 130, 246),
                                            Color32::from_rgb(30, 64, 175),
                                        )
                                    } else {
                                        (
                                            Color32::from_rgba_unmultiplied(59, 130, 246, 35),
                                            Color32::from_rgb(96, 165, 250),
                                            Color32::from_rgb(147, 197, 253),
                                        )
                                    }
                                }
                                fxladder_core::AccessKind::Write => {
                                    if palette.is_light() {
                                        (
                                            Color32::from_rgb(254, 226, 226),
                                            Color32::from_rgb(220, 38, 38),
                                            Color32::from_rgb(153, 27, 27),
                                        )
                                    } else {
                                        (
                                            Color32::from_rgba_unmultiplied(239, 68, 68, 35),
                                            Color32::from_rgb(248, 113, 113),
                                            Color32::from_rgb(252, 165, 165),
                                        )
                                    }
                                }
                                fxladder_core::AccessKind::ReadWrite => {
                                    if palette.is_light() {
                                        (
                                            Color32::from_rgb(254, 243, 199),
                                            Color32::from_rgb(217, 119, 6),
                                            Color32::from_rgb(146, 64, 14),
                                        )
                                    } else {
                                        (
                                            Color32::from_rgba_unmultiplied(245, 158, 11, 35),
                                            Color32::from_rgb(251, 191, 36),
                                            Color32::from_rgb(253, 230, 138),
                                        )
                                    }
                                }
                            };

                            let badge_text =
                                format!("R{} · {}", usage.rung_index + 1, usage.kind_label);
                            let btn = egui::Button::new(
                                RichText::new(badge_text)
                                    .monospace()
                                    .size(9.5)
                                    .strong()
                                    .color(fg),
                            )
                            .fill(bg)
                            .stroke(Stroke::new(1.0, border))
                            .corner_radius(CornerRadius::same(4));

                            if ui
                                .add(btn)
                                .on_hover_text(format!(
                                    "Jump to Network {} ({})",
                                    usage.rung_index + 1,
                                    usage.kind_label
                                ))
                                .clicked()
                            {
                                jump_target = Some((usage.rung_index, usage.element_id));
                            }
                        }
                    });
                });
                ui.add_space(4.0);
            }

            if shown == 0 {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(if total_devices == 0 {
                            "No devices used in program yet."
                        } else {
                            "No devices match the current filter."
                        })
                        .size(11.0)
                        .color(palette.rung_text_dim),
                    );
                });
            }
        });

    if let Some((rung_idx, elem_id)) = jump_target {
        app.jump_to_element(rung_idx, elem_id);
    }
    if let Some((w_addr, w_sym)) = xref_watch {
        app.add_watch_row(&w_addr, &w_sym, WatchDisplayFormat::Auto);
        app.canvas.show_toast(
            ToastKind::Success,
            format!("Added {} to Watch Table", w_addr),
            ui.input(|i| i.time),
        );
    }
    if let Some(p_addr) = xref_plot {
        app.timing_chart.add_channel(&p_addr);
        app.timing_chart.open = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fxladder_core::{GlobalSymbolTable, IOPortMapping};

    fn make_io(plc: &str, iec: &str, symbol: &str, is_input: bool) -> IOPortMapping {
        IOPortMapping {
            plc_address: plc.to_string(),
            iec_address: iec.to_string(),
            symbol: symbol.to_string(),
            hw_pin: "-".to_string(),
            description: String::new(),
            is_input,
        }
    }

    #[test]
    fn test_parse_fx_io_bit_index_valid_and_invalid() {
        assert_eq!(parse_fx_io_bit_index("X0", true), Some(0));
        assert_eq!(parse_fx_io_bit_index("x7", true), Some(7));
        assert_eq!(parse_fx_io_bit_index("X10", true), Some(8));
        assert_eq!(parse_fx_io_bit_index("X27", true), Some(23));
        assert_eq!(parse_fx_io_bit_index("X177", true), Some(127));
        assert_eq!(parse_fx_io_bit_index("X377", true), Some(255));

        assert_eq!(parse_fx_io_bit_index("Y0", false), Some(0));
        assert_eq!(parse_fx_io_bit_index("Y17", false), Some(15));
        assert_eq!(parse_fx_io_bit_index("Y177", false), Some(127));
        assert_eq!(parse_fx_io_bit_index("Y377", false), Some(255));

        // Invalid octal digits, IEC aliases, wrong prefix, or empty
        assert_eq!(parse_fx_io_bit_index("%IX1.3", true), None);
        assert_eq!(parse_fx_io_bit_index("%QX1.7", false), None);
        assert_eq!(parse_fx_io_bit_index("X8", true), None);
        assert_eq!(parse_fx_io_bit_index("X9", true), None);
        assert_eq!(parse_fx_io_bit_index("Y18", false), None);
        assert_eq!(parse_fx_io_bit_index("Y0", true), None);
        assert_eq!(parse_fx_io_bit_index("X0", false), None);
        assert_eq!(parse_fx_io_bit_index("", true), None);
    }

    #[test]
    fn test_next_available_io_index_full_fx3u_and_gap() {
        let mut mappings = Vec::new();
        for i in 0..24 {
            let addr = format!("X{:o}", i);
            mappings.push(make_io(&addr, &addr, &addr, true));
        }
        // 24 FX3U inputs (X0..X27) -> next available is 24 (octal X30)
        assert_eq!(next_available_io_index(&mappings, true), 24);
        assert_eq!(format!("X{:o}", next_available_io_index(&mappings, true)), "X30");

        // Remove X10 (bit index 8) -> gap should be filled first
        mappings.retain(|m| m.plc_address != "X10");
        assert_eq!(next_available_io_index(&mappings, true), 8);
    }

    #[test]
    fn test_is_io_symbol_duplicated() {
        let mappings = vec![
            make_io("X0", "X0", "START_PB", true),
            make_io("X1", "X1", "start_pb", true),
            make_io("Y0", "Y0", "MOTOR_RUN", false),
        ];
        let mut symbols = GlobalSymbolTable::default();
        symbols.set_symbol("X0", "START_PB", None);
        symbols.set_symbol("Y0", "MOTOR_RUN", None);
        symbols.set_symbol("M0", "AUX_FLAG", None);

        // Case-insensitive duplicate across IO ports
        assert!(is_io_symbol_duplicated(&mappings, &symbols, "START_PB", "X0", "X0", 0));
        assert!(is_io_symbol_duplicated(&mappings, &symbols, "start_pb", "X1", "X1", 1));

        // Own symbol on Y0 is NOT flagged as duplicate
        assert!(!is_io_symbol_duplicated(&mappings, &symbols, "MOTOR_RUN", "Y0", "Y0", 2));

        // Duplicate against GlobalSymbolTable (e.g. M0 = AUX_FLAG)
        assert!(is_io_symbol_duplicated(&mappings, &symbols, "aux_flag", "Y0", "Y0", 2));

        // Empty symbol is never flagged as duplicate
        assert!(!is_io_symbol_duplicated(&mappings, &symbols, "   ", "Y0", "Y0", 2));
    }
}
