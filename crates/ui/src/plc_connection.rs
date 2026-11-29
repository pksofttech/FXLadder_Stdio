//! Persistent background PLC Connection Manager for Mitsubishi FX3U-40MT (`7E1`).
//!
//! Owns a single lazily-spawned worker thread that holds an open
//! `FxClient<SerialFxTransport>` session so Online Monitor, Read/Write Program,
//! RUN/STOP, PLC Parameter Header, and RTC operations all share one connection
//! with zero port-churn and immediate command wakeup.

use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use fxladder_core::{
    fx_force_bit_address, FxClient, FxDiagnostics, FxError, FxParameterHeader, FxRtcDateTime,
    FxStatus, FxTransport, PlcStatusSnapshot, FX_MAX_PROGRAM_BYTES,
};

use crate::serial::{self, FxProbeResult, SerialFxTransport};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlcConnectionConfig {
    pub port: String,
    pub baud: u32,
    pub auto_reconnect: bool,
}

impl Default for PlcConnectionConfig {
    fn default() -> Self {
        Self {
            port: String::new(),
            baud: 38_400,
            auto_reconnect: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlcConnectionInfo {
    pub port: String,
    pub baud: u32,
    pub model_id_hex: String,
    pub status: FxStatus,
    pub latency_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlcConnectionState {
    Disconnected,
    Connecting {
        port_hint: String,
        baud: u32,
    },
    Connected(PlcConnectionInfo),
    Reconnecting {
        port_hint: String,
        baud: u32,
        attempt: u32,
        last_error: String,
    },
    Error(String),
}

impl PlcConnectionState {
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected(_))
    }

    pub fn is_connecting_or_reconnecting(&self) -> bool {
        matches!(self, Self::Connecting { .. } | Self::Reconnecting { .. })
    }

    pub fn connected_info(&self) -> Option<&PlcConnectionInfo> {
        match self {
            Self::Connected(info) => Some(info),
            _ => None,
        }
    }

    pub fn short_label(&self) -> String {
        match self {
            Self::Disconnected => "Disconnected".to_string(),
            Self::Connecting { .. } => "Connecting...".to_string(),
            Self::Connected(info) => format!("Connected ({})", info.status.label()),
            Self::Reconnecting { attempt, .. } => format!("Reconnecting (#{})...", attempt),
            Self::Error(_) => "Error".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum PlcConnectionEvent {
    StateChanged(PlcConnectionState),
    Telemetry {
        snapshot: PlcStatusSnapshot,
        port: String,
        status: FxStatus,
    },
}

#[derive(Debug, Clone)]
pub enum WriteProgramOutcome {
    NeedsStopConfirm(String),
    Written {
        bytes_written: usize,
        port: String,
        baud: u32,
        status_label: String,
        remote_running: bool,
        warnings: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub enum WriteParamOutcome {
    NeedsStopConfirm(String),
    Written {
        port: String,
        status_suffix: String,
        remote_running: bool,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DynamicPollPlan {
    pub extra_d_ranges: Vec<(u16, u8)>,
    pub extra_m_bytes: Vec<(u16, u8)>,
}

impl DynamicPollPlan {
    /// Build a compact polling plan for devices outside the default `D0..D31` and `M0..M63` windows.
    ///
    /// - Collects unique `D32..=D7999` registers and coalesces gaps of `<= 4` words into chunks of at most 16 words.
    /// - Collects unique `M64..=M511` byte offsets (`8..=63`) and merges contiguous bytes into chunks of at most 32 bytes.
    pub fn from_devices<'a>(devices: impl IntoIterator<Item = &'a str>) -> Self {
        let mut d_nums = BTreeSet::<u16>::new();
        let mut m_bytes = BTreeSet::<u16>::new();

        for raw in devices {
            let upper = raw.trim().to_ascii_uppercase();
            if let Some(rest) = upper.strip_prefix('D') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u16>() {
                        if (32..=7999).contains(&n) {
                            d_nums.insert(n);
                        }
                    }
                }
            } else if let Some(rest) = upper.strip_prefix('M') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u16>() {
                        if (64..=511).contains(&n) {
                            m_bytes.insert(n / 8);
                        }
                    }
                }
            }
        }

        // Coalesce D register ranges (gap <= 4 words, max 16 words per chunk)
        let mut extra_d_ranges = Vec::new();
        let mut cur_d: Option<(u16, u16)> = None;
        for d in d_nums {
            match cur_d {
                None => cur_d = Some((d, d)),
                Some((start, end)) => {
                    let gap = d.saturating_sub(end);
                    let new_len = d.saturating_sub(start) + 1;
                    if gap <= 4 && new_len <= 16 {
                        cur_d = Some((start, d));
                    } else {
                        extra_d_ranges.push((start, (end - start + 1) as u8));
                        cur_d = Some((d, d));
                    }
                }
            }
        }
        if let Some((start, end)) = cur_d {
            extra_d_ranges.push((start, (end - start + 1) as u8));
        }

        // Merge contiguous M byte offsets (max 32 bytes per chunk)
        let mut extra_m_bytes = Vec::new();
        let mut cur_m: Option<(u16, u16)> = None;
        for b in m_bytes {
            match cur_m {
                None => cur_m = Some((b, b)),
                Some((start, end)) => {
                    let new_len = b.saturating_sub(start) + 1;
                    if b == end + 1 && new_len <= 32 {
                        cur_m = Some((start, b));
                    } else {
                        extra_m_bytes.push((start, (end - start + 1) as u8));
                        cur_m = Some((b, b));
                    }
                }
            }
        }
        if let Some((start, end)) = cur_m {
            extra_m_bytes.push((start, (end - start + 1) as u8));
        }

        Self {
            extra_d_ranges,
            extra_m_bytes,
        }
    }
}

enum ConnCmd {
    Connect(PlcConnectionConfig),
    Disconnect,
    SetPolling(bool),
    SetPollPlan(DynamicPollPlan),
    ForceBit {
        address: String,
        state: bool,
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(), String>>,
    },
    WriteWord {
        address: String,
        value: i16,
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(), String>>,
    },
    ReadDiagnostics {
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(FxDiagnostics, String), String>>,
    },
    TestConnection {
        port: String,
        baud: u32,
        reply: SyncSender<Result<FxProbeResult, String>>,
    },
    ReadProgram {
        max_bytes: usize,
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(Vec<u8>, String, u32), String>>,
    },
    #[allow(dead_code)]
    ReadStatus {
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<FxStatus, String>>,
    },
    RequestRun {
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(FxStatus, String), String>>,
    },
    RequestStop {
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(FxStatus, String), String>>,
    },
    WriteProgramChecked {
        program_bytes: Vec<u8>,
        custom_header: Option<FxParameterHeader>,
        force_stop: bool,
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<WriteProgramOutcome, String>>,
    },
    ReadParamHeader {
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(FxParameterHeader, String), String>>,
    },
    WriteParamHeader {
        header: FxParameterHeader,
        force_stop: bool,
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<WriteParamOutcome, String>>,
    },
    ReadRtc {
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(FxRtcDateTime, String), String>>,
    },
    WriteRtc {
        rtc: FxRtcDateTime,
        fallback: PlcConnectionConfig,
        reply: SyncSender<Result<(FxRtcDateTime, String), String>>,
    },
    Shutdown,
}

struct WorkerHandle {
    cmd_tx: Sender<ConnCmd>,
    evt_rx: Receiver<PlcConnectionEvent>,
    join: Option<JoinHandle<()>>,
}

/// Persistent FX3U-40MT connection manager.
///
/// Spawns its worker thread lazily on first `connect()` or command so headless
/// unit tests creating `CanvasApp::default()` never spawn threads or touch serial ports.
pub struct PlcConnectionManager {
    state: PlcConnectionState,
    worker: Option<WorkerHandle>,
    pending_poll_plan: DynamicPollPlan,
}

impl Default for PlcConnectionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PlcConnectionManager {
    pub fn new() -> Self {
        Self {
            state: PlcConnectionState::Disconnected,
            worker: None,
            pending_poll_plan: DynamicPollPlan::default(),
        }
    }

    pub fn state(&self) -> &PlcConnectionState {
        &self.state
    }

    pub fn is_connected(&self) -> bool {
        self.state.is_connected()
    }

    fn ensure_worker(&mut self) -> &Sender<ConnCmd> {
        if self.worker.is_none() {
            let (cmd_tx, cmd_rx) = mpsc::channel::<ConnCmd>();
            let (evt_tx, evt_rx) = mpsc::channel::<PlcConnectionEvent>();
            let join = thread::spawn(move || worker_main(cmd_rx, evt_tx));
            if self.pending_poll_plan != DynamicPollPlan::default() {
                let _ = cmd_tx.send(ConnCmd::SetPollPlan(self.pending_poll_plan.clone()));
            }
            self.worker = Some(WorkerHandle {
                cmd_tx,
                evt_rx,
                join: Some(join),
            });
        }
        &self.worker.as_ref().unwrap().cmd_tx
    }

    pub fn connect(&mut self, cfg: PlcConnectionConfig) {
        let port_hint = if cfg.port.trim().is_empty() {
            "Auto".to_string()
        } else {
            cfg.port.clone()
        };
        self.state = PlcConnectionState::Connecting {
            port_hint,
            baud: cfg.baud,
        };
        let tx = self.ensure_worker();
        let _ = tx.send(ConnCmd::Connect(cfg));
    }

    pub fn disconnect(&mut self) {
        self.state = PlcConnectionState::Disconnected;
        if let Some(ref w) = self.worker {
            let _ = w.cmd_tx.send(ConnCmd::Disconnect);
        }
    }

    pub fn set_polling(&mut self, enabled: bool) {
        if enabled {
            let tx = self.ensure_worker();
            let _ = tx.send(ConnCmd::SetPolling(true));
        } else if let Some(ref w) = self.worker {
            let _ = w.cmd_tx.send(ConnCmd::SetPolling(false));
        }
    }

    pub fn set_poll_plan(&mut self, plan: DynamicPollPlan) {
        self.pending_poll_plan = plan.clone();
        if let Some(ref w) = self.worker {
            let _ = w.cmd_tx.send(ConnCmd::SetPollPlan(plan));
        }
    }

    pub fn force_bit(
        &mut self,
        address: String,
        state: bool,
        fallback: PlcConnectionConfig,
    ) -> Result<(), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::ForceBit {
            address,
            state,
            fallback,
            reply,
        })
        .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn write_word(
        &mut self,
        address: String,
        value: i16,
        fallback: PlcConnectionConfig,
    ) -> Result<(), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::WriteWord {
            address,
            value,
            fallback,
            reply,
        })
        .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn read_diagnostics(
        &mut self,
        fallback: PlcConnectionConfig,
    ) -> Result<(FxDiagnostics, String), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::ReadDiagnostics { fallback, reply })
            .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn poll_events(&mut self) -> Vec<PlcConnectionEvent> {
        let mut events = Vec::new();
        if let Some(ref w) = self.worker {
            while let Ok(ev) = w.evt_rx.try_recv() {
                if let PlcConnectionEvent::StateChanged(ref st) = ev {
                    self.state = st.clone();
                }
                events.push(ev);
            }
        }
        events
    }

    pub fn test_connection(&mut self, port: String, baud: u32) -> Result<FxProbeResult, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::TestConnection { port, baud, reply })
            .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn read_program(
        &mut self,
        max_bytes: usize,
        fallback: PlcConnectionConfig,
    ) -> Result<(Vec<u8>, String, u32), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::ReadProgram {
            max_bytes,
            fallback,
            reply,
        })
        .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    #[allow(dead_code)]
    pub fn read_status(&mut self, fallback: PlcConnectionConfig) -> Result<FxStatus, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::ReadStatus { fallback, reply })
            .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn request_run(
        &mut self,
        fallback: PlcConnectionConfig,
    ) -> Result<(FxStatus, String), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::RequestRun { fallback, reply })
            .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn request_stop(
        &mut self,
        fallback: PlcConnectionConfig,
    ) -> Result<(FxStatus, String), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::RequestStop { fallback, reply })
            .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn write_program_checked(
        &mut self,
        program_bytes: Vec<u8>,
        custom_header: Option<FxParameterHeader>,
        force_stop: bool,
        fallback: PlcConnectionConfig,
    ) -> Result<WriteProgramOutcome, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::WriteProgramChecked {
            program_bytes,
            custom_header,
            force_stop,
            fallback,
            reply,
        })
        .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn read_param_header(
        &mut self,
        fallback: PlcConnectionConfig,
    ) -> Result<(FxParameterHeader, String), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::ReadParamHeader { fallback, reply })
            .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn write_param_header(
        &mut self,
        header: FxParameterHeader,
        force_stop: bool,
        fallback: PlcConnectionConfig,
    ) -> Result<WriteParamOutcome, String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::WriteParamHeader {
            header,
            force_stop,
            fallback,
            reply,
        })
        .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn read_rtc(
        &mut self,
        fallback: PlcConnectionConfig,
    ) -> Result<(FxRtcDateTime, String), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::ReadRtc { fallback, reply })
            .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }

    pub fn write_rtc(
        &mut self,
        rtc: FxRtcDateTime,
        fallback: PlcConnectionConfig,
    ) -> Result<(FxRtcDateTime, String), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        let tx = self.ensure_worker();
        tx.send(ConnCmd::WriteRtc {
            rtc,
            fallback,
            reply,
        })
        .map_err(|_| "Connection worker stopped".to_string())?;
        rx.recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?
    }
}

