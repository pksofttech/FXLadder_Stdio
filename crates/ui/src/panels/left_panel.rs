use crate::app::{CanvasApp, WorkMode};
use crate::canvas::ToastKind;
use crate::icons::{paint_icon, VectorIcon};
use crate::theme::ThemePalette;
use crate::tools::ActiveTool;
use fxladder_core::document::CircuitSnippet;
use fxladder_core::{validate_program, FxFuncOp, FxSeries, ValidationSeverity};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

fn lp_card(palette: ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.card_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
}

fn accent_color(accent_kind: u8, palette: ThemePalette) -> Color32 {
    match accent_kind {
        0 => palette.accent_ok,
        1 => palette.accent_warn,
        2 => palette.accent_heading,
        3 => palette.coil_idle,
        4 => palette.accent_danger,
        _ => palette.wire_idle,
    }
}

pub fn render_collapsed_rail(ui: &mut Ui, app: &mut CanvasApp) {
    let palette = app.theme.palette();
    ui.vertical_centered(|ui| {
        let expand_btn = egui::Button::new(
            RichText::new("»")
                .strong()
                .size(13.0)
                .color(palette.text_primary),
        )
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .min_size(Vec2::new(22.0, 24.0))
        .corner_radius(CornerRadius::same(4));

        if ui
            .add(expand_btn)
            .on_hover_text("Expand Left Panel (Ctrl+B)")
            .clicked()
        {
            app.toggle_left_panel();
        }

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(6.0);

        let strip_size = Vec2::new(22.0, 96.0);
        let (rect, resp) = ui.allocate_exact_size(strip_size, Sense::click());
        if ui.is_rect_visible(rect) {
            let hovered = resp.hovered();
            let bg = if hovered {
                palette.rung_badge_hov_bg
            } else {
                Color32::TRANSPARENT
            };
            let border = if hovered {
                Stroke::new(1.0, palette.accent_heading)
            } else {
                Stroke::NONE
            };
            let fg = if hovered {
                palette.accent_heading
            } else {
                palette.rung_text_dim
            };
            ui.painter()
                .rect(rect, CornerRadius::same(4), bg, border, StrokeKind::Inside);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "T\nO\nO\nL\nS",
                FontId::monospace(10.0),
                fg,
            );
        }
        if resp.on_hover_text("Expand Tools Panel (Ctrl+B)").clicked() {
            app.toggle_left_panel();
        }
    });
}

