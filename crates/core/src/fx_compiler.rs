//! Pure Rust compiler and decompiler for the standard Mitsubishi FX3U-40MT
//! Ladder instruction set.
//!
//! Supported devices:
//! - `X0..X27` (24 octal inputs, linear `0..=23`)
//! - `Y0..Y17` (16 octal outputs, linear `0..=15`)
//! - `M0..M511` (internal relays)
//! - `M8000..M8255` (special relays, e.g. `M8013`)
//! - `S0..S999` (state relays for SFC/STL)
//! - `T0..T255` (100 ms / 10 ms / retentive timers)
//! - `C0..C255` (16-bit & 32-bit counters)
//! - `D0..D7999`, `D8000..D8255` (data registers for Applied Instructions)
//!
//! Supported instructions:
//! - Contacts: `LD`, `LDI`, `AND`, `ANI`, `OR`, `ORI`
//! - Branching: `ORB`, `ANB`, `MPS`, `MRD`, `MPP`
//! - Outputs: `OUT Y/M/T/C`, `SET Y/M`, `RST Y/M/T/C`, `END`

use crate::fx_protocol::FX_MAX_PROGRAM_BYTES;
use crate::ladder::{
    CoilMode, ContactMode, GlobalSymbolTable, LadderElement, LadderProgram, Rung, TypeTag,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxCompiledProgram {
    pub bytes: Vec<u8>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FxDevice {
    X(u8),
    Y(u8),
    T(u16),
    C(u16),
    M(u16),
    S(u16),
}

fn parse_fx_device(raw: &str) -> Result<FxDevice, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty device address".to_string());
    }
    let upper = trimmed.to_ascii_uppercase();

    if let Some(num) = upper.strip_prefix('X') {
        if num.is_empty() {
            return Err(format!(
                "invalid octal input address '{}' (valid FX3U-40MT octal range: X0..X7, X10..X17, X20..X27)",
                raw
            ));
        }
        let idx = u8::from_str_radix(num, 8).map_err(|_| {
            format!(
                "invalid octal input address '{}' (FX inputs use octal numbering: X0..X7, X10..X17, X20..X27)",
                raw
            )
        })?;
        return Ok(FxDevice::X(idx));
    }
    if let Some(num) = upper.strip_prefix('Y') {
        if num.is_empty() {
            return Err(format!(
                "invalid octal output address '{}' (valid FX3U-40MT octal range: Y0..Y7, Y10..Y17)",
                raw
            ));
        }
        let idx = u8::from_str_radix(num, 8).map_err(|_| {
            format!(
                "invalid octal output address '{}' (FX outputs use octal numbering: Y0..Y7, Y10..Y17)",
                raw
            )
        })?;
        return Ok(FxDevice::Y(idx));
    }
    if let Some(num) = upper.strip_prefix('T') {
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid timer address '{}'", raw))?;
        return Ok(FxDevice::T(idx));
    }
    if let Some(num) = upper.strip_prefix('C') {
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid counter address '{}'", raw))?;
        return Ok(FxDevice::C(idx));
    }
    if let Some(num) = upper.strip_prefix('M') {
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid relay address '{}'", raw))?;
        return Ok(FxDevice::M(idx));
    }
    if let Some(num) = upper.strip_prefix('S') {
        let idx: u16 = num
            .parse()
            .map_err(|_| format!("invalid state relay address '{}'", raw))?;
        return Ok(FxDevice::S(idx));
    }

    Err(format!(
        "address '{}' is not a supported Mitsubishi FX3U-40MT device",
        raw
    ))
}