impl Drop for PlcConnectionManager {
    fn drop(&mut self) {
        if let Some(mut w) = self.worker.take() {
            let _ = w.cmd_tx.send(ConnCmd::Shutdown);
            if let Some(handle) = w.join.take() {
                let _ = handle.join();
            }
        }
    }
}

// =============================================================================
// Background Worker Implementation
// =============================================================================

fn open_fx_session(
    cfg: &PlcConnectionConfig,
) -> Result<(FxClient<SerialFxTransport>, PlcConnectionInfo), String> {
    let port = serial::resolve_port(&cfg.port).ok_or_else(|| {
        if cfg.port.trim().is_empty() {
            "No FX PLC serial port detected".to_string()
        } else {
            format!("Serial port '{}' not found", cfg.port.trim())
        }
    })?;

    let sp = serial::open_fx_7e1(&port, cfg.baud, 180)
        .map_err(|e| format!("Failed to open {} @ {} 7E1: {}", port, cfg.baud, e))?;
    let mut transport = SerialFxTransport::new(sp);
    transport.drain();
    let mut client = FxClient::new(transport);

    let start = Instant::now();
    client
        .handshake()
        .map_err(|e| format!("FX handshake failed on {} @ {}: {}", port, cfg.baud, e))?;
    let model_id = client
        .read_model_id()
        .map_err(|e| format!("Model ID read failed on {} @ {}: {}", port, cfg.baud, e))?;
    let status = client
        .read_status()
        .map_err(|e| format!("Status read failed on {} @ {}: {}", port, cfg.baud, e))?;
    let latency_ms = start.elapsed().as_millis() as u32;

    let info = PlcConnectionInfo {
        port,
        baud: cfg.baud,
        model_id_hex: serial::format_model_id_hex(&model_id),
        status,
        latency_ms,
    };
    Ok((client, info))
}

