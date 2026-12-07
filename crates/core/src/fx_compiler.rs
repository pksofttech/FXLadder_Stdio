//! Pure Rust compiler and decompiler for the standard Mitsubishi FX1N / FX3U
//! Ladder instruction set.
//!
//! Supported devices:
//! - `X0..X177` (FX1N) / `X0..X377` (FX3U) (octal inputs)
//! - `Y0..Y177` (FX1N) / `Y0..Y377` (FX3U) (octal outputs)
//! - `M0..M1535` (FX1N) / `M0..M7679` (FX3U) (internal relays)
//! - `M8000..M8255` (special relays, e.g. `M8013`)
//! - `S0..S999` (FX1N) / `S0..S4095` (FX3U) (state relays for SFC/STL)
//! - `T0..T255` (FX1N) / `T0..T511` (FX3U) (100 ms / 10 ms / retentive timers)
//! - `C0..C255` (16-bit & 32-bit counters)
//! - `D0..D7999`, `D8000..D8255` (data registers for Applied Instructions)
//! - `P0..P127` (FX1N) / `P0..P4095` (FX3U) (jump/call pointers)
//!
//! Supported instructions:
//! - Contacts: `LD`, `LDI`, `AND`, `ANI`, `OR`, `ORI`, `LDP`, `LDF`, `ANDP`, `ANDF`, `ORP`, `ORF`
//! - Branching: `ORB`, `ANB`, `MPS`, `MRD`, `MPP`
//! - Outputs: `OUT Y/M/S/T/C`, `SET Y/M/S`, `RST Y/M/S/T/C`, `END`

use crate::fx_protocol::FX_MAX_PROGRAM_BYTES;
use crate::ladder::{
    CoilMode, ContactMode, FxSeries, GlobalSymbolTable, LadderElement, LadderProgram, Rung,
    TypeTag, FX3U_HARDWARE_NAME,
};

/// Maximum nested `MPS` stack depth supported by Mitsubishi FX3U hardware.
pub const FX_MAX_MPS_DEPTH: usize = 11;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxCompiledProgram {
    pub bytes: Vec<u8>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FxDevice {
    X(u16),
    Y(u16),
    T(u16),
    C(u16),
    M(u16),
    S(u16),
}

fn is_octal_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| matches!(b, b'0'..=b'7'))
}

