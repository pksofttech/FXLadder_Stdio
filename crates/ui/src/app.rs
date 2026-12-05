use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};
use egui::{CentralPanel, Panel, RichText, Ui, Window};
use fxladder_core::{Document, IOPortMapping, InsertPosition, PlcStatusSnapshot, SchematicStyle, SimState};
use serde::{Deserialize, Serialize};
use crate::canvas::{CanvasDebugEvent, CanvasViewport};
use crate::panels::{
    dialog_style::{self, DialogAccent},
    element_dialog::ElementConfigModal,
    find_dialog, left_panel, menu_bar, right_panel, status_bar, toolbar,
};
use crate::panels::find_dialog::FindState;
use crate::serial;
use crate::target::{PlcTarget, FX3U_HARDWARE_NAME};
use crate::theme::{self, AppTheme};
use crate::tools::ActiveTool;

/// Primary IDE operating mode: makes it immediately clear whether the user is
/// designing the circuit (`Edit`), testing locally (`Simulator`), or debugging hardware (`OnlineDebug`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkMode {
    /// Offline circuit design & editing (Edit Mode)
    Edit,
    /// Local PC software PLC simulation (Simulator Mode)
    Simulator,
    /// Live hardware PLC connection & telemetry over USB-CDC (Online Debug Mode)
    OnlineDebug,
}

