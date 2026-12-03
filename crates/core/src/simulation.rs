use std::collections::HashMap;
use crate::ladder::{parse_int_literal, CoilMode, ContactMode, IOPortMapping, LadderElement, LadderProgram, TypeTag};
use crate::plc_state::PlcStatusSnapshot;

/// Canonical class of a Mitsubishi FX1N / FX3U word register address used by the Simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WordKey {
    /// Data registers `D0..D7999`
    D(usize),
    /// Special data registers `D8000..D8255`
    Sd(usize),
    /// Timer current value `T0..T511`
    Timer(usize),
    /// Counter current value `C0..C255`
    Counter(usize),
}

fn parse_digits(s: &str) -> Option<usize> {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        s.parse().ok()
    } else {
        None
    }
}

fn classify_word(name: &str) -> Option<WordKey> {
    let s = name.trim().to_ascii_uppercase();
    if let Some(r) = s.strip_prefix('D') {
        let n = parse_digits(r)?;
        if (8000..=8255).contains(&n) {
            return Some(WordKey::Sd(n - 8000));
        } else if n <= 7999 {
            return Some(WordKey::D(n));
        }
        return None;
    }
    if let Some(r) = s.strip_prefix('T') {
        return parse_digits(r).filter(|&n| n <= 511).map(WordKey::Timer);
    }
    if let Some(r) = s.strip_prefix('C') {
        return parse_digits(r).filter(|&n| n <= 255).map(WordKey::Counter);
    }
    None
}

