use serde::{Deserialize, Serialize};

pub const FX1N_HARDWARE_NAME: &str = "Mitsubishi PLC FX1N";
pub const FX3U_HARDWARE_NAME: &str = "Mitsubishi PLC FX3U";

/// Target Mitsubishi FX PLC series supported by FXLadder Studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FxSeries {
    Fx1n,
    #[default]
    Fx3u,
}

impl FxSeries {
    pub const ALL: [FxSeries; 2] = [Self::Fx3u, Self::Fx1n];

    pub fn from_hardware(hw: &str) -> Self {
        if hw.to_ascii_uppercase().contains("FX1N") {
            Self::Fx1n
        } else {
            Self::Fx3u
        }
    }

    pub const fn canonical_hardware_name(self) -> &'static str {
        match self {
            Self::Fx1n => FX1N_HARDWARE_NAME,
            Self::Fx3u => FX3U_HARDWARE_NAME,
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Fx1n => "FX1N",
            Self::Fx3u => "FX3U",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Fx1n => "Mitsubishi FX1N",
            Self::Fx3u => "Mitsubishi FX3U",
        }
    }

    pub const fn max_x_index(self) -> u16 {
        match self {
            Self::Fx1n => 0o177,
            Self::Fx3u => 0o377,
        }
    }

    pub const fn max_y_index(self) -> u16 {
        match self {
            Self::Fx1n => 0o177,
            Self::Fx3u => 0o377,
        }
    }

    pub const fn max_m_index(self) -> u16 {
        match self {
            Self::Fx1n => 1535,
            Self::Fx3u => 7679,
        }
    }

    pub const fn max_s_index(self) -> u16 {
        match self {
            Self::Fx1n => 999,
            Self::Fx3u => 4095,
        }
    }

    pub const fn max_t_index(self) -> u16 {
        match self {
            Self::Fx1n => 255,
            Self::Fx3u => 511,
        }
    }

    pub const fn max_c_index(self) -> u16 {
        match self {
            Self::Fx1n | Self::Fx3u => 255,
        }
    }

    pub const fn max_d_index(self) -> u16 {
        match self {
            Self::Fx1n | Self::Fx3u => 7999,
        }
    }

    pub const fn max_special_d_index(self) -> u16 {
        match self {
            Self::Fx1n => 8255,
            Self::Fx3u => 8511,
        }
    }

    pub const fn max_p_index(self) -> u16 {
        match self {
            Self::Fx1n => 127,
            Self::Fx3u => 4095,
        }
    }

    pub const fn max_program_steps(self) -> usize {
        match self {
            Self::Fx1n => 8_000,
            Self::Fx3u => 64_000,
        }
    }

    pub fn supports_fx_func(self, op: FxFuncOp) -> bool {
        match self {
            Self::Fx3u => true,
            Self::Fx1n => !matches!(
                op,
                FxFuncOp::Adprw
                    | FxFuncOp::Ivck
                    | FxFuncOp::Ivdr
                    | FxFuncOp::Ivrd
                    | FxFuncOp::Ivwr
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TypeTag {
    Comment,
    Contact,
    Coil,
    Ton,
    Ctu,
    /// Mitsubishi FX1N / FX3U Applied Instruction (FNC: MOV/DMOV/CMP/ADD/SUB/MUL/DIV/INC/DEC/WAND/ROL/SFWR/...)
    FxFunc,
    Wire,
    OpenCircuit,
    Branch,
}

impl TypeTag {
    pub fn display_name(&self) -> &'static str {
        match self {
            TypeTag::Comment => "Comment",
            TypeTag::Contact => "Contacts",
            TypeTag::Coil => "Coil",
            TypeTag::Ton => "TON (Delay On Timer)",
            TypeTag::Ctu => "CTU (Count Up)",
            TypeTag::FxFunc => "FX3U Applied Instruction",
            TypeTag::Wire => "Short Circuit",
            TypeTag::OpenCircuit => "Open Circuit",
            TypeTag::Branch => "Parallel Branch",
        }
    }

    pub fn is_right_aligned(&self) -> bool {
        matches!(self, TypeTag::Coil | TypeTag::Ctu | TypeTag::FxFunc)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContactMode {
    NormallyOpen,   // --[ ]--
    NormallyClosed, // --[/]--
    RisingEdge,     // --[↑]-- (LDP / ANDP / ORP)
    FallingEdge,    // --[↓]-- (LDF / ANDF / ORF)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContactStyle {
    /// Standard IEC 61131-3 PLC Ladder: —[ ]— and —[/]—
    IecStandard,
    /// Electrical Schematic JIC / NEMA: —○  / ○— (Knife Blade / Mechanical Switch)
    JicSchematic,
    /// Industrial Pushbutton Symbol: —○ ┴ ○— (Pushbutton Operator / E-Stop)
    PushButton,
    /// European DIN EN 60617: —/ — (Hinged Lever Arm Contact)
    DinEuropean,
    /// Modern Electronic Toggle Switch: ⏻ Toggle Switch with Status Indicator
    ToggleSwitch,
}

impl Default for ContactStyle {
    fn default() -> Self {
        Self::IecStandard
    }
}

impl ContactStyle {
    pub const ALL: [Self; 5] = [
        Self::IecStandard,
        Self::JicSchematic,
        Self::PushButton,
        Self::DinEuropean,
        Self::ToggleSwitch,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::IecStandard => "IEC 61131-3 (Standard)",
            Self::JicSchematic => "JIC Schematic (Knife Switch)",
            Self::PushButton => "Push Button (Industrial)",
            Self::DinEuropean => "DIN EN 60617 (European)",
            Self::ToggleSwitch => "Toggle Switch (HMI / Modern)",
        }
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            Self::IecStandard => "IEC [ ]",
            Self::JicSchematic => "JIC ○/○",
            Self::PushButton => "Button ┴",
            Self::DinEuropean => "DIN /",
            Self::ToggleSwitch => "Toggle ⏻",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::IecStandard => "Standard PLC ladder symbols with parallel plates —[ ]— and —[/]—",
            Self::JicSchematic => "American / JIC wiring schematic with rotating knife-blade contact —○ / ○—",
            Self::PushButton => "Industrial pushbutton plunger switch with mushroom cap and contact bridge",
            Self::DinEuropean => "European DIN EN 60617 electrical diagram single-line hinged switch",
            Self::ToggleSwitch => "Modern electronic HMI rocker/toggle switch with ON/OFF LED indicator",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoilMode {
    Normal,       // --( )--
    SetLatch,     // --(S)--
    ResetUnlatch, // --(R)--
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoilStyle {
    /// Standard IEC 61131-3 PLC Ladder: —( )— curved parentheses
    IecParentheses,
    /// Classic European DIN EN 60617 & Japanese JIS: —○— circular relay coil
    CircleRelay,
    /// American NEMA / JIC Motor Starter & Relay Box: —[ ]— rectangular box
    NemaBox,
    /// Industrial Electromechanical Solenoid Valve Actuator: —[ ⧖ ]—
    SolenoidValve,
    /// Modern Industrial Pilot Lamp / Indicator Light: —( ⨂ )— with crosshair lens
    PilotLight,
}

impl Default for CoilStyle {
    fn default() -> Self {
        Self::IecParentheses
    }
}

impl CoilStyle {
    pub const ALL: [Self; 5] = [
        Self::IecParentheses,
        Self::CircleRelay,
        Self::NemaBox,
        Self::SolenoidValve,
        Self::PilotLight,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::IecParentheses => "IEC 61131-3 (Parentheses)",
            Self::CircleRelay => "DIN / JIS Schematic (Circle)",
            Self::NemaBox => "NEMA / JIC Box (Starter)",
            Self::SolenoidValve => "Solenoid Valve Actuator",
            Self::PilotLight => "Pilot Lamp / Indicator Light",
        }
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            Self::IecParentheses => "IEC ( )",
            Self::CircleRelay => "Circle ○",
            Self::NemaBox => "NEMA [ ]",
            Self::SolenoidValve => "Solenoid ⧖",
            Self::PilotLight => "Lamp ⨂",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::IecParentheses => "Standard PLC ladder curved parentheses —( )—, —(/)—, —(S)—, —(R)—",
            Self::CircleRelay => "European DIN EN 60617 & Japanese JIS circular relay coil symbol —○—",
            Self::NemaBox => "American NEMA / JIC motor starter and control relay box symbol —[ ]—",
            Self::SolenoidValve => "Industrial electromechanical pneumatic/hydraulic solenoid valve symbol",
            Self::PilotLight => "Industrial illuminated pilot indicator lamp with optical crosshair lens",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SchematicStyle {
    /// Standard IEC 61131-3: Switch —[ ]— / Coil —( )—
    #[default]
    IecStandard,
    /// American JIC / NEMA: Switch —○/○— / Coil —[ M ]—
    JicNema,
    /// European DIN EN 60617 / JIS: Switch —●/ — / Coil —○—
    DinEuropean,
    /// Control Panel Wiring: Switch Push Button —○-┴-○— / Coil Pilot Lamp —( ⨂ )—
    PushBtnPilot,
}

impl SchematicStyle {
    pub const ALL: [Self; 4] = [
        Self::IecStandard,
        Self::JicNema,
        Self::DinEuropean,
        Self::PushBtnPilot,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::IecStandard => "IEC 61131-3 Standard (—[ ]— / —( )—)",
            Self::JicNema => "JIC / NEMA American (—○/○— / —[ M ]—)",
            Self::DinEuropean => "European DIN / JIS (—●/ — / —○—)",
            Self::PushBtnPilot => "Push Button & Pilot Lamp",
        }
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            Self::IecStandard => "IEC —( )—",
            Self::JicNema => "JIC —[ ]—",
            Self::DinEuropean => "DIN —○—",
            Self::PushBtnPilot => "Panel —(⨂)—",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::IecStandard => "Standard PLC ladder symbols (Contacts: —[ ]—, Coils: —( )—)",
            Self::JicNema => "American JIC / NEMA (Contacts: —○/○—, Coils: —[ M ]—)",
            Self::DinEuropean => "European DIN EN 60617 & Japanese JIS (Contacts: —●/ —, Coils: —○—)",
            Self::PushBtnPilot => "Control panel representation (Push buttons & illuminated lamps)",
        }
    }

    pub fn contact_style(&self) -> ContactStyle {
        match self {
            Self::IecStandard => ContactStyle::IecStandard,
            Self::JicNema => ContactStyle::JicSchematic,
            Self::DinEuropean => ContactStyle::DinEuropean,
            Self::PushBtnPilot => ContactStyle::PushButton,
        }
    }

    pub fn coil_style(&self) -> CoilStyle {
        match self {
            Self::IecStandard => CoilStyle::IecParentheses,
            Self::JicNema => CoilStyle::NemaBox,
            Self::DinEuropean => CoilStyle::CircleRelay,
            Self::PushBtnPilot => CoilStyle::PilotLight,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertPosition {
    AppendRung,
    Left,
    Right,
    TopParallel,
    BottomParallel,
}

/// Generic parameters for function blocks added in feature level 2
/// (PID / SCALE / LIMIT / Bitwise / Shift / UART).
///
/// * `in1` / `in2`: operand A / B — a register (`"%MW3"`, `"D3"`, `"%IW0"`, `"%IX0.1"`)
///   or a literal (`"100"`, `"-5"`, `"16#FF"`).
/// * `k`: block constants (SCALE: in_min,in_max,out_min,out_max; LIMIT: min,max;
///   PID: Kp×100, Ki×100, Kd×100, out_max).
/// * `mode`: sub-option (UartSend: 0 = low byte, 1 = ASCII decimal + CRLF).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FbParams {
    #[serde(default)]
    pub in1: String,
    #[serde(default)]
    pub in2: String,
    #[serde(default)]
    pub k: [i32; 4],
    #[serde(default)]
    pub mode: u8,
}

/// Parse an integer literal used as a function-block operand.
///
/// Accepts decimal (`"100"`, `"-5"`, `"+7"`), IEC based literals (`"16#FF"`, `"2#1010"`, `"8#17"`),
/// C-style hex (`"0x1F"`), FX-style `K` constants (`"K100"`) and `_` digit separators.
/// Returns `None` for register names / symbols (e.g. `"D5"`, `"%MW3"`).
pub fn parse_int_literal(s: &str) -> Option<i64> {
    let t = s.trim().trim_end_matches(';').replace('_', "");
    if t.is_empty() {
        return None;
    }
    let (neg, body) = match t.as_bytes()[0] {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, &t[..]),
    };
    let upper = body.to_ascii_uppercase();
    let val = if let Some(h) = upper.strip_prefix("16#").or_else(|| upper.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()?
    } else if let Some(b) = upper.strip_prefix("2#").or_else(|| upper.strip_prefix("0B")) {
        i64::from_str_radix(b, 2).ok()?
    } else if let Some(o) = upper.strip_prefix("8#") {
        i64::from_str_radix(o, 8).ok()?
    } else if let Some(d) = upper.strip_prefix("10#") {
        d.parse::<i64>().ok()?
    } else if let Some(d) = upper.strip_prefix('K') {
        if d.is_empty() || !d.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        d.parse::<i64>().ok()?
    } else {
        if !upper.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        upper.parse::<i64>().ok()?
    };
    Some(if neg { -val } else { val })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LadderElement {
    pub id: u64,
    pub element_type: TypeTag,
    pub name: String,             // e.g. "X0", "Y0", "T0", "C0", "R0"
    pub symbol: String,           // User-friendly tag e.g. "START_PB", "MOTOR"
    pub comment: String,
    
    // Contact / Coil properties
    pub contact_mode: ContactMode,
    #[serde(default)]
    pub contact_style: Option<ContactStyle>,
    pub coil_mode: CoilMode,
    #[serde(default)]
    pub coil_style: Option<CoilStyle>,
    pub auto_clear: bool,
    
    // Timer / Counter / Math properties
    pub preset_value: i32,        // e.g. 5000 ms for TON, or 10 counts for CTU
    pub preset_value1: i32,       // e.g. low bound or secondary parameter
    pub compare_op: String,       // "==", "!=", ">", "<", ">=", "<="
    pub math_op: String,          // "+", "-", "*", "/", "%"
    pub target_reg: String,       // e.g. "D0"

    // Modbus Master Function Block parameters
    #[serde(default = "default_mb_slave_id")]
    pub mb_slave_id: u8,
    #[serde(default = "default_mb_function")]
    pub mb_function: u8,

    /// Generic function-block parameters (PID / SCALE / LIMIT / Bitwise / Shift / UART).
    #[serde(default)]
    pub fb: FbParams,

    /// Mitsubishi FX1N / FX3U Applied Instruction (`TypeTag::FxFunc`) parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_func: Option<FxFuncParams>,
    
    // Parallel branch sub-paths (each path is a sequence of elements in series)
    pub branch_paths: Vec<Vec<LadderElement>>,
    
    // Runtime simulation states
    #[serde(default)]
    pub is_energized: bool,
    #[serde(default)]
    pub current_accum: i32,
    #[serde(default)]
    pub is_done: bool,
}

fn default_mb_slave_id() -> u8 {
    1
}

fn default_mb_function() -> u8 {
    3
}

impl Default for LadderElement {
    fn default() -> Self {
        Self {
            id: 0,
            element_type: TypeTag::Contact,
            name: "X00".to_string(),
            symbol: "X00".to_string(),
            comment: String::new(),
            contact_mode: ContactMode::NormallyOpen,
            contact_style: None,
            coil_mode: CoilMode::Normal,
            coil_style: None,
            auto_clear: false,
            preset_value: 1000,
            preset_value1: 0,
            compare_op: "==".to_string(),
            math_op: "+".to_string(),
            target_reg: "V00".to_string(),
            mb_slave_id: 1,
            mb_function: 3,
            fb: FbParams::default(),
            fx_func: None,
            branch_paths: Vec::new(),
            is_energized: false,
            current_accum: 0,
            is_done: false,
        }
    }
}

impl LadderElement {
    pub fn new_contact(id: u64, name: impl Into<String>, symbol: impl Into<String>, mode: ContactMode) -> Self {
        Self {
            id,
            element_type: TypeTag::Contact,
            name: name.into(),
            symbol: symbol.into(),
            contact_mode: mode,
            ..Default::default()
        }
    }

    pub fn new_coil(id: u64, name: impl Into<String>, symbol: impl Into<String>, mode: CoilMode) -> Self {
        Self {
            id,
            element_type: TypeTag::Coil,
            name: name.into(),
            symbol: symbol.into(),
            coil_mode: mode,
            ..Default::default()
        }
    }

    pub fn new_ton(id: u64, name: impl Into<String>, symbol: impl Into<String>, preset_ms: i32) -> Self {
        Self {
            id,
            element_type: TypeTag::Ton,
            name: name.into(),
            symbol: symbol.into(),
            preset_value: preset_ms,
            ..Default::default()
        }
    }

    pub fn new_ctu(id: u64, name: impl Into<String>, symbol: impl Into<String>, preset_count: i32) -> Self {
        Self {
            id,
            element_type: TypeTag::Ctu,
            name: name.into(),
            symbol: symbol.into(),
            preset_value: preset_count,
            ..Default::default()
        }
    }

    pub fn new_fx_func(id: u64, op: FxFuncOp) -> Self {
        let params = FxFuncParams::new(op);
        let dest = params.primary_dest().to_string();
        Self {
            id,
            element_type: TypeTag::FxFunc,
            name: dest.clone(),
            symbol: op.mnemonic().to_string(),
            target_reg: dest,
            fx_func: Some(params),
            ..Default::default()
        }
    }

    pub fn new_wire(id: u64) -> Self {
        Self {
            id,
            element_type: TypeTag::Wire,
            name: "SHORT".to_string(),
            symbol: String::new(),
            ..Default::default()
        }
    }

    pub fn new_open(id: u64) -> Self {
        Self {
            id,
            element_type: TypeTag::OpenCircuit,
            name: "OPEN".to_string(),
            symbol: String::new(),
            ..Default::default()
        }
    }

    pub fn new_branch(id: u64, paths: Vec<Vec<LadderElement>>) -> Self {
        Self {
            id,
            element_type: TypeTag::Branch,
            name: "PARALLEL".to_string(),
            branch_paths: paths,
            ..Default::default()
        }
    }

    pub fn new_comment(id: u64, text: impl Into<String>) -> Self {
        Self {
            id,
            element_type: TypeTag::Comment,
            name: "COMMENT".to_string(),
            comment: text.into(),
            ..Default::default()
        }
    }

    pub fn is_inline_compare(&self) -> bool {
        self.element_type == TypeTag::FxFunc
            && self
                .fx_func
                .as_ref()
                .is_some_and(|f| f.op.is_inline_compare())
    }

    pub fn is_right_aligned(&self) -> bool {
        self.element_type.is_right_aligned() && !self.is_inline_compare()
    }

    /// Give this element (and all nested branch elements) fresh ids taken from `next_id`.
    /// Uses the same convention as `LadderProgram::alloc_id`: assign, then increment, so
    /// `next_id` always points at an unused id afterwards.
    pub fn reassign_ids(&mut self, next_id: &mut u64) {
        self.id = *next_id;
        *next_id += 1;
        for path in &mut self.branch_paths {
            for sub in path {
                sub.reassign_ids(next_id);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rung {
    pub id: usize,
    pub comment: String,
    pub elements: Vec<LadderElement>,
    #[serde(default)]
    pub is_energized: bool,
}

impl Rung {
    pub fn new(id: usize) -> Self {
        Self {
            id,
            comment: String::new(),
            elements: Vec::new(),
            is_energized: false,
        }
    }

    pub fn with_elements(id: usize, elements: Vec<LadderElement>) -> Self {
        Self {
            id,
            comment: String::new(),
            elements,
            is_energized: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IOPortMapping {
    pub plc_address: String,   // e.g. "X0", "X1", "Y0", "Y1" or "%IX0.0", "%QX0.0"
    #[serde(default)]
    pub iec_address: String,   // e.g. "%IX0.0", "%QX0.0" (Editable IEC address)
    pub symbol: String,        // e.g. "START_PB", "STOP_PB", "MOTOR"
    pub hw_pin: String,        // e.g. "D2", "D3", "D13", "A0"
    pub description: String,
    pub is_input: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IecVarEntry {
    pub name: String,
    pub address: String,
    pub data_type: String,
    pub hw_pin: String,
    pub symbol: String,
    pub description: String,
    pub is_input: bool,
}

impl IecVarEntry {
    /// Format as a single IEC 61131-3 variable declaration line.
    pub fn to_declaration_line(&self) -> String {
        format!(
            "    {} AT {} : {}; (* Pin: {} | Symbol: {} | {} *)",
            self.name, self.address, self.data_type, self.hw_pin, self.symbol, self.description
        )
    }
}

impl IOPortMapping {
    /// Return the canonical Mitsubishi FX1N / FX3U address (e.g. "X0", "X10", "Y0", "Y10").
    pub fn iec_address(&self, fallback_index: usize) -> String {
        if !self.iec_address.trim().is_empty() {
            return LadderProgram::canonical_address(&self.iec_address);
        }

        if !self.plc_address.trim().is_empty() {
            return LadderProgram::canonical_address(&self.plc_address);
        }

        if self.is_input {
            format!("X{:o}", fallback_index)
        } else {
            format!("Y{:o}", fallback_index)
        }
    }

    /// Map this I/O port into an IEC 61131-3 variable entry.
    pub fn to_iec_entry(&self, fallback_index: usize, use_symbol_as_identifier: bool) -> IecVarEntry {
        let iec_addr = self.iec_address(fallback_index);
        let name = if use_symbol_as_identifier && !self.symbol.trim().is_empty() {
            let clean: String = self
                .symbol
                .trim()
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' })
                .collect();
            if clean.chars().next().map_or(false, |c| c.is_alphabetic() || c == '_') {
                clean
            } else {
                format!("TAG_{}", clean)
            }
        } else {
            self.plc_address.clone()
        };

        IecVarEntry {
            name,
            address: iec_addr,
            data_type: "BOOL".to_string(),
            hw_pin: self.hw_pin.clone(),
            symbol: self.symbol.clone(),
            description: self.description.clone(),
            is_input: self.is_input,
        }
    }
}

/// A record representing a symbol in the Global Symbol Table (Single Source of Truth).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolRecord {
    pub address: String,       // canonical address or IEC / PLC address (e.g. "%IX0.0", "%QX0.0", "M0", "T0", etc.)
    pub symbol: String,        // user-friendly tag name e.g. "START_PB"
    #[serde(default)]
    pub comment: String,
    #[serde(default = "default_symbol_datatype")]
    pub data_type: String,
}

fn default_symbol_datatype() -> String {
    "BOOL".to_string()
}

/// Global Symbol Table serving as the Single Source of Truth for element symbols and tag names across the PLC project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GlobalSymbolTable {
    #[serde(default)]
    pub records: Vec<SymbolRecord>,
}

impl GlobalSymbolTable {
    pub fn new() -> Self {
        Self { records: Vec::new() }
    }

    /// Retrieve symbol name by address (case-insensitive, checking raw and canonical address).
    pub fn get_symbol(&self, address: &str) -> Option<&str> {
        let clean = address.trim();
        if clean.is_empty() {
            return None;
        }
        let canon = LadderProgram::canonical_address(clean);
        for r in &self.records {
            if r.address.eq_ignore_ascii_case(clean) || r.address.eq_ignore_ascii_case(&canon) {
                if !r.symbol.is_empty() {
                    return Some(&r.symbol);
                }
            }
        }
        None
    }

    /// Retrieve full symbol record by address.
    pub fn get_record(&self, address: &str) -> Option<&SymbolRecord> {
        let clean = address.trim();
        if clean.is_empty() {
            return None;
        }
        let canon = LadderProgram::canonical_address(clean);
        self.records.iter().find(|r| {
            r.address.eq_ignore_ascii_case(clean) || r.address.eq_ignore_ascii_case(&canon)
        })
    }

    /// Check if a symbol name is already in use by another address.
    pub fn is_symbol_taken_by_other(&self, symbol: &str, current_address: &str) -> bool {
        let sym_trimmed = symbol.trim();
        if sym_trimmed.is_empty() {
            return false;
        }
        let clean_addr = current_address.trim();
        let canon_addr = LadderProgram::canonical_address(clean_addr);
        self.records.iter().any(|r| {
            r.symbol.eq_ignore_ascii_case(sym_trimmed)
                && !r.address.eq_ignore_ascii_case(clean_addr)
                && !r.address.eq_ignore_ascii_case(&canon_addr)
        })
    }

    /// Set or update the symbol for an address.
    pub fn set_symbol(&mut self, address: &str, symbol: &str, comment: Option<&str>) {
        let clean_addr = address.trim();
        if clean_addr.is_empty() {
            return;
        }
        let canon = LadderProgram::canonical_address(clean_addr);
        let sym_clean = symbol.trim().to_string();

        if let Some(existing) = self.records.iter_mut().find(|r| {
            r.address.eq_ignore_ascii_case(clean_addr) || r.address.eq_ignore_ascii_case(&canon)
        }) {
            existing.symbol = sym_clean;
            if let Some(c) = comment {
                existing.comment = c.to_string();
            }
        } else {
            self.records.push(SymbolRecord {
                address: canon,
                symbol: sym_clean,
                comment: comment.unwrap_or("").to_string(),
                data_type: default_symbol_datatype(),
            });
        }
    }

    /// Remove a symbol record by address.
    pub fn remove_symbol(&mut self, address: &str) -> bool {
        let clean = address.trim();
        let canon = LadderProgram::canonical_address(clean);
        let len_before = self.records.len();
        self.records.retain(|r| {
            !r.address.eq_ignore_ascii_case(clean) && !r.address.eq_ignore_ascii_case(&canon)
        });
        self.records.len() < len_before
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LadderProgram {
    pub title: String,
    pub hardware: String,      // e.g. "Mitsubishi PLC FX3U" or "Mitsubishi PLC FX1N"
    pub rungs: Vec<Rung>,
    #[serde(default)]
    pub symbols: GlobalSymbolTable,
    pub io_mappings: Vec<IOPortMapping>,
    pub next_element_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_parameter_header: Option<crate::fx_protocol::FxParameterHeader>,
    /// Explicit configured digital I/O counts `(input_count, output_count)` persisted in `.il` / `.json`.
    /// `None` for legacy files that did not specify an explicit count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_config_counts: Option<(usize, usize)>,
}

impl Default for LadderProgram {
    fn default() -> Self {
        Self::new_demo_program()
    }
}

impl LadderProgram {
    pub fn new_empty() -> Self {
        Self {
            title: "Ladder Program By FXLadder Studio [PksofttecH]".to_string(),
            hardware: FX3U_HARDWARE_NAME.to_string(),
            rungs: vec![Rung::new(0)],
            symbols: GlobalSymbolTable::default(),
            io_mappings: Vec::new(),
            next_element_id: 1,
            fx_parameter_header: None,
            io_config_counts: None,
        }
    }

    pub fn fx_series(&self) -> FxSeries {
        FxSeries::from_hardware(&self.hardware)
    }

    pub fn set_fx_series(&mut self, series: FxSeries) {
        self.hardware = series.canonical_hardware_name().to_string();
    }

    /// Map all program IO mappings into structured IEC 61131-3 variable entries.
    pub fn map_io_to_iec_var_entries(&self, use_symbol_as_identifier: bool) -> Vec<IecVarEntry> {
        let mut in_count = 0;
        let mut out_count = 0;
        let mut entries = Vec::with_capacity(self.io_mappings.len());

        for io in &self.io_mappings {
            let idx = if io.is_input {
                let cur = in_count;
                in_count += 1;
                cur
            } else {
                let cur = out_count;
                out_count += 1;
                cur
            };
            entries.push(io.to_iec_entry(idx, use_symbol_as_identifier));
        }

        entries
    }

    /// Generate standard IEC 61131-3 VAR ... END_VAR declaration table string.
    pub fn map_io_to_iec_var_table(&self) -> String {
        crate::il_format::IlParser::map_io_to_iec_var_table(self)
    }

    /// Generate IEC 61131-3 VAR ... END_VAR table with configurable identifier style.
    pub fn map_io_to_iec_var_table_with_options(&self, use_symbol_name: bool) -> String {
        crate::il_format::IlParser::map_io_to_iec_var_table_with_options(self, use_symbol_name)
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_element_id;
        self.next_element_id += 1;
        id
    }

    pub fn default_fx3u_io() -> Vec<IOPortMapping> {
        vec![
            IOPortMapping {
                plc_address: "X0".to_string(),
                iec_address: "X0".to_string(),
                symbol: "START_PB".to_string(),
                hw_pin: "X0".to_string(),
                description: "Start Pushbutton (NO)".to_string(),
                is_input: true,
            },
            IOPortMapping {
                plc_address: "X1".to_string(),
                iec_address: "X1".to_string(),
                symbol: "STOP_PB".to_string(),
                hw_pin: "X1".to_string(),
                description: "Stop Pushbutton (NC)".to_string(),
                is_input: true,
            },
            IOPortMapping {
                plc_address: "X2".to_string(),
                iec_address: "X2".to_string(),
                symbol: "SENS_LIMIT".to_string(),
                hw_pin: "X2".to_string(),
                description: "Proximity Limit Switch".to_string(),
                is_input: true,
            },
            IOPortMapping {
                plc_address: "X3".to_string(),
                iec_address: "X3".to_string(),
                symbol: "EMERGENCY".to_string(),
                hw_pin: "X3".to_string(),
                description: "Emergency Stop".to_string(),
                is_input: true,
            },
            IOPortMapping {
                plc_address: "Y0".to_string(),
                iec_address: "Y0".to_string(),
                symbol: "MOTOR_RUN".to_string(),
                hw_pin: "Y0".to_string(),
                description: "Main Motor Contactor".to_string(),
                is_input: false,
            },
            IOPortMapping {
                plc_address: "Y1".to_string(),
                iec_address: "Y1".to_string(),
                symbol: "LAMP_RUN".to_string(),
                hw_pin: "Y1".to_string(),
                description: "Running Indicator Lamp (Green)".to_string(),
                is_input: false,
            },
            IOPortMapping {
                plc_address: "Y2".to_string(),
                iec_address: "Y2".to_string(),
                symbol: "ALARM_BUZZER".to_string(),
                hw_pin: "Y2".to_string(),
                description: "Warning Alarm Buzzer".to_string(),
                is_input: false,
            },
            IOPortMapping {
                plc_address: "Y3".to_string(),
                iec_address: "Y3".to_string(),
                symbol: "LAMP_FAULT".to_string(),
                hw_pin: "Y3".to_string(),
                description: "Fault Indicator Lamp (Red)".to_string(),
                is_input: false,
            },
        ]
    }

    pub fn new_demo_program() -> Self {
        let mut id_counter = 100u64;
        let mut next_id = || {
            id_counter += 1;
            id_counter
        };

        // Rung 0: [Parallel( [X0:START_PB], [Y0:MOTOR_RUN] )] -> [X1:STOP_PB (NC)] -> (Y0:MOTOR_RUN)
        let branch_start_seal = LadderElement::new_branch(
            next_id(),
            vec![
                vec![LadderElement::new_contact(next_id(), "X0", "START_PB", ContactMode::NormallyOpen)],
                vec![LadderElement::new_contact(next_id(), "Y0", "MOTOR_RUN", ContactMode::NormallyOpen)],
            ],
        );
        let contact_stop = LadderElement::new_contact(next_id(), "X1", "STOP_PB", ContactMode::NormallyClosed);
        let coil_motor = LadderElement::new_coil(next_id(), "Y0", "MOTOR_RUN", CoilMode::Normal);

        let rung0 = Rung {
            id: 0,
            comment: "Main Motor Start/Stop with Self-Holding Latch".to_string(),
            elements: vec![branch_start_seal, contact_stop, coil_motor],
            is_energized: false,
        };

        // Rung 1: [Y0:MOTOR_RUN] -> (Y1:LAMP_RUN)
        let contact_motor_aux = LadderElement::new_contact(next_id(), "Y0", "MOTOR_RUN", ContactMode::NormallyOpen);
        let coil_lamp = LadderElement::new_coil(next_id(), "Y1", "LAMP_RUN", CoilMode::Normal);

        let rung1 = Rung {
            id: 1,
            comment: "Running Indicator Lamp follows Motor Status".to_string(),
            elements: vec![contact_motor_aux, coil_lamp],
            is_energized: false,
        };

        // Rung 2: [Y0:MOTOR_RUN] -> [TON T0 3000ms] -> (Y2:ALARM_BUZZER)
        let contact_m_timer = LadderElement::new_contact(next_id(), "Y0", "MOTOR_RUN", ContactMode::NormallyOpen);
        let ton_t0 = LadderElement::new_ton(next_id(), "T0", "DELAY_ALARM", 3000);
        let contact_t0_done = LadderElement::new_contact(next_id(), "T0", "T0_DONE", ContactMode::NormallyOpen);
        let coil_buzzer = LadderElement::new_coil(next_id(), "Y2", "ALARM_BUZZER", CoilMode::Normal);

        let rung2 = Rung {
            id: 2,
            comment: "Timer On Delay (3s) activates Warning Alarm".to_string(),
            elements: vec![contact_m_timer, ton_t0, contact_t0_done, coil_buzzer],
            is_energized: false,
        };

        let mut prog = Self {
            title: "Ladder Program By FXLadder Studio [PksofttecH]".to_string(),
            hardware: FX3U_HARDWARE_NAME.to_string(),
            rungs: vec![rung0, rung1, rung2],
            symbols: GlobalSymbolTable::default(),
            io_mappings: Self::default_fx3u_io(),
            next_element_id: id_counter + 1,
            fx_parameter_header: None,
            io_config_counts: None,
        };
        prog.sync_symbols_from_elements_and_io();
        prog
    }

    pub fn add_rung(&mut self) -> usize {
        let id = self.rungs.len();
        self.rungs.push(Rung::new(id));
        id
    }

    pub fn insert_rung(&mut self, index: usize) -> usize {
        let new_id = index.min(self.rungs.len());
        self.rungs.insert(new_id, Rung::new(new_id));
        self.reindex_rungs();
        new_id
    }

    pub fn copy_rung_at(&mut self, src_idx: usize, insert_idx: usize) -> usize {
        if let Some(rung) = self.rungs.get(src_idx).cloned() {
            let mut cloned = rung;
            for el in &mut cloned.elements {
                el.reassign_ids(&mut self.next_element_id);
            }
            let target = insert_idx.min(self.rungs.len());
            self.rungs.insert(target, cloned);
            self.reindex_rungs();
            target
        } else {
            src_idx
        }
    }

    pub fn delete_rung(&mut self, index: usize) {
        if index < self.rungs.len() && self.rungs.len() > 1 {
            self.rungs.remove(index);
            self.reindex_rungs();
        } else if self.rungs.len() == 1 {
            self.rungs[0].elements.clear();
            self.rungs[0].comment.clear();
        }
    }

    pub fn move_rung_up(&mut self, index: usize) -> usize {
        if index > 0 && index < self.rungs.len() {
            self.rungs.swap(index, index - 1);
            self.reindex_rungs();
            index - 1
        } else {
            index
        }
    }

    pub fn move_rung_down(&mut self, index: usize) -> usize {
        if index + 1 < self.rungs.len() {
            self.rungs.swap(index, index + 1);
            self.reindex_rungs();
            index + 1
        } else {
            index
        }
    }

    pub fn reindex_rungs(&mut self) {
        for (idx, rung) in self.rungs.iter_mut().enumerate() {
            rung.id = idx;
        }
    }

    /// Normalize a Mitsubishi FX1N / FX3U address string to canonical uppercase form
    /// (e.g. "x0" -> "X0", "X00" -> "X0", "y01" -> "Y1", "m0" -> "M0", "d00" -> "D0", "t0" -> "T0", "c0" -> "C0").
    pub fn canonical_address(addr: &str) -> String {
        let upper = addr.trim().to_ascii_uppercase();
        let mut chars = upper.chars();
        let Some(pfx) = chars.next() else {
            return upper;
        };
        let rest = chars.as_str();
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            return upper;
        }
        match pfx {
            'X' | 'Y' => {
                if !rest.chars().any(|c| c == '8' || c == '9') {
                    if let Ok(oct) = usize::from_str_radix(rest, 8) {
                        return format!("{}{:o}", pfx, oct);
                    }
                }
                let trimmed = rest.trim_start_matches('0');
                format!("{}{}", pfx, if trimmed.is_empty() { "0" } else { trimmed })
            }
            'M' | 'D' | 'T' | 'C' => {
                if let Ok(n) = rest.parse::<usize>() {
                    format!("{}{}", pfx, n)
                } else {
                    upper
                }
            }
            _ => upper,
        }
    }

    /// Resolve user-defined symbol for an address: checks GlobalSymbolTable first, then io_mappings.
    pub fn resolve_user_symbol(&self, addr: &str) -> Option<&str> {
        let clean = addr.trim();
        if clean.is_empty() {
            return None;
        }
        if let Some(sym) = self.symbols.get_symbol(clean) {
            if !sym.is_empty() {
                return Some(sym);
            }
        }
        let canon = Self::canonical_address(clean);
        for io in &self.io_mappings {
            if io.plc_address.eq_ignore_ascii_case(clean)
                || io.iec_address.eq_ignore_ascii_case(clean)
                || io.plc_address.eq_ignore_ascii_case(&canon)
                || io.iec_address.eq_ignore_ascii_case(&canon)
            {
                if !io.symbol.is_empty() {
                    return Some(&io.symbol);
                }
            }
        }
        None
    }

    /// Resolve symbol for an address: checks user-defined symbols (GlobalSymbolTable / io_mappings)
    /// first, then falls back to built-in FX1N/FX3U special register auto-tags (`M8xxx` / `D8xxx`).
    pub fn resolve_symbol(&self, addr: &str) -> Option<&str> {
        self.resolve_user_symbol(addr)
            .or_else(|| crate::special_regs::special_register_auto_tag(addr))
    }

    /// Harvest and synchronize symbols from `io_mappings` and all ladder elements
    /// into the GlobalSymbolTable (`self.symbols`).
    pub fn sync_symbols_from_elements_and_io(&mut self) {
        for io in &self.io_mappings {
            if !io.symbol.is_empty() {
                let addr = if !io.iec_address.is_empty() {
                    &io.iec_address
                } else {
                    &io.plc_address
                };
                if self.symbols.get_symbol(addr).is_none() {
                    self.symbols.set_symbol(addr, &io.symbol, Some(&io.description));
                }
            }
        }

        fn harvest_from_elem(el: &LadderElement, syms: &mut GlobalSymbolTable) {
            if el.element_type != TypeTag::Branch && el.element_type != TypeTag::FxFunc {
                if !el.symbol.is_empty() && !el.symbol.eq_ignore_ascii_case(&el.name) {
                    if syms.get_symbol(&el.name).is_none() {
                        syms.set_symbol(&el.name, &el.symbol, Some(&el.comment));
                    }
                }
            }
            for path in &el.branch_paths {
                for sub in path {
                    harvest_from_elem(sub, syms);
                }
            }
        }

        for rung in &self.rungs {
            for el in &rung.elements {
                harvest_from_elem(el, &mut self.symbols);
            }
        }
    }

    /// Resolve an element's address and symbol into standard IEC 61131-3 address and symbol.
    pub fn resolve_iec_and_symbol(&self, addr: &str, elem_symbol: &str) -> (String, String) {
        let trimmed = addr.trim();
        let canon = Self::canonical_address(trimmed);

        // 1. Check GlobalSymbolTable first (Single Source of Truth)
        if let Some(sym) = self.symbols.get_symbol(trimmed) {
            if !sym.is_empty() {
                return (canon, sym.to_string());
            }
        }

        // 2. Check I/O mappings
        let mut in_idx = 0;
        let mut out_idx = 0;
        for io in &self.io_mappings {
            let idx = if io.is_input {
                let c = in_idx;
                in_idx += 1;
                c
            } else {
                let c = out_idx;
                out_idx += 1;
                c
            };
            let io_iec = io.iec_address(idx);
            if io.plc_address.eq_ignore_ascii_case(trimmed)
                || io_iec.eq_ignore_ascii_case(trimmed)
                || (!io.symbol.is_empty() && io.symbol.eq_ignore_ascii_case(trimmed))
            {
                let sym = if !elem_symbol.trim().is_empty()
                    && !elem_symbol.eq_ignore_ascii_case(trimmed)
                    && !elem_symbol.eq_ignore_ascii_case(&io.plc_address)
                {
                    elem_symbol.trim().to_string()
                } else {
                    io.symbol.clone()
                };
                return (io_iec, sym);
            }
        }

        let sym = if !elem_symbol.trim().is_empty() {
            elem_symbol.trim().to_string()
        } else {
            canon.clone()
        };
        (canon, sym)
    }

    /// Collect all unique leaf elements in the program with resolved (raw_name, iec_address, symbol, el_type, val_str)
    pub fn collect_all_iec_elements(&self) -> Vec<(String, String, String, TypeTag, String)> {
        let mut raw_list = Vec::new();
        for rung in &self.rungs {
            for el in &rung.elements {
                Self::collect_elem_with_symbol_recursive(el, &mut raw_list);
            }
        }
        raw_list
            .into_iter()
            .map(|(name, sym, el_type, val_str)| {
                let (iec, resolved_sym) = self.resolve_iec_and_symbol(&name, &sym);
                (name, iec, resolved_sym, el_type, val_str)
            })
            .collect()
    }

    /// Collect all unique leaf elements in the program for the right-side Elements list
    pub fn collect_all_elements(&self) -> Vec<(String, TypeTag, String)> {
        let mut list = Vec::new();
        for rung in &self.rungs {
            for el in &rung.elements {
                Self::collect_elem_recursive(el, &mut list);
            }
        }
        list
    }

    fn collect_elem_with_symbol_recursive(
        el: &LadderElement,
        list: &mut Vec<(String, String, TypeTag, String)>,
    ) {
        match el.element_type {
            TypeTag::Branch => {
                for path in &el.branch_paths {
                    for sub in path {
                        Self::collect_elem_with_symbol_recursive(sub, list);
                    }
                }
            }
            TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit => {}
            _ => {
                if !list.iter().any(|(name, _, t, _)| name == &el.name && *t == el.element_type) {
                    let val_str = match el.element_type {
                        TypeTag::Ton | TypeTag::Ctu => format!("{}", el.preset_value),
                        TypeTag::FxFunc => el
                            .fx_func
                            .as_ref()
                            .map(|fx| fx.format_instruction())
                            .unwrap_or_else(|| "MOV".to_string()),
                        _ => {
                            if el.is_energized {
                                "1".to_string()
                            } else {
                                "0".to_string()
                            }
                        }
                    };
                    list.push((el.name.clone(), el.symbol.clone(), el.element_type, val_str));
                }
            }
        }
    }

    fn collect_elem_recursive(el: &LadderElement, list: &mut Vec<(String, TypeTag, String)>) {
        match el.element_type {
            TypeTag::Branch => {
                for path in &el.branch_paths {
                    for sub in path {
                        Self::collect_elem_recursive(sub, list);
                    }
                }
            }
            TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit => {}
            _ => {
                if !list.iter().any(|(name, t, _)| name == &el.name && *t == el.element_type) {
                    let val_str = match el.element_type {
                        TypeTag::Ton | TypeTag::Ctu => format!("{}", el.preset_value),
                        TypeTag::FxFunc => el
                            .fx_func
                            .as_ref()
                            .map(|fx| fx.format_instruction())
                            .unwrap_or_else(|| "MOV".to_string()),
                        _ => {
                            if el.is_energized {
                                "1".to_string()
                            } else {
                                "0".to_string()
                            }
                        }
                    };
                    list.push((el.name.clone(), el.element_type, val_str));
                }
            }
        }
    }
}

/// Functional category for Mitsubishi FX1N / FX3U Applied Instructions (`FNC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FxFuncCategory {
    DataMove,
    Compare,
    Arithmetic,
    BitwiseRotate,
    FifoShift,
    ProgramFlow,
    MotionPwm,
    RtcClock,
    CommModbus,
}

impl FxFuncCategory {
    pub fn label(&self) -> &'static str {
        match self {
            Self::DataMove => "Data Move & Block",
            Self::Compare => "Compare",
            Self::Arithmetic => "Arithmetic (Math)",
            Self::BitwiseRotate => "Bitwise & Rotate",
            Self::FifoShift => "FIFO Shift",
            Self::ProgramFlow => "Program Flow",
            Self::MotionPwm => "Motion / PWM",
            Self::RtcClock => "RTC / Clock",
            Self::CommModbus => "RS-485 / Modbus",
        }
    }
}

/// 75 standard Mitsubishi FX1N/FX3U Applied Instructions (`FNC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FxFuncOp {
    // Data Move & Block (10)
    Mov,
    Dmov,
    Movp,
    Bmov,
    Fmov,
    Xch,
    Zrst,
    Bcd,
    Bin,
    Swap,
    // Compare (9)
    Cmp,
    Dcmp,
    Zcp,
    CmpEq,
    CmpGt,
    CmpLt,
    CmpNe,
    CmpLe,
    CmpGe,
    // Arithmetic / Math (15)
    Add,
    Sub,
    Mul,
    Div,
    Inc,
    Dec,
    Incp,
    Decp,
    Dadd,
    Dsub,
    Dmul,
    Ddiv,
    Dinc,
    Ddec,
    Neg,
    // Bitwise & Rotate (11)
    Wand,
    Wor,
    Wxor,
    Rol,
    Ror,
    Alt,
    Altp,
    Deco,
    Enco,
    Pls,
    Plf,
    // FIFO & Bit Shift (4)
    Sfwr,
    Sfrd,
    Sftr,
    Sftl,
    // Program Flow (10)
    Cj,
    Call,
    Sret,
    Fend,
    For,
    Next,
    Mc,
    Mcr,
    Stl,
    Ret,
    // Motion / PWM (6)
    Plsy,
    Pwm,
    Plsr,
    Zrn,
    Drvi,
    Drva,
    // RTC / Clock (2)
    Trd,
    Twr,
    // RS-485 / Modbus / Inverter (8)
    From,
    To,
    Rs,
    Adprw,
    Ivck,
    Ivdr,
    Ivrd,
    Ivwr,
}

impl FxFuncOp {
    pub const ALL: [FxFuncOp; 75] = [
        Self::Mov,
        Self::Dmov,
        Self::Movp,
        Self::Bmov,
        Self::Fmov,
        Self::Xch,
        Self::Zrst,
        Self::Bcd,
        Self::Bin,
        Self::Swap,
        Self::Cmp,
        Self::Dcmp,
        Self::Zcp,
        Self::CmpEq,
        Self::CmpGt,
        Self::CmpLt,
        Self::CmpNe,
        Self::CmpLe,
        Self::CmpGe,
        Self::Add,
        Self::Sub,
        Self::Mul,
        Self::Div,
        Self::Inc,
        Self::Dec,
        Self::Incp,
        Self::Decp,
        Self::Dadd,
        Self::Dsub,
        Self::Dmul,
        Self::Ddiv,
        Self::Dinc,
        Self::Ddec,
        Self::Neg,
        Self::Wand,
        Self::Wor,
        Self::Wxor,
        Self::Rol,
        Self::Ror,
        Self::Alt,
        Self::Altp,
        Self::Deco,
        Self::Enco,
        Self::Pls,
        Self::Plf,
        Self::Sfwr,
        Self::Sfrd,
        Self::Sftr,
        Self::Sftl,
        Self::Cj,
        Self::Call,
        Self::Sret,
        Self::Fend,
        Self::For,
        Self::Next,
        Self::Mc,
        Self::Mcr,
        Self::Stl,
        Self::Ret,
        Self::Plsy,
        Self::Pwm,
        Self::Plsr,
        Self::Zrn,
        Self::Drvi,
        Self::Drva,
        Self::Trd,
        Self::Twr,
        Self::From,
        Self::To,
        Self::Rs,
        Self::Adprw,
        Self::Ivck,
        Self::Ivdr,
        Self::Ivrd,
        Self::Ivwr,
    ];

    pub fn mnemonic(&self) -> &'static str {
        match self {
            Self::Mov => "MOV",
            Self::Dmov => "DMOV",
            Self::Movp => "MOVP",
            Self::Bmov => "BMOV",
            Self::Fmov => "FMOV",
            Self::Xch => "XCH",
            Self::Zrst => "ZRST",
            Self::Bcd => "BCD",
            Self::Bin => "BIN",
            Self::Swap => "SWAP",
            Self::Cmp => "CMP",
            Self::Dcmp => "DCMP",
            Self::Zcp => "ZCP",
            Self::CmpEq => "LD=",
            Self::CmpGt => "LD>",
            Self::CmpLt => "LD<",
            Self::CmpNe => "LD<>",
            Self::CmpLe => "LD<=",
            Self::CmpGe => "LD>=",
            Self::Add => "ADD",
            Self::Sub => "SUB",
            Self::Mul => "MUL",
            Self::Div => "DIV",
            Self::Inc => "INC",
            Self::Dec => "DEC",
            Self::Incp => "INCP",
            Self::Decp => "DECP",
            Self::Dadd => "DADD",
            Self::Dsub => "DSUB",
            Self::Dmul => "DMUL",
            Self::Ddiv => "DDIV",
            Self::Dinc => "DINC",
            Self::Ddec => "DDEC",
            Self::Neg => "NEG",
            Self::Wand => "WAND",
            Self::Wor => "WOR",
            Self::Wxor => "WXOR",
            Self::Rol => "ROL",
            Self::Ror => "ROR",
            Self::Alt => "ALT",
            Self::Altp => "ALTP",
            Self::Deco => "DECO",
            Self::Enco => "ENCO",
            Self::Pls => "PLS",
            Self::Plf => "PLF",
            Self::Sfwr => "SFWR",
            Self::Sfrd => "SFRD",
            Self::Sftr => "SFTR",
            Self::Sftl => "SFTL",
            Self::Cj => "CJ",
            Self::Call => "CALL",
            Self::Sret => "SRET",
            Self::Fend => "FEND",
            Self::For => "FOR",
            Self::Next => "NEXT",
            Self::Mc => "MC",
            Self::Mcr => "MCR",
            Self::Stl => "STL",
            Self::Ret => "RET",
            Self::Plsy => "PLSY",
            Self::Pwm => "PWM",
            Self::Plsr => "PLSR",
            Self::Zrn => "ZRN",
            Self::Drvi => "DRVI",
            Self::Drva => "DRVA",
            Self::Trd => "TRD",
            Self::Twr => "TWR",
            Self::From => "FROM",
            Self::To => "TO",
            Self::Rs => "RS",
            Self::Adprw => "ADPRW",
            Self::Ivck => "IVCK",
            Self::Ivdr => "IVDR",
            Self::Ivrd => "IVRD",
            Self::Ivwr => "IVWR",
        }
    }

    pub fn from_mnemonic(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "MOV" => Some(Self::Mov),
            "DMOV" => Some(Self::Dmov),
            "MOVP" => Some(Self::Movp),
            "BMOV" => Some(Self::Bmov),
            "FMOV" => Some(Self::Fmov),
            "XCH" => Some(Self::Xch),
            "ZRST" => Some(Self::Zrst),
            "BCD" => Some(Self::Bcd),
            "BIN" => Some(Self::Bin),
            "SWAP" => Some(Self::Swap),
            "CMP" => Some(Self::Cmp),
            "DCMP" => Some(Self::Dcmp),
            "ZCP" => Some(Self::Zcp),
            "LD=" => Some(Self::CmpEq),
            "LD>" => Some(Self::CmpGt),
            "LD<" => Some(Self::CmpLt),
            "LD<>" => Some(Self::CmpNe),
            "LD<=" => Some(Self::CmpLe),
            "LD>=" => Some(Self::CmpGe),
            "ADD" => Some(Self::Add),
            "SUB" => Some(Self::Sub),
            "MUL" => Some(Self::Mul),
            "DIV" => Some(Self::Div),
            "INC" => Some(Self::Inc),
            "DEC" => Some(Self::Dec),
            "INCP" => Some(Self::Incp),
            "DECP" => Some(Self::Decp),
            "DADD" => Some(Self::Dadd),
            "DSUB" => Some(Self::Dsub),
            "DMUL" => Some(Self::Dmul),
            "DDIV" => Some(Self::Ddiv),
            "DINC" => Some(Self::Dinc),
            "DDEC" => Some(Self::Ddec),
            "NEG" => Some(Self::Neg),
            "WAND" => Some(Self::Wand),
            "WOR" => Some(Self::Wor),
            "WXOR" => Some(Self::Wxor),
            "ROL" => Some(Self::Rol),
            "ROR" => Some(Self::Ror),
            "ALT" => Some(Self::Alt),
            "ALTP" => Some(Self::Altp),
            "DECO" => Some(Self::Deco),
            "ENCO" => Some(Self::Enco),
            "PLS" => Some(Self::Pls),
            "PLF" => Some(Self::Plf),
            "SFWR" => Some(Self::Sfwr),
            "SFRD" => Some(Self::Sfrd),
            "SFTR" => Some(Self::Sftr),
            "SFTL" => Some(Self::Sftl),
            "CJ" => Some(Self::Cj),
            "CALL" => Some(Self::Call),
            "SRET" => Some(Self::Sret),
            "FEND" => Some(Self::Fend),
            "FOR" => Some(Self::For),
            "NEXT" => Some(Self::Next),
            "MC" => Some(Self::Mc),
            "MCR" => Some(Self::Mcr),
            "STL" => Some(Self::Stl),
            "RET" => Some(Self::Ret),
            "PLSY" => Some(Self::Plsy),
            "PWM" => Some(Self::Pwm),
            "PLSR" => Some(Self::Plsr),
            "ZRN" => Some(Self::Zrn),
            "DRVI" => Some(Self::Drvi),
            "DRVA" => Some(Self::Drva),
            "TRD" => Some(Self::Trd),
            "TWR" => Some(Self::Twr),
            "FROM" => Some(Self::From),
            "TO" => Some(Self::To),
            "RS" => Some(Self::Rs),
            "ADPRW" => Some(Self::Adprw),
            "IVCK" => Some(Self::Ivck),
            "IVDR" => Some(Self::Ivdr),
            "IVRD" => Some(Self::Ivrd),
            "IVWR" => Some(Self::Ivwr),
            _ => None,
        }
    }

    pub fn category(&self) -> FxFuncCategory {
        match self {
            Self::Mov
            | Self::Dmov
            | Self::Movp
            | Self::Bmov
            | Self::Fmov
            | Self::Xch
            | Self::Zrst
            | Self::Bcd
            | Self::Bin
            | Self::Swap => FxFuncCategory::DataMove,
            Self::Cmp
            | Self::Dcmp
            | Self::Zcp
            | Self::CmpEq
            | Self::CmpGt
            | Self::CmpLt
            | Self::CmpNe
            | Self::CmpLe
            | Self::CmpGe => FxFuncCategory::Compare,
            Self::Add
            | Self::Sub
            | Self::Mul
            | Self::Div
            | Self::Inc
            | Self::Dec
            | Self::Incp
            | Self::Decp
            | Self::Dadd
            | Self::Dsub
            | Self::Dmul
            | Self::Ddiv
            | Self::Dinc
            | Self::Ddec
            | Self::Neg => FxFuncCategory::Arithmetic,
            Self::Wand
            | Self::Wor
            | Self::Wxor
            | Self::Rol
            | Self::Ror
            | Self::Alt
            | Self::Altp
            | Self::Deco
            | Self::Enco
            | Self::Pls
            | Self::Plf => FxFuncCategory::BitwiseRotate,
            Self::Sfwr | Self::Sfrd | Self::Sftr | Self::Sftl => FxFuncCategory::FifoShift,
            Self::Cj
            | Self::Call
            | Self::Sret
            | Self::Fend
            | Self::For
            | Self::Next
            | Self::Mc
            | Self::Mcr
            | Self::Stl
            | Self::Ret => FxFuncCategory::ProgramFlow,
            Self::Plsy | Self::Pwm | Self::Plsr | Self::Zrn | Self::Drvi | Self::Drva => {
                FxFuncCategory::MotionPwm
            }
            Self::Trd | Self::Twr => FxFuncCategory::RtcClock,
            Self::From
            | Self::To
            | Self::Rs
            | Self::Adprw
            | Self::Ivck
            | Self::Ivdr
            | Self::Ivrd
            | Self::Ivwr => FxFuncCategory::CommModbus,
        }
    }

    pub fn arity(&self) -> usize {
        match self {
            Self::Sret | Self::Fend | Self::Next | Self::Ret => 0,
            Self::Inc
            | Self::Dec
            | Self::Incp
            | Self::Decp
            | Self::Dinc
            | Self::Ddec
            | Self::Neg
            | Self::Swap
            | Self::Alt
            | Self::Altp
            | Self::Pls
            | Self::Plf
            | Self::Cj
            | Self::Call
            | Self::For
            | Self::Mcr
            | Self::Stl
            | Self::Trd
            | Self::Twr => 1,
            Self::Mov
            | Self::Dmov
            | Self::Movp
            | Self::Xch
            | Self::Zrst
            | Self::Bcd
            | Self::Bin
            | Self::CmpEq
            | Self::CmpGt
            | Self::CmpLt
            | Self::CmpNe
            | Self::CmpLe
            | Self::CmpGe
            | Self::Rol
            | Self::Ror
            | Self::Mc => 2,
            Self::Bmov
            | Self::Fmov
            | Self::Cmp
            | Self::Dcmp
            | Self::Add
            | Self::Sub
            | Self::Mul
            | Self::Div
            | Self::Dadd
            | Self::Dsub
            | Self::Dmul
            | Self::Ddiv
            | Self::Wand
            | Self::Wor
            | Self::Wxor
            | Self::Deco
            | Self::Enco
            | Self::Sfwr
            | Self::Sfrd
            | Self::Plsy
            | Self::Pwm
            | Self::Ivck
            | Self::Ivdr
            | Self::Ivrd
            | Self::Ivwr => 3,
            Self::Zcp
            | Self::Sftr
            | Self::Sftl
            | Self::Plsr
            | Self::Zrn
            | Self::Drvi
            | Self::Drva
            | Self::From
            | Self::To
            | Self::Rs => 4,
            Self::Adprw => 5,
        }
    }

    pub fn operand_labels(&self) -> &'static [&'static str] {
        match self {
            Self::Sret | Self::Fend | Self::Next | Self::Ret => &[],
            Self::Mov | Self::Dmov | Self::Movp => &["S (Source)", "D (Dest)"],
            Self::Bmov => &["S (Src Start)", "D (Dst Start)", "n (Count)"],
            Self::Fmov => &["S (Fill Value)", "D (Dst Start)", "n (Count)"],
            Self::Xch => &["D1 (Reg A)", "D2 (Reg B)"],
            Self::Zrst => &["D1 (Range Start)", "D2 (Range End)"],
            Self::Bcd => &["S (BIN)", "D (BCD)"],
            Self::Bin => &["S (BCD)", "D (BIN)"],
            Self::Swap => &["D (Word)"],
            Self::Cmp => &["S1 (Value A)", "S2 (Value B)", "D (3 Bits: >,=, <)"],
            Self::Dcmp => &["S1 (32-bit)", "S2 (32-bit)", "D (M bits)"],
            Self::Zcp => &["S1 (Low)", "S2 (High)", "S (Value)", "D (3 Bits)"],
            Self::CmpEq
            | Self::CmpGt
            | Self::CmpLt
            | Self::CmpNe
            | Self::CmpLe
            | Self::CmpGe => &["S1", "S2"],
            Self::Add | Self::Sub | Self::Mul | Self::Div => {
                &["S1 (Operand A)", "S2 (Operand B)", "D (Result)"]
            }
            Self::Dadd | Self::Dsub | Self::Dmul | Self::Ddiv => {
                &["S1 (32-bit)", "S2 (32-bit)", "D (Dest)"]
            }
            Self::Inc | Self::Dec | Self::Incp | Self::Decp => &["D (Target Reg)"],
            Self::Dinc | Self::Ddec => &["D (32-bit)"],
            Self::Neg => &["D (Word)"],
            Self::Wand | Self::Wor | Self::Wxor => {
                &["S1 (Operand A)", "S2 (Mask/B)", "D (Result)"]
            }
            Self::Rol | Self::Ror => &["D (Target Reg)", "n (Shift Bits)"],
            Self::Alt | Self::Altp => &["D (Bit)"],
            Self::Pls | Self::Plf => &["D (Bit M/Y)"],
            Self::Deco | Self::Enco => &["S (Src)", "D (Dst)", "n (Bits 1..8)"],
            Self::Sfwr => &["S (Push Value)", "D (FIFO Head)", "n (FIFO Size)"],
            Self::Sfrd => &["S (FIFO Head)", "D (Pop Dest)", "n (FIFO Size)"],
            Self::Sftr | Self::Sftl => &["S (Src Bit)", "D (Dst Bit)", "n1 (Len)", "n2 (Shift)"],
            Self::Cj => &["P (Pointer)"],
            Self::Call => &["P (Subroutine)"],
            Self::For => &["n (Loop Count)"],
            Self::Mc => &["N (Nest 0..7)", "M (Control Bit)"],
            Self::Mcr => &["N (Nest 0..7)"],
            Self::Stl => &["S (State Bit)"],
            Self::Plsy => &["S1 (Freq Hz)", "S2 (Pulses)", "D (Y0/Y1)"],
            Self::Pwm => &["S1 (On ms)", "S2 (Period ms)", "D (Y0/Y1)"],
            Self::Plsr => &["S1 (Max Hz)", "S2 (Pulses)", "S3 (Accel ms)", "D (Y0/Y1)"],
            Self::Zrn => &["S1 (Home Hz)", "S2 (Creep Hz)", "S3 (DOG X)", "D (Y0/Y1)"],
            Self::Drvi => &["S1 (Rel Pulses)", "S2 (Freq Hz)", "D1 (Pulse Y)", "D2 (Dir Y)"],
            Self::Drva => &["S1 (Abs Pos)", "S2 (Freq Hz)", "D1 (Pulse Y)", "D2 (Dir Y)"],
            Self::Trd => &["D (7 words: Y..W)"],
            Self::Twr => &["S (7 words: Y..W)"],
            Self::From => &["m1 (FC/Slave)", "m2 (MB Addr)", "D (Dest)", "n (Count)"],
            Self::To => &["m1 (FC/Slave)", "m2 (MB Addr)", "S (Src)", "n (Count)"],
            Self::Rs => &["S (Send)", "m (TxLen)", "D (Recv)", "n (RxLen)"],
            Self::Adprw => &[
                "S1 (Slave)",
                "S2 (Func)",
                "S3 (Addr)",
                "S4 (Count)",
                "D (Data)",
            ],
            Self::Ivck => &["S1 (Station)", "S2 (Cmd Code)", "D (Status)"],
            Self::Ivdr => &["S1 (Station)", "S2 (Cmd Code)", "S3 (Data)"],
            Self::Ivrd => &["S1 (Station)", "S2 (Param)", "D (Dest)"],
            Self::Ivwr => &["S1 (Station)", "S2 (Param)", "S3 (Data)"],
        }
    }

    pub fn default_args(&self) -> [&'static str; 5] {
        match self {
            Self::Mov => ["K100", "D0", "", "", ""],
            Self::Dmov => ["K80000", "D0", "", "", ""],
            Self::Movp => ["D0", "D10", "", "", ""],
            Self::Bmov => ["D0", "D100", "K10", "", ""],
            Self::Fmov => ["K0", "D100", "K10", "", ""],
            Self::Xch => ["D0", "D1", "", "", ""],
            Self::Zrst => ["D0", "D99", "", "", ""],
            Self::Bcd => ["D0", "D10", "", "", ""],
            Self::Bin => ["D0", "D10", "", "", ""],
            Self::Swap => ["D0", "", "", "", ""],
            Self::Cmp => ["D0", "D1", "M0", "", ""],
            Self::Dcmp => ["D0", "K1000", "M0", "", ""],
            Self::Zcp => ["K10", "K100", "D0", "M0", ""],
            Self::CmpEq
            | Self::CmpGt
            | Self::CmpLt
            | Self::CmpNe
            | Self::CmpLe
            | Self::CmpGe => ["D0", "K10", "", "", ""],
            Self::Add => ["D0", "D1", "D2", "", ""],
            Self::Sub => ["D0", "D1", "D2", "", ""],
            Self::Mul => ["D0", "D1", "D2", "", ""],
            Self::Div => ["D0", "D1", "D2", "", ""],
            Self::Inc => ["D0", "", "", "", ""],
            Self::Dec => ["D0", "", "", "", ""],
            Self::Incp => ["D0", "", "", "", ""],
            Self::Decp => ["D0", "", "", "", ""],
            Self::Dadd => ["D0", "D2", "D4", "", ""],
            Self::Dsub => ["D0", "D2", "D4", "", ""],
            Self::Dmul => ["D0", "K10", "D4", "", ""],
            Self::Ddiv => ["D0", "K10", "D4", "", ""],
            Self::Dinc => ["D0", "", "", "", ""],
            Self::Ddec => ["D0", "", "", "", ""],
            Self::Neg => ["D0", "", "", "", ""],
            Self::Wand => ["D0", "D1", "D2", "", ""],
            Self::Wor => ["D0", "D1", "D2", "", ""],
            Self::Wxor => ["D0", "D1", "D2", "", ""],
            Self::Rol => ["D0", "K1", "", "", ""],
            Self::Ror => ["D0", "K1", "", "", ""],
            Self::Alt => ["M0", "", "", "", ""],
            Self::Altp => ["M0", "", "", "", ""],
            Self::Deco => ["D0", "M10", "K4", "", ""],
            Self::Enco => ["M10", "D0", "K4", "", ""],
            Self::Pls => ["M0", "", "", "", ""],
            Self::Plf => ["M0", "", "", "", ""],
            Self::Sfwr => ["D0", "D100", "K10", "", ""],
            Self::Sfrd => ["D100", "D0", "K10", "", ""],
            Self::Sftr => ["M0", "M10", "K8", "K1", ""],
            Self::Sftl => ["M0", "M10", "K8", "K1", ""],
            Self::Cj => ["P0", "", "", "", ""],
            Self::Call => ["P0", "", "", "", ""],
            Self::Sret => ["", "", "", "", ""],
            Self::Fend => ["", "", "", "", ""],
            Self::For => ["K10", "", "", "", ""],
            Self::Next => ["", "", "", "", ""],
            Self::Mc => ["K0", "M0", "", "", ""],
            Self::Mcr => ["K0", "", "", "", ""],
            Self::Stl => ["M100", "", "", "", ""],
            Self::Ret => ["", "", "", "", ""],
            Self::Plsy => ["K1000", "K500", "Y0", "", ""],
            Self::Pwm => ["K50", "K100", "Y0", "", ""],
            Self::Plsr => ["K2000", "K1000", "K200", "Y0", ""],
            Self::Zrn => ["K2000", "K200", "X0", "Y0", ""],
            Self::Drvi => ["K1000", "K1000", "Y0", "Y4", ""],
            Self::Drva => ["K5000", "K1000", "Y0", "Y4", ""],
            Self::Trd => ["D100", "", "", "", ""],
            Self::Twr => ["D100", "", "", "", ""],
            Self::From => ["H0301", "K0", "D10", "K2", ""],
            Self::To => ["H0601", "K0", "D20", "K1", ""],
            Self::Rs => ["D100", "K8", "D200", "K16", ""],
            Self::Adprw => ["K1", "H03", "K0", "K2", "D10"],
            Self::Ivck => ["K1", "H7A", "D10", "", ""],
            Self::Ivdr => ["K1", "HFA", "K2", "", ""],
            Self::Ivrd => ["K1", "H6F", "D10", "", ""],
            Self::Ivwr => ["K1", "H07", "K10", "", ""],
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::Mov => "16-bit Move: D := S",
            Self::Dmov => "32-bit Double Move: (D+1, D) := S32",
            Self::Movp => "16-bit Rising-Edge Pulse Move: D := S on ↑",
            Self::Bmov => "Block Move: copy n words from S.. to D..",
            Self::Fmov => "Fill Move: fill n words at D.. with S",
            Self::Xch => "16-bit Exchange: swap D1 and D2",
            Self::Zrst => "Zone Reset: clear inclusive range D1..=D2",
            Self::Bcd => "16-bit Binary to 4-digit BCD: D := BCD(S)",
            Self::Bin => "4-digit BCD to 16-bit Binary: D := BIN(S)",
            Self::Swap => "Byte Swap: swap high and low bytes of D",
            Self::Cmp => "16-bit Compare: sets D (>), D+1 (=), D+2 (<)",
            Self::Dcmp => "32-bit Compare: sets D (>), D+1 (=), D+2 (<)",
            Self::Zcp => "16-bit Zone Compare: sets D (<S1), D+1 (in), D+2 (>S2)",
            Self::CmpEq => "Contact Compare Equal: conducts when S1 == S2 (LD=/AND=/OR=, FNC 224/232/240)",
            Self::CmpGt => "Contact Compare Greater: conducts when S1 > S2 (LD>/AND>/OR>, FNC 225/233/241)",
            Self::CmpLt => "Contact Compare Less: conducts when S1 < S2 (LD</AND</OR<, FNC 226/234/242)",
            Self::CmpNe => "Contact Compare Not Equal: conducts when S1 != S2 (LD<>/AND<>/OR<>, FNC 228/236/244)",
            Self::CmpLe => "Contact Compare Less/Equal: conducts when S1 <= S2 (LD<=/AND<=/OR<=, FNC 229/237/245)",
            Self::CmpGe => "Contact Compare Greater/Equal: conducts when S1 >= S2 (LD>=/AND>=/OR>=, FNC 230/238/246)",
            Self::Add => "16-bit Signed Add: D := S1 + S2",
            Self::Sub => "16-bit Signed Subtract: D := S1 - S2",
            Self::Mul => "16-bit Multiply to 32-bit: (D+1, D) := S1 * S2",
            Self::Div => "16-bit Divide: D := S1 / S2, D+1 := S1 % S2",
            Self::Inc => "16-bit Increment: D := D + 1 every scan",
            Self::Dec => "16-bit Decrement: D := D - 1 every scan",
            Self::Incp => "16-bit Pulse Increment: D := D + 1 on ↑",
            Self::Decp => "16-bit Pulse Decrement: D := D - 1 on ↑",
            Self::Dadd => "32-bit Signed Add: (D+1, D) := S1 + S2",
            Self::Dsub => "32-bit Signed Subtract: (D+1, D) := S1 - S2",
            Self::Dmul => "32-bit Multiply to 64-bit: (D+3..D) := S1 * S2",
            Self::Ddiv => "32-bit Divide: (D+1, D) := S1 / S2, (D+3, D+2) := S1 % S2",
            Self::Dinc => "32-bit Increment: (D+1, D) := (D+1, D) + 1",
            Self::Ddec => "32-bit Decrement: (D+1, D) := (D+1, D) - 1",
            Self::Neg => "16-bit Two's Complement Negation: D := -D",
            Self::Wand => "16-bit Word AND: D := S1 & S2",
            Self::Wor => "16-bit Word OR: D := S1 | S2",
            Self::Wxor => "16-bit Word XOR: D := S1 ^ S2",
            Self::Rol => "16-bit Rotate Left by n bits",
            Self::Ror => "16-bit Rotate Right by n bits",
            Self::Alt => "Alternate State: toggle bit D every scan",
            Self::Altp => "Alternate State Pulse: toggle bit D on ↑",
            Self::Deco => "Decode n-bit value S into 2^n bits at D",
            Self::Enco => "Encode highest ON bit in 2^n bits at S into D",
            Self::Pls => "Rising-Edge Pulse Output: D ON for 1 scan on ↑ (FNC 216)",
            Self::Plf => "Falling-Edge Pulse Output: D ON for 1 scan on ↓ (FNC 217)",
            Self::Sfwr => "FIFO Write: push S into stack D (size n)",
            Self::Sfrd => "FIFO Read: pop oldest item from S into D (size n)",
            Self::Sftr => "Bit Shift Right: shift n1 bits at D right by n2, fill from S",
            Self::Sftl => "Bit Shift Left: shift n1 bits at D left by n2, fill from S",
            Self::Cj => "Conditional Jump to pointer P0..P127 (FNC 0)",
            Self::Call => "Call Subroutine at pointer P0..P127 (FNC 1)",
            Self::Sret => "Subroutine Return (FNC 2)",
            Self::Fend => "Main Routine End (FNC 6)",
            Self::For => "Start FOR..NEXT Loop n times (FNC 8)",
            Self::Next => "End FOR..NEXT Loop (FNC 9)",
            Self::Mc => "Master Control Start: nest N (0..7), control bit M (FNC 218)",
            Self::Mcr => "Master Control Reset: end nest N (0..7) (FNC 219)",
            Self::Stl => "Step Ladder Start: state bit S (FNC 220)",
            Self::Ret => "Step Ladder Return (FNC 221)",
            Self::Plsy => "Pulse Output: S1 Hz, S2 pulses on Y0/Y1 (FNC 57)",
            Self::Pwm => "PWM Output: S1 ON ms, S2 period ms on Y0/Y1 (FNC 58)",
            Self::Plsr => "Pulse Output with Ramp: S1 max Hz, S2 pulses, S3 accel ms on Y0/Y1 (FNC 59)",
            Self::Zrn => "Zero Return (Homing): S1 home Hz, S2 creep Hz, S3 DOG X, D Y0/Y1 (FNC 156)",
            Self::Drvi => "Relative Positioning: S1 rel pulses, S2 Hz, D1 pulse Y, D2 dir Y (FNC 158)",
            Self::Drva => "Absolute Positioning: S1 abs pos, S2 Hz, D1 pulse Y, D2 dir Y (FNC 159)",
            Self::Trd => "Time Read: copy RTC (Y,M,D,H,Min,Sec,W) to 7 words at D (FNC 166)",
            Self::Twr => "Time Write: set RTC from 7 words at S (FNC 167)",
            Self::From => "Modbus RTU Master Read / BFM Read (FNC 78): m1 (FC<<8|Slave), m2 (addr), D (dest), n (count)",
            Self::To => "Modbus RTU Master Write / BFM Write (FNC 79): m1 (FC<<8|Slave), m2 (addr), S (src), n (count)",
            Self::Rs => "Serial RS-485 Send/Receive (FNC 80): tx m words from S, rx n words to D",
            Self::Adprw => "Modbus RTU Master Read/Write (FNC 276): slave S1, func S2, addr S3, count S4, data D",
            Self::Ivck => "Mitsubishi Inverter Operation Check (FNC 270): station S1, cmd S2, status D",
            Self::Ivdr => "Mitsubishi Inverter Drive Control (FNC 271): station S1, cmd S2, data S3",
            Self::Ivrd => "Mitsubishi Inverter Parameter Read (FNC 272): station S1, param S2, dest D",
            Self::Ivwr => "Mitsubishi Inverter Parameter Write (FNC 273): station S1, param S2, data S3",
        }
    }

    pub fn is_inline_compare(self) -> bool {
        matches!(
            self,
            Self::CmpEq
                | Self::CmpGt
                | Self::CmpLt
                | Self::CmpNe
                | Self::CmpLe
                | Self::CmpGe
        )
    }

    pub fn inline_compare_symbol(self) -> Option<&'static str> {
        match self {
            Self::CmpEq => Some("="),
            Self::CmpGt => Some(">"),
            Self::CmpLt => Some("<"),
            Self::CmpNe => Some("<>"),
            Self::CmpLe => Some("<="),
            Self::CmpGe => Some(">="),
            _ => None,
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::CmpEq => "[= ] (LD=/AND=/OR=)",
            Self::CmpGt => "[> ] (LD>/AND>/OR>)",
            Self::CmpLt => "[< ] (LD</AND</OR<)",
            Self::CmpNe => "[<>] (LD<>/AND<>/OR<>)",
            Self::CmpLe => "[<=] (LD<=/AND<=/OR<=)",
            Self::CmpGe => "[>=] (LD>=/AND>=/OR>=)",
            _ => self.mnemonic(),
        }
    }

    pub fn is_pulse(&self) -> bool {
        matches!(self, Self::Movp | Self::Incp | Self::Decp | Self::Altp)
    }

    pub fn is_32bit(&self) -> bool {
        matches!(
            self,
            Self::Dmov
                | Self::Dcmp
                | Self::Dadd
                | Self::Dsub
                | Self::Dmul
                | Self::Ddiv
                | Self::Dinc
                | Self::Ddec
        )
    }

    pub fn primary_dest_arg_index(&self) -> usize {
        match self {
            Self::Inc
            | Self::Dec
            | Self::Incp
            | Self::Decp
            | Self::Dinc
            | Self::Ddec
            | Self::Neg
            | Self::Swap
            | Self::Alt
            | Self::Altp
            | Self::Pls
            | Self::Plf
            | Self::CmpEq
            | Self::CmpGt
            | Self::CmpLt
            | Self::CmpNe
            | Self::CmpLe
            | Self::CmpGe
            | Self::Rol
            | Self::Ror
            | Self::Zrst
            | Self::Cj
            | Self::Call
            | Self::Sret
            | Self::Fend
            | Self::For
            | Self::Next
            | Self::Mcr
            | Self::Stl
            | Self::Ret
            | Self::Trd
            | Self::Twr
            | Self::Ivdr
            | Self::Ivwr => 0,
            Self::Mov
            | Self::Dmov
            | Self::Movp
            | Self::Bmov
            | Self::Fmov
            | Self::Xch
            | Self::Bcd
            | Self::Bin
            | Self::Deco
            | Self::Enco
            | Self::Sfwr
            | Self::Sfrd
            | Self::Sftr
            | Self::Sftl
            | Self::Mc => 1,
            Self::Cmp
            | Self::Dcmp
            | Self::Add
            | Self::Sub
            | Self::Mul
            | Self::Div
            | Self::Dadd
            | Self::Dsub
            | Self::Dmul
            | Self::Ddiv
            | Self::Wand
            | Self::Wor
            | Self::Wxor
            | Self::Plsy
            | Self::Pwm
            | Self::Drvi
            | Self::Drva
            | Self::From
            | Self::To
            | Self::Rs
            | Self::Ivck
            | Self::Ivrd => 2,
            Self::Zcp | Self::Plsr | Self::Zrn => 3,
            Self::Adprw => 4,
        }
    }
}

fn deserialize_fx_args<'de, D>(deserializer: D) -> Result<[String; 5], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = Vec::<String>::deserialize(deserializer)?;
    let mut out = [
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    ];
    for (i, s) in v.into_iter().take(5).enumerate() {
        out[i] = s;
    }
    Ok(out)
}

/// Operand storage for a `TypeTag::FxFunc` element.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FxFuncParams {
    pub op: FxFuncOp,
    #[serde(default, deserialize_with = "deserialize_fx_args")]
    pub args: [String; 5],
}

impl FxFuncParams {
    pub fn new(op: FxFuncOp) -> Self {
        let defs = op.default_args();
        Self {
            op,
            args: [
                defs[0].to_string(),
                defs[1].to_string(),
                defs[2].to_string(),
                defs[3].to_string(),
                defs[4].to_string(),
            ],
        }
    }

    pub fn active_args(&self) -> &[String] {
        &self.args[..self.op.arity()]
    }

    pub fn format_instruction(&self) -> String {
        let mut out = String::from(self.op.mnemonic());
        for arg in self.active_args() {
            let trimmed = arg.trim();
            if !trimmed.is_empty() {
                out.push(' ');
                out.push_str(trimmed);
            }
        }
        out
    }

    pub fn format_display_instruction(&self) -> String {
        if let Some(sym) = self.op.inline_compare_symbol() {
            let mut out = String::from(sym);
            for arg in self.active_args() {
                let trimmed = arg.trim();
                if !trimmed.is_empty() {
                    out.push(' ');
                    out.push_str(trimmed);
                }
            }
            out
        } else {
            self.format_instruction()
        }
    }

    pub fn format_inline_compare(&self, prefix: &str) -> String {
        if let Some(sym) = self.op.inline_compare_symbol() {
            let mut out = format!("{}{}", prefix, sym);
            for arg in self.active_args() {
                let trimmed = arg.trim();
                if !trimmed.is_empty() {
                    out.push(' ');
                    out.push_str(trimmed);
                }
            }
            out
        } else {
            self.format_instruction()
        }
    }

    pub fn primary_dest(&self) -> &str {
        if self.op.arity() == 0 {
            ""
        } else {
            self.args[self.op.primary_dest_arg_index()].as_str()
        }
    }
}

#[cfg(test)]
mod fx_func_tests {
    use super::*;

    #[test]
    fn all_75_fx_func_ops_roundtrip_mnemonic_and_format() {
        assert_eq!(FxFuncOp::ALL.len(), 75);
        for op in FxFuncOp::ALL {
            let m = op.mnemonic();
            assert_eq!(FxFuncOp::from_mnemonic(m), Some(op));
            assert_eq!(FxFuncOp::from_mnemonic(&m.to_lowercase()), Some(op));
            assert_eq!(op.operand_labels().len(), op.arity());
            let el = LadderElement::new_fx_func(1, op);
            assert_eq!(el.element_type, TypeTag::FxFunc);
            let fx = el.fx_func.as_ref().unwrap();
            assert!(fx.format_instruction().starts_with(m));
            if op.arity() == 0 {
                assert!(fx.primary_dest().is_empty());
                assert_eq!(fx.format_instruction(), m);
            } else {
                assert!(!fx.primary_dest().is_empty());
            }
        }
        assert_eq!(
            FxFuncParams::new(FxFuncOp::Mov).format_instruction(),
            "MOV K100 D0"
        );
        assert_eq!(
            FxFuncParams::new(FxFuncOp::Zcp).format_instruction(),
            "ZCP K10 K100 D0 M0"
        );
        assert_eq!(
            FxFuncParams::new(FxFuncOp::From).format_instruction(),
            "FROM H0301 K0 D10 K2"
        );
        assert_eq!(
            FxFuncParams::new(FxFuncOp::To).format_instruction(),
            "TO H0601 K0 D20 K1"
        );
        assert_eq!(
            FxFuncParams::new(FxFuncOp::Rs).format_instruction(),
            "RS D100 K8 D200 K16"
        );
        assert_eq!(
            FxFuncParams::new(FxFuncOp::Adprw).format_instruction(),
            "ADPRW K1 H03 K0 K2 D10"
        );

        // Legacy 4-element JSON deserializes cleanly into 5-element args
        let legacy: FxFuncParams =
            serde_json::from_str(r#"{"op":"Mov","args":["K10","D5","",""]}"#).unwrap();
        assert_eq!(legacy.args[0], "K10");
        assert_eq!(legacy.args[1], "D5");
        assert_eq!(legacy.args[4], "");

        // Missing args deserializes cleanly to empty strings
        let missing: FxFuncParams = serde_json::from_str(r#"{"op":"Rs"}"#).unwrap();
        assert_eq!(missing.args, ["", "", "", "", ""]);
    }

    #[test]
    fn fx_series_metadata_limits_and_migration() {
        assert_eq!(FxSeries::default(), FxSeries::Fx3u);
        assert_eq!(FxSeries::ALL, [FxSeries::Fx3u, FxSeries::Fx1n]);
        assert_eq!(FxSeries::from_hardware("Mitsubishi PLC FX3U-40MT"), FxSeries::Fx3u);
        assert_eq!(FxSeries::from_hardware("Mitsubishi PLC FX3U"), FxSeries::Fx3u);
        assert_eq!(FxSeries::from_hardware("Mitsubishi PLC FX1N"), FxSeries::Fx1n);
        assert_eq!(FxSeries::from_hardware("fx1n-24mt"), FxSeries::Fx1n);

        assert_eq!(FxSeries::Fx1n.canonical_hardware_name(), FX1N_HARDWARE_NAME);
        assert_eq!(FxSeries::Fx3u.canonical_hardware_name(), FX3U_HARDWARE_NAME);
        assert_eq!(FxSeries::Fx1n.short_name(), "FX1N");
        assert_eq!(FxSeries::Fx3u.short_name(), "FX3U");
        assert_eq!(FxSeries::Fx1n.display_name(), "Mitsubishi FX1N");
        assert_eq!(FxSeries::Fx3u.display_name(), "Mitsubishi FX3U");

        assert_eq!(FxSeries::Fx1n.max_x_index(), 0o177);
        assert_eq!(FxSeries::Fx3u.max_x_index(), 0o377);
        assert_eq!(FxSeries::Fx1n.max_y_index(), 0o177);
        assert_eq!(FxSeries::Fx3u.max_y_index(), 0o377);
        assert_eq!(FxSeries::Fx1n.max_m_index(), 1535);
        assert_eq!(FxSeries::Fx3u.max_m_index(), 7679);
        assert_eq!(FxSeries::Fx1n.max_s_index(), 999);
        assert_eq!(FxSeries::Fx3u.max_s_index(), 4095);
        assert_eq!(FxSeries::Fx1n.max_t_index(), 255);
        assert_eq!(FxSeries::Fx3u.max_t_index(), 511);
        assert_eq!(FxSeries::Fx1n.max_c_index(), 255);
        assert_eq!(FxSeries::Fx3u.max_c_index(), 255);
        assert_eq!(FxSeries::Fx1n.max_d_index(), 7999);
        assert_eq!(FxSeries::Fx3u.max_d_index(), 7999);
        assert_eq!(FxSeries::Fx1n.max_p_index(), 127);
        assert_eq!(FxSeries::Fx3u.max_p_index(), 4095);
        assert_eq!(FxSeries::Fx1n.max_program_steps(), 8_000);
        assert_eq!(FxSeries::Fx3u.max_program_steps(), 64_000);

        let fx3u_supported = FxFuncOp::ALL
            .iter()
            .filter(|&&op| FxSeries::Fx3u.supports_fx_func(op))
            .count();
        let fx1n_supported = FxFuncOp::ALL
            .iter()
            .filter(|&&op| FxSeries::Fx1n.supports_fx_func(op))
            .count();
        assert_eq!(fx3u_supported, 75);
        assert_eq!(fx1n_supported, 70);
        for op in [
            FxFuncOp::Adprw,
            FxFuncOp::Ivck,
            FxFuncOp::Ivdr,
            FxFuncOp::Ivrd,
            FxFuncOp::Ivwr,
        ] {
            assert!(!FxSeries::Fx1n.supports_fx_func(op));
            assert!(FxSeries::Fx3u.supports_fx_func(op));
        }

        let mut p = LadderProgram::new_empty();
        assert_eq!(p.hardware, FX3U_HARDWARE_NAME);
        assert_eq!(p.fx_series(), FxSeries::Fx3u);
        p.set_fx_series(FxSeries::Fx1n);
        assert_eq!(p.hardware, FX1N_HARDWARE_NAME);
        assert_eq!(p.fx_series(), FxSeries::Fx1n);
    }
}
