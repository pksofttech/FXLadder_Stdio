//! Dual-Role Modbus TCP Bridge for Factory I/O Simulator Integration.
//!
//! Pure `std::net` implementation (zero external crate dependencies) supporting:
//! - **Client Mode** (default): Connects to Factory I/O's built-in Modbus TCP/IP Server
//!   (default `127.0.0.1:1502`), polling Discrete Inputs (`FC 0x02`) and Input Registers (`FC 0x04`),
//!   and writing Coils (`FC 0x0F`) and Holding Registers (`FC 0x10`).
//! - **Server Mode**: Listens as a Modbus TCP Server (default `127.0.0.1:1502`) for Factory I/O's
//!   Modbus TCP/IP Client driver, serving PLC outputs (`Y0..Y17`, `D[ao_reg_base..]`) on read
//!   functions (`FC 0x02`, `FC 0x04`) and accepting sensor writes (`X0..X27`, `D[ai_reg_base..]`)
//!   on write functions (`FC 0x05`, `FC 0x06`, `FC 0x0F`, `FC 0x10`) and readback (`FC 0x01`, `FC 0x03`).

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub const MB_FC_READ_COILS: u8 = 0x01;
pub const MB_FC_READ_DISCRETE_INPUTS: u8 = 0x02;
pub const MB_FC_READ_HOLDING_REGISTERS: u8 = 0x03;
pub const MB_FC_READ_INPUT_REGISTERS: u8 = 0x04;
pub const MB_FC_WRITE_SINGLE_COIL: u8 = 0x05;
pub const MB_FC_WRITE_SINGLE_REGISTER: u8 = 0x06;
pub const MB_FC_WRITE_MULTIPLE_COILS: u8 = 0x0F;
pub const MB_FC_WRITE_MULTIPLE_REGISTERS: u8 = 0x10;

pub const DEFAULT_FACTORY_IO_HOST: &str = "127.0.0.1";
pub const DEFAULT_FACTORY_IO_PORT: u16 = 1502;
pub const DEFAULT_FACTORY_IO_UNIT_ID: u8 = 1;

/// Mitsubishi FX1N / FX3U Digital Inputs: `X0..X27` (octal, 24 bits)
pub const MAX_FACTORY_IO_DI: usize = 24;
/// Mitsubishi FX1N / FX3U Digital Outputs: `Y0..Y17` (octal, 16 bits)
pub const MAX_FACTORY_IO_DO: usize = 16;
/// Analog Input Registers mapped to `D[ai_reg_base..]`
pub const MAX_FACTORY_IO_AI: usize = 8;
/// Analog Output Registers mapped to `D[ao_reg_base..]`
pub const MAX_FACTORY_IO_AO: usize = 8;

const MB_EX_ILLEGAL_FUNCTION: u8 = 0x01;
const MB_EX_ILLEGAL_DATA_ADDRESS: u8 = 0x02;
const MB_EX_ILLEGAL_DATA_VALUE: u8 = 0x03;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ModbusTcpRole {
    /// FXLadder Studio connects to Factory I/O Modbus TCP/IP Server.
    #[default]
    Client,
    /// FXLadder Studio listens for Factory I/O Modbus TCP/IP Client.
    Server,
}

impl ModbusTcpRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Client => "Modbus TCP Client",
            Self::Server => "Modbus TCP Server",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Client => "Client",
            Self::Server => "Server",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModbusMapKind {
    DiscreteInput,
    Coil,
    InputRegister,
    HoldingRegister,
}

