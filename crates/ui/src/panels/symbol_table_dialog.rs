//! Global Symbol & I/O Table Manager Dialog with CSV Import/Export.
//!
//! Provides a GX Works2 / Excel-friendly spreadsheet editor over `doc.program.symbols`
//! (`GlobalSymbolTable`) with device-prefix filtering, duplicate-symbol / duplicate-address
//! detection, ladder auto-discovery ("Sync From Ladder"), and RFC 4180 CSV Import/Export.

use std::collections::{HashMap, HashSet};

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Ui, Window};
use fxladder_core::{Document, LadderElement, LadderProgram, SymbolRecord, TypeTag};

use crate::canvas::ToastKind;
use crate::panels::dialog_style::{self, DialogAccent};
use crate::theme::ThemePalette;

/// Device-family filter chips for the Global Symbol Table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SymbolPrefixFilter {
    #[default]
    All,
    X,
    Y,
    M,
    S,
    T,
    C,
    D,
}

impl SymbolPrefixFilter {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::X,
        Self::Y,
        Self::M,
        Self::S,
        Self::T,
        Self::C,
        Self::D,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::X => "X",
            Self::Y => "Y",
            Self::M => "M",
            Self::S => "S",
            Self::T => "T",
            Self::C => "C",
            Self::D => "D",
        }
    }

    pub fn matches_address(self, addr: &str) -> bool {
        if self == Self::All {
            return true;
        }
        let first = addr.trim().chars().next().map(|c| c.to_ascii_uppercase());
        match self {
            Self::All => true,
            Self::X => first == Some('X'),
            Self::Y => first == Some('Y'),
            Self::M => first == Some('M'),
            Self::S => first == Some('S'),
            Self::T => first == Some('T'),
            Self::C => first == Some('C'),
            Self::D => first == Some('D'),
        }
    }
}

/// Persistent UI state for the Global Symbol & I/O Table dialog.
#[derive(Debug, Default)]
pub struct SymbolTableDialogState {
    pub search_filter: String,
    pub prefix_filter: SymbolPrefixFilter,
    pub new_address: String,
    pub new_symbol: String,
    pub new_comment: String,
    /// Index into `doc.program.symbols.records` currently being edited inline.
    pub editing_row_idx: Option<usize>,
    pub edit_address: String,
    pub edit_symbol: String,
    pub edit_comment: String,
    /// Inline validation error banner text for the add/edit row.
    pub inline_error: Option<String>,
}

impl SymbolTableDialogState {
    pub fn cancel_edit(&mut self) {
        self.editing_row_idx = None;
        self.edit_address.clear();
        self.edit_symbol.clear();
        self.edit_comment.clear();
        self.inline_error = None;
    }
}

// ============================================================================
// Pure Device Address Validation, Sorting & CSV Import/Export Helpers
// ============================================================================

/// Validate and normalize a Mitsubishi FX1N / FX3U device address (`X`, `Y`, `M`, `S`, `T`, `C`, `D`).
///
/// - `X0..X377` (octal)
/// - `Y0..Y377` (octal)
/// - `M0..M7679` or `M8000..M8255`
/// - `S0..S4095`
/// - `T0..T511`
/// - `C0..C255`
/// - `D0..D7999` or `D8000..D8511`
pub fn validate_and_normalize_address(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Address cannot be empty.".to_string());
    }
    let upper = trimmed.to_ascii_uppercase();
    let mut chars = upper.chars();
    let pfx = chars
        .next()
        .ok_or_else(|| "Address cannot be empty.".to_string())?;
    let rest = chars.as_str();

    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!(
            "Invalid PLC address '{}'. Expected prefix X/Y/M/S/T/C/D followed by digits.",
            trimmed
        ));
    }

    match pfx {
        'X' | 'Y' => {
            if rest.chars().any(|c| c == '8' || c == '9') {
                return Err(format!(
                    "Invalid octal address '{}': {} devices use octal digits 0–7 only.",
                    trimmed, pfx
                ));
            }
            let oct = usize::from_str_radix(rest, 8)
                .map_err(|_| format!("Invalid octal address '{}'.", trimmed))?;
            if oct > 0o377 {
                return Err(format!(
                    "Address '{}' exceeds FX3U octal range ({}0–{}377).",
                    trimmed, pfx, pfx
                ));
            }
            Ok(format!("{}{:o}", pfx, oct))
        }
        'M' => {
            let n = rest
                .parse::<usize>()
                .map_err(|_| format!("Invalid M address '{}'.", trimmed))?;
            if n <= 7679 || (8000..=8255).contains(&n) {
                Ok(format!("M{}", n))
            } else {
                Err(format!(
                    "Address '{}' exceeds FX3U range (M0–M7679, M8000–M8255).",
                    trimmed
                ))
            }
        }
        'S' => {
            let n = rest
                .parse::<usize>()
                .map_err(|_| format!("Invalid S address '{}'.", trimmed))?;
            if n <= 4095 {
                Ok(format!("S{}", n))
            } else {
                Err(format!(
                    "Address '{}' exceeds FX3U state relay range (S0–S4095).",
                    trimmed
                ))
            }
        }
        'T' => {
            let n = rest
                .parse::<usize>()
                .map_err(|_| format!("Invalid T address '{}'.", trimmed))?;
            if n <= 511 {
                Ok(format!("T{}", n))
            } else {
                Err(format!(
                    "Address '{}' exceeds FX3U timer range (T0–T511).",
                    trimmed
                ))
            }
        }
        'C' => {
            let n = rest
                .parse::<usize>()
                .map_err(|_| format!("Invalid C address '{}'.", trimmed))?;
            if n <= 255 {
                Ok(format!("C{}", n))
            } else {
                Err(format!(
                    "Address '{}' exceeds FX3U counter range (C0–C255).",
                    trimmed
                ))
            }
        }
        'D' => {
            let n = rest
                .parse::<usize>()
                .map_err(|_| format!("Invalid D address '{}'.", trimmed))?;
            if n <= 7999 || (8000..=8511).contains(&n) {
                Ok(format!("D{}", n))
            } else {
                Err(format!(
                    "Address '{}' exceeds FX3U data register range (D0–D7999, D8000–D8511).",
                    trimmed
                ))
            }
        }
        _ => Err(format!(
            "Unsupported device prefix '{}' in '{}'. Allowed: X, Y, M, S, T, C, D.",
            pfx, trimmed
        )),
    }
}

