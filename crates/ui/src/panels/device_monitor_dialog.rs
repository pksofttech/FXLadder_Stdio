//! Device Memory Batch Monitor Dialog.
//!
//! Provides a 3-tab industrial live memory monitor & editor:
//! 1. **Word Grid (`D` Registers)**: Batch grid (50 / 100 registers) with base navigation,
//!    Dec / Hex / Bin / DINT32 / ASCII formatting, and click-to-edit inline write.
//! 2. **Bit Matrix (`X | Y | M | S`)**: 8×8 LED matrix with octal `X`/`Y` layout, forced-bit
//!    badges, left-click toggle, and right-click Force ON / Force OFF / Unforce controls.
//! 3. **Modbus RTU Slave (`ADPRW` Sim)**: Live viewer & injector for virtual Modbus slave
//!    holding registers (`modbus_slave_regs`) and coils (`modbus_slave_coils`).

use std::collections::{BTreeMap, BTreeSet};

use egui::{Color32, CornerRadius, RichText, Sense, Stroke, StrokeKind, Ui, Window};
use fxladder_core::{parse_int_literal, Document, FxFuncOp, LadderElement, TypeTag};

use crate::canvas::ToastKind;
use crate::panels::dialog_style::{self, DialogAccent};
use crate::theme::ThemePalette;

/// Actions emitted by the Device Memory Batch Monitor for `app.rs` to route to
/// online hardware writes or toast notifications.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DeviceMonitorAction {
    #[default]
    None,
    OnlineForceBit(String, bool),
    OnlineWriteWord(String, i32),
    OnlineWriteDword {
        lo_addr: String,
        hi_addr: String,
        lo: i16,
        hi: i16,
        value: i32,
    },
    Toast(ToastKind, String),
}

/// Word display format for the `D` Register Batch Grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WordDisplayFormat {
    #[default]
    Dec,
    Hex,
    Bin,
    Dint32,
    Ascii,
}

impl WordDisplayFormat {
    pub const ALL: [Self; 5] = [
        Self::Dec,
        Self::Hex,
        Self::Bin,
        Self::Dint32,
        Self::Ascii,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dec => "Dec",
            Self::Hex => "Hex",
            Self::Bin => "Bin",
            Self::Dint32 => "DINT32",
            Self::Ascii => "ASCII",
        }
    }
}

/// Device bank for the Bit Matrix tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BitBank {
    #[default]
    X,
    Y,
    M,
    S,
}

impl BitBank {
    pub const ALL: [Self; 4] = [Self::X, Self::Y, Self::M, Self::S];

    pub const fn label(self) -> &'static str {
        match self {
            Self::X => "X (Input)",
            Self::Y => "Y (Output)",
            Self::M => "M (Aux)",
            Self::S => "S (State)",
        }
    }

    pub const fn prefix(self) -> char {
        match self {
            Self::X => 'X',
            Self::Y => 'Y',
            Self::M => 'M',
            Self::S => 'S',
        }
    }

    pub const fn is_octal(self) -> bool {
        matches!(self, Self::X | Self::Y)
    }

    /// Maximum valid numeric index for FX3U in this bank.
    pub const fn max_index(self) -> u16 {
        match self {
            Self::X | Self::Y => 0o377, // 255 decimal = 377 octal
            Self::M => 8255,            // M0..M7679 and M8000..M8255
            Self::S => 4095,
        }
    }

    /// Format a linear index into a canonical Mitsubishi FX bit address.
    pub fn format_addr(self, idx: u16) -> String {
        match self {
            Self::X => format!("X{:o}", idx),
            Self::Y => format!("Y{:o}", idx),
            Self::M => format!("M{}", idx),
            Self::S => format!("S{}", idx),
        }
    }

    /// Check whether a linear index is valid in this bank.
    pub fn is_valid_index(self, idx: u16) -> bool {
        match self {
            Self::X | Self::Y => idx <= 0o377,
            Self::M => idx <= 7679 || (8000..=8255).contains(&idx),
            Self::S => idx <= 4095,
        }
    }

    /// Clamp a page base offset cleanly to this bank's addressable range.
    pub fn clamp_base(self, base: u16) -> u16 {
        match self {
            Self::X | Self::Y => base.min(192), // 192 + 63 = 255 = 0o377
            Self::M => {
                if base >= 8000 {
                    base.clamp(8000, 8192)
                } else {
                    base.min(7616)
                }
            }
            Self::S => base.min(4032),
        }
    }
}

/// Persistent UI state for the Device Memory Batch Monitor dialog.
#[derive(Debug)]
pub struct DeviceMonitorState {
    /// Active tab index (`0` = Word Grid, `1` = Bit Matrix, `2` = Modbus RTU Slave).
    pub active_tab: u8,
    // Word Grid (D) state
    pub word_base: u16,
    pub word_base_input: String,
    pub word_format: WordDisplayFormat,
    /// Number of registers displayed in Word Grid (`50` or `100`).
    pub word_count: usize,
    pub editing_word_addr: Option<u16>,
    pub editing_word_input: String,
    pub word_focus_requested: bool,
    pub word_edit_error: Option<String>,
    // Bit Matrix state
    pub bit_bank: BitBank,
    pub bit_base: u16,
    pub bit_base_input: String,
    // Modbus RTU Slave Viewer state
    pub modbus_filter_slave: Option<u8>,
    pub modbus_add_slave: u8,
    pub modbus_add_is_coil: bool,
    pub modbus_add_addr: u16,
    pub modbus_add_reg_val: i32,
    pub modbus_add_coil_val: bool,
}

impl Default for DeviceMonitorState {
    fn default() -> Self {
        Self {
            active_tab: 0,
            word_base: 0,
            word_base_input: "0".to_string(),
            word_format: WordDisplayFormat::Dec,
            word_count: 50,
            editing_word_addr: None,
            editing_word_input: String::new(),
            word_focus_requested: false,
            word_edit_error: None,
            bit_bank: BitBank::X,
            bit_base: 0,
            bit_base_input: "0".to_string(),
            modbus_filter_slave: None,
            modbus_add_slave: 1,
            modbus_add_is_coil: false,
            modbus_add_addr: 0,
            modbus_add_reg_val: 1000,
            modbus_add_coil_val: true,
        }
    }
}

// ============================================================================
// Pure Word / Bit / Modbus Helpers
// ============================================================================

/// Combine low 16-bit word `D[n]` and high 16-bit word `D[n+1]` into a signed 32-bit `DINT32`.
pub fn combine_dint32(lo: i32, hi: i32) -> i32 {
    let lo16 = (lo as u16) as u32;
    let hi16 = (hi as u16) as u32;
    (lo16 | (hi16 << 16)) as i32
}

/// Split a signed 32-bit `DINT32` into `(lo_i16_as_i32, hi_i16_as_i32)` for `(D[n], D[n+1])`.
pub fn split_dint32(val: i32) -> (i32, i32) {
    let raw = val as u32;
    let lo = (raw & 0xFFFF) as u16 as i16 as i32;
    let hi = ((raw >> 16) & 0xFFFF) as u16 as i16 as i32;
    (lo, hi)
}

/// Safely truncate a symbol label by Unicode scalar count (never panics on multi-byte UTF-8).
fn truncate_symbol_label(sym: &str, max_chars: usize) -> String {
    if sym.chars().count() > max_chars {
        let prefix: String = sym.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", prefix)
    } else {
        sym.to_string()
    }
}

/// Format a 16-bit word register (plus next word for `DINT32`) according to `WordDisplayFormat`.
pub fn format_word_value(val: i32, next_val: i32, fmt: WordDisplayFormat) -> String {
    match fmt {
        WordDisplayFormat::Dec => format!("{}", val as i16),
        WordDisplayFormat::Hex => format!("0x{:04X}", val as u16),
        WordDisplayFormat::Bin => {
            let bits = val as u16;
            format!(
                "{:04b}_{:04b}_{:04b}_{:04b}",
                (bits >> 12) & 0xF,
                (bits >> 8) & 0xF,
                (bits >> 4) & 0xF,
                bits & 0xF
            )
        }
        WordDisplayFormat::Dint32 => format!("{}", combine_dint32(val, next_val)),
        WordDisplayFormat::Ascii => {
            let raw = val as u16;
            let lo = (raw & 0xFF) as u8;
            let hi = ((raw >> 8) & 0xFF) as u8;
            let c0 = if (0x20..=0x7E).contains(&lo) {
                lo as char
            } else {
                '.'
            };
            let c1 = if (0x20..=0x7E).contains(&hi) {
                hi as char
            } else {
                '.'
            };
            format!("'{}{}' ({:02X} {:02X})", c0, c1, lo, hi)
        }
    }
}