impl ModbusMapKind {
    pub const ALL: [Self; 4] = [
        Self::DiscreteInput,
        Self::Coil,
        Self::InputRegister,
        Self::HoldingRegister,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DiscreteInput => "Discrete Input (FC02)",
            Self::Coil => "Coil (FC01/05/0F)",
            Self::InputRegister => "Input Reg (FC04)",
            Self::HoldingRegister => "Holding Reg (FC03/06/10)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModbusMappingRule {
    pub enabled: bool,
    pub kind: ModbusMapKind,
    pub modbus_addr: u16,
    pub count: u16,
    pub plc_device: String,
    pub label: String,
}

fn default_io_timeout_ms() -> u64 {
    300
}

fn default_reconnect_delay_ms() -> u64 {
    500
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePreset {
    PksFactorySim,
    FxStandard,
    ScadaHmi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeProbeResult {
    pub endpoint: String,
    pub latency_ms: u32,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FactoryIoConfig {
    pub role: ModbusTcpRole,
    pub host: String,
    pub port: u16,
    pub unit_id: u8,
    pub poll_interval_ms: u64,
    #[serde(default = "default_io_timeout_ms")]
    pub io_timeout_ms: u64,
    #[serde(default = "default_true")]
    pub auto_reconnect: bool,
    #[serde(default = "default_reconnect_delay_ms")]
    pub reconnect_delay_ms: u64,
    #[serde(default = "default_true")]
    pub auto_run_simulator: bool,
    pub di_count: usize,
    pub do_count: usize,
    pub ai_count: usize,
    pub ao_count: usize,
    pub ai_reg_base: u16,
    pub ao_reg_base: u16,
    #[serde(default)]
    pub di_modbus_base: u16,
    #[serde(default)]
    pub do_modbus_base: u16,
    #[serde(default)]
    pub ai_modbus_base: u16,
    #[serde(default)]
    pub ao_modbus_base: u16,
    #[serde(default)]
    pub custom_mappings: Vec<ModbusMappingRule>,
}

impl Default for FactoryIoConfig {
    fn default() -> Self {
        Self {
            role: ModbusTcpRole::Client,
            host: DEFAULT_FACTORY_IO_HOST.to_string(),
            port: DEFAULT_FACTORY_IO_PORT,
            unit_id: DEFAULT_FACTORY_IO_UNIT_ID,
            poll_interval_ms: 20,
            io_timeout_ms: default_io_timeout_ms(),
            auto_reconnect: true,
            reconnect_delay_ms: default_reconnect_delay_ms(),
            auto_run_simulator: true,
            di_count: 16,
            do_count: 16,
            ai_count: 8,
            ao_count: 8,
            ai_reg_base: 100,
            ao_reg_base: 200,
            di_modbus_base: 0,
            do_modbus_base: 0,
            ai_modbus_base: 0,
            ao_modbus_base: 0,
            custom_mappings: Vec::new(),
        }
    }
}

impl FactoryIoConfig {
    /// Returns a sanitized copy with all counts, intervals, and register bases clamped safely.
    pub fn normalized(&self) -> Self {
        let host = self.host.trim();
        Self {
            role: self.role,
            host: if host.is_empty() {
                DEFAULT_FACTORY_IO_HOST.to_string()
            } else {
                host.to_string()
            },
            port: self.port.max(1),
            unit_id: self.unit_id.clamp(1, 247),
            poll_interval_ms: self.poll_interval_ms.clamp(10, 500),
            io_timeout_ms: self.io_timeout_ms.clamp(100, 3000),
            auto_reconnect: self.auto_reconnect,
            reconnect_delay_ms: self.reconnect_delay_ms.clamp(100, 5000),
            auto_run_simulator: self.auto_run_simulator,
            di_count: self.di_count.min(MAX_FACTORY_IO_DI),
            do_count: self.do_count.min(MAX_FACTORY_IO_DO),
            ai_count: self.ai_count.min(MAX_FACTORY_IO_AI),
            ao_count: self.ao_count.min(MAX_FACTORY_IO_AO),
            ai_reg_base: self.ai_reg_base.min(7990),
            ao_reg_base: self.ao_reg_base.min(7990),
            di_modbus_base: self.di_modbus_base.min(65500),
            do_modbus_base: self.do_modbus_base.min(65500),
            ai_modbus_base: self.ai_modbus_base.min(65500),
            ao_modbus_base: self.ao_modbus_base.min(65500),
            custom_mappings: self.custom_mappings.clone(),
        }
    }

    /// Apply preset for PKS Factory Simulator (standard 16 DI / 16 DO, 8 AI @ D100, 8 AO @ D200, port 1502).
    pub fn apply_preset_pks_factory_sim(&mut self) {
        if self.host.trim().is_empty() {
            self.host = DEFAULT_FACTORY_IO_HOST.to_string();
        }
        self.port = DEFAULT_FACTORY_IO_PORT;
        self.unit_id = DEFAULT_FACTORY_IO_UNIT_ID;
        self.di_count = 16;
        self.do_count = 16;
        self.ai_count = 8;
        self.ao_count = 8;
        self.ai_reg_base = 100;
        self.ao_reg_base = 200;
        self.di_modbus_base = 0;
        self.do_modbus_base = 0;
        self.ai_modbus_base = 0;
        self.ao_modbus_base = 0;
        self.custom_mappings.clear();
    }

    /// Apply preset for FX Standard full I/O (24 DI / 16 DO, 8 AI @ D100, 8 AO @ D200, zero Modbus offsets).
    pub fn apply_preset_fx_standard(&mut self) {
        self.di_count = MAX_FACTORY_IO_DI;
        self.do_count = MAX_FACTORY_IO_DO;
        self.ai_count = MAX_FACTORY_IO_AI;
        self.ao_count = MAX_FACTORY_IO_AO;
        self.ai_reg_base = 100;
        self.ao_reg_base = 200;
        self.di_modbus_base = 0;
        self.do_modbus_base = 0;
        self.ai_modbus_base = 0;
        self.ao_modbus_base = 0;
        self.custom_mappings.clear();
    }

    /// Apply preset for SCADA / HMI: maps Coils `0..16 <-> M0..M15` and Holding Registers `0..16 <-> D0..D15`.
    pub fn apply_preset_scada_hmi(&mut self) {
        self.custom_mappings = vec![
            ModbusMappingRule {
                enabled: true,
                kind: ModbusMapKind::Coil,
                modbus_addr: 0,
                count: 16,
                plc_device: "M0".to_string(),
                label: "HMI Coils (M0..M15)".to_string(),
            },
            ModbusMappingRule {
                enabled: true,
                kind: ModbusMapKind::HoldingRegister,
                modbus_addr: 0,
                count: 16,
                plc_device: "D0".to_string(),
                label: "HMI Registers (D0..D15)".to_string(),
            },
        ];
    }

    /// Detect which built-in preset matches the current I/O & custom mapping configuration.
    pub fn active_preset(&self) -> Option<BridgePreset> {
        let has_scada_coil = self.custom_mappings.iter().any(|r| {
            r.enabled
                && r.kind == ModbusMapKind::Coil
                && r.modbus_addr == 0
                && r.count == 16
                && r.plc_device.trim().eq_ignore_ascii_case("M0")
        });
        let has_scada_reg = self.custom_mappings.iter().any(|r| {
            r.enabled
                && r.kind == ModbusMapKind::HoldingRegister
                && r.modbus_addr == 0
                && r.count == 16
                && r.plc_device.trim().eq_ignore_ascii_case("D0")
        });
        if self.custom_mappings.len() == 2 && has_scada_coil && has_scada_reg {
            return Some(BridgePreset::ScadaHmi);
        }

        if self.custom_mappings.is_empty()
            && self.ai_reg_base == 100
            && self.ao_reg_base == 200
            && self.di_modbus_base == 0
            && self.do_modbus_base == 0
            && self.ai_modbus_base == 0
            && self.ao_modbus_base == 0
        {
            if self.di_count == 16
                && self.do_count == 16
                && self.ai_count == 8
                && self.ao_count == 8
            {
                return Some(BridgePreset::PksFactorySim);
            }
            if self.di_count == MAX_FACTORY_IO_DI
                && self.do_count == MAX_FACTORY_IO_DO
                && self.ai_count == MAX_FACTORY_IO_AI
                && self.ao_count == MAX_FACTORY_IO_AO
            {
                return Some(BridgePreset::FxStandard);
            }
        }

        None
    }
}

#[derive(Debug, Clone)]
pub struct FactoryIoShared {
    pub discrete_inputs: [bool; MAX_FACTORY_IO_DI],
    pub coils: [bool; MAX_FACTORY_IO_DO],
    pub input_regs: [i32; MAX_FACTORY_IO_AI],
    pub holding_regs: [i32; MAX_FACTORY_IO_AO],
    pub custom_bits_in: BTreeMap<String, bool>,
    pub custom_bits_out: BTreeMap<String, bool>,
    pub custom_words_in: BTreeMap<String, i16>,
    pub custom_words_out: BTreeMap<String, i16>,
    pub connected: bool,
    pub listening: bool,
    pub peer_addr: Option<String>,
    pub status_text: String,
    pub last_error: Option<String>,
    pub tx_count: u64,
    pub rx_count: u64,
    pub error_count: u64,
    pub latency_ms: u32,
}

impl Default for FactoryIoShared {
    fn default() -> Self {
        Self {
            discrete_inputs: [false; MAX_FACTORY_IO_DI],
            coils: [false; MAX_FACTORY_IO_DO],
            input_regs: [0; MAX_FACTORY_IO_AI],
            holding_regs: [0; MAX_FACTORY_IO_AO],
            custom_bits_in: BTreeMap::new(),
            custom_bits_out: BTreeMap::new(),
            custom_words_in: BTreeMap::new(),
            custom_words_out: BTreeMap::new(),
            connected: false,
            listening: false,
            peer_addr: None,
            status_text: "Disconnected".to_string(),
            last_error: None,
            tx_count: 0,
            rx_count: 0,
            error_count: 0,
            latency_ms: 0,
        }
    }
}

/// Expand a base FX3U device address + linear offset into a canonical FX3U device string
/// (octal for `X`/`Y`, decimal for `M`/`S`/`D`/`T`/`C`).
pub fn offset_plc_device(base: &str, offset: usize) -> Option<String> {
    let u = base.trim().to_ascii_uppercase();
    let mut chars = u.chars();
    let pfx = chars.next()?;
    let rest = chars.as_str();
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match pfx {
        'X' | 'Y' => {
            if rest.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let start = usize::from_str_radix(rest, 8).ok()?;
            Some(format!("{}{:o}", pfx, start + offset))
        }
        'M' | 'S' | 'D' | 'T' | 'C' => {
            let start = rest.parse::<usize>().ok()?;
            Some(format!("{}{}", pfx, start + offset))
        }
        _ => None,
    }
}

/// Validate a base FX3U PLC device address and count, returning the resolved range
/// (e.g. `"M0..M15"`, `"X0..X17"`, or `"M0"` when `count == 1`) or a descriptive error message.
pub fn validate_plc_device_range(base: &str, count: u16) -> Result<String, String> {
    if count == 0 {
        return Err("Count must be >= 1".to_string());
    }
    let trimmed = base.trim();
    if trimmed.is_empty() {
        return Err("Empty device".to_string());
    }
    let u = trimmed.to_ascii_uppercase();
    let mut chars = u.chars();
    let pfx = chars.next().unwrap();
    let rest = chars.as_str();
    if !matches!(pfx, 'X' | 'Y' | 'M' | 'S' | 'D' | 'T' | 'C') {
        return Err("Unsupported prefix (use X/Y/M/S/D/T/C)".to_string());
    }
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return Err("Invalid device index (digits expected)".to_string());
    }
    if matches!(pfx, 'X' | 'Y') && rest.chars().any(|c| c == '8' || c == '9') {
        return Err("Invalid octal digit (8/9) for X/Y".to_string());
    }
    let first = offset_plc_device(trimmed, 0)
        .ok_or_else(|| "Invalid PLC device address".to_string())?;
    if count == 1 {
        return Ok(first);
    }
    let last = offset_plc_device(trimmed, count as usize - 1)
        .ok_or_else(|| "Device address overflow".to_string())?;
    Ok(format!("{}..{}", first, last))
}

/// Perform a one-shot connection/port probe for the configured Modbus TCP endpoint.
///
/// - **Client mode**: connects with `io_timeout_ms`, sends a lightweight 1-item Modbus read,
///   validates the MBAP response (including valid Modbus exceptions, which prove a live server),
///   and returns the measured RTT latency.
/// - **Server mode**: verifies the bind address & port are available via `TcpListener::bind`.
pub fn probe_modbus_tcp(cfg: &FactoryIoConfig) -> Result<BridgeProbeResult, String> {
    let cfg = cfg.normalized();
    let endpoint = format!("{}:{}", cfg.host, cfg.port);

    match cfg.role {
        ModbusTcpRole::Client => {
            let timeout = Duration::from_millis(cfg.io_timeout_ms);
            let start = Instant::now();
            let mut stream = connect_with_timeout(&cfg.host, cfg.port, timeout)
                .map_err(|e| format!("TCP connect to {} failed: {}", endpoint, e))?;
            let _ = stream.set_nodelay(true);
            let _ = stream.set_read_timeout(Some(timeout));
            let _ = stream.set_write_timeout(Some(timeout));
            let peer = stream
                .peer_addr()
                .map(|a| a.to_string())
                .unwrap_or_else(|_| endpoint.clone());

            let (req_fc, req_addr) = if cfg.di_count > 0 {
                (MB_FC_READ_DISCRETE_INPUTS, cfg.di_modbus_base)
            } else if cfg.ai_count > 0 {
                (MB_FC_READ_INPUT_REGISTERS, cfg.ai_modbus_base)
            } else if let Some(rule) = cfg
                .custom_mappings
                .iter()
                .find(|r| r.enabled && r.count > 0)
            {
                match rule.kind {
                    ModbusMapKind::InputRegister => (MB_FC_READ_INPUT_REGISTERS, rule.modbus_addr),
                    ModbusMapKind::DiscreteInput => (MB_FC_READ_DISCRETE_INPUTS, rule.modbus_addr),
                    ModbusMapKind::HoldingRegister => {
                        (MB_FC_READ_HOLDING_REGISTERS, rule.modbus_addr)
                    }
                    ModbusMapKind::Coil => (MB_FC_READ_COILS, rule.modbus_addr),
                }
            } else {
                (MB_FC_READ_COILS, 0)
            };

            let req_pdu = encode_read_pdu(req_fc, req_addr, 1);
            let tx_id: u16 = 0x504B;
            let frame = build_mbap_frame(tx_id, cfg.unit_id, &req_pdu);
            stream
                .write_all(&frame)
                .map_err(|e| format!("Failed to send Modbus probe to {}: {}", peer, e))?;

            let resp = read_mbap_frame(&mut stream)
                .map_err(|e| format!("Failed to read Modbus response from {}: {}", peer, e))?;
            let Some((resp_tx_id, _resp_unit, resp_pdu)) = resp else {
                return Err(format!(
                    "Modbus TCP probe to {} timed out after {} ms",
                    peer, cfg.io_timeout_ms
                ));
            };
            if resp_tx_id != tx_id {
                return Err(format!(
                    "MBAP transaction ID mismatch (expected 0x{:04X}, got 0x{:04X})",
                    tx_id, resp_tx_id
                ));
            }
            if resp_pdu.is_empty() {
                return Err("Empty Modbus response PDU".to_string());
            }

            let latency_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            let detail = if (resp_pdu[0] & 0x80) != 0 {
                let ex_code = resp_pdu.get(1).copied().unwrap_or(0);
                format!(
                    "Modbus TCP server reachable (FC 0x{:02X} @ {} exception 0x{:02X})",
                    req_fc, req_addr, ex_code
                )
            } else {
                format!(
                    "Modbus FC 0x{:02X} @ {} OK (Unit ID {})",
                    req_fc, req_addr, cfg.unit_id
                )
            };
            Ok(BridgeProbeResult {
                endpoint: peer,
                latency_ms,
                detail,
            })
        }
        ModbusTcpRole::Server => match TcpListener::bind((cfg.host.as_str(), cfg.port)) {
            Ok(listener) => {
                let bound = listener
                    .local_addr()
                    .map(|a| a.to_string())
                    .unwrap_or(endpoint);
                drop(listener);
                Ok(BridgeProbeResult {
                    endpoint: bound,
                    latency_ms: 0,
                    detail: "Port is available for Server bind".to_string(),
                })
            }
            Err(e) => Err(format!("Cannot bind {}: {}", endpoint, e)),
        },
    }
}

/// Apply incoming custom Modbus bits & words from `FactoryIoShared` into the local `PlcSimulator`.
pub fn apply_custom_mappings_to_simulator(
    shared: &FactoryIoShared,
    sim: &mut fxladder_core::PlcSimulator,
) {
    for (dev, &val) in &shared.custom_bits_in {
        sim.set_var_value(dev, val);
    }
    for (dev, &val) in &shared.custom_words_in {
        sim.write_word(dev, i32::from(val));
    }
}

/// Collect outgoing custom Modbus bits & words from the local `PlcSimulator` into `FactoryIoShared`.
pub fn collect_custom_mappings_from_simulator(
    cfg: &FactoryIoConfig,
    sim: &fxladder_core::PlcSimulator,
    shared: &mut FactoryIoShared,
) {
    for rule in &cfg.custom_mappings {
        if !rule.enabled || rule.count == 0 {
            continue;
        }
        if cfg.role == ModbusTcpRole::Client
            && matches!(
                rule.kind,
                ModbusMapKind::DiscreteInput | ModbusMapKind::InputRegister
            )
        {
            continue;
        }
        for i in 0..rule.count as usize {
            let Some(dev) = offset_plc_device(&rule.plc_device, i) else {
                continue;
            };
            match rule.kind {
                ModbusMapKind::Coil | ModbusMapKind::DiscreteInput => {
                    shared
                        .custom_bits_out
                        .insert(dev.clone(), sim.get_var_value(&dev));
                }
                ModbusMapKind::HoldingRegister | ModbusMapKind::InputRegister => {
                    let w = sim
                        .read_word(&dev)
                        .clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                    shared.custom_words_out.insert(dev, w);
                }
            }
        }
    }
}

pub struct ModbusTcpBridgeHandle {
    shared: Arc<Mutex<FactoryIoShared>>,
    stop_flag: Option<Arc<AtomicBool>>,
    worker: Option<JoinHandle<()>>,
    active_role: Option<ModbusTcpRole>,
}

impl Default for ModbusTcpBridgeHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl ModbusTcpBridgeHandle {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(FactoryIoShared::default())),
            stop_flag: None,
            worker: None,
            active_role: None,
        }
    }

    pub fn shared(&self) -> Arc<Mutex<FactoryIoShared>> {
        Arc::clone(&self.shared)
    }

    pub fn is_running(&self) -> bool {
        self.worker.as_ref().is_some_and(|h| !h.is_finished())
    }

    pub fn active_role(&self) -> Option<ModbusTcpRole> {
        if self.is_running() {
            self.active_role
        } else {
            None
        }
    }

    pub fn start(&mut self, config: FactoryIoConfig) {
        self.stop();
        let cfg = config.normalized();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop_flag);
        let shared = Arc::clone(&self.shared);

