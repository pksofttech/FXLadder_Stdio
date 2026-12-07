use std::collections::VecDeque;
use std::fmt::Write as _;

use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Vec2, Window,
};
use fxladder_core::{LadderProgram, PlcSimulator};

use crate::app::{CanvasApp, WorkMode};
use crate::canvas::ToastKind;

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

/// Dual measurement cursor & trigger marker colors.
const CURSOR_A_COLOR: Color32 = Color32::from_rgb(245, 158, 11); // Amber
const CURSOR_B_COLOR: Color32 = Color32::from_rgb(6, 182, 212); // Cyan
const TRIGGER_LINE_COLOR: Color32 = Color32::from_rgb(244, 63, 94); // Rose

/// Edge trigger mode for transient event capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TriggerMode {
    #[default]
    Off,
    RisingEdge,
    FallingEdge,
}

impl TriggerMode {
    pub fn label(self) -> &'static str {
        match self {
            TriggerMode::Off => "Off",
            TriggerMode::RisingEdge => "↑ Rising",
            TriggerMode::FallingEdge => "↓ Falling",
        }
    }
}

/// Lifecycle state of the edge trigger capture engine.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum TriggerState {
    #[default]
    Idle,
    Armed,
    Capturing {
        trigger_time: f64,
        remaining_post_secs: f64,
    },
    Triggered {
        trigger_time: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveCursor {
    A,
    B,
}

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
    pub word_step_mode: bool,
    /// Dual A/B measurement cursors (`Δt`)
    pub cursors_enabled: bool,
    pub cursor_a: Option<f64>,
    pub cursor_b: Option<f64>,
    dragging_cursor: Option<ActiveCursor>,
    /// Edge trigger capture configuration & status
    pub trigger_mode: TriggerMode,
    pub trigger_channel: String,
    pub trigger_state: TriggerState,
    /// Fraction of `time_window_secs` captured after the trigger edge before freezing (default 0.75).
    pub trigger_post_ratio: f64,
    trigger_last_level: Option<bool>,
    next_color_idx: usize,
    last_hover_time: Option<f64>,
}

impl Default for TimingChartState {
    fn default() -> Self {
        Self {
            open: false,
            recording: true,
            paused: false,
            max_samples: 2000,
            time_window_secs: 10.0,
            elapsed_secs: 0.0,
            new_addr_input: String::new(),
            channels: Vec::new(),
            word_step_mode: true,
            cursors_enabled: false,
            cursor_a: None,
            cursor_b: None,
            dragging_cursor: None,
            trigger_mode: TriggerMode::Off,
            trigger_channel: String::new(),
            trigger_state: TriggerState::Idle,
            trigger_post_ratio: 0.75,
            trigger_last_level: None,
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

        if self.trigger_channel.is_empty() {
            self.trigger_channel = canon.clone();
        }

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
            let removed = self.channels.remove(idx);
            if self.trigger_channel.eq_ignore_ascii_case(&removed.address) {
                self.trigger_channel = self
                    .channels
                    .first()
                    .map(|c| c.address.clone())
                    .unwrap_or_default();
                self.disarm_trigger();
            }
        }
    }

    /// Clear all recorded samples and reset the elapsed clock to `0.0`.
    pub fn clear_samples(&mut self) {
        for ch in &mut self.channels {
            ch.samples.clear();
        }
        self.elapsed_secs = 0.0;
        self.last_hover_time = None;
        self.cursor_a = None;
        self.cursor_b = None;
        self.dragging_cursor = None;
        self.trigger_last_level = None;
        if matches!(
            self.trigger_state,
            TriggerState::Capturing { .. } | TriggerState::Triggered { .. }
        ) {
            self.trigger_state = TriggerState::Idle;
        }
    }

    /// Import addresses from the Watch Table into the Timing Chart.
    pub fn import_from_watch_rows(&mut self, addrs: &[String]) {
        for addr in addrs {
            self.add_channel(addr);
        }
    }

    /// Returns `|B - A|` in seconds when both A and B cursors are placed.
    pub fn cursor_delta_secs(&self) -> Option<f64> {
        match (self.cursor_a, self.cursor_b) {
            (Some(a), Some(b)) => Some((b - a).abs()),
            _ => None,
        }
    }

    /// Place default A/B cursors at 25% and 75% of the currently visible time window.
    pub fn reset_cursors_to_window(&mut self) {
        let t_end = self.elapsed_secs.max(self.time_window_secs);
        let t_start = (t_end - self.time_window_secs).max(0.0);
        let t_span = (t_end - t_start).max(0.001);
        self.cursor_a = Some(t_start + t_span * 0.25);
        self.cursor_b = Some(t_start + t_span * 0.75);
        self.dragging_cursor = None;
    }

    /// Look up the zero-order-hold sampled value for channel `channel_idx` at timestamp `t`.
    pub fn sample_at(&self, channel_idx: usize, t: f64) -> Option<i32> {
        self.channels
            .get(channel_idx)
            .and_then(|ch| value_at_time(&ch.samples, t))
    }

    /// Arm the edge trigger capture engine and ensure recording is active.
    pub fn arm_trigger(&mut self) {
        if self.trigger_mode == TriggerMode::Off || self.channels.is_empty() {
            return;
        }
        if self.trigger_channel.is_empty()
            || !self
                .channels
                .iter()
                .any(|c| c.address.eq_ignore_ascii_case(&self.trigger_channel))
        {
            self.trigger_channel = self.channels[0].address.clone();
        }
        // Seed previous level from the latest recorded sample so an already-high/low signal
        // requires a genuine edge transition after arming.
        self.trigger_last_level = self
            .channels
            .iter()
            .find(|c| c.address.eq_ignore_ascii_case(&self.trigger_channel))
            .and_then(|c| c.samples.back().map(|&(_, v)| v != 0));
        self.recording = true;
        self.paused = false;
        self.trigger_state = TriggerState::Armed;
    }

    /// Disarm or reset trigger capture back to `Idle`.
    pub fn disarm_trigger(&mut self) {
        self.trigger_state = TriggerState::Idle;
        self.trigger_last_level = None;
    }