fn is_fatal_fx_error(err: &FxError) -> bool {
    matches!(err, FxError::Disconnected | FxError::Io(_))
}

struct WorkerState {
    client: Option<FxClient<SerialFxTransport>>,
    active_info: Option<PlcConnectionInfo>,
    desired_config: Option<PlcConnectionConfig>,
    polling_enabled: bool,
    poll_plan: DynamicPollPlan,
    reconnect_attempt: u32,
    poll_count: u32,
    consecutive_poll_errors: u32,
    evt_tx: Sender<PlcConnectionEvent>,
}

impl WorkerState {
    fn emit_state(&self, st: PlcConnectionState) {
        let _ = self.evt_tx.send(PlcConnectionEvent::StateChanged(st));
    }

    fn drop_session_on_error(&mut self, err_msg: String) {
        self.client = None;
        self.active_info = None;
        self.consecutive_poll_errors = 0;
        if let Some(ref cfg) = self.desired_config {
            if cfg.auto_reconnect {
                self.reconnect_attempt = self.reconnect_attempt.saturating_add(1).max(1);
                let port_hint = if cfg.port.trim().is_empty() {
                    "Auto".to_string()
                } else {
                    cfg.port.clone()
                };
                self.emit_state(PlcConnectionState::Reconnecting {
                    port_hint,
                    baud: cfg.baud,
                    attempt: self.reconnect_attempt,
                    last_error: err_msg,
                });
                return;
            }
        }
        self.emit_state(PlcConnectionState::Error(err_msg));
    }