pub fn render(ui: &mut Ui, app: &mut CanvasApp) {
    let palette = app.theme.palette();
    let is_edit_mode = app.work_mode == WorkMode::Edit;

    // Persist Tools (0) vs Snippets (1) vs Outline (2) tab in egui memory; auto-switch to Outline in Sim/Online
    let tab_id = egui::Id::unique("left_panel_active_tab");
    let prev_edit_id = egui::Id::unique("left_panel_prev_edit_mode");
    let prev_edit = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(prev_edit_id))
        .unwrap_or(true);
    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<u8>(tab_id))
        .unwrap_or(0u8);
    if prev_edit != is_edit_mode {
        active_tab = if is_edit_mode { 0 } else { 2 };
        ui.ctx().data_mut(|d| {
            d.insert_temp(prev_edit_id, is_edit_mode);
            d.insert_temp(tab_id, active_tab);
        });
    }

    // --- Compact Industrial Panel Header Strip with Tools | Snippets | Outline Switcher ---
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding = Vec2::new(4.0, 2.0);
        let rung_count = app.doc.program.rungs.len();
        for (idx, lbl, tip) in [
            (0u8, "Tools", "Ladder instruction toolbox (Edit Mode)"),
            (1u8, "Snippets", "Reusable industrial circuit templates (Edit Mode)"),
            (2u8, "Outline", "Program network navigator (jump to any rung)"),
        ] {
            let selected = active_tab == idx;
            let text = if idx == 2 {
                format!("{}({})", lbl, rung_count)
            } else {
                lbl.to_string()
            };
            let btn = egui::Button::new(
                RichText::new(text)
                    .strong()
                    .size(10.0)
                    .color(if selected {
                        palette.text_primary
                    } else {
                        palette.rung_text_dim
                    }),
            )
            .fill(if selected {
                palette.tab_selected_bg
            } else {
                Color32::TRANSPARENT
            })
            .stroke(if selected {
                Stroke::new(1.0, palette.accent_heading)
            } else {
                Stroke::new(1.0, palette.card_border.gamma_multiply(0.5))
            })
            .corner_radius(CornerRadius::same(4));
            if ui.add(btn).on_hover_text(tip).clicked() {
                active_tab = idx;
                ui.ctx().data_mut(|d| d.insert_temp(tab_id, active_tab));
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let collapse_btn = egui::Button::new(
                RichText::new("«")
                    .strong()
                    .size(12.0)
                    .color(palette.text_primary),
            )
            .fill(palette.pill_bg)
            .stroke(Stroke::new(1.0, palette.card_border))
            .min_size(Vec2::new(22.0, 20.0))
            .corner_radius(CornerRadius::same(3));
            if ui
                .add(collapse_btn)
                .on_hover_text("Collapse Left Panel (Ctrl+B)")
                .clicked()
            {
                app.toggle_left_panel();
            }
        });
    });
    ui.add_space(4.0);

    // --- Mode Banner (Simulator / Online PLC Debug) ---
    if !is_edit_mode {
        let (mode_title, mode_col) = match app.work_mode {
            WorkMode::Simulator => ("Simulator Mode", palette.accent_ok),
            WorkMode::OnlineDebug => ("Online PLC Debug", palette.accent_warn),
            WorkMode::Edit => ("Edit Mode", palette.accent_heading),
        };
        egui::Frame::new()
            .fill(mode_col.gamma_multiply(0.14))
            .stroke(Stroke::new(1.0, mode_col))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(mode_title).color(mode_col).strong().size(11.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Edit")
                                        .strong()
                                        .size(10.5)
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent_heading)
                                .corner_radius(CornerRadius::same(4)),
                            )
                            .on_hover_text("Return to Edit Mode to modify ladder logic")
                            .clicked()
                        {
                            app.set_work_mode(WorkMode::Edit);
                        }
                    });
                });
            });
        ui.add_space(5.0);
    }

    if active_tab == 1 {
        render_circuit_snippets(ui, app, palette, is_edit_mode);
        return;
    }

    if active_tab == 2 {
        render_program_outline(ui, app, palette, is_edit_mode);
        return;
    }

    ui.add_enabled_ui(is_edit_mode, |ui| {
        // --- 1. Compact 1-Row Network Tools Card ---
        lp_card(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());

            let total_rungs = app.doc.program.rungs.len();
            let cur_idx = app.doc.selected_rung_idx;
            let can_move_up = cur_idx.map_or(false, |i| i > 0);
            let can_move_dn = cur_idx.map_or(false, |i| i + 1 < total_rungs);
            let has_rung = cur_idx.is_some();

            // Header row: Network + Rung badge
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Network")
                        .size(11.5)
                        .strong()
                        .color(palette.accent_heading),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(idx) = cur_idx {
                        let badge_text = format!("#{}/{}", idx + 1, total_rungs);
                        let pill_bg = if palette.is_light() {
                            Color32::from_rgb(220, 235, 252)
                        } else {
                            Color32::from_rgb(32, 50, 75)
                        };
                        let pill_border = if palette.is_light() {
                            Color32::from_rgb(70, 130, 220)
                        } else {
                            Color32::from_rgb(80, 140, 230)
                        };
                        egui::Frame::new()
                            .fill(pill_bg)
                            .stroke(Stroke::new(1.0, pill_border))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.label(RichText::new(badge_text).size(10.0).strong().color(
                                    if palette.is_light() {
                                        Color32::from_rgb(20, 60, 140)
                                    } else {
                                        Color32::WHITE
                                    },
                                ));
                            });
                    } else {
                        ui.label(
                            RichText::new(format!("{} Rungs", total_rungs))
                                .size(10.0)
                                .color(palette.rung_text_dim),
                        );
                    }
                });
            });

            ui.add_space(4.0);

            let copy_accent = if palette.is_light() {
                Color32::from_rgb(115, 65, 185)
            } else {
                Color32::from_rgb(168, 148, 220)
            };

            let avail_w = ui.available_width();
            let btn_w = ((avail_w - 15.0) / 6.0).floor().max(22.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;

                if network_icon_btn(
                    ui,
                    VectorIcon::NewRung,
                    palette.accent_ok,
                    true,
                    btn_w,
                    palette,
                )
                .on_hover_text("New Rung")
                .clicked()
                {
                    app.doc.add_rung();
                }

                if network_icon_btn(
                    ui,
                    VectorIcon::MoveUp,
                    palette.accent_heading,
                    can_move_up,
                    btn_w,
                    palette,
                )
                .on_hover_text("Move Rung Up")
                .clicked()
                {
                    if let Some(idx) = cur_idx {
                        app.doc.move_rung_up(idx);
                    }
                }

                if network_icon_btn(
                    ui,
                    VectorIcon::MoveDown,
                    palette.accent_heading,
                    can_move_dn,
                    btn_w,
                    palette,
                )
                .on_hover_text("Move Rung Down")
                .clicked()
                {
                    if let Some(idx) = cur_idx {
                        app.doc.move_rung_down(idx);
                    }
                }

                if network_icon_btn(
                    ui,
                    VectorIcon::CopyDown,
                    copy_accent,
                    has_rung,
                    btn_w,
                    palette,
                )
                .on_hover_text("Duplicate Rung Below")
                .clicked()
                {
                    if cur_idx.is_some() {
                        app.paste_network_below();
                    }
                }

                if network_icon_btn(
                    ui,
                    VectorIcon::CopyUp,
                    copy_accent,
                    has_rung,
                    btn_w,
                    palette,
                )
                .on_hover_text("Duplicate Rung Above")
                .clicked()
                {
                    if let Some(idx) = cur_idx {
                        app.doc.copy_rung_at(idx, idx);
                    }
                }

                if network_icon_btn(
                    ui,
                    VectorIcon::DeleteRung,
                    palette.accent_danger,
                    has_rung,
                    btn_w,
                    palette,
                )
                .on_hover_text("Delete Rung (Delete)")
                .clicked()
                {
                    if let Some(idx) = cur_idx {
                        app.doc.delete_rung(idx);
                    }
                }
            });
        });

        ui.add_space(5.0);

        // --- 2. Components Palette Card: Smart Search + Quick Insert + Dynamic Accordion ---
        lp_card(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Top Search Row (full-width input so placeholder isn't clipped)
            let mut search_has_focus = false;
            let mut search_resp_opt: Option<egui::Response> = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let clear_w = if !app.component_filter.is_empty() {
                    24.0
                } else {
                    0.0
                };
                let edit_w = (ui.available_width() - clear_w).max(80.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.component_filter)
                        .hint_text("Search NO, NC, TON, MOV, AND=...")
                        .desired_width(edit_w),
                );
                search_has_focus = resp.has_focus();
                search_resp_opt = Some(resp);
                if !app.component_filter.is_empty() {
                    if ui
                        .small_button("×")
                        .on_hover_text("Clear search (Esc)")
                        .clicked()
                    {
                        app.component_filter.clear();
                    }
                }
            });

            if search_has_focus && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                app.component_filter.clear();
                if let Some(ref r) = search_resp_opt {
                    r.surrender_focus();
                }
            }

            let filter_query = app.component_filter.trim().to_lowercase();
            let series = app.plc_target().to_series();

            if search_has_focus
                && !filter_query.is_empty()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                if let Some(first_match) = ALL_COMPONENTS.iter().find(|c| {
                    let blocked = match c.tool {
                        ActiveTool::FxFunc(op) => !series.supports_fx_func(op),
                        _ => false,
                    };
                    !blocked
                        && (c.name.to_lowercase().contains(&filter_query)
                            || c.badge.to_lowercase().contains(&filter_query)
                            || c.category.to_lowercase().contains(&filter_query))
                }) {
                    app.active_tool = first_match.tool;
                    if let Some(ref r) = search_resp_opt {
                        r.surrender_focus();
                    }
                }
            }

            ui.add_space(4.0);

            // Compact 2x3 Quick Insert Grid (hidden while filtering so results get full height)
            if filter_query.is_empty() {
                ui.label(
                    RichText::new("Quick Insert")
                        .size(10.5)
                        .color(palette.rung_text_dim)
                        .strong(),
                );
                ui.add_space(2.0);

                let avail_w = ui.available_width();
                let col_w = ((avail_w - 6.0) / 3.0).floor().max(42.0);

                // Row 1: NO, NC, Coil
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    quick_tool_tile(
                        ui,
                        app,
                        "-[ ]-",
                        "NO",
                        ActiveTool::ContactNo,
                        palette.accent_ok,
                        col_w,
                        palette,
                    );
                    quick_tool_tile(
                        ui,
                        app,
                        "-[/]-",
                        "NC",
                        ActiveTool::ContactNc,
                        palette.accent_warn,
                        col_w,
                        palette,
                    );
                    quick_tool_tile(
                        ui,
                        app,
                        "-( )-",
                        "Coil",
                        ActiveTool::CoilNormal,
                        palette.coil_idle,
                        col_w,
                        palette,
                    );
                });
                ui.add_space(3.0);

                // Row 2: Set, Reset, TON
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    quick_tool_tile(
                        ui,
                        app,
                        "-(S)-",
                        "Set",
                        ActiveTool::CoilSet,
                        palette.accent_heading,
                        col_w,
                        palette,
                    );
                    quick_tool_tile(
                        ui,
                        app,
                        "-(R)-",
                        "Reset",
                        ActiveTool::CoilReset,
                        palette.accent_warn,
                        col_w,
                        palette,
                    );
                    quick_tool_tile(
                        ui,
                        app,
                        "TON",
                        "Timer",
                        ActiveTool::Ton,
                        palette.accent_ok,
                        col_w,
                        palette,
                    );
                });

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);
            }

            // Collapsing Accordion or Filtered Results
            egui::ScrollArea::vertical()
                .id_salt("left_components_scroll")
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;

                    if !filter_query.is_empty() {
                        let matches: Vec<&ComponentDef> = ALL_COMPONENTS
                            .iter()
                            .filter(|c| {
                                c.name.to_lowercase().contains(&filter_query)
                                    || c.badge.to_lowercase().contains(&filter_query)
                                    || c.category.to_lowercase().contains(&filter_query)
                            })
                            .collect();

                        if matches.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("No matching components")
                                    .size(10.5)
                                    .color(palette.rung_text_dim),
                            );
                        } else {
                            ui.label(
                                RichText::new(format!("{} matches", matches.len()))
                                    .size(10.0)
                                    .color(palette.rung_text_dim),
                            );
                            ui.add_space(2.0);
                            for comp in matches {
                                component_accordion_item(
                                    ui,
                                    app,
                                    comp.icon,
                                    comp.badge,
                                    comp.name,
                                    comp.tool,
                                    comp.accent(palette),
                                    palette,
                                );
                            }
                        }
                    } else {
                        for &(cat_key, label, accent_kind, default_open) in CATEGORIES {
                            let count = ALL_COMPONENTS
                                .iter()
                                .filter(|c| c.category == cat_key)
                                .count();
                            egui::CollapsingHeader::new(
                                RichText::new(format!("{} ({})", label, count))
                                    .size(11.5)
                                    .strong()
                                    .color(accent_color(accent_kind, palette)),
                            )
                            .id_salt(format!("lp_cat_{}", cat_key))
                            .default_open(default_open)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for comp in ALL_COMPONENTS.iter().filter(|c| c.category == cat_key)
                                {
                                    component_accordion_item(
                                        ui,
                                        app,
                                        comp.icon,
                                        comp.badge,
                                        comp.name,
                                        comp.tool,
                                        comp.accent(palette),
                                        palette,
                                    );
                                }
                            });
                        }
                    }
                });
        });
    });
}

