//! Verify / Compare Program with PLC Dialog & Pre-Write Backup IL Formatter.
//!
//! Compares the active PC editor program against the live machine code stored in
//! a connected Mitsubishi FX1N / FX3U PLC at both the raw bytecode level and the
//! GX Works2 Instruction List (IL) step level, with a color-coded side-by-side
//! diff viewer.

use std::time::Duration;

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Window};
use fxladder_core::{
    compile_ladder_to_fx, decompile_fx_to_ladder, Document, FxProgramBackup, IlParser, IlStepLine,
};

use crate::panels::dialog_style::{self, DialogAccent};
use crate::plc_connection::{
    normalize_fx_backup_bytes, PlcConnectionConfig, PlcConnectionManager,
};
use crate::target::PlcTarget;
use crate::theme::ThemePalette;

/// Classification of a single row in the PC vs. PLC Instruction List step diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyDiffKind {
    /// Identical instruction in both PC and PLC programs.
    Match,
    /// Instruction differs between PC and PLC at aligned positions.
    Changed,
    /// Instruction exists only in the PC editor program.
    PcOnly,
    /// Instruction exists only in the PLC hardware memory.
    PlcOnly,
}

/// One aligned row in the side-by-side PC vs. PLC Instruction List diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyDiffLine {
    pub kind: VerifyDiffKind,
    pub pc_step: Option<usize>,
    pub pc_text: Option<String>,
    pub plc_step: Option<usize>,
    pub plc_text: Option<String>,
}

/// Result of comparing the PC editor program against raw PLC program bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReport {
    pub pc_byte_len: usize,
    pub plc_byte_len: usize,
    pub pc_step_count: usize,
    pub plc_step_count: usize,
    pub byte_match_count: usize,
    pub first_mismatch_byte: Option<usize>,
    pub exact_match: bool,
    pub diff_lines: Vec<VerifyDiffLine>,
}

impl VerifyReport {
    pub fn matched_line_count(&self) -> usize {
        self.diff_lines
            .iter()
            .filter(|l| l.kind == VerifyDiffKind::Match)
            .count()
    }

    pub fn changed_count(&self) -> usize {
        self.diff_lines
            .iter()
            .filter(|l| l.kind == VerifyDiffKind::Changed)
            .count()
    }

    pub fn pc_only_count(&self) -> usize {
        self.diff_lines
            .iter()
            .filter(|l| l.kind == VerifyDiffKind::PcOnly)
            .count()
    }

    pub fn plc_only_count(&self) -> usize {
        self.diff_lines
            .iter()
            .filter(|l| l.kind == VerifyDiffKind::PlcOnly)
            .count()
    }

    pub fn has_step_diffs(&self) -> bool {
        self.diff_lines
            .iter()
            .any(|l| l.kind != VerifyDiffKind::Match)
    }
}

/// Persistent UI state for the Verify / Compare Program with PLC modal dialog.
#[derive(Debug, Clone, Default)]
pub struct PlcVerifyDialogState {
    pub report: Option<VerifyReport>,
    pub status_message: String,
    pub is_error: bool,
    pub last_port: Option<String>,
    pub last_baud: Option<u32>,
    pub show_only_diffs: bool,
    /// Optional explicit fallback connection config supplied by the host app.
    pub fallback_config: Option<PlcConnectionConfig>,
}

impl PlcVerifyDialogState {
    pub fn clear(&mut self) {
        self.report = None;
        self.status_message.clear();
        self.is_error = false;
        self.last_port = None;
        self.last_baud = None;
    }
}