fn is_decimal_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn parse_fx_device(raw: &str, series: FxSeries) -> Result<FxDevice, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty device address".to_string());
    }
    let upper = trimmed.to_ascii_uppercase();
    let sn = series.short_name();

    if let Some(num) = upper.strip_prefix('X') {
        if !is_octal_digits(num) {
            return Err(format!(
                "invalid octal input address '{}' ({} inputs use octal numbering: X0..X{:o})",
                raw,
                sn,
                series.max_x_index()
            ));
        }
        let idx = u16::from_str_radix(num, 8).map_err(|_| {
            format!(
                "invalid octal input address '{}' ({} inputs use octal numbering: X0..X{:o})",
                raw,
                sn,
                series.max_x_index()
            )
        })?;
        return Ok(FxDevice::X(idx));
    }
    if let Some(num) = upper.strip_prefix('Y') {
        if !is_octal_digits(num) {
            return Err(format!(
                "invalid octal output address '{}' ({} outputs use octal numbering: Y0..Y{:o})",
                raw,
                sn,
                series.max_y_index()
            ));
        }
        let idx = u16::from_str_radix(num, 8).map_err(|_| {
            format!(
                "invalid octal output address '{}' ({} outputs use octal numbering: Y0..Y{:o})",
                raw,
                sn,
                series.max_y_index()
            )
        })?;
        return Ok(FxDevice::Y(idx));
    }
    if let Some(num) = upper.strip_prefix('T') {
        if !is_decimal_digits(num) {
            return Err(format!("invalid timer address '{}'", raw));
        }
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid timer address '{}'", raw))?;
        return Ok(FxDevice::T(idx));
    }
    if let Some(num) = upper.strip_prefix('C') {
        if !is_decimal_digits(num) {
            return Err(format!("invalid counter address '{}'", raw));
        }
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid counter address '{}'", raw))?;
        return Ok(FxDevice::C(idx));
    }
    if let Some(num) = upper.strip_prefix('M') {
        if !is_decimal_digits(num) {
            return Err(format!("invalid relay address '{}'", raw));
        }
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid relay address '{}'", raw))?;
        return Ok(FxDevice::M(idx));
    }
    if let Some(num) = upper.strip_prefix('S') {
        if !is_decimal_digits(num) {
            return Err(format!("invalid state relay address '{}'", raw));
        }
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid state relay address '{}'", raw))?;
        return Ok(FxDevice::S(idx));
    }

    Err(format!(
        "address '{}' is not a supported Mitsubishi {} device",
        raw, sn
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContactEncoding {
    /// Standard 2-byte FX machine code: `[lo, op_prefix | base_hi]`.
    Standard(u8, u8),
    /// Extended FX3U 6-byte machine code: `[0xCC, 0x10, op_prefix, dev_kind, idx_lo, idx_hi]`.
    Extended(u8, u16),
}

/// Return the standard 2-byte or extended 6-byte encoding for any FX1N / FX3U contact device.
fn contact_device_encoding(
    dev: FxDevice,
    raw: &str,
    series: FxSeries,
) -> Result<ContactEncoding, String> {
    match dev {
        FxDevice::S(idx) if idx <= series.max_s_index() => {
            if idx <= 999 {
                Ok(ContactEncoding::Standard((idx & 0xFF) as u8, (idx >> 8) as u8))
            } else {
                Ok(ContactEncoding::Extended(0x01, idx))
            }
        }
        FxDevice::X(idx) if idx <= series.max_x_index() => {
            Ok(ContactEncoding::Standard(idx as u8, 0x04))
        }
        FxDevice::Y(idx) if idx <= series.max_y_index() => {
            Ok(ContactEncoding::Standard(idx as u8, 0x05))
        }
        FxDevice::T(idx) if idx <= series.max_t_index() => {
            if idx <= 255 {
                Ok(ContactEncoding::Standard(idx as u8, 0x06))
            } else {
                Ok(ContactEncoding::Extended(0x06, idx))
            }
        }
        FxDevice::M(idx) if idx <= series.max_m_index() => {
            if idx <= 1535 {
                Ok(ContactEncoding::Standard(
                    (idx & 0xFF) as u8,
                    0x08 + ((idx >> 8) as u8),
                ))
            } else {
                Ok(ContactEncoding::Extended(0x08, idx))
            }
        }
        FxDevice::M(idx) if (8000..=8255).contains(&idx) => {
            Ok(ContactEncoding::Standard((idx - 8000) as u8, 0x0F))
        }
        FxDevice::C(idx) if idx <= series.max_c_index() => {
            Ok(ContactEncoding::Standard(idx as u8, 0x0E))
        }
        _ => Err(format!(
            "contact device '{}' is out of {} range (X0..X{:o}, Y0..Y{:o}, M0..M{}, M8000..M8255, S0..S{}, T0..T{}, C0..C{})",
            raw,
            series.short_name(),
            series.max_x_index(),
            series.max_y_index(),
            series.max_m_index(),
            series.max_s_index(),
            series.max_t_index(),
            series.max_c_index(),
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContactOp {
    Ld,
    And,
    Or,
}

fn emit_contact(
    bytes: &mut Vec<u8>,
    elem: &LadderElement,
    op: ContactOp,
    rung_num: usize,
    series: FxSeries,
) -> Result<(), String> {
    let is_nc = match elem.contact_mode {
        ContactMode::NormallyOpen => false,
        ContactMode::NormallyClosed => true,
        ContactMode::RisingEdge => {
            bytes.extend_from_slice(&0x10CAu16.to_le_bytes());
            false
        }
        ContactMode::FallingEdge => {
            bytes.extend_from_slice(&0x10CBu16.to_le_bytes());
            false
        }
    };
    let dev =
        parse_fx_device(&elem.name, series).map_err(|e| format!("Rung {}: {}", rung_num, e))?;
    let encoding = contact_device_encoding(dev, &elem.name, series)
        .map_err(|e| format!("Rung {}: {}", rung_num, e))?;
    let prefix = match (op, is_nc) {
        (ContactOp::Ld, false) => 0x20,
        (ContactOp::Ld, true) => 0x30,
        (ContactOp::And, false) => 0x40,
        (ContactOp::And, true) => 0x50,
        (ContactOp::Or, false) => 0x60,
        (ContactOp::Or, true) => 0x70,
    };
    match encoding {
        ContactEncoding::Standard(lo, base_hi) => {
            bytes.extend_from_slice(&[lo, prefix | base_hi]);
        }
        ContactEncoding::Extended(dev_kind, idx) => {
            let [idx_lo, idx_hi] = idx.to_le_bytes();
            bytes.extend_from_slice(&[0xCC, 0x10, prefix, dev_kind, idx_lo, idx_hi]);
        }
    }
    Ok(())
}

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

fn compile_elements(
    elements: &[&LadderElement],
    has_ld: &mut bool,
    bytes: &mut Vec<u8>,
    warnings: &mut Vec<String>,
    rung_num: usize,
    series: FxSeries,
    mps_depth: usize,
    mps_balance: &mut isize,
) -> Result<(), String> {
    let sn = series.short_name();
    for &elem in elements {
        match elem.element_type {
            TypeTag::Comment | TypeTag::Wire => continue,

            TypeTag::Contact => {
                let op = if !*has_ld { ContactOp::Ld } else { ContactOp::And };
                emit_contact(bytes, elem, op, rung_num, series)?;
                *has_ld = true;
            }

            TypeTag::Branch => {
                let active_paths: Vec<Vec<&LadderElement>> = elem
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
                    .any(|path| path.iter().any(|e| is_output_element(e)));

                if output_branch {
                    if !*has_ld {
                        return Err(format!(
                            "Rung {}: parallel output branch requires a leading contact (LD/LDI)",
                            rung_num
                        ));
                    }
                    if active_paths.len() == 1 {
                        let mut path_has_ld = true;
                        compile_elements(
                            &active_paths[0],
                            &mut path_has_ld,
                            bytes,
                            warnings,
                            rung_num,
                            series,
                            mps_depth,
                            mps_balance,
                        )?;
                    } else {
                        let all_direct_outputs = active_paths
                            .iter()
                            .all(|path| path.iter().all(|e| is_direct_output_element(e)));
                        if all_direct_outputs {
                            for path in &active_paths {
                                let mut path_has_ld = true;
                                compile_elements(
                                    path,
                                    &mut path_has_ld,
                                    bytes,
                                    warnings,
                                    rung_num,
                                    series,
                                    mps_depth,
                                    mps_balance,
                                )?;
                            }
                        } else {
                            if mps_depth >= FX_MAX_MPS_DEPTH {
                                return Err(format!(
                                    "Rung {}: nested MPS depth ({}) exceeds FX3U hardware limit of {}",
                                    rung_num,
                                    mps_depth + 1,
                                    FX_MAX_MPS_DEPTH
                                ));
                            }
                            let last_idx = active_paths.len() - 1;
                            for (p_idx, path) in active_paths.iter().enumerate() {
                                let child_depth = if p_idx == 0 {
                                    bytes.extend_from_slice(&[0xFA, 0xFF]); // MPS
                                    *mps_balance += 1;
                                    mps_depth + 1
                                } else if p_idx < last_idx {
                                    bytes.extend_from_slice(&[0xFB, 0xFF]); // MRD
                                    mps_depth + 1
                                } else {
                                    bytes.extend_from_slice(&[0xFC, 0xFF]); // MPP
                                    *mps_balance -= 1;
                                    mps_depth
                                };
                                let mut path_has_ld = true;
                                compile_elements(
                                    path,
                                    &mut path_has_ld,
                                    bytes,
                                    warnings,
                                    rung_num,
                                    series,
                                    child_depth,
                                    mps_balance,
                                )?;
                            }
                        }
                    }
                } else {
                    let had_preceding_ld = *has_ld;
                    // Path 0 starts a fresh LD/LDI block
                    let mut p0_ld = false;
                    compile_elements(
                        &active_paths[0],
                        &mut p0_ld,
                        bytes,
                        warnings,
                        rung_num,
                        series,
                        mps_depth,
                        mps_balance,
                    )?;

                    for path in &active_paths[1..] {
                        if path.len() == 1 && path[0].element_type == TypeTag::Contact {
                            emit_contact(bytes, path[0], ContactOp::Or, rung_num, series)?;
                        } else if path.len() == 1 && path[0].is_inline_compare() {
                            emit_inline_compare(bytes, path[0], ContactOp::Or, rung_num, series)?;
                        } else {
                            let mut pn_ld = false;
                            compile_elements(
                                path,
                                &mut pn_ld,
                                bytes,
                                warnings,
                                rung_num,
                                series,
                                mps_depth,
                                mps_balance,
                            )?;
                            bytes.extend_from_slice(&[0xF9, 0xFF]); // ORB
                        }
                    }

                    if had_preceding_ld {
                        bytes.extend_from_slice(&[0xF8, 0xFF]); // ANB
                    }
                    *has_ld = true;
                }
            }

            TypeTag::Coil => {
                if !*has_ld {
                    return Err(format!(
                        "Rung {}: output coil '{}' requires a leading contact (LD/LDI)",
                        rung_num, elem.name
                    ));
                }
                let dev = parse_fx_device(&elem.name, series)
                    .map_err(|e| format!("Rung {}: {}", rung_num, e))?;

                let op_nibble = match elem.coil_mode {
                    CoilMode::Normal => 0xC0u8,
                    CoilMode::SetLatch => 0xD0u8,
                    CoilMode::ResetUnlatch => 0xE0u8,
                };

                match (elem.coil_mode, dev) {
                    (_, FxDevice::Y(idx)) if idx <= series.max_y_index() => {
                        bytes.extend_from_slice(&[idx as u8, op_nibble | 0x05]);
                    }
                    (_, FxDevice::M(idx)) if idx <= series.max_m_index() => {
                        if idx <= 1535 {
                            bytes.extend_from_slice(&[
                                (idx & 0xFF) as u8,
                                op_nibble + 0x08 + ((idx >> 8) as u8),
                            ]);
                        } else {
                            let [idx_lo, idx_hi] = idx.to_le_bytes();
                            bytes.extend_from_slice(&[0xCC, 0x10, op_nibble, 0x08, idx_lo, idx_hi]);
                        }
                    }
                    (_, FxDevice::M(idx)) if (8000..=8255).contains(&idx) => {
                        bytes.extend_from_slice(&[(idx - 8000) as u8, op_nibble | 0x0F]);
                    }
                    (_, FxDevice::S(idx)) if idx <= series.max_s_index() => {
                        if idx <= 999 {
                            bytes.extend_from_slice(&[
                                (idx & 0xFF) as u8,
                                op_nibble + ((idx >> 8) as u8),
                            ]);
                        } else {
                            let [idx_lo, idx_hi] = idx.to_le_bytes();
                            bytes.extend_from_slice(&[0xCC, 0x10, op_nibble, 0x01, idx_lo, idx_hi]);
                        }
                    }
                    (CoilMode::ResetUnlatch, FxDevice::T(idx)) if idx <= series.max_t_index() => {
                        if idx <= 255 {
                            bytes.extend_from_slice(&[0x0C, 0x00, idx as u8, 0x86]);
                        } else {
                            let [idx_lo, idx_hi] = idx.to_le_bytes();
                            bytes.extend_from_slice(&[0xCC, 0x10, 0xE0, 0x06, idx_lo, idx_hi]);
                        }
                    }
                    (CoilMode::ResetUnlatch, FxDevice::C(idx)) if idx <= series.max_c_index() => {
                        bytes.extend_from_slice(&[0x0C, 0x00, idx as u8, 0x8E]);
                    }
                    _ => {
                        return Err(format!(
                            "Rung {}: coil '{}' ({:?}) is not supported on {} (supported: OUT/SET/RST Y0..Y{:o}, M0..M{}, M8000..M8255, S0..S{}, RST T0..T{} & C0..C{})",
                            rung_num,
                            elem.name,
                            elem.coil_mode,
                            sn,
                            series.max_y_index(),
                            series.max_m_index(),
                            series.max_s_index(),
                            series.max_t_index(),
                            series.max_c_index(),
                        ));
                    }
                }
            }

            TypeTag::Ton => {
                if !*has_ld {
                    return Err(format!(
                        "Rung {}: timer '{}' requires a leading contact (LD/LDI)",
                        rung_num, elem.name
                    ));
                }
                let dev = parse_fx_device(&elem.name, series)
                    .map_err(|e| format!("Rung {}: {}", rung_num, e))?;
                let idx = match dev {
                    FxDevice::T(idx) if idx <= series.max_t_index() => idx,
                    _ => {
                        return Err(format!(
                            "Rung {}: timer '{}' out of {} range (supported: T0..T{})",
                            rung_num,
                            elem.name,
                            sn,
                            series.max_t_index()
                        ));
                    }
                };
                if elem.preset_value <= 0 {
                    return Err(format!(
                        "Rung {}: TON T{} preset_value ({} ms) must be > 0",
                        rung_num, idx, elem.preset_value
                    ));
                }
                let tick_ms: i32 = if (200..=245).contains(&idx) { 10 } else { 100 };
                if elem.preset_value % tick_ms != 0 {
                    warnings.push(format!(
                        "Rung {}: TON T{} preset {} ms is not a multiple of {} ms; FX timers use {} ms K-tick resolution.",
                        rung_num, idx, elem.preset_value, tick_ms, tick_ms
                    ));
                }
                let k = (elem.preset_value / tick_ms).clamp(1, 32767) as u16;
                if idx <= 255 {
                    bytes.extend_from_slice(&[
                        idx as u8,
                        0x06,
                        (k & 0xFF) as u8,
                        0x80,
                        ((k >> 8) & 0xFF) as u8,
                        0x80,
                    ]);
                } else {
                    let [idx_lo, idx_hi] = idx.to_le_bytes();
                    bytes.extend_from_slice(&[
                        0xCC,
                        0x10,
                        0x06,
                        0x06,
                        idx_lo,
                        idx_hi,
                        (k & 0xFF) as u8,
                        0x80,
                        ((k >> 8) & 0xFF) as u8,
                        0x80,
                    ]);
                }
            }

            TypeTag::Ctu => {
                if !*has_ld {
                    return Err(format!(
                        "Rung {}: counter '{}' requires a leading contact (LD/LDI)",
                        rung_num, elem.name
                    ));
                }
                let dev = parse_fx_device(&elem.name, series)
                    .map_err(|e| format!("Rung {}: {}", rung_num, e))?;
                let idx = match dev {
                    FxDevice::C(idx) if idx <= series.max_c_index() => idx as u8,
                    _ => {
                        return Err(format!(
                            "Rung {}: counter '{}' out of {} range (supported: C0..C{})",
                            rung_num,
                            elem.name,
                            sn,
                            series.max_c_index()
                        ));
                    }
                };
                if !(1..=32767).contains(&elem.preset_value) {
                    return Err(format!(
                        "Rung {}: CTU C{} preset_value ({}) must be in 1..=32767",
                        rung_num, idx, elem.preset_value
                    ));
                }
                let k = elem.preset_value as u16;
                bytes.extend_from_slice(&[
                    idx,
                    0x0E,
                    (k & 0xFF) as u8,
                    0x80,
                    ((k >> 8) & 0xFF) as u8,
                    0x80,
                ]);
            }

            TypeTag::FxFunc => {
                if elem.is_inline_compare() {
                    let mode = if !*has_ld {
                        ContactOp::Ld
                    } else {
                        ContactOp::And
                    };
                    emit_inline_compare(bytes, elem, mode, rung_num, series)?;
                    *has_ld = true;
                } else {
                    if !*has_ld {
                        return Err(format!(
                            "Rung {}: {} Applied Instruction '{}' requires a leading contact (LD/LDI)",
                            rung_num, sn, elem.symbol
                        ));
                    }
                    emit_fx_func(bytes, elem, rung_num, series)?;
                }
            }

            other => {
                return Err(format!(
                    "Rung {}: element '{}' ({}) is not supported by the {} compiler",
                    rung_num,
                    elem.name,
                    other.display_name(),
                    sn
                ));
            }
        }
    }

    Ok(())
}

fn fx_func_op_to_word(op: crate::ladder::FxFuncOp) -> u16 {
    use crate::ladder::FxFuncOp;
    let fnc: u16 = match op {
        FxFuncOp::Cj => 0,
        FxFuncOp::Call => 1,
        FxFuncOp::Sret => 2,
        FxFuncOp::Fend => 6,
        FxFuncOp::For => 8,
        FxFuncOp::Next => 9,
        FxFuncOp::Cmp | FxFuncOp::Dcmp => 10,
        FxFuncOp::Zcp => 11,
        FxFuncOp::Mov | FxFuncOp::Dmov | FxFuncOp::Movp => 12,
        FxFuncOp::Bmov => 15,
        FxFuncOp::Fmov => 16,
        FxFuncOp::Xch => 17,
        FxFuncOp::Bcd => 18,
        FxFuncOp::Bin => 19,
        FxFuncOp::Add | FxFuncOp::Dadd => 20,
        FxFuncOp::Sub | FxFuncOp::Dsub => 21,
        FxFuncOp::Mul | FxFuncOp::Dmul => 22,
        FxFuncOp::Div | FxFuncOp::Ddiv => 23,
        FxFuncOp::Inc | FxFuncOp::Incp | FxFuncOp::Dinc => 24,
        FxFuncOp::Dec | FxFuncOp::Decp | FxFuncOp::Ddec => 25,
        FxFuncOp::Wand => 26,
        FxFuncOp::Wor => 27,
        FxFuncOp::Wxor => 28,
        FxFuncOp::Neg => 29,
        FxFuncOp::Ror => 30,
        FxFuncOp::Rol => 31,
        FxFuncOp::Sftr => 34,
        FxFuncOp::Sftl => 35,
        FxFuncOp::Sfwr => 38,
        FxFuncOp::Sfrd => 39,
        FxFuncOp::Zrst => 40,
        FxFuncOp::Deco => 41,
        FxFuncOp::Enco => 42,
        FxFuncOp::Plsy => 57,
        FxFuncOp::Pwm => 58,
        FxFuncOp::Plsr => 59,
        FxFuncOp::Alt | FxFuncOp::Altp => 66,
        FxFuncOp::From => 78,
        FxFuncOp::To => 79,
        FxFuncOp::Rs => 80,
        FxFuncOp::Swap => 147,
        FxFuncOp::Zrn => 156,
        FxFuncOp::Drvi => 158,
        FxFuncOp::Drva => 159,
        FxFuncOp::Trd => 166,
        FxFuncOp::Twr => 167,
        FxFuncOp::Pls => 216,
        FxFuncOp::Plf => 217,
        FxFuncOp::Mc => 218,
        FxFuncOp::Mcr => 219,
        FxFuncOp::Stl => 220,
        FxFuncOp::Ret => 221,
        FxFuncOp::CmpEq => 224,
        FxFuncOp::CmpGt => 225,
        FxFuncOp::CmpLt => 226,
        FxFuncOp::CmpNe => 228,
        FxFuncOp::CmpLe => 229,
        FxFuncOp::CmpGe => 230,
        FxFuncOp::Ivck => 270,
        FxFuncOp::Ivdr => 271,
        FxFuncOp::Ivrd => 272,
        FxFuncOp::Ivwr => 273,
        FxFuncOp::Adprw => 276,
    };
    let mut word = 0x0010u16 + (fnc * 2);
    if op.is_32bit() {
        word |= 0x0001;
    }
    if op.is_pulse() {
        word |= 0x1000;
    }
    word
}

fn fx_func_word_to_op(word: u16) -> Option<crate::ladder::FxFuncOp> {
    use crate::ladder::FxFuncOp;
    for op in FxFuncOp::ALL {
        if fx_func_op_to_word(op) == word {
            return Some(op);
        }
    }
    None
}

fn encode_fx_func_operand(
    raw: &str,
    allow_32bit_const: bool,
    bytes: &mut Vec<u8>,
    rung_num: usize,
    series: FxSeries,
) -> Result<(), String> {
    let sn = series.short_name();
    let u = raw.trim().to_ascii_uppercase();
    if u.is_empty() {
        return Err(format!("Rung {}: empty {} operand", rung_num, sn));
    }
    // Decimal constant K<n> or plain integer literal
    if let Some(rest) = u.strip_prefix('K') {
        if allow_32bit_const {
            let v = rest.parse::<i32>().map_err(|_| {
                format!("Rung {}: invalid 32-bit constant '{}'", rung_num, raw.trim())
            })? as u32;
            let b = v.to_le_bytes();
            bytes.extend_from_slice(&[b[0], 0x80, b[1], 0x80, b[2], 0x80, b[3], 0x80]);
            return Ok(());
        } else {
            let v = rest.parse::<i32>().map_err(|_| {
                format!("Rung {}: invalid 16-bit constant '{}'", rung_num, raw.trim())
            })? as i16 as u16;
            let b = v.to_le_bytes();
            bytes.extend_from_slice(&[b[0], 0x80, b[1], 0x80]);
            return Ok(());
        }
    }
    // Hex constant H<hex> / 0x<hex> / 16#<hex>
    if let Some(rest) = u
        .strip_prefix('H')
        .or_else(|| u.strip_prefix("0X"))
        .or_else(|| u.strip_prefix("16#"))
    {
        if allow_32bit_const {
            let v = u32::from_str_radix(rest, 16).map_err(|_| {
                format!("Rung {}: invalid 32-bit hex constant '{}'", rung_num, raw.trim())
            })?;
            let b = v.to_le_bytes();
            bytes.extend_from_slice(&[b[0], 0x82, b[1], 0x82, b[2], 0x82, b[3], 0x82]);
            return Ok(());
        } else {
            let v = u32::from_str_radix(rest, 16).map_err(|_| {
                format!("Rung {}: invalid 16-bit hex constant '{}'", rung_num, raw.trim())
            })? as u16;
            let b = v.to_le_bytes();
            bytes.extend_from_slice(&[b[0], 0x82, b[1], 0x82]);
            return Ok(());
        }
    }
    if let Ok(v_i32) = u.parse::<i32>() {
        if allow_32bit_const {
            let b = (v_i32 as u32).to_le_bytes();
            bytes.extend_from_slice(&[b[0], 0x80, b[1], 0x80, b[2], 0x80, b[3], 0x80]);
        } else {
            let b = (v_i32 as i16 as u16).to_le_bytes();
            bytes.extend_from_slice(&[b[0], 0x80, b[1], 0x80]);
        }
        return Ok(());
    }

    // Device operands: X/Y (octal), D/M/T/C/S/P (decimal)
    let mut chars = u.chars();
    let pfx = chars.next().unwrap();
    let rest = chars.as_str();
    let (tag, idx): (u8, u16) = match pfx {
        'X' => {
            if !is_octal_digits(rest) {
                return Err(format!("Rung {}: invalid octal input '{}'", rung_num, raw.trim()));
            }
            let v = u16::from_str_radix(rest, 8).map_err(|_| {
                format!("Rung {}: invalid octal input '{}'", rung_num, raw.trim())
            })?;
            if v > series.max_x_index() {
                return Err(format!(
                    "Rung {}: input '{}' out of {} range (X0..X{:o})",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_x_index()
                ));
            }
            (0x84, v)
        }
        'Y' => {
            if !is_octal_digits(rest) {
                return Err(format!("Rung {}: invalid octal output '{}'", rung_num, raw.trim()));
            }
            let v = u16::from_str_radix(rest, 8).map_err(|_| {
                format!("Rung {}: invalid octal output '{}'", rung_num, raw.trim())
            })?;
            if v > series.max_y_index() {
                return Err(format!(
                    "Rung {}: output '{}' out of {} range (Y0..Y{:o})",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_y_index()
                ));
            }
            (0x85, v)
        }
        'D' => {
            if !is_decimal_digits(rest) {
                return Err(format!("Rung {}: invalid data register '{}'", rung_num, raw.trim()));
            }
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid data register '{}'", rung_num, raw.trim())
            })?;
            if (8000..=series.max_special_d_index()).contains(&v) {
                let byte_off: u16 = (v - 8000) * 2;
                let b = byte_off.to_le_bytes();
                bytes.extend_from_slice(&[b[0], 0x86, b[1], 0x80]);
                return Ok(());
            } else if v <= series.max_d_index() {
                let byte_off: u16 = v * 2;
                let tag1: u8 = if v >= 1000 { 0x88 } else { 0x86 };
                let b = byte_off.to_le_bytes();
                bytes.extend_from_slice(&[b[0], 0x86, b[1], tag1]);
                return Ok(());
            } else {
                return Err(format!(
                    "Rung {}: data register '{}' out of {} range (D0..D{}, D8000..D{})",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_d_index(),
                    series.max_special_d_index()
                ));
            }
        }
        'T' => {
            if !is_decimal_digits(rest) {
                return Err(format!("Rung {}: invalid timer '{}'", rung_num, raw.trim()));
            }
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid timer '{}'", rung_num, raw.trim())
            })?;
            if v > series.max_t_index() {
                return Err(format!(
                    "Rung {}: timer '{}' out of {} range (T0..T{})",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_t_index()
                ));
            }
            (0x87, v)
        }
        'M' => {
            if !is_decimal_digits(rest) {
                return Err(format!("Rung {}: invalid relay '{}'", rung_num, raw.trim()));
            }
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid relay '{}'", rung_num, raw.trim())
            })?;
            if !(v <= series.max_m_index() || (8000..=8255).contains(&v)) {
                return Err(format!(
                    "Rung {}: relay '{}' out of {} range (M0..M{}, M8000..M8255)",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_m_index()
                ));
            }
            (0x88, v)
        }
        'C' => {
            if !is_decimal_digits(rest) {
                return Err(format!("Rung {}: invalid counter '{}'", rung_num, raw.trim()));
            }
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid counter '{}'", rung_num, raw.trim())
            })?;
            if v > series.max_c_index() {
                return Err(format!(
                    "Rung {}: counter '{}' out of {} range (C0..C{})",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_c_index()
                ));
            }
            (0x8E, v)
        }
        'S' => {
            if !is_decimal_digits(rest) {
                return Err(format!("Rung {}: invalid state relay '{}'", rung_num, raw.trim()));
            }
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid state relay '{}'", rung_num, raw.trim())
            })?;
            if v > series.max_s_index() {
                return Err(format!(
                    "Rung {}: state relay '{}' out of {} range (S0..S{})",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_s_index()
                ));
            }
            (0x81, v)
        }
        'P' => {
            if !is_decimal_digits(rest) {
                return Err(format!("Rung {}: invalid pointer '{}'", rung_num, raw.trim()));
            }
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid pointer '{}'", rung_num, raw.trim())
            })?;
            if v > series.max_p_index() {
                return Err(format!(
                    "Rung {}: pointer '{}' out of {} range (P0..P{})",
                    rung_num,
                    raw.trim(),
                    sn,
                    series.max_p_index()
                ));
            }
            (0x89, v)
        }
        _ => {
            return Err(format!(
                "Rung {}: unsupported {} operand '{}'",
                rung_num,
                sn,
                raw.trim()
            ));
        }
    };
    let b = idx.to_le_bytes();
    bytes.extend_from_slice(&[b[0], tag, b[1], tag]);
    Ok(())
}