        if let Ok(mut guard) = shared.lock() {
            guard.connected = false;
            guard.listening = false;
            guard.peer_addr = None;
            guard.last_error = None;
            guard.tx_count = 0;
            guard.rx_count = 0;
            guard.error_count = 0;
            guard.latency_ms = 0;
            guard.custom_bits_in.clear();
            guard.custom_bits_out.clear();
            guard.custom_words_in.clear();
            guard.custom_words_out.clear();
            guard.status_text = match cfg.role {
                ModbusTcpRole::Client => format!("Connecting to {}:{}...", cfg.host, cfg.port),
                ModbusTcpRole::Server => format!("Starting server on {}:{}...", cfg.host, cfg.port),
            };
        }

        let role = cfg.role;
        let handle = thread::spawn(move || match role {
            ModbusTcpRole::Client => run_client_worker(cfg, shared, worker_stop),
            ModbusTcpRole::Server => run_server_worker(cfg, shared, worker_stop),
        });

        self.stop_flag = Some(stop_flag);
        self.worker = Some(handle);
        self.active_role = Some(role);
    }

    pub fn reset_counters(&self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.tx_count = 0;
            guard.rx_count = 0;
            guard.error_count = 0;
            guard.last_error = None;
        }
    }

    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        self.active_role = None;
        if let Ok(mut guard) = self.shared.lock() {
            guard.connected = false;
            guard.listening = false;
            guard.peer_addr = None;
            guard.latency_ms = 0;
            guard.status_text = "Disconnected".to_string();
        }
    }
}

impl Drop for ModbusTcpBridgeHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

// =============================================================================
// Modbus TCP / MBAP Protocol Helpers
// =============================================================================

/// Build a Modbus TCP ADU (`7-byte MBAP header + PDU`).
pub fn build_mbap_frame(tx_id: u16, unit_id: u8, pdu: &[u8]) -> Vec<u8> {
    let length = (1usize + pdu.len()) as u16;
    let mut frame = Vec::with_capacity(7 + pdu.len());
    frame.extend_from_slice(&tx_id.to_be_bytes());
    frame.extend_from_slice(&0u16.to_be_bytes()); // Protocol ID = 0 (Modbus)
    frame.extend_from_slice(&length.to_be_bytes());
    frame.push(unit_id);
    frame.extend_from_slice(pdu);
    frame
}

/// Encode a Modbus Read PDU (`FC 0x01..0x04`): `[fc, start_hi, start_lo, count_hi, count_lo]`.
pub fn encode_read_pdu(fc: u8, start_addr: u16, count: u16) -> [u8; 5] {
    let s = start_addr.to_be_bytes();
    let c = count.to_be_bytes();
    [fc, s[0], s[1], c[0], c[1]]
}

/// Encode a Modbus Write Multiple Coils PDU (`FC 0x0F`).
pub fn encode_write_coils_pdu(start_addr: u16, coils: &[bool]) -> Vec<u8> {
    let qty = coils.len() as u16;
    let byte_count = coils.len().div_ceil(8);
    let mut pdu = Vec::with_capacity(6 + byte_count);
    pdu.push(MB_FC_WRITE_MULTIPLE_COILS);
    pdu.extend_from_slice(&start_addr.to_be_bytes());
    pdu.extend_from_slice(&qty.to_be_bytes());
    pdu.push(byte_count as u8);
    let mut packed = vec![0u8; byte_count];
    for (i, &bit) in coils.iter().enumerate() {
        if bit {
            packed[i / 8] |= 1u8 << (i % 8);
        }
    }
    pdu.extend_from_slice(&packed);
    pdu
}

/// Encode a Modbus Write Multiple Registers PDU (`FC 0x10`) using signed 16-bit big-endian words.
pub fn encode_write_regs_pdu(start_addr: u16, regs: &[i32]) -> Vec<u8> {
    let qty = regs.len() as u16;
    let byte_count = (regs.len() * 2) as u8;
    let mut pdu = Vec::with_capacity(6 + regs.len() * 2);
    pdu.push(MB_FC_WRITE_MULTIPLE_REGISTERS);
    pdu.extend_from_slice(&start_addr.to_be_bytes());
    pdu.extend_from_slice(&qty.to_be_bytes());
    pdu.push(byte_count);
    for &val in regs {
        let word = val.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        pdu.extend_from_slice(&word.to_be_bytes());
    }
    pdu
}

fn map_standard_offset(start: usize, count: usize, base: u16, len: usize) -> Option<usize> {
    let base = base as usize;
    let rel = start.checked_sub(base)?;
    let end = rel.checked_add(count)?;
    if end <= len {
        Some(rel)
    } else {
        None
    }
}

fn find_custom_rule(
    cfg: &FactoryIoConfig,
    kind: ModbusMapKind,
    start: usize,
    count: usize,
) -> Option<(&ModbusMappingRule, usize)> {
    for rule in &cfg.custom_mappings {
        if !rule.enabled || rule.count == 0 || rule.kind != kind {
            continue;
        }
        let r_start = rule.modbus_addr as usize;
        let r_end = r_start.saturating_add(rule.count as usize);
        if start >= r_start && start.checked_add(count).is_some_and(|end| end <= r_end) {
            return Some((rule, start - r_start));
        }
    }
    None
}

/// Handle a single Modbus request PDU in Server mode against `FactoryIoShared`.
///
/// Register/bit perspective for Factory I/O Modbus TCP/IP Client driver:
/// - `FC 0x01` (Read Coils) -> custom `Coil` rule if matched, else `discrete_inputs` (`0..di_count`, PLC `X`)
/// - `FC 0x02` (Read Discrete Inputs) -> custom `DiscreteInput` rule if matched, else `coils` (`0..do_count`, PLC `Y`)
/// - `FC 0x03` (Read Holding Registers) -> custom `HoldingRegister` rule if matched, else `input_regs` (`0..ai_count`, PLC `D[ai_base..]`)
/// - `FC 0x04` (Read Input Registers) -> custom `InputRegister` rule if matched, else `holding_regs` (`0..ao_count`, PLC `D[ao_base..]`)
/// - `FC 0x05` / `FC 0x0F` (Write Coil(s)) -> custom `Coil` rule if matched, else `discrete_inputs` (`X`)
/// - `FC 0x06` / `FC 0x10` (Write Register(s)) -> custom `HoldingRegister` rule if matched, else `input_regs` (`D[ai_base..]`)
pub fn handle_server_pdu(
    pdu: &[u8],
    cfg: &FactoryIoConfig,
    shared: &Arc<Mutex<FactoryIoShared>>,
) -> Vec<u8> {
    if pdu.is_empty() {
        return vec![0x80, MB_EX_ILLEGAL_FUNCTION];
    }
    let fc = pdu[0];
    let cfg = cfg.normalized();

    match fc {
        MB_FC_READ_COILS => {
            if pdu.len() < 5 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let start = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
            if count == 0 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            }
            if let Some((rule, base_off)) = find_custom_rule(&cfg, ModbusMapKind::Coil, start, count) {
                let byte_count = count.div_ceil(8);
                let mut resp = vec![0u8; 2 + byte_count];
                resp[0] = fc;
                resp[1] = byte_count as u8;
                if let Ok(guard) = shared.lock() {
                    for i in 0..count {
                        if let Some(dev) = offset_plc_device(&rule.plc_device, base_off + i) {
                            let val = guard
                                .custom_bits_out
                                .get(&dev)
                                .or_else(|| guard.custom_bits_in.get(&dev))
                                .copied()
                                .unwrap_or(false);
                            if val {
                                resp[2 + (i / 8)] |= 1u8 << (i % 8);
                            }
                        }
                    }
                }
                return resp;
            }
            let Some(rel) = map_standard_offset(start, count, cfg.di_modbus_base, cfg.di_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            let byte_count = count.div_ceil(8);
            let mut resp = vec![0u8; 2 + byte_count];
            resp[0] = fc;
            resp[1] = byte_count as u8;
            if let Ok(guard) = shared.lock() {
                for i in 0..count {
                    if guard.discrete_inputs[rel + i] {
                        resp[2 + (i / 8)] |= 1u8 << (i % 8);
                    }
                }
            }
            resp
        }
        MB_FC_READ_DISCRETE_INPUTS => {
            if pdu.len() < 5 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let start = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
            if count == 0 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            }
            if let Some((rule, base_off)) =
                find_custom_rule(&cfg, ModbusMapKind::DiscreteInput, start, count)
            {
                let byte_count = count.div_ceil(8);
                let mut resp = vec![0u8; 2 + byte_count];
                resp[0] = fc;
                resp[1] = byte_count as u8;
                if let Ok(guard) = shared.lock() {
                    for i in 0..count {
                        if let Some(dev) = offset_plc_device(&rule.plc_device, base_off + i) {
                            if guard.custom_bits_out.get(&dev).copied().unwrap_or(false) {
                                resp[2 + (i / 8)] |= 1u8 << (i % 8);
                            }
                        }
                    }
                }
                return resp;
            }
            let Some(rel) = map_standard_offset(start, count, cfg.do_modbus_base, cfg.do_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            let byte_count = count.div_ceil(8);
            let mut resp = vec![0u8; 2 + byte_count];
            resp[0] = fc;
            resp[1] = byte_count as u8;
            if let Ok(guard) = shared.lock() {
                for i in 0..count {
                    if guard.coils[rel + i] {
                        resp[2 + (i / 8)] |= 1u8 << (i % 8);
                    }
                }
            }
            resp
        }
        MB_FC_READ_HOLDING_REGISTERS => {
            if pdu.len() < 5 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let start = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
            if count == 0 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            }
            if let Some((rule, base_off)) =
                find_custom_rule(&cfg, ModbusMapKind::HoldingRegister, start, count)
            {
                let mut resp = Vec::with_capacity(2 + count * 2);
                resp.push(fc);
                resp.push((count * 2) as u8);
                if let Ok(guard) = shared.lock() {
                    for i in 0..count {
                        let w = offset_plc_device(&rule.plc_device, base_off + i)
                            .and_then(|dev| {
                                guard
                                    .custom_words_out
                                    .get(&dev)
                                    .or_else(|| guard.custom_words_in.get(&dev))
                                    .copied()
                            })
                            .unwrap_or(0);
                        resp.extend_from_slice(&w.to_be_bytes());
                    }
                }
                return resp;
            }
            let Some(rel) = map_standard_offset(start, count, cfg.ai_modbus_base, cfg.ai_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            let mut resp = Vec::with_capacity(2 + count * 2);
            resp.push(fc);
            resp.push((count * 2) as u8);
            if let Ok(guard) = shared.lock() {
                for i in 0..count {
                    let w = guard.input_regs[rel + i].clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                    resp.extend_from_slice(&w.to_be_bytes());
                }
            }
            resp
        }
        MB_FC_READ_INPUT_REGISTERS => {
            if pdu.len() < 5 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let start = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
            if count == 0 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            }
            if let Some((rule, base_off)) =
                find_custom_rule(&cfg, ModbusMapKind::InputRegister, start, count)
            {
                let mut resp = Vec::with_capacity(2 + count * 2);
                resp.push(fc);
                resp.push((count * 2) as u8);
                if let Ok(guard) = shared.lock() {
                    for i in 0..count {
                        let w = offset_plc_device(&rule.plc_device, base_off + i)
                            .and_then(|dev| guard.custom_words_out.get(&dev).copied())
                            .unwrap_or(0);
                        resp.extend_from_slice(&w.to_be_bytes());
                    }
                }
                return resp;
            }
            let Some(rel) = map_standard_offset(start, count, cfg.ao_modbus_base, cfg.ao_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            let mut resp = Vec::with_capacity(2 + count * 2);
            resp.push(fc);
            resp.push((count * 2) as u8);
            if let Ok(guard) = shared.lock() {
                for i in 0..count {
                    let w = guard.holding_regs[rel + i].clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                    resp.extend_from_slice(&w.to_be_bytes());
                }
            }
            resp
        }
        MB_FC_WRITE_SINGLE_COIL => {
            if pdu.len() < 5 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let addr = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let raw_val = u16::from_be_bytes([pdu[3], pdu[4]]);
            let state = match raw_val {
                0xFF00 => true,
                0x0000 => false,
                _ => return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE],
            };
            if let Some((rule, base_off)) = find_custom_rule(&cfg, ModbusMapKind::Coil, addr, 1) {
                if let Some(dev) = offset_plc_device(&rule.plc_device, base_off) {
                    if let Ok(mut guard) = shared.lock() {
                        guard.custom_bits_in.insert(dev.clone(), state);
                        guard.custom_bits_out.insert(dev, state);
                    }
                }
                return vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]];
            }
            let Some(rel) = map_standard_offset(addr, 1, cfg.di_modbus_base, cfg.di_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            if let Ok(mut guard) = shared.lock() {
                guard.discrete_inputs[rel] = state;
            }
            vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]]
        }
        MB_FC_WRITE_SINGLE_REGISTER => {
            if pdu.len() < 5 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let addr = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let val_i16 = i16::from_be_bytes([pdu[3], pdu[4]]);
            if let Some((rule, base_off)) =
                find_custom_rule(&cfg, ModbusMapKind::HoldingRegister, addr, 1)
            {
                if let Some(dev) = offset_plc_device(&rule.plc_device, base_off) {
                    if let Ok(mut guard) = shared.lock() {
                        guard.custom_words_in.insert(dev.clone(), val_i16);
                        guard.custom_words_out.insert(dev, val_i16);
                    }
                }
                return vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]];
            }
            let Some(rel) = map_standard_offset(addr, 1, cfg.ai_modbus_base, cfg.ai_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            if let Ok(mut guard) = shared.lock() {
                guard.input_regs[rel] = val_i16 as i32;
            }
            vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]]
        }
        MB_FC_WRITE_MULTIPLE_COILS => {
            if pdu.len() < 6 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let start = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
            let byte_count = pdu[5] as usize;
            if count == 0 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            }
            let expected_bytes = count.div_ceil(8);
            if byte_count != expected_bytes || pdu.len() < 6 + byte_count {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            if let Some((rule, base_off)) = find_custom_rule(&cfg, ModbusMapKind::Coil, start, count) {
                if let Ok(mut guard) = shared.lock() {
                    for i in 0..count {
                        let bit = (pdu[6 + (i / 8)] & (1u8 << (i % 8))) != 0;
                        if let Some(dev) = offset_plc_device(&rule.plc_device, base_off + i) {
                            guard.custom_bits_in.insert(dev.clone(), bit);
                            guard.custom_bits_out.insert(dev, bit);
                        }
                    }
                }
                return vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]];
            }
            let Some(rel) = map_standard_offset(start, count, cfg.di_modbus_base, cfg.di_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            if let Ok(mut guard) = shared.lock() {
                for i in 0..count {
                    let bit = (pdu[6 + (i / 8)] & (1u8 << (i % 8))) != 0;
                    guard.discrete_inputs[rel + i] = bit;
                }
            }
            vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]]
        }
        MB_FC_WRITE_MULTIPLE_REGISTERS => {
            if pdu.len() < 6 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            let start = u16::from_be_bytes([pdu[1], pdu[2]]) as usize;
            let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
            let byte_count = pdu[5] as usize;
            if count == 0 {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            }
            if byte_count != count * 2 || pdu.len() < 6 + byte_count {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_VALUE];
            }
            if let Some((rule, base_off)) =
                find_custom_rule(&cfg, ModbusMapKind::HoldingRegister, start, count)
            {
                if let Ok(mut guard) = shared.lock() {
                    for i in 0..count {
                        let off = 6 + i * 2;
                        let val_i16 = i16::from_be_bytes([pdu[off], pdu[off + 1]]);
                        if let Some(dev) = offset_plc_device(&rule.plc_device, base_off + i) {
                            guard.custom_words_in.insert(dev.clone(), val_i16);
                            guard.custom_words_out.insert(dev, val_i16);
                        }
                    }
                }
                return vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]];
            }
            let Some(rel) = map_standard_offset(start, count, cfg.ai_modbus_base, cfg.ai_count) else {
                return vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS];
            };
            if let Ok(mut guard) = shared.lock() {
                for i in 0..count {
                    let off = 6 + i * 2;
                    let val = i16::from_be_bytes([pdu[off], pdu[off + 1]]) as i32;
                    guard.input_regs[rel + i] = val;
                }
            }
            vec![fc, pdu[1], pdu[2], pdu[3], pdu[4]]
        }
        _ => vec![fc | 0x80, MB_EX_ILLEGAL_FUNCTION],
    }
}