/// Parses Mitsubishi FX1N / FX3U digit-specified bit devices: `K1..K4` + `X|Y|M|S` + address
/// (octal for `X`/`Y`, decimal for `M`/`S`), e.g. `K4M0`, `K2X0`, `K4Y0`, `K1S0`.
pub fn parse_kn_bit_device(addr: &str) -> Option<(u8, char, usize)> {
    let u = addr.trim().to_ascii_uppercase();
    let rest = u.strip_prefix('K')?;
    let mut chars = rest.chars();
    let digits = match chars.next()? {
        '1' => 1u8,
        '2' => 2u8,
        '3' => 3u8,
        '4' => 4u8,
        _ => return None,
    };
    let pfx = chars.next()?;
    let num_str = chars.as_str();
    if num_str.is_empty() || !num_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match pfx {
        'X' => {
            if num_str.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let start = usize::from_str_radix(num_str, 8).ok()?;
            if start <= 0o377 {
                Some((digits, 'X', start))
            } else {
                None
            }
        }
        'Y' => {
            if num_str.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let start = usize::from_str_radix(num_str, 8).ok()?;
            if start <= 0o377 {
                Some((digits, 'Y', start))
            } else {
                None
            }
        }
        'M' => {
            let start = num_str.parse::<usize>().ok()?;
            if start <= 7679 || (8000..=8255).contains(&start) {
                Some((digits, 'M', start))
            } else {
                None
            }
        }
        'S' => {
            let start = num_str.parse::<usize>().ok()?;
            if start <= 4095 {
                Some((digits, 'S', start))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn word_aliases(key: WordKey) -> Vec<String> {
    match key {
        WordKey::D(n) => {
            if n < 10 {
                vec![format!("D{}", n), format!("D{:02}", n)]
            } else {
                vec![format!("D{}", n)]
            }
        }
        WordKey::Sd(i) => vec![format!("D{}", 8000 + i)],
        WordKey::Timer(n) => vec![format!("T{}", n)],
        WordKey::Counter(n) => vec![format!("C{}", n)],
    }
}

/// Parses pure Mitsubishi FX1N / FX3U bit device addresses:
/// - `X0..X377` (octal) -> `('X', 0..256)`
/// - `Y0..Y377` (octal) -> `('Y', 0..256)`
/// - `M0..M7679` -> `('M', 0..7680)`
/// - `M8000..M8255` -> `('S', 0..256)`
/// - `S0..S4095` -> `('R', 0..4096)`
fn get_fx_channel_info(name: &str) -> Option<(char, usize)> {
    let s = name.trim().to_ascii_uppercase();
    let mut chars = s.chars();
    let pfx = chars.next()?;
    let rest = chars.as_str();
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    match pfx {
        'X' => {
            if rest.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let octal = usize::from_str_radix(rest, 8).ok()?;
            if octal <= 0o377 {
                Some(('X', octal))
            } else {
                None
            }
        }
        'Y' => {
            if rest.chars().any(|c| c == '8' || c == '9') {
                return None;
            }
            let octal = usize::from_str_radix(rest, 8).ok()?;
            if octal <= 0o377 {
                Some(('Y', octal))
            } else {
                None
            }
        }
        'M' => {
            let idx = rest.parse::<usize>().ok()?;
            if (8000..=8255).contains(&idx) {
                Some(('S', idx - 8000))
            } else if idx <= 7679 {
                Some(('M', idx))
            } else {
                None
            }
        }
        'S' => {
            let idx = rest.parse::<usize>().ok()?;
            if idx <= 4095 {
                Some(('R', idx))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimState {
    Stopped,
    Running,
    Step,
}

#[derive(Debug, Clone)]
pub struct PlcSimulator {
    pub state: SimState,
    pub simulation_enabled: bool,
    pub online_mode: bool,
    pub remote_running: bool,
    pub cycle_time_ms: u32,
    pub speed_multiplier: u32,
    pub scan_count: u64,
    pub simulation_time_ms: u64,
    pub acc_bool: bool,
    pub acc_word: i32,
    
    // Digital inputs X0..X27 (octal, 24 inputs)
    pub inputs: HashMap<String, bool>,
    // Digital outputs Y0..Y17 (octal, 16 outputs)
    pub outputs: HashMap<String, bool>,
    // Auxiliary & special relays M0..M511, M8000..M8255
    pub markers: HashMap<String, bool>,
    // Timer states: (accum_ms, done)
    pub timers: HashMap<String, (u32, bool)>,
    // Counter states: (count, done, last_input_edge)
    pub counters: HashMap<String, (i32, bool, bool)>,
    // Data & special registers D0..D7999, D8000..D8255
    pub registers: HashMap<String, i32>,
    // Edge detection states keyed by element ID
    pub edge_states: HashMap<u64, bool>,
    // Forced bit states: address (u8) -> forced bool value (Force ON / Force OFF)
    pub forced_bits: HashMap<u8, bool>,
    /// Previous energized state per `TypeTag::FxFunc` element ID for pulse instructions (`MOVP`, `INCP`, `DECP`).
    pub fx_pulse_prev: HashMap<u64, bool>,
    /// Virtual Modbus RTU slave holding registers `(slave_id, reg_addr) -> value` for `ADPRW` simulation.
    pub modbus_slave_regs: HashMap<(u8, u16), i32>,
    /// Virtual Modbus RTU slave coils `(slave_id, coil_addr) -> state` for `ADPRW` simulation.
    pub modbus_slave_coils: HashMap<(u8, u16), bool>,
    /// Client-side elapsed ms estimate for online TON timers when hardware telemetry reports `cv == 0` while running.
    pub online_timer_est: HashMap<String, u32>,
    last_online_eval: Option<std::time::Instant>,
}

impl Default for PlcSimulator {
    fn default() -> Self {
        let mut inputs = HashMap::new();
        for i in 0..24 {
            inputs.insert(format!("X{:o}", i), false);
            inputs.insert(format!("X{:02o}", i), false);
        }

        let mut outputs = HashMap::new();
        for i in 0..16 {
            outputs.insert(format!("Y{:o}", i), false);
            outputs.insert(format!("Y{:02o}", i), false);
        }

        let mut markers = HashMap::new();
        for i in 0..512 {
            markers.insert(format!("M{}", i), false);
            if i < 10 {
                markers.insert(format!("M{:02}", i), false);
            }
        }
        for i in 0..32 {
            let val = i == 0; // M8000 is Always ON in RUN
            markers.insert(format!("M{}", 8000 + i), val);
        }

        let mut registers = HashMap::new();
        for i in 0..128 {
            registers.insert(format!("D{}", i), 0);
            if i < 10 {
                registers.insert(format!("D{:02}", i), 0);
            }
        }
        for i in 0..32 {
            let val = if i == 0 { 100 } else { 0 }; // D8000 watchdog preset 100ms
            registers.insert(format!("D{}", 8000 + i), val);
        }

        Self {
            state: SimState::Stopped,
            simulation_enabled: false,
            online_mode: false,
            remote_running: false,
            cycle_time_ms: 10,
            speed_multiplier: 1,
            scan_count: 0,
            simulation_time_ms: 0,
            acc_bool: false,
            acc_word: 0,
            inputs,
            outputs,
            markers,
            timers: HashMap::new(),
            counters: HashMap::new(),
            registers,
            edge_states: HashMap::new(),
            forced_bits: HashMap::new(),
            fx_pulse_prev: HashMap::new(),
            modbus_slave_regs: HashMap::new(),
            modbus_slave_coils: HashMap::new(),
            online_timer_est: HashMap::new(),
            last_online_eval: None,
        }
    }
}

impl PlcSimulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Canonical register key of a word address so that `D5`, `V5` and `%MW5` (or `AI0` / `%IW0`,
    /// `D128` / `%SD0`, ...) refer to the same value. Unknown names map to their uppercase form.
    pub fn canonical_word_key(name: &str) -> String {
        match classify_word(name) {
            Some(k) => word_aliases(k).swap_remove(0),
            None => name.trim().to_ascii_uppercase(),
        }
    }

    /// Read a word operand: integer literals (`"100"`, `"-5"`, `"16#FF"`) are returned as-is,
    /// otherwise the value is read from the register / timer / counter (or bit as 0/1).
    pub fn read_word(&self, operand: &str) -> i32 {
        let t = operand.trim();
        if t.is_empty() {
            return 0;
        }
        if let Some(v) = parse_int_literal(t) {
            return v.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        }
        if let Some((digits, pfx, start)) = parse_kn_bit_device(t) {
            let bit_count = usize::from(digits) * 4;
            let mut raw: u16 = 0;
            for bit in 0..bit_count {
                let bit_addr = match pfx {
                    'X' => format!("X{:o}", start + bit),
                    'Y' => format!("Y{:o}", start + bit),
                    'M' => format!("M{}", start + bit),
                    'S' => format!("S{}", start + bit),
                    _ => continue,
                };
                if self.get_var_value(&bit_addr) {
                    raw |= 1u16 << bit;
                }
            }
            return if digits == 4 {
                i32::from(raw as i16)
            } else {
                i32::from(raw)
            };
        }
        match classify_word(t) {
            Some(WordKey::Timer(n)) => {
                return self
                    .timers
                    .get(&format!("T{}", n))
                    .or_else(|| self.timers.get(&format!("T{:02}", n)))
                    .map(|(acc, _)| *acc as i32)
                    .unwrap_or(0);
            }
            Some(WordKey::Counter(n)) => {
                return self
                    .counters
                    .get(&format!("C{}", n))
                    .or_else(|| self.counters.get(&format!("C{:02}", n)))
                    .map(|(cv, _, _)| *cv)
                    .unwrap_or(0);
            }
            Some(k) => {
                let aliases = word_aliases(k);
                for a in &aliases {
                    if let Some(&v) = self.registers.get(a) {
                        return v;
                    }
                }
                return 0;
            }
            None => {}
        }
        let upper = t.to_ascii_uppercase();
        if let Some(&v) = self.registers.get(&upper) {
            return v;
        }
        if get_fx_channel_info(&upper).is_some() {
            return i32::from(self.get_var_value(&upper));
        }
        0
    }

    /// Write a word register (all aliases are updated). Literals are ignored.
    pub fn write_word(&mut self, operand: &str, val: i32) {
        let t = operand.trim();
        if t.is_empty() || parse_int_literal(t).is_some() {
            return;
        }
        if let Some((digits, pfx, start)) = parse_kn_bit_device(t) {
            if matches!(pfx, 'Y' | 'M' | 'S') {
                let bit_count = usize::from(digits) * 4;
                let raw = val as u32;
                for bit in 0..bit_count {
                    let bit_val = ((raw >> bit) & 1) != 0;
                    let bit_addr = match pfx {
                        'Y' => format!("Y{:o}", start + bit),
                        'M' => format!("M{}", start + bit),
                        'S' => format!("S{}", start + bit),
                        _ => continue,
                    };
                    self.set_var_value(&bit_addr, bit_val);
                }
            }
            return;
        }
        match classify_word(t) {
            Some(WordKey::Timer(n)) => {
                let e = self.timers.entry(format!("T{}", n)).or_insert((0, false));
                e.0 = val.max(0) as u32;
                if val <= 0 {
                    e.1 = false;
                }
            }
            Some(WordKey::Counter(n)) => {
                let e = self.counters.entry(format!("C{}", n)).or_insert((0, false, false));
                e.0 = val;
                if val <= 0 {
                    e.1 = false;
                }
            }
            Some(k) => {
                for a in word_aliases(k) {
                    self.registers.insert(a, val);
                }
            }
            None => {
                self.registers.insert(t.to_ascii_uppercase(), val);
            }
        }
    }

    /// Read a bit operand (`"X0"`, `"Y0"`, `"M5"`, ...). Integer literals are `!= 0`.
    pub fn read_bit(&self, operand: &str) -> bool {
        let t = operand.trim();
        if let Some(v) = parse_int_literal(t) {
            return v != 0;
        }
        match t.to_ascii_uppercase().as_str() {
            "TRUE" => true,
            "FALSE" | "" => false,
            _ => self.get_var_value(t),
        }
    }

    /// Force a bit (Input X: 0x00..0x1F, Output Y: 0x20..0x3F, or Marker M: 0x40..0xBF) to ON/OFF
    pub fn force_bit(&mut self, addr: u8, val: bool) {
        self.forced_bits.insert(addr, val);
        self.apply_forced_bit_to_memory(addr, val);
    }

    /// Release force override on a bit address
    pub fn unforce_bit(&mut self, addr: u8) {
        self.forced_bits.remove(&addr);
    }

    /// Release all active force overrides
    pub fn clear_all_forces(&mut self) {
        self.forced_bits.clear();
    }

    /// Check if a bit address is forced, returning Some(val) or None
    pub fn is_bit_forced(&self, addr: u8) -> Option<bool> {
        self.forced_bits.get(&addr).copied()
    }

    /// Apply forced value directly into simulator's inputs/outputs/markers maps (FX3U octal X/Y)
    pub fn apply_forced_bit_to_memory(&mut self, addr: u8, val: bool) {
        if addr < 0x20 {
            // Inputs X0..X27 (octal)
            self.inputs.insert(format!("X{:o}", addr), val);
            self.inputs.insert(format!("X{:02o}", addr), val);
        } else if addr < 0x40 {
            // Outputs Y0..Y17 (octal)
            let idx = addr - 0x20;
            self.outputs.insert(format!("Y{:o}", idx), val);
            self.outputs.insert(format!("Y{:02o}", idx), val);
        } else if addr < 0xA0 {
            // Auxiliary Relays M0..M95
            let idx = addr - 0x40;
            self.markers.insert(format!("M{}", idx), val);
            if idx < 10 {
                self.markers.insert(format!("M{:02}", idx), val);
            }
        } else if addr < 0xC0 {
            // Special Relays M8000..M8031
            let sm_idx = addr - 0xA0;
            self.markers.insert(format!("M{}", 8000 + sm_idx as u16), val);
        }
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        if self.online_mode {
            self.remote_running || self.state != SimState::Stopped
        } else {
            self.state != SimState::Stopped
        }
    }

    #[inline]
    pub fn is_running(&self) -> bool {
        self.state == SimState::Running
    }

    #[inline]
    pub fn is_stopped(&self) -> bool {
        self.state == SimState::Stopped
    }

    #[inline]
    pub fn is_step(&self) -> bool {
        self.state == SimState::Step
    }

    pub fn formatted_sim_time(&self) -> String {
        let total_ms = self.simulation_time_ms;
        let ms_part = (total_ms % 1000) / 10;
        let total_sec = total_ms / 1000;
        let sec = total_sec % 60;
        let min = (total_sec / 60) % 60;
        let hr = total_sec / 3600;
        format!("{:02}:{:02}:{:02}.{:02}", hr, min, sec, ms_part)
    }

    pub fn set_input(&mut self, name: &str, value: bool) {
        self.set_var_value(name, value);
    }

    pub fn toggle_input(&mut self, name: &str) -> bool {
        let cur = self.get_var_value(name);
        let new_val = !cur;
        self.set_var_value(name, new_val);
        new_val
    }

    pub fn get_var_value(&self, name: &str) -> bool {
        let upper = name.trim().to_uppercase();

        if let Some(&val) = self.inputs.get(&upper) {
            return val;
        }
        if let Some(&val) = self.outputs.get(&upper) {
            return val;
        }
        if let Some(&val) = self.markers.get(&upper) {
            return val;
        }
        if let Some((_, done)) = self.timers.get(&upper) {
            return *done;
        }
        if let Some((_, done, _)) = self.counters.get(&upper) {
            return *done;
        }

        // Check canonical FX3U device key if exact key was not directly set
        if let Some((loc, idx)) = get_fx_channel_info(&upper) {
            match loc {
                'X' => {
                    if let Some(&v) = self.inputs.get(&format!("X{:o}", idx)) {
                        return v;
                    }
                    if let Some(&v) = self.inputs.get(&format!("X{:02o}", idx)) {
                        return v;
                    }
                }
                'Y' => {
                    if let Some(&v) = self.outputs.get(&format!("Y{:o}", idx)) {
                        return v;
                    }
                    if let Some(&v) = self.outputs.get(&format!("Y{:02o}", idx)) {
                        return v;
                    }
                }
                'M' => {
                    if let Some(&v) = self.markers.get(&format!("M{}", idx)) {
                        return v;
                    }
                    if idx < 10 {
                        if let Some(&v) = self.markers.get(&format!("M{:02}", idx)) {
                            return v;
                        }
                    }
                }
                'S' => {
                    if let Some(&v) = self.markers.get(&format!("M{}", 8000 + idx)) {
                        return v;
                    }
                }
                'R' => {
                    if let Some(&v) = self.markers.get(&format!("S{}", idx)) {
                        return v;
                    }
                    if idx < 10 {
                        if let Some(&v) = self.markers.get(&format!("S{:02}", idx)) {
                            return v;
                        }
                    }
                }
                _ => {}
            }
        }

        false
    }

    pub fn set_var_value(&mut self, name: &str, val: bool) {
        let upper = name.trim().to_uppercase();
        if let Some((loc, idx)) = get_fx_channel_info(&upper) {
            match loc {
                'X' => {
                    self.inputs.insert(format!("X{:o}", idx), val);
                    self.inputs.insert(format!("X{:02o}", idx), val);
                    self.inputs.insert(upper, val);
                }
                'Y' => {
                    self.outputs.insert(format!("Y{:o}", idx), val);
                    self.outputs.insert(format!("Y{:02o}", idx), val);
                    self.outputs.insert(upper, val);
                }
                'M' => {
                    self.markers.insert(format!("M{}", idx), val);
                    if idx < 10 {
                        self.markers.insert(format!("M{:02}", idx), val);
                    }
                    self.markers.insert(upper, val);
                }
                'S' => {
                    self.markers.insert(format!("M{}", 8000 + idx), val);
                    self.markers.insert(upper, val);
                }
                'R' => {
                    self.markers.insert(format!("S{}", idx), val);
                    if idx < 10 {
                        self.markers.insert(format!("S{:02}", idx), val);
                    }
                    self.markers.insert(upper, val);
                }
                _ => {}
            }
            return;
        }

        if let Some(WordKey::Counter(n)) = classify_word(&upper) {
            let e = self.counters.entry(format!("C{}", n)).or_insert((0, false, false));
            if !val {
                e.0 = 0;
                e.1 = false;
            } else {
                e.1 = true;
            }
            return;
        }
        if let Some(WordKey::Timer(n)) = classify_word(&upper) {
            let e = self.timers.entry(format!("T{}", n)).or_insert((0, false));
            if !val {
                e.0 = 0;
                e.1 = false;
            } else {
                e.1 = true;
            }
            return;
        }

        if upper.starts_with('Y') {
            self.outputs.insert(upper, val);
        } else if upper.starts_with('M') {
            self.markers.insert(upper, val);
        } else {
            self.inputs.insert(upper, val);
        }
    }

    /// Bidirectional synchronization between physical addresses, IEC addresses, and tag symbols
    pub fn sync_io_mappings(&mut self, io_mappings: &[IOPortMapping]) {
        for (idx, io) in io_mappings.iter().enumerate() {
            let iec_addr = io.iec_address(idx);
            let sym_upper = io.symbol.trim().to_uppercase();
            if io.is_input {
                let plc_val = self.get_var_value(&io.plc_address);
                let iec_val = self.get_var_value(&iec_addr);
                let sym_val = if !sym_upper.is_empty() {
                    self.inputs.get(&sym_upper).copied().unwrap_or(false)
                } else {
                    false
                };
                let active = plc_val || iec_val || sym_val;
                self.set_var_value(&io.plc_address, active);
                self.set_var_value(&iec_addr, active);
                if !sym_upper.is_empty() {
                    self.inputs.insert(sym_upper, active);
                }
            } else {
                let plc_val = self.get_var_value(&io.plc_address);
                let iec_val = self.get_var_value(&iec_addr);
                let sym_val = if !sym_upper.is_empty() {
                    self.outputs.get(&sym_upper).copied().unwrap_or(false)
                } else {
                    false
                };
                let active = plc_val || iec_val || sym_val;
                self.set_var_value(&io.plc_address, active);
                self.set_var_value(&iec_addr, active);
                if !sym_upper.is_empty() {
                    self.outputs.insert(sym_upper, active);
                }
            }
        }
    }

    /// Start continuous simulation. Executes initial scan cycle immediately.
    pub fn start(&mut self, program: &mut LadderProgram) {
        self.state = SimState::Running;
        self.simulation_enabled = true;
        self.step_scan(program, 0);
    }

    /// Stop simulation. Enforces standard PLC safety shutdown:
    /// All physical outputs (Y/Q) are immediately forced to OFF,
    /// power flow is de-energized, and edge states are cleared.
    pub fn stop(&mut self, program: &mut LadderProgram) {
        self.state = SimState::Stopped;
        self.simulation_enabled = false;

        // PLC Safety: All physical outputs de-energize on STOP
        for val in self.outputs.values_mut() {
            *val = false;
        }
        self.edge_states.clear();

        // De-energize visual power flow on rungs and elements
        self.clear_conduction(program);
    }

    /// De-energize visual power flow on all rungs and elements (e.g. on CODE MISMATCH or paused monitoring)
    pub fn clear_conduction(&mut self, program: &mut LadderProgram) {
        self.online_timer_est.clear();
        self.last_online_eval = None;
        for rung in &mut program.rungs {
            rung.is_energized = false;
            for el in &mut rung.elements {
                el.is_energized = false;
                el.is_done = false;
                for path in &mut el.branch_paths {
                    for sub in path {
                        sub.is_energized = false;
                        sub.is_done = false;
                    }
                }
            }
        }
    }

    /// Execute a single scan step and pause in Step mode.
    pub fn step(&mut self, program: &mut LadderProgram, dt_ms: u32) {
        self.state = SimState::Step;
        self.simulation_enabled = true;
        self.step_scan(program, dt_ms);
    }

    /// Full simulation reset: stops execution, zeroes scan count and timer,
    /// and resets all outputs, markers, registers, timers, counters and element accumulators.
    ///
    /// Like a power cycle of the real PLC, the RETAIN area (`M64..M95`, `D96..D127`)
    /// is preserved. Use [`reset_including_retain`](Self::reset_including_retain)
    /// to wipe it as well.
    pub fn reset(&mut self, program: &mut LadderProgram) {
        let retain_bits: Vec<bool> = (64..96).map(|i| self.get_var_value(&format!("M{}", i))).collect();
        let retain_words: Vec<i32> = (96..128).map(|i| self.read_word(&format!("D{}", i))).collect();
        self.reset_including_retain(program);
        for (i, v) in retain_bits.into_iter().enumerate() {
            self.set_var_value(&format!("M{}", 64 + i), v);
        }
        for (i, v) in retain_words.into_iter().enumerate() {
            self.write_word(&format!("D{}", 96 + i), v);
        }
    }

    /// Full reset including the RETAIN area (equivalent of "Clear RETAIN" + power cycle).
    pub fn reset_including_retain(&mut self, program: &mut LadderProgram) {
        self.stop(program);
        self.scan_count = 0;
        self.simulation_time_ms = 0;

        for val in self.markers.values_mut() {
            *val = false;
        }
        for val in self.registers.values_mut() {
            *val = 0;
        }
        self.markers.insert("M8000".to_string(), true);
        self.registers.insert("D8000".to_string(), 100);
        self.timers.clear();
        self.counters.clear();
        self.edge_states.clear();
        self.fx_pulse_prev.clear();
        self.modbus_slave_regs.clear();
        self.modbus_slave_coils.clear();
        self.online_timer_est.clear();
        self.last_online_eval = None;

        for rung in &mut program.rungs {
            for el in &mut rung.elements {
                el.current_accum = 0;
                el.is_done = false;
                for path in &mut el.branch_paths {
                    for sub in path {
                        sub.current_accum = 0;
                        sub.is_done = false;
                    }
                }
            }
        }
    }

    /// Execute one scan cycle across all rungs
    pub fn step_scan(&mut self, program: &mut LadderProgram, dt_ms: u32) {
        let scaled_dt = dt_ms.saturating_mul(self.speed_multiplier.max(1));
        self.scan_count += 1;
        self.simulation_time_ms += scaled_dt as u64;

        // Update Mitsubishi FX3U Special System Relays (M8000..)
        let m8000_always_on = true;
        let m8001_always_off = false;
        let m8002_first_scan = self.scan_count <= 1;
        let m8011_clock_10ms = (self.simulation_time_ms % 20) < 10;
        let m8012_clock_100ms = (self.simulation_time_ms % 200) < 100;
        let m8013_clock_1s = (self.simulation_time_ms % 2000) < 1000;
        let m8014_clock_1min = (self.simulation_time_ms % 120_000) < 60_000;
        let m8004_error = false;
        let m8020_zero = false;

        let sm_values: [(usize, bool); 9] = [
            (8000, m8000_always_on),
            (8001, m8001_always_off),
            (8002, m8002_first_scan),
            (8011, m8011_clock_10ms),
            (8012, m8012_clock_100ms),
            (8013, m8013_clock_1s),
            (8014, m8014_clock_1min),
            (8004, m8004_error),
            (8020, m8020_zero),
        ];

        for (m_addr, val) in sm_values {
            self.markers.insert(format!("M{}", m_addr), val);
        }

        // Update Mitsubishi FX3U Special System Registers (D8000..)
        let scan_us = scaled_dt.saturating_mul(1000) as i32;
        let sd_values: [(usize, i32); 6] = [
            (8000, 100),                                         // Watchdog preset (100 ms)
            (8010, scan_us),                                     // Current scan time (us)
            (8011, scan_us),                                     // Min scan time (us)
            (8012, scan_us),                                     // Max scan time (us)
            (8004, (self.scan_count & 0xFFFF) as i32),           // Scan count low
            (8005, ((self.scan_count >> 16) & 0xFFFF) as i32),   // Scan count high
        ];

        for (d_addr, val) in sd_values {
            self.registers.insert(format!("D{}", d_addr), val);
        }

        // Re-assert forced inputs before scan cycle
        if !self.forced_bits.is_empty() {
            let in_forces: Vec<(u8, bool)> = self
                .forced_bits
                .iter()
                .filter(|(&a, _)| a < 0x20)
                .map(|(&a, &v)| (a, v))
                .collect();
            for (addr, val) in in_forces {
                self.apply_forced_bit_to_memory(addr, val);
            }
        }

        let mut active_stl_state: Option<String> = None;
        for rung in &mut program.rungs {
            use crate::ladder::FxFuncOp;
            // Check if this rung enters a new STL state or exits STL via RET
            let mut rung_stl_target: Option<String> = None;
            let mut rung_has_ret = false;
            for elem in &rung.elements {
                if elem.element_type == TypeTag::FxFunc {
                    if let Some(ref fx) = elem.fx_func {
                        if fx.op == FxFuncOp::Stl {
                            rung_stl_target = Some(fx.args[0].trim().to_string());
                        } else if fx.op == FxFuncOp::Ret {
                            rung_has_ret = true;
                        }
                    }
                }
            }
            if rung_has_ret {
                active_stl_state = None;
            } else if let Some(ref target) = rung_stl_target {
                active_stl_state = Some(target.clone());
            }

            let mut power_flow = if rung_stl_target.is_some() || rung_has_ret {
                true
            } else if let Some(ref s_addr) = active_stl_state {
                self.get_var_value(s_addr)
            } else {
                true
            };
            self.acc_bool = power_flow;
            for elem in &mut rung.elements {
                power_flow = self.eval_element(elem, power_flow, scaled_dt);
                self.acc_bool = power_flow;
            }
            rung.is_energized = power_flow;
        }

        // Sync counter/timer display state in case a later rung modified or reset them (e.g. RST C0 / RST T0)
        for rung in &mut program.rungs {
            for elem in &mut rung.elements {
                match elem.element_type {
                    TypeTag::Ctu => {
                        if let Some(&(cv, done, _)) = self.counters.get(&elem.name.to_uppercase()) {
                            elem.current_accum = cv;
                            elem.is_done = cv >= elem.preset_value && done;
                        }
                    }
                    TypeTag::Ton => {
                        if let Some(&(cv, done)) = self.timers.get(&elem.name.to_uppercase()) {
                            elem.current_accum = cv as i32;
                            elem.is_done = done;
                        }
                    }
                    _ => {}
                }
            }
        }

        // Re-assert forced outputs and markers after ladder logic scan
        if !self.forced_bits.is_empty() {
            let out_forces: Vec<(u8, bool)> = self
                .forced_bits
                .iter()
                .filter(|(&a, _)| a >= 0x20)
                .map(|(&a, &v)| (a, v))
                .collect();
            for (addr, val) in out_forces {
                self.apply_forced_bit_to_memory(addr, val);
            }
        }
    }

    fn eval_element(&mut self, elem: &mut LadderElement, power_in: bool, dt_ms: u32) -> bool {
        let power_out = match elem.element_type {
            TypeTag::Contact => {
                let var_val = self.get_var_value(&elem.name);
                let conducts = match elem.contact_mode {
                    ContactMode::NormallyOpen => var_val,
                    ContactMode::NormallyClosed => !var_val,
                    ContactMode::RisingEdge => {
                        let prev = *self.edge_states.get(&elem.id).unwrap_or(&false);
                        self.edge_states.insert(elem.id, var_val);
                        !prev && var_val
                    }
                    ContactMode::FallingEdge => {
                        let prev = *self.edge_states.get(&elem.id).unwrap_or(&false);
                        self.edge_states.insert(elem.id, var_val);
                        prev && !var_val
                    }
                };
                elem.is_done = conducts;
                power_in && conducts
            }
            TypeTag::Coil => {
                let energized = power_in;
                match elem.coil_mode {
                    CoilMode::Normal => {
                        self.set_var_value(&elem.name, energized);
                    }
                    CoilMode::SetLatch => {
                        if energized {
                            self.set_var_value(&elem.name, true);
                        }
                    }
                    CoilMode::ResetUnlatch => {
                        if energized {
                            self.set_var_value(&elem.name, false);
                        }
                    }
                }
                elem.is_done = self.get_var_value(&elem.name);
                power_in
            }
            TypeTag::Ton => {
                let key = elem.name.to_uppercase();
                let is_retentive = matches!(classify_word(&key), Some(WordKey::Timer(n)) if (246..=255).contains(&n));
                let entry = self.timers.entry(key).or_insert((0, false));
                if power_in {
                    entry.0 = entry.0.saturating_add(dt_ms);
                    if entry.0 as i32 >= elem.preset_value {
                        entry.0 = elem.preset_value.max(0) as u32;
                        entry.1 = true;
                    }
                } else if !is_retentive {
                    entry.0 = 0;
                    entry.1 = false;
                }
                elem.current_accum = entry.0 as i32;
                elem.is_done = entry.1;
                self.acc_word = elem.current_accum;
                if is_retentive {
                    entry.1
                } else {
                    power_in && entry.1
                }
            }
            TypeTag::Ctu => {
                let last_edge = *self.edge_states.get(&elem.id).unwrap_or(&false);
                self.edge_states.insert(elem.id, power_in);
                let key = elem.name.to_uppercase();
                let count_down = match classify_word(&key) {
                    Some(WordKey::Counter(n)) if (200..=255).contains(&n) => {
                        self.get_var_value(&format!("M{}", 8200 + (n - 200)))
                    }
                    _ => false,
                };
                let entry = self.counters.entry(key).or_insert((0, false, false));
                entry.2 = power_in;
                if power_in && !last_edge {
                    if count_down {
                        entry.0 = entry.0.saturating_sub(1);
                    } else {
                        entry.0 = entry.0.saturating_add(1);
                    }
                }
                entry.1 = entry.0 >= elem.preset_value;
                elem.current_accum = entry.0;
                elem.is_done = entry.1;
                self.acc_word = elem.current_accum;
                entry.1
            }
            TypeTag::Branch => {
                if elem.branch_paths.is_empty() {
                    power_in
                } else {
                    let mut any_path_conducts = false;
                    for path in &mut elem.branch_paths {
                        let mut sub_flow = power_in;
                        for sub_elem in path {
                            sub_flow = self.eval_element(sub_elem, sub_flow, dt_ms);
                        }
                        if sub_flow {
                            any_path_conducts = true;
                        }
                    }
                    elem.is_done = any_path_conducts;
                    power_in && any_path_conducts
                }
            }
            TypeTag::Wire => power_in,
            TypeTag::OpenCircuit => false,
            TypeTag::Comment => power_in,
            TypeTag::FxFunc => self.execute_fx_func(elem, power_in),
        };

        elem.is_energized = power_out;
        power_out
    }

    /// Capture a complete Online Monitoring Status Snapshot from the current simulator state
    pub fn capture_status_snapshot(&self) -> PlcStatusSnapshot {
        let mut bit_mem = [0u8; 256];
        // Digital Inputs 0x00..0x17 (X0..X27 octal, 24 inputs)
        for i in 0..24 {
            if *self.inputs.get(&format!("X{:o}", i)).unwrap_or(&false) {
                bit_mem[i] = 1;
            }
        }
        // Digital Outputs 0x20..0x2F (Y0..Y17 octal, 16 outputs)
        for i in 0..16 {
            if *self.outputs.get(&format!("Y{:o}", i)).unwrap_or(&false) {
                bit_mem[0x20 + i] = 1;
            }
        }
        // Auxiliary Relays 0x40..0x9F (M0..M95)
        for i in 0..96 {
            if *self.markers.get(&format!("M{}", i)).unwrap_or(&false) {
                bit_mem[0x40 + i] = 1;
            }
        }
        // Special System Relays 0xA0..0xBF (M8000..M8031)
        for i in 0..32 {
            if *self.markers.get(&format!("M{}", 8000 + i)).unwrap_or(&false) {
                bit_mem[0xA0 + i] = 1;
            }
        }
        // Timers 0xC0..0xCF
        let mut timer_cv = [0u32; 16];
        for i in 0..16 {
            if let Some(&(accum, done)) = self.timers.get(&format!("T{}", i)) {
                bit_mem[0xC0 + i] = u8::from(done);
                timer_cv[i] = accum;
            }
        }
        // Counters 0xE0..0xEF
        let mut counter_cv = [0i32; 16];
        for i in 0..16 {
            if let Some(&(count, done, _)) = self.counters.get(&format!("C{}", i)) {
                bit_mem[0xE0 + i] = u8::from(done);
                counter_cv[i] = count;
            }
        }
        // Data Registers D0..D31
        let mut data_reg = [0i32; 32];
        for i in 0..32 {
            data_reg[i] = *self.registers.get(&format!("D{}", i)).unwrap_or(&0);
        }
        // Special Communication Registers D8120..D8130
        let mut special_comm_reg = [0i32; 11];
        for i in 0..11 {
            special_comm_reg[i] = *self.registers.get(&format!("D{}", 8120 + i)).unwrap_or(&0);
        }

        PlcStatusSnapshot {
            running: self.state == SimState::Running,
            scan_count: self.scan_count as u32,
            acc_bool: self.acc_bool,
            acc_word: self.acc_word,
            bit_mem,
            timer_cv,
            counter_cv,
            data_reg,
            special_comm_reg,
            prog_len: 0,
            prog_crc: 0,
            extra_bits: std::collections::BTreeMap::new(),
            extra_words: std::collections::BTreeMap::new(),
        }
    }

    /// Convert a raw 12-bit on-chip temperature sensor ADC reading (3.3 V reference)
    /// into 0.1 °C units. The raw value is clamped to `0..=4095` and computed in `i64` (overflow-safe).
    /// - RP2040:  `T = 27 - (Vbe - 0.706 V) / 1.721 mV`
    /// - STM32F1: `T = 25 + (1.43 V - Vsense) / 4.3 mV`
    pub fn cpu_temp_c01_from_raw(raw: i32, stm32f1: bool) -> i32 {
        let raw = i64::from(raw.clamp(0, 4095));
        let uv = raw * 3_300_000 / 4096;
        let t = if stm32f1 {
            250 + (1_430_000 - uv) / 430
        } else {
            270 - (uv - 706_000) / 1721
        };
        t as i32
    }

    /// Publish `D8006` (CPU temperature, 0.1 °C)
    pub fn set_cpu_temp_registers(&mut self, temp_c01: i32) {
        self.registers.insert("D8006".to_string(), temp_c01);
    }

    pub fn apply_online_snapshot(&mut self, snapshot: &PlcStatusSnapshot) {
        self.apply_online_snapshot_with_octal(snapshot, true);
    }

    pub fn apply_online_snapshot_with_octal(
        &mut self,
        snapshot: &PlcStatusSnapshot,
        _octal_io: bool,
    ) {
        self.scan_count = snapshot.scan_count as u64;
        self.remote_running = snapshot.running;
        self.simulation_enabled = snapshot.running;
        self.online_mode = true;
        self.acc_bool = snapshot.acc_bool;
        self.acc_word = snapshot.acc_word;

        // 1. Digital Inputs: Mitsubishi FX1N / FX3U octal X0..X7, X10..X17, X20..X27 (24 base inputs)
        for i in 0..24 {
            let val = snapshot.bit_mem[i] != 0;
            self.inputs.insert(format!("X{:o}", i), val);
            self.inputs.insert(format!("X{:02o}", i), val);
        }

        // 2. Digital Outputs: Mitsubishi FX1N / FX3U octal Y0..Y7, Y10..Y17 (16 base outputs)
        for i in 0..16 {
            let val = snapshot.bit_mem[0x20 + i] != 0;
            self.outputs.insert(format!("Y{:o}", i), val);
            self.outputs.insert(format!("Y{:02o}", i), val);
        }

        // 3. Auxiliary Relays: M0..M95 (0x40..0x9F)
        for i in 0..96 {
            let val = snapshot.bit_mem[0x40 + i] != 0;
            self.markers.insert(format!("M{}", i), val);
            if i < 10 {
                self.markers.insert(format!("M{:02}", i), val);
            }
        }

        // 3b. Special System Relays: M8000..M8031 (0xA0..0xBF)
        for i in 0..32 {
            let val = (snapshot.bit_mem[0xA0 + i] & 0x01) != 0;
            self.markers.insert(format!("M{}", 8000 + i), val);
        }

        // 4. Timers: T0..T15
        for i in 0..16 {
            let done = snapshot.bit_mem[0xC0 + i] != 0;
            let accum = snapshot.timer_cv[i];
            self.timers.insert(format!("T{}", i), (accum, done));
            self.timers.insert(format!("T{:02}", i), (accum, done));
        }

        // 5. Counters: C0..C15
        for i in 0..16 {
            let done = snapshot.bit_mem[0xE0 + i] != 0;
            let count = snapshot.counter_cv[i];
            self.counters.insert(format!("C{}", i), (count, done, false));
            self.counters.insert(format!("C{:02}", i), (count, done, false));
        }

        // 6. Data Registers: D0..D31
        for i in 0..32 {
            let val = snapshot.data_reg[i];
            self.registers.insert(format!("D{}", i), val);
            if i < 10 {
                self.registers.insert(format!("D{:02}", i), val);
            }
        }

        // 6a. Special Communication Registers: D8120..D8130
        for i in 0..11 {
            self.registers
                .insert(format!("D{}", 8120 + i), snapshot.special_comm_reg[i]);
        }

        // 6b. Special System Registers: D8000..D8007 from Snapshot telemetry
        let scan_low = (snapshot.scan_count & 0xFFFF) as i32;
        let scan_high = ((snapshot.scan_count >> 16) & 0xFFFF) as i32;
        self.registers.insert("D8000".to_string(), 100);
        self.registers.insert("D8004".to_string(), scan_low);
        self.registers.insert("D8005".to_string(), scan_high);

        // D8006: CPU Junction Temperature in 0.1 °C units
        let temp_c01 = Self::cpu_temp_c01_from_raw(snapshot.data_reg[3], false);
        self.set_cpu_temp_registers(temp_c01);

        // D8007: RETAIN Flash save count encoded in bit 1 of bit_mem[0xA0..0xB0]
        let mut sd7: u16 = 0;
        for b in 0..16 {
            if (snapshot.bit_mem[0xA0 + b] & 0x02) != 0 {
                sd7 |= 1u16 << b;
            }
        }
        self.registers.insert("D8007".to_string(), sd7 as i32);

        // 6c. Dynamic extra polled bits (e.g. M64..M511) and words (e.g. D32..D7999)
        for (name, &val) in &snapshot.extra_bits {
            self.set_var_value(name, val);
        }
        for (name, &val) in &snapshot.extra_words {
            self.write_word(name, val);
        }

        // 7. Re-apply any local force overrides (in case snapshot packet was in flight before force command arrived)
        if !self.forced_bits.is_empty() {
            let forces: Vec<(u8, bool)> = self.forced_bits.iter().map(|(&a, &v)| (a, v)).collect();
            for (addr, val) in forces {
                self.apply_forced_bit_to_memory(addr, val);
            }
        }
    }

    /// Re-evaluates conduction states (is_done, is_energized, rung.is_energized) without mutating variables.
    /// Used for Online Monitoring to light up wires, contacts, coils, timers, and parallel branches in real time.
    pub fn evaluate_conduction_only(&mut self, program: &mut LadderProgram) {
        let now = std::time::Instant::now();
        let dt_ms = if self.online_mode && self.remote_running {
            self.last_online_eval
                .map(|prev| now.saturating_duration_since(prev).as_millis().min(500) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        self.last_online_eval = Some(now);
        self.evaluate_conduction_only_with_dt(program, dt_ms);
    }

    /// Deterministic variant of [`evaluate_conduction_only`](Self::evaluate_conduction_only)
    /// that advances hybrid online TON timer estimates by `dt_ms`.
    pub fn evaluate_conduction_only_with_dt(&mut self, program: &mut LadderProgram, dt_ms: u32) {
        for rung in &mut program.rungs {
            let mut power_flow = true;
            for elem in &mut rung.elements {
                power_flow = self.eval_element_read_only(elem, power_flow, dt_ms);
            }
            rung.is_energized = power_flow;
        }

        // Sync counter/timer display state in case a later rung modified or reset them (e.g. RST C0 / RST T0)
        for rung in &mut program.rungs {
            for elem in &mut rung.elements {
                match elem.element_type {
                    TypeTag::Ctu => {
                        if let Some(&(cv, done, _)) = self.counters.get(&elem.name.to_uppercase()) {
                            elem.current_accum = cv;
                            elem.is_done = cv >= elem.preset_value && done;
                        }
                    }
                    TypeTag::Ton => {
                        let key = elem.name.to_uppercase();
                        if let Some(&(cv, done)) = self.timers.get(&key) {
                            elem.is_done = done;
                            if done {
                                elem.current_accum = if cv > 0 { cv as i32 } else { elem.preset_value };
                            } else if cv > 0 {
                                elem.current_accum = cv as i32;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn eval_element_read_only(&mut self, elem: &mut LadderElement, power_in: bool, dt_ms: u32) -> bool {
        let conducts = match elem.element_type {
            TypeTag::Contact => {
                let var_val = self.get_var_value(&elem.name);
                let c = match elem.contact_mode {
                    ContactMode::NormallyOpen | ContactMode::RisingEdge => var_val,
                    ContactMode::NormallyClosed | ContactMode::FallingEdge => !var_val,
                };
                elem.is_done = c;
                power_in && c
            }
            TypeTag::Coil => {
                elem.is_done = self.get_var_value(&elem.name);
                power_in
            }
            TypeTag::Ton => {
                let key = elem.name.to_uppercase();
                let (hw_cv, hw_done) = self.timers.get(&key).copied().unwrap_or((0, false));
                if hw_done {
                    elem.is_done = true;
                    elem.current_accum = if hw_cv > 0 { hw_cv as i32 } else { elem.preset_value };
                    self.online_timer_est.remove(&key);
                } else if hw_cv > 0 {
                    elem.is_done = false;
                    elem.current_accum = hw_cv as i32;
                    self.online_timer_est.insert(key, hw_cv);
                } else if power_in && self.remote_running {
                    elem.is_done = false;
                    let max_est = elem.preset_value.saturating_sub(1).max(0) as u32;
                    let est = self.online_timer_est.entry(key).or_insert(0);
                    *est = est.saturating_add(dt_ms).min(max_est);
                    elem.current_accum = *est as i32;
                } else {
                    elem.is_done = false;
                    elem.current_accum = 0;
                    self.online_timer_est.remove(&key);
                }
                power_in && elem.is_done
            }
            TypeTag::Ctu => {
                if let Some(entry) = self.counters.get(&elem.name.to_uppercase()) {
                    elem.current_accum = entry.0;
                    elem.is_done = entry.1;
                }
                elem.is_done
            }
            TypeTag::Branch => {
                if elem.branch_paths.is_empty() {
                    power_in
                } else {
                    let mut any_path_conducts = false;
                    for path in &mut elem.branch_paths {
                        let mut sub_flow = power_in;
                        for sub_elem in path {
                            sub_flow = self.eval_element_read_only(sub_elem, sub_flow, dt_ms);
                        }
                        if sub_flow {
                            any_path_conducts = true;
                        }
                    }
                    elem.is_done = any_path_conducts;
                    power_in && any_path_conducts
                }
            }
            TypeTag::OpenCircuit => {
                elem.is_done = false;
                false
            }
            TypeTag::FxFunc => {
                use crate::ladder::FxFuncOp;
                if let Some(ref fx) = elem.fx_func {
                    if matches!(
                        fx.op,
                        FxFuncOp::CmpEq
                            | FxFuncOp::CmpGt
                            | FxFuncOp::CmpLt
                            | FxFuncOp::CmpNe
                            | FxFuncOp::CmpLe
                            | FxFuncOp::CmpGe
                    ) {
                        let a = self.read_fx_i16(fx.args[0].trim());
                        let b = self.read_fx_i16(fx.args[1].trim());
                        let cond = match fx.op {
                            FxFuncOp::CmpEq => a == b,
                            FxFuncOp::CmpGt => a > b,
                            FxFuncOp::CmpLt => a < b,
                            FxFuncOp::CmpNe => a != b,
                            FxFuncOp::CmpLe => a <= b,
                            FxFuncOp::CmpGe => a >= b,
                            _ => false,
                        };
                        elem.current_accum = i32::from(a);
                        elem.is_done = power_in && cond;
                        power_in && cond
                    } else {
                        let dest = fx.primary_dest();
                        if dest.trim().to_ascii_uppercase().starts_with('D') {
                            elem.current_accum = self.read_word(dest);
                        }
                        elem.is_done = power_in;
                        power_in
                    }
                } else {
                    elem.is_done = power_in;
                    power_in
                }
            }
            TypeTag::Wire | TypeTag::Comment => {
                elem.is_done = power_in;
                power_in
            }
        };

        elem.is_energized = conducts;
        conducts
    }

    fn parse_fx_const_i32(op: &str) -> Option<i32> {
        let s = op.trim();
        if s.is_empty() {
            return None;
        }
        let u = s.to_ascii_uppercase();
        if let Some(rest) = u.strip_prefix('K') {
            return rest.parse::<i32>().ok();
        }
        if let Some(rest) = u.strip_prefix('H') {
            return u32::from_str_radix(rest, 16).ok().map(|v| v as i32);
        }
        if let Some(rest) = u.strip_prefix("0X") {
            return u32::from_str_radix(rest, 16).ok().map(|v| v as i32);
        }
        if let Some(rest) = u.strip_prefix("16#") {
            return u32::from_str_radix(rest, 16).ok().map(|v| v as i32);
        }
        parse_int_literal(s).map(|v| v as i32)
    }

    /// Parse indexed FX device `(prefix, index)` where `Y` uses octal index and `D`/`M`/`T`/`C` use decimal.
    fn parse_fx_indexed_device(op: &str) -> Option<(char, usize)> {
        let u = op.trim().to_ascii_uppercase();
        let mut chars = u.chars();
        let pfx = chars.next()?;
        let rest = chars.as_str();
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        match pfx {
            'D' | 'M' | 'T' | 'C' | 'S' => rest.parse::<usize>().ok().map(|n| (pfx, n)),
            'Y' => usize::from_str_radix(rest, 8).ok().map(|n| ('Y', n)),
            _ => None,
        }
    }

    fn read_fx_i16(&self, op: &str) -> i16 {
        if let Some(c) = Self::parse_fx_const_i32(op) {
            return c as i16;
        }
        self.read_word(op) as i16
    }

    fn read_fx_i32(&self, op: &str) -> i32 {
        if let Some(c) = Self::parse_fx_const_i32(op) {
            return c;
        }
        if let Some(('D', n)) = Self::parse_fx_indexed_device(op) {
            let lo = self.read_word(&format!("D{}", n)) as i16 as u16 as u32;
            let hi = self.read_word(&format!("D{}", n + 1)) as i16 as u16 as u32;
            return ((hi << 16) | lo) as i32;
        }
        self.read_word(op)
    }

    fn write_fx_i16(&mut self, dest: &str, val: i16) {
        self.write_word(dest, i32::from(val));
    }

    fn write_fx_i32(&mut self, dest: &str, val: i32) {
        let bits = val as u32;
        let lo = (bits & 0xFFFF) as u16 as i16;
        let hi = ((bits >> 16) & 0xFFFF) as u16 as i16;
        if let Some(('D', n)) = Self::parse_fx_indexed_device(dest) {
            self.write_word(&format!("D{}", n), i32::from(lo));
            self.write_word(&format!("D{}", n + 1), i32::from(hi));
        } else {
            self.write_word(dest, val);
        }
    }

    fn read_fx_bit_offset(&self, base: &str, offset: usize) -> bool {
        let u = base.trim().to_ascii_uppercase();
        if let Some(rest) = u.strip_prefix('X') {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(idx) = usize::from_str_radix(rest, 8) {
                    return self.get_var_value(&format!("X{:o}", idx + offset));
                }
            }
        }
        if let Some((pfx, idx)) = Self::parse_fx_indexed_device(base) {
            let addr = match pfx {
                'Y' => format!("Y{:o}", idx + offset),
                'M' => format!("M{}", idx + offset),
                'S' => format!("S{}", idx + offset),
                'T' => format!("T{}", idx + offset),
                'C' => format!("C{}", idx + offset),
                _ => return false,
            };
            self.get_var_value(&addr)
        } else if offset == 0 {
            self.get_var_value(base)
        } else {
            false
        }
    }

    fn write_fx_bit_offset(&mut self, base: &str, offset: usize, val: bool) {
        if let Some((pfx, idx)) = Self::parse_fx_indexed_device(base) {
            let addr = match pfx {
                'Y' => format!("Y{:o}", idx + offset),
                'M' => format!("M{}", idx + offset),
                'S' => format!("S{}", idx + offset),
                _ => return,
            };
            self.set_var_value(&addr, val);
        } else if offset == 0 {
            self.set_var_value(base, val);
        }
    }

    fn execute_fx_func(&mut self, elem: &mut LadderElement, power_in: bool) -> bool {
        use crate::ladder::FxFuncOp;

        let prev = self.fx_pulse_prev.get(&elem.id).copied().unwrap_or(false);
        self.fx_pulse_prev.insert(elem.id, power_in);

        let Some(fx) = elem.fx_func.clone() else {
            elem.is_done = power_in;
            return power_in;
        };

        // Instructions that depend on every scan (including power_in == false) or control rung conduction:
        match fx.op {
            FxFuncOp::CmpEq
            | FxFuncOp::CmpGt
            | FxFuncOp::CmpLt
            | FxFuncOp::CmpNe
            | FxFuncOp::CmpLe
            | FxFuncOp::CmpGe => {
                let a = self.read_fx_i16(fx.args[0].trim());
                let b = self.read_fx_i16(fx.args[1].trim());
                let cond = match fx.op {
                    FxFuncOp::CmpEq => a == b,
                    FxFuncOp::CmpGt => a > b,
                    FxFuncOp::CmpLt => a < b,
                    FxFuncOp::CmpNe => a != b,
                    FxFuncOp::CmpLe => a <= b,
                    FxFuncOp::CmpGe => a >= b,
                    _ => false,
                };
                elem.current_accum = i32::from(a);
                let out = power_in && cond;
                elem.is_done = out;
                return out;
            }
            FxFuncOp::Pls => {
                let pulse = !prev && power_in;
                self.write_fx_bit_offset(fx.args[0].trim(), 0, pulse);
                elem.current_accum = i32::from(pulse);
                elem.is_done = pulse;
                return power_in;
            }
            FxFuncOp::Plf => {
                let pulse = prev && !power_in;
                self.write_fx_bit_offset(fx.args[0].trim(), 0, pulse);
                elem.current_accum = i32::from(pulse);
                elem.is_done = pulse;
                return power_in;
            }
            FxFuncOp::Mc => {
                self.write_fx_bit_offset(fx.args[1].trim(), 0, power_in);
                elem.current_accum = i32::from(power_in);
                elem.is_done = power_in;
                return power_in;
            }
            FxFuncOp::Stl => {
                let state_on = self.get_var_value(fx.args[0].trim());
                let out = power_in && state_on;
                elem.current_accum = i32::from(state_on);
                elem.is_done = out;
                return out;
            }
            _ => {}
        }

        let should_run = if fx.op.is_pulse() {
            power_in && !prev
        } else {
            power_in
        };

        if should_run {
            let a0 = fx.args[0].trim();
            let a1 = fx.args[1].trim();
            let a2 = fx.args[2].trim();
            let a3 = fx.args[3].trim();
            let a4 = fx.args[4].trim();

            match fx.op {
                FxFuncOp::Mov | FxFuncOp::Movp => {
                    let v = self.read_fx_i16(a0);
                    self.write_fx_i16(a1, v);
                    elem.current_accum = i32::from(v);
                    self.acc_word = i32::from(v);
                }
                FxFuncOp::Dmov => {
                    let v = self.read_fx_i32(a0);
                    self.write_fx_i32(a1, v);
                    elem.current_accum = v;
                    self.acc_word = v;
                }
                FxFuncOp::Bmov => {
                    let n = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(0, 1024) as usize;
                    if let (Some(('D', s_idx)), Some(('D', d_idx))) = (
                        Self::parse_fx_indexed_device(a0),
                        Self::parse_fx_indexed_device(a1),
                    ) {
                        let buf: Vec<i16> = (0..n)
                            .map(|i| self.read_word(&format!("D{}", s_idx + i)) as i16)
                            .collect();
                        for (i, v) in buf.into_iter().enumerate() {
                            self.write_word(&format!("D{}", d_idx + i), i32::from(v));
                        }
                    }
                }
                FxFuncOp::Fmov => {
                    let fill = self.read_fx_i16(a0);
                    let n = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(0, 1024) as usize;
                    if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a1) {
                        for i in 0..n {
                            self.write_word(&format!("D{}", d_idx + i), i32::from(fill));
                        }
                    }
                    elem.current_accum = i32::from(fill);
                }
                FxFuncOp::Xch => {
                    let v1 = self.read_fx_i16(a0);
                    let v2 = self.read_fx_i16(a1);
                    self.write_fx_i16(a0, v2);
                    self.write_fx_i16(a1, v1);
                }
                FxFuncOp::Zrst => {
                    if let (Some((p1, i1)), Some((p2, i2))) = (
                        Self::parse_fx_indexed_device(a0),
                        Self::parse_fx_indexed_device(a1),
                    ) {
                        if p1 == p2 && i1 <= i2 {
                            let end = i2.min(i1 + 1024);
                            for idx in i1..=end {
                                match p1 {
                                    'D' => self.write_word(&format!("D{}", idx), 0),
                                    'M' => self.set_var_value(&format!("M{}", idx), false),
                                    'S' => self.set_var_value(&format!("S{}", idx), false),
                                    'Y' => self.set_var_value(&format!("Y{:o}", idx), false),
                                    'T' => {
                                        self.timers.insert(format!("T{}", idx), (0, false));
                                    }
                                    'C' => {
                                        self.counters.insert(format!("C{}", idx), (0, false, false));
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                FxFuncOp::Cmp => {
                    let s1 = self.read_fx_i16(a0);
                    let s2 = self.read_fx_i16(a1);
                    self.write_fx_bit_offset(a2, 0, s1 > s2);
                    self.write_fx_bit_offset(a2, 1, s1 == s2);
                    self.write_fx_bit_offset(a2, 2, s1 < s2);
                }
                FxFuncOp::Dcmp => {
                    let s1 = self.read_fx_i32(a0);
                    let s2 = self.read_fx_i32(a1);
                    self.write_fx_bit_offset(a2, 0, s1 > s2);
                    self.write_fx_bit_offset(a2, 1, s1 == s2);
                    self.write_fx_bit_offset(a2, 2, s1 < s2);
                }
                FxFuncOp::Bcd => {
                    let v = self.read_fx_i16(a0);
                    if (0..=9999).contains(&v) {
                        let n = v as u16;
                        let bcd = ((n / 1000) << 12)
                            | (((n / 100) % 10) << 8)
                            | (((n / 10) % 10) << 4)
                            | (n % 10);
                        let res = bcd as i16;
                        self.write_fx_i16(a1, res);
                        elem.current_accum = i32::from(res);
                        self.acc_word = i32::from(res);
                    }
                }
                FxFuncOp::Bin => {
                    let raw = self.read_fx_i16(a0) as u16;
                    let d0 = raw & 0xF;
                    let d1 = (raw >> 4) & 0xF;
                    let d2 = (raw >> 8) & 0xF;
                    let d3 = (raw >> 12) & 0xF;
                    if d0 <= 9 && d1 <= 9 && d2 <= 9 && d3 <= 9 {
                        let res = (d3 * 1000 + d2 * 100 + d1 * 10 + d0) as i16;
                        self.write_fx_i16(a1, res);
                        elem.current_accum = i32::from(res);
                        self.acc_word = i32::from(res);
                    }
                }
                FxFuncOp::Swap => {
                    let res = (self.read_fx_i16(a0) as u16).swap_bytes() as i16;
                    self.write_fx_i16(a0, res);
                    elem.current_accum = i32::from(res);
                    self.acc_word = i32::from(res);
                }
                FxFuncOp::Zcp => {
                    let s1 = self.read_fx_i16(a0);
                    let s2 = self.read_fx_i16(a1);
                    let s = self.read_fx_i16(a2);
                    self.write_fx_bit_offset(a3, 0, s < s1);
                    self.write_fx_bit_offset(a3, 1, s >= s1 && s <= s2);
                    self.write_fx_bit_offset(a3, 2, s > s2);
                }
                FxFuncOp::Add => {
                    let s1 = i32::from(self.read_fx_i16(a0));
                    let s2 = i32::from(self.read_fx_i16(a1));
                    let sum_full = s1 + s2;
                    let res = (s1 as i16).wrapping_add(s2 as i16);
                    self.write_fx_i16(a2, res);
                    self.set_var_value("M8020", res == 0);
                    self.set_var_value("M8021", sum_full < i32::from(i16::MIN));
                    self.set_var_value("M8022", sum_full > i32::from(i16::MAX));
                    elem.current_accum = i32::from(res);
                    self.acc_word = i32::from(res);
                }
                FxFuncOp::Sub => {
                    let s1 = i32::from(self.read_fx_i16(a0));
                    let s2 = i32::from(self.read_fx_i16(a1));
                    let diff_full = s1 - s2;
                    let res = (s1 as i16).wrapping_sub(s2 as i16);
                    self.write_fx_i16(a2, res);
                    self.set_var_value("M8020", res == 0);
                    self.set_var_value("M8021", diff_full < i32::from(i16::MIN));
                    self.set_var_value("M8022", diff_full > i32::from(i16::MAX));
                    elem.current_accum = i32::from(res);
                    self.acc_word = i32::from(res);
                }
                FxFuncOp::Mul => {
                    let s1 = i32::from(self.read_fx_i16(a0));
                    let s2 = i32::from(self.read_fx_i16(a1));
                    let prod = s1.wrapping_mul(s2);
                    self.write_fx_i32(a2, prod);
                    elem.current_accum = prod;
                    self.acc_word = prod;
                }
                FxFuncOp::Div => {
                    let s1 = self.read_fx_i16(a0);
                    let s2 = self.read_fx_i16(a1);
                    if s2 != 0 {
                        let q = s1.wrapping_div(s2);
                        let r = s1.wrapping_rem(s2);
                        if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a2) {
                            self.write_word(&format!("D{}", d_idx), i32::from(q));
                            self.write_word(&format!("D{}", d_idx + 1), i32::from(r));
                        } else {
                            self.write_fx_i16(a2, q);
                        }
                        elem.current_accum = i32::from(q);
                        self.acc_word = i32::from(q);
                    }
                }
                FxFuncOp::Inc | FxFuncOp::Incp => {
                    let next = self.read_fx_i16(a0).wrapping_add(1);
                    self.write_fx_i16(a0, next);
                    elem.current_accum = i32::from(next);
                    self.acc_word = i32::from(next);
                }
                FxFuncOp::Dec | FxFuncOp::Decp => {
                    let next = self.read_fx_i16(a0).wrapping_sub(1);
                    self.write_fx_i16(a0, next);
                    elem.current_accum = i32::from(next);
                    self.acc_word = i32::from(next);
                }
                FxFuncOp::Dadd => {
                    let s1 = i64::from(self.read_fx_i32(a0));
                    let s2 = i64::from(self.read_fx_i32(a1));
                    let sum_full = s1 + s2;
                    let res = (s1 as i32).wrapping_add(s2 as i32);
                    self.write_fx_i32(a2, res);
                    self.set_var_value("M8020", res == 0);
                    self.set_var_value("M8021", sum_full < i64::from(i32::MIN));
                    self.set_var_value("M8022", sum_full > i64::from(i32::MAX));
                    elem.current_accum = res;
                    self.acc_word = res;
                }
                FxFuncOp::Dsub => {
                    let s1 = i64::from(self.read_fx_i32(a0));
                    let s2 = i64::from(self.read_fx_i32(a1));
                    let diff_full = s1 - s2;
                    let res = (s1 as i32).wrapping_sub(s2 as i32);
                    self.write_fx_i32(a2, res);
                    self.set_var_value("M8020", res == 0);
                    self.set_var_value("M8021", diff_full < i64::from(i32::MIN));
                    self.set_var_value("M8022", diff_full > i64::from(i32::MAX));
                    elem.current_accum = res;
                    self.acc_word = res;
                }
                FxFuncOp::Dmul => {
                    let s1 = i64::from(self.read_fx_i32(a0));
                    let s2 = i64::from(self.read_fx_i32(a1));
                    let prod = s1.wrapping_mul(s2);
                    let bits = prod as u64;
                    let lo32 = (bits & 0xFFFF_FFFF) as u32 as i32;
                    let hi32 = ((bits >> 32) & 0xFFFF_FFFF) as u32 as i32;
                    if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a2) {
                        self.write_fx_i32(&format!("D{}", d_idx), lo32);
                        self.write_fx_i32(&format!("D{}", d_idx + 2), hi32);
                    } else {
                        self.write_fx_i32(a2, lo32);
                    }
                    elem.current_accum = lo32;
                    self.acc_word = lo32;
                }
                FxFuncOp::Ddiv => {
                    let s1 = self.read_fx_i32(a0);
                    let s2 = self.read_fx_i32(a1);
                    if s2 != 0 {
                        let q = s1.wrapping_div(s2);
                        let r = s1.wrapping_rem(s2);
                        if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a2) {
                            self.write_fx_i32(&format!("D{}", d_idx), q);
                            self.write_fx_i32(&format!("D{}", d_idx + 2), r);
                        } else {
                            self.write_fx_i32(a2, q);
                        }
                        elem.current_accum = q;
                        self.acc_word = q;
                    }
                }
                FxFuncOp::Dinc => {
                    let next = self.read_fx_i32(a0).wrapping_add(1);
                    self.write_fx_i32(a0, next);
                    elem.current_accum = next;
                    self.acc_word = next;
                }
                FxFuncOp::Ddec => {
                    let next = self.read_fx_i32(a0).wrapping_sub(1);
                    self.write_fx_i32(a0, next);
                    elem.current_accum = next;
                    self.acc_word = next;
                }
                FxFuncOp::Neg => {
                    let res = self.read_fx_i16(a0).wrapping_neg();
                    self.write_fx_i16(a0, res);
                    elem.current_accum = i32::from(res);
                    self.acc_word = i32::from(res);
                }
                FxFuncOp::Wand => {
                    let res = self.read_fx_i16(a0) & self.read_fx_i16(a1);
                    self.write_fx_i16(a2, res);
                    elem.current_accum = i32::from(res);
                }
                FxFuncOp::Wor => {
                    let res = self.read_fx_i16(a0) | self.read_fx_i16(a1);
                    self.write_fx_i16(a2, res);
                    elem.current_accum = i32::from(res);
                }
                FxFuncOp::Wxor => {
                    let res = self.read_fx_i16(a0) ^ self.read_fx_i16(a1);
                    self.write_fx_i16(a2, res);
                    elem.current_accum = i32::from(res);
                }
                FxFuncOp::Rol => {
                    let val = self.read_fx_i16(a0) as u16;
                    let shift = (Self::parse_fx_const_i32(a1)
                        .unwrap_or_else(|| self.read_word(a1))
                        .max(0) as u32)
                        % 16;
                    let res = val.rotate_left(shift) as i16;
                    self.write_fx_i16(a0, res);
                    elem.current_accum = i32::from(res);
                }
                FxFuncOp::Ror => {
                    let val = self.read_fx_i16(a0) as u16;
                    let shift = (Self::parse_fx_const_i32(a1)
                        .unwrap_or_else(|| self.read_word(a1))
                        .max(0) as u32)
                        % 16;
                    let res = val.rotate_right(shift) as i16;
                    self.write_fx_i16(a0, res);
                    elem.current_accum = i32::from(res);
                }
                FxFuncOp::Alt | FxFuncOp::Altp => {
                    let next = !self.read_fx_bit_offset(a0, 0);
                    self.write_fx_bit_offset(a0, 0, next);
                    elem.current_accum = i32::from(next);
                }
                FxFuncOp::Deco => {
                    let n = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(1, 8) as usize;
                    let total = 1usize << n;
                    let code = (self.read_fx_i16(a0) as u16 & (total - 1) as u16) as usize;
                    if let Some(('D', _)) = Self::parse_fx_indexed_device(a1) {
                        if code < 16 {
                            self.write_fx_i16(a1, (1u16 << code) as i16);
                        }
                    } else {
                        for i in 0..total {
                            self.write_fx_bit_offset(a1, i, i == code);
                        }
                    }
                    elem.current_accum = code as i32;
                }
                FxFuncOp::Enco => {
                    let n = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(1, 8) as usize;
                    let total = 1usize << n;
                    let mut encoded: i16 = 0;
                    if let Some(('D', _)) = Self::parse_fx_indexed_device(a0) {
                        let bits = self.read_fx_i16(a0) as u16;
                        for i in 0..total.min(16) {
                            if ((bits >> i) & 1) != 0 {
                                encoded = i as i16;
                            }
                        }
                    } else {
                        for i in 0..total {
                            if self.read_fx_bit_offset(a0, i) {
                                encoded = i as i16;
                            }
                        }
                    }
                    self.write_fx_i16(a1, encoded);
                    elem.current_accum = i32::from(encoded);
                    self.acc_word = i32::from(encoded);
                }
                FxFuncOp::Sftr => {
                    let n1 = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(0, 1024) as usize;
                    let n2 = Self::parse_fx_const_i32(a3)
                        .unwrap_or_else(|| self.read_word(a3))
                        .clamp(0, n1 as i32) as usize;
                    if n1 >= 1 && n2 >= 1 {
                        let dst_snap: Vec<bool> =
                            (0..n1).map(|i| self.read_fx_bit_offset(a1, i)).collect();
                        let src_snap: Vec<bool> =
                            (0..n2).map(|i| self.read_fx_bit_offset(a0, i)).collect();
                        for i in 0..(n1 - n2) {
                            self.write_fx_bit_offset(a1, i, dst_snap[i + n2]);
                        }
                        for i in 0..n2 {
                            self.write_fx_bit_offset(a1, n1 - n2 + i, src_snap[i]);
                        }
                    }
                }
                FxFuncOp::Sftl => {
                    let n1 = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(0, 1024) as usize;
                    let n2 = Self::parse_fx_const_i32(a3)
                        .unwrap_or_else(|| self.read_word(a3))
                        .clamp(0, n1 as i32) as usize;
                    if n1 >= 1 && n2 >= 1 {
                        let dst_snap: Vec<bool> =
                            (0..n1).map(|i| self.read_fx_bit_offset(a1, i)).collect();
                        let src_snap: Vec<bool> =
                            (0..n2).map(|i| self.read_fx_bit_offset(a0, i)).collect();
                        for i in (n2..n1).rev() {
                            self.write_fx_bit_offset(a1, i, dst_snap[i - n2]);
                        }
                        for i in 0..n2 {
                            self.write_fx_bit_offset(a1, i, src_snap[i]);
                        }
                    }
                }
                FxFuncOp::Cj
                | FxFuncOp::Call
                | FxFuncOp::Sret
                | FxFuncOp::Fend
                | FxFuncOp::For
                | FxFuncOp::Next
                | FxFuncOp::Mcr
                | FxFuncOp::Stl
                | FxFuncOp::Ret
                | FxFuncOp::CmpEq
                | FxFuncOp::CmpGt
                | FxFuncOp::CmpLt
                | FxFuncOp::CmpNe
                | FxFuncOp::CmpLe
                | FxFuncOp::CmpGe
                | FxFuncOp::Pls
                | FxFuncOp::Plf
                | FxFuncOp::Mc => {
                    // Program-flow markers (or already handled above).
                }
                FxFuncOp::Plsy => {
                    let pulses = self.read_fx_i16(a1) as i32;
                    let pos_reg = if a2.eq_ignore_ascii_case("Y1") {
                        "D8142"
                    } else {
                        "D8140"
                    };
                    self.write_fx_bit_offset(a2, 0, true);
                    let next_pos = self.read_fx_i32(pos_reg).wrapping_add(pulses);
                    self.write_fx_i32(pos_reg, next_pos);
                    self.set_var_value("M8029", true);
                    elem.current_accum = next_pos;
                }
                FxFuncOp::Pwm => {
                    let on_ms = self.read_fx_i16(a0);
                    let period_ms = self.read_fx_i16(a1);
                    let active = on_ms > 0 && period_ms > 0;
                    self.write_fx_bit_offset(a2, 0, active);
                    self.set_var_value("M8029", true);
                    elem.current_accum = i32::from(on_ms);
                }
                FxFuncOp::Plsr => {
                    let pulses = self.read_fx_i16(a1) as i32;
                    let pos_reg = if a3.eq_ignore_ascii_case("Y1") {
                        "D8142"
                    } else {
                        "D8140"
                    };
                    self.write_fx_bit_offset(a3, 0, true);
                    let next_pos = self.read_fx_i32(pos_reg).wrapping_add(pulses);
                    self.write_fx_i32(pos_reg, next_pos);
                    self.set_var_value("M8029", true);
                    elem.current_accum = next_pos;
                }
                FxFuncOp::Zrn => {
                    let pos_reg = if a3.eq_ignore_ascii_case("Y1") {
                        "D8142"
                    } else {
                        "D8140"
                    };
                    self.write_fx_bit_offset(a3, 0, true);
                    self.write_fx_i32(pos_reg, 0);
                    self.set_var_value("M8029", true);
                    elem.current_accum = 0;
                }
                FxFuncOp::Drvi => {
                    let rel = self.read_fx_i16(a0) as i32;
                    let pos_reg = if a2.eq_ignore_ascii_case("Y1") {
                        "D8142"
                    } else {
                        "D8140"
                    };
                    self.write_fx_bit_offset(a2, 0, true);
                    self.write_fx_bit_offset(a3, 0, rel < 0);
                    let next_pos = self.read_fx_i32(pos_reg).wrapping_add(rel);
                    self.write_fx_i32(pos_reg, next_pos);
                    self.set_var_value("M8029", true);
                    elem.current_accum = next_pos;
                }
                FxFuncOp::Drva => {
                    let target = self.read_fx_i16(a0) as i32;
                    let pos_reg = if a2.eq_ignore_ascii_case("Y1") {
                        "D8142"
                    } else {
                        "D8140"
                    };
                    let cur_pos = self.read_fx_i32(pos_reg);
                    self.write_fx_bit_offset(a2, 0, true);
                    self.write_fx_bit_offset(a3, 0, target < cur_pos);
                    self.write_fx_i32(pos_reg, target);
                    self.set_var_value("M8029", true);
                    elem.current_accum = target;
                }
                FxFuncOp::Trd => {
                    if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a0) {
                        let rtc_regs = [
                            "D8018", "D8017", "D8016", "D8015", "D8014", "D8013", "D8019",
                        ];
                        for (i, reg) in rtc_regs.iter().enumerate() {
                            let v = self.read_word(reg);
                            self.write_word(&format!("D{}", d_idx + i), v);
                        }
                        elem.current_accum = self.read_word("D8018");
                    }
                }
                FxFuncOp::Twr => {
                    if let Some(('D', s_idx)) = Self::parse_fx_indexed_device(a0) {
                        let rtc_regs = [
                            "D8018", "D8017", "D8016", "D8015", "D8014", "D8013", "D8019",
                        ];
                        for (i, reg) in rtc_regs.iter().enumerate() {
                            let v = self.read_word(&format!("D{}", s_idx + i));
                            self.write_word(reg, v);
                        }
                        elem.current_accum = self.read_word("D8018");
                    }
                }
                FxFuncOp::Ivck | FxFuncOp::Ivrd => {
                    let station = Self::parse_fx_const_i32(a0)
                        .unwrap_or_else(|| self.read_word(a0)) as u8;
                    let param = Self::parse_fx_const_i32(a1)
                        .unwrap_or_else(|| self.read_word(a1)) as u16;
                    let v = *self
                        .modbus_slave_regs
                        .get(&(station, param))
                        .unwrap_or(&0);
                    self.write_fx_i16(a2, v as i16);
                    self.set_var_value("M8029", true);
                    elem.current_accum = v;
                }
                FxFuncOp::Ivdr | FxFuncOp::Ivwr => {
                    let station = Self::parse_fx_const_i32(a0)
                        .unwrap_or_else(|| self.read_word(a0)) as u8;
                    let param = Self::parse_fx_const_i32(a1)
                        .unwrap_or_else(|| self.read_word(a1)) as u16;
                    let v = i32::from(self.read_fx_i16(a2));
                    self.modbus_slave_regs.insert((station, param), v);
                    self.set_var_value("M8029", true);
                    elem.current_accum = v;
                }
                FxFuncOp::Sfwr => {
                    let n = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(0, 512);
                    if n >= 2 {
                        if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a1) {
                            let ptr = self.read_word(&format!("D{}", d_idx));
                            if ptr >= 0 && ptr < n - 1 {
                                let v = self.read_fx_i16(a0);
                                self.write_word(
                                    &format!("D{}", d_idx + 1 + ptr as usize),
                                    i32::from(v),
                                );
                                self.write_word(&format!("D{}", d_idx), ptr + 1);
                                self.set_var_value("M8020", false);
                            } else {
                                self.set_var_value("M8020", true);
                            }
                        }
                    }
                }
                FxFuncOp::Sfrd => {
                    let n = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .clamp(0, 512);
                    if n >= 2 {
                        if let Some(('D', s_idx)) = Self::parse_fx_indexed_device(a0) {
                            let ptr = self.read_word(&format!("D{}", s_idx));
                            if ptr > 0 && ptr <= n - 1 {
                                let popped = self.read_word(&format!("D{}", s_idx + 1)) as i16;
                                self.write_fx_i16(a1, popped);
                                for i in 1..(ptr as usize) {
                                    let next_val = self.read_word(&format!("D{}", s_idx + 1 + i));
                                    self.write_word(&format!("D{}", s_idx + i), next_val);
                                }
                                self.write_word(&format!("D{}", s_idx + ptr as usize), 0);
                                self.write_word(&format!("D{}", s_idx), ptr - 1);
                                self.set_var_value("M8020", false);
                                elem.current_accum = i32::from(popped);
                            } else {
                                self.set_var_value("M8020", true);
                            }
                        }
                    }
                }
                FxFuncOp::Rs => {
                    // RS S m D n — RS-485 serial send/receive loopback simulation
                    // Triggered when M8122 (Send Request) is ON; clears M8122 and sets M8123 (Receive Complete).
                    if self.get_var_value("M8122") {
                        let m = Self::parse_fx_const_i32(a1)
                            .unwrap_or_else(|| self.read_word(a1))
                            .clamp(0, 1024) as usize;
                        let n = Self::parse_fx_const_i32(a3)
                            .unwrap_or_else(|| self.read_word(a3))
                            .clamp(0, 1024) as usize;
                        let count = m.min(n);
                        if let (Some(('D', s_idx)), Some(('D', d_idx))) = (
                            Self::parse_fx_indexed_device(a0),
                            Self::parse_fx_indexed_device(a2),
                        ) {
                            let buf: Vec<i16> = (0..count)
                                .map(|i| self.read_word(&format!("D{}", s_idx + i)) as i16)
                                .collect();
                            for (i, v) in buf.into_iter().enumerate() {
                                self.write_word(&format!("D{}", d_idx + i), i32::from(v));
                            }
                        }
                        self.set_var_value("M8122", false);
                        self.set_var_value("M8123", true);
                        elem.current_accum = count as i32;
                    }
                }
                FxFuncOp::From | FxFuncOp::To => {
                    // FROM/TO m1(FC<<8|Slave) m2(MB Addr) D/S(Data) n(Count)
                    let m1 = Self::parse_fx_const_i32(a0)
                        .unwrap_or_else(|| self.read_word(a0)) as u16;
                    let addr = Self::parse_fx_const_i32(a1)
                        .unwrap_or_else(|| self.read_word(a1)) as u16;
                    let count = Self::parse_fx_const_i32(a3)
                        .unwrap_or_else(|| self.read_word(a3))
                        .clamp(1, 64) as usize;
                    let slave = (m1 & 0xFF) as u8;
                    let func = ((m1 >> 8) & 0xFF) as u8;

                    let mut ok = false;
                    match func {
                        0x03 | 0x04 => {
                            // Read Holding / Input Registers -> D(base + i)
                            if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a2) {
                                let mut first_val = 0;
                                for i in 0..count {
                                    let v = *self
                                        .modbus_slave_regs
                                        .get(&(slave, addr.wrapping_add(i as u16)))
                                        .unwrap_or(&0);
                                    if i == 0 {
                                        first_val = v;
                                    }
                                    self.write_word(&format!("D{}", d_idx + i), v);
                                }
                                elem.current_accum = first_val;
                                ok = true;
                            }
                        }
                        0x06 => {
                            // Write Single Register from S -> modbus_slave_regs[(slave, addr)]
                            let v = i32::from(self.read_fx_i16(a2));
                            self.modbus_slave_regs.insert((slave, addr), v);
                            elem.current_accum = v;
                            ok = true;
                        }
                        0x10 => {
                            // Write Multiple Registers from S(base + i) -> modbus_slave_regs
                            if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a2) {
                                let mut first_val = 0;
                                for i in 0..count {
                                    let v = i32::from(
                                        self.read_word(&format!("D{}", d_idx + i)) as i16,
                                    );
                                    if i == 0 {
                                        first_val = v;
                                    }
                                    self.modbus_slave_regs
                                        .insert((slave, addr.wrapping_add(i as u16)), v);
                                }
                                elem.current_accum = first_val;
                                ok = true;
                            }
                        }
                        0x01 | 0x02 => {
                            // Read Coils / Discrete Inputs -> M(base + i) / Y(base + i) / D(base + i)
                            if let Some((pfx, base_idx)) = Self::parse_fx_indexed_device(a2) {
                                for i in 0..count {
                                    let bit = *self
                                        .modbus_slave_coils
                                        .get(&(slave, addr.wrapping_add(i as u16)))
                                        .unwrap_or(&false);
                                    match pfx {
                                        'M' => self.set_var_value(&format!("M{}", base_idx + i), bit),
                                        'Y' => self.set_var_value(&format!("Y{:o}", base_idx + i), bit),
                                        'D' => self.write_word(
                                            &format!("D{}", base_idx + i),
                                            if bit { 1 } else { 0 },
                                        ),
                                        _ => {}
                                    }
                                }
                                ok = true;
                            }
                        }
                        0x05 => {
                            // Write Single Coil from M/Y/X or D != 0 -> modbus_slave_coils[(slave, addr)]
                            let bit = match Self::parse_fx_indexed_device(a2) {
                                Some(('D', _)) => self.read_word(a2) != 0,
                                _ => self.get_var_value(a2),
                            };
                            self.modbus_slave_coils.insert((slave, addr), bit);
                            elem.current_accum = if bit { 1 } else { 0 };
                            ok = true;
                        }
                        _ => {}
                    }
                    if ok {
                        self.set_var_value("M8029", true);
                    }
                }
                FxFuncOp::Adprw => {
                    // ADPRW S1(Slave) S2(Func) S3(Addr) S4(Count) D(Data)
                    let slave = Self::parse_fx_const_i32(a0)
                        .unwrap_or_else(|| self.read_word(a0))
                        .clamp(0, 247) as u8;
                    let func = Self::parse_fx_const_i32(a1)
                        .unwrap_or_else(|| self.read_word(a1));
                    let addr = Self::parse_fx_const_i32(a2)
                        .unwrap_or_else(|| self.read_word(a2))
                        .max(0) as u16;
                    let count = Self::parse_fx_const_i32(a3)
                        .unwrap_or_else(|| self.read_word(a3))
                        .clamp(1, 64) as usize;

                    let mut ok = false;
                    match func {
                        0x03 => {
                            // Read Holding Registers -> D(base + i)
                            if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a4) {
                                let mut first_val = 0;
                                for i in 0..count {
                                    let v = *self
                                        .modbus_slave_regs
                                        .get(&(slave, addr.wrapping_add(i as u16)))
                                        .unwrap_or(&0);
                                    if i == 0 {
                                        first_val = v;
                                    }
                                    self.write_word(&format!("D{}", d_idx + i), v);
                                }
                                elem.current_accum = first_val;
                                ok = true;
                            }
                        }
                        0x06 => {
                            // Write Single Register from D -> modbus_slave_regs[(slave, addr)]
                            let v = i32::from(self.read_fx_i16(a4));
                            self.modbus_slave_regs.insert((slave, addr), v);
                            elem.current_accum = v;
                            ok = true;
                        }
                        0x10 => {
                            // Write Multiple Registers from D(base + i) -> modbus_slave_regs
                            if let Some(('D', d_idx)) = Self::parse_fx_indexed_device(a4) {
                                let mut first_val = 0;
                                for i in 0..count {
                                    let v = i32::from(
                                        self.read_word(&format!("D{}", d_idx + i)) as i16,
                                    );
                                    if i == 0 {
                                        first_val = v;
                                    }
                                    self.modbus_slave_regs
                                        .insert((slave, addr.wrapping_add(i as u16)), v);
                                }
                                elem.current_accum = first_val;
                                ok = true;
                            }
                        }
                        0x01 => {
                            // Read Coils -> M(base + i) / Y(base + i) / bit 0 of D(base + i)
                            if let Some((pfx, base_idx)) = Self::parse_fx_indexed_device(a4) {
                                for i in 0..count {
                                    let bit = *self
                                        .modbus_slave_coils
                                        .get(&(slave, addr.wrapping_add(i as u16)))
                                        .unwrap_or(&false);
                                    match pfx {
                                        'M' => self.set_var_value(&format!("M{}", base_idx + i), bit),
                                        'Y' => self.set_var_value(&format!("Y{:o}", base_idx + i), bit),
                                        'D' => self.write_word(
                                            &format!("D{}", base_idx + i),
                                            if bit { 1 } else { 0 },
                                        ),
                                        _ => {}
                                    }
                                }
                                ok = true;
                            }
                        }
                        0x05 => {
                            // Write Single Coil from M/Y/X or D != 0 -> modbus_slave_coils[(slave, addr)]
                            let bit = match Self::parse_fx_indexed_device(a4) {
                                Some(('D', _)) => self.read_word(a4) != 0,
                                _ => self.get_var_value(a4),
                            };
                            self.modbus_slave_coils.insert((slave, addr), bit);
                            elem.current_accum = if bit { 1 } else { 0 };
                            ok = true;
                        }
                        _ => {}
                    }
                    if ok {
                        self.set_var_value("M8029", true);
                    }
                }
            }
        }

        elem.is_done = power_in;
        power_in
    }
}

#[cfg(test)]
mod fx_func_sim_tests {
    use super::*;
    use crate::ladder::{ContactMode, FxFuncOp, FxFuncParams, Rung};

    fn make_fx_elem(id: u64, op: FxFuncOp, args: &[&str]) -> LadderElement {
        let mut el = LadderElement::new_fx_func(id, op);
        let mut arr = [
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ];
        for (i, a) in args.iter().enumerate().take(5) {
            arr[i] = (*a).to_string();
        }
        el.fx_func = Some(FxFuncParams { op, args: arr });
        el
    }

    fn run_once(sim: &mut PlcSimulator, op: FxFuncOp, args: &[&str]) {
        let mut prog = LadderProgram::new_empty();
        prog.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                make_fx_elem(2, op, args),
            ],
        )];
        sim.state = SimState::Running;
        sim.simulation_enabled = true;
        sim.set_var_value("X0", true);
        sim.step(&mut prog, 10);
    }

    #[test]
    fn fx_func_all_26_instructions_simulate_correctly() {
        let mut sim = PlcSimulator::default();

        // 1. MOV
        run_once(&mut sim, FxFuncOp::Mov, &["K123", "D0"]);
        assert_eq!(sim.read_word("D0"), 123);

        // 2. DMOV (32-bit 80000 = 0x0001_3880 -> lo = 0x3880 = 14464, hi = 1)
        run_once(&mut sim, FxFuncOp::Dmov, &["K80000", "D10"]);
        assert_eq!(sim.read_fx_i32("D10"), 80_000);
        assert_eq!(sim.read_word("D10"), 14464);
        assert_eq!(sim.read_word("D11"), 1);

        // 3. MOVP (rising edge only)
        let mut prog_movp = LadderProgram::new_empty();
        prog_movp.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                make_fx_elem(20, FxFuncOp::Movp, &["D0", "D1"]),
            ],
        )];
        sim.write_word("D0", 55);
        sim.write_word("D1", 0);
        sim.set_var_value("X0", true);
        sim.step(&mut prog_movp, 10);
        assert_eq!(sim.read_word("D1"), 55);
        sim.write_word("D0", 99);
        sim.step(&mut prog_movp, 10); // still high -> no second trigger
        assert_eq!(sim.read_word("D1"), 55);

        // 4. BMOV (overlapping copy D0..D2 -> D1..D3)
        sim.write_word("D0", 10);
        sim.write_word("D1", 20);
        sim.write_word("D2", 30);
        run_once(&mut sim, FxFuncOp::Bmov, &["D0", "D1", "K3"]);
        assert_eq!(sim.read_word("D1"), 10);
        assert_eq!(sim.read_word("D2"), 20);
        assert_eq!(sim.read_word("D3"), 30);

        // 5. FMOV
        run_once(&mut sim, FxFuncOp::Fmov, &["K7", "D20", "K4"]);
        for i in 20..24 {
            assert_eq!(sim.read_word(&format!("D{}", i)), 7);
        }

        // 6. XCH
        sim.write_word("D30", 111);
        sim.write_word("D31", 222);
        run_once(&mut sim, FxFuncOp::Xch, &["D30", "D31"]);
        assert_eq!(sim.read_word("D30"), 222);
        assert_eq!(sim.read_word("D31"), 111);

        // 7. ZRST (D, M, Y, T, C)
        run_once(&mut sim, FxFuncOp::Zrst, &["D20", "D23"]);
        assert_eq!(sim.read_word("D20"), 0);
        assert_eq!(sim.read_word("D23"), 0);
        sim.set_var_value("M5", true);
        sim.set_var_value("M6", true);
        run_once(&mut sim, FxFuncOp::Zrst, &["M5", "M6"]);
        assert!(!sim.get_var_value("M5"));
        assert!(!sim.get_var_value("M6"));

        // 8. CMP
        sim.write_word("D0", 50);
        sim.write_word("D1", 30);
        run_once(&mut sim, FxFuncOp::Cmp, &["D0", "D1", "M10"]);
        assert!(sim.get_var_value("M10"));
        assert!(!sim.get_var_value("M11"));
        assert!(!sim.get_var_value("M12"));

        // 9. ZCP
        sim.write_word("D0", 50);
        run_once(&mut sim, FxFuncOp::Zcp, &["K10", "K100", "D0", "M20"]);
        assert!(!sim.get_var_value("M20"));
        assert!(sim.get_var_value("M21"));
        assert!(!sim.get_var_value("M22"));

        // 10. ADD + Zero / Carry flags
        run_once(&mut sim, FxFuncOp::Add, &["K32767", "K1", "D40"]);
        assert_eq!(sim.read_word("D40"), -32768);
        assert!(sim.get_var_value("M8022")); // carry

        // 11. SUB + Zero flag
        run_once(&mut sim, FxFuncOp::Sub, &["K42", "K42", "D41"]);
        assert_eq!(sim.read_word("D41"), 0);
        assert!(sim.get_var_value("M8020")); // zero

        // 12. MUL (32-bit result)
        run_once(&mut sim, FxFuncOp::Mul, &["K1000", "K100", "D42"]);
        assert_eq!(sim.read_fx_i32("D42"), 100_000);

        // 13. DIV + div-by-0 safety
        run_once(&mut sim, FxFuncOp::Div, &["K17", "K5", "D44"]);
        assert_eq!(sim.read_word("D44"), 3);
        assert_eq!(sim.read_word("D45"), 2);
        run_once(&mut sim, FxFuncOp::Div, &["K17", "K0", "D44"]); // no panic, unchanged
        assert_eq!(sim.read_word("D44"), 3);

        // 14 & 15. INC / DEC
        sim.write_word("D50", 10);
        run_once(&mut sim, FxFuncOp::Inc, &["D50"]);
        assert_eq!(sim.read_word("D50"), 11);
        run_once(&mut sim, FxFuncOp::Dec, &["D50"]);
        assert_eq!(sim.read_word("D50"), 10);

        // 16 & 17. INCP / DECP
        let mut prog_incp = LadderProgram::new_empty();
        prog_incp.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                make_fx_elem(30, FxFuncOp::Incp, &["D51"]),
            ],
        )];
        sim.write_word("D51", 5);
        sim.set_var_value("X0", true);
        sim.step(&mut prog_incp, 10);
        sim.step(&mut prog_incp, 10);
        assert_eq!(sim.read_word("D51"), 6);

        let mut prog_decp = LadderProgram::new_empty();
        prog_decp.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                make_fx_elem(31, FxFuncOp::Decp, &["D51"]),
            ],
        )];
        sim.step(&mut prog_decp, 10);
        sim.step(&mut prog_decp, 10);
        assert_eq!(sim.read_word("D51"), 5);

        // 18, 19, 20. WAND / WOR / WXOR
        run_once(&mut sim, FxFuncOp::Wand, &["H00FF", "H0F0F", "D60"]);
        assert_eq!(sim.read_word("D60"), 0x000F);
        run_once(&mut sim, FxFuncOp::Wor, &["H00F0", "H000F", "D61"]);
        assert_eq!(sim.read_word("D61"), 0x00FF);
        run_once(&mut sim, FxFuncOp::Wxor, &["H00FF", "H000F", "D62"]);
        assert_eq!(sim.read_word("D62"), 0x00F0);

        // 21 & 22. ROL / ROR
        sim.write_word("D63", 1);
        run_once(&mut sim, FxFuncOp::Rol, &["D63", "K4"]);
        assert_eq!(sim.read_word("D63"), 16);
        run_once(&mut sim, FxFuncOp::Ror, &["D63", "K4"]);
        assert_eq!(sim.read_word("D63"), 1);

        // 23 & 24. SFWR / SFRD (FIFO size K4 -> max 3 items in D71..D73, pointer in D70)
        sim.write_word("D70", 0);
        run_once(&mut sim, FxFuncOp::Sfwr, &["K11", "D70", "K4"]);
        run_once(&mut sim, FxFuncOp::Sfwr, &["K22", "D70", "K4"]);
        assert_eq!(sim.read_word("D70"), 2);
        assert_eq!(sim.read_word("D71"), 11);
        assert_eq!(sim.read_word("D72"), 22);
        assert!(!sim.get_var_value("M8020"));

        run_once(&mut sim, FxFuncOp::Sfrd, &["D70", "D75", "K4"]);
        assert_eq!(sim.read_word("D75"), 11);
        assert_eq!(sim.read_word("D70"), 1);
        assert_eq!(sim.read_word("D71"), 22);
        assert_eq!(sim.read_word("D72"), 0);

        run_once(&mut sim, FxFuncOp::Sfrd, &["D70", "D75", "K4"]);
        assert_eq!(sim.read_word("D75"), 22);
        assert_eq!(sim.read_word("D70"), 0);

        // Pop on empty FIFO sets M8020 = true
        run_once(&mut sim, FxFuncOp::Sfrd, &["D70", "D75", "K4"]);
        assert!(sim.get_var_value("M8020"));

        // 25. RS (FNC 80) — RS-485 loopback when M8122 is ON -> clears M8122, sets M8123
        sim.write_word("D100", 0x1234);
        sim.write_word("D101", 0x5678);
        sim.write_word("D200", 0);
        sim.write_word("D201", 0);
        sim.set_var_value("M8122", true);
        sim.set_var_value("M8123", false);
        run_once(&mut sim, FxFuncOp::Rs, &["D100", "K2", "D200", "K4"]);
        assert_eq!(sim.read_word("D200"), 0x1234);
        assert_eq!(sim.read_word("D201"), 0x5678);
        assert!(!sim.get_var_value("M8122"));
        assert!(sim.get_var_value("M8123"));

        // 26. ADPRW (FNC 276) — Modbus RTU Master write (H06, H10, H05) + read (H03, H01)
        sim.write_word("D300", 1234);
        sim.set_var_value("M8029", false);
        run_once(&mut sim, FxFuncOp::Adprw, &["K1", "H06", "K10", "K1", "D300"]);
        assert!(sim.get_var_value("M8029"));

        sim.write_word("D310", 500);
        sim.write_word("D311", 600);
        sim.set_var_value("M8029", false);
        run_once(&mut sim, FxFuncOp::Adprw, &["K1", "H10", "K20", "K2", "D310"]);
        assert!(sim.get_var_value("M8029"));

        sim.write_word("D320", 0);
        sim.write_word("D321", 0);
        sim.set_var_value("M8029", false);
        run_once(&mut sim, FxFuncOp::Adprw, &["K1", "H03", "K20", "K2", "D320"]);
        assert!(sim.get_var_value("M8029"));
        assert_eq!(sim.read_word("D320"), 500);
        assert_eq!(sim.read_word("D321"), 600);

        sim.write_word("D322", 0);
        run_once(&mut sim, FxFuncOp::Adprw, &["K1", "H03", "K10", "K1", "D322"]);
        assert_eq!(sim.read_word("D322"), 1234);

        sim.set_var_value("M100", true);
        sim.set_var_value("M101", false);
        run_once(&mut sim, FxFuncOp::Adprw, &["K2", "H05", "K5", "K1", "M100"]);
        run_once(&mut sim, FxFuncOp::Adprw, &["K2", "H01", "K5", "K1", "M101"]);
        assert!(sim.get_var_value("M101"));

        // 27 & 28. FROM (FNC 78) / TO (FNC 79) — Pico-PLC Modbus RTU Master
        sim.write_word("D330", 4321);
        sim.set_var_value("M8029", false);
        // K1537 = 0x0601 (FC06 Write Single Reg, Slave 1)
        run_once(&mut sim, FxFuncOp::To, &["K1537", "K0", "D330", "K1"]);
        assert!(sim.get_var_value("M8029"));

        sim.write_word("D340", 0);
        sim.set_var_value("M8029", false);
        // K769 = 0x0301 (FC03 Read Holding Reg, Slave 1)
        run_once(&mut sim, FxFuncOp::From, &["K769", "K0", "D340", "K1"]);
        assert!(sim.get_var_value("M8029"));
        assert_eq!(sim.read_word("D340"), 4321);

        // 29 & 30. ALT / ALTP
        sim.set_var_value("M120", false);
        run_once(&mut sim, FxFuncOp::Alt, &["M120"]);
        assert!(sim.get_var_value("M120"));
        run_once(&mut sim, FxFuncOp::Alt, &["M120"]);
        assert!(!sim.get_var_value("M120"));

        sim.set_var_value("M121", false);
        let mut altp_prog = LadderProgram::new_empty();
        altp_prog.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "X0", ContactMode::NormallyOpen),
                make_fx_elem(40, FxFuncOp::Altp, &["M121"]),
            ],
        )];
        sim.set_var_value("X0", false);
        sim.step(&mut altp_prog, 10);
        sim.set_var_value("X0", true);
        sim.step(&mut altp_prog, 10);
        assert!(sim.get_var_value("M121"));
        // Still energized: ALTP must NOT toggle again until rising edge
        sim.step(&mut altp_prog, 10);
        assert!(sim.get_var_value("M121"));
        sim.set_var_value("X0", false);
        sim.step(&mut altp_prog, 10);
        sim.set_var_value("X0", true);
        sim.step(&mut altp_prog, 10);
        assert!(!sim.get_var_value("M121"));

        // 31. DCMP
        sim.write_fx_i32("D400", 100_000);
        run_once(&mut sim, FxFuncOp::Dcmp, &["D400", "K50000", "M130"]);
        assert!(sim.get_var_value("M130"));
        assert!(!sim.get_var_value("M131"));
        assert!(!sim.get_var_value("M132"));

        // 32-37. DADD / DSUB / DMUL / DDIV / DINC / DDEC
        sim.write_fx_i32("D402", 25_000);
        run_once(&mut sim, FxFuncOp::Dadd, &["D400", "D402", "D404"]);
        assert_eq!(sim.read_fx_i32("D404"), 125_000);

        run_once(&mut sim, FxFuncOp::Dsub, &["D404", "D402", "D406"]);
        assert_eq!(sim.read_fx_i32("D406"), 100_000);

        run_once(&mut sim, FxFuncOp::Dmul, &["D400", "K10", "D408"]);
        assert_eq!(sim.read_fx_i32("D408"), 1_000_000);
        assert_eq!(sim.read_fx_i32("D410"), 0);

        run_once(&mut sim, FxFuncOp::Ddiv, &["D408", "K3", "D412"]);
        assert_eq!(sim.read_fx_i32("D412"), 333_333);
        assert_eq!(sim.read_fx_i32("D414"), 1);

        run_once(&mut sim, FxFuncOp::Dinc, &["D412"]);
        assert_eq!(sim.read_fx_i32("D412"), 333_334);
        run_once(&mut sim, FxFuncOp::Ddec, &["D412"]);
        assert_eq!(sim.read_fx_i32("D412"), 333_333);

        // 38 & 39. BCD / BIN
        sim.write_word("D420", 1234);
        run_once(&mut sim, FxFuncOp::Bcd, &["D420", "D421"]);
        assert_eq!(sim.read_word("D421") as u16, 0x1234);
        run_once(&mut sim, FxFuncOp::Bin, &["D421", "D422"]);
        assert_eq!(sim.read_word("D422"), 1234);

        // 40. NEG
        sim.write_word("D423", 42);
        run_once(&mut sim, FxFuncOp::Neg, &["D423"]);
        assert_eq!(sim.read_word("D423"), -42);

        // 41. SWAP
        sim.write_word("D424", 0x1234);
        run_once(&mut sim, FxFuncOp::Swap, &["D424"]);
        assert_eq!(sim.read_word("D424") as u16, 0x3412);

        // 42 & 43. SFTL / SFTR
        for i in 0..4 {
            sim.set_var_value(&format!("M{}", 140 + i), false);
        }
        sim.set_var_value("M138", true);
        run_once(&mut sim, FxFuncOp::Sftl, &["M138", "M140", "K4", "K1"]);
        assert!(sim.get_var_value("M140"));
        assert!(!sim.get_var_value("M141"));
        sim.set_var_value("M138", false);
        run_once(&mut sim, FxFuncOp::Sftl, &["M138", "M140", "K4", "K1"]);
        assert!(!sim.get_var_value("M140"));
        assert!(sim.get_var_value("M141"));
        run_once(&mut sim, FxFuncOp::Sftr, &["M138", "M140", "K4", "K1"]);
        assert!(sim.get_var_value("M140"));
        assert!(!sim.get_var_value("M141"));

        // 44 & 45. DECO / ENCO
        sim.write_word("D430", 5);
        run_once(&mut sim, FxFuncOp::Deco, &["D430", "M150", "K3"]);
        for i in 0..8 {
            assert_eq!(sim.get_var_value(&format!("M{}", 150 + i)), i == 5);
        }
        run_once(&mut sim, FxFuncOp::Enco, &["M150", "D431", "K3"]);
        assert_eq!(sim.read_word("D431"), 5);

        // 46-51. Program Flow (CJ / CALL / SRET / FEND / FOR / NEXT) safe pass-through
        run_once(&mut sim, FxFuncOp::Cj, &["P0"]);
        run_once(&mut sim, FxFuncOp::Call, &["P1"]);
        run_once(&mut sim, FxFuncOp::Sret, &[]);
        run_once(&mut sim, FxFuncOp::Fend, &[]);
        run_once(&mut sim, FxFuncOp::For, &["K5"]);
        run_once(&mut sim, FxFuncOp::Next, &[]);

        // 52-57. Motion / PWM (PLSY / PWM / PLSR / ZRN / DRVI / DRVA)
        sim.write_fx_i32("D8140", 0);
        run_once(&mut sim, FxFuncOp::Plsy, &["K1000", "K500", "Y0"]);
        assert!(sim.get_var_value("Y0"));
        assert!(sim.get_var_value("M8029"));
        assert_eq!(sim.read_fx_i32("D8140"), 500);

        run_once(&mut sim, FxFuncOp::Plsr, &["K2000", "K250", "K100", "Y0"]);
        assert_eq!(sim.read_fx_i32("D8140"), 750);

        run_once(&mut sim, FxFuncOp::Drvi, &["K-150", "K1000", "Y0", "Y4"]);
        assert!(sim.get_var_value("Y4")); // negative direction
        assert_eq!(sim.read_fx_i32("D8140"), 600);

        run_once(&mut sim, FxFuncOp::Drva, &["K2000", "K1000", "Y0", "Y4"]);
        assert!(!sim.get_var_value("Y4")); // positive direction (2000 > 600)
        assert_eq!(sim.read_fx_i32("D8140"), 2000);

        run_once(&mut sim, FxFuncOp::Zrn, &["K2000", "K200", "X0", "Y0"]);
        assert_eq!(sim.read_fx_i32("D8140"), 0);

        run_once(&mut sim, FxFuncOp::Pwm, &["K50", "K100", "Y1"]);
        assert!(sim.get_var_value("Y1"));

        // 58 & 59. RTC (TWR / TRD)
        let rtc_in = [2026, 11, 27, 14, 30, 45, 5];
        for (i, v) in rtc_in.iter().enumerate() {
            sim.write_word(&format!("D{}", 500 + i), *v);
        }
        run_once(&mut sim, FxFuncOp::Twr, &["D500"]);
        assert_eq!(sim.read_word("D8018"), 2026);
        assert_eq!(sim.read_word("D8013"), 45);
        assert_eq!(sim.read_word("D8019"), 5);

        run_once(&mut sim, FxFuncOp::Trd, &["D510"]);
        for (i, v) in rtc_in.iter().enumerate() {
            assert_eq!(sim.read_word(&format!("D{}", 510 + i)), *v);
        }

        // 60-63. Mitsubishi Inverter (IVWR / IVRD / IVDR / IVCK)
        run_once(&mut sim, FxFuncOp::Ivwr, &["K1", "H07", "K25"]);
        assert!(sim.get_var_value("M8029"));
        run_once(&mut sim, FxFuncOp::Ivrd, &["K1", "H07", "D520"]);
        assert_eq!(sim.read_word("D520"), 25);

        run_once(&mut sim, FxFuncOp::Ivdr, &["K1", "H7A", "K3"]);
        run_once(&mut sim, FxFuncOp::Ivck, &["K1", "H7A", "D521"]);
        assert_eq!(sim.read_word("D521"), 3);

        // 64-65. Rising & Falling Edge Contacts (LDP / LDF)
        let mut edge_prog = LadderProgram::new_empty();
        edge_prog.rungs = vec![
            Rung::with_elements(
                0,
                vec![
                    LadderElement::new_contact(500, "X2", "RISE", ContactMode::RisingEdge),
                    LadderElement::new_coil(501, "M200", "M200", CoilMode::Normal),
                ],
            ),
            Rung::with_elements(
                1,
                vec![
                    LadderElement::new_contact(502, "X2", "FALL", ContactMode::FallingEdge),
                    LadderElement::new_coil(503, "M201", "M201", CoilMode::Normal),
                ],
            ),
        ];
        sim.set_var_value("X2", false);
        sim.step(&mut edge_prog, 10);
        assert!(!sim.get_var_value("M200"));
        assert!(!sim.get_var_value("M201"));
        sim.set_var_value("X2", true);
        sim.step(&mut edge_prog, 10);
        assert!(sim.get_var_value("M200")); // rising edge fires for 1 scan
        assert!(!sim.get_var_value("M201"));
        sim.step(&mut edge_prog, 10);
        assert!(!sim.get_var_value("M200")); // off on subsequent scan
        assert!(!sim.get_var_value("M201"));
        sim.set_var_value("X2", false);
        sim.step(&mut edge_prog, 10);
        assert!(!sim.get_var_value("M200"));
        assert!(sim.get_var_value("M201")); // falling edge fires for 1 scan
        sim.step(&mut edge_prog, 10);
        assert!(!sim.get_var_value("M201"));

        // 66-67. Pulse Outputs (PLS / PLF)
        let mut pls_prog = LadderProgram::new_empty();
        pls_prog.rungs = vec![
            Rung::with_elements(
                0,
                vec![
                    LadderElement::new_contact(510, "X3", "X3", ContactMode::NormallyOpen),
                    make_fx_elem(511, FxFuncOp::Pls, &["M210"]),
                ],
            ),
            Rung::with_elements(
                1,
                vec![
                    LadderElement::new_contact(512, "X3", "X3", ContactMode::NormallyOpen),
                    make_fx_elem(513, FxFuncOp::Plf, &["M211"]),
                ],
            ),
        ];
        sim.set_var_value("X3", false);
        sim.step(&mut pls_prog, 10);
        assert!(!sim.get_var_value("M210"));
        assert!(!sim.get_var_value("M211"));
        sim.set_var_value("X3", true);
        sim.step(&mut pls_prog, 10);
        assert!(sim.get_var_value("M210"));
        assert!(!sim.get_var_value("M211"));
        sim.step(&mut pls_prog, 10);
        assert!(!sim.get_var_value("M210"));
        sim.set_var_value("X3", false);
        sim.step(&mut pls_prog, 10);
        assert!(sim.get_var_value("M211"));
        sim.step(&mut pls_prog, 10);
        assert!(!sim.get_var_value("M211"));

        // 68-73. Inline Compare (LD= / LD> / LD< / LD<> / LD<= / LD>=)
        sim.write_word("D530", 10);
        let mut cmp_prog = LadderProgram::new_empty();
        cmp_prog.rungs = vec![
            Rung::with_elements(
                0,
                vec![
                    make_fx_elem(520, FxFuncOp::CmpEq, &["D530", "K10"]),
                    LadderElement::new_coil(521, "M220", "EQ", CoilMode::Normal),
                ],
            ),
            Rung::with_elements(
                1,
                vec![
                    make_fx_elem(522, FxFuncOp::CmpGt, &["D530", "K5"]),
                    LadderElement::new_coil(523, "M221", "GT", CoilMode::Normal),
                ],
            ),
            Rung::with_elements(
                2,
                vec![
                    make_fx_elem(524, FxFuncOp::CmpLt, &["D530", "K5"]),
                    LadderElement::new_coil(525, "M222", "LT", CoilMode::Normal),
                ],
            ),
        ];
        sim.step(&mut cmp_prog, 10);
        assert!(sim.get_var_value("M220"));
        assert!(sim.get_var_value("M221"));
        assert!(!sim.get_var_value("M222"));

        // 74-77. Master Control & Step Ladder (MC / MCR / STL / RET)
        run_once(&mut sim, FxFuncOp::Mc, &["K0", "M230"]);
        assert!(sim.get_var_value("M230"));
        run_once(&mut sim, FxFuncOp::Mcr, &["K0"]);
        run_once(&mut sim, FxFuncOp::Stl, &["M231"]);
        run_once(&mut sim, FxFuncOp::Ret, &[]);
    }
}