/// Infer standard IEC/FX data type string from a device address.
pub fn infer_data_type(addr: &str) -> &'static str {
    match addr.trim().chars().next().map(|c| c.to_ascii_uppercase()) {
        Some('D') => "WORD",
        Some('T') => "TIMER",
        Some('C') => "COUNTER",
        _ => "BOOL",
    }
}

/// Canonicalize an address for comparison/deduplication (falls back to `LadderProgram::canonical_address`).
fn normalize_key(addr: &str) -> String {
    validate_and_normalize_address(addr).unwrap_or_else(|_| LadderProgram::canonical_address(addr))
}

/// Deterministic device sort key: `(family_rank, numeric_index, uppercase_addr)`.
fn address_sort_key(addr: &str) -> (u8, usize, String) {
    let norm = normalize_key(addr);
    let mut chars = norm.chars();
    let pfx = chars.next().unwrap_or('Z');
    let rest = chars.as_str();
    let rank = match pfx {
        'X' => 0,
        'Y' => 1,
        'M' => 2,
        'S' => 3,
        'T' => 4,
        'C' => 5,
        'D' => 6,
        _ => 7,
    };
    let num = match pfx {
        'X' | 'Y' => usize::from_str_radix(rest, 8).unwrap_or(usize::MAX),
        _ => rest.parse::<usize>().unwrap_or(usize::MAX),
    };
    (rank, num, norm)
}

/// RFC 4180 CSV field escaping (GX Works2 / Excel friendly).
fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        let mut out = String::with_capacity(field.len() + 2);
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        field.to_string()
    }
}

/// Parse RFC 4180 CSV text into `(1_based_line_number, fields)` rows.
fn parse_csv_rows(input: &str) -> Result<Vec<(usize, Vec<String>)>, String> {
    let src = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut rows: Vec<(usize, Vec<String>)> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_field = String::new();
    let mut in_quotes = false;
    let mut field_started_quoted = false;
    let mut row_start_line = 1usize;
    let mut line_no = 1usize;

    let mut chars = src.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current_field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                if ch == '\n' {
                    line_no += 1;
                }
                current_field.push(ch);
            }
        } else {
            match ch {
                '"' if current_field.is_empty() && !field_started_quoted => {
                    in_quotes = true;
                    field_started_quoted = true;
                }
                ',' => {
                    current_row.push(std::mem::take(&mut current_field));
                    field_started_quoted = false;
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push((row_start_line, std::mem::take(&mut current_row)));
                    field_started_quoted = false;
                    line_no += 1;
                    row_start_line = line_no;
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut current_field));
                    rows.push((row_start_line, std::mem::take(&mut current_row)));
                    field_started_quoted = false;
                    line_no += 1;
                    row_start_line = line_no;
                }
                other => {
                    current_field.push(other);
                }
            }
        }
    }

    if in_quotes {
        return Err(format!(
            "Line {}: unterminated quoted CSV field.",
            row_start_line
        ));
    }

    if !current_row.is_empty() || !current_field.is_empty() {
        current_row.push(current_field);
        rows.push((row_start_line, current_row));
    }

    Ok(rows)
}

fn is_csv_header_row(cols: &[String]) -> bool {
    let first = cols
        .first()
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        first.as_str(),
        "address" | "device" | "plc_address" | "plc address" | "addr" | "device address"
    )
}

/// Export `doc.program.symbols` to standard `Address,Symbol,Comment` CSV (GX Works2 / Excel friendly).
pub fn export_symbols_csv(doc: &Document) -> String {
    let mut records: Vec<&SymbolRecord> = doc.program.symbols.records.iter().collect();
    records.sort_by(|a, b| address_sort_key(&a.address).cmp(&address_sort_key(&b.address)));

    let mut out = String::from("Address,Symbol,Comment\n");
    for rec in records {
        let addr = normalize_key(&rec.address);
        out.push_str(&csv_escape(&addr));
        out.push(',');
        out.push_str(&csv_escape(&rec.symbol));
        out.push(',');
        out.push_str(&csv_escape(&rec.comment));
        out.push('\n');
    }
    out
}

/// Import symbols from `Address,Symbol,Comment` CSV (header or headerless).
///
/// Validates all addresses transactionally before modifying `doc`, pushes a single Undo snapshot,
/// updates `doc.program.symbols` & `io_mappings`, and cascades symbol names to matching ladder
/// elements. Returns the number of imported rows.
pub fn import_symbols_csv(doc: &mut Document, csv: &str) -> Result<usize, String> {
    let raw_rows = parse_csv_rows(csv)?;
    let mut parsed_entries: Vec<(String, String, String)> = Vec::new();
    let mut saw_first_non_empty = false;

    for (line_no, cols) in raw_rows {
        // Skip completely blank lines
        if cols.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if !saw_first_non_empty {
            saw_first_non_empty = true;
            if is_csv_header_row(&cols) {
                continue;
            }
        }
        if cols.len() < 2 {
            return Err(format!(
                "Line {}: expected at least 2 columns (Address,Symbol[,Comment]).",
                line_no
            ));
        }
        let raw_addr = cols[0].trim();
        let canon_addr = validate_and_normalize_address(raw_addr)
            .map_err(|e| format!("Line {}: {}", line_no, e))?;
        let symbol = cols[1].trim().to_string();
        let comment = cols
            .get(2)
            .map(|c| c.trim().to_string())
            .unwrap_or_default();
        parsed_entries.push((canon_addr, symbol, comment));
    }

    if parsed_entries.is_empty() {
        return Ok(0);
    }

    // Single Undo snapshot for the entire CSV import
    doc.push_undo_snapshot();
    for (addr, symbol, comment) in &parsed_entries {
        doc.set_global_symbol(addr, symbol, Some(comment.as_str()));
        let inferred = infer_data_type(addr).to_string();
        for rec in &mut doc.program.symbols.records {
            if rec.address.eq_ignore_ascii_case(addr)
                || normalize_key(&rec.address).eq_ignore_ascii_case(addr)
            {
                rec.address = addr.clone();
                rec.data_type = inferred.clone();
            }
        }
    }
    doc.is_dirty = true;
    Ok(parsed_entries.len())
}