// =============================================================================
// Internal Socket I/O Helpers
// =============================================================================

fn sleep_interruptible(total: Duration, stop: &AtomicBool) {
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) && start.elapsed() < total {
        let rem = total.saturating_sub(start.elapsed());
        thread::sleep(rem.min(Duration::from_millis(20)));
    }
}

/// Read a full MBAP frame `(tx_id, unit_id, pdu)`.
/// Returns `Ok(None)` on read timeout / `WouldBlock` before any header byte arrives (for server stop polling).
fn read_mbap_frame(stream: &mut TcpStream) -> io::Result<Option<(u16, u8, Vec<u8>)>> {
    let mut hdr = [0u8; 7];
    match stream.read(&mut hdr[0..1]) {
        Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Peer closed connection")),
        Ok(_) => {}
        Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
            return Ok(None);
        }
        Err(e) => return Err(e),
    }
    stream.read_exact(&mut hdr[1..7])?;

    let tx_id = u16::from_be_bytes([hdr[0], hdr[1]]);
    let proto_id = u16::from_be_bytes([hdr[2], hdr[3]]);
    let length = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
    let unit_id = hdr[6];

    if proto_id != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid MBAP protocol ID: {}", proto_id),
        ));
    }
    if !(2..=254).contains(&length) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid MBAP length: {}", length),
        ));
    }

    let pdu_len = length - 1;
    let mut pdu = vec![0u8; pdu_len];
    stream.read_exact(&mut pdu)?;
    Ok(Some((tx_id, unit_id, pdu)))
}

enum ClientExchangeOutcome {
    Response(Vec<u8>),
    Exception { fc: u8, code: u8 },
}

fn client_exchange(
    stream: &mut TcpStream,
    tx_id: &mut u16,
    unit_id: u8,
    pdu: &[u8],
    shared: &Arc<Mutex<FactoryIoShared>>,
) -> io::Result<ClientExchangeOutcome> {
    *tx_id = tx_id.wrapping_add(1);
    let req_tx_id = *tx_id;
    let frame = build_mbap_frame(req_tx_id, unit_id, pdu);
    stream.write_all(&frame)?;
    if let Ok(mut guard) = shared.lock() {
        guard.tx_count = guard.tx_count.saturating_add(1);
    }

    let Some((resp_tx_id, _resp_unit, resp_pdu)) = read_mbap_frame(stream)? else {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Modbus TCP response timed out",
        ));
    };
    if resp_tx_id != req_tx_id {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "MBAP transaction ID mismatch (expected {}, got {})",
                req_tx_id, resp_tx_id
            ),
        ));
    }
    if let Ok(mut guard) = shared.lock() {
        guard.rx_count = guard.rx_count.saturating_add(1);
    }
    if resp_pdu.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Empty Modbus response PDU",
        ));
    }
    if (resp_pdu[0] & 0x80) != 0 {
        let ex_code = resp_pdu.get(1).copied().unwrap_or(0);
        return Ok(ClientExchangeOutcome::Exception {
            fc: resp_pdu[0] & 0x7F,
            code: ex_code,
        });
    }
    Ok(ClientExchangeOutcome::Response(resp_pdu))
}

// =============================================================================
// Client Worker Loop (FXLadder Studio Client -> Factory I/O Server)
// =============================================================================

fn connect_with_timeout(host: &str, port: u16, timeout: Duration) -> io::Result<TcpStream> {
    let addrs: Vec<_> = (host, port).to_socket_addrs()?.collect();
    if addrs.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Could not resolve {}:{}", host, port),
        ));
    }
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("Connection failed")))
}

fn run_client_worker(
    cfg: FactoryIoConfig,
    shared: Arc<Mutex<FactoryIoShared>>,
    stop: Arc<AtomicBool>,
) {
    let endpoint = format!("{}:{}", cfg.host, cfg.port);
    let io_timeout = Duration::from_millis(cfg.io_timeout_ms);
    let reconnect_delay = Duration::from_millis(cfg.reconnect_delay_ms);
    let mut tx_id: u16 = 0;

    while !stop.load(Ordering::Relaxed) {
        if let Ok(mut guard) = shared.lock() {
            guard.connected = false;
            guard.listening = false;
            guard.peer_addr = None;
            guard.status_text = format!("Connecting to {}...", endpoint);
        }

        let mut stream = match connect_with_timeout(&cfg.host, cfg.port, io_timeout) {
            Ok(s) => s,
            Err(e) => {
                if let Ok(mut guard) = shared.lock() {
                    guard.connected = false;
                    guard.error_count = guard.error_count.saturating_add(1);
                    guard.last_error = Some(e.to_string());
                    guard.status_text = if cfg.auto_reconnect {
                        format!("Reconnecting to {}...", endpoint)
                    } else {
                        format!("Connection failed: {}", endpoint)
                    };
                }
                if !cfg.auto_reconnect {
                    break;
                }
                sleep_interruptible(reconnect_delay, &stop);
                continue;
            }
        };

        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(io_timeout));
        let _ = stream.set_write_timeout(Some(io_timeout));
        let peer_str = stream
            .peer_addr()
            .map(|a| a.to_string())
            .unwrap_or_else(|_| endpoint.clone());

        if let Ok(mut guard) = shared.lock() {
            guard.connected = true;
            guard.peer_addr = Some(peer_str.clone());
            guard.last_error = None;
            guard.status_text = format!("Connected to {}", peer_str);
        }

        while !stop.load(Ordering::Relaxed) {
            let cycle_start = Instant::now();
            let poll_res = client_poll_cycle(&mut stream, &mut tx_id, &cfg, &shared);

            match poll_res {
                Ok(ex_opt) => {
                    let elapsed_ms = cycle_start.elapsed().as_millis().min(u32::MAX as u128) as u32;
                    if let Ok(mut guard) = shared.lock() {
                        guard.latency_ms = elapsed_ms;
                        guard.last_error = ex_opt;
                    }
                    let target = Duration::from_millis(cfg.poll_interval_ms);
                    if let Some(rem) = target.checked_sub(cycle_start.elapsed()) {
                        sleep_interruptible(rem, &stop);
                    }
                }
                Err(e) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.connected = false;
                        guard.peer_addr = None;
                        guard.error_count = guard.error_count.saturating_add(1);
                        guard.last_error = Some(e.to_string());
                        guard.status_text = if cfg.auto_reconnect {
                            format!("Connection lost — retrying {}...", endpoint)
                        } else {
                            format!("Disconnected from {}", endpoint)
                        };
                    }
                    break;
                }
            }
        }

        if !cfg.auto_reconnect {
            break;
        }
        if !stop.load(Ordering::Relaxed) {
            sleep_interruptible(reconnect_delay, &stop);
        }
    }
}

