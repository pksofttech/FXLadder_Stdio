//! Pure-Rust standalone SVG schematic exporter for IEC 61131-3 / Mitsubishi FX3U Ladder Diagrams.
//!
//! Zero external dependencies — emits clean, print-ready or dark-themed `<svg>` documents
//! with power rails, contacts, coils, timers, counters, FX3U applied instructions, parallel
//! branches, multi-line rung comments, and an optional Global Symbol & I/O Mapping table.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::ladder::{
    CoilMode, ContactMode, LadderElement, LadderProgram, Rung, TypeTag,
};

/// Configuration options for [`export_program_to_svg`].
#[derive(Debug, Clone)]
pub struct SvgExportOptions {
    pub title: String,
    pub include_symbol_table: bool,
    pub dark_theme: bool,
}

impl Default for SvgExportOptions {
    fn default() -> Self {
        Self {
            title: "FXLadder Studio Schematic".to_string(),
            include_symbol_table: true,
            dark_theme: false,
        }
    }
}

/// Escape XML special characters (`&`, `<`, `>`, `"`, `'`) for safe SVG text/attribute embedding.
pub fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

const CANVAS_WIDTH: f32 = 1100.0;
const RAIL_L1_X: f32 = 60.0;
const RAIL_L2_X: f32 = 1040.0;
const HEADER_HEIGHT: f32 = 76.0;
const ROW_STEP: f32 = 78.0;
const COMMENT_LINE_HEIGHT: f32 = 16.0;
const RUNG_HEADER_BASE: f32 = 28.0;
const RUNG_TOP_PAD: f32 = 24.0;
const RUNG_BOTTOM_PAD: f32 = 24.0;
const RUNG_GAP: f32 = 10.0;
const MARGIN_BOTTOM: f32 = 32.0;

struct ThemeColors {
    bg: &'static str,
    header_bg: &'static str,
    header_border: &'static str,
    rung_card_bg: &'static str,
    rung_card_border: &'static str,
    badge_bg: &'static str,
    badge_text: &'static str,
    rail: &'static str,
    wire: &'static str,
    symbol_stroke: &'static str,
    box_fill: &'static str,
    box_header_fill: &'static str,
    text_primary: &'static str,
    text_secondary: &'static str,
    text_comment: &'static str,
    accent: &'static str,
    table_header_bg: &'static str,
    table_row_alt: &'static str,
    table_border: &'static str,
}

impl ThemeColors {
    fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                bg: "#12161c",
                header_bg: "#1a2029",
                header_border: "#2d3748",
                rung_card_bg: "#161b22",
                rung_card_border: "#26303d",
                badge_bg: "#1f6feb",
                badge_text: "#ffffff",
                rail: "#58a6ff",
                wire: "#c9d1d9",
                symbol_stroke: "#e6edf3",
                box_fill: "#1c2430",
                box_header_fill: "#263345",
                text_primary: "#f0f6fc",
                text_secondary: "#8b949e",
                text_comment: "#7ee787",
                accent: "#58a6ff",
                table_header_bg: "#212936",
                table_row_alt: "#181f28",
                table_border: "#2d3748",
            }
        } else {
            Self {
                bg: "#ffffff",
                header_bg: "#f4f6f9",
                header_border: "#cbd5e1",
                rung_card_bg: "#fcfdff",
                rung_card_border: "#e2e8f0",
                badge_bg: "#1d4ed8",
                badge_text: "#ffffff",
                rail: "#1e3a8a",
                wire: "#1e293b",
                symbol_stroke: "#0f172a",
                box_fill: "#f8fafc",
                box_header_fill: "#e2e8f0",
                text_primary: "#0f172a",
                text_secondary: "#475569",
                text_comment: "#15803d",
                accent: "#1d4ed8",
                table_header_bg: "#e2e8f0",
                table_row_alt: "#f8fafc",
                table_border: "#cbd5e1",
            }
        }
    }
}

struct SymbolTableRow {
    address: String,
    symbol: String,
    kind: String,
    comment: String,
}

