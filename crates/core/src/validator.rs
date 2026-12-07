use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::ladder::{CoilMode, FxSeries, LadderElement, LadderProgram, Rung, TypeTag};

/// Validation profile for the Ladder Diagram validator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ValidationPolicy {
    /// Project default policy (`STRICT_EDITOR` from docs/FX3U_Ladder_Rules_AI_v2.0.md).
    #[default]
    StrictEditor,
}

/// Severity level for a validation finding.
/// Ordered by severity rank: `Error > Warning > Unknown > Info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ValidationSeverity {
    Error,
    Warning,
    Info,
    Unknown,
}

impl ValidationSeverity {
    #[inline]
    pub fn rank(self) -> u8 {
        match self {
            ValidationSeverity::Info => 0,
            ValidationSeverity::Unknown => 1,
            ValidationSeverity::Warning => 2,
            ValidationSeverity::Error => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ValidationSeverity::Error => "ERROR",
            ValidationSeverity::Warning => "WARNING",
            ValidationSeverity::Unknown => "UNKNOWN",
            ValidationSeverity::Info => "INFO",
        }
    }
}

impl PartialOrd for ValidationSeverity {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ValidationSeverity {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank().cmp(&other.rank())
    }
}

/// A single structured validation finding referencing a rule ID (`R01`–`R20`, `L01`–`L09`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidationIssue {
    pub rule_id: &'static str,
    pub severity: ValidationSeverity,
    pub rung_idx: usize,
    pub element_ids: Vec<u64>,
    pub message: String,
    pub suggestion: String,
}

/// Returns `true` if `rule_id` is a structural/topology rule enforced transactionally by `R30`.
pub fn is_structural_topology_rule(rule_id: &str) -> bool {
    matches!(
        rule_id,
        "R01" | "R06" | "R08" | "R09" | "R10" | "R11" | "R12" | "R21" | "R25"
    )
}

/// Full program validation report returned by [`validate_program`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProgramValidationReport {
    pub policy: ValidationPolicy,
    pub issues: Vec<ValidationIssue>,
}

impl ProgramValidationReport {
    /// R20 Gate: Program can compile only when there are zero `Error` issues.
    pub fn can_compile(&self) -> bool {
        !self
            .issues
            .iter()
            .any(|i| i.severity == ValidationSeverity::Error)
    }

    /// Returns all structural/topology `Error` issues (used by `R30` transactional edits).
    pub fn structural_errors(&self) -> Vec<&ValidationIssue> {
        self.issues
            .iter()
            .filter(|i| {
                i.severity == ValidationSeverity::Error && is_structural_topology_rule(i.rule_id)
            })
            .collect()
    }

    pub fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Warning)
            .count()
    }

    pub fn issues_for_rung(&self, rung_idx: usize) -> Vec<&ValidationIssue> {
        self.issues
            .iter()
            .filter(|i| i.rung_idx == rung_idx)
            .collect()
    }

    pub fn issues_for_element(&self, elem_id: u64) -> Vec<&ValidationIssue> {
        self.issues
            .iter()
            .filter(|i| i.element_ids.contains(&elem_id))
            .collect()
    }

    pub fn highest_severity_for_rung(&self, rung_idx: usize) -> Option<ValidationSeverity> {
        self.issues
            .iter()
            .filter(|i| i.rung_idx == rung_idx)
            .map(|i| i.severity)
            .max()
    }

    pub fn highest_severity_for_element(&self, elem_id: u64) -> Option<ValidationSeverity> {
        self.issues
            .iter()
            .filter(|i| i.element_ids.contains(&elem_id))
            .map(|i| i.severity)
            .max()
    }

    pub fn first_error_rung(&self) -> Option<usize> {
        self.issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .map(|i| i.rung_idx)
            .min()
    }

    pub fn first_issue_rung(&self) -> Option<usize> {
        self.issues
            .iter()
            .filter(|i| i.severity >= ValidationSeverity::Warning)
            .map(|i| i.rung_idx)
            .min()
            .or_else(|| self.issues.iter().map(|i| i.rung_idx).min())
    }
}

fn is_terminal_output_element(el: &LadderElement) -> bool {
    el.is_right_aligned() || matches!(el.element_type, TypeTag::Ton)
}

fn last_meaningful_element(path: &[LadderElement]) -> Option<&LadderElement> {
    path.iter()
        .rev()
        .find(|e| !matches!(e.element_type, TypeTag::Comment | TypeTag::Wire))
}

fn element_contains_terminal_output(el: &LadderElement) -> bool {
    if is_terminal_output_element(el) {
        return true;
    }
    if el.element_type == TypeTag::Branch {
        return el
            .branch_paths
            .iter()
            .any(|path| path.iter().any(element_contains_terminal_output));
    }
    false
}

/// Returns `true` when `elem` is a `Branch` whose every path is non-empty and ends
/// in a terminal output (`is_right_aligned()`, Timer coil, or a nested parallel output branch).
pub fn is_parallel_output_branch(elem: &LadderElement) -> bool {
    if elem.element_type != TypeTag::Branch || elem.branch_paths.is_empty() {
        return false;
    }
    elem.branch_paths.iter().all(|path| {
        last_meaningful_element(path)
            .map(|last| is_terminal_output_element(last) || is_parallel_output_branch(last))
            .unwrap_or(false)
    })
}

/// Returns `true` if `elem` is a `Coil`, or a `Branch` that recursively contains any `Coil`.
pub fn branch_contains_any_coil(elem: &LadderElement) -> bool {
    if elem.element_type == TypeTag::Coil {
        return true;
    }
    if elem.element_type == TypeTag::Branch {
        return elem
            .branch_paths
            .iter()
            .any(|path| path.iter().any(branch_contains_any_coil));
    }
    false
}

fn is_normal_coil(el: &LadderElement) -> bool {
    el.element_type == TypeTag::Coil && el.coil_mode == CoilMode::Normal
}

fn branch_all_paths_end_in_normal_coil(elem: &LadderElement) -> bool {
    if elem.element_type != TypeTag::Branch || elem.branch_paths.is_empty() {
        return false;
    }
    elem.branch_paths.iter().all(|path| {
        path.last()
            .map(|last| is_normal_coil(last) || branch_all_paths_end_in_normal_coil(last))
            .unwrap_or(false)
    })
}

fn is_word_only_address(name: &str) -> bool {
    let s = name.trim().to_ascii_uppercase();
    if s.is_empty() || s.contains('.') {
        return false;
    }
    for prefix in ["%MW", "%MD", "%ML", "%IW", "%ID", "%QW", "%QD"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    for prefix in ["AI", "AO"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    for prefix in ['D', 'V'] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

fn is_digits_or_bit_suffix(rest: &str) -> bool {
    if rest.is_empty() {
        return false;
    }
    let mut parts = rest.split('.');
    let first = match parts.next() {
        Some(p) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => p,
        _ => return false,
    };
    let _ = first;
    match parts.next() {
        None => true,
        Some(second) => {
            if parts.next().is_some() {
                return false;
            }
            !second.is_empty()
                && (second.chars().all(|c| c.is_ascii_digit())
                    || matches!(second, "Q" | "DN" | "ET" | "CV" | "IN" | "QU" | "QD"))
        }
    }
}

fn is_physical_input_address(name: &str) -> bool {
    let raw = name.trim().to_ascii_uppercase();
    if raw.is_empty() {
        return false;
    }
    let canon = LadderProgram::canonical_address(&raw).to_ascii_uppercase();
    for s in [&raw, &canon] {
        for prefix in ["%IX", "%IW", "%ID", "%IB", "AI"] {
            if let Some(rest) = s.strip_prefix(prefix) {
                if is_digits_or_bit_suffix(rest) {
                    return true;
                }
            }
        }
        for prefix in ['X', 'I'] {
            if let Some(rest) = s.strip_prefix(prefix) {
                if is_digits_or_bit_suffix(rest) {
                    return true;
                }
            }
        }
    }
    false
}

fn is_physical_output_address(canon: &str) -> bool {
    let s = canon.trim().to_ascii_uppercase();
    if s.is_empty() {
        return false;
    }
    for prefix in ["%QX", "%QW", "%QD", "%QB", "AO"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if is_digits_or_bit_suffix(rest) {
                return true;
            }
        }
    }
    for prefix in ['Y', 'Q'] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if is_digits_or_bit_suffix(rest) {
                return true;
            }
        }
    }
    false
}

/// R26: Check whether a tag/address refers to a read-only FX3U system special relay.
fn is_readonly_special_relay(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_uppercase().as_str(),
        "M8000"
            | "M8001"
            | "M8002"
            | "M8011"
            | "M8012"
            | "M8013"
            | "M8014"
            | "M8020"
            | "M8021"
            | "%SM0"
            | "%SM1"
            | "%SM2"
            | "%SM10"
            | "%SM11"
            | "%SM12"
            | "%SM13"
            | "%SM20"
            | "%SM21"
    )
}

/// R27: Validate Mitsubishi FX1N / FX3U device address ranges on direct `<prefix><digits>` addresses:
/// - `X<n>`: octal `0..=series.max_x_index()` (no `8`/`9`)
/// - `Y<n>`: octal `0..=series.max_y_index()` (no `8`/`9`)
/// - `M<n>`: `0..=series.max_m_index()` or `8000..=8255`
/// - `S<n>`: `0..=series.max_s_index()`
/// - `T<n>`: `0..=series.max_t_index()`
/// - `C<n>`: `0..=series.max_c_index()`
/// - `D<n>`: `0..=series.max_d_index()` or `8000..=8255`
/// - `P<n>`: `0..=series.max_p_index()`
/// Legacy `%IX`/`%QX` aliases and symbolic tag names (e.g. `X_START`) are skipped.
fn validate_fx_device_range(raw: &str, series: FxSeries) -> Option<(String, String)> {
    let s = raw.trim().to_ascii_uppercase();
    let mut chars = s.chars();
    let prefix = chars.next()?;
    let rest = chars.as_str();
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let sn = series.short_name();
    match prefix {
        'X' => {
            let max_x = u32::from(series.max_x_index());
            let has_non_octal = rest.chars().any(|c| c == '8' || c == '9');
            let octal_val = u32::from_str_radix(rest, 8).ok();
            if has_non_octal || octal_val.map_or(true, |v| v > max_x) {
                return Some((
                    format!(
                        "Invalid {} octal input address '{}': out of range or contains non-octal digit (8/9)",
                        sn,
                        raw.trim()
                    ),
                    format!(
                        "Use valid {} octal input addresses: X0..X{:o}",
                        sn,
                        series.max_x_index()
                    ),
                ));
            }
        }
        'Y' => {
            let max_y = u32::from(series.max_y_index());
            let has_non_octal = rest.chars().any(|c| c == '8' || c == '9');
            let octal_val = u32::from_str_radix(rest, 8).ok();
            if has_non_octal || octal_val.map_or(true, |v| v > max_y) {
                return Some((
                    format!(
                        "Invalid {} octal output address '{}': out of range or contains non-octal digit (8/9)",
                        sn,
                        raw.trim()
                    ),
                    format!(
                        "Use valid {} octal output addresses: Y0..Y{:o}",
                        sn,
                        series.max_y_index()
                    ),
                ));
            }
        }
        'M' => {
            let max_m = u32::from(series.max_m_index());
            let val = rest.parse::<u32>().ok();
            if val.map_or(true, |v| !(v <= max_m || (8000..=8255).contains(&v))) {
                return Some((
                    format!(
                        "Invalid {} relay address '{}': out of supported range",
                        sn,
                        raw.trim()
                    ),
                    format!(
                        "Use valid {} relay addresses: M0..M{} or special relays M8000..M8255",
                        sn,
                        series.max_m_index()
                    ),
                ));
            }
        }
        'T' => {
            let max_t = u32::from(series.max_t_index());
            let val = rest.parse::<u32>().ok();
            if val.map_or(true, |v| v > max_t) {
                return Some((
                    format!(
                        "Invalid {} timer address '{}': out of supported range",
                        sn,
                        raw.trim()
                    ),
                    format!("Use valid {} timer addresses: T0..T{}", sn, series.max_t_index()),
                ));
            }
        }
        'C' => {
            let max_c = u32::from(series.max_c_index());
            let val = rest.parse::<u32>().ok();
            if val.map_or(true, |v| v > max_c) {
                return Some((
                    format!(
                        "Invalid {} counter address '{}': out of supported range",
                        sn,
                        raw.trim()
                    ),
                    format!(
                        "Use valid {} counter addresses: C0..C{}",
                        sn,
                        series.max_c_index()
                    ),
                ));
            }
        }
        'S' => {
            let max_s = u32::from(series.max_s_index());
            let val = rest.parse::<u32>().ok();
            if val.map_or(true, |v| v > max_s) {
                return Some((
                    format!(
                        "Invalid {} state relay address '{}': out of supported range",
                        sn,
                        raw.trim()
                    ),
                    format!(
                        "Use valid {} state relay addresses: S0..S{}",
                        sn,
                        series.max_s_index()
                    ),
                ));
            }
        }
        'D' => {
            let max_d = u32::from(series.max_d_index());
            let max_sd = u32::from(series.max_special_d_index());
            let val = rest.parse::<u32>().ok();
            if val.map_or(true, |v| !(v <= max_d || (8000..=max_sd).contains(&v))) {
                return Some((
                    format!(
                        "Invalid {} data register address '{}': out of supported range",
                        sn,
                        raw.trim()
                    ),
                    format!(
                        "Use valid {} data registers: D0..D{} or special registers D8000..D{}",
                        sn,
                        series.max_d_index(),
                        series.max_special_d_index()
                    ),
                ));
            }
        }
        'P' => {
            let max_p = u32::from(series.max_p_index());
            let val = rest.parse::<u32>().ok();
            if val.map_or(true, |v| v > max_p) {
                return Some((
                    format!(
                        "Invalid {} pointer address '{}': out of supported range",
                        sn,
                        raw.trim()
                    ),
                    format!(
                        "Use valid {} pointer addresses: P0..P{}",
                        sn,
                        series.max_p_index()
                    ),
                ));
            }
        }
        _ => {}
    }
    None
}