fn snippet_accent(snippet: CircuitSnippet, palette: ThemePalette) -> Color32 {
    match snippet {
        CircuitSnippet::StartStopSealIn => palette.accent_ok,
        CircuitSnippet::BlinkerTimer => palette.accent_heading,
        CircuitSnippet::EdgeToggle => palette.coil_idle,
        CircuitSnippet::InputDebounce => palette.accent_ok,
        CircuitSnippet::StarDeltaStarter => palette.accent_warn,
        CircuitSnippet::StlStepSequence => palette.accent_heading,
        CircuitSnippet::ModbusAdprwRead => palette.accent_danger,
    }
}

fn render_circuit_snippets(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    is_edit_mode: bool,
) {
    let series = app.plc_target().to_series();
    let now = ui.input(|i| i.time);
    let mut clicked_snippet: Option<CircuitSnippet> = None;

    ui.add_enabled_ui(is_edit_mode, |ui| {
        lp_card(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Circuit Snippets")
                        .size(11.5)
                        .strong()
                        .color(palette.accent_heading),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} templates", CircuitSnippet::all().len()))
                            .size(9.5)
                            .color(palette.rung_text_dim),
                    );
                });
            });
            ui.add_space(2.0);
            ui.label(
                RichText::new("Click to insert rungs with auto-assigned free addresses.")
                    .size(9.5)
                    .color(palette.rung_text_dim),
            );
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .id_salt("left_snippets_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;

                    for &snippet in CircuitSnippet::all() {
                        let requires_fx3u = snippet.requires_fx3u();
                        let fx3u_blocked = requires_fx3u && series != FxSeries::Fx3u;
                        let accent = snippet_accent(snippet, palette);
                        let sense = if fx3u_blocked {
                            Sense::hover()
                        } else {
                            Sense::click()
                        };

                        let card_w = ui.available_width();
                        let card_h = 46.0;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(card_w, card_h), sense);

                        if ui.is_rect_visible(rect) {
                            let hovered = is_edit_mode && !fx3u_blocked && resp.hovered();
                            let pressed = hovered && resp.is_pointer_button_down_on();
                            if fx3u_blocked && resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
                            } else if hovered {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }

                            let bg = if fx3u_blocked {
                                palette.pill_bg.gamma_multiply(0.45)
                            } else if pressed {
                                accent.gamma_multiply(0.22)
                            } else if hovered {
                                palette.rung_badge_hov_bg
                            } else {
                                palette.pill_bg.gamma_multiply(0.65)
                            };

                            let border = if fx3u_blocked {
                                palette.card_border.gamma_multiply(0.45)
                            } else if hovered || pressed {
                                accent.gamma_multiply(0.85)
                            } else {
                                palette.card_border
                            };

                            let painter = ui.painter();
                            painter.rect_filled(rect, CornerRadius::same(5), bg);
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(5),
                                Stroke::new(if hovered { 1.2 } else { 1.0 }, border),
                                StrokeKind::Inside,
                            );

                            // Left accent indicator strip
                            let strip_rect = Rect::from_min_max(
                                Pos2::new(rect.min.x + 1.0, rect.min.y + 4.0),
                                Pos2::new(rect.min.x + 4.0, rect.max.y - 4.0),
                            );
                            painter.rect_filled(
                                strip_rect,
                                CornerRadius::same(2),
                                if fx3u_blocked {
                                    palette.rung_text_dim.gamma_multiply(0.45)
                                } else {
                                    accent
                                },
                            );

                            // Optional FX3U badge or hover "+ Insert" hint on top-right
                            let right_reserve = if requires_fx3u {
                                let badge_rect = Rect::from_min_max(
                                    Pos2::new(rect.max.x - 36.0, rect.min.y + 6.0),
                                    Pos2::new(rect.max.x - 6.0, rect.min.y + 20.0),
                                );
                                let badge_col = if fx3u_blocked {
                                    palette.accent_warn
                                } else {
                                    palette.accent_heading
                                };
                                painter.rect_filled(
                                    badge_rect,
                                    CornerRadius::same(3),
                                    badge_col.gamma_multiply(0.16),
                                );
                                painter.rect_stroke(
                                    badge_rect,
                                    CornerRadius::same(3),
                                    Stroke::new(0.8, badge_col.gamma_multiply(0.65)),
                                    StrokeKind::Inside,
                                );
                                painter.text(
                                    badge_rect.center(),
                                    Align2::CENTER_CENTER,
                                    "FX3U",
                                    FontId::monospace(8.5),
                                    badge_col,
                                );
                                40.0
                            } else if hovered {
                                painter.text(
                                    Pos2::new(rect.max.x - 7.0, rect.min.y + 13.0),
                                    Align2::RIGHT_CENTER,
                                    "+ Add",
                                    FontId::proportional(9.5),
                                    accent,
                                );
                                36.0
                            } else {
                                8.0
                            };

                            // Line 1: Snippet Title
                            let title_clip = Rect::from_min_max(
                                Pos2::new(rect.min.x + 8.0, rect.min.y + 4.0),
                                Pos2::new(
                                    (rect.max.x - right_reserve).max(rect.min.x + 24.0),
                                    rect.min.y + 22.0,
                                ),
                            );
                            painter.with_clip_rect(title_clip).text(
                                Pos2::new(rect.min.x + 9.0, rect.min.y + 13.0),
                                Align2::LEFT_CENTER,
                                snippet.title(),
                                FontId::proportional(11.0),
                                if fx3u_blocked {
                                    palette.rung_text_dim
                                } else {
                                    palette.text_primary
                                },
                            );

                            // Line 2: 1-line Description
                            let desc_clip = Rect::from_min_max(
                                Pos2::new(rect.min.x + 8.0, rect.min.y + 22.0),
                                Pos2::new((rect.max.x - 6.0).max(rect.min.x + 24.0), rect.max.y - 3.0),
                            );
                            painter.with_clip_rect(desc_clip).text(
                                Pos2::new(rect.min.x + 9.0, rect.min.y + 32.0),
                                Align2::LEFT_CENTER,
                                snippet.description(),
                                FontId::proportional(9.5),
                                palette.rung_text_dim,
                            );
                        }

                        let tip = if fx3u_blocked {
                            format!(
                                "{}\n{}\n\nFX3U only — not supported on FX1N.\nSwitch Target PLC to FX3U in Settings to use.",
                                snippet.title(),
                                snippet.description()
                            )
                        } else {
                            format!(
                                "{}\n{}\n\nClick to insert into program (auto-assigns unused addresses).",
                                snippet.title(),
                                snippet.description()
                            )
                        };

                        if resp.on_hover_text(tip).clicked() && !fx3u_blocked {
                            clicked_snippet = Some(snippet);
                        }
                    }
                });
        });
    });

    if let Some(snippet) = clicked_snippet {
        match app.doc.insert_circuit_snippet(snippet) {
            Ok(first_rung) => {
                app.doc.selected_rung_idx = Some(first_rung);
                app.canvas.scroll_to_rung(&app.doc, first_rung);
                app.canvas.show_toast(
                    ToastKind::Success,
                    format!(
                        "Inserted '{}' at Network {}",
                        snippet.title(),
                        first_rung + 1
                    ),
                    now,
                );
            }
            Err(err) => {
                app.canvas.show_toast(ToastKind::Warning, err, now);
            }
        }
    }
}

