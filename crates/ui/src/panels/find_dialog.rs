//! Find / Replace window (Ctrl+F, F3 / Shift+F3).
//!
//! Searches element `name / symbol / comment / target_reg / fb.in1 / fb.in2`
//! via [`Document::find_text`](fxladder_core::Document::find_text) and supports
//! program-wide Replace All (single undo step).

use egui::{RichText, Window};
use fxladder_core::document::{FindHit, FindOptions};

use crate::app::{CanvasApp, WorkMode};
use crate::panels::dialog_style::{self, DialogAccent};

/// UI state of the Find window.
#[derive(Debug, Default)]
pub struct FindState {
    /// Window visible.
    pub open: bool,
    /// Text to find.
    pub query: String,
    /// Replacement text for Replace All.
    pub replace: String,
    /// Match case / Whole word.
    pub opts: FindOptions,
    /// Latest results (refreshed on input changes and throttled while open).
    pub results: Vec<FindHit>,
    /// Index into `results` of the current hit.
    pub cursor: Option<usize>,
    /// Focus the query field on the next frame.
    pub request_focus: bool,
    /// Feedback line (e.g. "Replaced 3 occurrence(s)").
    pub status: String,
    last_query: String,
    last_opts: FindOptions,
    last_refresh_time: f64,
}

impl FindState {
    /// Re-run the search against the current document.
    pub fn refresh(&mut self, doc: &fxladder_core::Document) {
        self.results = doc.find_text(&self.query, self.opts);
        self.last_query = self.query.clone();
        self.last_opts = self.opts;
        if let Some(c) = self.cursor {
            if c >= self.results.len() {
                self.cursor = if self.results.is_empty() { None } else { Some(self.results.len() - 1) };
            }
        }
    }

    fn refresh_if_needed(&mut self, doc: &fxladder_core::Document, now: f64) {
        let query_or_opts_changed =
            self.query != self.last_query || self.opts != self.last_opts;
        let periodic_due = (now - self.last_refresh_time).abs() >= 0.25;
        if self.request_focus || query_or_opts_changed || periodic_due {
            self.refresh(doc);
            self.last_refresh_time = now;
        }
    }

    /// Step the cursor by `delta` (wrapping). Returns the new index.
    pub fn step(&mut self, delta: isize) -> Option<usize> {
        let n = self.results.len();
        if n == 0 {
            self.cursor = None;
            return None;
        }
        let next = match self.cursor {
            None if delta >= 0 => 0,
            None => n - 1,
            Some(c) => (c as isize + delta).rem_euclid(n as isize) as usize,
        };
        self.cursor = Some(next);
        Some(next)
    }
}