    fn update_status(&mut self, status: FxStatus) {
        let updated = if let Some(ref mut info) = self.active_info {
            if info.status != status {
                info.status = status;
                Some(info.clone())
            } else {
                None
            }
        } else {
            None
        };
        if let Some(info) = updated {
            self.emit_state(PlcConnectionState::Connected(info));
        }
    }

    /// Execute an operation on the persistent `client` if connected, or open a one-shot
    /// session using `fallback` if currently disconnected (keeping it open if `desired_config.is_some()`).
    fn with_session<T, F>(&mut self, fallback: &PlcConnectionConfig, f: F) -> Result<T, String>
    where
        F: FnOnce(&mut FxClient<SerialFxTransport>, &str, u32) -> Result<T, FxError>,
    {
        if self.client.is_some() {
            let (port, baud) = self
                .active_info
                .as_ref()
                .map(|i| (i.port.clone(), i.baud))
                .unwrap_or_else(|| (fallback.port.clone(), fallback.baud));
            let res = {
                let c = self.client.as_mut().unwrap();
                f(c, &port, baud)
            };
            match res {
                Ok(v) => Ok(v),
                Err(e) => {
                    let msg = e.to_string();
                    if is_fatal_fx_error(&e) {
                        self.drop_session_on_error(msg.clone());
                    }
                    Err(msg)
                }
            }
        } else {
            let cfg = self.desired_config.clone().unwrap_or_else(|| fallback.clone());
            let (mut temp_client, info) = open_fx_session(&cfg)?;
            let port = info.port.clone();
            let baud = info.baud;
            let res = f(&mut temp_client, &port, baud);
            match res {
                Ok(v) => {
                    if self.desired_config.is_some() {
                        self.client = Some(temp_client);
                        self.active_info = Some(info.clone());
                        self.reconnect_attempt = 0;
                        self.emit_state(PlcConnectionState::Connected(info));
                    }
                    Ok(v)
                }
                Err(e) => Err(e.to_string()),
            }
        }
    }