fn summarize_rung(rung: &fxladder_core::Rung) -> String {
    if let Some(first_line) = rung
        .comment
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
    {
        return first_line.to_string();
    }
    if rung.elements.is_empty() {
        return "Empty network".to_string();
    }
    fn collect_names(elems: &[fxladder_core::LadderElement], out: &mut Vec<String>) {
        for el in elems {
            if el.element_type == fxladder_core::TypeTag::Branch {
                for p in &el.branch_paths {
                    collect_names(p, out);
                    if out.len() >= 4 {
                        return;
                    }
                }
            } else if el.element_type == fxladder_core::TypeTag::FxFunc {
                if let Some(ref fx) = el.fx_func {
                    out.push(fx.op.mnemonic().to_string());
                } else if !el.name.trim().is_empty() {
                    out.push(el.name.trim().to_string());
                }
            } else if !el.name.trim().is_empty() {
                out.push(el.name.trim().to_string());
            }
            if out.len() >= 4 {
                return;
            }
        }
    }
    let mut names = Vec::new();
    collect_names(&rung.elements, &mut names);
    if names.is_empty() {
        format!("{} element(s)", rung.elements.len())
    } else if names.len() >= 4 {
        format!("{}…", names[..3].join(" · "))
    } else {
        names.join(" · ")
    }
}