fn decode_fx_func_operand(
    bytes: &[u8],
    offset: usize,
    allow_32bit_const: bool,
) -> Result<(String, usize), String> {
    if offset + 4 > bytes.len() {
        return Err(format!("Truncated FX3U operand at byte offset {}", offset));
    }
    let b0 = bytes[offset];
    let tag0 = bytes[offset + 1];
    let b1 = bytes[offset + 2];
    let tag1 = bytes[offset + 3];
    if tag0 == 0x86 {
        let val = u16::from_le_bytes([b0, b1]);
        return match tag1 {
            0x80 => {
                if val % 2 == 0 && (val / 2) <= 511 {
                    Ok((format!("D{}", 8000 + val / 2), 4))
                } else {
                    Err(format!(
                        "Invalid FX3U special data register offset 0x{:04X} at offset {}",
                        val, offset
                    ))
                }
            }
            0x86 | 0x88 => Ok((format!("D{}", val / 2), 4)),
            _ => Err(format!(
                "Mismatched FX3U operand tags 0x{:02X}/0x{:02X} at offset {}",
                tag0, tag1, offset
            )),
        };
    }
    if tag0 != tag1 {
        return Err(format!(
            "Mismatched FX3U operand tags 0x{:02X}/0x{:02X} at offset {}",
            tag0, tag1, offset
        ));
    }
    if allow_32bit_const && (tag0 == 0x80 || tag0 == 0x82) {
        if offset + 8 > bytes.len() {
            return Err(format!("Truncated 32-bit FX3U operand at offset {}", offset));
        }
        let b2 = bytes[offset + 4];
        let tag2 = bytes[offset + 5];
        let b3 = bytes[offset + 6];
        let tag3 = bytes[offset + 7];
        if tag2 != tag0 || tag3 != tag0 {
            return Err(format!(
                "Invalid 32-bit FX3U constant tag at offset {}",
                offset
            ));
        }
        let v = u32::from_le_bytes([b0, b1, b2, b3]);
        let s = if tag0 == 0x80 {
            format!("K{}", v as i32)
        } else {
            format!("H{:X}", v)
        };
        return Ok((s, 8));
    }

    let val = u16::from_le_bytes([b0, b1]);
    let s = match tag0 {
        0x80 => format!("K{}", val as i16),
        0x81 => format!("S{}", val),
        0x82 => format!("H{:X}", val),
        0x84 => format!("X{:o}", val),
        0x85 => format!("Y{:o}", val),
        0x86 => format!("D{}", val),
        0x87 => format!("T{}", val),
        0x88 => format!("M{}", val),
        0x89 => format!("P{}", val),
        0x8E => format!("C{}", val),
        _ => {
            return Err(format!(
                "Unknown FX3U operand tag 0x{:02X} at offset {}",
                tag0, offset
            ));
        }
    };
    Ok((s, 4))
}

fn inline_compare_op_to_word(op: crate::ladder::FxFuncOp, mode: ContactOp) -> Option<u16> {
    use crate::ladder::FxFuncOp;
    let base_fnc: u16 = match op {
        FxFuncOp::CmpEq => 224,
        FxFuncOp::CmpGt => 225,
        FxFuncOp::CmpLt => 226,
        FxFuncOp::CmpNe => 228,
        FxFuncOp::CmpLe => 229,
        FxFuncOp::CmpGe => 230,
        _ => return None,
    };
    let offset: u16 = match mode {
        ContactOp::Ld => 0,
        ContactOp::And => 8,
        ContactOp::Or => 16,
    };
    Some(0x0010u16 + (base_fnc + offset) * 2)
}

fn inline_compare_word_to_op(word: u16) -> Option<(crate::ladder::FxFuncOp, ContactOp)> {
    use crate::ladder::FxFuncOp;
    match word {
        0x01D0 => Some((FxFuncOp::CmpEq, ContactOp::Ld)),
        0x01D2 => Some((FxFuncOp::CmpGt, ContactOp::Ld)),
        0x01D4 => Some((FxFuncOp::CmpLt, ContactOp::Ld)),
        0x01D8 => Some((FxFuncOp::CmpNe, ContactOp::Ld)),
        0x01DA => Some((FxFuncOp::CmpLe, ContactOp::Ld)),
        0x01DC => Some((FxFuncOp::CmpGe, ContactOp::Ld)),
        0x01E0 => Some((FxFuncOp::CmpEq, ContactOp::And)),
        0x01E2 => Some((FxFuncOp::CmpGt, ContactOp::And)),
        0x01E4 => Some((FxFuncOp::CmpLt, ContactOp::And)),
        0x01E8 => Some((FxFuncOp::CmpNe, ContactOp::And)),
        0x01EA => Some((FxFuncOp::CmpLe, ContactOp::And)),
        0x01EC => Some((FxFuncOp::CmpGe, ContactOp::And)),
        0x01F0 => Some((FxFuncOp::CmpEq, ContactOp::Or)),
        0x01F2 => Some((FxFuncOp::CmpGt, ContactOp::Or)),
        0x01F4 => Some((FxFuncOp::CmpLt, ContactOp::Or)),
        0x01F8 => Some((FxFuncOp::CmpNe, ContactOp::Or)),
        0x01FA => Some((FxFuncOp::CmpLe, ContactOp::Or)),
        0x01FC => Some((FxFuncOp::CmpGe, ContactOp::Or)),
        _ => None,
    }
}

fn emit_inline_compare(
    bytes: &mut Vec<u8>,
    elem: &LadderElement,
    mode: ContactOp,
    rung_num: usize,
    series: FxSeries,
) -> Result<(), String> {
    let Some(ref fx) = elem.fx_func else {
        return Err(format!(
            "Rung {}: {} Inline Compare '{}' missing fx_func parameters",
            rung_num,
            series.short_name(),
            elem.symbol
        ));
    };
    if !series.supports_fx_func(fx.op) {
        return Err(format!(
            "Rung {}: {} is only supported on Mitsubishi FX3U (active target is {})",
            rung_num,
            fx.op.mnemonic(),
            series.short_name()
        ));
    }
    let Some(op_word) = inline_compare_op_to_word(fx.op, mode) else {
        return Err(format!(
            "Rung {}: '{}' is not an inline compare instruction",
            rung_num,
            fx.op.mnemonic()
        ));
    };
    bytes.extend_from_slice(&op_word.to_le_bytes());
    for arg in fx.active_args() {
        encode_fx_func_operand(arg, false, bytes, rung_num, series)?;
    }
    Ok(())
}

fn emit_fx_func(
    bytes: &mut Vec<u8>,
    elem: &LadderElement,
    rung_num: usize,
    series: FxSeries,
) -> Result<(), String> {
    let Some(ref fx) = elem.fx_func else {
        return Err(format!(
            "Rung {}: {} Applied Instruction '{}' missing fx_func parameters",
            rung_num,
            series.short_name(),
            elem.symbol
        ));
    };
    if !series.supports_fx_func(fx.op) {
        return Err(format!(
            "Rung {}: {} is only supported on Mitsubishi FX3U (active target is {})",
            rung_num,
            fx.op.mnemonic(),
            series.short_name()
        ));
    }
    let op_word = fx_func_op_to_word(fx.op);
    bytes.extend_from_slice(&op_word.to_le_bytes());
    for (idx, arg) in fx.active_args().iter().enumerate() {
        let is_32bit_const = fx.op.is_32bit() && (idx == 0 || (idx == 1 && fx.op.arity() >= 3));
        encode_fx_func_operand(arg, is_32bit_const, bytes, rung_num, series)?;
    }
    Ok(())
}

/// Compile a [`LadderProgram`] into Mitsubishi FX1N / FX3U machine code bytes.
pub fn compile_ladder_to_fx(program: &LadderProgram) -> Result<FxCompiledProgram, String> {
    let series = program.fx_series();
    let mut bytes = Vec::new();
    let mut warnings = Vec::new();

    for (rung_idx, rung) in program.rungs.iter().enumerate() {
        let active_elements: Vec<&LadderElement> = rung
            .elements
            .iter()
            .filter(|e| !matches!(e.element_type, TypeTag::Comment | TypeTag::Wire))
            .collect();

        if active_elements.is_empty() {
            continue;
        }

        let mut has_ld = false;
        let mut mps_balance: isize = 0;
        compile_elements(
            &active_elements,
            &mut has_ld,
            &mut bytes,
            &mut warnings,
            rung_idx + 1,
            series,
            0,
            &mut mps_balance,
        )?;
        if mps_balance != 0 {
            return Err(format!(
                "Rung {}: unbalanced MPS/MPP stack (balance = {})",
                rung_idx + 1,
                mps_balance
            ));
        }
    }

    // Append END instruction (0F 00)
    bytes.extend_from_slice(&[0x0F, 0x00]);

    if bytes.len() > FX_MAX_PROGRAM_BYTES {
        return Err(format!(
            "Compiled FX program size ({} bytes) exceeds maximum {} bytes",
            bytes.len(),
            FX_MAX_PROGRAM_BYTES
        ));
    }

    Ok(FxCompiledProgram { bytes, warnings })
}

/// Decode a standard 2-byte contact device from `(lo, base_hi)` into its canonical FX address string.
fn decode_contact_device_name(lo: u8, base_hi: u8) -> Option<String> {
    match base_hi {
        0x00..=0x03 => {
            let idx = (u16::from(base_hi) << 8) | u16::from(lo);
            if idx <= 999 {
                Some(format!("S{}", idx))
            } else {
                None
            }
        }
        0x04 => Some(format!("X{:o}", lo)),
        0x05 => Some(format!("Y{:o}", lo)),
        0x06 => Some(format!("T{}", lo)),
        0x08..=0x0D => {
            let idx = (u16::from(base_hi - 0x08) << 8) | u16::from(lo);
            Some(format!("M{}", idx))
        }
        0x0E => Some(format!("C{}", lo)),
        0x0F => Some(format!("M{}", 8000u16 + u16::from(lo))),
        _ => None,
    }
}