    fn poll_once(&mut self) {
        let Some(client) = self.client.as_mut() else {
            return;
        };
        let poll_plan = &self.poll_plan;
        let port = self
            .active_info
            .as_ref()
            .map(|i| i.port.clone())
            .unwrap_or_default();

        let poll_res = (|| -> Result<(PlcStatusSnapshot, FxStatus), FxError> {
            let status = client.read_status()?;
            let inputs = client.poll_inputs()?;
            let outputs = client.poll_outputs()?;
            let markers = client.poll_markers().unwrap_or([0u8; 8]);
            let timer_contacts = client.poll_timer_contacts().unwrap_or(0);
            let timer_vals = client.poll_timer_values().unwrap_or([0u16; 16]);
            let counter_contacts = client.poll_counter_contacts().unwrap_or(0);
            let counter_vals = client.poll_counter_values().unwrap_or([0u16; 16]);
            let special = client.poll_special_m8008_m8015()?;
            let data_regs = client.poll_data_registers().unwrap_or([0i16; 32]);
            let special_comm = client.poll_special_comm_registers().unwrap_or([0u16; 11]);

            let mut snap = PlcStatusSnapshot::default();
            snap.running = status.is_running();
            for bit in 0..24 {
                snap.bit_mem[bit] = ((inputs >> bit) & 1) as u8;
            }
            for bit in 0..16 {
                snap.bit_mem[0x20 + bit] = ((outputs >> bit) & 1) as u8;
            }
            for byte_idx in 0..8 {
                for bit in 0..8 {
                    snap.bit_mem[0x40 + byte_idx * 8 + bit] = (markers[byte_idx] >> bit) & 1;
                }
            }
            for i in 0..16 {
                snap.bit_mem[0xC0 + i] = ((timer_contacts >> i) & 1) as u8;
                snap.timer_cv[i] = u32::from(timer_vals[i]).saturating_mul(100);
                snap.bit_mem[0xE0 + i] = ((counter_contacts >> i) & 1) as u8;
                snap.counter_cv[i] = i32::from(counter_vals[i]);
            }
            snap.bit_mem[0xA0 + 12] = (special >> 4) & 1; // M8012 (100ms)
            snap.bit_mem[0xA0 + 13] = (special >> 5) & 1; // M8013 (1s)
            for i in 0..32 {
                snap.data_reg[i] = i32::from(data_regs[i]);
            }
            for i in 0..11 {
                snap.special_comm_reg[i] = i32::from(special_comm[i]);
            }
            for &(start_d, count) in &poll_plan.extra_d_ranges {
                if let Ok(vals) = client.poll_data_register_range(start_d, count) {
                    for (i, v) in vals.into_iter().enumerate() {
                        snap.extra_words
                            .insert(format!("D{}", start_d + i as u16), i32::from(v));
                    }
                }
            }
            for &(start_byte, byte_count) in &poll_plan.extra_m_bytes {
                if let Ok(bytes) = client.poll_marker_range(start_byte, byte_count) {
                    for (idx, byte) in bytes.into_iter().enumerate() {
                        for bit in 0..8u16 {
                            let m_num = (start_byte + idx as u16) * 8 + bit;
                            snap.extra_bits
                                .insert(format!("M{}", m_num), ((byte >> bit) & 1) != 0);
                        }
                    }
                }
            }
            Ok((snap, status))
        })();

        match poll_res {
            Ok((mut snap, status)) => {
                self.consecutive_poll_errors = 0;
                self.poll_count = self.poll_count.wrapping_add(1);
                snap.scan_count = self.poll_count;
                self.update_status(status);
                let _ = self.evt_tx.send(PlcConnectionEvent::Telemetry {
                    snapshot: snap,
                    port,
                    status,
                });
            }
            Err(e) => {
                if is_fatal_fx_error(&e) {
                    self.drop_session_on_error(e.to_string());
                } else {
                    self.consecutive_poll_errors += 1;
                    if self.consecutive_poll_errors >= 4 {
                        self.drop_session_on_error(format!(
                            "Lost communication after {} timeouts: {}",
                            self.consecutive_poll_errors, e
                        ));
                    }
                }
            }
        }
    }