fn collect_symbol_table_rows(program: &LadderProgram) -> Vec<SymbolTableRow> {
    let mut rows = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for io in &program.io_mappings {
        let raw_addr = if !io.iec_address.trim().is_empty() {
            &io.iec_address
        } else {
            &io.plc_address
        };
        let addr = LadderProgram::canonical_address(raw_addr);
        if addr.is_empty() {
            continue;
        }
        let key = addr.to_ascii_uppercase();
        if seen.insert(key) {
            let sym = program
                .symbols
                .get_symbol(&addr)
                .map(str::to_string)
                .unwrap_or_else(|| io.symbol.clone());
            let comment = program
                .symbols
                .get_record(&addr)
                .filter(|r| !r.comment.trim().is_empty())
                .map(|r| r.comment.clone())
                .unwrap_or_else(|| io.description.clone());
            let kind = if io.is_input {
                "INPUT (BOOL)".to_string()
            } else {
                "OUTPUT (BOOL)".to_string()
            };
            rows.push(SymbolTableRow {
                address: addr,
                symbol: sym,
                kind,
                comment,
            });
        }
    }

    for rec in &program.symbols.records {
        let addr = LadderProgram::canonical_address(&rec.address);
        if addr.is_empty() {
            continue;
        }
        let key = addr.to_ascii_uppercase();
        if seen.insert(key) {
            let kind = infer_device_kind(&addr, &rec.data_type);
            rows.push(SymbolTableRow {
                address: addr,
                symbol: rec.symbol.clone(),
                kind,
                comment: rec.comment.clone(),
            });
        }
    }

    rows
}

fn infer_device_kind(addr: &str, data_type: &str) -> String {
    let upper = addr.trim().to_ascii_uppercase();
    let dt = if data_type.trim().is_empty() {
        "BOOL"
    } else {
        data_type.trim()
    };
    if upper.starts_with('X') {
        format!("INPUT ({})", dt)
    } else if upper.starts_with('Y') {
        format!("OUTPUT ({})", dt)
    } else if upper.starts_with('M') {
        format!("RELAY ({})", dt)
    } else if upper.starts_with('T') {
        "TIMER (TON)".to_string()
    } else if upper.starts_with('C') {
        "COUNTER (CTU)".to_string()
    } else if upper.starts_with('D') {
        "DATA REG (INT16)".to_string()
    } else {
        dt.to_string()
    }
}

/// Number of vertical sub-rows needed to render an element (1 for leaf elements, sum of branch paths for branches).
fn element_row_span(el: &LadderElement) -> usize {
    if el.element_type == TypeTag::Branch {
        if el.branch_paths.is_empty() {
            1
        } else {
            el.branch_paths
                .iter()
                .map(|path| path_row_span(path))
                .sum::<usize>()
                .max(1)
        }
    } else {
        1
    }
}

fn path_row_span(path: &[LadderElement]) -> usize {
    path.iter().map(element_row_span).max().unwrap_or(1)
}

/// Natural pixel width of a single element (before any horizontal compression).
fn element_natural_width(el: &LadderElement) -> f32 {
    match el.element_type {
        TypeTag::Contact => 116.0,
        TypeTag::Coil => 116.0,
        TypeTag::Ton | TypeTag::Ctu => 152.0,
        TypeTag::FxFunc => {
            let text_len = el
                .fx_func
                .as_ref()
                .map(|f| f.format_instruction().len())
                .unwrap_or(6);
            ((text_len as f32) * 7.8 + 36.0).clamp(136.0, 260.0)
        }
        TypeTag::Wire | TypeTag::OpenCircuit => 76.0,
        TypeTag::Comment => 136.0,
        TypeTag::Branch => {
            let inner_max = el
                .branch_paths
                .iter()
                .map(|p| path_natural_width(p))
                .fold(96.0_f32, f32::max);
            inner_max + 36.0
        }
    }
}

fn path_natural_width(path: &[LadderElement]) -> f32 {
    if path.is_empty() {
        return 72.0;
    }
    path.iter().map(element_natural_width).sum()
}

fn is_output_tail_element(el: &LadderElement) -> bool {
    matches!(
        el.element_type,
        TypeTag::Coil | TypeTag::Ton | TypeTag::Ctu | TypeTag::FxFunc
    )
}

fn comment_lines(comment: &str) -> Vec<&str> {
    let trimmed = comment.trim();
    if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.lines().collect()
    }
}