/// Pure helper that compiles `pc_doc`, decompiles `plc_bytes` for `target`, and builds
/// a byte-level + GX Works2 IL step-level [`VerifyReport`].
pub fn compute_verify_report(
    pc_doc: &Document,
    target: PlcTarget,
    plc_bytes: &[u8],
) -> Result<VerifyReport, String> {
    let pc_compiled = compile_ladder_to_fx(&pc_doc.program)
        .map_err(|e| format!("Failed to compile PC program: {}", e))?;
    let plc_trimmed = normalize_fx_backup_bytes(plc_bytes)
        .map_err(|e| format!("Invalid PLC program bytes: {}", e))?;

    let pc_bytes = &pc_compiled.bytes;
    let min_len = pc_bytes.len().min(plc_trimmed.len());
    let mut byte_match_count = 0usize;
    let mut first_mismatch_byte = None;
    for i in 0..min_len {
        if pc_bytes[i] == plc_trimmed[i] {
            byte_match_count += 1;
        } else if first_mismatch_byte.is_none() {
            first_mismatch_byte = Some(i);
        }
    }
    if first_mismatch_byte.is_none() && pc_bytes.len() != plc_trimmed.len() {
        first_mismatch_byte = Some(min_len);
    }
    let exact_match = pc_bytes == plc_trimmed.as_slice();

    let (pc_steps, pc_step_count) = IlParser::export_gx_works2_steps(&pc_doc.program)
        .map_err(|e| format!("Failed to export PC IL steps: {}", e))?;
    let plc_program = decompile_fx_to_ladder(&plc_trimmed, target.hardware_name())
        .map_err(|e| format!("Failed to decompile PLC program: {}", e))?;
    let (plc_steps, plc_step_count) = IlParser::export_gx_works2_steps(&plc_program)
        .map_err(|e| format!("Failed to export PLC IL steps: {}", e))?;

    let diff_lines = diff_step_lines(&pc_steps, &plc_steps);

    Ok(VerifyReport {
        pc_byte_len: pc_bytes.len(),
        plc_byte_len: plc_trimmed.len(),
        pc_step_count,
        plc_step_count,
        byte_match_count,
        first_mismatch_byte,
        exact_match,
        diff_lines,
    })
}

/// Decompile a pre-write [`FxProgramBackup`] into a human-readable, re-importable
/// Mitsubishi FX Instruction List (`.il`) string for `"Save Backup (.il)"`.
pub fn format_backup_as_il(backup: &FxProgramBackup, target: PlcTarget) -> Result<String, String> {
    let trimmed = normalize_fx_backup_bytes(&backup.bytes)
        .map_err(|e| format!("Cannot format backup as IL: {}", e))?;
    let prog = decompile_fx_to_ladder(&trimmed, target.hardware_name())
        .map_err(|e| format!("Failed to decompile PLC backup: {}", e))?;
    let il_body = IlParser::export_il(&prog);
    let model = backup.model_id.as_deref().unwrap_or("Unknown");
    let header = format!(
        "(* Pre-Write PLC Backup Snapshot | Target: {} | Model ID: {} | Addr: 0x{:04X} | Raw Bytes: {} | Trimmed: {} | Checksum: 0x{:04X} *)\n",
        target.mcu_name(),
        model,
        backup.start_addr,
        backup.bytes.len(),
        trimmed.len(),
        backup.checksum,
    );
    Ok(format!("{}{}", header, il_body))
}

#[derive(Debug, Clone)]
enum RawDiffOp {
    Match(usize, usize),
    PcOnly(usize),
    PlcOnly(usize),
}