/// Decompile Mitsubishi FX1N / FX3U machine code bytes into a [`LadderProgram`].
pub fn decompile_fx_to_ladder(bytes: &[u8], hardware: &str) -> Result<LadderProgram, String> {
    if bytes.is_empty() {
        return Err("FX program byte slice is empty".to_string());
    }
    if bytes.len() % 2 != 0 {
        return Err(format!(
            "FX program length ({} bytes) must be even",
            bytes.len()
        ));
    }

    struct MpsFrame {
        paths: Vec<Vec<LadderElement>>,
        sub_stack: Vec<Vec<LadderElement>>,
        in_mpp: bool,
        path_has_output: bool,
    }

    let mut rungs: Vec<Rung> = Vec::new();
    let mut stack: Vec<Vec<LadderElement>> = Vec::new();
    let mut mps_stack: Vec<MpsFrame> = Vec::new();
    let mut rung_has_output = false;
    let mut next_id: u64 = 1;
    let mut found_end = false;
    let mut i = 0usize;

    let mut alloc_id = || -> u64 {
        let id = next_id;
        next_id += 1;
        id
    };

    let collapse_top_mps = |stack: &mut Vec<Vec<LadderElement>>,
                            mps_stack: &mut Vec<MpsFrame>,
                            alloc_id: &mut dyn FnMut() -> u64| {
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
            let branch = LadderElement::new_branch(alloc_id(), frame.paths);
            if let Some(parent) = mps_stack.last_mut() {
                if let Some(sub) = parent.sub_stack.last_mut() {
                    sub.push(branch);
                } else if let Some(path) = parent.paths.last_mut() {
                    path.push(branch);
                }
                if had_output {
                    parent.path_has_output = true;
                }
            } else if let Some(top) = stack.last_mut() {
                top.push(branch);
            } else {
                stack.push(vec![branch]);
            }
        }
    };

    let flush_rung = |rungs: &mut Vec<Rung>,
                      stack: &mut Vec<Vec<LadderElement>>,
                      mps_stack: &mut Vec<MpsFrame>,
                      rung_has_output: &mut bool,
                      alloc_id: &mut dyn FnMut() -> u64|
     -> Result<(), String> {
        if mps_stack.iter().any(|f| !f.in_mpp) {
            return Err(
                "Unbalanced MPS stack: missing matching MPP before end of rung/program".to_string(),
            );
        }
        while !mps_stack.is_empty() {
            collapse_top_mps(stack, mps_stack, alloc_id);
        }
        if !stack.is_empty() {
            let mut elems = Vec::new();
            for mut block in stack.drain(..) {
                elems.append(&mut block);
            }
            if !elems.is_empty() {
                let rung_id = rungs.len();
                rungs.push(Rung::with_elements(rung_id, elems));
            }
        }
        *rung_has_output = false;
        Ok(())
    };

    let push_to_target = |target: &mut Vec<LadderElement>,
                          elem: LadderElement,
                          is_direct_output: bool,
                          alloc_id: &mut dyn FnMut() -> u64| {
        if is_direct_output {
            if target
                .last()
                .is_some_and(|e| e.element_type == TypeTag::Branch && is_direct_output_element(e))
            {
                target.last_mut().unwrap().branch_paths.push(vec![elem]);
            } else if target.last().is_some_and(is_single_direct_output) {
                let prev = target.pop().unwrap();
                target.push(LadderElement::new_branch(
                    alloc_id(),
                    vec![vec![prev], vec![elem]],
                ));
            } else {
                target.push(elem);
            }
        } else {
            target.push(elem);
        }
    };

    let push_to_active = |elem: LadderElement,
                          is_output: bool,
                          is_direct_output: bool,
                          stack: &mut Vec<Vec<LadderElement>>,
                          mps_stack: &mut Vec<MpsFrame>,
                          rung_has_output: &mut bool,
                          alloc_id: &mut dyn FnMut() -> u64|
     -> Result<(), ()> {
        if let Some(frame) = mps_stack.last_mut() {
            if let Some(sub) = frame.sub_stack.last_mut() {
                push_to_target(sub, elem, is_direct_output, alloc_id);
            } else if let Some(last) = frame.paths.last_mut() {
                push_to_target(last, elem, is_direct_output, alloc_id);
            } else {
                return Err(());
            }
            if is_output {
                frame.path_has_output = true;
                *rung_has_output = true;
            }
            return Ok(());
        }
        if let Some(top) = stack.last_mut() {
            push_to_target(top, elem, is_direct_output, alloc_id);
            if is_output {
                *rung_has_output = true;
            }
            Ok(())
        } else {
            Err(())
        }
    };

    let apply_or_contact = |target: &mut Vec<LadderElement>,
                            contact: LadderElement,
                            alloc_id: &mut dyn FnMut() -> u64|
     -> Result<(), ()> {
        if target.is_empty() {
            return Err(());
        }
        if target.len() == 1 && target[0].element_type == TypeTag::Branch {
            target[0].branch_paths.push(vec![contact]);
        } else {
            let prev = std::mem::take(target);
            target.push(LadderElement::new_branch(
                alloc_id(),
                vec![prev, vec![contact]],
            ));
        }
        Ok(())
    };

    let push_contact_op = |hi_nibble: u8,
                           name: &str,
                           offset: usize,
                           pending_edge: &mut Option<ContactMode>,
                           rungs: &mut Vec<Rung>,
                           stack: &mut Vec<Vec<LadderElement>>,
                           mps_stack: &mut Vec<MpsFrame>,
                           rung_has_output: &mut bool,
                           alloc_id: &mut dyn FnMut() -> u64|
     -> Result<(), String> {
        let mode = if let Some(edge_mode) = pending_edge.take() {
            edge_mode
        } else if matches!(hi_nibble, 0x30 | 0x50 | 0x70) {
            ContactMode::NormallyClosed
        } else {
            ContactMode::NormallyOpen
        };
        let contact = LadderElement::new_contact(alloc_id(), name, name, mode);
        match hi_nibble {
            0x20 | 0x30 => {
                // LD / LDI
                let rung_finished = if mps_stack.is_empty() {
                    *rung_has_output
                } else {
                    mps_stack.iter().all(|f| f.in_mpp)
                        && mps_stack.last().is_some_and(|f| f.path_has_output)
                };
                if rung_finished {
                    flush_rung(rungs, stack, mps_stack, rung_has_output, alloc_id)?;
                }
                if let Some(frame) = mps_stack.last_mut() {
                    frame.sub_stack.push(vec![contact]);
                } else {
                    stack.push(vec![contact]);
                }
                Ok(())
            }
            0x40 | 0x50 => {
                // AND / ANI
                push_to_active(
                    contact,
                    false,
                    false,
                    stack,
                    mps_stack,
                    rung_has_output,
                    alloc_id,
                )
                .map_err(|_| {
                    format!(
                        "AND/ANI {} at byte offset {} without preceding LD instruction",
                        name, offset
                    )
                })
            }
            0x60 | 0x70 => {
                // OR / ORI
                let or_res = if let Some(frame) = mps_stack.last_mut() {
                    if let Some(sub) = frame.sub_stack.last_mut() {
                        apply_or_contact(sub, contact, alloc_id)
                    } else if let Some(path) = frame.paths.last_mut() {
                        apply_or_contact(path, contact, alloc_id)
                    } else {
                        Err(())
                    }
                } else if let Some(top) = stack.last_mut() {
                    apply_or_contact(top, contact, alloc_id)
                } else {
                    Err(())
                };
                or_res.map_err(|_| {
                    format!(
                        "OR/ORI {} at byte offset {} without preceding contact",
                        name, offset
                    )
                })
            }
            _ => unreachable!(),
        }
    };

    let mut pending_edge: Option<ContactMode> = None;

    while i + 1 < bytes.len() {
        let lo = bytes[i];
        let hi = bytes[i + 1];

        // Rising / Falling Edge Contact prefix (0x10CA = LDP/ANDP/ORP, 0x10CB = LDF/ANDF/ORF)
        let word = u16::from_le_bytes([lo, hi]);
        if word == 0x10CA {
            pending_edge = Some(ContactMode::RisingEdge);
            i += 2;
            continue;
        }
        if word == 0x10CB {
            pending_edge = Some(ContactMode::FallingEdge);
            i += 2;
            continue;
        }

        // Extended FX3U contact/coil/timer prefix (0x10CC + op_byte + dev_kind + idx_u16 [+ K])
        if word == 0x10CC {
            if i + 6 > bytes.len() {
                return Err(format!(
                    "Truncated extended FX3U instruction at byte offset {}",
                    i
                ));
            }
            let op_byte = bytes[i + 2];
            let dev_kind = bytes[i + 3];
            let idx = u16::from_le_bytes([bytes[i + 4], bytes[i + 5]]);
            let name = match dev_kind {
                0x01 if idx <= 4095 => format!("S{}", idx),
                0x06 if idx <= 511 => format!("T{}", idx),
                0x08 if idx <= 7679 => format!("M{}", idx),
                _ => {
                    return Err(format!(
                        "Invalid extended FX3U device (kind 0x{:02X}, idx {}) at byte offset {}",
                        dev_kind, idx, i
                    ));
                }
            };
            match op_byte {
                0x20 | 0x30 | 0x40 | 0x50 | 0x60 | 0x70 => {
                    push_contact_op(
                        op_byte,
                        &name,
                        i,
                        &mut pending_edge,
                        &mut rungs,
                        &mut stack,
                        &mut mps_stack,
                        &mut rung_has_output,
                        &mut alloc_id,
                    )?;
                    i += 6;
                    continue;
                }
                0xC0 | 0xD0 | 0xE0 => {
                    if dev_kind == 0x06 && op_byte != 0xE0 {
                        return Err(format!(
                            "Invalid extended FX3U timer coil opcode 0x{:02X} at byte offset {}",
                            op_byte, i
                        ));
                    }
                    let coil_mode = match op_byte {
                        0xC0 => CoilMode::Normal,
                        0xD0 => CoilMode::SetLatch,
                        0xE0 => CoilMode::ResetUnlatch,
                        _ => unreachable!(),
                    };
                    let coil = LadderElement::new_coil(alloc_id(), &name, &name, coil_mode);
                    push_to_active(
                        coil,
                        true,
                        true,
                        &mut stack,
                        &mut mps_stack,
                        &mut rung_has_output,
                        &mut alloc_id,
                    )
                    .map_err(|_| {
                        format!(
                            "Coil {} at byte offset {} without preceding LD instruction",
                            name, i
                        )
                    })?;
                    i += 6;
                    continue;
                }
                0x06 if dev_kind == 0x06 => {
                    if i + 10 > bytes.len() {
                        return Err(format!(
                            "Truncated extended OUT {} instruction at byte offset {}",
                            name, i
                        ));
                    }
                    if bytes[i + 7] != 0x80 || bytes[i + 9] != 0x80 {
                        return Err(format!(
                            "Unexpected K-constant tag bytes for extended OUT {} at byte offset {}: {:02X} {:02X}",
                            name,
                            i,
                            bytes[i + 7],
                            bytes[i + 9]
                        ));
                    }
                    let k = u16::from_le_bytes([bytes[i + 6], bytes[i + 8]]);
                    let ton = LadderElement::new_ton(alloc_id(), &name, &name, i32::from(k) * 100);
                    push_to_active(
                        ton,
                        true,
                        true,
                        &mut stack,
                        &mut mps_stack,
                        &mut rung_has_output,
                        &mut alloc_id,
                    )
                    .map_err(|_| {
                        format!(
                            "OUT {} at byte offset {} without preceding LD instruction",
                            name, i
                        )
                    })?;
                    i += 10;
                    continue;
                }
                _ => {
                    return Err(format!(
                        "Unknown extended FX3U opcode 0x{:02X} at byte offset {}",
                        op_byte, i
                    ));
                }
            }
        }

        // END (0F 00)
        if lo == 0x0F && hi == 0x00 {
            flush_rung(
                &mut rungs,
                &mut stack,
                &mut mps_stack,
                &mut rung_has_output,
                &mut alloc_id,
            )?;
            found_end = true;
            break;
        }

        // Inline Contact Compare Instructions (LD=/AND=/OR= etc., FNC 224..246)
        if let Some((fx_op, cmp_mode)) = inline_compare_word_to_op(word) {
            let mut cur = i + 2;
            let mut args = [
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ];
            for idx in 0..fx_op.arity() {
                let (arg_str, consumed) = decode_fx_func_operand(bytes, cur, false)?;
                args[idx] = arg_str;
                cur += consumed;
            }
            let params = crate::ladder::FxFuncParams { op: fx_op, args };
            let dest = params.primary_dest().to_string();
            let el = LadderElement {
                id: alloc_id(),
                element_type: TypeTag::FxFunc,
                name: dest.clone(),
                symbol: fx_op.mnemonic().to_string(),
                target_reg: dest,
                fx_func: Some(params),
                ..Default::default()
            };
            match cmp_mode {
                ContactOp::Ld => {
                    let rung_finished = if mps_stack.is_empty() {
                        rung_has_output
                    } else {
                        mps_stack.iter().all(|f| f.in_mpp)
                            && mps_stack.last().is_some_and(|f| f.path_has_output)
                    };
                    if rung_finished {
                        flush_rung(
                            &mut rungs,
                            &mut stack,
                            &mut mps_stack,
                            &mut rung_has_output,
                            &mut alloc_id,
                        )?;
                    }
                    if let Some(frame) = mps_stack.last_mut() {
                        frame.sub_stack.push(vec![el]);
                    } else {
                        stack.push(vec![el]);
                    }
                }
                ContactOp::And => {
                    push_to_active(
                        el,
                        false,
                        false,
                        &mut stack,
                        &mut mps_stack,
                        &mut rung_has_output,
                        &mut alloc_id,
                    )
                    .map_err(|_| {
                        format!(
                            "FX3U inline compare {} at byte offset {} without preceding LD instruction",
                            fx_op.mnemonic(),
                            i
                        )
                    })?;
                }
                ContactOp::Or => {
                    let or_res = if let Some(frame) = mps_stack.last_mut() {
                        if let Some(sub) = frame.sub_stack.last_mut() {
                            apply_or_contact(sub, el, &mut alloc_id)
                        } else if let Some(path) = frame.paths.last_mut() {
                            apply_or_contact(path, el, &mut alloc_id)
                        } else {
                            Err(())
                        }
                    } else if let Some(top) = stack.last_mut() {
                        apply_or_contact(top, el, &mut alloc_id)
                    } else {
                        Err(())
                    };
                    or_res.map_err(|_| {
                        format!(
                            "FX3U inline compare {} at byte offset {} without preceding contact",
                            fx_op.mnemonic(),
                            i
                        )
                    })?;
                }
            }
            i = cur;
            continue;
        }

        // FX3U Applied Instructions (FNC: 0x0024..0x0238 or pulse 0x1024..0x1060)
        if let Some(fx_op) = fx_func_word_to_op(u16::from_le_bytes([lo, hi])) {
            let mut cur = i + 2;
            let mut args = [
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ];
            for idx in 0..fx_op.arity() {
                let is_32bit_const =
                    fx_op.is_32bit() && (idx == 0 || (idx == 1 && fx_op.arity() >= 3));
                let (arg_str, consumed) = decode_fx_func_operand(bytes, cur, is_32bit_const)?;
                args[idx] = arg_str;
                cur += consumed;
            }
            let params = crate::ladder::FxFuncParams { op: fx_op, args };
            let dest = params.primary_dest().to_string();
            let el = LadderElement {
                id: alloc_id(),
                element_type: TypeTag::FxFunc,
                name: dest.clone(),
                symbol: fx_op.mnemonic().to_string(),
                target_reg: dest,
                fx_func: Some(params),
                ..Default::default()
            };
            let is_direct_output = !fx_op.is_inline_compare();
            push_to_active(
                el,
                true,
                is_direct_output,
                &mut stack,
                &mut mps_stack,
                &mut rung_has_output,
                &mut alloc_id,
            )
            .map_err(|_| {
                format!(
                    "FX3U {} at byte offset {} without preceding LD instruction",
                    fx_op.mnemonic(),
                    i
                )
            })?;
            i = cur;
            continue;
        }

        // ANB (F8 FF)
        if lo == 0xF8 && hi == 0xFF {
            if let Some(frame) = mps_stack.last_mut() {
                if frame.sub_stack.len() >= 2 {
                    let mut right = frame.sub_stack.pop().unwrap();
                    frame.sub_stack.last_mut().unwrap().append(&mut right);
                } else if frame.sub_stack.len() == 1 {
                    let mut right = frame.sub_stack.pop().unwrap();
                    if let Some(path) = frame.paths.last_mut() {
                        path.append(&mut right);
                    } else {
                        return Err(format!("ANB at byte offset {} requires two stacked blocks", i));
                    }
                } else {
                    return Err(format!("ANB at byte offset {} requires two stacked blocks", i));
                }
            } else {
                if stack.len() < 2 {
                    return Err(format!("ANB at byte offset {} requires two stacked blocks", i));
                }
                let mut right = stack.pop().unwrap();
                let left = stack.last_mut().unwrap();
                left.append(&mut right);
            }
            i += 2;
            continue;
        }

        // ORB (F9 FF)
        if lo == 0xF9 && hi == 0xFF {
            let target_stack = if let Some(frame) = mps_stack.last_mut() {
                &mut frame.sub_stack
            } else {
                &mut stack
            };
            if target_stack.len() < 2 {
                return Err(format!("ORB at byte offset {} requires two stacked blocks", i));
            }
            let right = target_stack.pop().unwrap();
            let mut left = target_stack.pop().unwrap();
            if left.len() == 1 && left[0].element_type == TypeTag::Branch {
                left[0].branch_paths.push(right);
                target_stack.push(left);
            } else {
                target_stack.push(vec![LadderElement::new_branch(
                    alloc_id(),
                    vec![left, right],
                )]);
            }
            i += 2;
            continue;
        }

        // MPS (FA FF)
        if lo == 0xFA && hi == 0xFF {
            if stack.is_empty() {
                return Err(format!(
                    "MPS at byte offset {} without preceding LD instruction",
                    i
                ));
            }
            let active_mps_depth = mps_stack.iter().filter(|f| !f.in_mpp).count();
            if active_mps_depth >= FX_MAX_MPS_DEPTH {
                return Err(format!(
                    "MPS at byte offset {} exceeds FX3U hardware stack depth limit of {}",
                    i, FX_MAX_MPS_DEPTH
                ));
            }
            mps_stack.push(MpsFrame {
                paths: vec![Vec::new()],
                sub_stack: Vec::new(),
                in_mpp: false,
                path_has_output: false,
            });
            i += 2;
            continue;
        }

        // MRD (FB FF)
        if lo == 0xFB && hi == 0xFF {
            while mps_stack.last().is_some_and(|f| f.in_mpp) {
                collapse_top_mps(&mut stack, &mut mps_stack, &mut alloc_id);
            }
            match mps_stack.last_mut() {
                Some(frame) => {
                    frame.paths.push(Vec::new());
                    frame.path_has_output = false;
                }
                None => {
                    return Err(format!("MRD at byte offset {} without preceding MPS", i));
                }
            }
            i += 2;
            continue;
        }

        // MPP (FC FF)
        if lo == 0xFC && hi == 0xFF {
            while mps_stack.last().is_some_and(|f| f.in_mpp) {
                collapse_top_mps(&mut stack, &mut mps_stack, &mut alloc_id);
            }
            match mps_stack.last_mut() {
                Some(frame) => {
                    frame.in_mpp = true;
                    frame.path_has_output = false;
                    frame.paths.push(Vec::new());
                }
                None => {
                    return Err(format!("MPP at byte offset {} without preceding MPS", i));
                }
            }
            i += 2;
            continue;
        }

        // RST T/C (0C 00 [idx] [0x86 | 0x8E])
        if lo == 0x0C && hi == 0x00 {
            if i + 3 < bytes.len() && matches!(bytes[i + 3], 0x86 | 0x8E) {
                let idx = bytes[i + 2];
                let name = if bytes[i + 3] == 0x86 {
                    format!("T{}", idx)
                } else {
                    format!("C{}", idx)
                };
                let coil = LadderElement::new_coil(alloc_id(), &name, &name, CoilMode::ResetUnlatch);
                push_to_active(
                    coil,
                    true,
                    true,
                    &mut stack,
                    &mut mps_stack,
                    &mut rung_has_output,
                    &mut alloc_id,
                )
                .map_err(|_| {
                    format!(
                        "RST {} at byte offset {} without preceding LD instruction",
                        name, i
                    )
                })?;
                i += 4;
                continue;
            } else {
                return Err(format!(
                    "Malformed RST T/C instruction at byte offset {}",
                    i
                ));
            }
        }

        // Contact opcodes: hi high nibble 0x20..=0x70
        let hi_nibble = hi & 0xF0;
        let base_hi = hi & 0x0F;
        if matches!(hi_nibble, 0x20 | 0x30 | 0x40 | 0x50 | 0x60 | 0x70) {
            if let Some(name) = decode_contact_device_name(lo, base_hi) {
                push_contact_op(
                    hi_nibble,
                    &name,
                    i,
                    &mut pending_edge,
                    &mut rungs,
                    &mut stack,
                    &mut mps_stack,
                    &mut rung_has_output,
                    &mut alloc_id,
                )?;
                i += 2;
                continue;
            }
        }

        // Output coils: OUT (0xC_), SET (0xD_), RST (0xE_) for S0..S999 (0x00..0x03), Y0..Y377 (0x05), M0..M1535 (0x08..0x0D), and M8000..M8255 (0x0F)
        if matches!(hi_nibble, 0xC0 | 0xD0 | 0xE0) {
            let coil_mode = match hi_nibble {
                0xC0 => CoilMode::Normal,
                0xD0 => CoilMode::SetLatch,
                0xE0 => CoilMode::ResetUnlatch,
                _ => unreachable!(),
            };
            let target_name = match base_hi {
                0x00..=0x03 => {
                    let idx = (u16::from(base_hi) << 8) | u16::from(lo);
                    if idx <= 999 {
                        Some(format!("S{}", idx))
                    } else {
                        None
                    }
                }
                0x05 => Some(format!("Y{:o}", lo)),
                0x08..=0x0D => {
                    let idx = (u16::from(base_hi - 0x08) << 8) | u16::from(lo);
                    Some(format!("M{}", idx))
                }
                0x0F => Some(format!("M{}", 8000u16 + u16::from(lo))),
                _ => None,
            };
            if let Some(name) = target_name {
                let coil = LadderElement::new_coil(alloc_id(), &name, &name, coil_mode);
                push_to_active(
                    coil,
                    true,
                    true,
                    &mut stack,
                    &mut mps_stack,
                    &mut rung_has_output,
                    &mut alloc_id,
                )
                .map_err(|_| {
                    format!(
                        "Coil {} at byte offset {} without preceding LD instruction",
                        name, i
                    )
                })?;
                i += 2;
                continue;
            }
        }

        // OUT T<n> K<val>: [idx, 0x06, lo, 0x80, hi, 0x80]
        if hi == 0x06 {
            if i + 6 > bytes.len() {
                return Err(format!(
                    "Truncated OUT T{} instruction at byte offset {}",
                    lo, i
                ));
            }
            if bytes[i + 3] != 0x80 || bytes[i + 5] != 0x80 {
                return Err(format!(
                    "Unexpected K-constant tag bytes for OUT T{} at byte offset {}: {:02X} {:02X}",
                    lo,
                    i,
                    bytes[i + 3],
                    bytes[i + 5]
                ));
            }
            let k = u16::from_le_bytes([bytes[i + 2], bytes[i + 4]]);
            let tick_ms: i32 = if (200..=245).contains(&lo) { 10 } else { 100 };
            let name = format!("T{}", lo);
            let ton = LadderElement::new_ton(alloc_id(), &name, &name, i32::from(k) * tick_ms);
            push_to_active(
                ton,
                true,
                true,
                &mut stack,
                &mut mps_stack,
                &mut rung_has_output,
                &mut alloc_id,
            )
            .map_err(|_| {
                format!(
                    "OUT {} at byte offset {} without preceding LD instruction",
                    name, i
                )
            })?;
            i += 6;
            continue;
        }

        // OUT C<n> K<val>: [idx, 0x0E, lo, 0x80, hi, 0x80]
        if hi == 0x0E {
            if i + 6 > bytes.len() {
                return Err(format!(
                    "Truncated OUT C{} instruction at byte offset {}",
                    lo, i
                ));
            }
            if bytes[i + 3] != 0x80 || bytes[i + 5] != 0x80 {
                return Err(format!(
                    "Unexpected K-constant tag bytes for OUT C{} at byte offset {}: {:02X} {:02X}",
                    lo,
                    i,
                    bytes[i + 3],
                    bytes[i + 5]
                ));
            }
            let k = u16::from_le_bytes([bytes[i + 2], bytes[i + 4]]);
            let name = format!("C{}", lo);
            let ctu = LadderElement::new_ctu(alloc_id(), &name, &name, i32::from(k));
            push_to_active(
                ctu,
                true,
                true,
                &mut stack,
                &mut mps_stack,
                &mut rung_has_output,
                &mut alloc_id,
            )
            .map_err(|_| {
                format!(
                    "OUT {} at byte offset {} without preceding LD instruction",
                    name, i
                )
            })?;
            i += 6;
            continue;
        }

        return Err(format!(
            "Unknown FX opcode {:02X} {:02X} at byte offset {}",
            lo, hi, i
        ));
    }

    if !found_end {
        return Err("FX program missing END (0F 00) instruction".to_string());
    }

    if rungs.is_empty() {
        rungs.push(Rung::new(0));
    }

    let series = FxSeries::from_hardware(hardware);
    let canonical_hw = if hardware.trim().is_empty() {
        FX3U_HARDWARE_NAME.to_string()
    } else {
        series.canonical_hardware_name().to_string()
    };

    Ok(LadderProgram {
        title: format!("Uploaded Mitsubishi {} Program", series.short_name()),
        hardware: canonical_hw,
        rungs,
        symbols: GlobalSymbolTable::default(),
        io_mappings: Vec::new(),
        next_element_id: next_id,
        fx_parameter_header: None,
        io_config_counts: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program_with_rungs(rungs: Vec<Vec<LadderElement>>) -> LadderProgram {
        let mut p = LadderProgram::new_empty();
        p.hardware = FX3U_HARDWARE_NAME.to_string();
        p.rungs = rungs
            .into_iter()
            .enumerate()
            .map(|(i, elems)| Rung::with_elements(i, elems))
            .collect();
        p
    }

    #[test]
    fn compile_and_roundtrip_ld_x0_out_y0() {
        let prog = program_with_rungs(vec![vec![
            LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
            LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
        ]]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(compiled.bytes, vec![0x00, 0x24, 0x00, 0xC5, 0x0F, 0x00]);
        assert!(compiled.warnings.is_empty());

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 1);
        assert_eq!(decompiled.rungs[0].elements.len(), 2);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_timer_t0_k10() {
        // LD X0; OUT T0 K10; LD T0; OUT Y0; END
        // 00 24 00 06 0A 80 00 80 00 26 00 C5 0F 00
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_ton(2, "T00", "T0", 1000),
            ],
            vec![
                LadderElement::new_contact(3, "T0", "T0", ContactMode::NormallyOpen),
                LadderElement::new_coil(4, "Y0", "Y0", CoilMode::Normal),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![0x00, 0x24, 0x00, 0x06, 0x0A, 0x80, 0x00, 0x80, 0x00, 0x26, 0x00, 0xC5, 0x0F, 0x00]
        );
        assert!(compiled.warnings.is_empty());

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 2);
        assert_eq!(decompiled.rungs[0].elements[1].preset_value, 1000);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_counter_c0_k3_and_rst() {
        // LD X0; OUT C0 K3; LD C0; OUT Y0; LD X1; RST C0; END
        // 00 24 00 0E 03 80 00 80 00 2E 00 C5 01 24 0C 00 00 8E 0F 00
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X00", "X0", ContactMode::NormallyOpen),
                LadderElement::new_ctu(2, "C00", "C0", 3),
            ],
            vec![
                LadderElement::new_contact(3, "C0", "C0", ContactMode::NormallyOpen),
                LadderElement::new_coil(4, "Y00", "Y0", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(5, "X1", "X1", ContactMode::NormallyOpen),
                LadderElement::new_coil(6, "C0", "C0", CoilMode::ResetUnlatch),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                0x00, 0x24, 0x00, 0x0E, 0x03, 0x80, 0x00, 0x80, 0x00, 0x2E, 0x00, 0xC5, 0x01, 0x24,
                0x0C, 0x00, 0x00, 0x8E, 0x0F, 0x00
            ]
        );
        assert!(compiled.warnings.is_empty());

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 3);
        assert_eq!(decompiled.rungs[0].elements[1].preset_value, 3);
        assert_eq!(
            decompiled.rungs[2].elements[1].coil_mode,
            CoilMode::ResetUnlatch
        );
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_m8013_blink() {
        // LD M8013; OUT Y0; END -> 0D 2F 00 C5 0F 00
        let prog = program_with_rungs(vec![vec![
            LadderElement::new_contact(1, "M8013", "M8013", ContactMode::NormallyOpen),
            LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
        ]]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(compiled.bytes, vec![0x0D, 0x2F, 0x00, 0xC5, 0x0F, 0x00]);
        assert!(compiled.warnings.is_empty());

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs[0].elements[0].name, "M8013");
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_ldi_ani_set_rst_and_relays() {
        // Rung 1: LDI X0; ANI X1; SET Y0
        // Rung 2: LD M0; AND M256; OUT M511
        // Rung 3: LD T10; RST T10
        // Rung 4: LD C10; RST Y0; RST M256
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyClosed),
                LadderElement::new_contact(2, "X1", "X1", ContactMode::NormallyClosed),
                LadderElement::new_coil(3, "Y0", "Y0", CoilMode::SetLatch),
            ],
            vec![
                LadderElement::new_contact(4, "M0", "M0", ContactMode::NormallyOpen),
                LadderElement::new_contact(5, "M256", "M256", ContactMode::NormallyOpen),
                LadderElement::new_coil(6, "M511", "M511", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(7, "T10", "T10", ContactMode::NormallyOpen),
                LadderElement::new_coil(8, "T10", "T10", CoilMode::ResetUnlatch),
            ],
            vec![
                LadderElement::new_contact(9, "C10", "C10", ContactMode::NormallyOpen),
                LadderElement::new_coil(10, "Y0", "Y0", CoilMode::ResetUnlatch),
                LadderElement::new_coil(11, "M256", "M256", CoilMode::ResetUnlatch),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                0x00, 0x34, 0x01, 0x54, 0x00, 0xD5, // LDI X0; ANI X1; SET Y0
                0x00, 0x28, 0x00, 0x49, 0xFF, 0xC9, // LD M0; AND M256; OUT M511
                0x0A, 0x26, 0x0C, 0x00, 0x0A, 0x86, // LD T10; RST T10
                0x0A, 0x2E, 0x00, 0xE5, 0x00, 0xE9, // LD C10; RST Y0; RST M256
                0x0F, 0x00, // END
            ]
        );
        assert!(compiled.warnings.is_empty());

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 4);
        assert_eq!(decompiled.rungs[0].elements[0].contact_mode, ContactMode::NormallyClosed);
        assert_eq!(decompiled.rungs[0].elements[1].contact_mode, ContactMode::NormallyClosed);
        assert_eq!(decompiled.rungs[0].elements[2].coil_mode, CoilMode::SetLatch);
        assert_eq!(decompiled.rungs[1].elements[1].name, "M256");
        assert_eq!(decompiled.rungs[1].elements[2].name, "M511");
        assert_eq!(decompiled.rungs[2].elements[1].name, "T10");
        assert_eq!(decompiled.rungs[2].elements[1].coil_mode, CoilMode::ResetUnlatch);

        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_self_hold_or_and_ori() {
        // Start/Stop latch: (X0 OR Y0 ORI M0) AND NOT X1 -> OUT Y0
        let prog = program_with_rungs(vec![vec![
            LadderElement::new_branch(
                1,
                vec![
                    vec![LadderElement::new_contact(2, "X0", "X0", ContactMode::NormallyOpen)],
                    vec![LadderElement::new_contact(3, "Y0", "Y0", ContactMode::NormallyOpen)],
                    vec![LadderElement::new_contact(4, "M0", "M0", ContactMode::NormallyClosed)],
                ],
            ),
            LadderElement::new_contact(5, "X1", "X1", ContactMode::NormallyClosed),
            LadderElement::new_coil(6, "Y0", "Y0", CoilMode::Normal),
        ]]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                0x00, 0x24, // LD X0
                0x00, 0x65, // OR Y0
                0x00, 0x78, // ORI M0
                0x01, 0x54, // ANI X1
                0x00, 0xC5, // OUT Y0
                0x0F, 0x00, // END
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 1);
        assert_eq!(decompiled.rungs[0].elements[0].element_type, TypeTag::Branch);
        assert_eq!(decompiled.rungs[0].elements[0].branch_paths.len(), 3);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_orb_anb_and_output_mps_mrd_mpp() {
        // Rung 1: (X0 AND X1) OR (X2 AND NOT X3) -> OUT Y0                     (ORB)
        // Rung 2: X0 AND (X1 OR X2) -> OUT Y1                                  (ANB)
        // Rung 3: X0 -> [OUT Y2 | SET M0 | OUT T5 K20]                         (Direct Parallel Coils, no MPS/MRD/MPP)
        // Rung 4: X0 -> [X1 -> OUT Y2 | X2 -> SET M0 | X3 -> OUT T5 K20]       (3-way Branched Outputs: MPS / MRD / MPP)
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_branch(
                    1,
                    vec![
                        vec![
                            LadderElement::new_contact(2, "X0", "X0", ContactMode::NormallyOpen),
                            LadderElement::new_contact(3, "X1", "X1", ContactMode::NormallyOpen),
                        ],
                        vec![
                            LadderElement::new_contact(4, "X2", "X2", ContactMode::NormallyOpen),
                            LadderElement::new_contact(5, "X3", "X3", ContactMode::NormallyClosed),
                        ],
                    ],
                ),
                LadderElement::new_coil(6, "Y0", "Y0", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(7, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_branch(
                    8,
                    vec![
                        vec![LadderElement::new_contact(9, "X1", "X1", ContactMode::NormallyOpen)],
                        vec![LadderElement::new_contact(10, "X2", "X2", ContactMode::NormallyOpen)],
                    ],
                ),
                LadderElement::new_coil(11, "Y1", "Y1", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(12, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_branch(
                    13,
                    vec![
                        vec![LadderElement::new_coil(14, "Y2", "Y2", CoilMode::Normal)],
                        vec![LadderElement::new_coil(15, "M0", "M0", CoilMode::SetLatch)],
                        vec![LadderElement::new_ton(16, "T5", "T5", 2000)],
                    ],
                ),
            ],
            vec![
                LadderElement::new_contact(17, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_branch(
                    18,
                    vec![
                        vec![
                            LadderElement::new_contact(19, "X1", "X1", ContactMode::NormallyOpen),
                            LadderElement::new_coil(20, "Y2", "Y2", CoilMode::Normal),
                        ],
                        vec![
                            LadderElement::new_contact(21, "X2", "X2", ContactMode::NormallyOpen),
                            LadderElement::new_coil(22, "M0", "M0", CoilMode::SetLatch),
                        ],
                        vec![
                            LadderElement::new_contact(23, "X3", "X3", ContactMode::NormallyOpen),
                            LadderElement::new_ton(24, "T5", "T5", 2000),
                        ],
                    ],
                ),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                // Rung 1: LD X0; AND X1; LD X2; ANI X3; ORB; OUT Y0
                0x00, 0x24, 0x01, 0x44, 0x02, 0x24, 0x03, 0x54, 0xF9, 0xFF, 0x00, 0xC5,
                // Rung 2: LD X0; LD X1; OR X2; ANB; OUT Y1
                0x00, 0x24, 0x01, 0x24, 0x02, 0x64, 0xF8, 0xFF, 0x01, 0xC5,
                // Rung 3: LD X0; OUT Y2; SET M0; OUT T5 K20 (Direct parallel coils, NO MPS/MRD/MPP)
                0x00, 0x24, 0x02, 0xC5, 0x00, 0xD8, 0x05, 0x06, 0x14, 0x80, 0x00, 0x80,
                // Rung 4: LD X0; MPS; AND X1; OUT Y2; MRD; AND X2; SET M0; MPP; AND X3; OUT T5 K20
                0x00, 0x24, 0xFA, 0xFF, 0x01, 0x44, 0x02, 0xC5, 0xFB, 0xFF, 0x02, 0x44, 0x00,
                0xD8, 0xFC, 0xFF, 0x03, 0x44, 0x05, 0x06, 0x14, 0x80, 0x00, 0x80,
                // END
                0x0F, 0x00,
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 4);
        assert_eq!(decompiled.rungs[2].elements[1].element_type, TypeTag::Branch);
        assert_eq!(decompiled.rungs[2].elements[1].branch_paths.len(), 3);
        assert_eq!(decompiled.rungs[3].elements[1].element_type, TypeTag::Branch);
        assert_eq!(decompiled.rungs[3].elements[1].branch_paths.len(), 3);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn skips_comments_and_wires_and_rejects_out_of_range_devices() {
        // Comments and wires are ignored
        let ok_prog = program_with_rungs(vec![
            vec![LadderElement::new_comment(1, "Header comment")],
            vec![
                LadderElement::new_wire(2),
                LadderElement::new_contact(3, "X2", "X2", ContactMode::NormallyOpen),
                LadderElement::new_coil(4, "Y3", "Y3", CoilMode::Normal),
            ],
        ]);
        let compiled = compile_ladder_to_fx(&ok_prog).unwrap();
        assert_eq!(compiled.bytes, vec![0x02, 0x24, 0x03, 0xC5, 0x0F, 0x00]);

        // Rejects non-octal X8, X9, X18 and out-of-range X400
        for bad_x in ["X8", "X9", "X18", "X400"] {
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, bad_x, bad_x, ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected '{}' to be rejected",
                bad_x
            );
        }

        // Rejects non-octal Y8, Y9 and out-of-range Y400
        for bad_y in ["Y8", "Y9", "Y400"] {
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, bad_y, bad_y, CoilMode::Normal),
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected '{}' to be rejected",
                bad_y
            );
        }

        // Rejects out-of-range M7680, T512, C256, S4096
        for bad_dev in ["M7680", "T512", "C256", "S4096"] {
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, bad_dev, bad_dev, ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected '{}' to be rejected",
                bad_dev
            );
        }

        // Decompiler rejects unknown opcode with offset info
        let err = decompile_fx_to_ladder(&[0x99, 0x99, 0x0F, 0x00], FX3U_HARDWARE_NAME)
            .unwrap_err();
        assert!(err.contains("99 99"));
        assert!(err.contains("offset 0"));
    }

    #[test]
    fn compile_and_roundtrip_fx_octal_boundaries() {
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(3, "X7", "X7", ContactMode::NormallyOpen),
                LadderElement::new_coil(4, "Y7", "Y7", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(5, "X10", "X10", ContactMode::NormallyOpen),
                LadderElement::new_coil(6, "Y10", "Y10", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(7, "X17", "X17", ContactMode::NormallyOpen),
                LadderElement::new_coil(8, "Y17", "Y17", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(9, "X20", "X20", ContactMode::NormallyOpen),
                LadderElement::new_contact(10, "X27", "X27", ContactMode::NormallyOpen),
                LadderElement::new_coil(11, "Y17", "Y17", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(12, "X27", "X27", ContactMode::NormallyOpen),
                LadderElement::new_coil(13, "Y10", "Y10", CoilMode::Normal),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                0x00, 0x24, 0x00, 0xC5, // LD X0; OUT Y0
                0x07, 0x24, 0x07, 0xC5, // LD X7; OUT Y7
                0x08, 0x24, 0x08, 0xC5, // LD X10 (8); OUT Y10 (8)
                0x0F, 0x24, 0x0F, 0xC5, // LD X17 (15); OUT Y17 (15)
                0x10, 0x24, 0x17, 0x44, 0x0F, 0xC5, // LD X20 (16); AND X27 (23); OUT Y17 (15)
                0x17, 0x24, 0x08, 0xC5, // LD X27 (23); OUT Y10 (8)
                0x0F, 0x00, // END
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 6);
        assert_eq!(decompiled.rungs[2].elements[0].name, "X10");
        assert_eq!(decompiled.rungs[2].elements[1].name, "Y10");
        assert_eq!(decompiled.rungs[3].elements[0].name, "X17");
        assert_eq!(decompiled.rungs[3].elements[1].name, "Y17");
        assert_eq!(decompiled.rungs[4].elements[0].name, "X20");
        assert_eq!(decompiled.rungs[4].elements[1].name, "X27");
        assert_eq!(decompiled.rungs[4].elements[2].name, "Y17");
        assert_eq!(decompiled.rungs[5].elements[0].name, "X27");

        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_rs_m8122_m8123() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        let mut rs = LadderElement::new_fx_func(6, FxFuncOp::Rs);
        rs.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Rs,
            args: [
                "D100".to_string(),
                "K4".to_string(),
                "D200".to_string(),
                "K4".to_string(),
                String::new(),
            ],
        });

        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X2", "RS_SEND_PB", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "M8122", "M8122", CoilMode::SetLatch),
            ],
            vec![
                LadderElement::new_contact(3, "X3", "RS_RST_PB", ContactMode::NormallyOpen),
                LadderElement::new_coil(4, "M8123", "M8123", CoilMode::ResetUnlatch),
            ],
            vec![
                LadderElement::new_contact(5, "M8000", "M8000", ContactMode::NormallyOpen),
                rs,
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                0x02, 0x24, 0x7A, 0xDF, // LD X2; SET M8122
                0x03, 0x24, 0x7B, 0xEF, // LD X3; RST M8123
                0x00, 0x2F, // LD M8000
                0xB0, 0x00, // RS (FNC 80)
                0xC8, 0x86, 0x00, 0x86, // D100 (byte offset 200)
                0x04, 0x80, 0x00, 0x80, // K4
                0x90, 0x86, 0x01, 0x86, // D200 (byte offset 400)
                0x04, 0x80, 0x00, 0x80, // K4
                0x0F, 0x00, // END
            ]
        );
        assert!(compiled.warnings.is_empty());

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 3);
        assert_eq!(decompiled.rungs[0].elements[1].name, "M8122");
        assert_eq!(decompiled.rungs[0].elements[1].coil_mode, CoilMode::SetLatch);
        assert_eq!(decompiled.rungs[1].elements[1].name, "M8123");
        assert_eq!(
            decompiled.rungs[1].elements[1].coil_mode,
            CoilMode::ResetUnlatch
        );
        assert_eq!(
            decompiled.rungs[2].elements[1]
                .fx_func
                .as_ref()
                .unwrap()
                .format_instruction(),
            "RS D100 K4 D200 K4"
        );

        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_all_75_fx_func_instructions() {
        use crate::ladder::FxFuncOp;

        assert_eq!(fx_func_op_to_word(FxFuncOp::From), 0x00AC);
        assert_eq!(fx_func_op_to_word(FxFuncOp::To), 0x00AE);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Rs), 0x00B0);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Adprw), 0x0238);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Alt), 0x0094);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Altp), 0x1094);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Dadd), 0x0039);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Swap), 0x0136);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Cj), 0x0010);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Sret), 0x0014);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Plsy), 0x0082);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Trd), 0x015C);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Ivck), 0x022C);
        assert_eq!(fx_func_op_to_word(FxFuncOp::Pls), 0x01C0);
        assert_eq!(fx_func_op_to_word(FxFuncOp::CmpEq), 0x01D0);

        let mut rungs = Vec::new();
        for (idx, op) in FxFuncOp::ALL.iter().enumerate() {
            let base = (idx as u64) * 10 + 1;
            let mut rung = vec![
                LadderElement::new_contact(base, "X0", "EN", ContactMode::NormallyOpen),
                LadderElement::new_fx_func(base + 1, *op),
            ];
            if op.is_inline_compare() {
                rung.push(LadderElement::new_coil(base + 2, "Y0", "Y0", CoilMode::Normal));
            }
            rungs.push(rung);
        }

        let prog = program_with_rungs(rungs);
        let compiled = compile_ladder_to_fx(&prog).expect("compile all 75 FX3U instructions");
        assert!(compiled.bytes.ends_with(&[0x0F, 0x00]));

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME)
                .expect("decompile all 75 FX3U instructions");
        assert_eq!(decompiled.rungs.len(), 75);

        for (idx, op) in FxFuncOp::ALL.iter().enumerate() {
            let orig_fx = prog.rungs[idx].elements[1].fx_func.as_ref().unwrap();
            let dec_el = &decompiled.rungs[idx].elements[1];
            assert_eq!(dec_el.element_type, TypeTag::FxFunc);
            let dec_fx = dec_el.fx_func.as_ref().unwrap();
            assert_eq!(dec_fx.op, *op);
            match *op {
                FxFuncOp::From => {
                    // H0301 encodes as 0x0301 hex constant and decodes canonically as H301
                    assert_eq!(dec_fx.format_instruction(), "FROM H301 K0 D10 K2");
                }
                FxFuncOp::To => {
                    // H0601 encodes as 0x0601 hex constant and decodes canonically as H601
                    assert_eq!(dec_fx.format_instruction(), "TO H601 K0 D20 K1");
                }
                FxFuncOp::Adprw => {
                    // H03 encodes as 0x0003 hex constant and decodes canonically as H3
                    assert_eq!(dec_fx.format_instruction(), "ADPRW K1 H3 K0 K2 D10");
                }
                FxFuncOp::Ivwr => {
                    // H07 encodes as 0x0007 hex constant and decodes canonically as H7
                    assert_eq!(dec_fx.format_instruction(), "IVWR K1 H7 K10");
                }
                _ => {
                    assert_eq!(dec_fx.format_instruction(), orig_fx.format_instruction());
                }
            }
        }

        // Byte-exact recompile
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_rising_and_falling_edge_contacts() {
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "RISE", ContactMode::RisingEdge),
                LadderElement::new_contact(2, "X1", "FALL", ContactMode::FallingEdge),
                LadderElement::new_coil(3, "Y0", "OUT", CoilMode::Normal),
            ],
        ]);
        let compiled = compile_ladder_to_fx(&prog).expect("compile edge contacts");
        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME)
                .expect("decompile edge contacts");
        assert_eq!(decompiled.rungs.len(), 1);
        assert_eq!(decompiled.rungs[0].elements[0].contact_mode, ContactMode::RisingEdge);
        assert_eq!(decompiled.rungs[0].elements[1].contact_mode, ContactMode::FallingEdge);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_or_inside_mps_output_branch() {
        // Rung 1: X0 -> [ (X1 OR X2) -> OUT Y0 | (NOT X3 OR X4) -> OUT Y1 ]
        // Rung 2: X5 -> OUT Y2
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_branch(
                    2,
                    vec![
                        vec![
                            LadderElement::new_branch(
                                3,
                                vec![
                                    vec![LadderElement::new_contact(
                                        4,
                                        "X1",
                                        "X1",
                                        ContactMode::NormallyOpen,
                                    )],
                                    vec![LadderElement::new_contact(
                                        5,
                                        "X2",
                                        "X2",
                                        ContactMode::NormallyOpen,
                                    )],
                                ],
                            ),
                            LadderElement::new_coil(6, "Y0", "Y0", CoilMode::Normal),
                        ],
                        vec![
                            LadderElement::new_branch(
                                7,
                                vec![
                                    vec![LadderElement::new_contact(
                                        8,
                                        "X3",
                                        "X3",
                                        ContactMode::NormallyClosed,
                                    )],
                                    vec![LadderElement::new_contact(
                                        9,
                                        "X4",
                                        "X4",
                                        ContactMode::NormallyOpen,
                                    )],
                                ],
                            ),
                            LadderElement::new_coil(10, "Y1", "Y1", CoilMode::Normal),
                        ],
                    ],
                ),
            ],
            vec![
                LadderElement::new_contact(11, "X5", "X5", ContactMode::NormallyOpen),
                LadderElement::new_coil(12, "Y2", "Y2", CoilMode::Normal),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                0x00, 0x24, // LD X0
                0xFA, 0xFF, // MPS
                0x01, 0x24, 0x02, 0x64, 0xF8, 0xFF, // LD X1; OR X2; ANB
                0x00, 0xC5, // OUT Y0
                0xFC, 0xFF, // MPP
                0x03, 0x34, 0x04, 0x64, 0xF8, 0xFF, // LDI X3; OR X4; ANB
                0x01, 0xC5, // OUT Y1
                0x05, 0x24, 0x02, 0xC5, // LD X5; OUT Y2
                0x0F, 0x00, // END
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 2);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);

        // Also test direct OR inside MPS path: LD X0; MPS; AND X1; OR X2; OUT Y0; MPP; OUT Y1; END
        let direct_bytes = vec![
            0x00, 0x24, // LD X0
            0xFA, 0xFF, // MPS
            0x01, 0x44, // AND X1
            0x02, 0x64, // OR X2
            0x00, 0xC5, // OUT Y0
            0xFC, 0xFF, // MPP
            0x01, 0xC5, // OUT Y1
            0x0F, 0x00, // END
        ];
        let direct_dec =
            decompile_fx_to_ladder(&direct_bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(direct_dec.rungs.len(), 1);
        let outer_branch = &direct_dec.rungs[0].elements[1];
        assert_eq!(outer_branch.element_type, TypeTag::Branch);
        assert_eq!(outer_branch.branch_paths.len(), 2);
        assert_eq!(outer_branch.branch_paths[0][0].element_type, TypeTag::Branch);
        assert_eq!(outer_branch.branch_paths[0][1].name, "Y0");
        assert_eq!(outer_branch.branch_paths[1][0].name, "Y1");
    }

    #[test]
    fn compile_and_roundtrip_nested_mps_output_branches() {
        // Part 1: Outer MPS/MPP with inner direct parallel coils (NO redundant inner MPS/MPP)
        // Rung 1: X0 -> [ X1 -> [ OUT Y0 | OUT Y1 ] | X2 -> [ OUT Y2 | OUT Y3 ] ]
        // Rung 2: X3 -> OUT Y4
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_branch(
                    2,
                    vec![
                        vec![
                            LadderElement::new_contact(3, "X1", "X1", ContactMode::NormallyOpen),
                            LadderElement::new_branch(
                                4,
                                vec![
                                    vec![LadderElement::new_coil(5, "Y0", "Y0", CoilMode::Normal)],
                                    vec![LadderElement::new_coil(6, "Y1", "Y1", CoilMode::Normal)],
                                ],
                            ),
                        ],
                        vec![
                            LadderElement::new_contact(7, "X2", "X2", ContactMode::NormallyOpen),
                            LadderElement::new_branch(
                                8,
                                vec![
                                    vec![LadderElement::new_coil(9, "Y2", "Y2", CoilMode::Normal)],
                                    vec![LadderElement::new_coil(10, "Y3", "Y3", CoilMode::Normal)],
                                ],
                            ),
                        ],
                    ],
                ),
            ],
            vec![
                LadderElement::new_contact(11, "X3", "X3", ContactMode::NormallyOpen),
                LadderElement::new_coil(12, "Y4", "Y4", CoilMode::Normal),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                0x00, 0x24, // LD X0
                0xFA, 0xFF, // MPS (outer)
                0x01, 0x44, // AND X1
                0x00, 0xC5, // OUT Y0 (direct parallel coil)
                0x01, 0xC5, // OUT Y1 (direct parallel coil)
                0xFC, 0xFF, // MPP (outer)
                0x02, 0x44, // AND X2
                0x02, 0xC5, // OUT Y2 (direct parallel coil)
                0x03, 0xC5, // OUT Y3 (direct parallel coil)
                0x03, 0x24, 0x04, 0xC5, // LD X3; OUT Y4
                0x0F, 0x00, // END
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 2);
        let outer = &decompiled.rungs[0].elements[1];
        assert_eq!(outer.element_type, TypeTag::Branch);
        assert_eq!(outer.branch_paths[0][1].element_type, TypeTag::Branch);
        assert_eq!(outer.branch_paths[0][1].branch_paths.len(), 2);
        assert_eq!(outer.branch_paths[1][1].element_type, TypeTag::Branch);
        assert_eq!(outer.branch_paths[1][1].branch_paths.len(), 2);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);

        // Part 2: True 2-level nested MPS/MPP (inner branches also have sub-contacts)
        // X0 -> [ X1 -> [ X4 -> OUT Y0 | X5 -> OUT Y1 ] | X2 -> [ X6 -> OUT Y2 | X7 -> OUT Y3 ] ]
        let nested_prog = program_with_rungs(vec![vec![
            LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
            LadderElement::new_branch(
                2,
                vec![
                    vec![
                        LadderElement::new_contact(3, "X1", "X1", ContactMode::NormallyOpen),
                        LadderElement::new_branch(
                            4,
                            vec![
                                vec![
                                    LadderElement::new_contact(
                                        5,
                                        "X4",
                                        "X4",
                                        ContactMode::NormallyOpen,
                                    ),
                                    LadderElement::new_coil(6, "Y0", "Y0", CoilMode::Normal),
                                ],
                                vec![
                                    LadderElement::new_contact(
                                        7,
                                        "X5",
                                        "X5",
                                        ContactMode::NormallyOpen,
                                    ),
                                    LadderElement::new_coil(8, "Y1", "Y1", CoilMode::Normal),
                                ],
                            ],
                        ),
                    ],
                    vec![
                        LadderElement::new_contact(9, "X2", "X2", ContactMode::NormallyOpen),
                        LadderElement::new_branch(
                            10,
                            vec![
                                vec![
                                    LadderElement::new_contact(
                                        11,
                                        "X6",
                                        "X6",
                                        ContactMode::NormallyOpen,
                                    ),
                                    LadderElement::new_coil(12, "Y2", "Y2", CoilMode::Normal),
                                ],
                                vec![
                                    LadderElement::new_contact(
                                        13,
                                        "X7",
                                        "X7",
                                        ContactMode::NormallyOpen,
                                    ),
                                    LadderElement::new_coil(14, "Y3", "Y3", CoilMode::Normal),
                                ],
                            ],
                        ),
                    ],
                ],
            ),
        ]]);

        let nested_compiled = compile_ladder_to_fx(&nested_prog).unwrap();
        assert_eq!(
            nested_compiled.bytes,
            vec![
                0x00, 0x24, // LD X0
                0xFA, 0xFF, // MPS (outer)
                0x01, 0x44, // AND X1
                0xFA, 0xFF, // MPS (inner 1)
                0x04, 0x44, // AND X4
                0x00, 0xC5, // OUT Y0
                0xFC, 0xFF, // MPP (inner 1)
                0x05, 0x44, // AND X5
                0x01, 0xC5, // OUT Y1
                0xFC, 0xFF, // MPP (outer)
                0x02, 0x44, // AND X2
                0xFA, 0xFF, // MPS (inner 2)
                0x06, 0x44, // AND X6
                0x02, 0xC5, // OUT Y2
                0xFC, 0xFF, // MPP (inner 2)
                0x07, 0x44, // AND X7
                0x03, 0xC5, // OUT Y3
                0x0F, 0x00, // END
            ]
        );

        let nested_decompiled =
            decompile_fx_to_ladder(&nested_compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(nested_decompiled.rungs.len(), 1);
        let nested_recompiled = compile_ladder_to_fx(&nested_decompiled).unwrap();
        assert_eq!(nested_recompiled.bytes, nested_compiled.bytes);
    }

    #[test]
    fn rejects_iec_addresses_and_out_of_range_fx_func_operands() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        // IEC addresses must be rejected by pure FX1N / FX3U compiler
        for iec_addr in ["%IX0.0", "%QX0.0", "%MX0.0", "%SM0"] {
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, iec_addr, iec_addr, ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected IEC address '{}' to be rejected",
                iec_addr
            );
        }

        // Out-of-range FX3U Applied Instruction operands must be rejected
        for bad_dest in ["D9999", "D8512", "X400", "Y400", "T512", "M7680", "M8256", "C256", "S4096"] {
            let mut mov = LadderElement::new_fx_func(2, FxFuncOp::Mov);
            mov.fx_func = Some(FxFuncParams {
                op: FxFuncOp::Mov,
                args: [
                    "K1".to_string(),
                    bad_dest.to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
            });
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                mov,
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected out-of-range MOV operand '{}' to be rejected",
                bad_dest
            );
        }
    }

    #[test]
    fn compile_and_roundtrip_d_register_byte_offsets_and_special_d8120_d8121() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        let make_mov = |id: u64, src: &str, dst: &str| {
            let mut mov = LadderElement::new_fx_func(id, FxFuncOp::Mov);
            mov.fx_func = Some(FxFuncParams {
                op: FxFuncOp::Mov,
                args: [
                    src.to_string(),
                    dst.to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
            });
            mov
        };

        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "M8002", "M8002", ContactMode::NormallyOpen),
                make_mov(2, "H0C81", "D8120"),
            ],
            vec![
                LadderElement::new_contact(3, "M8002", "M8002", ContactMode::NormallyOpen),
                make_mov(4, "K1", "D8121"),
            ],
            vec![
                LadderElement::new_contact(5, "M8000", "M8000", ContactMode::NormallyOpen),
                make_mov(6, "D0", "D1"),
            ],
            vec![
                LadderElement::new_contact(7, "M8000", "M8000", ContactMode::NormallyOpen),
                make_mov(8, "D1000", "D10"),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                // Rung 1: LD M8002; MOV H0C81 D8120
                0x02, 0x2F,
                0x28, 0x00,
                0x81, 0x82, 0x0C, 0x82, // H0C81
                0xF0, 0x86, 0x00, 0x80, // D8120 (120*2 = 0x00F0)
                // Rung 2: LD M8002; MOV K1 D8121
                0x02, 0x2F,
                0x28, 0x00,
                0x01, 0x80, 0x00, 0x80, // K1
                0xF2, 0x86, 0x00, 0x80, // D8121 (121*2 = 0x00F2)
                // Rung 3: LD M8000; MOV D0 D1
                0x00, 0x2F,
                0x28, 0x00,
                0x00, 0x86, 0x00, 0x86, // D0 (byte offset 0)
                0x02, 0x86, 0x00, 0x86, // D1 (byte offset 2)
                // Rung 4: LD M8000; MOV D1000 D10
                0x00, 0x2F,
                0x28, 0x00,
                0xD0, 0x86, 0x07, 0x88, // D1000 (byte offset 2000 = 0x07D0, tag1=0x88)
                0x14, 0x86, 0x00, 0x86, // D10 (byte offset 20 = 0x0014)
                0x0F, 0x00, // END
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 4);
        assert_eq!(
            decompiled.rungs[0].elements[1].fx_func.as_ref().unwrap().format_instruction(),
            "MOV HC81 D8120"
        );
        assert_eq!(
            decompiled.rungs[1].elements[1].fx_func.as_ref().unwrap().format_instruction(),
            "MOV K1 D8121"
        );
        assert_eq!(
            decompiled.rungs[2].elements[1].fx_func.as_ref().unwrap().format_instruction(),
            "MOV D0 D1"
        );
        assert_eq!(
            decompiled.rungs[3].elements[1].fx_func.as_ref().unwrap().format_instruction(),
            "MOV D1000 D10"
        );

        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn from_and_to_fnc_words_and_roundtrip() {
        use crate::ladder::FxFuncOp;

        assert_eq!(fx_func_op_to_word(FxFuncOp::From), 0x00AC);
        assert_eq!(fx_func_op_to_word(FxFuncOp::To), 0x00AE);
        assert_eq!(fx_func_word_to_op(0x00AC), Some(FxFuncOp::From));
        assert_eq!(fx_func_word_to_op(0x00AE), Some(FxFuncOp::To));

        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "M8000", "M8000", ContactMode::NormallyOpen),
                LadderElement::new_fx_func(2, FxFuncOp::From),
            ],
            vec![
                LadderElement::new_contact(3, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_fx_func(4, FxFuncOp::To),
            ],
        ]);
        let compiled = compile_ladder_to_fx(&prog).unwrap();
        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 2);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_state_relays_s0_to_s999_and_stl() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        let mut stl = LadderElement::new_fx_func(7, FxFuncOp::Stl);
        stl.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Stl,
            args: [
                "S0".to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
        });

        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "S0", "S0", CoilMode::SetLatch),
            ],
            vec![
                LadderElement::new_contact(3, "S0", "S0", ContactMode::NormallyOpen),
                LadderElement::new_contact(4, "S256", "S256", ContactMode::NormallyClosed),
                LadderElement::new_coil(5, "S999", "S999", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(6, "M8000", "M8000", ContactMode::NormallyOpen),
                stl,
                LadderElement::new_coil(8, "Y0", "Y0", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(9, "S999", "S999", ContactMode::NormallyOpen),
                LadderElement::new_coil(10, "S0", "S0", CoilMode::ResetUnlatch),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).expect("compile S0..S999");
        // Verify FX3U S0=0x0000, S256=0x0100, S999=0x03E7 encodings
        assert_eq!(&compiled.bytes[0..4], &[0x00, 0x24, 0x00, 0xD0]); // LD X0; SET S0
        assert_eq!(&compiled.bytes[4..10], &[0x00, 0x20, 0x00, 0x51, 0xE7, 0xC3]); // LD S0; ANI S256; OUT S999

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs.len(), 4);
        assert_eq!(decompiled.rungs[0].elements[1].name, "S0");
        assert_eq!(decompiled.rungs[1].elements[0].name, "S0");
        assert_eq!(decompiled.rungs[1].elements[1].name, "S256");
        assert_eq!(decompiled.rungs[1].elements[2].name, "S999");
        assert_eq!(decompiled.rungs[2].elements[1].element_type, TypeTag::Branch);
        assert_eq!(
            decompiled.rungs[2].elements[1].branch_paths[0][0]
                .fx_func
                .as_ref()
                .unwrap()
                .format_instruction(),
            "STL S0"
        );
        assert_eq!(decompiled.rungs[2].elements[1].branch_paths[1][0].name, "Y0");
        assert_eq!(decompiled.rungs[3].elements[0].name, "S999");
        assert_eq!(decompiled.rungs[3].elements[1].name, "S0");

        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_10ms_timer_and_32bit_counter_c200_c255() {
        let prog = program_with_rungs(vec![
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_ton(2, "T200", "T200", 250), // 10ms timer -> K25
            ],
            vec![
                LadderElement::new_contact(3, "T200", "T200", ContactMode::NormallyOpen),
                LadderElement::new_ctu(4, "C200", "C200", 10),
            ],
            vec![
                LadderElement::new_contact(5, "C200", "C200", ContactMode::NormallyOpen),
                LadderElement::new_coil(6, "Y0", "Y0", CoilMode::Normal),
            ],
            vec![
                LadderElement::new_contact(7, "X1", "X1", ContactMode::NormallyOpen),
                LadderElement::new_coil(8, "C255", "C255", CoilMode::ResetUnlatch),
            ],
        ]);

        let compiled = compile_ladder_to_fx(&prog).expect("compile T200 & C200..C255");
        assert!(compiled.warnings.is_empty(), "250 ms is exact multiple of 10 ms for T200");

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME).unwrap();
        assert_eq!(decompiled.rungs[0].elements[1].name, "T200");
        assert_eq!(decompiled.rungs[0].elements[1].preset_value, 250);
        assert_eq!(decompiled.rungs[1].elements[1].name, "C200");
        assert_eq!(decompiled.rungs[1].elements[1].preset_value, 10);
        assert_eq!(decompiled.rungs[3].elements[1].name, "C255");

        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_enforces_fx1n_vs_fx3u_limits_and_instructions() {
        use crate::ladder::{FxFuncOp, FxFuncParams, FX1N_HARDWARE_NAME};

        let make_prog = |series: FxSeries, rungs: Vec<Vec<LadderElement>>| {
            let mut p = program_with_rungs(rungs);
            p.set_fx_series(series);
            p
        };

        // 1. FX1N accepts boundary devices X177, Y177, M1535, S999, T255, P127 with standard 2-byte FX opcodes
        let mut cj_p127 = LadderElement::new_fx_func(10, FxFuncOp::Cj);
        cj_p127.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Cj,
            args: ["P127".into(), "".into(), "".into(), "".into(), "".into()],
        });
        let fx1n_ok = make_prog(
            FxSeries::Fx1n,
            vec![
                vec![
                    LadderElement::new_contact(1, "X177", "X177", ContactMode::NormallyOpen),
                    LadderElement::new_contact(2, "M1535", "M1535", ContactMode::NormallyOpen),
                    LadderElement::new_coil(3, "Y177", "Y177", CoilMode::Normal),
                ],
                vec![
                    LadderElement::new_contact(4, "S999", "S999", ContactMode::NormallyOpen),
                    LadderElement::new_ton(5, "T255", "T255", 1000),
                ],
                vec![
                    LadderElement::new_contact(6, "X0", "X0", ContactMode::NormallyOpen),
                    cj_p127,
                ],
            ],
        );
        let c1n = compile_ladder_to_fx(&fx1n_ok).expect("FX1N boundary devices should compile");
        // Verify standard 2-byte FX encoding for X177 (0x7F, 0x24), M1535 (0xFF, 0x4D), Y177 (0x7F, 0xC5)
        assert_eq!(&c1n.bytes[0..6], &[0x7F, 0x24, 0xFF, 0x4D, 0x7F, 0xC5]);
        let d1n = decompile_fx_to_ladder(&c1n.bytes, FX1N_HARDWARE_NAME).unwrap();
        assert_eq!(d1n.fx_series(), FxSeries::Fx1n);
        assert_eq!(compile_ladder_to_fx(&d1n).unwrap().bytes, c1n.bytes);

        // 2. FX1N rejects X200, Y200, M1536, S1000, T256, P128, ADPRW, IVRD
        for bad_contact in ["X200", "M1536", "S1000", "T256"] {
            let p = make_prog(
                FxSeries::Fx1n,
                vec![vec![
                    LadderElement::new_contact(1, bad_contact, bad_contact, ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
                ]],
            );
            let err = compile_ladder_to_fx(&p).unwrap_err();
            assert!(
                err.contains("FX1N"),
                "Expected FX1N error for {bad_contact}, got: {err}"
            );
        }

        let p_y200 = make_prog(
            FxSeries::Fx1n,
            vec![vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y200", "Y200", CoilMode::Normal),
            ]],
        );
        assert!(compile_ladder_to_fx(&p_y200).unwrap_err().contains("FX1N"));

        let mut cj_p128 = LadderElement::new_fx_func(2, FxFuncOp::Cj);
        cj_p128.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Cj,
            args: ["P128".into(), "".into(), "".into(), "".into(), "".into()],
        });
        let p_p128 = make_prog(
            FxSeries::Fx1n,
            vec![vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                cj_p128,
            ]],
        );
        assert!(compile_ladder_to_fx(&p_p128).unwrap_err().contains("FX1N"));

        for op in [
            FxFuncOp::Adprw,
            FxFuncOp::Ivck,
            FxFuncOp::Ivdr,
            FxFuncOp::Ivrd,
            FxFuncOp::Ivwr,
        ] {
            let p_op = make_prog(
                FxSeries::Fx1n,
                vec![vec![
                    LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                    LadderElement::new_fx_func(2, op),
                ]],
            );
            let err = compile_ladder_to_fx(&p_op).unwrap_err();
            assert!(
                err.contains("FX1N"),
                "Expected FX1N rejection for {:?}, got: {err}",
                op
            );
        }

        // 3. FX3U accepts and symmetrically round-trips extended devices & FX3U-only instructions
        let mut cj_p4095 = LadderElement::new_fx_func(20, FxFuncOp::Cj);
        cj_p4095.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Cj,
            args: ["P4095".into(), "".into(), "".into(), "".into(), "".into()],
        });
        let fx3u_ext = make_prog(
            FxSeries::Fx3u,
            vec![
                vec![
                    LadderElement::new_contact(1, "X377", "X377", ContactMode::NormallyOpen),
                    LadderElement::new_contact(2, "M7679", "M7679", ContactMode::RisingEdge),
                    LadderElement::new_coil(3, "Y377", "Y377", CoilMode::Normal),
                ],
                vec![
                    LadderElement::new_contact(4, "S4095", "S4095", ContactMode::NormallyClosed),
                    LadderElement::new_coil(5, "M1536", "M1536", CoilMode::SetLatch),
                    LadderElement::new_coil(6, "S1000", "S1000", CoilMode::ResetUnlatch),
                ],
                vec![
                    LadderElement::new_contact(7, "X0", "X0", ContactMode::NormallyOpen),
                    LadderElement::new_ton(8, "T511", "T511", 2500),
                ],
                vec![
                    LadderElement::new_contact(9, "T511", "T511", ContactMode::NormallyOpen),
                    LadderElement::new_coil(10, "T511", "T511", CoilMode::ResetUnlatch),
                ],
                vec![
                    LadderElement::new_contact(11, "X0", "X0", ContactMode::NormallyOpen),
                    cj_p4095,
                ],
                vec![
                    LadderElement::new_contact(12, "X0", "X0", ContactMode::NormallyOpen),
                    LadderElement::new_fx_func(13, FxFuncOp::Adprw),
                ],
                vec![
                    LadderElement::new_contact(14, "X0", "X0", ContactMode::NormallyOpen),
                    LadderElement::new_fx_func(15, FxFuncOp::Ivrd),
                ],
            ],
        );
        let c3u = compile_ladder_to_fx(&fx3u_ext).expect("FX3U extended program should compile");
        let d3u = decompile_fx_to_ladder(&c3u.bytes, FX3U_HARDWARE_NAME)
            .expect("FX3U extended program should decompile");
        assert_eq!(d3u.rungs.len(), 7);
        assert_eq!(d3u.rungs[0].elements[0].name, "X377");
        assert_eq!(d3u.rungs[0].elements[1].name, "M7679");
        assert_eq!(d3u.rungs[0].elements[1].contact_mode, ContactMode::RisingEdge);
        assert_eq!(d3u.rungs[0].elements[2].name, "Y377");
        assert_eq!(d3u.rungs[1].elements[0].name, "S4095");
        assert_eq!(d3u.rungs[1].elements[0].contact_mode, ContactMode::NormallyClosed);
        assert_eq!(d3u.rungs[1].elements[1].element_type, TypeTag::Branch);
        assert_eq!(d3u.rungs[1].elements[1].branch_paths[0][0].name, "M1536");
        assert_eq!(d3u.rungs[1].elements[1].branch_paths[1][0].name, "S1000");
        assert_eq!(d3u.rungs[2].elements[1].name, "T511");
        assert_eq!(d3u.rungs[2].elements[1].preset_value, 2500);
        assert_eq!(d3u.rungs[3].elements[0].name, "T511");
        assert_eq!(d3u.rungs[3].elements[1].name, "T511");
        assert_eq!(d3u.rungs[3].elements[1].coil_mode, CoilMode::ResetUnlatch);
        assert_eq!(
            d3u.rungs[4].elements[1]
                .fx_func
                .as_ref()
                .unwrap()
                .format_instruction(),
            "CJ P4095"
        );
        let r3u = compile_ladder_to_fx(&d3u).expect("FX3U extended recompile");
        assert_eq!(r3u.bytes, c3u.bytes);
    }

    #[test]
    fn fx3u_special_comm_d8400_roundtrip_and_fx1n_reject() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        let mut mov = LadderElement::new_fx_func(2, FxFuncOp::Mov);
        mov.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Mov,
            args: [
                "H3081".into(),
                "D8400".into(),
                "".into(),
                "".into(),
                "".into(),
            ],
        });

        let mut prog_fx3u = program_with_rungs(vec![vec![
            LadderElement::new_contact(1, "M8002", "M8002", ContactMode::NormallyOpen),
            mov.clone(),
        ]]);
        prog_fx3u.set_fx_series(FxSeries::Fx3u);

        let compiled =
            compile_ladder_to_fx(&prog_fx3u).expect("FX3U MOV H3081 D8400 should compile");
        assert_eq!(
            compiled.bytes,
            vec![
                0x02, 0x2F, 0x28, 0x00, 0x81, 0x82, 0x30, 0x82, 0x20, 0x86, 0x03, 0x80, 0x0F, 0x00
            ]
        );

        let decompiled = decompile_fx_to_ladder(&compiled.bytes, FX3U_HARDWARE_NAME)
            .expect("FX3U MOV H3081 D8400 should decompile");
        assert_eq!(decompiled.rungs.len(), 1);
        let dec_fx = decompiled.rungs[0].elements[1]
            .fx_func
            .as_ref()
            .expect("decompiled MOV element");
        assert_eq!(dec_fx.op, FxFuncOp::Mov);
        assert_eq!(dec_fx.args[0], "H3081");
        assert_eq!(dec_fx.args[1], "D8400");
        assert_eq!(dec_fx.format_instruction(), "MOV H3081 D8400");

        let recompiled = compile_ladder_to_fx(&decompiled).expect("FX3U recompile");
        assert_eq!(recompiled.bytes, compiled.bytes);

        let mut prog_fx1n = program_with_rungs(vec![vec![
            LadderElement::new_contact(1, "M8002", "M8002", ContactMode::NormallyOpen),
            mov,
        ]]);
        prog_fx1n.set_fx_series(FxSeries::Fx1n);
        let err = compile_ladder_to_fx(&prog_fx1n).unwrap_err();
        assert!(
            err.contains("FX1N") && err.contains("D8400"),
            "Expected FX1N rejection for D8400, got: {err}"
        );
    }

    #[test]
    fn enforces_fx3u_max_mps_depth_11_and_rejects_depth_12() {
        fn build_nested_mps_program(depth: usize) -> LadderProgram {
            let mut next_id: u64 = 1;
            let mut alloc = || {
                let id = next_id;
                next_id += 1;
                id
            };

            let mut inner: Vec<LadderElement> =
                vec![LadderElement::new_coil(alloc(), "Y0", "Y0", CoilMode::Normal)];

            for level in (0..depth).rev() {
                let c0_name = format!("M{}", level * 2);
                let c1_name = format!("M{}", level * 2 + 1);
                let out_name = format!("M{}", 100 + level);

                let mut path0 = vec![LadderElement::new_contact(
                    alloc(),
                    &c0_name,
                    &c0_name,
                    ContactMode::NormallyOpen,
                )];
                path0.append(&mut inner);

                let path1 = vec![
                    LadderElement::new_contact(
                        alloc(),
                        &c1_name,
                        &c1_name,
                        ContactMode::NormallyOpen,
                    ),
                    LadderElement::new_coil(alloc(), &out_name, &out_name, CoilMode::Normal),
                ];

                inner = vec![LadderElement::new_branch(alloc(), vec![path0, path1])];
            }

            let mut rung = vec![LadderElement::new_contact(
                alloc(),
                "X0",
                "X0",
                ContactMode::NormallyOpen,
            )];
            rung.append(&mut inner);
            program_with_rungs(vec![rung])
        }

        // Depth 11 is the exact FX3U hardware limit: must compile, decompile, and round-trip cleanly.
        let prog_11 = build_nested_mps_program(FX_MAX_MPS_DEPTH);
        let compiled_11 =
            compile_ladder_to_fx(&prog_11).expect("MPS depth 11 should compile cleanly");
        let decompiled_11 = decompile_fx_to_ladder(&compiled_11.bytes, FX3U_HARDWARE_NAME)
            .expect("MPS depth 11 should decompile cleanly");
        let recompiled_11 =
            compile_ladder_to_fx(&decompiled_11).expect("MPS depth 11 should recompile cleanly");
        assert_eq!(recompiled_11.bytes, compiled_11.bytes);

        // Depth 12 exceeds FX3U hardware stack limit of 11: compiler must reject.
        let prog_12 = build_nested_mps_program(FX_MAX_MPS_DEPTH + 1);
        let compile_err = compile_ladder_to_fx(&prog_12).unwrap_err();
        assert!(
            compile_err.contains("11"),
            "Expected MPS depth limit error mentioning 11, got: {compile_err}"
        );

        // Raw bytecode with 12 consecutive MPS instructions: decompiler must reject.
        let mut raw_12 = vec![0x00, 0x24]; // LD X0
        for _ in 0..=FX_MAX_MPS_DEPTH {
            raw_12.extend_from_slice(&[0xFA, 0xFF]); // MPS
        }
        raw_12.extend_from_slice(&[0x00, 0xC5]); // OUT Y0
        for _ in 0..=FX_MAX_MPS_DEPTH {
            raw_12.extend_from_slice(&[0xFC, 0xFF]); // MPP
        }
        raw_12.extend_from_slice(&[0x0F, 0x00]); // END
        let decompile_err = decompile_fx_to_ladder(&raw_12, FX3U_HARDWARE_NAME).unwrap_err();
        assert!(
            decompile_err.contains("11"),
            "Expected decompiler MPS depth limit error mentioning 11, got: {decompile_err}"
        );
    }

    #[test]
    fn decompiler_rejects_unbalanced_mps_without_mpp() {
        // LD X0; MPS; OUT Y0; END
        let unbalanced = [0x00, 0x24, 0xFA, 0xFF, 0x00, 0xC5, 0x0F, 0x00];
        let err = decompile_fx_to_ladder(&unbalanced, FX3U_HARDWARE_NAME).unwrap_err();
        assert!(
            err.contains("MPS") && err.contains("MPP"),
            "Expected unbalanced MPS/MPP error, got: {err}"
        );
    }

    #[test]
    fn rejects_signed_device_strings_and_octal_boundaries() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        for bad_contact in ["X+7", "Y+0", "M+1", "T+0", "C+0", "S+0"] {
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, bad_contact, bad_contact, ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected signed contact device '{}' to be rejected",
                bad_contact
            );
        }

        for bad_coil in ["Y+0", "M+1", "S+0"] {
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, bad_coil, bad_coil, CoilMode::Normal),
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected signed coil device '{}' to be rejected",
                bad_coil
            );
        }

        for bad_arg in ["X+7", "Y+0", "M+1", "T+0", "C+0", "S+0", "D+0", "P+1"] {
            let mut mov = LadderElement::new_fx_func(2, FxFuncOp::Mov);
            mov.fx_func = Some(FxFuncParams {
                op: FxFuncOp::Mov,
                args: [
                    "K1".to_string(),
                    bad_arg.to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
            });
            let p = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                mov,
            ]]);
            assert!(
                compile_ladder_to_fx(&p).is_err(),
                "expected signed FX3U operand '{}' to be rejected",
                bad_arg
            );
        }
    }

    #[test]
    fn inline_compare_all_18_opcodes_and_roundtrips() {
        use crate::il_format::IlParser;
        use crate::ladder::{FxFuncOp, FxFuncParams};

        let make_cmp = |id: u64, op: FxFuncOp, s1: &str, s2: &str| {
            let mut el = LadderElement::new_fx_func(id, op);
            el.fx_func = Some(FxFuncParams {
                op,
                args: [
                    s1.to_string(),
                    s2.to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
            });
            el.name = s1.to_string();
            el.target_reg = s1.to_string();
            el
        };

        // Verify exact opcode table for all 6 operators x 3 modes (LD, AND, OR)
        let expected_words = [
            (FxFuncOp::CmpEq, 0x01D0u16, 0x01E0u16, 0x01F0u16),
            (FxFuncOp::CmpGt, 0x01D2, 0x01E2, 0x01F2),
            (FxFuncOp::CmpLt, 0x01D4, 0x01E4, 0x01F4),
            (FxFuncOp::CmpNe, 0x01D8, 0x01E8, 0x01F8),
            (FxFuncOp::CmpLe, 0x01DA, 0x01EA, 0x01FA),
            (FxFuncOp::CmpGe, 0x01DC, 0x01EC, 0x01FC),
        ];

        for (op, ld_w, and_w, or_w) in expected_words {
            assert_eq!(inline_compare_op_to_word(op, ContactOp::Ld), Some(ld_w));
            assert_eq!(inline_compare_op_to_word(op, ContactOp::And), Some(and_w));
            assert_eq!(inline_compare_op_to_word(op, ContactOp::Or), Some(or_w));
            assert_eq!(inline_compare_word_to_op(ld_w), Some((op, ContactOp::Ld)));
            assert_eq!(inline_compare_word_to_op(and_w), Some((op, ContactOp::And)));
            assert_eq!(inline_compare_word_to_op(or_w), Some((op, ContactOp::Or)));

            // 1. Leading LD<op> D10 K1 / OUT Y12
            let p_ld = program_with_rungs(vec![vec![
                make_cmp(1, op, "D10", "K1"),
                LadderElement::new_coil(2, "Y12", "Y12", CoilMode::Normal),
            ]]);
            let c_ld = compile_ladder_to_fx(&p_ld).expect("compile LD compare");
            assert_eq!(&c_ld.bytes[0..2], &ld_w.to_le_bytes());
            let (_, s_ld) = IlParser::export_gx_works2_steps(&p_ld).unwrap();
            assert_eq!(s_ld * 2, c_ld.bytes.len());
            let d_ld = decompile_fx_to_ladder(&c_ld.bytes, FX3U_HARDWARE_NAME)
                .expect("decompile LD compare");
            assert_eq!(d_ld.rungs.len(), 1);
            assert_eq!(d_ld.rungs[0].elements.len(), 2);
            assert_eq!(d_ld.rungs[0].elements[0].fx_func.as_ref().unwrap().op, op);
            assert_eq!(compile_ladder_to_fx(&d_ld).unwrap().bytes, c_ld.bytes);

            // 2. Series LD M0 / AND<op> D10 K1 / OUT Y12
            let p_and = program_with_rungs(vec![vec![
                LadderElement::new_contact(1, "M0", "M0", ContactMode::NormallyOpen),
                make_cmp(2, op, "D10", "K1"),
                LadderElement::new_coil(3, "Y12", "Y12", CoilMode::Normal),
            ]]);
            let c_and = compile_ladder_to_fx(&p_and).expect("compile AND compare");
            assert_eq!(&c_and.bytes[2..4], &and_w.to_le_bytes());
            let (_, s_and) = IlParser::export_gx_works2_steps(&p_and).unwrap();
            assert_eq!(s_and * 2, c_and.bytes.len());
            let d_and = decompile_fx_to_ladder(&c_and.bytes, FX3U_HARDWARE_NAME)
                .expect("decompile AND compare");
            assert_eq!(d_and.rungs.len(), 1);
            assert_eq!(d_and.rungs[0].elements.len(), 3);
            assert_eq!(d_and.rungs[0].elements[1].fx_func.as_ref().unwrap().op, op);
            assert_eq!(compile_ladder_to_fx(&d_and).unwrap().bytes, c_and.bytes);

            // 3. Parallel LD M0 / OR<op> D10 K1 / OUT Y12 (no ORB)
            let p_or = program_with_rungs(vec![vec![
                LadderElement::new_branch(
                    1,
                    vec![
                        vec![LadderElement::new_contact(
                            2,
                            "M0",
                            "M0",
                            ContactMode::NormallyOpen,
                        )],
                        vec![make_cmp(3, op, "D10", "K1")],
                    ],
                ),
                LadderElement::new_coil(4, "Y12", "Y12", CoilMode::Normal),
            ]]);
            let c_or = compile_ladder_to_fx(&p_or).expect("compile OR compare");
            assert_eq!(&c_or.bytes[2..4], &or_w.to_le_bytes());
            assert!(
                !c_or.bytes.windows(2).any(|w| w == [0xF9, 0xFF]),
                "single-element OR compare must not emit ORB"
            );
            let (_, s_or) = IlParser::export_gx_works2_steps(&p_or).unwrap();
            assert_eq!(s_or * 2, c_or.bytes.len());
            let d_or = decompile_fx_to_ladder(&c_or.bytes, FX3U_HARDWARE_NAME)
                .expect("decompile OR compare");
            assert_eq!(d_or.rungs.len(), 1);
            assert_eq!(d_or.rungs[0].elements[0].element_type, TypeTag::Branch);
            assert_eq!(
                d_or.rungs[0].elements[0].branch_paths[1][0]
                    .fx_func
                    .as_ref()
                    .unwrap()
                    .op,
                op
            );
            assert_eq!(compile_ladder_to_fx(&d_or).unwrap().bytes, c_or.bytes);
        }

        // 4. Parallel block: (M0) OR (LD> D0 K5 AND X1) -> OUT Y0 (with ORB)
        let p_orb = program_with_rungs(vec![vec![
            LadderElement::new_branch(
                10,
                vec![
                    vec![LadderElement::new_contact(
                        11,
                        "M0",
                        "M0",
                        ContactMode::NormallyOpen,
                    )],
                    vec![
                        make_cmp(12, FxFuncOp::CmpGt, "D0", "K5"),
                        LadderElement::new_contact(13, "X1", "X1", ContactMode::NormallyOpen),
                    ],
                ],
            ),
            LadderElement::new_coil(14, "Y0", "Y0", CoilMode::Normal),
        ]]);
        let c_orb = compile_ladder_to_fx(&p_orb).expect("compile parallel block with LD> + AND + ORB");
        assert_eq!(&c_orb.bytes[0..2], &[0x00, 0x28]); // LD M0
        assert_eq!(&c_orb.bytes[2..4], &[0xD2, 0x01]); // LD> D0 K5
        assert!(
            c_orb.bytes.windows(2).any(|w| w == [0xF9, 0xFF]),
            "multi-element parallel block must emit ORB"
        );
        let (_, s_orb) = IlParser::export_gx_works2_steps(&p_orb).unwrap();
        assert_eq!(s_orb * 2, c_orb.bytes.len());
        let d_orb = decompile_fx_to_ladder(&c_orb.bytes, FX3U_HARDWARE_NAME)
            .expect("decompile parallel block with LD> + AND + ORB");
        assert_eq!(d_orb.rungs.len(), 1);
        assert_eq!(d_orb.rungs[0].elements[0].element_type, TypeTag::Branch);
        assert_eq!(d_orb.rungs[0].elements[0].branch_paths.len(), 2);
        assert_eq!(d_orb.rungs[0].elements[0].branch_paths[1].len(), 2);
        assert_eq!(
            d_orb.rungs[0].elements[0].branch_paths[1][0]
                .fx_func
                .as_ref()
                .unwrap()
                .op,
            FxFuncOp::CmpGt
        );
        assert_eq!(d_orb.rungs[0].elements[0].branch_paths[1][1].name, "X1");
        assert_eq!(compile_ladder_to_fx(&d_orb).unwrap().bytes, c_orb.bytes);
    }
}