fn client_poll_cycle(
    stream: &mut TcpStream,
    tx_id: &mut u16,
    cfg: &FactoryIoConfig,
    shared: &Arc<Mutex<FactoryIoShared>>,
) -> io::Result<Option<String>> {
    let mut last_exception: Option<String> = None;
    let mut record_exception = |fc: u8, addr: u16, code: u8| {
        if let Ok(mut guard) = shared.lock() {
            guard.error_count = guard.error_count.saturating_add(1);
        }
        last_exception = Some(format!(
            "Modbus exception FC 0x{:02X} @ {} (code 0x{:02X})",
            fc, addr, code
        ));
    };

    // 1. Read Discrete Inputs (FC 0x02) -> X0..X27
    if cfg.di_count > 0 {
        let req = encode_read_pdu(
            MB_FC_READ_DISCRETE_INPUTS,
            cfg.di_modbus_base,
            cfg.di_count as u16,
        );
        match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
            ClientExchangeOutcome::Response(resp) => {
                let expected_bytes = cfg.di_count.div_ceil(8);
                if resp[0] != MB_FC_READ_DISCRETE_INPUTS
                    || resp.len() < 2 + expected_bytes
                    || (resp[1] as usize) < expected_bytes
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Malformed FC 0x02 response",
                    ));
                }
                if let Ok(mut guard) = shared.lock() {
                    for i in 0..cfg.di_count {
                        guard.discrete_inputs[i] = (resp[2 + (i / 8)] & (1u8 << (i % 8))) != 0;
                    }
                }
            }
            ClientExchangeOutcome::Exception { fc, code } => {
                record_exception(fc, cfg.di_modbus_base, code);
            }
        }
    }

    // 2. Read Input Registers (FC 0x04) -> D[ai_reg_base..]
    if cfg.ai_count > 0 {
        let req = encode_read_pdu(
            MB_FC_READ_INPUT_REGISTERS,
            cfg.ai_modbus_base,
            cfg.ai_count as u16,
        );
        match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
            ClientExchangeOutcome::Response(resp) => {
                let expected_bytes = cfg.ai_count * 2;
                if resp[0] != MB_FC_READ_INPUT_REGISTERS
                    || resp.len() < 2 + expected_bytes
                    || (resp[1] as usize) < expected_bytes
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Malformed FC 0x04 response",
                    ));
                }
                if let Ok(mut guard) = shared.lock() {
                    for i in 0..cfg.ai_count {
                        let off = 2 + i * 2;
                        guard.input_regs[i] = i16::from_be_bytes([resp[off], resp[off + 1]]) as i32;
                    }
                }
            }
            ClientExchangeOutcome::Exception { fc, code } => {
                record_exception(fc, cfg.ai_modbus_base, code);
            }
        }
    }

    // Snapshot outputs to write
    let (coils_snap, regs_snap) = if let Ok(guard) = shared.lock() {
        (
            guard.coils[..cfg.do_count].to_vec(),
            guard.holding_regs[..cfg.ao_count].to_vec(),
        )
    } else {
        (Vec::new(), Vec::new())
    };

    // 3. Write Multiple Coils (FC 0x0F) <- Y0..Y17
    if !coils_snap.is_empty() {
        let req = encode_write_coils_pdu(cfg.do_modbus_base, &coils_snap);
        match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
            ClientExchangeOutcome::Response(resp) => {
                if resp[0] != MB_FC_WRITE_MULTIPLE_COILS {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Malformed FC 0x0F response",
                    ));
                }
            }
            ClientExchangeOutcome::Exception { fc, code } => {
                record_exception(fc, cfg.do_modbus_base, code);
            }
        }
    }

    // 4. Write Multiple Registers (FC 0x10) <- D[ao_reg_base..]
    if !regs_snap.is_empty() {
        let req = encode_write_regs_pdu(cfg.ao_modbus_base, &regs_snap);
        match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
            ClientExchangeOutcome::Response(resp) => {
                if resp[0] != MB_FC_WRITE_MULTIPLE_REGISTERS {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Malformed FC 0x10 response",
                    ));
                }
            }
            ClientExchangeOutcome::Exception { fc, code } => {
                record_exception(fc, cfg.ao_modbus_base, code);
            }
        }
    }

    // 5. Custom Register Mapping Rules (HMI / SCADA)
    for rule in &cfg.custom_mappings {
        if !rule.enabled || rule.count == 0 {
            continue;
        }
        let cnt = rule.count as usize;
        match rule.kind {
            ModbusMapKind::DiscreteInput => {
                let req = encode_read_pdu(MB_FC_READ_DISCRETE_INPUTS, rule.modbus_addr, rule.count);
                match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
                    ClientExchangeOutcome::Response(resp) => {
                        let expected_bytes = cnt.div_ceil(8);
                        if resp[0] != MB_FC_READ_DISCRETE_INPUTS
                            || resp.len() < 2 + expected_bytes
                            || (resp[1] as usize) < expected_bytes
                        {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Malformed custom FC 0x02 response",
                            ));
                        }
                        if let Ok(mut guard) = shared.lock() {
                            for i in 0..cnt {
                                let bit = (resp[2 + (i / 8)] & (1u8 << (i % 8))) != 0;
                                if let Some(dev) = offset_plc_device(&rule.plc_device, i) {
                                    guard.custom_bits_in.insert(dev, bit);
                                }
                            }
                        }
                    }
                    ClientExchangeOutcome::Exception { fc, code } => {
                        record_exception(fc, rule.modbus_addr, code);
                    }
                }
            }
            ModbusMapKind::InputRegister => {
                let req = encode_read_pdu(MB_FC_READ_INPUT_REGISTERS, rule.modbus_addr, rule.count);
                match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
                    ClientExchangeOutcome::Response(resp) => {
                        let expected_bytes = cnt * 2;
                        if resp[0] != MB_FC_READ_INPUT_REGISTERS
                            || resp.len() < 2 + expected_bytes
                            || (resp[1] as usize) < expected_bytes
                        {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Malformed custom FC 0x04 response",
                            ));
                        }
                        if let Ok(mut guard) = shared.lock() {
                            for i in 0..cnt {
                                let off = 2 + i * 2;
                                let w = i16::from_be_bytes([resp[off], resp[off + 1]]);
                                if let Some(dev) = offset_plc_device(&rule.plc_device, i) {
                                    guard.custom_words_in.insert(dev, w);
                                }
                            }
                        }
                    }
                    ClientExchangeOutcome::Exception { fc, code } => {
                        record_exception(fc, rule.modbus_addr, code);
                    }
                }
            }
            ModbusMapKind::Coil => {
                let bits: Vec<bool> = if let Ok(guard) = shared.lock() {
                    (0..cnt)
                        .map(|i| {
                            offset_plc_device(&rule.plc_device, i)
                                .and_then(|dev| guard.custom_bits_out.get(&dev).copied())
                                .unwrap_or(false)
                        })
                        .collect()
                } else {
                    vec![false; cnt]
                };
                let req = encode_write_coils_pdu(rule.modbus_addr, &bits);
                match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
                    ClientExchangeOutcome::Response(resp) => {
                        if resp[0] != MB_FC_WRITE_MULTIPLE_COILS {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Malformed custom FC 0x0F response",
                            ));
                        }
                    }
                    ClientExchangeOutcome::Exception { fc, code } => {
                        record_exception(fc, rule.modbus_addr, code);
                    }
                }
            }
            ModbusMapKind::HoldingRegister => {
                let regs: Vec<i32> = if let Ok(guard) = shared.lock() {
                    (0..cnt)
                        .map(|i| {
                            offset_plc_device(&rule.plc_device, i)
                                .and_then(|dev| guard.custom_words_out.get(&dev).copied())
                                .map(i32::from)
                                .unwrap_or(0)
                        })
                        .collect()
                } else {
                    vec![0; cnt]
                };
                let req = encode_write_regs_pdu(rule.modbus_addr, &regs);
                match client_exchange(stream, tx_id, cfg.unit_id, &req, shared)? {
                    ClientExchangeOutcome::Response(resp) => {
                        if resp[0] != MB_FC_WRITE_MULTIPLE_REGISTERS {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Malformed custom FC 0x10 response",
                            ));
                        }
                    }
                    ClientExchangeOutcome::Exception { fc, code } => {
                        record_exception(fc, rule.modbus_addr, code);
                    }
                }
            }
        }
    }

    Ok(last_exception)
}

// =============================================================================
// Server Worker Loop (FXLadder Studio Server <- Factory I/O Client)
// =============================================================================