    /// Returns `true` if at least one channel has recorded samples.
    pub fn has_samples(&self) -> bool {
        self.channels.iter().any(|ch| !ch.samples.is_empty())
    }

    /// Export all recorded channels as RFC-4180 CSV (`time_s,<ch0>,<ch1>,...`).
    ///
    /// Timestamps from all channels are merged, sorted, and deduplicated; channels without
    /// a sample yet at an earlier timestamp emit an empty cell, and subsequent timestamps
    /// use zero-order hold from each channel's latest sample at or before `time_s`.
    pub fn export_csv(&self) -> String {
        let mut out = String::with_capacity(1024);
        out.push_str("time_s");
        for ch in &self.channels {
            out.push(',');
            write_csv_field(&mut out, &ch.address);
        }
        out.push('\n');

        if self.channels.is_empty() {
            return out;
        }

        let total_pts: usize = self.channels.iter().map(|c| c.samples.len()).sum();
        if total_pts == 0 {
            return out;
        }

        let mut timestamps: Vec<f64> = Vec::with_capacity(total_pts);
        for ch in &self.channels {
            for &(ts, _) in &ch.samples {
                timestamps.push(ts);
            }
        }
        timestamps.sort_by(f64::total_cmp);

        let mut unique_ts: Vec<f64> = Vec::with_capacity(timestamps.len());
        for ts in timestamps {
            if unique_ts
                .last()
                .map_or(true, |&prev| (ts - prev).abs() > 1e-9)
            {
                unique_ts.push(ts);
            }
        }

        let mut cursors: Vec<usize> = vec![0; self.channels.len()];
        let mut held: Vec<Option<i32>> = vec![None; self.channels.len()];

        for ts in unique_ts {
            let _ = write!(out, "{:.4}", ts);
            for (ci, ch) in self.channels.iter().enumerate() {
                out.push(',');
                let mut idx = cursors[ci];
                while idx < ch.samples.len() && ch.samples[idx].0 <= ts + 1e-9 {
                    held[ci] = Some(ch.samples[idx].1);
                    idx += 1;
                }
                cursors[ci] = idx;
                if let Some(val) = held[ci] {
                    let _ = write!(out, "{}", val);
                }
            }
            out.push('\n');
        }

        out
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

        let mut trigger_sample_level: Option<bool> = None;

        for ch in &mut self.channels {
            let val = if ch.is_word {
                sim.read_word(&ch.address)
            } else if sim.get_var_value(&ch.address) {
                1
            } else {
                0
            };
            if !self.trigger_channel.is_empty()
                && ch.address.eq_ignore_ascii_case(&self.trigger_channel)
            {
                trigger_sample_level = Some(val != 0);
            }
            ch.samples.push_back((t, val));
            while ch.samples.len() > cap {
                ch.samples.pop_front();
            }
        }

        // Advance Edge Trigger Capture state machine
        match self.trigger_state {
            TriggerState::Armed => {
                if let Some(cur_high) = trigger_sample_level {
                    let fired = match (self.trigger_mode, self.trigger_last_level) {
                        (TriggerMode::RisingEdge, Some(false)) => cur_high,
                        (TriggerMode::FallingEdge, Some(true)) => !cur_high,
                        _ => false,
                    };
                    self.trigger_last_level = Some(cur_high);
                    if fired {
                        let post_window = (self.time_window_secs
                            * self.trigger_post_ratio.clamp(0.1, 0.95))
                        .max(dt);
                        self.trigger_state = TriggerState::Capturing {
                            trigger_time: t,
                            remaining_post_secs: post_window,
                        };
                    }
                }
            }
            TriggerState::Capturing {
                trigger_time,
                remaining_post_secs,
            } => {
                let next_rem = remaining_post_secs - dt;
                if next_rem <= 1e-9 {
                    self.trigger_state = TriggerState::Triggered { trigger_time };
                    self.paused = true;
                } else {
                    self.trigger_state = TriggerState::Capturing {
                        trigger_time,
                        remaining_post_secs: next_rem,
                    };
                }
            }
            TriggerState::Idle | TriggerState::Triggered { .. } => {}
        }
    }
}

