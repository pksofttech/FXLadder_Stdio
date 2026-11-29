use std::collections::VecDeque;

use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Vec2, Window,
};
use fxladder_core::{LadderProgram, PlcSimulator};

use crate::app::CanvasApp;

/// High-contrast 8-color oscilloscope palette for waveform channels.
const CHANNEL_PALETTE: [Color32; 8] = [
    Color32::from_rgb(56, 189, 248),  // Sky Cyan
    Color32::from_rgb(74, 222, 128),  // Emerald Green
    Color32::from_rgb(251, 191, 36),  // Amber Yellow
    Color32::from_rgb(248, 113, 113), // Coral Red
    Color32::from_rgb(192, 132, 252), // Violet Purple
    Color32::from_rgb(251, 146, 60),  // Orange
    Color32::from_rgb(45, 212, 191),  // Teal
    Color32::from_rgb(244, 114, 182), // Pink
];

/// A single monitored PLC signal channel in the Timing Chart.
#[derive(Debug, Clone)]
pub struct TimingChannel {
    pub address: String,
    pub is_word: bool,
    pub color: Color32,
    pub samples: VecDeque<(f64, i32)>,
}

/// State for the Live Timing Chart / Signal Waveform Monitor window.
#[derive(Debug, Clone)]
pub struct TimingChartState {
    pub open: bool,
    pub recording: bool,
    pub paused: bool,
    pub max_samples: usize,
    pub time_window_secs: f64,
    pub elapsed_secs: f64,
    pub new_addr_input: String,
    pub channels: Vec<TimingChannel>,
    next_color_idx: usize,
    last_hover_time: Option<f64>,
}

impl Default for TimingChartState {
    fn default() -> Self {
        Self {
            open: false,
            recording: true,
            paused: false,
            max_samples: 1200,
            time_window_secs: 10.0,
            elapsed_secs: 0.0,
            new_addr_input: String::new(),
            channels: Vec::new(),
            next_color_idx: 0,
            last_hover_time: None,
        }
    }
}

impl TimingChartState {
    /// Canonicalize and add a channel (deduplicated). Detects word devices (`D`, `T`, `C`).
    pub fn add_channel(&mut self, raw_addr: &str) {
        let trimmed = raw_addr.trim();
        if trimmed.is_empty() {
            return;
        }
        let canon = LadderProgram::canonical_address(trimmed);
        if canon.is_empty() {
            return;
        }
        if self
            .channels
            .iter()
            .any(|ch| ch.address.eq_ignore_ascii_case(&canon))
        {
            return;
        }
        let is_word = matches!(canon.as_bytes().first(), Some(b'D' | b'T' | b'C'));
        let color = CHANNEL_PALETTE[self.next_color_idx % CHANNEL_PALETTE.len()];
        self.next_color_idx = self.next_color_idx.wrapping_add(1);

        self.channels.push(TimingChannel {
            address: canon,
            is_word,
            color,
            samples: VecDeque::new(),
        });
    }

    /// Remove a channel by index.
    pub fn remove_channel(&mut self, idx: usize) {
        if idx < self.channels.len() {
            self.channels.remove(idx);
        }
    }

    /// Clear all recorded samples and reset the elapsed clock to `0.0`.
    pub fn clear_samples(&mut self) {
        for ch in &mut self.channels {
            ch.samples.clear();
        }
        self.elapsed_secs = 0.0;
        self.last_hover_time = None;
    }

    /// Import addresses from the Watch Table into the Timing Chart.
    pub fn import_from_watch_rows(&mut self, addrs: &[String]) {
        for addr in addrs {
            self.add_channel(addr);
        }
    }

    /// Sample all active channels from `sim`, advancing `elapsed_secs` by `dt_secs`.
    pub fn sample_from_simulator(&mut self, sim: &PlcSimulator, dt_secs: f64) {
        if !self.recording || self.paused || self.channels.is_empty() {
            return;
        }
        let dt = dt_secs.max(0.001);
        self.elapsed_secs += dt;
        let t = self.elapsed_secs;
        let cap = self.max_samples.max(2);

        for ch in &mut self.channels {
            let val = if ch.is_word {
                sim.read_word(&ch.address)
            } else if sim.get_var_value(&ch.address) {
                1
            } else {
                0
            };
            ch.samples.push_back((t, val));
            while ch.samples.len() > cap {
                ch.samples.pop_front();
            }
        }
    }
}