impl WorkMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Edit => "Edit Mode",
            Self::Simulator => "Simulator",
            Self::OnlineDebug => "Online PLC",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Edit => "Edit",
            Self::Simulator => "Sim",
            Self::OnlineDebug => "Online",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WatchDisplayFormat {
    Auto,
    Dec,
    Hex,
    Bin,
    Bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchRow {
    pub address: String,
    pub symbol: String,
    pub format: WatchDisplayFormat,
    #[serde(skip)]
    pub edit_buffer: String,
}

pub fn default_watch_rows() -> Vec<WatchRow> {
    vec![
        WatchRow {
            address: "X0".to_string(),
            symbol: "START_PB".to_string(),
            format: WatchDisplayFormat::Bool,
            edit_buffer: String::new(),
        },
        WatchRow {
            address: "Y0".to_string(),
            symbol: "MOTOR_RUN".to_string(),
            format: WatchDisplayFormat::Bool,
            edit_buffer: String::new(),
        },
        WatchRow {
            address: "M0".to_string(),
            symbol: "FLAG_0".to_string(),
            format: WatchDisplayFormat::Bool,
            edit_buffer: String::new(),
        },
        WatchRow {
            address: "M8013".to_string(),
            symbol: "CLK_1S".to_string(),
            format: WatchDisplayFormat::Bool,
            edit_buffer: String::new(),
        },
        WatchRow {
            address: "D0".to_string(),
            symbol: "DATA_0".to_string(),
            format: WatchDisplayFormat::Dec,
            edit_buffer: String::new(),
        },
        WatchRow {
            address: "D8001".to_string(),
            symbol: "SCAN_TIME_US".to_string(),
            format: WatchDisplayFormat::Dec,
            edit_buffer: String::new(),
        },
        WatchRow {
            address: "D8006".to_string(),
            symbol: "CPU_TEMP".to_string(),
            format: WatchDisplayFormat::Dec,
            edit_buffer: String::new(),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: AppTheme,
    pub schematic_style: SchematicStyle,
    #[serde(alias = "show_plclib_code")]
    pub show_il_code: bool,
    pub com_port: String,
    pub baud_rate: String,
    #[serde(default = "default_auto_reconnect")]
    pub auto_reconnect: bool,
    #[serde(default = "default_true")]
    pub auto_switch_target: bool,
    pub cycle_time_ms: u32,
    pub hardware: String,
    pub online_target_hw: bool,
    pub window_width: Option<f32>,
    pub window_height: Option<f32>,
    pub window_maximized: bool,
    pub window_pos_x: Option<f32>,
    pub window_pos_y: Option<f32>,
    pub last_folder: Option<PathBuf>,
    pub watch_rows: Vec<WatchRow>,
    /// Most-recently opened/saved program files (newest first, max [`MAX_RECENT_FILES`]).
    #[serde(default)]
    pub recent_files: Vec<String>,
    #[serde(default)]
    pub update_use_custom_server: bool,
    #[serde(default = "default_update_repo_owner")]
    pub update_repo_owner: String,
    #[serde(default = "default_update_repo_name")]
    pub update_repo_name: String,
    #[serde(default)]
    pub update_custom_manifest_url: String,
    #[serde(default = "default_panel_visible")]
    pub show_left_panel: bool,
    #[serde(default = "default_panel_visible")]
    pub show_right_panel: bool,
    #[serde(default)]
    pub mouse_wheel_mode: crate::canvas::MouseWheelMode,
    #[serde(default)]
    pub factory_io: crate::modbus_tcp::FactoryIoConfig,
}

fn default_auto_reconnect() -> bool {
    true
}

fn default_true() -> bool {
    true
}

fn default_panel_visible() -> bool {
    true
}

fn default_update_repo_owner() -> String {
    crate::updater::DEFAULT_REPO_OWNER.to_string()
}

fn default_update_repo_name() -> String {
    crate::updater::DEFAULT_REPO_NAME.to_string()
}

/// Maximum number of entries kept in File → Open Recent.
pub const MAX_RECENT_FILES: usize = 10;

/// Prefix used for ladder elements serialized to the system clipboard.
pub const CLIPBOARD_ELEM_PREFIX: &str = "FXLADDER-ELEM:";

/// Move `path` to the front of a recent-files list (deduplicated, capped at [`MAX_RECENT_FILES`]).
pub fn push_recent_file(list: &mut Vec<String>, path: &str) {
    if path.is_empty() {
        return;
    }
    list.retain(|p| p != path);
    list.insert(0, path.to_string());
    list.truncate(MAX_RECENT_FILES);
}

/// Parse `FXLADDER-ELEM:<json>` (or legacy `LADUINO-ELEM:<json>`) clipboard text into ladder elements.
pub fn parse_clipboard_elements(text: &str) -> Option<Vec<fxladder_core::LadderElement>> {
    let trimmed = text.trim();
    let json = trimmed
        .strip_prefix(CLIPBOARD_ELEM_PREFIX)
        .or_else(|| trimmed.strip_prefix("LADUINO-ELEM:"))?;
    serde_json::from_str(json).ok()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: AppTheme::Industrial,
            schematic_style: SchematicStyle::default(),
            show_il_code: true,
            com_port: String::new(), // empty = auto-detect
            baud_rate: "38400".to_string(),
            auto_reconnect: true,
            auto_switch_target: true,
            cycle_time_ms: 10,
            hardware: FX3U_HARDWARE_NAME.to_string(),
            online_target_hw: false,
            window_width: Some(1280.0),
            window_height: Some(720.0),
            window_maximized: false,
            window_pos_x: None,
            window_pos_y: None,
            last_folder: None,
            watch_rows: default_watch_rows(),
            recent_files: Vec::new(),
            update_use_custom_server: false,
            update_repo_owner: default_update_repo_owner(),
            update_repo_name: default_update_repo_name(),
            update_custom_manifest_url: String::new(),
            show_left_panel: true,
            show_right_panel: true,
            mouse_wheel_mode: crate::canvas::MouseWheelMode::PlcIde,
            factory_io: crate::modbus_tcp::FactoryIoConfig::default(),
        }
    }
}

impl AppSettings {
    pub fn clamped_window_size(&self) -> (f32, f32) {
        let w = self.window_width.unwrap_or(1280.0).max(800.0);
        let h = self.window_height.unwrap_or(720.0).max(600.0);
        (w, h)
    }

    /// Location of `settings.json`:
    /// * Windows: `%APPDATA%\FXLadderStudio\settings.json` (legacy `LaduinoPLC` dir is honoured if present)
    /// * macOS: `~/Library/Application Support/FXLadderStudio/settings.json` (legacy `LaduinoPLC` dir is honoured if present)
    /// * Linux / other Unix: `$XDG_CONFIG_HOME/fxladder_studio/settings.json` or
    ///   `~/.config/fxladder_studio/settings.json` (legacy `laduino_plc` / `uplc_studio` dirs are honoured if present)
    pub fn config_path() -> PathBuf {
        let file_name = "settings.json";
        #[cfg(windows)]
        {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                let primary = PathBuf::from(&appdata).join("FXLadderStudio").join(file_name);
                if primary.exists() {
                    return primary;
                }
                let legacy = PathBuf::from(appdata).join("LaduinoPLC").join(file_name);
                if legacy.exists() {
                    return legacy;
                }
                return primary;
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                let app_support = PathBuf::from(home)
                    .join("Library")
                    .join("Application Support");
                let primary = app_support.join("FXLadderStudio").join(file_name);
                if primary.exists() {
                    return primary;
                }
                let legacy = app_support.join("LaduinoPLC").join(file_name);
                if legacy.exists() {
                    return legacy;
                }
                return primary;
            }
        }
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            let primary = PathBuf::from(&xdg).join("fxladder_studio").join(file_name);
            if primary.exists() {
                return primary;
            }
            for legacy_dir in ["laduino_plc", "uplc_studio"] {
                let legacy = PathBuf::from(&xdg).join(legacy_dir).join(file_name);
                if legacy.exists() {
                    return legacy;
                }
            }
            primary
        } else if let Some(home) = std::env::var_os("HOME") {
            let base = PathBuf::from(home).join(".config");
            let primary = base.join("fxladder_studio").join(file_name);
            if primary.exists() {
                return primary;
            }
            for legacy_dir in ["laduino_plc", "uplc_studio"] {
                let legacy = base.join(legacy_dir).join(file_name);
                if legacy.exists() {
                    return legacy;
                }
            }
            primary
        } else {
            let primary = PathBuf::from("fxladder_settings.json");
            if primary.exists() {
                return primary;
            }
            for legacy_file in ["laduino_settings.json", "uplc_settings.json"] {
                let legacy = PathBuf::from(legacy_file);
                if legacy.exists() {
                    return legacy;
                }
            }
            primary
        }
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(mut settings) = serde_json::from_str::<Self>(&content) {
                settings.hardware = PlcTarget::from_hardware(&settings.hardware)
                    .hardware_name()
                    .to_string();
                return settings;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingAction {
    NewProgram,
    OpenProgram,
    ImportIl,
    UploadFromPlc,
    LoadExample(String),
    OpenRecent(String),
    ExitApp,
}

#[derive(Debug, Clone)]
pub struct PlcTransferUiState {
    pub direction: crate::plc_connection::TransferDirection,
    pub stage: String,
    pub bytes_done: usize,
    pub bytes_total: usize,
    pub fraction: f32,
    pub target_mcu: String,
    pub compiled_warnings: Vec<String>,
    pub started_at: Instant,
}

pub struct CanvasApp {
    pub doc: Document,
    pub work_mode: WorkMode,
    pub active_tool: ActiveTool,
    pub insert_pos: InsertPosition,
    /// "Copy Network" clipboard: a snapshot of the copied rung (not an index, so later edits don't change it)
    pub copied_rung: Option<fxladder_core::Rung>,
    /// Element-level clipboard (Ctrl+C / Ctrl+X / Ctrl+V)
    pub clipboard: Vec<fxladder_core::LadderElement>,
    /// File → Open Recent (newest first)
    pub recent_files: Vec<String>,
    /// Find / Replace window state (Ctrl+F)
    pub find: FindState,
    pub canvas: CanvasViewport,
    pub elem_modal: ElementConfigModal,
    pub component_filter: String,
    pub special_reg_filter_text: String,
    pub special_reg_filter_cat: u8,
    pub watch_rows: Vec<WatchRow>,
    pub watch_filter_text: String,
    pub watch_new_addr: String,
    pub watch_new_symbol: String,
    pub right_panel_tab: u8,
    pub show_left_panel: bool,
    pub show_right_panel: bool,
    pub show_il_code: bool,
    pub show_about: bool,
    pub show_code_export: bool,
    pub code_export_copied_at: Option<Instant>,
    pub show_settings: bool,
    pub settings_tab: u8,
    pub show_update_plc: bool,
    pub update_plc_status: String,
    pub update_plc_is_error: bool,
    pub plc_transfer: Option<PlcTransferUiState>,
    pub plc_remote_running: bool,
    pub com_port: String,
    pub baud_rate: String,
    pub last_sim_tick: Instant,
    pub theme: AppTheme,
    pub applied_theme: Option<AppTheme>,
    pub mouse_wheel_mode: crate::canvas::MouseWheelMode,
    pub fonts_initialized: bool,
    pub window_width: Option<f32>,
    pub window_height: Option<f32>,
    pub window_maximized: bool,
    pub window_pos_x: Option<f32>,
    pub window_pos_y: Option<f32>,
    pub window_state_dirty: bool,
    pub last_window_change: Option<Instant>,
    pub frame_counter: u64,
    pub online_mode: bool,
    pub online_target_hw: bool,
    pub online_status_text: String,
    pub latest_snapshot: Option<PlcStatusSnapshot>,
    pub last_telemetry_rx: Option<Instant>,
    pub auto_reconnect: bool,
    pub auto_switch_target: bool,
    pub plc_conn: crate::plc_connection::PlcConnectionManager,
    pub show_plc_connection_dialog: bool,
    pub plc_conn_test_result: Option<Result<crate::serial::FxProbeResult, String>>,
    pub plc_conn_scan_in_progress: bool,
    pub plc_conn_scan_rx: Option<Receiver<Result<crate::serial::FxProbeResult, String>>>,
    pub last_folder: Option<PathBuf>,
    pub is_example_template: bool,
    pub pending_action: Option<PendingAction>,
    pub allow_exit: bool,
    pub current_window_title: String,
    pub about_logo_texture: Option<egui::TextureHandle>,
    pub about_copied_at: Option<f64>,
    pub show_online_safety_dialog: bool,
    pub online_safety_acknowledged: bool,
    pub confirm_download_while_running: Option<String>,
    pub show_plc_parameter_dialog: bool,
    pub plc_param_draft: fxladder_core::FxParameterHeader,
    pub plc_param_status: String,
    pub plc_param_is_error: bool,
    pub confirm_param_write_while_running: Option<String>,
    pub include_plc_param_on_download: bool,
    pub show_plc_rtc_dialog: bool,
    pub plc_rtc_draft: fxladder_core::FxRtcDateTime,
    pub plc_rtc_last_read: Option<fxladder_core::FxRtcDateTime>,
    pub plc_rtc_auto_weekday: bool,
    pub plc_rtc_status: String,
    pub plc_rtc_is_error: bool,
    pub factory_io_cfg: crate::modbus_tcp::FactoryIoConfig,
    pub factory_io_bridge: crate::modbus_tcp::ModbusTcpBridgeHandle,
    pub show_factory_io_dialog: bool,
    pub factory_io_dialog_tab: u8,
    pub factory_io_probe_result: Option<Result<crate::modbus_tcp::BridgeProbeResult, String>>,
    pub updater: crate::updater::AppUpdater,
    pub autosave_enabled: bool,
    pub last_autosave_time: Instant,
    pub pending_recovery_path: Option<PathBuf>,
    pub show_recovery_dialog: bool,
    pub xref_filter: String,
    pub xref_category: u8,
    pub show_plc_diagnostics: bool,
    pub plc_diagnostics: Option<fxladder_core::FxDiagnostics>,
    pub plc_diagnostics_status: String,
    pub timing_chart: crate::panels::timing_chart::TimingChartState,
    last_timing_sample: Instant,
    last_poll_plan: crate::plc_connection::DynamicPollPlan,
    last_ui_time: f64,
}

impl Default for CanvasApp {
    fn default() -> Self {
        let settings = AppSettings::load();
        let mut doc = Document::new_empty();
        doc.set_schematic_style(settings.schematic_style);
        doc.is_dirty = false;
        doc.simulator.cycle_time_ms = settings.cycle_time_ms.clamp(1, 1000);
        doc.program.hardware = PlcTarget::from_hardware(&settings.hardware)
            .hardware_name()
            .to_string();

        let mut app = Self {
            doc,
            work_mode: WorkMode::Edit,
            active_tool: ActiveTool::Select,
            insert_pos: InsertPosition::AppendRung,
            copied_rung: None,
            clipboard: Vec::new(),
            recent_files: settings.recent_files.clone(),
            find: FindState::default(),
            canvas: CanvasViewport {
                wheel_mode: settings.mouse_wheel_mode,
                ..CanvasViewport::default()
            },
            elem_modal: ElementConfigModal::default(),
            component_filter: String::new(),
            special_reg_filter_text: String::new(),
            special_reg_filter_cat: 0,
            watch_rows: if settings.watch_rows.is_empty() {
                default_watch_rows()
            } else {
                settings.watch_rows
            },
            watch_filter_text: String::new(),
            watch_new_addr: String::new(),
            watch_new_symbol: String::new(),
            right_panel_tab: 0,
            show_left_panel: settings.show_left_panel,
            show_right_panel: settings.show_right_panel,
            show_il_code: settings.show_il_code,
            show_about: false,
            show_code_export: false,
            code_export_copied_at: None,
            show_settings: false,
            settings_tab: 0,
            show_update_plc: false,
            update_plc_status: String::new(),
            update_plc_is_error: false,
            plc_transfer: None,
            plc_remote_running: true,
            com_port: settings.com_port,
            baud_rate: if settings.baud_rate.trim().is_empty() {
                "38400".to_string()
            } else {
                settings.baud_rate
            },
            last_sim_tick: Instant::now(),
            theme: settings.theme,
            applied_theme: None,
            mouse_wheel_mode: settings.mouse_wheel_mode,
            fonts_initialized: false,
            window_width: settings.window_width.or(Some(1280.0)),
            window_height: settings.window_height.or(Some(720.0)),
            window_maximized: settings.window_maximized,
            window_pos_x: settings.window_pos_x,
            window_pos_y: settings.window_pos_y,
            window_state_dirty: false,
            last_window_change: None,
            frame_counter: 0,
            online_mode: false,
            online_target_hw: settings.online_target_hw,
            online_status_text: "Offline".to_string(),
            latest_snapshot: None,
            last_telemetry_rx: None,
            auto_reconnect: settings.auto_reconnect,
            auto_switch_target: settings.auto_switch_target,
            plc_conn: crate::plc_connection::PlcConnectionManager::new(),
            show_plc_connection_dialog: false,
            plc_conn_test_result: None,
            plc_conn_scan_in_progress: false,
            plc_conn_scan_rx: None,
            last_folder: settings.last_folder,
            is_example_template: false,
            pending_action: None,
            allow_exit: false,
            current_window_title: String::new(),
            about_logo_texture: None,
            about_copied_at: None,
            show_online_safety_dialog: false,
            online_safety_acknowledged: false,
            confirm_download_while_running: None,
            show_plc_parameter_dialog: false,
            plc_param_draft: fxladder_core::FxParameterHeader::default_fx3u(),
            plc_param_status: String::new(),
            plc_param_is_error: false,
            confirm_param_write_while_running: None,
            include_plc_param_on_download: false,
            show_plc_rtc_dialog: false,
            plc_rtc_draft: crate::panels::plc_rtc_dialog::pc_local_rtc_now(),
            plc_rtc_last_read: None,
            plc_rtc_auto_weekday: true,
            plc_rtc_status: String::new(),
            plc_rtc_is_error: false,
            factory_io_cfg: settings.factory_io.normalized(),
            factory_io_bridge: crate::modbus_tcp::ModbusTcpBridgeHandle::new(),
            show_factory_io_dialog: false,
            factory_io_dialog_tab: 0,
            factory_io_probe_result: None,
            updater: crate::updater::AppUpdater::with_settings(
                settings.update_use_custom_server,
                if settings.update_repo_owner.trim().is_empty() {
                    default_update_repo_owner()
                } else {
                    settings.update_repo_owner
                },
                if settings.update_repo_name.trim().is_empty() {
                    default_update_repo_name()
                } else {
                    settings.update_repo_name
                },
                settings.update_custom_manifest_url,
            ),
            autosave_enabled: true,
            last_autosave_time: Instant::now(),
            pending_recovery_path: None,
            show_recovery_dialog: false,
            xref_filter: String::new(),
            xref_category: 0,
            show_plc_diagnostics: false,
            plc_diagnostics: None,
            plc_diagnostics_status: String::new(),
            timing_chart: crate::panels::timing_chart::TimingChartState::default(),
            last_timing_sample: Instant::now(),
            last_poll_plan: crate::plc_connection::DynamicPollPlan::default(),
            last_ui_time: 0.0,
        };
        #[cfg(not(test))]
        if let Some(recovery_path) = Self::autosave_recovery_path() {
            if let Ok(meta) = std::fs::metadata(&recovery_path) {
                if meta.is_file() && meta.len() > 0 {
                    app.pending_recovery_path = Some(recovery_path);
                    app.show_recovery_dialog = true;
                }
            }
        }
        app.sync_doc_io_mappings_from_hw_config();
        app
    }
}

impl CanvasApp {
    /// List serial ports for the port picker as `name (label)` display strings.
    pub fn available_serial_ports() -> Vec<String> {
        serial::list_ports().iter().map(|p| p.display()).collect()
    }

    /// Find a connected Mitsubishi FX1N / FX3U USB-CDC port (e.g. `/dev/ttyACM*`, `COM*`, `/dev/cu.usbmodem*`)
    pub fn detect_plc_usb_port() -> Option<String> {
        serial::detect_plc_port()
    }

    /// Human-readable configured port for status messages (`Auto` when empty).
    pub fn com_port_display(&self) -> &str {
        if self.com_port.trim().is_empty() {
            "Auto"
        } else {
            self.com_port.as_str()
        }
    }

    /// Build a `PlcConnectionConfig` from current UI settings.
    pub fn plc_connection_config(&self) -> crate::plc_connection::PlcConnectionConfig {
        crate::plc_connection::PlcConnectionConfig {
            port: self.com_port.clone(),
            baud: serial::parse_baud(&self.baud_rate),
            auto_reconnect: self.auto_reconnect,
        }
    }

    pub fn open_plc_connection_dialog(&mut self) {
        self.show_plc_connection_dialog = true;
    }

    pub fn connect_plc(&mut self) {
        self.save_settings();
        let cfg = self.plc_connection_config();
        self.plc_conn.connect(cfg);
    }

    pub fn disconnect_plc(&mut self) {
        if self.online_mode && self.online_target_hw {
            self.stop_online_monitoring();
        }
        self.plc_conn.disconnect();
        self.plc_remote_running = false;
        self.last_telemetry_rx = None;
        self.online_status_text = "Disconnected".to_string();
    }

    pub fn toggle_plc_connection(&mut self) {
        if self.plc_conn.is_connected()
            || self.plc_conn.state().is_connecting_or_reconnecting()
        {
            self.disconnect_plc();
        } else {
            self.connect_plc();
        }
    }

    pub fn start_factory_io_bridge(&mut self) {
        if self.work_mode != WorkMode::Simulator {
            self.set_work_mode(WorkMode::Simulator);
        }
        let cfg = self.factory_io_cfg.normalized();
        self.factory_io_cfg = cfg.clone();
        if cfg.auto_run_simulator && !self.doc.simulator.is_running() {
            self.doc.start_simulation();
        }
        self.save_settings();
        self.factory_io_bridge.start(cfg);
    }

    pub fn stop_factory_io_bridge(&mut self) {
        self.factory_io_bridge.stop();
    }

    pub fn restart_factory_io_bridge(&mut self) {
        if self.factory_io_bridge.is_running() {
            self.stop_factory_io_bridge();
        }
        self.start_factory_io_bridge();
    }

    pub fn run_factory_io_probe(&mut self) {
        let cfg = self.factory_io_cfg.normalized();
        self.factory_io_probe_result = Some(crate::modbus_tcp::probe_modbus_tcp(&cfg));
    }

    pub fn toggle_factory_io_bridge(&mut self) {
        if self.factory_io_bridge.is_running() {
            self.stop_factory_io_bridge();
        } else {
            self.start_factory_io_bridge();
        }
    }

    /// Synchronize Factory I/O discrete inputs (`X0..X27` octal) and input registers
    /// (`D[ai_reg_base..]`) into the local Simulator, preserving any manually forced `X` bits.
    pub fn sync_factory_io_inputs(&mut self) {
        let cfg = self.factory_io_cfg.normalized();
        let snap = {
            let shared = self.factory_io_bridge.shared();
            let cloned = match shared.lock() {
                Ok(guard) => guard.clone(),
                Err(_) => return,
            };
            cloned
        };

        for (i, &val) in snap.discrete_inputs.iter().take(cfg.di_count).enumerate() {
            if self.doc.simulator.is_bit_forced(i as u8).is_some() {
                continue;
            }
            self.doc.simulator.set_var_value(&format!("X{:o}", i), val);
        }
        for (i, &val) in snap.input_regs.iter().take(cfg.ai_count).enumerate() {
            self.doc
                .simulator
                .write_word(&format!("D{}", cfg.ai_reg_base as usize + i), val);
        }
        if !cfg.custom_mappings.is_empty() {
            crate::modbus_tcp::apply_custom_mappings_to_simulator(&snap, &mut self.doc.simulator);
        }
    }

    /// Synchronize local Simulator outputs (`Y0..Y17` octal, `D[ao_reg_base..]`) into the
    /// Factory I/O bridge buffer. Writes safe OFF (`false` / `0`) whenever Simulator is Stopped.
    pub fn sync_factory_io_outputs(&mut self) {
        let cfg = self.factory_io_cfg.normalized();
        let sim_active = self.doc.simulator.is_running() || self.doc.simulator.is_step();

        let shared = self.factory_io_bridge.shared();
        if let Ok(mut guard) = shared.lock() {
            for i in 0..crate::modbus_tcp::MAX_FACTORY_IO_DO {
                guard.coils[i] = if sim_active && i < cfg.do_count {
                    self.doc.simulator.get_var_value(&format!("Y{:o}", i))
                } else {
                    false
                };
            }
            for i in 0..crate::modbus_tcp::MAX_FACTORY_IO_AO {
                guard.holding_regs[i] = if sim_active && i < cfg.ao_count {
                    self.doc
                        .simulator
                        .read_word(&format!("D{}", cfg.ao_reg_base as usize + i))
                } else {
                    0
                };
            }
            if !cfg.custom_mappings.is_empty() {
                crate::modbus_tcp::collect_custom_mappings_from_simulator(
                    &cfg,
                    &self.doc.simulator,
                    &mut guard,
                );
            }
        };
    }

    pub fn run_plc_connection_test(&mut self) {
        let port = self.com_port.clone();
        let baud = serial::parse_baud(&self.baud_rate);
        let res = self.plc_conn.test_connection(port, baud);
        if let Ok(ref probe) = res {
            self.plc_remote_running = probe.status.is_running();
        }
        self.plc_conn_test_result = Some(res);
    }

    pub fn start_plc_auto_scan(&mut self) {
        if self.plc_conn_scan_in_progress {
            return;
        }
        // Release active session during scan so the active port can be probed freely
        if self.plc_conn.is_connected()
            || self.plc_conn.state().is_connecting_or_reconnecting()
        {
            self.disconnect_plc();
        }
        self.plc_conn_scan_in_progress = true;
        self.plc_conn_test_result = None;
        let preferred = if self.com_port.trim().is_empty() {
            None
        } else {
            Some(self.com_port.clone())
        };
        let (tx, rx) = mpsc::channel();
        self.plc_conn_scan_rx = Some(rx);
        thread::spawn(move || {
            let res = serial::auto_scan_fx_plc(preferred.as_deref());
            let _ = tx.send(res);
        });
    }

    /// Read the compiled program from the connected Mitsubishi FX1N / FX3U PLC (7E1)
    /// and decompile it back into an active `LadderProgram`.
    pub fn upload_program_from_plc(&mut self) -> Result<fxladder_core::LadderProgram, String> {
        let cfg = self.plc_connection_config();
        let (raw, _port, _baud) = self
            .plc_conn
            .read_program(fxladder_core::FX_MAX_PROGRAM_BYTES, cfg)
            .map_err(|e| format!("FX program upload failed: {}", e))?;
        fxladder_core::decompile_fx_to_ladder(&raw, self.plc_target().hardware_name())
    }

    /// Compile Ladder to FX machine code, check PLC RUN/STOP mode, and write with readback verification.
    ///
    /// When `force_stop_if_running` is `false` and the PLC is not in `STOP` mode, this pauses
    /// without writing and populates `self.confirm_download_while_running` so the UI displays a
    /// confirmation modal before stopping the PLC.
    fn execute_download_to_plc(&mut self, force_stop_if_running: bool) {
        if self.plc_transfer.is_some() {
            return;
        }
        let val_report = fxladder_core::validate_program(&self.doc.program);
        if !val_report.can_compile() {
            self.update_plc_is_error = true;
            if let Some(first) = val_report
                .issues
                .iter()
                .find(|i| i.severity == fxladder_core::ValidationSeverity::Error)
            {
                self.update_plc_status = format!(
                    "Validation blocked download ({} error(s)) — Rung {} [{}]: {}",
                    val_report.error_count(),
                    first.rung_idx + 1,
                    first.rule_id,
                    first.message
                );
            } else {
                self.update_plc_status = format!(
                    "Validation blocked download ({} error(s))",
                    val_report.error_count()
                );
            }
            return;
        }

        let target_mcu = self.plc_target().mcu_name().to_string();
        let compiled = match fxladder_core::compile_ladder_to_fx(&self.doc.program) {
            Ok(c) => c,
            Err(e) => {
                self.update_plc_is_error = true;
                self.update_plc_status = format!("{} compile error: {}", target_mcu, e);
                return;
            }
        };

        let custom_hdr_opt = if self.include_plc_param_on_download {
            Some(
                self.doc
                    .program
                    .fx_parameter_header
                    .clone()
                    .unwrap_or_else(|| self.plc_param_draft.clone()),
            )
        } else {
            None
        };

        let total_bytes = compiled.bytes.len();
        self.plc_transfer = Some(PlcTransferUiState {
            direction: crate::plc_connection::TransferDirection::DownloadToPlc,
            stage: "Preparing download...".to_string(),
            bytes_done: 0,
            bytes_total: total_bytes,
            fraction: 0.02,
            target_mcu,
            compiled_warnings: compiled.warnings,
            started_at: Instant::now(),
        });

        let cfg = self.plc_connection_config();
        if let Err(e) = self.plc_conn.start_write_program_async(
            compiled.bytes,
            custom_hdr_opt,
            force_stop_if_running,
            cfg,
        ) {
            self.plc_transfer = None;
            self.update_plc_is_error = true;
            self.update_plc_status = format!("Download failed: {}", e);
        }
    }

    pub fn open_plc_parameter_dialog(&mut self) {
        self.plc_param_draft = self
            .doc
            .program
            .fx_parameter_header
            .clone()
            .unwrap_or_default();
        self.plc_param_status.clear();
        self.plc_param_is_error = false;
        self.show_plc_parameter_dialog = true;
    }

    pub fn read_plc_parameter_from_plc(&mut self) {
        let cfg = self.plc_connection_config();
        match self.plc_conn.read_param_header(cfg) {
            Ok((hdr, port)) => {
                let title = hdr.project_title();
                let cap_str = hdr
                    .memory_capacity()
                    .map(|c| c.label().to_string())
                    .unwrap_or_else(|| format!("0x{:02X}", hdr.memory_capacity_byte()));
                self.plc_param_draft = hdr;
                self.plc_param_is_error = false;
                self.plc_param_status = format!(
                    "Read 92-byte PLC Parameter Header from {} ({}, title '{}')",
                    port, cap_str, title
                );
            }
            Err(e) => {
                self.plc_param_is_error = true;
                self.plc_param_status = format!("Failed to read PLC Parameter Header: {}", e);
            }
        }
    }

    pub fn execute_write_plc_parameter(&mut self, force_stop_if_running: bool) {
        let header_warnings = match self.plc_param_draft.validate() {
            Ok(w) => w,
            Err(e) => {
                self.plc_param_is_error = true;
                self.plc_param_status = format!("Parameter validation blocked write: {}", e);
                return;
            }
        };

        let cfg = self.plc_connection_config();
        let hdr = self.plc_param_draft.clone();
        match self
            .plc_conn
            .write_param_header(hdr, force_stop_if_running, cfg)
        {
            Ok(crate::plc_connection::WriteParamOutcome::NeedsStopConfirm(mode_label)) => {
                self.plc_remote_running = mode_label == "RUN";
                self.confirm_param_write_while_running = Some(mode_label.clone());
                self.plc_param_is_error = false;
                self.plc_param_status = format!(
                    "PLC is currently {} — confirmation required to STOP & write parameter header",
                    mode_label
                );
            }
            Ok(crate::plc_connection::WriteParamOutcome::Written {
                port,
                status_suffix,
                remote_running,
            }) => {
                self.plc_remote_running = remote_running;
                let warn_suffix = if header_warnings.is_empty() {
                    String::new()
                } else {
                    format!(" | Warning: {}", header_warnings.join(" "))
                };
                self.plc_param_is_error = false;
                self.plc_param_status = format!(
                    "Wrote & verified 92-byte PLC Parameter Header to {} (Ladder preserved){}{}",
                    port, status_suffix, warn_suffix
                );
            }
            Err(e) => {
                self.plc_param_is_error = true;
                self.plc_param_status =
                    format!("{} parameter write failed: {}", self.plc_target().mcu_name(), e);
            }
        }
    }

    pub fn open_plc_rtc_dialog(&mut self) {
        self.plc_rtc_draft = crate::panels::plc_rtc_dialog::pc_local_rtc_now();
        self.plc_rtc_status.clear();
        self.plc_rtc_is_error = false;
        self.show_plc_rtc_dialog = true;
    }

    pub fn read_plc_rtc_from_plc(&mut self) {
        let cfg = self.plc_connection_config();
        match self.plc_conn.read_rtc(cfg) {
            Ok((rtc, port)) => {
                self.plc_rtc_last_read = Some(rtc);
                self.plc_rtc_draft = rtc;
                self.plc_rtc_is_error = false;
                self.plc_rtc_status =
                    format!("Read PLC RTC from {}: {}", port, rtc.format_display());
            }
            Err(e) => {
                self.plc_rtc_is_error = true;
                self.plc_rtc_status = format!("Failed to read PLC RTC: {}", e);
            }
        }
    }

    pub fn write_plc_rtc_to_plc(&mut self, rtc: fxladder_core::FxRtcDateTime) {
        if let Err(e) = rtc.validate() {
            self.plc_rtc_is_error = true;
            self.plc_rtc_status = format!("Invalid RTC value: {}", e);
            return;
        }
        let cfg = self.plc_connection_config();
        match self.plc_conn.write_rtc(rtc, cfg) {
            Ok((readback, port)) => {
                self.plc_rtc_last_read = Some(readback);
                self.plc_rtc_draft = readback;
                self.plc_rtc_is_error = false;
                self.plc_rtc_status = format!(
                    "Updated & verified PLC RTC on {}: {}",
                    port,
                    readback.format_display()
                );
            }
            Err(e) => {
                self.plc_rtc_is_error = true;
                self.plc_rtc_status = format!("Failed to write PLC RTC: {}", e);
            }
        }
    }

    pub fn sync_online_poll_plan(&mut self) {
        let xref = fxladder_core::build_cross_reference(&self.doc.program);
        let io_monitor_visible = self.show_right_panel && self.right_panel_tab == 2;
        let sys_panel_visible = self.show_right_panel && self.right_panel_tab == 3;
        let plan = crate::plc_connection::DynamicPollPlan::from_devices_with_views(
            xref.entries
                .iter()
                .map(|e| e.address.as_str())
                .chain(self.watch_rows.iter().map(|r| r.address.as_str())),
            io_monitor_visible,
            sys_panel_visible,
        );
        if plan != self.last_poll_plan {
            self.last_poll_plan = plan.clone();
            self.plc_conn.set_poll_plan(plan);
        }
    }

    pub fn open_plc_diagnostics_dialog(&mut self) {
        self.show_plc_diagnostics = true;
        self.plc_diagnostics_status.clear();
        if self.plc_conn.is_connected() {
            self.refresh_plc_diagnostics();
        }
    }

    pub fn refresh_plc_diagnostics(&mut self) {
        let cfg = self.plc_connection_config();
        match self.plc_conn.read_diagnostics(cfg) {
            Ok((diag, port)) => {
                let err_count = diag.active_errors().len();
                self.plc_diagnostics = Some(diag);
                self.plc_diagnostics_status = if err_count == 0 {
                    format!("Read diagnostics from {}: OK (No active errors)", port)
                } else {
                    format!(
                        "Read diagnostics from {}: {} active error register(s)",
                        port, err_count
                    )
                };
            }
            Err(e) => {
                self.plc_diagnostics_status = format!("Failed to read PLC diagnostics: {}", e);
            }
        }
    }

    pub fn online_force_bit(&mut self, addr: &str, state: bool) {
        let clean = addr.trim().to_ascii_uppercase();
        let cfg = self.plc_connection_config();
        match self.plc_conn.force_bit(clean.clone(), state, cfg) {
            Ok(()) => {
                self.doc.simulator.set_var_value(&clean, state);
                let msg = format!(
                    "Forced {} {} on hardware PLC",
                    clean,
                    if state { "ON" } else { "OFF" }
                );
                self.online_status_text = msg.clone();
                self.canvas.rejection_toast = Some((msg, self.last_ui_time));
            }
            Err(e) => {
                let msg = format!("Force {} failed: {}", clean, e);
                self.online_status_text = msg.clone();
                self.canvas.rejection_toast = Some((msg, self.last_ui_time));
            }
        }
    }

    pub fn online_write_word(&mut self, addr: &str, value: i16) {
        let clean = addr.trim().to_ascii_uppercase();
        let cfg = self.plc_connection_config();
        match self.plc_conn.write_word(clean.clone(), value, cfg) {
            Ok(()) => {
                self.doc.simulator.write_word(&clean, i32::from(value));
                let msg = format!("Wrote {} = {} to hardware PLC", clean, value);
                self.online_status_text = msg.clone();
                self.canvas.rejection_toast = Some((msg, self.last_ui_time));
            }
            Err(e) => {
                let msg = format!("Write {} failed: {}", clean, e);
                self.online_status_text = msg.clone();
                self.canvas.rejection_toast = Some((msg, self.last_ui_time));
            }
        }
    }

    pub fn transmit_bytecode_to_plc(&mut self, cmd: fxladder_core::PlcSerialCommand) {
        match cmd {
            fxladder_core::PlcSerialCommand::UploadProgram => {
                if self.plc_transfer.is_some() {
                    return;
                }
                self.plc_transfer = Some(PlcTransferUiState {
                    direction: crate::plc_connection::TransferDirection::UploadFromPlc,
                    stage: "Connecting to PLC...".to_string(),
                    bytes_done: 0,
                    bytes_total: 0,
                    fraction: 0.02,
                    target_mcu: self.plc_target().mcu_name().to_string(),
                    compiled_warnings: Vec::new(),
                    started_at: Instant::now(),
                });
                let cfg = self.plc_connection_config();
                if let Err(e) = self
                    .plc_conn
                    .start_read_program_async(fxladder_core::FX_MAX_PROGRAM_BYTES, cfg)
                {
                    self.plc_transfer = None;
                    self.update_plc_is_error = true;
                    self.update_plc_status = format!("Upload from PLC failed: {}", e);
                }
            }
            fxladder_core::PlcSerialCommand::DownloadProgram => {
                self.execute_download_to_plc(false);
            }
            fxladder_core::PlcSerialCommand::RunStopControl => {
                let cfg = self.plc_connection_config();
                let baud = cfg.baud;
                match self.plc_conn.request_run(cfg) {
                    Ok((status, port)) => {
                        self.plc_remote_running = status.is_running();
                        self.update_plc_is_error = false;
                        self.update_plc_status = format!(
                            "FX RUN sent to {} @ {} 7E1 — Status: {}",
                            port,
                            baud,
                            status.label()
                        );
                    }
                    Err(e) => {
                        self.update_plc_is_error = true;
                        self.update_plc_status = format!("FX RUN request failed: {}", e);
                    }
                }
            }
            fxladder_core::PlcSerialCommand::StopPlc => {
                let cfg = self.plc_connection_config();
                let baud = cfg.baud;
                match self.plc_conn.request_stop(cfg) {
                    Ok((status, port)) => {
                        self.plc_remote_running = status.is_running();
                        self.update_plc_is_error = false;
                        self.update_plc_status = format!(
                            "FX STOP sent to {} @ {} 7E1 — Status: {}",
                            port,
                            baud,
                            status.label()
                        );
                    }
                    Err(e) => {
                        self.update_plc_is_error = true;
                        self.update_plc_status = format!("FX STOP request failed: {}", e);
                    }
                }
            }
            fxladder_core::PlcSerialCommand::StepPlc => {
                self.update_plc_is_error = true;
                self.update_plc_status =
                    "Single-step execution is available in Local Simulator mode only."
                        .to_string();
            }
        }
    }

    pub fn current_settings(&self) -> AppSettings {
        AppSettings {
            theme: self.theme,
            schematic_style: self.doc.schematic_style,
            show_il_code: self.show_il_code,
            com_port: self.com_port.clone(),
            baud_rate: self.baud_rate.clone(),
            auto_reconnect: self.auto_reconnect,
            auto_switch_target: self.auto_switch_target,
            cycle_time_ms: self.doc.simulator.cycle_time_ms,
            hardware: self.plc_target().hardware_name().to_string(),
            online_target_hw: self.online_target_hw,
            window_width: self.window_width,
            window_height: self.window_height,
            window_maximized: self.window_maximized,
            window_pos_x: self.window_pos_x,
            window_pos_y: self.window_pos_y,
            last_folder: self.last_folder.clone(),
            watch_rows: self.watch_rows.clone(),
            recent_files: self.recent_files.clone(),
            update_use_custom_server: self.updater.use_custom_server,
            update_repo_owner: self.updater.repo_owner.clone(),
            update_repo_name: self.updater.repo_name.clone(),
            update_custom_manifest_url: self.updater.custom_manifest_url.clone(),
            show_left_panel: self.show_left_panel,
            show_right_panel: self.show_right_panel,
            mouse_wheel_mode: self.mouse_wheel_mode,
            factory_io: self.factory_io_cfg.clone(),
        }
    }

    pub fn toggle_left_panel(&mut self) {
        self.show_left_panel = !self.show_left_panel;
        self.save_settings();
    }

    pub fn toggle_right_panel(&mut self) {
        self.show_right_panel = !self.show_right_panel;
        self.save_settings();
    }

    /// Active PLC hardware target (Mitsubishi FX1N / FX3U)
    pub fn plc_target(&self) -> PlcTarget {
        PlcTarget::from_hardware(&self.doc.program.hardware)
    }

    /// Switch the active PLC target series (`FX3U` / `FX1N`), marking the document dirty and persisting settings.
    pub fn set_plc_target(&mut self, target: PlcTarget) {
        let new_hw = target.hardware_name().to_string();
        if self.doc.program.hardware != new_hw {
            self.doc.program.hardware = new_hw;
            self.doc.is_dirty = true;
            self.save_settings();
        }
    }

    /// Populate `self.doc.program.io_mappings` with Mitsubishi FX octal I/O (`X0..X27`, `Y0..Y17`).
    pub fn sync_doc_io_mappings_from_hw_config(&mut self) {
        let target = self.plc_target();
        let mcu = target.mcu_name();
        for i in 0..target.input_count() {
            let plc_addr = format!("X{:o}", i);
            let hw_pin = target.fixed_input_pin(i).unwrap_or("-").to_string();
            if let Some(existing) = self.doc.program.io_mappings.iter_mut().find(|m| {
                m.is_input
                    && (m.plc_address.eq_ignore_ascii_case(&plc_addr)
                        || m.iec_address.eq_ignore_ascii_case(&plc_addr))
            }) {
                existing.plc_address = plc_addr.clone();
                existing.iec_address = plc_addr.clone();
                if existing.hw_pin.trim().is_empty() || existing.hw_pin == "-" {
                    existing.hw_pin = hw_pin;
                }
                if existing.symbol.trim().is_empty() {
                    existing.symbol = plc_addr;
                }
            } else {
                self.doc.program.io_mappings.push(IOPortMapping {
                    plc_address: plc_addr.clone(),
                    iec_address: plc_addr.clone(),
                    symbol: plc_addr,
                    hw_pin,
                    description: format!("{} Digital Input", mcu),
                    is_input: true,
                });
            }
        }
        for i in 0..target.output_count() {
            let plc_addr = format!("Y{:o}", i);
            let hw_pin = target.fixed_output_pin(i).unwrap_or("-").to_string();
            if let Some(existing) = self.doc.program.io_mappings.iter_mut().find(|m| {
                !m.is_input
                    && (m.plc_address.eq_ignore_ascii_case(&plc_addr)
                        || m.iec_address.eq_ignore_ascii_case(&plc_addr))
            }) {
                existing.plc_address = plc_addr.clone();
                existing.iec_address = plc_addr.clone();
                if existing.hw_pin.trim().is_empty() || existing.hw_pin == "-" {
                    existing.hw_pin = hw_pin;
                }
                if existing.symbol.trim().is_empty() {
                    existing.symbol = plc_addr;
                }
            } else {
                self.doc.program.io_mappings.push(IOPortMapping {
                    plc_address: plc_addr.clone(),
                    iec_address: plc_addr.clone(),
                    symbol: plc_addr,
                    hw_pin,
                    description: format!("{} Digital Output", mcu),
                    is_input: false,
                });
            }
        }
        self.doc.program.sync_symbols_from_elements_and_io();
    }

    /// Evaluates live value and display styling for any FX3U address in the Watch Table
    pub fn evaluate_watch_value(
        &self,
        addr_str: &str,
        format: WatchDisplayFormat,
    ) -> (String, bool, egui::Color32) {
        let palette = self.theme.palette();
        let upper = addr_str.trim().to_ascii_uppercase();

        // 1. Bit Addresses (X0..X27, Y0..Y17, M0..M511, M8000..M8255)
        let is_bit_addr = (upper.starts_with('X') || upper.starts_with('Y') || upper.starts_with('M'))
            && upper.len() > 1
            && upper[1..].chars().all(|c| c.is_ascii_digit());

        if is_bit_addr {
            let is_on = self.doc.simulator.get_var_value(&upper);
            let color = if is_on { palette.accent_ok } else { palette.rung_text_dim };
            let text = match format {
                WatchDisplayFormat::Bool | WatchDisplayFormat::Auto => {
                    if is_on { "● ON (1)".to_string() } else { "○ OFF (0)".to_string() }
                }
                WatchDisplayFormat::Dec => if is_on { "1".to_string() } else { "0".to_string() },
                WatchDisplayFormat::Hex => if is_on { "0x01".to_string() } else { "0x00".to_string() },
                WatchDisplayFormat::Bin => if is_on { "0b1".to_string() } else { "0b0".to_string() },
            };
            return (text, true, color);
        }

        // 2. Timers (T0..T255)
        if upper.starts_with('T') && upper.len() > 1 && upper[1..].chars().all(|c| c.is_ascii_digit()) {
            if let Some(&(cv, done)) = self.doc.simulator.timers.get(&upper) {
                let color = if done { palette.accent_ok } else { palette.accent_heading };
                let text = format!("{} ms (Q={})", cv, if done { 1 } else { 0 });
                return (text, false, color);
            }
        }

        // 3. Counters (C0..C199)
        if upper.starts_with('C') && upper.len() > 1 && upper[1..].chars().all(|c| c.is_ascii_digit()) {
            if let Some(&(cv, done, _)) = self.doc.simulator.counters.get(&upper) {
                let color = if done { palette.accent_ok } else { palette.accent_heading };
                let text = format!("{} (Q={})", cv, if done { 1 } else { 0 });
                return (text, false, color);
            }
        }

        // 4. Data & Special Registers (D0..D7999, D8000..D8255)
        let reg_val = self.doc.simulator.registers.get(&upper).copied();
        if let Some(v) = reg_val {
            let color = palette.accent_heading;
            let text = match format {
                WatchDisplayFormat::Auto => {
                    if upper == "D8006" {
                        format!("{:.1} °C ({})", (v as f32) / 10.0, v)
                    } else if upper == "D8010" || upper == "D8011" || upper == "D8012" {
                        format!("{} µs", v)
                    } else {
                        format!("{}", v)
                    }
                }
                WatchDisplayFormat::Dec => format!("{}", v),
                WatchDisplayFormat::Hex => format!("0x{:04X}", (v as u32) & 0xFFFF),
                WatchDisplayFormat::Bin => format!("0b{:016b}", (v as u32) & 0xFFFF),
                WatchDisplayFormat::Bool => {
                    if v != 0 { "● TRUE (1)".to_string() } else { "○ FALSE (0)".to_string() }
                }
            };
            return (text, false, color);
        }

        ("-".to_string(), false, palette.rung_text_dim)
    }

    /// Write or force a value to a watched row by index
    pub fn write_watch_row(&mut self, row_idx: usize, val_str: &str) -> Result<(), &'static str> {
        if row_idx >= self.watch_rows.len() {
            return Err("Index out of bounds");
        }
        let addr = self.watch_rows[row_idx].address.trim().to_ascii_uppercase();
        let val_clean = val_str.trim();
        if val_clean.is_empty() {
            return Err("Empty value");
        }

        let is_bool_val = match val_clean.to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "high" => Some(true),
            "false" | "0" | "off" | "low" => Some(false),
            _ => None,
        };

        if let Some((vm_addr, region, _name)) = fxladder_core::parse_direct_address(&addr, true) {
            if matches!(region, "X" | "Y" | "M" | "SM") {
                let b_val = is_bool_val.unwrap_or_else(|| {
                    val_clean.parse::<i32>().map(|n| n != 0).unwrap_or(false)
                });
                self.doc.simulator.set_var_value(&addr, b_val);
                self.force_bit(vm_addr, b_val);
                return Ok(());
            }
        }

        let num_val = if let Some(hex) = val_clean.strip_prefix("0x").or_else(|| val_clean.strip_prefix("0X")) {
            i32::from_str_radix(hex, 16).map_err(|_| "Invalid Hex number")?
        } else if let Some(bin) = val_clean.strip_prefix("0b").or_else(|| val_clean.strip_prefix("0B")) {
            i32::from_str_radix(bin, 2).map_err(|_| "Invalid Binary number")?
        } else {
            val_clean.parse::<i32>().map_err(|_| "Invalid Decimal number")?
        };

        if let Some((vm_addr, region, _)) = fxladder_core::parse_direct_address(&addr, true) {
            if region == "D" {
                self.write_word_register(vm_addr.saturating_sub(0x20), num_val);
            }
            self.doc.simulator.write_word(&addr, num_val);
            Ok(())
        } else {
            self.doc.simulator.write_word(&addr, num_val);
            Ok(())
        }
    }

    /// Add a new row to the watch table
    pub fn add_watch_row(&mut self, addr: &str, symbol: &str, format: WatchDisplayFormat) {
        let clean_addr = addr.trim().to_ascii_uppercase();
        if clean_addr.is_empty() {
            return;
        }
        if !self.watch_rows.iter().any(|r| r.address.eq_ignore_ascii_case(&clean_addr)) {
            self.watch_rows.push(WatchRow {
                address: clean_addr,
                symbol: symbol.trim().to_string(),
                format,
                edit_buffer: String::new(),
            });
            self.save_settings();
        }
    }

    /// Return whether the active document is a bundled example template or loaded from an example directory.
    pub fn is_example_file(&self) -> bool {
        if self.is_example_template {
            return true;
        }
        if let Some(ref path) = self.doc.file_path {
            let norm = path.replace('\\', "/");
            if norm.starts_with("example/") || norm.starts_with("./example/") || norm.contains("/example/") {
                return true;
            }
        }
        false
    }

    /// Return the directory where file dialogs should open:
    /// Priority: 1. `last_folder` (if exists and not example directory), 2. current working directory.
    pub fn dialog_directory(&self) -> PathBuf {
        if let Some(ref folder) = self.last_folder {
            let s = folder.to_string_lossy().replace('\\', "/");
            if folder.exists() && folder.is_dir() && s != "example" && !s.ends_with("/example") {
                return folder.clone();
            }
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }

    /// Record the parent directory of a selected file as `last_folder` and persist it.
    /// Does not store bundled example directories as `last_folder` to keep user projects clean.
    pub fn set_last_folder_from_path(&mut self, file_path: &std::path::Path) {
        if let Some(parent) = file_path.parent() {
            let s = parent.to_string_lossy().replace('\\', "/");
            if s == "example" || s == "./example" || s.ends_with("/example") {
                return;
            }
            if parent.exists() {
                self.last_folder = Some(parent.to_path_buf());
                self.save_settings();
            }
        }
    }

    /// Open file dialog for `.il`, `.json`, or `.ld` programs starting from `last_folder`.
    pub fn open_program_dialog(&mut self) {
        let dialog = rfd::FileDialog::new()
            .set_directory(self.dialog_directory())
            .add_filter("FX3U Instruction List & Projects (*.il, *.json, *.ld)", &["il", "json", "ld"]);
        if let Some(path) = dialog.pick_file() {
            self.set_last_folder_from_path(&path);
            let _ = self.open_path(&path);
        }
    }

    /// Load a `.il` / `.ld` / `.json` program from `path` into the active document
    /// and record it in the recent-files list. Shared by Open… and Open Recent.
    pub fn open_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Cannot read {}: {}", path.display(), e))?;
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            let doc = serde_json::from_str(&content)
                .map_err(|e| format!("Invalid project {}: {}", path.display(), e))?;
            self.doc = doc;
        } else {
            self.doc.load_from_il_str(&content)?;
        }
        self.doc.program.hardware = PlcTarget::from_hardware(&self.doc.program.hardware)
            .hardware_name()
            .to_string();
        self.sync_doc_io_mappings_from_hw_config();
        self.doc.file_path = Some(path.display().to_string());
        self.doc.is_dirty = false;
        self.is_example_template = false;
        self.clear_autosave_recovery();
        self.add_recent_file(&path.display().to_string());
        Ok(())
    }

    /// Record `path` at the top of File → Open Recent and persist settings.
    pub fn add_recent_file(&mut self, path: &str) {
        push_recent_file(&mut self.recent_files, path);
        self.save_settings();
    }

    /// Clear File → Open Recent.
    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
        self.save_settings();
    }

    /// Open a recent file. Prompts first if unsaved changes exist.
    pub fn request_open_recent(&mut self, path: String) {
        if self.doc.is_dirty {
            self.pending_action = Some(PendingAction::OpenRecent(path));
        } else {
            self.open_recent_file(&path);
        }
    }

    /// Open a recent file now; a file that can no longer be read is dropped from the list.
    fn open_recent_file(&mut self, path: &str) {
        let p = std::path::Path::new(path);
        if self.open_path(p).is_ok() {
            self.set_last_folder_from_path(p);
        } else if !p.exists() {
            self.recent_files.retain(|r| r != path);
            self.save_settings();
        }
    }

    /// Copy the selected elements to the internal clipboard and (as `FXLADDER-ELEM:` JSON)
    /// to the system clipboard. Returns false if nothing is selected.
    pub fn copy_selected_elements(&mut self, ctx: &egui::Context) -> bool {
        let els = self.doc.copy_selected();
        if els.is_empty() {
            return false;
        }
        if let Ok(json) = serde_json::to_string(&els) {
            ctx.copy_text(format!("{}{}", CLIPBOARD_ELEM_PREFIX, json));
        }
        self.clipboard = els;
        true
    }

    /// Copy then delete the selected elements (one undo step for the delete).
    pub fn cut_selected_elements(&mut self, ctx: &egui::Context) -> bool {
        if self.copy_selected_elements(ctx) {
            self.doc.delete_selected_element();
            true
        } else {
            false
        }
    }

    /// Paste elements after the current selection (or append to the selected network).
    ///
    /// `system_text` is the system clipboard content (from `egui::Event::Paste`); if it holds
    /// `FXLADDER-ELEM:` (or legacy `LADUINO-ELEM:`) JSON it is used, otherwise the internal clipboard is pasted.
    /// Returns the ids of the pasted top-level elements.
    pub fn paste_clipboard_elements(&mut self, system_text: Option<&str>) -> Vec<u64> {
        let els = system_text
            .and_then(parse_clipboard_elements)
            .unwrap_or_else(|| self.clipboard.clone());
        if els.is_empty() {
            return Vec::new();
        }
        let pos = if self.doc.selected_ids().is_empty() {
            InsertPosition::AppendRung
        } else {
            InsertPosition::Right
        };
        self.doc.paste_elements(&els, pos)
    }

    /// Edit → Copy Network: snapshot the selected rung.
    pub fn copy_selected_network(&mut self) {
        self.copied_rung = self
            .doc
            .selected_rung_idx
            .and_then(|i| self.doc.program.rungs.get(i).cloned());
    }

    /// Edit → Paste Network Below: insert the copied rung snapshot (or duplicate the selected one).
    pub fn paste_network_below(&mut self) {
        if let Some(idx) = self.doc.selected_rung_idx {
            if let Some(rung) = self.copied_rung.clone() {
                self.doc.paste_rung(&rung, idx + 1);
            } else {
                self.doc.copy_rung_at(idx, idx + 1);
            }
        }
    }

    /// Open the Find window (Ctrl+F), pre-filling the query from the selected element.
    pub fn open_find(&mut self) {
        if !self.find.open && self.find.query.is_empty() {
            if let Some(el) = self.doc.selected_element() {
                self.find.query = el.name.clone();
            }
        }
        self.find.open = true;
        self.find.request_focus = true;
    }

    /// Jump to the next (`delta = 1`) / previous (`delta = -1`) Find result (F3 / Shift+F3).
    pub fn find_step(&mut self, delta: isize) {
        self.find.refresh(&self.doc);
        if let Some(i) = self.find.step(delta) {
            self.goto_find_result(i);
        }
    }

    /// Select the element of Find result `i` and scroll the canvas to its network.
    pub fn goto_find_result(&mut self, i: usize) {
        if let Some(hit) = self.find.results.get(i).cloned() {
            self.jump_to_element(hit.rung_idx, hit.elem_id);
        }
    }

    /// Select an element by `(rung_idx, elem_id)` and scroll the canvas to its network.
    pub fn jump_to_element(&mut self, rung_idx: usize, elem_id: u64) {
        self.doc.set_single_selection(Some(rung_idx), elem_id);
        self.canvas.scroll_to_rung(&self.doc, rung_idx);
    }

    /// Path to the auto-save crash recovery file in the same directory as `settings.json`.
    pub fn autosave_recovery_path() -> Option<PathBuf> {
        let cfg = AppSettings::config_path();
        cfg.parent().map(|dir| dir.join("autosave_recovery.json"))
    }

    /// Periodically auto-save the active program when dirty (>= 60 s since last autosave).
    pub fn maybe_autosave(&mut self) {
        if !self.autosave_enabled
            || !self.doc.is_dirty
            || self.last_autosave_time.elapsed().as_secs() < 60
        {
            return;
        }
        if let Some(path) = Self::autosave_recovery_path() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&self.doc.program) {
                if std::fs::write(&path, json).is_ok() {
                    self.last_autosave_time = Instant::now();
                }
            }
        }
    }

    /// Remove the crash-recovery autosave file (if present) and reset recovery state.
    pub fn clear_autosave_recovery(&mut self) {
        if let Some(path) = self
            .pending_recovery_path
            .take()
            .or_else(Self::autosave_recovery_path)
        {
            if let Err(e) = std::fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    let _ = e;
                }
            }
        }
        self.show_recovery_dialog = false;
    }

    /// Render the crash-recovery modal window when an autosave recovery file is pending.
    pub fn render_recovery_modal(&mut self, ctx: &egui::Context) {
        if !self.show_recovery_dialog {
            return;
        }
        let palette = self.theme.palette();
        let mut do_restore = false;
        let mut do_discard = false;

        Window::new("Crash Recovery — Unsaved Program Found")
            .order(egui::Order::Foreground)
            .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Orange))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(440.0)
            .max_width(480.0)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);

                dialog_style::draw_dialog_header(
                    ui,
                    palette,
                    DialogAccent::Orange,
                    "AUTO-SAVE",
                    "Recover Unsaved Program",
                    Some("An auto-saved backup from a previous session was found."),
                );

                dialog_style::dialog_status_banner(
                    ui,
                    palette,
                    DialogAccent::Orange,
                    "Previous session closed unexpectedly",
                    Some(
                        "You can restore the auto-saved ladder program or discard the backup and start fresh.",
                    ),
                );

                ui.separator();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(dialog_style::primary_button(
                                "Restore Unsaved Program",
                                palette,
                                DialogAccent::Orange,
                                185.0,
                            ))
                            .clicked()
                        {
                            do_restore = true;
                        }
                        if ui
                            .add(dialog_style::secondary_button("Discard", palette, 90.0))
                            .clicked()
                        {
                            do_discard = true;
                        }
                    });
                });
            });

        if do_restore {
            if let Some(path) = self.pending_recovery_path.clone() {
                match std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|s| serde_json::from_str::<fxladder_core::LadderProgram>(&s).ok())
                {
                    Some(program) => {
                        self.doc.program = program;
                        self.doc.clear_element_selection();
                        self.doc.selected_rung_idx = None;
                        self.sync_doc_io_mappings_from_hw_config();
                        self.doc.is_dirty = true;
                        self.is_example_template = false;
                        self.canvas.rejection_toast = Some((
                            "Restored auto-saved program from previous session".to_string(),
                            ctx.input(|i| i.time),
                        ));
                    }
                    None => {
                        self.canvas.rejection_toast = Some((
                            "Failed to parse auto-save recovery file".to_string(),
                            ctx.input(|i| i.time),
                        ));
                    }
                }
            }
            self.clear_autosave_recovery();
        } else if do_discard {
            self.clear_autosave_recovery();
        }
    }

    /// Save current ladder program to `.il` file, defaulting to `last_folder`. Returns true if saved.
    pub fn save_program_dialog(&mut self) -> bool {
        let mut dialog = rfd::FileDialog::new()
            .set_directory(self.dialog_directory())
            .add_filter("FX3U Instruction List (*.il)", &["il"]);
        if let Some(ref current_path) = self.doc.file_path {
            let path = std::path::Path::new(current_path);
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.ends_with(".il") {
                    dialog = dialog.set_file_name(name);
                } else if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    dialog = dialog.set_file_name(format!("{}.il", stem));
                }
            }
        }
        if let Some(path) = dialog.save_file() {
            self.set_last_folder_from_path(&path);
            let il_text = self.doc.export_to_il_str();
            if std::fs::write(&path, il_text).is_ok() {
                self.doc.file_path = Some(path.display().to_string());
                self.doc.is_dirty = false;
                self.is_example_template = false;
                self.clear_autosave_recovery();
                self.add_recent_file(&path.display().to_string());
                return true;
            }
        }
        false
    }

    /// Save current project to `.json` file, defaulting to `last_folder`. Returns true if saved.
    pub fn save_as_json_dialog(&mut self) -> bool {
        let mut dialog = rfd::FileDialog::new()
            .set_directory(self.dialog_directory())
            .add_filter("FXLadder Studio JSON Project (*.json)", &["json"]);
        if let Some(ref current_path) = self.doc.file_path {
            let path = std::path::Path::new(current_path);
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                dialog = dialog.set_file_name(format!("{}.json", stem));
            }
        }
        if let Some(path) = dialog.save_file() {
            self.set_last_folder_from_path(&path);
            if let Ok(json) = serde_json::to_string_pretty(&self.doc) {
                if std::fs::write(&path, json).is_ok() {
                    self.doc.file_path = Some(path.display().to_string());
                    self.doc.is_dirty = false;
                    self.is_example_template = false;
                    self.clear_autosave_recovery();
                    self.add_recent_file(&path.display().to_string());
                    return true;
                }
            }
        }
        false
    }

    /// Quick-save directly to existing file_path if known; otherwise open Save dialog. Returns true if saved.
    pub fn save_or_save_as(&mut self) -> bool {
        // If current document is a demo/example template, do not overwrite original template. Prompt Save dialog.
        if self.is_example_file() {
            return self.save_program_dialog();
        }

        if let Some(current_path) = self.doc.file_path.clone() {
            let path = std::path::Path::new(&current_path);
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Ok(json) = serde_json::to_string_pretty(&self.doc) {
                    if std::fs::write(path, json).is_ok() {
                        self.doc.is_dirty = false;
                        self.is_example_template = false;
                        self.clear_autosave_recovery();
                        self.add_recent_file(&current_path);
                        return true;
                    }
                }
            } else {
                let il_text = self.doc.export_to_il_str();
                if std::fs::write(path, il_text).is_ok() {
                    self.doc.is_dirty = false;
                    self.is_example_template = false;
                    self.clear_autosave_recovery();
                    self.add_recent_file(&current_path);
                    return true;
                }
            }
        }
        self.save_program_dialog()
    }

    /// Import IEC 61131-3 IL code into active document, defaulting to `last_folder`.
    pub fn import_il_dialog(&mut self) {
        let dialog = rfd::FileDialog::new()
            .set_directory(self.dialog_directory())
            .add_filter("FX3U Instruction List (*.il, *.ld)", &["il", "ld"]);
        if let Some(path) = dialog.pick_file() {
            self.set_last_folder_from_path(&path);
            if let Ok(content) = std::fs::read_to_string(&path) {
                let _ = self.doc.load_from_il_str(&content);
                self.doc.program.hardware = PlcTarget::from_hardware(&self.doc.program.hardware)
                    .hardware_name()
                    .to_string();
                self.sync_doc_io_mappings_from_hw_config();
                self.doc.file_path = Some(path.display().to_string());
                self.doc.is_dirty = false;
                self.is_example_template = false;
            }
        }
    }

    /// Export IEC 61131-3 IL code, defaulting to `last_folder`.
    pub fn export_il_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_directory(self.dialog_directory())
            .add_filter("FX3U Instruction List (*.il)", &["il"]);
        if let Some(ref current_path) = self.doc.file_path {
            let path = std::path::Path::new(current_path);
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                dialog = dialog.set_file_name(name);
            }
        }
        if let Some(path) = dialog.save_file() {
            self.set_last_folder_from_path(&path);
            let il_text = self.doc.export_to_il_str();
            let _ = std::fs::write(&path, il_text);
        }
    }

    /// Export the current ladder program as a standalone vector SVG schematic.
    pub fn export_svg_dialog(&mut self) {
        let dialog = rfd::FileDialog::new()
            .set_directory(self.dialog_directory())
            .add_filter("SVG Schematic", &["svg"])
            .set_file_name("ladder_schematic.svg");
        if let Some(path) = dialog.save_file() {
            self.set_last_folder_from_path(&path);
            let title = self
                .doc
                .file_path
                .as_ref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .and_then(|n| n.to_str())
                .map(|s| format!("FXLadder Studio — {}", s))
                .unwrap_or_else(|| {
                    if self.doc.program.title.trim().is_empty() {
                        "FXLadder Studio Schematic".to_string()
                    } else {
                        self.doc.program.title.clone()
                    }
                });
            let svg = fxladder_core::export_program_to_svg(
                &self.doc.program,
                &fxladder_core::SvgExportOptions {
                    title,
                    include_symbol_table: true,
                    dark_theme: false,
                },
            );
            match std::fs::write(&path, svg) {
                Ok(()) => {
                    let msg = format!(
                        "Exported SVG schematic to {}",
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("ladder_schematic.svg")
                    );
                    self.canvas.rejection_toast = Some((msg, self.last_ui_time));
                }
                Err(e) => {
                    let msg = format!("SVG export failed: {}", e);
                    self.canvas.rejection_toast = Some((msg, self.last_ui_time));
                }
            }
        }
    }

    /// Request creating a new program. Prompts if unsaved changes exist.
    pub fn request_new_program(&mut self) {
        if self.doc.is_dirty {
            self.pending_action = Some(PendingAction::NewProgram);
        } else {
            self.new_program();
        }
    }

    /// Request opening another program. Prompts if unsaved changes exist.
    pub fn request_open_program(&mut self) {
        if self.doc.is_dirty {
            self.pending_action = Some(PendingAction::OpenProgram);
        } else {
            self.open_program_dialog();
        }
    }

    /// Request importing an IL file. Prompts if unsaved changes exist.
    pub fn request_import_il(&mut self) {
        if self.doc.is_dirty {
            self.pending_action = Some(PendingAction::ImportIl);
        } else {
            self.import_il_dialog();
        }
    }

    /// Request uploading & decompiling program from connected PLC. Prompts if unsaved changes exist.
    pub fn request_upload_from_plc(&mut self) {
        if self.doc.is_dirty {
            self.pending_action = Some(PendingAction::UploadFromPlc);
        } else {
            self.transmit_bytecode_to_plc(fxladder_core::PlcSerialCommand::UploadProgram);
        }
    }

    /// Request loading an example program. Prompts if unsaved changes exist.
    pub fn request_load_example(&mut self, path_str: String) {
        if self.doc.is_dirty {
            self.pending_action = Some(PendingAction::LoadExample(path_str));
        } else {
            self.load_example_file(&path_str);
        }
    }

    /// Request exiting the application. Prompts if unsaved changes exist.
    pub fn request_exit(&mut self, ctx: &egui::Context) {
        if self.doc.is_dirty && !self.allow_exit {
            self.pending_action = Some(PendingAction::ExitApp);
        } else {
            self.allow_exit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Load example file directly into document.
    pub fn load_example_file(&mut self, path_str: &str) {
        let content = std::fs::read_to_string(path_str)
            .or_else(|_| std::fs::read_to_string(format!("../../{}", path_str)))
            .or_else(|_| {
                if let Ok(exe) = std::env::current_exe() {
                    let mut cur = exe.parent();
                    while let Some(dir) = cur {
                        let candidate = dir.join(path_str);
                        if candidate.exists() {
                            if let Ok(c) = std::fs::read_to_string(&candidate) {
                                return Ok(c);
                            }
                        }
                        cur = dir.parent();
                    }
                }
                Err(std::io::Error::new(std::io::ErrorKind::NotFound, "not found"))
            });
        if let Ok(c) = content {
            let _ = self.doc.load_from_il_str(&c);
            self.doc.program.hardware = PlcTarget::from_hardware(&self.doc.program.hardware)
                .hardware_name()
                .to_string();
            self.sync_doc_io_mappings_from_hw_config();
            self.doc.file_path = Some(path_str.to_string());
            self.doc.is_dirty = false;
            self.is_example_template = true;
        }
    }

    /// Execute the pending action after user chose to save or discard unsaved changes.
    pub fn execute_pending_action(&mut self, ctx: &egui::Context) {
        if let Some(action) = self.pending_action.take() {
            match action {
                PendingAction::NewProgram => {
                    self.new_program();
                }
                PendingAction::OpenProgram => {
                    self.open_program_dialog();
                }
                PendingAction::ImportIl => {
                    self.import_il_dialog();
                }
                PendingAction::UploadFromPlc => {
                    self.transmit_bytecode_to_plc(fxladder_core::PlcSerialCommand::UploadProgram);
                }
                PendingAction::LoadExample(path_str) => {
                    self.load_example_file(&path_str);
                }
                PendingAction::OpenRecent(path_str) => {
                    self.open_recent_file(&path_str);
                }
                PendingAction::ExitApp => {
                    self.allow_exit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    /// Render Unsaved Changes modal dialog with Save, Don't Save, and Cancel options.
    pub fn render_unsaved_changes_modal(&mut self, ctx: &egui::Context) {
        let palette = self.theme.palette();
        let is_demo = self.is_example_file();
        let file_name = self.doc.file_path.as_deref().map(|p| {
            std::path::Path::new(p)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(p)
        }).unwrap_or("Untitled Program");

        let action_desc = match self.pending_action.as_ref() {
            Some(PendingAction::NewProgram) => "creating a new program",
            Some(PendingAction::OpenProgram) => "opening another program",
            Some(PendingAction::ImportIl) => "importing an IL file",
            Some(PendingAction::UploadFromPlc) => "reading the program from PLC",
            Some(PendingAction::LoadExample(_)) => "loading an example",
            Some(PendingAction::OpenRecent(_)) => "opening a recent program",
            Some(PendingAction::ExitApp) => "closing the application",
            None => "",
        };

        let mut do_save = false;
        let mut do_discard = false;
        let mut do_cancel = false;

        egui::Window::new("Unsaved Changes")
            .order(egui::Order::Foreground)
            .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Orange))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(450.0)
            .max_width(480.0)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                let prompt_title = if is_demo {
                    format!("Save modified example \"{}\" as a new file?", file_name)
                } else {
                    format!("Save changes to \"{}\"?", file_name)
                };
                let prompt_subtext = if is_demo {
                    format!(
                        "This example has unsaved changes. Save it to a new file before {}?",
                        action_desc
                    )
                } else {
                    format!(
                        "Your changes will be lost if you don't save them before {}.",
                        action_desc
                    )
                };

                dialog_style::draw_dialog_header(
                    ui,
                    palette,
                    DialogAccent::Orange,
                    "UNSAVED",
                    &prompt_title,
                    Some(&prompt_subtext),
                );

                ui.add_space(4.0);
                ui.separator();

                ui.horizontal(|ui| {
                    let discard_btn =
                        dialog_style::danger_outline_button("Don't Save", palette, 96.0);
                    if ui.add(discard_btn).clicked() {
                        do_discard = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let save_text = if is_demo { "Save As..." } else { "Save" };
                        let save_btn = dialog_style::primary_button(
                            save_text,
                            palette,
                            DialogAccent::Orange,
                            92.0,
                        );
                        if ui.add(save_btn).clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            do_save = true;
                        }

                        let cancel_btn = dialog_style::secondary_button("Cancel", palette, 78.0);
                        if ui.add(cancel_btn).clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            do_cancel = true;
                        }
                    });
                });
            });

        if do_save {
            if self.save_or_save_as() {
                self.execute_pending_action(ctx);
            } else {
                // User cancelled the file save dialog; reset pending action so modal doesn't get trapped
                self.pending_action = None;
            }
        } else if do_discard {
            self.doc.is_dirty = false;
            self.execute_pending_action(ctx);
        } else if do_cancel {
            self.pending_action = None;
        }
    }

    /// Render Industrial Safety Confirmation Dialog before switching to live Online Hardware Debug mode.
    pub fn render_online_safety_modal(&mut self, ctx: &egui::Context) {
        let palette = self.theme.palette();
        let target_name = self.plc_target().mcu_name();
        let port_display = self.com_port_display();

        let mut do_continue = false;
        let mut do_cancel = false;

        egui::Window::new("Live Hardware Safety Warning")
            .order(egui::Order::Foreground)
            .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Orange))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(470.0)
            .max_width(490.0)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

                dialog_style::draw_dialog_header(
                    ui,
                    palette,
                    DialogAccent::Orange,
                    "SAFETY",
                    "Entering Live Hardware Online Mode",
                    Some(&format!("Target: {} on {}", target_name, port_display)),
                );

                dialog_style::dialog_section_card(ui, palette, None, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("• Actuators, valves, and motors may respond immediately to RUN/STOP commands.")
                                .size(11.0)
                                .color(palette.text_primary),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new("• Force I/O overrides ladder logic and drives hardware output pins directly.")
                                .size(11.0)
                                .color(palette.text_primary),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new("• Ensure personnel are clear and Emergency Stop (E-Stop) controls are accessible.")
                                .size(11.0)
                                .color(palette.text_primary),
                        )
                        .wrap(),
                    );
                });

                ui.add_space(4.0);
                ui.separator();

                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let proceed_btn = dialog_style::primary_button(
                            "Proceed to Online Mode",
                            palette,
                            DialogAccent::Orange,
                            172.0,
                        );
                        if ui.add(proceed_btn).clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            do_continue = true;
                        }

                        let cancel_btn = dialog_style::secondary_button("Cancel", palette, 78.0);
                        if ui.add(cancel_btn).clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            do_cancel = true;
                        }
                    });
                });
            });

        if do_continue {
            self.show_online_safety_dialog = false;
            self.online_safety_acknowledged = true;
            self.set_work_mode(WorkMode::OnlineDebug);
        } else if do_cancel {
            self.show_online_safety_dialog = false;
        }
    }

    /// Signal the FX Online Monitor worker to stop and wait (up to 500 ms) until it has
    /// closed its serial port handle and exited, preventing overlapping serial transactions.
    pub fn start_online_monitoring(&mut self) {
        if self.online_mode {
            return;
        }
        self.online_mode = true;
        if !self.online_target_hw {
            self.doc.set_online_mode(true);
        } else {
            self.doc.set_online_mode(false);
            self.doc.clear_conduction();
        }

        if self.online_target_hw {
            self.sync_online_poll_plan();
            if !self.plc_conn.is_connected()
                && !self.plc_conn.state().is_connecting_or_reconnecting()
            {
                let cfg = self.plc_connection_config();
                self.plc_conn.connect(cfg);
            }
            self.plc_conn.set_polling(true);
            self.online_status_text = format!(
                "Connecting to {} ({})...",
                self.plc_target().mcu_name(),
                self.com_port_display()
            );
        } else {
            // Local Simulator mode
            if self.doc.simulator.state == SimState::Stopped {
                self.doc.simulator.state = SimState::Running;
            }
            self.online_status_text = "Online (Sim)".to_string();
        }
    }

    pub fn stop_online_monitoring(&mut self) {
        self.online_mode = false;
        self.plc_conn.set_polling(false);
        self.last_telemetry_rx = None;
        self.doc.set_online_mode(false);
        self.online_status_text = if self.plc_conn.is_connected() {
            self.plc_conn.state().short_label()
        } else {
            "Offline".to_string()
        };
    }

    /// Returns true if Hardware Online Monitoring is currently receiving live packets within the heartbeat window (3000ms).
    pub fn is_hw_online_connected(&self) -> bool {
        self.online_mode
            && self.online_target_hw
            && self
                .last_telemetry_rx
                .map_or(false, |t| t.elapsed() < Duration::from_millis(3000))
    }

    /// Request switching to a new work mode. If switching to `OnlineDebug` and safety has not been acknowledged,
    /// opens the Safety Warning Confirmation Dialog first.
    pub fn request_work_mode(&mut self, mode: WorkMode) {
        if mode == WorkMode::OnlineDebug && !self.online_safety_acknowledged {
            self.show_online_safety_dialog = true;
            return;
        }
        self.set_work_mode(mode);
    }

    /// Switch between the 3 primary IDE modes (`Edit`, `Simulator`, `OnlineDebug`).
    pub fn set_work_mode(&mut self, mode: WorkMode) {
        if self.work_mode == mode {
            return;
        }
        match mode {
            WorkMode::Edit => {
                if self.online_mode {
                    self.stop_online_monitoring();
                }
                if self.doc.simulator.is_active() {
                    self.doc.stop_simulation();
                }
                self.online_target_hw = false;
                self.work_mode = WorkMode::Edit;
                self.save_settings();
                // Restore right panel to Property inspector if it was auto-switched to I/O Monitor
                if self.right_panel_tab == 2 {
                    self.right_panel_tab = 0;
                }
            }
            WorkMode::Simulator => {
                if self.online_mode {
                    self.stop_online_monitoring();
                }
                self.online_target_hw = false;
                self.work_mode = WorkMode::Simulator;
                self.active_tool = ActiveTool::Select;
                if self.doc.simulator.state == SimState::Stopped {
                    self.doc.toggle_simulation();
                }
                self.save_settings();
                // Auto-switch right panel to I/O Monitor so user can toggle inputs & see LEDs
                if self.right_panel_tab == 0 {
                    self.right_panel_tab = 2;
                }
            }
            WorkMode::OnlineDebug => {
                self.stop_factory_io_bridge();
                if self.doc.simulator.is_active() {
                    self.doc.stop_simulation();
                }
                self.online_target_hw = true;
                self.work_mode = WorkMode::OnlineDebug;
                self.active_tool = ActiveTool::Select;
                if !self.online_mode {
                    self.start_online_monitoring();
                }
                self.save_settings();
                // Auto-switch right panel to I/O Monitor so user can see live Hardware I/O & Force controls
                if self.right_panel_tab == 0 {
                    self.right_panel_tab = 2;
                }
            }
        }
    }

    /// Force a bit operand by direct address name (e.g. `X0`, `Y0`, `M0`) in Local Simulator
    pub fn force_bit_by_name(&mut self, addr_str: &str, val: bool) {
        let clean = addr_str.trim().to_ascii_uppercase();
        if let Some((vm_addr, region, _name)) =
            fxladder_core::parse_direct_address(&clean, false)
        {
            if matches!(region, "X" | "Y" | "M") {
                self.doc.simulator.set_var_value(&clean, val);
                self.force_bit(vm_addr, val);
                return;
            }
        }
        self.doc.simulator.set_var_value(&clean, val);
    }

    /// Release force override on a bit operand by direct address name in Local Simulator
    pub fn unforce_bit_by_name(&mut self, addr_str: &str) {
        let clean = addr_str.trim().to_ascii_uppercase();
        if let Some((vm_addr, region, _name)) =
            fxladder_core::parse_direct_address(&clean, false)
        {
            if matches!(region, "X" | "Y" | "M") {
                self.unforce_bit(vm_addr);
            }
        }
    }

    /// Toggle RUN/STOP mode for either local simulator or hardware PLC.
    pub fn toggle_run_mode(&mut self) {
        if self.work_mode == WorkMode::OnlineDebug || (self.online_mode && self.online_target_hw) {
            self.work_mode = WorkMode::OnlineDebug;
            self.online_target_hw = true;
            if !self.online_mode {
                self.start_online_monitoring();
            }
            if self.plc_remote_running {
                self.stop_run_mode();
            } else {
                self.transmit_bytecode_to_plc(fxladder_core::PlcSerialCommand::RunStopControl);
            }
        } else if self.work_mode == WorkMode::Edit {
            self.set_work_mode(WorkMode::Simulator);
        } else {
            self.doc.toggle_simulation();
        }
    }

    /// Execute a single scan step on either local simulator or hardware PLC.
    pub fn single_step_mode(&mut self) {
        if self.work_mode == WorkMode::OnlineDebug || (self.online_mode && self.online_target_hw) {
            self.work_mode = WorkMode::OnlineDebug;
            self.online_target_hw = true;
            if !self.online_mode {
                self.start_online_monitoring();
            }
            self.transmit_bytecode_to_plc(fxladder_core::PlcSerialCommand::StepPlc);
        } else {
            if self.work_mode == WorkMode::Edit {
                self.online_target_hw = false;
                self.work_mode = WorkMode::Simulator;
                self.active_tool = ActiveTool::Select;
                if self.right_panel_tab == 0 {
                    self.right_panel_tab = 2;
                }
            }
            self.doc.single_step_simulation(self.doc.simulator.cycle_time_ms);
        }
    }

    /// Stop execution and safely turn off outputs for either local simulator or hardware PLC.
    pub fn stop_run_mode(&mut self) {
        if self.work_mode == WorkMode::OnlineDebug || (self.online_mode && self.online_target_hw) {
            self.plc_remote_running = false;
            self.doc.simulator.remote_running = false;
            self.doc.clear_conduction();
            self.transmit_bytecode_to_plc(fxladder_core::PlcSerialCommand::StopPlc);
        } else {
            self.doc.stop_simulation();
        }
    }

    /// Reset simulation/PLC execution.
    pub fn reset_run_mode(&mut self) {
        if self.work_mode == WorkMode::OnlineDebug || (self.online_mode && self.online_target_hw) {
            self.plc_remote_running = false;
            self.doc.simulator.remote_running = false;
            self.doc.clear_conduction();
            self.transmit_bytecode_to_plc(fxladder_core::PlcSerialCommand::StopPlc);
        } else {
            self.doc.reset_simulation();
        }
    }

    /// Force a digital bit (Input X, Output Y, or Marker M) in Local Simulator
    pub fn force_bit(&mut self, addr: u8, val: bool) {
        self.doc.force_bit(addr, val);
    }

    /// Release force override on a digital bit in Local Simulator
    pub fn unforce_bit(&mut self, addr: u8) {
        self.doc.unforce_bit(addr);
    }

    /// Release all active force overrides across all bits in Local Simulator
    pub fn clear_all_forces(&mut self) {
        self.doc.clear_all_forces();
    }

    /// Check if a bit address is forced
    pub fn is_bit_forced(&self, addr: u8) -> Option<bool> {
        self.doc.is_bit_forced(addr)
    }

    /// Direct write a 32-bit integer value into a Data Register (`D0..`) in Local Simulator
    pub fn write_word_register(&mut self, addr: u8, val: i32) {
        self.doc.write_word_register(addr, val);
    }

    pub fn toggle_online_mode(&mut self) {
        if self.work_mode == WorkMode::OnlineDebug || self.online_mode {
            self.set_work_mode(WorkMode::Edit);
        } else {
            self.request_work_mode(WorkMode::OnlineDebug);
        }
    }

    pub fn set_online_target_hw(&mut self, is_hw: bool) {
        if self.online_target_hw == is_hw {
            return;
        }
        self.online_target_hw = is_hw;
        if is_hw {
            self.doc.stop_simulation();
            self.latest_snapshot = None;
            self.last_telemetry_rx = None;
        }
        if self.online_mode {
            self.stop_online_monitoring();
            self.start_online_monitoring();
            self.work_mode = if is_hw {
                WorkMode::OnlineDebug
            } else {
                WorkMode::Simulator
            };
        } else if !is_hw && self.doc.simulator.is_active() {
            self.work_mode = WorkMode::Simulator;
        }
        self.save_settings();
    }

    pub fn save_settings(&self) {
        self.current_settings().save();
    }

    pub fn set_theme(&mut self, theme: AppTheme) {
        if self.theme != theme {
            self.theme = theme;
            self.save_settings();
        }
    }

    pub fn set_mouse_wheel_mode(&mut self, mode: crate::canvas::MouseWheelMode) {
        if self.mouse_wheel_mode != mode || self.canvas.wheel_mode != mode {
            self.mouse_wheel_mode = mode;
            self.canvas.wheel_mode = mode;
            self.save_settings();
        }
    }

    fn ensure_fonts_and_theme(&mut self, ctx: &egui::Context) {
        if !self.fonts_initialized {
            theme::configure_fonts(ctx);
            self.fonts_initialized = true;
        }
        if self.applied_theme != Some(self.theme) {
            let was_initialized = self.applied_theme.is_some();
            self.theme.apply_visuals(ctx);
            self.applied_theme = Some(self.theme);
            if was_initialized {
                self.save_settings();
            }
        }
    }

    pub fn new_program(&mut self) {
        if self.online_mode {
            self.stop_online_monitoring();
        }
        self.work_mode = WorkMode::Edit;
        self.latest_snapshot = None;
        self.online_status_text = "Offline".to_string();

        let active_hw = self.plc_target().hardware_name().to_string();
        self.doc.clear();
        self.doc.program.hardware = active_hw;
        self.sync_doc_io_mappings_from_hw_config();
        self.clear_autosave_recovery();

        self.is_example_template = false;
        self.elem_modal.close();
        self.show_code_export = false;
        self.code_export_copied_at = None;
        self.update_plc_status.clear();
        self.update_plc_is_error = false;

        self.canvas.context_menu_elem = None;
        self.canvas.context_menu_pos = None;
        self.canvas.drag_candidate = None;
        self.canvas.dragging_elem = None;
        self.canvas.dragging_tool = None;
        self.canvas.marquee_start = None;
        self.canvas.show_diagnostics_popover = false;
        self.canvas.rejection_toast = None;
        self.canvas.pending_debug_event = None;
        self.canvas.reset_view();

        self.active_tool = ActiveTool::Select;
        self.copied_rung = None;
        self.clipboard.clear();
        self.find = FindState::default();

        self.watch_rows.clear();
        self.watch_filter_text.clear();
        self.watch_new_addr.clear();
        self.watch_new_symbol.clear();

        self.component_filter.clear();
        self.special_reg_filter_text.clear();
        self.special_reg_filter_cat = 0;
    }

    pub fn open_config_for_selected(&mut self) {
        if let Some(el) = self.doc.selected_element().cloned() {
            let r_comment = self.doc.selected_rung_idx
                .and_then(|idx| self.doc.program.rungs.get(idx))
                .map(|r| r.comment.as_str())
                .unwrap_or("");
            self.elem_modal.open_for(&el, self.doc.selected_rung_idx, r_comment);
        }
    }
}