/// Render the floating Find window (non-modal).
pub fn render(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.find.open {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.find.open = false;
        return;
    }
    let now = ctx.input(|i| i.time);
    app.find.refresh_if_needed(&app.doc, now);

    let palette = app.theme.palette();
    let is_edit_mode = app.work_mode == WorkMode::Edit;
    let mut open = app.find.open;
    let mut goto: Option<usize> = None;
    let mut do_replace = false;
    let mut step: Option<isize> = None;

    Window::new("Find / Replace")
        .open(&mut open)
        .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Blue))
        .default_size([540.0, 380.0])
        .min_width(460.0)
        .collapsible(false)
        .resizable(true)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            ui.label(
                RichText::new("Search across addresses, symbols, and network comments")
                    .size(10.5)
                    .color(palette.rung_text_dim),
            );

            let st = &mut app.find;

            // Search / Replace inputs + options + action buttons card
            dialog_style::dialog_section_card(ui, palette, None, |ui| {
                egui::Grid::new("find_grid")
                    .num_columns(2)
                    .min_col_width(58.0)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Find:")
                                .size(11.5)
                                .color(palette.rung_text_dim),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut st.query)
                                .hint_text("variable / address / symbol / comment")
                                .desired_width(ui.available_width()),
                        );
                        if st.request_focus {
                            resp.request_focus();
                            st.request_focus = false;
                        }
                        if resp.changed() {
                            st.cursor = None;
                            st.status.clear();
                        }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            step = Some(if ui.input(|i| i.modifiers.shift) { -1 } else { 1 });
                            resp.request_focus();
                        }
                        ui.end_row();

                        ui.label(
                            RichText::new("Replace:")
                                .size(11.5)
                                .color(palette.rung_text_dim),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut st.replace)
                                .hint_text("replacement text")
                                .desired_width(ui.available_width()),
                        );
                        ui.end_row();
                    });

                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.checkbox(&mut st.opts.match_case, "Match case");
                    ui.checkbox(&mut st.opts.whole_word, "Whole word");

                    // Subtle match summary / status badge
                    let badge_text = if !st.status.is_empty() {
                        Some((st.status.clone(), palette.accent_ok))
                    } else if st.query.is_empty() {
                        None
                    } else if st.results.is_empty() {
                        Some(("No matches".to_string(), palette.accent_warn))
                    } else if let Some(c) = st.cursor {
                        Some((format!("{} / {}", c + 1, st.results.len()), palette.text_primary))
                    } else {
                        Some((format!("{} found", st.results.len()), palette.rung_text_dim))
                    };

                    if let Some((text, color)) = badge_text {
                        egui::Frame::NONE
                            .fill(palette.card_bg)
                            .stroke(egui::Stroke::new(1.0, palette.card_border))
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new(text).size(10.5).strong().color(color));
                            });
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_replace =
                            is_edit_mode && !st.query.is_empty() && !st.results.is_empty();
                        let replace_btn = egui::Button::new("Replace All")
                            .corner_radius(egui::CornerRadius::same(4));
                        let replace_resp = ui.add_enabled(can_replace, replace_btn);
                        if !is_edit_mode {
                            replace_resp
                                .on_disabled_hover_text("Switch to Edit Mode to replace text");
                        } else if replace_resp.clicked() {
                            do_replace = true;
                        }

                        let next_btn = egui::Button::new("Next >")
                            .corner_radius(egui::CornerRadius::same(4));
                        if ui
                            .add_enabled(!st.results.is_empty(), next_btn)
                            .on_hover_text("Next match [F3]")
                            .clicked()
                        {
                            step = Some(1);
                        }

                        let prev_btn = egui::Button::new("< Prev")
                            .corner_radius(egui::CornerRadius::same(4));
                        if ui
                            .add_enabled(!st.results.is_empty(), prev_btn)
                            .on_hover_text("Previous match [Shift+F3]")
                            .clicked()
                        {
                            step = Some(-1);
                        }
                    });
                });
            });

            // Scrollable striped results table card (with clean empty / no-match states)
            dialog_style::dialog_section_card(ui, palette, None, |ui| {
                if st.query.trim().is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(28.0);
                        ui.label(
                            RichText::new("Type a device address, symbol, or comment to search")
                                .size(11.5)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(
                            RichText::new("Examples: X0, Y0, MOTOR_RUN, T0, D100")
                                .monospace()
                                .size(10.5)
                                .color(palette.rung_text_dim.gamma_multiply(0.75)),
                        );
                        ui.add_space(28.0);
                    });
                } else if st.results.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(28.0);
                        ui.label(
                            RichText::new(format!("No matching elements found for \"{}\"", st.query))
                                .size(11.5)
                                .strong()
                                .color(palette.accent_warn),
                        );
                        ui.label(
                            RichText::new("Try relaxing Match case / Whole word or check the address spelling.")
                                .size(10.5)
                                .color(palette.rung_text_dim),
                        );
                        ui.add_space(28.0);
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("find_results")
                                .num_columns(4)
                                .striped(true)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Network #")
                                            .size(11.0)
                                            .strong()
                                            .color(palette.rung_text_dim),
                                    );
                                    ui.label(
                                        RichText::new("Type")
                                            .size(11.0)
                                            .strong()
                                            .color(palette.rung_text_dim),
                                    );
                                    ui.label(
                                        RichText::new("Field")
                                            .size(11.0)
                                            .strong()
                                            .color(palette.rung_text_dim),
                                    );
                                    ui.label(
                                        RichText::new("Text")
                                            .size(11.0)
                                            .strong()
                                            .color(palette.rung_text_dim),
                                    );
                                    ui.end_row();
                                    for (i, hit) in st.results.iter().enumerate() {
                                        let selected = st.cursor == Some(i);
                                        if ui
                                            .selectable_label(
                                                selected,
                                                format!("{:02}", hit.rung_idx + 1),
                                            )
                                            .clicked()
                                        {
                                            goto = Some(i);
                                        }
                                        ui.label(hit.element_type.display_name());
                                        ui.label(hit.field.label());
                                        if ui
                                            .selectable_label(
                                                selected,
                                                RichText::new(&hit.text).monospace(),
                                            )
                                            .clicked()
                                        {
                                            goto = Some(i);
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
        });

    app.find.open = open;

    if do_replace {
        let n = app.doc.replace_all(&app.find.query, &app.find.replace, app.find.opts);
        app.find.status = format!("Replaced {} occurrence(s)", n);
        app.find.cursor = None;
        app.find.refresh(&app.doc);
    }
    if let Some(d) = step {
        app.find_step(d);
    } else if let Some(i) = goto {
        app.find.cursor = Some(i);
        app.goto_find_result(i);
    }
}
