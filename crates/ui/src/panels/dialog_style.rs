//! Shared Industrial HMI Dialog Styling Primitives.
//!
//! Provides consistent industrial framing, accent-striped headers, recessed section cards,
//! semantic status banners, and unified action buttons across all dialogs in FXLadder Studio.

use egui::{Color32, CornerRadius, Margin, RichText, Sense, Shadow, Stroke, Ui};

use crate::theme::ThemePalette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogAccent {
    Blue,
    Orange,
    Green,
    Red,
}

impl DialogAccent {
    pub fn color(self, palette: ThemePalette) -> Color32 {
        match self {
            DialogAccent::Blue => palette.accent_heading,
            DialogAccent::Orange => {
                if palette.is_light() {
                    Color32::from_rgb(217, 95, 14)
                } else {
                    Color32::from_rgb(249, 115, 22)
                }
            }
            DialogAccent::Green => palette.accent_ok,
            DialogAccent::Red => palette.accent_danger,
        }
    }

    pub fn button_fill(self, _palette: ThemePalette) -> Color32 {
        match self {
            DialogAccent::Blue => Color32::from_rgb(3, 105, 161),    // #0369A1 (>= 5.9:1 vs white)
            DialogAccent::Orange => Color32::from_rgb(194, 65, 12),  // #C2410C (>= 5.1:1 vs white)
            DialogAccent::Green => Color32::from_rgb(21, 128, 61),   // #15803D (>= 5.0:1 vs white)
            DialogAccent::Red => Color32::from_rgb(185, 28, 28),     // #B91C1C (>= 6.4:1 vs white)
        }
    }
}

/// Industrial window frame with crisp border, accent tint, and deep drop shadow.
pub fn dialog_window_frame(palette: ThemePalette, accent: DialogAccent) -> egui::Frame {
    let accent_alpha = if palette.is_light() { 0.55 } else { 0.45 };
    let shadow_alpha = if palette.is_light() { 70 } else { 150 };
    egui::Frame::NONE
        .fill(palette.card_bg)
        .stroke(Stroke::new(
            1.25,
            accent.color(palette).gamma_multiply(accent_alpha),
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(14, 12))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 2,
            color: Color32::from_black_alpha(shadow_alpha),
        })
}

/// Compact industrial HMI header strip with left 3px accent stripe, uppercase badge pill,
/// bold title, and optional subtitle.
pub fn draw_dialog_header(
    ui: &mut Ui,
    palette: ThemePalette,
    accent: DialogAccent,
    badge: &str,
    title: &str,
    subtitle: Option<&str>,
) {
    let _ = draw_dialog_header_inner(ui, palette, accent, badge, title, subtitle, false);
}

/// Compact industrial HMI header strip with an inline right-aligned `✕` close button,
/// designed for frameless `.title_bar(false)` modals. Returns `true` when `✕` is clicked.
pub fn draw_dialog_header_closable(
    ui: &mut Ui,
    palette: ThemePalette,
    accent: DialogAccent,
    badge: &str,
    title: &str,
    subtitle: Option<&str>,
) -> bool {
    draw_dialog_header_inner(ui, palette, accent, badge, title, subtitle, true)
}

fn draw_dialog_header_inner(
    ui: &mut Ui,
    palette: ThemePalette,
    accent: DialogAccent,
    badge: &str,
    title: &str,
    subtitle: Option<&str>,
    closable: bool,
) -> bool {
    let accent_col = accent.color(palette);
    let mut close_clicked = false;
    let resp = egui::Frame::NONE
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin {
            left: 13,
            right: if closable { 8 } else { 12 },
            top: 8,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    egui::Frame::NONE
                        .fill(accent_col.gamma_multiply(0.16))
                        .stroke(Stroke::new(1.0, accent_col.gamma_multiply(0.45)))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(badge.to_ascii_uppercase())
                                    .monospace()
                                    .strong()
                                    .size(9.5)
                                    .color(accent_col),
                            );
                        });
                    ui.label(
                        RichText::new(title)
                            .strong()
                            .size(13.0)
                            .color(palette.text_primary),
                    );
                    if closable {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let close_btn = egui::Button::new(
                                RichText::new("✕")
                                    .size(12.5)
                                    .color(palette.rung_text_dim),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(4))
                            .min_size(egui::vec2(24.0, 24.0));
                            if ui
                                .add(close_btn)
                                .on_hover_text("Close (Esc)")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    }
                });
                if let Some(sub) = subtitle {
                    ui.label(
                        RichText::new(sub)
                            .size(10.5)
                            .color(palette.rung_text_dim),
                    );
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
    close_clicked
}

