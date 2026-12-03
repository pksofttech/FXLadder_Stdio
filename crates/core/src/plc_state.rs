//! Pure Mitsubishi FX1N / FX3U PLC runtime state types and direct address helpers
//! used by the Local Simulator and Online Monitor.

use serde::{Deserialize, Serialize};

/// Serial / PLC Control Commands for Mitsubishi FX1N / FX3U
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PlcSerialCommand {
    /// Download compiled program to PLC
    DownloadProgram = 0x01,
    /// Start / RUN PLC scan execution
    RunStopControl = 0x02,
    /// Upload / Read program from PLC
    UploadProgram = 0x04,
    /// Execute single scan step
    StepPlc = 0x05,
    /// Stop / HALT PLC scan execution
    StopPlc = 0x12,
}

/// Online Monitoring Status Snapshot from FX3U PLC or Local Simulator
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlcStatusSnapshot {
    pub running: bool,
    pub scan_count: u32,
    pub acc_bool: bool,
    pub acc_word: i32,
    pub bit_mem: [u8; 256],
    pub timer_cv: [u32; 16],
    pub counter_cv: [i32; 16],
    pub data_reg: [i32; 32],
    pub special_comm_reg: [i32; 11],
    pub prog_len: u16,
    pub prog_crc: u16,
    pub extra_bits: std::collections::BTreeMap<String, bool>,
    pub extra_words: std::collections::BTreeMap<String, i32>,
}

impl Default for PlcStatusSnapshot {
    fn default() -> Self {
        Self {
            running: false,
            scan_count: 0,
            acc_bool: false,
            acc_word: 0,
            bit_mem: [0; 256],
            timer_cv: [0; 16],
            counter_cv: [0; 16],
            data_reg: [0; 32],
            special_comm_reg: [0; 11],
            prog_len: 0,
            prog_crc: 0,
            extra_bits: std::collections::BTreeMap::new(),
            extra_words: std::collections::BTreeMap::new(),
        }
    }
}

// ============================================================================
// Direct Mitsubishi FX1N / FX3U Address Parsing & Formatting
// ============================================================================