/// Find the held sample value at timestamp `target_t` (zero-order hold).
fn value_at_time(samples: &VecDeque<(f64, i32)>, target_t: f64) -> Option<i32> {
    if samples.is_empty() {
        return None;
    }
    let mut last: Option<i32> = None;
    for &(ts, val) in samples {
        if ts <= target_t {
            last = Some(val);
        } else {
            break;
        }
    }
    last.or_else(|| samples.front().map(|&(_, v)| v))
}

pub fn render(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.timing_chart.open {
        return;
    }

    let mut open = app.timing_chart.open;
    let watch_addrs: Vec<String> = app
        .watch_rows
        .iter()
        .map(|r| r.address.clone())
        .collect();

    Window::new("Timing Chart — Live Signal Waveform")
        .open(&mut open)
        .default_size([760.0, 440.0])
        .min_size([520.0, 260.0])
        .resizable(true)
        .collapsible(true)
        .show(ctx, |ui| {
            // --- TOP TOOLBAR ---
            ui.horizontal_wrapped(|ui| {
                let is_active = app.timing_chart.recording && !app.timing_chart.paused;
                let rec_label = if is_active { "⏸ Pause" } else { "● Record" };
                let rec_color = if is_active {
                    Color32::from_rgb(239, 68, 68)
                } else {
                    Color32::from_rgb(34, 197, 94)
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(rec_label).strong().color(Color32::WHITE))
                            .fill(rec_color),
                    )
                    .clicked()
                {
                    if is_active {
                        app.timing_chart.paused = true;
                    } else {
                        app.timing_chart.recording = true;
                        app.timing_chart.paused = false;
                    }
                }

                if ui.button("Clear").clicked() {
                    app.timing_chart.clear_samples();
                }

                if ui
                    .button("Sync Watch")
                    .on_hover_text("Import all addresses from the Watch Table")
                    .clicked()
                {
                    app.timing_chart.import_from_watch_rows(&watch_addrs);
                }

                ui.separator();
                ui.label(RichText::new("Window:").weak());
                for &(lbl, secs) in &[("5s", 5.0), ("10s", 10.0), ("30s", 30.0), ("60s", 60.0)] {
                    let selected = (app.timing_chart.time_window_secs - secs).abs() < 0.01;
                    if ui.selectable_label(selected, lbl).clicked() {
                        app.timing_chart.time_window_secs = secs;
                    }
                }

                ui.separator();
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.timing_chart.new_addr_input)
                        .desired_width(84.0)
                        .hint_text("X0, Y0, D0..."),
                );
                let enter_pressed =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("+ Add").clicked() || enter_pressed {
                    let addr = app.timing_chart.new_addr_input.clone();
                    app.timing_chart.add_channel(&addr);
                    app.timing_chart.new_addr_input.clear();
                }
            });

            // Status strip
            ui.horizontal(|ui| {
                let status_txt = if !app.timing_chart.recording || app.timing_chart.paused {
                    "PAUSED"
                } else {
                    "RECORDING"
                };
                let status_col = if !app.timing_chart.recording || app.timing_chart.paused {
                    Color32::from_rgb(234, 179, 8)
                } else {
                    Color32::from_rgb(34, 197, 94)
                };
                ui.label(RichText::new(status_txt).strong().size(11.0).color(status_col));
                ui.label(
                    RichText::new(format!(
                        "t = {:.2}s  |  {} channel(s)",
                        app.timing_chart.elapsed_secs,
                        app.timing_chart.channels.len()
                    ))
                    .weak()
                    .size(11.0),
                );
                if let Some(ht) = app.timing_chart.last_hover_time {
                    ui.separator();
                    ui.label(
                        RichText::new(format!("Cursor: {:.2}s", ht))
                            .strong()
                            .size(11.0)
                            .color(Color32::from_rgb(96, 165, 250)),
                    );
                }
            });

            ui.separator();

            if app.timing_chart.channels.is_empty() {
                ui.add_space(28.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No signal channels added yet.")
                            .size(14.0)
                            .weak(),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Enter a PLC address above (e.g. X0, Y0, M0, T0, C0, D0) or click \"Sync Watch\".",
                        )
                        .weak(),
                    );
                });
                return;
            }

            let t_end = app.timing_chart.elapsed_secs.max(app.timing_chart.time_window_secs);
            let t_start = (t_end - app.timing_chart.time_window_secs).max(0.0);
            let t_span = (t_end - t_start).max(0.001);

            let prev_hover_time = app.timing_chart.last_hover_time;
            let mut next_hover_time: Option<f64> = None;
            let mut remove_idx: Option<usize> = None;

            let is_dark = ui.visuals().dark_mode;
            let plot_bg = if is_dark {
                Color32::from_rgb(17, 22, 29)
            } else {
                Color32::from_rgb(245, 248, 252)
            };
            let grid_col = if is_dark {
                Color32::from_rgba_unmultiplied(148, 163, 184, 34)
            } else {
                Color32::from_rgba_unmultiplied(100, 116, 139, 45)
            };
            let border_col = if is_dark {
                Color32::from_rgb(45, 55, 72)
            } else {
                Color32::from_rgb(203, 213, 225)
            };
            let label_col = if is_dark {
                Color32::from_rgb(148, 163, 184)
            } else {
                Color32::from_rgb(71, 85, 105)
            };

            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let lane_height = 64.0;
                    let gutter_width = 114.0;

                    for idx in 0..app.timing_chart.channels.len() {
                        let ch = &app.timing_chart.channels[idx];
                        let current_val = ch.samples.back().map(|&(_, v)| v);
                        let hovered_val = prev_hover_time
                            .and_then(|ht| value_at_time(&ch.samples, ht));
                        let display_val = hovered_val.or(current_val);

                        ui.horizontal(|ui| {
                            // --- LEFT GUTTER ---
                            ui.allocate_ui_with_layout(
                                Vec2::new(gutter_width, lane_height),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.horizontal(|ui| {
                                        // Color dot + address
                                        let (dot_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(8.0, 8.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            dot_rect.center(),
                                            4.0,
                                            ch.color,
                                        );
                                        ui.label(
                                            RichText::new(&ch.address)
                                                .strong()
                                                .monospace()
                                                .size(12.5),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button("×")
                                                    .on_hover_text("Remove channel")
                                                    .clicked()
                                                {
                                                    remove_idx = Some(idx);
                                                }
                                            },
                                        );
                                    });

                                    ui.horizontal(|ui| {
                                        let tag = if ch.is_word { "WORD" } else { "BIT" };
                                        ui.label(
                                            RichText::new(tag)
                                                .size(9.5)
                                                .monospace()
                                                .color(label_col),
                                        );
                                        let val_str = match (ch.is_word, display_val) {
                                            (_, None) => "—".to_string(),
                                            (false, Some(v)) => {
                                                if v != 0 {
                                                    "ON".to_string()
                                                } else {
                                                    "OFF".to_string()
                                                }
                                            }
                                            (true, Some(v)) => format!("{}", v),
                                        };
                                        let val_col = match (ch.is_word, display_val) {
                                            (false, Some(v)) if v != 0 => {
                                                Color32::from_rgb(34, 197, 94)
                                            }
                                            (false, Some(_)) => label_col,
                                            _ => ch.color,
                                        };
                                        ui.label(
                                            RichText::new(val_str)
                                                .strong()
                                                .monospace()
                                                .size(11.5)
                                                .color(val_col),
                                        );
                                    });
                                },
                            );

                            // --- WAVEFORM PLOT AREA ---
                            let plot_w = ui.available_width().max(180.0);
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(plot_w, lane_height),
                                Sense::hover(),
                            );
                            let painter = ui.painter_at(rect);

                            painter.rect(
                                rect,
                                CornerRadius::same(3),
                                plot_bg,
                                Stroke::new(1.0, border_col),
                                StrokeKind::Inside,
                            );

                            // Subtle vertical time grid ticks (5 divisions)
                            let divs = 5usize;
                            for d in 1..divs {
                                let frac = d as f32 / divs as f32;
                                let gx = rect.left() + frac * rect.width();
                                painter.line_segment(
                                    [Pos2::new(gx, rect.top() + 1.0), Pos2::new(gx, rect.bottom() - 1.0)],
                                    Stroke::new(1.0, grid_col),
                                );
                            }

                            let inner_top = rect.top() + 8.0;
                            let inner_bot = rect.bottom() - 8.0;
                            let inner_h = (inner_bot - inner_top).max(4.0);

                            let time_to_x = |ts: f64| -> f32 {
                                let frac = ((ts - t_start) / t_span).clamp(0.0, 1.0) as f32;
                                rect.left() + frac * rect.width()
                            };

                            if !ch.samples.is_empty() {
                                if !ch.is_word {
                                    // Digital BIT step waveform with translucent fill under ON segments
                                    let y_high = inner_top + 2.0;
                                    let y_low = inner_bot - 2.0;
                                    let fill_col = Color32::from_rgba_unmultiplied(
                                        ch.color.r(),
                                        ch.color.g(),
                                        ch.color.b(),
                                        42,
                                    );
                                    let stroke = Stroke::new(2.0, ch.color);

                                    // Collect visible points (plus one anchor before t_start if any)
                                    let mut prev_pt: Option<(f64, i32)> = None;
                                    let mut vis: Vec<(f64, i32)> = Vec::new();
                                    for &(ts, val) in &ch.samples {
                                        if ts < t_start {
                                            prev_pt = Some((ts, val));
                                        } else {
                                            if vis.is_empty() {
                                                if let Some((_, pv)) = prev_pt {
                                                    vis.push((t_start, pv));
                                                }
                                            }
                                            vis.push((ts, val));
                                        }
                                    }
                                    if vis.is_empty() {
                                        if let Some((_, pv)) = prev_pt {
                                            vis.push((t_start, pv));
                                            vis.push((t_end, pv));
                                        }
                                    }

                                    for w in vis.windows(2) {
                                        let (t0, v0) = w[0];
                                        let (t1, v1) = w[1];
                                        let x0 = time_to_x(t0);
                                        let x1 = time_to_x(t1);
                                        let y0 = if v0 != 0 { y_high } else { y_low };
                                        let y1 = if v1 != 0 { y_high } else { y_low };

                                        if v0 != 0 && x1 > x0 {
                                            painter.rect_filled(
                                                Rect::from_min_max(
                                                    Pos2::new(x0, y_high),
                                                    Pos2::new(x1, y_low),
                                                ),
                                                0.0,
                                                fill_col,
                                            );
                                        }
                                        painter.line_segment(
                                            [Pos2::new(x0, y0), Pos2::new(x1, y0)],
                                            stroke,
                                        );
                                        if (y1 - y0).abs() > 0.5 {
                                            painter.line_segment(
                                                [Pos2::new(x1, y0), Pos2::new(x1, y1)],
                                                stroke,
                                            );
                                        }
                                    }
                                } else {
                                    // Analog / WORD polyline with auto-range and min/max annotations
                                    let mut vis: Vec<(f64, i32)> = Vec::new();
                                    let mut prev_pt: Option<(f64, i32)> = None;
                                    for &(ts, val) in &ch.samples {
                                        if ts < t_start {
                                            prev_pt = Some((ts, val));
                                        } else {
                                            if vis.is_empty() {
                                                if let Some((_, pv)) = prev_pt {
                                                    vis.push((t_start, pv));
                                                }
                                            }
                                            vis.push((ts, val));
                                        }
                                    }
                                    if vis.is_empty() {
                                        if let Some((_, pv)) = prev_pt {
                                            vis.push((t_start, pv));
                                            vis.push((t_end, pv));
                                        }
                                    }

                                    let mut min_v = i32::MAX;
                                    let mut max_v = i32::MIN;
                                    for &(_, v) in &vis {
                                        min_v = min_v.min(v);
                                        max_v = max_v.max(v);
                                    }
                                    if min_v == max_v {
                                        min_v = min_v.saturating_sub(1);
                                        max_v = max_v.saturating_add(1);
                                    }
                                    let v_span = (max_v as f64 - min_v as f64).max(1.0);

                                    let pts: Vec<Pos2> = vis
                                        .iter()
                                        .map(|&(ts, v)| {
                                            let x = time_to_x(ts);
                                            let norm = ((v as f64 - min_v as f64) / v_span) as f32;
                                            let y = inner_bot - norm * inner_h;
                                            Pos2::new(x, y)
                                        })
                                        .collect();

                                    if pts.len() >= 2 {
                                        painter.add(egui::Shape::line(
                                            pts,
                                            Stroke::new(2.0, ch.color),
                                        ));
                                    }

                                    // Min/Max annotations
                                    painter.text(
                                        Pos2::new(rect.left() + 4.0, rect.top() + 2.0),
                                        Align2::LEFT_TOP,
                                        format!("max {}", max_v),
                                        FontId::monospace(9.5),
                                        label_col,
                                    );
                                    painter.text(
                                        Pos2::new(rect.left() + 4.0, rect.bottom() - 2.0),
                                        Align2::LEFT_BOTTOM,
                                        format!("min {}", min_v),
                                        FontId::monospace(9.5),
                                        label_col,
                                    );
                                }
                            }

                            // Hover detection for shared cursor
                            if let Some(pos) = response.hover_pos() {
                                if rect.contains(pos) {
                                    let frac = ((pos.x - rect.left()) / rect.width().max(1.0))
                                        .clamp(0.0, 1.0) as f64;
                                    let ht = t_start + frac * t_span;
                                    next_hover_time = Some(ht);

                                    if let Some(sv) = value_at_time(&ch.samples, ht) {
                                        let v_fmt = if ch.is_word {
                                            format!("{}", sv)
                                        } else if sv != 0 {
                                            "1 (ON)".to_string()
                                        } else {
                                            "0 (OFF)".to_string()
                                        };
                                        response.on_hover_text(format!(
                                            "{} @ {:.2}s = {}",
                                            ch.address, ht, v_fmt
                                        ));
                                    }
                                }
                            }

                            // Draw shared vertical cursor line across all lanes
                            if let Some(ht) = next_hover_time.or(prev_hover_time) {
                                if ht >= t_start && ht <= t_end {
                                    let cx = time_to_x(ht);
                                    painter.line_segment(
                                        [
                                            Pos2::new(cx, rect.top() + 1.0),
                                            Pos2::new(cx, rect.bottom() - 1.0),
                                        ],
                                        Stroke::new(1.2, Color32::from_rgb(96, 165, 250)),
                                    );
                                }
                            }
                        });
                        ui.add_space(4.0);
                    }
                });

            app.timing_chart.last_hover_time = next_hover_time;
            if let Some(idx) = remove_idx {
                app.timing_chart.remove_channel(idx);
            }
        });

    app.timing_chart.open = open;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_channel_dedups_and_detects_word_types() {
        let mut chart = TimingChartState::default();
        chart.add_channel("x0");
        chart.add_channel("X00");
        chart.add_channel("  X0 ");
        chart.add_channel("d0");
        chart.add_channel("t0");
        chart.add_channel("c1");
        chart.add_channel("   ");

        assert_eq!(chart.channels.len(), 4);
        assert_eq!(chart.channels[0].address, "X0");
        assert!(!chart.channels[0].is_word);
        assert_eq!(chart.channels[1].address, "D0");
        assert!(chart.channels[1].is_word);
        assert_eq!(chart.channels[2].address, "T0");
        assert!(chart.channels[2].is_word);
        assert_eq!(chart.channels[3].address, "C1");
        assert!(chart.channels[3].is_word);
    }

    #[test]
    fn sample_from_simulator_records_bits_and_words() {
        let mut chart = TimingChartState::default();
        chart.add_channel("X0");
        chart.add_channel("D0");
        chart.add_channel("T0");

        let mut sim = PlcSimulator::new();
        sim.inputs.insert("X0".to_string(), true);
        sim.write_word("D0", 42);
        sim.timers.insert("T0".to_string(), (1500, false));

        chart.sample_from_simulator(&sim, 0.05);
        assert_eq!(chart.channels[0].samples.len(), 1);
        assert_eq!(chart.channels[0].samples[0].1, 1);
        assert_eq!(chart.channels[1].samples[0].1, 42);
        assert_eq!(chart.channels[2].samples[0].1, 1500);

        // When paused, sampling should be a no-op
        chart.paused = true;
        chart.sample_from_simulator(&sim, 0.05);
        assert_eq!(chart.channels[0].samples.len(), 1);
    }

    #[test]
    fn sample_ring_buffer_respects_max_samples_cap() {
        let mut chart = TimingChartState::default();
        chart.max_samples = 5;
        chart.add_channel("D0");

        let mut sim = PlcSimulator::new();
        for i in 0..12 {
            sim.write_word("D0", i);
            chart.sample_from_simulator(&sim, 0.1);
        }

        assert_eq!(chart.channels[0].samples.len(), 5);
        let values: Vec<i32> = chart.channels[0].samples.iter().map(|&(_, v)| v).collect();
        assert_eq!(values, vec![7, 8, 9, 10, 11]);

        chart.clear_samples();
        assert!(chart.channels[0].samples.is_empty());
        assert_eq!(chart.elapsed_secs, 0.0);
    }

    #[test]
    fn import_from_watch_rows_adds_unique_channels() {
        let mut chart = TimingChartState::default();
        let watch = vec!["X0".into(), "Y0".into(), "x0".into(), "D0".into()];
        chart.import_from_watch_rows(&watch);
        assert_eq!(chart.channels.len(), 3);
    }
}
