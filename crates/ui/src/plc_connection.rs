//! Persistent background PLC Connection Manager for Mitsubishi FX1N / FX3U (`7E1`).
//!
//! Owns a single lazily-spawned worker thread that holds an open
//! `FxClient<SerialFxTransport>` session so Online Monitor, Read/Write Program,
//! RUN/STOP, PLC Parameter Header, and RTC operations all share one connection
//! with zero port-churn and immediate command wakeup.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use fxladder_core::{
    fx_force_bit_address, FxClient, FxDiagnostics, FxError, FxParameterHeader, FxPlcIdentity,
    FxProgramBackup, FxRtcDateTime, FxStatus, FxTransport, PlcStatusSnapshot, FX_MAX_PROGRAM_BYTES,
};

use crate::serial::{self, FxProbeResult, SerialFxTransport};
use crate::target::PlcTarget;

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
    pub identity: FxPlcIdentity,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    DownloadToPlc,
    UploadFromPlc,
}

#[derive(Debug, Clone)]
pub enum PlcConnectionEvent {
    StateChanged(PlcConnectionState),
    Telemetry {
        snapshot: PlcStatusSnapshot,
        port: String,
        status: FxStatus,
    },
    TransferProgress {
        direction: TransferDirection,
        stage: String,
        bytes_done: usize,
        bytes_total: usize,
        fraction: f32,
    },
    DownloadFinished(Result<WriteProgramOutcome, String>),
    UploadFinished(Result<(Vec<u8>, String, u32), String>),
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

/// Raw program bytes uploaded from the PLC for Verify / Compare inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReadResult {
    pub bytes: Vec<u8>,
    pub port: String,
    pub baud: u32,
}

/// Outcome of an asynchronous pre-write backup restore write to the PLC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreBackupOutcome {
    NeedsStopConfirm(String),
    Restored {
        bytes_written: usize,
        port: String,
        baud: u32,
        status_label: String,
        remote_running: bool,
        warnings: Vec<String>,
    },
}