/// Parse user-entered register write text (supports Dec, `-Dec`, `K123`, `H1F`, `0x1F`, `16#1F`,
/// `2#1010`, `0b1010`, and quoted/2-char ASCII in `WordDisplayFormat::Ascii`).
pub fn parse_word_input(input: &str, fmt: WordDisplayFormat) -> Result<i32, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Enter a value to write.".to_string());
    }

    // Quoted ASCII literal `'AB'` or `"AB"` (always accepted in ASCII mode or explicitly quoted)
    if (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
        || (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
    {
        let inner = &trimmed[1..trimmed.len() - 1];
        let bytes = inner.as_bytes();
        let b0 = bytes.first().copied().unwrap_or(0);
        let b1 = bytes.get(1).copied().unwrap_or(0);
        let packed = u16::from(b0) | (u16::from(b1) << 8);
        return Ok(i32::from(packed as i16));
    }

    // Mitsubishi H-prefixed hex constant (`H1234`, `h00ff`)
    let upper = trimmed.to_ascii_uppercase();
    if let Some(hex_body) = upper.strip_prefix('H') {
        if !hex_body.is_empty() && hex_body.chars().all(|c| c.is_ascii_hexdigit()) {
            let parsed = i64::from_str_radix(hex_body, 16)
                .map_err(|_| format!("Invalid hex constant '{}'.", trimmed))?;
            return if fmt == WordDisplayFormat::Dint32 {
                Ok(parsed as u32 as i32)
            } else {
                Ok(i32::from(parsed as u16 as i16))
            };
        }
    }

    // Standard integer literal (Dec / K / 0x / 16# / 2# / 0b / 8#)
    if let Some(v) = parse_int_literal(trimmed) {
        return match fmt {
            WordDisplayFormat::Dint32 => {
                if (i32::MIN as i64..=u32::MAX as i64).contains(&v) {
                    Ok(v as i32)
                } else {
                    Err("Value out of 32-bit integer range.".to_string())
                }
            }
            _ => {
                if (i16::MIN as i64..=u16::MAX as i64).contains(&v) {
                    Ok(i32::from(v as u16 as i16))
                } else {
                    Err("Value out of 16-bit word range (-32768..65535).".to_string())
                }
            }
        };
    }

    // In ASCII mode, accept raw 1–2 character ASCII text directly
    if fmt == WordDisplayFormat::Ascii && trimmed.is_ascii() && trimmed.len() <= 2 {
        let bytes = trimmed.as_bytes();
        let b0 = bytes.first().copied().unwrap_or(0);
        let b1 = bytes.get(1).copied().unwrap_or(0);
        let packed = u16::from(b0) | (u16::from(b1) << 8);
        return Ok(i32::from(packed as i16));
    }

    Err(format!(
        "Cannot parse '{}'. Use decimal (123, -5), hex (0x1F, H1F), bin (0b1010), or ASCII ('AB').",
        trimmed
    ))
}

/// Exact simulator VM force address for bits within the non-clamped forceable ranges:
/// - `X0..X37` (octal 0..=31) -> `0x00..=0x1F`
/// - `Y0..Y37` (octal 0..=31) -> `0x20..=0x3F`
/// - `M0..M95` -> `0x40..=0x9F`
/// - `M8000..M8031` -> `0xA0..=0xBF`
/// Returns `None` for out-of-range bits or `S` state relays so forcing never aliases another bit.
pub fn exact_force_vm_addr(bank: BitBank, idx: u16) -> Option<u8> {
    match bank {
        BitBank::X if idx <= 31 => Some(idx as u8),
        BitBank::Y if idx <= 31 => Some(0x20 + idx as u8),
        BitBank::M if idx <= 95 => Some(0x40 + idx as u8),
        BitBank::M if (8000..=8031).contains(&idx) => Some(0xA0 + (idx - 8000) as u8),
        _ => None,
    }
}

fn clamp_word_base(base: u16) -> u16 {
    if base >= 8000 {
        base.clamp(8000, 8462)
    } else {
        base.min(7950)
    }
}

fn parse_fx_const_opt(arg: &str) -> Option<i32> {
    let up = arg.trim().to_ascii_uppercase();
    if let Some(h) = up.strip_prefix('H') {
        i32::from_str_radix(h, 16).ok()
    } else {
        parse_int_literal(&up).map(|v| v as i32)
    }
}

/// Discovered Modbus RTU slave target referenced by ladder instructions (`ADPRW`, `FROM`, `TO`, `IVRD`, `IVWR`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProgramModbusTarget {
    slave: u8,
    is_coil: bool,
    start_addr: u16,
    count: u16,
    source_desc: String,
}

fn discover_program_modbus_targets(doc: &Document) -> Vec<ProgramModbusTarget> {
    let mut out = Vec::new();
    fn visit(el: &LadderElement, out: &mut Vec<ProgramModbusTarget>) {
        if el.element_type == TypeTag::Branch {
            for path in &el.branch_paths {
                for sub in path {
                    visit(sub, out);
                }
            }
            return;
        }
        if el.element_type != TypeTag::FxFunc {
            return;
        }
        let Some(fx) = &el.fx_func else {
            return;
        };
        match fx.op {
            FxFuncOp::Adprw => {
                let slave = parse_fx_const_opt(&fx.args[0]).unwrap_or(1).clamp(1, 247) as u8;
                let func = parse_fx_const_opt(&fx.args[1]).unwrap_or(0x03);
                let addr = parse_fx_const_opt(&fx.args[2]).unwrap_or(0).max(0) as u16;
                let count = parse_fx_const_opt(&fx.args[3]).unwrap_or(1).clamp(1, 64) as u16;
                let is_coil = matches!(func, 0x01 | 0x02 | 0x05 | 0x0F);
                out.push(ProgramModbusTarget {
                    slave,
                    is_coil,
                    start_addr: addr,
                    count,
                    source_desc: fx.format_instruction(),
                });
            }
            FxFuncOp::From | FxFuncOp::To => {
                if let Some(m1) = parse_fx_const_opt(&fx.args[0]) {
                    let m1_u16 = m1 as u16;
                    let slave = (m1_u16 & 0xFF) as u8;
                    let func = ((m1_u16 >> 8) & 0xFF) as u8;
                    if slave > 0 {
                        let addr = parse_fx_const_opt(&fx.args[1]).unwrap_or(0).max(0) as u16;
                        let count =
                            parse_fx_const_opt(&fx.args[3]).unwrap_or(1).clamp(1, 64) as u16;
                        let is_coil = matches!(func, 0x01 | 0x02 | 0x05 | 0x0F);
                        out.push(ProgramModbusTarget {
                            slave,
                            is_coil,
                            start_addr: addr,
                            count,
                            source_desc: fx.format_instruction(),
                        });
                    }
                }
            }
            FxFuncOp::Ivrd | FxFuncOp::Ivwr => {
                let slave = parse_fx_const_opt(&fx.args[0]).unwrap_or(1).clamp(1, 247) as u8;
                let param = parse_fx_const_opt(&fx.args[1]).unwrap_or(0).max(0) as u16;
                out.push(ProgramModbusTarget {
                    slave,
                    is_coil: false,
                    start_addr: param,
                    count: 1,
                    source_desc: fx.format_instruction(),
                });
            }
            _ => {}
        }
    }

    for rung in &doc.program.rungs {
        for el in &rung.elements {
            visit(el, &mut out);
        }
    }
    out
}

fn draw_chip(ui: &mut Ui, pal: ThemePalette, label: &str, selected: bool) -> egui::Response {
    let fill = if selected {
        pal.tab_selected_bg
    } else {
        pal.card_bg
    };
    let stroke = if selected {
        Stroke::new(1.1, pal.accent_heading)
    } else {
        Stroke::new(1.0, pal.card_border)
    };
    let text_col = if selected {
        pal.text_primary
    } else {
        pal.rung_text_dim
    };
    ui.add(
        egui::Button::new(RichText::new(label).monospace().strong().size(10.5).color(text_col))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(4))
            .min_size(egui::vec2(34.0, 23.0)),
    )
}

// ============================================================================
// Frameless Modal Dialog Renderer
// ============================================================================

