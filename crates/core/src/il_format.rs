use crate::fx_compiler::FX_MAX_MPS_DEPTH;
use crate::ladder::{
    CoilMode, ContactMode, FxFuncOp, FxSeries, IOPortMapping, LadderElement, LadderProgram, Rung,
    TypeTag, FX3U_HARDWARE_NAME,
};
use std::collections::{HashMap, HashSet};

fn is_single_direct_output(elem: &LadderElement) -> bool {
    match elem.element_type {
        TypeTag::Coil | TypeTag::Ton | TypeTag::Ctu => true,
        TypeTag::FxFunc => elem
            .fx_func
            .as_ref()
            .map_or(true, |f| !f.op.is_inline_compare()),
        _ => false,
    }
}

fn is_output_element(elem: &LadderElement) -> bool {
    match elem.element_type {
        TypeTag::Coil | TypeTag::Ton | TypeTag::Ctu => true,
        TypeTag::FxFunc => elem
            .fx_func
            .as_ref()
            .map_or(true, |f| !f.op.is_inline_compare()),
        TypeTag::Branch => elem
            .branch_paths
            .iter()
            .any(|path| path.iter().any(is_output_element)),
        _ => false,
    }
}

fn is_direct_output_element(elem: &LadderElement) -> bool {
    if is_single_direct_output(elem) {
        return true;
    }
    if elem.element_type == TypeTag::Branch {
        let active_paths: Vec<Vec<&LadderElement>> = elem
            .branch_paths
            .iter()
            .map(|p| {
                p.iter()
                    .filter(|e| !matches!(e.element_type, TypeTag::Comment | TypeTag::Wire))
                    .collect::<Vec<_>>()
            })
            .filter(|p| !p.is_empty())
            .collect();
        return !active_paths.is_empty()
            && active_paths
                .iter()
                .all(|p| p.iter().all(|e| is_direct_output_element(e)));
    }
    false
}

struct IlMpsFrame {
    paths: Vec<Vec<LadderElement>>,
    sub_stack: Vec<Vec<LadderElement>>,
    in_mpp: bool,
    path_has_output: bool,
}

fn active_il_target<'a>(
    block_stack: &'a mut Vec<Vec<LadderElement>>,
    mps_stack: &'a mut Vec<IlMpsFrame>,
) -> &'a mut Vec<LadderElement> {
    if let Some(frame) = mps_stack.last_mut() {
        if let Some(sub) = frame.sub_stack.last_mut() {
            return sub;
        }
        if frame.paths.is_empty() {
            frame.paths.push(Vec::new());
        }
        return frame.paths.last_mut().unwrap();
    }
    if block_stack.is_empty() {
        block_stack.push(Vec::new());
    }
    block_stack.last_mut().unwrap()
}

/// A single Mitsubishi FX1N / FX3U Instruction List line annotated with its exact hardware step offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IlStepLine {
    /// Starting FX step number (word offset), or `None` for comment/header lines.
    pub step: Option<usize>,
    /// Word count (steps) consumed by this instruction on FX1N / FX3U hardware (0 for comments).
    pub step_size: usize,
    /// Instruction text (e.g. `"LD   X0"`, `"OUT  Y0"`, `"MPS"`, `"END"`).
    pub text: String,
    /// Optional 0-based source rung index.
    pub rung_idx: Option<usize>,
}

fn parse_device_prefix_num(raw: &str) -> Option<(char, u16)> {
    let u = raw.trim().to_ascii_uppercase();
    let mut chars = u.chars();
    let pfx = chars.next()?;
    let rest = chars.as_str();
    if rest.is_empty() {
        return None;
    }
    let idx = match pfx {
        'X' | 'Y' => u16::from_str_radix(rest, 8).ok()?,
        'M' | 'S' | 'T' | 'C' | 'D' | 'P' => rest.parse::<u16>().ok()?,
        _ => return None,
    };
    Some((pfx, idx))
}

fn is_fx_const_operand(arg: &str) -> bool {
    let u = arg.trim().to_ascii_uppercase();
    if u.starts_with('K')
        || u.starts_with('H')
        || u.starts_with("0X")
        || u.starts_with("16#")
    {
        return true;
    }
    u.parse::<i32>().is_ok()
}

/// Strip an optional leading GX Works2 step number (`<digits><whitespace><instruction>`)
/// from a trimmed IL line. Leaves plain instructions, comments, and bare numbers untouched.
fn strip_leading_step_number(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut digit_end = 0;
    while digit_end < bytes.len() && bytes[digit_end].is_ascii_digit() {
        digit_end += 1;
    }
    if digit_end == 0 || digit_end == bytes.len() {
        return line;
    }
    if !bytes[digit_end].is_ascii_whitespace() {
        return line;
    }
    let rest = line[digit_end..].trim_start();
    if rest.is_empty() {
        line
    } else {
        rest
    }
}

pub struct IlParser;
pub type LdParser = IlParser;

impl IlParser {
    /// Parse a Mitsubishi FX1N / FX3U Instruction List (IL) program.
    pub fn parse(content: &str) -> Result<LadderProgram, String> {
        Self::parse_iec_il(content)
    }

    /// Check if content appears to be Mitsubishi FX3U Instruction List (IL)
    pub fn is_iec_il(content: &str) -> bool {
        let upper = content.to_uppercase();
        upper.contains("PROGRAM")
            || upper.contains("END_PROGRAM")
            || upper.contains("VAR")
            || upper.contains("END_VAR")
            || upper.lines().any(|l| {
                let trimmed = strip_leading_step_number(l.trim());
                trimmed.starts_with("LD ")
                    || trimmed.starts_with("LD\t")
                    || trimmed.starts_with("LDN ")
                    || trimmed.starts_with("LDN\t")
                    || trimmed.starts_with("LDI ")
                    || trimmed.starts_with("LDI\t")
                    || trimmed.starts_with("LDP ")
                    || trimmed.starts_with("LDP\t")
                    || trimmed.starts_with("LDF ")
                    || trimmed.starts_with("LDF\t")
                    || trimmed.starts_with("LD=")
                    || trimmed.starts_with("LD>")
                    || trimmed.starts_with("LD<")
                    || trimmed.starts_with("AND=")
                    || trimmed.starts_with("AND>")
                    || trimmed.starts_with("AND<")
                    || trimmed.starts_with("OR=")
                    || trimmed.starts_with("OR>")
                    || trimmed.starts_with("OR<")
                    || trimmed.starts_with("OUT ")
                    || trimmed.starts_with("OUT\t")
                    || trimmed.starts_with("SET ")
                    || trimmed.starts_with("SET\t")
                    || trimmed.starts_with("RST ")
                    || trimmed.starts_with("RST\t")
                    || trimmed.starts_with("CAL ")
                    || trimmed.starts_with("CAL\t")
                    || trimmed == "MPS"
                    || trimmed == "MRD"
                    || trimmed == "MPP"
                    || trimmed == "ANB"
                    || trimmed == "ORB"
            })
    }

    // ========================================================================
    // MITSUBISHI FX1N / FX3U INSTRUCTION LIST (IL) EXPORTER & PARSER
    // ========================================================================

    fn push_network_comment(out: &mut String, idx: usize, comment: &str, suffix: Option<&str>) {
        let lines: Vec<&str> = if comment.is_empty() {
            vec![""]
        } else {
            comment.split('\n').map(|l| l.trim_end_matches('\r')).collect()
        };
        for (line_i, line_str) in lines.iter().enumerate() {
            if line_i == 0 {
                if let Some(suf) = suffix {
                    out.push_str(&format!("(* Network {:02}: {} {} *)\n", idx + 1, line_str, suf));
                } else {
                    out.push_str(&format!("(* Network {:02}: {} *)\n", idx + 1, line_str));
                }
            } else {
                out.push_str(&format!("(*   {} *)\n", line_str));
            }
        }
    }

    /// Export a LadderProgram to Pure Mitsubishi FX1N / FX3U Instruction List (IL) format,
    /// returning `Err` if any rung violates FX3U hardware constraints (e.g. MPS depth > 11).
    pub fn export_il_checked(prog: &LadderProgram) -> Result<String, String> {
        let mut out = String::new();
        out.push_str("(* ==================================================================== *)\n");
        out.push_str(&format!(
            "(* Mitsubishi PLC {:<4} Instruction List (IL) Program                    *)\n",
            prog.fx_series().short_name()
        ));
        out.push_str(&format!("(* Target Hardware: {:<51} *)\n", prog.hardware));
        let in_cnt = prog.io_mappings.iter().filter(|m| m.is_input).count();
        let out_cnt = prog.io_mappings.iter().filter(|m| !m.is_input).count();
        out.push_str(&format!(
            "(* I/O Config: {:<56} *)\n",
            format!("{} In / {} Out", in_cnt, out_cnt)
        ));
        out.push_str("(* Generated by FXLadder Studio [PksofttecH]                           *)\n");
        out.push_str("(* ==================================================================== *)\n\n");

        out.push_str("PROGRAM MainProgram\n");
        out.push_str(&Self::map_io_to_iec_var_table(prog));
        out.push_str("\n\n");

        // Networks / Rungs
        for (idx, rung) in prog.rungs.iter().enumerate() {
            Self::push_network_comment(&mut out, idx, &rung.comment, None);
            let rung_il = Self::generate_rung_il(rung)
                .map_err(|e| format!("Network {:02}: {}", idx + 1, e))?;
            out.push_str(&rung_il);
            out.push('\n');
        }

        out.push_str("END\n");
        Ok(out)
    }

    /// Generate Mitsubishi FX1N / FX3U Instruction List (IL) for a single rung,
    /// enforcing FX3U hardware MPS stack depth (max 11) and stack balance checks.
    pub fn generate_rung_il(rung: &Rung) -> Result<String, String> {
        let mut out = String::new();
        Self::export_il_rung_checked(&mut out, rung, false)?;
        Ok(out)
    }

    /// Export a LadderProgram to Pure Mitsubishi FX1N / FX3U Instruction List (IL) format
    pub fn export_il(prog: &LadderProgram) -> String {
        let mut out = String::new();
        out.push_str("(* ==================================================================== *)\n");
        out.push_str(&format!(
            "(* Mitsubishi PLC {:<4} Instruction List (IL) Program                    *)\n",
            prog.fx_series().short_name()
        ));
        out.push_str(&format!("(* Target Hardware: {:<51} *)\n", prog.hardware));
        let in_cnt = prog.io_mappings.iter().filter(|m| m.is_input).count();
        let out_cnt = prog.io_mappings.iter().filter(|m| !m.is_input).count();
        out.push_str(&format!(
            "(* I/O Config: {:<56} *)\n",
            format!("{} In / {} Out", in_cnt, out_cnt)
        ));
        out.push_str("(* Generated by FXLadder Studio [PksofttecH]                           *)\n");
        out.push_str("(* ==================================================================== *)\n\n");

        out.push_str("PROGRAM MainProgram\n");
        out.push_str(&Self::map_io_to_iec_var_table(prog));
        out.push_str("\n\n");

        // Networks / Rungs
        for (idx, rung) in prog.rungs.iter().enumerate() {
            Self::push_network_comment(&mut out, idx, &rung.comment, None);
            Self::export_il_rung(&mut out, rung);
            out.push_str("\n");
        }

        out.push_str("END\n");
        out
    }

    /// Exact Mitsubishi FX1N / FX3U word step count consumed by a single ladder element.
    /// Guaranteed to match `fx_compiler::compile_ladder_to_fx` byte count / 2.
    pub fn instruction_step_size(elem: &LadderElement) -> usize {
        match elem.element_type {
            TypeTag::Contact => {
                let base = match parse_device_prefix_num(&elem.name) {
                    Some(('M', 1536..=7679))
                    | Some(('S', 1000..=4095))
                    | Some(('T', 256..=511)) => 3,
                    _ => 1,
                };
                let edge = match elem.contact_mode {
                    ContactMode::RisingEdge | ContactMode::FallingEdge => 1,
                    _ => 0,
                };
                base + edge
            }
            TypeTag::Coil => match (elem.coil_mode, parse_device_prefix_num(&elem.name)) {
                (CoilMode::ResetUnlatch, Some(('T', 0..=255)))
                | (CoilMode::ResetUnlatch, Some(('C', 0..=255))) => 2,
                (CoilMode::ResetUnlatch, Some(('T', 256..=511))) => 3,
                (_, Some(('M', 1536..=7679))) | (_, Some(('S', 1000..=4095))) => 3,
                _ => 1,
            },
            TypeTag::Ton => match parse_device_prefix_num(&elem.name) {
                Some(('T', 256..=511)) => 5,
                _ => 3,
            },
            TypeTag::Ctu => 3,
            TypeTag::FxFunc => {
                if let Some(ref fx) = elem.fx_func {
                    let mut steps = 1usize;
                    for (idx, arg) in fx.active_args().iter().enumerate() {
                        let is_32bit_const =
                            fx.op.is_32bit() && (idx == 0 || (idx == 1 && fx.op.arity() >= 3));
                        if is_32bit_const && is_fx_const_operand(arg) {
                            steps += 4;
                        } else {
                            steps += 2;
                        }
                    }
                    steps
                } else {
                    5
                }
            }
            _ => 0,
        }
    }

    /// Export a [`LadderProgram`] as Pure GX Works2 Instruction List lines annotated with
    /// exact Mitsubishi FX1N / FX3U step offsets, returning `(lines, total_steps)`.
    ///
    /// Emits pure instructions only (no `PROGRAM`, no `VAR ... END_VAR`, no `(* Network ... *)`
    /// comments), ending with `END` (`step_size = 1`).
    pub fn export_gx_works2_steps(prog: &LadderProgram) -> Result<(Vec<IlStepLine>, usize), String> {
        let mut lines = Vec::new();
        let mut cur_step = 0usize;

        for (rung_idx, rung) in prog.rungs.iter().enumerate() {
            let active: Vec<&LadderElement> = rung
                .elements
                .iter()
                .filter(|e| {
                    !matches!(
                        e.element_type,
                        TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit
                    )
                })
                .collect();
            if active.is_empty() {
                continue;
            }
            let mut has_ld = false;
            let mut mps_balance: isize = 0;
            Self::export_gx_steps_elements(
                &mut lines,
                &mut cur_step,
                rung_idx,
                &active,
                &mut has_ld,
                0,
                &mut mps_balance,
            )
            .map_err(|e| format!("Network {:02}: {}", rung_idx + 1, e))?;
            if mps_balance != 0 {
                return Err(format!(
                    "Network {:02}: Unbalanced MPS/MPP stack at end of rung (balance = {})",
                    rung_idx + 1,
                    mps_balance
                ));
            }
        }

        lines.push(IlStepLine {
            step: Some(cur_step),
            step_size: 1,
            text: "END".to_string(),
            rung_idx: None,
        });
        cur_step += 1;

        Ok((lines, cur_step))
    }

