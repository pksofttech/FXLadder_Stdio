use crate::app::{CanvasApp, WorkMode};
use crate::icons::{paint_icon, VectorIcon};
use crate::theme::ThemePalette;
use crate::tools::ActiveTool;
use fxladder_core::FxFuncOp;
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

    // --- Compact Industrial Panel Header Strip ---
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("TOOLS")
                .monospace()
                .strong()
                .size(10.0)
                .color(palette.accent_heading),
        );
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

    // --- Mode-Locked Banner (Simulator / Online PLC Debug) ---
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
                                    RichText::new("Switch to Edit")
                                        .strong()
                                        .size(10.5)
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent_heading)
                                .corner_radius(CornerRadius::same(4)),
                            )
                            .clicked()
                        {
                            app.set_work_mode(WorkMode::Edit);
                        }
                    });
                });
            });
        ui.add_space(5.0);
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

            // Top Search Row
            let mut search_has_focus = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new("Find:").size(10.5).color(palette.rung_text_dim));
                let edit_w = (ui.available_width()
                    - if !app.component_filter.is_empty() {
                        22.0
                    } else {
                        0.0
                    })
                .max(60.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.component_filter)
                        .hint_text("Search (NO, NC, TON, CTU)...")
                        .desired_width(edit_w),
                );
                search_has_focus = resp.has_focus();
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
            }

            let filter_query = app.component_filter.trim().to_lowercase();

            if search_has_focus
                && !filter_query.is_empty()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                if let Some(first_match) = ALL_COMPONENTS.iter().find(|c| {
                    c.name.to_lowercase().contains(&filter_query)
                        || c.badge.to_lowercase().contains(&filter_query)
                        || c.category.to_lowercase().contains(&filter_query)
                }) {
                    app.active_tool = first_match.tool;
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

    response.on_hover_text(format!("{} (Click to select, drag to canvas)", tool.name()))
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
    let is_active = app.active_tool == tool;
    let fx3u_only_blocked = match tool {
        ActiveTool::FxFunc(op) => !app.plc_target().to_series().supports_fx_func(op),
        _ => false,
    };
    let width = ui.available_width();
    let height = 26.0;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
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

        // Left Symbol Badge
        let badge_w = 34.0;
        let badge_rect = Rect::from_min_max(
            Pos2::new(rect.min.x + 3.0, rect.min.y + 3.0),
            Pos2::new(rect.min.x + 3.0 + badge_w, rect.max.y - 3.0),
        );
        let badge_bg = if is_active {
            accent.gamma_multiply(0.25)
        } else {
            palette.pill_bg
        };
        painter.rect_filled(badge_rect, CornerRadius::same(3), badge_bg);
        painter.rect_stroke(
            badge_rect,
            CornerRadius::same(3),
            Stroke::new(
                0.8,
                if is_active {
                    accent
                } else {
                    palette.banner_border.gamma_multiply(0.6)
                },
            ),
            StrokeKind::Inside,
        );

        if let Some(ico) = icon {
            let ico_color = if is_active {
                accent
            } else {
                accent.gamma_multiply(0.85)
            };
            paint_icon(painter, badge_rect.shrink(2.0), ico, ico_color);
        } else {
            let badge_text_color = if is_active {
                accent
            } else if palette.is_light() {
                Color32::from_rgb(30, 40, 55)
            } else {
                palette.rung_text_num
            };
            painter.text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                badge,
                FontId::monospace(10.0),
                badge_text_color,
            );
        }

        // Right Name text
        let text_color = if fx3u_only_blocked {
            palette.rung_text_dim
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

        painter.text(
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

    let tooltip = if fx3u_only_blocked {
        format!(
            "{} (FX3U only — blocked on FX1N)\nClick to select, drag to canvas",
            tool.name()
        )
    } else {
        format!("{} (Click to select, drag to canvas)", tool.name())
    };
    response.on_hover_text(tooltip);
}

const CATEGORIES: &[(&str, &str, u8, bool)] = &[
    ("Bit Logic", "Bit Logic", 2, false),
    ("Timers & Counters", "Timers & Counters", 0, false),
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
    // Compare (3)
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
        badge: "LD=",
        name: "LD= (Compare ==)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpEq),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "LD>",
        name: "LD> (Compare >)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpGt),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "LD<",
        name: "LD< (Compare <)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpLt),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "LD<>",
        name: "LD<> (Compare !=)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpNe),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "LD<=",
        name: "LD<= (Compare <=)",
        tool: ActiveTool::FxFunc(FxFuncOp::CmpLe),
        category: "Compare",
        accent_kind: 0,
    },
    ComponentDef {
        icon: Some(VectorIcon::FunctionBlock),
        badge: "LD>=",
        name: "LD>= (Compare >=)",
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
