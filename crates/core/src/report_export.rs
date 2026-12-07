//! Pure-Rust self-contained HTML5 / Print-to-PDF Engineering Project Documentation Exporter.
//!
//! Zero external dependencies — generates a crisp, print-ready engineering handover report
//! combining:
//! - Executive Header & Summary KPI Cards (Target PLC, Networks, Compiled FX Steps/Bytes, Validation)
//! - Embedded Light-Theme Vector SVG Ladder Schematic (`export_program_to_svg`)
//! - Global Symbol Table & Hardware I/O Mapping
//! - Device Cross-Reference & Double-Coil Usage Analysis (`build_cross_reference`)
//! - Mitsubishi FX1N / FX3U PLC Parameter & Battery-Backed Latch Summary (`FxParameterHeader`)

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::cross_ref::{build_cross_reference, AccessKind};
use crate::fx_compiler::compile_ladder_to_fx;
use crate::fx_protocol::FxParameterHeader;
use crate::ladder::{GlobalSymbolTable, LadderElement, LadderProgram, TypeTag, FX3U_HARDWARE_NAME};
use crate::svg_export::{export_program_to_svg, SvgExportOptions};
use crate::validator::{validate_program, ValidationSeverity};

/// Configuration options for [`export_project_report_html`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectReportOptions {
    pub project_name: String,
    pub target_name: String,
    pub author: Option<String>,
    pub include_svg: bool,
    pub include_symbols: bool,
    pub include_cross_ref: bool,
    pub include_parameters: bool,
}

impl Default for ProjectReportOptions {
    fn default() -> Self {
        Self {
            project_name: "FXLadder Studio Project".to_string(),
            target_name: FX3U_HARDWARE_NAME.to_string(),
            author: None,
            include_svg: true,
            include_symbols: true,
            include_cross_ref: true,
            include_parameters: true,
        }
    }
}

/// Escape HTML special characters (`&`, `<`, `>`, `"`, `'`) to prevent broken markup or XSS.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

struct MergedSymbolRow {
    address: String,
    symbol: String,
    direction_type: String,
    hw_pin: String,
    comment: String,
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
    } else if upper.starts_with('S') {
        format!("STATE ({})", dt)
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

fn collect_merged_symbols(
    program: &LadderProgram,
    symbol_table: &GlobalSymbolTable,
) -> Vec<MergedSymbolRow> {
    let mut rows = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // 1. Hardware I/O mappings first (enriched with symbol_table / program.symbols overrides)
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
            let symbol = symbol_table
                .get_symbol(&addr)
                .or_else(|| program.symbols.get_symbol(&addr))
                .map(str::to_string)
                .unwrap_or_else(|| io.symbol.clone());

            let comment = symbol_table
                .get_record(&addr)
                .filter(|r| !r.comment.trim().is_empty())
                .map(|r| r.comment.clone())
                .or_else(|| {
                    program
                        .symbols
                        .get_record(&addr)
                        .filter(|r| !r.comment.trim().is_empty())
                        .map(|r| r.comment.clone())
                })
                .unwrap_or_else(|| io.description.clone());

            let direction_type = if io.is_input {
                "INPUT (BOOL)".to_string()
            } else {
                "OUTPUT (BOOL)".to_string()
            };

            rows.push(MergedSymbolRow {
                address: addr,
                symbol,
                direction_type,
                hw_pin: io.hw_pin.clone(),
                comment,
            });
        }
    }

    // 2. Explicit GlobalSymbolTable argument
    for rec in &symbol_table.records {
        let addr = LadderProgram::canonical_address(&rec.address);
        if addr.is_empty() {
            continue;
        }
        let key = addr.to_ascii_uppercase();
        if seen.insert(key) {
            rows.push(MergedSymbolRow {
                address: addr.clone(),
                symbol: rec.symbol.clone(),
                direction_type: infer_device_kind(&addr, &rec.data_type),
                hw_pin: String::new(),
                comment: rec.comment.clone(),
            });
        }
    }

    // 3. Any remaining records stored inside program.symbols
    for rec in &program.symbols.records {
        let addr = LadderProgram::canonical_address(&rec.address);
        if addr.is_empty() {
            continue;
        }
        let key = addr.to_ascii_uppercase();
        if seen.insert(key) {
            rows.push(MergedSymbolRow {
                address: addr.clone(),
                symbol: rec.symbol.clone(),
                direction_type: infer_device_kind(&addr, &rec.data_type),
                hw_pin: String::new(),
                comment: rec.comment.clone(),
            });
        }
    }

    rows
}

fn count_elements_recursive(elements: &[LadderElement]) -> usize {
    let mut count = 0usize;
    for el in elements {
        if el.element_type == TypeTag::Branch {
            for path in &el.branch_paths {
                count += count_elements_recursive(path);
            }
        } else {
            count += 1;
        }
    }
    count
}