#[cfg(test)]
mod cpu_temp_tests {
    use super::PlcSimulator;

    #[test]
    fn cpu_temp_conversion_is_overflow_safe() {
        // Full-scale / out-of-range inputs must not panic (previously `raw as u32 * 3_300_000` overflowed)
        for raw in [i32::MIN, -1, 0, 1750, 4095, 4096, i32::MAX] {
            let _ = PlcSimulator::cpu_temp_c01_from_raw(raw, false);
            let _ = PlcSimulator::cpu_temp_c01_from_raw(raw, true);
        }
        // STM32F1: Vsense = 1.43 V (raw ≈ 1775) -> 25.0 °C
        assert!((PlcSimulator::cpu_temp_c01_from_raw(1775, true) - 250).abs() <= 2);
        // RP2040: Vbe = 0.706 V (raw ≈ 876) -> 27.0 °C
        assert!((PlcSimulator::cpu_temp_c01_from_raw(876, false) - 270).abs() <= 2);
    }

    #[test]
    fn test_online_timer_hybrid_progress_estimation() {
        use crate::ladder::{ContactMode, LadderElement, LadderProgram, Rung};

        let mut sim = PlcSimulator::new();
        sim.online_mode = true;
        sim.remote_running = true;

        let mut prog = LadderProgram::new_empty();
        prog.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "Start", ContactMode::NormallyOpen),
                LadderElement::new_ton(2, "T0", "Delay", 3000),
            ],
        )];

        // 1. Hardware reports cv = 0, done = false while energized and running
        sim.set_var_value("X0", true);
        sim.timers.insert("T0".to_string(), (0, false));

        sim.evaluate_conduction_only_with_dt(&mut prog, 500);
        assert_eq!(prog.rungs[0].elements[1].current_accum, 500);
        assert!(!prog.rungs[0].elements[1].is_done);

        sim.evaluate_conduction_only_with_dt(&mut prog, 500);
        assert_eq!(prog.rungs[0].elements[1].current_accum, 1000);
        assert!(!prog.rungs[0].elements[1].is_done);

        // 2. Advancing past preset clamps at preset_value - 1 (2999) until hw_done arrives
        sim.evaluate_conduction_only_with_dt(&mut prog, 5000);
        assert_eq!(prog.rungs[0].elements[1].current_accum, 2999);
        assert!(!prog.rungs[0].elements[1].is_done);

        // 3. When hw_done = true arrives (even with hw_cv = 0), snaps to preset_value (3000)
        sim.timers.insert("T0".to_string(), (0, true));
        sim.evaluate_conduction_only_with_dt(&mut prog, 100);
        assert_eq!(prog.rungs[0].elements[1].current_accum, 3000);
        assert!(prog.rungs[0].elements[1].is_done);

        // 4. When power_in drops to false and hw_done = false, resets to 0
        sim.set_var_value("X0", false);
        sim.timers.insert("T0".to_string(), (0, false));
        sim.evaluate_conduction_only_with_dt(&mut prog, 100);
        assert_eq!(prog.rungs[0].elements[1].current_accum, 0);
        assert!(!prog.rungs[0].elements[1].is_done);

        // 5. When hardware reports exact cv = 1200, done = false, uses exact hardware value
        sim.set_var_value("X0", true);
        sim.timers.insert("T0".to_string(), (1200, false));
        sim.evaluate_conduction_only_with_dt(&mut prog, 250);
        assert_eq!(prog.rungs[0].elements[1].current_accum, 1200);
        assert!(!prog.rungs[0].elements[1].is_done);
    }
}