fn render_program_outline(
    ui: &mut Ui,
    app: &mut CanvasApp,
    palette: ThemePalette,
    is_edit_mode: bool,
) {
    let val_report = validate_program(&app.doc.program);
    let err_cnt = val_report.error_count();
    let warn_cnt = val_report.warning_count();
    let sim_active = app.doc.simulator.is_active();

    let filter_id = egui::Id::unique("left_outline_filter_text");
    let mut filter_text = ui
        .ctx()
        .data(|d| d.get_temp::<String>(filter_id))
        .unwrap_or_default();

    lp_card(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Networks")
                    .size(11.5)
                    .strong()
                    .color(palette.accent_heading),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if err_cnt > 0 {
                    ui.label(
                        RichText::new(format!("✕ {} Err", err_cnt))
                            .monospace()
                            .size(9.5)
                            .strong()
                            .color(palette.accent_danger),
                    );
                } else if warn_cnt > 0 {
                    ui.label(
                        RichText::new(format!("⚠ {} Warn", warn_cnt))
                            .monospace()
                            .size(9.5)
                            .strong()
                            .color(palette.accent_warn),
                    );
                } else {
                    ui.label(
                        RichText::new("✓ Valid")
                            .monospace()
                            .size(9.5)
                            .color(palette.accent_ok),
                    );
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let clear_w = if filter_text.is_empty() { 0.0 } else { 22.0 };
            let w = (ui.available_width() - clear_w).max(80.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut filter_text)
                    .hint_text("Filter networks / comments...")
                    .desired_width(w),
            );
            if resp.changed() {
                ui.ctx().data_mut(|d| d.insert_temp(filter_id, filter_text.clone()));
            }
            if !filter_text.is_empty() && ui.small_button("×").on_hover_text("Clear filter").clicked() {
                filter_text.clear();
                ui.ctx().data_mut(|d| d.insert_temp(filter_id, String::new()));
            }
        });

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);

        let query = filter_text.trim().to_ascii_lowercase();
        let mut jump_to_rung: Option<usize> = None;
        let selected_rung = app.doc.selected_rung_idx;

        let scroll_max_h = (ui.available_height() - if is_edit_mode { 30.0 } else { 4.0 }).max(100.0);
        egui::ScrollArea::vertical()
            .id_salt("left_outline_scroll")
            .max_height(scroll_max_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut shown = 0usize;

                for (r_idx, rung) in app.doc.program.rungs.iter().enumerate() {
                    let summary = summarize_rung(rung);
                    let net_tag = format!("NET {:02}", r_idx + 1);
                    if !query.is_empty() {
                        let hit = net_tag.to_ascii_lowercase().contains(&query)
                            || summary.to_ascii_lowercase().contains(&query)
                            || rung.comment.to_ascii_lowercase().contains(&query);
                        if !hit {
                            continue;
                        }
                    }
                    shown += 1;

                    let is_sel = selected_rung == Some(r_idx);
                    let sev = val_report.highest_severity_for_rung(r_idx);
                    let dot_col = match sev {
                        Some(ValidationSeverity::Error) => palette.accent_danger,
                        Some(ValidationSeverity::Warning) => palette.accent_warn,
                        _ if sim_active && rung.is_energized => palette.accent_ok,
                        _ if is_sel => palette.accent_heading,
                        _ => palette.rung_text_dim.gamma_multiply(0.55),
                    };

                    let row_w = ui.available_width();
                    let row_h = 26.0;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let hovered = resp.hovered();
                        if hovered {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let bg = if is_sel {
                            palette.rung_badge_sel_bg
                        } else if hovered {
                            palette.rung_badge_hov_bg
                        } else {
                            Color32::TRANSPARENT
                        };
                        let border = if is_sel {
                            palette.rung_badge_sel_border
                        } else if hovered {
                            palette.card_border
                        } else {
                            Color32::TRANSPARENT
                        };
                        let painter = ui.painter();
                        if is_sel || hovered {
                            painter.rect_filled(rect, CornerRadius::same(4), bg);
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(4),
                                Stroke::new(1.0, border),
                                StrokeKind::Inside,
                            );
                        }

                        // Status dot
                        painter.circle_filled(
                            Pos2::new(rect.min.x + 8.0, rect.center().y),
                            3.0,
                            dot_col,
                        );

                        // NET number pill
                        painter.text(
                            Pos2::new(rect.min.x + 16.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            format!("{:02}", r_idx + 1),
                            FontId::monospace(10.5),
                            if is_sel {
                                palette.rung_text_sel
                            } else {
                                palette.accent_heading
                            },
                        );

                        // Summary text (clipped)
                        let sum_clip = Rect::from_min_max(
                            Pos2::new(rect.min.x + 36.0, rect.min.y),
                            Pos2::new((rect.max.x - 4.0).max(rect.min.x + 40.0), rect.max.y),
                        );
                        painter.with_clip_rect(sum_clip).text(
                            Pos2::new(rect.min.x + 38.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &summary,
                            FontId::proportional(10.5),
                            if is_sel {
                                palette.text_primary
                            } else {
                                palette.rung_text_num
                            },
                        );
                    }

                    if resp
                        .on_hover_text(format!("{} — {}\nClick to scroll & select", net_tag, summary))
                        .clicked()
                    {
                        jump_to_rung = Some(r_idx);
                    }
                }

                if shown == 0 {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("No matching networks")
                            .size(10.5)
                            .color(palette.rung_text_dim),
                    );
                }
            });

        if is_edit_mode {
            ui.add_space(4.0);
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 24.0),
                    egui::Button::new(
                        RichText::new("+ New Network")
                            .strong()
                            .size(10.5)
                            .color(palette.accent_ok),
                    )
                    .fill(palette.pill_bg)
                    .stroke(Stroke::new(1.0, palette.accent_ok.gamma_multiply(0.55)))
                    .corner_radius(CornerRadius::same(4)),
                )
                .clicked()
            {
                app.doc.add_rung();
                if let Some(new_idx) = app.doc.selected_rung_idx {
                    app.canvas.scroll_to_rung(&app.doc, new_idx);
                }
            }
        }

        if let Some(r_idx) = jump_to_rung {
            app.doc.selected_rung_idx = Some(r_idx);
            app.doc.clear_element_selection();
            app.canvas.scroll_to_rung(&app.doc, r_idx);
        }
    });
}

fn network_icon_btn(
    ui: &mut Ui,
    icon: VectorIcon,
    accent: Color32,
    enabled: bool,
    width: f32,
    palette: ThemePalette,
) -> egui::Response {
    let height = 26.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let pressed = enabled && response.is_pointer_button_down_on();

        let bg = if !enabled {
            if palette.is_light() {
                Color32::from_rgb(240, 243, 248)
            } else {
                palette.pill_bg.gamma_multiply(0.4)
            }
        } else if pressed {
            accent.gamma_multiply(0.3)
        } else if hovered {
            palette.rung_badge_hov_bg
        } else {
            palette.card_bg
        };

        let border_color = if !enabled {
            palette.rung_badge_border.gamma_multiply(0.35)
        } else if hovered || pressed {
            accent.gamma_multiply(0.85)
        } else {
            palette.rung_badge_border
        };

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(4), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(if hovered { 1.2 } else { 1.0 }, border_color),
            StrokeKind::Inside,
        );

        let icon_color = if !enabled {
            palette.rung_text_dim.gamma_multiply(0.35)
        } else if hovered || pressed {
            accent
        } else {
            accent.gamma_multiply(0.85)
        };

        let icon_rect = Rect::from_center_size(rect.center(), Vec2::new(14.0, 14.0));
        paint_icon(painter, icon_rect, icon, icon_color);
    }

    response
}

fn quick_tool_tile(
    ui: &mut Ui,
    app: &mut CanvasApp,
    symbol: &str,
    label: &str,
    tool: ActiveTool,
    accent: Color32,
    width: f32,
    palette: ThemePalette,
) -> egui::Response {
    let is_active = app.active_tool == tool;
    let height = 30.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let bg = if is_active {
            if palette.is_light() {
                Color32::from_rgb(218, 232, 252)
            } else {
                Color32::from_rgb(40, 58, 86)
            }
        } else if hovered {
            palette.rung_badge_hov_bg
        } else {
            palette.card_bg
        };

        let border_color = if is_active {
            if palette.is_light() {
                Color32::from_rgb(35, 110, 215)
            } else {
                Color32::from_rgb(85, 145, 230)
            }
        } else if hovered {
            accent.gamma_multiply(0.8)
        } else {
            palette.rung_badge_border
        };

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(4), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(if is_active { 1.5 } else { 1.0 }, border_color),
            StrokeKind::Inside,
        );

        // Top line: Symbol in monospace
        let sym_color = if is_active {
            if palette.is_light() {
                Color32::from_rgb(18, 75, 175)
            } else {
                Color32::WHITE
            }
        } else {
            accent
        };
        painter.text(
            Pos2::new(rect.center().x, rect.min.y + 9.5),
            Align2::CENTER_CENTER,
            symbol,
            FontId::monospace(10.5),
            sym_color,
        );

        // Bottom line: Label
        let lbl_color = if is_active {
            if palette.is_light() {
                Color32::from_rgb(20, 28, 45)
            } else {
                palette.text_primary
            }
        } else {
            palette.rung_text_dim
        };
        painter.text(
            Pos2::new(rect.center().x, rect.min.y + 21.5),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(9.0),
            lbl_color,
        );
    }

    if response.drag_started() || (response.dragged() && app.canvas.dragging_tool.is_none()) {
        app.canvas.start_tool_drag(tool, label);
    }
    if response.clicked() {
        if app.active_tool == tool {
            app.active_tool = ActiveTool::Select;
        } else {
            app.active_tool = tool;
        }
    }

    response.on_hover_text(format!("{} (Click to arm & place on canvas, or drag directly)", tool.name()))
}