const REPORT_CSS: &str = r#"
:root {
  --bg-page: #f1f5f9;
  --bg-surface: #ffffff;
  --bg-subtle: #f8fafc;
  --bg-header: #0f172a;
  --text-primary: #0f172a;
  --text-secondary: #475569;
  --text-muted: #64748b;
  --border: #cbd5e1;
  --border-soft: #e2e8f0;
  --accent: #1d4ed8;
  --accent-soft: #eff6ff;
  --ok-bg: #dcfce7;
  --ok-text: #166534;
  --warn-bg: #fef3c7;
  --warn-text: #92400e;
  --err-bg: #fee2e2;
  --err-text: #991b1b;
  --info-bg: #e0f2fe;
  --info-text: #075985;
  --mono: "JetBrains Mono", "Consolas", "DejaVu Sans Mono", ui-monospace, monospace;
  --sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
}

* {
  box-sizing: border-box;
}

html, body {
  margin: 0;
  padding: 0;
  background: var(--bg-page);
  color: var(--text-primary);
  font-family: var(--sans);
  font-size: 13.5px;
  line-height: 1.5;
  -webkit-print-color-adjust: exact;
  print-color-adjust: exact;
}

.report-shell {
  max-width: 1120px;
  margin: 24px auto;
  background: var(--bg-surface);
  border: 1px solid var(--border);
  border-radius: 10px;
  box-shadow: 0 10px 30px rgba(15, 23, 42, 0.08);
  overflow: hidden;
}

.print-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 28px;
  background: #1e293b;
  color: #cbd5e1;
  font-size: 12px;
}

.print-btn {
  appearance: none;
  border: 1px solid #3b82f6;
  background: #2563eb;
  color: #ffffff;
  font-family: var(--sans);
  font-weight: 600;
  font-size: 12px;
  padding: 6px 14px;
  border-radius: 6px;
  cursor: pointer;
}

.print-btn:hover {
  background: #1d4ed8;
}

.doc-header {
  background: linear-gradient(135deg, #0f172a 0%, #1e3a8a 100%);
  color: #ffffff;
  padding: 28px 32px 24px;
}

.doc-badge {
  display: inline-block;
  font-size: 10.5px;
  font-weight: 700;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  padding: 3px 9px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.16);
  color: #e0f2fe;
  margin-bottom: 10px;
}

.doc-header h1 {
  margin: 0 0 8px;
  font-size: 26px;
  font-weight: 700;
  letter-spacing: -0.01em;
  line-height: 1.2;
}

.doc-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  font-size: 12.5px;
  color: #cbd5e1;
}

.doc-meta strong {
  color: #ffffff;
  font-weight: 600;
}

.content {
  padding: 24px 32px 32px;
}

.kpi-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
  margin-bottom: 24px;
}

.kpi-card {
  background: var(--bg-subtle);
  border: 1px solid var(--border-soft);
  border-radius: 8px;
  padding: 14px 16px;
}

.kpi-label {
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--text-muted);
  margin-bottom: 6px;
}

.kpi-value {
  font-size: 18px;
  font-weight: 700;
  color: var(--text-primary);
  line-height: 1.25;
}

.kpi-sub {
  margin-top: 4px;
  font-size: 11.5px;
  color: var(--text-secondary);
}

.section {
  margin-top: 26px;
}

.section-header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  border-bottom: 2px solid var(--text-primary);
  padding-bottom: 6px;
  margin-bottom: 14px;
}

.section-header h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  color: var(--text-primary);
}

.section-count {
  font-family: var(--mono);
  font-size: 11.5px;
  color: var(--text-secondary);
}

.pill {
  display: inline-block;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 700;
  font-family: var(--mono);
  vertical-align: middle;
}

.pill-ok { background: var(--ok-bg); color: var(--ok-text); }
.pill-warn { background: var(--warn-bg); color: var(--warn-text); }
.pill-err { background: var(--err-bg); color: var(--err-text); }
.pill-info { background: var(--info-bg); color: var(--info-text); }

.notice {
  padding: 10px 14px;
  border-radius: 6px;
  font-size: 12.5px;
  margin-bottom: 14px;
  border: 1px solid transparent;
}

.notice-ok {
  background: var(--ok-bg);
  color: var(--ok-text);
  border-color: #86efac;
}

.notice-warn {
  background: var(--warn-bg);
  color: var(--warn-text);
  border-color: #fcd34d;
}

.notice-err {
  background: var(--err-bg);
  color: var(--err-text);
  border-color: #fca5a5;
}

.svg-frame {
  border: 1px solid var(--border);
  border-radius: 8px;
  background: #ffffff;
  padding: 10px;
  overflow-x: auto;
}

.svg-frame svg {
  width: 100%;
  height: auto;
  display: block;
}

table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
  margin-top: 6px;
}

thead {
  display: table-header-group;
}

th {
  background: #f1f5f9;
  color: var(--text-primary);
  font-weight: 700;
  text-align: left;
  padding: 8px 10px;
  border: 1px solid var(--border);
  font-size: 11.5px;
  text-transform: uppercase;
  letter-spacing: 0.03em;
}

td {
  padding: 7px 10px;
  border: 1px solid var(--border-soft);
  vertical-align: top;
}

tbody tr:nth-child(even) {
  background: #f8fafc;
}

tr {
  break-inside: avoid;
  page-break-inside: avoid;
}

tr.row-double-coil {
  background: #fef2f2 !important;
}

.mono {
  font-family: var(--mono);
  font-size: 12px;
}

.addr {
  font-family: var(--mono);
  font-weight: 700;
  color: var(--accent);
  white-space: nowrap;
}