fn compute_rung_layout(rung: &Rung) -> (f32, f32, usize) {
    let lines = comment_lines(&rung.comment).len();
    let header_h = RUNG_HEADER_BASE + (lines as f32) * COMMENT_LINE_HEIGHT;
    let rows = path_row_span(&rung.elements);
    let body_h = RUNG_TOP_PAD + (rows as f32) * ROW_STEP + RUNG_BOTTOM_PAD;
    (header_h, body_h, rows)
}

fn resolve_element_symbol<'a>(program: &'a LadderProgram, el: &'a LadderElement) -> &'a str {
    if let Some(sym) = program.resolve_user_symbol(&el.name) {
        let trimmed = sym.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case(&el.name) {
            return trimmed;
        }
    }
    if !el.symbol.trim().is_empty() && !el.symbol.eq_ignore_ascii_case(&el.name) {
        return el.symbol.trim();
    }
    if let Some(tag) = crate::special_regs::special_register_auto_tag(&el.name) {
        return tag;
    }
    ""
}

fn draw_line(svg: &mut String, x1: f32, y1: f32, x2: f32, y2: f32, stroke: &str, width: f32) {
    let _ = writeln!(
        svg,
        r#"  <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{}" stroke-width="{:.1}" stroke-linecap="round"/>"#,
        x1, y1, x2, y2, stroke, width
    );
}