fn component_accordion_item(
    ui: &mut Ui,
    app: &mut CanvasApp,
    icon: Option<VectorIcon>,
    badge: &str,
    name: &str,
    tool: ActiveTool,
    accent: Color32,
    palette: ThemePalette,
) {
    let fx3u_only_blocked = match tool {
        ActiveTool::FxFunc(op) => !app.plc_target().to_series().supports_fx_func(op),
        _ => false,
    };
    let is_active = !fx3u_only_blocked && app.active_tool == tool;
    let width = ui.available_width();
    let height = 26.0;
    let sense = if fx3u_only_blocked {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);

    if ui.is_rect_visible(rect) {
        let hovered = !fx3u_only_blocked && response.hovered();
        if fx3u_only_blocked && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
        }
        let bg = if is_active {
            if palette.is_light() {
                Color32::from_rgb(220, 234, 252)
            } else {
                Color32::from_rgb(38, 55, 82)
            }
        } else if hovered {
            palette.rung_badge_hov_bg
        } else {
            Color32::TRANSPARENT
        };

        let border_color = if is_active {
            if palette.is_light() {
                Color32::from_rgb(45, 120, 225)
            } else {
                Color32::from_rgb(85, 145, 230)
            }
        } else if hovered {
            palette.card_border
        } else {
            Color32::TRANSPARENT
        };

        let painter = ui.painter();
        if is_active || hovered {
            painter.rect_filled(rect, CornerRadius::same(4), bg);
            painter.rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.0, border_color),
                StrokeKind::Inside,
            );
        }

        // Left Symbol / Mnemonic Badge (render mnemonic text for FX applied instructions so MOV/ADD/CMP are visible)
        let is_fx_func = matches!(tool, ActiveTool::FxFunc(_));
        let badge_w = if is_fx_func { 42.0 } else { 34.0 };
        let badge_rect = Rect::from_min_max(
            Pos2::new(rect.min.x + 3.0, rect.min.y + 3.0),
            Pos2::new(rect.min.x + 3.0 + badge_w, rect.max.y - 3.0),
        );
        let badge_bg = if fx3u_only_blocked {
            palette.pill_bg.gamma_multiply(0.55)
        } else if is_active {
            accent.gamma_multiply(0.25)
        } else if is_fx_func {
            accent.gamma_multiply(0.11)
        } else {
            palette.pill_bg
        };
        painter.rect_filled(badge_rect, CornerRadius::same(3), badge_bg);
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(3),
            Stroke::new(
                0.8,
                if fx3u_only_blocked {
                    palette.card_border.gamma_multiply(0.45)
                } else if is_active {
                    accent
                } else if is_fx_func {
                    accent.gamma_multiply(0.45)
                } else {
                    palette.banner_border.gamma_multiply(0.6)
                },
            ),
            StrokeKind::Inside,
        );

        if let Some(ico) = icon.filter(|_| !is_fx_func) {
            let ico_color = if fx3u_only_blocked {
                palette.rung_text_dim.gamma_multiply(0.5)
            } else if is_active {
                accent
            } else {
                accent.gamma_multiply(0.85)
            };
            paint_icon(painter, badge_rect.shrink(2.0), ico, ico_color);
        } else {
            let badge_text_color = if fx3u_only_blocked {
                palette.rung_text_dim.gamma_multiply(0.65)
            } else if is_active {
                accent
            } else if is_fx_func {
                accent
            } else if palette.is_light() {
                Color32::from_rgb(30, 40, 55)
            } else {
                palette.rung_text_num
            };
            let font_sz = if badge.len() >= 5 { 8.5 } else { 9.5 };
            painter.with_clip_rect(badge_rect.shrink(1.0)).text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                badge,
                FontId::monospace(font_sz),
                badge_text_color,
            );
        }

        // Right Name text
        let text_color = if fx3u_only_blocked {
            palette.rung_text_dim.gamma_multiply(0.75)
        } else if is_active {
            if palette.is_light() {
                Color32::from_rgb(18, 25, 40)
            } else {
                Color32::WHITE
            }
        } else if hovered {
            palette.text_primary
        } else {
            palette.rung_text_num
        };

        let right_pad = if fx3u_only_blocked { 34.0 } else { 4.0 };
        let name_clip = Rect::from_min_max(
            Pos2::new(rect.min.x + badge_w + 6.0, rect.min.y),
            Pos2::new((rect.max.x - right_pad).max(rect.min.x + badge_w + 10.0), rect.max.y),
        );
        painter.with_clip_rect(name_clip).text(
            Pos2::new(rect.min.x + badge_w + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(11.0),
            text_color,
        );

        if fx3u_only_blocked {
            painter.text(
                Pos2::new(rect.max.x - 4.0, rect.center().y),
                Align2::RIGHT_CENTER,
                "FX3U",
                FontId::monospace(8.5),
                palette.accent_warn,
            );
        }
    }

    if !fx3u_only_blocked {
        if response.drag_started() || (response.dragged() && app.canvas.dragging_tool.is_none()) {
            app.canvas.start_tool_drag(tool, name);
        }
        if response.clicked() {
            if app.active_tool == tool {
                app.active_tool = ActiveTool::Select;
            } else {
                app.active_tool = tool;
            }
        }
    }

    let tooltip = if fx3u_only_blocked {
        format!(
            "{} (FX3U only — not supported on FX1N)\nSwitch Target PLC to FX3U in Settings to use.",
            tool.name()
        )
    } else {
        format!("{} (Click to arm & place on canvas, or drag directly)", tool.name())
    };
    response.on_hover_text(tooltip);
}