fn write_csv_field(out: &mut String, field: &str) {
    if field.contains([',', '"', '\n', '\r']) {
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push_str("\"\"");
            } else {
                out.push(ch);
            }
        }
        out.push('"');
    } else {
        out.push_str(field);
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

fn format_channel_value(is_word: bool, val: Option<i32>) -> String {
    match (is_word, val) {
        (_, None) => "—".to_string(),
        (false, Some(v)) => {
            if v != 0 {
                "ON".to_string()
            } else {
                "OFF".to_string()
            }
        }
        (true, Some(v)) => format!("{}", v),
    }
}

pub fn render(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.timing_chart.open {
        return;
    }

    let mut open = app.timing_chart.open;
    let palette = app.theme.palette();
    let sim_live = (app.work_mode == WorkMode::Simulator && app.doc.simulator.is_active())
        || (app.work_mode == WorkMode::OnlineDebug && app.online_mode);
    let watch_addrs: Vec<String> = app
        .watch_rows
        .iter()
        .map(|r| r.address.clone())
        .collect();
    let mut start_sim_requested = false;
    let mut populate_program_io = false;
    let mut export_csv_requested = false;

    Window::new("Timing Chart — Live Signal Waveform")
        .open(&mut open)
        .default_size([840.0, 500.0])
        .min_size([560.0, 320.0])
        .resizable(true)
        .collapsible(true)
        .show(ctx, |ui| {
            // --- TOP TOOLBAR ---
            ui.horizontal_wrapped(|ui| {
                let is_active = app.timing_chart.recording && !app.timing_chart.paused;
                let rec_label = if is_active { "⏸ Pause" } else { "● Record" };
                let rec_color = if is_active {
                    palette.accent_danger
                } else {
                    palette.accent_ok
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
                        if matches!(app.timing_chart.trigger_state, TriggerState::Triggered { .. })
                        {
                            app.timing_chart.trigger_state = TriggerState::Idle;
                        }
                        app.timing_chart.recording = true;
                        app.timing_chart.paused = false;
                    }
                }

                if ui.button("Clear").clicked() {
                    app.timing_chart.clear_samples();
                }

                if ui
                    .button("CSV")
                    .on_hover_text("Export recorded waveform channels to CSV file")
                    .clicked()
                {
                    export_csv_requested = true;
                }

                if ui
                    .button("Sync Watch")
                    .on_hover_text("Import all addresses from the Watch Table")
                    .clicked()
                {
                    app.timing_chart.import_from_watch_rows(&watch_addrs);
                }

                if ui
                    .button("From Program I/O")
                    .on_hover_text("Auto-populate channels from devices used in the Ladder program")
                    .clicked()
                {
                    populate_program_io = true;
                }

                ui.separator();
                ui.label(RichText::new("Window:").color(palette.rung_text_dim));
                for &(lbl, secs) in &[("5s", 5.0), ("10s", 10.0), ("30s", 30.0), ("60s", 60.0)] {
                    let selected = (app.timing_chart.time_window_secs - secs).abs() < 0.01;
                    if ui.selectable_label(selected, lbl).clicked() {
                        app.timing_chart.time_window_secs = secs;
                    }
                }

                ui.separator();
                let step_lbl = if app.timing_chart.word_step_mode {
                    "Word: Step"
                } else {
                    "Word: Linear"
                };
                if ui
                    .selectable_label(app.timing_chart.word_step_mode, step_lbl)
                    .on_hover_text(
                        "Toggle Zero-Order Hold (step) vs linear interpolation for D/T/C word channels",
                    )
                    .clicked()
                {
                    app.timing_chart.word_step_mode = !app.timing_chart.word_step_mode;
                }

                // Dual A/B Measurement Cursors toggle
                if ui
                    .selectable_label(app.timing_chart.cursors_enabled, "Cursors (Δt)")
                    .on_hover_text(
                        "Toggle Dual A/B Δt Measurement Cursors (Left-click: A · Right-click or Shift+click: B · Drag handles)",
                    )
                    .clicked()
                {
                    app.timing_chart.cursors_enabled = !app.timing_chart.cursors_enabled;
                    if app.timing_chart.cursors_enabled
                        && app.timing_chart.cursor_a.is_none()
                        && app.timing_chart.cursor_b.is_none()
                    {
                        app.timing_chart.reset_cursors_to_window();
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

            // --- EDGE TRIGGER CONTROLS & STATUS STRIP ---
            ui.horizontal_wrapped(|ui| {
                // Status indicator
                let (status_txt, status_col) = match app.timing_chart.trigger_state {
                    TriggerState::Triggered { .. } => ("✓ TRIGGERED", TRIGGER_LINE_COLOR),
                    TriggerState::Capturing { .. } => ("◐ CAPTURING", CURSOR_B_COLOR),
                    TriggerState::Armed if sim_live => ("● ARMED", CURSOR_A_COLOR),
                    _ if !sim_live => ("IDLE · Sim Stopped", palette.rung_text_dim),
                    _ if !app.timing_chart.recording || app.timing_chart.paused => {
                        ("PAUSED", palette.accent_warn)
                    }
                    _ => ("● RECORDING", palette.accent_ok),
                };
                ui.label(RichText::new(status_txt).strong().size(11.0).color(status_col));

                if !sim_live {
                    if ui
                        .small_button(
                            RichText::new("▶ Start Sim")
                                .strong()
                                .size(10.5)
                                .color(palette.accent_ok),
                        )
                        .on_hover_text("Switch to Simulator Mode and start sampling")
                        .clicked()
                    {
                        start_sim_requested = true;
                    }
                }

                ui.label(
                    RichText::new(format!(
                        "t = {:.2}s  |  {} ch",
                        app.timing_chart.elapsed_secs,
                        app.timing_chart.channels.len()
                    ))
                    .color(palette.rung_text_dim)
                    .size(11.0),
                );

                // Compact Edge Trigger Capture Controls
                ui.separator();
                ui.label(
                    RichText::new("Trig:")
                        .strong()
                        .size(11.0)
                        .color(palette.rung_text_dim),
                );
                for mode in [
                    TriggerMode::Off,
                    TriggerMode::RisingEdge,
                    TriggerMode::FallingEdge,
                ] {
                    let selected = app.timing_chart.trigger_mode == mode;
                    if ui
                        .selectable_label(selected, RichText::new(mode.label()).size(11.0))
                        .clicked()
                    {
                        app.timing_chart.trigger_mode = mode;
                        if mode == TriggerMode::Off {
                            app.timing_chart.disarm_trigger();
                        }
                    }
                }

                let trig_enabled = app.timing_chart.trigger_mode != TriggerMode::Off
                    && !app.timing_chart.channels.is_empty();

                if !app.timing_chart.channels.is_empty()
                    && app.timing_chart.trigger_mode != TriggerMode::Off
                {
                    if app.timing_chart.trigger_channel.is_empty() {
                        app.timing_chart.trigger_channel =
                            app.timing_chart.channels[0].address.clone();
                    }
                    let channel_addrs: Vec<String> = app
                        .timing_chart
                        .channels
                        .iter()
                        .map(|c| c.address.clone())
                        .collect();
                    egui::ComboBox::from_id_salt("timing_trigger_channel")
                        .width(68.0)
                        .selected_text(&app.timing_chart.trigger_channel)
                        .show_ui(ui, |ui| {
                            for addr in &channel_addrs {
                                ui.selectable_value(
                                    &mut app.timing_chart.trigger_channel,
                                    addr.clone(),
                                    addr,
                                );
                            }
                        });
                }

                match app.timing_chart.trigger_state {
                    TriggerState::Armed | TriggerState::Capturing { .. } => {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Disarm").size(11.0).color(Color32::WHITE),
                                )
                                .fill(palette.accent_warn),
                            )
                            .clicked()
                        {
                            app.timing_chart.disarm_trigger();
                        }
                    }
                    TriggerState::Idle | TriggerState::Triggered { .. } => {
                        let arm_lbl = if matches!(
                            app.timing_chart.trigger_state,
                            TriggerState::Triggered { .. }
                        ) {
                            "Re-arm"
                        } else {
                            "Arm"
                        };
                        if ui
                            .add_enabled(
                                trig_enabled,
                                egui::Button::new(RichText::new(arm_lbl).strong().size(11.0)),
                            )
                            .on_hover_text(
                                "Arm edge trigger: captures post-trigger window and freezes when edge occurs",
                            )
                            .clicked()
                        {
                            app.timing_chart.arm_trigger();
                        }
                    }
                }

                // Trigger state badge
                match app.timing_chart.trigger_state {
                    TriggerState::Armed => {
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(245, 158, 11, 40))
                            .stroke(Stroke::new(1.0, CURSOR_A_COLOR))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("ARMED")
                                        .strong()
                                        .size(10.5)
                                        .color(CURSOR_A_COLOR),
                                );
                            });
                    }
                    TriggerState::Capturing {
                        remaining_post_secs,
                        ..
                    } => {
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(6, 182, 212, 40))
                            .stroke(Stroke::new(1.0, CURSOR_B_COLOR))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "CAPTURING ({:.1}s)",
                                        remaining_post_secs.max(0.0)
                                    ))
                                    .strong()
                                    .size(10.5)
                                    .color(CURSOR_B_COLOR),
                                );
                            });
                    }
                    TriggerState::Triggered { trigger_time } => {
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(244, 63, 94, 42))
                            .stroke(Stroke::new(1.0, TRIGGER_LINE_COLOR))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("TRIGGERED @ {:.2}s", trigger_time))
                                        .strong()
                                        .size(10.5)
                                        .color(TRIGGER_LINE_COLOR),
                                );
                            });
                    }
                    TriggerState::Idle => {}
                }

                if let Some(ht) = app.timing_chart.last_hover_time {
                    ui.separator();
                    ui.label(
                        RichText::new(format!("Hover: {:.2}s", ht))
                            .strong()
                            .size(11.0)
                            .color(palette.accent_heading),
                    );
                }
            });

            // --- DUAL A/B CURSOR Δt READOUT BAR ---
            if app.timing_chart.cursors_enabled && !app.timing_chart.channels.is_empty() {
                ui.add_space(2.0);
                egui::Frame::NONE
                    .fill(palette.card_bg)
                    .stroke(Stroke::new(1.0, palette.card_border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let a_str = app
                                .timing_chart
                                .cursor_a
                                .map(|a| format!("A: {:.2}s", a))
                                .unwrap_or_else(|| "A: —".to_string());
                            let b_str = app
                                .timing_chart
                                .cursor_b
                                .map(|b| format!("B: {:.2}s", b))
                                .unwrap_or_else(|| "B: —".to_string());
                            ui.label(
                                RichText::new(a_str)
                                    .strong()
                                    .monospace()
                                    .size(11.5)
                                    .color(CURSOR_A_COLOR),
                            );
                            ui.label(RichText::new("|").color(palette.rung_text_dim));
                            ui.label(
                                RichText::new(b_str)
                                    .strong()
                                    .monospace()
                                    .size(11.5)
                                    .color(CURSOR_B_COLOR),
                            );
                            ui.label(RichText::new("|").color(palette.rung_text_dim));
                            if let Some(dt) = app.timing_chart.cursor_delta_secs() {
                                let ms = dt * 1000.0;
                                ui.label(
                                    RichText::new(format!("Δt = {:.3}s ({:.0} ms)", dt, ms))
                                        .strong()
                                        .monospace()
                                        .size(11.5)
                                        .color(palette.accent_heading),
                                );
                            } else {
                                ui.label(
                                    RichText::new("Δt = —")
                                        .monospace()
                                        .size(11.5)
                                        .color(palette.rung_text_dim),
                                );
                            }
                            if ui
                                .small_button("Reset A/B")
                                .on_hover_text("Place A and B at 25% / 75% of the visible window")
                                .clicked()
                            {
                                app.timing_chart.reset_cursors_to_window();
                            }
                            ui.label(
                                RichText::new("L-click: A · R-click / Shift+click: B · Drag handles")
                                    .size(10.0)
                                    .color(palette.rung_text_dim),
                            );
                        });

                        // Per-channel exact sampled values at Cursor A & Cursor B
                        ui.horizontal_wrapped(|ui| {
                            let ca = app.timing_chart.cursor_a;
                            let cb = app.timing_chart.cursor_b;
                            for ch in &app.timing_chart.channels {
                                let va = ca.and_then(|t| value_at_time(&ch.samples, t));
                                let vb = cb.and_then(|t| value_at_time(&ch.samples, t));
                                let va_s = format_channel_value(ch.is_word, va);
                                let vb_s = format_channel_value(ch.is_word, vb);

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    ui.label(
                                        RichText::new(format!("{}:", ch.address))
                                            .strong()
                                            .monospace()
                                            .size(10.5)
                                            .color(ch.color),
                                    );
                                    ui.label(
                                        RichText::new(format!("A={}", va_s))
                                            .monospace()
                                            .size(10.5)
                                            .color(CURSOR_A_COLOR),
                                    );
                                    ui.label(
                                        RichText::new(format!("B={}", vb_s))
                                            .monospace()
                                            .size(10.5)
                                            .color(CURSOR_B_COLOR),
                                    );
                                    if ch.is_word {
                                        if let (Some(a_v), Some(b_v)) = (va, vb) {
                                            let diff = b_v.saturating_sub(a_v);
                                            ui.label(
                                                RichText::new(format!("(Δ{:+})", diff))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(palette.rung_text_dim),
                                            );
                                        }
                                    }
                                });
                                ui.label(RichText::new("·").color(palette.rung_text_dim));
                            }
                        });
                    });
            }

            ui.separator();

            if app.timing_chart.channels.is_empty() {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No signal channels added yet.")
                            .size(14.0)
                            .color(palette.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Enter a PLC address above (e.g. X0, Y0, M0, T0, C0, D0) or load channels automatically:",
                        )
                        .color(palette.rung_text_dim),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() * 0.5 - 120.0).max(0.0));
                        if ui
                            .button(
                                RichText::new("+ From Program I/O")
                                    .strong()
                                    .color(palette.accent_heading),
                            )
                            .clicked()
                        {
                            populate_program_io = true;
                        }
                        if ui.button("Sync Watch Table").clicked() {
                            app.timing_chart.import_from_watch_rows(&watch_addrs);
                        }
                    });
                });
                return;
            }

            let t_end = app
                .timing_chart
                .elapsed_secs
                .max(app.timing_chart.time_window_secs);
            let t_start = (t_end - app.timing_chart.time_window_secs).max(0.0);
            let t_span = (t_end - t_start).max(0.001);

            let prev_hover_time = app.timing_chart.last_hover_time;
            let mut next_hover_time: Option<f64> = None;
            let mut remove_idx: Option<usize> = None;

            let cursors_enabled = app.timing_chart.cursors_enabled;
            let mut cur_a = app.timing_chart.cursor_a;
            let mut cur_b = app.timing_chart.cursor_b;
            let mut dragging_cursor = app.timing_chart.dragging_cursor;
            let trigger_marker_time = match app.timing_chart.trigger_state {
                TriggerState::Capturing { trigger_time, .. }
                | TriggerState::Triggered { trigger_time } => Some(trigger_time),
                _ => None,
            };

            let plot_bg = palette.canvas_bg;
            let grid_col = palette
                .card_border
                .gamma_multiply(if palette.is_light() { 0.55 } else { 0.45 });
            let border_col = palette.card_border;
            let label_col = palette.rung_text_dim;
            let gutter_width = 136.0;
            let divs = 5usize;
            let word_step_mode = app.timing_chart.word_step_mode;

            let scroll_max_h = (ui.available_height() - 24.0).max(120.0);
            ScrollArea::vertical()
                .max_height(scroll_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let lane_height = 64.0;

                    for idx in 0..app.timing_chart.channels.len() {
                        let ch = &app.timing_chart.channels[idx];
                        let current_val = ch.samples.back().map(|&(_, v)| v);
                        let hovered_val =
                            prev_hover_time.and_then(|ht| value_at_time(&ch.samples, ht));
                        let display_val = hovered_val.or(current_val);
                        let sym_label = app
                            .doc
                            .program
                            .resolve_symbol(&ch.address)
                            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&ch.address))
                            .map(|s| s.to_string());
                        let is_trig_ch = app.timing_chart.trigger_mode != TriggerMode::Off
                            && ch
                                .address
                                .eq_ignore_ascii_case(&app.timing_chart.trigger_channel);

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
                                                .size(12.0)
                                                .color(palette.text_primary),
                                        );
                                        if is_trig_ch {
                                            let arrow = match app.timing_chart.trigger_mode {
                                                TriggerMode::RisingEdge => "↑T",
                                                TriggerMode::FallingEdge => "↓T",
                                                TriggerMode::Off => "",
                                            };
                                            ui.label(
                                                RichText::new(arrow)
                                                    .strong()
                                                    .size(10.0)
                                                    .color(TRIGGER_LINE_COLOR),
                                            );
                                        }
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

                                    if let Some(ref sym) = sym_label {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(sym)
                                                    .size(9.5)
                                                    .color(palette.accent_heading),
                                            )
                                            .truncate(),
                                        );
                                    }

                                    ui.horizontal(|ui| {
                                        let tag = if ch.is_word { "WORD" } else { "BIT" };
                                        ui.label(
                                            RichText::new(tag)
                                                .size(9.5)
                                                .monospace()
                                                .color(label_col),
                                        );
                                        let val_str = format_channel_value(ch.is_word, display_val);
                                        let val_col = match (ch.is_word, display_val) {
                                            (false, Some(v)) if v != 0 => palette.accent_ok,
                                            (false, Some(_)) => label_col,
                                            _ => ch.color,
                                        };
                                        ui.label(
                                            RichText::new(val_str)
                                                .strong()
                                                .monospace()
                                                .size(11.0)
                                                .color(val_col),
                                        );
                                    });
                                },
                            );

                            // --- WAVEFORM PLOT AREA ---
                            let plot_w = ui.available_width().max(180.0);
                            let plot_sense = if cursors_enabled {
                                Sense::click_and_drag()
                            } else {
                                Sense::hover()
                            };
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(plot_w, lane_height),
                                plot_sense,
                            );
                            let painter = ui.painter_at(rect);

                            painter.rect(
                                rect,
                                CornerRadius::same(3),
                                plot_bg,
                                Stroke::new(1.0, border_col),
                                StrokeKind::Inside,
                            );

                            // Subtle vertical time grid ticks
                            for d in 1..divs {
                                let frac = d as f32 / divs as f32;
                                let gx = rect.left() + frac * rect.width();
                                painter.line_segment(
                                    [
                                        Pos2::new(gx, rect.top() + 1.0),
                                        Pos2::new(gx, rect.bottom() - 1.0),
                                    ],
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
                            let x_to_time = |x: f32| -> f64 {
                                let frac = ((x - rect.left()) / rect.width().max(1.0))
                                    .clamp(0.0, 1.0) as f64;
                                t_start + frac * t_span
                            };

                            // Dual A/B cursor interaction (click or drag handles)
                            if cursors_enabled {
                                if let Some(pos) = response.hover_pos() {
                                    let near_a = cur_a
                                        .filter(|&a| a >= t_start && a <= t_end)
                                        .is_some_and(|a| (pos.x - time_to_x(a)).abs() <= 8.0);
                                    let near_b = cur_b
                                        .filter(|&b| b >= t_start && b <= t_end)
                                        .is_some_and(|b| (pos.x - time_to_x(b)).abs() <= 8.0);
                                    if near_a || near_b {
                                        ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                    }
                                }

                                if response.drag_started_by(egui::PointerButton::Primary) {
                                    if let Some(pos) = response.interact_pointer_pos() {
                                        let ht = x_to_time(pos.x);
                                        let dist_a = cur_a
                                            .filter(|&a| a >= t_start && a <= t_end)
                                            .map(|a| (pos.x - time_to_x(a)).abs());
                                        let dist_b = cur_b
                                            .filter(|&b| b >= t_start && b <= t_end)
                                            .map(|b| (pos.x - time_to_x(b)).abs());
                                        let hit_a = dist_a.is_some_and(|d| d <= 10.0);
                                        let hit_b = dist_b.is_some_and(|d| d <= 10.0);

                                        if hit_a && (!hit_b || dist_a <= dist_b) {
                                            dragging_cursor = Some(ActiveCursor::A);
                                            cur_a = Some(ht);
                                        } else if hit_b {
                                            dragging_cursor = Some(ActiveCursor::B);
                                            cur_b = Some(ht);
                                        } else if ui.input(|i| i.modifiers.shift) {
                                            dragging_cursor = Some(ActiveCursor::B);
                                            cur_b = Some(ht);
                                        } else {
                                            dragging_cursor = Some(ActiveCursor::A);
                                            cur_a = Some(ht);
                                        }
                                    }
                                } else if response.dragged_by(egui::PointerButton::Primary) {
                                    if let (Some(active), Some(pos)) =
                                        (dragging_cursor, response.interact_pointer_pos())
                                    {
                                        let ht = x_to_time(pos.x);
                                        match active {
                                            ActiveCursor::A => cur_a = Some(ht),
                                            ActiveCursor::B => cur_b = Some(ht),
                                        }
                                    }
                                } else if response.drag_stopped() {
                                    dragging_cursor = None;
                                }

                                if response.clicked_by(egui::PointerButton::Primary) {
                                    if let Some(pos) = response.interact_pointer_pos() {
                                        let ht = x_to_time(pos.x);
                                        if ui.input(|i| i.modifiers.shift) {
                                            cur_b = Some(ht);
                                        } else {
                                            cur_a = Some(ht);
                                        }
                                    }
                                }
                                if response.clicked_by(egui::PointerButton::Secondary) {
                                    if let Some(pos) = response.interact_pointer_pos() {
                                        cur_b = Some(x_to_time(pos.x));
                                    }
                                }
                            }

                            // Shaded Δt region between Cursor A and Cursor B
                            if cursors_enabled {
                                if let (Some(a), Some(b)) = (cur_a, cur_b) {
                                    let lo = a.min(b).max(t_start);
                                    let hi = a.max(b).min(t_end);
                                    if hi > lo {
                                        painter.rect_filled(
                                            Rect::from_min_max(
                                                Pos2::new(time_to_x(lo), rect.top() + 1.0),
                                                Pos2::new(time_to_x(hi), rect.bottom() - 1.0),
                                            ),
                                            0.0,
                                            Color32::from_rgba_unmultiplied(56, 189, 248, 22),
                                        );
                                    }
                                }
                            }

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
                                    // Analog / WORD waveform (Zero-Order Hold step or linear) with auto-range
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

                                    let stroke = Stroke::new(2.0, ch.color);
                                    if word_step_mode {
                                        for w in pts.windows(2) {
                                            let p0 = w[0];
                                            let p1 = w[1];
                                            painter.line_segment(
                                                [p0, Pos2::new(p1.x, p0.y)],
                                                stroke,
                                            );
                                            if (p1.y - p0.y).abs() > 0.5 {
                                                painter.line_segment(
                                                    [Pos2::new(p1.x, p0.y), p1],
                                                    stroke,
                                                );
                                            }
                                        }
                                    } else if pts.len() >= 2 {
                                        painter.add(egui::Shape::line(pts, stroke));
                                    }

                                    // Min/Max annotations on subtle translucent badges
                                    let pill_bg = palette.card_bg.gamma_multiply(0.82);
                                    let max_lbl = format!("max {}", max_v);
                                    let min_lbl = format!("min {}", min_v);
                                    let max_w = (max_lbl.len() as f32 * 5.8 + 6.0)
                                        .min(rect.width() * 0.4);
                                    let min_w = (min_lbl.len() as f32 * 5.8 + 6.0)
                                        .min(rect.width() * 0.4);
                                    let max_r = Rect::from_min_size(
                                        Pos2::new(rect.left() + 3.0, rect.top() + 2.0),
                                        Vec2::new(max_w, 12.0),
                                    );
                                    let min_r = Rect::from_min_size(
                                        Pos2::new(rect.left() + 3.0, rect.bottom() - 14.0),
                                        Vec2::new(min_w, 12.0),
                                    );
                                    painter.rect_filled(max_r, CornerRadius::same(2), pill_bg);
                                    painter.rect_filled(min_r, CornerRadius::same(2), pill_bg);
                                    painter.text(
                                        Pos2::new(max_r.left() + 3.0, max_r.center().y),
                                        Align2::LEFT_CENTER,
                                        max_lbl,
                                        FontId::monospace(9.5),
                                        label_col,
                                    );
                                    painter.text(
                                        Pos2::new(min_r.left() + 3.0, min_r.center().y),
                                        Align2::LEFT_CENTER,
                                        min_lbl,
                                        FontId::monospace(9.5),
                                        label_col,
                                    );
                                }
                            }

                            // Trigger timestamp marker line across all lanes
                            if let Some(trig_t) = trigger_marker_time {
                                if trig_t >= t_start && trig_t <= t_end {
                                    let tx = time_to_x(trig_t);
                                    painter.line_segment(
                                        [
                                            Pos2::new(tx, rect.top() + 1.0),
                                            Pos2::new(tx, rect.bottom() - 1.0),
                                        ],
                                        Stroke::new(1.6, TRIGGER_LINE_COLOR),
                                    );
                                    if idx == 0 {
                                        let badge = Rect::from_min_size(
                                            Pos2::new(
                                                (tx - 16.0).clamp(
                                                    rect.left() + 1.0,
                                                    rect.right() - 33.0,
                                                ),
                                                rect.bottom() - 13.0,
                                            ),
                                            Vec2::new(32.0, 12.0),
                                        );
                                        painter.rect_filled(
                                            badge,
                                            CornerRadius::same(2),
                                            TRIGGER_LINE_COLOR,
                                        );
                                        painter.text(
                                            badge.center(),
                                            Align2::CENTER_CENTER,
                                            "TRIG",
                                            FontId::monospace(8.5),
                                            Color32::WHITE,
                                        );
                                    }
                                }
                            }

                            // Draw Dual A/B Measurement Cursors with draggable handles
                            if cursors_enabled {
                                for (opt_t, col, lbl) in [
                                    (cur_a, CURSOR_A_COLOR, "A"),
                                    (cur_b, CURSOR_B_COLOR, "B"),
                                ] {
                                    if let Some(ct) = opt_t {
                                        if ct >= t_start && ct <= t_end {
                                            let cx = time_to_x(ct);
                                            painter.line_segment(
                                                [
                                                    Pos2::new(cx, rect.top() + 1.0),
                                                    Pos2::new(cx, rect.bottom() - 1.0),
                                                ],
                                                Stroke::new(1.8, col),
                                            );
                                            let handle_x = (cx - 7.0)
                                                .clamp(rect.left() + 1.0, rect.right() - 15.0);
                                            let handle = Rect::from_min_size(
                                                Pos2::new(handle_x, rect.top() + 1.0),
                                                Vec2::new(14.0, 12.0),
                                            );
                                            painter.rect_filled(
                                                handle,
                                                CornerRadius::same(2),
                                                col,
                                            );
                                            painter.text(
                                                handle.center(),
                                                Align2::CENTER_CENTER,
                                                lbl,
                                                FontId::monospace(9.0),
                                                Color32::from_rgb(15, 23, 42),
                                            );
                                        }
                                    }
                                }
                            }

                            // Hover detection for shared cursor
                            if let Some(pos) = response.hover_pos() {
                                if rect.contains(pos) {
                                    let ht = x_to_time(pos.x);
                                    next_hover_time = Some(ht);

                                    if let Some(sv) = value_at_time(&ch.samples, ht) {
                                        let v_fmt = if ch.is_word {
                                            format!("{}", sv)
                                        } else if sv != 0 {
                                            "1 (ON)".to_string()
                                        } else {
                                            "0 (OFF)".to_string()
                                        };
                                        let sym_part = sym_label
                                            .as_deref()
                                            .map(|s| format!(" ({})", s))
                                            .unwrap_or_default();
                                        response.on_hover_text(format!(
                                            "{}{} @ {:.2}s = {}",
                                            ch.address, sym_part, ht, v_fmt
                                        ));
                                    }
                                }
                            }

                            // Draw shared vertical hover line across all lanes
                            if let Some(ht) = next_hover_time.or(prev_hover_time) {
                                if ht >= t_start && ht <= t_end {
                                    let cx = time_to_x(ht);
                                    painter.line_segment(
                                        [
                                            Pos2::new(cx, rect.top() + 1.0),
                                            Pos2::new(cx, rect.bottom() - 1.0),
                                        ],
                                        Stroke::new(1.2, palette.accent_heading),
                                    );
                                }
                            }
                        });
                        ui.add_space(4.0);
                    }
                });

            // Persist cursor updates
            app.timing_chart.cursor_a = cur_a;
            app.timing_chart.cursor_b = cur_b;
            app.timing_chart.dragging_cursor = if ctx.input(|i| i.pointer.primary_down()) {
                dragging_cursor
            } else {
                None
            };

            // --- X-AXIS TIME TICK LABELS ---
            ui.horizontal(|ui| {
                ui.allocate_exact_size(Vec2::new(gutter_width, 16.0), Sense::hover());
                let axis_w = ui.available_width().max(180.0);
                let (axis_rect, _) =
                    ui.allocate_exact_size(Vec2::new(axis_w, 16.0), Sense::hover());
                let ap = ui.painter_at(axis_rect);
                ap.line_segment(
                    [
                        Pos2::new(axis_rect.left(), axis_rect.top() + 1.0),
                        Pos2::new(axis_rect.right(), axis_rect.top() + 1.0),
                    ],
                    Stroke::new(1.0, border_col),
                );
                for d in 0..=divs {
                    let frac = d as f32 / divs as f32;
                    let tx = axis_rect.left() + frac * axis_rect.width();
                    let ts = t_start + frac as f64 * t_span;
                    ap.line_segment(
                        [
                            Pos2::new(tx, axis_rect.top() + 1.0),
                            Pos2::new(tx, axis_rect.top() + 4.0),
                        ],
                        Stroke::new(1.0, label_col),
                    );
                    let align = if d == 0 {
                        Align2::LEFT_TOP
                    } else if d == divs {
                        Align2::RIGHT_TOP
                    } else {
                        Align2::CENTER_TOP
                    };
                    ap.text(
                        Pos2::new(tx, axis_rect.top() + 4.5),
                        align,
                        format!("{:.1}s", ts),
                        FontId::monospace(9.5),
                        label_col,
                    );
                }
            });

            app.timing_chart.last_hover_time = next_hover_time;
            if let Some(idx) = remove_idx {
                app.timing_chart.remove_channel(idx);
            }
        });

    // Handle CSV export outside Window closure so blocking native dialogs behave cleanly
    if export_csv_requested {
        let now = ctx.input(|i| i.time);
        if !app.timing_chart.has_samples() {
            app.canvas.show_toast(
                ToastKind::Warning,
                "No recorded waveform samples to export",
                now,
            );
        } else {
            let default_name = app
                .doc
                .file_path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_stem())
                .and_then(|s| s.to_str())
                .map(|stem| format!("{}_timing.csv", stem))
                .unwrap_or_else(|| "timing_chart.csv".to_string());

            if let Some(path) = rfd::FileDialog::new()
                .set_directory(app.dialog_directory())
                .set_file_name(&default_name)
                .add_filter("CSV Waveform Data (*.csv)", &["csv"])
                .save_file()
            {
                app.set_last_folder_from_path(&path);
                let csv = app.timing_chart.export_csv();
                match std::fs::write(&path, csv) {
                    Ok(()) => {
                        let fname = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("timing_chart.csv");
                        app.canvas.show_toast(
                            ToastKind::Success,
                            format!("Exported Timing Chart CSV to {}", fname),
                            now,
                        );
                    }
                    Err(e) => {
                        app.canvas.show_toast(
                            ToastKind::Error,
                            format!("Timing Chart CSV export failed: {}", e),
                            now,
                        );
                    }
                }
            }
        }
    }

    if populate_program_io {
        let xref = fxladder_core::build_cross_reference(&app.doc.program);
        let mut added = 0usize;
        for entry in &xref.entries {
            if added >= 12 {
                break;
            }
            app.timing_chart.add_channel(&entry.address);
            added += 1;
        }
        if added == 0 {
            let io_addrs: Vec<String> = app
                .doc
                .program
                .io_mappings
                .iter()
                .take(8)
                .map(|m| m.plc_address.clone())
                .collect();
            app.timing_chart.import_from_watch_rows(&io_addrs);
        }
    }
    if start_sim_requested {
        app.set_work_mode(WorkMode::Simulator);
        if !app.doc.simulator.is_running() {
            app.doc.start_simulation();
        }
    }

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

    #[test]
    fn export_csv_formats_header_and_aligned_samples() {
        let mut chart = TimingChartState::default();
        assert_eq!(chart.export_csv(), "time_s\n");

        chart.add_channel("X0");
        chart.add_channel("D0");

        let mut sim = PlcSimulator::new();
        sim.inputs.insert("X0".to_string(), false);
        sim.write_word("D0", 10);
        chart.sample_from_simulator(&sim, 0.25);

        // Add Y0 after first sample to test late-channel alignment
        chart.add_channel("Y0");
        sim.inputs.insert("X0".to_string(), true);
        sim.outputs.insert("Y0".to_string(), true);
        sim.write_word("D0", 25);
        chart.sample_from_simulator(&sim, 0.25);

        let csv = chart.export_csv();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "time_s,X0,D0,Y0");
        assert_eq!(lines[1], "0.2500,0,10,");
        assert_eq!(lines[2], "0.5000,1,25,1");
    }

    #[test]
    fn cursor_delta_and_sampled_values_work() {
        let mut chart = TimingChartState::default();
        chart.add_channel("X0");
        chart.add_channel("D0");

        let mut sim = PlcSimulator::new();
        sim.inputs.insert("X0".to_string(), false);
        sim.write_word("D0", 100);
        chart.sample_from_simulator(&sim, 1.0);

        sim.inputs.insert("X0".to_string(), true);
        sim.write_word("D0", 250);
        chart.sample_from_simulator(&sim, 2.5);

        chart.cursor_a = Some(1.24);
        chart.cursor_b = Some(3.74);
        let dt = chart.cursor_delta_secs().unwrap();
        assert!((dt - 2.5).abs() < 1e-6);
        assert_eq!(chart.sample_at(0, 1.24), Some(0));
        assert_eq!(chart.sample_at(0, 3.74), Some(1));
        assert_eq!(chart.sample_at(1, 1.24), Some(100));
        assert_eq!(chart.sample_at(1, 3.74), Some(250));
    }

    #[test]
    fn rising_edge_trigger_arms_captures_post_window_and_freezes() {
        let mut chart = TimingChartState::default();
        chart.time_window_secs = 2.0;
        chart.trigger_post_ratio = 0.5; // 1.0s post-trigger capture
        chart.add_channel("X0");
        chart.add_channel("Y0");

        let mut sim = PlcSimulator::new();
        sim.inputs.insert("X0".to_string(), false);
        chart.sample_from_simulator(&sim, 0.25);

        chart.trigger_mode = TriggerMode::RisingEdge;
        chart.trigger_channel = "X0".to_string();
        chart.arm_trigger();
        assert_eq!(chart.trigger_state, TriggerState::Armed);
        assert!(!chart.paused);

        // Stay low -> remains Armed
        chart.sample_from_simulator(&sim, 0.25);
        assert_eq!(chart.trigger_state, TriggerState::Armed);

        // Rising edge on X0 -> enters Capturing
        sim.inputs.insert("X0".to_string(), true);
        chart.sample_from_simulator(&sim, 0.25);
        let trig_t = match chart.trigger_state {
            TriggerState::Capturing { trigger_time, .. } => trigger_time,
            other => panic!("expected Capturing, got {:?}", other),
        };
        assert!((trig_t - 0.75).abs() < 1e-6);
        assert!(!chart.paused);

        // Advance through post-trigger window (1.0s = 4 steps of 0.25s)
        for _ in 0..3 {
            chart.sample_from_simulator(&sim, 0.25);
            assert!(matches!(chart.trigger_state, TriggerState::Capturing { .. }));
            assert!(!chart.paused);
        }
        chart.sample_from_simulator(&sim, 0.25);
        assert_eq!(
            chart.trigger_state,
            TriggerState::Triggered {
                trigger_time: trig_t
            }
        );
        assert!(chart.paused);
    }

    #[test]
    fn falling_edge_trigger_requires_real_transition_after_arm() {
        let mut chart = TimingChartState::default();
        chart.time_window_secs = 1.0;
        chart.trigger_post_ratio = 0.25; // 0.25s post-trigger capture
        chart.add_channel("X0");

        let mut sim = PlcSimulator::new();
        // Start already LOW before arming -> should NOT false-fire on FallingEdge
        sim.inputs.insert("X0".to_string(), false);
        chart.sample_from_simulator(&sim, 0.1);

        chart.trigger_mode = TriggerMode::FallingEdge;
        chart.trigger_channel = "X0".to_string();
        chart.arm_trigger();
        chart.sample_from_simulator(&sim, 0.1);
        assert_eq!(chart.trigger_state, TriggerState::Armed);

        // Go HIGH -> still Armed (rising, not falling)
        sim.inputs.insert("X0".to_string(), true);
        chart.sample_from_simulator(&sim, 0.1);
        assert_eq!(chart.trigger_state, TriggerState::Armed);

        // Drop LOW -> Falling edge fires!
        sim.inputs.insert("X0".to_string(), false);
        chart.sample_from_simulator(&sim, 0.1);
        assert!(matches!(chart.trigger_state, TriggerState::Capturing { .. }));

        // Capture post window and freeze
        chart.sample_from_simulator(&sim, 0.25);
        assert!(matches!(chart.trigger_state, TriggerState::Triggered { .. }));
        assert!(chart.paused);
    }
}