fn is_reserved_iec_keyword(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_uppercase().as_str(),
        "LD" | "LDN"
            | "AND"
            | "ANDN"
            | "OR"
            | "ORN"
            | "XOR"
            | "XORN"
            | "NOT"
            | "ST"
            | "STN"
            | "S"
            | "R"
            | "CAL"
            | "CALC"
            | "CALCN"
            | "RET"
            | "RETC"
            | "RETCN"
            | "JMP"
            | "JMPC"
            | "JMPCN"
            | "VAR"
            | "END_VAR"
            | "PROGRAM"
            | "END_PROGRAM"
            | "FUNCTION"
            | "END_FUNCTION"
            | "FUNCTION_BLOCK"
            | "END_FUNCTION_BLOCK"
            | "BOOL"
            | "INT"
            | "DINT"
            | "REAL"
            | "TIME"
            | "STRING"
            | "TRUE"
            | "FALSE"
            | "IF"
            | "THEN"
            | "ELSE"
            | "END_IF"
            | "FOR"
            | "WHILE"
            | "CASE"
    )
}

fn is_direct_plc_address(name: &str) -> bool {
    let s = name.trim().to_ascii_uppercase();
    if s.is_empty() {
        return false;
    }
    if matches!(
        s.as_str(),
        "ALWAYS_ON" | "ALWAYS_OFF" | "FIRST_SCAN" | "CLK_1S" | "CLK_100MS"
    ) {
        return true;
    }
    for prefix in [
        "%IX", "%QX", "%MX", "%MW", "%MD", "%ML", "%IW", "%ID", "%QW", "%QD", "%IB", "%QB", "%MB",
        "%SM", "%SD", "CTUD", "RTRIG", "FTRIG", "TON", "TOF", "CTU", "CTD", "TP", "SR", "RS", "SM",
        "SD", "AI", "AO", "MB",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if is_digits_or_bit_suffix(rest) {
                return true;
            }
        }
    }
    for prefix in ['X', 'Y', 'M', 'R', 'T', 'C', 'D', 'V', 'I', 'Q', 'S', 'U'] {
        if let Some(rest) = s.strip_prefix(prefix) {
            if is_digits_or_bit_suffix(rest) {
                return true;
            }
        }
    }
    false
}

fn is_symbol_declared(program: &LadderProgram, name: &str) -> bool {
    let n = name.trim();
    if program
        .symbols
        .records
        .iter()
        .any(|r| r.symbol.eq_ignore_ascii_case(n) || r.address.eq_ignore_ascii_case(n))
    {
        return true;
    }
    program.io_mappings.iter().any(|io| {
        io.symbol.eq_ignore_ascii_case(n)
            || io.plc_address.eq_ignore_ascii_case(n)
            || io.iec_address.eq_ignore_ascii_case(n)
    })
}

fn count_rung_elements(elements: &[LadderElement]) -> usize {
    let mut total = 0;
    for el in elements {
        if el.element_type == TypeTag::Branch {
            for path in &el.branch_paths {
                total += count_rung_elements(path);
            }
        } else {
            total += 1;
        }
    }
    total
}

fn path_is_pure_wire(path: &[LadderElement]) -> bool {
    !path.is_empty() && path.iter().all(|e| e.element_type == TypeTag::Wire)
}

fn path_has_condition_logic(path: &[LadderElement]) -> bool {
    path.iter().any(|e| match e.element_type {
        TypeTag::Contact => true,
        TypeTag::Branch => e.branch_paths.iter().any(|p| path_has_condition_logic(p)),
        _ => false,
    })
}

struct CoilRegistry {
    normal: HashMap<String, Vec<(usize, u64)>>,
    set_latch: HashMap<String, Vec<(usize, u64)>>,
    reset_unlatch: HashMap<String, Vec<(usize, u64)>>,
}

impl CoilRegistry {
    fn new() -> Self {
        Self {
            normal: HashMap::new(),
            set_latch: HashMap::new(),
            reset_unlatch: HashMap::new(),
        }
    }

    fn record(&mut self, rung_idx: usize, el: &LadderElement) {
        if el.element_type != TypeTag::Coil {
            return;
        }
        let raw = el.name.trim();
        if raw.is_empty() {
            return;
        }
        let canon = LadderProgram::canonical_address(raw).to_ascii_uppercase();
        match el.coil_mode {
            CoilMode::Normal => {
                self.normal.entry(canon).or_default().push((rung_idx, el.id));
            }
            CoilMode::SetLatch => {
                self.set_latch
                    .entry(canon)
                    .or_default()
                    .push((rung_idx, el.id));
            }
            CoilMode::ResetUnlatch => {
                self.reset_unlatch
                    .entry(canon)
                    .or_default()
                    .push((rung_idx, el.id));
            }
        }
    }
}

fn validate_element_semantics(
    program: &LadderProgram,
    rung_idx: usize,
    el: &LadderElement,
    issues: &mut Vec<ValidationIssue>,
) {
    let series = program.fx_series();
    let sn = series.short_name();

    // R31: Symbol resolution & reserved IEC keyword checks on variable-referencing elements
    if matches!(
        el.element_type,
        TypeTag::Contact | TypeTag::Coil | TypeTag::Ton | TypeTag::Ctu
    ) {
        let n = el.name.trim();
        if !n.is_empty() {
            if is_reserved_iec_keyword(n) {
                issues.push(ValidationIssue {
                    rule_id: "R31",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!("Tag '{}' uses a reserved IEC 61131-3 keyword", n),
                    suggestion: "Rename the tag to a non-reserved identifier or valid PLC address".to_string(),
                });
            } else if !is_direct_plc_address(n) && !is_symbol_declared(program, n) {
                issues.push(ValidationIssue {
                    rule_id: "R31",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!(
                        "Undefined symbol '{}': not declared in Symbol Table or I/O Mapping",
                        n
                    ),
                    suggestion: format!(
                        "Declare the symbol in the Global Symbol Table / I/O Mapping or use a direct {} address (e.g. X0..X{:o}, Y0..Y{:o}, M0..M{}, M8013, T0, C0)",
                        sn,
                        series.max_x_index(),
                        series.max_y_index(),
                        series.max_m_index()
                    ),
                });
            }
        }
    }

    match el.element_type {
        TypeTag::Contact | TypeTag::Coil => {
            if el.name.trim().is_empty() {
                issues.push(ValidationIssue {
                    rule_id: "R16",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: "Missing tag/address on Contact/Coil".to_string(),
                    suggestion: format!(
                        "Assign a valid BOOL tag or {} bit address (e.g. X0..X{:o}, Y0..Y{:o}, M0..M{}, M8013, T0, C0)",
                        sn,
                        series.max_x_index(),
                        series.max_y_index(),
                        series.max_m_index()
                    ),
                });
            } else {
                // R27: FX1N / FX3U device range check (X/Y octal, M/S/T/C/D/P ranges)
                if let Some((msg, suggestion)) = validate_fx_device_range(&el.name, series) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: msg,
                        suggestion,
                    });
                }
                // R26: Write permission check on Coils (physical inputs & read-only special relays)
                if el.element_type == TypeTag::Coil {
                    if is_physical_input_address(&el.name) {
                        issues.push(ValidationIssue {
                            rule_id: "R26",
                            severity: ValidationSeverity::Error,
                            rung_idx,
                            element_ids: vec![el.id],
                            message: format!(
                                "Cannot write to read-only physical input '{}'",
                                el.name.trim()
                            ),
                            suggestion: format!(
                                "Use a physical output (Y0..Y{:o}) or auxiliary relay (M0..M{})",
                                series.max_y_index(),
                                series.max_m_index()
                            ),
                        });
                    } else if is_readonly_special_relay(&el.name) {
                        issues.push(ValidationIssue {
                            rule_id: "R26",
                            severity: ValidationSeverity::Error,
                            rung_idx,
                            element_ids: vec![el.id],
                            message: format!(
                                "Cannot write to read-only {} special relay '{}'",
                                sn,
                                el.name.trim()
                            ),
                            suggestion: format!(
                                "Special relays (M8000, M8011–M8014, etc.) are system-driven; use an output (Y0..Y{:o}) or auxiliary relay (M0..M{})",
                                series.max_y_index(),
                                series.max_m_index()
                            ),
                        });
                    }
                }
                if is_word_only_address(&el.name) {
                    issues.push(ValidationIssue {
                        rule_id: "R16",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "Contact/Coil '{}' requires a BOOL tag/address, not a word register",
                            el.name.trim()
                        ),
                        suggestion: format!(
                            "Use an {} bit address (e.g. X0..X{:o}, Y0..Y{:o}, M0..M{}, M8013, T0, C0) or bit-indexed register (e.g. D0.0)",
                            sn,
                            series.max_x_index(),
                            series.max_y_index(),
                            series.max_m_index()
                        ),
                    });
                }
            }
        }
        TypeTag::Ton => {
            if el.name.trim().is_empty() {
                issues.push(ValidationIssue {
                    rule_id: "R17",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: "Timer block missing required name".to_string(),
                    suggestion: format!(
                        "Provide a valid {} timer address (T0..T{})",
                        sn,
                        series.max_t_index()
                    ),
                });
            } else if let Some((msg, suggestion)) = validate_fx_device_range(&el.name, series) {
                issues.push(ValidationIssue {
                    rule_id: "R27",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: msg,
                    suggestion,
                });
            }
            let timer_num = el
                .name
                .trim()
                .to_ascii_uppercase()
                .strip_prefix('T')
                .and_then(|r| r.parse::<u32>().ok());
            let tick_ms: i32 = if timer_num.is_some_and(|n| (200..=245).contains(&n)) {
                10
            } else {
                100
            };
            let max_preset = 32_767 * tick_ms;
            if el.preset_value <= 0 || el.preset_value > max_preset {
                issues.push(ValidationIssue {
                    rule_id: "R32",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!(
                        "{} Timer '{}' preset ({} ms) must be in 1..={} ms (K1..K32767)",
                        sn,
                        el.name.trim(),
                        el.preset_value,
                        max_preset
                    ),
                    suggestion: format!(
                        "Set timer preset to a multiple of {} ms between {} and {} ms (K1..K32767)",
                        tick_ms, tick_ms, max_preset
                    ),
                });
            } else if el.preset_value % tick_ms != 0 {
                issues.push(ValidationIssue {
                    rule_id: "R32",
                    severity: ValidationSeverity::Warning,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!(
                        "{} Timer '{}' preset ({} ms) is not a multiple of {} ms; timer uses {} ms K-tick resolution",
                        sn,
                        el.name.trim(),
                        el.preset_value,
                        tick_ms,
                        tick_ms
                    ),
                    suggestion: format!(
                        "Round timer preset to a multiple of {} ms",
                        tick_ms
                    ),
                });
            }
        }
        TypeTag::Ctu => {
            if el.name.trim().is_empty() {
                issues.push(ValidationIssue {
                    rule_id: "R17",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: "Counter block missing required name".to_string(),
                    suggestion: format!(
                        "Provide a valid {} counter address (C0..C{})",
                        sn,
                        series.max_c_index()
                    ),
                });
            } else if let Some((msg, suggestion)) = validate_fx_device_range(&el.name, series) {
                issues.push(ValidationIssue {
                    rule_id: "R27",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: msg,
                    suggestion,
                });
            }
            if !(1..=32767).contains(&el.preset_value) {
                issues.push(ValidationIssue {
                    rule_id: "R32",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!(
                        "{} Counter '{}' preset ({}) must be in 1..=32767 (K1..K32767)",
                        sn,
                        el.name.trim(),
                        el.preset_value
                    ),
                    suggestion: "Set counter preset to a value between 1 and 32767 (K1..K32767)".to_string(),
                });
            }
        }
        TypeTag::FxFunc => {
            validate_fx_func_element(series, rung_idx, el, issues);
        }
        _ => {}
    }
}

fn parse_fx_func_const(raw: &str) -> Option<i32> {
    let u = raw.trim().to_ascii_uppercase();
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
    crate::ladder::parse_int_literal(raw).map(|v| v as i32)
}

fn parse_fx_func_device(raw: &str) -> Option<(char, u32)> {
    let u = raw.trim().to_ascii_uppercase();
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
            u32::from_str_radix(rest, 8).ok().map(|v| (pfx, v))
        }
        'D' | 'M' | 'T' | 'C' | 'P' | 'S' => rest.parse::<u32>().ok().map(|v| (pfx, v)),
        _ => None,
    }
}

