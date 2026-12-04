//! Cross-platform serial port helpers for talking to the FXLadder Studio Micro-VM
//! (RP2040 USB-CDC) on Linux, Windows and macOS.
//!
//! All port enumeration, auto-detection, port-name normalisation and opening
//! logic lives here so the UI code does not need any platform-specific
//! (`/dev`, `/sys`, `stty`) handling.

use std::io::{self, Read, Write};
use std::time::Duration;

pub use serialport::SerialPort;

/// Raspberry Pi USB vendor ID (RP2040 / Pico based devices).
pub const RP2040_VID: u16 = 0x2E8A;

/// Standard Mitsubishi FX1N/FX3U 7E1 baud rates ordered by priority for Auto-Scan.
pub const FX_BAUD_RATES: &[u32] = &[38_400, 9_600, 19_200, 57_600, 115_200];

/// Baud rate labels shown in serial ComboBoxes.
pub const FX_BAUD_LABELS: &[&str] = &["9600", "19200", "38400", "57600", "115200"];

/// Human-readable hint describing typical Mitsubishi FX usage for a baud rate.
pub fn baud_rate_hint(baud: u32) -> &'static str {
    match baud {
        9_600 => "Classic FX1N / FX2N / RS-232",
        19_200 => "Standard FX1N / FX3U",
        38_400 => "FX1N / FX3U Default",
        57_600 => "High-Speed FX3U",
        115_200 => "High-Speed USB / FX3U",
        _ => "Custom 7E1",
    }
}

/// Decode a Mitsubishi FX serial format word (`D8120` / `D8400` / `D8420`) into a concise
/// human-readable string such as `"9600 bps · 8N1"` or `"Default (0x0000)"`.
pub fn decode_fx_comm_format(word: u16) -> String {
    if word == 0 {
        return "Default (0x0000)".to_string();
    }
    let data_bits = if (word & 0x01) != 0 { 8 } else { 7 };
    let parity = match (word >> 1) & 0x03 {
        0b00 => 'N',
        0b01 => 'O',
        0b11 => 'E',
        _ => '?',
    };
    let stop_bits = if (word & 0x08) != 0 { 2 } else { 1 };
    let baud = match (word >> 4) & 0x0F {
        0x3 => Some(300u32),
        0x4 => Some(600),
        0x5 => Some(1_200),
        0x6 => Some(2_400),
        0x7 => Some(4_800),
        0x8 => Some(9_600),
        0x9 => Some(19_200),
        0xA => Some(38_400),
        0xB => Some(57_600),
        0xC => Some(115_200),
        _ => None,
    };
    if let Some(b) = baud {
        format!("{} bps · {}{}{}", b, data_bits, parity, stop_bits)
    } else {
        format!("Custom · {}{}{}", data_bits, parity, stop_bits)
    }
}

/// Product-string keywords identifying an FXLadder Studio / Micro-VM board.
const PLC_KEYWORDS: [&str; 5] = ["fxladder", "laduino", "uplc", "rp2040", "pico"];

/// Description of an enumerated serial port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfo {
    /// OS port name, e.g. `/dev/ttyACM0`, `COM3`, `/dev/cu.usbmodem1101`.
    pub name: String,
    /// Human readable description (USB product / manufacturer), may be empty.
    pub label: String,
    /// USB vendor ID if this is a USB serial device.
    pub vid: Option<u16>,
    /// True if the port is a USB serial device.
    pub is_usb: bool,
    /// True if the port looks like a Mitsubishi FX1N / FX3U board.
    pub is_plc: bool,
    /// True if the port is a Raspberry Pi Debugprobe (must never be auto-selected).
    pub is_debugprobe: bool,
}

impl PortInfo {
    /// Build a `PortInfo` from raw enumeration data and classify it.
    pub fn new(name: impl Into<String>, vid: Option<u16>, product: Option<&str>, is_usb: bool) -> Self {
        let name = name.into();
        let label = product.map(|p| p.trim().to_string()).unwrap_or_default();
        let lower = label.to_ascii_lowercase();
        let is_debugprobe = lower.contains("debugprobe");
        let is_plc = !is_debugprobe
            && (vid == Some(RP2040_VID) || PLC_KEYWORDS.iter().any(|k| lower.contains(k)));
        Self {
            name,
            label,
            vid,
            is_usb: is_usb || vid.is_some(),
            is_plc,
            is_debugprobe,
        }
    }