/// Trim a raw PLC program snapshot (e.g. from [`FxProgramBackup`] or raw flash read)
/// to end cleanly at the first 16-bit aligned `END` (`0F 00`) instruction.
pub fn normalize_fx_backup_bytes(raw: &[u8]) -> Result<Vec<u8>, String> {
    if raw.is_empty() {
        return Err("PLC program backup is empty".to_string());
    }
    if raw.len() % 2 != 0 {
        return Err(format!(
            "PLC program backup length ({} bytes) must be even",
            raw.len()
        ));
    }
    let mut idx = 0usize;
    while idx + 1 < raw.len() {
        if raw[idx] == 0x0F && raw[idx + 1] == 0x00 {
            return Ok(raw[..idx + 2].to_vec());
        }
        idx += 2;
    }
    Err(
        "PLC program snapshot does not contain an END (0F 00) instruction; cannot safely restore or compare incomplete bytes"
            .to_string(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicPollPlan {
    pub extra_d_ranges: Vec<(u16, u8)>,
    pub extra_m_bytes: Vec<(u16, u8)>,
    pub poll_m_base: bool,
    pub poll_timers: bool,
    pub timer_val_count: u8,
    pub poll_counters: bool,
    pub poll_d_base: bool,
    pub poll_special_comm: bool,
}

impl Default for DynamicPollPlan {
    fn default() -> Self {
        Self {
            extra_d_ranges: Vec::new(),
            extra_m_bytes: Vec::new(),
            poll_m_base: true,
            poll_timers: true,
            timer_val_count: 16,
            poll_counters: true,
            poll_d_base: true,
            poll_special_comm: true,
        }
    }
}

impl DynamicPollPlan {
    /// Build a compact polling plan from referenced program/watch devices and active UI views.
    ///
    /// - Polls base `M0..M63`, `T0..T15`, `C0..C15`, `D0..D31` only when referenced or when `io_monitor_visible` is true.
    /// - Polls special comm registers `D8120..D8130` only when referenced or when `sys_panel_visible` is true.
    /// - Collects unique `D32..=D7999` registers and coalesces gaps of `<= 4` words into chunks of at most 16 words.
    /// - Collects unique `M64..=M511` byte offsets (`8..=63`) and merges contiguous bytes into chunks of at most 32 bytes.
    pub fn from_devices_with_views<'a>(
        devices: impl IntoIterator<Item = &'a str>,
        io_monitor_visible: bool,
        sys_panel_visible: bool,
    ) -> Self {
        let mut d_nums = BTreeSet::<u16>::new();
        let mut m_bytes = BTreeSet::<u16>::new();
        let mut poll_m_base = io_monitor_visible;
        let mut poll_timers = io_monitor_visible;
        let mut timer_val_count: u8 = if io_monitor_visible { 16 } else { 0 };
        let mut poll_counters = io_monitor_visible;
        let mut poll_d_base = io_monitor_visible;
        let mut poll_special_comm = sys_panel_visible;

        for raw in devices {
            let upper = raw.trim().to_ascii_uppercase();
            if let Some(rest) = upper.strip_prefix('D') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u16>() {
                        if n <= 31 {
                            poll_d_base = true;
                        } else if (32..=7999).contains(&n) {
                            d_nums.insert(n);
                        } else if (8120..=8130).contains(&n) {
                            poll_special_comm = true;
                        }
                    }
                }
            } else if let Some(rest) = upper.strip_prefix('M') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u16>() {
                        if n <= 63 {
                            poll_m_base = true;
                        } else if (64..=511).contains(&n) {
                            m_bytes.insert(n / 8);
                        }
                    }
                }
            } else if let Some(rest) = upper.strip_prefix('T') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u16>() {
                        if n <= 15 {
                            poll_timers = true;
                            timer_val_count = timer_val_count.max((n + 1) as u8);
                        }
                    }
                }
            } else if let Some(rest) = upper.strip_prefix('C') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<u16>() {
                        if n <= 15 {
                            poll_counters = true;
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
            poll_m_base,
            poll_timers,
            timer_val_count,
            poll_counters,
            poll_d_base,
            poll_special_comm,
        }
    }

    /// Build a compact polling plan from referenced devices with panel views disabled.
    pub fn from_devices<'a>(devices: impl IntoIterator<Item = &'a str>) -> Self {
        Self::from_devices_with_views(devices, false, false)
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
    ReadProgramAsync {
        max_bytes: usize,
        fallback: PlcConnectionConfig,
    },
    VerifyReadAsync {
        max_bytes: usize,
        fallback: PlcConnectionConfig,
    },
    RestoreBackupAsync {
        program_bytes: Vec<u8>,
        force_stop: bool,
        fallback: PlcConnectionConfig,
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
    WriteProgramAsync {
        program_bytes: Vec<u8>,
        custom_header: Option<FxParameterHeader>,
        force_stop: bool,
        fallback: PlcConnectionConfig,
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
    backup_rx: Receiver<FxProgramBackup>,
    verify_rx: Receiver<Result<VerifyReadResult, String>>,
    verify_progress_rx: Receiver<(String, f32)>,
    restore_rx: Receiver<Result<RestoreBackupOutcome, String>>,
    restore_progress_rx: Receiver<(String, f32)>,
    join: Option<JoinHandle<()>>,
}

/// Persistent FX1N / FX3U connection manager.
///
/// Spawns its worker thread lazily on first `connect()` or command so headless
/// unit tests creating `CanvasApp::default()` never spawn threads or touch serial ports.
pub struct PlcConnectionManager {
    state: PlcConnectionState,
    worker: Option<WorkerHandle>,
    pending_poll_plan: DynamicPollPlan,
    last_config: PlcConnectionConfig,
    last_backup: Option<FxProgramBackup>,
    verify_in_progress: bool,
    verify_progress: Option<(String, f32)>,
    restore_in_progress: bool,
    restore_progress: Option<(String, f32)>,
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
            last_config: PlcConnectionConfig::default(),
            last_backup: None,
            verify_in_progress: false,
            verify_progress: None,
            restore_in_progress: false,
            restore_progress: None,
        }
    }

    pub fn state(&self) -> &PlcConnectionState {
        &self.state
    }

    pub fn is_connected(&self) -> bool {
        self.state.is_connected()
    }

    /// Most recent pre-write PLC program backup captured automatically before a checked write.
    pub fn last_backup(&self) -> Option<&FxProgramBackup> {
        self.last_backup.as_ref()
    }

    /// Returns `true` if a pre-write PLC program backup is cached in memory.
    pub fn has_backup(&self) -> bool {
        self.last_backup.is_some()
    }

    /// Replace or clear the cached pre-write PLC program backup.
    pub fn set_last_backup(&mut self, backup: Option<FxProgramBackup>) {
        self.last_backup = backup;
    }

    /// Clear the cached pre-write PLC program backup.
    pub fn clear_last_backup(&mut self) {
        self.last_backup = None;
    }

    /// Returns `true` while an asynchronous Verify / Compare read is in flight.
    pub fn is_verify_in_progress(&self) -> bool {
        self.verify_in_progress
    }

    /// Latest stage text and progress fraction (`0.0..=1.0`) for an active Verify read.
    pub fn verify_progress(&self) -> Option<(&str, f32)> {
        self.verify_progress
            .as_ref()
            .map(|(stage, frac)| (stage.as_str(), *frac))
    }

    /// Returns `true` while an asynchronous Restore Last Backup write is in flight.
    pub fn is_restore_in_progress(&self) -> bool {
        self.restore_in_progress
    }

    /// Latest stage text and progress fraction (`0.0..=1.0`) for an active Restore Backup write.
    pub fn restore_progress(&self) -> Option<(&str, f32)> {
        self.restore_progress
            .as_ref()
            .map(|(stage, frac)| (stage.as_str(), *frac))
    }

    fn drain_internal_channels(&mut self) {
        if let Some(ref w) = self.worker {
            while let Ok(backup) = w.backup_rx.try_recv() {
                self.last_backup = Some(backup);
            }
            while let Ok(prog) = w.verify_progress_rx.try_recv() {
                if self.verify_in_progress {
                    self.verify_progress = Some(prog);
                }
            }
            while let Ok(prog) = w.restore_progress_rx.try_recv() {
                if self.restore_in_progress {
                    self.restore_progress = Some(prog);
                }
            }
        }
    }

    fn ensure_worker(&mut self) -> &Sender<ConnCmd> {
        if self.worker.is_none() {
            let (cmd_tx, cmd_rx) = mpsc::channel::<ConnCmd>();
            let (evt_tx, evt_rx) = mpsc::channel::<PlcConnectionEvent>();
            let (backup_tx, backup_rx) = mpsc::channel::<FxProgramBackup>();
            let (verify_tx, verify_rx) = mpsc::channel::<Result<VerifyReadResult, String>>();
            let (verify_progress_tx, verify_progress_rx) = mpsc::channel::<(String, f32)>();
            let (restore_tx, restore_rx) = mpsc::channel::<Result<RestoreBackupOutcome, String>>();
            let (restore_progress_tx, restore_progress_rx) = mpsc::channel::<(String, f32)>();
            let join = thread::spawn(move || {
                worker_main(
                    cmd_rx,
                    evt_tx,
                    backup_tx,
                    verify_tx,
                    verify_progress_tx,
                    restore_tx,
                    restore_progress_tx,
                )
            });
            if self.pending_poll_plan != DynamicPollPlan::default() {
                let _ = cmd_tx.send(ConnCmd::SetPollPlan(self.pending_poll_plan.clone()));
            }
            self.worker = Some(WorkerHandle {
                cmd_tx,
                evt_rx,
                backup_rx,
                verify_rx,
                verify_progress_rx,
                restore_rx,
                restore_progress_rx,
                join: Some(join),
            });
        }
        &self.worker.as_ref().unwrap().cmd_tx
    }

    pub fn connect(&mut self, cfg: PlcConnectionConfig) {
        self.last_config = cfg.clone();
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
        self.drain_internal_channels();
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

    pub fn start_read_program_async(
        &mut self,
        max_bytes: usize,
        fallback: PlcConnectionConfig,
    ) -> Result<(), String> {
        self.last_config = fallback.clone();
        let tx = self.ensure_worker();
        tx.send(ConnCmd::ReadProgramAsync {
            max_bytes,
            fallback,
        })
        .map_err(|_| "Connection worker stopped".to_string())
    }

    /// Trigger a non-blocking PLC program read for Verify / Compare without overwriting
    /// the active editor document. Poll completion via [`Self::poll_verify_result`].
    pub fn request_verify_read(&mut self, target: PlcTarget) -> Result<(), String> {
        let fallback = self.last_config.clone();
        self.request_verify_read_with_config(target, fallback)
    }

    /// Like [`Self::request_verify_read`], supplying an explicit fallback [`PlcConnectionConfig`].
    pub fn request_verify_read_with_config(
        &mut self,
        target: PlcTarget,
        fallback: PlcConnectionConfig,
    ) -> Result<(), String> {
        if self.verify_in_progress {
            return Ok(());
        }
        self.last_config = fallback.clone();
        self.verify_in_progress = true;
        self.verify_progress = Some(("Reading PLC program for verify...".to_string(), 0.05));
        let tx = self.ensure_worker();
        if tx
            .send(ConnCmd::VerifyReadAsync {
                max_bytes: target.max_program_bytes(),
                fallback,
            })
            .is_err()
        {
            self.verify_in_progress = false;
            self.verify_progress = None;
            return Err("Connection worker stopped".to_string());
        }
        Ok(())
    }

    /// Non-blocking poll for completion of [`Self::request_verify_read`].
    pub fn poll_verify_result(&mut self) -> Option<Result<VerifyReadResult, String>> {
        self.drain_internal_channels();
        let mut latest = None;
        if let Some(ref w) = self.worker {
            while let Ok(res) = w.verify_rx.try_recv() {
                latest = Some(res);
            }
        }
        if latest.is_some() {
            self.verify_in_progress = false;
            self.verify_progress = None;
        }
        latest
    }

    /// Trigger a non-blocking restore of a previously captured [`FxProgramBackup`] back to the PLC
    /// (stopping the PLC if running, writing & readback-verifying, then restoring RUN).
    /// Poll completion via [`Self::poll_restore_result`].
    pub fn request_restore_backup(&mut self, backup: FxProgramBackup) -> Result<(), String> {
        let fallback = self.last_config.clone();
        self.request_restore_backup_checked(backup, true, fallback)
    }

    /// Like [`Self::request_restore_backup`], allowing explicit control over `force_stop`
    /// and fallback [`PlcConnectionConfig`].
    pub fn request_restore_backup_checked(
        &mut self,
        backup: FxProgramBackup,
        force_stop: bool,
        fallback: PlcConnectionConfig,
    ) -> Result<(), String> {
        if self.restore_in_progress {
            return Err("A backup restore transfer is already in progress".to_string());
        }
        let program_bytes = normalize_fx_backup_bytes(&backup.bytes)?;
        self.last_config = fallback.clone();
        self.restore_in_progress = true;
        self.restore_progress = Some(("Preparing backup restore...".to_string(), 0.03));
        let tx = self.ensure_worker();
        if tx
            .send(ConnCmd::RestoreBackupAsync {
                program_bytes,
                force_stop,
                fallback,
            })
            .is_err()
        {
            self.restore_in_progress = false;
            self.restore_progress = None;
            return Err("Connection worker stopped".to_string());
        }
        Ok(())
    }

    /// Non-blocking poll for completion of [`Self::request_restore_backup`].
    pub fn poll_restore_result(&mut self) -> Option<Result<RestoreBackupOutcome, String>> {
        self.drain_internal_channels();
        let mut latest = None;
        if let Some(ref w) = self.worker {
            while let Ok(res) = w.restore_rx.try_recv() {
                latest = Some(res);
            }
        }
        if latest.is_some() {
            self.restore_in_progress = false;
            self.restore_progress = None;
        }
        latest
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
        self.last_config = fallback.clone();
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
        let res = rx
            .recv()
            .map_err(|_| "Connection worker closed before replying".to_string())?;
        self.drain_internal_channels();
        res
    }

    pub fn start_write_program_async(
        &mut self,
        program_bytes: Vec<u8>,
        custom_header: Option<FxParameterHeader>,
        force_stop: bool,
        fallback: PlcConnectionConfig,
    ) -> Result<(), String> {
        self.last_config = fallback.clone();
        let tx = self.ensure_worker();
        tx.send(ConnCmd::WriteProgramAsync {
            program_bytes,
            custom_header,
            force_stop,
            fallback,
        })
        .map_err(|_| "Connection worker stopped".to_string())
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

const HW_RUN_SWITCH_STOP_ERROR: &str = "PLC remained in RUN mode (hardware RUN/STOP switch detected). Please flip the physical RUN/STOP switch on the PLC board to STOP and retry.";

fn stop_plc_for_write(
    client: &mut FxClient<impl FxTransport>,
    final_status: &mut Option<FxStatus>,
) -> Result<(), FxError> {
    let stopped = match client.request_stop() {
        Ok(st) => st,
        Err(FxError::Nak) => {
            *final_status = Some(FxStatus::Run);
            return Err(FxError::InvalidProgram(
                HW_RUN_SWITCH_STOP_ERROR.to_string(),
            ));
        }
        Err(e) => return Err(e),
    };
    if stopped == FxStatus::Run {
        *final_status = Some(FxStatus::Run);
        return Err(FxError::InvalidProgram(
            HW_RUN_SWITCH_STOP_ERROR.to_string(),
        ));
    }
    if stopped != FxStatus::Stop {
        *final_status = Some(stopped);
        return Err(FxError::InvalidProgram(format!(
            "PLC did not enter STOP mode (still {})",
            stopped.label()
        )));
    }
    Ok(())
}

fn clean_write_error(msg: String) -> String {
    if msg.ends_with(HW_RUN_SWITCH_STOP_ERROR) {
        HW_RUN_SWITCH_STOP_ERROR.to_string()
    } else {
        msg
    }
}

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

    let baud = cfg.baud;
    let timeout_ms = if baud <= 19_200 { 350 } else { 180 };
    let sp = serial::open_fx_7e1(&port, baud, timeout_ms)
        .map_err(|e| format!("Failed to open {} @ {} 7E1: {}", port, baud, e))?;
    let mut transport = SerialFxTransport::new(sp);
    transport.drain();
    let mut probe_client = FxClient::with_max_empty_reads(transport, 3);

    let start = Instant::now();
    probe_client
        .handshake()
        .map_err(|e| format!("FX handshake failed on {} @ {}: {}", port, baud, e))?;

    let mut client = FxClient::new(probe_client.into_inner());
    let model_id = client
        .read_model_id()
        .map_err(|e| format!("Model ID read failed on {} @ {}: {}", port, baud, e))?;
    let status = client
        .read_status()
        .map_err(|e| format!("Status read failed on {} @ {}: {}", port, baud, e))?;
    let identity = client.read_plc_identity(&model_id);
    client.set_fast_reads(true);
    let latency_ms = start.elapsed().as_millis() as u32;

    let info = PlcConnectionInfo {
        port,
        baud,
        model_id_hex: serial::format_model_id_hex(&model_id),
        identity,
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
    cached_markers: [u8; 8],
    cached_timer_contacts: u16,
    cached_timer_vals: [u16; 16],
    cached_counter_contacts: u16,
    cached_counter_vals: [u16; 16],
    cached_data_regs: [i16; 32],
    cached_special_comm: [u16; 11],
    cached_extra_words: BTreeMap<String, i32>,
    cached_extra_bits: BTreeMap<String, bool>,
    evt_tx: Sender<PlcConnectionEvent>,
    backup_tx: Sender<FxProgramBackup>,
    verify_tx: Sender<Result<VerifyReadResult, String>>,
    verify_progress_tx: Sender<(String, f32)>,
    restore_tx: Sender<Result<RestoreBackupOutcome, String>>,
    restore_progress_tx: Sender<(String, f32)>,
}

impl WorkerState {
    fn reset_poll_caches(&mut self) {
        self.poll_count = 0;
        self.cached_markers = [0u8; 8];
        self.cached_timer_contacts = 0;
        self.cached_timer_vals = [0u16; 16];
        self.cached_counter_contacts = 0;
        self.cached_counter_vals = [0u16; 16];
        self.cached_data_regs = [0i16; 32];
        self.cached_special_comm = [0u16; 11];
        self.cached_extra_words.clear();
        self.cached_extra_bits.clear();
    }

    fn emit_state(&self, st: PlcConnectionState) {
        let _ = self.evt_tx.send(PlcConnectionEvent::StateChanged(st));
    }

    fn drop_session_on_error(&mut self, err_msg: String) {
        self.client = None;
        self.active_info = None;
        self.consecutive_poll_errors = 0;
        self.reset_poll_caches();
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
                    if let Some(ref mut d) = self.desired_config {
                        d.baud = info.baud;
                        self.client = Some(temp_client);
                        self.active_info = Some(info.clone());
                        self.reconnect_attempt = 0;
                        self.reset_poll_caches();
                        self.emit_state(PlcConnectionState::Connected(info));
                    }
                    Ok(v)
                }
                Err(e) => Err(e.to_string()),
            }
        }
    }

    fn poll_once(&mut self) {
        if self.client.is_none() {
            return;
        }
        let port = self
            .active_info
            .as_ref()
            .map(|i| i.port.clone())
            .unwrap_or_default();
        let slow_baud = self
            .active_info
            .as_ref()
            .map_or(false, |i| i.baud <= 19_200);
        #[derive(Clone, Copy)]
        enum HeavyPollTask {
            TimerVals(usize),
            CounterVals,
            DataRegs,
            SpecialComm,
        }

        let poll_count = self.poll_count;
        let poll_plan = &self.poll_plan;
        let client = self.client.as_mut().unwrap();
        let cached_markers = &mut self.cached_markers;
        let cached_timer_contacts = &mut self.cached_timer_contacts;
        let cached_timer_vals = &mut self.cached_timer_vals;
        let cached_counter_contacts = &mut self.cached_counter_contacts;
        let cached_counter_vals = &mut self.cached_counter_vals;
        let cached_data_regs = &mut self.cached_data_regs;
        let cached_special_comm = &mut self.cached_special_comm;
        let cached_extra_words = &mut self.cached_extra_words;
        let cached_extra_bits = &mut self.cached_extra_bits;

        let poll_res = (|| -> Result<(PlcStatusSnapshot, FxStatus), FxError> {
            let (status, special) = client.read_status_and_special()?;
            let inputs = client.poll_inputs()?;
            let outputs = client.poll_outputs()?;

            if poll_plan.poll_m_base {
                if let Ok(m) = client.poll_markers() {
                    *cached_markers = m;
                }
            }
            if poll_plan.poll_timers {
                if let Ok(v) = client.poll_timer_contacts() {
                    *cached_timer_contacts = v;
                }
            }
            if poll_plan.poll_counters {
                if let Ok(v) = client.poll_counter_contacts() {
                    *cached_counter_contacts = v;
                }
            }

            let mut heavy_tasks = Vec::with_capacity(4);
            if poll_plan.poll_timers && poll_plan.timer_val_count > 0 {
                heavy_tasks.push(HeavyPollTask::TimerVals(usize::from(
                    poll_plan.timer_val_count,
                )));
            }
            if poll_plan.poll_counters {
                heavy_tasks.push(HeavyPollTask::CounterVals);
            }
            if poll_plan.poll_d_base {
                heavy_tasks.push(HeavyPollTask::DataRegs);
            }
            if poll_plan.poll_special_comm {
                heavy_tasks.push(HeavyPollTask::SpecialComm);
            }

            let mut run_heavy = |task: HeavyPollTask| match task {
                HeavyPollTask::TimerVals(n) => {
                    if let Ok(v) = client.poll_timer_values_count(n) {
                        *cached_timer_vals = v;
                    }
                }
                HeavyPollTask::CounterVals => {
                    if let Ok(v) = client.poll_counter_values() {
                        *cached_counter_vals = v;
                    }
                }
                HeavyPollTask::DataRegs => {
                    if let Ok(v) = client.poll_data_registers() {
                        *cached_data_regs = v;
                    }
                }
                HeavyPollTask::SpecialComm => {
                    if let Ok(v) = client.poll_special_comm_registers() {
                        *cached_special_comm = v;
                    }
                }
            };

            if !slow_baud || poll_count == 0 {
                for task in heavy_tasks {
                    run_heavy(task);
                }
            } else if poll_count % 2 == 0 && !heavy_tasks.is_empty() {
                let idx = ((poll_count / 2) as usize) % heavy_tasks.len();
                run_heavy(heavy_tasks[idx]);
            }

            let markers = *cached_markers;
            let timer_contacts = *cached_timer_contacts;
            let timer_vals = *cached_timer_vals;
            let counter_contacts = *cached_counter_contacts;
            let counter_vals = *cached_counter_vals;
            let data_regs = *cached_data_regs;
            let special_comm = *cached_special_comm;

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
            if !slow_baud || poll_count % 2 == 0 {
                for &(start_d, count) in &poll_plan.extra_d_ranges {
                    if let Ok(vals) = client.poll_data_register_range(start_d, count) {
                        for (i, v) in vals.into_iter().enumerate() {
                            cached_extra_words
                                .insert(format!("D{}", start_d + i as u16), i32::from(v));
                        }
                    }
                }
                for &(start_byte, byte_count) in &poll_plan.extra_m_bytes {
                    if let Ok(bytes) = client.poll_marker_range(start_byte, byte_count) {
                        for (idx, byte) in bytes.into_iter().enumerate() {
                            for bit in 0..8u16 {
                                let m_num = (start_byte + idx as u16) * 8 + bit;
                                cached_extra_bits
                                    .insert(format!("M{}", m_num), ((byte >> bit) & 1) != 0);
                            }
                        }
                    }
                }
            }
            snap.extra_words = cached_extra_words.clone();
            snap.extra_bits = cached_extra_bits.clone();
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
                self.reset_poll_caches();
                self.emit_state(PlcConnectionState::Disconnected);
            }
            ConnCmd::SetPolling(enabled) => {
                self.polling_enabled = enabled;
                self.consecutive_poll_errors = 0;
            }
            ConnCmd::SetPollPlan(plan) => {
                if self.poll_plan.extra_d_ranges != plan.extra_d_ranges {
                    self.cached_extra_words.clear();
                }
                if self.poll_plan.extra_m_bytes != plan.extra_m_bytes {
                    self.cached_extra_bits.clear();
                }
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
                self.reset_poll_caches();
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
                        if let Some(ref mut d) = self.desired_config {
                            d.baud = info.baud;
                        }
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
                            let identity = c.read_plc_identity(&model_id);
                            let latency_ms = start.elapsed().as_millis() as u32;
                            Ok(FxProbeResult {
                                port: info_port,
                                baud,
                                model_id_hex: serial::format_model_id_hex(&model_id),
                                model_id,
                                identity,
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
            ConnCmd::ReadProgramAsync {
                max_bytes,
                fallback,
            } => {
                let ev_tx = self.evt_tx.clone();
                let _ = ev_tx.send(PlcConnectionEvent::TransferProgress {
                    direction: TransferDirection::UploadFromPlc,
                    stage: "Connecting to PLC...".to_string(),
                    bytes_done: 0,
                    bytes_total: 0,
                    fraction: 0.03,
                });
                let res = self.with_session(&fallback, |c, port, baud| {
                    let bytes = c.read_program_until_end_with_progress(
                        max_bytes.min(FX_MAX_PROGRAM_BYTES),
                        |p| {
                            let _ = ev_tx.send(PlcConnectionEvent::TransferProgress {
                                direction: TransferDirection::UploadFromPlc,
                                stage: p.stage,
                                bytes_done: p.bytes_done,
                                bytes_total: p.bytes_total,
                                fraction: p.fraction,
                            });
                        },
                    )?;
                    Ok((bytes, port.to_string(), baud))
                });
                let _ = self.evt_tx.send(PlcConnectionEvent::UploadFinished(res));
            }
            ConnCmd::VerifyReadAsync {
                max_bytes,
                fallback,
            } => {
                let prog_tx = self.verify_progress_tx.clone();
                let _ = prog_tx.send(("Connecting to PLC...".to_string(), 0.05));
                let res = self.with_session(&fallback, |c, port, baud| {
                    let bytes = c.read_program_until_end_with_progress(
                        max_bytes.min(FX_MAX_PROGRAM_BYTES),
                        |p| {
                            let _ = prog_tx.send((p.stage, p.fraction.clamp(0.0, 1.0)));
                        },
                    )?;
                    Ok(VerifyReadResult {
                        bytes,
                        port: port.to_string(),
                        baud,
                    })
                });
                let _ = self.verify_tx.send(res);
            }
            ConnCmd::RestoreBackupAsync {
                program_bytes,
                force_stop,
                fallback,
            } => {
                let prog_tx = self.restore_progress_tx.clone();
                let _ = prog_tx.send(("Checking PLC RUN/STOP status...".to_string(), 0.05));
                let mut final_status: Option<FxStatus> = None;
                let res = self
                    .with_session(&fallback, |c, port, baud| {
                        let status = c.read_status()?;
                        if status != FxStatus::Stop {
                            if !force_stop {
                                final_status = Some(status);
                                return Ok(RestoreBackupOutcome::NeedsStopConfirm(status.label()));
                            }
                            let _ = prog_tx.send(("Stopping PLC...".to_string(), 0.10));
                            stop_plc_for_write(c, &mut final_status)?;
                        }

                        let report = c.write_program_checked_with_progress(
                            &program_bytes,
                            None,
                            |p| {
                                let _ = prog_tx.send((
                                    format!("Restoring backup: {}", p.stage),
                                    p.fraction.clamp(0.0, 0.96),
                                ));
                            },
                        )?;
                        let _ = prog_tx.send(("Starting PLC RUN...".to_string(), 0.98));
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
                        let _ = prog_tx.send(("Restore complete".to_string(), 1.0));
                        Ok(RestoreBackupOutcome::Restored {
                            bytes_written: report.bytes_written,
                            port: port.to_string(),
                            baud,
                            status_label,
                            remote_running,
                            warnings: report.warnings,
                        })
                    })
                    .map_err(clean_write_error);
                if let Some(st) = final_status {
                    self.update_status(st);
                }
                let _ = self.restore_tx.send(res);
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
                let mut captured_backup: Option<FxProgramBackup> = None;
                let res = self
                    .with_session(&fallback, |c, port, baud| {
                        let status = c.read_status()?;
                        if status != FxStatus::Stop {
                            if !force_stop {
                                final_status = Some(status);
                                return Ok(WriteProgramOutcome::NeedsStopConfirm(status.label()));
                            }
                            stop_plc_for_write(c, &mut final_status)?;
                        }

                        let report = c.write_program_checked_with_header(
                            &program_bytes,
                            custom_header.as_ref(),
                        )?;
                        captured_backup = report.backup;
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
                    })
                    .map_err(clean_write_error);
                if let Some(backup) = captured_backup {
                    let _ = self.backup_tx.send(backup);
                }
                if let Some(st) = final_status {
                    self.update_status(st);
                }
                let _ = reply.send(res);
            }
            ConnCmd::WriteProgramAsync {
                program_bytes,
                custom_header,
                force_stop,
                fallback,
            } => {
                let ev_tx = self.evt_tx.clone();
                let total_len = program_bytes.len();
                let _ = ev_tx.send(PlcConnectionEvent::TransferProgress {
                    direction: TransferDirection::DownloadToPlc,
                    stage: "Checking PLC RUN/STOP status...".to_string(),
                    bytes_done: 0,
                    bytes_total: total_len,
                    fraction: 0.03,
                });
                let mut final_status: Option<FxStatus> = None;
                let mut captured_backup: Option<FxProgramBackup> = None;
                let res = self
                    .with_session(&fallback, |c, port, baud| {
                        let status = c.read_status()?;
                        if status != FxStatus::Stop {
                            if !force_stop {
                                final_status = Some(status);
                                return Ok(WriteProgramOutcome::NeedsStopConfirm(status.label()));
                            }
                            let _ = ev_tx.send(PlcConnectionEvent::TransferProgress {
                                direction: TransferDirection::DownloadToPlc,
                                stage: "Stopping PLC...".to_string(),
                                bytes_done: 0,
                                bytes_total: total_len,
                                fraction: 0.06,
                            });
                            stop_plc_for_write(c, &mut final_status)?;
                        }

                        let report = c.write_program_checked_with_progress(
                            &program_bytes,
                            custom_header.as_ref(),
                            |p| {
                                let _ = ev_tx.send(PlcConnectionEvent::TransferProgress {
                                    direction: TransferDirection::DownloadToPlc,
                                    stage: p.stage,
                                    bytes_done: p.bytes_done,
                                    bytes_total: p.bytes_total,
                                    fraction: p.fraction,
                                });
                            },
                        )?;
                        captured_backup = report.backup;
                        let _ = ev_tx.send(PlcConnectionEvent::TransferProgress {
                            direction: TransferDirection::DownloadToPlc,
                            stage: "Starting PLC RUN...".to_string(),
                            bytes_done: total_len,
                            bytes_total: total_len,
                            fraction: 0.98,
                        });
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
                        let _ = ev_tx.send(PlcConnectionEvent::TransferProgress {
                            direction: TransferDirection::DownloadToPlc,
                            stage: "Complete".to_string(),
                            bytes_done: total_len,
                            bytes_total: total_len,
                            fraction: 1.0,
                        });
                        Ok(WriteProgramOutcome::Written {
                            bytes_written: report.bytes_written,
                            port: port.to_string(),
                            baud,
                            status_label,
                            remote_running,
                            warnings: report.warnings,
                        })
                    })
                    .map_err(clean_write_error);
                if let Some(backup) = captured_backup {
                    let _ = self.backup_tx.send(backup);
                }
                if let Some(st) = final_status {
                    self.update_status(st);
                }
                let _ = self.evt_tx.send(PlcConnectionEvent::DownloadFinished(res));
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
                let res = self
                    .with_session(&fallback, |c, port, _| {
                        let status = c.read_status()?;
                        let mut stopped_for_write = false;
                        if status != FxStatus::Stop {
                            if !force_stop {
                                final_status = Some(status);
                                return Ok(WriteParamOutcome::NeedsStopConfirm(status.label()));
                            }
                            stop_plc_for_write(c, &mut final_status)?;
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
                    })
                    .map_err(clean_write_error);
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

fn worker_main(
    cmd_rx: Receiver<ConnCmd>,
    evt_tx: Sender<PlcConnectionEvent>,
    backup_tx: Sender<FxProgramBackup>,
    verify_tx: Sender<Result<VerifyReadResult, String>>,
    verify_progress_tx: Sender<(String, f32)>,
    restore_tx: Sender<Result<RestoreBackupOutcome, String>>,
    restore_progress_tx: Sender<(String, f32)>,
) {
    let mut st = WorkerState {
        client: None,
        active_info: None,
        desired_config: None,
        polling_enabled: false,
        poll_plan: DynamicPollPlan::default(),
        reconnect_attempt: 0,
        poll_count: 0,
        consecutive_poll_errors: 0,
        cached_markers: [0u8; 8],
        cached_timer_contacts: 0,
        cached_timer_vals: [0u16; 16],
        cached_counter_contacts: 0,
        cached_counter_vals: [0u16; 16],
        cached_data_regs: [0i16; 32],
        cached_special_comm: [0u16; 11],
        cached_extra_words: BTreeMap::new(),
        cached_extra_bits: BTreeMap::new(),
        evt_tx,
        backup_tx,
        verify_tx,
        verify_progress_tx,
        restore_tx,
        restore_progress_tx,
    };

    loop {
        if st.polling_enabled && st.client.is_some() {
            let slow_baud = st.active_info.as_ref().map_or(false, |i| i.baud <= 19_200);
            let poll_wait = if slow_baud {
                Duration::from_millis(15)
            } else {
                Duration::from_millis(25)
            };
            match cmd_rx.recv_timeout(poll_wait) {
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
                                if let Some(ref mut d) = st.desired_config {
                                    d.baud = info.baud;
                                }
                                st.client = Some(client);
                                st.active_info = Some(info.clone());
                                st.reconnect_attempt = 0;
                                st.consecutive_poll_errors = 0;
                                st.reset_poll_caches();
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
            identity: FxPlcIdentity::from_model_bytes(&[0x62, 0x66]),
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
        let def = DynamicPollPlan::default();
        assert!(def.extra_d_ranges.is_empty());
        assert!(def.extra_m_bytes.is_empty());
        assert!(def.poll_m_base);
        assert!(def.poll_timers);
        assert_eq!(def.timer_val_count, 16);
        assert!(def.poll_counters);
        assert!(def.poll_d_base);
        assert!(def.poll_special_comm);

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
        assert!(plan.poll_m_base);
        assert!(plan.poll_d_base);
        assert!(!plan.poll_timers);
        assert_eq!(plan.timer_val_count, 0);
        assert!(!plan.poll_counters);
        assert!(!plan.poll_special_comm);

        // Minimal X/Y-only program skips all optional base polls when panels are closed
        let minimal = DynamicPollPlan::from_devices(["X0", "Y0"]);
        assert!(!minimal.poll_m_base);
        assert!(!minimal.poll_timers);
        assert_eq!(minimal.timer_val_count, 0);
        assert!(!minimal.poll_counters);
        assert!(!minimal.poll_d_base);
        assert!(!minimal.poll_special_comm);

        // Program referencing T0, T4, C2, D8120 activates only those slices
        let selective = DynamicPollPlan::from_devices_with_views(
            ["X0", "T0", "T4", "C2", "D8120"],
            false,
            false,
        );
        assert!(!selective.poll_m_base);
        assert!(!selective.poll_d_base);
        assert!(selective.poll_timers);
        assert_eq!(selective.timer_val_count, 5);
        assert!(selective.poll_counters);
        assert!(selective.poll_special_comm);

        // View flags toggle base I/O Monitor and Sys Panel polling
        let io_view = DynamicPollPlan::from_devices_with_views(["X0", "Y0"], true, false);
        assert!(io_view.poll_m_base);
        assert!(io_view.poll_timers);
        assert_eq!(io_view.timer_val_count, 16);
        assert!(io_view.poll_counters);
        assert!(io_view.poll_d_base);
        assert!(!io_view.poll_special_comm);

        let sys_view = DynamicPollPlan::from_devices_with_views(["X0", "Y0"], false, true);
        assert!(!sys_view.poll_m_base);
        assert!(!sys_view.poll_timers);
        assert_eq!(sys_view.timer_val_count, 0);
        assert!(!sys_view.poll_counters);
        assert!(!sys_view.poll_d_base);
        assert!(sys_view.poll_special_comm);

        let mut mgr = PlcConnectionManager::new();
        mgr.set_poll_plan(plan.clone());
        assert!(mgr.worker.is_none());
        assert_eq!(mgr.pending_poll_plan, plan);
    }

    #[test]
    fn stop_plc_for_write_detects_hardware_run_switch_on_nak_or_persistent_run() {
        use fxladder_core::fx_protocol::{encode_frame, FX_ACK, FX_NAK};
        use std::collections::VecDeque;

        struct QueueTransport {
            rx: VecDeque<u8>,
        }

        impl FxTransport for QueueTransport {
            fn write_all(&mut self, _data: &[u8]) -> Result<(), FxError> {
                Ok(())
            }
            fn read_some(&mut self, buf: &mut [u8]) -> Result<usize, FxError> {
                let mut n = 0;
                while n < buf.len() {
                    if let Some(b) = self.rx.pop_front() {
                        buf[n] = b;
                        n += 1;
                    } else {
                        break;
                    }
                }
                Ok(n)
            }
        }

        // Case 1: PLC NAKs E7250E (Forced STOP rejected by hardware switch)
        let mut rx_nak = VecDeque::new();
        rx_nak.push_back(FX_ACK); // handshake for E7250E
        rx_nak.push_back(FX_NAK); // NAK response to E7250E
        let mut client_nak = FxClient::new(QueueTransport { rx: rx_nak });
        let mut final_st = None;
        let err = stop_plc_for_write(&mut client_nak, &mut final_st).unwrap_err();
        assert_eq!(clean_write_error(err.to_string()), HW_RUN_SWITCH_STOP_ERROR);
        assert_eq!(final_st, Some(FxStatus::Run));

        // Case 2: E7250E ACKed, but read_status still returns 0x0B (STM32 FX1N Clone RUN)
        let mut rx_run = VecDeque::new();
        rx_run.push_back(FX_ACK); // handshake for E7250E
        rx_run.push_back(FX_ACK); // ACK for E7250E
        rx_run.push_back(FX_ACK); // handshake for E0001C001
        rx_run.extend(encode_frame(b"0B")); // status byte 0x0B -> FxStatus::Run
        let mut client_run = FxClient::new(QueueTransport { rx: rx_run });
        let mut final_st2 = None;
        let err2 = stop_plc_for_write(&mut client_run, &mut final_st2).unwrap_err();
        assert_eq!(
            clean_write_error(err2.to_string()),
            HW_RUN_SWITCH_STOP_ERROR
        );
        assert_eq!(final_st2, Some(FxStatus::Run));

        // Case 3: E7250E ACKed and read_status returns 0x0A (STOP) -> Ok(())
        let mut rx_stop = VecDeque::new();
        rx_stop.push_back(FX_ACK); // handshake for E7250E
        rx_stop.push_back(FX_ACK); // ACK for E7250E
        rx_stop.push_back(FX_ACK); // handshake for E0001C001
        rx_stop.extend(encode_frame(b"0A")); // status byte 0x0A -> FxStatus::Stop
        let mut client_stop = FxClient::new(QueueTransport { rx: rx_stop });
        let mut final_st3 = None;
        assert!(stop_plc_for_write(&mut client_stop, &mut final_st3).is_ok());
    }

    #[test]
    fn normalize_fx_backup_bytes_trims_trailing_flash_padding_and_rejects_invalid() {
        // Exact program ending with END (0F 00)
        let exact = vec![0x00, 0x24, 0x00, 0xC5, 0x0F, 0x00];
        assert_eq!(normalize_fx_backup_bytes(&exact).unwrap(), exact);

        // Padded 32-byte backup snapshot with trailing 0xFF after END
        let mut padded = exact.clone();
        padded.resize(32, 0xFF);
        assert_eq!(normalize_fx_backup_bytes(&padded).unwrap(), exact);

        // Empty, odd-length, or missing END are rejected cleanly
        assert!(normalize_fx_backup_bytes(&[]).is_err());
        assert!(normalize_fx_backup_bytes(&[0x00, 0x24, 0x0F]).is_err());
        assert!(normalize_fx_backup_bytes(&[0x00, 0x24, 0x00, 0xC5, 0xFF, 0xFF]).is_err());
    }

    #[test]
    fn backup_cache_and_restore_validation_work_without_spawning_worker() {
        let mut mgr = PlcConnectionManager::new();
        assert!(!mgr.has_backup());
        assert!(mgr.last_backup().is_none());
        assert!(!mgr.is_verify_in_progress());
        assert!(!mgr.is_restore_in_progress());
        assert!(mgr.poll_verify_result().is_none());
        assert!(mgr.poll_restore_result().is_none());

        let backup = FxProgramBackup {
            model_id: Some("6266".to_string()),
            start_addr: 0x805C,
            bytes: vec![0x00, 0x24, 0x00, 0xC5, 0x0F, 0x00, 0xFF, 0xFF],
            checksum: 0x02F6,
        };
        mgr.set_last_backup(Some(backup.clone()));
        assert!(mgr.has_backup());
        assert_eq!(mgr.last_backup(), Some(&backup));
        mgr.clear_last_backup();
        assert!(!mgr.has_backup());

        // Attempting to restore an invalid backup (missing END) fails synchronously
        // without spawning the background worker thread.
        let invalid_backup = FxProgramBackup {
            model_id: None,
            start_addr: 0x805C,
            bytes: vec![0x00, 0x24, 0xFF, 0xFF],
            checksum: 0,
        };
        let err = mgr.request_restore_backup(invalid_backup).unwrap_err();
        assert!(err.contains("END"));
        assert!(mgr.worker.is_none());
        assert!(!mgr.is_restore_in_progress());
    }
}