fn run_server_worker(
    cfg: FactoryIoConfig,
    shared: Arc<Mutex<FactoryIoShared>>,
    stop: Arc<AtomicBool>,
) {
    let bind_addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = match TcpListener::bind((cfg.host.as_str(), cfg.port)) {
        Ok(l) => l,
        Err(e) => {
            if let Ok(mut guard) = shared.lock() {
                guard.listening = false;
                guard.connected = false;
                guard.error_count = guard.error_count.saturating_add(1);
                guard.last_error = Some(format!("Bind {} failed: {}", bind_addr, e));
                guard.status_text = format!("Bind failed on {}", bind_addr);
            }
            return;
        }
    };

    if let Err(e) = listener.set_nonblocking(true) {
        if let Ok(mut guard) = shared.lock() {
            guard.last_error = Some(e.to_string());
        }
    }

    let bound_label = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| bind_addr.clone());

    if let Ok(mut guard) = shared.lock() {
        guard.listening = true;
        guard.connected = false;
        guard.peer_addr = None;
        guard.last_error = None;
        guard.status_text = format!("Listening on {}", bound_label);
    }

    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(Duration::from_millis(100.min(cfg.io_timeout_ms))));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(cfg.io_timeout_ms)));

                let peer_str = peer.to_string();
                if let Ok(mut guard) = shared.lock() {
                    guard.connected = true;
                    guard.peer_addr = Some(peer_str.clone());
                    guard.last_error = None;
                    guard.status_text = format!("Client connected: {}", peer_str);
                }

                while !stop.load(Ordering::Relaxed) {
                    let req_start = Instant::now();
                    match read_mbap_frame(&mut stream) {
                        Ok(None) => continue,
                        Ok(Some((tx_id, unit_id, req_pdu))) => {
                            if let Ok(mut guard) = shared.lock() {
                                guard.rx_count = guard.rx_count.saturating_add(1);
                            }
                            let resp_pdu = handle_server_pdu(&req_pdu, &cfg, &shared);
                            let resp_frame = build_mbap_frame(tx_id, unit_id, &resp_pdu);
                            if let Err(e) = stream.write_all(&resp_frame) {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.error_count = guard.error_count.saturating_add(1);
                                    guard.last_error = Some(e.to_string());
                                }
                                break;
                            }
                            let elapsed_ms =
                                req_start.elapsed().as_millis().min(u32::MAX as u128) as u32;
                            if let Ok(mut guard) = shared.lock() {
                                guard.tx_count = guard.tx_count.saturating_add(1);
                                guard.latency_ms = elapsed_ms;
                            }
                        }
                        Err(e) => {
                            if e.kind() != io::ErrorKind::UnexpectedEof {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.error_count = guard.error_count.saturating_add(1);
                                    guard.last_error = Some(e.to_string());
                                }
                            }
                            break;
                        }
                    }
                }

                if let Ok(mut guard) = shared.lock() {
                    guard.connected = false;
                    guard.peer_addr = None;
                    guard.status_text = format!("Listening on {}", bound_label);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                if let Ok(mut guard) = shared.lock() {
                    guard.error_count = guard.error_count.saturating_add(1);
                    guard.last_error = Some(e.to_string());
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mbap_and_pdu_encoding() {
        let read_pdu = encode_read_pdu(MB_FC_READ_DISCRETE_INPUTS, 0x0002, 16);
        assert_eq!(read_pdu, [0x02, 0x00, 0x02, 0x00, 0x10]);

        let frame = build_mbap_frame(0x1234, 1, &read_pdu);
        assert_eq!(
            frame,
            vec![0x12, 0x34, 0x00, 0x00, 0x00, 0x06, 0x01, 0x02, 0x00, 0x02, 0x00, 0x10]
        );

        let coils = [true, false, true, false, false, false, false, false, true];
        let coil_pdu = encode_write_coils_pdu(0, &coils);
        // qty = 9, byte_count = 2, byte0 = 0b0000_0101 (0x05), byte1 = 0b0000_0001 (0x01)
        assert_eq!(
            coil_pdu,
            vec![0x0F, 0x00, 0x00, 0x00, 0x09, 0x02, 0x05, 0x01]
        );

        let regs = [1234, -500];
        let reg_pdu = encode_write_regs_pdu(10, &regs);
        let b0 = 1234i16.to_be_bytes();
        let b1 = (-500i16).to_be_bytes();
        assert_eq!(
            reg_pdu,
            vec![0x10, 0x00, 0x0A, 0x00, 0x02, 0x04, b0[0], b0[1], b1[0], b1[1]]
        );
    }

    #[test]
    fn test_modbus_tcp_client_loopback_poll() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let port = listener.local_addr().unwrap().port();
        let mock_stop = Arc::new(AtomicBool::new(false));
        let mock_stop_clone = Arc::clone(&mock_stop);

        let written_coils = Arc::new(Mutex::new(Vec::<bool>::new()));
        let written_regs = Arc::new(Mutex::new(Vec::<i32>::new()));
        let written_coils_srv = Arc::clone(&written_coils);
        let written_regs_srv = Arc::clone(&written_regs);

        let srv_thread = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept client");
            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
            while !mock_stop_clone.load(Ordering::Relaxed) {
                match read_mbap_frame(&mut stream) {
                    Ok(None) => continue,
                    Ok(Some((tx_id, unit_id, pdu))) => {
                        let resp_pdu = match pdu[0] {
                            MB_FC_READ_DISCRETE_INPUTS => {
                                // Return bits: DI0=true, DI2=true, DI8=true -> byte0=0x05, byte1=0x01
                                vec![MB_FC_READ_DISCRETE_INPUTS, 2, 0x05, 0x01]
                            }
                            MB_FC_READ_INPUT_REGISTERS => {
                                // Return 2 input regs: 420 and -125
                                let r0 = 420i16.to_be_bytes();
                                let r1 = (-125i16).to_be_bytes();
                                vec![MB_FC_READ_INPUT_REGISTERS, 4, r0[0], r0[1], r1[0], r1[1]]
                            }
                            MB_FC_WRITE_MULTIPLE_COILS => {
                                let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
                                let mut bits = Vec::with_capacity(count);
                                for i in 0..count {
                                    bits.push((pdu[6 + (i / 8)] & (1u8 << (i % 8))) != 0);
                                }
                                *written_coils_srv.lock().unwrap() = bits;
                                vec![MB_FC_WRITE_MULTIPLE_COILS, pdu[1], pdu[2], pdu[3], pdu[4]]
                            }
                            MB_FC_WRITE_MULTIPLE_REGISTERS => {
                                let count = u16::from_be_bytes([pdu[3], pdu[4]]) as usize;
                                let mut regs = Vec::with_capacity(count);
                                for i in 0..count {
                                    let off = 6 + i * 2;
                                    regs.push(i16::from_be_bytes([pdu[off], pdu[off + 1]]) as i32);
                                }
                                *written_regs_srv.lock().unwrap() = regs;
                                vec![MB_FC_WRITE_MULTIPLE_REGISTERS, pdu[1], pdu[2], pdu[3], pdu[4]]
                            }
                            fc => vec![fc | 0x80, MB_EX_ILLEGAL_FUNCTION],
                        };
                        let frame = build_mbap_frame(tx_id, unit_id, &resp_pdu);
                        if stream.write_all(&frame).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let mut bridge = ModbusTcpBridgeHandle::new();
        {
            let shared = bridge.shared();
            let mut g = shared.lock().unwrap();
            g.coils[0] = true;
            g.coils[3] = true;
            g.holding_regs[0] = 777;
            g.holding_regs[1] = -33;
        }

        let cfg = FactoryIoConfig {
            role: ModbusTcpRole::Client,
            host: "127.0.0.1".to_string(),
            port,
            unit_id: 1,
            poll_interval_ms: 15,
            di_count: 16,
            do_count: 8,
            ai_count: 2,
            ao_count: 2,
            ai_reg_base: 100,
            ao_reg_base: 200,
            custom_mappings: Vec::new(),
            ..FactoryIoConfig::default()
        };
        bridge.start(cfg);

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            if g.connected && g.rx_count >= 4 {
                break;
            }
            drop(g);
            thread::sleep(Duration::from_millis(15));
        }

        {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            assert!(g.connected, "client should connect to mock server");
            assert!(g.tx_count >= 4 && g.rx_count >= 4);
            assert!(g.discrete_inputs[0]);
            assert!(!g.discrete_inputs[1]);
            assert!(g.discrete_inputs[2]);
            assert!(g.discrete_inputs[8]);
            assert_eq!(g.input_regs[0], 420);
            assert_eq!(g.input_regs[1], -125);
        }
        {
            let coils = written_coils.lock().unwrap();
            assert_eq!(coils.len(), 8);
            assert!(coils[0]);
            assert!(!coils[1]);
            assert!(coils[3]);
        }
        {
            let regs = written_regs.lock().unwrap();
            assert_eq!(*regs, vec![777, -33]);
        }

        bridge.stop();
        mock_stop.store(true, Ordering::SeqCst);
        let _ = srv_thread.join();
    }

    #[test]
    fn test_modbus_tcp_server_loopback_exchange() {
        // Pick an available ephemeral port
        let probe = TcpListener::bind("127.0.0.1:0").expect("probe ephemeral port");
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        let mut bridge = ModbusTcpBridgeHandle::new();
        {
            let shared = bridge.shared();
            let mut g = shared.lock().unwrap();
            g.coils[0] = true;
            g.coils[5] = true;
            g.holding_regs[0] = 1500;
            g.holding_regs[1] = -250;
        }

        let cfg = FactoryIoConfig {
            role: ModbusTcpRole::Server,
            host: "127.0.0.1".to_string(),
            port,
            unit_id: 1,
            poll_interval_ms: 20,
            di_count: 16,
            do_count: 16,
            ai_count: 4,
            ao_count: 4,
            ai_reg_base: 100,
            ao_reg_base: 200,
            custom_mappings: Vec::new(),
            ..FactoryIoConfig::default()
        };
        bridge.start(cfg);

        // Wait until server is listening
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let shared = bridge.shared();
            if shared.lock().unwrap().listening {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(bridge.shared().lock().unwrap().listening);

        let mut client =
            TcpStream::connect_timeout(&format!("127.0.0.1:{}", port).parse().unwrap(), Duration::from_secs(1))
                .expect("connect to server");
        client.set_read_timeout(Some(Duration::from_secs(1))).unwrap();

        let mut send_recv = |tx_id: u16, pdu: &[u8]| -> Vec<u8> {
            let req = build_mbap_frame(tx_id, 1, pdu);
            client.write_all(&req).unwrap();
            let (r_tx, _u, r_pdu) = read_mbap_frame(&mut client).unwrap().unwrap();
            assert_eq!(r_tx, tx_id);
            r_pdu
        };

        // 1. FC 0x05 Write Single Coil (addr 2 = ON) -> discrete_inputs[2]
        let r = send_recv(1, &[MB_FC_WRITE_SINGLE_COIL, 0x00, 0x02, 0xFF, 0x00]);
        assert_eq!(r, vec![MB_FC_WRITE_SINGLE_COIL, 0x00, 0x02, 0xFF, 0x00]);
        assert!(bridge.shared().lock().unwrap().discrete_inputs[2]);

        // 2. FC 0x0F Write Multiple Coils (addr 4, count 3: [true, false, true])
        let r = send_recv(2, &encode_write_coils_pdu(4, &[true, false, true]));
        assert_eq!(r, vec![MB_FC_WRITE_MULTIPLE_COILS, 0x00, 0x04, 0x00, 0x03]);
        {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            assert!(g.discrete_inputs[4]);
            assert!(!g.discrete_inputs[5]);
            assert!(g.discrete_inputs[6]);
        }

        // 3. FC 0x02 Read Discrete Inputs -> reads PLC outputs (coils: bit0 & bit5)
        let r = send_recv(3, &encode_read_pdu(MB_FC_READ_DISCRETE_INPUTS, 0, 8));
        assert_eq!(r, vec![MB_FC_READ_DISCRETE_INPUTS, 1, (1 << 0) | (1 << 5)]);

        // 4. FC 0x06 Write Single Register (addr 0 = 321) -> input_regs[0]
        let v = 321i16.to_be_bytes();
        let r = send_recv(4, &[MB_FC_WRITE_SINGLE_REGISTER, 0x00, 0x00, v[0], v[1]]);
        assert_eq!(r, vec![MB_FC_WRITE_SINGLE_REGISTER, 0x00, 0x00, v[0], v[1]]);
        assert_eq!(bridge.shared().lock().unwrap().input_regs[0], 321);

        // 5. FC 0x10 Write Multiple Registers (addr 1, values [-42, 999])
        let r = send_recv(5, &encode_write_regs_pdu(1, &[-42, 999]));
        assert_eq!(r, vec![MB_FC_WRITE_MULTIPLE_REGISTERS, 0x00, 0x01, 0x00, 0x02]);
        {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            assert_eq!(g.input_regs[1], -42);
            assert_eq!(g.input_regs[2], 999);
        }

        // 6. FC 0x04 Read Input Registers -> reads PLC analog outputs (holding_regs: 1500, -250)
        let r = send_recv(6, &encode_read_pdu(MB_FC_READ_INPUT_REGISTERS, 0, 2));
        let h0 = 1500i16.to_be_bytes();
        let h1 = (-250i16).to_be_bytes();
        assert_eq!(r, vec![MB_FC_READ_INPUT_REGISTERS, 4, h0[0], h0[1], h1[0], h1[1]]);

        // 7. Out-of-range address -> Illegal Data Address (0x02)
        let r = send_recv(7, &encode_read_pdu(MB_FC_READ_DISCRETE_INPUTS, 0, 20));
        assert_eq!(r, vec![MB_FC_READ_DISCRETE_INPUTS | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS]);

        drop(client);
        bridge.stop();
        assert!(!bridge.is_running());
    }

    #[test]
    fn test_custom_mapping_rule_serde_and_presets() {
        let mut cfg = FactoryIoConfig::default();
        cfg.apply_preset_scada_hmi();
        assert_eq!(cfg.custom_mappings.len(), 2);
        assert_eq!(cfg.custom_mappings[0].kind, ModbusMapKind::Coil);
        assert_eq!(cfg.custom_mappings[0].plc_device, "M0");
        assert_eq!(cfg.custom_mappings[0].count, 16);
        assert_eq!(cfg.custom_mappings[1].kind, ModbusMapKind::HoldingRegister);
        assert_eq!(cfg.custom_mappings[1].plc_device, "D0");
        assert_eq!(cfg.custom_mappings[1].count, 16);

        let json = serde_json::to_string_pretty(&cfg).expect("serialize FactoryIoConfig");
        let loaded: FactoryIoConfig = serde_json::from_str(&json).expect("deserialize FactoryIoConfig");
        assert_eq!(loaded, cfg);

        cfg.apply_preset_pks_factory_sim();
        assert_eq!(cfg.port, 1502);
        assert_eq!(cfg.di_count, 16);
        assert_eq!(cfg.do_count, 16);
        assert_eq!(cfg.ai_count, 8);
        assert_eq!(cfg.ao_count, 8);
        assert_eq!(cfg.ai_reg_base, 100);
        assert_eq!(cfg.ao_reg_base, 200);
        assert!(cfg.custom_mappings.is_empty());
    }

    #[test]
    fn test_custom_mappings_simulator_sync_and_server_pdu() {
        let mut cfg = FactoryIoConfig::default();
        cfg.apply_preset_scada_hmi();

        let shared = Arc::new(Mutex::new(FactoryIoShared::default()));
        let mut sim = fxladder_core::PlcSimulator::new();

        // 1. Server receives FC 0x05 Write Single Coil (addr 2 = ON) -> M2 in custom_bits_in
        let r = handle_server_pdu(
            &[MB_FC_WRITE_SINGLE_COIL, 0x00, 0x02, 0xFF, 0x00],
            &cfg,
            &shared,
        );
        assert_eq!(r, vec![MB_FC_WRITE_SINGLE_COIL, 0x00, 0x02, 0xFF, 0x00]);

        // 2. Server receives FC 0x06 Write Single Register (addr 3 = -1234) -> D3 in custom_words_in
        let b = (-1234i16).to_be_bytes();
        let r = handle_server_pdu(
            &[MB_FC_WRITE_SINGLE_REGISTER, 0x00, 0x03, b[0], b[1]],
            &cfg,
            &shared,
        );
        assert_eq!(r, vec![MB_FC_WRITE_SINGLE_REGISTER, 0x00, 0x03, b[0], b[1]]);

        // 3. Apply incoming custom mappings to simulator
        {
            let guard = shared.lock().unwrap();
            apply_custom_mappings_to_simulator(&guard, &mut sim);
        }
        assert!(sim.get_var_value("M2"));
        assert_eq!(sim.read_word("D3"), -1234);

        // 4. Simulator modifies M5 and D1, then collect into shared
        sim.set_var_value("M5", true);
        sim.write_word("D1", 4321);
        {
            let mut guard = shared.lock().unwrap();
            collect_custom_mappings_from_simulator(&cfg, &sim, &mut guard);
        }

        // 5. Server FC 0x01 Read Coils (0..8) reflects M2 & M5
        let r = handle_server_pdu(&encode_read_pdu(MB_FC_READ_COILS, 0, 8), &cfg, &shared);
        assert_eq!(r, vec![MB_FC_READ_COILS, 1, (1 << 2) | (1 << 5)]);

        // 6. Server FC 0x03 Read Holding Registers (1..3) reflects D1=4321, D2=0, D3=-1234
        let r = handle_server_pdu(
            &encode_read_pdu(MB_FC_READ_HOLDING_REGISTERS, 1, 3),
            &cfg,
            &shared,
        );
        let d1 = 4321i16.to_be_bytes();
        let d2 = 0i16.to_be_bytes();
        let d3 = (-1234i16).to_be_bytes();
        assert_eq!(
            r,
            vec![
                MB_FC_READ_HOLDING_REGISTERS,
                6,
                d1[0],
                d1[1],
                d2[0],
                d2[1],
                d3[0],
                d3[1],
            ]
        );
    }

    #[test]
    fn test_factory_io_config_backwards_compat_deserialization() {
        let old_json = r#"{
            "role": "Server",
            "host": "0.0.0.0",
            "port": 5020,
            "unit_id": 3,
            "poll_interval_ms": 50,
            "di_count": 24,
            "do_count": 16,
            "ai_count": 4,
            "ao_count": 4,
            "ai_reg_base": 120,
            "ao_reg_base": 220
        }"#;
        let cfg: FactoryIoConfig =
            serde_json::from_str(old_json).expect("deserialize legacy FactoryIoConfig");
        assert_eq!(cfg.role, ModbusTcpRole::Server);
        assert_eq!(cfg.host, "0.0.0.0");
        assert_eq!(cfg.port, 5020);
        assert_eq!(cfg.unit_id, 3);
        assert_eq!(cfg.poll_interval_ms, 50);
        assert_eq!(cfg.io_timeout_ms, 300);
        assert!(cfg.auto_reconnect);
        assert_eq!(cfg.reconnect_delay_ms, 500);
        assert!(cfg.auto_run_simulator);
        assert_eq!(cfg.di_modbus_base, 0);
        assert_eq!(cfg.do_modbus_base, 0);
        assert_eq!(cfg.ai_modbus_base, 0);
        assert_eq!(cfg.ao_modbus_base, 0);
        assert!(cfg.custom_mappings.is_empty());
    }

    #[test]
    fn test_active_preset_detection_and_apply() {
        let mut cfg = FactoryIoConfig::default();
        assert_eq!(cfg.active_preset(), Some(BridgePreset::PksFactorySim));

        cfg.apply_preset_fx_standard();
        assert_eq!(cfg.di_count, MAX_FACTORY_IO_DI);
        assert_eq!(cfg.do_count, MAX_FACTORY_IO_DO);
        assert_eq!(cfg.ai_count, MAX_FACTORY_IO_AI);
        assert_eq!(cfg.ao_count, MAX_FACTORY_IO_AO);
        assert_eq!(cfg.active_preset(), Some(BridgePreset::FxStandard));

        cfg.apply_preset_scada_hmi();
        assert_eq!(cfg.active_preset(), Some(BridgePreset::ScadaHmi));

        cfg.host.clear();
        cfg.port = 502;
        cfg.unit_id = 7;
        cfg.di_modbus_base = 100;
        cfg.apply_preset_pks_factory_sim();
        assert_eq!(cfg.host, DEFAULT_FACTORY_IO_HOST);
        assert_eq!(cfg.port, DEFAULT_FACTORY_IO_PORT);
        assert_eq!(cfg.unit_id, DEFAULT_FACTORY_IO_UNIT_ID);
        assert_eq!(cfg.di_modbus_base, 0);
        assert_eq!(cfg.active_preset(), Some(BridgePreset::PksFactorySim));

        cfg.di_modbus_base = 10;
        assert_eq!(cfg.active_preset(), None);
    }

    #[test]
    fn test_validate_plc_device_range_octal_and_decimal() {
        assert_eq!(validate_plc_device_range("X0", 16), Ok("X0..X17".to_string()));
        assert_eq!(validate_plc_device_range("y10", 1), Ok("Y10".to_string()));
        assert_eq!(validate_plc_device_range("D100", 8), Ok("D100..D107".to_string()));
        assert_eq!(validate_plc_device_range("M0", 16), Ok("M0..M15".to_string()));

        assert!(validate_plc_device_range("", 8).is_err());
        assert!(validate_plc_device_range("X8", 4).is_err());
        assert!(validate_plc_device_range("Y19", 4).is_err());
        assert!(validate_plc_device_range("Z0", 4).is_err());
        assert!(validate_plc_device_range("M0", 0).is_err());
    }

    #[test]
    fn test_modbus_base_address_offsets_client_and_server() {
        // 1. Server PDU offset mapping
        let srv_cfg = FactoryIoConfig {
            role: ModbusTcpRole::Server,
            di_count: 8,
            do_count: 8,
            ai_count: 4,
            ao_count: 4,
            di_modbus_base: 100,
            do_modbus_base: 200,
            ai_modbus_base: 300,
            ao_modbus_base: 400,
            ..FactoryIoConfig::default()
        };
        let shared = Arc::new(Mutex::new(FactoryIoShared::default()));
        {
            let mut g = shared.lock().unwrap();
            g.coils[2] = true;
            g.holding_regs[1] = 1234;
        }
        // Below base -> Illegal Data Address
        let ex = handle_server_pdu(&encode_read_pdu(MB_FC_READ_DISCRETE_INPUTS, 0, 1), &srv_cfg, &shared);
        assert_eq!(ex, vec![MB_FC_READ_DISCRETE_INPUTS | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS]);
        // At DO base 200 -> reads coils[2]
        let ok_do = handle_server_pdu(&encode_read_pdu(MB_FC_READ_DISCRETE_INPUTS, 200, 8), &srv_cfg, &shared);
        assert_eq!(ok_do, vec![MB_FC_READ_DISCRETE_INPUTS, 1, 1 << 2]);
        // At AO base 400 -> reads holding_regs[1] == 1234
        let ok_ao = handle_server_pdu(&encode_read_pdu(MB_FC_READ_INPUT_REGISTERS, 401, 1), &srv_cfg, &shared);
        let b = 1234i16.to_be_bytes();
        assert_eq!(ok_ao, vec![MB_FC_READ_INPUT_REGISTERS, 2, b[0], b[1]]);
        // Write coil at DI base 103 -> discrete_inputs[3]
        let ok_di = handle_server_pdu(&[MB_FC_WRITE_SINGLE_COIL, 0x00, 103, 0xFF, 0x00], &srv_cfg, &shared);
        assert_eq!(ok_di, vec![MB_FC_WRITE_SINGLE_COIL, 0x00, 103, 0xFF, 0x00]);
        assert!(shared.lock().unwrap().discrete_inputs[3]);
        // Write reg at AI base 302 -> input_regs[2]
        let v = (-77i16).to_be_bytes();
        let ok_ai = handle_server_pdu(
            &[MB_FC_WRITE_SINGLE_REGISTER, 0x01, 0x2E, v[0], v[1]],
            &srv_cfg,
            &shared,
        );
        assert_eq!(ok_ai, vec![MB_FC_WRITE_SINGLE_REGISTER, 0x01, 0x2E, v[0], v[1]]);
        assert_eq!(shared.lock().unwrap().input_regs[2], -77);

        // 2. Client mode loopback with non-zero Modbus start addresses
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock offset server");
        let port = listener.local_addr().unwrap().port();
        let mock_stop = Arc::new(AtomicBool::new(false));
        let mock_stop_srv = Arc::clone(&mock_stop);
        let seen_addrs = Arc::new(Mutex::new(Vec::<(u8, u16)>::new()));
        let seen_addrs_srv = Arc::clone(&seen_addrs);

        let srv_thread = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept offset client");
            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
            while !mock_stop_srv.load(Ordering::Relaxed) {
                match read_mbap_frame(&mut stream) {
                    Ok(None) => continue,
                    Ok(Some((tx_id, unit_id, pdu))) => {
                        let start = u16::from_be_bytes([pdu[1], pdu[2]]);
                        seen_addrs_srv.lock().unwrap().push((pdu[0], start));
                        let resp_pdu = match pdu[0] {
                            MB_FC_READ_DISCRETE_INPUTS => vec![MB_FC_READ_DISCRETE_INPUTS, 1, 0b0000_0010],
                            MB_FC_READ_INPUT_REGISTERS => {
                                let w = 555i16.to_be_bytes();
                                vec![MB_FC_READ_INPUT_REGISTERS, 2, w[0], w[1]]
                            }
                            MB_FC_WRITE_MULTIPLE_COILS => {
                                vec![MB_FC_WRITE_MULTIPLE_COILS, pdu[1], pdu[2], pdu[3], pdu[4]]
                            }
                            MB_FC_WRITE_MULTIPLE_REGISTERS => {
                                vec![MB_FC_WRITE_MULTIPLE_REGISTERS, pdu[1], pdu[2], pdu[3], pdu[4]]
                            }
                            fc => vec![fc | 0x80, MB_EX_ILLEGAL_FUNCTION],
                        };
                        let frame = build_mbap_frame(tx_id, unit_id, &resp_pdu);
                        if stream.write_all(&frame).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let mut bridge = ModbusTcpBridgeHandle::new();
        let client_cfg = FactoryIoConfig {
            role: ModbusTcpRole::Client,
            host: "127.0.0.1".to_string(),
            port,
            poll_interval_ms: 15,
            di_count: 8,
            do_count: 8,
            ai_count: 1,
            ao_count: 1,
            di_modbus_base: 10,
            do_modbus_base: 20,
            ai_modbus_base: 30,
            ao_modbus_base: 40,
            ..FactoryIoConfig::default()
        };
        bridge.start(client_cfg);

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if bridge.shared().lock().unwrap().rx_count >= 4 {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }

        {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            assert!(g.discrete_inputs[1]);
            assert_eq!(g.input_regs[0], 555);
        }
        {
            let addrs = seen_addrs.lock().unwrap();
            assert!(addrs.contains(&(MB_FC_READ_DISCRETE_INPUTS, 10)));
            assert!(addrs.contains(&(MB_FC_READ_INPUT_REGISTERS, 30)));
            assert!(addrs.contains(&(MB_FC_WRITE_MULTIPLE_COILS, 20)));
            assert!(addrs.contains(&(MB_FC_WRITE_MULTIPLE_REGISTERS, 40)));
        }

        bridge.stop();
        mock_stop.store(true, Ordering::SeqCst);
        let _ = srv_thread.join();
    }

    #[test]
    fn test_probe_modbus_tcp_client_and_server() {
        // 1. Server probe confirms ephemeral port is available
        let ephemeral = TcpListener::bind("127.0.0.1:0").expect("pick free port");
        let free_port = ephemeral.local_addr().unwrap().port();
        drop(ephemeral);

        let srv_probe_cfg = FactoryIoConfig {
            role: ModbusTcpRole::Server,
            host: "127.0.0.1".to_string(),
            port: free_port,
            ..FactoryIoConfig::default()
        };
        let srv_res = probe_modbus_tcp(&srv_probe_cfg).expect("server port should be free");
        assert!(srv_res.endpoint.ends_with(&format!(":{}", free_port)));
        assert!(srv_res.detail.contains("available"));

        // 2. Client probe succeeds against a live mock Modbus TCP server
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock probe server");
        let port = listener.local_addr().unwrap().port();
        let srv_thread = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                if let Ok(Some((tx_id, unit_id, _pdu))) = read_mbap_frame(&mut stream) {
                    let resp = build_mbap_frame(tx_id, unit_id, &[MB_FC_READ_DISCRETE_INPUTS, 1, 0x01]);
                    let _ = stream.write_all(&resp);
                }
            }
        });

        let client_cfg = FactoryIoConfig {
            role: ModbusTcpRole::Client,
            host: "127.0.0.1".to_string(),
            port,
            io_timeout_ms: 500,
            ..FactoryIoConfig::default()
        };
        let client_res = probe_modbus_tcp(&client_cfg).expect("client probe should succeed");
        assert!(client_res.endpoint.ends_with(&format!(":{}", port)));
        assert!(client_res.latency_ms < 1000);
        assert!(client_res.detail.contains("OK"));

        let _ = srv_thread.join();
    }

    #[test]
    fn test_is_running_false_after_non_reconnecting_failure() {
        // Bind and immediately drop a loopback listener so the port refuses connections
        let listener = TcpListener::bind("127.0.0.1:0").expect("pick closed loopback port");
        let closed_port = listener.local_addr().unwrap().port();
        drop(listener);

        let mut bridge = ModbusTcpBridgeHandle::new();
        let cfg = FactoryIoConfig {
            role: ModbusTcpRole::Client,
            host: "127.0.0.1".to_string(),
            port: closed_port,
            io_timeout_ms: 150,
            auto_reconnect: false,
            ..FactoryIoConfig::default()
        };
        bridge.start(cfg);

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && bridge.is_running() {
            thread::sleep(Duration::from_millis(15));
        }

        assert!(
            !bridge.is_running(),
            "is_running() should become false after worker exits on non-reconnecting failure"
        );
        let shared = bridge.shared();
        let guard = shared.lock().unwrap();
        assert!(
            guard.last_error.is_some(),
            "last_error should be preserved after non-reconnecting failure"
        );
        assert!(
            guard.error_count >= 1,
            "error_count should be incremented on connection failure"
        );
    }

    #[test]
    fn test_client_custom_fc04_ir10_loopback_and_exception_tolerance() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock custom FC04 server");
        let port = listener.local_addr().unwrap().port();
        let mock_stop = Arc::new(AtomicBool::new(false));
        let mock_stop_srv = Arc::clone(&mock_stop);

        let srv_thread = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept custom FC04 client");
            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
            while !mock_stop_srv.load(Ordering::Relaxed) {
                match read_mbap_frame(&mut stream) {
                    Ok(None) => continue,
                    Ok(Some((tx_id, unit_id, pdu))) => {
                        let fc = pdu[0];
                        let start = u16::from_be_bytes([pdu[1], pdu[2]]);
                        let count = u16::from_be_bytes([pdu[3], pdu[4]]);
                        let resp_pdu = match (fc, start, count) {
                            (MB_FC_READ_INPUT_REGISTERS, 10, 2) => {
                                let w0 = 1234i16.to_be_bytes();
                                let w1 = (-56i16).to_be_bytes();
                                vec![MB_FC_READ_INPUT_REGISTERS, 4, w0[0], w0[1], w1[0], w1[1]]
                            }
                            (MB_FC_READ_DISCRETE_INPUTS, _, _)
                            | (MB_FC_READ_INPUT_REGISTERS, 0, _) => {
                                vec![fc | 0x80, MB_EX_ILLEGAL_DATA_ADDRESS]
                            }
                            _ => vec![fc | 0x80, MB_EX_ILLEGAL_FUNCTION],
                        };
                        let frame = build_mbap_frame(tx_id, unit_id, &resp_pdu);
                        if stream.write_all(&frame).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let mut bridge = ModbusTcpBridgeHandle::new();
        let client_cfg = FactoryIoConfig {
            role: ModbusTcpRole::Client,
            host: "127.0.0.1".to_string(),
            port,
            poll_interval_ms: 15,
            di_count: 8,
            ai_count: 4,
            do_count: 0,
            ao_count: 0,
            custom_mappings: vec![ModbusMappingRule {
                enabled: true,
                kind: ModbusMapKind::InputRegister,
                modbus_addr: 10,
                count: 2,
                plc_device: "D110".to_string(),
                label: "Input Reg (FC04)".to_string(),
            }],
            ..FactoryIoConfig::default()
        };
        bridge.start(client_cfg);

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            if g.custom_words_in.get("D110").copied() == Some(1234)
                && g.custom_words_in.get("D111").copied() == Some(-56)
                && g.last_error.is_some()
            {
                break;
            }
            drop(g);
            thread::sleep(Duration::from_millis(15));
        }

        let mut sim = fxladder_core::PlcSimulator::new();
        {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            assert!(
                g.connected,
                "Client should remain connected despite non-fatal Modbus exceptions"
            );
            assert_eq!(g.custom_words_in.get("D110").copied(), Some(1234));
            assert_eq!(g.custom_words_in.get("D111").copied(), Some(-56));
            assert!(
                g.last_error
                    .as_deref()
                    .is_some_and(|e| e.contains("0x02")),
                "Expected last_error to mention exception code 0x02, got {:?}",
                g.last_error
            );
            assert!(
                g.error_count >= 1,
                "Expected error_count >= 1, got {}",
                g.error_count
            );
            apply_custom_mappings_to_simulator(&g, &mut sim);
        }

        assert_eq!(sim.read_word("D110"), 1234);
        assert_eq!(sim.read_word("D111"), -56);

        bridge.stop();
        mock_stop.store(true, Ordering::SeqCst);
        let _ = srv_thread.join();
    }

    #[test]
    fn test_probe_uses_custom_fc04_rule_when_standard_inputs_disabled() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock probe custom server");
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(None::<(u8, u16)>));
        let received_srv = Arc::clone(&received);

        let srv_thread = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                if let Ok(Some((tx_id, unit_id, pdu))) = read_mbap_frame(&mut stream) {
                    let fc = pdu[0];
                    let addr = u16::from_be_bytes([pdu[1], pdu[2]]);
                    *received_srv.lock().unwrap() = Some((fc, addr));
                    let resp_pdu = if fc == MB_FC_READ_INPUT_REGISTERS {
                        let w = 42i16.to_be_bytes();
                        vec![MB_FC_READ_INPUT_REGISTERS, 2, w[0], w[1]]
                    } else {
                        vec![fc | 0x80, MB_EX_ILLEGAL_FUNCTION]
                    };
                    let resp = build_mbap_frame(tx_id, unit_id, &resp_pdu);
                    let _ = stream.write_all(&resp);
                }
            }
        });

        let client_cfg = FactoryIoConfig {
            role: ModbusTcpRole::Client,
            host: "127.0.0.1".to_string(),
            port,
            io_timeout_ms: 500,
            di_count: 0,
            ai_count: 0,
            custom_mappings: vec![ModbusMappingRule {
                enabled: true,
                kind: ModbusMapKind::InputRegister,
                modbus_addr: 10,
                count: 1,
                plc_device: "D110".to_string(),
                label: "Input Reg (FC04)".to_string(),
            }],
            ..FactoryIoConfig::default()
        };

        let res = probe_modbus_tcp(&client_cfg).expect("custom FC04 probe should succeed");
        let _ = srv_thread.join();

        assert_eq!(
            *received.lock().unwrap(),
            Some((MB_FC_READ_INPUT_REGISTERS, 10))
        );
        assert!(
            res.detail.contains("FC 0x04 @ 10 OK"),
            "Unexpected probe detail: {}",
            res.detail
        );
    }

    #[test]
    fn test_bridge_start_clears_stale_custom_maps() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("pick closed ephemeral port");
        let closed_port = listener.local_addr().unwrap().port();
        drop(listener);

        let mut bridge = ModbusTcpBridgeHandle::new();
        {
            let shared = bridge.shared();
            let mut g = shared.lock().unwrap();
            g.custom_words_in.insert("D110".to_string(), 999);
            g.custom_words_out.insert("D200".to_string(), 888);
            g.custom_bits_in.insert("M0".to_string(), true);
            g.custom_bits_out.insert("M1".to_string(), true);
        }

        let cfg = FactoryIoConfig {
            role: ModbusTcpRole::Client,
            host: "127.0.0.1".to_string(),
            port: closed_port,
            io_timeout_ms: 100,
            auto_reconnect: false,
            ..FactoryIoConfig::default()
        };
        bridge.start(cfg);

        {
            let shared = bridge.shared();
            let g = shared.lock().unwrap();
            assert!(g.custom_words_in.is_empty());
            assert!(g.custom_words_out.is_empty());
            assert!(g.custom_bits_in.is_empty());
            assert!(g.custom_bits_out.is_empty());
        }

        bridge.stop();
    }
}