/// Auto-discover all addressed PLC devices from `doc.program.io_mappings` and ladder rungs
/// (including parallel branches and `FxFunc` operands) and merge missing entries into
/// `doc.program.symbols` with a single Undo snapshot. Returns the count of newly added/updated entries.
pub fn sync_symbols_from_ladder(doc: &mut Document) -> usize {
    let mut discovered: Vec<(String, String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut register_candidate = |raw_addr: &str, sym: &str, comment: &str| {
        if let Ok(canon) = validate_and_normalize_address(raw_addr) {
            let clean_sym = if sym.trim().eq_ignore_ascii_case(&canon)
                || sym.trim().eq_ignore_ascii_case(raw_addr.trim())
            {
                String::new()
            } else {
                sym.trim().to_string()
            };
            let clean_comment = comment.trim().to_string();
            if seen.insert(canon.clone()) {
                discovered.push((canon, clean_sym, clean_comment));
            } else if let Some(existing) = discovered.iter_mut().find(|(a, _, _)| a == &canon) {
                if existing.1.is_empty() && !clean_sym.is_empty() {
                    existing.1 = clean_sym;
                }
                if existing.2.is_empty() && !clean_comment.is_empty() {
                    existing.2 = clean_comment;
                }
            }
        }
    };

    // 1. Harvest I/O mappings first (richest metadata)
    for io in &doc.program.io_mappings {
        let addr = if !io.plc_address.trim().is_empty() {
            &io.plc_address
        } else {
            &io.iec_address
        };
        register_candidate(addr, &io.symbol, &io.description);
    }

    // 2. Recursively walk all ladder rungs and elements
    fn visit_elem(
        el: &LadderElement,
        cb: &mut impl FnMut(&str, &str, &str),
    ) {
        match el.element_type {
            TypeTag::Branch => {
                for path in &el.branch_paths {
                    for sub in path {
                        visit_elem(sub, cb);
                    }
                }
            }
            TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit => {}
            TypeTag::FxFunc => {
                if let Some(fx) = &el.fx_func {
                    for arg in fx.active_args() {
                        cb(arg, "", "");
                    }
                } else {
                    cb(&el.name, "", &el.comment);
                }
            }
            _ => {
                cb(&el.name, &el.symbol, &el.comment);
            }
        }
    }

    for rung in &doc.program.rungs {
        for el in &rung.elements {
            visit_elem(el, &mut register_candidate);
        }
    }

    // Determine which discovered entries are genuinely new or enrich an empty symbol/comment
    let mut to_apply: Vec<(String, String, String, bool)> = Vec::new();
    for (addr, sym, comment) in discovered {
        if let Some(existing) = doc
            .program
            .symbols
            .records
            .iter()
            .find(|r| normalize_key(&r.address).eq_ignore_ascii_case(&addr))
        {
            let needs_sym = existing.symbol.trim().is_empty() && !sym.is_empty();
            let needs_comment = existing.comment.trim().is_empty() && !comment.is_empty();
            if needs_sym || needs_comment {
                let merged_sym = if needs_sym {
                    sym
                } else {
                    existing.symbol.clone()
                };
                let merged_comment = if needs_comment {
                    comment
                } else {
                    existing.comment.clone()
                };
                to_apply.push((addr, merged_sym, merged_comment, false));
            }
        } else {
            to_apply.push((addr, sym, comment, true));
        }
    }

    if to_apply.is_empty() {
        return 0;
    }

    doc.push_undo_snapshot();
    let count = to_apply.len();
    for (addr, sym, comment, is_new) in to_apply {
        if is_new {
            doc.program.symbols.records.push(SymbolRecord {
                data_type: infer_data_type(&addr).to_string(),
                address: addr,
                symbol: sym,
                comment,
            });
        } else {
            doc.set_global_symbol(&addr, &sym, Some(&comment));
        }
    }
    doc.is_dirty = true;
    count
}

/// Build an O(N) map of `canonical_address -> usage_count` across the ladder program.
fn compute_usage_counts(program: &LadderProgram) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    fn visit(el: &LadderElement, counts: &mut HashMap<String, usize>) {
        match el.element_type {
            TypeTag::Branch => {
                for path in &el.branch_paths {
                    for sub in path {
                        visit(sub, counts);
                    }
                }
            }
            TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit => {}
            TypeTag::FxFunc => {
                if let Some(fx) = &el.fx_func {
                    for arg in fx.active_args() {
                        if let Ok(canon) = validate_and_normalize_address(arg) {
                            *counts.entry(canon).or_insert(0) += 1;
                        }
                    }
                }
            }
            _ => {
                let canon = normalize_key(&el.name);
                if !canon.is_empty() {
                    *counts.entry(canon).or_insert(0) += 1;
                }
            }
        }
    }
    for rung in &program.rungs {
        for el in &rung.elements {
            visit(el, &mut counts);
        }
    }
    counts
}