#[cfg(test)]
mod phase4_tests {
    use super::*;

    #[test]
    fn phase4_state_relays_stl_ret_simulation() {
        use crate::ladder::{FxFuncOp, FxFuncParams, Rung};

        let mut stl_s0 = LadderElement::new_fx_func(4, FxFuncOp::Stl);
        stl_s0.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Stl,
            args: ["S0".to_string(), String::new(), String::new(), String::new(), String::new()],
        });
        let ret_el = LadderElement::new_fx_func(7, FxFuncOp::Ret);

        let mut prog = LadderProgram::new_empty();
        prog.rungs = vec![
            // Rung 0: X0 -> SET S0
            Rung::with_elements(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "START", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "S0", "S0", CoilMode::SetLatch),
                ],
            ),
            // Rung 1: M8000 -> STL S0 -> OUT Y0
            Rung::with_elements(
                1,
                vec![
                    LadderElement::new_contact(3, "M8000", "RUN", ContactMode::NormallyOpen),
                    stl_s0,
                    LadderElement::new_coil(5, "Y0", "Y0", CoilMode::Normal),
                ],
            ),
            // Rung 2 (inside STL S0 block): M8000 -> OUT Y1
            Rung::with_elements(
                2,
                vec![
                    LadderElement::new_contact(6, "M8000", "RUN", ContactMode::NormallyOpen),
                    LadderElement::new_coil(8, "Y1", "Y1", CoilMode::Normal),
                ],
            ),
            // Rung 3: RET
            Rung::with_elements(3, vec![ret_el]),
            // Rung 4 (outside STL): X1 -> OUT Y2
            Rung::with_elements(
                4,
                vec![
                    LadderElement::new_contact(9, "X1", "X1", ContactMode::NormallyOpen),
                    LadderElement::new_coil(10, "Y2", "Y2", CoilMode::Normal),
                ],
            ),
        ];

        let mut sim = PlcSimulator::new();
        sim.set_var_value("X1", true);
        sim.step_scan(&mut prog, 10);
        // S0 is OFF -> Y0 and Y1 stay OFF, Y2 (after RET) is ON
        assert!(!sim.get_var_value("S0"));
        assert!(!sim.get_var_value("Y0"));
        assert!(!sim.get_var_value("Y1"));
        assert!(sim.get_var_value("Y2"));

        // Pulse X0 -> SET S0
        sim.set_var_value("X0", true);
        sim.step_scan(&mut prog, 10);
        assert!(sim.get_var_value("S0"));
        assert!(sim.get_var_value("Y0"));
        assert!(sim.get_var_value("Y1"));

        // Release X0 -> S0 stays latched, Y0 and Y1 remain ON
        sim.set_var_value("X0", false);
        sim.step_scan(&mut prog, 10);
        assert!(sim.get_var_value("S0"));
        assert!(sim.get_var_value("Y0"));
        assert!(sim.get_var_value("Y1"));
    }

    #[test]
    fn phase4_retentive_timer_t246_retains_and_clears_on_rst() {
        use crate::ladder::Rung;

        let mut prog = LadderProgram::new_empty();
        prog.rungs = vec![
            Rung::with_elements(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                    LadderElement::new_ton(2, "T246", "T246", 500),
                ],
            ),
            Rung::with_elements(
                1,
                vec![
                    LadderElement::new_contact(3, "T246", "T246", ContactMode::NormallyOpen),
                    LadderElement::new_coil(4, "Y0", "Y0", CoilMode::Normal),
                ],
            ),
            Rung::with_elements(
                2,
                vec![
                    LadderElement::new_contact(5, "X1", "RST", ContactMode::NormallyOpen),
                    LadderElement::new_coil(6, "T246", "T246", CoilMode::ResetUnlatch),
                ],
            ),
        ];

        let mut sim = PlcSimulator::new();
        // Accumulate 300 ms while X0 is ON
        sim.set_var_value("X0", true);
        sim.step_scan(&mut prog, 300);
        assert_eq!(sim.read_word("T246"), 300);
        assert!(!sim.get_var_value("T246"));

        // Drop X0 -> T246 must RETAIN 300 ms
        sim.set_var_value("X0", false);
        sim.step_scan(&mut prog, 200);
        assert_eq!(sim.read_word("T246"), 300);
        assert!(!sim.get_var_value("T246"));

        // Re-energize X0 for 200 ms -> reaches 500 ms -> Done!
        sim.set_var_value("X0", true);
        sim.step_scan(&mut prog, 200);
        assert_eq!(sim.read_word("T246"), 500);
        assert!(sim.get_var_value("T246"));
        assert!(sim.get_var_value("Y0"));

        // Drop X0 again -> Done bit and 500 ms are still retained
        sim.set_var_value("X0", false);
        sim.step_scan(&mut prog, 100);
        assert_eq!(sim.read_word("T246"), 500);
        assert!(sim.get_var_value("T246"));
        assert!(sim.get_var_value("Y0"));

        // Assert X1 -> RST T246 clears accumulated time and done bit
        sim.set_var_value("X1", true);
        sim.step_scan(&mut prog, 10);
        assert_eq!(sim.read_word("T246"), 0);
        assert!(!sim.get_var_value("T246"));
    }

    #[test]
    fn phase4_32bit_counter_c200_bidirectional_m8200() {
        use crate::ladder::Rung;

        let mut prog = LadderProgram::new_empty();
        prog.rungs = vec![Rung::with_elements(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "PULSE", ContactMode::NormallyOpen),
                LadderElement::new_ctu(2, "C200", "C200", 2),
            ],
        )];

        let mut sim = PlcSimulator::new();
        let pulse = |sim: &mut PlcSimulator, prog: &mut LadderProgram| {
            sim.set_var_value("X0", true);
            sim.step_scan(prog, 10);
            sim.set_var_value("X0", false);
            sim.step_scan(prog, 10);
        };

        // M8200 = false -> count UP
        sim.set_var_value("M8200", false);
        pulse(&mut sim, &mut prog);
        assert_eq!(sim.read_word("C200"), 1);
        assert!(!sim.get_var_value("C200"));

        pulse(&mut sim, &mut prog);
        assert_eq!(sim.read_word("C200"), 2);
        assert!(sim.get_var_value("C200"));

        // M8200 = true -> count DOWN
        sim.set_var_value("M8200", true);
        pulse(&mut sim, &mut prog);
        assert_eq!(sim.read_word("C200"), 1);
        assert!(!sim.get_var_value("C200"));

        pulse(&mut sim, &mut prog);
        assert_eq!(sim.read_word("C200"), 0);

        pulse(&mut sim, &mut prog);
        assert_eq!(sim.read_word("C200"), -1);
    }

    #[test]
    fn phase4_digit_specified_bit_devices_k4m0_and_k1y0() {
        use crate::ladder::{FxFuncOp, FxFuncParams, Rung};

        assert_eq!(parse_kn_bit_device("K4M0"), Some((4, 'M', 0)));
        assert_eq!(parse_kn_bit_device("K2X10"), Some((2, 'X', 8)));
        assert_eq!(parse_kn_bit_device("K1Y0"), Some((1, 'Y', 0)));
        assert_eq!(parse_kn_bit_device("K1S10"), Some((1, 'S', 10)));
        assert_eq!(parse_kn_bit_device("K5M0"), None);
        assert_eq!(parse_kn_bit_device("K4X8"), None);

        let mut mov_pack = LadderElement::new_fx_func(2, FxFuncOp::Mov);
        mov_pack.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Mov,
            args: [
                "K4M0".to_string(),
                "D0".to_string(),
                String::new(),
                String::new(),
                String::new(),
            ],
        });

        let mut mov_unpack = LadderElement::new_fx_func(4, FxFuncOp::Mov);
        mov_unpack.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Mov,
            args: [
                "K5".to_string(),
                "K1Y0".to_string(),
                String::new(),
                String::new(),
                String::new(),
            ],
        });

        let mut prog = LadderProgram::new_empty();
        prog.rungs = vec![
            Rung::with_elements(
                0,
                vec![
                    LadderElement::new_contact(1, "M8000", "RUN", ContactMode::NormallyOpen),
                    mov_pack,
                ],
            ),
            Rung::with_elements(
                1,
                vec![
                    LadderElement::new_contact(3, "M8000", "RUN", ContactMode::NormallyOpen),
                    mov_unpack,
                ],
            ),
        ];

        let mut sim = PlcSimulator::new();
        // Set M0=1, M2=1, M4=1 => 0b0001_0101 = 21
        sim.set_var_value("M0", true);
        sim.set_var_value("M2", true);
        sim.set_var_value("M4", true);

        sim.step_scan(&mut prog, 10);

        // MOV K4M0 D0 -> D0 == 21
        assert_eq!(sim.read_word("D0"), 21);

        // MOV K5 K1Y0 -> K5 = 0b0101 -> Y0=true, Y1=false, Y2=true, Y3=false
        assert!(sim.get_var_value("Y0"));
        assert!(!sim.get_var_value("Y1"));
        assert!(sim.get_var_value("Y2"));
        assert!(!sim.get_var_value("Y3"));
    }
}