fn validate_fx_func_device_range(raw: &str, series: FxSeries) -> Option<String> {
    let u = raw.trim().to_ascii_uppercase();
    let sn = series.short_name();
    // Accept valid digit-specified bit devices (K1..K4 + X/Y/M/S), reject invalid K-prefixed bit devices
    if let Some(after_k) = u.strip_prefix('K') {
        if after_k.chars().any(|c| c.is_ascii_alphabetic()) {
            if let Some((_, pfx, start)) = crate::simulation::parse_kn_bit_device(&u) {
                let in_range = match pfx {
                    'X' => start <= usize::from(series.max_x_index()),
                    'Y' => start <= usize::from(series.max_y_index()),
                    'M' => start <= usize::from(series.max_m_index()) || (8000..=8255).contains(&start),
                    'S' => start <= usize::from(series.max_s_index()),
                    _ => false,
                };
                if in_range {
                    return None;
                }
            }
            return Some(format!(
                "Invalid {} digit-specified bit device '{}': use K1..K4 with X0..X{:o}, Y0..Y{:o}, M0..M{}, or S0..S{}",
                sn,
                raw.trim(),
                series.max_x_index(),
                series.max_y_index(),
                series.max_m_index(),
                series.max_s_index()
            ));
        }
    }
    let mut chars = u.chars();
    let pfx = chars.next()?;
    let rest = chars.as_str();
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match pfx {
        'X' => {
            let max_x = u32::from(series.max_x_index());
            if rest.chars().any(|c| c == '8' || c == '9')
                || u32::from_str_radix(rest, 8).map_or(true, |v| v > max_x)
            {
                return Some(format!(
                    "Invalid {} octal input '{}': use X0..X{:o}",
                    sn,
                    raw.trim(),
                    series.max_x_index()
                ));
            }
        }
        'Y' => {
            let max_y = u32::from(series.max_y_index());
            if rest.chars().any(|c| c == '8' || c == '9')
                || u32::from_str_radix(rest, 8).map_or(true, |v| v > max_y)
            {
                return Some(format!(
                    "Invalid {} octal output '{}': use Y0..Y{:o}",
                    sn,
                    raw.trim(),
                    series.max_y_index()
                ));
            }
        }
        'M' => {
            let max_m = u32::from(series.max_m_index());
            if rest
                .parse::<u32>()
                .map_or(true, |v| !(v <= max_m || (8000..=8255).contains(&v)))
            {
                return Some(format!(
                    "Invalid {} relay '{}': use M0..M{} or M8000..M8255",
                    sn,
                    raw.trim(),
                    series.max_m_index()
                ));
            }
        }
        'S' => {
            let max_s = u32::from(series.max_s_index());
            if rest.parse::<u32>().map_or(true, |v| v > max_s) {
                return Some(format!(
                    "Invalid {} state relay '{}': use S0..S{}",
                    sn,
                    raw.trim(),
                    series.max_s_index()
                ));
            }
        }
        'T' => {
            let max_t = u32::from(series.max_t_index());
            if rest.parse::<u32>().map_or(true, |v| v > max_t) {
                return Some(format!(
                    "Invalid {} timer '{}': use T0..T{}",
                    sn,
                    raw.trim(),
                    series.max_t_index()
                ));
            }
        }
        'C' => {
            let max_c = u32::from(series.max_c_index());
            if rest.parse::<u32>().map_or(true, |v| v > max_c) {
                return Some(format!(
                    "Invalid {} counter '{}': use C0..C{}",
                    sn,
                    raw.trim(),
                    series.max_c_index()
                ));
            }
        }
        'D' => {
            let max_d = u32::from(series.max_d_index());
            let max_sd = u32::from(series.max_special_d_index());
            if rest
                .parse::<u32>()
                .map_or(true, |v| !(v <= max_d || (8000..=max_sd).contains(&v)))
            {
                return Some(format!(
                    "Invalid {} data register '{}': use D0..D{} or D8000..D{}",
                    sn,
                    raw.trim(),
                    series.max_d_index(),
                    series.max_special_d_index()
                ));
            }
        }
        'P' => {
            let max_p = u32::from(series.max_p_index());
            if rest.parse::<u32>().map_or(true, |v| v > max_p) {
                return Some(format!(
                    "Invalid {} pointer '{}': use P0..P{}",
                    sn,
                    raw.trim(),
                    series.max_p_index()
                ));
            }
        }
        _ => {}
    }
    None
}