.num {
  font-family: var(--mono);
  text-align: right;
  white-space: nowrap;
}

.ref-list {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.ref-tag {
  display: inline-block;
  font-family: var(--mono);
  font-size: 11px;
  padding: 1px 6px;
  border-radius: 4px;
  border: 1px solid var(--border-soft);
  background: #ffffff;
}

.ref-read {
  border-color: #bfdbfe;
  background: #eff6ff;
  color: #1e40af;
}

.ref-write {
  border-color: #fde68a;
  background: #fffbeb;
  color: #92400e;
}

.ref-rw {
  border-color: #e9d5ff;
  background: #faf5ff;
  color: #6b21a8;
}

.param-meta-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
  margin-bottom: 14px;
}

.param-meta-box {
  background: var(--bg-subtle);
  border: 1px solid var(--border-soft);
  border-radius: 6px;
  padding: 10px 12px;
}

.param-meta-box .label {
  font-size: 11px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--text-muted);
  font-weight: 700;
}

.param-meta-box .val {
  margin-top: 3px;
  font-family: var(--mono);
  font-weight: 700;
  font-size: 13px;
}

details.hex-dump {
  margin-top: 12px;
  border: 1px solid var(--border-soft);
  border-radius: 6px;
  padding: 8px 12px;
  background: var(--bg-subtle);
}

details.hex-dump summary {
  cursor: pointer;
  font-weight: 600;
  font-size: 12px;
  color: var(--text-secondary);
}

details.hex-dump pre {
  margin: 8px 0 0;
  font-family: var(--mono);
  font-size: 11.5px;
  line-height: 1.5;
  overflow-x: auto;
  color: var(--text-primary);
}

.empty-state {
  padding: 14px;
  border: 1px dashed var(--border);
  border-radius: 6px;
  color: var(--text-muted);
  font-style: italic;
  text-align: center;
}

.doc-footer {
  margin-top: 28px;
  padding-top: 14px;
  border-top: 1px solid var(--border-soft);
  display: flex;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 11.5px;
  color: var(--text-muted);
}

@media (max-width: 780px) {
  .kpi-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .param-meta-grid {
    grid-template-columns: 1fr;
  }
}

@media print {
  @page {
    size: A4 portrait;
    margin: 12mm;
  }

  html, body {
    background: #ffffff;
    font-size: 11.5px;
  }

  .no-print {
    display: none !important;
  }

  .report-shell {
    max-width: none;
    margin: 0;
    border: none;
    border-radius: 0;
    box-shadow: none;
  }

  .doc-header {
    padding: 18px 20px 16px;
  }

  .content {
    padding: 16px 0 0;
  }

  .kpi-grid {
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 10px;
    break-inside: avoid;
    page-break-inside: avoid;
  }

  .section-header {
    break-after: avoid;
    page-break-after: avoid;
  }

  .svg-frame {
    padding: 6px;
    overflow: visible;
  }

  details.hex-dump {
    break-inside: avoid;
    page-break-inside: avoid;
  }
}
"#;

