//! Pure Rust Mitsubishi FX1N/FX3U (Pico-PLC-FX1N V1.08) protocol codec,
//! transport abstraction, and client implementation.
//!
//! Reference: `docs/PICO_FX1N_PROTOCOL_RUST.md`.
//! This module has no OS or serial-port dependencies so it can be tested
//! deterministically with mock transports.

use std::fmt;

use serde::{Deserialize, Serialize};

pub const FX_ENQ: u8 = 0x05;
pub const FX_ACK: u8 = 0x06;
pub const FX_NAK: u8 = 0x15;
pub const FX_STX: u8 = 0x02;
pub const FX_ETX: u8 = 0x03;

/// Parameter header start address on Pico-PLC-FX1N V1.08 (`0x8000..0x805B`, 92 bytes).
pub const FX_PARAM_START_ADDR: u16 = 0x8000;
/// Length of the PLC Parameter Header (`0x8000..0x805B`, 92 bytes).
pub const FX_PARAM_HEADER_LEN: usize = 0x5C;
/// Minimum program payload written at `0x805C` so `92 + >=32 = >=124 > 116` always triggers
/// LittleFS `/ladder.txt` commit on `'B'` in Pico-PLC-FX1N firmware.
pub const FX_MIN_FLASH_WRITE_LEN: usize = 32;
/// Observed program memory start address on Pico-PLC-FX1N V1.08.
pub const FX_PROGRAM_START_ADDR: u16 = 0x805C;
/// Maximum program memory size verified on Pico-PLC-FX1N V1.08 (125 x 32 bytes).
pub const FX_MAX_PROGRAM_BYTES: usize = 4000;
/// Maximum verified chunk size per framed read/write request.
pub const FX_MAX_CHUNK_BYTES: usize = 32;
/// FX3U Real-Time Clock register block start address (`D8013` = `0x0E00 + 13 * 2`).
pub const FX_RTC_START_ADDR: u16 = 0x0E1A;
/// FX3U Real-Time Clock register block length (7 x 16-bit LE registers: `D8013..D8019`).
pub const FX_RTC_BYTE_LEN: usize = 14;

const DEFAULT_MAX_EMPTY_READS: usize = 15;

/// Standard Mitsubishi FX1N/FX3U program memory capacity codes stored at header offset `0x00`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FxMemoryCapacity {
    Steps2000 = 0x02,
    Steps4000 = 0x04,
    Steps8000 = 0x08,
    Steps16000 = 0x10,
    Steps32000 = 0x20,
}

impl FxMemoryCapacity {
    pub const ALL: [Self; 5] = [
        Self::Steps2000,
        Self::Steps4000,
        Self::Steps8000,
        Self::Steps16000,
        Self::Steps32000,
    ];

    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            0x02 => Some(Self::Steps2000),
            0x04 => Some(Self::Steps4000),
            0x08 => Some(Self::Steps8000),
            0x10 => Some(Self::Steps16000),
            0x20 => Some(Self::Steps32000),
            _ => None,
        }
    }

    pub fn steps(self) -> u32 {
        match self {
            Self::Steps2000 => 2000,
            Self::Steps4000 => 4000,
            Self::Steps8000 => 8000,
            Self::Steps16000 => 16000,
            Self::Steps32000 => 32000,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Steps2000 => "2000 steps (0x02)",
            Self::Steps4000 => "4000 steps (0x04)",
            Self::Steps8000 => "8000 steps (0x08)",
            Self::Steps16000 => "16000 steps (0x10)",
            Self::Steps32000 => "32000 steps (0x20)",
        }
    }

    pub fn exceeds_pico_default(self) -> bool {
        self != Self::Steps2000
    }
}

/// Mitsubishi FX1N / FX3U 92-byte PLC Parameter Header (`0x8000..0x805B`).
///
/// Stores the raw 92-byte buffer verbatim so unknown/reserved bytes are preserved
/// intact while structured getters/setters edit only their exact offsets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxParameterHeader {
    pub raw: Vec<u8>,
}

impl Default for FxParameterHeader {
    fn default() -> Self {
        Self::default_fx3u()
    }
}

impl FxParameterHeader {
    /// Standard GX Works2 FX1N/FX3U 92-byte parameter header (2000 steps, default latch ranges).
    pub fn default_fx3u() -> Self {
        let mut raw = vec![0x00u8; FX_PARAM_HEADER_LEN];
        // 0x00..0x02: 2000 steps
        raw[0x00] = 0x02;
        raw[0x01] = 0x00;
        // 0x08..0x10: 8 ASCII spaces
        raw[0x08..0x10].fill(0x20);
        // 0x20: title tag, 0x21..0x30: "FXLADDER_FX3U\0..."
        raw[0x20] = 0x69;
        let default_title = b"FXLADDER_FX3U";
        raw[0x21..0x21 + default_title.len()].copy_from_slice(default_title);
        // 0x30..0x34: Latch M 500..1023 (base 0x0800 -> 0x09F4..0x0BFF)
        raw[0x30..0x34].copy_from_slice(&[0xF4, 0x09, 0xFF, 0x0B]);
        // 0x34..0x38: Latch S 500..999 (base 0x0000 -> 0x01F4..0x03E7)
        raw[0x34..0x38].copy_from_slice(&[0xF4, 0x01, 0xE7, 0x03]);
        // 0x38..0x3C: Latch C 16-bit 100..199 (base 0x0E00 -> 0x0E64..0x0EC7)
        raw[0x38..0x3C].copy_from_slice(&[0x64, 0x0E, 0xC7, 0x0E]);
        // 0x3C..0x40: Latch C 32-bit 220..255 (base 0x0E00 -> 0x0EDC..0x0EFF)
        raw[0x3C..0x40].copy_from_slice(&[0xDC, 0x0E, 0xFF, 0x0E]);
        // 0x40..0x44: Latch D 200..511 (n * 2 -> 0x0190..0x03FE)
        raw[0x40..0x44].copy_from_slice(&[0x90, 0x01, 0xFE, 0x03]);
        // 0x50: GX Works2 standard flag byte
        raw[0x50] = 0x83;
        Self { raw }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != FX_PARAM_HEADER_LEN {
            return Err(format!(
                "FX parameter header must be exactly {} bytes (got {})",
                FX_PARAM_HEADER_LEN,
                bytes.len()
            ));
        }
        Ok(Self {
            raw: bytes.to_vec(),
        })
    }

    pub fn to_bytes(&self) -> [u8; FX_PARAM_HEADER_LEN] {
        let mut out = [0u8; FX_PARAM_HEADER_LEN];
        let n = self.raw.len().min(FX_PARAM_HEADER_LEN);
        out[..n].copy_from_slice(&self.raw[..n]);
        out
    }

    pub fn to_hex_string(&self) -> String {
        let mut s = String::with_capacity(self.raw.len() * 3);
        for (i, &b) in self.raw.iter().enumerate() {
            if i > 0 {
                if i % 16 == 0 {
                    s.push('\n');
                } else {
                    s.push(' ');
                }
            }
            s.push_str(&format!("{:02X}", b));
        }
        s
    }

    pub fn from_hex_string(s: &str) -> Result<Self, String> {
        let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        if cleaned.len() != FX_PARAM_HEADER_LEN * 2 {
            return Err(format!(
                "Expected {} hex characters ({} bytes), got {} characters",
                FX_PARAM_HEADER_LEN * 2,
                FX_PARAM_HEADER_LEN,
                cleaned.len()
            ));
        }
        let bytes = decode_hex(cleaned.as_bytes()).map_err(|e| e.to_string())?;
        Self::from_bytes(&bytes)
    }

    /// Validate header integrity and firmware boot safety.
    /// Returns `Ok(warnings)` if safe to write, or `Err(reason)` if blocked.
    pub fn validate(&self) -> Result<Vec<String>, String> {
        if self.raw.len() != FX_PARAM_HEADER_LEN {
            return Err(format!(
                "Invalid parameter header length: {} bytes (expected {})",
                self.raw.len(),
                FX_PARAM_HEADER_LEN
            ));
        }
        let cap_byte = self.raw[0];
        if cap_byte == 0x00 || cap_byte > 0x20 {
            return Err(format!(
                "Invalid memory capacity byte 0x{:02X} at 0x8000 (must be 0x01..=0x20 to avoid firmware boot fault)",
                cap_byte
            ));
        }
        let (m_s, m_e) = self.latch_m();
        if m_s > m_e {
            return Err(format!("Inverted Latch M range: M{}..M{}", m_s, m_e));
        }
        let (s_s, s_e) = self.latch_s();
        if s_s > s_e {
            return Err(format!("Inverted Latch S range: S{}..S{}", s_s, s_e));
        }
        let (c16_s, c16_e) = self.latch_c16();
        if c16_s > c16_e {
            return Err(format!(
                "Inverted Latch C (16-bit) range: C{}..C{}",
                c16_s, c16_e
            ));
        }
        let (c32_s, c32_e) = self.latch_c32();
        if c32_s > c32_e {
            return Err(format!(
                "Inverted Latch C (32-bit) range: C{}..C{}",
                c32_s, c32_e
            ));
        }
        let (d_s, d_e) = self.latch_d();
        if d_s > d_e {
            return Err(format!("Inverted Latch D range: D{}..D{}", d_s, d_e));
        }

        let mut warnings = Vec::new();
        if cap_byte > 0x02 {
            warnings.push(
                "Memory capacity > 2000 steps exceeds standard Pico-FX1N default (2000 steps)."
                    .to_string(),
            );
        }
        Ok(warnings)
    }

    fn read_u16_le(&self, offset: usize) -> u16 {
        if offset + 1 < self.raw.len() {
            u16::from_le_bytes([self.raw[offset], self.raw[offset + 1]])
        } else {
            0
        }
    }

    fn write_u16_le(&mut self, offset: usize, val: u16) {
        if self.raw.len() < FX_PARAM_HEADER_LEN {
            self.raw.resize(FX_PARAM_HEADER_LEN, 0);
        }
        let bytes = val.to_le_bytes();
        self.raw[offset] = bytes[0];
        self.raw[offset + 1] = bytes[1];
    }

    pub fn memory_capacity_byte(&self) -> u8 {
        self.raw.first().copied().unwrap_or(0)
    }

    pub fn memory_capacity(&self) -> Option<FxMemoryCapacity> {
        FxMemoryCapacity::from_byte(self.memory_capacity_byte())
    }

    pub fn set_memory_capacity(&mut self, cap: FxMemoryCapacity) {
        if self.raw.len() < FX_PARAM_HEADER_LEN {
            self.raw.resize(FX_PARAM_HEADER_LEN, 0);
        }
        self.raw[0x00] = cap as u8;
        self.raw[0x01] = 0x00;
    }

    pub fn project_title(&self) -> String {
        if self.raw.len() < 0x30 {
            return String::new();
        }
        let slice = &self.raw[0x21..0x30];
        let end = slice
            .iter()
            .position(|&b| b == 0x00)
            .unwrap_or(slice.len());
        slice[..end]
            .iter()
            .filter(|&&b| b.is_ascii_graphic() || b == b' ')
            .map(|&b| b as char)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    pub fn set_project_title(&mut self, title: &str) {
        if self.raw.len() < FX_PARAM_HEADER_LEN {
            self.raw.resize(FX_PARAM_HEADER_LEN, 0);
        }
        self.raw[0x20] = 0x69;
        self.raw[0x21..0x30].fill(0x00);
        let ascii: Vec<u8> = title
            .bytes()
            .filter(|b| b.is_ascii_graphic() || *b == b' ')
            .take(15)
            .collect();
        self.raw[0x21..0x21 + ascii.len()].copy_from_slice(&ascii);
    }

    pub fn latch_m(&self) -> (u16, u16) {
        let s = self.read_u16_le(0x30).saturating_sub(0x0800);
        let e = self.read_u16_le(0x32).saturating_sub(0x0800);
        (s, e)
    }

    pub fn set_latch_m(&mut self, start: u16, end: u16) {
        self.write_u16_le(0x30, 0x0800u16.saturating_add(start));
        self.write_u16_le(0x32, 0x0800u16.saturating_add(end));
    }

    pub fn latch_s(&self) -> (u16, u16) {
        (self.read_u16_le(0x34), self.read_u16_le(0x36))
    }

    pub fn set_latch_s(&mut self, start: u16, end: u16) {
        self.write_u16_le(0x34, start);
        self.write_u16_le(0x36, end);
    }

    pub fn latch_c16(&self) -> (u16, u16) {
        let s = self.read_u16_le(0x38).saturating_sub(0x0E00);
        let e = self.read_u16_le(0x3A).saturating_sub(0x0E00);
        (s, e)
    }

    pub fn set_latch_c16(&mut self, start: u16, end: u16) {
        self.write_u16_le(0x38, 0x0E00u16.saturating_add(start));
        self.write_u16_le(0x3A, 0x0E00u16.saturating_add(end));
    }

    pub fn latch_c32(&self) -> (u16, u16) {
        let s = self.read_u16_le(0x3C).saturating_sub(0x0E00);
        let e = self.read_u16_le(0x3E).saturating_sub(0x0E00);
        (s, e)
    }

    pub fn set_latch_c32(&mut self, start: u16, end: u16) {
        self.write_u16_le(0x3C, 0x0E00u16.saturating_add(start));
        self.write_u16_le(0x3E, 0x0E00u16.saturating_add(end));
    }

    pub fn latch_d(&self) -> (u16, u16) {
        (self.read_u16_le(0x40) / 2, self.read_u16_le(0x42) / 2)
    }

    pub fn set_latch_d(&mut self, start: u16, end: u16) {
        self.write_u16_le(0x40, start.saturating_mul(2));
        self.write_u16_le(0x42, end.saturating_mul(2));
    }
}

/// Mitsubishi FX1N / FX3U Real-Time Clock registers (`D8013..D8019`, 14 bytes at `0x0E1A`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxRtcDateTime {
    /// `D8013`: Seconds (`0..=59`).
    pub second: u16,
    /// `D8014`: Minutes (`0..=59`).
    pub minute: u16,
    /// `D8015`: Hours (`0..=23`).
    pub hour: u16,
    /// `D8016`: Day of month (`1..=31`).
    pub day: u16,
    /// `D8017`: Month (`1..=12`).
    pub month: u16,
    /// `D8018`: Year (`0..=99` or `2000..=2099`).
    pub year: u16,
    /// `D8019`: Day of week (`0 = Sun .. 6 = Sat`).
    pub weekday: u16,
}

impl Default for FxRtcDateTime {
    fn default() -> Self {
        Self {
            second: 0,
            minute: 0,
            hour: 0,
            day: 1,
            month: 1,
            year: 26, // 2026-01-01 (Thu)
            weekday: 4,
        }
    }
}

impl FxRtcDateTime {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, FxError> {
        if bytes.len() != FX_RTC_BYTE_LEN {
            return Err(FxError::UnexpectedLength {
                expected: FX_RTC_BYTE_LEN,
                actual: bytes.len(),
            });
        }
        let u16_at = |idx: usize| u16::from_le_bytes([bytes[idx], bytes[idx + 1]]);
        Ok(Self {
            second: u16_at(0),
            minute: u16_at(2),
            hour: u16_at(4),
            day: u16_at(6),
            month: u16_at(8),
            year: u16_at(10),
            weekday: u16_at(12),
        })
    }

    pub fn to_bytes(&self) -> [u8; FX_RTC_BYTE_LEN] {
        let mut out = [0u8; FX_RTC_BYTE_LEN];
        let vals = [
            self.second,
            self.minute,
            self.hour,
            self.day,
            self.month,
            self.year,
            self.weekday,
        ];
        for (i, v) in vals.iter().enumerate() {
            let le = v.to_le_bytes();
            out[i * 2] = le[0];
            out[i * 2 + 1] = le[1];
        }
        out
    }