    /// Display string used in port pickers: `name (label)` or just `name`.
    pub fn display(&self) -> String {
        if self.label.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.label)
        }
    }
}

/// Compare two port names (case-insensitive on Windows, where `com3 == COM3`).
pub fn same_port(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Enumerate the serial ports currently present on the system, sorted by name.
pub fn list_ports() -> Vec<PortInfo> {
    let mut ports: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| keep_port_name(&p.port_name, matches!(p.port_type, serialport::SerialPortType::UsbPort(_))))
        .map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(usb) => {
                let product = usb
                    .product
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| sysfs_product(&p.port_name))
                    .or_else(|| usb.manufacturer.clone());
                PortInfo::new(p.port_name, Some(usb.vid), product.as_deref(), true)
            }
            _ => {
                let product = sysfs_product(&p.port_name);
                let is_usb = is_usb_tty_name(&p.port_name);
                PortInfo::new(p.port_name, None, product.as_deref(), is_usb)
            }
        })
        .collect();
    ports.sort_by(|a, b| a.name.cmp(&b.name));
    ports.dedup_by(|a, b| same_port(&a.name, &b.name));
    ports
}

/// Like [`list_ports`] but re-enumerates at most once per `max_age`.
///
/// Intended for per-frame UI code (e.g. connection indicators) where enumerating
/// ports every frame would be wasteful (especially on Windows / macOS).
pub fn list_ports_cached(max_age: Duration) -> Vec<PortInfo> {
    use std::sync::Mutex;
    use std::time::Instant;
    static CACHE: Mutex<Option<(Instant, Vec<PortInfo>)>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, ports)) = guard.as_ref() {
        if at.elapsed() < max_age {
            return ports.clone();
        }
    }
    let ports = list_ports();
    *guard = Some((Instant::now(), ports.clone()));
    ports
}

/// Cheap (cached) check whether the configured port (empty = auto) currently resolves
/// to a present device. Suitable for calling every UI frame.
pub fn configured_port_available(configured: &str) -> bool {
    resolve_from(configured, &list_ports_cached(Duration::from_millis(1000)), path_exists).is_some()
}

/// Filter out noisy, never-useful ports (legacy Linux `ttyS*` UARTs, macOS `tty.*` duplicates of `cu.*`).
fn keep_port_name(name: &str, is_usb: bool) -> bool {
    if cfg!(target_os = "linux") && !is_usb && name.starts_with("/dev/ttyS") {
        return false;
    }
    if cfg!(target_os = "macos") && name.starts_with("/dev/tty.") {
        return false;
    }
    true
}

fn is_usb_tty_name(name: &str) -> bool {
    name.contains("ttyACM") || name.contains("ttyUSB") || name.contains("usbmodem") || name.contains("usbserial")
}

/// Linux fallback: read the USB product string from sysfs (what the legacy code used).
#[cfg(target_os = "linux")]
fn sysfs_product(port_name: &str) -> Option<String> {
    let dev = port_name.strip_prefix("/dev/")?;
    std::fs::read_to_string(format!("/sys/class/tty/{}/device/../product", dev))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(not(target_os = "linux"))]
fn sysfs_product(_port_name: &str) -> Option<String> {
    None
}

/// Choose the best Micro-VM port from a list.
///
/// Priority 1: a port classified as PLC (RP2040 VID or matching product string), not a Debugprobe.
/// Priority 2: any USB serial port that is not a Debugprobe.
pub fn choose_plc_port(ports: &[PortInfo]) -> Option<String> {
    ports
        .iter()
        .find(|p| p.is_plc && !p.is_debugprobe)
        .or_else(|| ports.iter().find(|p| p.is_usb && !p.is_debugprobe))
        .map(|p| p.name.clone())
}

/// Auto-detect a connected FXLadder Studio Micro-VM board.
pub fn detect_plc_port() -> Option<String> {
    choose_plc_port(&list_ports())
}