    fn handle_cmd(&mut self, cmd: ConnCmd) -> bool {
        match cmd {
            ConnCmd::Shutdown => {
                self.client = None;
                self.active_info = None;
                return false;
            }
            ConnCmd::Disconnect => {
                self.desired_config = None;
                self.polling_enabled = false;
                self.client = None;
                self.active_info = None;
                self.reconnect_attempt = 0;
                self.consecutive_poll_errors = 0;
                self.emit_state(PlcConnectionState::Disconnected);
            }
            ConnCmd::SetPolling(enabled) => {
                self.polling_enabled = enabled;
                self.consecutive_poll_errors = 0;
            }
            ConnCmd::SetPollPlan(plan) => {
                self.poll_plan = plan;
            }
            ConnCmd::ForceBit {
                address,
                state,
                fallback,
                reply,
            } => {
                let res = match fx_force_bit_address(&address) {
                    Some(bit_addr) => self.with_session(&fallback, |c, _, _| {
                        if state {
                            c.force_bit_on(bit_addr)
                        } else {
                            c.force_bit_off(bit_addr)
                        }
                    }),
                    None => Err(format!(
                        "Unsupported force bit device '{}' (supported: Y0–Y17, M0–M511, S0–S999, T0–T255, C0–C199)",
                        address
                    )),
                };
                let _ = reply.send(res);
            }
            ConnCmd::WriteWord {
                address,
                value,
                fallback,
                reply,
            } => {
                let upper = address.trim().to_ascii_uppercase();
                let parsed_d = upper
                    .strip_prefix('D')
                    .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
                    .and_then(|s| s.parse::<u16>().ok())
                    .filter(|&n| n <= 7999);
                let res = match parsed_d {
                    Some(d_num) => self.with_session(&fallback, |c, _, _| {
                        c.write_data_register(d_num, value)
                    }),
                    None => Err(format!(
                        "Unsupported word write device '{}' (supported: D0–D7999)",
                        address
                    )),
                };
                let _ = reply.send(res);
            }
            ConnCmd::ReadDiagnostics { fallback, reply } => {
                let res = self.with_session(&fallback, |c, port, _| {
                    let diag = c.read_diagnostics()?;
                    Ok((diag, port.to_string()))
                });
                let _ = reply.send(res);
            }
            ConnCmd::Connect(cfg) => {
                // Close any existing handle first so we can cleanly reopen on new port/baud
                self.client = None;
                self.active_info = None;
                self.reconnect_attempt = 0;
                self.consecutive_poll_errors = 0;
                self.desired_config = Some(cfg.clone());
                let port_hint = if cfg.port.trim().is_empty() {
                    "Auto".to_string()
                } else {
                    cfg.port.clone()
                };
                self.emit_state(PlcConnectionState::Connecting {
                    port_hint,
                    baud: cfg.baud,
                });
                match open_fx_session(&cfg) {
                    Ok((client, info)) => {
                        self.client = Some(client);
                        self.active_info = Some(info.clone());
                        self.emit_state(PlcConnectionState::Connected(info));
                    }
                    Err(err) => {
                        self.drop_session_on_error(err);
                    }
                }
            }
            ConnCmd::TestConnection { port, baud, reply } => {
                let resolved_target = serial::resolve_port(&port).unwrap_or_else(|| port.clone());
                let same_active = self.active_info.as_ref().map_or(false, |info| {
                    serial::same_port(&info.port, &resolved_target) && info.baud == baud
                });

                let res = if same_active && self.client.is_some() {
                    let info_port = self.active_info.as_ref().unwrap().port.clone();
                    let start = Instant::now();
                    let r = {
                        let c = self.client.as_mut().unwrap();
                        (|| -> Result<FxProbeResult, FxError> {
                            c.handshake()?;
                            let model_id = c.read_model_id()?;
                            let status = c.read_status()?;
                            let latency_ms = start.elapsed().as_millis() as u32;
                            Ok(FxProbeResult {
                                port: info_port,
                                baud,
                                model_id_hex: serial::format_model_id_hex(&model_id),
                                model_id,
                                status,
                                latency_ms,
                            })
                        })()
                    };
                    match r {
                        Ok(probe) => {
                            self.update_status(probe.status);
                            Ok(probe)
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            if is_fatal_fx_error(&e) {
                                self.drop_session_on_error(msg.clone());
                            }
                            Err(msg)
                        }
                    }
                } else {
                    // If open on the same port at a different baud, temporarily release port
                    let conflict_same_port = self
                        .active_info
                        .as_ref()
                        .map_or(false, |info| serial::same_port(&info.port, &resolved_target));
                    if conflict_same_port {
                        self.client = None;
                    }
                    let probe_res = if resolved_target.trim().is_empty() {
                        Err("No serial port selected or detected".to_string())
                    } else {
                        serial::probe_fx_port(&resolved_target, baud, 180)
                    };
                    if conflict_same_port {
                        if let Some(cfg) = self.desired_config.clone() {
                            if let Ok((client, info)) = open_fx_session(&cfg) {
                                self.client = Some(client);
                                self.active_info = Some(info.clone());
                                self.emit_state(PlcConnectionState::Connected(info));
                            }
                        }
                    }
                    probe_res
                };
                let _ = reply.send(res);
            }
            ConnCmd::ReadProgram {
                max_bytes,
                fallback,
                reply,
            } => {
                let res = self.with_session(&fallback, |c, port, baud| {
                    let bytes = c.read_program_until_end(max_bytes.min(FX_MAX_PROGRAM_BYTES))?;
                    Ok((bytes, port.to_string(), baud))
                });
                let _ = reply.send(res);
            }
            ConnCmd::ReadStatus { fallback, reply } => {
                let res = self.with_session(&fallback, |c, _, _| c.read_status());
                if let Ok(st) = res {
                    self.update_status(st);
                }
                let _ = reply.send(res);
            }
            ConnCmd::RequestRun { fallback, reply } => {
                let res = self.with_session(&fallback, |c, port, _| {
                    let st = c.request_run()?;
                    Ok((st, port.to_string()))
                });
                if let Ok((st, _)) = res {
                    self.update_status(st);
                }
                let _ = reply.send(res);
            }
            ConnCmd::RequestStop { fallback, reply } => {
                let res = self.with_session(&fallback, |c, port, _| {
                    let st = c.request_stop()?;
                    Ok((st, port.to_string()))
                });
                if let Ok((st, _)) = res {
                    self.update_status(st);
                }
                let _ = reply.send(res);
            }
            ConnCmd::WriteProgramChecked {
                program_bytes,
                custom_header,
                force_stop,
                fallback,
                reply,
            } => {
                let mut final_status: Option<FxStatus> = None;
                let res = self.with_session(&fallback, |c, port, baud| {
                    let status = c.read_status()?;
                    if status != FxStatus::Stop {
                        if !force_stop {
                            final_status = Some(status);
                            return Ok(WriteProgramOutcome::NeedsStopConfirm(status.label()));
                        }
                        let stopped = c.request_stop()?;
                        if stopped != FxStatus::Stop {
                            final_status = Some(stopped);
                            return Err(FxError::InvalidProgram(format!(
                                "PLC did not enter STOP mode (still {})",
                                stopped.label()
                            )));
                        }
                    }

                    let report = c.write_program_checked_with_header(
                        &program_bytes,
                        custom_header.as_ref(),
                    )?;
                    thread::sleep(Duration::from_millis(150));
                    let run_res = c.request_run();
                    let remote_running = matches!(&run_res, Ok(FxStatus::Run));
                    let status_label = match &run_res {
                        Ok(st) => {
                            final_status = Some(*st);
                            st.label()
                        }
                        Err(e) => format!("RUN check failed ({})", e),
                    };
                    Ok(WriteProgramOutcome::Written {
                        bytes_written: report.bytes_written,
                        port: port.to_string(),
                        baud,
                        status_label,
                        remote_running,
                        warnings: report.warnings,
                    })
                });
                if let Some(st) = final_status {
                    self.update_status(st);
                }
                let _ = reply.send(res);
            }
            ConnCmd::ReadParamHeader { fallback, reply } => {
                let res = self.with_session(&fallback, |c, port, _| {
                    let hdr = c.read_parameter_header()?;
                    Ok((hdr, port.to_string()))
                });
                let _ = reply.send(res);
            }
            ConnCmd::WriteParamHeader {
                header,
                force_stop,
                fallback,
                reply,
            } => {
                let mut final_status: Option<FxStatus> = None;
                let res = self.with_session(&fallback, |c, port, _| {
                    let status = c.read_status()?;
                    let mut stopped_for_write = false;
                    if status != FxStatus::Stop {
                        if !force_stop {
                            final_status = Some(status);
                            return Ok(WriteParamOutcome::NeedsStopConfirm(status.label()));
                        }
                        let stopped = c.request_stop()?;
                        if stopped != FxStatus::Stop {
                            final_status = Some(stopped);
                            return Err(FxError::InvalidProgram(format!(
                                "PLC did not enter STOP mode (still {})",
                                stopped.label()
                            )));
                        }
                        stopped_for_write = true;
                    }

                    c.write_parameter_header_checked(&header)?;
                    thread::sleep(Duration::from_millis(150));
                    let (status_suffix, remote_running) = if stopped_for_write {
                        let run_res = c.request_run();
                        let running = matches!(&run_res, Ok(FxStatus::Run));
                        let suffix = match run_res {
                            Ok(st) => {
                                final_status = Some(st);
                                format!(" — Restored {}", st.label())
                            }
                            Err(e) => format!(" — RUN restore failed ({})", e),
                        };
                        (suffix, running)
                    } else {
                        final_status = Some(FxStatus::Stop);
                        (" — PLC remains in STOP".to_string(), false)
                    };
                    Ok(WriteParamOutcome::Written {
                        port: port.to_string(),
                        status_suffix,
                        remote_running,
                    })
                });
                if let Some(st) = final_status {
                    self.update_status(st);
                }
                let _ = reply.send(res);
            }
            ConnCmd::ReadRtc { fallback, reply } => {
                let res = self.with_session(&fallback, |c, port, _| {
                    let rtc = c.read_rtc()?;
                    Ok((rtc, port.to_string()))
                });
                let _ = reply.send(res);
            }
            ConnCmd::WriteRtc {
                rtc,
                fallback,
                reply,
            } => {
                let res = self.with_session(&fallback, |c, port, _| {
                    let readback = c.write_rtc_checked(&rtc)?;
                    Ok((readback, port.to_string()))
                });
                let _ = reply.send(res);
            }
        }
        true
    }
}

