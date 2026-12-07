//! Modern About Dialog for FXLadder Studio.
//!
//! Renders a frameless, theme-aware modal with an edge-to-edge hero header,
//! structured 2-column specification cards, quick links with one-click system
//! info copy, and a footer bar with update check and close actions.

use egui::{Color32, CornerRadius, Margin, RichText, Shadow, Stroke, Ui, Window};

use crate::app::CanvasApp;
use crate::panels::dialog_style::{self, DialogAccent};
use crate::theme::ThemePalette;

const WEBSITE_URL: &str = "https://pksofttech.github.io/FXLadder_Stdio/";
const GITHUB_URL: &str = "https://github.com/pksofttech/FXLadder_Stdio";
const RELEASES_URL: &str = "https://github.com/pksofttech/FXLadder_Stdio/releases";

fn build_profile_label() -> &'static str {
    #[cfg(debug_assertions)]
    {
        "Debug"
    }
    #[cfg(not(debug_assertions))]
    {
        "Release"
    }
}

/// Builds a clean multi-line diagnostic summary suitable for issue reports or support.
pub fn build_system_info_text(theme_label: &str) -> String {
    format!(
        "FXLadder Studio v{} ({})\nTarget: Mitsubishi FX1N / FX3U (38400 7E1)\nPlatform: {} ({})\nTheme: {}",
        env!("CARGO_PKG_VERSION"),
        build_profile_label(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        theme_label,
    )
}

fn draw_horizontal_divider(ui: &mut Ui, color: Color32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
}

fn draw_spec_card(ui: &mut Ui, palette: ThemePalette, heading: &str, rows: &[(&str, String)]) {
    egui::Frame::NONE
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(
                    RichText::new(heading)
                        .monospace()
                        .strong()
                        .size(9.5)
                        .color(palette.accent_heading),
                );
                for (label, value) in rows {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(*label)
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(value.as_str())
                                    .size(11.0)
                                    .strong()
                                    .color(palette.text_primary),
                            );
                        });
                    });
                }
            });
        });
}