fn device_family_color(addr: &str, palette: ThemePalette) -> Color32 {
    match addr.trim().chars().next().map(|c| c.to_ascii_uppercase()) {
        Some('X') => palette.accent_ok,
        Some('Y') => palette.accent_warn,
        Some('M') => palette.accent_heading,
        Some('S') => Color32::from_rgb(192, 132, 252),
        Some('T') => Color32::from_rgb(56, 189, 248),
        Some('C') => Color32::from_rgb(251, 191, 36),
        Some('D') => palette.l1_rail,
        _ => palette.text_primary,
    }
}

fn draw_filter_chip(
    ui: &mut Ui,
    palette: ThemePalette,
    label: &str,
    selected: bool,
) -> egui::Response {
    let fill = if selected {
        palette.tab_selected_bg
    } else {
        palette.card_bg
    };
    let stroke = if selected {
        Stroke::new(1.1, palette.accent_heading)
    } else {
        Stroke::new(1.0, palette.card_border)
    };
    let text_col = if selected {
        palette.text_primary
    } else {
        palette.rung_text_dim
    };
    ui.add(
        egui::Button::new(RichText::new(label).monospace().strong().size(10.5).color(text_col))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(4))
            .min_size(egui::vec2(38.0, 23.0)),
    )
}

fn draw_small_badge(ui: &mut Ui, label: &str, color: Color32) {
    egui::Frame::NONE
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(label).monospace().strong().size(9.5).color(color));
        });
}

// ============================================================================
// Frameless Modal Dialog Renderer
// ============================================================================