impl eframe::App for CanvasApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.last_ui_time = ui.input(|i| i.time);
        self.ensure_fonts_and_theme(ui.ctx());
        self.maybe_autosave();
        if self.online_mode && self.online_target_hw {
            self.sync_online_poll_plan();
        }
        let palette = self.theme.palette();

        // Intercept window close request when unsaved changes exist
        if ui.input(|i| i.viewport().close_requested()) {
            if self.doc.is_dirty && !self.allow_exit {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending_action = Some(PendingAction::ExitApp);
            } else {
                self.allow_exit = true;
            }
        }

        // Dynamic Window Title with Dirty Marker (*) and Demo indicator
        let file_title = if let Some(ref p) = self.doc.file_path {
            std::path::Path::new(p)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(p)
        } else {
            "Untitled"
        };
        let demo_tag = if self.is_example_file() { " [Demo]" } else { "" };
        let dirty_suffix = if self.doc.is_dirty { "*" } else { "" };
        let full_title = format!("FXLadder Studio - {}{}{}", file_title, demo_tag, dirty_suffix);
        if self.current_window_title != full_title {
            self.current_window_title = full_title.clone();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(full_title));
        }

        // Window size, position, and maximized state tracking
        self.frame_counter = self.frame_counter.saturating_add(1);
        if self.frame_counter > 5 {
            let (is_max, is_min, size, pos) = ui.input(|i| {
                let vp = i.viewport();
                (
                    vp.maximized,
                    vp.minimized.unwrap_or(false),
                    vp.inner_rect.map(|r| r.size()).or_else(|| {
                        let s = i.viewport_rect().size();
                        if s.x > 0.0 && s.y > 0.0 {
                            Some(s)
                        } else {
                            None
                        }
                    }),
                    vp.outer_rect.map(|r| [r.min.x, r.min.y]),
                )
            });

            if !is_min {
                if let Some(max) = is_max {
                    if max != self.window_maximized {
                        self.window_maximized = max;
                        self.window_state_dirty = true;
                        self.last_window_change = Some(Instant::now());
                    }
                }

                // Only record normal window size/position when NOT maximized
                if !self.window_maximized {
                    if let Some(s) = size {
                        if s.x >= 400.0 && s.y >= 300.0 {
                            let changed = match (self.window_width, self.window_height) {
                                (Some(w), Some(h)) => {
                                    (w - s.x).abs() >= 2.0 || (h - s.y).abs() >= 2.0
                                }
                                _ => true,
                            };
                            if changed {
                                self.window_width = Some(s.x);
                                self.window_height = Some(s.y);
                                self.window_state_dirty = true;
                                self.last_window_change = Some(Instant::now());
                            }
                        }
                    }

                    if let Some([px, py]) = pos {
                        if px >= 0.0 && py >= 0.0 && px < 10000.0 && py < 10000.0 {
                            let changed = match (self.window_pos_x, self.window_pos_y) {
                                (Some(x), Some(y)) => {
                                    (x - px).abs() >= 4.0 || (y - py).abs() >= 4.0
                                }
                                _ => true,
                            };
                            if changed {
                                self.window_pos_x = Some(px);
                                self.window_pos_y = Some(py);
                                self.window_state_dirty = true;
                                self.last_window_change = Some(Instant::now());
                            }
                        }
                    }
                }
            }
        }

        if self.window_state_dirty {
            if let Some(last) = self.last_window_change {
                if last.elapsed().as_millis() >= 1000 {
                    self.window_state_dirty = false;
                    self.save_settings();
                }
            }
        }

        // Factory I/O Modbus TCP Simulator bridge input sync (before scan; also updates LEDs while stopped)
        let factory_io_sim_active =
            self.work_mode == WorkMode::Simulator && self.factory_io_bridge.is_running();
        if factory_io_sim_active {
            self.sync_factory_io_inputs();
        }

        // Periodic simulation scan when Running (paused when Hardware Online Monitoring is active)
        if self.doc.simulator.state == SimState::Running && !(self.online_mode && self.online_target_hw) {
            let now = Instant::now();
            let elapsed = now.duration_since(self.last_sim_tick);
            let cycle_ms = self.doc.simulator.cycle_time_ms.max(5) as u128;
            if elapsed.as_millis() >= cycle_ms {
                let dt = elapsed.as_millis().min(100) as u32;
                self.doc.step_simulation(dt);
                self.last_sim_tick = now;
            }
            ui.ctx().request_repaint();
        }

        if factory_io_sim_active {
            self.sync_factory_io_outputs();
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }

        // Live Timing Chart / Waveform sampling when running Simulator or Online Debug
        let timing_active = self.timing_chart.open
            && ((self.work_mode == WorkMode::Simulator && self.doc.simulator.is_running())
                || (self.work_mode == WorkMode::OnlineDebug && self.online_mode));
        if timing_active && self.timing_chart.recording && !self.timing_chart.paused {
            let now = Instant::now();
            let elapsed = now.duration_since(self.last_timing_sample);
            if elapsed >= Duration::from_millis(40) {
                let dt = elapsed.as_secs_f64().min(0.1);
                self.timing_chart.sample_from_simulator(&self.doc.simulator, dt);
                self.last_timing_sample = now;
            }
            if !self.timing_chart.channels.is_empty() {
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            }
        }

        // Poll background Auto-Scan (FX1N / FX3U port/baud scanner)
        let scan_res_opt = self
            .plc_conn_scan_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(scan_res) = scan_res_opt {
            if let Ok(ref probe) = scan_res {
                self.com_port = probe.port.clone();
                self.baud_rate = probe.baud.to_string();
                self.plc_remote_running = probe.status.is_running();
                if self.auto_switch_target {
                    if let Some(det) = probe.identity.detected_series {
                        let det_target = crate::target::PlcTarget::from_series(det);
                        if self.plc_target() != det_target {
                            self.set_plc_target(det_target);
                            self.update_plc_is_error = false;
                            self.update_plc_status = format!(
                                "Auto-switched Target PLC to {} ({})",
                                det_target.mcu_name(),
                                probe.identity.short_label()
                            );
                        }
                    }
                }
                self.save_settings();
            }
            self.plc_conn_test_result = Some(scan_res);
            self.plc_conn_scan_in_progress = false;
            self.plc_conn_scan_rx = None;
            ui.ctx().request_repaint();
        }

        // Drain persistent PLC Connection Manager events (state changes + telemetry)
        let conn_events = self.plc_conn.poll_events();
        let had_conn_events = !conn_events.is_empty();
        for ev in conn_events {
            match ev {
                crate::plc_connection::PlcConnectionEvent::StateChanged(st) => {
                    match &st {
                        crate::plc_connection::PlcConnectionState::Connected(info) => {
                            self.plc_remote_running = info.status.is_running();
                            self.baud_rate = info.baud.to_string();
                            if !self.online_mode {
                                self.online_status_text = format!(
                                    "Connected ({} @ {} 7E1 · {})",
                                    info.port,
                                    info.baud,
                                    info.status.label()
                                );
                            }
                            if !info.port.is_empty()
                                && !self.com_port.trim().is_empty()
                                && !serial::normalize_port_name(&self.com_port)
                                    .is_some_and(|c| serial::same_port(&c, &info.port))
                            {
                                self.com_port = info.port.clone();
                            }
                            if self.auto_switch_target {
                                if let Some(det) = info.identity.detected_series {
                                    let det_target = crate::target::PlcTarget::from_series(det);
                                    if self.plc_target() != det_target {
                                        self.set_plc_target(det_target);
                                        self.save_settings();
                                        self.update_plc_is_error = false;
                                        self.update_plc_status = format!(
                                            "Auto-switched Target PLC to {} ({})",
                                            det_target.mcu_name(),
                                            info.identity.short_label()
                                        );
                                    }
                                }
                            }
                        }
                        crate::plc_connection::PlcConnectionState::Disconnected => {
                            self.plc_remote_running = false;
                            if !self.online_mode {
                                self.online_status_text = "Disconnected".to_string();
                            }
                        }
                        crate::plc_connection::PlcConnectionState::Connecting { .. }
                        | crate::plc_connection::PlcConnectionState::Reconnecting { .. }
                        | crate::plc_connection::PlcConnectionState::Error(_) => {
                            if !self.online_mode {
                                self.online_status_text = st.short_label();
                            }
                        }
                    }
                }
                crate::plc_connection::PlcConnectionEvent::Telemetry {
                    snapshot,
                    port,
                    status,
                } => {
                    self.plc_remote_running = status.is_running();
                    self.latest_snapshot = Some(snapshot);
                    self.last_telemetry_rx = Some(Instant::now());
                    if !port.is_empty()
                        && !self.com_port.trim().is_empty()
                        && !serial::normalize_port_name(&self.com_port)
                            .is_some_and(|c| serial::same_port(&c, &port))
                    {
                        self.com_port = port;
                    }
                }
                crate::plc_connection::PlcConnectionEvent::TransferProgress {
                    direction,
                    stage,
                    bytes_done,
                    bytes_total,
                    fraction,
                } => {
                    let clamped = fraction.clamp(0.0, 1.0);
                    if let Some(ref mut transfer) = self.plc_transfer {
                        transfer.direction = direction;
                        transfer.stage = stage;
                        transfer.bytes_done = bytes_done;
                        transfer.bytes_total = bytes_total;
                        transfer.fraction = clamped;
                    } else {
                        self.plc_transfer = Some(PlcTransferUiState {
                            direction,
                            stage,
                            bytes_done,
                            bytes_total,
                            fraction: clamped,
                            target_mcu: self.plc_target().mcu_name().to_string(),
                            compiled_warnings: Vec::new(),
                            started_at: Instant::now(),
                        });
                    }
                }
                crate::plc_connection::PlcConnectionEvent::DownloadFinished(res) => {
                    let transfer = self.plc_transfer.take();
                    let target_mcu = transfer
                        .as_ref()
                        .map(|t| t.target_mcu.clone())
                        .unwrap_or_else(|| self.plc_target().mcu_name().to_string());
                    let compiled_warnings = transfer
                        .map(|t| t.compiled_warnings)
                        .unwrap_or_default();
                    match res {
                        Ok(crate::plc_connection::WriteProgramOutcome::NeedsStopConfirm(
                            mode_label,
                        )) => {
                            self.plc_remote_running = mode_label == "RUN";
                            self.confirm_download_while_running = Some(mode_label.clone());
                            self.update_plc_is_error = false;
                            self.update_plc_status = format!(
                                "PLC is currently {} — confirmation required to STOP & write program",
                                mode_label
                            );
                        }
                        Ok(crate::plc_connection::WriteProgramOutcome::Written {
                            bytes_written,
                            port,
                            baud,
                            status_label,
                            remote_running,
                            warnings,
                        }) => {
                            self.plc_remote_running = remote_running;
                            let mut all_warnings = compiled_warnings;
                            all_warnings.extend(warnings);
                            let warn_suffix = if all_warnings.is_empty() {
                                String::new()
                            } else {
                                format!(" | Warning: {}", all_warnings.join(" "))
                            };
                            self.update_plc_is_error = false;
                            self.update_plc_status = format!(
                                "Downloaded & verified {} bytes to {} {} @ {} 7E1 — Status: {}{}",
                                bytes_written, target_mcu, port, baud, status_label, warn_suffix
                            );
                        }
                        Err(e) => {
                            self.update_plc_is_error = true;
                            self.update_plc_status =
                                format!("{} download failed: {}", target_mcu, e);
                        }
                    }
                }
                crate::plc_connection::PlcConnectionEvent::UploadFinished(res) => {
                    self.plc_transfer = None;
                    match res
                        .map_err(|e| format!("FX program upload failed: {}", e))
                        .and_then(|(raw, _port, _baud)| {
                            fxladder_core::decompile_fx_to_ladder(
                                &raw,
                                self.plc_target().hardware_name(),
                            )
                        }) {
                        Ok(ladder) => {
                            let n_rungs = ladder.rungs.len();
                            self.doc.push_undo_snapshot();
                            self.doc.program = ladder;
                            self.sync_doc_io_mappings_from_hw_config();
                            self.doc.selected_rung_idx = Some(0);
                            self.doc.selected_element_id = None;
                            self.doc.selected_element_ids.clear();
                            self.doc.file_path = None;
                            self.doc.is_dirty = true;
                            self.is_example_template = false;
                            if self.online_mode {
                                if let Some(snap) = self.latest_snapshot.clone() {
                                    self.doc.set_online_mode(true);
                                    self.doc.apply_online_snapshot(&snap);
                                } else {
                                    self.doc
                                        .simulator
                                        .evaluate_conduction_only(&mut self.doc.program);
                                }
                            }
                            self.update_plc_is_error = false;
                            self.update_plc_status = format!(
                                "Successfully uploaded & decompiled program from {} ({} Networks)",
                                self.plc_target().mcu_name(),
                                n_rungs
                            );
                        }
                        Err(e) => {
                            self.update_plc_is_error = true;
                            self.update_plc_status = format!("Upload from PLC failed: {}", e);
                        }
                    }
                }
            }
        }
        if had_conn_events || self.plc_conn.state().is_connecting_or_reconnecting() {
            ui.ctx().request_repaint();
        }
        if self.plc_transfer.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }

        // Online Monitoring Telemetry Polling (FX1N / FX3U Hardware or Virtual Simulator)
        if self.online_mode {
            if self.online_target_hw {
                let is_connected = self.is_hw_online_connected();

                if is_connected {
                    if let Some(ref snap) = self.latest_snapshot {
                        self.doc.set_online_mode(true);
                        self.doc.apply_online_snapshot(snap);
                        self.online_status_text = format!(
                            "Online ({} 7E1) | Poll #{} | {}",
                            self.plc_target().mcu_name(),
                            snap.scan_count,
                            if snap.running { "RUN" } else { "STOP" }
                        );
                        if snap.running {
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                        }
                    }
                } else {
                    // Disconnected or waiting for hotplug reconnection: clear conduction for safety
                    self.doc.set_online_mode(false);
                    self.doc.clear_conduction();
                    self.online_status_text = format!(
                        "Waiting for {} ({}) - Auto-reconnecting...",
                        self.plc_target().mcu_name(),
                        self.com_port_display()
                    );
                }
            } else {
                let snap = self.doc.capture_status_snapshot();
                self.online_status_text = format!(
                    "Online (Sim) | Scan #{} | {}",
                    snap.scan_count,
                    if snap.running { "RUN" } else { "STOP" }
                );
                self.latest_snapshot = Some(snap);
            }
            ui.ctx().request_repaint();
        }

        let any_modal_open = self.elem_modal.is_open
            || self.show_about
            || self.show_settings
            || self.show_code_export
            || self.show_update_plc
            || self.show_online_safety_dialog
            || self.confirm_download_while_running.is_some()
            || self.show_plc_parameter_dialog
            || self.confirm_param_write_while_running.is_some()
            || self.show_plc_rtc_dialog
            || self.show_plc_connection_dialog
            || self.show_factory_io_dialog
            || self.updater.show_window
            || self.pending_action.is_some()
            || self.plc_transfer.is_some();

        self.updater.poll();

        // Global Keyboard Shortcuts (Ctrl+N / Ctrl+Z / Ctrl+Y work anytime; Arrow/Enter/Del/F5 when not typing & modal closed)
        if !any_modal_open {
            let new_shortcut = ui.input(|i| {
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::N)
            });
            let open_shortcut = ui.input(|i| {
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::O)
            });
            let save_shortcut = ui.input(|i| {
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::S)
            });
            let undo_shortcut = ui.input(|i| {
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z)
            });
            let redo_shortcut = ui.input(|i| {
                (i.modifiers.command && i.key_pressed(egui::Key::Y))
                    || (i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::Z))
            });
            let is_edit_mode = self.work_mode == WorkMode::Edit;
            if new_shortcut {
                self.request_new_program();
            } else if open_shortcut {
                self.request_open_program();
            } else if save_shortcut {
                self.save_or_save_as();
            } else if undo_shortcut && is_edit_mode {
                self.doc.undo();
            } else if redo_shortcut && is_edit_mode {
                self.doc.redo();
            }

            // Find (Ctrl+F) and F3 / Shift+F3 work even while typing in the Find box
            if ui.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::F)) {
                self.open_find();
            }
            if ui.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::B)) {
                self.toggle_left_panel();
            }
            if ui.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::B)) {
                self.toggle_right_panel();
            }
            if ui.input(|i| i.key_pressed(egui::Key::F3)) {
                let back = ui.input(|i| i.modifiers.shift);
                if !self.find.query.is_empty() {
                    self.find_step(if back { -1 } else { 1 });
                } else {
                    self.open_find();
                }
            }

            if !ui.ctx().egui_wants_keyboard_input() {
                // Element clipboard: egui-winit turns Ctrl+C / Ctrl+X / Ctrl+V into Copy / Cut / Paste
                // events (no key_pressed for C/X/V), so listen for the events instead.
                let clip_events: Vec<egui::Event> = ui.input(|i| {
                    i.events
                        .iter()
                        .filter(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)))
                        .cloned()
                        .collect()
                });
                for ev in clip_events {
                    match ev {
                        egui::Event::Copy => {
                            self.copy_selected_elements(ui.ctx());
                        }
                        egui::Event::Cut if is_edit_mode => {
                            self.cut_selected_elements(ui.ctx());
                        }
                        egui::Event::Paste(text) if is_edit_mode => {
                            self.paste_clipboard_elements(Some(&text));
                        }
                        _ => {}
                    }
                }
                if is_edit_mode
                    && ui.input(|i| {
                        i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)
                    })
                {
                    self.doc.delete_selected_element();
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                    self.doc.select_neighbor_element(-1);
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                    self.doc.select_neighbor_element(1);
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    self.doc.select_neighbor_rung(-1);
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    self.doc.select_neighbor_rung(1);
                }
                if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A)) {
                    self.doc.select_all_elements();
                }
                if is_edit_mode && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.open_config_for_selected();
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.doc.clear_element_selection();
                    self.active_tool = ActiveTool::Select;
                }
                let has_sel = !self.doc.selected_element_ids.is_empty() || self.doc.selected_element_id.is_some();
                if is_edit_mode && has_sel {
                    if ui.input(|i| !i.modifiers.command && !i.modifiers.ctrl && i.key_pressed(egui::Key::P)) {
                        let next_id = self.doc.program.alloc_id();
                        let new_elem = self.active_tool.create_default_element(next_id)
                            .unwrap_or_else(|| fxladder_core::LadderElement::new_contact(next_id, "X0", "PAR", fxladder_core::ContactMode::NormallyOpen));
                        self.doc.insert_parallel_to_selection(new_elem, false);
                    }
                    if ui.input(|i| !i.modifiers.command && !i.modifiers.ctrl && i.key_pressed(egui::Key::S)) {
                        let next_id = self.doc.program.alloc_id();
                        let new_elem = self.active_tool.create_default_element(next_id)
                            .unwrap_or_else(|| fxladder_core::LadderElement::new_contact(next_id, "X0", "SER", fxladder_core::ContactMode::NormallyOpen));
                        self.doc.insert_series_to_selection(new_elem, true);
                    }
                }
                if ui.input(|i| i.key_pressed(egui::Key::F5)) {
                    if ui.input(|i| i.modifiers.shift) {
                        self.reset_run_mode();
                    } else {
                        self.toggle_run_mode();
                    }
                }
                if ui.input(|i| i.key_pressed(egui::Key::F6)) {
                    self.single_step_mode();
                }
                if ui.input(|i| i.key_pressed(egui::Key::F7) || (i.modifiers.command && i.key_pressed(egui::Key::M))) {
                    self.toggle_online_mode();
                }
            }
        }

        let modal_open = any_modal_open;

        // 1. Top Menu Bar
        Panel::top("top_menu_bar")
            .frame(egui::Frame::side_top_panel(ui.style()).fill(palette.chrome_bg))
            .show(ui, |ui| {
                if modal_open {
                    ui.disable();
                }
                menu_bar::render(ui, self);
            });

        // 2. Top Toolbar
        Panel::top("top_toolbar")
            .frame(egui::Frame::side_top_panel(ui.style()).fill(palette.chrome_bg))
            .show(ui, |ui| {
                if modal_open {
                    ui.disable();
                }
                toolbar::render(ui, self);
            });

        // 3. Bottom Status Bar
        Panel::bottom("bottom_status_bar")
            .frame(egui::Frame::side_top_panel(ui.style()).fill(palette.chrome_bg))
            .show(ui, |ui| {
                if modal_open {
                    ui.disable();
                }
                status_bar::render(ui, self);
            });

        // 4. Left Panel: Ladder Tools & Components (Dual-ID preserves dragged width across collapse)
        if self.show_left_panel {
            Panel::left("left_tools_panel")
                .resizable(!modal_open)
                .default_size(240.0)
                .min_size(200.0)
                .max_size(340.0)
                .show(ui, |ui| {
                    if modal_open {
                        ui.disable();
                    }
                    left_panel::render(ui, self);
                });
        } else {
            Panel::left("left_tools_rail")
                .resizable(false)
                .default_size(28.0)
                .min_size(28.0)
                .max_size(28.0)
                .frame(
                    egui::Frame::side_top_panel(ui.style())
                        .fill(palette.chrome_bg)
                        .inner_margin(egui::Margin::symmetric(3, 6)),
                )
                .show(ui, |ui| {
                    if modal_open {
                        ui.disable();
                    }
                    left_panel::render_collapsed_rail(ui, self);
                });
        }

        // 5. Right Panel: Elements List, Inspector, and Input/Output Ports (Dual-ID preserves dragged width)
        if self.show_right_panel {
            Panel::right("right_properties_panel")
                .resizable(!modal_open)
                .default_size(330.0)
                .min_size(260.0)
                .max_size(650.0)
                .show(ui, |ui| {
                    if modal_open {
                        ui.disable();
                    }
                    right_panel::render(ui, self);
                });
        } else {
            Panel::right("right_properties_rail")
                .resizable(false)
                .default_size(34.0)
                .min_size(34.0)
                .max_size(34.0)
                .frame(
                    egui::Frame::side_top_panel(ui.style())
                        .fill(palette.chrome_bg)
                        .inner_margin(egui::Margin::symmetric(3, 6)),
                )
                .show(ui, |ui| {
                    if modal_open {
                        ui.disable();
                    }
                    right_panel::render_collapsed_rail(ui, self);
                });
        }

        let mut open_hw_settings = false;
        let mut request_mode_change: Option<WorkMode> = None;

        // Keep work_mode synchronized if simulator or online_mode was changed externally
        if self.online_mode && self.online_target_hw {
            self.work_mode = WorkMode::OnlineDebug;
        } else if self.doc.simulator.is_active() && self.work_mode == WorkMode::Edit {
            self.work_mode = WorkMode::Simulator;
        }

        // 7. Central Panel: Interactive Ladder Diagram Canvas
        CentralPanel::default()
            .frame(
                egui::Frame::central_panel(ui.style())
                    .inner_margin(0.0)
                    .fill(palette.canvas_bg),
            )
            .show(ui, |ui| {
                if modal_open {
                    ui.disable();
                }
                ui.set_clip_rect(ui.max_rect());
                self.canvas.is_edit_mode = self.work_mode == WorkMode::Edit;
                self.canvas.is_online_hw_mode = self.work_mode == WorkMode::OnlineDebug;
                self.canvas.wheel_mode = self.mouse_wheel_mode;
                if let Some(elem_id) = self.canvas.show(
                    ui,
                    &mut self.doc,
                    &mut self.active_tool,
                    self.insert_pos,
                    palette,
                ) {
                    if let Some(el) = self.doc.element_by_id(elem_id).cloned() {
                        let r_comment = self.doc.selected_rung_idx
                            .and_then(|idx| self.doc.program.rungs.get(idx))
                            .map(|r| r.comment.as_str())
                            .unwrap_or("");
                        self.elem_modal.open_for(&el, self.doc.selected_rung_idx, r_comment);
                    }
                }

                // Floating Live Online Monitoring Telemetry HUD
                if self.online_mode || self.work_mode == WorkMode::OnlineDebug {
                    let max_rect = ui.max_rect();
                    let hud_w = 304.0;
                    let hud_h = 74.0;
                    let hud_x = (max_rect.center().x - hud_w * 0.5).max(max_rect.min.x + 8.0);
                    let hud_pos = egui::pos2(hud_x, max_rect.max.y - hud_h - 18.0);
                    let hud_rect = egui::Rect::from_min_size(hud_pos, egui::vec2(hud_w, hud_h));

                    let painter = ui.painter();
                    let is_hw = self.online_target_hw;
                    let is_hw_conn = !is_hw || self.is_hw_online_connected();
                    let glow_color = if !is_hw_conn {
                        palette.accent_warn
                    } else if is_hw {
                        palette.accent_ok
                    } else {
                        palette.accent_heading
                    };
                    painter.rect_filled(hud_rect, egui::CornerRadius::same(8), palette.banner_bg.gamma_multiply(0.95));
                    painter.rect_stroke(
                        hud_rect,
                        egui::CornerRadius::same(8),
                        egui::Stroke::new(1.5, glow_color),
                        egui::StrokeKind::Inside,
                    );

                    let snap = self.latest_snapshot.as_ref();
                    let scan_txt = if is_hw && !is_hw_conn {
                        0
                    } else {
                        snap.map_or(0, |s| s.scan_count)
                    };
                    let is_run = is_hw_conn && snap.map_or(false, |s| s.running);
                    let acc_b = is_hw_conn && snap.map_or(false, |s| s.acc_bool);
                    let acc_w = if is_hw_conn { snap.map_or(0, |s| s.acc_word) } else { 0 };

                    let target_str = if is_hw { format!("{} MCU", self.plc_target().mcu_name()) } else { "Simulator".to_string() };
                    let (title_str, run_str, run_color) = if is_hw && !is_hw_conn {
                        (
                            format!("RECONNECTING: {}", target_str),
                            "WAITING USB",
                            palette.accent_warn,
                        )
                    } else {
                        (
                            format!("● ONLINE: {}", target_str),
                            if is_run { "● RUN" } else { "■ STOP" },
                            if is_run { palette.accent_ok } else { palette.accent_danger },
                        )
                    };

                    painter.text(
                        egui::pos2(hud_rect.min.x + 10.0, hud_rect.min.y + 15.0),
                        egui::Align2::LEFT_CENTER,
                        title_str,
                        egui::FontId::proportional(12.5),
                        palette.text_primary,
                    );
                    painter.text(
                        egui::pos2(hud_rect.max.x - 12.0, hud_rect.min.y + 15.0),
                        egui::Align2::RIGHT_CENTER,
                        run_str,
                        egui::FontId::monospace(11.5),
                        run_color,
                    );

                    painter.text(
                        egui::pos2(hud_rect.min.x + 10.0, hud_rect.min.y + 36.0),
                        egui::Align2::LEFT_CENTER,
                        format!("Scan: #{}", scan_txt),
                        egui::FontId::monospace(11.0),
                        palette.rung_text_dim,
                    );

                    painter.text(
                        egui::pos2(hud_rect.max.x - 12.0, hud_rect.min.y + 36.0),
                        egui::Align2::RIGHT_CENTER,
                        format!("ACC: Bit={} | Word={}", if acc_b { "1" } else { "0" }, acc_w),
                        egui::FontId::monospace(11.0),
                        if acc_b { palette.accent_ok } else { palette.accent_heading },
                    );

                    let (sig_text, sig_color) = if is_hw {
                        if is_hw_conn {
                            (
                                format!(
                                    "{} · {} @ {} 7E1",
                                    self.plc_target().mcu_name(),
                                    self.com_port_display(),
                                    serial::parse_baud(&self.baud_rate)
                                ),
                                palette.accent_ok,
                            )
                        } else {
                            (
                                format!("Waiting for {} (7E1)...", self.com_port_display()),
                                palette.accent_warn,
                            )
                        }
                    } else {
                        ("Local Virtual PLC Simulator".to_string(), palette.accent_heading)
                    };
                    painter.text(
                        egui::pos2(hud_rect.min.x + 10.0, hud_rect.min.y + 57.0),
                        egui::Align2::LEFT_CENTER,
                        sig_text,
                        egui::FontId::monospace(10.5),
                        sig_color,
                    );

                    if is_hw {
                        // Online Hardware Connected / Reconnecting Top Guidance Bar
                        let banner_pos = egui::pos2(
                            (max_rect.center().x - 290.0).max(max_rect.min.x + 12.0),
                            max_rect.min.y + 10.0,
                        );
                        egui::Area::new(egui::Id::unique("online_hw_guidance_banner"))
                            .order(egui::Order::Foreground)
                            .fixed_pos(banner_pos)
                            .interactable(!modal_open)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::NONE
                                    .fill(palette.banner_bg.gamma_multiply(0.95))
                                    .stroke(egui::Stroke::new(
                                        1.2,
                                        if is_hw_conn { palette.accent_ok } else { palette.accent_warn },
                                    ))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(10, 5))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if is_hw_conn {
                                                ui.label(
                                                    RichText::new(format!("ONLINE DEBUG ({})", self.plc_target().mcu_name()))
                                                        .color(palette.accent_ok)
                                                        .strong()
                                                        .size(11.0),
                                                );
                                                ui.separator();
                                                ui.label(
                                                    RichText::new("Click any element on canvas to Force ON/OFF on Hardware")
                                                        .color(palette.text_primary)
                                                        .size(11.0),
                                                );
                                            } else {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "WAITING FOR {} ({})...",
                                                        self.plc_target().mcu_name(),
                                                        self.com_port_display()
                                                    ))
                                                    .color(palette.accent_warn)
                                                    .strong()
                                                    .size(11.0),
                                                );
                                                if ui
                                                    .small_button(RichText::new("Port Settings").size(10.5))
                                                    .clicked()
                                                {
                                                    open_hw_settings = true;
                                                }
                                            }
                                            ui.add_space(6.0);
                                            if ui
                                                .small_button(
                                                    RichText::new("Exit Online")
                                                        .strong()
                                                        .color(palette.accent_heading),
                                                )
                                                .on_hover_text("Disconnect Online Monitoring and return to Edit Mode")
                                                .clicked()
                                            {
                                                request_mode_change = Some(WorkMode::Edit);
                                            }
                                        });
                                    });
                            });
                    }
                }
            });

        if let Some(ev) = self.canvas.pending_debug_event.take() {
            match ev {
                CanvasDebugEvent::ForceBit { addr, val } => {
                    self.force_bit_by_name(&addr, val);
                }
                CanvasDebugEvent::UnforceBit { addr } => {
                    self.unforce_bit_by_name(&addr);
                }
                CanvasDebugEvent::ClearAllForces => {
                    self.clear_all_forces();
                }
                CanvasDebugEvent::SwitchToEditMode { open_elem_id } => {
                    self.set_work_mode(WorkMode::Edit);
                    if let Some(elem_id) = open_elem_id {
                        if let Some(el) = self.doc.element_by_id(elem_id).cloned() {
                            let r_comment = self.doc.selected_rung_idx
                                .and_then(|idx| self.doc.program.rungs.get(idx))
                                .map(|r| r.comment.as_str())
                                .unwrap_or("");
                            self.elem_modal.open_for(&el, self.doc.selected_rung_idx, r_comment);
                        }
                    }
                }
            }
        }
        if let Some(new_mode) = request_mode_change {
            self.set_work_mode(new_mode);
        }
        if open_hw_settings {
            self.settings_tab = 1;
            self.show_settings = true;
        }

        // --- Full-Screen Frosted / Dimmed Modal Backdrop Shield for all In-App Dialogs ---
        if modal_open {
            crate::panels::element_dialog::draw_modal_backdrop(ui.ctx(), palette);
        }

        // --- Professional Element Configuration Modal Dialog ---
        self.elem_modal.show(ui.ctx(), &mut self.doc, palette);

        // --- About Dialog ---
        crate::panels::about_dialog::render_about_dialog(ui.ctx(), self);

        // --- Settings & Hardware Configuration Dialog ---
        if self.show_settings {
            if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                self.show_settings = false;
            }
            let mut open_settings = self.show_settings;
            let mut close_settings = false;
            let mut settings_changed = false;
            let max_w = (ui.ctx().content_rect().width() - 32.0).max(520.0);
            let target_w = 560.0_f32.min(max_w);
            Window::new("Settings")
                .order(egui::Order::Foreground)
                .open(&mut open_settings)
                .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Blue))
                .min_width(target_w)
                .default_width(target_w)
                .max_width(max_w)
                .resizable(true)
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    dialog_style::draw_dialog_header(
                        ui,
                        palette,
                        DialogAccent::Blue,
                        "CONFIG",
                        "Settings",
                        Some("Appearance, Schematic Style, Simulator & Serial Hardware"),
                    );
                    ui.add_space(6.0);

                    // Segmented 2-Tab Bar
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (idx, label) in [(0u8, "General"), (1u8, "Hardware")] {
                            let tab_btn = egui::Button::new(
                                RichText::new(label).strong().size(11.5),
                            )
                            .selected(self.settings_tab == idx)
                            .corner_radius(egui::CornerRadius::same(4));
                            if ui.add(tab_btn).clicked() {
                                self.settings_tab = idx;
                            }
                        }
                    });
                    ui.add_space(6.0);

                    // Tab Content Card
                    dialog_style::dialog_section_card(ui, palette, None, |ui| {
                        match self.settings_tab {
                            0 => {
                                egui::Grid::new("settings_general_grid")
                                    .num_columns(2)
                                    .min_col_width(120.0)
                                    .spacing([12.0, 8.0])
                                    .show(ui, |ui| {
                                        ui.label("UI Theme:");
                                        ui.horizontal_wrapped(|ui| {
                                            for t in AppTheme::ALL {
                                                if ui
                                                    .selectable_label(self.theme == t, t.label())
                                                    .clicked()
                                                {
                                                    self.theme = t;
                                                    settings_changed = true;
                                                }
                                            }
                                        });
                                        ui.end_row();

                                        ui.label("Schematic Style:");
                                        egui::ComboBox::from_id_salt("settings_schematic_style_combo")
                                            .selected_text(self.doc.schematic_style.label())
                                            .show_ui(ui, |ui| {
                                                for st in SchematicStyle::ALL {
                                                    let is_cur = self.doc.schematic_style == st;
                                                    if ui
                                                        .selectable_label(is_cur, st.label())
                                                        .on_hover_text(st.description())
                                                        .clicked()
                                                    {
                                                        self.doc.set_schematic_style(st);
                                                        settings_changed = true;
                                                    }
                                                }
                                            });
                                        ui.end_row();

                                        ui.label("Scan Cycle:");
                                        if ui
                                            .add(
                                                egui::DragValue::new(
                                                    &mut self.doc.simulator.cycle_time_ms,
                                                )
                                                .range(1..=1000)
                                                .suffix(" ms"),
                                            )
                                            .changed()
                                        {
                                            settings_changed = true;
                                        }
                                        ui.end_row();

                                        ui.label("Mouse Wheel:");
                                        ui.horizontal_wrapped(|ui| {
                                            for mode in crate::canvas::MouseWheelMode::ALL {
                                                let (short_name, tip) = match mode {
                                                    crate::canvas::MouseWheelMode::PlcIde => (
                                                        "PLC / IDE",
                                                        "Wheel = Vertical Scroll\nShift + Wheel = Horizontal Pan\nCtrl + Wheel = Zoom at Cursor",
                                                    ),
                                                    crate::canvas::MouseWheelMode::Cad => (
                                                        "CAD",
                                                        "Wheel = Zoom at Cursor\nShift + Wheel = Vertical Scroll\nCtrl + Wheel = Horizontal Pan",
                                                    ),
                                                };
                                                if ui
                                                    .selectable_label(
                                                        self.mouse_wheel_mode == mode,
                                                        short_name,
                                                    )
                                                    .on_hover_text(tip)
                                                    .clicked()
                                                {
                                                    self.mouse_wheel_mode = mode;
                                                    self.canvas.wheel_mode = mode;
                                                    settings_changed = true;
                                                }
                                            }
                                        });
                                        ui.end_row();
                                    });
                            }
                            _ => {
                                egui::Grid::new("settings_hardware_grid")
                                    .num_columns(2)
                                    .min_col_width(120.0)
                                    .spacing([12.0, 8.0])
                                    .show(ui, |ui| {
                                        ui.label("Target PLC:");
                                        let current_target = self.plc_target();
                                        let mut chosen_target = current_target;
                                        egui::ComboBox::from_id_salt("settings_target_plc_combo")
                                            .width(220.0)
                                            .selected_text(current_target.display_label())
                                            .show_ui(ui, |ui| {
                                                for candidate in PlcTarget::ALL {
                                                    let s = candidate.to_series();
                                                    let lbl = format!(
                                                        "{} (X0..X{:o}, M0..M{}, T0..T{})",
                                                        candidate.display_label(),
                                                        s.max_x_index(),
                                                        s.max_m_index(),
                                                        s.max_t_index(),
                                                    );
                                                    if ui
                                                        .selectable_label(
                                                            chosen_target == candidate,
                                                            lbl,
                                                        )
                                                        .clicked()
                                                    {
                                                        chosen_target = candidate;
                                                    }
                                                }
                                            });
                                        if chosen_target != current_target {
                                            self.set_plc_target(chosen_target);
                                            settings_changed = true;
                                        }
                                        ui.end_row();

                                        ui.label("Serial Port:");
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut self.com_port)
                                                        .desired_width(140.0)
                                                        .hint_text("Auto")
                                                        .font(egui::TextStyle::Monospace),
                                                )
                                                .changed()
                                            {
                                                settings_changed = true;
                                            }
                                            egui::ComboBox::from_id_salt(
                                                "settings_port_detect_combo",
                                            )
                                            .width(95.0)
                                            .selected_text(if self.com_port.trim().is_empty() {
                                                "Auto"
                                            } else {
                                                "Detect"
                                            })
                                            .show_ui(ui, |ui| {
                                                let ports = serial::list_ports_cached(
                                                    Duration::from_millis(1000),
                                                );
                                                let detected = serial::choose_plc_port(&ports);
                                                let auto_label = match &detected {
                                                    Some(p) => format!("Auto-detect ({})", p),
                                                    None => "Auto-detect".to_string(),
                                                };
                                                if ui
                                                    .selectable_value(
                                                        &mut self.com_port,
                                                        String::new(),
                                                        auto_label,
                                                    )
                                                    .changed()
                                                {
                                                    settings_changed = true;
                                                }
                                                ui.separator();
                                                if let Some(auto_port) = detected {
                                                    let target_mcu = self.plc_target().mcu_name();
                                                    if ui
                                                        .selectable_value(
                                                            &mut self.com_port,
                                                            auto_port.clone(),
                                                            format!("{} ({})", auto_port, target_mcu),
                                                        )
                                                        .changed()
                                                    {
                                                        settings_changed = true;
                                                    }
                                                    ui.separator();
                                                }
                                                for p in ports.iter().map(|p| p.display()) {
                                                    if ui
                                                        .selectable_value(
                                                            &mut self.com_port,
                                                            p.clone(),
                                                            &p,
                                                        )
                                                        .changed()
                                                    {
                                                        settings_changed = true;
                                                    }
                                                }
                                            });
                                        });
                                        ui.end_row();

                                        ui.label("Baud Rate:");
                                        egui::ComboBox::from_id_salt("baud_combo")
                                            .width(95.0)
                                            .selected_text(&self.baud_rate)
                                            .show_ui(ui, |ui| {
                                                for &b in serial::FX_BAUD_LABELS {
                                                    if ui
                                                        .selectable_value(
                                                            &mut self.baud_rate,
                                                            b.to_string(),
                                                            b,
                                                        )
                                                        .changed()
                                                    {
                                                        settings_changed = true;
                                                    }
                                                }
                                            });
                                        ui.end_row();
                                    });

                                let target = self.plc_target();
                                let series = target.to_series();
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Link: {} · Max {} steps ({} B) · X0..X{:o} / Y0..Y{:o} · M0..M{} · T0..T{} · C0..C{} · D0..D{}",
                                        target.link_description(),
                                        target.max_program_steps(),
                                        target.max_program_bytes(),
                                        series.max_x_index(),
                                        series.max_y_index(),
                                        series.max_m_index(),
                                        series.max_t_index(),
                                        series.max_c_index(),
                                        series.max_d_index(),
                                    ))
                                    .small()
                                    .color(palette.rung_text_dim),
                                );
                            }
                        }
                    });

                    // Pinned Bottom Footer
                    ui.add_space(6.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Auto-saved")
                                .small()
                                .color(palette.rung_text_dim),
                        )
                        .on_hover_text(format!(
                            "Settings file: {}",
                            AppSettings::config_path().display()
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(dialog_style::primary_button(
                                    "Done",
                                    palette,
                                    DialogAccent::Blue,
                                    82.0,
                                ))
                                .clicked()
                            {
                                close_settings = true;
                            }
                        });
                    });
                });

            if settings_changed {
                self.save_settings();
            }
            if !open_settings || close_settings {
                self.show_settings = false;
            }
        }

        // --- Mitsubishi FX IL Code Preview & Export Dialog ---
        if self.show_code_export {
            if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                self.show_code_export = false;
            }
            let mut open_code_export = self.show_code_export;
            let mut close_code_export = false;
            let code = self.doc.export_to_il_str();
            let line_count = code.lines().count();
            let target = self.plc_target();
            let max_w = (ui.ctx().content_rect().width() - 32.0).max(480.0);
            let target_w = 560.0_f32.min(max_w);

            Window::new(format!("Mitsubishi {} IL Code", target.mcu_name()))
                .order(egui::Order::Foreground)
                .open(&mut open_code_export)
                .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Blue))
                .min_width(target_w)
                .default_width(target_w)
                .max_width(max_w)
                .collapsible(false)
                .resizable(true)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

                    dialog_style::draw_dialog_header(
                        ui,
                        palette,
                        DialogAccent::Blue,
                        &format!("{} IL", target.mcu_name()),
                        &format!("Mitsubishi {} IL Code", target.mcu_name()),
                        Some(&format!("{} lines · {} Instruction List", line_count, target.display_label())),
                    );

                    dialog_style::dialog_section_card(ui, palette, None, |ui| {
                        egui::ScrollArea::both().max_height(320.0).show(ui, |ui| {
                            let mut text = code.as_str();
                            ui.add(
                                egui::TextEdit::multiline(&mut text)
                                    .code_editor()
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    });

                    ui.separator();

                    ui.horizontal(|ui| {
                        let just_copied = self
                            .code_export_copied_at
                            .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
                        if just_copied {
                            ui.ctx().request_repaint_after(Duration::from_millis(200));
                        }
                        let copy_label = if just_copied { "Copied!" } else { "Copy" };
                        if ui
                            .add(dialog_style::secondary_button(copy_label, palette, 72.0))
                            .clicked()
                        {
                            ui.ctx().copy_text(code.clone());
                            self.code_export_copied_at = Some(Instant::now());
                        }

                        if ui
                            .add(dialog_style::secondary_button("Save .il...", palette, 88.0))
                            .clicked()
                        {
                            let mut dialog = rfd::FileDialog::new()
                                .set_directory(self.dialog_directory())
                                .add_filter("FX3U Instruction List (*.il)", &["il"]);
                            if let Some(ref current_path) = self.doc.file_path {
                                let path = std::path::Path::new(current_path);
                                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                    dialog = dialog.set_file_name(format!("{}.il", stem));
                                }
                            }
                            if let Some(path) = dialog.save_file() {
                                self.set_last_folder_from_path(&path);
                                let _ = std::fs::write(path, &code);
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(dialog_style::secondary_button("Close", palette, 78.0))
                                .clicked()
                            {
                                close_code_export = true;
                            }
                        });
                    });
                });
            if !open_code_export || close_code_export {
                self.show_code_export = false;
                self.code_export_copied_at = None;
            }
        }

        // --- Update to PLC (Mitsubishi FX1N / FX3U 38400 7E1) Dialog ---
        if self.show_update_plc {
            if self.confirm_download_while_running.is_none()
                && self.plc_transfer.is_none()
                && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.show_update_plc = false;
            }
            let mut open_update_plc = self.show_update_plc;
            let mut close_update_plc = false;
            let mut open_plc_param = false;
            let mut settings_changed = false;
            let mut trigger_cmd: Option<fxladder_core::PlcSerialCommand> = None;
            let target = self.plc_target();
            let target_mcu = target.mcu_name();

            let val_report = fxladder_core::validate_program(&self.doc.program);
            let val_ok = val_report.can_compile();
            let val_first_err = val_report
                .issues
                .iter()
                .find(|i| i.severity == fxladder_core::ValidationSeverity::Error)
                .map(|first| {
                    format!(
                        "Validation Error ({} error(s)) — Rung {} [{}]: {}",
                        val_report.error_count(),
                        first.rung_idx + 1,
                        first.rule_id,
                        first.message
                    )
                });
            let fx_res = fxladder_core::compile_ladder_to_fx(&self.doc.program);
            let (fx_bytes_opt, fx_err, fx_warns) = match fx_res {
                Ok(c) => (Some(c.bytes), None, c.warnings),
                Err(e) => (None, Some(e), Vec::new()),
            };
            let can_download = val_ok && fx_bytes_opt.is_some();
            if can_download
                && self.update_plc_is_error
                && (self.update_plc_status.starts_with("Validation blocked")
                    || self.update_plc_status.contains("compile error"))
            {
                self.update_plc_status.clear();
                self.update_plc_is_error = false;
            }
            let used_bytes = fx_bytes_opt.as_ref().map_or(0, |b| b.len());
            let max_bytes = fxladder_core::FX_MAX_PROGRAM_BYTES;
            let port_exists = serial::configured_port_available(&self.com_port);

            let max_w = (ui.ctx().content_rect().width() - 32.0).max(500.0);
            let target_w = 560.0_f32.min(max_w);
            let win_title = format!("Update to PLC ({})", target_mcu);

            Window::new(&win_title)
                .id(egui::Id::unique("update_to_plc_window"))
                .order(egui::Order::Foreground)
                .open(&mut open_update_plc)
                .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Orange))
                .min_width(target_w)
                .default_width(target_w)
                .max_width(max_w)
                .resizable(true)
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

                    dialog_style::draw_dialog_header(
                        ui,
                        palette,
                        DialogAccent::Orange,
                        "TRANSFER",
                        &win_title,
                        Some("Compile Ladder, Transfer over 7E1, Verify Readback & Control RUN/STOP"),
                    );

                    // 1. Compact Connection Bar
                    dialog_style::dialog_section_card(ui, palette, None, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let status_color = if port_exists {
                                palette.accent_ok
                            } else {
                                palette.accent_danger
                            };
                            let (dot_rect, _) = ui.allocate_exact_size(
                                egui::vec2(8.0, 8.0),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .circle_filled(dot_rect.center(), 3.0, status_color);
                            ui.label(
                                RichText::new(if port_exists { "Connected" } else { "Offline" })
                                    .color(status_color)
                                    .strong()
                                    .size(11.5),
                            );
                            ui.separator();

                            ui.label(
                                RichText::new("PLC")
                                    .color(palette.rung_text_dim)
                                    .size(11.5),
                            );
                            let mut chosen_target = target;
                            egui::ComboBox::from_id_salt("update_plc_series_combo")
                                .width(64.0)
                                .selected_text(target_mcu)
                                .show_ui(ui, |ui| {
                                    for candidate in PlcTarget::ALL {
                                        if ui
                                            .selectable_label(
                                                chosen_target == candidate,
                                                candidate.mcu_name(),
                                            )
                                            .on_hover_text(candidate.display_label())
                                            .clicked()
                                        {
                                            chosen_target = candidate;
                                        }
                                    }
                                });
                            if chosen_target != target {
                                self.set_plc_target(chosen_target);
                                settings_changed = true;
                            }

                            ui.label(
                                RichText::new("Port")
                                    .color(palette.rung_text_dim)
                                    .size(11.5),
                            );
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.com_port)
                                        .hint_text("Auto")
                                        .desired_width(100.0)
                                        .font(egui::TextStyle::Monospace),
                                )
                                .changed()
                            {
                                settings_changed = true;
                            }
                            egui::ComboBox::from_id_salt("update_plc_port_combo")
                                .width(76.0)
                                .selected_text(if self.com_port.trim().is_empty() {
                                    "Auto"
                                } else {
                                    "Detect"
                                })
                                .show_ui(ui, |ui| {
                                    let ports =
                                        serial::list_ports_cached(Duration::from_millis(1000));
                                    let detected = serial::choose_plc_port(&ports);
                                    let auto_label = match &detected {
                                        Some(p) => format!("Auto-detect ({})", p),
                                        None => "Auto-detect".to_string(),
                                    };
                                    if ui
                                        .selectable_value(
                                            &mut self.com_port,
                                            String::new(),
                                            auto_label,
                                        )
                                        .changed()
                                    {
                                        settings_changed = true;
                                    }
                                    ui.separator();
                                    if let Some(auto_port) = detected {
                                        if ui
                                            .selectable_value(
                                                &mut self.com_port,
                                                auto_port.clone(),
                                                format!("{} ({})", auto_port, target_mcu),
                                            )
                                            .changed()
                                        {
                                            settings_changed = true;
                                        }
                                        ui.separator();
                                    }
                                    for p in ports.iter().map(|p| p.display()) {
                                        if ui
                                            .selectable_value(&mut self.com_port, p.clone(), &p)
                                            .changed()
                                        {
                                            settings_changed = true;
                                        }
                                    }
                                });

                            ui.label(
                                RichText::new("Baud")
                                    .color(palette.rung_text_dim)
                                    .size(11.5),
                            );
                            egui::ComboBox::from_id_salt("update_plc_baud_combo")
                                .width(70.0)
                                .selected_text(&self.baud_rate)
                                .show_ui(ui, |ui| {
                                    for &b in serial::FX_BAUD_LABELS {
                                        if ui
                                            .selectable_value(
                                                &mut self.baud_rate,
                                                b.to_string(),
                                                b,
                                            )
                                            .changed()
                                        {
                                            settings_changed = true;
                                        }
                                    }
                                });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (badge_text, badge_bg, badge_fg) =
                                        if self.plc_remote_running {
                                            (
                                                "RUNNING",
                                                egui::Color32::from_rgba_unmultiplied(
                                                    39, 174, 96, 36,
                                                ),
                                                palette.accent_ok,
                                            )
                                        } else {
                                            (
                                                "STOPPED",
                                                egui::Color32::from_rgba_unmultiplied(
                                                    231, 76, 60, 32,
                                                ),
                                                palette.accent_danger,
                                            )
                                        };
                                    egui::Frame::NONE
                                        .fill(badge_bg)
                                        .corner_radius(egui::CornerRadius::same(4))
                                        .inner_margin(egui::Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(badge_text)
                                                    .color(badge_fg)
                                                    .monospace()
                                                    .strong()
                                                    .size(10.5),
                                            );
                                        });
                                },
                            );
                        });
                    });

                    // 2. FX Program Summary & Capacity Bar
                    let fill_ratio = (used_bytes as f32 / max_bytes as f32).clamp(0.0, 1.0);
                    let cap_percent = (used_bytes as f32 / max_bytes as f32) * 100.0;
                    let bar_color = if !val_ok || fx_err.is_some() {
                        palette.accent_danger
                    } else if cap_percent >= 85.0 {
                        palette.accent_warn
                    } else {
                        palette.accent_ok
                    };

                    dialog_style::dialog_section_card(ui, palette, None, |ui| {
                        ui.horizontal(|ui| {
                            if can_download {
                                let summary = format!(
                                    "{}  ·  {}/{} B  ·  {} 7E1",
                                    target_mcu,
                                    used_bytes,
                                    max_bytes,
                                    serial::parse_baud(&self.baud_rate)
                                );
                                ui.label(
                                    RichText::new(summary)
                                        .monospace()
                                        .size(11.5)
                                        .color(palette.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{:.0}%", cap_percent))
                                                .monospace()
                                                .size(11.0)
                                                .color(palette.rung_text_dim),
                                        );
                                    },
                                );
                            } else if let Some(ref verr) = val_first_err {
                                ui.label(
                                    RichText::new(verr)
                                        .monospace()
                                        .size(11.0)
                                        .color(palette.accent_danger),
                                );
                            } else if let Some(ref err) = fx_err {
                                ui.label(
                                    RichText::new(format!("{} Compile Error: {}", target_mcu, err))
                                        .monospace()
                                        .size(11.0)
                                        .color(palette.accent_danger),
                                );
                            }
                        });

                        ui.add_space(5.0);
                        let (bar_rect, bar_resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 4.0),
                            egui::Sense::hover(),
                        );
                        let painter = ui.painter();
                        painter.rect_filled(bar_rect, 2.0, palette.canvas_bg);
                        if fill_ratio > 0.0 {
                            let fill_w = (bar_rect.width() * fill_ratio)
                                .max(2.0)
                                .min(bar_rect.width());
                            let fill_rect = egui::Rect::from_min_size(
                                bar_rect.min,
                                egui::vec2(fill_w, bar_rect.height()),
                            );
                            painter.rect_filled(fill_rect, 2.0, bar_color);
                        }
                        bar_resp.on_hover_text(format!(
                            "{} Program Capacity: {} / {} bytes ({:.1}%)",
                            target_mcu, used_bytes, max_bytes, cap_percent
                        ));

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "⚠ Writing while PLC is in RUN can immediately change physical outputs (Y0..Y17). Automatic readback verification is enabled.",
                            )
                            .size(10.5)
                            .color(palette.accent_warn),
                        );
                        for w in &fx_warns {
                            ui.label(
                                RichText::new(format!("⚠ {}", w))
                                    .size(10.5)
                                    .color(palette.accent_warn),
                            );
                        }
                    });

                    // 3. Status Banner
                    if !self.update_plc_status.is_empty() {
                        let (accent, title) = if self.update_plc_is_error {
                            (DialogAccent::Red, "Transfer Error")
                        } else {
                            (DialogAccent::Green, "Transfer Status")
                        };
                        dialog_style::dialog_status_banner(
                            ui,
                            palette,
                            accent,
                            title,
                            Some(&self.update_plc_status),
                        );
                    }

                    // 4. Collapsible FX Machine Code Hex Inspector
                    if let Some(ref raw_bytes) = fx_bytes_opt {
                        egui::CollapsingHeader::new(
                            RichText::new(format!("{} Machine Code ({} bytes)", target_mcu, raw_bytes.len()))
                                .small()
                                .strong()
                                .color(palette.rung_text_dim),
                        )
                        .id_salt("update_plc_fx_hex_collapse")
                        .default_open(false)
                        .show(ui, |ui| {
                            let hex_str = raw_bytes
                                .chunks(2)
                                .map(|c| {
                                    if c.len() == 2 {
                                        format!("{:02X} {:02X}", c[0], c[1])
                                    } else {
                                        format!("{:02X}", c[0])
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join("  ");
                            egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                                let mut view = hex_str;
                                ui.add(
                                    egui::TextEdit::multiline(&mut view)
                                        .code_editor()
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        });
                    }

                    // 4b. Optional PLC Parameter Header inclusion
                    ui.horizontal(|ui| {
                        ui.checkbox(
                            &mut self.include_plc_param_on_download,
                            RichText::new("Include PLC Parameter (0x8000–0x805B)").size(11.0),
                        )
                        .on_hover_text(
                            "Write project's 92-byte PLC Parameter Header alongside Ladder program",
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(RichText::new("PLC Parameter...").size(11.0))
                                .on_hover_text("Open PLC Parameter Header Editor (0x8000–0x805B)")
                                .clicked()
                            {
                                open_plc_param = true;
                            }
                        });
                    });

                    // 5. Action Bar
                    let transfer_busy = self.plc_transfer.is_some();
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !transfer_busy,
                                dialog_style::secondary_button("Read PLC", palette, 80.0),
                            )
                            .on_hover_text(format!("Read {} program from PLC and decompile to Ladder", target_mcu))
                            .clicked()
                        {
                            trigger_cmd = Some(fxladder_core::PlcSerialCommand::UploadProgram);
                        }

                        let mut run_btn = egui::Button::new(
                            RichText::new("RUN")
                                .size(11.5)
                                .strong()
                                .color(if self.plc_remote_running {
                                    palette.accent_ok
                                } else {
                                    palette.text_primary
                                }),
                        )
                        .fill(palette.card_bg)
                        .corner_radius(egui::CornerRadius::same(4))
                        .min_size(egui::vec2(54.0, 30.0));
                        if self.plc_remote_running {
                            run_btn = run_btn.stroke(egui::Stroke::new(1.0, palette.accent_ok));
                        } else {
                            run_btn = run_btn.stroke(egui::Stroke::new(1.0, palette.card_border));
                        }
                        if ui
                            .add_enabled(!transfer_busy, run_btn)
                            .on_hover_text(format!("Start {} PLC scan execution", target_mcu))
                            .clicked()
                        {
                            trigger_cmd = Some(fxladder_core::PlcSerialCommand::RunStopControl);
                        }

                        let mut stop_btn = egui::Button::new(
                            RichText::new("STOP")
                                .size(11.5)
                                .strong()
                                .color(if !self.plc_remote_running {
                                    palette.accent_danger
                                } else {
                                    palette.text_primary
                                }),
                        )
                        .fill(palette.card_bg)
                        .corner_radius(egui::CornerRadius::same(4))
                        .min_size(egui::vec2(58.0, 30.0));
                        if !self.plc_remote_running {
                            stop_btn =
                                stop_btn.stroke(egui::Stroke::new(1.0, palette.accent_danger));
                        } else {
                            stop_btn = stop_btn.stroke(egui::Stroke::new(1.0, palette.card_border));
                        }
                        if ui
                            .add_enabled(!transfer_busy, stop_btn)
                            .on_hover_text(format!("Stop {} PLC scan and turn off physical outputs", target_mcu))
                            .clicked()
                        {
                            self.plc_remote_running = false;
                            self.doc.simulator.remote_running = false;
                            self.doc.clear_conduction();
                            trigger_cmd = Some(fxladder_core::PlcSerialCommand::StopPlc);
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let upload_btn = dialog_style::primary_button(
                                "Download to PLC",
                                palette,
                                DialogAccent::Orange,
                                134.0,
                            );

                            let upload_hover = if transfer_busy {
                                "Transfer currently in progress...".to_string()
                            } else if can_download {
                                format!("Compile Ladder to {} machine code, write over 7E1, verify readback, and RUN", target_mcu)
                            } else if !val_ok {
                                "R20/R37: Fix all validation ERRORs before downloading to PLC".to_string()
                            } else {
                                format!("Download disabled: resolve {} compile error above first", target_mcu)
                            };

                            if ui
                                .add_enabled(can_download && !transfer_busy, upload_btn)
                                .on_hover_text(upload_hover)
                                .clicked()
                            {
                                trigger_cmd =
                                    Some(fxladder_core::PlcSerialCommand::DownloadProgram);
                            }

                            if ui
                                .add(dialog_style::secondary_button("Close", palette, 76.0))
                                .clicked()
                            {
                                close_update_plc = true;
                            }
                        });
                    });
                });

            if open_plc_param {
                self.open_plc_parameter_dialog();
            }
            if let Some(cmd) = trigger_cmd {
                self.transmit_bytecode_to_plc(cmd);
            }
            if settings_changed {
                self.save_settings();
            }
            if !open_update_plc || close_update_plc {
                self.show_update_plc = false;
            }
        }

        if self.pending_action.is_some() {
            self.render_unsaved_changes_modal(ui.ctx());
        }

        if self.show_online_safety_dialog {
            self.render_online_safety_modal(ui.ctx());
        }

        if let Some(mode_label) = self.confirm_download_while_running.clone() {
            let mut proceed = false;
            let mut cancel = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));

            Window::new("PLC Mode Warning — Confirm STOP & Write")
                .order(egui::Order::Foreground)
                .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Red))
                .collapsible(false)
                .resizable(false)
                .default_width(450.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);

                    dialog_style::draw_dialog_header(
                        ui,
                        palette,
                        DialogAccent::Red,
                        "STOP & WRITE",
                        "PLC Mode Warning",
                        Some(&format!(
                            "{} is currently in {} mode (not STOP)",
                            self.plc_target().display_label(),
                            mode_label
                        )),
                    );

                    dialog_style::dialog_status_banner(
                        ui,
                        palette,
                        DialogAccent::Orange,
                        "Physical Outputs Will Turn OFF During Transfer",
                        Some(
                            "To safely write the Ladder program, FXLadder Studio will STOP the PLC first (turning OFF all physical outputs Y0–Y17 during transfer), write and verify the program, and then restart RUN.",
                        ),
                    );

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let stop_write_btn = dialog_style::primary_button(
                                "Stop PLC & Write Program",
                                palette,
                                DialogAccent::Red,
                                178.0,
                            );
                            if ui.add(stop_write_btn).clicked() {
                                proceed = true;
                            }

                            if ui
                                .add(dialog_style::secondary_button("Cancel", palette, 80.0))
                                .clicked()
                            {
                                cancel = true;
                            }
                        });
                    });
                });

            if proceed {
                self.confirm_download_while_running = None;
                self.execute_download_to_plc(true);
            } else if cancel {
                self.confirm_download_while_running = None;
                self.update_plc_is_error = false;
                self.update_plc_status =
                    format!("Download cancelled — PLC remains in {}", mode_label);
            }
        }

        // PLC Parameter Header (0x8000–0x805B) Editor Modal
        crate::panels::plc_parameter_dialog::render_plc_parameter_dialog(&ui.ctx().clone(), self);

        // PLC Real-Time Clock (RTC D8013–D8019) Modal
        crate::panels::plc_rtc_dialog::render_plc_rtc_dialog(&ui.ctx().clone(), self);

        // PLC Diagnostics (D8004 / D8060–D8067) Modal
        crate::panels::plc_diagnostics_dialog::render(&ui.ctx().clone(), self);

        // Live Timing Chart / Signal Waveform Monitor
        crate::panels::timing_chart::render(&ui.ctx().clone(), self);

        // PLC Connection Setup Modal
        crate::panels::plc_connection_dialog::render_plc_connection_dialog(&ui.ctx().clone(), self);

        // Factory I/O — Modbus TCP Bridge Modal
        crate::panels::factory_io_dialog::render(&ui.ctx().clone(), self);

        if let Some(mode_label) = self.confirm_param_write_while_running.clone() {
            let mut proceed = false;
            let mut cancel = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));

            Window::new("PLC Mode Warning — Confirm STOP & Write Parameter")
                .order(egui::Order::Foreground)
                .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Red))
                .collapsible(false)
                .resizable(false)
                .default_width(450.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);

                    dialog_style::draw_dialog_header(
                        ui,
                        palette,
                        DialogAccent::Red,
                        "STOP & WRITE",
                        "PLC Mode Warning",
                        Some(&format!(
                            "{} is currently in {} mode (not STOP)",
                            self.plc_target().display_label(),
                            mode_label
                        )),
                    );

                    dialog_style::dialog_status_banner(
                        ui,
                        palette,
                        DialogAccent::Orange,
                        "Physical Outputs Will Turn OFF During Parameter Write",
                        Some(
                            "To safely write the 92-byte PLC Parameter Header (0x8000–0x805B), FXLadder Studio will STOP the PLC first (turning OFF all physical outputs Y0–Y17 during transfer), preserve the existing Ladder program, commit Flash, verify readback, and restart RUN.",
                        ),
                    );

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let stop_write_btn = dialog_style::primary_button(
                                "Stop PLC & Write Parameter",
                                palette,
                                DialogAccent::Red,
                                190.0,
                            );
                            if ui.add(stop_write_btn).clicked() {
                                proceed = true;
                            }

                            if ui
                                .add(dialog_style::secondary_button("Cancel", palette, 80.0))
                                .clicked()
                            {
                                cancel = true;
                            }
                        });
                    });
                });

            if proceed {
                self.confirm_param_write_while_running = None;
                self.execute_write_plc_parameter(true);
            } else if cancel {
                self.confirm_param_write_while_running = None;
                self.plc_param_is_error = false;
                self.plc_param_status =
                    format!("Parameter write cancelled — PLC remains in {}", mode_label);
            }
        }

        // Software Update & Release Manager modal
        crate::updater::render_update_dialog(&ui.ctx().clone(), self);

        // Floating (non-modal) Find / Replace window
        find_dialog::render(&ui.ctx().clone(), self);

        // Auto-save crash recovery modal
        self.render_recovery_modal(&ui.ctx().clone());

        // Real-time Upload / Download Transfer Progress Modal
        if let Some(transfer) = self.plc_transfer.clone() {
            let (accent, badge, title) = match transfer.direction {
                crate::plc_connection::TransferDirection::DownloadToPlc => {
                    (DialogAccent::Orange, "DOWNLOAD", "Downloading Program to PLC")
                }
                crate::plc_connection::TransferDirection::UploadFromPlc => {
                    (DialogAccent::Blue, "UPLOAD", "Uploading Program from PLC")
                }
            };
            let accent_color = accent.color(palette);
            let subtitle = format!(
                "{} · {} @ {} 7E1",
                transfer.target_mcu,
                self.com_port_display(),
                self.baud_rate
            );

            Window::new(title)
                .id(egui::Id::unique("plc_transfer_progress_window"))
                .order(egui::Order::Foreground)
                .frame(dialog_style::dialog_window_frame(palette, accent))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
                .min_width(420.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

                    dialog_style::draw_dialog_header(
                        ui,
                        palette,
                        accent,
                        badge,
                        title,
                        Some(&subtitle),
                    );

                    dialog_style::dialog_section_card(ui, palette, None, |ui| {
                        ui.label(
                            RichText::new(&transfer.stage)
                                .size(12.5)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.add(
                            egui::ProgressBar::new(transfer.fraction.clamp(0.0, 1.0))
                                .desired_height(20.0)
                                .show_percentage()
                                .animate(true)
                                .fill(accent_color),
                        );
                        ui.add_space(4.0);
                        let bytes_label = if transfer.bytes_total > 0 {
                            format!("{} / {} bytes", transfer.bytes_done, transfer.bytes_total)
                        } else {
                            format!("{} bytes read", transfer.bytes_done)
                        };
                        let elapsed_label =
                            format!("{:.1}s", transfer.started_at.elapsed().as_secs_f32());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(bytes_label)
                                    .monospace()
                                    .size(11.0)
                                    .color(palette.text_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(elapsed_label)
                                            .monospace()
                                            .size(11.0)
                                            .color(palette.rung_text_dim),
                                    );
                                },
                            );
                        });
                    });

                    ui.label(
                        RichText::new(
                            "Do not disconnect USB cable or power off PLC during transfer.",
                        )
                        .size(10.5)
                        .color(palette.rung_text_dim),
                    );
                });
        }
    }

    fn on_exit(&mut self) {
        self.stop_factory_io_bridge();
        self.clear_autosave_recovery();
        if self.window_state_dirty {
            self.window_state_dirty = false;
            self.save_settings();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_settings_theme_serialization() {
        for theme in AppTheme::ALL {
            for schematic_style in SchematicStyle::ALL {
                for mouse_wheel_mode in crate::canvas::MouseWheelMode::ALL {
                    let settings = AppSettings {
                        theme,
                        schematic_style,
                        show_il_code: false,
                        com_port: "ttyACM0".to_string(),
                        baud_rate: "57600".to_string(),
                        auto_reconnect: true,
                        auto_switch_target: true,
                        cycle_time_ms: 20,
                        hardware: "Arduino NANO".to_string(),
                        online_target_hw: true,
                        window_width: Some(1600.0),
                        window_height: Some(900.0),
                        window_maximized: true,
                        window_pos_x: Some(100.0),
                        window_pos_y: Some(50.0),
                        last_folder: Some(PathBuf::from("/tmp/projects")),
                        watch_rows: default_watch_rows(),
                        recent_files: vec!["/tmp/projects/a.il".to_string()],
                        update_use_custom_server: false,
                        update_repo_owner: default_update_repo_owner(),
                        update_repo_name: default_update_repo_name(),
                        update_custom_manifest_url: String::new(),
                        show_left_panel: false,
                        show_right_panel: true,
                        mouse_wheel_mode,
                        factory_io: crate::modbus_tcp::FactoryIoConfig {
                            role: crate::modbus_tcp::ModbusTcpRole::Server,
                            host: "0.0.0.0".to_string(),
                            port: 1502,
                            unit_id: 2,
                            poll_interval_ms: 25,
                            di_count: 24,
                            do_count: 16,
                            ai_count: 4,
                            ao_count: 4,
                            ai_reg_base: 120,
                            ao_reg_base: 220,
                            custom_mappings: Vec::new(),
                            ..crate::modbus_tcp::FactoryIoConfig::default()
                        },
                    };
                    let json = serde_json::to_string_pretty(&settings).unwrap();
                    let loaded: AppSettings = serde_json::from_str(&json).unwrap();
                    assert_eq!(loaded.theme, theme);
                    assert_eq!(loaded.schematic_style, schematic_style);
                    assert!(!loaded.show_il_code);
                    assert_eq!(loaded.com_port, "ttyACM0");
                    assert_eq!(loaded.baud_rate, "57600");
                    assert_eq!(loaded.cycle_time_ms, 20);
                    assert_eq!(loaded.hardware, "Arduino NANO");
                    assert_eq!(loaded.window_width, Some(1600.0));
                    assert_eq!(loaded.window_height, Some(900.0));
                    assert!(loaded.window_maximized);
                    assert_eq!(loaded.window_pos_x, Some(100.0));
                    assert_eq!(loaded.window_pos_y, Some(50.0));
                    assert_eq!(loaded.last_folder, Some(PathBuf::from("/tmp/projects")));
                    assert_eq!(loaded.show_left_panel, settings.show_left_panel);
                    assert_eq!(loaded.show_right_panel, settings.show_right_panel);
                    assert_eq!(loaded.mouse_wheel_mode, mouse_wheel_mode);
                    assert_eq!(loaded.factory_io, settings.factory_io);
                }
            }
        }
    }

    #[test]
    fn test_app_settings_default_com_port_is_auto() {
        let s = AppSettings::default();
        assert!(s.com_port.is_empty());
        assert_eq!(serial::normalize_port_name(&s.com_port), None);
        assert!(AppSettings::config_path().ends_with("settings.json"));
    }

    #[test]
    fn test_app_settings_backward_compatibility() {
        let legacy_json = r#"{
            "theme": "Dark",
            "schematic_style": "DinEuropean",
            "show_plclib_code": true,
            "com_port": "ttyUSB0",
            "baud_rate": "115200",
            "cycle_time_ms": 10,
            "hardware": "Arduino UNO"
        }"#;
        let loaded: AppSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(loaded.clamped_window_size(), (1280.0, 720.0));
        assert!(loaded.show_il_code);
        assert!(!loaded.window_maximized);
        assert_eq!(loaded.window_pos_x, None);
        assert_eq!(loaded.window_pos_y, None);
        assert_eq!(loaded.last_folder, None);
        assert!(loaded.show_left_panel);
        assert!(loaded.show_right_panel);
        assert!(loaded.auto_switch_target);
        assert_eq!(loaded.mouse_wheel_mode, crate::canvas::MouseWheelMode::PlcIde);
        assert_eq!(loaded.factory_io, crate::modbus_tcp::FactoryIoConfig::default());
        assert_eq!(loaded.factory_io.port, 1502);
        assert_eq!(loaded.factory_io.role, crate::modbus_tcp::ModbusTcpRole::Client);
    }

    #[test]
    fn test_side_panel_toggle_and_persistence() {
        let defaults = AppSettings::default();
        assert!(defaults.show_left_panel);
        assert!(defaults.show_right_panel);

        let mut app = sample_app();
        let orig_left = app.show_left_panel;
        let orig_right = app.show_right_panel;

        app.show_left_panel = true;
        app.show_right_panel = true;

        app.toggle_left_panel();
        assert!(!app.show_left_panel);
        assert!(app.show_right_panel);

        app.toggle_right_panel();
        assert!(!app.show_left_panel);
        assert!(!app.show_right_panel);

        let snap = app.current_settings();
        assert!(!snap.show_left_panel);
        assert!(!snap.show_right_panel);

        let json = serde_json::to_string_pretty(&snap).unwrap();
        let loaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert!(!loaded.show_left_panel);
        assert!(!loaded.show_right_panel);

        app.toggle_left_panel();
        app.toggle_right_panel();
        assert!(app.show_left_panel);
        assert!(app.show_right_panel);

        // Restore original user config values so running tests doesn't alter developer preferences
        if app.show_left_panel != orig_left || app.show_right_panel != orig_right {
            app.show_left_panel = orig_left;
            app.show_right_panel = orig_right;
            app.save_settings();
        }
    }

    #[test]
    fn test_canvas_with_scrollbars() {
        let ctx = egui::Context::default();
        let mut raw_input = egui::RawInput::default();
        raw_input.screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 700.0)));
        let mut output = ctx.run_ui(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut canvas = CanvasViewport::default();
                let mut doc = Document::default();
                for _ in 0..20 {
                    doc.add_rung();
                }
                let mut tool = ActiveTool::Select;
                let palette = AppTheme::Dark.palette();
                let _ = canvas.show(ui, &mut doc, &mut tool, InsertPosition::AppendRung, palette);
                let content_sz = canvas.compute_content_size(&doc, 1000.0);
                assert!(content_sz.y > 2000.0, "20 rungs should provide large scrollable content height");
            });
        });
        output.textures_delta.clear();
    }

    #[test]
    fn test_scrollbar_pointer_isolation() {
        let ctx = egui::Context::default();
        let mut raw_input = egui::RawInput::default();
        raw_input.screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 700.0)));
        raw_input.events.push(egui::Event::PointerMoved(egui::pos2(995.0, 300.0)));
        let mut output = ctx.run_ui(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut canvas = CanvasViewport::default();
                let mut doc = Document::default();
                for _ in 0..20 {
                    doc.add_rung();
                }
                let mut tool = ActiveTool::Select;
                let palette = AppTheme::Dark.palette();
                let clicked = canvas.show(ui, &mut doc, &mut tool, InsertPosition::AppendRung, palette);
                assert_eq!(clicked, None);
                assert_eq!(canvas.marquee_start, None);
            });
        });
        output.textures_delta.clear();
    }

    #[test]
    fn test_unsaved_changes_prompt_and_pending_action() {
        let mut app = CanvasApp::default();
        let ctx = egui::Context::default();

        // 1. Not dirty: request_new_program executes immediately without pending action
        app.doc.is_dirty = false;
        app.request_new_program();
        assert!(app.pending_action.is_none());

        // 2. Dirty: request_new_program sets PendingAction::NewProgram
        app.doc.is_dirty = true;
        app.request_new_program();
        assert_eq!(app.pending_action, Some(PendingAction::NewProgram));

        // 3. User chooses Don't Save / Discard: execute_pending_action resets state
        app.execute_pending_action(&ctx);
        assert!(app.pending_action.is_none());
        assert!(!app.doc.is_dirty);

        // 4. Dirty: request_import_il and request_upload_from_plc set PendingAction
        app.doc.is_dirty = true;
        app.request_import_il();
        assert_eq!(app.pending_action, Some(PendingAction::ImportIl));
        app.pending_action = None;

        app.request_upload_from_plc();
        assert_eq!(app.pending_action, Some(PendingAction::UploadFromPlc));
        app.pending_action = None;

        // 5. Dirty: request_exit sets PendingAction::ExitApp
        app.doc.is_dirty = true;
        app.request_exit(&ctx);
        assert_eq!(app.pending_action, Some(PendingAction::ExitApp));
        assert!(!app.allow_exit);

        // Discard / proceed exit
        app.execute_pending_action(&ctx);
        assert!(app.pending_action.is_none());
        assert!(app.allow_exit);
    }

    #[test]
    fn test_example_demo_file_save_and_exit_handling() {
        let mut app = CanvasApp::default();
        let ctx = egui::Context::default();

        // 1. Initial state
        assert!(!app.is_example_file());

        // 2. Load demo
        app.load_example_file("example/08_fx3u_demo_led_blink.il");
        assert!(app.is_example_file());
        assert!(app.is_example_template);
        // Ensure last_folder was not set to "example"
        assert_ne!(app.last_folder.as_ref().and_then(|p| p.to_str()), Some("example"));

        // 3. Not dirty immediately after loading demo
        assert!(!app.doc.is_dirty);

        // 4. User modifies demo (e.g. inserting an element)
        let new_id = app.doc.program.alloc_id();
        let new_elem = fxladder_core::LadderElement::new_contact(
            new_id,
            "X0",
            "TEST_IN",
            fxladder_core::ContactMode::NormallyOpen,
        );
        app.doc.insert_element(new_elem, fxladder_core::InsertPosition::AppendRung);
        assert!(app.doc.is_dirty);

        // 5. Exit requested while dirty -> intercepted with pending action ExitApp
        app.request_exit(&ctx);
        assert_eq!(app.pending_action, Some(PendingAction::ExitApp));
        assert!(!app.allow_exit);

        // 6. If user cancels save, pending_action is cleared so UI is not trapped
        app.pending_action = None;
        assert!(app.pending_action.is_none());
        assert!(!app.allow_exit);

        // 7. If user chooses Don't Save / Discard, exit proceeds
        app.pending_action = Some(PendingAction::ExitApp);
        app.doc.is_dirty = false;
        app.execute_pending_action(&ctx);
        assert!(app.pending_action.is_none());
        assert!(app.allow_exit);

        // 8. Creating new program resets example template flag
        app.new_program();
        assert!(!app.is_example_file());
        assert!(!app.is_example_template);
    }

    #[test]
    fn test_online_target_switching_logic() {
        let mut app = CanvasApp::default();

        // 1. Initial default state
        app.set_online_target_hw(false);
        assert!(!app.online_target_hw);

        // 2. Start simulation in simulator mode
        app.doc.simulator.state = SimState::Running;
        assert_eq!(app.doc.simulator.state, SimState::Running);

        // 3. Switch to Hardware target: should stop simulator and clear snapshots
        app.set_online_target_hw(true);
        assert!(app.online_target_hw);
        assert_eq!(app.doc.simulator.state, SimState::Stopped);
        assert!(app.latest_snapshot.is_none());

        // 4. Redundant call should be a no-op
        app.set_online_target_hw(true);
        assert!(app.online_target_hw);

        // 5. Online mode transitions
        app.set_online_target_hw(false);
        app.start_online_monitoring();
        assert!(app.online_mode);
        assert_eq!(app.online_status_text, "Online (Sim)");
        assert_eq!(app.doc.simulator.state, SimState::Running);

        // Switch target to HW while Online
        app.set_online_target_hw(true);
        assert!(app.online_mode);
        assert!(app.online_target_hw);
        assert_eq!(app.doc.simulator.state, SimState::Stopped);

        // Switch back to Simulator while Online
        app.set_online_target_hw(false);
        assert!(app.online_mode);
        assert!(!app.online_target_hw);
        assert_eq!(app.online_status_text, "Online (Sim)");
        assert_eq!(app.doc.simulator.state, SimState::Running);

        // Clean shutdown
        app.stop_online_monitoring();
        assert!(!app.online_mode);
        assert_eq!(app.online_status_text, "Offline");
    }

    #[test]
    fn test_online_hw_connection_watchdog_and_heartbeat() {
        let mut app = CanvasApp::default();
        app.online_mode = true;
        app.online_target_hw = true;

        // 1. Initial state without received telemetry: not connected
        assert!(!app.is_hw_online_connected());

        // 2. Recent telemetry received (including 9600 bps 1500ms cadence): connected
        app.last_telemetry_rx = Some(Instant::now());
        assert!(app.is_hw_online_connected());
        app.last_telemetry_rx = Some(Instant::now() - Duration::from_millis(1500));
        assert!(app.is_hw_online_connected());

        // 3. Telemetry expired (> 3000ms): watchdog flags disconnected
        app.last_telemetry_rx = Some(Instant::now() - Duration::from_millis(3500));
        assert!(!app.is_hw_online_connected());

        // 4. Fresh packet arrives: automatically reconnects
        app.last_telemetry_rx = Some(Instant::now());
        assert!(app.is_hw_online_connected());

        // 5. Stopping online monitoring clears heartbeat
        app.stop_online_monitoring();
        assert!(app.last_telemetry_rx.is_none());
        assert!(!app.is_hw_online_connected());
    }

    #[test]
    fn test_special_registers_tab_state() {
        let mut app = CanvasApp::default();
        assert_eq!(app.right_panel_tab, 0);

        // Switch to Special Register tab (Tab 3)
        app.right_panel_tab = 3;
        assert_eq!(app.right_panel_tab, 3);
        assert_eq!(app.special_reg_filter_cat, 0);
        assert!(app.special_reg_filter_text.is_empty());

        // Test filtering
        app.special_reg_filter_cat = 2; // Clocks
        app.special_reg_filter_text = "1s".to_string();
        assert_eq!(app.special_reg_filter_cat, 2);
        assert_eq!(app.special_reg_filter_text, "1s");
    }

    #[test]
    fn test_watch_table_evaluation_and_write() {
        let mut app = CanvasApp::default();
        app.watch_rows = default_watch_rows();
        // Default rows exist
        assert!(!app.watch_rows.is_empty());
        assert!(app.watch_rows.iter().any(|r| r.address == "X0"));
        assert!(app.watch_rows.iter().any(|r| r.address == "D0"));

        // Add a custom watched register
        app.add_watch_row("D10", "TANK_LEVEL", WatchDisplayFormat::Dec);
        let idx = app.watch_rows.iter().position(|r| r.address == "D10").unwrap();

        // Write value via Watch Table
        app.write_watch_row(idx, "3500").unwrap();
        let (val_str, is_bit, _) = app.evaluate_watch_value("D10", WatchDisplayFormat::Dec);
        assert!(!is_bit);
        assert_eq!(val_str, "3500");

        // Test Hex format
        let (hex_str, _, _) = app.evaluate_watch_value("D10", WatchDisplayFormat::Hex);
        assert_eq!(hex_str, "0x0DAC");

        // Write bit via Watch Table
        let x0_idx = app.watch_rows.iter().position(|r| r.address == "X0").unwrap();
        app.write_watch_row(x0_idx, "1").unwrap();
        let (x0_str, is_bit_x0, _) = app.evaluate_watch_value("X0", WatchDisplayFormat::Bool);
        assert!(is_bit_x0);
        assert_eq!(x0_str, "● ON (1)");

        // Test Data Register D0
        let d0_idx = app.watch_rows.iter().position(|r| r.address == "D0").unwrap();
        app.write_watch_row(d0_idx, "2048").unwrap();
        let (d0_str, _, _) = app.evaluate_watch_value("D0", WatchDisplayFormat::Dec);
        assert_eq!(d0_str, "2048");
    }
    #[test]
    fn test_recent_files_serde_and_legacy_settings() {
        // Old settings file without `recent_files` still loads
        let legacy_json = r#"{ "theme": "Dark", "com_port": "ttyUSB0", "baud_rate": "115200" }"#;
        let loaded: AppSettings = serde_json::from_str(legacy_json).unwrap();
        assert!(loaded.recent_files.is_empty());

        let mut s = AppSettings::default();
        for i in 0..12 {
            push_recent_file(&mut s.recent_files, &format!("/tmp/p{}.il", i));
        }
        push_recent_file(&mut s.recent_files, "/tmp/p5.il");
        assert_eq!(s.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(s.recent_files[0], "/tmp/p5.il");
        assert_eq!(s.recent_files.iter().filter(|p| *p == "/tmp/p5.il").count(), 1);
        assert_eq!(s.recent_files[1], "/tmp/p11.il");

        let json = serde_json::to_string(&s).unwrap();
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.recent_files, s.recent_files);
    }

    #[test]
    fn test_default_starts_with_new_empty_ladder() {
        let app = CanvasApp::default();
        assert_eq!(app.doc.program.rungs.len(), 1);
        assert!(app.doc.program.rungs[0].elements.is_empty());
        assert!(app.doc.file_path.is_none());
        assert!(!app.doc.is_dirty);
    }

    #[test]
    fn test_open_recent_pending_action_when_dirty() {
        let mut app = CanvasApp::default();
        app.doc.is_dirty = true;
        app.request_open_recent("/tmp/does_not_exist.il".to_string());
        assert_eq!(
            app.pending_action,
            Some(PendingAction::OpenRecent("/tmp/does_not_exist.il".to_string()))
        );
    }

    fn all_element_ids(doc: &Document) -> Vec<u64> {
        fn walk(el: &fxladder_core::LadderElement, out: &mut Vec<u64>) {
            out.push(el.id);
            for p in &el.branch_paths {
                for s in p {
                    walk(s, out);
                }
            }
        }
        let mut v = Vec::new();
        for r in &doc.program.rungs {
            for e in &r.elements {
                walk(e, &mut v);
            }
        }
        v
    }

    fn sample_app() -> CanvasApp {
        let mut app = CanvasApp::default();
        app.doc = Document::new_empty();
        let a = app.doc.program.alloc_id();
        let b = app.doc.program.alloc_id();
        app.doc.program.rungs[0].elements.push(fxladder_core::LadderElement::new_contact(
            a,
            "X0",
            "START",
            fxladder_core::ContactMode::NormallyOpen,
        ));
        app.doc.program.rungs[0].elements.push(fxladder_core::LadderElement::new_coil(
            b,
            "Y0",
            "MOTOR",
            fxladder_core::CoilMode::Normal,
        ));
        app
    }

    #[test]
    fn test_copy_paste_elements_unique_ids_and_undo() {
        let mut app = sample_app();
        let ctx = egui::Context::default();
        let first = app.doc.program.rungs[0].elements[0].id;
        app.doc.set_single_selection(Some(0), first);
        assert!(app.copy_selected_elements(&ctx));
        assert_eq!(app.clipboard.len(), 1);

        // Internal clipboard paste
        let undo_before = app.doc.undo_stack.len();
        let ids1 = app.paste_clipboard_elements(None);
        assert_eq!(ids1.len(), 1);
        assert_eq!(app.doc.undo_stack.len(), undo_before + 1);

        // System clipboard paste (FXLADDER-ELEM: JSON and legacy LADUINO-ELEM: JSON)
        let json_payload = serde_json::to_string(&app.clipboard).unwrap();
        let text = format!("{}{}", CLIPBOARD_ELEM_PREFIX, json_payload);
        assert_eq!(parse_clipboard_elements(&text).map(|v| v.len()), Some(1));
        let legacy_text = format!("LADUINO-ELEM:{}", json_payload);
        assert_eq!(
            parse_clipboard_elements(&legacy_text).map(|v| v.len()),
            Some(1)
        );
        assert!(parse_clipboard_elements("plain text").is_none());
        let ids2 = app.paste_clipboard_elements(Some(&text));
        assert_eq!(ids2.len(), 1);

        let ids = all_element_ids(&app.doc);
        let mut dedup = ids.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(ids.len(), dedup.len(), "duplicate ids: {:?}", ids);
        assert_eq!(app.doc.program.rungs[0].elements.len(), 4);

        assert!(app.doc.undo());
        assert!(app.doc.undo());
        assert_eq!(app.doc.program.rungs[0].elements.len(), 2);

        // Cut removes the element, paste brings it back with a new id
        app.doc.set_single_selection(Some(0), first);
        assert!(app.cut_selected_elements(&ctx));
        assert_eq!(app.doc.program.rungs[0].elements.len(), 1);
        let ids3 = app.paste_clipboard_elements(None);
        assert_ne!(ids3[0], first);
    }

    #[test]
    fn test_copy_network_stores_snapshot() {
        let mut app = sample_app();
        app.doc.selected_rung_idx = Some(0);
        app.copy_selected_network();
        app.doc.program.rungs[0].elements.clear();
        app.paste_network_below();
        assert_eq!(app.doc.program.rungs.len(), 2);
        assert_eq!(app.doc.program.rungs[1].elements.len(), 2);
    }

    #[test]
    fn test_find_and_replace_all() {
        let mut app = sample_app();
        app.find.query = "Y0".to_string();
        app.find_step(1);
        assert_eq!(app.find.results.len(), 1);
        let coil_id = app.doc.program.rungs[0].elements[1].id;
        assert_eq!(app.doc.selected_element_id, Some(coil_id));

        app.find.query = "t".to_string();
        app.find.refresh(&app.doc);
        assert_eq!(app.find.results.len(), 2);
        app.find.opts.match_case = true;
        app.find.refresh(&app.doc);
        assert!(app.find.results.is_empty());

        let undo_before = app.doc.undo_stack.len();
        let n = app.doc.replace_all(
            "START",
            "RUN_PB",
            fxladder_core::document::FindOptions { match_case: true, whole_word: true },
        );
        assert_eq!(n, 1);
        assert_eq!(app.doc.undo_stack.len(), undo_before + 1);
        assert_eq!(app.doc.program.rungs[0].elements[0].symbol, "RUN_PB");
        app.doc.undo();
        assert_eq!(app.doc.program.rungs[0].elements[0].symbol, "START");
    }

    #[test]
    fn test_work_mode_transitions_and_force_helpers() {
        let mut app = sample_app();
        assert_eq!(app.work_mode, WorkMode::Edit);
        assert_eq!(app.doc.simulator.state, SimState::Stopped);

        // 1. Switch to Simulator mode -> auto-starts simulation and switches right panel to I/O Monitor
        app.set_work_mode(WorkMode::Simulator);
        assert_eq!(app.work_mode, WorkMode::Simulator);
        assert!(!app.online_target_hw);
        assert!(!app.online_mode);
        assert_eq!(app.doc.simulator.state, SimState::Running);
        assert_eq!(app.right_panel_tab, 2);

        // 2. Force and unforce bit by name in Simulator mode
        app.force_bit_by_name("X0", true);
        assert_eq!(app.is_bit_forced(0), Some(true));
        app.unforce_bit_by_name("X0");
        assert_eq!(app.is_bit_forced(0), None);

        // 3. Switch to OnlineDebug mode -> stops local simulator, activates online_mode with HW target
        app.set_work_mode(WorkMode::OnlineDebug);
        assert_eq!(app.work_mode, WorkMode::OnlineDebug);
        assert!(app.online_target_hw);
        assert!(app.online_mode);
        assert_eq!(app.doc.simulator.state, SimState::Stopped);

        // 4. Switch back to Edit mode -> stops online monitoring and simulation, restores right panel
        app.set_work_mode(WorkMode::Edit);
        assert_eq!(app.work_mode, WorkMode::Edit);
        assert!(!app.online_mode);
        assert!(!app.online_target_hw);
        assert_eq!(app.doc.simulator.state, SimState::Stopped);
        assert_eq!(app.right_panel_tab, 0);
    }

    #[test]
    fn test_new_program_clears_all_previous_state() {
        let mut app = sample_app();

        // Populate symbols
        app.doc.program.sync_symbols_from_elements_and_io();
        assert!(!app.doc.program.symbols.records.is_empty());

        // Populate forced bits and RETAIN marker/register values
        app.doc.simulator.forced_bits.insert(0, true);
        app.doc.simulator.markers.insert("M64".to_string(), true);
        app.doc.simulator.registers.insert("D96".to_string(), 1234);

        // Populate watch table state
        app.watch_rows = default_watch_rows();
        app.watch_filter_text = "MOTOR".to_string();
        app.watch_new_addr = "D10".to_string();
        app.watch_new_symbol = "TEMP".to_string();

        // Populate find state
        app.find.open = true;
        app.find.query = "Y0".to_string();
        app.find.refresh(&app.doc);
        assert!(!app.find.results.is_empty());

        // Populate clipboard & copied rung
        app.clipboard.push(app.doc.program.rungs[0].elements[0].clone());
        app.copied_rung = Some(app.doc.program.rungs[0].clone());

        // Activate online/debug mode & snapshot
        app.set_work_mode(WorkMode::OnlineDebug);
        app.latest_snapshot = Some(PlcStatusSnapshot::default());
        assert_eq!(app.work_mode, WorkMode::OnlineDebug);
        assert!(app.online_mode);
        assert!(app.latest_snapshot.is_some());

        // Populate filter texts
        app.special_reg_filter_text = "M8000".to_string();
        app.special_reg_filter_cat = 1;
        app.component_filter = "COIL".to_string();

        // Execute New Program
        app.new_program();

        // Verify all previous state is cleared (only fresh FX default I/O symbols remain)
        assert_eq!(app.doc.program.symbols.records.len(), 40);
        assert_eq!(app.doc.program.symbols.get_symbol("X0"), Some("X0"));
        assert_eq!(app.doc.program.symbols.get_symbol("Y0"), Some("Y0"));
        assert!(app.doc.simulator.forced_bits.is_empty());
        assert_eq!(app.doc.simulator.markers.get("M64").copied(), Some(false));
        assert_eq!(app.doc.simulator.registers.get("D96").copied(), Some(0));

        assert!(app.watch_rows.is_empty());
        assert!(app.watch_filter_text.is_empty());
        assert!(app.watch_new_addr.is_empty());
        assert!(app.watch_new_symbol.is_empty());

        assert!(!app.find.open);
        assert!(app.find.query.is_empty());
        assert!(app.find.results.is_empty());

        assert!(app.clipboard.is_empty());
        assert!(app.copied_rung.is_none());

        assert_eq!(app.work_mode, WorkMode::Edit);
        assert!(!app.online_mode);
        assert!(app.latest_snapshot.is_none());

        assert!(app.special_reg_filter_text.is_empty());
        assert_eq!(app.special_reg_filter_cat, 0);
        assert!(app.component_filter.is_empty());
    }

    #[test]
    fn test_sync_doc_io_mappings_defaults_fx() {
        let mut app = CanvasApp::default();
        app.new_program();

        let inputs: Vec<_> = app
            .doc
            .program
            .io_mappings
            .iter()
            .filter(|m| m.is_input)
            .collect();
        let outputs: Vec<_> = app
            .doc
            .program
            .io_mappings
            .iter()
            .filter(|m| !m.is_input)
            .collect();

        assert_eq!(inputs.len(), 24);
        assert_eq!(outputs.len(), 16);

        for (i, io) in inputs.iter().enumerate() {
            let expected = format!("X{:o}", i);
            assert_eq!(io.plc_address, expected);
            assert_eq!(io.symbol, expected);
            assert_eq!(io.iec_address, expected);
        }
        for (i, io) in outputs.iter().enumerate() {
            let expected = format!("Y{:o}", i);
            assert_eq!(io.plc_address, expected);
            assert_eq!(io.symbol, expected);
            assert_eq!(io.iec_address, expected);
        }
    }

    #[test]
    fn test_open_path_il_preserves_custom_symbols_and_fills_fx3u_ports() {
        let il_content = "\
PROGRAM TestCustomIO
VAR
    START_PB AT X0 : BOOL; (* Start Pushbutton *)
    MOTOR_RUN AT Y0 : BOOL; (* Main Motor *)
END_VAR
NETWORK 1
LD X0
OUT Y0
END
";
        let tmp_path = std::env::temp_dir().join(format!(
            "fxladder_test_fx3u_io_{}.il",
            std::process::id()
        ));
        std::fs::write(&tmp_path, il_content).expect("write temp .il file");

        let mut app = CanvasApp::default();
        app.doc.is_dirty = true;
        let res = app.open_path(&tmp_path);
        let _ = std::fs::remove_file(&tmp_path);
        assert!(res.is_ok(), "open_path failed: {:?}", res.err());
        assert!(!app.doc.is_dirty, "open_path should keep is_dirty == false");

        let inputs: Vec<_> = app
            .doc
            .program
            .io_mappings
            .iter()
            .filter(|m| m.is_input)
            .collect();
        let outputs: Vec<_> = app
            .doc
            .program
            .io_mappings
            .iter()
            .filter(|m| !m.is_input)
            .collect();

        assert_eq!(inputs.len(), 24);
        assert_eq!(outputs.len(), 16);

        let x0 = inputs.iter().find(|m| m.plc_address == "X0").expect("X0 exists");
        assert_eq!(x0.symbol, "START_PB");
        for i in 1..24 {
            let expected = format!("X{:o}", i);
            let port = inputs
                .iter()
                .find(|m| m.plc_address == expected)
                .unwrap_or_else(|| panic!("missing {}", expected));
            assert_eq!(port.symbol, expected);
        }

        let y0 = outputs.iter().find(|m| m.plc_address == "Y0").expect("Y0 exists");
        assert_eq!(y0.symbol, "MOTOR_RUN");
        for i in 1..16 {
            let expected = format!("Y{:o}", i);
            let port = outputs
                .iter()
                .find(|m| m.plc_address == expected)
                .unwrap_or_else(|| panic!("missing {}", expected));
            assert_eq!(port.symbol, expected);
        }
    }

    #[test]
    fn test_factory_io_sync_octal_mapping_and_force_priority() {
        let mut app = sample_app();
        app.factory_io_cfg = crate::modbus_tcp::FactoryIoConfig {
            di_count: 24,
            do_count: 16,
            ai_count: 4,
            ao_count: 4,
            ai_reg_base: 100,
            ao_reg_base: 200,
            ..crate::modbus_tcp::FactoryIoConfig::default()
        };

        // Force X0 to false while Factory I/O reports DI0 = true, DI8 (X10) = true, DI23 (X27) = true
        app.doc.simulator.force_bit(0, false);
        {
            let shared = app.factory_io_bridge.shared();
            let mut g = shared.lock().unwrap();
            g.discrete_inputs[0] = true;
            g.discrete_inputs[8] = true;
            g.discrete_inputs[23] = true;
            g.input_regs[0] = 1234;
            g.input_regs[3] = -55;
        }

        app.sync_factory_io_inputs();

        // Forced X0 remains false; unforced octal X10 and X27 update; AI registers D100 & D103 update
        assert!(!app.doc.simulator.get_var_value("X0"), "forced X0 must not be overwritten");
        assert!(app.doc.simulator.get_var_value("X10"), "DI index 8 must map to octal X10");
        assert!(app.doc.simulator.get_var_value("X27"), "DI index 23 must map to octal X27");
        assert_eq!(app.doc.simulator.read_word("D100"), 1234);
        assert_eq!(app.doc.simulator.read_word("D103"), -55);

        // Set simulator outputs Y0, Y10 (index 8), Y17 (index 15), and analog outputs D200, D202
        app.doc.simulator.set_var_value("Y0", true);
        app.doc.simulator.set_var_value("Y10", true);
        app.doc.simulator.set_var_value("Y17", true);
        app.doc.simulator.write_word("D200", 2500);
        app.doc.simulator.write_word("D202", -80);

        // While Simulator is Running, outputs mirror into Factory I/O coils & holding_regs
        app.doc.simulator.state = SimState::Running;
        app.sync_factory_io_outputs();
        {
            let shared = app.factory_io_bridge.shared();
            let g = shared.lock().unwrap();
            assert!(g.coils[0], "Y0 -> coils[0]");
            assert!(g.coils[8], "Y10 -> coils[8]");
            assert!(g.coils[15], "Y17 -> coils[15]");
            assert!(!g.coils[1]);
            assert_eq!(g.holding_regs[0], 2500);
            assert_eq!(g.holding_regs[2], -80);
        }

        // When Simulator is Stopped, all Factory I/O outputs must drop safely to OFF / 0
        app.doc.simulator.state = SimState::Stopped;
        app.sync_factory_io_outputs();
        {
            let shared = app.factory_io_bridge.shared();
            let g = shared.lock().unwrap();
            assert!(g.coils.iter().all(|&b| !b), "all coils must be false when Simulator is Stopped");
            assert!(g.holding_regs.iter().all(|&v| v == 0), "all holding regs must be 0 when Simulator is Stopped");
        }
    }

    #[test]
    fn test_plc_target_switching_and_settings_persistence() {
        use crate::target::FX1N_HARDWARE_NAME;

        let mut app = sample_app();
        let orig_target = app.plc_target();
        app.doc.is_dirty = false;

        app.set_plc_target(PlcTarget::Fx1n);
        assert_eq!(app.plc_target(), PlcTarget::Fx1n);
        assert_eq!(app.doc.program.hardware, FX1N_HARDWARE_NAME);
        assert!(app.doc.is_dirty);
        assert_eq!(app.current_settings().hardware, FX1N_HARDWARE_NAME);

        // Redundant switch is a no-op
        app.doc.is_dirty = false;
        app.set_plc_target(PlcTarget::Fx1n);
        assert!(!app.doc.is_dirty);

        // Switch back to FX3U
        app.set_plc_target(PlcTarget::Fx3u);
        assert_eq!(app.plc_target(), PlcTarget::Fx3u);
        assert_eq!(app.doc.program.hardware, FX3U_HARDWARE_NAME);
        assert!(app.doc.is_dirty);
        assert_eq!(app.current_settings().hardware, FX3U_HARDWARE_NAME);

        // Restore original user config preference
        app.set_plc_target(orig_target);
    }
}