fn validate_fx_func_element(
    series: FxSeries,
    rung_idx: usize,
    el: &LadderElement,
    issues: &mut Vec<ValidationIssue>,
) {
    use crate::ladder::FxFuncOp;

    let sn = series.short_name();
    let Some(ref fx) = el.fx_func else {
        issues.push(ValidationIssue {
            rule_id: "R27",
            severity: ValidationSeverity::Error,
            rung_idx,
            element_ids: vec![el.id],
            message: format!("{} Applied Instruction is missing operand parameters", sn),
            suggestion: format!("Re-insert or configure the {} instruction operands", sn),
        });
        return;
    };

    // R28: Target PLC series instruction support check
    if !series.supports_fx_func(fx.op) {
        let suggestion = if fx.op == FxFuncOp::Adprw {
            "Switch Target PLC to FX3U, or use FROM/TO (FNC 78/79) with D8130=K1 on FX1N"
        } else {
            "Switch Target PLC to Mitsubishi FX3U"
        };
        issues.push(ValidationIssue {
            rule_id: "R28",
            severity: ValidationSeverity::Error,
            rung_idx,
            element_ids: vec![el.id],
            message: format!(
                "{} is only supported on Mitsubishi FX3U (active target is {})",
                fx.op.mnemonic(),
                sn
            ),
            suggestion: suggestion.to_string(),
        });
    }

    let dest_indices: &[usize] = match fx.op {
        FxFuncOp::Mov
        | FxFuncOp::Dmov
        | FxFuncOp::Movp
        | FxFuncOp::Bmov
        | FxFuncOp::Fmov
        | FxFuncOp::Bcd
        | FxFuncOp::Bin
        | FxFuncOp::Sfwr
        | FxFuncOp::Sftr
        | FxFuncOp::Sftl
        | FxFuncOp::Deco
        | FxFuncOp::Enco
        | FxFuncOp::Mc => &[1],
        FxFuncOp::Sfrd | FxFuncOp::Xch | FxFuncOp::Zrst => &[0, 1],
        FxFuncOp::Cmp
        | FxFuncOp::Dcmp
        | FxFuncOp::Add
        | FxFuncOp::Sub
        | FxFuncOp::Mul
        | FxFuncOp::Div
        | FxFuncOp::Dadd
        | FxFuncOp::Dsub
        | FxFuncOp::Dmul
        | FxFuncOp::Ddiv
        | FxFuncOp::Wand
        | FxFuncOp::Wor
        | FxFuncOp::Wxor
        | FxFuncOp::Plsy
        | FxFuncOp::Pwm
        | FxFuncOp::From
        | FxFuncOp::Rs
        | FxFuncOp::Ivck
        | FxFuncOp::Ivrd => &[2],
        FxFuncOp::Drvi | FxFuncOp::Drva => &[2, 3],
        FxFuncOp::To
        | FxFuncOp::Cj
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
        | FxFuncOp::Twr
        | FxFuncOp::Ivdr
        | FxFuncOp::Ivwr => &[],
        FxFuncOp::Zcp | FxFuncOp::Plsr | FxFuncOp::Zrn => &[3],
        FxFuncOp::Adprw => &[4],
        FxFuncOp::Inc
        | FxFuncOp::Dec
        | FxFuncOp::Incp
        | FxFuncOp::Decp
        | FxFuncOp::Dinc
        | FxFuncOp::Ddec
        | FxFuncOp::Neg
        | FxFuncOp::Swap
        | FxFuncOp::Alt
        | FxFuncOp::Altp
        | FxFuncOp::Pls
        | FxFuncOp::Plf
        | FxFuncOp::Rol
        | FxFuncOp::Ror
        | FxFuncOp::Trd => &[0],
    };

    let labels = fx.op.operand_labels();
    for (idx, arg) in fx.active_args().iter().enumerate() {
        let trimmed = arg.trim();
        let lbl = labels.get(idx).copied().unwrap_or("Operand");
        if trimmed.is_empty() {
            issues.push(ValidationIssue {
                rule_id: "R27",
                severity: ValidationSeverity::Error,
                rung_idx,
                element_ids: vec![el.id],
                message: format!("{} missing required operand {}", fx.op.mnemonic(), lbl),
                suggestion: format!("Provide a valid {} operand for {}", sn, lbl),
            });
            continue;
        }

        let is_const = parse_fx_func_const(trimmed).is_some();
        let is_dest = dest_indices.contains(&idx);

        if is_dest {
            if is_const {
                issues.push(ValidationIssue {
                    rule_id: "R27",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!(
                        "{} destination {} ('{}') cannot be a constant",
                        fx.op.mnemonic(),
                        lbl,
                        trimmed
                    ),
                    suggestion: format!(
                        "Use a writable {} device (e.g. D0..D{}, M0..M{}, Y0..Y{:o})",
                        sn,
                        series.max_d_index(),
                        series.max_m_index(),
                        series.max_y_index()
                    ),
                });
                continue;
            }
            let is_kn_input = matches!(
                crate::simulation::parse_kn_bit_device(trimmed),
                Some((_, 'X', _))
            );
            if is_physical_input_address(trimmed) || is_readonly_special_relay(trimmed) || is_kn_input {
                issues.push(ValidationIssue {
                    rule_id: "R26",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!(
                        "{} cannot write to read-only device '{}'",
                        fx.op.mnemonic(),
                        trimmed
                    ),
                    suggestion: format!(
                        "Use a writable {} destination (D0..D{}, M0..M{}, Y0..Y{:o})",
                        sn,
                        series.max_d_index(),
                        series.max_m_index(),
                        series.max_y_index()
                    ),
                });
                continue;
            }
            if let Some(('D', n)) = parse_fx_func_device(trimmed) {
                fn is_writable_fx_special_d(n: u32, series: FxSeries) -> bool {
                    (8120..=8130).contains(&n)
                        || (series == FxSeries::Fx3u && (8400..=8439).contains(&n))
                }
                if n >= 8000 && !is_writable_fx_special_d(n, series) {
                    let comm_hint = if series == FxSeries::Fx3u {
                        "D8120..D8130, D8400..D8439"
                    } else {
                        "D8120..D8130"
                    };
                    issues.push(ValidationIssue {
                        rule_id: "R26",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} cannot write to special register '{}'",
                            fx.op.mnemonic(),
                            trimmed
                        ),
                        suggestion: format!(
                            "Use writable data registers D0..D{} or comm registers {}",
                            series.max_d_index(),
                            comm_hint
                        ),
                    });
                    continue;
                }
            }
        }

        if !is_const {
            if let Some(msg) = validate_fx_func_device_range(trimmed, series) {
                issues.push(ValidationIssue {
                    rule_id: "R27",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!("{}: {}", fx.op.mnemonic(), msg),
                    suggestion: format!("Use a valid {} device address", series.display_name()),
                });
            }
        }
    }

    // Count operand checks
    match fx.op {
        FxFuncOp::Bmov | FxFuncOp::Fmov => {
            if let Some(n) = parse_fx_func_const(&fx.args[2]) {
                if n < 1 {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!("{} count n ({}) must be >= 1", fx.op.mnemonic(), n),
                        suggestion: "Set count n to K1 or greater".to_string(),
                    });
                }
            }
        }
        FxFuncOp::Rol | FxFuncOp::Ror => {
            if let Some(n) = parse_fx_func_const(&fx.args[1]) {
                if n < 1 {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!("{} shift count n ({}) must be >= 1", fx.op.mnemonic(), n),
                        suggestion: "Set shift count n to K1..K15".to_string(),
                    });
                }
            }
        }
        FxFuncOp::Sfwr | FxFuncOp::Sfrd => {
            if let Some(n) = parse_fx_func_const(&fx.args[2]) {
                if n < 2 {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!("{} FIFO size n ({}) must be >= 2", fx.op.mnemonic(), n),
                        suggestion: "Set FIFO size n to K2 or greater (1 pointer + >=1 data word)"
                            .to_string(),
                    });
                }
            }
        }
        FxFuncOp::Sftr | FxFuncOp::Sftl => {
            let n1 = parse_fx_func_const(&fx.args[2]);
            let n2 = parse_fx_func_const(&fx.args[3]);
            if let Some(len) = n1 {
                if len < 1 {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!("{} bit length n1 ({}) must be >= 1", fx.op.mnemonic(), len),
                        suggestion: "Set bit length n1 to K1 or greater (e.g. K8)".to_string(),
                    });
                }
            }
            if let Some(shift) = n2 {
                if shift < 1 {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} shift count n2 ({}) must be >= 1",
                            fx.op.mnemonic(),
                            shift
                        ),
                        suggestion: "Set shift count n2 to K1..=n1".to_string(),
                    });
                } else if let Some(len) = n1 {
                    if len >= 1 && shift > len {
                        issues.push(ValidationIssue {
                            rule_id: "R27",
                            severity: ValidationSeverity::Error,
                            rung_idx,
                            element_ids: vec![el.id],
                            message: format!(
                                "{} shift count n2 ({}) cannot exceed length n1 ({})",
                                fx.op.mnemonic(),
                                shift,
                                len
                            ),
                            suggestion: "Ensure n2 <= n1".to_string(),
                        });
                    }
                }
            }
        }
        FxFuncOp::Deco | FxFuncOp::Enco => {
            if let Some(n) = parse_fx_func_const(&fx.args[2]) {
                if !(1..=8).contains(&n) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} bit width n ({}) must be in range 1..=8",
                            fx.op.mnemonic(),
                            n
                        ),
                        suggestion: "Set n to K1..K8".to_string(),
                    });
                }
            }
        }
        FxFuncOp::Cj | FxFuncOp::Call => {
            let trimmed = fx.args[0].trim();
            let max_p = u32::from(series.max_p_index());
            if !trimmed.is_empty()
                && !matches!(parse_fx_func_device(trimmed), Some(('P', n)) if n <= max_p)
            {
                issues.push(ValidationIssue {
                    rule_id: "R27",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: format!(
                        "{} target '{}' must be a pointer P0..P{}",
                        fx.op.mnemonic(),
                        trimmed,
                        series.max_p_index()
                    ),
                    suggestion: format!("Use a pointer address such as P0..P{}", series.max_p_index()),
                });
            }
        }
        FxFuncOp::Mc | FxFuncOp::Mcr => {
            if let Some(nest) = parse_fx_func_const(&fx.args[0]) {
                if !(0..=7).contains(&nest) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} nest level N ({}) must be in range 0..=7",
                            fx.op.mnemonic(),
                            nest
                        ),
                        suggestion: "Set nest level N to K0..K7".to_string(),
                    });
                }
            }
        }
        FxFuncOp::Ivck | FxFuncOp::Ivdr | FxFuncOp::Ivrd | FxFuncOp::Ivwr => {
            if let Some(station) = parse_fx_func_const(&fx.args[0]) {
                if !(0..=31).contains(&station) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} inverter station S1 ({}) must be in range 0..=31",
                            fx.op.mnemonic(),
                            station
                        ),
                        suggestion: "Set inverter station S1 to K0..K31".to_string(),
                    });
                }
            }
        }
        FxFuncOp::Zrst => {
            if let (Some((p1, i1)), Some((p2, i2))) = (
                parse_fx_func_device(&fx.args[0]),
                parse_fx_func_device(&fx.args[1]),
            ) {
                if p1 != p2 || i1 > i2 {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "ZRST range '{}..{}' must use the same device type with start <= end",
                            fx.args[0].trim(),
                            fx.args[1].trim()
                        ),
                        suggestion: "Example: ZRST D0 D99 or ZRST M0 M15".to_string(),
                    });
                }
            }
        }
        FxFuncOp::Rs => {
            // S (idx 0) and D (idx 2) must be word data registers (D0..D7999)
            for (idx, lbl) in [(0usize, "S (Send)"), (2usize, "D (Recv)")] {
                let trimmed = fx.args[idx].trim();
                if !trimmed.is_empty() && !matches!(parse_fx_func_device(trimmed), Some(('D', _))) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "RS operand {} ('{}') must be a data register (D0..D7999)",
                            lbl, trimmed
                        ),
                        suggestion: "Use a data register such as D100 or D200".to_string(),
                    });
                }
            }
            for (idx, lbl) in [(1usize, "m (TxLen)"), (3usize, "n (RxLen)")] {
                if let Some(len) = parse_fx_func_const(&fx.args[idx]) {
                    if !(0..=4096).contains(&len) {
                        issues.push(ValidationIssue {
                            rule_id: "R27",
                            severity: ValidationSeverity::Error,
                            rung_idx,
                            element_ids: vec![el.id],
                            message: format!(
                                "RS length {} ({}) must be in range 0..=4096",
                                lbl, len
                            ),
                            suggestion: "Use K0..K4096 or a data register".to_string(),
                        });
                    }
                }
            }
        }
        FxFuncOp::From | FxFuncOp::To => {
            let mut parsed_func: Option<i32> = None;
            if let Some(m1) = parse_fx_func_const(&fx.args[0]) {
                let slave = m1 & 0xFF;
                let func = (m1 >> 8) & 0xFF;
                parsed_func = Some(func);
                if m1 < 0 || m1 > 0xFFFF || !(1..=128).contains(&slave) || !(1..=6).contains(&func)
                {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} m1 ('{}') must encode Modbus FC (1..6) and Slave ID (1..128) as (FC*256)+Slave",
                            fx.op.mnemonic(),
                            fx.args[0].trim()
                        ),
                        suggestion: "Use e.g. K769 (FC03 Slave 1), K1281 (FC05 Slave 1), or K1537 (FC06 Slave 1)".to_string(),
                    });
                }
            }

            let arg2 = fx.args[2].trim();
            let is_d_reg = matches!(parse_fx_func_device(arg2), Some(('D', n)) if n <= 7999);
            let is_const = parse_fx_func_const(arg2).is_some();
            if fx.op == FxFuncOp::From {
                if !is_d_reg {
                    issues.push(ValidationIssue {
                        rule_id: "R26",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "FROM destination '{}' must be a data register D0..D7999",
                            arg2
                        ),
                        suggestion: "Use a data register such as D10 to store the Modbus response"
                            .to_string(),
                    });
                }
            } else {
                let allow_const_coil = parsed_func == Some(5);
                if is_const && !allow_const_coil {
                    issues.push(ValidationIssue {
                        rule_id: "R26",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "TO source '{}' cannot be a constant for FC{:02} — Pico-PLC-FX1N treats S as a D-register address (odd constants cause HardFault)",
                            arg2,
                            parsed_func.unwrap_or(6)
                        ),
                        suggestion: format!(
                            "Use MOV {} D20 first, then TO {} {} D20 {}",
                            arg2,
                            fx.args[0].trim(),
                            fx.args[1].trim(),
                            fx.args[3].trim()
                        ),
                    });
                } else if !is_d_reg && !(allow_const_coil && is_const) {
                    issues.push(ValidationIssue {
                        rule_id: "R26",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "TO source '{}' must be a data register D0..D7999 (or K0/K1 for FC05 Coil)",
                            arg2
                        ),
                        suggestion: "Use a data register D0..D7999 as the source operand"
                            .to_string(),
                    });
                }
            }

            if let Some(addr) = parse_fx_func_const(&fx.args[1]) {
                if !(0..=65535).contains(&addr) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} register address m2 ({}) must be in range 0..=65535",
                            fx.op.mnemonic(),
                            addr
                        ),
                        suggestion: "Use K0..K65535 or H0..HFFFF".to_string(),
                    });
                }
            }

            if let Some(cnt) = parse_fx_func_const(&fx.args[3]) {
                if !(1..=64).contains(&cnt) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "{} count n ({}) must be in range 1..=64",
                            fx.op.mnemonic(),
                            cnt
                        ),
                        suggestion: "Set count n to K1..K64".to_string(),
                    });
                }
            }
        }
        FxFuncOp::Adprw => {
            if let Some(slave) = parse_fx_func_const(&fx.args[0]) {
                if !(0..=247).contains(&slave) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "ADPRW Slave ID S1 ({}) must be in range 0..=247",
                            slave
                        ),
                        suggestion: "Set Slave ID S1 to K1..K247 (or K0 for broadcast)".to_string(),
                    });
                }
            }
            if let Some(func) = parse_fx_func_const(&fx.args[1]) {
                if !matches!(func, 1 | 2 | 3 | 4 | 5 | 6 | 15 | 16) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "ADPRW Modbus function code S2 (0x{:02X}) is not supported",
                            func
                        ),
                        suggestion: "Use H01, H02, H03, H04, H05, H06, H0F, or H10".to_string(),
                    });
                }
            }
            if let Some(addr) = parse_fx_func_const(&fx.args[2]) {
                if !(0..=65535).contains(&addr) {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!(
                            "ADPRW register address S3 ({}) must be in range 0..=65535",
                            addr
                        ),
                        suggestion: "Use K0..K65535 or H0..HFFFF".to_string(),
                    });
                }
            }
            if let Some(cnt) = parse_fx_func_const(&fx.args[3]) {
                if cnt < 1 {
                    issues.push(ValidationIssue {
                        rule_id: "R27",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: format!("ADPRW count S4 ({}) must be >= 1", cnt),
                        suggestion: "Set S4 count to K1 or greater".to_string(),
                    });
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_sequence(
    program: &LadderProgram,
    rung_idx: usize,
    elements: &[LadderElement],
    mut seen_normal_coil: Option<u64>,
    depth: usize,
    downstream_after_branch: Option<u64>,
    coils: &mut CoilRegistry,
    issues: &mut Vec<ValidationIssue>,
) {
    for (idx, el) in elements.iter().enumerate() {
        if el.element_type == TypeTag::Comment {
            continue;
        }
        let next_meaningful_after = elements[idx + 1..]
            .iter()
            .find(|e| e.element_type != TypeTag::Comment);
        let has_more = next_meaningful_after.is_some();

        // Check R08 / R09 / R10 when a normal coil was already seen earlier in series
        if let Some(prev_id) = seen_normal_coil {
            if el.element_type == TypeTag::Branch {
                issues.push(ValidationIssue {
                    rule_id: "R10",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![prev_id, el.id],
                    message: "Branch cannot start from the output side of a Coil".to_string(),
                    suggestion: "Move the branch point before all Coils".to_string(),
                });
            } else if is_normal_coil(el) {
                issues.push(ValidationIssue {
                    rule_id: "R08",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![prev_id, el.id],
                    message: "Normal Coils cannot be placed in series on the same path".to_string(),
                    suggestion: "Place Coils in parallel output branches or separate networks".to_string(),
                });
            } else {
                issues.push(ValidationIssue {
                    rule_id: "R09",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![prev_id, el.id],
                    message: "Elements cannot be placed after a Normal Coil".to_string(),
                    suggestion: "Move input/logic elements before the Coil".to_string(),
                });
            }
        }

        if el.element_type == TypeTag::Branch {
            if el.branch_paths.is_empty() {
                issues.push(ValidationIssue {
                    rule_id: "R12",
                    severity: ValidationSeverity::Error,
                    rung_idx,
                    element_ids: vec![el.id],
                    message: "Branch has no paths".to_string(),
                    suggestion: "Add at least one valid branch path or delete the empty branch".to_string(),
                });
            } else {
                if depth + 1 > 3 {
                    issues.push(ValidationIssue {
                        rule_id: "L09",
                        severity: ValidationSeverity::Warning,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: "Deeply nested branch (> 3 levels)".to_string(),
                        suggestion: "Simplify branch nesting or split into multiple networks".to_string(),
                    });
                }

                // R14 / L03: Bypass wire shorting across parallel conditions
                if el.branch_paths.len() >= 2
                    && el.branch_paths.iter().any(|p| path_is_pure_wire(p))
                    && el.branch_paths.iter().any(|p| path_has_condition_logic(p))
                {
                    issues.push(ValidationIssue {
                        rule_id: "R14",
                        severity: ValidationSeverity::Warning,
                        rung_idx,
                        element_ids: vec![el.id],
                        message: "Bypass wire shorts across parallel conditions".to_string(),
                        suggestion: "Remove the bypass wire if unintentional, or verify always-true intent".to_string(),
                    });
                }

                let next_downstream = if let Some(next_el) = next_meaningful_after {
                    Some(next_el.id)
                } else {
                    downstream_after_branch
                };

                // R21.3 & R25: Terminal branch containing any Coil must have every path end in a terminal output
                if downstream_after_branch.is_none() && !has_more && branch_contains_any_coil(el) {
                    for path in &el.branch_paths {
                        if path_is_pure_wire(path) {
                            if let Some(last) = path.last() {
                                issues.push(ValidationIssue {
                                    rule_id: "R25",
                                    severity: ValidationSeverity::Error,
                                    rung_idx,
                                    element_ids: vec![last.id],
                                    message: "Coil-free bypass wire reaches right rail without passing through any Coil".to_string(),
                                    suggestion: "Remove the bypass wire or add a terminal Coil/output to this branch path".to_string(),
                                });
                            }
                        } else if let Some(last) = last_meaningful_element(path) {
                            if !(is_terminal_output_element(last)
                                || is_parallel_output_branch(last))
                            {
                                issues.push(ValidationIssue {
                                    rule_id: "R21",
                                    severity: ValidationSeverity::Error,
                                    rung_idx,
                                    element_ids: vec![last.id],
                                    message: "Parallel output branch path must terminate in an output connected to the right rail".to_string(),
                                    suggestion: "Add a terminal Coil/output to this branch path or separate the branches".to_string(),
                                });
                            }
                        } else if let Some(last) = path.last() {
                            issues.push(ValidationIssue {
                                rule_id: "R21",
                                severity: ValidationSeverity::Error,
                                rung_idx,
                                element_ids: vec![last.id],
                                message: "Parallel output branch path must terminate in an output connected to the right rail".to_string(),
                                suggestion: "Add a terminal Coil/output to this branch path or separate the branches".to_string(),
                            });
                        }
                    }
                }

                for path in &el.branch_paths {
                    if path.is_empty() {
                        issues.push(ValidationIssue {
                            rule_id: "R11",
                            severity: ValidationSeverity::Error,
                            rung_idx,
                            element_ids: vec![el.id],
                            message: "Empty/dangling branch path".to_string(),
                            suggestion: "Add elements to the branch path or remove the empty path".to_string(),
                        });
                    } else {
                        // Each branch path gets its own copy of `seen_normal_coil` (R07 allows parallel output coils)
                        walk_sequence(
                            program,
                            rung_idx,
                            path,
                            seen_normal_coil,
                            depth + 1,
                            next_downstream,
                            coils,
                            issues,
                        );
                    }
                }

                // If every path of this branch ended in a normal coil, nothing may follow it in series (R06/R09)
                if branch_all_paths_end_in_normal_coil(el) && has_more {
                    seen_normal_coil = Some(el.id);
                }
            }
        } else if el.element_type == TypeTag::OpenCircuit {
            issues.push(ValidationIssue {
                rule_id: "R11",
                severity: ValidationSeverity::Error,
                rung_idx,
                element_ids: vec![el.id],
                message: "Open circuit creates a disconnected/dangling path".to_string(),
                suggestion: "Replace the open circuit with a valid element or remove the disconnected path".to_string(),
            });
        } else {
            validate_element_semantics(program, rung_idx, el, issues);
            coils.record(rung_idx, el);
            // R21.1 / R21.4: Any Coil (all modes) inside a branch that merges into downstream elements is forbidden
            if el.element_type == TypeTag::Coil {
                if let Some(after_id) = downstream_after_branch {
                    issues.push(ValidationIssue {
                        rule_id: "R21",
                        severity: ValidationSeverity::Error,
                        rung_idx,
                        element_ids: vec![el.id, after_id],
                        message: format!(
                            "Coil '{}' cannot be placed before a branch merge with downstream elements",
                            el.name.trim()
                        ),
                        suggestion: "Move the Coil to a terminal parallel output branch or separate network connecting directly to the right rail".to_string(),
                    });
                }
            }
            if is_normal_coil(el) {
                seen_normal_coil = Some(el.id);
            }
        }
    }
}

fn rung_has_terminal_output(rung: &Rung) -> bool {
    rung.elements.iter().any(element_contains_terminal_output)
}

/// Validate an entire [`LadderProgram`] under `STRICT_EDITOR` policy (R01–R20, L01–L09).
pub fn validate_program(program: &LadderProgram) -> ProgramValidationReport {
    let mut issues = Vec::new();
    let mut coils = CoilRegistry::new();

    // Per-rung structural & semantic checks (top-to-bottom, R19)
    for (r_idx, rung) in program.rungs.iter().enumerate() {
        if rung.elements.is_empty() {
            issues.push(ValidationIssue {
                rule_id: "L04",
                severity: ValidationSeverity::Info,
                rung_idx: r_idx,
                element_ids: Vec::new(),
                message: "Empty network".to_string(),
                suggestion: "Add logic elements or remove unused network".to_string(),
            });
            continue;
        }

        let is_comment_only = rung
            .elements
            .iter()
            .all(|e| e.element_type == TypeTag::Comment);
        if is_comment_only {
            continue;
        }

        // R38: Network complexity limit (recommended <= 32 elements)
        let elem_count = count_rung_elements(&rung.elements);
        if elem_count > 32 {
            issues.push(ValidationIssue {
                rule_id: "R38",
                severity: ValidationSeverity::Warning,
                rung_idx: r_idx,
                element_ids: Vec::new(),
                message: format!("Network has {} elements (recommended limit: 32)", elem_count),
                suggestion: "Split complex logic into multiple networks for readability".to_string(),
            });
        }

        // R02: Non-empty logic rung must have a terminal output instruction
        if !rung_has_terminal_output(rung) {
            let ids: Vec<u64> = rung.elements.iter().map(|e| e.id).collect();
            issues.push(ValidationIssue {
                rule_id: "R02",
                severity: ValidationSeverity::Error,
                rung_idx: r_idx,
                element_ids: ids,
                message: "Network has no terminal output instruction".to_string(),
                suggestion: "Add a Coil or output instruction at the end of the network".to_string(),
            });
        }

        walk_sequence(
            program,
            r_idx,
            &rung.elements,
            None,
            0,
            None,
            &mut coils,
            &mut issues,
        );
    }

    // Program-wide check R27: I/O Location Overlap
    let mut io_by_addr: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, io) in program.io_mappings.iter().enumerate() {
        let raw_addr = if !io.iec_address.trim().is_empty() {
            io.iec_address.trim()
        } else {
            io.plc_address.trim()
        };
        if !raw_addr.is_empty() {
            let canon = LadderProgram::canonical_address(raw_addr).to_ascii_uppercase();
            io_by_addr.entry(canon).or_default().push(idx);
        }
    }
    for (canon, indices) in io_by_addr {
        if indices.len() >= 2 {
            if is_physical_output_address(&canon) {
                issues.push(ValidationIssue {
                    rule_id: "R27",
                    severity: ValidationSeverity::Error,
                    rung_idx: 0,
                    element_ids: Vec::new(),
                    message: format!(
                        "I/O location overlap: physical output '{}' is mapped {} times",
                        canon,
                        indices.len()
                    ),
                    suggestion: "Assign a unique physical output address and hardware pin to each I/O mapping".to_string(),
                });
            } else {
                issues.push(ValidationIssue {
                    rule_id: "R27",
                    severity: ValidationSeverity::Warning,
                    rung_idx: 0,
                    element_ids: Vec::new(),
                    message: format!(
                        "I/O location overlap: physical input '{}' is mapped {} times",
                        canon,
                        indices.len()
                    ),
                    suggestion: "Verify shared input mapping or assign unique input addresses".to_string(),
                });
            }
        }
    }

    // Program-wide check R31: Duplicate symbol names mapped to different canonical addresses
    let mut sym_to_addrs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for rec in &program.symbols.records {
        let sym = rec.symbol.trim().to_ascii_uppercase();
        if sym.is_empty() {
            continue;
        }
        let canon = LadderProgram::canonical_address(&rec.address).to_ascii_uppercase();
        let list = sym_to_addrs.entry(sym).or_default();
        if !list.contains(&canon) {
            list.push(canon);
        }
    }
    for (sym, addrs) in sym_to_addrs {
        if addrs.len() >= 2 {
            issues.push(ValidationIssue {
                rule_id: "R31",
                severity: ValidationSeverity::Error,
                rung_idx: 0,
                element_ids: Vec::new(),
                message: format!(
                    "Duplicate symbol '{}' mapped to multiple addresses ({})",
                    sym,
                    addrs.join(", ")
                ),
                suggestion: "Ensure each symbol name maps to a single unique PLC address".to_string(),
            });
        }
    }

    // Program-wide check R29 (Physical Output ERROR) / R15 (Internal Bit WARNING): Duplicate Normal Coil
    for (tag, occs) in &coils.normal {
        if occs.len() >= 2 {
            let is_phys_out = is_physical_output_address(tag);
            let mut by_rung: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
            for &(r_idx, id) in occs {
                by_rung.entry(r_idx).or_default().push(id);
            }
            for (r_idx, ids) in by_rung {
                if is_phys_out {
                    issues.push(ValidationIssue {
                        rule_id: "R29",
                        severity: ValidationSeverity::Error,
                        rung_idx: r_idx,
                        element_ids: ids,
                        message: format!(
                            "Physical output '{}' has multiple writers ({} occurrences)",
                            tag,
                            occs.len()
                        ),
                        suggestion: format!(
                            "Drive each physical output from a single Coil; combine logic with OR branches or auxiliary relays (M0..M{})",
                            program.fx_series().max_m_index()
                        ),
                    });
                } else {
                    issues.push(ValidationIssue {
                        rule_id: "R15",
                        severity: ValidationSeverity::Warning,
                        rung_idx: r_idx,
                        element_ids: ids,
                        message: format!(
                            "Duplicate normal Coil writing '{}' ({} occurrences across program)",
                            tag,
                            occs.len()
                        ),
                        suggestion: "Combine conditions into a single Coil or use Set/Reset coils".to_string(),
                    });
                }
            }
        }
    }

    // Program-wide check R29 (Physical Output mixed Normal+S/R ERROR) / R18 (Set/Reset conflict WARNING)
    let mut sr_tags: Vec<String> = coils
        .set_latch
        .keys()
        .chain(coils.reset_unlatch.keys())
        .cloned()
        .collect();
    sr_tags.sort();
    sr_tags.dedup();

    for tag in sr_tags {
        let sets = coils.set_latch.get(&tag).map(Vec::as_slice).unwrap_or(&[]);
        let resets = coils
            .reset_unlatch
            .get(&tag)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let normals = coils.normal.get(&tag).map(Vec::as_slice).unwrap_or(&[]);

        let has_mixed_normal = (!sets.is_empty() || !resets.is_empty()) && !normals.is_empty();
        if has_mixed_normal {
            let is_phys_out = is_physical_output_address(&tag);
            let mut by_rung: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
            for &(r_idx, id) in sets.iter().chain(resets.iter()).chain(normals.iter()) {
                by_rung.entry(r_idx).or_default().push(id);
            }
            if is_phys_out {
                for (r_idx, ids) in by_rung {
                    issues.push(ValidationIssue {
                        rule_id: "R29",
                        severity: ValidationSeverity::Error,
                        rung_idx: r_idx,
                        element_ids: ids,
                        message: format!(
                            "Physical output '{}' mixes Normal Coil with Set/Reset latch",
                            tag
                        ),
                        suggestion: "Use either a single Normal Coil or a dedicated Set/Reset pair on a physical output".to_string(),
                    });
                }
            } else {
                let msg = format!(
                    "Tag '{}' mixes Set/Reset latch with a Normal Coil",
                    tag
                );
                for (r_idx, ids) in by_rung {
                    issues.push(ValidationIssue {
                        rule_id: "R18",
                        severity: ValidationSeverity::Warning,
                        rung_idx: r_idx,
                        element_ids: ids,
                        message: msg.clone(),
                        suggestion: "Review Set/Reset precedence and avoid mixing Normal Coils with S/R on the same tag".to_string(),
                    });
                }
            }
        } else if !sets.is_empty() && !resets.is_empty() {
            // Pure SET + RST pairs on separate networks are standard PLC latch patterns (no warning).
            // Warn with R18 only when both SET and RST for the same tag appear on the same network.
            let mut sets_by_rung: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
            for &(r_idx, id) in sets {
                sets_by_rung.entry(r_idx).or_default().push(id);
            }
            let mut resets_by_rung: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
            for &(r_idx, id) in resets {
                resets_by_rung.entry(r_idx).or_default().push(id);
            }
            for (r_idx, mut ids) in sets_by_rung {
                if let Some(reset_ids) = resets_by_rung.get(&r_idx) {
                    ids.extend_from_slice(reset_ids);
                    issues.push(ValidationIssue {
                        rule_id: "R18",
                        severity: ValidationSeverity::Warning,
                        rung_idx: r_idx,
                        element_ids: ids,
                        message: format!(
                            "Tag '{}' has both Set (S) and Reset (R) coils in the same network — verify scan order precedence",
                            tag
                        ),
                        suggestion: "Separate Set (S) and Reset (R) into distinct networks or verify parallel branch order".to_string(),
                    });
                }
            }
        }
    }

    ProgramValidationReport {
        policy: ValidationPolicy::StrictEditor,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::ContactMode;

    fn prog_with_rungs(rungs: Vec<Rung>) -> LadderProgram {
        let mut p = LadderProgram::new_empty();
        p.rungs = rungs;
        p
    }

    fn rung_with(id: usize, elements: Vec<LadderElement>) -> Rung {
        let mut r = Rung::new(id);
        r.elements = elements;
        r
    }

    #[test]
    fn tc01_series_contacts_to_coil_passes() {
        // |----[ A ]----[ B ]----( Q1 )----|
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_contact(2, "%IX0.1", "B", ContactMode::NormallyOpen),
                LadderElement::new_coil(3, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile());
        assert_eq!(report.error_count(), 0);
        assert_eq!(report.warning_count(), 0);
    }

    #[test]
    fn tc02_parallel_contacts_to_coil_passes() {
        // |----+--[ A ]--+--( Q1 )----|
        //      +--[ B ]--+
        let br = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen)],
                vec![LadderElement::new_contact(2, "%IX0.1", "B", ContactMode::NormallyOpen)],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                br,
                LadderElement::new_coil(3, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile());
        assert_eq!(report.error_count(), 0);
    }

    #[test]
    fn tc03_parallel_output_coils_passes() {
        // |----[ A ]----+----( Q1 )----|
        //               +----( Q2 )----|
        let out_br = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal)],
                vec![LadderElement::new_coil(3, "%QX0.1", "Q2", CoilMode::Normal)],
            ],
        );
        assert!(is_parallel_output_branch(&out_br));
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                out_br,
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile());
        assert_eq!(report.error_count(), 0);
    }

    #[test]
    fn tc04_series_coils_fails_r08() {
        // |----[ A ]----( Q1 )----( Q2 )----|
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal),
                LadderElement::new_coil(3, "%QX0.1", "Q2", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R08" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn tc05_contact_after_coil_fails_r09() {
        // |----[ A ]----( Q1 )----[ B ]----|
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal),
                LadderElement::new_contact(3, "%IX0.1", "B", ContactMode::NormallyOpen),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R09" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn tc06_dangling_empty_branch_fails_r11_r12() {
        let br_empty_path = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen)],
                vec![],
            ],
        );
        let p1 = prog_with_rungs(vec![rung_with(
            0,
            vec![
                br_empty_path,
                LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let r1 = validate_program(&p1);
        assert!(!r1.can_compile());
        assert!(r1
            .issues
            .iter()
            .any(|i| i.rule_id == "R11" && i.severity == ValidationSeverity::Error));

        let br_no_paths = LadderElement::new_branch(11, vec![]);
        let p2 = prog_with_rungs(vec![rung_with(
            0,
            vec![
                br_no_paths,
                LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let r2 = validate_program(&p2);
        assert!(!r2.can_compile());
        assert!(r2
            .issues
            .iter()
            .any(|i| i.rule_id == "R12" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn tc07_branch_after_coil_fails_r10() {
        // |----[ A ]----( Q1 )----+----( Q2 )----|
        //                         +----( Q3 )----|
        let out_br = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_coil(3, "%QX0.1", "Q2", CoilMode::Normal)],
                vec![LadderElement::new_coil(4, "%QX0.2", "Q3", CoilMode::Normal)],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal),
                out_br,
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R10" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn tc08_no_and_nc_contact_to_coil_passes() {
        // |----[ A ]----[/STOP]----( MOTOR )----|
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_contact(2, "%IX0.1", "STOP", ContactMode::NormallyClosed),
                LadderElement::new_coil(3, "%QX0.0", "MOTOR", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile());
        assert_eq!(report.error_count(), 0);
    }

    #[test]
    fn tc10_duplicate_normal_coil_warns_r15() {
        let p = prog_with_rungs(vec![
            rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "A", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "M0", "M0", CoilMode::Normal),
                ],
            ),
            rung_with(
                1,
                vec![
                    LadderElement::new_contact(3, "X1", "B", ContactMode::NormallyOpen),
                    LadderElement::new_coil(4, "M0", "M0", CoilMode::Normal),
                ],
            ),
        ]);
        let report = validate_program(&p);
        assert!(report.can_compile()); // Warning only for internal bit
        assert_eq!(report.warning_count(), 2);
        assert!(report
            .issues
            .iter()
            .all(|i| i.rule_id == "R15" && i.severity == ValidationSeverity::Warning));
    }

    #[test]
    fn tc11_contact_with_word_register_fails_r16() {
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%MW0", "INT_TAG", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R16" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn tc12_function_block_missing_required_param_fails_r17() {
        let mut ton_el = LadderElement::new_ton(2, "", "T_EMPTY", 1000);
        ton_el.name = String::new();
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "A", ContactMode::NormallyOpen),
                ton_el,
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R17" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn tc14_bypass_wire_across_condition_warns_r14() {
        let br = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen)],
                vec![LadderElement::new_wire(2)],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                br,
                LadderElement::new_coil(3, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R14" && i.severity == ValidationSeverity::Warning));
    }

    #[test]
    fn tc15_open_circuit_disconnected_element_fails_r11() {
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_open(1),
                LadderElement::new_coil(2, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R11" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn tc16_nested_contact_branches_to_single_coil_passes() {
        let inner_br = LadderElement::new_branch(
            11,
            vec![
                vec![LadderElement::new_contact(2, "%IX0.1", "B", ContactMode::NormallyOpen)],
                vec![LadderElement::new_contact(3, "%IX0.2", "C", ContactMode::NormallyOpen)],
            ],
        );
        let outer_br = LadderElement::new_branch(
            10,
            vec![
                vec![
                    LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                    inner_br,
                ],
                vec![LadderElement::new_contact(4, "%IX0.3", "D", ContactMode::NormallyOpen)],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                outer_br,
                LadderElement::new_coil(5, "%QX0.0", "Q1", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile());
        assert_eq!(report.error_count(), 0);
        assert_eq!(report.warning_count(), 0);
    }

    #[test]
    fn demo_program_compiles_cleanly() {
        let p = LadderProgram::new_demo_program();
        let report = validate_program(&p);
        assert!(
            report.can_compile(),
            "Demo program should have 0 errors, got: {:?}",
            report.issues
        );
    }

    #[test]
    fn r21_coil_before_branch_merge_with_trailing_coil_fails() {
        // |----+----[ IX0.0 ]----( QX0.1 )----+----( QX0.0 )----|
        //      |                              |
        //      +----[ IX0.0 ]-----------------+
        let br = LadderElement::new_branch(
            10,
            vec![
                vec![
                    LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "%QX0.1", "Q1", CoilMode::Normal),
                ],
                vec![LadderElement::new_contact(
                    3,
                    "%IX0.0",
                    "A",
                    ContactMode::NormallyOpen,
                )],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                br,
                LadderElement::new_coil(4, "%QX0.0", "Q0", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        let r21 = report
            .issues
            .iter()
            .find(|i| i.rule_id == "R21" && i.severity == ValidationSeverity::Error)
            .expect("expected R21 ERROR");
        assert!(r21.element_ids.contains(&2));
        assert!(r21.element_ids.contains(&4));
    }

    #[test]
    fn r21_coil_before_branch_merge_with_trailing_contact_fails() {
        let br = LadderElement::new_branch(
            10,
            vec![
                vec![
                    LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "%QX0.1", "Q1", CoilMode::SetLatch),
                ],
                vec![LadderElement::new_contact(
                    3,
                    "%IX0.1",
                    "B",
                    ContactMode::NormallyOpen,
                )],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                br,
                LadderElement::new_contact(4, "%IX0.2", "C", ContactMode::NormallyOpen),
                LadderElement::new_coil(5, "%QX0.0", "Q0", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R21" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn r21_nested_branch_coil_before_outer_merge_fails() {
        let inner = LadderElement::new_branch(
            11,
            vec![
                vec![LadderElement::new_coil(2, "%QX0.1", "Q1", CoilMode::Normal)],
                vec![LadderElement::new_contact(
                    3,
                    "%IX0.1",
                    "B",
                    ContactMode::NormallyOpen,
                )],
            ],
        );
        let outer = LadderElement::new_branch(
            10,
            vec![
                vec![
                    LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                    inner,
                ],
                vec![LadderElement::new_contact(
                    4,
                    "%IX0.2",
                    "C",
                    ContactMode::NormallyOpen,
                )],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                outer,
                LadderElement::new_coil(5, "%QX0.0", "Q0", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        let r21 = report
            .issues
            .iter()
            .find(|i| i.rule_id == "R21" && i.severity == ValidationSeverity::Error)
            .expect("expected R21 ERROR on nested branch coil");
        assert!(r21.element_ids.contains(&2));
        assert!(r21.element_ids.contains(&5));
    }

    #[test]
    fn r21_parallel_coils_to_right_rail_passes() {
        let out_br = LadderElement::new_branch(
            10,
            vec![
                vec![
                    LadderElement::new_contact(2, "%IX0.1", "B", ContactMode::NormallyOpen),
                    LadderElement::new_coil(3, "%QX0.0", "Q0", CoilMode::Normal),
                ],
                vec![
                    LadderElement::new_contact(4, "%IX0.2", "C", ContactMode::NormallyOpen),
                    LadderElement::new_coil(5, "%QX0.1", "Q1", CoilMode::Normal),
                ],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                out_br,
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile(), "unexpected errors: {:?}", report.issues);
        assert_eq!(report.error_count(), 0);
    }

    #[test]
    fn r21_mixed_terminal_branch_missing_output_fails() {
        // Terminal branch: top path ends in Coil, bottom path ends in Contact (missing terminal output)
        let mixed_br = LadderElement::new_branch(
            10,
            vec![
                vec![
                    LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "%QX0.1", "Q1", CoilMode::Normal),
                ],
                vec![LadderElement::new_contact(
                    3,
                    "%IX0.1",
                    "B",
                    ContactMode::NormallyOpen,
                )],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(0, vec![mixed_br])]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R21" && i.severity == ValidationSeverity::Error && i.element_ids.contains(&3)));
    }

    #[test]
    fn r25_coil_free_bypass_wire_to_right_rail_fails() {
        let br = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_coil(2, "%QX0.0", "Q0", CoilMode::Normal)],
                vec![LadderElement::new_wire(3)],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                br,
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R25" && i.severity == ValidationSeverity::Error && i.element_ids.contains(&3)));
        assert!(!report.structural_errors().is_empty());
    }

    #[test]
    fn r26_coil_writing_physical_input_fails() {
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%IX0.1", "BAD_IN", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R26" && i.severity == ValidationSeverity::Error && i.element_ids.contains(&2)));
    }

    #[test]
    fn r27_io_location_overlap_errors_on_output_warns_on_input() {
        use crate::ladder::IOPortMapping;
        let mut p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q0", CoilMode::Normal),
            ],
        )]);
        p.io_mappings = vec![
            IOPortMapping {
                plc_address: "Y0".to_string(),
                iec_address: "%QX0.0".to_string(),
                symbol: "MOTOR_A".to_string(),
                hw_pin: "D8".to_string(),
                description: String::new(),
                is_input: false,
            },
            IOPortMapping {
                plc_address: "Y0".to_string(),
                iec_address: "%QX0.0".to_string(),
                symbol: "MOTOR_B".to_string(),
                hw_pin: "D9".to_string(),
                description: String::new(),
                is_input: false,
            },
            IOPortMapping {
                plc_address: "X0".to_string(),
                iec_address: "%IX0.0".to_string(),
                symbol: "IN_A".to_string(),
                hw_pin: "D2".to_string(),
                description: String::new(),
                is_input: true,
            },
            IOPortMapping {
                plc_address: "X0".to_string(),
                iec_address: "%IX0.0".to_string(),
                symbol: "IN_B".to_string(),
                hw_pin: "D3".to_string(),
                description: String::new(),
                is_input: true,
            },
        ];
        let report = validate_program(&p);
        assert!(!report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Warning));
    }

    #[test]
    fn r29_physical_output_multiple_writers_and_sr_pair_policy() {
        // Duplicate Normal Coil on %QX0.0 -> R29 ERROR
        let p_dup = prog_with_rungs(vec![
            rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "A", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "Y0", "Q0", CoilMode::Normal),
                ],
            ),
            rung_with(
                1,
                vec![
                    LadderElement::new_contact(3, "X1", "B", ContactMode::NormallyOpen),
                    LadderElement::new_coil(4, "Y0", "Q0", CoilMode::Normal),
                ],
            ),
        ]);
        let r_dup = validate_program(&p_dup);
        assert!(!r_dup.can_compile());
        assert!(r_dup
            .issues
            .iter()
            .any(|i| i.rule_id == "R29" && i.severity == ValidationSeverity::Error));

        // Pure SetLatch + ResetUnlatch pair on %QX0.0 across separate rungs -> clean (no R18/R29)
        let p_sr = prog_with_rungs(vec![
            rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "%IX0.0", "START", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "%QX0.0", "MOTOR", CoilMode::SetLatch),
                ],
            ),
            rung_with(
                1,
                vec![
                    LadderElement::new_contact(3, "%IX0.1", "STOP", ContactMode::NormallyOpen),
                    LadderElement::new_coil(4, "%QX0.0", "MOTOR", CoilMode::ResetUnlatch),
                ],
            ),
        ]);
        let r_sr = validate_program(&p_sr);
        assert!(
            r_sr.can_compile() && r_sr.error_count() == 0,
            "pure S/R pair across separate rungs on %QX0.0 should pass cleanly: {:?}",
            r_sr.issues
        );
        assert!(
            !r_sr.issues.iter().any(|i| i.rule_id == "R18"),
            "pure S/R pair across separate rungs should not emit R18: {:?}",
            r_sr.issues
        );

        // Mixing Normal Coil + SetLatch on %QX0.0 -> R29 ERROR
        let p_mix = prog_with_rungs(vec![
            rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "%QX0.0", "Q0", CoilMode::Normal),
                ],
            ),
            rung_with(
                1,
                vec![
                    LadderElement::new_contact(3, "%IX0.1", "B", ContactMode::NormallyOpen),
                    LadderElement::new_coil(4, "%QX0.0", "Q0", CoilMode::SetLatch),
                ],
            ),
        ]);
        let r_mix = validate_program(&p_mix);
        assert!(!r_mix.can_compile());
        assert!(r_mix
            .issues
            .iter()
            .any(|i| i.rule_id == "R29" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn r18_set_reset_policy_exempts_separate_rungs_and_warns_same_rung_or_mixed() {
        // 1. SET M0 on rung 0 + RST M0 on rung 1 -> 0 errors, 0 warnings (no R18)
        let p_separate = prog_with_rungs(vec![
            rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "START", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "M0", "LATCH", CoilMode::SetLatch),
                ],
            ),
            rung_with(
                1,
                vec![
                    LadderElement::new_contact(3, "X1", "STOP", ContactMode::NormallyOpen),
                    LadderElement::new_coil(4, "M0", "LATCH", CoilMode::ResetUnlatch),
                ],
            ),
        ]);
        let r_separate = validate_program(&p_separate);
        assert!(r_separate.can_compile());
        assert_eq!(
            r_separate.error_count(),
            0,
            "separate SET/RST rungs should have 0 errors: {:?}",
            r_separate.issues
        );
        assert_eq!(
            r_separate.warning_count(),
            0,
            "separate SET/RST rungs should have 0 warnings: {:?}",
            r_separate.issues
        );
        assert!(!r_separate.issues.iter().any(|i| i.rule_id == "R18"));

        // 2. SET M0 and RST M0 on the same rung (parallel output branch) -> R18 Warning with both IDs
        let same_rung_branch = LadderElement::new_branch(
            10,
            vec![
                vec![
                    LadderElement::new_contact(11, "X0", "START", ContactMode::NormallyOpen),
                    LadderElement::new_coil(12, "M0", "LATCH", CoilMode::SetLatch),
                ],
                vec![
                    LadderElement::new_contact(13, "X1", "STOP", ContactMode::NormallyOpen),
                    LadderElement::new_coil(14, "M0", "LATCH", CoilMode::ResetUnlatch),
                ],
            ],
        );
        let p_same_rung = prog_with_rungs(vec![rung_with(0, vec![same_rung_branch])]);
        let r_same_rung = validate_program(&p_same_rung);
        assert!(
            r_same_rung.can_compile(),
            "same-rung SET/RST should warn (R18), not error: {:?}",
            r_same_rung.issues
        );
        let same_rung_r18: Vec<&ValidationIssue> = r_same_rung
            .issues
            .iter()
            .filter(|i| i.rule_id == "R18" && i.severity == ValidationSeverity::Warning)
            .collect();
        assert_eq!(
            same_rung_r18.len(),
            1,
            "expected exactly one R18 warning for same-rung SET/RST: {:?}",
            r_same_rung.issues
        );
        assert_eq!(same_rung_r18[0].rung_idx, 0);
        assert!(same_rung_r18[0].element_ids.contains(&12));
        assert!(same_rung_r18[0].element_ids.contains(&14));

        // 3. OUT M0 on rung 0 + SET M0 on rung 1 -> R18 Warning
        let p_mixed = prog_with_rungs(vec![
            rung_with(
                0,
                vec![
                    LadderElement::new_contact(21, "X0", "A", ContactMode::NormallyOpen),
                    LadderElement::new_coil(22, "M0", "LATCH", CoilMode::Normal),
                ],
            ),
            rung_with(
                1,
                vec![
                    LadderElement::new_contact(23, "X1", "B", ContactMode::NormallyOpen),
                    LadderElement::new_coil(24, "M0", "LATCH", CoilMode::SetLatch),
                ],
            ),
        ]);
        let r_mixed = validate_program(&p_mixed);
        assert!(
            r_mixed.can_compile(),
            "mixing Normal + SetLatch on M0 should warn (R18), not error: {:?}",
            r_mixed.issues
        );
        assert!(
            r_mixed
                .issues
                .iter()
                .any(|i| i.rule_id == "R18" && i.severity == ValidationSeverity::Warning),
            "mixing Normal + SetLatch on M0 should emit R18 warning: {:?}",
            r_mixed.issues
        );
    }

    #[test]
    fn r31_symbol_resolution_and_reserved_keywords() {
        // Undeclared symbol -> R31 ERROR
        let p_undef = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "MY_UNDECLARED_BTN", "BTN", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q0", CoilMode::Normal),
            ],
        )]);
        let r_undef = validate_program(&p_undef);
        assert!(!r_undef.can_compile());
        assert!(r_undef
            .issues
            .iter()
            .any(|i| i.rule_id == "R31" && i.severity == ValidationSeverity::Error));

        // Declared symbol in GlobalSymbolTable -> PASS
        let mut p_decl = p_undef.clone();
        p_decl.symbols.set_symbol("%IX0.0", "MY_UNDECLARED_BTN", None);
        let r_decl = validate_program(&p_decl);
        assert!(r_decl.can_compile(), "declared symbol should pass: {:?}", r_decl.issues);

        // Reserved IEC keyword -> R31 ERROR
        let p_kw = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "AND", "AND", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q0", CoilMode::Normal),
            ],
        )]);
        let r_kw = validate_program(&p_kw);
        assert!(!r_kw.can_compile());
        assert!(r_kw
            .issues
            .iter()
            .any(|i| i.rule_id == "R31" && i.severity == ValidationSeverity::Error));

        // Duplicate symbol mapped to two different addresses -> R31 ERROR
        let mut p_dup_sym = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "%IX0.0", "A", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "%QX0.0", "Q0", CoilMode::Normal),
            ],
        )]);
        p_dup_sym.symbols.set_symbol("%IX0.0", "DUP_TAG", None);
        p_dup_sym.symbols.set_symbol("%IX0.1", "DUP_TAG", None);
        let r_dup_sym = validate_program(&p_dup_sym);
        assert!(!r_dup_sym.can_compile());
        assert!(r_dup_sym
            .issues
            .iter()
            .any(|i| i.rule_id == "R31" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn r34_self_hold_seal_in_feedback_passes_cleanly() {
        // |----+--[ START ]--+--[/STOP]--( MOTOR )----|
        //      +--[ MOTOR ]--+
        let latch_br = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_contact(1, "%IX0.0", "START", ContactMode::NormallyOpen)],
                vec![LadderElement::new_contact(2, "%QX0.0", "MOTOR", ContactMode::NormallyOpen)],
            ],
        );
        let p = prog_with_rungs(vec![rung_with(
            0,
            vec![
                latch_br,
                LadderElement::new_contact(3, "%IX0.1", "STOP", ContactMode::NormallyClosed),
                LadderElement::new_coil(4, "%QX0.0", "MOTOR", CoilMode::Normal),
            ],
        )]);
        let report = validate_program(&p);
        assert!(report.can_compile(), "self-hold must pass cleanly: {:?}", report.issues);
        assert_eq!(report.error_count(), 0);
        assert_eq!(report.warning_count(), 0);
    }

    #[test]
    fn r38_complexity_limit_over_32_elements_warns() {
        let mut elems = Vec::new();
        for i in 1..=33u64 {
            elems.push(LadderElement::new_contact(
                i,
                "%IX0.0",
                "A",
                ContactMode::NormallyOpen,
            ));
        }
        elems.push(LadderElement::new_coil(100, "%QX0.0", "Q0", CoilMode::Normal));
        let p = prog_with_rungs(vec![rung_with(0, elems)]);
        let report = validate_program(&p);
        assert!(report.can_compile());
        assert!(report
            .issues
            .iter()
            .any(|i| i.rule_id == "R38" && i.severity == ValidationSeverity::Warning));
    }

    #[test]
    fn r27_fx_series_octal_io_validation() {
        // Valid FX3U octal inputs (X0..X377) and outputs (Y0..Y377)
        for (inp, out) in [
            ("X0", "Y0"),
            ("X7", "Y0"),
            ("X10", "Y17"),
            ("X27", "Y17"),
            ("X377", "Y377"),
        ] {
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, inp, "IN", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, out, "OUT", CoilMode::Normal),
                ],
            )]);
            let report = validate_program(&p);
            assert!(
                report.can_compile(),
                "Expected valid FX3U octal pair ({inp}, {out}) to pass, got: {:?}",
                report.issues
            );
            assert!(
                !report.issues.iter().any(|i| i.rule_id == "R27"),
                "Unexpected R27 issue for ({inp}, {out}): {:?}",
                report.issues
            );
        }

        // Invalid FX3U octal inputs: X8, X9, X400
        for bad_in in ["X8", "X9", "X400"] {
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, bad_in, "BAD_IN", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "Y0", "OUT", CoilMode::Normal),
                ],
            )]);
            let report = validate_program(&p);
            assert!(!report.can_compile(), "Expected '{bad_in}' to fail validation");
            assert!(
                report
                    .issues
                    .iter()
                    .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error),
                "Expected R27 ERROR for '{bad_in}', got: {:?}",
                report.issues
            );
        }

        // Invalid FX3U octal outputs: Y8, Y400
        for bad_out in ["Y8", "Y400"] {
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, bad_out, "BAD_OUT", CoilMode::Normal),
                ],
            )]);
            let report = validate_program(&p);
            assert!(!report.can_compile(), "Expected '{bad_out}' to fail validation");
            assert!(
                report
                    .issues
                    .iter()
                    .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error),
                "Expected R27 ERROR for '{bad_out}', got: {:?}",
                report.issues
            );
        }
    }

    #[test]
    fn r26_readonly_fx3u_special_relays() {
        // Writing to M8000 or M8013 on a Coil must fail with R26 ERROR
        for sm in ["M8000", "M8013"] {
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, sm, "SM", CoilMode::Normal),
                ],
            )]);
            let report = validate_program(&p);
            assert!(!report.can_compile(), "Expected Coil '{sm}' to fail R26");
            assert!(
                report
                    .issues
                    .iter()
                    .any(|i| i.rule_id == "R26" && i.severity == ValidationSeverity::Error),
                "Expected R26 ERROR for Coil '{sm}', got: {:?}",
                report.issues
            );

            // Reading M8000 or M8013 on a Contact must PASS
            let p_read = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, sm, "SM", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "Y0", "OUT", CoilMode::Normal),
                ],
            )]);
            let report_read = validate_program(&p_read);
            assert!(
                report_read.can_compile(),
                "Expected Contact '{sm}' to pass, got: {:?}",
                report_read.issues
            );
        }

        // Writable FX3U special control relays (SET M8122, RST M8123) must PASS validation
        let p_writable = prog_with_rungs(vec![
            rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X2", "RS_SEND_PB", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "M8122", "M8122", CoilMode::SetLatch),
                ],
            ),
            rung_with(
                1,
                vec![
                    LadderElement::new_contact(3, "X3", "RS_RST_PB", ContactMode::NormallyOpen),
                    LadderElement::new_coil(4, "M8123", "M8123", CoilMode::ResetUnlatch),
                ],
            ),
        ]);
        let report_writable = validate_program(&p_writable);
        assert!(
            report_writable.can_compile(),
            "Expected SET M8122 and RST M8123 to pass validation, got: {:?}",
            report_writable.issues
        );
    }

    #[test]
    fn r27_fx3u_full_device_ranges() {
        // Valid M511, M7679, M8013 on Contact/Coil
        for relay in ["M511", "M7679", "M8013"] {
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, relay, "R", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "Y0", "OUT", CoilMode::Normal),
                ],
            )]);
            let report = validate_program(&p);
            assert!(report.can_compile(), "Expected '{relay}' to pass: {:?}", report.issues);
        }

        // Invalid M7680, M7999 -> R27 ERROR
        for bad_m in ["M7680", "M7999"] {
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, bad_m, "R", ContactMode::NormallyOpen),
                    LadderElement::new_coil(2, "Y0", "OUT", CoilMode::Normal),
                ],
            )]);
            let report = validate_program(&p);
            assert!(
                report
                    .issues
                    .iter()
                    .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error),
                "Expected R27 ERROR for '{bad_m}', got: {:?}",
                report.issues
            );
        }

        // Valid T511 vs Invalid T512
        let mut t_ok = LadderElement::default();
        t_ok.id = 2;
        t_ok.element_type = TypeTag::Ton;
        t_ok.name = "T511".to_string();
        t_ok.preset_value = 1000;
        let p_t_ok = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                t_ok,
                LadderElement::new_coil(3, "Y0", "OUT", CoilMode::Normal),
            ],
        )]);
        assert!(validate_program(&p_t_ok).can_compile());

        let mut t_bad = LadderElement::default();
        t_bad.id = 2;
        t_bad.element_type = TypeTag::Ton;
        t_bad.name = "T512".to_string();
        t_bad.preset_value = 1000;
        let p_t_bad = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                t_bad,
                LadderElement::new_coil(3, "Y0", "OUT", CoilMode::Normal),
            ],
        )]);
        assert!(validate_program(&p_t_bad)
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // Valid C255 vs Invalid C256
        let mut c_ok = LadderElement::default();
        c_ok.id = 2;
        c_ok.element_type = TypeTag::Ctu;
        c_ok.name = "C255".to_string();
        c_ok.preset_value = 5;
        let p_c_ok = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                c_ok,
            ],
        )]);
        assert!(validate_program(&p_c_ok).can_compile());

        let mut c_bad = LadderElement::default();
        c_bad.id = 2;
        c_bad.element_type = TypeTag::Ctu;
        c_bad.name = "C256".to_string();
        c_bad.preset_value = 5;
        let p_c_bad = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                c_bad,
            ],
        )]);
        assert!(validate_program(&p_c_bad)
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // Valid D511, D8000 vs Invalid D9000 on FX3U MOV source
        for d_ok in ["D511", "D8000"] {
            let mut mv = LadderElement::new_fx_func(2, crate::ladder::FxFuncOp::Mov);
            mv.fx_func.as_mut().unwrap().args[0] = d_ok.to_string();
            mv.fx_func.as_mut().unwrap().args[1] = "D0".to_string();
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                    mv,
                ],
            )]);
            let report = validate_program(&p);
            assert!(report.can_compile(), "Expected '{d_ok}' to pass: {:?}", report.issues);
        }

        let mut mv_bad = LadderElement::new_fx_func(2, crate::ladder::FxFuncOp::Mov);
        mv_bad.fx_func.as_mut().unwrap().args[0] = "D9000".to_string();
        mv_bad.fx_func.as_mut().unwrap().args[1] = "D0".to_string();
        let p_d_bad = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                mv_bad,
            ],
        )]);
        assert!(validate_program(&p_d_bad)
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn r32_fx3u_timer_and_counter_preset_rules() {
        // TON 0 ms and 4_000_000 ms -> R32 ERROR
        for bad_ms in [0, 4_000_000] {
            let mut ton = LadderElement::default();
            ton.id = 2;
            ton.element_type = TypeTag::Ton;
            ton.name = "T0".to_string();
            ton.preset_value = bad_ms;
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                    ton,
                    LadderElement::new_coil(3, "Y0", "OUT", CoilMode::Normal),
                ],
            )]);
            let report = validate_program(&p);
            assert!(!report.can_compile(), "Expected TON {bad_ms}ms to fail R32");
            assert!(report
                .issues
                .iter()
                .any(|i| i.rule_id == "R32" && i.severity == ValidationSeverity::Error));
        }

        // TON 550 ms -> R32 WARNING (not multiple of 100ms, still compiles)
        let mut ton_warn = LadderElement::default();
        ton_warn.id = 2;
        ton_warn.element_type = TypeTag::Ton;
        ton_warn.name = "T0".to_string();
        ton_warn.preset_value = 550;
        let p_warn = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                ton_warn,
                LadderElement::new_coil(3, "Y0", "OUT", CoilMode::Normal),
            ],
        )]);
        let report_warn = validate_program(&p_warn);
        assert!(report_warn.can_compile());
        assert!(report_warn
            .issues
            .iter()
            .any(|i| i.rule_id == "R32" && i.severity == ValidationSeverity::Warning));

        // CTU 0 and 40000 -> R32 ERROR
        for bad_cnt in [0, 40_000] {
            let mut ctu = LadderElement::default();
            ctu.id = 2;
            ctu.element_type = TypeTag::Ctu;
            ctu.name = "C0".to_string();
            ctu.preset_value = bad_cnt;
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
                    ctu,
                ],
            )]);
            let report = validate_program(&p);
            assert!(!report.can_compile(), "Expected CTU {bad_cnt} to fail R32");
            assert!(report
                .issues
                .iter()
                .any(|i| i.rule_id == "R32" && i.severity == ValidationSeverity::Error));
        }
    }

    #[test]
    fn fx_func_validation_passes_defaults_and_rejects_bad_operands() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        // All 75 default FX3U instructions must validate cleanly
        for op in FxFuncOp::ALL {
            let mut elems = vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                LadderElement::new_fx_func(2, op),
            ];
            if op.is_inline_compare() {
                elems.push(LadderElement::new_coil(3, "Y0", "OUT", CoilMode::Normal));
            }
            let p = prog_with_rungs(vec![rung_with(0, elems)]);
            let rep = validate_program(&p);
            assert!(
                rep.can_compile(),
                "Default {:?} should validate cleanly, got: {:?}",
                op,
                rep.issues
            );
        }

        // Constant destination -> R27 ERROR
        let mut bad_const = LadderElement::new_fx_func(2, FxFuncOp::Mov);
        bad_const.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Mov,
            args: ["K10".into(), "K20".into(), "".into(), "".into(), "".into()],
        });
        let rep = validate_program(&prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                bad_const,
            ],
        )]));
        assert!(rep
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // Read-only input destination -> R26 ERROR
        let mut bad_ro = LadderElement::new_fx_func(2, FxFuncOp::Cmp);
        bad_ro.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Cmp,
            args: ["D0".into(), "D1".into(), "M8000".into(), "".into(), "".into()],
        });
        let rep_ro = validate_program(&prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                bad_ro,
            ],
        )]));
        assert!(rep_ro
            .issues
            .iter()
            .any(|i| i.rule_id == "R26" && i.severity == ValidationSeverity::Error));

        // SFWR count < 2 -> R27 ERROR
        let mut bad_fifo = LadderElement::new_fx_func(2, FxFuncOp::Sfwr);
        bad_fifo.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Sfwr,
            args: ["D0".into(), "D100".into(), "K1".into(), "".into(), "".into()],
        });
        let rep_fifo = validate_program(&prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                bad_fifo,
            ],
        )]));
        assert!(rep_fifo
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // ZRST inverted range -> R27 ERROR
        let mut bad_zrst = LadderElement::new_fx_func(2, FxFuncOp::Zrst);
        bad_zrst.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Zrst,
            args: ["D50".into(), "D10".into(), "".into(), "".into(), "".into()],
        });
        let rep_zrst = validate_program(&prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                bad_zrst,
            ],
        )]));
        assert!(rep_zrst
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // RS with non-register send buffer S -> R27 ERROR
        let mut bad_rs = LadderElement::new_fx_func(2, FxFuncOp::Rs);
        bad_rs.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Rs,
            args: ["K10".into(), "K8".into(), "D200".into(), "K16".into(), "".into()],
        });
        let rep_rs = validate_program(&prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                bad_rs,
            ],
        )]));
        assert!(rep_rs
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // ADPRW with invalid slave ID (> 247) and bad function code -> R27 ERROR
        let mut bad_adprw = LadderElement::new_fx_func(2, FxFuncOp::Adprw);
        bad_adprw.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Adprw,
            args: ["K250".into(), "H99".into(), "K0".into(), "K2".into(), "D10".into()],
        });
        let rep_adprw = validate_program(&prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                bad_adprw,
            ],
        )]));
        assert!(rep_adprw
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // ADPRW with constant destination D -> R27 ERROR
        let mut bad_adprw_dest = LadderElement::new_fx_func(2, FxFuncOp::Adprw);
        bad_adprw_dest.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Adprw,
            args: ["K1".into(), "H03".into(), "K0".into(), "K2".into(), "K99".into()],
        });
        let rep_adprw_dest = validate_program(&prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                bad_adprw_dest,
            ],
        )]));
        assert!(rep_adprw_dest
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn from_to_modbus_safety_guards() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        let run = |op: FxFuncOp, a0: &str, a1: &str, a2: &str, a3: &str| {
            let mut el = LadderElement::new_fx_func(2, op);
            el.fx_func = Some(FxFuncParams {
                op,
                args: [a0.into(), a1.into(), a2.into(), a3.into(), "".into()],
            });
            validate_program(&prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                    el,
                ],
            )]))
        };

        // TO K1537 K0 K30 K1 -> R26 Error (constant source for FC06 causes HardFault / wrong register)
        let rep_bad_to_const = run(FxFuncOp::To, "K1537", "K0", "K30", "K1");
        assert!(
            rep_bad_to_const
                .issues
                .iter()
                .any(|i| i.rule_id == "R26" && i.severity == ValidationSeverity::Error),
            "TO K1537 K0 K30 K1 should fail with R26 Error, got: {:?}",
            rep_bad_to_const.issues
        );

        // TO K1537 K0 D20 K1 -> 0 errors
        let rep_good_to = run(FxFuncOp::To, "K1537", "K0", "D20", "K1");
        assert_eq!(
            rep_good_to.error_count(),
            0,
            "TO K1537 K0 D20 K1 should have 0 errors, got: {:?}",
            rep_good_to.issues
        );

        // TO K1281 K0 K1 K1 (FC05 Coil ON) -> 0 errors
        let rep_good_coil = run(FxFuncOp::To, "K1281", "K0", "K1", "K1");
        assert_eq!(
            rep_good_coil.error_count(),
            0,
            "TO K1281 K0 K1 K1 should have 0 errors, got: {:?}",
            rep_good_coil.issues
        );

        // FROM K769 K0 D10 K2 -> 0 errors
        let rep_good_from = run(FxFuncOp::From, "K769", "K0", "D10", "K2");
        assert_eq!(
            rep_good_from.error_count(),
            0,
            "FROM K769 K0 D10 K2 should have 0 errors, got: {:?}",
            rep_good_from.issues
        );

        // FROM K769 K0 K10 K2 -> R26 Error
        let rep_bad_from = run(FxFuncOp::From, "K769", "K0", "K10", "K2");
        assert!(
            rep_bad_from
                .issues
                .iter()
                .any(|i| i.rule_id == "R26" && i.severity == ValidationSeverity::Error),
            "FROM K769 K0 K10 K2 should fail with R26 Error, got: {:?}",
            rep_bad_from.issues
        );

        // TO K9999 K0 D20 K1 -> R27 Error (invalid Modbus FC/Slave in m1)
        let rep_bad_m1 = run(FxFuncOp::To, "K9999", "K0", "D20", "K1");
        assert!(
            rep_bad_m1
                .issues
                .iter()
                .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error),
            "TO K9999 K0 D20 K1 should fail with R27 Error, got: {:?}",
            rep_bad_m1.issues
        );
    }

    #[test]
    fn phase4_validates_state_relays_c200_c255_and_kn_bit_devices() {
        use crate::ladder::{ContactMode, FxFuncOp, FxFuncParams};

        // Valid S0 contact & S4095 coil on FX3U
        let p_s_ok = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "S0", "S0", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "S4095", "S4095", CoilMode::SetLatch),
            ],
        )]);
        assert!(validate_program(&p_s_ok).can_compile());

        // Invalid S4096 on FX3U -> R27 Error
        let p_s_bad = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "S4096", "S4096", ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ],
        )]);
        assert!(validate_program(&p_s_bad)
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));

        // Valid MOV K4X0 D0, MOV K15 K4Y0, MOV K4M0 D10, MOV K1S0 D20
        for (src, dst) in [
            ("K4X0", "D0"),
            ("K15", "K4Y0"),
            ("K4M0", "D10"),
            ("K1S0", "D20"),
        ] {
            let mut mov = LadderElement::new_fx_func(2, FxFuncOp::Mov);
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
            let p = prog_with_rungs(vec![rung_with(
                0,
                vec![
                    LadderElement::new_contact(1, "M8000", "RUN", ContactMode::NormallyOpen),
                    mov,
                ],
            )]);
            let rep = validate_program(&p);
            assert!(
                rep.can_compile(),
                "MOV {} {} should be valid, got: {:?}",
                src,
                dst,
                rep.issues
            );
        }

        // Invalid MOV K1 K4X0 (writing to read-only input) -> R26 Error
        let mut bad_mov = LadderElement::new_fx_func(2, FxFuncOp::Mov);
        bad_mov.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Mov,
            args: [
                "K1".to_string(),
                "K4X0".to_string(),
                String::new(),
                String::new(),
                String::new(),
            ],
        });
        let p_bad = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(1, "M8000", "RUN", ContactMode::NormallyOpen),
                bad_mov,
            ],
        )]);
        assert!(validate_program(&p_bad)
            .issues
            .iter()
            .any(|i| i.rule_id == "R26" && i.severity == ValidationSeverity::Error));
    }

    #[test]
    fn fx1n_vs_fx3u_device_limits_and_r28_instruction_guard() {
        use crate::ladder::{FxFuncOp, FxFuncParams};

        let make_prog = |series: FxSeries, elems: Vec<LadderElement>| {
            let mut p = prog_with_rungs(vec![rung_with(0, elems)]);
            p.set_fx_series(series);
            p
        };

        // 1. X200, M1536, S1000 rejected on FX1N (R27), accepted on FX3U
        for dev in ["X200", "M1536", "S1000"] {
            let elems = vec![
                LadderElement::new_contact(1, dev, dev, ContactMode::NormallyOpen),
                LadderElement::new_coil(2, "Y0", "Y0", CoilMode::Normal),
            ];
            let rep_fx1n = validate_program(&make_prog(FxSeries::Fx1n, elems.clone()));
            assert!(!rep_fx1n.can_compile(), "FX1N must reject {dev}");
            assert!(
                rep_fx1n
                    .issues
                    .iter()
                    .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error && i.message.contains("FX1N")),
                "Expected R27 FX1N error for {dev}, got: {:?}",
                rep_fx1n.issues
            );

            let rep_fx3u = validate_program(&make_prog(FxSeries::Fx3u, elems));
            assert!(
                rep_fx3u.can_compile(),
                "FX3U must accept {dev}, got: {:?}",
                rep_fx3u.issues
            );
        }

        // 2. T256 rejected on FX1N (R27), accepted on FX3U
        let t256_elems = vec![
            LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
            LadderElement::new_ton(2, "T256", "T256", 1000),
        ];
        let rep_t_fx1n = validate_program(&make_prog(FxSeries::Fx1n, t256_elems.clone()));
        assert!(!rep_t_fx1n.can_compile());
        assert!(rep_t_fx1n
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));
        let rep_t_fx3u = validate_program(&make_prog(FxSeries::Fx3u, t256_elems));
        assert!(rep_t_fx3u.can_compile(), "FX3U must accept T256: {:?}", rep_t_fx3u.issues);

        // 3. P128 (CJ P128) rejected on FX1N (R27), accepted on FX3U
        let mut cj_p128 = LadderElement::new_fx_func(2, FxFuncOp::Cj);
        cj_p128.fx_func = Some(FxFuncParams {
            op: FxFuncOp::Cj,
            args: ["P128".into(), "".into(), "".into(), "".into(), "".into()],
        });
        let p128_elems = vec![
            LadderElement::new_contact(1, "X0", "IN", ContactMode::NormallyOpen),
            cj_p128,
        ];
        let rep_p_fx1n = validate_program(&make_prog(FxSeries::Fx1n, p128_elems.clone()));
        assert!(!rep_p_fx1n.can_compile());
        assert!(rep_p_fx1n
            .issues
            .iter()
            .any(|i| i.rule_id == "R27" && i.severity == ValidationSeverity::Error));
        let rep_p_fx3u = validate_program(&make_prog(FxSeries::Fx3u, p128_elems));
        assert!(rep_p_fx3u.can_compile(), "FX3U must accept P128: {:?}", rep_p_fx3u.issues);

        // 4. ADPRW and IVRD rejected on FX1N with R28 Error, accepted on FX3U
        for op in [FxFuncOp::Adprw, FxFuncOp::Ivrd] {
            let elems = vec![
                LadderElement::new_contact(1, "X0", "EN", ContactMode::NormallyOpen),
                LadderElement::new_fx_func(2, op),
            ];
            let rep_fx1n = validate_program(&make_prog(FxSeries::Fx1n, elems.clone()));
            assert!(!rep_fx1n.can_compile(), "FX1N must reject {:?}", op);
            let r28 = rep_fx1n
                .issues
                .iter()
                .find(|i| i.rule_id == "R28" && i.severity == ValidationSeverity::Error)
                .unwrap_or_else(|| panic!("Expected R28 error for {:?} on FX1N, got: {:?}", op, rep_fx1n.issues));
            assert!(r28.message.contains("FX1N"));
            if op == FxFuncOp::Adprw {
                assert!(r28.suggestion.contains("FROM/TO"));
            }

            let rep_fx3u = validate_program(&make_prog(FxSeries::Fx3u, elems));
            assert!(
                rep_fx3u.can_compile(),
                "FX3U must accept {:?}, got: {:?}",
                op,
                rep_fx3u.issues
            );
        }
    }

    #[test]
    fn r02_exempt_when_rung_has_output_with_coil_as_contact_in_branches() {
        // 1. Self-holding latch: Branch([[Contact(X0)], [Contact(Y0)]]) + Coil(Y0) -> 0 errors (no R02)
        let latch_br = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_contact(1, "X0", "START", ContactMode::NormallyOpen)],
                vec![LadderElement::new_contact(2, "Y0", "RUN", ContactMode::NormallyOpen)],
            ],
        );
        let p_latch = prog_with_rungs(vec![rung_with(
            0,
            vec![
                latch_br,
                LadderElement::new_coil(3, "Y0", "RUN", CoilMode::Normal),
            ],
        )]);
        let rep_latch = validate_program(&p_latch);
        assert!(
            rep_latch.can_compile() && rep_latch.error_count() == 0,
            "Self-holding latch should have 0 errors, got: {:?}",
            rep_latch.issues
        );
        assert!(!rep_latch.issues.iter().any(|i| i.rule_id == "R02"));

        // 2. Parallel output branch with coil-as-contact driving Coil and Ton:
        // Contact(Y0) + Branch([[Contact(M0), Coil(Y1)], [Contact(Y0), Ton(T0)]]) -> 0 errors (no R02, no R21)
        let parallel_out_br = LadderElement::new_branch(
            20,
            vec![
                vec![
                    LadderElement::new_contact(21, "M0", "M0", ContactMode::NormallyOpen),
                    LadderElement::new_coil(22, "Y1", "Y1", CoilMode::Normal),
                ],
                vec![
                    LadderElement::new_contact(23, "Y0", "RUN", ContactMode::NormallyOpen),
                    LadderElement::new_ton(24, "T0", "T0", 1000),
                ],
            ],
        );
        let p_parallel = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(25, "Y0", "RUN", ContactMode::NormallyOpen),
                parallel_out_br,
            ],
        )]);
        let rep_parallel = validate_program(&p_parallel);
        assert!(
            rep_parallel.can_compile() && rep_parallel.error_count() == 0,
            "Parallel output branch with Coil and Ton should have 0 errors, got: {:?}",
            rep_parallel.issues
        );
        assert!(!rep_parallel.issues.iter().any(|i| i.rule_id == "R02" || i.rule_id == "R21"));

        // 3. Parallel output branch with trailing Comment:
        // Contact(Y0) + Branch([[Coil(Y1), Comment("note")], [Coil(Y2)]]) -> 0 errors (no R02, no R21)
        let comment_out_br = LadderElement::new_branch(
            30,
            vec![
                vec![
                    LadderElement::new_coil(31, "Y1", "Y1", CoilMode::Normal),
                    LadderElement::new_comment(32, "note"),
                ],
                vec![LadderElement::new_coil(33, "Y2", "Y2", CoilMode::Normal)],
            ],
        );
        let p_comment = prog_with_rungs(vec![rung_with(
            0,
            vec![
                LadderElement::new_contact(34, "Y0", "RUN", ContactMode::NormallyOpen),
                comment_out_br,
            ],
        )]);
        let rep_comment = validate_program(&p_comment);
        assert!(
            rep_comment.can_compile() && rep_comment.error_count() == 0,
            "Parallel output branch with trailing Comment should have 0 errors, got: {:?}",
            rep_comment.issues
        );
        assert!(!rep_comment.issues.iter().any(|i| i.rule_id == "R02" || i.rule_id == "R21"));

        // 4. Mixed terminal branch: Branch([[Contact(X0), Coil(Y0)], [Contact(Y0)]])
        // -> emits R21 on the incomplete path, and does NOT emit false R02 since Coil(Y0) is present.
        let mixed_br = LadderElement::new_branch(
            40,
            vec![
                vec![
                    LadderElement::new_contact(41, "X0", "X0", ContactMode::NormallyOpen),
                    LadderElement::new_coil(42, "Y0", "Y0", CoilMode::Normal),
                ],
                vec![LadderElement::new_contact(43, "Y0", "Y0", ContactMode::NormallyOpen)],
            ],
        );
        let p_mixed = prog_with_rungs(vec![rung_with(0, vec![mixed_br])]);
        let rep_mixed = validate_program(&p_mixed);
        assert!(!rep_mixed.can_compile());
        assert!(
            rep_mixed
                .issues
                .iter()
                .any(|i| i.rule_id == "R21" && i.severity == ValidationSeverity::Error && i.element_ids.contains(&43)),
            "Expected R21 on incomplete path element 43, got: {:?}",
            rep_mixed.issues
        );
        assert!(
            !rep_mixed.issues.iter().any(|i| i.rule_id == "R02"),
            "Should NOT emit false R02 when Coil(Y0) is present in branch, got: {:?}",
            rep_mixed.issues
        );
    }

    #[test]
    fn r02_still_fires_when_rung_has_only_contacts_including_coil_address() {
        // 1. [Contact(Y0)] -> emits R02
        let p_single = prog_with_rungs(vec![rung_with(
            0,
            vec![LadderElement::new_contact(1, "Y0", "Y0", ContactMode::NormallyOpen)],
        )]);
        let rep_single = validate_program(&p_single);
        assert!(!rep_single.can_compile());
        assert!(
            rep_single
                .issues
                .iter()
                .any(|i| i.rule_id == "R02" && i.severity == ValidationSeverity::Error),
            "Expected R02 for rung with only Contact(Y0), got: {:?}",
            rep_single.issues
        );

        // 2. [Branch([[Contact(X0)], [Contact(Y0)]])] (no output anywhere) -> emits R02
        let br_only_contacts = LadderElement::new_branch(
            10,
            vec![
                vec![LadderElement::new_contact(2, "X0", "X0", ContactMode::NormallyOpen)],
                vec![LadderElement::new_contact(3, "Y0", "Y0", ContactMode::NormallyOpen)],
            ],
        );
        let p_branch = prog_with_rungs(vec![rung_with(0, vec![br_only_contacts])]);
        let rep_branch = validate_program(&p_branch);
        assert!(!rep_branch.can_compile());
        assert!(
            rep_branch
                .issues
                .iter()
                .any(|i| i.rule_id == "R02" && i.severity == ValidationSeverity::Error),
            "Expected R02 for branch with only contacts and no output, got: {:?}",
            rep_branch.issues
        );
    }
}