/// Render the Global Symbol & I/O Table Manager frameless modal dialog.
///
/// Returns `Some((ToastKind, message))` whenever an operation (CSV import/export,
/// sync from ladder, add/edit/delete) produces user feedback.
pub fn render_symbol_table_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut SymbolTableDialogState,
    doc: &mut Document,
    palette: &ThemePalette,
    is_edit_mode: bool,
) -> Option<(ToastKind, String)> {
    if !*open {
        return None;
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if state.editing_row_idx.is_some() {
            state.cancel_edit();
        } else {
            *open = false;
            return None;
        }
    }

    let pal = *palette;
    let mut toast: Option<(ToastKind, String)> = None;
    let mut close_clicked = false;
    let mut trigger_sync = false;
    let mut trigger_import = false;
    let mut trigger_export = false;
    let mut trigger_add = false;
    let mut commit_edit_idx: Option<usize> = None;
    let mut delete_idx: Option<usize> = None;

    // Precompute duplicate addresses, duplicate symbols, prefix counts, and ladder usage counts
    let mut addr_counts: HashMap<String, usize> = HashMap::new();
    let mut sym_counts: HashMap<String, usize> = HashMap::new();
    let mut prefix_counts: [usize; 8] = [0; 8];

    for rec in &doc.program.symbols.records {
        let norm_addr = normalize_key(&rec.address);
        *addr_counts.entry(norm_addr.clone()).or_insert(0) += 1;
        let sym_key = rec.symbol.trim().to_ascii_uppercase();
        if !sym_key.is_empty() {
            *sym_counts.entry(sym_key).or_insert(0) += 1;
        }
        prefix_counts[0] += 1;
        for (i, &pf) in SymbolPrefixFilter::ALL.iter().enumerate().skip(1) {
            if pf.matches_address(&norm_addr) {
                prefix_counts[i] += 1;
            }
        }
    }

    let dup_addr_total = addr_counts.values().filter(|&&c| c > 1).count();
    let dup_sym_total = sym_counts.values().filter(|&&c| c > 1).count();
    let usage_counts = compute_usage_counts(&doc.program);

    // Build filtered + sorted display list of record indices
    let query_lower = state.search_filter.trim().to_ascii_lowercase();
    let mut visible_indices: Vec<usize> = doc
        .program
        .symbols
        .records
        .iter()
        .enumerate()
        .filter(|(_, rec)| {
            if !state.prefix_filter.matches_address(&rec.address) {
                return false;
            }
            if query_lower.is_empty() {
                return true;
            }
            rec.address.to_ascii_lowercase().contains(&query_lower)
                || rec.symbol.to_ascii_lowercase().contains(&query_lower)
                || rec.comment.to_ascii_lowercase().contains(&query_lower)
        })
        .map(|(idx, _)| idx)
        .collect();
    visible_indices.sort_by(|&a, &b| {
        address_sort_key(&doc.program.symbols.records[a].address)
            .cmp(&address_sort_key(&doc.program.symbols.records[b].address))
    });

    let total_records = doc.program.symbols.records.len();
    let shown_records = visible_indices.len();

    let content_rect = ctx.content_rect();
    let max_w = (content_rect.width() - 32.0).max(580.0);
    let target_w = 840.0_f32.min(max_w);
    let max_h = (content_rect.height() - 48.0).max(400.0);
    let table_max_h = (max_h - 300.0).clamp(160.0, 360.0);

    Window::new("Global Symbol & I/O Table")
        .id(egui::Id::unique("symbol_table_dialog_window"))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_style::dialog_window_frame(pal, DialogAccent::Blue))
        .min_width(target_w)
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            let mode_str = if is_edit_mode {
                "Edit Mode — changes sync across ladder & undo stack"
            } else {
                "Read-Only — switch to Edit Mode to modify symbols"
            };
            let subtitle = format!("{} symbol(s) · {}", total_records, mode_str);
            if dialog_style::draw_dialog_header_closable(
                ui,
                pal,
                DialogAccent::Blue,
                "SYMBOLS",
                "Global Symbol & I/O Table",
                Some(&subtitle),
            ) {
                close_clicked = true;
            }

            // 1. Search, Prefix Filter Chips & CSV / Sync Toolbar Card
            dialog_style::dialog_section_card(ui, pal, None, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Search:")
                            .size(11.0)
                            .color(pal.rung_text_dim),
                    );
                    let search_w = (ui.available_width() - 335.0).max(150.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut state.search_filter)
                            .hint_text("Filter address, symbol, or comment...")
                            .desired_width(search_w),
                    );
                    if !state.search_filter.is_empty()
                        && ui
                            .add(
                                egui::Button::new(RichText::new("✕").size(10.5))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .min_size(egui::vec2(20.0, 20.0)),
                            )
                            .on_hover_text("Clear search filter")
                            .clicked()
                    {
                        state.search_filter.clear();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if ui
                            .add(dialog_style::secondary_button("Export CSV...", pal, 94.0))
                            .on_hover_text("Export symbols to Address,Symbol,Comment CSV (Excel / GX Works2)")
                            .clicked()
                        {
                            trigger_export = true;
                        }

                        let import_resp = ui.add_enabled(
                            is_edit_mode,
                            dialog_style::secondary_button("Import CSV...", pal, 94.0),
                        );
                        if !is_edit_mode {
                            import_resp.on_disabled_hover_text(
                                "Switch to Edit Mode to import CSV symbols",
                            );
                        } else if import_resp
                            .on_hover_text("Import Address,Symbol,Comment CSV (single Undo step)")
                            .clicked()
                        {
                            trigger_import = true;
                        }

                        let sync_resp = ui.add_enabled(
                            is_edit_mode,
                            dialog_style::primary_button(
                                "Sync From Ladder",
                                pal,
                                DialogAccent::Blue,
                                120.0,
                            ),
                        );
                        if !is_edit_mode {
                            sync_resp.on_disabled_hover_text(
                                "Switch to Edit Mode to sync devices from ladder",
                            );
                        } else if sync_resp
                            .on_hover_text(
                                "Auto-discover all addressed devices from ladder rungs & I/O mappings",
                            )
                            .clicked()
                        {
                            trigger_sync = true;
                        }
                    });
                });

                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(
                        RichText::new("Device:")
                            .size(10.5)
                            .color(pal.rung_text_dim),
                    );
                    for (idx, &pf) in SymbolPrefixFilter::ALL.iter().enumerate() {
                        let lbl = format!("{} ({})", pf.label(), prefix_counts[idx]);
                        let is_sel = state.prefix_filter == pf;
                        if draw_filter_chip(ui, pal, &lbl, is_sel).clicked() {
                            state.prefix_filter = pf;
                        }
                    }
                });
            });

            // 2. Duplicate Warnings / Read-Only Banner
            if dup_addr_total > 0 || dup_sym_total > 0 {
                let mut parts = Vec::new();
                if dup_addr_total > 0 {
                    parts.push(format!("{} duplicate address(es)", dup_addr_total));
                }
                if dup_sym_total > 0 {
                    parts.push(format!("{} duplicate symbol name(s)", dup_sym_total));
                }
                let detail = format!(
                    "Detected {} in Global Symbol Table. Review highlighted badges below.",
                    parts.join(" and ")
                );
                dialog_style::dialog_status_banner(
                    ui,
                    pal,
                    DialogAccent::Orange,
                    "Symbol Table Validation Warning",
                    Some(&detail),
                );
            }

            if let Some(err) = state.inline_error.clone() {
                dialog_style::dialog_status_banner(
                    ui,
                    pal,
                    DialogAccent::Red,
                    "Invalid Entry",
                    Some(&err),
                );
            }

            // 3. Main Spreadsheet Table
            dialog_style::dialog_section_card(ui, pal, None, |ui| {
                if visible_indices.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(22.0);
                        let msg = if total_records == 0 {
                            "No symbols defined yet. Add a row below, import a CSV, or click Sync From Ladder."
                        } else {
                            "No symbols match the current filter."
                        };
                        ui.label(RichText::new(msg).size(11.5).color(pal.rung_text_dim));
                        ui.add_space(22.0);
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("symbol_table_rows_scroll")
                        .max_height(table_max_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Grid::new("symbol_table_spreadsheet_grid")
                                .num_columns(7)
                                .striped(true)
                                .spacing([10.0, 5.0])
                                .min_col_width(40.0)
                                .show(ui, |ui| {
                                    // Header Row
                                    for header in [
                                        "ADDRESS", "TYPE", "SYMBOL", "COMMENT", "USED", "STATUS",
                                        "ACTIONS",
                                    ] {
                                        ui.label(
                                            RichText::new(header)
                                                .strong()
                                                .size(10.0)
                                                .color(pal.rung_text_dim),
                                        );
                                    }
                                    ui.end_row();

                                    for &rec_idx in &visible_indices {
                                        let rec = &doc.program.symbols.records[rec_idx];
                                        let norm_addr = normalize_key(&rec.address);
                                        let is_dup_addr =
                                            addr_counts.get(&norm_addr).copied().unwrap_or(0) > 1;
                                        let sym_upper = rec.symbol.trim().to_ascii_uppercase();
                                        let is_dup_sym = !sym_upper.is_empty()
                                            && sym_counts.get(&sym_upper).copied().unwrap_or(0) > 1;
                                        let used = usage_counts.get(&norm_addr).copied().unwrap_or(0);
                                        let is_editing =
                                            is_edit_mode && state.editing_row_idx == Some(rec_idx);

                                        if is_editing {
                                            let addr_resp = ui.add(
                                                egui::TextEdit::singleline(&mut state.edit_address)
                                                    .desired_width(68.0)
                                                    .font(egui::TextStyle::Monospace),
                                            );
                                            ui.label(
                                                RichText::new(infer_data_type(&state.edit_address))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(pal.rung_text_dim),
                                            );
                                            let sym_resp = ui.add(
                                                egui::TextEdit::singleline(&mut state.edit_symbol)
                                                    .desired_width(135.0)
                                                    .font(egui::TextStyle::Monospace),
                                            );
                                            let cmt_resp = ui.add(
                                                egui::TextEdit::singleline(&mut state.edit_comment)
                                                    .desired_width(195.0),
                                            );
                                            let enter_pressed = (addr_resp.lost_focus()
                                                || sym_resp.lost_focus()
                                                || cmt_resp.lost_focus())
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter));

                                            ui.label(
                                                RichText::new(format!("{}×", used))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(pal.rung_text_dim),
                                            );
                                            draw_small_badge(ui, "EDIT", pal.accent_heading);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Save")
                                                                .strong()
                                                                .size(10.0)
                                                                .color(Color32::WHITE),
                                                        )
                                                        .fill(DialogAccent::Green.button_fill(pal))
                                                        .corner_radius(CornerRadius::same(3)),
                                                    )
                                                    .clicked()
                                                    || enter_pressed
                                                {
                                                    commit_edit_idx = Some(rec_idx);
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Cancel").size(10.0),
                                                        )
                                                        .corner_radius(CornerRadius::same(3)),
                                                    )
                                                    .clicked()
                                                {
                                                    state.cancel_edit();
                                                }
                                            });
                                        } else {
                                            ui.label(
                                                RichText::new(&norm_addr)
                                                    .monospace()
                                                    .strong()
                                                    .size(11.0)
                                                    .color(device_family_color(&norm_addr, pal)),
                                            );
                                            let dtype = if rec.data_type.trim().is_empty() {
                                                infer_data_type(&norm_addr)
                                            } else {
                                                rec.data_type.as_str()
                                            };
                                            ui.label(
                                                RichText::new(dtype)
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(pal.rung_text_dim),
                                            );
                                            let sym_display = if rec.symbol.trim().is_empty() {
                                                RichText::new("—")
                                                    .size(11.0)
                                                    .color(pal.rung_text_dim)
                                            } else {
                                                RichText::new(&rec.symbol)
                                                    .monospace()
                                                    .strong()
                                                    .size(11.0)
                                                    .color(if is_dup_sym {
                                                        pal.accent_warn
                                                    } else {
                                                        pal.text_primary
                                                    })
                                            };
                                            ui.label(sym_display);

                                            let cmt_text = if rec.comment.trim().is_empty() {
                                                "—"
                                            } else {
                                                rec.comment.as_str()
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(cmt_text)
                                                        .size(10.5)
                                                        .color(if rec.comment.trim().is_empty() {
                                                            pal.rung_text_dim
                                                        } else {
                                                            pal.text_primary
                                                        }),
                                                )
                                                .truncate(),
                                            );

                                            ui.label(
                                                RichText::new(format!("{}×", used))
                                                    .monospace()
                                                    .size(10.5)
                                                    .color(if used > 0 {
                                                        pal.accent_ok
                                                    } else {
                                                        pal.rung_text_dim
                                                    }),
                                            );

                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                if is_dup_addr {
                                                    draw_small_badge(
                                                        ui,
                                                        "⚠ DUP ADDR",
                                                        pal.accent_danger,
                                                    );
                                                }
                                                if is_dup_sym {
                                                    draw_small_badge(
                                                        ui,
                                                        "⚠ DUP SYM",
                                                        pal.accent_warn,
                                                    );
                                                }
                                                if !is_dup_addr && !is_dup_sym {
                                                    draw_small_badge(ui, "OK", pal.accent_ok);
                                                }
                                            });

                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                let edit_btn = ui.add_enabled(
                                                    is_edit_mode,
                                                    egui::Button::new(
                                                        RichText::new("Edit").size(10.0),
                                                    )
                                                    .corner_radius(CornerRadius::same(3)),
                                                );
                                                if edit_btn.clicked() {
                                                    state.editing_row_idx = Some(rec_idx);
                                                    state.edit_address = norm_addr.clone();
                                                    state.edit_symbol = rec.symbol.clone();
                                                    state.edit_comment = rec.comment.clone();
                                                    state.inline_error = None;
                                                }

                                                let del_btn = ui.add_enabled(
                                                    is_edit_mode,
                                                    egui::Button::new(
                                                        RichText::new("Del")
                                                            .size(10.0)
                                                            .color(pal.accent_danger),
                                                    )
                                                    .fill(pal.accent_danger.gamma_multiply(0.10))
                                                    .stroke(Stroke::new(
                                                        1.0,
                                                        pal.accent_danger.gamma_multiply(0.45),
                                                    ))
                                                    .corner_radius(CornerRadius::same(3)),
                                                );
                                                if del_btn.clicked() {
                                                    delete_idx = Some(rec_idx);
                                                }
                                            });
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });

            // 4. Inline Add Symbol Row Card
            dialog_style::dialog_section_card(ui, pal, Some("Add / Update Symbol"), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let r1 = ui.add_enabled(
                        is_edit_mode,
                        egui::TextEdit::singleline(&mut state.new_address)
                            .hint_text("Address (e.g. X0, D10)")
                            .desired_width(135.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    let r2 = ui.add_enabled(
                        is_edit_mode,
                        egui::TextEdit::singleline(&mut state.new_symbol)
                            .hint_text("Symbol (e.g. START_PB)")
                            .desired_width(175.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    let cmt_w = (ui.available_width() - 108.0).max(140.0);
                    let r3 = ui.add_enabled(
                        is_edit_mode,
                        egui::TextEdit::singleline(&mut state.new_comment)
                            .hint_text("Comment / description (optional)")
                            .desired_width(cmt_w),
                    );
                    let enter_add = is_edit_mode
                        && (r1.lost_focus() || r2.lost_focus() || r3.lost_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && !state.new_address.trim().is_empty();

                    let add_resp = ui.add_enabled(
                        is_edit_mode && !state.new_address.trim().is_empty(),
                        dialog_style::primary_button("+ Add", pal, DialogAccent::Green, 86.0),
                    );
                    if add_resp.clicked() || enter_add {
                        trigger_add = true;
                    }
                });
            });

            // 5. Footer Bar
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Showing {} of {} symbol(s) · Escape to close",
                        shown_records, total_records
                    ))
                    .size(10.5)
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

    // Execute deferred mutations safely outside egui closures
    if trigger_add && is_edit_mode {
        match validate_and_normalize_address(&state.new_address) {
            Ok(canon_addr) => {
                let sym = state.new_symbol.trim().to_string();
                let cmt = state.new_comment.trim().to_string();
                doc.push_undo_snapshot();
                doc.set_global_symbol(&canon_addr, &sym, Some(&cmt));
                let dtype = infer_data_type(&canon_addr).to_string();
                for rec in &mut doc.program.symbols.records {
                    if normalize_key(&rec.address).eq_ignore_ascii_case(&canon_addr) {
                        rec.address = canon_addr.clone();
                        rec.data_type = dtype.clone();
                    }
                }
                doc.is_dirty = true;
                state.new_address.clear();
                state.new_symbol.clear();
                state.new_comment.clear();
                state.inline_error = None;
                toast = Some((
                    ToastKind::Success,
                    format!("Saved symbol {} ({})", canon_addr, sym),
                ));
            }
            Err(err) => {
                state.inline_error = Some(err);
            }
        }
    }

    if let Some(rec_idx) = commit_edit_idx {
        if is_edit_mode && rec_idx < doc.program.symbols.records.len() {
            match validate_and_normalize_address(&state.edit_address) {
                Ok(new_canon) => {
                    let old_addr = doc.program.symbols.records[rec_idx].address.clone();
                    let new_sym = state.edit_symbol.trim().to_string();
                    let new_cmt = state.edit_comment.trim().to_string();
                    let dtype = infer_data_type(&new_canon).to_string();

                    doc.push_undo_snapshot();
                    if normalize_key(&old_addr).eq_ignore_ascii_case(&new_canon) {
                        doc.program.symbols.records[rec_idx].address = new_canon.clone();
                        doc.program.symbols.records[rec_idx].symbol = new_sym.clone();
                        doc.program.symbols.records[rec_idx].comment = new_cmt.clone();
                        doc.program.symbols.records[rec_idx].data_type = dtype;
                        doc.set_global_symbol(&new_canon, &new_sym, Some(&new_cmt));
                    } else {
                        doc.program.symbols.records.remove(rec_idx);
                        doc.set_global_symbol(&new_canon, &new_sym, Some(&new_cmt));
                        for rec in &mut doc.program.symbols.records {
                            if normalize_key(&rec.address).eq_ignore_ascii_case(&new_canon) {
                                rec.address = new_canon.clone();
                                rec.data_type = dtype.clone();
                            }
                        }
                    }
                    doc.is_dirty = true;
                    state.cancel_edit();
                    toast = Some((
                        ToastKind::Success,
                        format!("Updated symbol {}", new_canon),
                    ));
                }
                Err(err) => {
                    state.inline_error = Some(err);
                }
            }
        }
    }

    if let Some(rec_idx) = delete_idx {
        if is_edit_mode && rec_idx < doc.program.symbols.records.len() {
            let removed_addr = doc.program.symbols.records[rec_idx].address.clone();
            doc.push_undo_snapshot();
            doc.program.symbols.records.remove(rec_idx);
            doc.is_dirty = true;
            if state.editing_row_idx == Some(rec_idx) {
                state.cancel_edit();
            } else if let Some(ed) = state.editing_row_idx {
                if ed > rec_idx {
                    state.editing_row_idx = Some(ed - 1);
                }
            }
            toast = Some((
                ToastKind::Info,
                format!("Deleted symbol record {}", removed_addr),
            ));
        }
    }

    if trigger_sync && is_edit_mode {
        let count = sync_symbols_from_ladder(doc);
        if count > 0 {
            toast = Some((
                ToastKind::Success,
                format!("Synced {} device(s) from ladder into Symbol Table", count),
            ));
        } else {
            toast = Some((
                ToastKind::Info,
                "Symbol Table is already in sync with all ladder devices".to_string(),
            ));
        }
    }

    if trigger_import && is_edit_mode {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Import Global Symbols CSV")
            .add_filter("CSV Files (*.csv)", &["csv", "txt"])
            .pick_file()
        {
            match std::fs::read_to_string(&path) {
                Ok(contents) => match import_symbols_csv(doc, &contents) {
                    Ok(count) => {
                        state.cancel_edit();
                        toast = Some((
                            ToastKind::Success,
                            format!("Imported {} symbol(s) from {}", count, path.display()),
                        ));
                    }
                    Err(e) => {
                        toast = Some((ToastKind::Error, format!("CSV import failed: {}", e)));
                    }
                },
                Err(e) => {
                    toast = Some((
                        ToastKind::Error,
                        format!("Failed to read CSV file: {}", e),
                    ));
                }
            }
        }
    }

    if trigger_export {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Global Symbols CSV")
            .set_file_name("symbols.csv")
            .add_filter("CSV Files (*.csv)", &["csv"])
            .save_file()
        {
            let csv = export_symbols_csv(doc);
            match std::fs::write(&path, csv) {
                Ok(()) => {
                    toast = Some((
                        ToastKind::Success,
                        format!(
                            "Exported {} symbol(s) to {}",
                            doc.program.symbols.records.len(),
                            path.display()
                        ),
                    ));
                }
                Err(e) => {
                    toast = Some((
                        ToastKind::Error,
                        format!("Failed to export CSV: {}", e),
                    ));
                }
            }
        }
    }

    if close_clicked {
        state.cancel_edit();
        *open = false;
    }

    toast
}