fn diff_step_lines(pc: &[IlStepLine], plc: &[IlStepLine]) -> Vec<VerifyDiffLine> {
    let n = pc.len();
    let m = plc.len();

    let raw_ops = if n.saturating_mul(m) <= 500_000 {
        // Exact LCS DP table for clean alignment when rungs are inserted or deleted.
        let stride = m + 1;
        let mut dp = vec![0u32; (n + 1) * stride];
        for i in (0..n).rev() {
            let pc_txt = pc[i].text.trim();
            for j in (0..m).rev() {
                dp[i * stride + j] = if pc_txt == plc[j].text.trim() {
                    dp[(i + 1) * stride + (j + 1)] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                };
            }
        }
        let mut ops = Vec::with_capacity(n.max(m));
        let (mut i, mut j) = (0usize, 0usize);
        while i < n && j < m {
            if pc[i].text.trim() == plc[j].text.trim() {
                ops.push(RawDiffOp::Match(i, j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)] {
                ops.push(RawDiffOp::PcOnly(i));
                i += 1;
            } else {
                ops.push(RawDiffOp::PlcOnly(j));
                j += 1;
            }
        }
        while i < n {
            ops.push(RawDiffOp::PcOnly(i));
            i += 1;
        }
        while j < m {
            ops.push(RawDiffOp::PlcOnly(j));
            j += 1;
        }
        ops
    } else {
        // Fallback linear walk for unusually large programs.
        let mut ops = Vec::with_capacity(n.max(m));
        let common = n.min(m);
        for k in 0..common {
            if pc[k].text.trim() == plc[k].text.trim() {
                ops.push(RawDiffOp::Match(k, k));
            } else {
                ops.push(RawDiffOp::PcOnly(k));
                ops.push(RawDiffOp::PlcOnly(k));
            }
        }
        for k in common..n {
            ops.push(RawDiffOp::PcOnly(k));
        }
        for k in common..m {
            ops.push(RawDiffOp::PlcOnly(k));
        }
        ops
    };

    // Coalesce adjacent non-matching runs into paired Changed rows + leftover PcOnly/PlcOnly rows.
    let mut out = Vec::with_capacity(raw_ops.len());
    let mut idx = 0usize;
    while idx < raw_ops.len() {
        match raw_ops[idx] {
            RawDiffOp::Match(pi, qi) => {
                out.push(VerifyDiffLine {
                    kind: VerifyDiffKind::Match,
                    pc_step: pc[pi].step,
                    pc_text: Some(pc[pi].text.clone()),
                    plc_step: plc[qi].step,
                    plc_text: Some(plc[qi].text.clone()),
                });
                idx += 1;
            }
            RawDiffOp::PcOnly(_) | RawDiffOp::PlcOnly(_) => {
                let mut pc_run = Vec::new();
                let mut plc_run = Vec::new();
                while idx < raw_ops.len() {
                    match raw_ops[idx] {
                        RawDiffOp::PcOnly(pi) => {
                            pc_run.push(pi);
                            idx += 1;
                        }
                        RawDiffOp::PlcOnly(qi) => {
                            plc_run.push(qi);
                            idx += 1;
                        }
                        RawDiffOp::Match(_, _) => break,
                    }
                }
                let paired = pc_run.len().min(plc_run.len());
                for k in 0..paired {
                    let pi = pc_run[k];
                    let qi = plc_run[k];
                    out.push(VerifyDiffLine {
                        kind: VerifyDiffKind::Changed,
                        pc_step: pc[pi].step,
                        pc_text: Some(pc[pi].text.clone()),
                        plc_step: plc[qi].step,
                        plc_text: Some(plc[qi].text.clone()),
                    });
                }
                for &pi in &pc_run[paired..] {
                    out.push(VerifyDiffLine {
                        kind: VerifyDiffKind::PcOnly,
                        pc_step: pc[pi].step,
                        pc_text: Some(pc[pi].text.clone()),
                        plc_step: None,
                        plc_text: None,
                    });
                }
                for &qi in &plc_run[paired..] {
                    out.push(VerifyDiffLine {
                        kind: VerifyDiffKind::PlcOnly,
                        pc_step: None,
                        pc_text: None,
                        plc_step: plc[qi].step,
                        plc_text: Some(plc[qi].text.clone()),
                    });
                }
            }
        }
    }

    out
}

/// Render the frameless modal Verify / Compare Program with PLC dialog.
pub fn render_plc_verify_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    state: &mut PlcVerifyDialogState,
    doc: &Document,
    plc_conn: &mut PlcConnectionManager,
    target: PlcTarget,
    palette: &ThemePalette,
) {
    if !*open {
        return;
    }

    let pal = *palette;

    // Poll any completed non-blocking verify read from the background worker.
    if let Some(read_res) = plc_conn.poll_verify_result() {
        match read_res {
            Ok(data) => {
                state.last_port = Some(data.port.clone());
                state.last_baud = Some(data.baud);
                match compute_verify_report(doc, target, &data.bytes) {
                    Ok(report) => {
                        state.is_error = false;
                        state.status_message = if report.exact_match {
                            format!(
                                "Exact match — PC and {} PLC ({} @ {} 7E1) are byte-for-byte identical ({} bytes).",
                                target.mcu_name(),
                                data.port,
                                data.baud,
                                report.pc_byte_len
                            )
                        } else {
                            format!(
                                "Differences detected vs. {} PLC ({} @ {} 7E1) — {} changed, {} PC-only, {} PLC-only.",
                                target.mcu_name(),
                                data.port,
                                data.baud,
                                report.changed_count(),
                                report.pc_only_count(),
                                report.plc_only_count()
                            )
                        };
                        state.report = Some(report);
                    }
                    Err(err) => {
                        state.report = None;
                        state.is_error = true;
                        state.status_message = err;
                    }
                }
            }
            Err(err) => {
                state.is_error = true;
                state.status_message = format!("PLC read failed: {}", err);
            }
        }
    }

    let in_progress = plc_conn.is_verify_in_progress();
    if in_progress {
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    if !in_progress && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return;
    }

    let is_connected = plc_conn.is_connected();
    let connected_info = plc_conn.state().connected_info().cloned();

    let accent = if state.is_error {
        DialogAccent::Red
    } else if let Some(ref rep) = state.report {
        if rep.exact_match {
            DialogAccent::Green
        } else {
            DialogAccent::Orange
        }
    } else if !is_connected {
        DialogAccent::Orange
    } else {
        DialogAccent::Blue
    };

    let max_w = (ctx.content_rect().width() - 32.0).max(560.0);
    let target_w = 760.0_f32.min(max_w);

    let mut close_clicked = false;
    let mut trigger_verify = false;

    Window::new("Verify / Compare Program with PLC")
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_style::dialog_window_frame(pal, accent))
        .min_width(540.0_f32.min(max_w))
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            let title = format!("Verify / Compare Program with {} PLC", target.mcu_name());
            let subtitle = match &connected_info {
                Some(info) => format!(
                    "Connected: {} ({} @ {} 7E1 · {})",
                    info.identity.short_label(),
                    info.port,
                    info.baud,
                    info.status.label()
                ),
                None => format!(
                    "Compare local PC editor program against {} PLC program memory (0x805C)",
                    target.mcu_name()
                ),
            };

            if dialog_style::draw_dialog_header_closable(
                ui,
                pal,
                accent,
                "VERIFY",
                &title,
                Some(&subtitle),
            ) {
                close_clicked = true;
            }

            // 1. Disconnected guidance banner when no active PLC session is open
            if !is_connected {
                dialog_style::dialog_status_banner(
                    ui,
                    pal,
                    DialogAccent::Orange,
                    "PLC Not Connected",
                    Some(
                        "Connect to your FX1N / FX3U PLC via PLC -> Connection (or Online toolbar) first, then click \"Read & Compare Now\" to verify program memory.",
                    ),
                );
            }

            // 2. Active non-blocking read progress
            if in_progress {
                let (stage, frac) = plc_conn
                    .verify_progress()
                    .unwrap_or(("Reading PLC program...", 0.15));
                dialog_style::dialog_section_card(ui, pal, Some("Reading PLC Memory"), |ui| {
                    ui.label(
                        RichText::new(stage)
                            .monospace()
                            .size(11.0)
                            .color(pal.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::ProgressBar::new(frac.clamp(0.0, 1.0))
                            .show_percentage()
                            .animate(true),
                    );
                });
            }

            // 3. Error / Result Status Banner
            if state.is_error && !state.status_message.is_empty() {
                dialog_style::dialog_status_banner(
                    ui,
                    pal,
                    DialogAccent::Red,
                    "Verification Error",
                    Some(&state.status_message),
                );
            } else if let Some(ref report) = state.report {
                if report.exact_match {
                    let detail = format!(
                        "PC: {} bytes ({} steps)  ·  PLC: {} bytes ({} steps)  ·  100% byte match",
                        report.pc_byte_len,
                        report.pc_step_count,
                        report.plc_byte_len,
                        report.plc_step_count
                    );
                    dialog_style::dialog_status_banner(
                        ui,
                        pal,
                        DialogAccent::Green,
                        "Exact Match — PC Program Matches PLC Memory",
                        Some(&detail),
                    );
                } else {
                    let max_bytes = report.pc_byte_len.max(report.plc_byte_len);
                    let first_diff = report
                        .first_mismatch_byte
                        .map(|b| format!(" · First diff @ byte 0x{:04X} ({})", b, b))
                        .unwrap_or_default();
                    let detail = format!(
                        "PC: {} B ({} steps)  vs  PLC: {} B ({} steps)  ·  Matched: {}/{} bytes{}",
                        report.pc_byte_len,
                        report.pc_step_count,
                        report.plc_byte_len,
                        report.plc_step_count,
                        report.byte_match_count,
                        max_bytes,
                        first_diff
                    );
                    dialog_style::dialog_status_banner(
                        ui,
                        pal,
                        DialogAccent::Orange,
                        "Program Mismatch Detected",
                        Some(&detail),
                    );
                }
            } else if is_connected && !in_progress {
                dialog_style::dialog_status_banner(
                    ui,
                    pal,
                    DialogAccent::Blue,
                    "Ready to Verify",
                    Some(
                        "Click \"Read & Compare Now\" to upload the PLC's machine code (read-only) and compare it against your current PC program.",
                    ),
                );
            }

            // 4. Side-by-side color-coded IL Step Diff Viewer
            if let Some(ref report) = state.report {
                dialog_style::dialog_section_card(
                    ui,
                    pal,
                    Some("GX Works2 IL Step Comparison (PC vs. PLC)"),
                    |ui| {
                        // Summary pills & filter bar
                        ui.horizontal_wrapped(|ui| {
                            draw_diff_pill(
                                ui,
                                pal,
                                &format!("Match: {}", report.matched_line_count()),
                                pal.accent_ok,
                            );
                            draw_diff_pill(
                                ui,
                                pal,
                                &format!("Changed: {}", report.changed_count()),
                                pal.accent_warn,
                            );
                            draw_diff_pill(
                                ui,
                                pal,
                                &format!("PC Only: {}", report.pc_only_count()),
                                pal.accent_heading,
                            );
                            draw_diff_pill(
                                ui,
                                pal,
                                &format!("PLC Only: {}", report.plc_only_count()),
                                pal.accent_danger,
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.checkbox(&mut state.show_only_diffs, "Differences only");
                                },
                            );
                        });

                        ui.add_space(6.0);

                        let avail_w = ui.available_width().max(480.0);
                        let badge_w = 46.0;
                        let step_w = 48.0;
                        let col_gap = 8.0;
                        let code_w = ((avail_w - badge_w - step_w * 2.0 - col_gap * 5.0) * 0.5)
                            .max(150.0);

                        // Column headers
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            ui.add_sized(
                                [badge_w, 18.0],
                                egui::Label::new(
                                    RichText::new("DIFF")
                                        .strong()
                                        .size(10.0)
                                        .color(pal.rung_text_dim),
                                ),
                            );
                            ui.add_sized(
                                [step_w, 18.0],
                                egui::Label::new(
                                    RichText::new("PC #")
                                        .strong()
                                        .size(10.0)
                                        .color(pal.rung_text_dim),
                                ),
                            );
                            ui.add_sized(
                                [code_w, 18.0],
                                egui::Label::new(
                                    RichText::new("PC PROGRAM (EDITOR)")
                                        .strong()
                                        .size(10.0)
                                        .color(pal.rung_text_dim),
                                ),
                            );
                            ui.add_sized(
                                [step_w, 18.0],
                                egui::Label::new(
                                    RichText::new("PLC #")
                                        .strong()
                                        .size(10.0)
                                        .color(pal.rung_text_dim),
                                ),
                            );
                            ui.add_sized(
                                [code_w, 18.0],
                                egui::Label::new(
                                    RichText::new("PLC MEMORY (HARDWARE)")
                                        .strong()
                                        .size(10.0)
                                        .color(pal.rung_text_dim),
                                ),
                            );
                        });

                        ui.separator();

                        let visible_lines: Vec<&VerifyDiffLine> = report
                            .diff_lines
                            .iter()
                            .filter(|line| {
                                !state.show_only_diffs || line.kind != VerifyDiffKind::Match
                            })
                            .collect();

                        if visible_lines.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("No instruction differences found.")
                                    .size(11.0)
                                    .color(pal.accent_ok),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("plc_verify_step_diff_scroll")
                                .max_height(300.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    for line in visible_lines {
                                        let (badge, accent_col, row_fill) =
                                            diff_row_colors(line.kind, pal);
                                        egui::Frame::NONE
                                            .fill(row_fill)
                                            .corner_radius(CornerRadius::same(3))
                                            .inner_margin(Margin::symmetric(4, 2))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = col_gap;

                                                    ui.add_sized(
                                                        [badge_w, 17.0],
                                                        egui::Label::new(
                                                            RichText::new(badge)
                                                                .monospace()
                                                                .strong()
                                                                .size(9.5)
                                                                .color(accent_col),
                                                        ),
                                                    );

                                                    let pc_step_str = line
                                                        .pc_step
                                                        .map(|s| format!("{:>4}", s))
                                                        .unwrap_or_else(|| "   —".to_string());
                                                    ui.add_sized(
                                                        [step_w, 17.0],
                                                        egui::Label::new(
                                                            RichText::new(pc_step_str)
                                                                .monospace()
                                                                .size(10.5)
                                                                .color(pal.rung_text_dim),
                                                        ),
                                                    );

                                                    let pc_txt =
                                                        line.pc_text.as_deref().unwrap_or("—");
                                                    let pc_col = match line.kind {
                                                        VerifyDiffKind::PlcOnly => {
                                                            pal.rung_text_dim
                                                        }
                                                        VerifyDiffKind::Changed
                                                        | VerifyDiffKind::PcOnly => {
                                                            pal.text_primary
                                                        }
                                                        VerifyDiffKind::Match => pal.text_primary,
                                                    };
                                                    ui.add_sized(
                                                        [code_w, 17.0],
                                                        egui::Label::new(
                                                            RichText::new(pc_txt)
                                                                .monospace()
                                                                .size(10.5)
                                                                .color(pc_col),
                                                        )
                                                        .truncate(),
                                                    );

                                                    let plc_step_str = line
                                                        .plc_step
                                                        .map(|s| format!("{:>4}", s))
                                                        .unwrap_or_else(|| "   —".to_string());
                                                    ui.add_sized(
                                                        [step_w, 17.0],
                                                        egui::Label::new(
                                                            RichText::new(plc_step_str)
                                                                .monospace()
                                                                .size(10.5)
                                                                .color(pal.rung_text_dim),
                                                        ),
                                                    );

                                                    let plc_txt =
                                                        line.plc_text.as_deref().unwrap_or("—");
                                                    let plc_col = match line.kind {
                                                        VerifyDiffKind::PcOnly => {
                                                            pal.rung_text_dim
                                                        }
                                                        VerifyDiffKind::Changed
                                                        | VerifyDiffKind::PlcOnly => {
                                                            pal.text_primary
                                                        }
                                                        VerifyDiffKind::Match => pal.text_primary,
                                                    };
                                                    ui.add_sized(
                                                        [code_w, 17.0],
                                                        egui::Label::new(
                                                            RichText::new(plc_txt)
                                                                .monospace()
                                                                .size(10.5)
                                                                .color(plc_col),
                                                        )
                                                        .truncate(),
                                                    );
                                                });
                                            });
                                    }
                                });
                        }
                    },
                );
            }

            // 5. Action Row
            ui.separator();
            ui.horizontal(|ui| {
                if let Some(backup) = plc_conn.last_backup() {
                    ui.label(
                        RichText::new(format!(
                            "Pre-write backup cached ({} B · chk 0x{:04X})",
                            backup.bytes.len(),
                            backup.checksum
                        ))
                        .monospace()
                        .size(10.0)
                        .color(pal.rung_text_dim),
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cta_label = if in_progress {
                        "Reading PLC..."
                    } else {
                        "Read & Compare Now"
                    };
                    let verify_btn =
                        dialog_style::primary_button(cta_label, pal, DialogAccent::Blue, 162.0);
                    let resp = ui.add_enabled(is_connected && !in_progress, verify_btn);
                    let tip = if !is_connected {
                        "Connect to a PLC first before reading & comparing program memory"
                    } else if in_progress {
                        "Verification read is currently in progress"
                    } else {
                        "Read program bytes from the connected PLC and compare against the PC editor"
                    };
                    if resp.on_disabled_hover_text(tip).on_hover_text(tip).clicked() {
                        trigger_verify = true;
                    }

                    if ui
                        .add_enabled(
                            !in_progress,
                            dialog_style::secondary_button("Close", pal, 76.0),
                        )
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });

    if trigger_verify {
        state.is_error = false;
        state.status_message = "Reading program from PLC...".to_string();
        let req_res = if let Some(ref cfg) = state.fallback_config {
            plc_conn.request_verify_read_with_config(target, cfg.clone())
        } else {
            plc_conn.request_verify_read(target)
        };
        if let Err(err) = req_res {
            state.is_error = true;
            state.status_message = format!("Could not start verify read: {}", err);
        }
    }

    if close_clicked {
        *open = false;
    }
}

fn draw_diff_pill(ui: &mut egui::Ui, palette: ThemePalette, label: &str, color: Color32) {
    let fill_alpha = if palette.is_light() { 0.14 } else { 0.16 };
    egui::Frame::NONE
        .fill(color.gamma_multiply(fill_alpha))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.50)))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label)
                    .monospace()
                    .strong()
                    .size(10.0)
                    .color(color),
            );
        });
}