fn capability_pills(is_light: bool) -> [(&'static str, Color32); 5] {
    if is_light {
        [
            ("FX1N / FX3U", Color32::from_rgb(5, 122, 85)),
            ("IEC 61131-3", Color32::from_rgb(3, 105, 161)),
            ("Simulator", Color32::from_rgb(29, 78, 216)),
            ("Modbus TCP", Color32::from_rgb(126, 34, 206)),
            ("Rust", Color32::from_rgb(194, 65, 12)),
        ]
    } else {
        [
            ("FX1N / FX3U", Color32::from_rgb(52, 211, 153)),
            ("IEC 61131-3", Color32::from_rgb(56, 189, 248)),
            ("Simulator", Color32::from_rgb(96, 165, 250)),
            ("Modbus TCP", Color32::from_rgb(192, 132, 252)),
            ("Rust", Color32::from_rgb(251, 146, 60)),
        ]
    }
}

/// Renders the modern frameless About FXLadder Studio modal dialog.
pub fn render_about_dialog(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.show_about {
        return;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.show_about = false;
        return;
    }

    let palette = app.theme.palette();
    let is_light = palette.is_light();
    let shadow_alpha = if is_light { 65 } else { 165 };

    let frame = egui::Frame::NONE
        .fill(palette.card_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(0))
        .shadow(Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 2,
            color: Color32::from_black_alpha(shadow_alpha),
        });

    let mut close_about = false;
    let mut open_updater = false;

    Window::new("about_fxladder_studio_window")
        .title_bar(false)
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .min_width(500.0)
        .max_width(500.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(500.0);
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

            // --- Section A: Edge-to-Edge Hero Header ---
            let header_fill = if is_light {
                Color32::from_rgb(240, 246, 255)
            } else {
                palette.pill_bg
            };

            egui::Frame::NONE
                .fill(header_fill)
                .corner_radius(CornerRadius {
                    nw: 12,
                    ne: 12,
                    sw: 0,
                    se: 0,
                })
                .inner_margin(Margin::symmetric(20, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = egui::vec2(10.0, 6.0);

                    // Soft ambient accent glow behind the logo icon.
                    let logo_center = ui.cursor().min + egui::vec2(38.0, 38.0);
                    ui.painter().circle_filled(
                        logo_center,
                        42.0,
                        palette.accent_heading.gamma_multiply(0.14),
                    );

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;

                        // Squircle logo container
                        egui::Frame::NONE
                            .fill(palette.card_bg)
                            .stroke(Stroke::new(1.0, palette.accent_heading.gamma_multiply(0.35)))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                let logo_tex = app.about_logo_texture.get_or_insert_with(|| {
                                    let img = image::load_from_memory(include_bytes!(
                                        "../../../../assets/fxladder-studio_128.png"
                                    ))
                                    .expect("logo");
                                    let rgba = img.to_rgba8();
                                    let (w, h) = rgba.dimensions();
                                    let color_image = egui::ColorImage::from_rgba_unmultiplied(
                                        [w as usize, h as usize],
                                        rgba.as_raw(),
                                    );
                                    ctx.load_texture(
                                        "fxladder_studio_about_logo",
                                        color_image,
                                        Default::default(),
                                    )
                                });
                                ui.add(
                                    egui::Image::new(&*logo_tex)
                                        .fit_to_exact_size(egui::vec2(64.0, 64.0)),
                                );
                            });

                        // Title, badges, close button, tagline, capability pills
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 4.0;

                            // Row 1: App title + version pill + build pill + close button
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(
                                    RichText::new("FXLadder Studio")
                                        .size(21.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );

                                egui::Frame::NONE
                                    .fill(palette.accent_heading.gamma_multiply(0.15))
                                    .stroke(Stroke::new(
                                        1.0,
                                        palette.accent_heading.gamma_multiply(0.45),
                                    ))
                                    .corner_radius(CornerRadius::same(99))
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "v{}",
                                                env!("CARGO_PKG_VERSION")
                                            ))
                                            .monospace()
                                            .strong()
                                            .size(10.5)
                                            .color(palette.accent_heading),
                                        );
                                    });

                                egui::Frame::NONE
                                    .fill(palette.card_bg)
                                    .stroke(Stroke::new(1.0, palette.card_border))
                                    .corner_radius(CornerRadius::same(99))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(
                                                build_profile_label().to_ascii_uppercase(),
                                            )
                                            .monospace()
                                            .size(9.5)
                                            .color(palette.rung_text_dim),
                                        );
                                    });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let close_btn = egui::Button::new(
                                            RichText::new("✕")
                                                .size(13.0)
                                                .color(palette.rung_text_dim),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(egui::vec2(26.0, 26.0));
                                        if ui
                                            .add(close_btn)
                                            .on_hover_text("Close (Esc)")
                                            .clicked()
                                        {
                                            close_about = true;
                                        }
                                    },
                                );
                            });

                            // Row 2: Tagline
                            ui.label(
                                RichText::new(
                                    "Fast Ladder Logic IDE & Simulator for FX-Series PLC",
                                )
                                .size(12.0)
                                .color(palette.rung_text_dim),
                            );

                            ui.add_space(6.0);

                            // Row 3: Capability pills
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                                let bg_alpha = if is_light { 0.11 } else { 0.15 };
                                let border_alpha = if is_light { 0.32 } else { 0.38 };
                                for (tag_text, tag_color) in capability_pills(is_light) {
                                    egui::Frame::NONE
                                        .fill(tag_color.gamma_multiply(bg_alpha))
                                        .stroke(Stroke::new(
                                            1.0,
                                            tag_color.gamma_multiply(border_alpha),
                                        ))
                                        .corner_radius(CornerRadius::same(99))
                                        .inner_margin(Margin::symmetric(8, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(tag_text)
                                                    .size(10.0)
                                                    .strong()
                                                    .color(tag_color),
                                            );
                                        });
                                }
                            });
                        });
                    });
                });

            draw_horizontal_divider(ui, palette.card_border);

            // --- Section B: Body Content ---
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = egui::vec2(10.0, 0.0);

                    // 2-Column Spec Cards
                    let engine_rows = [
                        ("Target", "Mitsubishi FX1N / FX3U".to_string()),
                        ("Link", "USB-CDC (38400 7E1)".to_string()),
                        ("Fieldbus", "Modbus TCP / RTU".to_string()),
                    ];
                    let env_rows = [
                        (
                            "Platform",
                            format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH),
                        ),
                        ("Theme", app.theme.label().to_string()),
                        ("License", "MIT / Apache-2.0".to_string()),
                    ];

                    ui.columns(2, |cols| {
                        cols[0].spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        cols[1].spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        draw_spec_card(&mut cols[0], palette, "ENGINE & PROTOCOL", &engine_rows);
                        draw_spec_card(&mut cols[1], palette, "ENVIRONMENT", &env_rows);
                    });

                    ui.add_space(12.0);

                    // Quick Links & Copy System Info Bar
                    egui::Frame::NONE
                        .fill(palette.pill_bg)
                        .stroke(Stroke::new(1.0, palette.card_border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;

                                ui.hyperlink_to(
                                    RichText::new("Website")
                                        .size(11.0)
                                        .strong()
                                        .color(palette.accent_heading),
                                    WEBSITE_URL,
                                );
                                ui.label(
                                    RichText::new("·")
                                        .size(11.0)
                                        .color(palette.rung_text_dim),
                                );
                                ui.hyperlink_to(
                                    RichText::new("GitHub")
                                        .size(11.0)
                                        .strong()
                                        .color(palette.accent_heading),
                                    GITHUB_URL,
                                );
                                ui.label(
                                    RichText::new("·")
                                        .size(11.0)
                                        .color(palette.rung_text_dim),
                                );
                                ui.hyperlink_to(
                                    RichText::new("Releases")
                                        .size(11.0)
                                        .strong()
                                        .color(palette.accent_heading),
                                    RELEASES_URL,
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let now = ctx.input(|i| i.time);
                                        let recently_copied = app
                                            .about_copied_at
                                            .map(|t| (now - t) < 2.0)
                                            .unwrap_or(false);

                                        if recently_copied {
                                            ctx.request_repaint_after(
                                                std::time::Duration::from_millis(250),
                                            );
                                        }

                                        let (btn_text, btn_color, btn_stroke) = if recently_copied {
                                            (
                                                "Copied!",
                                                palette.accent_ok,
                                                Stroke::new(
                                                    1.0,
                                                    palette.accent_ok.gamma_multiply(0.55),
                                                ),
                                            )
                                        } else {
                                            (
                                                "Copy System Info",
                                                palette.text_primary,
                                                Stroke::new(1.0, palette.card_border),
                                            )
                                        };

                                        let copy_btn = egui::Button::new(
                                            RichText::new(btn_text)
                                                .size(10.5)
                                                .strong()
                                                .color(btn_color),
                                        )
                                        .fill(palette.card_bg)
                                        .stroke(btn_stroke)
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(egui::vec2(108.0, 24.0));

                                        if ui.add(copy_btn).clicked() {
                                            ctx.copy_text(build_system_info_text(
                                                app.theme.label(),
                                            ));
                                            app.about_copied_at = Some(now);
                                        }
                                    },
                                );
                            });
                        });
                });

            // --- Section C: Modern Footer Bar ---
            draw_horizontal_divider(ui, palette.card_border);

            egui::Frame::NONE
                .inner_margin(Margin::symmetric(20, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("© PksofttecH · pksofttech.org")
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui
                                .add(dialog_style::primary_button(
                                    "Close",
                                    palette,
                                    DialogAccent::Blue,
                                    84.0,
                                ))
                                .clicked()
                            {
                                close_about = true;
                            }
                            if ui
                                .add(dialog_style::secondary_button(
                                    "Check for Updates",
                                    palette,
                                    132.0,
                                ))
                                .clicked()
                            {
                                open_updater = true;
                            }
                        });
                    });
                });
        });

    if open_updater {
        app.show_about = false;
        app.updater.show_window = true;
        if matches!(app.updater.status, crate::updater::UpdateStatus::Idle) {
            app.updater.check_for_updates(ctx.clone());
        }
    } else if close_about {
        app.show_about = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::AppTheme;

    #[test]
    fn test_build_system_info_text_contains_expected_fields() {
        let info = build_system_info_text("Industrial Dark");
        let lines: Vec<&str> = info.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains(&format!("FXLadder Studio v{}", env!("CARGO_PKG_VERSION"))));
        assert!(lines[0].contains(build_profile_label()));
        assert_eq!(lines[1], "Target: Mitsubishi FX1N / FX3U (38400 7E1)");
        assert_eq!(
            lines[2],
            format!(
                "Platform: {} ({})",
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        );
        assert_eq!(lines[3], "Theme: Industrial Dark");
    }

    #[test]
    fn test_render_about_dialog_all_themes_smoke() {
        let mut app = CanvasApp::default();
        app.show_about = true;

        for theme in AppTheme::ALL {
            app.theme = theme;
            let ctx = egui::Context::default();
            theme.apply_visuals(&ctx);

            let mut raw_input = egui::RawInput::default();
            raw_input.screen_rect = Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1024.0, 768.0),
            ));

            let mut output = ctx.run_ui(raw_input, |ui| {
                render_about_dialog(ui.ctx(), &mut app);
            });
            output.textures_delta.clear();

            assert!(app.show_about, "Dialog should remain open for {:?}", theme);
            assert!(
                app.about_logo_texture.is_some(),
                "Logo texture should be loaded for {:?}",
                theme
            );
        }
    }
}