/// Render the Device Memory Batch Monitor frameless modal dialog.
///
/// Emits [`DeviceMonitorAction`] so `app.rs` can route online hardware bit/word writes
/// or display toast feedback cleanly.
pub fn render_device_monitor_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut DeviceMonitorState,
    doc: &mut Document,
    is_sim_mode: bool,
    is_online_mode: bool,
    palette: &ThemePalette,
) -> DeviceMonitorAction {
    if !*open {
        return DeviceMonitorAction::None;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if state.editing_word_addr.is_some() {
            state.editing_word_addr = None;
            state.word_edit_error = None;
        } else {
            *open = false;
            return DeviceMonitorAction::None;
        }
    }

    let pal = *palette;
    let mut action = DeviceMonitorAction::None;
    let mut close_clicked = false;

    let (accent, badge, mode_subtitle) = if is_online_mode {
        (
            DialogAccent::Green,
            "ONLINE",
            "Online Hardware Debug — writes & forces routed live to PLC",
        )
    } else if is_sim_mode {
        (
            DialogAccent::Orange,
            "SIMULATOR",
            "Local PLC Simulator — live memory read/write & virtual Modbus slave",
        )
    } else {
        (
            DialogAccent::Blue,
            "MONITOR",
            "Device Memory Inspector — local simulator image (start Sim or Online for live scans)",
        )
    };

    let content_rect = ctx.content_rect();
    let max_w = (content_rect.width() - 32.0).max(620.0);
    let target_w = 860.0_f32.min(max_w);
    let max_h = (content_rect.height() - 48.0).max(420.0);
    let body_max_h = (max_h - 260.0).clamp(210.0, 420.0);

    let mb_count = doc.simulator.modbus_slave_regs.len() + doc.simulator.modbus_slave_coils.len();
    let mb_tab_label = if mb_count > 0 {
        format!("Modbus RTU Slave ({})", mb_count)
    } else {
        "Modbus RTU Slave (ADPRW)".to_string()
    };

    Window::new("Device Memory Batch Monitor")
        .id(egui::Id::unique("device_monitor_dialog_window"))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_style::dialog_window_frame(pal, accent))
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
                pal,
                accent,
                badge,
                "Device Memory Batch Monitor",
                Some(mode_subtitle),
            ) {
                close_clicked = true;
            }

            let tabs: [(u8, &str, Option<Color32>); 3] = [
                (0, "Word Grid (D Registers)", None),
                (1, "Bit Matrix (X / Y / M / S)", None),
                (2, mb_tab_label.as_str(), None),
            ];
            dialog_style::segmented_tabs(ui, pal, &tabs, &mut state.active_tab);

            match state.active_tab {
                0 => {
                    let tab_act = render_word_grid_tab(
                        ui,
                        state,
                        doc,
                        is_online_mode,
                        pal,
                        body_max_h,
                    );
                    if !matches!(tab_act, DeviceMonitorAction::None) {
                        action = tab_act;
                    }
                }
                1 => {
                    let tab_act = render_bit_matrix_tab(
                        ui,
                        state,
                        doc,
                        is_sim_mode,
                        is_online_mode,
                        pal,
                        body_max_h,
                    );
                    if !matches!(tab_act, DeviceMonitorAction::None) {
                        action = tab_act;
                    }
                }
                _ => {
                    let tab_act = render_modbus_slave_tab(
                        ui,
                        state,
                        doc,
                        is_online_mode,
                        pal,
                        body_max_h,
                    );
                    if !matches!(tab_act, DeviceMonitorAction::None) {
                        action = tab_act;
                    }
                }
            }

            // Footer
            ui.horizontal(|ui| {
                let force_count = doc.simulator.forced_bits.len();
                let footer_info = if force_count > 0 {
                    format!(
                        "Scan #{} · {} active force(s) · Escape to close",
                        doc.simulator.scan_count, force_count
                    )
                } else {
                    format!(
                        "Scan #{} · Sim time {} · Escape to close",
                        doc.simulator.scan_count,
                        doc.simulator.formatted_sim_time()
                    )
                };
                ui.label(
                    RichText::new(footer_info)
                        .monospace()
                        .size(10.0)
                        .color(pal.rung_text_dim),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(dialog_style::secondary_button("Close", pal, 84.0))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });

    if close_clicked {
        state.editing_word_addr = None;
        state.word_edit_error = None;
        *open = false;
    }

    action
}

// ============================================================================
// Tab 0: Word Grid (D Registers)
// ============================================================================