fn diff_row_colors(kind: VerifyDiffKind, palette: ThemePalette) -> (&'static str, Color32, Color32) {
    let tint = if palette.is_light() { 0.14 } else { 0.16 };
    match kind {
        VerifyDiffKind::Match => ("EQ", palette.rung_text_dim, Color32::TRANSPARENT),
        VerifyDiffKind::Changed => (
            "MOD",
            palette.accent_warn,
            palette.accent_warn.gamma_multiply(tint),
        ),
        VerifyDiffKind::PcOnly => (
            "PC+",
            palette.accent_heading,
            palette.accent_heading.gamma_multiply(tint),
        ),
        VerifyDiffKind::PlcOnly => (
            "PLC+",
            palette.accent_danger,
            palette.accent_danger.gamma_multiply(tint),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fxladder_core::fx_protocol::compute_backup_checksum;

    fn doc_from_il(il: &str) -> Document {
        let mut doc = Document::new();
        doc.program = IlParser::parse(il).expect("valid IL program");
        doc
    }

    #[test]
    fn compute_verify_report_exact_match_including_flash_padding() {
        let doc = doc_from_il("LD X0\nOUT Y0\nEND\n");
        let compiled = compile_ladder_to_fx(&doc.program).expect("compile");

        // Simulate a 32-byte raw PLC readback with trailing 0xFF padding after END (0F 00)
        let mut plc_padded = compiled.bytes.clone();
        plc_padded.resize(32, 0xFF);

        let report = compute_verify_report(&doc, PlcTarget::Fx3u, &plc_padded)
            .expect("verify report should succeed");
        assert!(report.exact_match);
        assert_eq!(report.pc_byte_len, compiled.bytes.len());
        assert_eq!(report.plc_byte_len, compiled.bytes.len());
        assert_eq!(report.byte_match_count, compiled.bytes.len());
        assert_eq!(report.first_mismatch_byte, None);
        assert!(!report.has_step_diffs());
        assert_eq!(report.changed_count(), 0);
        assert_eq!(report.pc_only_count(), 0);
        assert_eq!(report.plc_only_count(), 0);
        assert_eq!(report.matched_line_count(), 3); // LD X0, OUT Y0, END
    }

    #[test]
    fn compute_verify_report_detects_changed_instruction() {
        let pc_doc = doc_from_il("LD X1\nOUT Y0\nEND\n");
        let plc_doc = doc_from_il("LD X0\nOUT Y0\nEND\n");
        let plc_bytes = compile_ladder_to_fx(&plc_doc.program).unwrap().bytes;

        let report = compute_verify_report(&pc_doc, PlcTarget::Fx3u, &plc_bytes).unwrap();
        assert!(!report.exact_match);
        assert_eq!(report.pc_byte_len, report.plc_byte_len);
        assert_eq!(report.first_mismatch_byte, Some(0));
        assert!(report.has_step_diffs());
        assert_eq!(report.changed_count(), 1);
        assert_eq!(report.pc_only_count(), 0);
        assert_eq!(report.plc_only_count(), 0);
        assert_eq!(report.matched_line_count(), 2); // OUT Y0, END

        let changed = report
            .diff_lines
            .iter()
            .find(|l| l.kind == VerifyDiffKind::Changed)
            .expect("expected Changed row");
        assert!(changed.pc_text.as_deref().unwrap().contains("X1"));
        assert!(changed.plc_text.as_deref().unwrap().contains("X0"));
    }

    #[test]
    fn compute_verify_report_aligns_pc_only_and_plc_only_rungs() {
        // PC adds an extra rung at the top; PLC has an extra rung at the bottom.
        let pc_doc = doc_from_il("LD X5\nOUT Y5\nLD X0\nOUT Y0\nEND\n");
        let plc_doc = doc_from_il("LD X0\nOUT Y0\nLD X2\nOUT Y2\nEND\n");
        let plc_bytes = compile_ladder_to_fx(&plc_doc.program).unwrap().bytes;

        let report = compute_verify_report(&pc_doc, PlcTarget::Fx3u, &plc_bytes).unwrap();
        assert!(!report.exact_match);
        assert_eq!(report.pc_only_count(), 2); // LD X5, OUT Y5
        assert_eq!(report.plc_only_count(), 2); // LD X2, OUT Y2
        assert_eq!(report.changed_count(), 0);
        assert_eq!(report.matched_line_count(), 3); // LD X0, OUT Y0, END
    }

    #[test]
    fn compute_verify_report_rejects_incomplete_plc_bytes() {
        let pc_doc = doc_from_il("LD X0\nOUT Y0\nEND\n");
        let err = compute_verify_report(&pc_doc, PlcTarget::Fx3u, &[0x00, 0x24, 0xFF, 0xFF])
            .unwrap_err();
        assert!(err.contains("END"));
    }

    #[test]
    fn format_backup_as_il_decompile_and_round_trips() {
        let original = doc_from_il("LD X0\nAND X1\nOUT Y0\nEND\n");
        let compiled = compile_ladder_to_fx(&original.program).unwrap();
        let mut padded = compiled.bytes.clone();
        padded.resize(32, 0xFF);
        let backup = FxProgramBackup {
            model_id: Some("6266".to_string()),
            start_addr: 0x805C,
            checksum: compute_backup_checksum(&padded),
            bytes: padded,
        };

        let il = format_backup_as_il(&backup, PlcTarget::Fx3u).expect("format backup as IL");
        assert!(il.contains("Pre-Write PLC Backup Snapshot"));
        assert!(il.contains("Model ID: 6266"));
        assert!(il.contains("LD"));
        assert!(il.contains("OUT"));

        let reparsed = IlParser::parse(&il).expect("re-parse backup IL");
        let recompiled = compile_ladder_to_fx(&reparsed).expect("recompile backup IL");
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn render_plc_verify_dialog_headless_all_themes_and_escape_close() {
        use crate::theme::AppTheme;

        let doc = doc_from_il("LD X1\nOUT Y0\nEND\n");
        let plc_doc = doc_from_il("LD X0\nOUT Y0\nEND\n");
        let plc_bytes = compile_ladder_to_fx(&plc_doc.program).unwrap().bytes;
        let report = compute_verify_report(&doc, PlcTarget::Fx3u, &plc_bytes).unwrap();

        let mut plc_conn = PlcConnectionManager::new();
        let mut state = PlcVerifyDialogState {
            report: Some(report),
            ..Default::default()
        };

        let ctx = egui::Context::default();
        for theme in AppTheme::ALL {
            let palette = theme.palette();
            let mut open = true;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                render_plc_verify_dialog(
                    ui.ctx(),
                    &mut open,
                    &mut state,
                    &doc,
                    &mut plc_conn,
                    PlcTarget::Fx3u,
                    &palette,
                );
            });
            out.textures_delta.clear();
            assert!(open);
        }

        // Pressing Escape closes the dialog cleanly
        let palette = AppTheme::Industrial.palette();
        let mut open = true;
        let mut esc_input = egui::RawInput::default();
        esc_input.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut out = ctx.run_ui(esc_input, |ui| {
            render_plc_verify_dialog(
                ui.ctx(),
                &mut open,
                &mut state,
                &doc,
                &mut plc_conn,
                PlcTarget::Fx3u,
                &palette,
            );
        });
        out.textures_delta.clear();
        assert!(!open);
    }
}
