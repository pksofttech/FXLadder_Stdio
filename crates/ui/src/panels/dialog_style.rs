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
            DialogAccent::Blue => Color32::from_rgb(2, 132, 199),
            DialogAccent::Orange => Color32::from_rgb(234, 88, 12),
            DialogAccent::Green => Color32::from_rgb(21, 128, 61),
            DialogAccent::Red => Color32::from_rgb(185, 28, 28),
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
    let accent_col = accent.color(palette);
    let resp = egui::Frame::NONE
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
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