fn render_word_grid_tab(
    ui: &mut Ui,
    state: &mut DeviceMonitorState,
    doc: &mut Document,
    is_online_mode: bool,
    pal: ThemePalette,
    body_max_h: f32,
) -> DeviceMonitorAction {
    let mut action = DeviceMonitorAction::None;

    // 1. Navigation & Format Controls
    dialog_style::dialog_section_card(ui, pal, None, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;

            if ui
                .add(
                    egui::Button::new(RichText::new("◀ -50").monospace().strong().size(10.5))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(egui::vec2(52.0, 24.0)),
                )
                .clicked()
            {
                state.word_base = if state.word_base >= 8000 && state.word_base < 8050 {
                    7950
                } else {
                    state.word_base.saturating_sub(50)
                };
                state.word_base_input = state.word_base.to_string();
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("+50 ▶").monospace().strong().size(10.5))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(egui::vec2(52.0, 24.0)),
                )
                .clicked()
            {
                state.word_base = if state.word_base < 8000 && state.word_base + 50 >= 8000 {
                    8000
                } else {
                    clamp_word_base(state.word_base.saturating_add(50))
                };
                state.word_base_input = state.word_base.to_string();
            }

            ui.separator();

            for &preset in &[0u16, 100, 200, 500, 1000, 8000] {
                let lbl = format!("D{}", preset);
                if draw_chip(ui, pal, &lbl, state.word_base == preset).clicked() {
                    state.word_base = preset;
                    state.word_base_input = preset.to_string();
                }
            }

            ui.separator();
            ui.label(RichText::new("Base D").size(10.5).color(pal.rung_text_dim));
            let base_resp = ui.add(
                egui::TextEdit::singleline(&mut state.word_base_input)
                    .desired_width(56.0)
                    .font(egui::TextStyle::Monospace),
            );
            let go_clicked = ui
                .add(
                    egui::Button::new(RichText::new("Go").size(10.5))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(egui::vec2(30.0, 23.0)),
                )
                .clicked();
            let base_enter =
                base_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if go_clicked || base_enter {
                let cleaned = state
                    .word_base_input
                    .trim()
                    .trim_start_matches(['D', 'd']);
                if let Ok(parsed) = cleaned.parse::<u16>() {
                    state.word_base = clamp_word_base(parsed);
                    state.word_base_input = state.word_base.to_string();
                } else {
                    state.word_base_input = state.word_base.to_string();
                }
            }
        });

        ui.add_space(4.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new("Format:").size(10.5).color(pal.rung_text_dim));
            for fmt in WordDisplayFormat::ALL {
                if draw_chip(ui, pal, fmt.label(), state.word_format == fmt).clicked() {
                    state.word_format = fmt;
                    state.word_edit_error = None;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for &cnt in &[100usize, 50usize] {
                    let lbl = format!("{} regs", cnt);
                    if draw_chip(ui, pal, &lbl, state.word_count == cnt).clicked() {
                        state.word_count = cnt;
                    }
                }
                ui.label(RichText::new("Window:").size(10.5).color(pal.rung_text_dim));
            });
        });
    });

    // 2. Register Grid
    let max_reg = if state.word_base >= 8000 { 8511u16 } else { 7999u16 };
    let step: u16 = if state.word_format == WordDisplayFormat::Dint32 {
        2
    } else {
        1
    };
    let cell_count = if state.word_format == WordDisplayFormat::Dint32 {
        state.word_count / 2
    } else {
        state.word_count
    };
    let cols = 5usize;
    let grid_scroll_h = if state.editing_word_addr.is_some() {
        (body_max_h - 86.0).max(150.0)
    } else {
        body_max_h
    };

    dialog_style::dialog_section_card(ui, pal, None, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("device_monitor_word_grid_scroll")
            .max_height(grid_scroll_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let spacing = 6.0;
                let cell_w = ((avail_w - spacing * (cols as f32 - 1.0)) / cols as f32).max(118.0);
                let cell_h = 44.0;

                egui::Grid::new("device_monitor_d_word_grid")
                    .num_columns(cols)
                    .spacing([spacing, spacing])
                    .show(ui, |ui| {
                        for i in 0..cell_count {
                            let reg_idx = state.word_base.saturating_add((i as u16) * step);
                            if reg_idx > max_reg
                                || (state.word_format == WordDisplayFormat::Dint32
                                    && reg_idx >= max_reg)
                            {
                                break;
                            }
                            let addr = format!("D{}", reg_idx);
                            let val = doc.simulator.read_word(&addr);
                            let next_val = if reg_idx < max_reg {
                                doc.simulator.read_word(&format!("D{}", reg_idx + 1))
                            } else {
                                0
                            };
                            let formatted = format_word_value(val, next_val, state.word_format);
                            let is_nonzero = if state.word_format == WordDisplayFormat::Dint32 {
                                combine_dint32(val, next_val) != 0
                            } else {
                                (val as i16) != 0
                            };
                            let is_selected = state.editing_word_addr == Some(reg_idx);
                            let sym = doc
                                .program
                                .resolve_symbol(&addr)
                                .map(|s| s.to_string())
                                .unwrap_or_default();

                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(cell_w, cell_h), Sense::click());

                            let bg = if is_selected {
                                pal.tab_selected_bg
                            } else if resp.hovered() {
                                pal.rung_badge_hov_bg
                            } else {
                                pal.card_bg
                            };
                            let border = if is_selected {
                                Stroke::new(1.5, pal.accent_heading)
                            } else if is_nonzero {
                                Stroke::new(1.0, pal.accent_heading.gamma_multiply(0.55))
                            } else {
                                Stroke::new(1.0, pal.card_border)
                            };

                            let painter = ui.painter();
                            painter.rect_filled(rect, CornerRadius::same(4), bg);
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(4),
                                border,
                                StrokeKind::Inside,
                            );

                            let reg_header = if state.word_format == WordDisplayFormat::Dint32 {
                                format!("D{}:{}", reg_idx, reg_idx + 1)
                            } else {
                                addr.clone()
                            };
                            painter.text(
                                egui::pos2(rect.min.x + 6.0, rect.min.y + 4.0),
                                egui::Align2::LEFT_TOP,
                                &reg_header,
                                egui::FontId::monospace(9.5),
                                pal.l1_rail,
                            );

                            if !sym.is_empty() {
                                let short_sym = truncate_symbol_label(&sym, 10);
                                painter.text(
                                    egui::pos2(rect.max.x - 6.0, rect.min.y + 4.0),
                                    egui::Align2::RIGHT_TOP,
                                    short_sym,
                                    egui::FontId::proportional(9.0),
                                    pal.rung_text_dim,
                                );
                            }

                            let val_font_size = match state.word_format {
                                WordDisplayFormat::Bin => 9.0,
                                WordDisplayFormat::Ascii => 9.5,
                                _ => 11.5,
                            };
                            let val_col = if is_nonzero {
                                pal.accent_heading
                            } else {
                                pal.rung_text_dim
                            };
                            painter.text(
                                egui::pos2(rect.min.x + 6.0, rect.max.y - 6.0),
                                egui::Align2::LEFT_BOTTOM,
                                &formatted,
                                egui::FontId::monospace(val_font_size),
                                val_col,
                            );

                            if resp.clicked() {
                                state.editing_word_addr = Some(reg_idx);
                                state.editing_word_input = match state.word_format {
                                    WordDisplayFormat::Hex => format!("0x{:04X}", val as u16),
                                    WordDisplayFormat::Dint32 => {
                                        format!("{}", combine_dint32(val, next_val))
                                    }
                                    WordDisplayFormat::Ascii => {
                                        let raw = val as u16;
                                        let lo = (raw & 0xFF) as u8;
                                        let hi = ((raw >> 8) & 0xFF) as u8;
                                        let c0 = if (0x20..=0x7E).contains(&lo) {
                                            lo as char
                                        } else {
                                            ' '
                                        };
                                        let c1 = if (0x20..=0x7E).contains(&hi) {
                                            hi as char
                                        } else {
                                            ' '
                                        };
                                        format!("'{}{}'", c0, c1)
                                    }
                                    _ => format!("{}", val as i16),
                                };
                                state.word_focus_requested = true;
                                state.word_edit_error = None;
                            }

                            let sym_line = if sym.is_empty() {
                                String::new()
                            } else {
                                format!("Symbol: {}\n", sym)
                            };
                            resp.on_hover_text(format!(
                                "{}  (Click to write)\n{}Signed 16: {}  |  Unsigned: {}\nHex: 0x{:04X}  |  Bin: {}\nDINT32 (D{}+D{}): {}\nASCII: {}",
                                addr,
                                sym_line,
                                val as i16,
                                val as u16,
                                val as u16,
                                format_word_value(val, next_val, WordDisplayFormat::Bin),
                                reg_idx,
                                reg_idx + 1,
                                combine_dint32(val, next_val),
                                format_word_value(val, next_val, WordDisplayFormat::Ascii),
                            ));

                            if (i + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                    });
            });
    });

    // 3. Inline Write Editor Strip (when a cell is selected)
    if let Some(target_reg) = state.editing_word_addr {
        let mut commit_val: Option<i32> = None;
        let mut cancel_edit = false;
        let target_label = if state.word_format == WordDisplayFormat::Dint32 {
            format!("Write DINT32 D{}:D{}", target_reg, target_reg + 1)
        } else {
            format!("Write D{}", target_reg)
        };

        dialog_style::dialog_section_card(ui, pal, Some(&target_label), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let edit_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.editing_word_input)
                        .desired_width(185.0)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("Dec, 0xHex, HHex, 0bBin, 'AB'"),
                );
                if state.word_focus_requested {
                    edit_resp.request_focus();
                    state.word_focus_requested = false;
                }
                let enter_commit =
                    edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                if ui
                    .add(dialog_style::primary_button(
                        if is_online_mode { "Write PLC" } else { "Write" },
                        pal,
                        DialogAccent::Green,
                        84.0,
                    ))
                    .clicked()
                    || enter_commit
                {
                    match parse_word_input(&state.editing_word_input, state.word_format) {
                        Ok(parsed) => {
                            commit_val = Some(parsed);
                            state.word_edit_error = None;
                        }
                        Err(e) => {
                            state.word_edit_error = Some(e);
                        }
                    }
                }

                // Quick delta buttons
                let cur_val = if state.word_format == WordDisplayFormat::Dint32 {
                    combine_dint32(
                        doc.simulator.read_word(&format!("D{}", target_reg)),
                        doc.simulator.read_word(&format!("D{}", target_reg + 1)),
                    )
                } else {
                    i32::from(doc.simulator.read_word(&format!("D{}", target_reg)) as i16)
                };
                if ui.button("0").on_hover_text("Zero register").clicked() {
                    commit_val = Some(0);
                }
                if ui.button("-1").on_hover_text("Decrement by 1").clicked() {
                    commit_val = Some(cur_val.wrapping_sub(1));
                }
                if ui.button("+1").on_hover_text("Increment by 1").clicked() {
                    commit_val = Some(cur_val.wrapping_add(1));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(dialog_style::secondary_button("Cancel", pal, 68.0))
                        .clicked()
                    {
                        cancel_edit = true;
                    }
                });
            });

            if let Some(ref err) = state.word_edit_error {
                ui.add_space(3.0);
                ui.label(RichText::new(err).size(10.5).color(pal.accent_danger));
            }
        });

        if let Some(new_val) = commit_val {
            let reg_name = format!("D{}", target_reg);
            if is_online_mode {
                if state.word_format == WordDisplayFormat::Dint32 {
                    let (lo, hi) = split_dint32(new_val);
                    action = DeviceMonitorAction::OnlineWriteDword {
                        lo_addr: format!("D{}", target_reg),
                        hi_addr: format!("D{}", target_reg + 1),
                        lo: lo as i16,
                        hi: hi as i16,
                        value: new_val,
                    };
                } else {
                    action = DeviceMonitorAction::OnlineWriteWord(reg_name, new_val);
                }
            } else {
                if state.word_format == WordDisplayFormat::Dint32 {
                    let (lo, hi) = split_dint32(new_val);
                    doc.simulator.write_word(&format!("D{}", target_reg), lo);
                    doc.simulator
                        .write_word(&format!("D{}", target_reg + 1), hi);
                    doc.simulator.evaluate_conduction_only(&mut doc.program);
                    action = DeviceMonitorAction::Toast(
                        ToastKind::Success,
                        format!("Wrote DINT32 D{}:D{} = {}", target_reg, target_reg + 1, new_val),
                    );
                } else {
                    doc.simulator.write_word(&reg_name, new_val);
                    doc.simulator.evaluate_conduction_only(&mut doc.program);
                    action = DeviceMonitorAction::Toast(
                        ToastKind::Success,
                        format!("Wrote {} = {} (0x{:04X})", reg_name, new_val, new_val as u16),
                    );
                }
            }
            state.editing_word_addr = None;
            state.word_edit_error = None;
        } else if cancel_edit {
            state.editing_word_addr = None;
            state.word_edit_error = None;
        }
    }

    action
}