    pub fn days_in_month(full_year: u16, month: u16) -> u16 {
        let is_leap = (full_year % 4 == 0 && full_year % 100 != 0) || (full_year % 400 == 0);
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if is_leap {
                    29
                } else {
                    28
                }
            }
            _ => 31,
        }
    }

    /// Sakamoto's algorithm returning `0 = Sun .. 6 = Sat`.
    pub fn compute_weekday(full_year: u16, month: u16, day: u16) -> u16 {
        const T: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let mut y = u32::from(full_year);
        let m = u32::from(month.clamp(1, 12));
        let d = u32::from(day.clamp(1, 31));
        if m < 3 {
            y = y.saturating_sub(1);
        }
        ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d) % 7) as u16
    }

    pub fn weekday_name(weekday: u16) -> &'static str {
        match weekday {
            0 => "Sun",
            1 => "Mon",
            2 => "Tue",
            3 => "Wed",
            4 => "Thu",
            5 => "Fri",
            6 => "Sat",
            _ => "???",
        }
    }

    pub fn full_year(&self) -> u16 {
        if (2000..=2099).contains(&self.year) {
            self.year
        } else {
            2000u16.saturating_add(self.year)
        }
    }

    pub fn year_two_digit(&self) -> u16 {
        if (2000..=2099).contains(&self.year) {
            self.year - 2000
        } else {
            self.year
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(self.year <= 99 || (2000..=2099).contains(&self.year)) {
            return Err(format!(
                "Year D8018 ({}) must be in 0..=99 or 2000..=2099",
                self.year
            ));
        }
        if !(1..=12).contains(&self.month) {
            return Err(format!("Month D8017 ({}) must be in 1..=12", self.month));
        }
        let full_year = self.full_year();
        let max_day = Self::days_in_month(full_year, self.month);
        if self.day < 1 || self.day > max_day {
            return Err(format!(
                "Day D8016 ({}) out of range 1..={} for {:04}-{:02}",
                self.day, max_day, full_year, self.month
            ));
        }
        if self.hour > 23 {
            return Err(format!("Hour D8015 ({}) must be in 0..=23", self.hour));
        }
        if self.minute > 59 {
            return Err(format!("Minute D8014 ({}) must be in 0..=59", self.minute));
        }
        if self.second > 59 {
            return Err(format!("Second D8013 ({}) must be in 0..=59", self.second));
        }
        if self.weekday > 6 {
            return Err(format!(
                "Day of Week D8019 ({}) must be in 0..=6 (Sun..Sat)",
                self.weekday
            ));
        }
        Ok(())
    }

    pub fn format_display(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} ({}) {:02}:{:02}:{:02}",
            self.full_year(),
            self.month,
            self.day,
            Self::weekday_name(self.weekday),
            self.hour,
            self.minute,
            self.second
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FxError {
    Timeout,
    Disconnected,
    Nak,
    MalformedFrame(String),
    ChecksumMismatch {
        expected: u8,
        actual: u8,
    },
    UnexpectedLength {
        expected: usize,
        actual: usize,
    },
    AddressOutOfRange,
    InvalidProgram(String),
    WriteVerifyMismatch {
        offset: usize,
        expected: u8,
        actual: u8,
    },
    Io(String),
}

impl fmt::Display for FxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FxError::Timeout => write!(f, "FX protocol timeout waiting for response"),
            FxError::Disconnected => write!(f, "FX transport disconnected"),
            FxError::Nak => write!(f, "FX device returned NAK (0x15)"),
            FxError::MalformedFrame(msg) => write!(f, "FX malformed frame: {}", msg),
            FxError::ChecksumMismatch { expected, actual } => write!(
                f,
                "FX checksum mismatch: expected 0x{:02X}, got 0x{:02X}",
                expected, actual
            ),
            FxError::UnexpectedLength { expected, actual } => write!(
                f,
                "FX unexpected payload length: expected {} bytes, got {}",
                expected, actual
            ),
            FxError::AddressOutOfRange => write!(f, "FX address or length out of range"),
            FxError::InvalidProgram(msg) => write!(f, "Invalid FX program: {}", msg),
            FxError::WriteVerifyMismatch {
                offset,
                expected,
                actual,
            } => write!(
                f,
                "FX write verification mismatch at offset {}: expected 0x{:02X}, read back 0x{:02X}",
                offset, expected, actual
            ),
            FxError::Io(msg) => write!(f, "FX transport I/O error: {}", msg),
        }
    }
}

impl std::error::Error for FxError {}

/// Firmware status reported by `E0001C001` / `E0001C002` (`M8000..M8007`).
///
/// - Bit 0 (`M8000` RUN monitor bit) set: RUN (e.g., `0x09` on Pico-PLC-FX1N V1.08,
///   `0x0B` on STM32 FX1N Clone).
/// - `0x00 | 0x02 | 0x08 | 0x0A`: STOP.
/// - All other values are represented as `Unknown(u8)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxStatus {
    Run,
    Stop,
    Unknown(u8),
}

impl FxStatus {
    pub fn from_byte(b: u8) -> Self {
        if (b & 0x01) != 0 {
            FxStatus::Run
        } else if matches!(b, 0x00 | 0x02 | 0x08 | 0x0A) {
            FxStatus::Stop
        } else {
            FxStatus::Unknown(b)
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, FxStatus::Run)
    }

    pub fn label(&self) -> String {
        match self {
            FxStatus::Run => "RUN".to_string(),
            FxStatus::Stop => "STOP".to_string(),
            FxStatus::Unknown(b) => format!("UNKNOWN (0x{:02X})", b),
        }
    }
}

/// Snapshot of existing PLC program bytes taken prior to a checked write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxProgramBackup {
    pub model_id: Option<String>,
    pub start_addr: u16,
    pub bytes: Vec<u8>,
    pub checksum: u16,
}

/// Decoded Mitsubishi FX PLC model, firmware version, and hardware specifications
/// derived from `D8000..D8003` and model ID (`00E0202` / `D8001`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxPlcIdentity {
    pub d8001: u16,
    pub series_name: String,
    pub detected_series: Option<crate::ladder::FxSeries>,
    pub firmware_version: String,
    pub memory_steps: Option<u32>,
    pub watchdog_ms: Option<u16>,
    pub memory_type: Option<u16>,
    pub spec_summary: String,
}

impl FxPlcIdentity {
    pub fn from_d8001(d8001: u16) -> Self {
        use crate::ladder::FxSeries;

        let series_code = d8001 / 1000;
        let ver = d8001 % 1000;
        let firmware_version = format!("v{}.{:02}", ver / 100, ver % 100);
        let (series_name, detected_series) = match series_code {
            20 => ("FX0", Some(FxSeries::Fx1n)),
            21 => ("FX0S", Some(FxSeries::Fx1n)),
            22 => ("FX2 / FX2C", Some(FxSeries::Fx1n)),
            23 => ("FX0N", Some(FxSeries::Fx1n)),
            24 => ("FX3U / FX3UC", Some(FxSeries::Fx3u)),
            25 => ("FX2N / FX2NC", Some(FxSeries::Fx1n)),
            26 => ("FX1N / FX1NC", Some(FxSeries::Fx1n)),
            27 => ("FX1S", Some(FxSeries::Fx1n)),
            28 => ("FX3G / FX3GA", Some(FxSeries::Fx3u)),
            29 => ("FX3S", Some(FxSeries::Fx1n)),
            _ => ("Unknown FX", None),
        };
        let spec_summary = match detected_series {
            Some(FxSeries::Fx3u) => {
                "X0..X377 · Y0..Y377 · M0..M7679 · S0..S4095 · T0..T511 · C0..C255 · D0..D7999 · D8000..D8511"
            }
            Some(FxSeries::Fx1n) => {
                "X0..X177 · Y0..Y177 · M0..M1535 · S0..S999 · T0..T255 · C0..C255 · D0..D7999 · D8000..D8255"
            }
            None => "Generic Mitsubishi FX Device Map",
        };
        Self {
            d8001,
            series_name: series_name.to_string(),
            detected_series,
            firmware_version,
            memory_steps: None,
            watchdog_ms: None,
            memory_type: None,
            spec_summary: spec_summary.to_string(),
        }
    }

    pub fn from_model_bytes(bytes: &[u8]) -> Self {
        if bytes.len() >= 2 {
            Self::from_d8001(u16::from_le_bytes([bytes[0], bytes[1]]))
        } else {
            Self::from_d8001(0)
        }
    }

    pub fn short_label(&self) -> String {
        if let Some(steps) = self.memory_steps {
            if steps >= 1000 && steps % 1000 == 0 {
                format!(
                    "{} {} ({}K steps)",
                    self.series_name,
                    self.firmware_version,
                    steps / 1000
                )
            } else {
                format!(
                    "{} {} ({} steps)",
                    self.series_name, self.firmware_version, steps
                )
            }
        } else {
            format!("{} {}", self.series_name, self.firmware_version)
        }
    }

    pub fn memory_type_label(&self) -> &'static str {
        match self.memory_type {
            Some(0x0001) => "EEPROM Cassette",
            Some(0x0002) => "Built-in RAM / Flash",
            Some(0x0004) => "EPROM Cassette",
            Some(0x0010) => "Internal Flash-ROM",
            _ => "Internal Memory",
        }
    }
}

/// Mitsubishi FX3U PLC diagnostics & error code registers (`D8004`, `D8060..D8067`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FxDiagnostics {
    pub error_flag_d8004: u16,
    pub io_error_d8060: u16,
    pub hw_error_d8061: u16,
    pub comm_error_d8063: u16,
    pub param_error_d8064: u16,
    pub syntax_error_d8065: u16,
    pub circuit_error_d8066: u16,
    pub op_error_d8067: u16,
}

impl FxDiagnostics {
    pub fn has_any_error(&self) -> bool {
        self.error_flag_d8004 != 0
            || self.io_error_d8060 != 0
            || self.hw_error_d8061 != 0
            || self.comm_error_d8063 != 0
            || self.param_error_d8064 != 0
            || self.syntax_error_d8065 != 0
            || self.circuit_error_d8066 != 0
            || self.op_error_d8067 != 0
    }

    pub fn decode_error_code(code: u16) -> &'static str {
        match code {
            0 => "Normal (No error)",
            1000..=1099 => "I/O configuration error",
            6101..=6106 => "Hardware / Watchdog / RAM error",
            6301..=6309 => "Serial / RS-485 / Modbus communication error",
            6401..=6409 => "Parameter error",
            6501..=6510 => "Syntax error",
            6601..=6632 => "Circuit / Ladder error",
            6701..=6770 => "Operation error",
            _ => "Unknown FX3U error code",
        }
    }

    pub fn active_errors(&self) -> Vec<(&'static str, u16, &'static str)> {
        let regs = [
            ("D8004", self.error_flag_d8004),
            ("D8060", self.io_error_d8060),
            ("D8061", self.hw_error_d8061),
            ("D8063", self.comm_error_d8063),
            ("D8064", self.param_error_d8064),
            ("D8065", self.syntax_error_d8065),
            ("D8066", self.circuit_error_d8066),
            ("D8067", self.op_error_d8067),
        ];
        regs.into_iter()
            .filter(|&(_, code)| code != 0)
            .map(|(name, code)| (name, code, Self::decode_error_code(code)))
            .collect()
    }
}