#[cfg(test)]
mod tests {
    use super::*;
    use fxladder_core::{CoilMode, ContactMode, FxFuncOp, Rung};

    #[test]
    fn address_validation_handles_octal_and_ranges() {
        assert_eq!(validate_and_normalize_address("x00").unwrap(), "X0");
        assert_eq!(validate_and_normalize_address("X010").unwrap(), "X10");
        assert_eq!(validate_and_normalize_address("y377").unwrap(), "Y377");
        assert_eq!(validate_and_normalize_address("m005").unwrap(), "M5");
        assert_eq!(validate_and_normalize_address("M8013").unwrap(), "M8013");
        assert_eq!(validate_and_normalize_address("s004").unwrap(), "S4");
        assert_eq!(validate_and_normalize_address("t001").unwrap(), "T1");
        assert_eq!(validate_and_normalize_address("c255").unwrap(), "C255");
        assert_eq!(validate_and_normalize_address("d0100").unwrap(), "D100");
        assert_eq!(validate_and_normalize_address("D8400").unwrap(), "D8400");

        assert!(validate_and_normalize_address("").is_err());
        assert!(validate_and_normalize_address("X8").is_err());
        assert!(validate_and_normalize_address("Y19").is_err());
        assert!(validate_and_normalize_address("X400").is_err());
        assert!(validate_and_normalize_address("M7999").is_err());
        assert!(validate_and_normalize_address("S4096").is_err());
        assert!(validate_and_normalize_address("T512").is_err());
        assert!(validate_and_normalize_address("C256").is_err());
        assert!(validate_and_normalize_address("D8600").is_err());
        assert!(validate_and_normalize_address("K100").is_err());
    }