// ============================================================================
// Tab 1: Bit Matrix (X / Y / M / S)
// ============================================================================

fn render_bit_matrix_tab(
    ui: &mut Ui,
    state: &mut DeviceMonitorState,
    doc: &mut Document,
    is_sim_mode: bool,
    is_online_mode: bool,
    pal: ThemePalette,
    body_max_h: f32,
) -> DeviceMonitorAction {
    let mut action = DeviceMonitorAction::None;
    let mut toggle_bit: Option<(BitBank, u16, bool)> = None;
    let mut force_cmd: Option<(u8, Option<bool>, String)> = None;
    let mut clear_forces = false;

    // 1. Bank & Offset Toolbar
    dialog_style::dialog_section_card(ui, pal, None, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new("Bank:").size(10.5).color(pal.rung_text_dim));
            for bank in BitBank::ALL {
                if draw_chip(ui, pal, bank.label(), state.bit_bank == bank).clicked() {
                    state.bit_bank = bank;
                    state.bit_base = bank.clamp_base(0);
                    state.bit_base_input = if bank.is_octal() {
                        format!("{:o}", state.bit_base)
                    } else {
                        state.bit_base.to_string()
                    };
                }
            }

            if !is_online_mode && !doc.simulator.forced_bits.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let lbl = format!("Clear All Forces ({})", doc.simulator.forced_bits.len());
                    if ui
                        .add(dialog_style::danger_outline_button(&lbl, pal, 130.0))
                        .clicked()
                    {
                        clear_forces = true;
                    }
                });
            }
        });

        ui.add_space(4.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if ui
                .add(
                    egui::Button::new(RichText::new("◀ -64").monospace().strong().size(10.5))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(egui::vec2(52.0, 24.0)),
                )
                .clicked()
            {
                state.bit_base = if state.bit_bank == BitBank::M
                    && state.bit_base >= 8000
                    && state.bit_base < 8064
                {
                    7616
                } else {
                    state.bit_bank.clamp_base(state.bit_base.saturating_sub(64))
                };
                state.bit_base_input = if state.bit_bank.is_octal() {
                    format!("{:o}", state.bit_base)
                } else {
                    state.bit_base.to_string()
                };
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("+64 ▶").monospace().strong().size(10.5))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(egui::vec2(52.0, 24.0)),
                )
                .clicked()
            {
                state.bit_base = if state.bit_bank == BitBank::M
                    && state.bit_base < 8000
                    && state.bit_base + 64 >= 7680
                {
                    8000
                } else {
                    state.bit_bank.clamp_base(state.bit_base.saturating_add(64))
                };
                state.bit_base_input = if state.bit_bank.is_octal() {
                    format!("{:o}", state.bit_base)
                } else {
                    state.bit_base.to_string()
                };
            }

            ui.separator();

            let presets: &[u16] = match state.bit_bank {
                BitBank::X | BitBank::Y => &[0, 64, 128, 192],
                BitBank::M => &[0, 64, 128, 256, 512, 8000],
                BitBank::S => &[0, 64, 128, 256, 512],
            };
            for &p in presets {
                let lbl = if state.bit_bank.is_octal() {
                    format!("{}{:o}", state.bit_bank.prefix(), p)
                } else {
                    format!("{}{}", state.bit_bank.prefix(), p)
                };
                if draw_chip(ui, pal, &lbl, state.bit_base == p).clicked() {
                    state.bit_base = p;
                    state.bit_base_input = if state.bit_bank.is_octal() {
                        format!("{:o}", p)
                    } else {
                        p.to_string()
                    };
                }
            }

            ui.separator();
            let base_hint = if state.bit_bank.is_octal() {
                "Octal"
            } else {
                "Base"
            };
            ui.label(RichText::new(base_hint).size(10.5).color(pal.rung_text_dim));
            let base_resp = ui.add(
                egui::TextEdit::singleline(&mut state.bit_base_input)
                    .desired_width(54.0)
                    .font(egui::TextStyle::Monospace),
            );
            let go_clicked = ui
                .add(
                    egui::Button::new(RichText::new("Go").size(10.5))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(egui::vec2(30.0, 23.0)),
                )
                .clicked();
            if go_clicked
                || (base_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                let clean = state
                    .bit_base_input
                    .trim()
                    .trim_start_matches(|c: char| c.is_ascii_alphabetic());
                let parsed = if state.bit_bank.is_octal() {
                    u16::from_str_radix(clean, 8).ok()
                } else {
                    clean.parse::<u16>().ok()
                };
                if let Some(v) = parsed {
                    let aligned = (v / 8) * 8;
                    state.bit_base = state.bit_bank.clamp_base(aligned);
                }
                state.bit_base_input = if state.bit_bank.is_octal() {
                    format!("{:o}", state.bit_base)
                } else {
                    state.bit_base.to_string()
                };
            }
        });
    });

    // 2. Crisp 8×8 LED Matrix (64 bits)
    let bank = state.bit_bank;
    let base = state.bit_base;

    dialog_style::dialog_section_card(ui, pal, None, |ui| {
        ui.horizontal(|ui| {
            let legend = if is_online_mode {
                "Click any LED cell to send Online Force toggle to PLC"
            } else {
                "Left-click: Toggle bit  ·  Right-click: Force ON / Force OFF / Unforce"
            };
            ui.label(RichText::new(legend).size(10.0).color(pal.rung_text_dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new("● ON")
                        .strong()
                        .size(10.0)
                        .color(pal.accent_ok),
                );
                ui.label(
                    RichText::new("○ OFF")
                        .size(10.0)
                        .color(pal.rung_text_dim),
                );
                ui.label(
                    RichText::new("[F] FORCED")
                        .strong()
                        .size(10.0)
                        .color(pal.accent_warn),
                );
            });
        });

        ui.add_space(6.0);

        egui::ScrollArea::vertical()
            .id_salt("device_monitor_bit_matrix_scroll")
            .max_height((body_max_h - 36.0).max(180.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let row_hdr_w = 78.0;
                let spacing = 5.0;
                let cell_w = ((avail_w - row_hdr_w - spacing * 8.0) / 8.0).max(66.0);
                let cell_h = 34.0;

                egui::Grid::new("device_monitor_8x8_bit_grid")
                    .num_columns(9)
                    .spacing([spacing, spacing])
                    .show(ui, |ui| {
                        // Column Header Row
                        ui.label(
                            RichText::new(if bank.is_octal() { "OCTAL" } else { "RANGE" })
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(pal.rung_text_dim),
                        );
                        for col in 0..8u16 {
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(format!("+{}", col))
                                        .monospace()
                                        .strong()
                                        .size(9.5)
                                        .color(pal.rung_text_dim),
                                );
                            });
                        }
                        ui.end_row();

                        // 8 Rows × 8 Columns = 64 bits
                        for row in 0..8u16 {
                            let row_start = base.saturating_add(row * 8);
                            let row_end = row_start.saturating_add(7);
                            let row_lbl = format!(
                                "{}–{}",
                                bank.format_addr(row_start),
                                bank.format_addr(row_end)
                            );
                            ui.add_sized(
                                [row_hdr_w, cell_h],
                                egui::Label::new(
                                    RichText::new(row_lbl)
                                        .monospace()
                                        .strong()
                                        .size(10.0)
                                        .color(pal.rung_text_dim),
                                ),
                            );

                            for col in 0..8u16 {
                                let idx = row_start.saturating_add(col);
                                if !bank.is_valid_index(idx) {
                                    ui.add_sized(
                                        [cell_w, cell_h],
                                        egui::Label::new(
                                            RichText::new("—")
                                                .size(10.0)
                                                .color(pal.rung_text_dim.gamma_multiply(0.5)),
                                        ),
                                    );
                                    continue;
                                }

                                let addr = bank.format_addr(idx);
                                let is_on = doc.simulator.get_var_value(&addr);
                                let vm_addr = exact_force_vm_addr(bank, idx);
                                let forced = vm_addr.and_then(|a| doc.simulator.is_bit_forced(a));
                                let sym = doc
                                    .program
                                    .resolve_symbol(&addr)
                                    .map(|s| s.to_string())
                                    .unwrap_or_default();

                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(cell_w, cell_h),
                                    Sense::click(),
                                );

                                let bg = if is_on {
                                    pal.accent_ok.gamma_multiply(0.18)
                                } else if resp.hovered() {
                                    pal.rung_badge_hov_bg
                                } else {
                                    pal.card_bg
                                };
                                let border = if forced.is_some() {
                                    Stroke::new(1.5, pal.accent_warn)
                                } else if is_on {
                                    Stroke::new(1.2, pal.accent_ok)
                                } else if resp.hovered() {
                                    Stroke::new(1.0, pal.accent_heading)
                                } else {
                                    Stroke::new(1.0, pal.card_border)
                                };

                                let painter = ui.painter();
                                painter.rect_filled(rect, CornerRadius::same(4), bg);
                                painter.rect_stroke(
                                    rect,
                                    CornerRadius::same(4),
                                    border,
                                    StrokeKind::Inside,
                                );

                                // LED Dot
                                let led_center = egui::pos2(rect.min.x + 11.0, rect.center().y);
                                let led_radius = 4.5;
                                if is_on {
                                    painter.circle_filled(
                                        led_center,
                                        led_radius + 2.0,
                                        pal.accent_ok.gamma_multiply(0.28),
                                    );
                                    painter.circle_filled(led_center, led_radius, pal.accent_ok);
                                } else {
                                    painter.circle_filled(
                                        led_center,
                                        led_radius,
                                        pal.pill_bg,
                                    );
                                    painter.circle_stroke(
                                        led_center,
                                        led_radius,
                                        Stroke::new(1.0, pal.card_border),
                                    );
                                }

                                // Address label
                                painter.text(
                                    egui::pos2(rect.min.x + 21.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    &addr,
                                    egui::FontId::monospace(10.5),
                                    if is_on {
                                        pal.text_primary
                                    } else {
                                        pal.rung_text_dim
                                    },
                                );

                                // Forced badge `F`
                                if forced.is_some() {
                                    painter.text(
                                        egui::pos2(rect.max.x - 5.0, rect.min.y + 3.0),
                                        egui::Align2::RIGHT_TOP,
                                        "F",
                                        egui::FontId::monospace(9.0),
                                        pal.accent_warn,
                                    );
                                }

                                if resp.clicked() {
                                    toggle_bit = Some((bank, idx, !is_on));
                                }

                                if !is_online_mode {
                                    if let Some(vma) = vm_addr {
                                        let addr_ctx = addr.clone();
                                        resp.context_menu(|ui| {
                                            ui.label(
                                                RichText::new(format!("Bit {}", addr_ctx)).strong(),
                                            );
                                            if ui.button("Force ON (1)").clicked() {
                                                force_cmd =
                                                    Some((vma, Some(true), addr_ctx.clone()));
                                                ui.close();
                                            }
                                            if ui.button("Force OFF (0)").clicked() {
                                                force_cmd =
                                                    Some((vma, Some(false), addr_ctx.clone()));
                                                ui.close();
                                            }
                                            if forced.is_some()
                                                && ui.button("Release Force").clicked()
                                            {
                                                force_cmd = Some((vma, None, addr_ctx.clone()));
                                                ui.close();
                                            }
                                        });
                                    }
                                }

                                let state_txt = if is_on { "ON (1)" } else { "OFF (0)" };
                                let force_txt = match forced {
                                    Some(true) => "\nForced: ON",
                                    Some(false) => "\nForced: OFF",
                                    None => "",
                                };
                                let sym_txt = if sym.is_empty() {
                                    String::new()
                                } else {
                                    format!("\nSymbol: {}", sym)
                                };
                                let hint_txt = if is_online_mode {
                                    "\nClick: Send Online Force"
                                } else if is_sim_mode {
                                    "\nClick: Toggle · Right-Click: Force/Unforce"
                                } else {
                                    "\nClick: Toggle in Simulator image"
                                };
                                resp.on_hover_text(format!(
                                    "{}: {}{}{}{}",
                                    addr, state_txt, sym_txt, force_txt, hint_txt
                                ));
                            }
                            ui.end_row();
                        }
                    });
            });
    });

    // Apply deferred bit mutations
    if clear_forces {
        doc.clear_all_forces();
        action = DeviceMonitorAction::Toast(
            ToastKind::Info,
            "Cleared all active bit forces".to_string(),
        );
    } else if let Some((vma, state_opt, addr_str)) = force_cmd {
        match state_opt {
            Some(val) => {
                doc.force_bit(vma, val);
                action = DeviceMonitorAction::Toast(
                    ToastKind::Info,
                    format!("Forced {} {}", addr_str, if val { "ON" } else { "OFF" }),
                );
            }
            None => {
                doc.unforce_bit(vma);
                action = DeviceMonitorAction::Toast(
                    ToastKind::Info,
                    format!("Released force on {}", addr_str),
                );
            }
        }
    } else if let Some((b, idx, new_val)) = toggle_bit {
        let addr = b.format_addr(idx);
        if is_online_mode {
            action = DeviceMonitorAction::OnlineForceBit(addr, new_val);
        } else {
            if let Some(vma) = exact_force_vm_addr(b, idx) {
                if doc.simulator.is_bit_forced(vma).is_some() {
                    doc.force_bit(vma, new_val);
                } else {
                    doc.simulator.set_var_value(&addr, new_val);
                    doc.simulator.evaluate_conduction_only(&mut doc.program);
                }
            } else {
                doc.simulator.set_var_value(&addr, new_val);
                doc.simulator.evaluate_conduction_only(&mut doc.program);
            }
        }
    }

    action
}