/// Parse a pure Mitsubishi FX1N / FX3U direct address:
/// - `X0..X377` (octal inputs)
/// - `Y0..Y377` (octal outputs)
/// - `M0..M7679` (auxiliary relays) & `M8000..M8255` (special relays)
/// - `T0..T511` (timers)
/// - `C0..C255` (counters)
/// - `D0..D7999` (data registers) & `D8000..D8255` (special registers)
///
/// Returns `(internal_addr, region_tag, canonical_fx_name)`.
pub fn parse_direct_address(name: &str, _is_word: bool) -> Option<(u8, &'static str, String)> {
    let upper = name.trim().to_ascii_uppercase();
    let mut chars = upper.chars();
    let prefix = chars.next()?;
    let rest = chars.as_str();
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    match prefix {
        'X' => {
            if rest.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let octal = usize::from_str_radix(rest, 8).ok()?;
            if octal > 0o377 {
                return None;
            }
            Some((octal.min(31) as u8, "X", format!("X{:o}", octal)))
        }
        'Y' => {
            if rest.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let octal = usize::from_str_radix(rest, 8).ok()?;
            if octal > 0o377 {
                return None;
            }
            Some((0x20 + octal.min(31) as u8, "Y", format!("Y{:o}", octal)))
        }
        'M' => {
            let num = rest.parse::<usize>().ok()?;
            if (8000..=8255).contains(&num) {
                let idx = (num - 8000).min(31) as u8;
                Some((0xA0 + idx, "SM", format!("M{}", num)))
            } else if num <= 7679 {
                Some((0x40 + num.min(95) as u8, "M", format!("M{}", num)))
            } else {
                None
            }
        }
        'T' => {
            let num = rest.parse::<usize>().ok()?;
            if num <= 511 {
                Some((0xC0 + num.min(31) as u8, "T", format!("T{}", num)))
            } else {
                None
            }
        }
        'C' => {
            let num = rest.parse::<usize>().ok()?;
            if num <= 255 {
                Some((0xE0 + num.min(31) as u8, "C", format!("C{}", num)))
            } else {
                None
            }
        }
        'D' => {
            let num = rest.parse::<usize>().ok()?;
            if (8000..=8255).contains(&num) {
                let idx = (num - 8000).min(31) as u8;
                Some((0xA0 + idx, "SD", format!("D{}", num)))
            } else if num <= 7999 {
                Some((0x20 + num.min(159) as u8, "D", format!("D{}", num)))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Format raw internal simulator address into `(canonical_fx_name, fx_address)`.
pub fn format_address(addr: u8, is_word: bool) -> (String, String) {
    let label = if is_word {
        if addr < 0x20 {
            format!("D{}", addr)
        } else if addr < 0xA0 {
            format!("D{}", addr - 0x20)
        } else if addr < 0xC0 {
            format!("D{}", 8000 + (addr - 0xA0) as u16)
        } else if addr < 0xE0 {
            format!("T{}", addr - 0xC0)
        } else {
            format!("C{}", addr - 0xE0)
        }
    } else if addr < 0x20 {
        format!("X{:o}", addr)
    } else if addr < 0x40 {
        format!("Y{:o}", addr - 0x20)
    } else if addr < 0xA0 {
        format!("M{}", addr - 0x40)
    } else if addr < 0xC0 {
        format!("M{}", 8000 + (addr - 0xA0) as u16)
    } else if addr < 0xE0 {
        format!("T{}", addr - 0xC0)
    } else {
        format!("C{}", addr - 0xE0)
    };
    (label.clone(), label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_direct_fx3u_address_roundtrip() {
        assert_eq!(parse_direct_address("X0", false), Some((0x00, "X", "X0".to_string())));
        assert_eq!(parse_direct_address("X10", false), Some((0x08, "X", "X10".to_string())));
        assert_eq!(parse_direct_address("X27", false), Some((23, "X", "X27".to_string())));
        assert_eq!(parse_direct_address("X377", false), Some((31, "X", "X377".to_string())));
        assert_eq!(parse_direct_address("X8", false), None);
        assert_eq!(parse_direct_address("X400", false), None);

        assert_eq!(parse_direct_address("Y0", false), Some((0x20, "Y", "Y0".to_string())));
        assert_eq!(parse_direct_address("Y17", false), Some((0x20 + 15, "Y", "Y17".to_string())));
        assert_eq!(parse_direct_address("Y377", false), Some((0x20 + 31, "Y", "Y377".to_string())));
        assert_eq!(parse_direct_address("Y8", false), None);
        assert_eq!(parse_direct_address("Y400", false), None);

        assert_eq!(parse_direct_address("M0", false), Some((0x40, "M", "M0".to_string())));
        assert_eq!(parse_direct_address("M7679", false), Some((0x40 + 95, "M", "M7679".to_string())));
        assert_eq!(parse_direct_address("M7680", false), None);
        assert_eq!(parse_direct_address("M8000", false), Some((0xA0, "SM", "M8000".to_string())));
        assert_eq!(parse_direct_address("M8013", false), Some((0xA0 + 13, "SM", "M8013".to_string())));

        assert_eq!(parse_direct_address("T0", true), Some((0xC0, "T", "T0".to_string())));
        assert_eq!(parse_direct_address("T511", true), Some((0xC0 + 31, "T", "T511".to_string())));
        assert_eq!(parse_direct_address("T512", true), None);
        assert_eq!(parse_direct_address("C0", true), Some((0xE0, "C", "C0".to_string())));
        assert_eq!(parse_direct_address("C255", true), Some((0xE0 + 31, "C", "C255".to_string())));
        assert_eq!(parse_direct_address("C256", true), None);
        assert_eq!(parse_direct_address("D0", true), Some((0x20, "D", "D0".to_string())));
        assert_eq!(parse_direct_address("D8000", true), Some((0xA0, "SD", "D8000".to_string())));

        // IEC / Arduino aliases are rejected
        assert_eq!(parse_direct_address("%IX0.0", false), None);
        assert_eq!(parse_direct_address("%QX0.0", false), None);
        assert_eq!(parse_direct_address("%MX0.0", false), None);
        assert_eq!(parse_direct_address("%MW0", true), None);
        assert_eq!(parse_direct_address("%SM0", false), None);
        assert_eq!(parse_direct_address("%SD0", true), None);
        assert_eq!(parse_direct_address("AI0", true), None);
        assert_eq!(parse_direct_address("AO0", true), None);

        assert_eq!(format_address(0x00, false), ("X0".to_string(), "X0".to_string()));
        assert_eq!(format_address(0x08, false), ("X10".to_string(), "X10".to_string()));
        assert_eq!(format_address(0x20, false), ("Y0".to_string(), "Y0".to_string()));
        assert_eq!(format_address(0xA0, false), ("M8000".to_string(), "M8000".to_string()));
        assert_eq!(format_address(0x20, true), ("D0".to_string(), "D0".to_string()));
        assert_eq!(format_address(0xA0, true), ("D8000".to_string(), "D8000".to_string()));
    }
}