/// Return `(lo_byte, base_hi_nibble)` for any FX3U contact device.
fn contact_device_encoding(dev: FxDevice, raw: &str) -> Result<(u8, u8), String> {
    match dev {
        FxDevice::S(idx) if idx <= 999 => Ok(((idx & 0xFF) as u8, (idx >> 8) as u8)),
        FxDevice::X(idx) if idx <= 23 => Ok((idx, 0x04)),
        FxDevice::Y(idx) if idx <= 15 => Ok((idx, 0x05)),
        FxDevice::T(idx) if idx <= 255 => Ok((idx as u8, 0x06)),
        FxDevice::M(idx) if idx <= 511 => Ok(((idx & 0xFF) as u8, 0x08 + ((idx >> 8) as u8))),
        FxDevice::M(idx) if (8000..=8255).contains(&idx) => Ok(((idx - 8000) as u8, 0x0F)),
        FxDevice::C(idx) if idx <= 255 => Ok((idx as u8, 0x0E)),
        _ => Err(format!(
            "contact device '{}' is out of FX3U-40MT range (X0..X27, Y0..Y17, M0..M511, M8000..M8255, S0..S999, T0..T255, C0..C255)",
            raw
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
    let dev = parse_fx_device(&elem.name).map_err(|e| format!("Rung {}: {}", rung_num, e))?;
    let (lo, base_hi) =
        contact_device_encoding(dev, &elem.name).map_err(|e| format!("Rung {}: {}", rung_num, e))?;
    let prefix = match (op, is_nc) {
        (ContactOp::Ld, false) => 0x20,
        (ContactOp::Ld, true) => 0x30,
        (ContactOp::And, false) => 0x40,
        (ContactOp::And, true) => 0x50,
        (ContactOp::Or, false) => 0x60,
        (ContactOp::Or, true) => 0x70,
    };
    bytes.extend_from_slice(&[lo, prefix | base_hi]);
    Ok(())
}

fn is_output_element(elem: &LadderElement) -> bool {
    match elem.element_type {
        TypeTag::Coil | TypeTag::Ton | TypeTag::Ctu | TypeTag::FxFunc => true,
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
) -> Result<(), String> {
    for &elem in elements {
        match elem.element_type {
            TypeTag::Comment | TypeTag::Wire => continue,

            TypeTag::Contact => {
                let op = if !*has_ld { ContactOp::Ld } else { ContactOp::And };
                emit_contact(bytes, elem, op, rung_num)?;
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
                        compile_elements(&active_paths[0], &mut path_has_ld, bytes, warnings, rung_num)?;
                    } else {
                        let last_idx = active_paths.len() - 1;
                        for (p_idx, path) in active_paths.iter().enumerate() {
                            if p_idx == 0 {
                                bytes.extend_from_slice(&[0xFA, 0xFF]); // MPS
                            } else if p_idx < last_idx {
                                bytes.extend_from_slice(&[0xFB, 0xFF]); // MRD
                            } else {
                                bytes.extend_from_slice(&[0xFC, 0xFF]); // MPP
                            }
                            let mut path_has_ld = true;
                            compile_elements(path, &mut path_has_ld, bytes, warnings, rung_num)?;
                        }
                    }
                } else {
                    let had_preceding_ld = *has_ld;
                    // Path 0 starts a fresh LD/LDI block
                    let mut p0_ld = false;
                    compile_elements(&active_paths[0], &mut p0_ld, bytes, warnings, rung_num)?;

                    for path in &active_paths[1..] {
                        if path.len() == 1 && path[0].element_type == TypeTag::Contact {
                            emit_contact(bytes, path[0], ContactOp::Or, rung_num)?;
                        } else {
                            let mut pn_ld = false;
                            compile_elements(path, &mut pn_ld, bytes, warnings, rung_num)?;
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
                let dev =
                    parse_fx_device(&elem.name).map_err(|e| format!("Rung {}: {}", rung_num, e))?;

                match (elem.coil_mode, dev) {
                    (CoilMode::Normal, FxDevice::Y(idx)) if idx <= 15 => {
                        bytes.extend_from_slice(&[idx, 0xC5]);
                    }
                    (CoilMode::SetLatch, FxDevice::Y(idx)) if idx <= 15 => {
                        bytes.extend_from_slice(&[idx, 0xD5]);
                    }
                    (CoilMode::ResetUnlatch, FxDevice::Y(idx)) if idx <= 15 => {
                        bytes.extend_from_slice(&[idx, 0xE5]);
                    }
                    (CoilMode::Normal, FxDevice::M(idx)) if idx <= 511 => {
                        bytes.extend_from_slice(&[(idx & 0xFF) as u8, 0xC8 + ((idx >> 8) as u8)]);
                    }
                    (CoilMode::SetLatch, FxDevice::M(idx)) if idx <= 511 => {
                        bytes.extend_from_slice(&[(idx & 0xFF) as u8, 0xD8 + ((idx >> 8) as u8)]);
                    }
                    (CoilMode::ResetUnlatch, FxDevice::M(idx)) if idx <= 511 => {
                        bytes.extend_from_slice(&[(idx & 0xFF) as u8, 0xE8 + ((idx >> 8) as u8)]);
                    }
                    (CoilMode::Normal, FxDevice::M(idx)) if (8000..=8255).contains(&idx) => {
                        bytes.extend_from_slice(&[(idx - 8000) as u8, 0xCF]);
                    }
                    (CoilMode::SetLatch, FxDevice::M(idx)) if (8000..=8255).contains(&idx) => {
                        bytes.extend_from_slice(&[(idx - 8000) as u8, 0xDF]);
                    }
                    (CoilMode::ResetUnlatch, FxDevice::M(idx)) if (8000..=8255).contains(&idx) => {
                        bytes.extend_from_slice(&[(idx - 8000) as u8, 0xEF]);
                    }
                    (CoilMode::Normal, FxDevice::S(idx)) if idx <= 999 => {
                        bytes.extend_from_slice(&[(idx & 0xFF) as u8, 0xC0 + ((idx >> 8) as u8)]);
                    }
                    (CoilMode::SetLatch, FxDevice::S(idx)) if idx <= 999 => {
                        bytes.extend_from_slice(&[(idx & 0xFF) as u8, 0xD0 + ((idx >> 8) as u8)]);
                    }
                    (CoilMode::ResetUnlatch, FxDevice::S(idx)) if idx <= 999 => {
                        bytes.extend_from_slice(&[(idx & 0xFF) as u8, 0xE0 + ((idx >> 8) as u8)]);
                    }
                    (CoilMode::ResetUnlatch, FxDevice::T(idx)) if idx <= 255 => {
                        bytes.extend_from_slice(&[0x0C, 0x00, idx as u8, 0x86]);
                    }
                    (CoilMode::ResetUnlatch, FxDevice::C(idx)) if idx <= 255 => {
                        bytes.extend_from_slice(&[0x0C, 0x00, idx as u8, 0x8E]);
                    }
                    _ => {
                        return Err(format!(
                            "Rung {}: coil '{}' ({:?}) is not supported on FX3U-40MT (supported: OUT/SET/RST Y0..Y17, M0..M511, M8000..M8255, S0..S999, RST T0..T255 & C0..C255)",
                            rung_num, elem.name, elem.coil_mode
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
                let dev =
                    parse_fx_device(&elem.name).map_err(|e| format!("Rung {}: {}", rung_num, e))?;
                let idx = match dev {
                    FxDevice::T(idx) if idx <= 255 => idx as u8,
                    _ => {
                        return Err(format!(
                            "Rung {}: timer '{}' out of FX3U range (supported: T0..T255)",
                            rung_num, elem.name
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
                bytes.extend_from_slice(&[
                    idx,
                    0x06,
                    (k & 0xFF) as u8,
                    0x80,
                    ((k >> 8) & 0xFF) as u8,
                    0x80,
                ]);
            }

            TypeTag::Ctu => {
                if !*has_ld {
                    return Err(format!(
                        "Rung {}: counter '{}' requires a leading contact (LD/LDI)",
                        rung_num, elem.name
                    ));
                }
                let dev =
                    parse_fx_device(&elem.name).map_err(|e| format!("Rung {}: {}", rung_num, e))?;
                let idx = match dev {
                    FxDevice::C(idx) if idx <= 255 => idx as u8,
                    _ => {
                        return Err(format!(
                            "Rung {}: counter '{}' out of FX3U range (supported: C0..C255)",
                            rung_num, elem.name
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
                if !*has_ld {
                    return Err(format!(
                        "Rung {}: FX3U Applied Instruction '{}' requires a leading contact (LD/LDI)",
                        rung_num, elem.symbol
                    ));
                }
                emit_fx_func(bytes, elem, rung_num)?;
            }

            other => {
                return Err(format!(
                    "Rung {}: element '{}' ({}) is not supported by the FX3U-40MT compiler",
                    rung_num,
                    elem.name,
                    other.display_name()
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
) -> Result<(), String> {
    let u = raw.trim().to_ascii_uppercase();
    if u.is_empty() {
        return Err(format!("Rung {}: empty FX3U operand", rung_num));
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

    // Device operands: X/Y (octal), D/M/T/C (decimal)
    let mut chars = u.chars();
    let pfx = chars.next().unwrap();
    let rest = chars.as_str();
    let (tag, idx): (u8, u16) = match pfx {
        'X' => {
            let v = u16::from_str_radix(rest, 8).map_err(|_| {
                format!("Rung {}: invalid octal input '{}'", rung_num, raw.trim())
            })?;
            if v > 23 {
                return Err(format!(
                    "Rung {}: input '{}' out of FX3U-40MT range (X0..X27)",
                    rung_num,
                    raw.trim()
                ));
            }
            (0x84, v)
        }
        'Y' => {
            let v = u16::from_str_radix(rest, 8).map_err(|_| {
                format!("Rung {}: invalid octal output '{}'", rung_num, raw.trim())
            })?;
            if v > 15 {
                return Err(format!(
                    "Rung {}: output '{}' out of FX3U-40MT range (Y0..Y17)",
                    rung_num,
                    raw.trim()
                ));
            }
            (0x85, v)
        }
        'D' => {
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid data register '{}'", rung_num, raw.trim())
            })?;
            if (8000..=8255).contains(&v) {
                let byte_off: u16 = (v - 8000) * 2;
                let b = byte_off.to_le_bytes();
                bytes.extend_from_slice(&[b[0], 0x86, b[1], 0x80]);
                return Ok(());
            } else if v <= 7999 {
                let byte_off: u16 = v * 2;
                let tag1: u8 = if v >= 1000 { 0x88 } else { 0x86 };
                let b = byte_off.to_le_bytes();
                bytes.extend_from_slice(&[b[0], 0x86, b[1], tag1]);
                return Ok(());
            } else {
                return Err(format!(
                    "Rung {}: data register '{}' out of FX3U-40MT range (D0..D7999, D8000..D8255)",
                    rung_num,
                    raw.trim()
                ));
            }
        }
        'T' => {
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid timer '{}'", rung_num, raw.trim())
            })?;
            if v > 255 {
                return Err(format!(
                    "Rung {}: timer '{}' out of FX3U-40MT range (T0..T255)",
                    rung_num,
                    raw.trim()
                ));
            }
            (0x87, v)
        }
        'M' => {
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid relay '{}'", rung_num, raw.trim())
            })?;
            if !(v <= 511 || (8000..=8255).contains(&v)) {
                return Err(format!(
                    "Rung {}: relay '{}' out of FX3U-40MT range (M0..M511, M8000..M8255)",
                    rung_num,
                    raw.trim()
                ));
            }
            (0x88, v)
        }
        'C' => {
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid counter '{}'", rung_num, raw.trim())
            })?;
            if v > 255 {
                return Err(format!(
                    "Rung {}: counter '{}' out of FX3U-40MT range (C0..C255)",
                    rung_num,
                    raw.trim()
                ));
            }
            (0x8E, v)
        }
        'S' => {
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid state relay '{}'", rung_num, raw.trim())
            })?;
            if v > 999 {
                return Err(format!(
                    "Rung {}: state relay '{}' out of FX3U-40MT range (S0..S999)",
                    rung_num,
                    raw.trim()
                ));
            }
            (0x81, v)
        }
        'P' => {
            let v = rest.parse::<u16>().map_err(|_| {
                format!("Rung {}: invalid pointer '{}'", rung_num, raw.trim())
            })?;
            if v > 127 {
                return Err(format!(
                    "Rung {}: pointer '{}' out of FX3U-40MT range (P0..P127)",
                    rung_num,
                    raw.trim()
                ));
            }
            (0x89, v)
        }
        _ => {
            return Err(format!(
                "Rung {}: unsupported FX3U operand '{}'",
                rung_num,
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
                if val % 2 == 0 && (val / 2) <= 255 {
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

fn emit_fx_func(
    bytes: &mut Vec<u8>,
    elem: &LadderElement,
    rung_num: usize,
) -> Result<(), String> {
    let Some(ref fx) = elem.fx_func else {
        return Err(format!(
            "Rung {}: FX3U Applied Instruction '{}' missing fx_func parameters",
            rung_num, elem.symbol
        ));
    };
    let op_word = fx_func_op_to_word(fx.op);
    bytes.extend_from_slice(&op_word.to_le_bytes());
    for (idx, arg) in fx.active_args().iter().enumerate() {
        let is_32bit_const = fx.op.is_32bit() && (idx == 0 || (idx == 1 && fx.op.arity() >= 3));
        encode_fx_func_operand(arg, is_32bit_const, bytes, rung_num)?;
    }
    Ok(())
}

/// Compile a [`LadderProgram`] into Mitsubishi FX3U-40MT machine code bytes.
pub fn compile_ladder_to_fx(program: &LadderProgram) -> Result<FxCompiledProgram, String> {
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
        compile_elements(
            &active_elements,
            &mut has_ld,
            &mut bytes,
            &mut warnings,
            rung_idx + 1,
        )?;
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

/// Decode a contact device from `(lo, base_hi)` into its canonical FX3U address string.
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
        0x04 if lo <= 23 => Some(format!("X{:o}", lo)),
        0x05 if lo <= 15 => Some(format!("Y{:o}", lo)),
        0x06 => Some(format!("T{}", lo)),
        0x08 => Some(format!("M{}", lo)),
        0x09 => Some(format!("M{}", 256u16 + u16::from(lo))),
        0x0E => Some(format!("C{}", lo)),
        0x0F => Some(format!("M{}", 8000u16 + u16::from(lo))),
        _ => None,
    }
}

/// Decompile Mitsubishi FX3U-40MT machine code bytes into a [`LadderProgram`].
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
                      alloc_id: &mut dyn FnMut() -> u64| {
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
    };

    let push_to_active = |elem: LadderElement,
                          is_output: bool,
                          stack: &mut Vec<Vec<LadderElement>>,
                          mps_stack: &mut Vec<MpsFrame>,
                          rung_has_output: &mut bool|
     -> Result<(), ()> {
        if let Some(frame) = mps_stack.last_mut() {
            if let Some(sub) = frame.sub_stack.last_mut() {
                sub.push(elem);
            } else if let Some(last) = frame.paths.last_mut() {
                last.push(elem);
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
            top.push(elem);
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

        // END (0F 00)
        if lo == 0x0F && hi == 0x00 {
            flush_rung(
                &mut rungs,
                &mut stack,
                &mut mps_stack,
                &mut rung_has_output,
                &mut alloc_id,
            );
            found_end = true;
            break;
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
            push_to_active(el, true, &mut stack, &mut mps_stack, &mut rung_has_output).map_err(
                |_| {
                    format!(
                        "FX3U {} at byte offset {} without preceding LD instruction",
                        fx_op.mnemonic(),
                        i
                    )
                },
            )?;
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
                push_to_active(coil, true, &mut stack, &mut mps_stack, &mut rung_has_output)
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
                let mode = if let Some(edge_mode) = pending_edge.take() {
                    edge_mode
                } else if matches!(hi_nibble, 0x30 | 0x50 | 0x70) {
                    ContactMode::NormallyClosed
                } else {
                    ContactMode::NormallyOpen
                };
                let contact = LadderElement::new_contact(alloc_id(), &name, &name, mode);
                match hi_nibble {
                    0x20 | 0x30 => {
                        // LD / LDI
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
                            );
                        }
                        if let Some(frame) = mps_stack.last_mut() {
                            frame.sub_stack.push(vec![contact]);
                        } else {
                            stack.push(vec![contact]);
                        }
                    }
                    0x40 | 0x50 => {
                        // AND / ANI
                        push_to_active(
                            contact,
                            false,
                            &mut stack,
                            &mut mps_stack,
                            &mut rung_has_output,
                        )
                        .map_err(|_| {
                            format!(
                                "AND/ANI {} at byte offset {} without preceding LD instruction",
                                name, i
                            )
                        })?;
                    }
                    0x60 | 0x70 => {
                        // OR / ORI
                        let or_res = if let Some(frame) = mps_stack.last_mut() {
                            if let Some(sub) = frame.sub_stack.last_mut() {
                                apply_or_contact(sub, contact, &mut alloc_id)
                            } else if let Some(path) = frame.paths.last_mut() {
                                apply_or_contact(path, contact, &mut alloc_id)
                            } else {
                                Err(())
                            }
                        } else if let Some(top) = stack.last_mut() {
                            apply_or_contact(top, contact, &mut alloc_id)
                        } else {
                            Err(())
                        };
                        if or_res.is_err() {
                            return Err(format!(
                                "OR/ORI {} at byte offset {} without preceding contact",
                                name, i
                            ));
                        }
                    }
                    _ => unreachable!(),
                }
                i += 2;
                continue;
            }
        }

        // Output coils: OUT (0xC_), SET (0xD_), RST (0xE_) for S0..S999 (0x00..0x03), Y (0x05), M0..M511 (0x08/0x09), and M8000..M8255 (0x0F)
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
                0x05 if lo <= 15 => Some(format!("Y{:o}", lo)),
                0x08 => Some(format!("M{}", lo)),
                0x09 => Some(format!("M{}", 256u16 + u16::from(lo))),
                0x0F => Some(format!("M{}", 8000u16 + u16::from(lo))),
                _ => None,
            };
            if let Some(name) = target_name {
                let coil = LadderElement::new_coil(alloc_id(), &name, &name, coil_mode);
                push_to_active(coil, true, &mut stack, &mut mps_stack, &mut rung_has_output)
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
            push_to_active(ton, true, &mut stack, &mut mps_stack, &mut rung_has_output).map_err(
                |_| {
                    format!(
                        "OUT {} at byte offset {} without preceding LD instruction",
                        name, i
                    )
                },
            )?;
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
            push_to_active(ctu, true, &mut stack, &mut mps_stack, &mut rung_has_output).map_err(
                |_| {
                    format!(
                        "OUT {} at byte offset {} without preceding LD instruction",
                        name, i
                    )
                },
            )?;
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

    Ok(LadderProgram {
        title: "Uploaded Mitsubishi FX3U-40MT Program".to_string(),
        hardware: hardware.to_string(),
        rungs,
        symbols: GlobalSymbolTable::default(),
        io_mappings: Vec::new(),
        next_element_id: next_id,
        fx_parameter_header: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program_with_rungs(rungs: Vec<Vec<LadderElement>>) -> LadderProgram {
        let mut p = LadderProgram::new_empty();
        p.hardware = "Mitsubishi PLC FX3U-40MT".to_string();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
        assert_eq!(decompiled.rungs.len(), 1);
        assert_eq!(decompiled.rungs[0].elements[0].element_type, TypeTag::Branch);
        assert_eq!(decompiled.rungs[0].elements[0].branch_paths.len(), 3);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn compile_and_roundtrip_orb_anb_and_output_mps_mrd_mpp() {
        // Rung 1: (X0 AND X1) OR (X2 AND NOT X3) -> OUT Y0  (ORB)
        // Rung 2: X0 AND (X1 OR X2) -> OUT Y1                (ANB)
        // Rung 3: X0 -> [OUT Y2 | SET M0 | OUT T5 K20]       (MPS / MRD / MPP)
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
        ]);

        let compiled = compile_ladder_to_fx(&prog).unwrap();
        assert_eq!(
            compiled.bytes,
            vec![
                // Rung 1: LD X0; AND X1; LD X2; ANI X3; ORB; OUT Y0
                0x00, 0x24, 0x01, 0x44, 0x02, 0x24, 0x03, 0x54, 0xF9, 0xFF, 0x00, 0xC5,
                // Rung 2: LD X0; LD X1; OR X2; ANB; OUT Y1
                0x00, 0x24, 0x01, 0x24, 0x02, 0x64, 0xF8, 0xFF, 0x01, 0xC5,
                // Rung 3: LD X0; MPS; OUT Y2; MRD; SET M0; MPP; OUT T5 K20
                0x00, 0x24, 0xFA, 0xFF, 0x02, 0xC5, 0xFB, 0xFF, 0x00, 0xD8, 0xFC, 0xFF, 0x05, 0x06,
                0x14, 0x80, 0x00, 0x80,
                // END
                0x0F, 0x00,
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
        assert_eq!(decompiled.rungs.len(), 3);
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

        // Rejects non-octal X8, X9, X18 and out-of-range X30
        for bad_x in ["X8", "X9", "X18", "X30"] {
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

        // Rejects non-octal Y8, Y9 and out-of-range Y20
        for bad_y in ["Y8", "Y9", "Y20"] {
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

        // Rejects out-of-range M512, T256, C256, S1000
        for bad_dev in ["M512", "T256", "C256", "S1000"] {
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
        let err = decompile_fx_to_ladder(&[0x99, 0x99, 0x0F, 0x00], "Mitsubishi PLC FX3U-40MT")
            .unwrap_err();
        assert!(err.contains("99 99"));
        assert!(err.contains("offset 0"));
    }

    #[test]
    fn compile_and_roundtrip_fx3u_40mt_octal_boundaries() {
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            rungs.push(vec![
                LadderElement::new_contact(base, "X0", "EN", ContactMode::NormallyOpen),
                LadderElement::new_fx_func(base + 1, *op),
            ]);
        }

        let prog = program_with_rungs(rungs);
        let compiled = compile_ladder_to_fx(&prog).expect("compile all 75 FX3U instructions");
        assert!(compiled.bytes.ends_with(&[0x0F, 0x00]));

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT")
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT")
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&direct_bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
                0xFA, 0xFF, // MPS (inner 1)
                0x00, 0xC5, // OUT Y0
                0xFC, 0xFF, // MPP (inner 1)
                0x01, 0xC5, // OUT Y1
                0xFC, 0xFF, // MPP (outer)
                0x02, 0x44, // AND X2
                0xFA, 0xFF, // MPS (inner 2)
                0x02, 0xC5, // OUT Y2
                0xFC, 0xFF, // MPP (inner 2)
                0x03, 0xC5, // OUT Y3
                0x03, 0x24, 0x04, 0xC5, // LD X3; OUT Y4
                0x0F, 0x00, // END
            ]
        );

        let decompiled =
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
        assert_eq!(decompiled.rungs.len(), 2);
        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }

    #[test]
    fn rejects_iec_addresses_and_out_of_range_fx_func_operands() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        // IEC addresses must be rejected by pure FX3U-40MT compiler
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

        // Out-of-range FX3U-40MT Applied Instruction operands must be rejected
        for bad_dest in ["D9999", "D8256", "X30", "Y20", "T256", "M512", "M8256", "C256", "S1000"] {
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
        assert_eq!(decompiled.rungs.len(), 4);
        assert_eq!(decompiled.rungs[0].elements[1].name, "S0");
        assert_eq!(decompiled.rungs[1].elements[0].name, "S0");
        assert_eq!(decompiled.rungs[1].elements[1].name, "S256");
        assert_eq!(decompiled.rungs[1].elements[2].name, "S999");
        assert_eq!(
            decompiled.rungs[2].elements[1]
                .fx_func
                .as_ref()
                .unwrap()
                .format_instruction(),
            "STL S0"
        );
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
            decompile_fx_to_ladder(&compiled.bytes, "Mitsubishi PLC FX3U-40MT").unwrap();
        assert_eq!(decompiled.rungs[0].elements[1].name, "T200");
        assert_eq!(decompiled.rungs[0].elements[1].preset_value, 250);
        assert_eq!(decompiled.rungs[1].elements[1].name, "C200");
        assert_eq!(decompiled.rungs[1].elements[1].preset_value, 10);
        assert_eq!(decompiled.rungs[3].elements[1].name, "C255");

        let recompiled = compile_ladder_to_fx(&decompiled).unwrap();
        assert_eq!(recompiled.bytes, compiled.bytes);
    }
}