/// Export a complete, self-contained HTML5 project handover report suitable for browser viewing
/// and Browser Print → Save as PDF (zero external fonts, scripts, or CDN dependencies).
pub fn export_project_report_html(
    program: &LadderProgram,
    symbol_table: &GlobalSymbolTable,
    params: &FxParameterHeader,
    opts: &ProjectReportOptions,
) -> String {
    let project_name = if opts.project_name.trim().is_empty() {
        program.title.trim()
    } else {
        opts.project_name.trim()
    };
    let project_name = if project_name.is_empty() {
        "FXLadder Studio Project"
    } else {
        project_name
    };

    let target_name = if opts.target_name.trim().is_empty() {
        program.hardware.trim()
    } else {
        opts.target_name.trim()
    };
    let target_name = if target_name.is_empty() {
        FX3U_HARDWARE_NAME
    } else {
        target_name
    };

    let fx_series = program.fx_series();
    let network_count = program.rungs.len();
    let element_count: usize = program
        .rungs
        .iter()
        .map(|r| count_elements_recursive(&r.elements))
        .sum();

    let compile_res = compile_ladder_to_fx(program);
    let validation = validate_program(program);
    let error_count = validation.error_count();
    let warning_count = validation.warning_count();
    let info_count = validation
        .issues
        .iter()
        .filter(|i| matches!(i.severity, ValidationSeverity::Info | ValidationSeverity::Unknown))
        .count();

    let mut html = String::with_capacity(24 * 1024);

    // Document envelope & styles
    let _ = writeln!(html, "<!DOCTYPE html>");
    let _ = writeln!(html, "<html lang=\"en\">");
    let _ = writeln!(html, "<head>");
    let _ = writeln!(html, "  <meta charset=\"UTF-8\">");
    let _ = writeln!(
        html,
        "  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">"
    );
    let _ = writeln!(
        html,
        "  <title>{} — PLC Project Documentation</title>",
        escape_html(project_name)
    );
    let _ = writeln!(html, "  <style>{}</style>", REPORT_CSS);
    let _ = writeln!(html, "</head>");
    let _ = writeln!(html, "<body>");
    let _ = writeln!(html, "<div class=\"report-shell\">");

    // Screen-only print helper bar
    let _ = writeln!(html, "  <div class=\"print-toolbar no-print\">");
    let _ = writeln!(
        html,
        "    <span>Self-contained engineering handover report &middot; Use Browser Print &rarr; Save as PDF for archival</span>"
    );
    let _ = writeln!(
        html,
        "    <button class=\"print-btn\" type=\"button\" onclick=\"window.print()\">Print / Save as PDF</button>"
    );
    let _ = writeln!(html, "  </div>");

    // Executive Header
    let _ = writeln!(html, "  <header class=\"doc-header\">");
    let _ = writeln!(
        html,
        "    <div class=\"doc-badge\">PLC Engineering Handover Documentation</div>"
    );
    let _ = writeln!(html, "    <h1>{}</h1>", escape_html(project_name));
    let _ = writeln!(html, "    <div class=\"doc-meta\">");
    let _ = writeln!(
        html,
        "      <span>Target MCU / PLC: <strong>{}</strong></span>",
        escape_html(target_name)
    );
    let _ = writeln!(
        html,
        "      <span>Architecture: <strong>{}</strong></span>",
        escape_html(fx_series.display_name())
    );
    if let Some(ref author) = opts.author {
        let trimmed = author.trim();
        if !trimmed.is_empty() {
            let _ = writeln!(
                html,
                "      <span>Author: <strong>{}</strong></span>",
                escape_html(trimmed)
            );
        }
    }
    let _ = writeln!(html, "    </div>");
    let _ = writeln!(html, "  </header>");

    let _ = writeln!(html, "  <main class=\"content\">");

    // Summary KPI Cards
    let _ = writeln!(html, "    <div class=\"kpi-grid\">");

    // Card 1: Target
    let _ = writeln!(html, "      <div class=\"kpi-card\">");
    let _ = writeln!(html, "        <div class=\"kpi-label\">Target Controller</div>");
    let _ = writeln!(
        html,
        "        <div class=\"kpi-value\">{}</div>",
        escape_html(target_name)
    );
    let _ = writeln!(
        html,
        "        <div class=\"kpi-sub\">{} &middot; max {} steps</div>",
        escape_html(fx_series.short_name()),
        fx_series.max_program_steps()
    );
    let _ = writeln!(html, "      </div>");

    // Card 2: Networks
    let _ = writeln!(html, "      <div class=\"kpi-card\">");
    let _ = writeln!(html, "        <div class=\"kpi-label\">Ladder Networks</div>");
    let _ = writeln!(
        html,
        "        <div class=\"kpi-value\">{} Rung{}</div>",
        network_count,
        if network_count == 1 { "" } else { "s" }
    );
    let _ = writeln!(
        html,
        "        <div class=\"kpi-sub\">{} element{} &middot; {} I/O mapping{}</div>",
        element_count,
        if element_count == 1 { "" } else { "s" },
        program.io_mappings.len(),
        if program.io_mappings.len() == 1 { "" } else { "s" }
    );
    let _ = writeln!(html, "      </div>");

    // Card 3: Compiled Steps / Bytes
    let _ = writeln!(html, "      <div class=\"kpi-card\">");
    let _ = writeln!(html, "        <div class=\"kpi-label\">Compiled FX Binary</div>");
    match &compile_res {
        Ok(compiled) => {
            let bytes_len = compiled.bytes.len();
            let steps = bytes_len / 2;
            let _ = writeln!(
                html,
                "        <div class=\"kpi-value\">{} Steps</div>",
                steps
            );
            let warn_note = if compiled.warnings.is_empty() {
                format!("{} bytes &middot; clean build", bytes_len)
            } else {
                format!(
                    "{} bytes &middot; {} compiler warning{}",
                    bytes_len,
                    compiled.warnings.len(),
                    if compiled.warnings.len() == 1 { "" } else { "s" }
                )
            };
            let _ = writeln!(html, "        <div class=\"kpi-sub\">{}</div>", warn_note);
        }
        Err(_) => {
            let _ = writeln!(
                html,
                "        <div class=\"kpi-value\"><span class=\"pill pill-err\">COMPILE FAILED</span></div>"
            );
            let _ = writeln!(
                html,
                "        <div class=\"kpi-sub\">See build &amp; validation notes below</div>"
            );
        }
    }
    let _ = writeln!(html, "      </div>");

    // Card 4: Validation Summary
    let _ = writeln!(html, "      <div class=\"kpi-card\">");
    let _ = writeln!(html, "        <div class=\"kpi-label\">Validation Status</div>");
    let (badge_cls, badge_txt) = if error_count > 0 {
        ("pill-err", "FAILED")
    } else if warning_count > 0 {
        ("pill-warn", "WARNINGS")
    } else {
        ("pill-ok", "PASSED")
    };
    let _ = writeln!(
        html,
        "        <div class=\"kpi-value\"><span class=\"pill {}\">{}</span></div>",
        badge_cls, badge_txt
    );
    let _ = writeln!(
        html,
        "        <div class=\"kpi-sub\">{} error{}, {} warning{}{}</div>",
        error_count,
        if error_count == 1 { "" } else { "s" },
        warning_count,
        if warning_count == 1 { "" } else { "s" },
        if info_count > 0 {
            format!(", {} info", info_count)
        } else {
            String::new()
        }
    );
    let _ = writeln!(html, "      </div>");
    let _ = writeln!(html, "    </div>");

    // Compilation & Validation Summary section
    let _ = writeln!(html, "    <section class=\"section\" id=\"validation\">");
    let _ = writeln!(html, "      <div class=\"section-header\">");
    let _ = writeln!(html, "        <h2>1. Build &amp; Validation Summary</h2>");
    let _ = writeln!(
        html,
        "        <span class=\"section-count\">{} finding{}</span>",
        validation.issues.len(),
        if validation.issues.len() == 1 { "" } else { "s" }
    );
    let _ = writeln!(html, "      </div>");

    if let Err(ref compile_err) = compile_res {
        let _ = writeln!(
            html,
            "      <div class=\"notice notice-err\"><strong>FX Compiler Error:</strong> {}</div>",
            escape_html(compile_err)
        );
    } else if let Ok(ref compiled) = compile_res {
        for warn in &compiled.warnings {
            let _ = writeln!(
                html,
                "      <div class=\"notice notice-warn\"><strong>FX Compiler Warning:</strong> {}</div>",
                escape_html(warn)
            );
        }
    }

    if validation.issues.is_empty() {
        let _ = writeln!(
            html,
            "      <div class=\"notice notice-ok\">All IEC 61131-3 &amp; Mitsubishi {} validation rules passed with 0 errors and 0 warnings.</div>",
            escape_html(fx_series.short_name())
        );
    } else {
        let _ = writeln!(html, "      <table>");
        let _ = writeln!(
            html,
            "        <thead><tr><th>Rule</th><th>Severity</th><th>Rung</th><th>Message</th><th>Recommendation</th></tr></thead>"
        );
        let _ = writeln!(html, "        <tbody>");
        for issue in &validation.issues {
            let sev_cls = match issue.severity {
                ValidationSeverity::Error => "pill-err",
                ValidationSeverity::Warning => "pill-warn",
                ValidationSeverity::Info | ValidationSeverity::Unknown => "pill-info",
            };
            let _ = writeln!(
                html,
                "          <tr><td class=\"mono\">{}</td><td><span class=\"pill {}\">{}</span></td><td class=\"mono\">R{}</td><td>{}</td><td>{}</td></tr>",
                escape_html(issue.rule_id),
                sev_cls,
                escape_html(issue.severity.label()),
                issue.rung_idx,
                escape_html(&issue.message),
                escape_html(&issue.suggestion),
            );
        }
        let _ = writeln!(html, "        </tbody>");
        let _ = writeln!(html, "      </table>");
    }
    let _ = writeln!(html, "    </section>");

    let mut sec_num = 2usize;

    // Embedded Light-Theme SVG Ladder Schematic
    if opts.include_svg {
        let svg_opts = SvgExportOptions {
            title: project_name.to_string(),
            include_symbol_table: false,
            dark_theme: false,
        };
        let svg_markup = export_program_to_svg(program, &svg_opts);

        let _ = writeln!(html, "    <section class=\"section\" id=\"schematic\">");
        let _ = writeln!(html, "      <div class=\"section-header\">");
        let _ = writeln!(
            html,
            "        <h2>{}. Ladder Diagram Schematic</h2>",
            sec_num
        );
        let _ = writeln!(
            html,
            "        <span class=\"section-count\">{} network{} &middot; Light Print Vector SVG</span>",
            network_count,
            if network_count == 1 { "" } else { "s" }
        );
        let _ = writeln!(html, "      </div>");
        let _ = writeln!(html, "      <div class=\"svg-frame\">");
        html.push_str(&svg_markup);
        let _ = writeln!(html, "      </div>");
        let _ = writeln!(html, "    </section>");
        sec_num += 1;
    }

    // I/O Mapping & Global Symbol Table
    if opts.include_symbols {
        let sym_rows = collect_merged_symbols(program, symbol_table);
        let _ = writeln!(html, "    <section class=\"section\" id=\"symbols\">");
        let _ = writeln!(html, "      <div class=\"section-header\">");
        let _ = writeln!(
            html,
            "        <h2>{}. I/O Mapping &amp; Global Symbol Table</h2>",
            sec_num
        );
        let _ = writeln!(
            html,
            "        <span class=\"section-count\">{} entr{}</span>",
            sym_rows.len(),
            if sym_rows.len() == 1 { "y" } else { "ies" }
        );
        let _ = writeln!(html, "      </div>");

        if sym_rows.is_empty() {
            let _ = writeln!(
                html,
                "      <div class=\"empty-state\">No hardware I/O mappings or global symbols defined.</div>"
            );
        } else {
            let _ = writeln!(html, "      <table>");
            let _ = writeln!(
                html,
                "        <thead><tr><th>Address</th><th>Symbol</th><th>Direction / Type</th><th>HW Pin</th><th>Comment</th></tr></thead>"
            );
            let _ = writeln!(html, "        <tbody>");
            for row in &sym_rows {
                let pin_display = if row.hw_pin.trim().is_empty() {
                    "—".to_string()
                } else {
                    escape_html(&row.hw_pin)
                };
                let sym_display = if row.symbol.trim().is_empty() {
                    "—".to_string()
                } else {
                    escape_html(&row.symbol)
                };
                let _ = writeln!(
                    html,
                    "          <tr><td class=\"addr\">{}</td><td class=\"mono\">{}</td><td>{}</td><td class=\"mono\">{}</td><td>{}</td></tr>",
                    escape_html(&row.address),
                    sym_display,
                    escape_html(&row.direction_type),
                    pin_display,
                    escape_html(&row.comment),
                );
            }
            let _ = writeln!(html, "        </tbody>");
            let _ = writeln!(html, "      </table>");
        }
        let _ = writeln!(html, "    </section>");
        sec_num += 1;
    }

    // Cross-Reference Table
    if opts.include_cross_ref {
        let xref = build_cross_reference(program);
        let _ = writeln!(html, "    <section class=\"section\" id=\"cross-ref\">");
        let _ = writeln!(html, "      <div class=\"section-header\">");
        let _ = writeln!(
            html,
            "        <h2>{}. Device Cross-Reference &amp; Used Devices</h2>",
            sec_num
        );
        let _ = writeln!(
            html,
            "        <span class=\"section-count\">{} device{} &middot; {} double-coil{}</span>",
            xref.entries.len(),
            if xref.entries.len() == 1 { "" } else { "s" },
            xref.double_coil_count,
            if xref.double_coil_count == 1 { "" } else { "s" }
        );
        let _ = writeln!(html, "      </div>");

        if xref.double_coil_count > 0 {
            let _ = writeln!(
                html,
                "      <div class=\"notice notice-err\"><strong>Double-Coil Warning:</strong> {} device{} driven by multiple normal OUT coils. Review highlighted rows below.</div>",
                xref.double_coil_count,
                if xref.double_coil_count == 1 { " is" } else { "s are" }
            );
        }

        if xref.entries.is_empty() {
            let _ = writeln!(
                html,
                "      <div class=\"empty-state\">No PLC devices referenced in ladder networks.</div>"
            );
        } else {
            let _ = writeln!(html, "      <table>");
            let _ = writeln!(
                html,
                "        <thead><tr><th>Device</th><th>Symbol</th><th>Class</th><th class=\"num\">Reads</th><th class=\"num\">Writes</th><th>Status</th><th>References (Rung:Op)</th></tr></thead>"
            );
            let _ = writeln!(html, "        <tbody>");
            for entry in &xref.entries {
                let row_cls = if entry.has_double_coil {
                    " class=\"row-double-coil\""
                } else {
                    ""
                };
                let sym = if entry.symbol.trim().is_empty() {
                    "—".to_string()
                } else {
                    escape_html(&entry.symbol)
                };
                let status_html = if entry.has_double_coil {
                    "<span class=\"pill pill-err\">DOUBLE COIL</span>"
                } else if entry.write_count == 0 {
                    "<span class=\"pill pill-info\">READ-ONLY</span>"
                } else if entry.read_count == 0 {
                    "<span class=\"pill pill-warn\">WRITE-ONLY</span>"
                } else {
                    "<span class=\"pill pill-ok\">R/W</span>"
                };

                let mut refs_html = String::new();
                for u in &entry.usages {
                    let tag_cls = match u.access {
                        AccessKind::Read => "ref-read",
                        AccessKind::Write => "ref-write",
                        AccessKind::ReadWrite => "ref-rw",
                    };
                    let _ = write!(
                        refs_html,
                        "<span class=\"ref-tag {}\">R{}:{}</span>",
                        tag_cls,
                        u.rung_index,
                        escape_html(&u.kind_label)
                    );
                }

                let _ = writeln!(
                    html,
                    "          <tr{}><td class=\"addr\">{}</td><td class=\"mono\">{}</td><td class=\"mono\">{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td>{}</td><td><div class=\"ref-list\">{}</div></td></tr>",
                    row_cls,
                    escape_html(&entry.address),
                    sym,
                    escape_html(&entry.device_class),
                    entry.read_count,
                    entry.write_count,
                    status_html,
                    refs_html,
                );
            }
            let _ = writeln!(html, "        </tbody>");
            let _ = writeln!(html, "      </table>");
        }
        let _ = writeln!(html, "    </section>");
        sec_num += 1;
    }

    // PLC Latch & Parameter Header Summary
    if opts.include_parameters {
        let cap_label = params
            .memory_capacity()
            .map(|c| c.label().to_string())
            .unwrap_or_else(|| format!("Custom (0x{:02X})", params.memory_capacity_byte()));
        let plc_title = params.project_title();
        let plc_title_disp = if plc_title.is_empty() {
            "—".to_string()
        } else {
            escape_html(&plc_title)
        };
        let param_validation = params.validate();
        let (lm_s, lm_e) = params.latch_m();
        let (ls_s, ls_e) = params.latch_s();
        let (lc16_s, lc16_e) = params.latch_c16();
        let (lc32_s, lc32_e) = params.latch_c32();
        let (ld_s, ld_e) = params.latch_d();

        let _ = writeln!(html, "    <section class=\"section\" id=\"parameters\">");
        let _ = writeln!(html, "      <div class=\"section-header\">");
        let _ = writeln!(
            html,
            "        <h2>{}. PLC Parameters &amp; Retentive Latch Ranges</h2>",
            sec_num
        );
        let _ = writeln!(
            html,
            "        <span class=\"section-count\">92-byte FX Parameter Header (0x8000&ndash;0x805B)</span>"
        );
        let _ = writeln!(html, "      </div>");

        match &param_validation {
            Ok(warns) if warns.is_empty() => {}
            Ok(warns) => {
                for w in warns {
                    let _ = writeln!(
                        html,
                        "      <div class=\"notice notice-warn\"><strong>Parameter Notice:</strong> {}</div>",
                        escape_html(w)
                    );
                }
            }
            Err(err) => {
                let _ = writeln!(
                    html,
                    "      <div class=\"notice notice-err\"><strong>Parameter Header Error:</strong> {}</div>",
                    escape_html(err)
                );
            }
        }

        let _ = writeln!(html, "      <div class=\"param-meta-grid\">");
        let _ = writeln!(
            html,
            "        <div class=\"param-meta-box\"><div class=\"label\">Embedded PLC Title</div><div class=\"val\">{}</div></div>",
            plc_title_disp
        );
        let _ = writeln!(
            html,
            "        <div class=\"param-meta-box\"><div class=\"label\">Program Memory Capacity</div><div class=\"val\">{}</div></div>",
            escape_html(&cap_label)
        );
        let param_status = match &param_validation {
            Ok(w) if w.is_empty() => "<span class=\"pill pill-ok\">VALID</span>",
            Ok(_) => "<span class=\"pill pill-warn\">VALID (NOTICE)</span>",
            Err(_) => "<span class=\"pill pill-err\">INVALID</span>",
        };
        let _ = writeln!(
            html,
            "        <div class=\"param-meta-box\"><div class=\"label\">Header Integrity</div><div class=\"val\">{}</div></div>",
            param_status
        );
        let _ = writeln!(html, "      </div>");

        let _ = writeln!(html, "      <table>");
        let _ = writeln!(
            html,
            "        <thead><tr><th>Device Group</th><th>Header Offset</th><th>Latch Start</th><th>Latch End</th><th>Retentive Range</th></tr></thead>"
        );
        let _ = writeln!(html, "        <tbody>");
        let latch_rows = [
            ("Auxiliary Relays (M)", "0x30..0x33", format!("M{}", lm_s), format!("M{}", lm_e), format!("M{} .. M{}", lm_s, lm_e)),
            ("State Relays (S)", "0x34..0x37", format!("S{}", ls_s), format!("S{}", ls_e), format!("S{} .. S{}", ls_s, ls_e)),
            ("16-bit Counters (C)", "0x38..0x3B", format!("C{}", lc16_s), format!("C{}", lc16_e), format!("C{} .. C{}", lc16_s, lc16_e)),
            ("32-bit Counters (C)", "0x3C..0x3F", format!("C{}", lc32_s), format!("C{}", lc32_e), format!("C{} .. C{}", lc32_s, lc32_e)),
            ("Data Registers (D)", "0x40..0x43", format!("D{}", ld_s), format!("D{}", ld_e), format!("D{} .. D{}", ld_s, ld_e)),
        ];
        for (group, offset, start, end, range) in latch_rows {
            let _ = writeln!(
                html,
                "          <tr><td>{}</td><td class=\"mono\">{}</td><td class=\"mono\">{}</td><td class=\"mono\">{}</td><td class=\"addr\">{}</td></tr>",
                group, offset, start, end, range
            );
        }
        let _ = writeln!(html, "        </tbody>");
        let _ = writeln!(html, "      </table>");

        let _ = writeln!(html, "      <details class=\"hex-dump\">");
        let _ = writeln!(
            html,
            "        <summary>Raw 92-byte Parameter Header Hex Dump</summary>"
        );
        let _ = writeln!(
            html,
            "        <pre>{}</pre>",
            escape_html(&params.to_hex_string())
        );
        let _ = writeln!(html, "      </details>");
        let _ = writeln!(html, "    </section>");
    }

    // Footer
    let _ = writeln!(html, "    <footer class=\"doc-footer\">");
    let _ = writeln!(
        html,
        "      <span>Generated by <strong>FXLadder Studio</strong></span>"
    );
    let _ = writeln!(
        html,
        "      <span>Self-contained HTML5 Engineering Report &middot; Print-ready PDF</span>"
    );
    let _ = writeln!(html, "    </footer>");

    let _ = writeln!(html, "  </main>");
    let _ = writeln!(html, "</div>");
    let _ = writeln!(html, "</body>");
    let _ = writeln!(html, "</html>");

    html
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::{CoilMode, ContactMode, Rung};

    #[test]
    fn escape_html_escapes_all_special_characters() {
        assert_eq!(
            escape_html(r#"<script>alert("xss" & '1')</script>"#),
            "&lt;script&gt;alert(&quot;xss&quot; &amp; &#39;1&#39;)&lt;/script&gt;"
        );
    }

    #[test]
    fn exports_complete_demo_report_with_all_sections() {
        let prog = LadderProgram::new_demo_program();
        let params = FxParameterHeader::default_fx3u();
        let opts = ProjectReportOptions {
            project_name: "Conveyor Line Alpha".to_string(),
            target_name: "Mitsubishi PLC FX3U (RP2040)".to_string(),
            author: Some("Control Engineering Team".to_string()),
            include_svg: true,
            include_symbols: true,
            include_cross_ref: true,
            include_parameters: true,
        };

        let html = export_project_report_html(&prog, &prog.symbols, &params, &opts);

        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.trim_end().ends_with("</html>"));
        assert!(html.contains("@media print"));
        assert!(!html.contains("<link "));
        assert!(!html.contains("<script"));
        assert!(!html.contains("https://"));

        // Header & KPI cards
        assert!(html.contains("Conveyor Line Alpha"));
        assert!(html.contains("Mitsubishi PLC FX3U (RP2040)"));
        assert!(html.contains("Control Engineering Team"));
        assert!(html.contains("Steps"));
        assert!(html.contains("PASSED"));

        // Embedded Light-theme SVG schematic
        assert!(html.contains(r#"<svg xmlns="http://www.w3.org/2000/svg""#));
        assert!(html.contains("</svg>"));

        // Symbol table entries
        assert!(html.contains("START_PB"));
        assert!(html.contains("MOTOR_RUN"));

        // Cross-reference table
        assert!(html.contains("Device Cross-Reference"));
        assert!(html.contains("R0:NO"));

        // Parameter header latch ranges
        assert!(html.contains("M500 .. M1023"));
        assert!(html.contains("S500 .. S999"));
        assert!(html.contains("C100 .. C199"));
        assert!(html.contains("C220 .. C255"));
        assert!(html.contains("D200 .. D511"));
        assert!(html.contains("2000 steps (0x02)"));
    }

    #[test]
    fn escapes_user_strings_across_header_symbols_and_comments() {
        let mut prog = LadderProgram::new_empty();
        prog.rungs[0].comment = "Safety <Interlock> & \"Guard\" 'Check'".to_string();
        let id1 = prog.alloc_id();
        let id2 = prog.alloc_id();
        prog.rungs[0].elements = vec![
            LadderElement::new_contact(id1, "X0", "X0", ContactMode::NormallyOpen),
            LadderElement::new_coil(id2, "Y0", "Y0", CoilMode::Normal),
        ];

        let mut sym_table = GlobalSymbolTable::new();
        sym_table.set_symbol(
            "X0",
            "<IN_0>&\"A\"",
            Some("Comment with <script>bad()</script> & 'quotes'"),
        );

        let mut params = FxParameterHeader::default_fx3u();
        params.set_project_title("A<B>&C");

        let opts = ProjectReportOptions {
            project_name: "<b>Plant & Mill</b>".to_string(),
            target_name: "FX3U <Rev2>".to_string(),
            author: Some("O'Connor & Co <eng>".to_string()),
            ..ProjectReportOptions::default()
        };

        let html = export_project_report_html(&prog, &sym_table, &params, &opts);

        assert!(!html.contains("<script>bad()</script>"));
        assert!(!html.contains("<b>Plant & Mill</b>"));
        assert!(html.contains("&lt;b&gt;Plant &amp; Mill&lt;/b&gt;"));
        assert!(html.contains("FX3U &lt;Rev2&gt;"));
        assert!(html.contains("O&#39;Connor &amp; Co &lt;eng&gt;"));
        assert!(html.contains("&lt;IN_0&gt;&amp;&quot;A&quot;"));
        assert!(html.contains("Comment with &lt;script&gt;bad()&lt;/script&gt; &amp; &#39;quotes&#39;"));
        assert!(html.contains("A&lt;B&gt;&amp;C"));
    }

    #[test]
    fn respects_section_visibility_options() {
        let prog = LadderProgram::new_demo_program();
        let params = FxParameterHeader::default_fx3u();
        let opts = ProjectReportOptions {
            project_name: "Minimal Report".to_string(),
            target_name: "FX3U".to_string(),
            author: None,
            include_svg: false,
            include_symbols: false,
            include_cross_ref: false,
            include_parameters: false,
        };

        let html = export_project_report_html(&prog, &prog.symbols, &params, &opts);

        assert!(html.contains("Minimal Report"));
        assert!(!html.contains("<svg "));
        assert!(!html.contains("id=\"symbols\""));
        assert!(!html.contains("id=\"cross-ref\""));
        assert!(!html.contains("id=\"parameters\""));
    }

    #[test]
    fn surfaces_double_coil_and_validation_errors_cleanly() {
        let mut prog = LadderProgram::new_empty();
        let r0 = Rung {
            id: 0,
            comment: "First driver".to_string(),
            elements: vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ],
            is_energized: false,
        };
        let r1 = Rung {
            id: 1,
            comment: "Duplicate driver".to_string(),
            elements: vec![
                LadderElement::new_contact(3, "X1", "X1", ContactMode::NormallyOpen),
                LadderElement::new_coil(4, "Y0", "Y0", CoilMode::Normal),
            ],
            is_energized: false,
        };
        prog.rungs = vec![r0, r1];

        let params = FxParameterHeader::default_fx3u();
        let html = export_project_report_html(
            &prog,
            &prog.symbols,
            &params,
            &ProjectReportOptions::default(),
        );

        assert!(html.contains("DOUBLE COIL"));
        assert!(html.contains("Double-Coil Warning"));
    }
}