fn draw_element(
    svg: &mut String,
    program: &LadderProgram,
    el: &LadderElement,
    x: f32,
    y_wire: f32,
    w: f32,
    colors: &ThemeColors,
) {
    let cx = x + w * 0.5;
    let sym = resolve_element_symbol(program, el);

    match el.element_type {
        TypeTag::Contact => {
            let half_gap = 11.0;
            let bar_h = 15.0;
            // Lead-in and lead-out wires
            draw_line(svg, x, y_wire, cx - half_gap, y_wire, colors.wire, 2.0);
            draw_line(svg, cx + half_gap, y_wire, x + w, y_wire, colors.wire, 2.0);
            // Parallel contact bars
            draw_line(
                svg,
                cx - half_gap,
                y_wire - bar_h,
                cx - half_gap,
                y_wire + bar_h,
                colors.symbol_stroke,
                2.4,
            );
            draw_line(
                svg,
                cx + half_gap,
                y_wire - bar_h,
                cx + half_gap,
                y_wire + bar_h,
                colors.symbol_stroke,
                2.4,
            );
            // Contact modifier
            match el.contact_mode {
                ContactMode::NormallyOpen => {}
                ContactMode::NormallyClosed => {
                    draw_line(
                        svg,
                        cx - 7.0,
                        y_wire + 11.0,
                        cx + 7.0,
                        y_wire - 11.0,
                        colors.symbol_stroke,
                        2.0,
                    );
                }
                ContactMode::RisingEdge => {
                    let _ = writeln!(
                        svg,
                        r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="14" font-weight="700" fill="{}">↑</text>"#,
                        cx,
                        y_wire + 5.0,
                        colors.accent
                    );
                }
                ContactMode::FallingEdge => {
                    let _ = writeln!(
                        svg,
                        r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="14" font-weight="700" fill="{}">↓</text>"#,
                        cx,
                        y_wire + 5.0,
                        colors.accent
                    );
                }
            }
            // Address above, symbol below
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="12" font-weight="700" fill="{}">{}</text>"#,
                cx,
                y_wire - 21.0,
                colors.text_primary,
                escape_xml(&el.name)
            );
            if !sym.is_empty() {
                let _ = writeln!(
                    svg,
                    r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="10.5" fill="{}">{}</text>"#,
                    cx,
                    y_wire + 30.0,
                    colors.text_secondary,
                    escape_xml(sym)
                );
            }
        }
        TypeTag::Coil => {
            let half_gap = 15.0;
            draw_line(svg, x, y_wire, cx - half_gap, y_wire, colors.wire, 2.0);
            draw_line(svg, cx + half_gap, y_wire, x + w, y_wire, colors.wire, 2.0);
            // Left and right parentheses arcs: ( )
            let _ = writeln!(
                svg,
                r#"  <path d="M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1}" fill="none" stroke="{}" stroke-width="2.4" stroke-linecap="round"/>"#,
                cx - 9.0,
                y_wire - 14.0,
                cx - 19.0,
                y_wire,
                cx - 9.0,
                y_wire + 14.0,
                colors.symbol_stroke
            );
            let _ = writeln!(
                svg,
                r#"  <path d="M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1}" fill="none" stroke="{}" stroke-width="2.4" stroke-linecap="round"/>"#,
                cx + 9.0,
                y_wire - 14.0,
                cx + 19.0,
                y_wire,
                cx + 9.0,
                y_wire + 14.0,
                colors.symbol_stroke
            );
            match el.coil_mode {
                CoilMode::Normal => {}
                CoilMode::SetLatch => {
                    let _ = writeln!(
                        svg,
                        r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="12" font-weight="700" fill="{}">S</text>"#,
                        cx,
                        y_wire + 4.5,
                        colors.accent
                    );
                }
                CoilMode::ResetUnlatch => {
                    let _ = writeln!(
                        svg,
                        r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="12" font-weight="700" fill="{}">R</text>"#,
                        cx,
                        y_wire + 4.5,
                        colors.accent
                    );
                }
            }
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="12" font-weight="700" fill="{}">{}</text>"#,
                cx,
                y_wire - 21.0,
                colors.text_primary,
                escape_xml(&el.name)
            );
            if !sym.is_empty() {
                let _ = writeln!(
                    svg,
                    r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="10.5" fill="{}">{}</text>"#,
                    cx,
                    y_wire + 30.0,
                    colors.text_secondary,
                    escape_xml(sym)
                );
            }
        }
        TypeTag::Ton | TypeTag::Ctu => {
            let box_w = (w - 20.0).max(92.0);
            let box_h = 52.0;
            let bx = cx - box_w * 0.5;
            let by = y_wire - box_h * 0.5;
            draw_line(svg, x, y_wire, bx, y_wire, colors.wire, 2.0);
            draw_line(svg, bx + box_w, y_wire, x + w, y_wire, colors.wire, 2.0);

            let (kind_lbl, preset_lbl) = if el.element_type == TypeTag::Ton {
                ("TON", format!("PT={}ms", el.preset_value))
            } else {
                ("CTU", format!("PV={}", el.preset_value))
            };
            let _ = writeln!(
                svg,
                r#"  <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="4" fill="{}" stroke="{}" stroke-width="1.8"/>"#,
                bx, by, box_w, box_h, colors.box_fill, colors.symbol_stroke
            );
            let _ = writeln!(
                svg,
                r#"  <rect x="{:.1}" y="{:.1}" width="{:.1}" height="18" rx="3" fill="{}"/>"#,
                bx + 1.0,
                by + 1.0,
                box_w - 2.0,
                colors.box_header_fill
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11" font-weight="700" fill="{}">{}  {}</text>"#,
                cx,
                by + 13.5,
                colors.accent,
                kind_lbl,
                escape_xml(&el.name)
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11" font-weight="600" fill="{}">{}</text>"#,
                cx,
                by + 33.0,
                colors.text_primary,
                escape_xml(&preset_lbl)
            );
            if !sym.is_empty() {
                let _ = writeln!(
                    svg,
                    r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="9.5" fill="{}">{}</text>"#,
                    cx,
                    by + 46.5,
                    colors.text_secondary,
                    escape_xml(sym)
                );
            }
        }
        TypeTag::FxFunc => {
            let box_w = (w - 16.0).max(96.0);
            let box_h = 44.0;
            let bx = cx - box_w * 0.5;
            let by = y_wire - box_h * 0.5;
            draw_line(svg, x, y_wire, bx, y_wire, colors.wire, 2.0);
            draw_line(svg, bx + box_w, y_wire, x + w, y_wire, colors.wire, 2.0);

            let instr = el
                .fx_func
                .as_ref()
                .map(|f| f.format_instruction())
                .unwrap_or_else(|| el.name.clone());
            let _ = writeln!(
                svg,
                r#"  <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="4" fill="{}" stroke="{}" stroke-width="1.8"/>"#,
                bx, by, box_w, box_h, colors.box_fill, colors.accent
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="10" font-weight="700" fill="{}">FNC</text>"#,
                cx,
                by + 14.0,
                colors.text_secondary
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11.5" font-weight="700" fill="{}">{}</text>"#,
                cx,
                by + 31.0,
                colors.text_primary,
                escape_xml(&instr)
            );
            if let Some(ref fx) = el.fx_func {
                let mut seen: Vec<String> = Vec::new();
                let mut op_tags: Vec<String> = Vec::new();
                for arg in fx.active_args() {
                    let trimmed = arg.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let canon = LadderProgram::canonical_address(trimmed);
                    if seen.iter().any(|s| s == &canon) {
                        continue;
                    }
                    if let Some(sym) = program.resolve_symbol(&canon) {
                        if !sym.is_empty() {
                            seen.push(canon.clone());
                            op_tags.push(format!("{}:{}", canon, sym));
                        }
                    }
                }
                if !op_tags.is_empty() {
                    let tag_line = op_tags.join("  ");
                    let _ = writeln!(
                        svg,
                        r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="9.0" fill="{}">{}</text>"#,
                        cx,
                        by + box_h + 12.0,
                        colors.text_secondary,
                        escape_xml(&tag_line)
                    );
                }
            }
        }
        TypeTag::Wire => {
            draw_line(svg, x, y_wire, x + w, y_wire, colors.wire, 2.0);
        }
        TypeTag::OpenCircuit => {
            draw_line(svg, x, y_wire, cx - 10.0, y_wire, colors.wire, 2.0);
            draw_line(svg, cx + 10.0, y_wire, x + w, y_wire, colors.wire, 2.0);
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="10" fill="{}">OPEN</text>"#,
                cx,
                y_wire - 8.0,
                colors.text_secondary
            );
        }
        TypeTag::Comment => {
            draw_line(svg, x, y_wire, x + w, y_wire, colors.wire, 1.4);
            let note = if !el.comment.trim().is_empty() {
                el.comment.trim()
            } else {
                el.name.trim()
            };
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="10.5" font-style="italic" fill="{}">{}</text>"#,
                cx,
                y_wire - 8.0,
                colors.text_comment,
                escape_xml(note)
            );
        }
        TypeTag::Branch => {
            if el.branch_paths.is_empty() {
                draw_line(svg, x, y_wire, x + w, y_wire, colors.wire, 2.0);
                return;
            }
            let left_bar_x = x + 14.0;
            let right_bar_x = x + w - 14.0;
            let inner_w = (right_bar_x - left_bar_x).max(40.0);

            // Connect outer horizontal stubs to vertical split/merge bars
            draw_line(svg, x, y_wire, left_bar_x, y_wire, colors.wire, 2.0);
            draw_line(svg, right_bar_x, y_wire, x + w, y_wire, colors.wire, 2.0);

            let mut cur_y = y_wire;
            let mut last_row_y = y_wire;
            for path in &el.branch_paths {
                last_row_y = cur_y;
                if path.is_empty() {
                    draw_line(svg, left_bar_x, cur_y, right_bar_x, cur_y, colors.wire, 2.0);
                } else {
                    let nat_sum = path_natural_width(path).max(1.0);
                    let scale = if nat_sum > inner_w {
                        inner_w / nat_sum
                    } else {
                        1.0
                    };
                    let mut px = left_bar_x;
                    for sub in path {
                        let sw = element_natural_width(sub) * scale;
                        draw_element(svg, program, sub, px, cur_y, sw, colors);
                        px += sw;
                    }
                    if px < right_bar_x {
                        draw_line(svg, px, cur_y, right_bar_x, cur_y, colors.wire, 2.0);
                    }
                }
                let span = path_row_span(path);
                cur_y += (span as f32) * ROW_STEP;
            }

            // Vertical split & merge bars spanning from top branch wire to bottom branch wire
            if last_row_y > y_wire {
                draw_line(svg, left_bar_x, y_wire, left_bar_x, last_row_y, colors.wire, 2.2);
                draw_line(
                    svg,
                    right_bar_x,
                    y_wire,
                    right_bar_x,
                    last_row_y,
                    colors.wire,
                    2.2,
                );
            }
        }
    }
}