/// Framed full-width segmented tab bar for multi-tab dialogs.
/// Each tab entry is `(tab_id, label, optional_text_color_override)`.
/// Returns `true` if the active tab changed.
pub fn segmented_tabs(
    ui: &mut Ui,
    palette: ThemePalette,
    tabs: &[(u8, &str, Option<Color32>)],
    active: &mut u8,
) -> bool {
    if tabs.is_empty() {
        return false;
    }
    let mut changed = false;
    egui::Frame::NONE
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(4, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.columns(tabs.len(), |cols| {
                for (col_idx, &(tab_id, label, color_override)) in tabs.iter().enumerate() {
                    let selected = *active == tab_id;
                    let text_col = color_override.unwrap_or(if selected {
                        palette.text_primary
                    } else {
                        palette.rung_text_dim
                    });
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .strong()
                            .size(11.0)
                            .color(text_col),
                    )
                    .fill(if selected {
                        palette.tab_selected_bg
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        Stroke::new(1.1, palette.accent_heading)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(4))
                    .min_size(egui::vec2(cols[col_idx].available_width(), 26.0));
                    if cols[col_idx].add(btn).clicked() && !selected {
                        *active = tab_id;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Recessed industrial section card with optional crisp heading.
pub fn dialog_section_card(
    ui: &mut Ui,
    palette: ThemePalette,
    title: Option<&str>,
    add_contents: impl FnOnce(&mut Ui),
) {
    egui::Frame::NONE
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(t) = title {
                ui.label(
                    RichText::new(t)
                        .strong()
                        .size(11.0)
                        .color(palette.accent_heading),
                );
                ui.add_space(6.0);
            }
            add_contents(ui);
        });
}

/// Industrial alert/status strip with tinted fill, accent border, and 3px left accent bar.
pub fn dialog_status_banner(
    ui: &mut Ui,
    palette: ThemePalette,
    accent: DialogAccent,
    title: &str,
    detail: Option<&str>,
) {
    let accent_col = accent.color(palette);
    let resp = egui::Frame::NONE
        .fill(accent_col.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, accent_col.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin {
            left: 13,
            right: 12,
            top: 8,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .strong()
                            .size(11.5)
                            .color(accent_col),
                    )
                    .wrap(),
                );
                if let Some(d) = detail {
                    ui.add(
                        egui::Label::new(
                            RichText::new(d)
                                .monospace()
                                .size(10.5)
                                .color(palette.text_primary),
                        )
                        .wrap(),
                    );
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
}

/// Primary industrial CTA button with semantic accent fill.
pub fn primary_button(
    label: &str,
    palette: ThemePalette,
    accent: DialogAccent,
    min_w: f32,
) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.to_owned())
            .strong()
            .size(11.5)
            .color(Color32::WHITE),
    )
    .fill(accent.button_fill(palette))
    .stroke(Stroke::new(1.0, accent.color(palette)))
    .corner_radius(CornerRadius::same(4))
    .min_size(egui::vec2(min_w, 30.0))
}

/// Secondary neutral industrial button.
pub fn secondary_button(
    label: &str,
    palette: ThemePalette,
    min_w: f32,
) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.to_owned())
            .size(11.5)
            .color(palette.text_primary),
    )
    .fill(palette.card_bg)
    .stroke(Stroke::new(1.0, palette.card_border))
    .corner_radius(CornerRadius::same(4))
    .min_size(egui::vec2(min_w, 30.0))
}

/// Destructive outline button (e.g., Delete, Don't Save).
pub fn danger_outline_button(
    label: &str,
    palette: ThemePalette,
    min_w: f32,
) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.to_owned())
            .strong()
            .size(11.5)
            .color(palette.accent_danger),
    )
    .fill(palette.accent_danger.gamma_multiply(0.10))
    .stroke(Stroke::new(1.0, palette.accent_danger.gamma_multiply(0.55)))
    .corner_radius(CornerRadius::same(4))
    .min_size(egui::vec2(min_w, 30.0))
}

/// Full-screen modal dimming backdrop shield.
pub fn draw_modal_backdrop(ctx: &egui::Context, palette: ThemePalette) {
    let screen_rect = ctx.content_rect();
    let dim_color = if palette.is_light() {
        Color32::from_black_alpha(110)
    } else {
        Color32::from_rgba_unmultiplied(8, 11, 16, 165)
    };
    egui::Area::new(egui::Id::unique("app_modal_backdrop_shield"))
        .order(egui::Order::Middle)
        .fixed_pos(screen_rect.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (_, painter) = ui.allocate_painter(screen_rect.size(), Sense::click_and_drag());
            painter.rect_filled(screen_rect, 0.0, dim_color);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::AppTheme;

    fn linearize(c: u8) -> f64 {
        let s = f64::from(c) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let lum = |c: Color32| {
            0.2126 * linearize(c.r()) + 0.7152 * linearize(c.g()) + 0.0722 * linearize(c.b())
        };
        let (la, lb) = (lum(a), lum(b));
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn primary_cta_buttons_meet_wcag_aa_contrast() {
        let accents = [
            DialogAccent::Blue,
            DialogAccent::Orange,
            DialogAccent::Green,
            DialogAccent::Red,
        ];
        for theme in AppTheme::ALL {
            let palette = theme.palette();
            for accent in accents {
                let bg = accent.button_fill(palette);
                let ratio = contrast_ratio(Color32::WHITE, bg);
                assert!(
                    ratio >= 4.5,
                    "Theme {:?} CTA {:?} white-on-fill contrast {:.2} < 4.5 WCAG AA",
                    theme,
                    accent,
                    ratio
                );
            }
        }
    }
}