    /// Export a [`LadderProgram`] as Pure GX Works2 Instruction List text,
    /// optionally prefixed with 4-character right-aligned FX step numbers.
    pub fn export_gx_works2_il(
        prog: &LadderProgram,
        include_steps: bool,
    ) -> Result<String, String> {
        let (lines, _total_steps) = Self::export_gx_works2_steps(prog)?;
        let mut out = String::new();
        for line in &lines {
            if include_steps {
                if let Some(step) = line.step {
                    out.push_str(&format!("{:>4}  {}\n", step, line.text));
                } else {
                    out.push_str(&format!("      {}\n", line.text));
                }
            } else {
                out.push_str(&line.text);
                out.push('\n');
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn export_gx_steps_elements(
        lines: &mut Vec<IlStepLine>,
        cur_step: &mut usize,
        rung_idx: usize,
        elements: &[&LadderElement],
        has_ld: &mut bool,
        mps_depth: usize,
        mps_balance: &mut isize,
    ) -> Result<(), String> {
        for &el in elements {
            match el.element_type {
                TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit => continue,
                TypeTag::Contact => {
                    let (cmd_first, cmd_next) = match el.contact_mode {
                        ContactMode::NormallyOpen => ("LD  ", "AND "),
                        ContactMode::NormallyClosed => ("LDI ", "ANI "),
                        ContactMode::RisingEdge => ("LDP ", "ANDP"),
                        ContactMode::FallingEdge => ("LDF ", "ANDF"),
                    };
                    let cmd = if !*has_ld { cmd_first } else { cmd_next };
                    let step_size = Self::instruction_step_size(el);
                    lines.push(IlStepLine {
                        step: Some(*cur_step),
                        step_size,
                        text: format!("{} {}", cmd, el.name),
                        rung_idx: Some(rung_idx),
                    });
                    *cur_step += step_size;
                    *has_ld = true;
                }
                TypeTag::Branch => {
                    let active_paths: Vec<Vec<&LadderElement>> = el
                        .branch_paths
                        .iter()
                        .map(|path| {
                            path.iter()
                                .filter(|e| {
                                    !matches!(
                                        e.element_type,
                                        TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                        .filter(|p| !p.is_empty())
                        .collect();
                    if active_paths.is_empty() {
                        continue;
                    }

                    let output_branch = active_paths
                        .iter()
                        .any(|p| p.iter().any(|e| is_output_element(e)));

                    if output_branch {
                        if active_paths.len() == 1
                            || active_paths
                                .iter()
                                .all(|p| p.iter().all(|e| is_direct_output_element(e)))
                        {
                            // Direct Parallel Outputs (NO MPS / MRD / MPP)
                            for path in &active_paths {
                                let mut path_has_ld = true;
                                Self::export_gx_steps_elements(
                                    lines,
                                    cur_step,
                                    rung_idx,
                                    path,
                                    &mut path_has_ld,
                                    mps_depth,
                                    mps_balance,
                                )?;
                            }
                        } else {
                            // Branched Outputs with sub-conditions (MPS / MRD / MPP)
                            if mps_depth >= FX_MAX_MPS_DEPTH {
                                return Err(format!(
                                    "Nested MPS depth ({}) exceeds FX3U hardware limit of {}",
                                    mps_depth + 1,
                                    FX_MAX_MPS_DEPTH
                                ));
                            }
                            let last_idx = active_paths.len() - 1;
                            for (p_idx, path) in active_paths.iter().enumerate() {
                                let child_depth = if p_idx == 0 {
                                    lines.push(IlStepLine {
                                        step: Some(*cur_step),
                                        step_size: 1,
                                        text: "MPS".to_string(),
                                        rung_idx: Some(rung_idx),
                                    });
                                    *cur_step += 1;
                                    *mps_balance += 1;
                                    mps_depth + 1
                                } else if p_idx < last_idx {
                                    lines.push(IlStepLine {
                                        step: Some(*cur_step),
                                        step_size: 1,
                                        text: "MRD".to_string(),
                                        rung_idx: Some(rung_idx),
                                    });
                                    *cur_step += 1;
                                    mps_depth + 1
                                } else {
                                    lines.push(IlStepLine {
                                        step: Some(*cur_step),
                                        step_size: 1,
                                        text: "MPP".to_string(),
                                        rung_idx: Some(rung_idx),
                                    });
                                    *cur_step += 1;
                                    *mps_balance -= 1;
                                    mps_depth
                                };
                                let mut path_has_ld = true;
                                Self::export_gx_steps_elements(
                                    lines,
                                    cur_step,
                                    rung_idx,
                                    path,
                                    &mut path_has_ld,
                                    child_depth,
                                    mps_balance,
                                )?;
                            }
                        }
                        *has_ld = true;
                    } else {
                        // Condition Network — Series-Parallel Tree Post-Order RPN
                        let had_preceding_ld = *has_ld;
                        let mut p0_ld = false;
                        Self::export_gx_steps_elements(
                            lines,
                            cur_step,
                            rung_idx,
                            &active_paths[0],
                            &mut p0_ld,
                            mps_depth,
                            mps_balance,
                        )?;

                        for path in &active_paths[1..] {
                            if path.len() == 1 && path[0].element_type == TypeTag::Contact {
                                let sub = path[0];
                                let cmd = match sub.contact_mode {
                                    ContactMode::NormallyOpen => "OR  ",
                                    ContactMode::NormallyClosed => "ORI ",
                                    ContactMode::RisingEdge => "ORP ",
                                    ContactMode::FallingEdge => "ORF ",
                                };
                                let step_size = Self::instruction_step_size(sub);
                                lines.push(IlStepLine {
                                    step: Some(*cur_step),
                                    step_size,
                                    text: format!("{} {}", cmd, sub.name),
                                    rung_idx: Some(rung_idx),
                                });
                                *cur_step += step_size;
                            } else if path.len() == 1 && path[0].is_inline_compare() {
                                let sub = path[0];
                                let text = sub
                                    .fx_func
                                    .as_ref()
                                    .unwrap()
                                    .format_inline_compare("OR");
                                let step_size = Self::instruction_step_size(sub);
                                lines.push(IlStepLine {
                                    step: Some(*cur_step),
                                    step_size,
                                    text,
                                    rung_idx: Some(rung_idx),
                                });
                                *cur_step += step_size;
                            } else {
                                let mut pn_ld = false;
                                Self::export_gx_steps_elements(
                                    lines,
                                    cur_step,
                                    rung_idx,
                                    path,
                                    &mut pn_ld,
                                    mps_depth,
                                    mps_balance,
                                )?;
                                lines.push(IlStepLine {
                                    step: Some(*cur_step),
                                    step_size: 1,
                                    text: "ORB".to_string(),
                                    rung_idx: Some(rung_idx),
                                });
                                *cur_step += 1;
                            }
                        }

                        if had_preceding_ld {
                            lines.push(IlStepLine {
                                step: Some(*cur_step),
                                step_size: 1,
                                text: "ANB".to_string(),
                                rung_idx: Some(rung_idx),
                            });
                            *cur_step += 1;
                        }
                        *has_ld = true;
                    }
                }
                TypeTag::Coil => {
                    let cmd = match el.coil_mode {
                        CoilMode::Normal => "OUT ",
                        CoilMode::SetLatch => "SET ",
                        CoilMode::ResetUnlatch => "RST ",
                    };
                    let step_size = Self::instruction_step_size(el);
                    lines.push(IlStepLine {
                        step: Some(*cur_step),
                        step_size,
                        text: format!("{} {}", cmd, el.name),
                        rung_idx: Some(rung_idx),
                    });
                    *cur_step += step_size;
                    *has_ld = true;
                }
                TypeTag::Ton => {
                    let tick_ms = Self::timer_tick_ms(&el.name);
                    let k_val = (el.preset_value / tick_ms).max(1);
                    let step_size = Self::instruction_step_size(el);
                    lines.push(IlStepLine {
                        step: Some(*cur_step),
                        step_size,
                        text: format!("OUT  {} K{}", el.name, k_val),
                        rung_idx: Some(rung_idx),
                    });
                    *cur_step += step_size;
                    *has_ld = true;
                }
                TypeTag::Ctu => {
                    let k_val = el.preset_value.max(1);
                    let step_size = Self::instruction_step_size(el);
                    lines.push(IlStepLine {
                        step: Some(*cur_step),
                        step_size,
                        text: format!("OUT  {} K{}", el.name, k_val),
                        rung_idx: Some(rung_idx),
                    });
                    *cur_step += step_size;
                    *has_ld = true;
                }
                TypeTag::FxFunc => {
                    let text = if let Some(ref fx) = el.fx_func {
                        if fx.op.is_inline_compare() {
                            let prefix = if !*has_ld { "LD" } else { "AND" };
                            fx.format_inline_compare(prefix)
                        } else {
                            fx.format_instruction()
                        }
                    } else {
                        "MOV K0 D0".to_string()
                    };
                    let step_size = Self::instruction_step_size(el);
                    lines.push(IlStepLine {
                        step: Some(*cur_step),
                        step_size,
                        text,
                        rung_idx: Some(rung_idx),
                    });
                    *cur_step += step_size;
                    *has_ld = true;
                }
            }
        }
        Ok(())
    }

    /// Map program I/O and function blocks to standard IEC 61131-3 VAR ... END_VAR table.
    pub fn map_io_to_iec_var_table(prog: &LadderProgram) -> String {
        Self::map_io_to_iec_var_table_with_options(prog, false)
    }

    /// Map program I/O to IEC 61131-3 VAR ... END_VAR table with configurable identifier style.
    pub fn map_io_to_iec_var_table_with_options(prog: &LadderProgram, use_symbol_name: bool) -> String {
        let mut out = String::new();
        out.push_str("VAR\n");

        let entries = prog.map_io_to_iec_var_entries(use_symbol_name);

        let inputs: Vec<_> = entries.iter().filter(|e| e.is_input).collect();
        if !inputs.is_empty() {
            out.push_str("    (* --- Digital Inputs (X) --- *)\n");
            for e in inputs {
                out.push_str(&format!("{}\n", e.to_declaration_line()));
            }
            out.push_str("\n");
        }

        let outputs: Vec<_> = entries.iter().filter(|e| !e.is_input).collect();
        if !outputs.is_empty() {
            out.push_str("    (* --- Digital Outputs (Y) --- *)\n");
            for e in outputs {
                out.push_str(&format!("{}\n", e.to_declaration_line()));
            }
            out.push_str("\n");
        }

        // Declare Function Blocks (Timers, Counters, Registers)
        let mut declared_fbs = HashSet::new();
        let mut fb_block = String::new();
        for rung in &prog.rungs {
            Self::collect_fb_declarations(&rung.elements, &mut declared_fbs, &mut fb_block);
        }
        if !fb_block.is_empty() {
            out.push_str("    (* --- Timers, Counters & Registers --- *)\n");
            out.push_str(&fb_block);
        }

        out.push_str("END_VAR");

        // Declare Retentive / Persistent Variables (M64..M95, D96..D127)
        let mut persistent_vars = HashSet::new();
        let mut persistent_block = String::new();
        for rung in &prog.rungs {
            for el in &rung.elements {
                for addr in [&el.name, &el.target_reg, &el.fb.in1, &el.fb.in2] {
                    if let Some((decl, comment)) = Self::check_persistent_address(addr) {
                        if persistent_vars.insert(decl.clone()) {
                            persistent_block.push_str(&format!("    {} : {}\n", decl, comment));
                        }
                    }
                }
            }
        }
        if !persistent_block.is_empty() {
            out.push_str("\n\nVAR RETAIN PERSISTENT\n");
            out.push_str("    (* --- Retentive / Persistent Memory (FX3U Latch) --- *)\n");
            out.push_str(&persistent_block);
            out.push_str("END_VAR");
        }

        out
    }

    /// RETAIN check: `M64..M95` and `D96..D127`.
    pub fn check_persistent_address(name: &str) -> Option<(String, &'static str)> {
        let s = name.trim().to_uppercase();
        if let Some(rest) = s.strip_prefix('M') {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(idx) = rest.parse::<usize>() {
                    if (64..=95).contains(&idx) {
                        return Some((
                            format!("M{} AT M{}", idx, idx),
                            "BOOL := FALSE; (* Retentive Bit Relay M64..M95 *)",
                        ));
                    }
                }
            }
        } else if let Some(rest) = s.strip_prefix('D') {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(idx) = rest.parse::<usize>() {
                    if (96..=127).contains(&idx) {
                        return Some((
                            format!("D{} AT D{}", idx, idx),
                            "INT := 0; (* Retentive Word Register D96..D127 *)",
                        ));
                    }
                }
            }
        }
        None
    }

    pub fn collect_fb_declarations(
        elements: &[LadderElement],
        declared: &mut HashSet<String>,
        out: &mut String,
    ) {
        for el in elements {
            match el.element_type {
                TypeTag::Ton => {
                    if declared.insert(el.name.clone()) {
                        out.push_str(&format!("    {} : TON; (* Preset: {}ms *)\n", el.name, el.preset_value));
                    }
                }
                TypeTag::Ctu => {
                    if declared.insert(el.name.clone()) {
                        out.push_str(&format!("    {} : CTU; (* Preset: {} *)\n", el.name, el.preset_value));
                    }
                }
                TypeTag::Branch => {
                    for path in &el.branch_paths {
                        Self::collect_fb_declarations(path, declared, out);
                    }
                }
                _ => {}
            }
        }
    }

    fn timer_tick_ms(name: &str) -> i32 {
        let upper = name.trim().to_ascii_uppercase();
        if let Some(rest) = upper.strip_prefix('T') {
            if let Ok(idx) = rest.parse::<u16>() {
                if (200..=245).contains(&idx) {
                    return 10;
                }
            }
        }
        100
    }

    fn export_il_rung(out: &mut String, rung: &Rung) {
        let mut buf = String::new();
        match Self::export_il_rung_checked(&mut buf, rung, false) {
            Ok(()) => out.push_str(&buf),
            Err(err) => out.push_str(&format!("    (* ERROR: {} *)\n", err)),
        }
    }

    fn export_il_rung_online(out: &mut String, rung: &Rung) {
        let mut buf = String::new();
        match Self::export_il_rung_checked(&mut buf, rung, true) {
            Ok(()) => out.push_str(&buf),
            Err(err) => out.push_str(&format!("    (* ERROR: {} *)\n", err)),
        }
    }

    fn export_il_rung_checked(out: &mut String, rung: &Rung, online: bool) -> Result<(), String> {
        if rung.elements.is_empty() {
            return Ok(());
        }
        let refs: Vec<&LadderElement> = rung.elements.iter().collect();
        let mut has_ld = false;
        let mut mps_balance: isize = 0;
        Self::export_il_elements(out, &refs, &mut has_ld, 0, &mut mps_balance, online)?;
        if mps_balance != 0 {
            return Err(format!(
                "Unbalanced MPS/MPP stack at end of rung (balance = {})",
                mps_balance
            ));
        }
        Ok(())
    }

    fn export_il_elements(
        out: &mut String,
        elements: &[&LadderElement],
        has_ld: &mut bool,
        mps_depth: usize,
        mps_balance: &mut isize,
        online: bool,
    ) -> Result<(), String> {
        for &el in elements {
            let cond_b = u8::from(el.is_done);
            let acc_b = u8::from(el.is_energized);
            match el.element_type {
                TypeTag::Comment => continue,
                TypeTag::Wire => {
                    out.push_str("    (* WIRE *)\n");
                }
                TypeTag::OpenCircuit => {
                    out.push_str("    (* OPEN *)\n");
                }
                TypeTag::Contact => {
                    let (cmd_first, cmd_next) = match el.contact_mode {
                        ContactMode::NormallyOpen => ("LD  ", "AND "),
                        ContactMode::NormallyClosed => ("LDI ", "ANI "),
                        ContactMode::RisingEdge => ("LDP ", "ANDP"),
                        ContactMode::FallingEdge => ("LDF ", "ANDF"),
                    };
                    let cmd = if !*has_ld { cmd_first } else { cmd_next };
                    if online {
                        let instr = format!("    {} {}", cmd, el.name);
                        out.push_str(&format!(
                            "{:<36} (* Bit={} -> ACC={} *)\n",
                            instr, cond_b, acc_b
                        ));
                    } else {
                        out.push_str(&format!("    {} {}\n", cmd, el.name));
                    }
                    *has_ld = true;
                }
                TypeTag::Branch => {
                    let active_paths: Vec<Vec<&LadderElement>> = el
                        .branch_paths
                        .iter()
                        .map(|path| {
                            path.iter()
                                .filter(|e| !matches!(e.element_type, TypeTag::Comment | TypeTag::Wire))
                                .collect::<Vec<_>>()
                        })
                        .filter(|p| !p.is_empty())
                        .collect();
                    if active_paths.is_empty() {
                        continue;
                    }

                    let output_branch = active_paths
                        .iter()
                        .any(|p| p.iter().any(|e| is_output_element(e)));

                    if output_branch {
                        if active_paths.len() == 1
                            || active_paths
                                .iter()
                                .all(|p| p.iter().all(|e| is_direct_output_element(e)))
                        {
                            // Direct Parallel Outputs (NO MPS / MRD / MPP)
                            for path in &active_paths {
                                let mut path_has_ld = true;
                                Self::export_il_elements(
                                    out,
                                    path,
                                    &mut path_has_ld,
                                    mps_depth,
                                    mps_balance,
                                    online,
                                )?;
                            }
                        } else {
                            // Branched Outputs with sub-conditions (MPS / MRD / MPP)
                            if mps_depth >= FX_MAX_MPS_DEPTH {
                                return Err(format!(
                                    "Nested MPS depth ({}) exceeds FX3U hardware limit of {}",
                                    mps_depth + 1,
                                    FX_MAX_MPS_DEPTH
                                ));
                            }
                            let last_idx = active_paths.len() - 1;
                            for (p_idx, path) in active_paths.iter().enumerate() {
                                let child_depth = if p_idx == 0 {
                                    if online {
                                        out.push_str(&format!(
                                            "{:<36} (* MPS [Depth={}] *)\n",
                                            "    MPS",
                                            mps_depth + 1
                                        ));
                                    } else {
                                        out.push_str("    MPS\n");
                                    }
                                    *mps_balance += 1;
                                    mps_depth + 1
                                } else if p_idx < last_idx {
                                    if online {
                                        out.push_str(&format!(
                                            "{:<36} (* MRD [Depth={}] *)\n",
                                            "    MRD",
                                            mps_depth + 1
                                        ));
                                    } else {
                                        out.push_str("    MRD\n");
                                    }
                                    mps_depth + 1
                                } else {
                                    if online {
                                        out.push_str(&format!(
                                            "{:<36} (* MPP [Depth={}] *)\n",
                                            "    MPP", mps_depth
                                        ));
                                    } else {
                                        out.push_str("    MPP\n");
                                    }
                                    *mps_balance -= 1;
                                    mps_depth
                                };
                                let mut path_has_ld = true;
                                Self::export_il_elements(
                                    out,
                                    path,
                                    &mut path_has_ld,
                                    child_depth,
                                    mps_balance,
                                    online,
                                )?;
                            }
                        }
                        *has_ld = true;
                    } else {
                        // Condition Network — Series-Parallel Tree Post-Order RPN
                        let had_preceding_ld = *has_ld;
                        let mut p0_ld = false;
                        Self::export_il_elements(
                            out,
                            &active_paths[0],
                            &mut p0_ld,
                            mps_depth,
                            mps_balance,
                            online,
                        )?;

                        for path in &active_paths[1..] {
                            if path.len() == 1 && path[0].element_type == TypeTag::Contact {
                                let sub = path[0];
                                let cmd = match sub.contact_mode {
                                    ContactMode::NormallyOpen => "OR  ",
                                    ContactMode::NormallyClosed => "ORI ",
                                    ContactMode::RisingEdge => "ORP ",
                                    ContactMode::FallingEdge => "ORF ",
                                };
                                if online {
                                    let instr = format!("    {} {}", cmd, sub.name);
                                    out.push_str(&format!(
                                        "{:<36} (* Bit={} -> ACC={} *)\n",
                                        instr,
                                        u8::from(sub.is_done),
                                        acc_b
                                    ));
                                } else {
                                    out.push_str(&format!("    {} {}\n", cmd, sub.name));
                                }
                            } else if path.len() == 1 && path[0].is_inline_compare() {
                                let sub = path[0];
                                let instr = format!(
                                    "    {}",
                                    sub.fx_func.as_ref().unwrap().format_inline_compare("OR")
                                );
                                if online {
                                    out.push_str(&format!(
                                        "{:<36} (* Word={} | ACC={} *)\n",
                                        instr, sub.current_accum, acc_b
                                    ));
                                } else {
                                    out.push_str(&instr);
                                    out.push('\n');
                                }
                            } else {
                                let mut pn_ld = false;
                                Self::export_il_elements(
                                    out,
                                    path,
                                    &mut pn_ld,
                                    mps_depth,
                                    mps_balance,
                                    online,
                                )?;
                                if online {
                                    out.push_str(&format!(
                                        "{:<36} (* ORB -> ACC={} *)\n",
                                        "    ORB", acc_b
                                    ));
                                } else {
                                    out.push_str("    ORB\n");
                                }
                            }
                        }

                        if had_preceding_ld {
                            if online {
                                out.push_str(&format!(
                                    "{:<36} (* ANB -> ACC={} *)\n",
                                    "    ANB", acc_b
                                ));
                            } else {
                                out.push_str("    ANB\n");
                            }
                        }
                        *has_ld = true;
                    }
                }
                TypeTag::Coil => {
                    let cmd = match el.coil_mode {
                        CoilMode::Normal => "OUT ",
                        CoilMode::SetLatch => "SET ",
                        CoilMode::ResetUnlatch => "RST ",
                    };
                    if online {
                        let instr = format!("    {} {}", cmd, el.name);
                        out.push_str(&format!(
                            "{:<36} (* Out={} |  ACC={} *)\n",
                            instr, cond_b, acc_b
                        ));
                    } else {
                        out.push_str(&format!("    {} {}\n", cmd, el.name));
                    }
                    *has_ld = true;
                }
                TypeTag::Ton => {
                    let tick_ms = Self::timer_tick_ms(&el.name);
                    let k_val = (el.preset_value / tick_ms).max(1);
                    if online {
                        let instr = format!("    OUT  {} K{}", el.name, k_val);
                        out.push_str(&format!(
                            "{:<36} (* ET={}ms/{}ms, Q={} -> ACC={} *)\n",
                            instr, el.current_accum, el.preset_value, cond_b, acc_b
                        ));
                    } else {
                        out.push_str(&format!("    OUT  {} K{}\n", el.name, k_val));
                    }
                    *has_ld = true;
                }
                TypeTag::Ctu => {
                    let k_val = el.preset_value.max(1);
                    if online {
                        let instr = format!("    OUT  {} K{}", el.name, k_val);
                        out.push_str(&format!(
                            "{:<36} (* CV={}/{}, Q={} -> ACC={} *)\n",
                            instr, el.current_accum, el.preset_value, cond_b, acc_b
                        ));
                    } else {
                        out.push_str(&format!("    OUT  {} K{}\n", el.name, k_val));
                    }
                    *has_ld = true;
                }
                TypeTag::FxFunc => {
                    let instr = if let Some(ref fx) = el.fx_func {
                        if fx.op.is_inline_compare() {
                            let prefix = if !*has_ld { "LD" } else { "AND" };
                            format!("    {}", fx.format_inline_compare(prefix))
                        } else {
                            Self::export_fb_line(el)
                        }
                    } else {
                        Self::export_fb_line(el)
                    };
                    if online {
                        out.push_str(&format!(
                            "{:<36} (* Word={} | ACC={} *)\n",
                            instr, el.current_accum, acc_b
                        ));
                    } else {
                        out.push_str(&instr);
                        out.push('\n');
                    }
                    *has_ld = true;
                }
            }
        }
        Ok(())
    }

    /// IL text (one line, 4-space indent, no newline) of an FX3U Applied Instruction
    pub fn export_fb_line(el: &LadderElement) -> String {
        match el.element_type {
            TypeTag::FxFunc => {
                if let Some(ref fx) = el.fx_func {
                    format!("    {}", fx.format_instruction())
                } else {
                    "    MOV K0 D0".to_string()
                }
            }
            _ => String::new(),
        }
    }

    fn parse_io_config_comment(line: &str) -> Option<(usize, usize)> {
        let pos = line.find("I/O Config:")?;
        let after = &line[pos + "I/O Config:".len()..];
        let body = after.trim().trim_end_matches("*)").trim();
        let (left, right) = body.split_once('/')?;
        let parse_leading_usize = |s: &str| -> Option<usize> {
            let digits: String = s
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if digits.is_empty() {
                None
            } else {
                digits.parse::<usize>().ok()
            }
        };
        let inputs = parse_leading_usize(left)?;
        let outputs = parse_leading_usize(right)?;
        Some((inputs, outputs))
    }

    /// Parse Mitsubishi FX1N / FX3U IL Instruction List string
    pub fn parse_iec_il(content: &str) -> Result<LadderProgram, String> {
        let mut hardware = FX3U_HARDWARE_NAME.to_string();
        let mut io_config_counts: Option<(usize, usize)> = None;
        let mut io_mappings = Vec::new();
        let mut rungs = Vec::new();
        let mut next_id = 1000u64;
        let mut fb_presets: HashMap<String, (TypeTag, i32)> = HashMap::new();
        let mut var_symbols: HashMap<String, (String, String)> = HashMap::new();

        let lines: Vec<&str> = content.lines().collect();
        let mut i = 0;
        let mut in_var_section = false;
        let mut in_network_header = false;
        let mut current_rung_comment = String::new();

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum ParenKind {
            Or,
            And,
        }

        struct ParenFrame {
            kind: ParenKind,
            elements: Vec<LadderElement>,
        }

        let mut paren_stack: Vec<ParenFrame> = Vec::new();
        let mut block_stack: Vec<Vec<LadderElement>> = Vec::new();
        let mut mps_stack: Vec<IlMpsFrame> = Vec::new();
        let mut rung_has_output = false;

        let collapse_top_mps = |block_stack: &mut Vec<Vec<LadderElement>>,
                                mps_stack: &mut Vec<IlMpsFrame>,
                                next_id: &mut u64| {
            if let Some(mut frame) = mps_stack.pop() {
                if !frame.sub_stack.is_empty() {
                    if let Some(last_path) = frame.paths.last_mut() {
                        for mut block in frame.sub_stack.drain(..) {
                            last_path.append(&mut block);
                        }
                    }
                }
                let had_output = frame.path_has_output
                    || frame
                        .paths
                        .iter()
                        .any(|p| p.iter().any(is_output_element));
                *next_id += 1;
                let branch = LadderElement::new_branch(*next_id, frame.paths);
                if let Some(parent) = mps_stack.last_mut() {
                    if let Some(sub) = parent.sub_stack.last_mut() {
                        sub.push(branch);
                    } else if let Some(path) = parent.paths.last_mut() {
                        path.push(branch);
                    }
                    if had_output {
                        parent.path_has_output = true;
                    }
                } else if let Some(top) = block_stack.last_mut() {
                    top.push(branch);
                } else {
                    block_stack.push(vec![branch]);
                }
            }
        };

        let flush_rung = |rungs: &mut Vec<Rung>,
                          current_rung_comment: &mut String,
                          block_stack: &mut Vec<Vec<LadderElement>>,
                          mps_stack: &mut Vec<IlMpsFrame>,
                          paren_stack: &mut Vec<ParenFrame>,
                          rung_has_output: &mut bool,
                          next_id: &mut u64|
         -> Result<(), String> {
            if mps_stack.iter().any(|f| !f.in_mpp) {
                return Err(
                    "Unbalanced MPS without matching MPP before end of rung/program".to_string(),
                );
            }
            while !mps_stack.is_empty() {
                collapse_top_mps(block_stack, mps_stack, next_id);
            }
            let mut elements = Vec::new();
            for mut block in block_stack.drain(..) {
                elements.append(&mut block);
            }
            paren_stack.clear();
            *rung_has_output = false;
            if !elements.is_empty() || !current_rung_comment.is_empty() {
                let rung_id = rungs.len();
                rungs.push(Rung {
                    id: rung_id,
                    comment: std::mem::take(current_rung_comment),
                    elements,
                    is_energized: false,
                });
            }
            Ok(())
        };

        let apply_or_element =
            |target: &mut Vec<LadderElement>, elem: LadderElement, next_id: &mut u64| {
                if target.is_empty() {
                    *next_id += 1;
                    target.push(LadderElement::new_branch(*next_id, vec![vec![elem]]));
                } else if target.len() == 1 && target[0].element_type == TypeTag::Branch {
                    target[0].branch_paths.push(vec![elem]);
                } else {
                    let prev = std::mem::take(target);
                    *next_id += 1;
                    target.push(LadderElement::new_branch(*next_id, vec![prev, vec![elem]]));
                }
            };

        while i < lines.len() {
            let raw_line = lines[i];
            let trimmed_raw = raw_line.trim();

            if trimmed_raw.is_empty() {
                i += 1;
                continue;
            }

            let line = if in_var_section {
                trimmed_raw
            } else {
                strip_leading_step_number(trimmed_raw)
            };

            // Extract hardware in comments
            if line.contains("Target Hardware:") {
                if let Some(pos) = line.find("Target Hardware:") {
                    let after = &line[pos + "Target Hardware:".len()..];
                    let hw = after.trim().trim_end_matches("*)").trim();
                    if !hw.is_empty() {
                        hardware = FxSeries::from_hardware(hw)
                            .canonical_hardware_name()
                            .to_string();
                    }
                }
            } else if line.contains("HARDWARE:") {
                if let Some(pos) = line.find("HARDWARE:") {
                    let after = &line[pos + "HARDWARE:".len()..];
                    let hw = after.trim().trim_end_matches("*)").trim();
                    if !hw.is_empty() {
                        hardware = FxSeries::from_hardware(hw)
                            .canonical_hardware_name()
                            .to_string();
                    }
                }
            } else if line.contains("I/O Config:") {
                if let Some(counts) = Self::parse_io_config_comment(line) {
                    io_config_counts = Some(counts);
                }
            }

            // Section markers
            if line.starts_with("VAR") || line == "VAR_INPUT" || line == "VAR_OUTPUT" || line == "VAR_GLOBAL" {
                in_var_section = true;
                i += 1;
                continue;
            } else if line == "END_VAR" {
                in_var_section = false;
                i += 1;
                continue;
            } else if line.starts_with("PROGRAM") {
                i += 1;
                continue;
            } else if line.eq_ignore_ascii_case("END_PROGRAM") || line.eq_ignore_ascii_case("END") {
                flush_rung(
                    &mut rungs,
                    &mut current_rung_comment,
                    &mut block_stack,
                    &mut mps_stack,
                    &mut paren_stack,
                    &mut rung_has_output,
                    &mut next_id,
                )?;
                break;
            }

            if in_var_section {
                Self::parse_var_decl(line, &mut io_mappings, &mut fb_presets, &mut var_symbols);
                i += 1;
                continue;
            }

            // Network / Rung header detection
            if (line.starts_with("(*") && (line.contains("Network") || line.contains("Rung") || line.contains("NETWORK") || line.contains("RUNG")))
                || line.starts_with("NETWORK")
                || line.starts_with("Network")
            {
                flush_rung(
                    &mut rungs,
                    &mut current_rung_comment,
                    &mut block_stack,
                    &mut mps_stack,
                    &mut paren_stack,
                    &mut rung_has_output,
                    &mut next_id,
                )?;

                let comment_text = if let Some(colon_pos) = line.find(':') {
                    let after = &line[colon_pos + 1..];
                    after.trim().trim_end_matches("*)").trim().to_string()
                } else {
                    String::new()
                };
                current_rung_comment = comment_text;
                in_network_header = true;
                i += 1;
                continue;
            }

            if line.starts_with("(*") && line.ends_with("*)") && !line.contains("WIRE") && !line.contains("OPEN") {
                if in_network_header
                    && block_stack.is_empty()
                    && mps_stack.is_empty()
                    && paren_stack.is_empty()
                    && !line.contains("====")
                {
                    let inner = line
                        .trim_start_matches("(*")
                        .trim_end_matches("*)")
                        .trim();
                    if !current_rung_comment.is_empty() {
                        current_rung_comment.push('\n');
                    }
                    current_rung_comment.push_str(inner);
                }
                i += 1;
                continue;
            }

            let clean_line = if let Some(idx) = line.find("(*") {
                line[..idx].trim()
            } else if let Some(idx) = line.find("//") {
                line[..idx].trim()
            } else {
                line
            };

            if clean_line.is_empty() {
                i += 1;
                continue;
            }

            if clean_line == ")" {
                if let Some(frame) = paren_stack.pop() {
                    let child_elements = frame.elements;
                    if !child_elements.is_empty() {
                        let target_elements = if let Some(parent) = paren_stack.last_mut() {
                            &mut parent.elements
                        } else {
                            active_il_target(&mut block_stack, &mut mps_stack)
                        };

                        match frame.kind {
                            ParenKind::And => {
                                target_elements.extend(child_elements);
                            }
                            ParenKind::Or => {
                                if let Some(last) = target_elements.last_mut() {
                                    if last.element_type == TypeTag::Branch {
                                        last.branch_paths.push(child_elements);
                                    } else if target_elements.len() > 1
                                        && target_elements.iter().all(|e| e.element_type == TypeTag::Contact)
                                    {
                                        let first_path = std::mem::take(target_elements);
                                        next_id += 1;
                                        target_elements.push(LadderElement::new_branch(
                                            next_id,
                                            vec![first_path, child_elements],
                                        ));
                                    } else {
                                        let prev = target_elements.pop().unwrap();
                                        next_id += 1;
                                        target_elements.push(LadderElement::new_branch(
                                            next_id,
                                            vec![vec![prev], child_elements],
                                        ));
                                    }
                                } else {
                                    next_id += 1;
                                    target_elements.push(LadderElement::new_branch(
                                        next_id,
                                        vec![child_elements],
                                    ));
                                }
                            }
                        }
                    }
                }
                i += 1;
                continue;
            }

            let or_paren_mode = if clean_line.starts_with("ORN(") {
                Some((
                    ContactMode::NormallyClosed,
                    clean_line.strip_prefix("ORN(").unwrap_or("").trim(),
                ))
            } else if clean_line.starts_with("ORI(") {
                Some((
                    ContactMode::NormallyClosed,
                    clean_line.strip_prefix("ORI(").unwrap_or("").trim(),
                ))
            } else if clean_line.starts_with("ORP(") {
                Some((
                    ContactMode::RisingEdge,
                    clean_line.strip_prefix("ORP(").unwrap_or("").trim(),
                ))
            } else if clean_line.starts_with("ORF(") {
                Some((
                    ContactMode::FallingEdge,
                    clean_line.strip_prefix("ORF(").unwrap_or("").trim(),
                ))
            } else if clean_line.starts_with("OR(") {
                Some((
                    ContactMode::NormallyOpen,
                    clean_line.strip_prefix("OR(").unwrap_or("").trim(),
                ))
            } else {
                None
            };
            if let Some((mode, rest)) = or_paren_mode {
                let mut frame_elements = Vec::new();
                if !rest.is_empty() && rest != ")" {
                    if let Some(el) = Self::parse_il_instruction(rest, &mut next_id, &fb_presets) {
                        frame_elements.push(el);
                    } else {
                        next_id += 1;
                        let clean_name = Self::strip_member_suffix(rest.trim_matches(';'));
                        frame_elements.push(LadderElement::new_contact(
                            next_id,
                            clean_name,
                            clean_name,
                            mode,
                        ));
                    }
                }
                paren_stack.push(ParenFrame {
                    kind: ParenKind::Or,
                    elements: frame_elements,
                });
                i += 1;
                continue;
            }

            if clean_line.starts_with("AND(") {
                let rest = clean_line.strip_prefix("AND(").unwrap_or("").trim();
                let mut frame_elements = Vec::new();
                if !rest.is_empty() && rest != ")" {
                    if let Some(el) = Self::parse_il_instruction(rest, &mut next_id, &fb_presets) {
                        frame_elements.push(el);
                    }
                }
                paren_stack.push(ParenFrame {
                    kind: ParenKind::And,
                    elements: frame_elements,
                });
                i += 1;
                continue;
            }

            // Pure FX3U Series-Parallel & Branching stack opcodes when outside legacy parens
            if paren_stack.is_empty() {
                let upper_cmd = clean_line.to_ascii_uppercase();
                match upper_cmd.as_str() {
                    "ANB" => {
                        if let Some(frame) = mps_stack.last_mut() {
                            if frame.sub_stack.len() >= 2 {
                                let mut right = frame.sub_stack.pop().unwrap();
                                frame.sub_stack.last_mut().unwrap().append(&mut right);
                            } else if frame.sub_stack.len() == 1 {
                                let mut right = frame.sub_stack.pop().unwrap();
                                if let Some(path) = frame.paths.last_mut() {
                                    path.append(&mut right);
                                } else {
                                    return Err("ANB requires two stacked blocks".to_string());
                                }
                            } else {
                                return Err("ANB requires two stacked blocks".to_string());
                            }
                        } else {
                            if block_stack.len() < 2 {
                                return Err("ANB requires two stacked blocks".to_string());
                            }
                            let mut right = block_stack.pop().unwrap();
                            block_stack.last_mut().unwrap().append(&mut right);
                        }
                        i += 1;
                        continue;
                    }
                    "ORB" => {
                        let target_stack = if let Some(frame) = mps_stack.last_mut() {
                            &mut frame.sub_stack
                        } else {
                            &mut block_stack
                        };
                        if target_stack.len() < 2 {
                            return Err("ORB requires two stacked blocks".to_string());
                        }
                        let right = target_stack.pop().unwrap();
                        let mut left = target_stack.pop().unwrap();
                        if left.len() == 1 && left[0].element_type == TypeTag::Branch {
                            left[0].branch_paths.push(right);
                            target_stack.push(left);
                        } else {
                            next_id += 1;
                            target_stack.push(vec![LadderElement::new_branch(
                                next_id,
                                vec![left, right],
                            )]);
                        }
                        i += 1;
                        continue;
                    }
                    "MPS" => {
                        if block_stack.is_empty() {
                            return Err("MPS without preceding LD instruction".to_string());
                        }
                        let active_mps_depth = mps_stack.iter().filter(|f| !f.in_mpp).count();
                        if active_mps_depth >= FX_MAX_MPS_DEPTH {
                            return Err(format!(
                                "Nested MPS depth ({}) exceeds FX3U hardware limit of {}",
                                active_mps_depth + 1,
                                FX_MAX_MPS_DEPTH
                            ));
                        }
                        mps_stack.push(IlMpsFrame {
                            paths: vec![Vec::new()],
                            sub_stack: Vec::new(),
                            in_mpp: false,
                            path_has_output: false,
                        });
                        i += 1;
                        continue;
                    }
                    "MRD" => {
                        while mps_stack.last().is_some_and(|f| f.in_mpp) {
                            collapse_top_mps(&mut block_stack, &mut mps_stack, &mut next_id);
                        }
                        if let Some(frame) = mps_stack.last_mut() {
                            if !frame.sub_stack.is_empty() {
                                if let Some(last_path) = frame.paths.last_mut() {
                                    for mut block in frame.sub_stack.drain(..) {
                                        last_path.append(&mut block);
                                    }
                                }
                            }
                            frame.paths.push(Vec::new());
                            frame.path_has_output = false;
                        } else {
                            return Err("MRD without preceding MPS".to_string());
                        }
                        i += 1;
                        continue;
                    }
                    "MPP" => {
                        while mps_stack.last().is_some_and(|f| f.in_mpp) {
                            collapse_top_mps(&mut block_stack, &mut mps_stack, &mut next_id);
                        }
                        if let Some(frame) = mps_stack.last_mut() {
                            if !frame.sub_stack.is_empty() {
                                if let Some(last_path) = frame.paths.last_mut() {
                                    for mut block in frame.sub_stack.drain(..) {
                                        last_path.append(&mut block);
                                    }
                                }
                            }
                            frame.in_mpp = true;
                            frame.path_has_output = false;
                            frame.paths.push(Vec::new());
                        } else {
                            return Err("MPP without preceding MPS".to_string());
                        }
                        i += 1;
                        continue;
                    }
                    _ => {}
                }
            }

            if let Some(elem) = Self::parse_il_instruction(clean_line, &mut next_id, &fb_presets) {
                let first_tok_upper = clean_line
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_uppercase();
                let is_ld = matches!(
                    first_tok_upper.as_str(),
                    "LD" | "LDI"
                        | "LDN"
                        | "LDP"
                        | "LDF"
                        | "LD="
                        | "LD>"
                        | "LD<"
                        | "LD<>"
                        | "LD<="
                        | "LD>="
                );
                let is_or = matches!(
                    first_tok_upper.as_str(),
                    "OR" | "ORI"
                        | "ORN"
                        | "ORP"
                        | "ORF"
                        | "OR="
                        | "OR>"
                        | "OR<"
                        | "OR<>"
                        | "OR<="
                        | "OR>="
                );

                if let Some(top) = paren_stack.last_mut() {
                    if is_or {
                        apply_or_element(&mut top.elements, elem, &mut next_id);
                    } else {
                        top.elements.push(elem);
                    }
                } else if is_ld {
                    let rung_finished = if mps_stack.is_empty() {
                        rung_has_output
                    } else {
                        mps_stack.iter().all(|f| f.in_mpp)
                            && mps_stack.last().is_some_and(|f| f.path_has_output)
                            && rung_has_output
                    };
                    if rung_finished {
                        flush_rung(
                            &mut rungs,
                            &mut current_rung_comment,
                            &mut block_stack,
                            &mut mps_stack,
                            &mut paren_stack,
                            &mut rung_has_output,
                            &mut next_id,
                        )?;
                    }
                    if let Some(frame) = mps_stack.last_mut() {
                        frame.sub_stack.push(vec![elem]);
                    } else {
                        block_stack.push(vec![elem]);
                    }
                } else if is_or {
                    let target = active_il_target(&mut block_stack, &mut mps_stack);
                    apply_or_element(target, elem, &mut next_id);
                } else {
                    let elem_is_output = is_output_element(&elem);
                    let target_elements = active_il_target(&mut block_stack, &mut mps_stack);
                    if is_single_direct_output(&elem) {
                        if target_elements.last().is_some_and(|e| {
                            e.element_type == TypeTag::Branch && is_direct_output_element(e)
                        }) {
                            target_elements
                                .last_mut()
                                .unwrap()
                                .branch_paths
                                .push(vec![elem]);
                        } else if target_elements.last().is_some_and(is_single_direct_output) {
                            let prev = target_elements.pop().unwrap();
                            next_id += 1;
                            target_elements.push(LadderElement::new_branch(
                                next_id,
                                vec![vec![prev], vec![elem]],
                            ));
                        } else {
                            target_elements.push(elem);
                        }
                    } else {
                        target_elements.push(elem);
                    }
                    if elem_is_output {
                        if let Some(frame) = mps_stack.last_mut() {
                            frame.path_has_output = true;
                        }
                        rung_has_output = true;
                    }
                }
            }

            i += 1;
        }

        flush_rung(
            &mut rungs,
            &mut current_rung_comment,
            &mut block_stack,
            &mut mps_stack,
            &mut paren_stack,
            &mut rung_has_output,
            &mut next_id,
        )?;

        if rungs.is_empty() {
            rungs.push(Rung::new(0));
        }

        if io_mappings.is_empty() && io_config_counts.is_none() {
            io_mappings = LadderProgram::default_fx3u_io();
        }

        // Also populate var_symbols from io_mappings for any fallback IO entries
        for (idx, io) in io_mappings.iter().enumerate() {
            let iec = io.iec_address(idx);
            var_symbols
                .entry(iec.to_uppercase())
                .or_insert_with(|| (io.symbol.clone(), io.description.clone()));
            var_symbols
                .entry(io.plc_address.to_uppercase())
                .or_insert_with(|| (io.symbol.clone(), io.description.clone()));
        }

        for rung in &mut rungs {
            Self::enrich_elements_with_symbols(&mut rung.elements, &var_symbols);
        }

        let mut prog = LadderProgram {
            title: format!(
                "Ladder Program (Mitsubishi {} IL) [PksofttecH]",
                FxSeries::from_hardware(&hardware).short_name()
            ),
            hardware,
            rungs,
            symbols: crate::ladder::GlobalSymbolTable::default(),
            io_mappings,
            next_element_id: next_id + 1,
            fx_parameter_header: None,
            io_config_counts,
        };
        prog.sync_symbols_from_elements_and_io();
        Ok(prog)
    }

    fn enrich_elements_with_symbols(
        elements: &mut [LadderElement],
        var_symbols: &HashMap<String, (String, String)>,
    ) {
        for el in elements {
            if el.element_type == TypeTag::Branch {
                for path in &mut el.branch_paths {
                    Self::enrich_elements_with_symbols(path, var_symbols);
                }
            } else if let Some((sym, desc)) = var_symbols.get(&el.name.to_uppercase()) {
                if !sym.is_empty() && (el.symbol.is_empty() || el.symbol.eq_ignore_ascii_case(&el.name)) {
                    el.symbol = sym.clone();
                }
                if !desc.is_empty() && el.comment.is_empty() {
                    el.comment = desc.clone();
                }
            }
        }
    }

    fn strip_member_suffix(name: &str) -> &str {
        if name.starts_with('%') {
            name
        } else {
            name.split('.').next().unwrap_or(name)
        }
    }

    fn parse_il_instruction(
        line: &str,
        next_id: &mut u64,
        fb_presets: &HashMap<String, (TypeTag, i32)>,
    ) -> Option<LadderElement> {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            return None;
        }

        *next_id += 1;
        let id = *next_id;
        let op_upper = parts[0].to_ascii_uppercase();
        let op = op_upper.as_str();

        match op {
            "LD" | "AND" | "OR" => {
                let name = parts.get(1).unwrap_or(&"X0").trim_matches(';');
                let clean_name = Self::strip_member_suffix(name);
                Some(LadderElement::new_contact(id, clean_name, clean_name, ContactMode::NormallyOpen))
            }
            "LDN" | "ANDN" | "ORN" | "LDI" | "ANI" | "ORI" => {
                let name = parts.get(1).unwrap_or(&"X0").trim_matches(';');
                let clean_name = Self::strip_member_suffix(name);
                Some(LadderElement::new_contact(id, clean_name, clean_name, ContactMode::NormallyClosed))
            }
            "LDP" | "ANDP" | "ORP" => {
                let name = parts.get(1).unwrap_or(&"X0").trim_matches(';');
                let clean_name = Self::strip_member_suffix(name);
                Some(LadderElement::new_contact(id, clean_name, clean_name, ContactMode::RisingEdge))
            }
            "LDF" | "ANDF" | "ORF" => {
                let name = parts.get(1).unwrap_or(&"X0").trim_matches(';');
                let clean_name = Self::strip_member_suffix(name);
                Some(LadderElement::new_contact(id, clean_name, clean_name, ContactMode::FallingEdge))
            }
            "ST" => {
                let name = parts.get(1).unwrap_or(&"Y0").trim_matches(';');
                if name.ends_with(".IN") || name.ends_with(".CU") || name.ends_with(".CD") {
                    return None;
                }
                Some(LadderElement::new_coil(id, name, name, CoilMode::Normal))
            }
            "OUT" => {
                let target = parts.get(1).unwrap_or(&"Y0").trim_matches(';');
                let target_upper = target.to_ascii_uppercase();
                let is_timer = target_upper.starts_with('T')
                    && target_upper.len() > 1
                    && target_upper[1..].chars().all(|c| c.is_ascii_digit());
                let is_counter = target_upper.starts_with('C')
                    && target_upper.len() > 1
                    && target_upper[1..].chars().all(|c| c.is_ascii_digit());

                if is_timer {
                    let tick_ms = Self::timer_tick_ms(target);
                    let mut preset_ms = fb_presets.get(target).map(|(_, p)| *p).unwrap_or(1000);
                    if let Some(raw_preset) = parts.get(2) {
                        let p = raw_preset.trim_matches(';');
                        let p_upper = p.to_ascii_uppercase();
                        if let Some(k_str) = p_upper.strip_prefix('K') {
                            if let Ok(k_val) = k_str.parse::<i32>() {
                                preset_ms = k_val * tick_ms;
                            }
                        } else if let Some(t_str) = p_upper.strip_prefix("T#") {
                            let clean = t_str.trim_end_matches("MS").trim_end_matches('S');
                            if let Ok(v) = clean.parse::<i32>() {
                                preset_ms = if t_str.ends_with('S') && !t_str.ends_with("MS") {
                                    v * 1000
                                } else {
                                    v
                                };
                            }
                        } else if let Ok(v) = p.parse::<i32>() {
                            preset_ms = v * tick_ms;
                        }
                    }
                    Some(LadderElement::new_ton(id, target, target, preset_ms))
                } else if is_counter {
                    let mut pv = fb_presets.get(target).map(|(_, p)| *p).unwrap_or(10);
                    if let Some(raw_preset) = parts.get(2) {
                        let p = raw_preset.trim_matches(';');
                        let clean = p
                            .strip_prefix('K')
                            .or_else(|| p.strip_prefix('k'))
                            .unwrap_or(p);
                        if let Ok(v) = clean.parse::<i32>() {
                            pv = v;
                        }
                    }
                    Some(LadderElement::new_ctu(id, target, target, pv))
                } else {
                    Some(LadderElement::new_coil(id, target, target, CoilMode::Normal))
                }
            }
            "S" | "SET" => {
                let name = parts.get(1).unwrap_or(&"Y0").trim_matches(';');
                Some(LadderElement::new_coil(id, name, name, CoilMode::SetLatch))
            }
            "R" | "RST" => {
                let name = parts.get(1).unwrap_or(&"Y0").trim_matches(';');
                Some(LadderElement::new_coil(id, name, name, CoilMode::ResetUnlatch))
            }
            "CAL" => {
                let rest = parts[1..].join(" ");
                let paren_idx = rest.find('(');
                let cal_name = if let Some(idx) = paren_idx {
                    rest[..idx].trim()
                } else {
                    rest.trim_matches(';')
                };

                let declared_ty = fb_presets.get(cal_name).map(|(t, _)| *t);
                if matches!(declared_ty, Some(TypeTag::Ton)) || (declared_ty.is_none() && cal_name.starts_with('T')) {
                    let mut preset = fb_presets.get(cal_name).map(|(_, p)| *p).unwrap_or(1000);
                    if let Some(idx) = rest.find("PT :=") {
                        let pt_part = &rest[idx + "PT :=".len()..];
                        let pt_val_str = pt_part.split(|c: char| c == ',' || c == ')').next().unwrap_or("").trim();
                        let clean = pt_val_str.trim_start_matches("T#").trim_end_matches("ms").trim_end_matches('s');
                        if let Ok(v) = clean.parse::<i32>() {
                            preset = if pt_val_str.ends_with('s') && !pt_val_str.ends_with("ms") { v * 1000 } else { v };
                        }
                    }
                    return Some(LadderElement::new_ton(id, cal_name, cal_name, preset));
                }

                if matches!(declared_ty, Some(TypeTag::Ctu)) || (declared_ty.is_none() && cal_name.starts_with('C')) {
                    let mut pv = fb_presets.get(cal_name).map(|(_, p)| *p).unwrap_or(10);
                    if let Some(idx) = rest.find("PV :=") {
                        let pv_part = &rest[idx + "PV :=".len()..];
                        let pv_val_str = pv_part.split(|c: char| c == ',' || c == ')').next().unwrap_or("").trim();
                        if let Ok(v) = pv_val_str.parse::<i32>() {
                            pv = v;
                        }
                    }
                    return Some(LadderElement::new_ctu(id, cal_name, cal_name, pv));
                }

                None
            }
            "TON" => {
                let name = parts.get(1).unwrap_or(&"T0").trim_matches(|c| c == ',' || c == ';');
                let preset_raw = parts.get(2).unwrap_or(&"1000").trim_matches(';');
                let preset_clean = preset_raw
                    .trim_start_matches(|c: char| c == 'K' || c == 'k' || c == '#')
                    .trim_start_matches("T#")
                    .trim_end_matches("ms")
                    .trim_end_matches('s');
                let preset = preset_clean
                    .parse::<i32>()
                    .unwrap_or_else(|_| fb_presets.get(name).map(|(_, p)| *p).unwrap_or(1000));
                Some(LadderElement::new_ton(id, name, name, preset))
            }
            "CTU" => {
                let name = parts.get(1).unwrap_or(&"C0").trim_matches(|c| c == ',' || c == ';');
                let pv_raw = parts.get(2).unwrap_or(&"10").trim_matches(';');
                let pv_clean = pv_raw.trim_start_matches(|c: char| c == 'K' || c == 'k' || c == '#');
                let pv = pv_clean
                    .parse::<i32>()
                    .unwrap_or_else(|_| fb_presets.get(name).map(|(_, p)| *p).unwrap_or(10));
                Some(LadderElement::new_ctu(id, name, name, pv))
            }
            "AND=" | "OR=" => Some(Self::build_fx_func_element(id, FxFuncOp::CmpEq, &parts[1..])),
            "AND>" | "OR>" => Some(Self::build_fx_func_element(id, FxFuncOp::CmpGt, &parts[1..])),
            "AND<" | "OR<" => Some(Self::build_fx_func_element(id, FxFuncOp::CmpLt, &parts[1..])),
            "AND<>" | "OR<>" => Some(Self::build_fx_func_element(id, FxFuncOp::CmpNe, &parts[1..])),
            "AND<=" | "OR<=" => Some(Self::build_fx_func_element(id, FxFuncOp::CmpLe, &parts[1..])),
            "AND>=" | "OR>=" => Some(Self::build_fx_func_element(id, FxFuncOp::CmpGe, &parts[1..])),
            "MOV" | "DMOV" | "MOVP" | "BMOV" | "FMOV" | "XCH" | "ZRST" | "BCD" | "BIN" | "SWAP"
            | "CMP" | "DCMP" | "ZCP" | "LD=" | "LD>" | "LD<" | "LD<>" | "LD<=" | "LD>=" | "ADD"
            | "SUB" | "MUL" | "DIV" | "INC" | "DEC" | "INCP" | "DECP" | "DADD" | "DSUB" | "DMUL"
            | "DDIV" | "DINC" | "DDEC" | "NEG" | "WAND" | "WOR" | "WXOR" | "ROL" | "ROR" | "ALT"
            | "ALTP" | "DECO" | "ENCO" | "PLS" | "PLF" | "SFWR" | "SFRD" | "SFTR" | "SFTL"
            | "CJ" | "CALL" | "SRET" | "FEND" | "FOR" | "NEXT" | "MC" | "MCR" | "STL" | "RET"
            | "PLSY" | "PWM" | "PLSR" | "ZRN" | "DRVI" | "DRVA" | "TRD" | "TWR" | "FROM" | "TO"
            | "RS" | "ADPRW" | "IVCK" | "IVDR" | "IVRD" | "IVWR" => {
                crate::ladder::FxFuncOp::from_mnemonic(op)
                    .map(|fx_op| Self::build_fx_func_element(id, fx_op, &parts[1..]))
            }
            "SHORT" | "WIRE" => Some(LadderElement::new_wire(id)),
            "OPEN" => Some(LadderElement::new_open(id)),
            _ => None,
        }
    }

    fn parse_var_decl(
        line: &str,
        io_mappings: &mut Vec<IOPortMapping>,
        fb_presets: &mut HashMap<String, (TypeTag, i32)>,
        var_symbols: &mut HashMap<String, (String, String)>,
    ) {
        let clean = line.trim().trim_end_matches(';').trim();
        if clean.is_empty() {
            return;
        }

        let (decl_part, comment_part) = if let Some(idx) = clean.find("(*") {
            let decl = clean[..idx].trim();
            let c = clean[idx..].trim_start_matches("(*").trim_end_matches("*)").trim();
            (decl, c)
        } else {
            (clean, "")
        };

        let mut pin = String::new();
        let mut symbol = String::new();
        let mut desc = String::new();
        let mut parsed_preset: Option<i32> = None;

        if !comment_part.is_empty() {
            let parts: Vec<&str> = comment_part.split('|').collect();
            for part in parts {
                let p = part.trim();
                if let Some(stripped) = p.strip_prefix("Pin:") {
                    pin = stripped.trim().to_string();
                } else if let Some(stripped) = p.strip_prefix("Symbol:") {
                    symbol = stripped.trim().to_string();
                } else if let Some(stripped) = p.strip_prefix("Preset:") {
                    let val_str = stripped.trim().trim_end_matches("ms");
                    if let Ok(v) = val_str.parse::<i32>() {
                        parsed_preset = Some(v);
                    }
                } else if !p.is_empty() {
                    desc = p.to_string();
                }
            }
        }

        if decl_part.contains(" AT ") {
            if let Some((name_part, rest)) = decl_part.split_once(" AT ") {
                let name = name_part.trim();
                let addr_and_type = rest.trim();
                let addr = addr_and_type.split(':').next().unwrap_or("").trim();
                let addr_upper = addr.to_uppercase();
                let sym = if !symbol.is_empty() { symbol } else { name.to_string() };
                let hw_pin = if !pin.is_empty() {
                    pin
                } else if name.starts_with('X') || name.starts_with('Y') {
                    name.to_string()
                } else {
                    addr.to_string()
                };
                let description = if !desc.is_empty() { desc } else { format!("Hardware Pin {}", hw_pin) };

                var_symbols.insert(addr_upper.clone(), (sym.clone(), description.clone()));
                var_symbols.insert(name.to_uppercase(), (sym.clone(), description.clone()));

                // Only add physical Mitsubishi FX3U Input (X*) / Output (Y*) ports to hardware io_mappings
                // (skip internal M<digits>, D<digits>, T<digits>, C<digits>).
                let is_prefixed_digits = |s: &str, pfx: &str| {
                    s.strip_prefix(pfx)
                        .map_or(false, |rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
                };
                let is_physical_io =
                    is_prefixed_digits(&addr_upper, "X") || is_prefixed_digits(&addr_upper, "Y");
                if is_physical_io {
                    let is_input = addr_upper.starts_with('X');
                    let canon = LadderProgram::canonical_address(&addr_upper);
                    io_mappings.push(IOPortMapping {
                        plc_address: canon.clone(),
                        iec_address: canon,
                        symbol: sym,
                        hw_pin,
                        description,
                        is_input,
                    });
                }
            }
        } else if decl_part.contains(':') {
            if let Some((name_part, type_part)) = decl_part.split_once(':') {
                let name = name_part.trim().to_string();
                let ty = type_part.trim().to_uppercase();
                let sym = if !symbol.is_empty() { symbol } else { name.clone() };
                var_symbols.insert(name.to_uppercase(), (sym, desc.clone()));

                if ty.starts_with("TON") {
                    fb_presets.insert(name, (TypeTag::Ton, parsed_preset.unwrap_or(1000)));
                } else if ty.starts_with("CTU") {
                    fb_presets.insert(name, (TypeTag::Ctu, parsed_preset.unwrap_or(10)));
                }
            }
        }
    }

    /// Primary export function: Exports Mitsubishi FX1N / FX3U IL
    pub fn export_ld(prog: &LadderProgram) -> String {
        Self::export_il(prog)
    }

    /// Generate Mitsubishi FX3U IL Code (for bottom panel or live preview)
    pub fn generate_il_code(prog: &LadderProgram, selected_rung: Option<usize>) -> String {
        let mut out = String::new();
        if let Some(sel) = selected_rung {
            if let Some(rung) = prog.rungs.get(sel) {
                Self::push_network_comment(&mut out, sel, &rung.comment, None);
                Self::export_il_rung(&mut out, rung);
            } else {
                out.push_str("(* No active network selected *)\n");
            }
        } else {
            for (idx, rung) in prog.rungs.iter().enumerate() {
                Self::push_network_comment(&mut out, idx, &rung.comment, None);
                Self::export_il_rung(&mut out, rung);
                out.push_str("\n");
            }
            out.push_str("END\n");
        }
        out
    }

    /// Generate Mitsubishi FX3U IL Code with live inline Accumulator (ACC) & Process Image annotations
    pub fn generate_il_code_online(prog: &LadderProgram, selected_rung: Option<usize>) -> String {
        let mut out = String::new();
        if let Some(sel) = selected_rung {
            if let Some(rung) = prog.rungs.get(sel) {
                let suf = format!("[Rung Energized={}]", u8::from(rung.is_energized));
                Self::push_network_comment(&mut out, sel, &rung.comment, Some(&suf));
                Self::export_il_rung_online(&mut out, rung);
            } else {
                out.push_str("(* No active network selected *)\n");
            }
        } else {
            for (idx, rung) in prog.rungs.iter().enumerate() {
                let suf = format!("[Rung Energized={}]", u8::from(rung.is_energized));
                Self::push_network_comment(&mut out, idx, &rung.comment, Some(&suf));
                Self::export_il_rung_online(&mut out, rung);
                out.push_str("\n");
            }
            out.push_str("END\n");
        }
        out
    }

    /// Alias for backward compatibility
    pub fn generate_plclib_code(prog: &LadderProgram, selected_rung: Option<usize>) -> String {
        Self::generate_il_code(prog, selected_rung)
    }

    fn build_fx_func_element(
        id: u64,
        op: crate::ladder::FxFuncOp,
        raw_args: &[&str],
    ) -> LadderElement {
        let mut params = crate::ladder::FxFuncParams::new(op);
        let arity = op.arity().min(5);
        for i in 0..arity {
            if let Some(tok) = raw_args.get(i) {
                params.args[i] = tok.trim_end_matches(';').trim_end_matches(',').to_string();
            }
        }
        let dest = params.primary_dest().to_string();
        LadderElement {
            id,
            element_type: TypeTag::FxFunc,
            name: dest.clone(),
            symbol: op.mnemonic().to_string(),
            target_reg: dest,
            fx_func: Some(params),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod fx_func_il_tests {
    use super::*;
    use crate::ladder::{ContactMode, FxFuncOp};

    #[test]
    fn fx_func_il_roundtrip_all_75() {
        let mut prog = LadderProgram::new_empty();
        prog.rungs.clear();
        for (idx, op) in FxFuncOp::ALL.iter().enumerate() {
            let mut r = Rung::new(idx);
            r.elements.push(LadderElement::new_contact(
                (idx as u64) * 10 + 1,
                "X0",
                "EN",
                ContactMode::NormallyOpen,
            ));
            r.elements.push(LadderElement::new_fx_func((idx as u64) * 10 + 2, *op));
            prog.rungs.push(r);
        }

        let il = IlParser::export_il(&prog);
        let parsed = IlParser::parse(&il).expect("parse all 75 FX3U instructions from IL");
        assert_eq!(parsed.rungs.len(), 75);
        for (idx, op) in FxFuncOp::ALL.iter().enumerate() {
            let el = parsed.rungs[idx]
                .elements
                .iter()
                .find(|e| e.element_type == TypeTag::FxFunc)
                .unwrap_or_else(|| panic!("missing FxFunc on rung {} ({:?})", idx, op));
            let fx = el.fx_func.as_ref().unwrap();
            assert_eq!(fx.op, *op);
            assert_eq!(
                fx.format_instruction(),
                crate::ladder::FxFuncParams::new(*op).format_instruction()
            );
        }
    }

    #[test]
    fn edge_contacts_il_roundtrip() {
        let il = r#"
(* Network 01: Rising & Falling Edge Contacts *)
    LDP  X0
    ORP  X1
    ANDF X2
    OUT  Y0

(* Network 02: Falling Edge + Inline Compare *)
    LDF  X3
    ANDP X4
    LD=  D0 K10
    OUT  Y1
END
"#;
        let parsed = IlParser::parse(il).expect("parse edge contacts IL");
        assert_eq!(parsed.rungs.len(), 2);
        let r0 = &parsed.rungs[0].elements;
        assert_eq!(r0[0].element_type, TypeTag::Branch);
        assert_eq!(r0[0].branch_paths[0][0].contact_mode, ContactMode::RisingEdge);
        assert_eq!(r0[0].branch_paths[1][0].contact_mode, ContactMode::RisingEdge);
        assert_eq!(r0[1].contact_mode, ContactMode::FallingEdge);

        let r1 = &parsed.rungs[1].elements;
        assert_eq!(r1[0].contact_mode, ContactMode::FallingEdge);
        assert_eq!(r1[1].contact_mode, ContactMode::RisingEdge);
        assert_eq!(r1[2].fx_func.as_ref().unwrap().op, FxFuncOp::CmpEq);

        let exported = IlParser::export_il(&parsed);
        assert!(exported.contains("LDP  X0"));
        assert!(exported.contains("ORP  X1"));
        assert!(exported.contains("ANDF X2"));
        assert!(exported.contains("LDF  X3"));
        assert!(exported.contains("ANDP X4"));
        assert!(exported.contains("AND= D0 K10"));

        let reparsed = IlParser::parse(&exported).expect("reparse exported edge contacts IL");
        assert_eq!(reparsed.rungs.len(), 2);
        assert_eq!(reparsed.rungs[1].elements[0].contact_mode, ContactMode::FallingEdge);
        assert_eq!(reparsed.rungs[1].elements[1].contact_mode, ContactMode::RisingEdge);
    }

    #[test]
    fn fx3u_il_parse_and_compile_to_fx() {
        let il = r#"
(* Network 01: Start/Stop with LD, OR, ORI, ANI, OUT *)
    LD   X0
    OR   Y0
    ORI  X4
    ANI  X1
    OUT  Y0

(* Network 02: LDI + AND + Timer OUT T0 K30 (3000ms) *)
    LDI  X2
    AND  Y0
    OUT  T0 K30

(* Network 03: Counter OUT C0 K5 (PV=5) *)
    LD   X3
    OUT  C0 K5

(* Network 04: Latch SET Y1 *)
    LD   T0
    SET  Y1

(* Network 05: Reset RST C0 *)
    LD   C0
    RST  C0

END
"#;
        assert!(IlParser::is_iec_il(il));
        let prog = IlParser::parse(il).expect("parse Mitsubishi FX3U IL");
        assert_eq!(prog.rungs.len(), 5);

        // Rung 0: Branch(X0 || Y0 || /X4), ANI X1, OUT Y0
        let r0 = &prog.rungs[0].elements;
        assert_eq!(r0.len(), 3);
        assert_eq!(r0[0].element_type, TypeTag::Branch);
        assert_eq!(r0[0].branch_paths.len(), 3);
        assert_eq!(r0[0].branch_paths[0][0].name, "X0");
        assert_eq!(r0[0].branch_paths[0][0].contact_mode, ContactMode::NormallyOpen);
        assert_eq!(r0[0].branch_paths[1][0].name, "Y0");
        assert_eq!(r0[0].branch_paths[1][0].contact_mode, ContactMode::NormallyOpen);
        assert_eq!(r0[0].branch_paths[2][0].name, "X4");
        assert_eq!(r0[0].branch_paths[2][0].contact_mode, ContactMode::NormallyClosed);
        assert_eq!(r0[1].name, "X1");
        assert_eq!(r0[1].contact_mode, ContactMode::NormallyClosed);
        assert_eq!(r0[2].element_type, TypeTag::Coil);
        assert_eq!(r0[2].name, "Y0");
        assert_eq!(r0[2].coil_mode, CoilMode::Normal);

        // Rung 1: LDI X2, AND Y0, OUT T0 K30 (3000ms)
        let r1 = &prog.rungs[1].elements;
        assert_eq!(r1.len(), 3);
        assert_eq!(r1[0].name, "X2");
        assert_eq!(r1[0].contact_mode, ContactMode::NormallyClosed);
        assert_eq!(r1[1].name, "Y0");
        assert_eq!(r1[1].contact_mode, ContactMode::NormallyOpen);
        assert_eq!(r1[2].element_type, TypeTag::Ton);
        assert_eq!(r1[2].name, "T0");
        assert_eq!(r1[2].preset_value, 3000);

        // Rung 2: LD X3, OUT C0 K5 (PV=5)
        let r2 = &prog.rungs[2].elements;
        assert_eq!(r2.len(), 2);
        assert_eq!(r2[1].element_type, TypeTag::Ctu);
        assert_eq!(r2[1].name, "C0");
        assert_eq!(r2[1].preset_value, 5);

        // Rung 3: LD T0, SET Y1
        let r3 = &prog.rungs[3].elements;
        assert_eq!(r3.len(), 2);
        assert_eq!(r3[1].element_type, TypeTag::Coil);
        assert_eq!(r3[1].name, "Y1");
        assert_eq!(r3[1].coil_mode, CoilMode::SetLatch);

        // Rung 4: LD C0, RST C0
        let r4 = &prog.rungs[4].elements;
        assert_eq!(r4.len(), 2);
        assert_eq!(r4[1].element_type, TypeTag::Coil);
        assert_eq!(r4[1].name, "C0");
        assert_eq!(r4[1].coil_mode, CoilMode::ResetUnlatch);

        // Compile to FX3U binary
        let compiled = crate::fx_compiler::compile_ladder_to_fx(&prog)
            .expect("compile parsed FX3U IL to FX3U binary");
        assert!(!compiled.bytes.is_empty());
    }

    #[test]
    fn fx3u_il_autodetect_without_program_header() {
        let raw_ldi = "LDI X0\nOUT Y0\nEND\n";
        assert!(IlParser::is_iec_il(raw_ldi));
        let prog = IlParser::parse(raw_ldi).expect("parse raw FX3U IL starting with LDI");
        assert_eq!(prog.rungs.len(), 1);
        assert_eq!(prog.rungs[0].elements[0].contact_mode, ContactMode::NormallyClosed);
        assert_eq!(prog.rungs[0].elements[1].coil_mode, CoilMode::Normal);
    }

    #[test]
    fn il_hardware_header_normalizes_legacy_fx3u_40mt_and_preserves_fx1n() {
        use crate::ladder::{FX1N_HARDWARE_NAME, FX3U_HARDWARE_NAME};

        let legacy_il = r#"
(* ==================================================================== *)
(* Mitsubishi PLC FX3U-40MT Instruction List (IL) Program               *)
(* Target Hardware: Mitsubishi PLC FX3U-40MT                            *)
(* ==================================================================== *)
PROGRAM MainProgram
    LD  X0
    OUT Y0
END
"#;
        let parsed_legacy = IlParser::parse(legacy_il).expect("parse legacy FX3U-40MT IL");
        assert_eq!(parsed_legacy.hardware, FX3U_HARDWARE_NAME);
        assert_eq!(parsed_legacy.fx_series(), FxSeries::Fx3u);

        let fx1n_il = r#"
(* ==================================================================== *)
(* Mitsubishi PLC FX1N Instruction List (IL) Program                    *)
(* Target Hardware: Mitsubishi PLC FX1N                                 *)
(* ==================================================================== *)
PROGRAM MainProgram
    LD  X0
    OUT Y0
END
"#;
        let parsed_fx1n = IlParser::parse(fx1n_il).expect("parse FX1N IL");
        assert_eq!(parsed_fx1n.hardware, FX1N_HARDWARE_NAME);
        assert_eq!(parsed_fx1n.fx_series(), FxSeries::Fx1n);

        let exported_fx1n = IlParser::export_il(&parsed_fx1n);
        assert!(exported_fx1n.contains("(* Mitsubishi PLC FX1N Instruction List (IL) Program                    *)"));
        assert!(exported_fx1n.contains("Target Hardware: Mitsubishi PLC FX1N"));

        let exported_fx3u = IlParser::export_il(&parsed_legacy);
        assert!(exported_fx3u.contains("(* Mitsubishi PLC FX3U Instruction List (IL) Program                    *)"));
        assert!(exported_fx3u.contains("Target Hardware: Mitsubishi PLC FX3U"));
    }

    #[test]
    fn il_series_parallel_nested_orb_and_anb_roundtrip() {
        // ((X0 AND (X1 OR X2)) OR (X3 AND NOT X4)) AND (X5 OR X6) -> OUT Y0
        let x1_or_x2 = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_contact(
                    11,
                    "X1",
                    "X1",
                    ContactMode::NormallyOpen,
                )],
                vec![LadderElement::new_contact(
                    12,
                    "X2",
                    "X2",
                    ContactMode::NormallyOpen,
                )],
            ],
        );
        let left_or = LadderElement::new_branch(
            13,
            vec![
                vec![
                    LadderElement::new_contact(14, "X0", "X0", ContactMode::NormallyOpen),
                    x1_or_x2,
                ],
                vec![
                    LadderElement::new_contact(15, "X3", "X3", ContactMode::NormallyOpen),
                    LadderElement::new_contact(16, "X4", "X4", ContactMode::NormallyClosed),
                ],
            ],
        );
        let right_and = LadderElement::new_branch(
            17,
            vec![
                vec![LadderElement::new_contact(
                    18,
                    "X5",
                    "X5",
                    ContactMode::NormallyOpen,
                )],
                vec![LadderElement::new_contact(
                    19,
                    "X6",
                    "X6",
                    ContactMode::NormallyOpen,
                )],
            ],
        );

        let mut prog = LadderProgram::new_empty();
        prog.io_mappings = LadderProgram::default_fx3u_io();
        prog.rungs.clear();
        prog.rungs.push(Rung::with_elements(
            0,
            vec![
                left_or,
                right_and,
                LadderElement::new_coil(20, "Y0", "Y0", CoilMode::Normal),
            ],
        ));

        let rung_il =
            IlParser::generate_rung_il(&prog.rungs[0]).expect("generate RPN IL for series-parallel");
        let lines: Vec<&str> = rung_il.lines().map(|l| l.trim()).collect();
        assert_eq!(
            lines,
            vec![
                "LD   X0",
                "LD   X1",
                "OR   X2",
                "ANB",
                "LD   X3",
                "ANI  X4",
                "ORB",
                "LD   X5",
                "OR   X6",
                "ANB",
                "OUT  Y0",
            ]
        );

        let exported = IlParser::export_il_checked(&prog).expect("export_il_checked");
        let parsed = IlParser::parse(&exported).expect("parse series-parallel ORB/ANB IL");
        assert_eq!(parsed.rungs.len(), 1);
        let elems = &parsed.rungs[0].elements;
        assert_eq!(elems.len(), 3);
        assert_eq!(elems[0].element_type, TypeTag::Branch);
        assert_eq!(elems[0].branch_paths.len(), 2);
        assert_eq!(elems[0].branch_paths[0].len(), 2);
        assert_eq!(elems[0].branch_paths[0][0].name, "X0");
        assert_eq!(elems[0].branch_paths[0][1].element_type, TypeTag::Branch);
        assert_eq!(elems[0].branch_paths[0][1].branch_paths[0][0].name, "X1");
        assert_eq!(elems[0].branch_paths[0][1].branch_paths[1][0].name, "X2");
        assert_eq!(elems[0].branch_paths[1].len(), 2);
        assert_eq!(elems[0].branch_paths[1][0].name, "X3");
        assert_eq!(elems[0].branch_paths[1][1].name, "X4");
        assert_eq!(
            elems[0].branch_paths[1][1].contact_mode,
            ContactMode::NormallyClosed
        );
        assert_eq!(elems[1].element_type, TypeTag::Branch);
        assert_eq!(elems[1].branch_paths[0][0].name, "X5");
        assert_eq!(elems[1].branch_paths[1][0].name, "X6");
        assert_eq!(elems[2].element_type, TypeTag::Coil);
        assert_eq!(elems[2].name, "Y0");

        let re_exported = IlParser::export_il_checked(&parsed).expect("re-export parsed AST");
        assert_eq!(re_exported, exported);

        let fx_orig = crate::fx_compiler::compile_ladder_to_fx(&prog)
            .expect("compile original AST to FX3U");
        let fx_parsed = crate::fx_compiler::compile_ladder_to_fx(&parsed)
            .expect("compile parsed AST to FX3U");
        assert_eq!(fx_orig.bytes, fx_parsed.bytes);
    }

    #[test]
    fn il_direct_parallel_coils_no_mps_and_nested_2_level_mps_mrd_mpp() {
        let mut prog = LadderProgram::new_empty();
        prog.io_mappings = LadderProgram::default_fx3u_io();
        prog.rungs.clear();

        // Rung 1: Direct Parallel Coils: X0 -> [OUT Y0 | SET M0 | OUT T0 K10]
        let direct_coils = LadderElement::new_branch(
            100,
            vec![
                vec![LadderElement::new_coil(101, "Y0", "Y0", CoilMode::Normal)],
                vec![LadderElement::new_coil(102, "M0", "M0", CoilMode::SetLatch)],
                vec![LadderElement::new_ton(103, "T0", "T0", 1000)],
            ],
        );
        prog.rungs.push(Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(104, "X0", "X0", ContactMode::NormallyOpen),
                direct_coils,
            ],
        ));

        // Rung 2: 2-level Nested Branched Outputs:
        // X0 -> [ X1 -> [ X4 -> OUT Y0 | X5 -> OUT Y1 ] | X2 -> OUT Y2 | X3 -> [ OUT Y3 | OUT Y4 ] ]
        let inner_branched = LadderElement::new_branch(
            200,
            vec![
                vec![
                    LadderElement::new_contact(201, "X4", "X4", ContactMode::NormallyOpen),
                    LadderElement::new_coil(202, "Y0", "Y0", CoilMode::Normal),
                ],
                vec![
                    LadderElement::new_contact(203, "X5", "X5", ContactMode::NormallyOpen),
                    LadderElement::new_coil(204, "Y1", "Y1", CoilMode::Normal),
                ],
            ],
        );
        let inner_direct_coils = LadderElement::new_branch(
            205,
            vec![
                vec![LadderElement::new_coil(206, "Y3", "Y3", CoilMode::Normal)],
                vec![LadderElement::new_coil(207, "Y4", "Y4", CoilMode::Normal)],
            ],
        );
        let outer_branch = LadderElement::new_branch(
            208,
            vec![
                vec![
                    LadderElement::new_contact(209, "X1", "X1", ContactMode::NormallyOpen),
                    inner_branched,
                ],
                vec![
                    LadderElement::new_contact(210, "X2", "X2", ContactMode::NormallyOpen),
                    LadderElement::new_coil(211, "Y2", "Y2", CoilMode::Normal),
                ],
                vec![
                    LadderElement::new_contact(212, "X3", "X3", ContactMode::NormallyOpen),
                    inner_direct_coils,
                ],
            ],
        );
        prog.rungs.push(Rung::with_elements(
            1,
            vec![
                LadderElement::new_contact(213, "X0", "X0", ContactMode::NormallyOpen),
                outer_branch,
            ],
        ));

        // Verify Rung 1: Direct Parallel Coils emit NO MPS/MRD/MPP
        let rung1_il = IlParser::generate_rung_il(&prog.rungs[0]).expect("rung 1 IL");
        assert!(!rung1_il.contains("MPS"), "Direct parallel coils must not emit MPS");
        assert!(!rung1_il.contains("MRD"), "Direct parallel coils must not emit MRD");
        assert!(!rung1_il.contains("MPP"), "Direct parallel coils must not emit MPP");
        let r1_lines: Vec<&str> = rung1_il.lines().map(|l| l.trim()).collect();
        assert_eq!(r1_lines, vec!["LD   X0", "OUT  Y0", "SET  M0", "OUT  T0 K10"]);

        // Verify Rung 2: outer MPS/MRD/MPP + inner MPS/MPP on branch 0, NO inner MPS on branch 2
        let rung2_il = IlParser::generate_rung_il(&prog.rungs[1]).expect("rung 2 IL");
        let r2_lines: Vec<&str> = rung2_il.lines().map(|l| l.trim()).collect();
        assert_eq!(
            r2_lines,
            vec![
                "LD   X0",
                "MPS",
                "AND  X1",
                "MPS",
                "AND  X4",
                "OUT  Y0",
                "MPP",
                "AND  X5",
                "OUT  Y1",
                "MRD",
                "AND  X2",
                "OUT  Y2",
                "MPP",
                "AND  X3",
                "OUT  Y3",
                "OUT  Y4",
            ]
        );
        let mps_count = r2_lines.iter().filter(|&&l| l == "MPS").count();
        let mpp_count = r2_lines.iter().filter(|&&l| l == "MPP").count();
        assert_eq!(mps_count, 2);
        assert_eq!(mps_count, mpp_count);

        // Full program round-trip and FX3U compilation check
        let exported = IlParser::export_il_checked(&prog).expect("export_il_checked");
        let parsed = IlParser::parse(&exported).expect("parse MPS/MRD/MPP + direct coils IL");
        assert_eq!(parsed.rungs.len(), 2);
        assert_eq!(parsed.rungs[0].elements.len(), 2);
        assert_eq!(parsed.rungs[0].elements[1].element_type, TypeTag::Branch);
        assert_eq!(parsed.rungs[0].elements[1].branch_paths.len(), 3);

        let re_exported = IlParser::export_il_checked(&parsed).expect("re-export parsed IL");
        assert_eq!(re_exported, exported);

        let fx_orig = crate::fx_compiler::compile_ladder_to_fx(&prog)
            .expect("compile original 2-level MPS program to FX3U");
        let fx_parsed = crate::fx_compiler::compile_ladder_to_fx(&parsed)
            .expect("compile parsed 2-level MPS program to FX3U");
        assert_eq!(fx_orig.bytes, fx_parsed.bytes);

        // Direct parallel coils without MPS/MPP parse into a 2-path Branch with 0 validation errors
        let direct_il = "LD M0\nOUT Y11\nOUT Y10\nEND\n";
        let direct_prog = IlParser::parse(direct_il).expect("parse direct parallel coils IL");
        assert_eq!(direct_prog.rungs.len(), 1);
        assert_eq!(direct_prog.rungs[0].elements.len(), 2);
        assert_eq!(direct_prog.rungs[0].elements[0].element_type, TypeTag::Contact);
        assert_eq!(direct_prog.rungs[0].elements[0].name, "M0");
        assert_eq!(direct_prog.rungs[0].elements[1].element_type, TypeTag::Branch);
        assert_eq!(direct_prog.rungs[0].elements[1].branch_paths.len(), 2);
        assert_eq!(direct_prog.rungs[0].elements[1].branch_paths[0][0].name, "Y11");
        assert_eq!(direct_prog.rungs[0].elements[1].branch_paths[1][0].name, "Y10");
        let report = crate::validator::validate_program(&direct_prog);
        assert_eq!(
            report.error_count(),
            0,
            "Expected 0 validation errors for direct parallel coils, got: {:?}",
            report.issues
        );
    }

    #[test]
    fn il_mps_stack_depth_limit_11_passes_and_12_fails() {
        fn build_nested_mps_program(depth: usize) -> LadderProgram {
            let mut next_id = 1u64;
            let mut alloc = || {
                next_id += 1;
                next_id
            };

            let mut node = LadderElement::new_coil(alloc(), "M200", "M200", CoilMode::Normal);
            for level in (0..depth).rev() {
                let c_a = format!("M{}", level * 2 + 1);
                let c_b = format!("M{}", level * 2 + 2);
                let out_b = format!("M{}", 100 + level);
                node = LadderElement::new_branch(
                    alloc(),
                    vec![
                        vec![
                            LadderElement::new_contact(
                                alloc(),
                                &c_a,
                                &c_a,
                                ContactMode::NormallyOpen,
                            ),
                            node,
                        ],
                        vec![
                            LadderElement::new_contact(
                                alloc(),
                                &c_b,
                                &c_b,
                                ContactMode::NormallyOpen,
                            ),
                            LadderElement::new_coil(alloc(), &out_b, &out_b, CoilMode::Normal),
                        ],
                    ],
                );
            }

            let mut prog = LadderProgram::new_empty();
            prog.io_mappings = LadderProgram::default_fx3u_io();
            prog.rungs.clear();
            prog.rungs.push(Rung::with_elements(
                0,
                vec![
                    LadderElement::new_contact(alloc(), "M0", "M0", ContactMode::NormallyOpen),
                    node,
                ],
            ));
            prog
        }

        // Depth 11 must succeed on export, parse, and re-export
        let prog_11 = build_nested_mps_program(FX_MAX_MPS_DEPTH);
        let il_11 = IlParser::export_il_checked(&prog_11)
            .expect("11-level nested MPS should pass export_il_checked");
        assert_eq!(
            il_11.lines().filter(|l| l.trim() == "MPS").count(),
            FX_MAX_MPS_DEPTH
        );
        assert_eq!(
            il_11.lines().filter(|l| l.trim() == "MPP").count(),
            FX_MAX_MPS_DEPTH
        );
        let parsed_11 = IlParser::parse(&il_11).expect("11-level nested MPS IL should parse");
        let re_exported_11 = IlParser::export_il_checked(&parsed_11)
            .expect("11-level parsed AST should re-export cleanly");
        assert_eq!(re_exported_11, il_11);

        // Depth 12 must fail export_il_checked mentioning 11
        let prog_12 = build_nested_mps_program(FX_MAX_MPS_DEPTH + 1);
        let export_err = IlParser::export_il_checked(&prog_12)
            .expect_err("12-level nested MPS must fail export_il_checked");
        assert!(
            export_err.contains("11"),
            "Expected 11-level FX3U hardware limit error, got: {export_err}"
        );
        // Unchecked export_il should annotate with (* ERROR: ... *) instead of panicking
        let unchecked_il_12 = IlParser::export_il(&prog_12);
        assert!(unchecked_il_12.contains("(* ERROR:"));

        // Raw IL with 12 nested MPS must fail IlParser::parse mentioning 11
        let mut raw_12 = String::from("LD X0\n");
        for _ in 0..=FX_MAX_MPS_DEPTH {
            raw_12.push_str("MPS\n");
        }
        raw_12.push_str("OUT Y0\n");
        for _ in 0..=FX_MAX_MPS_DEPTH {
            raw_12.push_str("MPP\n");
        }
        raw_12.push_str("OUT Y1\nEND\n");

        let parse_err =
            IlParser::parse(&raw_12).expect_err("12 nested MPS in raw IL must fail IlParser::parse");
        assert!(
            parse_err.contains("11"),
            "Expected 11-level FX3U hardware limit error from parser, got: {parse_err}"
        );
    }

    #[test]
    fn il_parser_rejects_unbalanced_mps_without_mpp() {
        let unbalanced = "LD X0\nMPS\nAND X1\nOUT Y0\nEND\n";
        let err = IlParser::parse(unbalanced)
            .expect_err("Unbalanced MPS without matching MPP must return Err");
        assert!(
            err.contains("MPS") && err.contains("MPP"),
            "Expected error mentioning MPS and MPP, got: {err}"
        );
    }

    fn build_gx_works2_comprehensive_program() -> LadderProgram {
        use crate::ladder::FxFuncParams;

        let mut next_id = 1u64;
        let mut alloc = || {
            next_id += 1;
            next_id
        };

        let mut prog = LadderProgram::new_empty();
        prog.hardware = FX3U_HARDWARE_NAME.to_string();
        prog.io_mappings = LadderProgram::default_fx3u_io();
        prog.rungs.clear();

        // Rung 0: Basic contacts (X0, Y0) + ORB + ANB + Direct Parallel Coils (OUT Y0, SET M0)
        let cond_left = LadderElement::new_branch(
            alloc(),
            vec![
                vec![
                    LadderElement::new_contact(alloc(), "X0", "X0", ContactMode::NormallyOpen),
                    LadderElement::new_contact(alloc(), "X1", "X1", ContactMode::NormallyClosed),
                ],
                vec![
                    LadderElement::new_contact(alloc(), "Y0", "Y0", ContactMode::NormallyOpen),
                    LadderElement::new_contact(alloc(), "X2", "X2", ContactMode::NormallyOpen),
                ],
            ],
        );
        let cond_right = LadderElement::new_branch(
            alloc(),
            vec![
                vec![LadderElement::new_contact(alloc(), "X3", "X3", ContactMode::NormallyOpen)],
                vec![LadderElement::new_contact(alloc(), "X4", "X4", ContactMode::NormallyOpen)],
            ],
        );
        let direct_coils = LadderElement::new_branch(
            alloc(),
            vec![
                vec![LadderElement::new_coil(alloc(), "Y0", "Y0", CoilMode::Normal)],
                vec![LadderElement::new_coil(alloc(), "M0", "M0", CoilMode::SetLatch)],
            ],
        );
        prog.rungs
            .push(Rung::with_elements(0, vec![cond_left, cond_right, direct_coils]));

        // Rung 1: Edge contacts (LDP, ANDF) + Extended devices (M1536, S1000, T256) + Extended Coil (OUT M1536)
        prog.rungs.push(Rung::with_elements(
            1,
            vec![
                LadderElement::new_contact(alloc(), "X0", "X0", ContactMode::RisingEdge),
                LadderElement::new_contact(alloc(), "X1", "X1", ContactMode::FallingEdge),
                LadderElement::new_contact(alloc(), "M1536", "M1536", ContactMode::NormallyOpen),
                LadderElement::new_contact(alloc(), "S1000", "S1000", ContactMode::NormallyOpen),
                LadderElement::new_contact(alloc(), "T256", "T256", ContactMode::RisingEdge),
                LadderElement::new_coil(alloc(), "M1536", "M1536", CoilMode::Normal),
            ],
        ));

        // Rung 2: Timers (T0 100ms, T200 10ms, T256 extended) & Counter (C0) via Branched MPS/MRD/MPP
        let mps_branch = LadderElement::new_branch(
            alloc(),
            vec![
                vec![
                    LadderElement::new_contact(alloc(), "X1", "X1", ContactMode::NormallyOpen),
                    LadderElement::new_ton(alloc(), "T0", "T0", 2500),
                ],
                vec![
                    LadderElement::new_contact(alloc(), "X2", "X2", ContactMode::NormallyOpen),
                    LadderElement::new_ton(alloc(), "T200", "T200", 500),
                ],
                vec![
                    LadderElement::new_contact(alloc(), "X3", "X3", ContactMode::NormallyOpen),
                    LadderElement::new_ton(alloc(), "T256", "T256", 1000),
                ],
                vec![
                    LadderElement::new_contact(alloc(), "X4", "X4", ContactMode::NormallyOpen),
                    LadderElement::new_ctu(alloc(), "C0", "C0", 12),
                ],
            ],
        );
        prog.rungs.push(Rung::with_elements(
            2,
            vec![
                LadderElement::new_contact(alloc(), "M0", "M0", ContactMode::NormallyOpen),
                mps_branch,
            ],
        ));

        // Rung 3: RST T0, RST T256, RST C0 as direct parallel outputs
        let rst_branch = LadderElement::new_branch(
            alloc(),
            vec![
                vec![LadderElement::new_coil(
                    alloc(),
                    "T0",
                    "T0",
                    CoilMode::ResetUnlatch,
                )],
                vec![LadderElement::new_coil(
                    alloc(),
                    "T256",
                    "T256",
                    CoilMode::ResetUnlatch,
                )],
                vec![LadderElement::new_coil(
                    alloc(),
                    "C0",
                    "C0",
                    CoilMode::ResetUnlatch,
                )],
            ],
        );
        prog.rungs.push(Rung::with_elements(
            3,
            vec![
                LadderElement::new_contact(alloc(), "X5", "X5", ContactMode::NormallyOpen),
                rst_branch,
            ],
        ));

        // Rung 4: 16-bit (MOV, ADD) & 32-bit (DMOV K100000 D10) Applied Instructions
        let mut mov_params = FxFuncParams::new(FxFuncOp::Mov);
        mov_params.args[0] = "K100".to_string();
        mov_params.args[1] = "D0".to_string();
        let mut mov_el = LadderElement::new_fx_func(alloc(), FxFuncOp::Mov);
        mov_el.fx_func = Some(mov_params);

        let mut add_params = FxFuncParams::new(FxFuncOp::Add);
        add_params.args[0] = "D0".to_string();
        add_params.args[1] = "K50".to_string();
        add_params.args[2] = "D2".to_string();
        let mut add_el = LadderElement::new_fx_func(alloc(), FxFuncOp::Add);
        add_el.fx_func = Some(add_params);

        let mut dmov_params = FxFuncParams::new(FxFuncOp::Dmov);
        dmov_params.args[0] = "K100000".to_string();
        dmov_params.args[1] = "D10".to_string();
        let mut dmov_el = LadderElement::new_fx_func(alloc(), FxFuncOp::Dmov);
        dmov_el.fx_func = Some(dmov_params);

        let fx_branch = LadderElement::new_branch(
            alloc(),
            vec![vec![mov_el], vec![add_el], vec![dmov_el]],
        );
        prog.rungs.push(Rung::with_elements(
            4,
            vec![
                LadderElement::new_contact(alloc(), "X6", "X6", ContactMode::NormallyOpen),
                fx_branch,
            ],
        ));

        prog
    }

    #[test]
    fn gx_works2_step_counts_match_compiled_fx_machine_code() {
        let prog = build_gx_works2_comprehensive_program();

        let (step_lines, total_steps) =
            IlParser::export_gx_works2_steps(&prog).expect("export_gx_works2_steps should succeed");
        let compiled = crate::fx_compiler::compile_ladder_to_fx(&prog)
            .expect("compile_ladder_to_fx should succeed");

        // Exact step-to-byte correspondence: 1 FX step == 2 bytes
        assert_eq!(
            total_steps * 2,
            compiled.bytes.len(),
            "Total GX Works2 steps ({}) * 2 must equal compiled FX bytes ({})",
            total_steps,
            compiled.bytes.len()
        );

        // Verify running step offsets are contiguous and end with END (step_size = 1)
        let mut running = 0usize;
        for line in &step_lines {
            assert_eq!(line.step, Some(running), "Line '{}' has wrong step offset", line.text);
            running += line.step_size;
        }
        assert_eq!(running, total_steps);
        let last = step_lines.last().expect("step_lines must not be empty");
        assert_eq!(last.text, "END");
        assert_eq!(last.step_size, 1);

        // Verify specific step sizes for key instructions
        let find_step = |needle: &str| {
            step_lines
                .iter()
                .find(|l| l.text.trim() == needle)
                .unwrap_or_else(|| panic!("missing instruction '{}' in {:?}", needle, step_lines))
                .step_size
        };
        assert_eq!(find_step("LD   X0"), 1);
        assert_eq!(find_step("LDP  X0"), 2);
        assert_eq!(find_step("ANDF X1"), 2);
        assert_eq!(find_step("AND  M1536"), 3);
        assert_eq!(find_step("AND  S1000"), 3);
        assert_eq!(find_step("ANDP T256"), 4);
        assert_eq!(find_step("OUT  M1536"), 3);
        assert_eq!(find_step("OUT  T0 K25"), 3);
        assert_eq!(find_step("OUT  T200 K50"), 3);
        assert_eq!(find_step("OUT  T256 K10"), 5);
        assert_eq!(find_step("OUT  C0 K12"), 3);
        assert_eq!(find_step("RST  T0"), 2);
        assert_eq!(find_step("RST  T256"), 3);
        assert_eq!(find_step("RST  C0"), 2);
        assert_eq!(find_step("MOV K100 D0"), 5);
        assert_eq!(find_step("ADD D0 K50 D2"), 7);
        assert_eq!(find_step("DMOV K100000 D10"), 7);
    }

    #[test]
    fn gx_works2_pure_il_and_step_numbered_roundtrip() {
        let prog = build_gx_works2_comprehensive_program();
        let orig_fx = crate::fx_compiler::compile_ladder_to_fx(&prog)
            .expect("compile original program");

        let pure_il = IlParser::export_gx_works2_il(&prog, false)
            .expect("export pure GX Works2 IL");
        let stepped_il = IlParser::export_gx_works2_il(&prog, true)
            .expect("export step-numbered GX Works2 IL");

        // Neither format should contain IEC wrapper headers or comments
        for (label, text) in [("pure", &pure_il), ("stepped", &stepped_il)] {
            assert!(!text.contains("PROGRAM"), "{} IL must not contain PROGRAM", label);
            assert!(!text.contains("VAR"), "{} IL must not contain VAR", label);
            assert!(!text.contains("(*"), "{} IL must not contain (* comments", label);
            assert!(IlParser::is_iec_il(text), "{} IL must be detected by is_iec_il", label);
        }

        // Step-numbered output must begin with "   0  LD   X0"
        assert!(
            stepped_il.starts_with("   0  LD   X0\n"),
            "Expected step-numbered IL to start with '   0  LD   X0', got:\n{}",
            stepped_il
        );

        // Parse BOTH back into LadderProgram
        let parsed_pure = IlParser::parse(&pure_il).expect("parse pure GX Works2 IL");
        let parsed_stepped = IlParser::parse(&stepped_il).expect("parse step-numbered GX Works2 IL");

        assert_eq!(parsed_pure.rungs.len(), prog.rungs.len());
        assert_eq!(parsed_stepped.rungs.len(), prog.rungs.len());

        let fx_pure = crate::fx_compiler::compile_ladder_to_fx(&parsed_pure)
            .expect("compile parsed pure GX Works2 IL");
        let fx_stepped = crate::fx_compiler::compile_ladder_to_fx(&parsed_stepped)
            .expect("compile parsed step-numbered GX Works2 IL");

        assert_eq!(fx_pure.bytes, orig_fx.bytes, "pure GX Works2 IL roundtrip bytes mismatch");
        assert_eq!(fx_stepped.bytes, orig_fx.bytes, "step-numbered GX Works2 IL roundtrip bytes mismatch");
    }

    #[test]
    fn inline_compare_ld_and_or_il_fx3u_gx_works2_roundtrip_and_validation() {
        use crate::validator::{validate_program, ValidationSeverity};

        // 1. Leading LD= D10 K1 / OUT Y12
        let il_ld = "LD= D10 K1\nOUT Y12\nEND\n";
        assert!(IlParser::is_iec_il(il_ld));
        let prog_ld = IlParser::parse(il_ld).expect("parse LD= D10 K1");
        let rep_ld = validate_program(&prog_ld);
        assert_eq!(rep_ld.error_count(), 0, "LD= rung errors: {:?}", rep_ld.issues);
        let exp_ld = IlParser::export_il(&prog_ld);
        assert!(exp_ld.contains("    LD= D10 K1\n"), "exported:\n{exp_ld}");
        let gx_ld = IlParser::export_gx_works2_il(&prog_ld, false).unwrap();
        assert_eq!(gx_ld, "LD= D10 K1\nOUT  Y12\nEND\n");
        let (_, steps_ld) = IlParser::export_gx_works2_steps(&prog_ld).unwrap();
        let fx_ld = crate::fx_compiler::compile_ladder_to_fx(&prog_ld).expect("compile LD=");
        assert_eq!(&fx_ld.bytes[0..2], &[0xD0, 0x01]);
        assert_eq!(steps_ld * 2, fx_ld.bytes.len());
        let dec_ld = crate::fx_compiler::decompile_fx_to_ladder(&fx_ld.bytes, FX3U_HARDWARE_NAME)
            .expect("decompile LD=");
        assert_eq!(
            IlParser::export_gx_works2_il(&dec_ld, false).unwrap(),
            gx_ld
        );

        // 2. Series LD M0 / AND= D10 K1 / OUT Y12
        let il_and = "LD M0\nAND= D10 K1\nOUT Y12\nEND\n";
        assert!(IlParser::is_iec_il("AND= D10 K1\n"));
        let prog_and = IlParser::parse(il_and).expect("parse AND= D10 K1");
        let rep_and = validate_program(&prog_and);
        assert_eq!(rep_and.error_count(), 0, "AND= rung errors: {:?}", rep_and.issues);
        let exp_and = IlParser::export_il(&prog_and);
        assert!(exp_and.contains("    AND= D10 K1\n"), "exported:\n{exp_and}");
        let gx_and = IlParser::export_gx_works2_il(&prog_and, false).unwrap();
        assert_eq!(gx_and, "LD   M0\nAND= D10 K1\nOUT  Y12\nEND\n");
        let (_, steps_and) = IlParser::export_gx_works2_steps(&prog_and).unwrap();
        let fx_and = crate::fx_compiler::compile_ladder_to_fx(&prog_and).expect("compile AND=");
        assert_eq!(&fx_and.bytes[2..4], &[0xE0, 0x01]);
        assert_eq!(steps_and * 2, fx_and.bytes.len());
        let dec_and = crate::fx_compiler::decompile_fx_to_ladder(&fx_and.bytes, FX3U_HARDWARE_NAME)
            .expect("decompile AND=");
        assert_eq!(
            IlParser::export_gx_works2_il(&dec_and, false).unwrap(),
            gx_and
        );

        // 3. Parallel LD M0 / OR= D10 K1 / OUT Y12 (NO ORB!)
        let il_or = "LD M0\nOR= D10 K1\nOUT Y12\nEND\n";
        assert!(IlParser::is_iec_il("OR= D10 K1\n"));
        let prog_or = IlParser::parse(il_or).expect("parse OR= D10 K1");
        let rep_or = validate_program(&prog_or);
        assert_eq!(rep_or.error_count(), 0, "OR= rung errors: {:?}", rep_or.issues);
        let exp_or = IlParser::export_il(&prog_or);
        assert!(exp_or.contains("    OR= D10 K1\n"), "exported:\n{exp_or}");
        assert!(!exp_or.contains("ORB"), "OR= must not emit ORB:\n{exp_or}");
        let gx_or = IlParser::export_gx_works2_il(&prog_or, false).unwrap();
        assert_eq!(gx_or, "LD   M0\nOR= D10 K1\nOUT  Y12\nEND\n");
        let (_, steps_or) = IlParser::export_gx_works2_steps(&prog_or).unwrap();
        let fx_or = crate::fx_compiler::compile_ladder_to_fx(&prog_or).expect("compile OR=");
        assert_eq!(&fx_or.bytes[2..4], &[0xF0, 0x01]);
        assert_eq!(steps_or * 2, fx_or.bytes.len());
        let dec_or = crate::fx_compiler::decompile_fx_to_ladder(&fx_or.bytes, FX3U_HARDWARE_NAME)
            .expect("decompile OR=");
        assert_eq!(
            IlParser::export_gx_works2_il(&dec_or, false).unwrap(),
            gx_or
        );

        // 4. All 6 operators (=, >, <, <>, <=, >=) in LD / AND / OR + parallel block LD> D0 K5 + AND X1 + ORB -> OUT Y0
        let all_ops_il = r#"
LD= D0 K1
AND> D1 K2
OR< D2 K3
OUT Y0
LD<> D3 K4
AND<= D4 K5
OR>= D5 K6
OUT Y1
LD M0
LD> D0 K5
AND X1
ORB
OUT Y2
END
"#;
        let prog_all = IlParser::parse(all_ops_il).expect("parse all 6 inline compare ops");
        assert_eq!(prog_all.rungs.len(), 3);
        let rep_all = validate_program(&prog_all);
        assert_eq!(rep_all.error_count(), 0, "all ops errors: {:?}", rep_all.issues);
        let gx_all = IlParser::export_gx_works2_il(&prog_all, false).unwrap();
        let gx_lines: Vec<&str> = gx_all.lines().collect();
        assert_eq!(
            gx_lines,
            vec![
                "LD= D0 K1",
                "AND> D1 K2",
                "OR< D2 K3",
                "OUT  Y0",
                "LD<> D3 K4",
                "AND<= D4 K5",
                "OR>= D5 K6",
                "OUT  Y1",
                "LD   M0",
                "LD> D0 K5",
                "AND  X1",
                "ORB",
                "OUT  Y2",
                "END",
            ]
        );
        let (_, steps_all) = IlParser::export_gx_works2_steps(&prog_all).unwrap();
        let fx_all = crate::fx_compiler::compile_ladder_to_fx(&prog_all).expect("compile all ops");
        assert_eq!(steps_all * 2, fx_all.bytes.len());

        let reparsed_all = IlParser::parse(&gx_all).expect("reparse all ops GX IL");
        let fx_reparsed =
            crate::fx_compiler::compile_ladder_to_fx(&reparsed_all).expect("compile reparsed");
        assert_eq!(fx_reparsed.bytes, fx_all.bytes);

        let dec_all = crate::fx_compiler::decompile_fx_to_ladder(&fx_all.bytes, FX3U_HARDWARE_NAME)
            .expect("decompile all ops");
        assert_eq!(
            IlParser::export_gx_works2_il(&dec_all, false).unwrap(),
            gx_all
        );

        // 5. Validator check: a rung with ONLY LD= D10 K1 (no coil) triggers R02
        let no_coil = IlParser::parse("LD= D10 K1\nEND\n").expect("parse LD= without coil");
        let rep_no_coil = validate_program(&no_coil);
        assert!(
            rep_no_coil
                .issues
                .iter()
                .any(|i| i.rule_id == "R02" && i.severity == ValidationSeverity::Error),
            "Expected R02 Error for rung with only LD= D10 K1, got: {:?}",
            rep_no_coil.issues
        );
    }

    #[test]
    fn il_io_config_comment_export_and_roundtrip() {
        let build_prog = |in_cnt: usize, out_cnt: usize| -> LadderProgram {
            let mut prog = LadderProgram::new_empty();
            for i in 0..in_cnt {
                let addr = format!("X{:o}", i);
                prog.io_mappings.push(IOPortMapping {
                    plc_address: addr.clone(),
                    iec_address: addr.clone(),
                    symbol: format!("IN_{}", i),
                    hw_pin: "-".to_string(),
                    description: "Input".to_string(),
                    is_input: true,
                });
            }
            for i in 0..out_cnt {
                let addr = format!("Y{:o}", i);
                prog.io_mappings.push(IOPortMapping {
                    plc_address: addr.clone(),
                    iec_address: addr.clone(),
                    symbol: format!("OUT_{}", i),
                    hw_pin: "-".to_string(),
                    description: "Output".to_string(),
                    is_input: false,
                });
            }
            prog.io_config_counts = Some((in_cnt, out_cnt));
            prog
        };

        for (in_cnt, out_cnt) in [(8usize, 8usize), (14, 10), (0, 4), (0, 0)] {
            let prog = build_prog(in_cnt, out_cnt);
            let il = IlParser::export_il(&prog);
            let expected_marker = format!("I/O Config: {} In / {} Out", in_cnt, out_cnt);
            assert!(
                il.contains(&expected_marker),
                "export_il should contain '{}', got:\n{}",
                expected_marker,
                il
            );
            let il_checked = IlParser::export_il_checked(&prog).expect("export_il_checked");
            assert!(il_checked.contains(&expected_marker));

            let parsed = IlParser::parse(&il).expect("parse exported IL");
            assert_eq!(parsed.io_config_counts, Some((in_cnt, out_cnt)));
            assert_eq!(
                parsed.io_mappings.iter().filter(|m| m.is_input).count(),
                in_cnt
            );
            assert_eq!(
                parsed.io_mappings.iter().filter(|m| !m.is_input).count(),
                out_cnt
            );
        }

        // Legacy IL without I/O Config comment keeps io_config_counts == None
        let legacy_il = "\
PROGRAM LegacyProg
VAR
    START_PB AT X0 : BOOL;
    MOTOR AT Y0 : BOOL;
END_VAR
LD X0
OUT Y0
END
";
        let legacy_parsed = IlParser::parse(legacy_il).expect("parse legacy IL");
        assert_eq!(legacy_parsed.io_config_counts, None);
    }
}