/// Normalise a configured port string into an OS port name.
///
/// * strips a trailing ` (label)` suffix (e.g. `/dev/ttyACM0 (Laduino PLC)`, legacy `ttyUSB0 (Auto)`)
/// * returns `None` for an empty string / `Auto` meaning "auto-detect"
/// * on Unix, prefixes bare `tty*` / `cu.*` names with `/dev/`
pub fn normalize_port_name(configured: &str) -> Option<String> {
    let trimmed = configured.trim();
    let base = match trimmed.find(" (") {
        Some(idx) => trimmed[..idx].trim(),
        None => trimmed.split_whitespace().next().unwrap_or(""),
    };
    if base.is_empty() || base.eq_ignore_ascii_case("auto") || base.eq_ignore_ascii_case("(auto)") {
        return None;
    }
    if cfg!(unix) && (base.starts_with("tty") || base.starts_with("cu.")) {
        return Some(format!("/dev/{}", base));
    }
    Some(base.to_string())
}

/// Pure resolution logic behind [`resolve_port`], testable without hardware.
///
/// * When `configured` is empty / `"Auto"` (`normalize_port_name` returns `None`),
///   auto-detects a port via [`choose_plc_port`].
/// * When `configured` names an explicit port, returns that exact port if it is present
///   (listed in `ports` or `path_exists` says so), or `None` if it is missing (never
///   silently falling back to another port).
pub fn resolve_from(
    configured: &str,
    ports: &[PortInfo],
    path_exists: impl Fn(&str) -> bool,
) -> Option<String> {
    let Some(name) = normalize_port_name(configured) else {
        return choose_plc_port(ports);
    };
    let listed = ports.iter().find(|p| same_port(&p.name, &name));
    let present = listed.is_some() || path_exists(&name);
    if present {
        Some(listed.map(|p| p.name.clone()).unwrap_or(name))
    } else {
        None
    }
}

/// Resolve the user's configured port (may be empty = auto) into an openable port name.
pub fn resolve_port(configured: &str) -> Option<String> {
    resolve_from(configured, &list_ports(), path_exists)
}

fn path_exists(name: &str) -> bool {
    cfg!(unix) && !name.is_empty() && std::path::Path::new(name).exists()
}

/// Cheap presence check for a resolved port name (used for hotplug polling).
pub fn port_present(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    if cfg!(unix) {
        path_exists(name)
    } else {
        list_ports().iter().any(|p| same_port(&p.name, name))
    }
}

/// Parse a baud-rate setting string, defaulting to 38400 (Mitsubishi FX1N / FX3U 7E1).
pub fn parse_baud(baud: &str) -> u32 {
    baud.trim().parse::<u32>().ok().filter(|b| *b > 0).unwrap_or(38_400)
}

/// Read whatever bytes are available; a timeout (no data) is reported as `Ok(0)`.
/// Any other error (e.g. device unplugged) is returned as `Err`.
pub fn read_some<R: Read + ?Sized>(port: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    match port.read(buf) {
        Ok(n) => Ok(n),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(0)
        }
        Err(e) => Err(e),
    }
}