/// Map a canonical Mitsubishi FX device name (`Y0..Y377`, `M0..M511`, `S0..S999`, `T0..T255`,
/// `C0..C255`) to its 16-bit FX Force ON/OFF (`'7'`/`'8'`) protocol bit address.
pub fn fx_force_bit_address(device: &str) -> Option<u16> {
    let upper = device.trim().to_ascii_uppercase();
    let mut chars = upper.chars();
    let prefix = chars.next()?;
    let rest = chars.as_str();
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    match prefix {
        'Y' => {
            if rest.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let n = u16::from_str_radix(rest, 8).ok()?;
            if n <= 0o377 {
                Some(0x0500 + n)
            } else {
                None
            }
        }
        'M' => {
            let n = rest.parse::<u16>().ok()?;
            if n <= 511 {
                Some(0x0800 + n)
            } else {
                None
            }
        }
        'S' => {
            let n = rest.parse::<u16>().ok()?;
            if n <= 999 {
                Some(n)
            } else {
                None
            }
        }
        'T' => {
            let n = rest.parse::<u16>().ok()?;
            if n <= 255 {
                Some(0x0600 + n)
            } else {
                None
            }
        }
        'C' => {
            let n = rest.parse::<u16>().ok()?;
            if n <= 255 {
                Some(0x0E00 + n)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Result returned by [`FxClient::write_program_checked`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxWriteReport {
    pub bytes_written: usize,
    pub backup: Option<FxProgramBackup>,
    pub warnings: Vec<String>,
}

/// Real-time progress update emitted during chunked FX program upload or download.
#[derive(Debug, Clone, PartialEq)]
pub struct FxTransferProgress {
    pub stage: String,
    pub bytes_done: usize,
    pub bytes_total: usize,
    pub fraction: f32,
}

/// Compute simple 16-bit wrapping sum checksum for backup integrity metadata.
pub fn compute_backup_checksum(bytes: &[u8]) -> u16 {
    bytes
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(u16::from(b)))
}

/// Compute FX frame checksum: `(sum(body bytes) + ETX) & 0xFF`.
///
/// Includes `ETX` (`0x03`), excludes `STX` (`0x02`).
pub fn compute_checksum(body: &[u8]) -> u8 {
    let sum: u32 = body.iter().map(|&b| u32::from(b)).sum::<u32>() + u32::from(FX_ETX);
    (sum & 0xFF) as u8
}

/// Encode bytes as uppercase ASCII hexadecimal string.
pub fn encode_hex_upper(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn hex_nibble(b: u8) -> Result<u8, FxError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        _ => Err(FxError::MalformedFrame(format!(
            "invalid ASCII hex byte 0x{:02X}",
            b
        ))),
    }
}

/// Decode pairs of ASCII hex characters into raw bytes.
pub fn decode_hex(ascii: &[u8]) -> Result<Vec<u8>, FxError> {
    if ascii.len() % 2 != 0 {
        return Err(FxError::MalformedFrame(format!(
            "odd ASCII hex length: {}",
            ascii.len()
        )));
    }
    let mut out = Vec::with_capacity(ascii.len() / 2);
    for pair in ascii.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

/// Encode an FX ASCII frame: `STX + body + ETX + 2 uppercase ASCII hex checksum bytes`.
pub fn encode_frame(body: &[u8]) -> Vec<u8> {
    let checksum = compute_checksum(body);
    let checksum_hex = encode_hex_upper(&[checksum]);
    let mut frame = Vec::with_capacity(body.len() + 4);
    frame.push(FX_STX);
    frame.extend_from_slice(body);
    frame.push(FX_ETX);
    frame.extend_from_slice(checksum_hex.as_bytes());
    frame
}

/// Decode and validate an FX ASCII frame, returning the inner ASCII body bytes.
pub fn decode_frame(frame: &[u8]) -> Result<Vec<u8>, FxError> {
    if frame.len() < 4 {
        return Err(FxError::MalformedFrame(format!(
            "frame too short ({} bytes)",
            frame.len()
        )));
    }
    if frame[0] != FX_STX {
        return Err(FxError::MalformedFrame(format!(
            "missing STX (0x02), got 0x{:02X}",
            frame[0]
        )));
    }
    let etx_idx = frame.len() - 3;
    if frame[etx_idx] != FX_ETX {
        return Err(FxError::MalformedFrame(format!(
            "missing ETX (0x03) before checksum, got 0x{:02X}",
            frame[etx_idx]
        )));
    }
    let body = &frame[1..etx_idx];
    let hi = hex_nibble(frame[frame.len() - 2])?;
    let lo = hex_nibble(frame[frame.len() - 1])?;
    let actual = (hi << 4) | lo;
    let expected = compute_checksum(body);
    if actual != expected {
        return Err(FxError::ChecksumMismatch { expected, actual });
    }
    Ok(body.to_vec())
}

/// Abstract byte-stream transport for [`FxClient`].
pub trait FxTransport {
    fn write_all(&mut self, data: &[u8]) -> Result<(), FxError>;

    /// Read available bytes into `buf`. Return `Ok(0)` on per-read timeout (no data yet),
    /// `Err(FxError::Disconnected)` or `Err(FxError::Io(_))` on link failure.
    fn read_some(&mut self, buf: &mut [u8]) -> Result<usize, FxError>;

    fn drain(&mut self) {}
}

/// Synchronous, serialized FX1N/FX3U protocol client over any [`FxTransport`].
pub struct FxClient<T: FxTransport> {
    transport: T,
    max_empty_reads: usize,
    skip_enq_on_reads: bool,
}

impl<T: FxTransport> FxClient<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            max_empty_reads: DEFAULT_MAX_EMPTY_READS,
            skip_enq_on_reads: false,
        }
    }

    pub fn with_max_empty_reads(transport: T, max_empty_reads: usize) -> Self {
        Self {
            transport,
            max_empty_reads: max_empty_reads.max(1),
            skip_enq_on_reads: false,
        }
    }

    pub fn set_fast_reads(&mut self, enabled: bool) {
        self.skip_enq_on_reads = enabled;
    }

    pub fn fast_reads(&self) -> bool {
        self.skip_enq_on_reads
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_inner(self) -> T {
        self.transport
    }

    fn read_ack(&mut self) -> Result<(), FxError> {
        let mut buf = [0u8; 1];
        let mut empty_reads = 0usize;
        loop {
            match self.transport.read_some(&mut buf)? {
                0 => {
                    empty_reads += 1;
                    if empty_reads >= self.max_empty_reads {
                        return Err(FxError::Timeout);
                    }
                }
                _ => match buf[0] {
                    FX_ACK => return Ok(()),
                    FX_NAK => return Err(FxError::Nak),
                    other => {
                        return Err(FxError::MalformedFrame(format!(
                            "expected ACK (0x06), got 0x{:02X}",
                            other
                        )));
                    }
                },
            }
        }
    }

    fn read_framed_reply(&mut self, max_body_len: usize) -> Result<Vec<u8>, FxError> {
        let max_frame_len = max_body_len
            .checked_add(4)
            .ok_or(FxError::AddressOutOfRange)?;
        let mut frame = Vec::with_capacity(max_frame_len.min(256));
        let mut empty_reads = 0usize;
        let mut etx_pos: Option<usize> = None;

        loop {
            if let Some(pos) = etx_pos {
                let target_len = pos + 3;
                if frame.len() == target_len {
                    return decode_frame(&frame);
                }
                if frame.len() > target_len {
                    return Err(FxError::MalformedFrame(format!(
                        "trailing bytes after checksum ({} > {})",
                        frame.len(),
                        target_len
                    )));
                }
            } else if frame.len() >= max_frame_len {
                return Err(FxError::MalformedFrame(format!(
                    "frame exceeded maximum length of {} bytes without ETX",
                    max_frame_len
                )));
            }

            let remaining = if let Some(pos) = etx_pos {
                (pos + 3) - frame.len()
            } else {
                max_frame_len - frame.len()
            };

            let mut chunk = [0u8; 64];
            let to_read = remaining.min(chunk.len());
            let n = self.transport.read_some(&mut chunk[..to_read])?;
            if n == 0 {
                empty_reads += 1;
                if empty_reads >= self.max_empty_reads {
                    return Err(FxError::Timeout);
                }
                continue;
            }
            empty_reads = 0;

            let prev_len = frame.len();
            frame.extend_from_slice(&chunk[..n]);

            if prev_len == 0 && !frame.is_empty() {
                if frame[0] == FX_NAK {
                    return Err(FxError::Nak);
                }
                if frame[0] != FX_STX {
                    return Err(FxError::MalformedFrame(format!(
                        "expected STX (0x02) at start of reply, got 0x{:02X}",
                        frame[0]
                    )));
                }
            }

            if etx_pos.is_none() {
                if let Some(rel) = frame[1..].iter().position(|&b| b == FX_ETX) {
                    etx_pos = Some(1 + rel);
                }
            }
        }
    }

    /// Perform ENQ -> ACK handshake.
    pub fn handshake(&mut self) -> Result<(), FxError> {
        self.transport.write_all(&[FX_ENQ])?;
        self.read_ack()
    }

    fn send_framed_read_inner(
        &mut self,
        body: &[u8],
        expected_data_bytes: usize,
    ) -> Result<Vec<u8>, FxError> {
        let request = encode_frame(body);
        self.transport.write_all(&request)?;
        // Allow slightly more than expected_data_bytes * 2 so oversized replies produce
        // `UnexpectedLength` rather than `MalformedFrame`.
        let max_body_len = (expected_data_bytes * 2).max(FX_MAX_CHUNK_BYTES * 2) + 32;
        let reply_body = self.read_framed_reply(max_body_len)?;
        let decoded = decode_hex(&reply_body)?;
        if decoded.len() != expected_data_bytes {
            return Err(FxError::UnexpectedLength {
                expected: expected_data_bytes,
                actual: decoded.len(),
            });
        }
        Ok(decoded)
    }

    /// Execute a framed read command (`ENQ/ACK` -> framed request -> framed ASCII hex reply).
    ///
    /// When [`Self::fast_reads`] is enabled, sends the framed read directly without a preceding
    /// `ENQ/ACK` handshake and falls back once to `ENQ/ACK` + retry on non-fatal errors.
    pub fn send_framed_read(
        &mut self,
        body: &[u8],
        expected_data_bytes: usize,
    ) -> Result<Vec<u8>, FxError> {
        if self.skip_enq_on_reads {
            match self.send_framed_read_inner(body, expected_data_bytes) {
                Ok(v) => Ok(v),
                Err(e @ FxError::Disconnected) | Err(e @ FxError::Io(_)) => Err(e),
                Err(_) => {
                    self.transport.drain();
                    self.handshake()?;
                    self.send_framed_read_inner(body, expected_data_bytes)
                }
            }
        } else {
            self.handshake()?;
            self.send_framed_read_inner(body, expected_data_bytes)
        }
    }

    /// Execute a framed write/control command (`ENQ/ACK` -> framed request -> `ACK`).
    pub fn send_framed_control(&mut self, body: &[u8]) -> Result<(), FxError> {
        self.handshake()?;
        let request = encode_frame(body);
        self.transport.write_all(&request)?;
        self.read_ack()
    }

    /// Read 2-byte FX model identifier (`00E0202`, observed `62 66` on Pico FX1N).
    pub fn read_model_id(&mut self) -> Result<Vec<u8>, FxError> {
        self.send_framed_read(b"00E0202", 2)
    }

    /// Decode PLC identity from `model_id_bytes` (`00E0202`) and enrich with a best-effort
    /// read of `D8000..D8003` (`E000E0008`). Never fails on older clones where `E000E0008`
    /// might return NAK.
    pub fn read_plc_identity(&mut self, model_id_bytes: &[u8]) -> FxPlcIdentity {
        let mut id = FxPlcIdentity::from_model_bytes(model_id_bytes);
        if let Ok(raw) = self.send_framed_read(b"E000E0008", 8) {
            if raw.len() == 8 {
                let d8000 = u16::from_le_bytes([raw[0], raw[1]]);
                let d8001 = u16::from_le_bytes([raw[2], raw[3]]);
                let d8002 = u16::from_le_bytes([raw[4], raw[5]]);
                let d8003 = u16::from_le_bytes([raw[6], raw[7]]);
                if d8000 > 0 {
                    id.watchdog_ms = Some(d8000);
                }
                if id.d8001 == 0 && d8001 > 0 {
                    id = FxPlcIdentity::from_d8001(d8001);
                    if d8000 > 0 {
                        id.watchdog_ms = Some(d8000);
                    }
                }
                if (1..=128).contains(&d8002) {
                    id.memory_steps = Some(u32::from(d8002) * 1000);
                }
                if d8003 > 0 {
                    id.memory_type = Some(d8003);
                }
            }
        }
        id
    }

    /// Read `1..=32` raw protocol bytes starting at protocol byte address `addr`.
    pub fn read_bytes(&mut self, addr: u16, len: u8) -> Result<Vec<u8>, FxError> {
        if len == 0 || usize::from(len) > FX_MAX_CHUNK_BYTES {
            return Err(FxError::AddressOutOfRange);
        }
        let body = format!("0{:04X}{:02X}", addr, len);
        self.send_framed_read(body.as_bytes(), usize::from(len))
    }

    /// Read 16-bit data register `D0` (`0100002`, little-endian).
    pub fn read_d0(&mut self) -> Result<u16, FxError> {
        let bytes = self.send_framed_read(b"0100002", 2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    /// Poll data registers `D0..D31` via FX2N extended read commands:
    /// - `E00400020`: `D0..D15` (protocol addr `0x4000`, 32 bytes = 16 × 16-bit LE words)
    /// - `E00402020`: `D16..D31` (protocol addr `0x4020`, 32 bytes = 16 × 16-bit LE words)
    /// Hardware-verified on Pico-PLC-FX1N V1.08.
    pub fn poll_data_registers(&mut self) -> Result<[i16; 32], FxError> {
        let lo = self.send_framed_read(b"E00400020", 32)?;
        let hi = self.send_framed_read(b"E00402020", 32)?;
        let mut out = [0i16; 32];
        for (i, chunk) in lo.chunks_exact(2).enumerate() {
            out[i] = i16::from_le_bytes([chunk[0], chunk[1]]);
        }
        for (i, chunk) in hi.chunks_exact(2).enumerate() {
            out[16 + i] = i16::from_le_bytes([chunk[0], chunk[1]]);
        }
        Ok(out)
    }

    /// Poll special communication registers `D8120..D8130` via FX2N extended read command:
    /// - `E000EF016`: `D8120..D8130` (protocol addr `0x0EF0`, 22 bytes = 11 × 16-bit LE words)
    /// Hardware-verified on Pico-PLC-FX1N V1.08.
    pub fn poll_special_comm_registers(&mut self) -> Result<[u16; 11], FxError> {
        let bytes = self.send_framed_read(b"E000EF016", 22)?;
        let mut out = [0u16; 11];
        for (i, chunk) in bytes.chunks_exact(2).enumerate() {
            out[i] = u16::from_le_bytes([chunk[0], chunk[1]]);
        }
        Ok(out)
    }

    /// Poll X input bytes (`E00024003`, protocol byte address `0x0240`, 3 bytes little-endian).
    ///
    /// Bits `0..7` = `X0..X7`, bits `8..15` = `X10..X17`, bits `16..23` = `X20..X27` (24 octal inputs).
    /// Hardware-verified on Pico-PLC-FX1N V1.08 and STM32 FX1N Clone.
    pub fn poll_inputs(&mut self) -> Result<u32, FxError> {
        let bytes = self.send_framed_read(b"E00024003", 3)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]))
    }

    /// Poll Y output bytes (`E00018002`, protocol byte address `0x0180`, little-endian 16-bit word, Y0..Y17).
    /// Hardware-verified on Pico-PLC-FX1N V1.08 and STM32 FX1N Clone.
    pub fn poll_outputs(&mut self) -> Result<u16, FxError> {
        let bytes = self.send_framed_read(b"E00018002", 2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    /// Poll internal relay M0..M63 bytes (`E00010008`, protocol byte address `0x0100`, 8 bytes).
    /// Bit `k` of byte `i` corresponds to `M(i*8 + k)`.
    pub fn poll_markers(&mut self) -> Result<[u8; 8], FxError> {
        let bytes = self.send_framed_read(b"E00010008", 8)?;
        let mut out = [0u8; 8];
        out.copy_from_slice(&bytes);
        Ok(out)
    }

    /// Poll timer T0..T15 contact (done) bits (`E00020002`, protocol byte address `0x0200`, 2 bytes LE).
    /// Hardware-verified on Pico-PLC-FX1N V1.08 and STM32 FX1N Clone.
    pub fn poll_timer_contacts(&mut self) -> Result<u16, FxError> {
        let bytes = self.send_framed_read(b"E00020002", 2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    /// Poll timer `T0..T(count-1)` current values via FX2N/FX3U extended read (`E001000<len>`,
    /// protocol byte address `0x1000`, `count.clamp(1, 16) * 2` bytes = little-endian `u16` K-ticks),
    /// leaving remaining entries `0`. Uses extended read (`E00`) so FX3U clones read timer current
    /// values at `0x1000` instead of data registers `D0..`.
    pub fn poll_timer_values_count(&mut self, count: usize) -> Result<[u16; 16], FxError> {
        let n = count.clamp(1, 16);
        let body = format!("E001000{:02X}", n * 2);
        let bytes = self.send_framed_read(body.as_bytes(), n * 2)?;
        let mut out = [0u16; 16];
        for (i, chunk) in bytes.chunks_exact(2).enumerate() {
            out[i] = u16::from_le_bytes([chunk[0], chunk[1]]);
        }
        Ok(out)
    }

    /// Poll timer T0..T15 current values (`E00100020`, protocol byte address `0x1000`, 32 bytes = 16 × little-endian `u16` K-ticks).
    /// Hardware-verified on Pico-PLC-FX1N V1.08 and FX3U clones.
    pub fn poll_timer_values(&mut self) -> Result<[u16; 16], FxError> {
        self.poll_timer_values_count(16)
    }

    /// Poll counter C0..C15 contact (done) bits (`E0001E002`, protocol byte address `0x01E0`, 2 bytes LE).
    pub fn poll_counter_contacts(&mut self) -> Result<u16, FxError> {
        let bytes = self.send_framed_read(b"E0001E002", 2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    /// Poll counter C0..C15 current values (`00A0020`, protocol byte address `0x0A00`, 32 bytes = 16 × u16 LE).
    pub fn poll_counter_values(&mut self) -> Result<[u16; 16], FxError> {
        let bytes = self.send_framed_read(b"00A0020", 32)?;
        let mut out = [0u16; 16];
        for (i, chunk) in bytes.chunks_exact(2).enumerate() {
            out[i] = u16::from_le_bytes([chunk[0], chunk[1]]);
        }
        Ok(out)
    }

    /// Poll candidate Y output byte (`000A001`).
    ///
    /// **UNVERIFIED:** On tested Pico-PLC-FX1N V1.08 firmware, `000A001` returned `0x00`
    /// even when `M8013 -> Y0` physically toggled GPIO15. Prefer [`Self::poll_outputs`]
    /// (`E00018002`).
    pub fn poll_outputs_unverified(&mut self) -> Result<u8, FxError> {
        let bytes = self.send_framed_read(b"000A001", 1)?;
        Ok(bytes[0])
    }

    /// Poll special relay byte M8008–M8015 by reading 2 bytes from even address `0x01C0`
    /// (`E0001C002`) and returning `bytes[1]` (avoids odd-address `001C101` bug on FX1N clones).
    /// Bit 4 = M8012 (100 ms clock), Bit 5 = M8013 (1 s clock).
    pub fn poll_special_m8008_m8015(&mut self) -> Result<u8, FxError> {
        let bytes = self.send_framed_read(b"E0001C002", 2)?;
        Ok(bytes[1])
    }

    /// Read firmware RUN/STOP status (`M8000..M8007`) and special relay byte (`M8008..M8015`)
    /// in a single 2-byte extended read (`E0001C002`).
    /// Hardware-verified on Pico-PLC-FX1N (`09 20`) and STM32 FX1N Clone (`0B 50`).
    pub fn read_status_and_special(&mut self) -> Result<(FxStatus, u8), FxError> {
        let bytes = self.send_framed_read(b"E0001C002", 2)?;
        Ok((FxStatus::from_byte(bytes[0]), bytes[1]))
    }

    /// Read firmware RUN/STOP status byte (`E0001C001`).
    pub fn read_status(&mut self) -> Result<FxStatus, FxError> {
        let bytes = self.send_framed_read(b"E0001C001", 1)?;
        Ok(FxStatus::from_byte(bytes[0]))
    }

    /// Read `len` bytes starting at `start_addr` using chunked `E01` frames (max 32 bytes/chunk),
    /// calling `on_chunk(bytes_done, len)` after each chunk.
    fn read_program_region_with_progress<F>(
        &mut self,
        start_addr: u16,
        len: usize,
        mut on_chunk: F,
    ) -> Result<Vec<u8>, FxError>
    where
        F: FnMut(usize, usize),
    {
        let len_u16 = u16::try_from(len).map_err(|_| FxError::AddressOutOfRange)?;
        start_addr
            .checked_add(len_u16)
            .ok_or(FxError::AddressOutOfRange)?;

        let mut out = Vec::with_capacity(len);
        let mut remaining = len;
        let mut cur_addr = start_addr;
        while remaining > 0 {
            let chunk_len = remaining.min(FX_MAX_CHUNK_BYTES);
            let body = format!("E01{:04X}{:02X}", cur_addr, chunk_len);
            let chunk = self.send_framed_read(body.as_bytes(), chunk_len)?;
            out.extend_from_slice(&chunk);
            remaining -= chunk_len;
            cur_addr = cur_addr
                .checked_add(chunk_len as u16)
                .ok_or(FxError::AddressOutOfRange)?;
            on_chunk(out.len(), len);
        }
        Ok(out)
    }

    /// Read `len` bytes starting at `start_addr` using chunked `E01` frames (max 32 bytes/chunk).
    fn read_program_region(&mut self, start_addr: u16, len: usize) -> Result<Vec<u8>, FxError> {
        self.read_program_region_with_progress(start_addr, len, |_, _| {})
    }

    /// Write `data` starting at `start_addr` using chunked `E11` frames (max 32 bytes/chunk),
    /// calling `on_chunk(written, data.len())` after each chunk.
    fn write_program_region_with_progress<F>(
        &mut self,
        start_addr: u16,
        data: &[u8],
        mut on_chunk: F,
    ) -> Result<(), FxError>
    where
        F: FnMut(usize, usize),
    {
        let len_u16 = u16::try_from(data.len()).map_err(|_| FxError::AddressOutOfRange)?;
        start_addr
            .checked_add(len_u16)
            .ok_or(FxError::AddressOutOfRange)?;

        let mut offset = 0usize;
        while offset < data.len() {
            let chunk_len = (data.len() - offset).min(FX_MAX_CHUNK_BYTES);
            let chunk = &data[offset..offset + chunk_len];
            let addr = start_addr
                .checked_add(offset as u16)
                .ok_or(FxError::AddressOutOfRange)?;
            let body = format!(
                "E11{:04X}{:02X}{}",
                addr,
                chunk.len(),
                encode_hex_upper(chunk)
            );
            self.send_framed_control(body.as_bytes())?;
            offset += chunk_len;
            on_chunk(offset, data.len());
        }
        Ok(())
    }

    /// Write `data` starting at `start_addr` using chunked `E11` frames (max 32 bytes/chunk).
    fn write_program_region(&mut self, start_addr: u16, data: &[u8]) -> Result<(), FxError> {
        self.write_program_region_with_progress(start_addr, data, |_, _| {})
    }

    /// Read `len` bytes from program memory starting at `FX_PROGRAM_START_ADDR + offset`.
    pub fn read_program(&mut self, offset: u16, len: usize) -> Result<Vec<u8>, FxError> {
        let end_offset = usize::from(offset)
            .checked_add(len)
            .ok_or(FxError::AddressOutOfRange)?;
        if end_offset > FX_MAX_PROGRAM_BYTES {
            return Err(FxError::AddressOutOfRange);
        }
        let start_addr = FX_PROGRAM_START_ADDR
            .checked_add(offset)
            .ok_or(FxError::AddressOutOfRange)?;
        self.read_program_region(start_addr, len)
    }

    /// Read program memory in chunks from offset 0 up to `max_bytes.min(FX_MAX_PROGRAM_BYTES)`,
    /// stopping and truncating immediately after the first 16-bit aligned `END` (`0F 00`) word.
    pub fn read_program_until_end(&mut self, max_bytes: usize) -> Result<Vec<u8>, FxError> {
        self.read_program_until_end_with_progress(max_bytes, |_| {})
    }

    /// Like [`Self::read_program_until_end`], invoking `on_progress` with real-time chunk updates.
    pub fn read_program_until_end_with_progress<F>(
        &mut self,
        max_bytes: usize,
        mut on_progress: F,
    ) -> Result<Vec<u8>, FxError>
    where
        F: FnMut(FxTransferProgress),
    {
        let limit = max_bytes.min(FX_MAX_PROGRAM_BYTES);
        let mut out = Vec::new();
        let mut offset: u16 = 0;

        on_progress(FxTransferProgress {
            stage: "Reading program from PLC...".to_string(),
            bytes_done: 0,
            bytes_total: 0,
            fraction: 0.08,
        });

        while (offset as usize) < limit {
            let chunk_len = (limit - offset as usize).min(FX_MAX_CHUNK_BYTES);
            let chunk = self.read_program(offset, chunk_len)?;
            let base_len = out.len();
            out.extend_from_slice(&chunk);

            // Scan newly appended bytes on 16-bit word boundaries for END (0x0F, 0x00).
            let scan_start = base_len & !1;
            let mut idx = scan_start;
            while idx + 1 < out.len() {
                if out[idx] == 0x0F && out[idx + 1] == 0x00 {
                    out.truncate(idx + 2);
                    let frac = (0.10 + 0.82 * (1.0 - (-(out.len() as f32) / 256.0).exp()))
                        .clamp(0.10, 0.94);
                    on_progress(FxTransferProgress {
                        stage: format!("Reading program ({} bytes)...", out.len()),
                        bytes_done: out.len(),
                        bytes_total: 0,
                        fraction: frac,
                    });
                    on_progress(FxTransferProgress {
                        stage: "Decompiling program...".to_string(),
                        bytes_done: out.len(),
                        bytes_total: out.len(),
                        fraction: 0.98,
                    });
                    return Ok(out);
                }
                idx += 2;
            }

            let frac =
                (0.10 + 0.82 * (1.0 - (-(out.len() as f32) / 256.0).exp())).clamp(0.10, 0.94);
            on_progress(FxTransferProgress {
                stage: format!("Reading program ({} bytes)...", out.len()),
                bytes_done: out.len(),
                bytes_total: 0,
                fraction: frac,
            });

            offset = offset
                .checked_add(chunk_len as u16)
                .ok_or(FxError::AddressOutOfRange)?;
        }

        on_progress(FxTransferProgress {
            stage: "Decompiling program...".to_string(),
            bytes_done: out.len(),
            bytes_total: out.len(),
            fraction: 0.98,
        });
        Ok(out)
    }

    /// Read the 92-byte PLC Parameter Header (`0x8000..0x805B`).
    pub fn read_parameter_header(&mut self) -> Result<FxParameterHeader, FxError> {
        let bytes = self.read_program_region(FX_PARAM_START_ADDR, FX_PARAM_HEADER_LEN)?;
        FxParameterHeader::from_bytes(&bytes).map_err(FxError::InvalidProgram)
    }

    /// Validate, back up, unlock (`E7760E`), write (`E11`), commit (`E8760E` + `B`), and read-back verify a Ladder program.
    ///
    /// Never auto-retries writes on timeout or error.
    pub fn write_program_checked(&mut self, program_bytes: &[u8]) -> Result<FxWriteReport, FxError> {
        self.write_program_checked_with_header(program_bytes, None)
    }

    /// Like `write_program_checked`, optionally supplying a custom 92-byte PLC Parameter Header
    /// (`0x8000..0x805B`) instead of preserving the existing header on the PLC.
    pub fn write_program_checked_with_header(
        &mut self,
        program_bytes: &[u8],
        custom_header: Option<&FxParameterHeader>,
    ) -> Result<FxWriteReport, FxError> {
        self.write_program_checked_with_progress(program_bytes, custom_header, |_| {})
    }

    /// Like [`Self::write_program_checked_with_header`], invoking `on_progress` with real-time
    /// stage and chunk progress updates.
    pub fn write_program_checked_with_progress<F>(
        &mut self,
        program_bytes: &[u8],
        custom_header: Option<&FxParameterHeader>,
        mut on_progress: F,
    ) -> Result<FxWriteReport, FxError>
    where
        F: FnMut(FxTransferProgress),
    {
        if program_bytes.is_empty() {
            return Err(FxError::InvalidProgram(
                "program must not be empty".to_string(),
            ));
        }
        if program_bytes.len() % 2 != 0 {
            return Err(FxError::InvalidProgram(format!(
                "program length {} must be an even number of bytes",
                program_bytes.len()
            )));
        }
        if program_bytes.len() > FX_MAX_PROGRAM_BYTES {
            return Err(FxError::InvalidProgram(format!(
                "program length {} exceeds maximum {} bytes",
                program_bytes.len(),
                FX_MAX_PROGRAM_BYTES
            )));
        }
        if !program_bytes.ends_with(&[0x0F, 0x00]) {
            return Err(FxError::InvalidProgram(
                "program must end with END instruction (0F 00)".to_string(),
            ));
        }

        let mut warnings = Vec::new();
        if program_bytes.len() > FX_MAX_CHUNK_BYTES {
            warnings.push(format!(
                "Program size ({} bytes) exceeds {} bytes; single-frame writes were tested up to {} bytes on Pico FX1N/FX3U.",
                program_bytes.len(),
                FX_MAX_CHUNK_BYTES,
                FX_MAX_CHUNK_BYTES
            ));
        }

        if let Some(hdr) = custom_header {
            let hdr_warns = hdr.validate().map_err(FxError::InvalidProgram)?;
            warnings.extend(hdr_warns);
        }

        let prog_len = program_bytes.len();
        on_progress(FxTransferProgress {
            stage: "Backing up existing program...".to_string(),
            bytes_done: 0,
            bytes_total: prog_len,
            fraction: 0.08,
        });

        // Best-effort backup before writing.
        let model_id = match self.read_model_id() {
            Ok(bytes) => Some(encode_hex_upper(&bytes)),
            Err(FxError::Disconnected) => return Err(FxError::Disconnected),
            Err(_) => None,
        };
        let backup_len = prog_len
            .max(FX_MAX_CHUNK_BYTES)
            .min(FX_MAX_PROGRAM_BYTES);
        let backup = match self.read_program(0, backup_len) {
            Ok(bytes) => Some(FxProgramBackup {
                model_id,
                start_addr: FX_PROGRAM_START_ADDR,
                checksum: compute_backup_checksum(&bytes),
                bytes,
            }),
            Err(FxError::Disconnected) => return Err(FxError::Disconnected),
            Err(_) => {
                warnings.push(
                    "Could not read existing program backup before writing.".to_string(),
                );
                None
            }
        };

        // Determine the 92-byte PLC Parameter Header (`0x8000..0x805B`) to write before `0x805C`.
        // Pico-PLC-FX1N firmware only commits `/ladder.txt` to LittleFS on `'B'` when cumulative
        // `E11` bytes written > 116 (92 + >=32 = >=124 > 116).
        let param_header: Vec<u8> = match custom_header {
            Some(hdr) => hdr.to_bytes().to_vec(),
            None => self.read_program_region(FX_PARAM_START_ADDR, FX_PARAM_HEADER_LEN)?,
        };

        // Pad short programs to at least FX_MIN_FLASH_WRITE_LEN (32 bytes) with 0xFF so
        // 92 + padded_program.len() >= 124 > 116 and stale bytes after END are cleared.
        let mut padded_program = program_bytes.to_vec();
        if padded_program.len() < FX_MIN_FLASH_WRITE_LEN {
            padded_program.resize(FX_MIN_FLASH_WRITE_LEN, 0xFF);
        }

        // GX Works2 program-write unlock command before E11 chunk writes.
        on_progress(FxTransferProgress {
            stage: "Unlocking PLC program memory...".to_string(),
            bytes_done: 0,
            bytes_total: prog_len,
            fraction: 0.18,
        });
        self.send_framed_control(b"E7760E")?;

        // Write 92-byte parameter header at 0x8000..0x805B, then Ladder program at 0x805C.
        self.write_program_region_with_progress(
            FX_PARAM_START_ADDR,
            &param_header,
            |done, total| {
                let ratio = if total == 0 {
                    1.0
                } else {
                    done as f32 / total as f32
                };
                on_progress(FxTransferProgress {
                    stage: "Writing PLC parameter header...".to_string(),
                    bytes_done: done,
                    bytes_total: total,
                    fraction: (0.20 + 0.12 * ratio).clamp(0.20, 0.32),
                });
            },
        )?;
        self.write_program_region_with_progress(
            FX_PROGRAM_START_ADDR,
            &padded_program,
            |done, total| {
                let ratio = if total == 0 {
                    1.0
                } else {
                    done as f32 / total as f32
                };
                on_progress(FxTransferProgress {
                    stage: "Writing Ladder program...".to_string(),
                    bytes_done: done.min(prog_len),
                    bytes_total: prog_len,
                    fraction: (0.32 + 0.40 * ratio).clamp(0.32, 0.72),
                });
            },
        )?;

        // Commit sequence observed in Pico-PLC-FX1N traces.
        on_progress(FxTransferProgress {
            stage: "Committing to Flash...".to_string(),
            bytes_done: prog_len,
            bytes_total: prog_len,
            fraction: 0.75,
        });
        self.send_framed_control(b"E8760E")?;
        self.send_framed_control(b"B")?;

        // When a custom header was written, read back and verify every header byte.
        if custom_header.is_some() {
            let hdr_readback =
                self.read_program_region(FX_PARAM_START_ADDR, FX_PARAM_HEADER_LEN)?;
            for (i, (&expected, &actual)) in param_header.iter().zip(hdr_readback.iter()).enumerate()
            {
                if expected != actual {
                    return Err(FxError::WriteVerifyMismatch {
                        offset: i,
                        expected,
                        actual,
                    });
                }
            }
        }

        // Read back every written program byte and verify exact match.
        let readback = self.read_program_region_with_progress(
            FX_PROGRAM_START_ADDR,
            prog_len,
            |done, total| {
                let ratio = if total == 0 {
                    1.0
                } else {
                    done as f32 / total as f32
                };
                on_progress(FxTransferProgress {
                    stage: "Verifying readback...".to_string(),
                    bytes_done: done,
                    bytes_total: total,
                    fraction: (0.78 + 0.17 * ratio).clamp(0.78, 0.95),
                });
            },
        )?;
        for (i, (&expected, &actual)) in program_bytes.iter().zip(readback.iter()).enumerate() {
            if expected != actual {
                return Err(FxError::WriteVerifyMismatch {
                    offset: i,
                    expected,
                    actual,
                });
            }
        }

        on_progress(FxTransferProgress {
            stage: "Readback verified".to_string(),
            bytes_done: prog_len,
            bytes_total: prog_len,
            fraction: 0.96,
        });

        Ok(FxWriteReport {
            bytes_written: prog_len,
            backup,
            warnings,
        })
    }

    /// Write a 92-byte PLC Parameter Header (`0x8000..0x805B`) while preserving the existing
    /// Ladder program at `0x805C` so LittleFS `/ladder.txt` commits cleanly (`92 + >=32 > 116`).
    pub fn write_parameter_header_checked(
        &mut self,
        header: &FxParameterHeader,
    ) -> Result<(), FxError> {
        let _warnings = header.validate().map_err(FxError::InvalidProgram)?;
        let header_bytes = header.to_bytes();

        // Preserve existing Ladder program at 0x805C (fall back to minimal END if empty).
        let mut existing_prog = match self.read_program_until_end(FX_MAX_PROGRAM_BYTES) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            Ok(_) => vec![0x0F, 0x00],
            Err(FxError::Disconnected) => return Err(FxError::Disconnected),
            Err(_) => vec![0x0F, 0x00],
        };
        if existing_prog.len() < FX_MIN_FLASH_WRITE_LEN {
            existing_prog.resize(FX_MIN_FLASH_WRITE_LEN, 0xFF);
        }

        self.send_framed_control(b"E7760E")?;
        self.write_program_region(FX_PARAM_START_ADDR, &header_bytes)?;
        self.write_program_region(FX_PROGRAM_START_ADDR, &existing_prog)?;
        self.send_framed_control(b"E8760E")?;
        self.send_framed_control(b"B")?;

        // Read back 92 bytes at 0x8000 and verify exact match.
        let readback = self.read_program_region(FX_PARAM_START_ADDR, FX_PARAM_HEADER_LEN)?;
        for (i, (&expected, &actual)) in header_bytes.iter().zip(readback.iter()).enumerate() {
            if expected != actual {
                return Err(FxError::WriteVerifyMismatch {
                    offset: i,
                    expected,
                    actual,
                });
            }
        }
        Ok(())
    }

    /// Read the FX3U Real-Time Clock registers `D8013..D8019` (`E000E1A0E`, 14 bytes).
    pub fn read_rtc(&mut self) -> Result<FxRtcDateTime, FxError> {
        let bytes = self.send_framed_read(b"E000E1A0E", FX_RTC_BYTE_LEN)?;
        FxRtcDateTime::from_bytes(&bytes)
    }

    /// Set the FX3U Real-Time Clock (`D8013..D8019`) using the hardware-verified M8015 handshake:
    /// `E70F0E` (Force ON M8015) -> `E100E1A0E<28 hex>` -> `E80F0E` (Force OFF M8015) -> `E000E1A0E` readback.
    pub fn write_rtc_checked(&mut self, rtc: &FxRtcDateTime) -> Result<FxRtcDateTime, FxError> {
        rtc.validate().map_err(FxError::InvalidProgram)?;

        // 1. Force ON M8015 (RTC clock stop / write enable)
        self.send_framed_control(b"E70F0E")?;

        // 2. Write 14 bytes (D8013..D8019) at 0x0E1A
        let payload = rtc.to_bytes();
        let body = format!("E100E1A0E{}", encode_hex_upper(&payload));
        self.send_framed_control(body.as_bytes())?;

        // 3. Force OFF M8015 (RTC resume)
        self.send_framed_control(b"E80F0E")?;

        // 4. Read back and verify
        let readback = self.read_rtc()?;
        let sec_delta = (readback.second + 60 - rtc.second) % 60;
        let wrapped_min = rtc.second >= 58 && readback.second <= 1 && sec_delta <= 2;
        let expected_min = if wrapped_min {
            (rtc.minute + 1) % 60
        } else {
            rtc.minute
        };

        let fields_ok = sec_delta <= 2
            && readback.minute == expected_min
            && (readback.hour == rtc.hour || (wrapped_min && rtc.minute == 59))
            && (readback.day == rtc.day || (wrapped_min && rtc.minute == 59 && rtc.hour == 23))
            && readback.month == rtc.month
            && readback.full_year() == rtc.full_year()
            && readback.weekday == rtc.weekday;

        if !fields_ok {
            let expected_bytes = rtc.to_bytes();
            let actual_bytes = readback.to_bytes();
            for (i, (&exp, &act)) in expected_bytes.iter().zip(actual_bytes.iter()).enumerate() {
                if exp != act {
                    return Err(FxError::WriteVerifyMismatch {
                        offset: i,
                        expected: exp,
                        actual: act,
                    });
                }
            }
        }

        Ok(readback)
    }

    /// Perform the FX3U remote RUN handshake:
    /// 1. Force OFF `M8037` (`E8250E`) — clear Forced STOP
    /// 2. Force OFF `M8036` (`E8240E`) — reset Forced RUN rising edge
    /// 3. Force ON `M8035` (`E7230E`) — enable Forced RUN mode
    /// 4. Force ON `M8036` (`E7240E`) — trigger Forced RUN
    /// 5. Read back firmware status (`E0001C001`)
    pub fn request_run(&mut self) -> Result<FxStatus, FxError> {
        self.send_framed_control(b"E8250E")?;
        self.send_framed_control(b"E8240E")?;
        self.send_framed_control(b"E7230E")?;
        self.send_framed_control(b"E7240E")?;
        self.read_status()
    }

    /// Send Forced STOP (`E7250E`, Force ON `M8037`) and read back firmware status (`E0001C001`).
    pub fn request_stop(&mut self) -> Result<FxStatus, FxError> {
        self.send_framed_control(b"E7250E")?;
        self.read_status()
    }

    /// Poll a contiguous range of `count` (`1..=16`) 16-bit data registers starting at `D<start_d>`
    /// (`D0..=D7999`) via FX2N extended read (`E00<addr><byte_len>`).
    pub fn poll_data_register_range(
        &mut self,
        start_d: u16,
        count: u8,
    ) -> Result<Vec<i16>, FxError> {
        if count == 0 || count > 16 || start_d > 7999 {
            return Err(FxError::AddressOutOfRange);
        }
        let end_d = u32::from(start_d) + u32::from(count);
        if end_d > 8000 {
            return Err(FxError::AddressOutOfRange);
        }
        let byte_offset = start_d.checked_mul(2).ok_or(FxError::AddressOutOfRange)?;
        let addr = 0x4000u16
            .checked_add(byte_offset)
            .ok_or(FxError::AddressOutOfRange)?;
        let byte_len = count * 2;
        let body = format!("E00{:04X}{:02X}", addr, byte_len);
        let bytes = self.send_framed_read(body.as_bytes(), usize::from(byte_len))?;
        let mut out = Vec::with_capacity(usize::from(count));
        for chunk in bytes.chunks_exact(2) {
            out.push(i16::from_le_bytes([chunk[0], chunk[1]]));
        }
        Ok(out)
    }

    /// Poll a contiguous range of `byte_count` (`1..=32`) auxiliary relay marker bytes starting at
    /// `0x0100 + start_byte_offset` (covering `M0..M511`, i.e., `start_byte_offset + byte_count <= 64`).
    pub fn poll_marker_range(
        &mut self,
        start_byte_offset: u16,
        byte_count: u8,
    ) -> Result<Vec<u8>, FxError> {
        if byte_count == 0 || byte_count > 32 {
            return Err(FxError::AddressOutOfRange);
        }
        let end = start_byte_offset
            .checked_add(u16::from(byte_count))
            .ok_or(FxError::AddressOutOfRange)?;
        if end > 64 {
            return Err(FxError::AddressOutOfRange);
        }
        let addr = 0x0100u16
            .checked_add(start_byte_offset)
            .ok_or(FxError::AddressOutOfRange)?;
        let body = format!("0{:04X}{:02X}", addr, byte_count);
        self.send_framed_read(body.as_bytes(), usize::from(byte_count))
    }

    /// Force a bit device ON using FX Force ON command `'7'` with little-endian 16-bit bit address.
    pub fn force_bit_on(&mut self, bit_addr: u16) -> Result<(), FxError> {
        let body = format!(
            "7{:02X}{:02X}",
            (bit_addr & 0xFF) as u8,
            (bit_addr >> 8) as u8
        );
        self.send_framed_control(body.as_bytes())
    }

    /// Force a bit device OFF using FX Force OFF command `'8'` with little-endian 16-bit bit address.
    pub fn force_bit_off(&mut self, bit_addr: u16) -> Result<(), FxError> {
        let body = format!(
            "8{:02X}{:02X}",
            (bit_addr & 0xFF) as u8,
            (bit_addr >> 8) as u8
        );
        self.send_framed_control(body.as_bytes())
    }

    /// Write a signed 16-bit value to data register `D<d_num>` (`D0..=D7999`) via FX2N extended write.
    pub fn write_data_register(&mut self, d_num: u16, value: i16) -> Result<(), FxError> {
        if d_num > 7999 {
            return Err(FxError::AddressOutOfRange);
        }
        let byte_offset = d_num.checked_mul(2).ok_or(FxError::AddressOutOfRange)?;
        let addr = 0x4000u16
            .checked_add(byte_offset)
            .ok_or(FxError::AddressOutOfRange)?;
        let [lo, hi] = value.to_le_bytes();
        let body = format!("E10{:04X}02{:02X}{:02X}", addr, lo, hi);
        self.send_framed_control(body.as_bytes())
    }

    /// Read FX3U diagnostics and error code registers (`D8004`, `D8060..D8067`).
    pub fn read_diagnostics(&mut self) -> Result<FxDiagnostics, FxError> {
        let d8004_bytes = self.send_framed_read(b"E000E0802", 2)?;
        let err_bytes = self.send_framed_read(b"E000E7810", 16)?;
        let u16_at = |buf: &[u8], idx: usize| u16::from_le_bytes([buf[idx], buf[idx + 1]]);
        Ok(FxDiagnostics {
            error_flag_d8004: u16_at(&d8004_bytes, 0),
            io_error_d8060: u16_at(&err_bytes, 0),
            hw_error_d8061: u16_at(&err_bytes, 2),
            // offset 4..6 is D8062 (reserved/unused)
            comm_error_d8063: u16_at(&err_bytes, 6),
            param_error_d8064: u16_at(&err_bytes, 8),
            syntax_error_d8065: u16_at(&err_bytes, 10),
            circuit_error_d8066: u16_at(&err_bytes, 12),
            op_error_d8067: u16_at(&err_bytes, 14),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Scripted mock transport that supports arbitrary chunked reads, empty reads (timeouts),
    /// and injected errors.
    struct ScriptedTransport {
        written: Vec<Vec<u8>>,
        reads: VecDeque<Result<Vec<u8>, FxError>>,
        pending: VecDeque<u8>,
    }

    impl ScriptedTransport {
        fn new(reads: Vec<Result<Vec<u8>, FxError>>) -> Self {
            Self {
                written: Vec::new(),
                reads: reads.into(),
                pending: VecDeque::new(),
            }
        }
    }

    impl FxTransport for ScriptedTransport {
        fn write_all(&mut self, data: &[u8]) -> Result<(), FxError> {
            self.written.push(data.to_vec());
            Ok(())
        }

        fn read_some(&mut self, buf: &mut [u8]) -> Result<usize, FxError> {
            if !self.pending.is_empty() {
                let mut n = 0;
                while n < buf.len() {
                    if let Some(b) = self.pending.pop_front() {
                        buf[n] = b;
                        n += 1;
                    } else {
                        break;
                    }
                }
                return Ok(n);
            }
            match self.reads.pop_front() {
                Some(Ok(chunk)) => {
                    if chunk.is_empty() {
                        return Ok(0);
                    }
                    let take = chunk.len().min(buf.len());
                    buf[..take].copy_from_slice(&chunk[..take]);
                    for &b in &chunk[take..] {
                        self.pending.push_back(b);
                    }
                    Ok(take)
                }
                Some(Err(e)) => Err(e),
                None => Ok(0),
            }
        }
    }

    /// Stateful mock Pico FX1N PLC transport for end-to-end client tests.
    struct MockFxPlc {
        param_header: Vec<u8>,
        program_mem: Vec<u8>,
        rtc_bytes: [u8; FX_RTC_BYTE_LEN],
        model_id: [u8; 2],
        status: u8,
        special_m8008_m8015: u8,
        corrupt_readback_at: Option<(usize, u8)>,
        ladder_write_len: usize,
        flash_committed: bool,
        rx_queue: VecDeque<u8>,
        requests: Vec<Vec<u8>>,
    }

    impl MockFxPlc {
        fn new(initial_program: &[u8]) -> Self {
            let mut program_mem = vec![0xFF; FX_MAX_PROGRAM_BYTES];
            program_mem[..initial_program.len()].copy_from_slice(initial_program);
            let mut param_header = vec![0x00; FX_PARAM_HEADER_LEN];
            param_header[0] = 0x08;
            Self {
                param_header,
                program_mem,
                rtc_bytes: FxRtcDateTime::default().to_bytes(),
                model_id: [0x62, 0x66],
                status: 0x00,
                special_m8008_m8015: 0x20,
                corrupt_readback_at: None,
                ladder_write_len: 0,
                flash_committed: false,
                rx_queue: VecDeque::new(),
                requests: Vec::new(),
            }
        }

        fn push_reply_bytes(&mut self, data: &[u8]) {
            let hex = encode_hex_upper(data);
            let frame = encode_frame(hex.as_bytes());
            self.rx_queue.extend(frame);
        }
    }

    impl FxTransport for MockFxPlc {
        fn write_all(&mut self, data: &[u8]) -> Result<(), FxError> {
            self.requests.push(data.to_vec());
            if data == [FX_ENQ] {
                self.rx_queue.push_back(FX_ACK);
                return Ok(());
            }
            let body = decode_frame(data)?;
            let body_str = std::str::from_utf8(&body)
                .map_err(|e| FxError::MalformedFrame(e.to_string()))?;

            if body_str == "00E0202" {
                let model = self.model_id;
                self.push_reply_bytes(&model);
            } else if body_str == "E0001C001" {
                let st = [self.status];
                self.push_reply_bytes(&st);
            } else if body_str == "E0001C002" {
                let st = [self.status, self.special_m8008_m8015];
                self.push_reply_bytes(&st);
            } else if body_str == "E00024003" {
                // X inputs 3 bytes LE at 0x0240 (X0, X1, X10, X27 ON = 0x0080_0103)
                self.push_reply_bytes(&[0x03, 0x01, 0x80]);
            } else if body_str == "E00018002" {
                // Y outputs 2 bytes LE at 0x0180 (Y0, Y2, Y17 ON = 0x8005)
                self.push_reply_bytes(&[0x05, 0x80]);
            } else if body_str == "E00010008" {
                // M0..M63 8 bytes at 0x0100
                self.push_reply_bytes(&[0x05, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x01]);
            } else if body_str == "E00020002" {
                // T0..T15 done bits 2 bytes LE at 0x0200 (T0, T2, T15 ON = 0x8005)
                self.push_reply_bytes(&[0x05, 0x80]);
            } else if body_str == "E00100020" {
                // T0..T15 current values 32 bytes (16 × u16 LE) at 0x1000
                let mut buf = [0u8; 32];
                for i in 0..16u16 {
                    let val: u16 = match i {
                        0 => 25,
                        1 => 0x012C, // 300
                        15 => 1000,
                        _ => i * 10,
                    };
                    let le = val.to_le_bytes();
                    buf[usize::from(i) * 2] = le[0];
                    buf[usize::from(i) * 2 + 1] = le[1];
                }
                self.push_reply_bytes(&buf);
            } else if body_str == "E0001E002" {
                // C0..C15 done bits 2 bytes LE at 0x01E0 (C1, C3, C12 ON = 0x100A)
                self.push_reply_bytes(&[0x0A, 0x10]);
            } else if body_str == "00A0020" {
                // C0..C15 current values 32 bytes (16 × u16 LE) at 0x0A00
                let mut buf = [0u8; 32];
                for i in 0..16u16 {
                    let val: u16 = match i {
                        0 => 7,
                        2 => 0x0201, // 513
                        15 => 4095,
                        _ => i,
                    };
                    let le = val.to_le_bytes();
                    buf[usize::from(i) * 2] = le[0];
                    buf[usize::from(i) * 2 + 1] = le[1];
                }
                self.push_reply_bytes(&buf);
            } else if body_str == "E00400020" {
                // D0..D15 (32 bytes = 16 × i16 LE) at 0x4000
                let mut buf = [0u8; 32];
                for i in 0..16usize {
                    let val: i16 = match i {
                        0 => 1234,
                        1 => -500,
                        15 => i16::MAX,
                        _ => (i as i16) * 100,
                    };
                    let le = val.to_le_bytes();
                    buf[i * 2] = le[0];
                    buf[i * 2 + 1] = le[1];
                }
                self.push_reply_bytes(&buf);
            } else if body_str == "E00402020" {
                // D16..D31 (32 bytes = 16 × i16 LE) at 0x4020
                let mut buf = [0u8; 32];
                for i in 0..16usize {
                    let val: i16 = match i {
                        0 => 2000,
                        4 => -12345,
                        15 => i16::MIN,
                        _ => ((16 + i) as i16) * 10,
                    };
                    let le = val.to_le_bytes();
                    buf[i * 2] = le[0];
                    buf[i * 2 + 1] = le[1];
                }
                self.push_reply_bytes(&buf);
            } else if body_str == "E000EF016" {
                // D8120..D8130 (22 bytes = 11 × u16 LE) at 0x0EF0
                let mut buf = [0u8; 22];
                for i in 0..11usize {
                    let val: u16 = match i {
                        0 => 0x0C81, // D8120 comm format
                        1 => 1,      // D8121 station number
                        10 => 0x1234, // D8130
                        _ => (8120 + i) as u16,
                    };
                    let le = val.to_le_bytes();
                    buf[i * 2] = le[0];
                    buf[i * 2 + 1] = le[1];
                }
                self.push_reply_bytes(&buf);
            } else if body_str == "E8250E" || body_str == "E8240E" || body_str == "E7230E" {
                // Force OFF M8037 / Force OFF M8036 / Force ON M8035 (FX3U Remote RUN handshake)
                self.rx_queue.push_back(FX_ACK);
            } else if body_str == "E7240E" {
                // Force ON M8036 (Forced RUN)
                self.status = 0x09;
                self.rx_queue.push_back(FX_ACK);
            } else if body_str == "E7250E" {
                // Force ON M8037 (Forced STOP)
                self.status = 0x00;
                self.rx_queue.push_back(FX_ACK);
            } else if body_str == "E7760E" || body_str == "E8760E" {
                self.rx_queue.push_back(FX_ACK);
            } else if body_str == "E70F0E" || body_str == "E80F0E" {
                // Force ON / OFF M8015 (RTC clock stop / resume)
                self.rx_queue.push_back(FX_ACK);
            } else if body_str == "E000E1A0E" {
                let rtc = self.rtc_bytes;
                self.push_reply_bytes(&rtc);
            } else if let Some(hex_payload) = body_str.strip_prefix("E100E1A0E") {
                let payload = decode_hex(hex_payload.as_bytes())?;
                assert_eq!(payload.len(), FX_RTC_BYTE_LEN);
                self.rtc_bytes.copy_from_slice(&payload);
                self.rx_queue.push_back(FX_ACK);
            } else if body_str == "B" {
                // Mirror Pico-PLC-FX1N firmware `save_ladder_file()` threshold (> 116 bytes).
                if self.ladder_write_len > 116 {
                    self.flash_committed = true;
                }
                self.ladder_write_len = 0;
                self.rx_queue.push_back(FX_ACK);
            } else if let Some(rest) = body_str.strip_prefix("E01") {
                let addr = u16::from_str_radix(&rest[0..4], 16).unwrap();
                let len = usize::from_str_radix(&rest[4..6], 16).unwrap();
                if addr >= FX_PARAM_START_ADDR && addr < FX_PROGRAM_START_ADDR {
                    let off = usize::from(addr - FX_PARAM_START_ADDR);
                    let slice = self.param_header[off..off + len].to_vec();
                    self.push_reply_bytes(&slice);
                } else {
                    let off = usize::from(addr - FX_PROGRAM_START_ADDR);
                    let mut slice = self.program_mem[off..off + len].to_vec();
                    if let Some((bad_off, bad_val)) = self.corrupt_readback_at {
                        if bad_off >= off && bad_off < off + len {
                            slice[bad_off - off] = bad_val;
                        }
                    }
                    self.push_reply_bytes(&slice);
                }
            } else if let Some(rest) = body_str.strip_prefix("E11") {
                let addr = u16::from_str_radix(&rest[0..4], 16).unwrap();
                let len = usize::from_str_radix(&rest[4..6], 16).unwrap();
                let payload = decode_hex(rest[6..].as_bytes())?;
                assert_eq!(payload.len(), len);
                if addr >= FX_PARAM_START_ADDR && addr < FX_PROGRAM_START_ADDR {
                    let off = usize::from(addr - FX_PARAM_START_ADDR);
                    self.param_header[off..off + len].copy_from_slice(&payload);
                } else {
                    let off = usize::from(addr - FX_PROGRAM_START_ADDR);
                    self.program_mem[off..off + len].copy_from_slice(&payload);
                }
                self.ladder_write_len += len;
                self.rx_queue.push_back(FX_ACK);
            } else {
                self.rx_queue.push_back(FX_NAK);
            }
            Ok(())
        }

        fn read_some(&mut self, buf: &mut [u8]) -> Result<usize, FxError> {
            let mut n = 0;
            while n < buf.len() {
                if let Some(b) = self.rx_queue.pop_front() {
                    buf[n] = b;
                    n += 1;
                } else {
                    break;
                }
            }
            Ok(n)
        }
    }

    #[test]
    fn checksum_and_frame_match_doc_examples() {
        // Read D0 request: 02 30 31 30 30 30 30 32 03 35 36
        let req = encode_frame(b"0100002");
        assert_eq!(
            req,
            vec![0x02, 0x30, 0x31, 0x30, 0x30, 0x30, 0x30, 0x32, 0x03, 0x35, 0x36]
        );
        assert_eq!(compute_checksum(b"0100002"), 0x56);
        assert_eq!(decode_frame(&req).unwrap(), b"0100002");

        // Reply: 02 30 30 30 30 03 43 33
        let reply = vec![0x02, 0x30, 0x30, 0x30, 0x30, 0x03, 0x43, 0x33];
        assert_eq!(compute_checksum(b"0000"), 0xC3);
        let body = decode_frame(&reply).unwrap();
        assert_eq!(body, b"0000");
        assert_eq!(decode_hex(&body).unwrap(), vec![0x00, 0x00]);
    }

    #[test]
    fn program_read_and_write_bodies_match_doc_examples() {
        let initial = [0x00, 0x24, 0x00, 0xC5, 0x0F, 0x00];
        let plc = MockFxPlc::new(&initial);
        let mut client = FxClient::new(plc);

        let read = client.read_program(0, 6).unwrap();
        assert_eq!(read, initial);
        // Verify exact request frame body: E01805C06
        assert_eq!(client.transport().requests[0], vec![FX_ENQ]);
        assert_eq!(client.transport().requests[1], encode_frame(b"E01805C06"));

        let report = client.write_program_checked(&initial).unwrap();
        assert_eq!(report.bytes_written, 6);
        assert!(report.warnings.is_empty());
        assert!(report.backup.is_some());

        // Verify GX Works2 write sequence order:
        // E7760E -> E11 header (0x8000) -> E11 program (0x805C, padded to 32 B with 0xFF) -> E8760E -> B
        let expected_unlock = encode_frame(b"E7760E");
        let mut expected_header_chunk0 = vec![0x00; 32];
        expected_header_chunk0[0] = 0x08;
        let expected_header_write = encode_frame(
            format!("E11800020{}", encode_hex_upper(&expected_header_chunk0)).as_bytes(),
        );
        let mut expected_padded_prog = initial.to_vec();
        expected_padded_prog.resize(FX_MIN_FLASH_WRITE_LEN, 0xFF);
        let expected_prog_write = encode_frame(
            format!("E11805C20{}", encode_hex_upper(&expected_padded_prog)).as_bytes(),
        );
        let expected_commit_1 = encode_frame(b"E8760E");
        let expected_commit_2 = encode_frame(b"B");

        let reqs = &client.transport().requests;
        let idx_unlock = reqs
            .iter()
            .position(|r| r == &expected_unlock)
            .expect("expected E7760E unlock frame to be sent");
        let idx_header = reqs
            .iter()
            .position(|r| r == &expected_header_write)
            .expect("expected E11 header write at 0x8000 to be sent");
        let idx_write = reqs
            .iter()
            .position(|r| r == &expected_prog_write)
            .expect("expected 32-byte FF-padded E11 program write at 0x805C to be sent");
        let idx_commit_1 = reqs
            .iter()
            .position(|r| r == &expected_commit_1)
            .expect("expected E8760E commit frame to be sent");
        let idx_commit_2 = reqs
            .iter()
            .position(|r| r == &expected_commit_2)
            .expect("expected B commit frame to be sent");

        assert!(
            idx_unlock < idx_header
                && idx_header < idx_write
                && idx_write < idx_commit_1
                && idx_commit_1 < idx_commit_2,
            "expected E7760E ({idx_unlock}) < E11 0x8000 ({idx_header}) < E11 0x805C ({idx_write}) < E8760E ({idx_commit_1}) < B ({idx_commit_2})"
        );
        assert!(
            client.transport().flash_committed,
            "expected LittleFS flash_committed to be true (92 + 32 = 124 > 116 bytes)"
        );
    }

    #[test]
    fn partial_frame_assembly_succeeds() {
        // Reply for read_d0: ACK, then STX "3412" ETX <ck> split across 1-2 byte reads
        // Value 0x1234 LE -> bytes [0x34, 0x12] -> ASCII "3412"
        let reply = encode_frame(b"3412");
        let transport = ScriptedTransport::new(vec![
            Ok(vec![FX_ACK]),
            Ok(vec![]), // transient empty read
            Ok(reply[0..2].to_vec()),
            Ok(reply[2..5].to_vec()),
            Ok(reply[5..].to_vec()),
        ]);
        let mut client = FxClient::new(transport);
        let d0 = client.read_d0().unwrap();
        assert_eq!(d0, 0x1234);
    }

    #[test]
    fn handles_nak_timeout_and_disconnect() {
        // NAK on handshake
        let mut client = FxClient::new(ScriptedTransport::new(vec![Ok(vec![FX_NAK])]));
        assert_eq!(client.handshake(), Err(FxError::Nak));

        // NAK on framed data reply
        let mut client = FxClient::new(ScriptedTransport::new(vec![
            Ok(vec![FX_ACK]),
            Ok(vec![FX_NAK]),
        ]));
        assert_eq!(client.read_d0(), Err(FxError::Nak));

        // Timeout after max_empty_reads
        let mut client = FxClient::with_max_empty_reads(ScriptedTransport::new(vec![]), 3);
        assert_eq!(client.handshake(), Err(FxError::Timeout));

        // Disconnect propagated
        let mut client = FxClient::new(ScriptedTransport::new(vec![Err(FxError::Disconnected)]));
        assert_eq!(client.handshake(), Err(FxError::Disconnected));
    }

    #[test]
    fn rejects_invalid_ascii_wrong_checksum_and_unexpected_length() {
        // Wrong checksum
        let mut bad_ck = encode_frame(b"0000");
        *bad_ck.last_mut().unwrap() = b'4'; // C4 instead of C3
        assert_eq!(
            decode_frame(&bad_ck),
            Err(FxError::ChecksumMismatch {
                expected: 0xC3,
                actual: 0xC4
            })
        );

        // Invalid ASCII hex in payload
        let invalid_hex_frame = encode_frame(b"00ZZ");
        let mut client = FxClient::new(ScriptedTransport::new(vec![
            Ok(vec![FX_ACK]),
            Ok(invalid_hex_frame),
        ]));
        assert!(matches!(
            client.read_d0(),
            Err(FxError::MalformedFrame(_))
        ));

        // Unexpected length (returns 3 bytes when 2 expected)
        let three_bytes_frame = encode_frame(b"010203");
        let mut client = FxClient::new(ScriptedTransport::new(vec![
            Ok(vec![FX_ACK]),
            Ok(three_bytes_frame),
        ]));
        assert_eq!(
            client.read_d0(),
            Err(FxError::UnexpectedLength {
                expected: 2,
                actual: 3
            })
        );
    }

    #[test]
    fn control_ack_vs_framed_data_and_request_run_stop() {
        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        assert_eq!(client.read_status().unwrap(), FxStatus::Stop);

        let st = client.request_run().unwrap();
        assert_eq!(st, FxStatus::Run);
        assert!(st.is_running());

        // Verify E8250E -> E8240E -> E7230E -> E7240E + E0001C001 frames were sent in order
        let reqs = &client.transport().requests;
        let idx_e825 = reqs.iter().position(|r| r == &encode_frame(b"E8250E")).unwrap();
        let idx_e824 = reqs.iter().position(|r| r == &encode_frame(b"E8240E")).unwrap();
        let idx_e723 = reqs.iter().position(|r| r == &encode_frame(b"E7230E")).unwrap();
        let idx_e724 = reqs.iter().position(|r| r == &encode_frame(b"E7240E")).unwrap();
        assert!(idx_e825 < idx_e824 && idx_e824 < idx_e723 && idx_e723 < idx_e724);

        // Request STOP (E7250E + E0001C001 -> 0x00 -> FxStatus::Stop)
        let st_stop = client.request_stop().unwrap();
        assert_eq!(st_stop, FxStatus::Stop);
        assert!(!st_stop.is_running());
        assert!(client
            .transport()
            .requests
            .iter()
            .any(|r| r == &encode_frame(b"E7250E")));
    }

    #[test]
    fn poll_inputs_and_outputs_read_verified_fx1n_addresses() {
        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        let x = client.poll_inputs().unwrap();
        assert_eq!(x, 0x0080_0103); // X0 (bit 0), X1 (bit 1), X10 (bit 8), X27 (bit 23)
        assert!(client
            .transport()
            .requests
            .iter()
            .any(|r| r == &encode_frame(b"E00024003")));

        let y = client.poll_outputs().unwrap();
        assert_eq!(y, 0x8005); // Y0 (bit 0), Y2 (bit 2), Y17 (bit 15)
        assert!(client
            .transport()
            .requests
            .iter()
            .any(|r| r == &encode_frame(b"E00018002")));
    }

    #[test]
    fn poll_markers_reads_m0_to_m63() {
        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        let m = client.poll_markers().unwrap();
        assert_eq!(m, [0x05, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x01]);
        assert!(client
            .transport()
            .requests
            .iter()
            .any(|r| r == &encode_frame(b"E00010008")));
    }

    #[test]
    fn read_status_and_special_reads_two_bytes_for_pico_and_fx1n_clone() {
        // Pico-PLC-FX1N V1.08: 0x09 (RUN), 0x20 (M8013 = 1s clock ON)
        let mut plc = MockFxPlc::new(&[0x0F, 0x00]);
        plc.status = 0x09;
        plc.special_m8008_m8015 = 0x20;
        let mut client = FxClient::new(plc);

        let (status, special) = client.read_status_and_special().unwrap();
        assert_eq!(status, FxStatus::Run);
        assert_eq!(special, 0x20);
        assert_eq!(client.transport().requests[0], vec![FX_ENQ]);
        assert_eq!(client.transport().requests[1], encode_frame(b"E0001C002"));

        // STM32 FX1N Clone: 0x0B (RUN), 0x50 (M8012 ON)
        client.transport_mut().status = 0x0B;
        client.transport_mut().special_m8008_m8015 = 0x50;
        let (clone_status, clone_special) = client.read_status_and_special().unwrap();
        assert_eq!(clone_status, FxStatus::Run);
        assert_eq!(clone_special, 0x50);

        // poll_special_m8008_m8015 also uses E0001C002 and returns bytes[1]
        assert_eq!(client.poll_special_m8008_m8015().unwrap(), 0x50);

        // STOP state
        client.transport_mut().status = 0x0A;
        client.transport_mut().special_m8008_m8015 = 0x00;
        let (stop_status, stop_special) = client.read_status_and_special().unwrap();
        assert_eq!(stop_status, FxStatus::Stop);
        assert_eq!(stop_special, 0x00);
    }

    #[test]
    fn status_decoding_maps_run_stop_and_unknown() {
        assert_eq!(FxStatus::from_byte(0x09), FxStatus::Run);
        assert!(FxStatus::from_byte(0x09).is_running());
        assert_eq!(FxStatus::from_byte(0x09).label(), "RUN");

        // STM32 FX1N Clone RUN monitor byte (bit 0 M8000 set)
        assert_eq!(FxStatus::from_byte(0x0B), FxStatus::Run);
        assert!(FxStatus::from_byte(0x0B).is_running());
        assert_eq!(FxStatus::from_byte(0x0B).label(), "RUN");

        assert_eq!(FxStatus::from_byte(0x00), FxStatus::Stop);
        assert!(!FxStatus::from_byte(0x00).is_running());
        assert_eq!(FxStatus::from_byte(0x00).label(), "STOP");

        assert_eq!(FxStatus::from_byte(0x0A), FxStatus::Stop);
        assert!(!FxStatus::from_byte(0x0A).is_running());
        assert_eq!(FxStatus::from_byte(0x0A).label(), "STOP");

        assert_eq!(FxStatus::from_byte(0x02), FxStatus::Stop);
        assert!(!FxStatus::from_byte(0x02).is_running());
        assert_eq!(FxStatus::from_byte(0x02).label(), "STOP");

        assert_eq!(FxStatus::from_byte(0x08), FxStatus::Stop);
        assert!(!FxStatus::from_byte(0x08).is_running());

        assert_eq!(FxStatus::from_byte(0x44), FxStatus::Unknown(0x44));
        assert!(!FxStatus::from_byte(0x44).is_running());
        assert_eq!(FxStatus::from_byte(0x44).label(), "UNKNOWN (0x44)");
    }

    #[test]
    fn offset_bounds_and_overflow_checks() {
        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        // Out of FX_MAX_PROGRAM_BYTES bounds
        assert_eq!(
            client.read_program(4000, 1),
            Err(FxError::AddressOutOfRange)
        );
        assert_eq!(
            client.read_program(3990, 20),
            Err(FxError::AddressOutOfRange)
        );
        assert_eq!(
            client.read_program(u16::MAX, 2),
            Err(FxError::AddressOutOfRange)
        );
        // read_bytes rejects 0 and > 32
        assert_eq!(client.read_bytes(0x0080, 0), Err(FxError::AddressOutOfRange));
        assert_eq!(
            client.read_bytes(0x0080, 33),
            Err(FxError::AddressOutOfRange)
        );
    }

    #[test]
    fn write_program_checked_detects_readback_mismatch_and_invalid_programs() {
        let mut plc = MockFxPlc::new(&[0x0F, 0x00]);
        plc.corrupt_readback_at = Some((2, 0xFF));
        let mut client = FxClient::new(plc);

        let prog = [0x00, 0x24, 0x00, 0xC5, 0x0F, 0x00];
        assert_eq!(
            client.write_program_checked(&prog),
            Err(FxError::WriteVerifyMismatch {
                offset: 2,
                expected: 0x00,
                actual: 0xFF
            })
        );

        // Missing END
        assert!(matches!(
            client.write_program_checked(&[0x00, 0x24, 0x00, 0xC5]),
            Err(FxError::InvalidProgram(_))
        ));
        // Odd length
        assert!(matches!(
            client.write_program_checked(&[0x0F, 0x00, 0x00]),
            Err(FxError::InvalidProgram(_))
        ));
        // Empty
        assert!(matches!(
            client.write_program_checked(&[]),
            Err(FxError::InvalidProgram(_))
        ));
    }

    #[test]
    fn read_program_until_end_truncates_at_end_word() {
        let prog = [0x00, 0x24, 0x00, 0xC5, 0x0F, 0x00];
        let plc = MockFxPlc::new(&prog);
        let mut client = FxClient::new(plc);

        let uploaded = client.read_program_until_end(128).unwrap();
        assert_eq!(uploaded, prog);
    }

    #[test]
    fn parameter_header_decode_edit_hex_roundtrip_and_validation() {
        // Real GX Works2 92-byte header: 2000 steps, "PROJECTTEST", M500..1023, S500..999,
        // C16 100..199, C32 220..255, D200..511, 0x50 = 0x83
        let mut gx_raw = [0u8; FX_PARAM_HEADER_LEN];
        gx_raw[0x00] = 0x02;
        gx_raw[0x08..0x10].fill(0x20);
        gx_raw[0x20] = 0x69;
        gx_raw[0x21..0x2C].copy_from_slice(b"PROJECTTEST");
        gx_raw[0x30..0x34].copy_from_slice(&[0xF4, 0x09, 0xFF, 0x0B]);
        gx_raw[0x34..0x38].copy_from_slice(&[0xF4, 0x01, 0xE7, 0x03]);
        gx_raw[0x38..0x3C].copy_from_slice(&[0x64, 0x0E, 0xC7, 0x0E]);
        gx_raw[0x3C..0x40].copy_from_slice(&[0xDC, 0x0E, 0xFF, 0x0E]);
        gx_raw[0x40..0x44].copy_from_slice(&[0x90, 0x01, 0xFE, 0x03]);
        gx_raw[0x50] = 0x83;

        let mut hdr = FxParameterHeader::from_bytes(&gx_raw).unwrap();
        assert_eq!(hdr.memory_capacity(), Some(FxMemoryCapacity::Steps2000));
        assert_eq!(hdr.project_title(), "PROJECTTEST");
        assert_eq!(hdr.latch_m(), (500, 1023));
        assert_eq!(hdr.latch_s(), (500, 999));
        assert_eq!(hdr.latch_c16(), (100, 199));
        assert_eq!(hdr.latch_c32(), (220, 255));
        assert_eq!(hdr.latch_d(), (200, 511));
        assert!(hdr.validate().unwrap().is_empty());

        // Modify fields and verify untouched bytes (like 0x50 = 0x83) remain preserved
        hdr.set_memory_capacity(FxMemoryCapacity::Steps8000);
        hdr.set_project_title("FX3U_LINE1");
        hdr.set_latch_m(100, 500);
        hdr.set_latch_s(200, 499);
        hdr.set_latch_c16(50, 150);
        hdr.set_latch_c32(200, 235);
        hdr.set_latch_d(128, 400);
        assert_eq!(hdr.raw[0x50], 0x83);
        assert_eq!(hdr.project_title(), "FX3U_LINE1");
        assert_eq!(hdr.latch_m(), (100, 500));
        assert_eq!(hdr.latch_s(), (200, 499));
        assert_eq!(hdr.latch_c16(), (50, 150));
        assert_eq!(hdr.latch_c32(), (200, 235));
        assert_eq!(hdr.latch_d(), (128, 400));

        // > 2000 steps returns warning
        let warns = hdr.validate().unwrap();
        assert_eq!(warns.len(), 1);
        assert!(warns[0].contains("2000 steps"));

        // Hex round-trip
        let hex = hdr.to_hex_string();
        let parsed = FxParameterHeader::from_hex_string(&hex).unwrap();
        assert_eq!(parsed, hdr);

        // 32000 steps (0x20) is valid and emits the > 2000 steps warning
        assert_eq!(
            FxMemoryCapacity::from_byte(0x20),
            Some(FxMemoryCapacity::Steps32000)
        );
        assert_eq!(FxMemoryCapacity::Steps32000.steps(), 32000);
        assert_eq!(FxMemoryCapacity::Steps32000.label(), "32000 steps (0x20)");
        let mut cap32k = hdr.clone();
        cap32k.set_memory_capacity(FxMemoryCapacity::Steps32000);
        assert_eq!(cap32k.memory_capacity(), Some(FxMemoryCapacity::Steps32000));
        let warns_32k = cap32k.validate().unwrap();
        assert_eq!(warns_32k.len(), 1);
        assert!(warns_32k[0].contains("2000 steps"));

        // Reject boot-unsafe capacity bytes 0x00 and > 0x20 (e.g., 0x21, 0x40)
        let mut bad0 = hdr.clone();
        bad0.raw[0] = 0x00;
        assert!(bad0.validate().is_err());

        let mut bad21 = hdr.clone();
        bad21.raw[0] = 0x21;
        assert!(bad21.validate().is_err());

        let mut bad40 = hdr.clone();
        bad40.raw[0] = 0x40;
        assert!(bad40.validate().is_err());

        // Reject inverted latch range
        let mut inv = FxParameterHeader::default_fx3u();
        inv.set_latch_d(300, 100);
        assert!(inv.validate().is_err());
    }

    #[test]
    fn write_parameter_header_checked_preserves_ladder_and_commits_flash() {
        let initial_prog = [0x00, 0x24, 0x00, 0xC5, 0x0F, 0x00];
        let plc = MockFxPlc::new(&initial_prog);
        let mut client = FxClient::new(plc);

        let mut custom = FxParameterHeader::default_fx3u();
        custom.set_project_title("PLANT_A");
        custom.set_latch_d(250, 500);

        client.write_parameter_header_checked(&custom).unwrap();
        assert!(
            client.transport().flash_committed,
            "write_parameter_header_checked must trigger LittleFS flash commit (> 116 bytes)"
        );

        let readback_hdr = client.read_parameter_header().unwrap();
        assert_eq!(readback_hdr, custom);

        let readback_prog = client.read_program(0, initial_prog.len()).unwrap();
        assert_eq!(readback_prog, initial_prog);
    }

    #[test]
    fn rtc_encode_decode_validation_and_weekday() {
        let rtc = FxRtcDateTime {
            second: 9,
            minute: 6,
            hour: 21,
            day: 26,
            month: 11,
            year: 26,
            weekday: FxRtcDateTime::compute_weekday(2026, 11, 26),
        };
        assert_eq!(rtc.weekday, 4); // Thu
        assert_eq!(FxRtcDateTime::weekday_name(rtc.weekday), "Thu");
        assert_eq!(rtc.format_display(), "2026-11-26 (Thu) 21:06:09");
        assert!(rtc.validate().is_ok());

        // Leap year checks
        assert_eq!(FxRtcDateTime::days_in_month(2024, 2), 29);
        assert_eq!(FxRtcDateTime::days_in_month(2026, 2), 28);
        assert_eq!(FxRtcDateTime::days_in_month(2000, 2), 29);
        assert_eq!(FxRtcDateTime::days_in_month(2100, 2), 28);

        // Round-trip 14-byte LE encoding
        let raw = rtc.to_bytes();
        assert_eq!(raw.len(), FX_RTC_BYTE_LEN);
        assert_eq!(FxRtcDateTime::from_bytes(&raw).unwrap(), rtc);

        // Invalid date (Feb 29 on non-leap year 2026)
        let bad_feb = FxRtcDateTime {
            day: 29,
            month: 2,
            year: 26,
            ..rtc
        };
        assert!(bad_feb.validate().is_err());

        // Invalid hour / second / weekday
        assert!(FxRtcDateTime { hour: 24, ..rtc }.validate().is_err());
        assert!(FxRtcDateTime { second: 60, ..rtc }.validate().is_err());
        assert!(FxRtcDateTime { weekday: 7, ..rtc }.validate().is_err());

        // 4-digit year support (e.g., FX3U clones reporting 2016 = 0x07E0 in D8018)
        let rtc_4digit = FxRtcDateTime {
            second: 25,
            minute: 0,
            hour: 0,
            day: 1,
            month: 1,
            year: 2016,
            weekday: 5, // Fri
        };
        assert_eq!(rtc_4digit.full_year(), 2016);
        assert_eq!(rtc_4digit.year_two_digit(), 16);
        assert_eq!(rtc_4digit.format_display(), "2016-01-01 (Fri) 00:00:25");
        assert!(rtc_4digit.validate().is_ok());
        let raw_4digit = rtc_4digit.to_bytes();
        assert_eq!(&raw_4digit[10..12], &0x07E0u16.to_le_bytes());
        assert_eq!(FxRtcDateTime::from_bytes(&raw_4digit).unwrap(), rtc_4digit);

        // 2-digit year helpers
        assert_eq!(rtc.full_year(), 2026);
        assert_eq!(rtc.year_two_digit(), 26);

        // Reject out-of-range years (100, 1999, 2100)
        assert!(FxRtcDateTime { year: 100, ..rtc }.validate().is_err());
        assert!(FxRtcDateTime { year: 1999, ..rtc }.validate().is_err());
        assert!(FxRtcDateTime { year: 2100, ..rtc }.validate().is_err());
    }

    #[test]
    fn write_rtc_checked_accepts_4digit_year_readback_for_2digit_write() {
        let target = FxRtcDateTime {
            second: 10,
            minute: 30,
            hour: 9,
            day: 15,
            month: 5,
            year: 26,
            weekday: 5,
        };
        let mut readback_rtc = target;
        readback_rtc.year = 2026;
        let readback_frame = encode_frame(encode_hex_upper(&readback_rtc.to_bytes()).as_bytes());

        let transport = ScriptedTransport::new(vec![
            // E70F0E (ENQ->ACK, frame->ACK)
            Ok(vec![FX_ACK]),
            Ok(vec![FX_ACK]),
            // E100E1A0E... (ENQ->ACK, frame->ACK)
            Ok(vec![FX_ACK]),
            Ok(vec![FX_ACK]),
            // E80F0E (ENQ->ACK, frame->ACK)
            Ok(vec![FX_ACK]),
            Ok(vec![FX_ACK]),
            // E000E1A0E readback (ENQ->ACK, framed 4-digit year reply)
            Ok(vec![FX_ACK]),
            Ok(readback_frame),
        ]);
        let mut client = FxClient::new(transport);
        let res = client.write_rtc_checked(&target).unwrap();
        assert_eq!(res.year, 2026);
        assert_eq!(res.full_year(), 2026);
        assert_eq!(res.year_two_digit(), 26);
    }

    #[test]
    fn read_and_write_rtc_checked_with_m8015_handshake() {
        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        let target = FxRtcDateTime {
            second: 42,
            minute: 15,
            hour: 14,
            day: 26,
            month: 11,
            year: 26,
            weekday: 4,
        };

        let readback = client.write_rtc_checked(&target).unwrap();
        assert_eq!(readback, target);

        let reread = client.read_rtc().unwrap();
        assert_eq!(reread, target);

        // Verify exact M8015 handshake order: E70F0E -> E100E1A0E<28 hex> -> E80F0E -> E000E1A0E
        let reqs = &client.transport().requests;
        let idx_stop = reqs
            .iter()
            .position(|r| r == &encode_frame(b"E70F0E"))
            .expect("expected E70F0E (Force ON M8015)");
        let expected_write = encode_frame(
            format!("E100E1A0E{}", encode_hex_upper(&target.to_bytes())).as_bytes(),
        );
        let idx_write = reqs
            .iter()
            .position(|r| r == &expected_write)
            .expect("expected E100E1A0E<28 hex> write frame");
        let idx_resume = reqs
            .iter()
            .position(|r| r == &encode_frame(b"E80F0E"))
            .expect("expected E80F0E (Force OFF M8015)");
        let idx_read = reqs
            .iter()
            .position(|r| r == &encode_frame(b"E000E1A0E"))
            .expect("expected E000E1A0E readback frame");

        assert!(
            idx_stop < idx_write && idx_write < idx_resume && idx_resume < idx_read,
            "expected E70F0E ({idx_stop}) < E100E1A0E ({idx_write}) < E80F0E ({idx_resume}) < E000E1A0E ({idx_read})"
        );
    }

    #[test]
    fn poll_timer_and_counter_frames_and_le_decoding() {
        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        let t_contacts = client.poll_timer_contacts().unwrap();
        assert_eq!(t_contacts, 0x8005);

        let t_vals = client.poll_timer_values().unwrap();
        assert_eq!(t_vals[0], 25);
        assert_eq!(t_vals[1], 300);
        assert_eq!(t_vals[5], 50);
        assert_eq!(t_vals[15], 1000);

        let c_contacts = client.poll_counter_contacts().unwrap();
        assert_eq!(c_contacts, 0x100A);

        let c_vals = client.poll_counter_values().unwrap();
        assert_eq!(c_vals[0], 7);
        assert_eq!(c_vals[2], 513);
        assert_eq!(c_vals[5], 5);
        assert_eq!(c_vals[15], 4095);

        let reqs = &client.transport().requests;
        assert_eq!(reqs[0], vec![FX_ENQ]);
        assert_eq!(reqs[1], encode_frame(b"E00020002"));
        assert_eq!(reqs[2], vec![FX_ENQ]);
        assert_eq!(reqs[3], encode_frame(b"E00100020"));
        assert_eq!(reqs[4], vec![FX_ENQ]);
        assert_eq!(reqs[5], encode_frame(b"E0001E002"));
        assert_eq!(reqs[6], vec![FX_ENQ]);
        assert_eq!(reqs[7], encode_frame(b"00A0020"));
    }

    #[test]
    fn poll_data_and_special_comm_registers_frames_and_le_decoding() {
        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        let d = client.poll_data_registers().unwrap();
        assert_eq!(d[0], 1234);
        assert_eq!(d[1], -500);
        assert_eq!(d[5], 500);
        assert_eq!(d[15], i16::MAX);
        assert_eq!(d[16], 2000);
        assert_eq!(d[20], -12345);
        assert_eq!(d[25], 250);
        assert_eq!(d[31], i16::MIN);

        let comm = client.poll_special_comm_registers().unwrap();
        assert_eq!(comm[0], 0x0C81); // D8120
        assert_eq!(comm[1], 1);      // D8121
        assert_eq!(comm[5], 8125);   // D8125
        assert_eq!(comm[10], 0x1234); // D8130

        let reqs = &client.transport().requests;
        assert_eq!(reqs[0], vec![FX_ENQ]);
        assert_eq!(reqs[1], encode_frame(b"E00400020"));
        assert_eq!(reqs[2], vec![FX_ENQ]);
        assert_eq!(reqs[3], encode_frame(b"E00402020"));
        assert_eq!(reqs[4], vec![FX_ENQ]);
        assert_eq!(reqs[5], encode_frame(b"E000EF016"));
    }

    #[test]
    fn fx_force_bit_address_mapping_and_validation() {
        assert_eq!(fx_force_bit_address("Y0"), Some(0x0500));
        assert_eq!(fx_force_bit_address(" y10 "), Some(0x0508));
        assert_eq!(fx_force_bit_address("Y17"), Some(0x050F));
        assert_eq!(fx_force_bit_address("Y377"), Some(0x05FF));
        assert_eq!(fx_force_bit_address("Y8"), None);
        assert_eq!(fx_force_bit_address("Y400"), None);

        assert_eq!(fx_force_bit_address("M0"), Some(0x0800));
        assert_eq!(fx_force_bit_address("M100"), Some(0x0864));
        assert_eq!(fx_force_bit_address("M511"), Some(0x09FF));
        assert_eq!(fx_force_bit_address("M512"), None);

        assert_eq!(fx_force_bit_address("S0"), Some(0x0000));
        assert_eq!(fx_force_bit_address("S999"), Some(999));
        assert_eq!(fx_force_bit_address("S1000"), None);

        assert_eq!(fx_force_bit_address("T0"), Some(0x0600));
        assert_eq!(fx_force_bit_address("T255"), Some(0x06FF));
        assert_eq!(fx_force_bit_address("T256"), None);

        assert_eq!(fx_force_bit_address("C0"), Some(0x0E00));
        assert_eq!(fx_force_bit_address("C199"), Some(0x0EC7));
        assert_eq!(fx_force_bit_address("C255"), Some(0x0EFF));
        assert_eq!(fx_force_bit_address("C256"), None);

        assert_eq!(fx_force_bit_address("X0"), None);
        assert_eq!(fx_force_bit_address("D0"), None);
        assert_eq!(fx_force_bit_address(""), None);
    }

    #[test]
    fn poll_data_register_range_and_bounds() {
        // D100..D102 (3 words = 6 bytes) -> addr = 0x4000 + 200 = 0x40C8 -> body "E0040C806"
        let vals: [i16; 3] = [100, -250, 32767];
        let mut raw = Vec::new();
        for v in vals {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let reply = encode_frame(encode_hex_upper(&raw).as_bytes());
        let transport = ScriptedTransport::new(vec![Ok(vec![FX_ACK]), Ok(reply)]);
        let mut client = FxClient::new(transport);

        let res = client.poll_data_register_range(100, 3).unwrap();
        assert_eq!(res, vec![100, -250, 32767]);
        assert_eq!(client.transport().written[0], vec![FX_ENQ]);
        assert_eq!(client.transport().written[1], encode_frame(b"E0040C806"));

        // Bounds checks
        assert_eq!(client.poll_data_register_range(0, 0), Err(FxError::AddressOutOfRange));
        assert_eq!(client.poll_data_register_range(0, 17), Err(FxError::AddressOutOfRange));
        assert_eq!(client.poll_data_register_range(8000, 1), Err(FxError::AddressOutOfRange));
        assert_eq!(client.poll_data_register_range(7990, 11), Err(FxError::AddressOutOfRange));
    }

    #[test]
    fn poll_marker_range_and_bounds() {
        // start_byte_offset = 8 (M64..), count = 4 bytes -> addr = 0x0108 -> body "0010804"
        let raw = [0xAAu8, 0x55, 0x01, 0x80];
        let reply = encode_frame(encode_hex_upper(&raw).as_bytes());
        let transport = ScriptedTransport::new(vec![Ok(vec![FX_ACK]), Ok(reply)]);
        let mut client = FxClient::new(transport);

        let res = client.poll_marker_range(8, 4).unwrap();
        assert_eq!(res, raw);
        assert_eq!(client.transport().written[0], vec![FX_ENQ]);
        assert_eq!(client.transport().written[1], encode_frame(b"0010804"));

        // Bounds checks
        assert_eq!(client.poll_marker_range(0, 0), Err(FxError::AddressOutOfRange));
        assert_eq!(client.poll_marker_range(0, 33), Err(FxError::AddressOutOfRange));
        assert_eq!(client.poll_marker_range(60, 5), Err(FxError::AddressOutOfRange));
    }

    #[test]
    fn force_bit_on_off_and_write_data_register_frames() {
        let transport = ScriptedTransport::new(vec![
            // force_bit_on(M100 = 0x0864) -> "76408"
            Ok(vec![FX_ACK]),
            Ok(vec![FX_ACK]),
            // force_bit_off(Y2 = 0x0502) -> "80205"
            Ok(vec![FX_ACK]),
            Ok(vec![FX_ACK]),
            // write_data_register(D100, -500 = 0xFE0C LE -> 0C FE) -> "E1040C8020CFE"
            Ok(vec![FX_ACK]),
            Ok(vec![FX_ACK]),
        ]);
        let mut client = FxClient::new(transport);

        client.force_bit_on(fx_force_bit_address("M100").unwrap()).unwrap();
        client.force_bit_off(fx_force_bit_address("Y2").unwrap()).unwrap();
        client.write_data_register(100, -500).unwrap();

        let w = &client.transport().written;
        assert_eq!(w[1], encode_frame(b"76408"));
        assert_eq!(w[3], encode_frame(b"80205"));
        assert_eq!(w[5], encode_frame(b"E1040C8020CFE"));

        assert_eq!(client.write_data_register(8000, 1), Err(FxError::AddressOutOfRange));
    }

    #[test]
    fn read_diagnostics_and_error_decoding() {
        // D8004 = 8065 (error flag), D8060..D8067 = [0, 6102, 0, 6301, 0, 6505, 0, 6706]
        let d8004 = 8065u16.to_le_bytes();
        let d8060_67: [u16; 8] = [0, 6102, 0, 6301, 0, 6505, 0, 6706];
        let mut block = Vec::with_capacity(16);
        for v in d8060_67 {
            block.extend_from_slice(&v.to_le_bytes());
        }
        let transport = ScriptedTransport::new(vec![
            Ok(vec![FX_ACK]),
            Ok(encode_frame(encode_hex_upper(&d8004).as_bytes())),
            Ok(vec![FX_ACK]),
            Ok(encode_frame(encode_hex_upper(&block).as_bytes())),
        ]);
        let mut client = FxClient::new(transport);

        let diag = client.read_diagnostics().unwrap();
        assert_eq!(client.transport().written[1], encode_frame(b"E000E0802"));
        assert_eq!(client.transport().written[3], encode_frame(b"E000E7810"));

        assert!(diag.has_any_error());
        assert_eq!(diag.error_flag_d8004, 8065);
        assert_eq!(diag.io_error_d8060, 0);
        assert_eq!(diag.hw_error_d8061, 6102);
        assert_eq!(diag.comm_error_d8063, 6301);
        assert_eq!(diag.param_error_d8064, 0);
        assert_eq!(diag.syntax_error_d8065, 6505);
        assert_eq!(diag.circuit_error_d8066, 0);
        assert_eq!(diag.op_error_d8067, 6706);

        let active = diag.active_errors();
        assert_eq!(active.len(), 5);
        assert_eq!(active[1].0, "D8061");
        assert_eq!(active[1].1, 6102);
        assert!(active[1].2.contains("Hardware"));
        assert_eq!(FxDiagnostics::decode_error_code(0), "Normal (No error)");
        assert!(FxDiagnostics::decode_error_code(1010).contains("I/O"));
        assert!(FxDiagnostics::decode_error_code(6401).contains("Parameter"));
        assert!(FxDiagnostics::decode_error_code(6605).contains("Circuit"));
        assert_eq!(FxDiagnostics::decode_error_code(9999), "Unknown FX3U error code");

        let clean = FxDiagnostics::default();
        assert!(!clean.has_any_error());
        assert!(clean.active_errors().is_empty());
    }

    #[test]
    fn transfer_progress_callbacks_report_monotonic_stages() {
        // Multi-chunk program (70 bytes = 2x32 + 6, ending with END 0x0F 0x00)
        let mut prog = Vec::with_capacity(70);
        for _ in 0..17 {
            prog.extend_from_slice(&[0x00, 0x24, 0x00, 0xC5]);
        }
        prog.extend_from_slice(&[0x0F, 0x00]);
        assert_eq!(prog.len(), 70);

        let plc = MockFxPlc::new(&[0x0F, 0x00]);
        let mut client = FxClient::new(plc);

        // 1. Download progress (write_program_checked_with_progress)
        let mut dl_events = Vec::new();
        let report = client
            .write_program_checked_with_progress(&prog, None, |p| dl_events.push(p))
            .unwrap();
        assert_eq!(report.bytes_written, prog.len());
        assert!(dl_events.len() >= 10, "expected chunked progress updates, got {}", dl_events.len());

        let mut prev_frac = 0.0f32;
        for ev in &dl_events {
            assert!(
                ev.fraction >= prev_frac && ev.fraction <= 1.0,
                "download fraction must be monotonic: prev={}, cur={} ({})",
                prev_frac,
                ev.fraction,
                ev.stage
            );
            prev_frac = ev.fraction;
        }
        assert!(dl_events.iter().any(|e| e.stage.contains("Backing up")));
        assert!(dl_events.iter().any(|e| e.stage.contains("Unlocking")));
        assert!(dl_events.iter().any(|e| e.stage.contains("parameter header")));
        assert!(dl_events.iter().any(|e| e.stage.contains("Writing Ladder program")));
        assert!(dl_events.iter().any(|e| e.stage.contains("Committing to Flash")));
        assert!(dl_events.iter().any(|e| e.stage.contains("Verifying readback")));
        let dl_last = dl_events.last().unwrap();
        assert_eq!(dl_last.stage, "Readback verified");
        assert_eq!(dl_last.bytes_done, prog.len());
        assert_eq!(dl_last.bytes_total, prog.len());
        assert!((dl_last.fraction - 0.96).abs() < 1e-5);

        // 2. Upload progress (read_program_until_end_with_progress)
        let mut ul_events = Vec::new();
        let uploaded = client
            .read_program_until_end_with_progress(256, |p| ul_events.push(p))
            .unwrap();
        assert_eq!(uploaded, prog);
        assert!(ul_events.len() >= 5, "expected initial + 3 chunks + decompile, got {}", ul_events.len());

        let mut prev_ul_frac = 0.0f32;
        for ev in &ul_events {
            assert!(
                ev.fraction >= prev_ul_frac && ev.fraction <= 1.0,
                "upload fraction must be monotonic: prev={}, cur={} ({})",
                prev_ul_frac,
                ev.fraction,
                ev.stage
            );
            prev_ul_frac = ev.fraction;
        }
        assert_eq!(ul_events.first().unwrap().stage, "Reading program from PLC...");
        assert!((ul_events.first().unwrap().fraction - 0.08).abs() < 1e-5);
        assert!(ul_events.iter().any(|e| e.stage.starts_with("Reading program (")));
        let ul_last = ul_events.last().unwrap();
        assert_eq!(ul_last.stage, "Decompiling program...");
        assert_eq!(ul_last.bytes_done, prog.len());
        assert_eq!(ul_last.bytes_total, prog.len());
        assert!((ul_last.fraction - 0.98).abs() < 1e-5);
    }

    #[test]
    fn fast_reads_skip_enq_and_fallback_on_error() {
        // 1. Fast read succeeds directly without sending FX_ENQ (0x05)
        let direct_reply = encode_frame(b"3412");
        let mut client = FxClient::new(ScriptedTransport::new(vec![Ok(direct_reply)]));
        assert!(!client.fast_reads());
        client.set_fast_reads(true);
        assert!(client.fast_reads());

        let val = client.read_d0().unwrap();
        assert_eq!(val, 0x1234);
        assert_eq!(client.transport().written.len(), 1);
        assert_eq!(client.transport().written[0], encode_frame(b"0100002"));
        assert!(
            !client
                .transport()
                .written
                .iter()
                .any(|frame| frame == &[FX_ENQ]),
            "fast read must not transmit FX_ENQ when direct read succeeds"
        );

        // 2. Direct attempt receives FX_NAK -> automatically falls back to ENQ/ACK + retry
        let retry_reply = encode_frame(b"7856");
        let mut fallback_client = FxClient::new(ScriptedTransport::new(vec![
            Ok(vec![FX_NAK]),
            Ok(vec![FX_ACK]),
            Ok(retry_reply),
        ]));
        fallback_client.set_fast_reads(true);

        let fallback_val = fallback_client.read_d0().unwrap();
        assert_eq!(fallback_val, 0x5678);
        assert_eq!(fallback_client.transport().written.len(), 3);
        assert_eq!(
            fallback_client.transport().written[0],
            encode_frame(b"0100002")
        );
        assert_eq!(fallback_client.transport().written[1], vec![FX_ENQ]);
        assert_eq!(
            fallback_client.transport().written[2],
            encode_frame(b"0100002")
        );

        // 3. poll_timer_values_count reads only requested timer count and zero-fills the rest
        let mut timer_raw = Vec::new();
        timer_raw.extend_from_slice(&25u16.to_le_bytes());
        timer_raw.extend_from_slice(&300u16.to_le_bytes());
        let timer_reply = encode_frame(encode_hex_upper(&timer_raw).as_bytes());
        let mut timer_client = FxClient::new(ScriptedTransport::new(vec![Ok(timer_reply)]));
        timer_client.set_fast_reads(true);

        let t_vals = timer_client.poll_timer_values_count(2).unwrap();
        assert_eq!(t_vals[0], 25);
        assert_eq!(t_vals[1], 300);
        assert_eq!(&t_vals[2..], &[0u16; 14]);
        assert_eq!(
            timer_client.transport().written,
            vec![encode_frame(b"E00100004")]
        );
    }

    #[test]
    fn decode_plc_identity_real_hardware_codes() {
        use crate::ladder::FxSeries;

        let mut fx3u = FxPlcIdentity::from_model_bytes(&[0x00, 0x5F]);
        assert_eq!(fx3u.d8001, 24320);
        assert_eq!(fx3u.series_name, "FX3U / FX3UC");
        assert_eq!(fx3u.firmware_version, "v3.20");
        assert_eq!(fx3u.detected_series, Some(FxSeries::Fx3u));
        assert_eq!(fx3u.short_label(), "FX3U / FX3UC v3.20");
        fx3u.memory_steps = Some(32000);
        assert_eq!(fx3u.short_label(), "FX3U / FX3UC v3.20 (32K steps)");

        let fx1n_v3 = FxPlcIdentity::from_model_bytes(&[0xBE, 0x66]);
        assert_eq!(fx1n_v3.d8001, 26302);
        assert_eq!(fx1n_v3.series_name, "FX1N / FX1NC");
        assert_eq!(fx1n_v3.firmware_version, "v3.02");
        assert_eq!(fx1n_v3.detected_series, Some(FxSeries::Fx1n));

        let fx1n_v2 = FxPlcIdentity::from_model_bytes(&[0x62, 0x66]);
        assert_eq!(fx1n_v2.d8001, 26210);
        assert_eq!(fx1n_v2.series_name, "FX1N / FX1NC");
        assert_eq!(fx1n_v2.firmware_version, "v2.10");
        assert_eq!(fx1n_v2.detected_series, Some(FxSeries::Fx1n));
    }
}