fn worker_main(cmd_rx: Receiver<ConnCmd>, evt_tx: Sender<PlcConnectionEvent>) {
    let mut st = WorkerState {
        client: None,
        active_info: None,
        desired_config: None,
        polling_enabled: false,
        poll_plan: DynamicPollPlan::default(),
        reconnect_attempt: 0,
        poll_count: 0,
        consecutive_poll_errors: 0,
        evt_tx,
    };

    loop {
        if st.polling_enabled && st.client.is_some() {
            match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(cmd) => {
                    if !st.handle_cmd(cmd) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    st.poll_once();
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else if st.client.is_none()
            && st
                .desired_config
                .as_ref()
                .map_or(false, |c| c.auto_reconnect)
        {
            match cmd_rx.recv_timeout(Duration::from_millis(1000)) {
                Ok(cmd) => {
                    if !st.handle_cmd(cmd) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(cfg) = st.desired_config.clone() {
                        match open_fx_session(&cfg) {
                            Ok((client, info)) => {
                                st.client = Some(client);
                                st.active_info = Some(info.clone());
                                st.reconnect_attempt = 0;
                                st.consecutive_poll_errors = 0;
                                st.emit_state(PlcConnectionState::Connected(info));
                            }
                            Err(err) => {
                                st.drop_session_on_error(err);
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => {
                    if !st.handle_cmd(cmd) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_state_helpers_and_config_defaults() {
        let cfg = PlcConnectionConfig::default();
        assert_eq!(cfg.baud, 38_400);
        assert!(cfg.port.is_empty());
        assert!(cfg.auto_reconnect);

        let disc = PlcConnectionState::Disconnected;
        assert!(!disc.is_connected());
        assert!(!disc.is_connecting_or_reconnecting());
        assert!(disc.connected_info().is_none());
        assert_eq!(disc.short_label(), "Disconnected");

        let conn_ing = PlcConnectionState::Connecting {
            port_hint: "Auto".to_string(),
            baud: 38_400,
        };
        assert!(!conn_ing.is_connected());
        assert!(conn_ing.is_connecting_or_reconnecting());
        assert_eq!(conn_ing.short_label(), "Connecting...");

        let reconn = PlcConnectionState::Reconnecting {
            port_hint: "/dev/ttyACM0".to_string(),
            baud: 38_400,
            attempt: 3,
            last_error: "timeout".to_string(),
        };
        assert!(reconn.is_connecting_or_reconnecting());
        assert_eq!(reconn.short_label(), "Reconnecting (#3)...");

        let info = PlcConnectionInfo {
            port: "/dev/ttyACM0".to_string(),
            baud: 38_400,
            model_id_hex: "62 66".to_string(),
            status: FxStatus::Run,
            latency_ms: 12,
        };
        let connected = PlcConnectionState::Connected(info.clone());
        assert!(connected.is_connected());
        assert!(!connected.is_connecting_or_reconnecting());
        assert_eq!(connected.connected_info(), Some(&info));
        assert_eq!(connected.short_label(), "Connected (RUN)");
    }

    #[test]
    fn manager_lifecycle_starts_lazy_and_shuts_down_cleanly() {
        let mut mgr = PlcConnectionManager::new();
        assert_eq!(mgr.state(), &PlcConnectionState::Disconnected);
        assert!(!mgr.is_connected());
        assert!(mgr.worker.is_none());
        assert!(mgr.poll_events().is_empty());

        mgr.disconnect();
        assert_eq!(mgr.state(), &PlcConnectionState::Disconnected);
        assert!(mgr.worker.is_none());

        // Drop shuts down cleanly with zero leaked threads
        drop(mgr);
    }

    #[test]
    fn dynamic_poll_plan_coalesces_d_and_m_ranges_without_spawning_worker() {
        let plan = DynamicPollPlan::from_devices([
            "D0", "D31", "D32", "D35", "D100", "D101", "D120", "D8000", "M0", "M63", "M64",
            "M71", "M72", "M200", "M512", "X0", "Y0",
        ]);
        // D32 and D35 gap = 3 <= 4 -> (32, 4)
        // D100, D101 -> (100, 2)
        // D120 -> (120, 1)
        assert_eq!(plan.extra_d_ranges, vec![(32, 4), (100, 2), (120, 1)]);
        // M64..M71 -> byte 8, M72 -> byte 9 (contiguous -> (8, 2)); M200 -> byte 25 -> (25, 1)
        assert_eq!(plan.extra_m_bytes, vec![(8, 2), (25, 1)]);

        let mut mgr = PlcConnectionManager::new();
        mgr.set_poll_plan(plan.clone());
        assert!(mgr.worker.is_none());
        assert_eq!(mgr.pending_poll_plan, plan);
    }
}