/// Open `port` in 7E1 mode (7 data bits, even parity, 1 stop bit, no flow control)
/// for Pico-PLC-FX1N/FX3U USB-CDC communication.
///
/// Uses `.preserve_dtr_on_open()` (`dtr_on_open: None`) so no DTR/RTS modem-control
/// ioctls (`TIOCMBIS`/`TIOCMBIC`) are issued on open:
/// - avoids intermittent `EPROTO` on USB-CDC adapters that dislike modem-control ioctls;
/// - avoids actively clearing `DTR=0` (which `.dtr_on_open(false)` would do via `TIOCMBIC`),
///   preserving Linux `cdc_acm`'s initial `DTR=1` so TinyUSB `tud_cdc_connected()` stays true.
pub fn open_fx_7e1(port: &str, baud: u32, timeout_ms: u64) -> io::Result<Box<dyn SerialPort>> {
    let builder = serialport::new(port, baud)
        .data_bits(serialport::DataBits::Seven)
        .parity(serialport::Parity::Even)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(Duration::from_millis(timeout_ms))
        .preserve_dtr_on_open();
    #[cfg(unix)]
    let builder = builder.exclusive(false);

    let mut attempt = 0;
    loop {
        match builder.clone().open() {
            Ok(p) => return Ok(p),
            Err(e) => {
                let err: io::Error = e.into();
                attempt += 1;
                if attempt >= 3 || err.kind() == io::ErrorKind::NotFound {
                    return Err(err);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Serial-port adapter implementing [`fxladder_core::FxTransport`].
pub struct SerialFxTransport {
    port: Box<dyn SerialPort>,
}

impl SerialFxTransport {
    pub fn new(port: Box<dyn SerialPort>) -> Self {
        Self { port }
    }
}

fn map_fx_io_error(e: io::Error) -> fxladder_core::FxError {
    match e.kind() {
        io::ErrorKind::BrokenPipe
        | io::ErrorKind::NotConnected
        | io::ErrorKind::UnexpectedEof => fxladder_core::FxError::Disconnected,
        _ => fxladder_core::FxError::Io(e.to_string()),
    }
}

impl fxladder_core::FxTransport for SerialFxTransport {
    fn write_all(&mut self, data: &[u8]) -> Result<(), fxladder_core::FxError> {
        self.port.write_all(data).map_err(map_fx_io_error)?;
        self.port.flush().map_err(map_fx_io_error)
    }

    fn read_some(&mut self, buf: &mut [u8]) -> Result<usize, fxladder_core::FxError> {
        read_some(&mut *self.port, buf).map_err(map_fx_io_error)
    }

    fn drain(&mut self) {
        let mut buf = [0u8; 512];
        let _ = read_some(&mut *self.port, &mut buf);
    }
}

/// Result of probing a serial port for a responding Mitsubishi FX1N/FX3U PLC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxProbeResult {
    pub port: String,
    pub baud: u32,
    pub model_id: Vec<u8>,
    pub model_id_hex: String,
    pub identity: fxladder_core::FxPlcIdentity,
    pub status: fxladder_core::FxStatus,
    pub latency_ms: u32,
}

/// Format raw model ID bytes as space-separated uppercase hex pairs (e.g. `"62 66"`).
pub fn format_model_id_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Probe a specific serial port and baud rate (`7E1`) for an FX PLC.
pub fn probe_fx_port(port: &str, baud: u32, timeout_ms: u64) -> Result<FxProbeResult, String> {
    let sp = open_fx_7e1(port, baud, timeout_ms)
        .map_err(|e| format!("Failed to open {} @ {} 7E1: {}", port, baud, e))?;
    let mut transport = SerialFxTransport::new(sp);
    fxladder_core::FxTransport::drain(&mut transport);
    let mut client = fxladder_core::FxClient::with_max_empty_reads(transport, 3);

    let start = std::time::Instant::now();
    client
        .handshake()
        .map_err(|e| format!("Handshake failed on {} @ {}: {}", port, baud, e))?;
    let model_id = client
        .read_model_id()
        .map_err(|e| format!("Model ID read failed on {} @ {}: {}", port, baud, e))?;
    let status = client
        .read_status()
        .map_err(|e| format!("Status read failed on {} @ {}: {}", port, baud, e))?;
    let identity = client.read_plc_identity(&model_id);
    let latency_ms = start.elapsed().as_millis() as u32;

    Ok(FxProbeResult {
        port: port.to_string(),
        baud,
        model_id_hex: format_model_id_hex(&model_id),
        model_id,
        identity,
        status,
        latency_ms,
    })
}

/// Order candidate ports for auto-scanning:
/// `preferred_port` first (if present), then `is_plc`, then `is_usb`, then remaining ports,
/// always filtering out `is_debugprobe`.
pub fn order_scan_candidates(ports: &[PortInfo], preferred_port: Option<&str>) -> Vec<PortInfo> {
    let pref_norm = preferred_port.and_then(normalize_port_name);
    let mut candidates: Vec<PortInfo> = ports
        .iter()
        .filter(|p| !p.is_debugprobe)
        .cloned()
        .collect();
    candidates.sort_by_key(|p| {
        let is_pref = pref_norm
            .as_deref()
            .map_or(false, |pref| same_port(&p.name, pref));
        let tier = if is_pref {
            0u8
        } else if p.is_plc {
            1u8
        } else if p.is_usb {
            2u8
        } else {
            3u8
        };
        (tier, p.name.clone())
    });
    candidates
}

/// Scan all non-debugprobe serial ports across [`FX_BAUD_RATES`] and return the first
/// responding Mitsubishi FX PLC.
pub fn auto_scan_fx_plc(preferred_port: Option<&str>) -> Result<FxProbeResult, String> {
    let ports = list_ports();
    let candidates = order_scan_candidates(&ports, preferred_port);
    if candidates.is_empty() {
        return Err("No serial ports found. Connect the FX1N / FX3U USB cable and click Refresh.".to_string());
    }

    for p in &candidates {
        for &baud in FX_BAUD_RATES {
            if let Ok(res) = probe_fx_port(&p.name, baud, 80) {
                return Ok(res);
            }
        }
    }

    Err(format!(
        "No FX PLC responded across {} port(s) ({} baud rates each). Verify cable, power, and 7E1 mode.",
        candidates.len(),
        FX_BAUD_RATES.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(name: &str) -> String {
        if cfg!(unix) {
            format!("/dev/{}", name)
        } else {
            name.to_string()
        }
    }

    fn sample_ports() -> Vec<PortInfo> {
        vec![
            PortInfo::new(dev("ttyACM0"), Some(RP2040_VID), Some("Debugprobe on Pico (CMSIS-DAP)"), true),
            PortInfo::new(dev("ttyACM1"), Some(RP2040_VID), Some("Laduino PLC"), true),
            PortInfo::new(dev("ttyUSB0"), Some(0x1A86), Some("USB Serial"), true),
        ]
    }

    #[test]
    fn classify_ports() {
        let p = sample_ports();
        assert!(p[0].is_debugprobe && !p[0].is_plc);
        assert!(p[1].is_plc && !p[1].is_debugprobe);
        assert!(!p[2].is_plc && p[2].is_usb);
        assert!(PortInfo::new("COM5", None, Some("uPLC Micro-VM"), false).is_plc);
        assert!(PortInfo::new("COM6", Some(RP2040_VID), None, true).is_plc);
        assert_eq!(p[1].display(), format!("{} (Laduino PLC)", dev("ttyACM1")));
        assert_eq!(PortInfo::new("COM1", None, None, false).display(), "COM1");
    }

    #[test]
    fn normalize_strips_labels_and_auto() {
        assert_eq!(normalize_port_name(""), None);
        assert_eq!(normalize_port_name("   "), None);
        assert_eq!(normalize_port_name("Auto"), None);
        assert_eq!(normalize_port_name("(Auto)"), None);
        assert_eq!(normalize_port_name("COM3"), Some("COM3".to_string()));
        assert_eq!(normalize_port_name("COM3 (USB Serial Device)"), Some("COM3".to_string()));
        assert_eq!(
            normalize_port_name("/dev/ttyACM1 (Laduino PLC)"),
            Some("/dev/ttyACM1".to_string())
        );
        assert_eq!(normalize_port_name("ttyUSB0 (Auto)"), Some(dev("ttyUSB0")));
        assert_eq!(normalize_port_name("ttyACM0"), Some(dev("ttyACM0")));
    }

    #[test]
    fn choose_prefers_plc_and_skips_debugprobe() {
        let ports = sample_ports();
        assert_eq!(choose_plc_port(&ports), Some(dev("ttyACM1")));
        // Without the PLC: fall back to any non-debugprobe USB port
        let no_plc: Vec<_> = ports.iter().filter(|p| !p.is_plc).cloned().collect();
        assert_eq!(choose_plc_port(&no_plc), Some(dev("ttyUSB0")));
        // Only a debugprobe / non-USB legacy port: nothing
        let only_dbg = vec![ports[0].clone(), PortInfo::new("COM1", None, None, false)];
        assert_eq!(choose_plc_port(&only_dbg), None);
        assert_eq!(choose_plc_port(&[]), None);
    }

    #[test]
    fn resolve_logic() {
        let ports = sample_ports();
        let none = |_: &str| false;
        // empty / "Auto" = auto-detect via choose_plc_port
        assert_eq!(resolve_from("", &ports, none), Some(dev("ttyACM1")));
        assert_eq!(resolve_from("Auto", &ports, none), Some(dev("ttyACM1")));
        assert_eq!(resolve_from("(Auto)", &ports, none), Some(dev("ttyACM1")));
        // configured existing port kept (label stripped)
        assert_eq!(
            resolve_from(&format!("{} (USB Serial)", dev("ttyUSB0")), &ports, none),
            Some(dev("ttyUSB0"))
        );
        // configured existing port respected strictly (never hijacks another port)
        assert_eq!(resolve_from(&dev("ttyACM0"), &ports, none), Some(dev("ttyACM0")));
        // configured missing port returns None even when other ports are present
        assert_eq!(resolve_from("ttyACM9 (Auto)", &ports, none), None);
        assert_eq!(resolve_from(&dev("ttyUSB1"), &ports, none), None);
        // configured missing and nothing to detect
        assert_eq!(resolve_from("ttyACM9", &[], none), None);
        // configured not listed but path exists (e.g. symlink)
        assert_eq!(
            resolve_from("/dev/laduino", &[], |p: &str| p == "/dev/laduino"),
            Some("/dev/laduino".to_string())
        );
        // debugprobe only: still returned when explicitly configured
        let dbg_only = vec![ports[0].clone()];
        assert_eq!(resolve_from(&dev("ttyACM0"), &dbg_only, none), Some(dev("ttyACM0")));
    }

    #[test]
    fn resolve_strips_label_suffix() {
        // Configured value carrying a " (label)" suffix resolves to the bare port name.
        let ports = sample_ports();
        let none = |_: &str| false;
        assert_eq!(
            resolve_from(&format!("{} (Laduino PLC)", dev("ttyACM1")), &ports, none),
            Some(dev("ttyACM1"))
        );
        let com = vec![PortInfo::new("COM7", None, Some("USB Serial Device"), true)];
        assert_eq!(resolve_from("COM7 (USB Serial Device)", &com, none), Some("COM7".to_string()));
    }

    #[test]
    fn baud_parsing() {
        assert_eq!(parse_baud("57600"), 57600);
        assert_eq!(parse_baud(" 9600 "), 9600);
        assert_eq!(parse_baud("abc"), 38_400);
        assert_eq!(parse_baud("0"), 38_400);
    }

    struct MockReader(Vec<io::Result<Vec<u8>>>);
    impl Read for MockReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.remove(0) {
                Ok(data) => {
                    buf[..data.len()].copy_from_slice(&data);
                    Ok(data.len())
                }
                Err(e) => Err(e),
            }
        }
    }

    #[test]
    fn read_some_maps_timeout_to_zero() {
        let mut r = MockReader(vec![
            Err(io::Error::new(io::ErrorKind::TimedOut, "timeout")),
            Err(io::Error::new(io::ErrorKind::WouldBlock, "again")),
            Ok(vec![0xAA, 0x83]),
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "unplugged")),
        ]);
        let mut buf = [0u8; 8];
        assert_eq!(read_some(&mut r, &mut buf).unwrap(), 0);
        assert_eq!(read_some(&mut r, &mut buf).unwrap(), 0);
        assert_eq!(read_some(&mut r, &mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], &[0xAA, 0x83]);
        assert!(read_some(&mut r, &mut buf).is_err());
    }

    #[test]
    fn order_scan_candidates_prioritizes_preferred_plc_usb_and_skips_debugprobe() {
        let ports = vec![
            PortInfo::new(dev("ttyS0"), None, None, false),
            PortInfo::new(dev("ttyACM0"), Some(RP2040_VID), Some("Debugprobe on Pico"), true),
            PortInfo::new(dev("ttyUSB0"), Some(0x1A86), Some("USB Serial"), true),
            PortInfo::new(dev("ttyACM1"), Some(RP2040_VID), Some("Laduino PLC"), true),
        ];
        let ordered = order_scan_candidates(&ports, Some(&dev("ttyUSB0")));
        let names: Vec<_> = ordered.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec![dev("ttyUSB0"), dev("ttyACM1"), dev("ttyS0")]);
        assert_eq!(format_model_id_hex(&[0x62, 0x66]), "62 66");
    }

    #[test]
    fn baud_rate_hint_and_decode_fx_comm_format_work() {
        assert_eq!(baud_rate_hint(9_600), "Classic FX1N / FX2N / RS-232");
        assert_eq!(baud_rate_hint(19_200), "Standard FX1N / FX3U");
        assert_eq!(baud_rate_hint(38_400), "FX1N / FX3U Default");
        assert_eq!(baud_rate_hint(57_600), "High-Speed FX3U");
        assert_eq!(baud_rate_hint(115_200), "High-Speed USB / FX3U");
        assert_eq!(baud_rate_hint(230_400), "Custom 7E1");

        assert_eq!(decode_fx_comm_format(0x0000), "Default (0x0000)");
        assert_eq!(decode_fx_comm_format(0x0C81), "9600 bps · 8N1");
        assert_eq!(decode_fx_comm_format(0x30A7), "38400 bps · 8E1");
        assert_eq!(decode_fx_comm_format(0x0086), "9600 bps · 7E1");
    }
}