// ============================================================================
// Tab 2: Virtual Modbus RTU Slave Viewer (`ADPRW` / `FROM` / `TO` Sim)
// ============================================================================

fn render_modbus_slave_tab(
    ui: &mut Ui,
    state: &mut DeviceMonitorState,
    doc: &mut Document,
    is_online_mode: bool,
    pal: ThemePalette,
    body_max_h: f32,
) -> DeviceMonitorAction {
    let mut action = DeviceMonitorAction::None;

    let prog_targets = discover_program_modbus_targets(doc);

    // Collect all active + program-configured slave IDs
    let mut slave_ids: BTreeSet<u8> = BTreeSet::new();
    for &(sid, _) in doc.simulator.modbus_slave_regs.keys() {
        slave_ids.insert(sid);
    }
    for &(sid, _) in doc.simulator.modbus_slave_coils.keys() {
        slave_ids.insert(sid);
    }
    for t in &prog_targets {
        slave_ids.insert(t.slave);
    }

    if is_online_mode {
        dialog_style::dialog_status_banner(
            ui,
            pal,
            DialogAccent::Blue,
            "Virtual Modbus RTU Slave (Local Simulator Memory)",
            Some("Inspect & inject virtual slave holding registers and coils used by Simulator ADPRW / FROM / TO instructions."),
        );
    }

    // 1. Slave Filter & Quick Seed Controls
    dialog_style::dialog_section_card(ui, pal, None, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new("Slave ID:").size(10.5).color(pal.rung_text_dim));
            if draw_chip(ui, pal, "All", state.modbus_filter_slave.is_none()).clicked() {
                state.modbus_filter_slave = None;
            }
            for &sid in &slave_ids {
                let lbl = format!("Slave #{}", sid);
                if draw_chip(ui, pal, &lbl, state.modbus_filter_slave == Some(sid)).clicked() {
                    state.modbus_filter_slave = Some(sid);
                    state.modbus_add_slave = sid;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if ui
                    .add_enabled(
                        !doc.simulator.modbus_slave_regs.is_empty()
                            || !doc.simulator.modbus_slave_coils.is_empty(),
                        dialog_style::danger_outline_button("Clear Slave Mem", pal, 112.0),
                    )
                    .clicked()
                {
                    doc.simulator.modbus_slave_regs.clear();
                    doc.simulator.modbus_slave_coils.clear();
                    action = DeviceMonitorAction::Toast(
                        ToastKind::Info,
                        "Cleared virtual Modbus RTU slave memory".to_string(),
                    );
                }

                if !prog_targets.is_empty() {
                    if ui
                        .add(dialog_style::primary_button(
                            "Seed From Program",
                            pal,
                            DialogAccent::Blue,
                            124.0,
                        ))
                        .on_hover_text("Pre-populate virtual slave registers/coils referenced by ADPRW / FROM / TO in the ladder")
                        .clicked()
                    {
                        let mut seeded = 0usize;
                        for t in &prog_targets {
                            for off in 0..t.count {
                                let addr = t.start_addr.wrapping_add(off);
                                if t.is_coil {
                                    doc.simulator
                                        .modbus_slave_coils
                                        .entry((t.slave, addr))
                                        .or_insert_with(|| {
                                            seeded += 1;
                                            false
                                        });
                                } else {
                                    doc.simulator
                                        .modbus_slave_regs
                                        .entry((t.slave, addr))
                                        .or_insert_with(|| {
                                            seeded += 1;
                                            1000 + i32::from(off)
                                        });
                                }
                            }
                        }
                        action = DeviceMonitorAction::Toast(
                            ToastKind::Success,
                            format!("Seeded {} Modbus slave slot(s) from program", seeded),
                        );
                    }
                }

                if ui
                    .add(dialog_style::secondary_button(
                        "Seed Slave #1 (0..3)",
                        pal,
                        126.0,
                    ))
                    .on_hover_text("Quick-seed Slave #1 holding regs 0..3 with sample values (100..400)")
                    .clicked()
                {
                    for off in 0..4u16 {
                        doc.simulator
                            .modbus_slave_regs
                            .entry((1, off))
                            .or_insert((i32::from(off) + 1) * 100);
                    }
                    action = DeviceMonitorAction::Toast(
                        ToastKind::Success,
                        "Seeded Slave #1 Holding Registers 0..3".to_string(),
                    );
                }
            });
        });

        if !prog_targets.is_empty() {
            ui.add_space(4.0);
            let summary: Vec<String> = prog_targets
                .iter()
                .take(4)
                .map(|t| t.source_desc.clone())
                .collect();
            let more = if prog_targets.len() > 4 {
                format!(" (+{} more)", prog_targets.len() - 4)
            } else {
                String::new()
            };
            ui.label(
                RichText::new(format!("Program Modbus ops: {}{}", summary.join("  ·  "), more))
                    .monospace()
                    .size(10.0)
                    .color(pal.accent_heading),
            );
        }
    });

    // 2. Quick-Add / Inject Register or Coil Bar
    dialog_style::dialog_section_card(ui, pal, Some("Inject / Add Virtual Slave Value"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new("Slave:").size(10.5).color(pal.rung_text_dim));
            ui.add(
                egui::DragValue::new(&mut state.modbus_add_slave)
                    .range(1..=247)
                    .speed(1.0),
            );

            ui.label(RichText::new("Type:").size(10.5).color(pal.rung_text_dim));
            if draw_chip(ui, pal, "Holding Reg (4x)", !state.modbus_add_is_coil).clicked() {
                state.modbus_add_is_coil = false;
            }
            if draw_chip(ui, pal, "Coil (0x)", state.modbus_add_is_coil).clicked() {
                state.modbus_add_is_coil = true;
            }

            ui.label(RichText::new("Addr:").size(10.5).color(pal.rung_text_dim));
            ui.add(
                egui::DragValue::new(&mut state.modbus_add_addr)
                    .range(0..=65535)
                    .speed(1.0),
            );

            ui.label(RichText::new("Value:").size(10.5).color(pal.rung_text_dim));
            if state.modbus_add_is_coil {
                let lbl = if state.modbus_add_coil_val {
                    "ON (1)"
                } else {
                    "OFF (0)"
                };
                if draw_chip(ui, pal, lbl, state.modbus_add_coil_val).clicked() {
                    state.modbus_add_coil_val = !state.modbus_add_coil_val;
                }
            } else {
                ui.add(
                    egui::DragValue::new(&mut state.modbus_add_reg_val)
                        .range(-32768..=65535)
                        .speed(1.0),
                );
            }

            if ui
                .add(dialog_style::primary_button(
                    "Set Value",
                    pal,
                    DialogAccent::Green,
                    82.0,
                ))
                .clicked()
            {
                let key = (state.modbus_add_slave, state.modbus_add_addr);
                if state.modbus_add_is_coil {
                    doc.simulator
                        .modbus_slave_coils
                        .insert(key, state.modbus_add_coil_val);
                    action = DeviceMonitorAction::Toast(
                        ToastKind::Success,
                        format!(
                            "Set Slave #{} Coil {} = {}",
                            key.0,
                            key.1,
                            if state.modbus_add_coil_val { "ON" } else { "OFF" }
                        ),
                    );
                } else {
                    let v = i32::from(state.modbus_add_reg_val as i16);
                    doc.simulator.modbus_slave_regs.insert(key, v);
                    action = DeviceMonitorAction::Toast(
                        ToastKind::Success,
                        format!("Set Slave #{} Reg {} = {} (0x{:04X})", key.0, key.1, v, v as u16),
                    );
                }
            }
        });
    });

    // 3. Sorted Live Holding Registers & Coils Tables
    let sorted_regs: BTreeMap<(u8, u16), i32> = doc
        .simulator
        .modbus_slave_regs
        .iter()
        .filter(|(&(sid, _), _)| {
            state
                .modbus_filter_slave
                .map_or(true, |filter| filter == sid)
        })
        .map(|(&k, &v)| (k, v))
        .collect();

    let sorted_coils: BTreeMap<(u8, u16), bool> = doc
        .simulator
        .modbus_slave_coils
        .iter()
        .filter(|(&(sid, _), _)| {
            state
                .modbus_filter_slave
                .map_or(true, |filter| filter == sid)
        })
        .map(|(&k, &v)| (k, v))
        .collect();

    let mut reg_updates: Vec<((u8, u16), i32)> = Vec::new();
    let mut reg_deletes: Vec<(u8, u16)> = Vec::new();
    let mut coil_toggles: Vec<((u8, u16), bool)> = Vec::new();
    let mut coil_deletes: Vec<(u8, u16)> = Vec::new();

    let tables_h = (body_max_h - 90.0).max(150.0);

    ui.columns(2, |cols| {
        // Left Column: Holding Registers (4x)
        dialog_style::dialog_section_card(
            &mut cols[0],
            pal,
            Some(&format!("Holding Registers (4x) — {}", sorted_regs.len())),
            |ui| {
                if sorted_regs.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        ui.label(
                            RichText::new("No holding registers yet.")
                                .size(11.0)
                                .color(pal.rung_text_dim),
                        );
                        ui.label(
                            RichText::new("Run ADPRW FC06/FC10 or click Seed above.")
                                .size(10.0)
                                .color(pal.rung_text_dim),
                        );
                        ui.add_space(20.0);
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("modbus_slave_regs_scroll")
                        .max_height(tables_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("modbus_slave_regs_grid")
                                .num_columns(5)
                                .striped(true)
                                .spacing([8.0, 5.0])
                                .show(ui, |ui| {
                                    for h in ["SLAVE", "ADDR", "DEC VALUE", "HEX", ""] {
                                        ui.label(
                                            RichText::new(h)
                                                .strong()
                                                .size(9.5)
                                                .color(pal.rung_text_dim),
                                        );
                                    }
                                    ui.end_row();

                                    for (&(sid, addr), &val) in &sorted_regs {
                                        ui.label(
                                            RichText::new(format!("#{}", sid))
                                                .monospace()
                                                .strong()
                                                .size(10.5)
                                                .color(pal.accent_heading),
                                        );
                                        ui.label(
                                            RichText::new(format!("{} (0x{:04X})", addr, addr))
                                                .monospace()
                                                .size(10.5)
                                                .color(pal.text_primary),
                                        );
                                        let mut edit_v = val as i16 as i32;
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut edit_v)
                                                    .range(-32768..=32767)
                                                    .speed(1.0),
                                            )
                                            .changed()
                                        {
                                            reg_updates.push(((sid, addr), edit_v));
                                        }
                                        ui.label(
                                            RichText::new(format!("0x{:04X}", val as u16))
                                                .monospace()
                                                .size(10.5)
                                                .color(pal.rung_text_dim),
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("✕")
                                                        .size(9.5)
                                                        .color(pal.accent_danger),
                                                )
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE),
                                            )
                                            .on_hover_text("Remove register entry")
                                            .clicked()
                                        {
                                            reg_deletes.push((sid, addr));
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
            },
        );

        // Right Column: Coils (0x)
        dialog_style::dialog_section_card(
            &mut cols[1],
            pal,
            Some(&format!("Coils (0x) — {}", sorted_coils.len())),
            |ui| {
                if sorted_coils.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        ui.label(
                            RichText::new("No coils yet.")
                                .size(11.0)
                                .color(pal.rung_text_dim),
                        );
                        ui.label(
                            RichText::new("Run ADPRW FC01/FC05 or inject a Coil above.")
                                .size(10.0)
                                .color(pal.rung_text_dim),
                        );
                        ui.add_space(20.0);
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("modbus_slave_coils_scroll")
                        .max_height(tables_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("modbus_slave_coils_grid")
                                .num_columns(4)
                                .striped(true)
                                .spacing([8.0, 5.0])
                                .show(ui, |ui| {
                                    for h in ["SLAVE", "COIL ADDR", "STATE", ""] {
                                        ui.label(
                                            RichText::new(h)
                                                .strong()
                                                .size(9.5)
                                                .color(pal.rung_text_dim),
                                        );
                                    }
                                    ui.end_row();

                                    for (&(sid, addr), &bit) in &sorted_coils {
                                        ui.label(
                                            RichText::new(format!("#{}", sid))
                                                .monospace()
                                                .strong()
                                                .size(10.5)
                                                .color(pal.accent_heading),
                                        );
                                        ui.label(
                                            RichText::new(format!("{} (0x{:04X})", addr, addr))
                                                .monospace()
                                                .size(10.5)
                                                .color(pal.text_primary),
                                        );
                                        let btn_lbl = if bit { "● ON (1)" } else { "○ OFF (0)" };
                                        let btn_col = if bit {
                                            pal.accent_ok
                                        } else {
                                            pal.rung_text_dim
                                        };
                                        let btn_fill = if bit {
                                            pal.accent_ok.gamma_multiply(0.18)
                                        } else {
                                            pal.card_bg
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(btn_lbl)
                                                        .monospace()
                                                        .strong()
                                                        .size(10.0)
                                                        .color(btn_col),
                                                )
                                                .fill(btn_fill)
                                                .stroke(Stroke::new(
                                                    1.0,
                                                    if bit { pal.accent_ok } else { pal.card_border },
                                                ))
                                                .corner_radius(CornerRadius::same(4))
                                                .min_size(egui::vec2(74.0, 22.0)),
                                            )
                                            .clicked()
                                        {
                                            coil_toggles.push(((sid, addr), !bit));
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("✕")
                                                        .size(9.5)
                                                        .color(pal.accent_danger),
                                                )
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE),
                                            )
                                            .on_hover_text("Remove coil entry")
                                            .clicked()
                                        {
                                            coil_deletes.push((sid, addr));
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
            },
        );
    });

    for (k, v) in reg_updates {
        doc.simulator.modbus_slave_regs.insert(k, v);
    }
    for k in reg_deletes {
        doc.simulator.modbus_slave_regs.remove(&k);
    }
    for (k, v) in coil_toggles {
        doc.simulator.modbus_slave_coils.insert(k, v);
    }
    for k in coil_deletes {
        doc.simulator.modbus_slave_coils.remove(&k);
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dint32_combine_and_split_roundtrip() {
        // Matches simulation.rs DMOV K80000 -> lo=14464, hi=1
        assert_eq!(combine_dint32(14464, 1), 80_000);
        assert_eq!(split_dint32(80_000), (14464, 1));

        for sample in [0, 1, -1, 32_767, -32_768, 123_456_789, -987_654_321, i32::MIN, i32::MAX] {
            let (lo, hi) = split_dint32(sample);
            assert_eq!(combine_dint32(lo, hi), sample);
        }
    }

    #[test]
    fn word_formatting_and_input_parsing() {
        assert_eq!(format_word_value(1234, 0, WordDisplayFormat::Dec), "1234");
        assert_eq!(format_word_value(-5, 0, WordDisplayFormat::Dec), "-5");
        assert_eq!(format_word_value(0x3081, 0, WordDisplayFormat::Hex), "0x3081");
        assert_eq!(
            format_word_value(0xA50F, 0, WordDisplayFormat::Bin),
            "1010_0101_0000_1111"
        );
        assert_eq!(
            format_word_value(14464, 1, WordDisplayFormat::Dint32),
            "80000"
        );
        // 'A' (0x41) low byte, 'B' (0x42) high byte -> 0x4241
        assert_eq!(
            format_word_value(0x4241, 0, WordDisplayFormat::Ascii),
            "'AB' (41 42)"
        );

        assert_eq!(parse_word_input("1234", WordDisplayFormat::Dec).unwrap(), 1234);
        assert_eq!(parse_word_input("-42", WordDisplayFormat::Dec).unwrap(), -42);
        assert_eq!(parse_word_input("K100", WordDisplayFormat::Dec).unwrap(), 100);
        assert_eq!(parse_word_input("H3081", WordDisplayFormat::Hex).unwrap(), 0x3081);
        assert_eq!(parse_word_input("0xFFFF", WordDisplayFormat::Hex).unwrap(), -1);
        assert_eq!(
            parse_word_input("80000", WordDisplayFormat::Dint32).unwrap(),
            80_000
        );
        assert_eq!(
            parse_word_input("'AB'", WordDisplayFormat::Ascii).unwrap(),
            0x4241
        );
        assert_eq!(
            parse_word_input("AB", WordDisplayFormat::Ascii).unwrap(),
            0x4241
        );
        assert!(parse_word_input("not_a_number", WordDisplayFormat::Dec).is_err());
    }

    #[test]
    fn bit_bank_octal_formatting_and_exact_force_ranges() {
        assert_eq!(BitBank::X.format_addr(0), "X0");
        assert_eq!(BitBank::X.format_addr(8), "X10");
        assert_eq!(BitBank::Y.format_addr(15), "Y17");
        assert_eq!(BitBank::M.format_addr(8013), "M8013");
        assert_eq!(BitBank::S.format_addr(20), "S20");

        assert_eq!(exact_force_vm_addr(BitBank::X, 0), Some(0x00));
        assert_eq!(exact_force_vm_addr(BitBank::X, 31), Some(0x1F));
        assert_eq!(exact_force_vm_addr(BitBank::X, 32), None);
        assert_eq!(exact_force_vm_addr(BitBank::Y, 0), Some(0x20));
        assert_eq!(exact_force_vm_addr(BitBank::Y, 32), None);
        assert_eq!(exact_force_vm_addr(BitBank::M, 95), Some(0x9F));
        assert_eq!(exact_force_vm_addr(BitBank::M, 96), None);
        assert_eq!(exact_force_vm_addr(BitBank::M, 8000), Some(0xA0));
        assert_eq!(exact_force_vm_addr(BitBank::M, 8031), Some(0xBF));
        assert_eq!(exact_force_vm_addr(BitBank::M, 8032), None);
        assert_eq!(exact_force_vm_addr(BitBank::S, 0), None);
    }

    #[test]
    fn discovers_modbus_adprw_targets_from_program() {
        use fxladder_core::Rung;

        let mut doc = Document::new_empty();
        let mut wr = LadderElement::new_fx_func(1, FxFuncOp::Adprw);
        wr.fx_func.as_mut().unwrap().args = [
            "K1".into(),
            "H06".into(),
            "K0".into(),
            "K1".into(),
            "D20".into(),
        ];
        let mut rd = LadderElement::new_fx_func(2, FxFuncOp::Adprw);
        rd.fx_func.as_mut().unwrap().args = [
            "K1".into(),
            "H03".into(),
            "K0".into(),
            "K2".into(),
            "D10".into(),
        ];
        let mut coil = LadderElement::new_fx_func(3, FxFuncOp::Adprw);
        coil.fx_func.as_mut().unwrap().args = [
            "K2".into(),
            "H05".into(),
            "K4".into(),
            "K1".into(),
            "M0".into(),
        ];
        doc.program.rungs = vec![Rung::with_elements(0, vec![wr, rd, coil])];

        let targets = discover_program_modbus_targets(&doc);
        assert_eq!(targets.len(), 3);
        assert_eq!((targets[0].slave, targets[0].is_coil, targets[0].start_addr, targets[0].count), (1, false, 0, 1));
        assert_eq!((targets[1].slave, targets[1].is_coil, targets[1].start_addr, targets[1].count), (1, false, 0, 2));
        assert_eq!((targets[2].slave, targets[2].is_coil, targets[2].start_addr, targets[2].count), (2, true, 4, 1));
    }

    #[test]
    fn truncate_symbol_label_is_utf8_safe_and_dint32_split_matches_online_action() {
        // Multi-byte Thai UTF-8 symbol (> 10 chars and > 10 bytes) must never panic
        assert_eq!(truncate_symbol_label("อุณหภูมิ", 10), "อุณหภูมิ");
        let truncated = truncate_symbol_label("อุณหภูมิห้องเครื่อง", 10);
        assert_eq!(truncated.chars().count(), 10);
        assert!(truncated.ends_with('…'));

        // DINT32 80_000 splits cleanly into (lo=14464, hi=1) and recombines identically
        let (lo, hi) = split_dint32(80_000);
        assert_eq!(lo as i16, 14464);
        assert_eq!(hi as i16, 1);
        assert_eq!(combine_dint32(lo, hi), 80_000);
    }
}