const CATEGORIES: &[(&str, &str, u8, bool)] = &[
    ("Bit Logic", "Bit Logic", 2, true),
    ("Timers & Counters", "Timers & Counters", 0, true),
    ("Data Move & Block", "Data Move & Block", 2, false),
    ("Compare", "Compare", 0, false),
    ("Arithmetic (Math)", "Arithmetic (Math)", 3, false),
    ("Bitwise & Rotate", "Bitwise & Rotate", 1, false),
    ("FIFO Shift", "FIFO Shift", 4, false),
    ("Program Flow", "Program Flow", 4, false),
    ("Motion / PWM", "Motion / PWM", 3, false),
    ("RTC / Clock", "RTC / Clock", 0, false),
    ("RS-485 / Modbus", "RS-485 / Modbus", 1, false),
];

struct ComponentDef {
    icon: Option<VectorIcon>,
    badge: &'static str,
    name: &'static str,
    tool: ActiveTool,
    category: &'static str,
    accent_kind: u8,
}

impl ComponentDef {
    fn accent(&self, palette: ThemePalette) -> Color32 {
        accent_color(self.accent_kind, palette)
    }
}

const ALL_COMPONENTS: &[ComponentDef] = &[
    // Bit Logic (FX1N / FX3U)
    ComponentDef {
        icon: Some(VectorIcon::ContactNo),
        badge: "-[ ]-",
        name: "NO Contact [ ]",
        tool: ActiveTool::ContactNo,
        category: "Bit Logic",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::ContactNc),
        badge: "-[/]-",
        name: "NC Contact [/]",
        tool: ActiveTool::ContactNc,
        category: "Bit Logic",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::ContactNo),
        badge: "-[↑]-",
        name: "LDP (Rising Edge)",
        tool: ActiveTool::ContactRising,
        category: "Bit Logic",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::ContactNc),
        badge: "-[↓]-",
        name: "LDF (Falling Edge)",
        tool: ActiveTool::ContactFalling,
        category: "Bit Logic",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::Coil),
        badge: "-( )-",
        name: "Coil (OUT)",
        tool: ActiveTool::CoilNormal,
        category: "Bit Logic",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::CoilSet),
        badge: "-(S)-",
        name: "Set Coil (SET)",
        tool: ActiveTool::CoilSet,
        category: "Bit Logic",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::CoilReset),
        badge: "-(R)-",
        name: "Reset Coil (RST)",
        tool: ActiveTool::CoilReset,
        category: "Bit Logic",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::ParallelBranch),
        badge: "-[∥]-",
        name: "Parallel Branch",
        tool: ActiveTool::Branch,
        category: "Bit Logic",
        accent_kind: 2,
    },
    ComponentDef {
        icon: None,
        badge: "───",
        name: "Wire",
        tool: ActiveTool::Wire,
        category: "Bit Logic",
        accent_kind: 5,
    },
    ComponentDef {
        icon: None,
        badge: "(*)",
        name: "Comment",
        tool: ActiveTool::Comment,
        category: "Bit Logic",
        accent_kind: 5,
    },
    // Timers & Counters (FX1N / FX3U)
    ComponentDef {
        icon: Some(VectorIcon::Timer),
        badge: "TON",
        name: "TON Timer (T0–T511)",
        tool: ActiveTool::Ton,
        category: "Timers & Counters",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::Counter),
        badge: "CTU",
        name: "CTU Counter (C0–C255)",
        tool: ActiveTool::Ctu,
        category: "Timers & Counters",
        accent_kind: 2,
    },
    // Data Move & Block (7)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "MOV",
        name: "MOV (Move 16-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Mov),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DMOV",
        name: "DMOV (Move 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Dmov),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "MOVP",
        name: "MOVP (Move Pulse)",
        tool: ActiveTool::FxFunc(FxFuncOp::Movp),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "BMOV",
        name: "BMOV (Block Move)",
        tool: ActiveTool::FxFunc(FxFuncOp::Bmov),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "FMOV",
        name: "FMOV (Fill Move)",
        tool: ActiveTool::FxFunc(FxFuncOp::Fmov),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "XCH",
        name: "XCH (Exchange)",
        tool: ActiveTool::FxFunc(FxFuncOp::Xch),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ZRST",
        name: "ZRST (Zone Reset)",
        tool: ActiveTool::FxFunc(FxFuncOp::Zrst),
        category: "Data Move & Block",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "BCD",
        name: "BCD (BIN -> BCD)",
        tool: ActiveTool::FxFunc(FxFuncOp::Bcd),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "BIN",
        name: "BIN (BCD -> BIN)",
        tool: ActiveTool::FxFunc(FxFuncOp::Bin),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "SWAP",
        name: "SWAP (Byte Swap)",
        tool: ActiveTool::FxFunc(FxFuncOp::Swap),
        category: "Data Move & Block",
        accent_kind: 2,
    },
    // Compare (9)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "CMP",
        name: "CMP (Compare 16-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Cmp),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DCMP",
        name: "DCMP (Compare 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Dcmp),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ZCP",
        name: "ZCP (Zone Compare)",
        tool: ActiveTool::FxFunc(FxFuncOp::Zcp),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "[= ]",
        name: "= Compare (LD=/AND=/OR=)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpEq),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "[> ]",
        name: "> Compare (LD>/AND>/OR>)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpGt),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "[< ]",
        name: "< Compare (LD</AND</OR<)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpLt),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "[<>]",
        name: "<> Compare (LD<>/AND<>/OR<>)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpNe),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "[<=]",
        name: "<= Compare (LD<=/AND<=/OR<=)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpLe),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "[>=]",
        name: ">= Compare (LD>=/AND>=/OR>=)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpGe),
        category: "Compare",
        accent_kind: 0,
    },
    // Arithmetic / Math (8)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ADD",
        name: "ADD (Add 16-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Add),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "SUB",
        name: "SUB (Subtract 16-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Sub),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "MUL",
        name: "MUL (Multiply -> 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Mul),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DIV",
        name: "DIV (Divide + Rem)",
        tool: ActiveTool::FxFunc(FxFuncOp::Div),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "INC",
        name: "INC (Increment)",
        tool: ActiveTool::FxFunc(FxFuncOp::Inc),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DEC",
        name: "DEC (Decrement)",
        tool: ActiveTool::FxFunc(FxFuncOp::Dec),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "INCP",
        name: "INCP (Increment Pulse)",
        tool: ActiveTool::FxFunc(FxFuncOp::Incp),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DECP",
        name: "DECP (Decrement Pulse)",
        tool: ActiveTool::FxFunc(FxFuncOp::Decp),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DADD",
        name: "DADD (Add 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Dadd),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DSUB",
        name: "DSUB (Subtract 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Dsub),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DMUL",
        name: "DMUL (Multiply 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Dmul),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DDIV",
        name: "DDIV (Divide 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ddiv),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DINC",
        name: "DINC (Increment 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Dinc),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DDEC",
        name: "DDEC (Decrement 32-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ddec),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "NEG",
        name: "NEG (Negate 16-bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Neg),
        category: "Arithmetic (Math)",
        accent_kind: 3,
    },
    // Bitwise & Rotate (9)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "WAND",
        name: "WAND (Word AND)",
        tool: ActiveTool::FxFunc(FxFuncOp::Wand),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "WOR",
        name: "WOR (Word OR)",
        tool: ActiveTool::FxFunc(FxFuncOp::Wor),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "WXOR",
        name: "WXOR (Word XOR)",
        tool: ActiveTool::FxFunc(FxFuncOp::Wxor),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ROL",
        name: "ROL (Rotate Left)",
        tool: ActiveTool::FxFunc(FxFuncOp::Rol),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ROR",
        name: "ROR (Rotate Right)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ror),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ALT",
        name: "ALT (Alternate Bit)",
        tool: ActiveTool::FxFunc(FxFuncOp::Alt),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ALTP",
        name: "ALTP (Alternate Pulse)",
        tool: ActiveTool::FxFunc(FxFuncOp::Altp),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DECO",
        name: "DECO (Decode)",
        tool: ActiveTool::FxFunc(FxFuncOp::Deco),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ENCO",
        name: "ENCO (Encode)",
        tool: ActiveTool::FxFunc(FxFuncOp::Enco),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "PLS",
        name: "PLS (Rising Pulse)",
        tool: ActiveTool::FxFunc(FxFuncOp::Pls),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "PLF",
        name: "PLF (Falling Pulse)",
        tool: ActiveTool::FxFunc(FxFuncOp::Plf),
        category: "Bitwise & Rotate",
        accent_kind: 1,
    },
    // FIFO Shift (4)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "SFWR",
        name: "SFWR (FIFO Write)",
        tool: ActiveTool::FxFunc(FxFuncOp::Sfwr),
        category: "FIFO Shift",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "SFRD",
        name: "SFRD (FIFO Read)",
        tool: ActiveTool::FxFunc(FxFuncOp::Sfrd),
        category: "FIFO Shift",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "SFTR",
        name: "SFTR (Bit Shift Right)",
        tool: ActiveTool::FxFunc(FxFuncOp::Sftr),
        category: "FIFO Shift",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "SFTL",
        name: "SFTL (Bit Shift Left)",
        tool: ActiveTool::FxFunc(FxFuncOp::Sftl),
        category: "FIFO Shift",
        accent_kind: 4,
    },
    // Program Flow (6)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "CJ",
        name: "CJ (Conditional Jump)",
        tool: ActiveTool::FxFunc(FxFuncOp::Cj),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "CALL",
        name: "CALL (Call Subroutine)",
        tool: ActiveTool::FxFunc(FxFuncOp::Call),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "SRET",
        name: "SRET (Subroutine Return)",
        tool: ActiveTool::FxFunc(FxFuncOp::Sret),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "FEND",
        name: "FEND (Main Routine End)",
        tool: ActiveTool::FxFunc(FxFuncOp::Fend),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "FOR",
        name: "FOR (Start Loop)",
        tool: ActiveTool::FxFunc(FxFuncOp::For),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "NEXT",
        name: "NEXT (End Loop)",
        tool: ActiveTool::FxFunc(FxFuncOp::Next),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "MC",
        name: "MC (Master Control)",
        tool: ActiveTool::FxFunc(FxFuncOp::Mc),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "MCR",
        name: "MCR (Master Reset)",
        tool: ActiveTool::FxFunc(FxFuncOp::Mcr),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "STL",
        name: "STL (Step Ladder)",
        tool: ActiveTool::FxFunc(FxFuncOp::Stl),
        category: "Program Flow",
        accent_kind: 4,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "RET",
        name: "RET (Step Return)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ret),
        category: "Program Flow",
        accent_kind: 4,
    },
    // Motion / PWM (6)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "PLSY",
        name: "PLSY (Pulse Output)",
        tool: ActiveTool::FxFunc(FxFuncOp::Plsy),
        category: "Motion / PWM",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "PWM",
        name: "PWM (PWM Output)",
        tool: ActiveTool::FxFunc(FxFuncOp::Pwm),
        category: "Motion / PWM",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "PLSR",
        name: "PLSR (Pulse w/ Ramp)",
        tool: ActiveTool::FxFunc(FxFuncOp::Plsr),
        category: "Motion / PWM",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ZRN",
        name: "ZRN (Zero Return)",
        tool: ActiveTool::FxFunc(FxFuncOp::Zrn),
        category: "Motion / PWM",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DRVI",
        name: "DRVI (Relative Move)",
        tool: ActiveTool::FxFunc(FxFuncOp::Drvi),
        category: "Motion / PWM",
        accent_kind: 3,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "DRVA",
        name: "DRVA (Absolute Move)",
        tool: ActiveTool::FxFunc(FxFuncOp::Drva),
        category: "Motion / PWM",
        accent_kind: 3,
    },
    // RTC / Clock (2)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "TRD",
        name: "TRD (Read RTC)",
        tool: ActiveTool::FxFunc(FxFuncOp::Trd),
        category: "RTC / Clock",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "TWR",
        name: "TWR (Write RTC)",
        tool: ActiveTool::FxFunc(FxFuncOp::Twr),
        category: "RTC / Clock",
        accent_kind: 0,
    },
    // RS-485 / Modbus / Inverter (8)
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "FROM",
        name: "FROM (Modbus Master Read)",
        tool: ActiveTool::FxFunc(FxFuncOp::From),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "TO",
        name: "TO (Modbus Master Write)",
        tool: ActiveTool::FxFunc(FxFuncOp::To),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "RS",
        name: "RS (Serial RS-485)",
        tool: ActiveTool::FxFunc(FxFuncOp::Rs),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "ADPRW",
        name: "ADPRW (Modbus RTU)",
        tool: ActiveTool::FxFunc(FxFuncOp::Adprw),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "IVCK",
        name: "IVCK (Inverter Check)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ivck),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "IVDR",
        name: "IVDR (Inverter Control)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ivdr),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "IVRD",
        name: "IVRD (Inverter Read)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ivrd),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "IVWR",
        name: "IVWR (Inverter Write)",
        tool: ActiveTool::FxFunc(FxFuncOp::Ivwr),
        category: "RS-485 / Modbus",
        accent_kind: 1,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_compare_search_matches_ld_and_or() {
        for query in ["and=", "or=", "ld="] {
            let found = ALL_COMPONENTS.iter().find(|c| {
                c.name.to_lowercase().contains(query)
                    || c.badge.to_lowercase().contains(query)
                    || c.category.to_lowercase().contains(query)
            });
            assert_eq!(
                found.map(|c| c.tool),
                Some(ActiveTool::FxFunc(FxFuncOp::CmpEq)),
                "query `{query}` should find ActiveTool::FxFunc(FxFuncOp::CmpEq)"
            );
        }
    }
}