/// Export a [`LadderProgram`] to a standalone SVG 1.1 schematic document.
pub fn export_program_to_svg(program: &LadderProgram, options: &SvgExportOptions) -> String {
    let colors = ThemeColors::for_theme(options.dark_theme);

    // Precompute rung geometry
    let rung_layouts: Vec<(f32, f32, usize)> =
        program.rungs.iter().map(compute_rung_layout).collect();

    let mut total_y = HEADER_HEIGHT + 16.0;
    let mut rung_y_positions = Vec::with_capacity(program.rungs.len());
    for &(hdr_h, body_h, _) in &rung_layouts {
        rung_y_positions.push(total_y);
        total_y += hdr_h + body_h + RUNG_GAP;
    }

    let sym_rows = if options.include_symbol_table {
        collect_symbol_table_rows(program)
    } else {
        Vec::new()
    };

    let table_y_start = total_y + 12.0;
    let table_row_h = 24.0;
    let table_header_h = 28.0;
    let table_title_h = 30.0;
    if !sym_rows.is_empty() {
        total_y = table_y_start
            + table_title_h
            + table_header_h
            + (sym_rows.len() as f32) * table_row_h
            + 16.0;
    }
    let total_height = (total_y + MARGIN_BOTTOM).max(240.0);

    let title_text = if options.title.trim().is_empty() {
        &program.title
    } else {
        &options.title
    };

    let mut svg = String::with_capacity(8192);
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.0}" height="{:.0}" viewBox="0 0 {:.0} {:.0}">"#,
        CANVAS_WIDTH, total_height, CANVAS_WIDTH, total_height
    );
    let _ = writeln!(
        svg,
        r#"  <style>text {{ font-family: "JetBrains Mono", "Consolas", "DejaVu Sans Mono", monospace; }}</style>"#
    );
    // Background
    let _ = writeln!(
        svg,
        r#"  <rect x="0" y="0" width="{:.0}" height="{:.0}" fill="{}"/>"#,
        CANVAS_WIDTH, total_height, colors.bg
    );

    // Header block
    let _ = writeln!(
        svg,
        r#"  <rect x="20" y="12" width="{:.0}" height="{:.0}" rx="6" fill="{}" stroke="{}" stroke-width="1.2"/>"#,
        CANVAS_WIDTH - 40.0,
        HEADER_HEIGHT - 16.0,
        colors.header_bg,
        colors.header_border
    );
    let _ = writeln!(
        svg,
        r#"  <text x="36" y="38" font-size="18" font-weight="700" fill="{}">{}</text>"#,
        colors.text_primary,
        escape_xml(title_text)
    );
    let _ = writeln!(
        svg,
        r#"  <text x="36" y="58" font-size="12" fill="{}">Target: {}  |  Networks: {}</text>"#,
        colors.text_secondary,
        escape_xml(&program.hardware),
        program.rungs.len()
    );
    let _ = writeln!(
        svg,
        r#"  <text x="{:.1}" y="58" text-anchor="end" font-size="11" fill="{}">L1 ({:.0}) — L2 ({:.0})</text>"#,
        CANVAS_WIDTH - 36.0,
        colors.text_secondary,
        RAIL_L1_X,
        RAIL_L2_X
    );

    // Render each rung
    for (idx, rung) in program.rungs.iter().enumerate() {
        let rung_top = rung_y_positions[idx];
        let (hdr_h, body_h, _) = rung_layouts[idx];
        let card_h = hdr_h + body_h;

        let _ = writeln!(svg, r#"  <!-- Rung R{} -->"#, idx);
        // Rung card frame
        let _ = writeln!(
            svg,
            r#"  <rect x="20" y="{:.1}" width="{:.0}" height="{:.1}" rx="5" fill="{}" stroke="{}" stroke-width="1"/>"#,
            rung_top,
            CANVAS_WIDTH - 40.0,
            card_h,
            colors.rung_card_bg,
            colors.rung_card_border
        );

        // Rung badge
        let badge_y = rung_top + 7.0;
        let _ = writeln!(
            svg,
            r#"  <rect x="30" y="{:.1}" width="44" height="20" rx="4" fill="{}"/>"#,
            badge_y, colors.badge_bg
        );
        let _ = writeln!(
            svg,
            r#"  <text x="52" y="{:.1}" text-anchor="middle" font-size="11.5" font-weight="700" fill="{}">R{}</text>"#,
            badge_y + 14.0,
            colors.badge_text,
            idx
        );

        // Multi-line comment
        let lines = comment_lines(&rung.comment);
        for (li, line) in lines.iter().enumerate() {
            let cy = badge_y + 14.0 + (li as f32) * COMMENT_LINE_HEIGHT;
            let _ = writeln!(
                svg,
                r#"  <text x="84" y="{:.1}" font-size="11.5" fill="{}">{}</text>"#,
                cy,
                colors.text_comment,
                escape_xml(line)
            );
        }

        // Power rails L1 and L2 spanning the rung body
        let body_top = rung_top + hdr_h;
        let rail_y1 = body_top + 6.0;
        let rail_y2 = body_top + body_h - 6.0;
        let y_wire = body_top + RUNG_TOP_PAD + ROW_STEP * 0.5;

        draw_line(&mut svg, RAIL_L1_X, rail_y1, RAIL_L1_X, rail_y2, colors.rail, 3.0);
        draw_line(&mut svg, RAIL_L2_X, rail_y1, RAIL_L2_X, rail_y2, colors.rail, 3.0);

        // Elements layout
        if rung.elements.is_empty() {
            draw_line(&mut svg, RAIL_L1_X, y_wire, RAIL_L2_X, y_wire, colors.wire, 1.8);
        } else {
            let avail_w = RAIL_L2_X - RAIL_L1_X;
            // Right-align the final element near L2 if it is an output element (Coil, Ton, Ctu, FxFunc)
            let has_right_tail = rung
                .elements
                .last()
                .is_some_and(is_output_tail_element);

            let (left_elems, right_elem): (&[LadderElement], Option<&LadderElement>) =
                if has_right_tail {
                    let split = rung.elements.len() - 1;
                    (&rung.elements[..split], Some(&rung.elements[split]))
                } else {
                    (&rung.elements[..], None)
                };

            let left_nat: f32 = left_elems.iter().map(element_natural_width).sum();
            let right_nat: f32 = right_elem.map(element_natural_width).unwrap_or(0.0);
            let total_nat = left_nat + right_nat;
            let scale = if total_nat > avail_w && total_nat > 0.0 {
                avail_w / total_nat
            } else {
                1.0
            };

            let mut cur_x = RAIL_L1_X;
            for el in left_elems {
                let ew = element_natural_width(el) * scale;
                draw_element(&mut svg, program, el, cur_x, y_wire, ew, &colors);
                cur_x += ew;
            }

            if let Some(rel) = right_elem {
                let rw = element_natural_width(rel) * scale;
                let right_x = (RAIL_L2_X - rw).max(cur_x);
                if right_x > cur_x {
                    draw_line(&mut svg, cur_x, y_wire, right_x, y_wire, colors.wire, 2.0);
                }
                draw_element(&mut svg, program, rel, right_x, y_wire, rw, &colors);
                if right_x + rw < RAIL_L2_X {
                    draw_line(&mut svg, right_x + rw, y_wire, RAIL_L2_X, y_wire, colors.wire, 2.0);
                }
            } else if cur_x < RAIL_L2_X {
                draw_line(&mut svg, cur_x, y_wire, RAIL_L2_X, y_wire, colors.wire, 2.0);
            }
        }
    }

    // Optional Global Symbol Table & I/O Mapping
    if !sym_rows.is_empty() {
        let tx = 20.0;
        let tw = CANVAS_WIDTH - 40.0;
        let mut y = table_y_start;

        let _ = writeln!(
            svg,
            r#"  <text x="{:.1}" y="{:.1}" font-size="14" font-weight="700" fill="{}">Global Symbol Table &amp; I/O Mapping ({})</text>"#,
            tx + 4.0,
            y + 20.0,
            colors.text_primary,
            sym_rows.len()
        );
        y += table_title_h;

        // Column X offsets
        let col_addr = tx + 12.0;
        let col_sym = tx + 140.0;
        let col_type = tx + 360.0;
        let col_comment = tx + 540.0;

        // Header row
        let _ = writeln!(
            svg,
            r#"  <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="{}" stroke="{}" stroke-width="1"/>"#,
            tx, y, tw, table_header_h, colors.table_header_bg, colors.table_border
        );
        let hdr_text_y = y + 18.0;
        for (cx, label) in [
            (col_addr, "Address"),
            (col_sym, "Symbol"),
            (col_type, "Direction / Type"),
            (col_comment, "Comment"),
        ] {
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" font-size="11.5" font-weight="700" fill="{}">{}</text>"#,
                cx, hdr_text_y, colors.text_primary, label
            );
        }
        y += table_header_h;

        for (ri, row) in sym_rows.iter().enumerate() {
            let row_fill = if ri % 2 == 1 {
                colors.table_row_alt
            } else {
                colors.rung_card_bg
            };
            let _ = writeln!(
                svg,
                r#"  <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="{}" stroke="{}" stroke-width="0.7"/>"#,
                tx, y, tw, table_row_h, row_fill, colors.table_border
            );
            let ty = y + 16.0;
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" font-size="11" font-weight="700" fill="{}">{}</text>"#,
                col_addr,
                ty,
                colors.accent,
                escape_xml(&row.address)
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" font-size="11" fill="{}">{}</text>"#,
                col_sym,
                ty,
                colors.text_primary,
                escape_xml(&row.symbol)
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" font-size="10.5" fill="{}">{}</text>"#,
                col_type,
                ty,
                colors.text_secondary,
                escape_xml(&row.kind)
            );
            let _ = writeln!(
                svg,
                r#"  <text x="{:.1}" y="{:.1}" font-size="10.5" fill="{}">{}</text>"#,
                col_comment,
                ty,
                colors.text_secondary,
                escape_xml(&row.comment)
            );
            y += table_row_h;
        }
    }

    svg.push_str("</svg>\n");
    svg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::FxFuncOp;

    #[test]
    fn escape_xml_handles_all_special_chars() {
        assert_eq!(
            escape_xml(r#"A & B < C > D "E" 'F'"#),
            "A &amp; B &lt; C &gt; D &quot;E&quot; &apos;F&apos;"
        );
    }

    #[test]
    fn exports_demo_program_with_valid_svg_envelope_and_symbols() {
        let prog = LadderProgram::new_demo_program();
        let svg = export_program_to_svg(&prog, &SvgExportOptions::default());

        assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg""#));
        assert!(svg.trim_end().ends_with("</svg>"));
        assert!(svg.contains("FXLadder Studio Schematic"));
        assert!(svg.contains("R0"));
        assert!(svg.contains("R1"));
        assert!(svg.contains("R2"));
        assert!(svg.contains("START_PB"));
        assert!(svg.contains("MOTOR_RUN"));
        assert!(svg.contains("PT=3000ms"));
        assert!(svg.contains("Global Symbol Table &amp; I/O Mapping"));
    }

    #[test]
    fn xml_escapes_comments_and_titles() {
        let mut prog = LadderProgram::new_empty();
        prog.rungs[0].comment = "Line 1 <A & B>\nLine 2 \"quoted\" 'single'".to_string();
        let opts = SvgExportOptions {
            title: "Motor <1> & Pump \"A\"".to_string(),
            include_symbol_table: false,
            dark_theme: true,
        };
        let svg = export_program_to_svg(&prog, &opts);

        assert!(svg.contains("Motor &lt;1&gt; &amp; Pump &quot;A&quot;"));
        assert!(svg.contains("Line 1 &lt;A &amp; B&gt;"));
        assert!(svg.contains("Line 2 &quot;quoted&quot; &apos;single&apos;"));
        assert!(!svg.contains("Global Symbol Table"));
        assert!(svg.contains("#12161c")); // dark background
    }

    #[test]
    fn renders_branches_ctu_and_fx_func() {
        let mut prog = LadderProgram::new_empty();
        let id1 = prog.alloc_id();
        let id2 = prog.alloc_id();
        let id3 = prog.alloc_id();
        let id4 = prog.alloc_id();
        let id5 = prog.alloc_id();
        let branch = LadderElement::new_branch(
            id1,
            vec![
                vec![LadderElement::new_contact(id2, "X0", "IN_A", ContactMode::RisingEdge)],
                vec![LadderElement::new_contact(id3, "X1", "IN_B", ContactMode::FallingEdge)],
            ],
        );
        let ctu = LadderElement::new_ctu(id4, "C0", "BATCH_CNT", 12);
        let mut fx = LadderElement::new_fx_func(id5, FxFuncOp::Mov);
        if let Some(ref mut params) = fx.fx_func {
            params.args[0] = "K10".into();
            params.args[1] = "D0".into();
        }
        prog.rungs[0].elements = vec![branch, ctu, fx];

        let svg = export_program_to_svg(&prog, &SvgExportOptions::default());
        assert!(svg.contains("↑"));
        assert!(svg.contains("↓"));
        assert!(svg.contains("CTU"));
        assert!(svg.contains("PV=12"));
        assert!(svg.contains("MOV K10 D0"));
    }
}