    #[test]
    fn csv_export_and_import_roundtrip_with_quoting() {
        let mut doc = Document::new_empty();
        doc.set_global_symbol("X0", "START_PB", Some("Start button, \"main\" panel"));
        doc.set_global_symbol("Y0", "MOTOR_RUN", Some("Main motor contactor"));
        doc.set_global_symbol("D10", "SETPOINT", Some("Target temp (C)"));

        let csv = export_symbols_csv(&doc);
        assert!(csv.starts_with("Address,Symbol,Comment\n"));
        assert!(csv.contains("X0,START_PB,\"Start button, \"\"main\"\" panel\"\n"));
        assert!(csv.contains("Y0,MOTOR_RUN,Main motor contactor\n"));
        assert!(csv.contains("D10,SETPOINT,Target temp (C)\n"));

        // Re-import into a fresh document with an existing X0 element
        let mut target = Document::new_empty();
        target.program.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "OLD_X0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "OLD_Y0", CoilMode::Normal),
            ],
        )];
        let undo_before = target.undo_stack.len();

        let count = import_symbols_csv(&mut target, &csv).expect("roundtrip import succeeds");
        assert_eq!(count, 3);
        // Must push exactly ONE Undo snapshot for the entire CSV import
        assert_eq!(target.undo_stack.len(), undo_before + 1);
        assert!(target.is_dirty);

        // Element symbols must be cascaded cleanly
        assert_eq!(target.program.rungs[0].elements[0].symbol, "START_PB");
        assert_eq!(target.program.rungs[0].elements[1].symbol, "MOTOR_RUN");
        let rec = target.program.symbols.get_record("X0").unwrap();
        assert_eq!(rec.comment, "Start button, \"main\" panel");
        let d_rec = target.program.symbols.get_record("D10").unwrap();
        assert_eq!(d_rec.symbol, "SETPOINT");
        assert_eq!(d_rec.data_type, "WORD");

        // Single undo reverts the entire CSV import
        assert!(target.undo());
        assert_eq!(target.program.rungs[0].elements[0].symbol, "OLD_X0");
        assert!(target.program.symbols.records.is_empty());
    }

    #[test]
    fn csv_import_supports_headerless_bom_crlf_and_transactional_validation() {
        let mut doc = Document::new_empty();
        let headerless = "\u{feff}x00,BTN_START,Line 1\r\nM10,AUTO_MODE,\r\n\r\ns02,STEP_INIT,Initial state\r\n";
        let imported = import_symbols_csv(&mut doc, headerless).unwrap();
        assert_eq!(imported, 3);
        assert_eq!(doc.program.symbols.get_symbol("X0"), Some("BTN_START"));
        assert_eq!(doc.program.symbols.get_symbol("M10"), Some("AUTO_MODE"));
        assert_eq!(doc.program.symbols.get_symbol("S2"), Some("STEP_INIT"));

        // Invalid row must fail transactionally without mutating doc or pushing undo
        let undo_before = doc.undo_stack.len();
        let bad_csv = "Address,Symbol,Comment\nD0,VALID_REG,ok\nX8,BAD_OCTAL,invalid\n";
        let err = import_symbols_csv(&mut doc, bad_csv).unwrap_err();
        assert!(err.contains("Line 3"));
        assert_eq!(doc.undo_stack.len(), undo_before);
        assert_eq!(doc.program.symbols.get_symbol("D0"), None);
    }

    #[test]
    fn sync_from_ladder_discovers_elements_and_fx_func_operands() {
        let mut doc = Document::new_empty();
        let mut mov = LadderElement::new_fx_func(3, FxFuncOp::Mov);
        mov.fx_func.as_mut().unwrap().args[0] = "K100".to_string();
        mov.fx_func.as_mut().unwrap().args[1] = "D25".to_string();

        doc.program.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X2", "LIMIT_SW", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y1", "Y1", CoilMode::Normal),
                mov,
            ],
        )];

        let added = sync_symbols_from_ladder(&mut doc);
        assert_eq!(added, 3);
        assert_eq!(doc.program.symbols.get_symbol("X2"), Some("LIMIT_SW"));
        assert!(doc.program.symbols.get_record("Y1").is_some());
        assert_eq!(
            doc.program.symbols.get_record("D25").unwrap().data_type,
            "WORD"
        );
        // Running a second time is a no-op
        assert_eq!(sync_symbols_from_ladder(&mut doc), 0);
    }
}
