use std::collections::HashMap;

use crate::ladder::{
    parse_int_literal, CoilMode, ContactMode, FxFuncOp, LadderElement, LadderProgram, TypeTag,
};

/// How an instruction or ladder element accesses a PLC device address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessKind {
    Read,
    Write,
    ReadWrite,
}

/// A single reference to a device address within a ladder rung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossRefUsage {
    pub rung_index: usize,
    pub element_id: u64,
    pub access: AccessKind,
    pub kind_label: String,
    pub is_normal_coil: bool,
}

/// Aggregated cross-reference entry for a single canonical PLC device address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossRefEntry {
    pub address: String,
    pub symbol: String,
    pub device_class: String,
    pub usages: Vec<CrossRefUsage>,
    pub read_count: usize,
    pub write_count: usize,
    pub has_double_coil: bool,
}

/// Complete cross-reference report for a `LadderProgram`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrossRefReport {
    pub entries: Vec<CrossRefEntry>,
    pub double_coil_count: usize,
}

/// Build a sorted Cross-Reference & Used-Devices report for `program`.
pub fn build_cross_reference(program: &LadderProgram) -> CrossRefReport {
    let mut map: HashMap<String, Vec<CrossRefUsage>> = HashMap::new();

    for (rung_index, rung) in program.rungs.iter().enumerate() {
        walk_elements(&rung.elements, rung_index, &mut map);
    }

    let mut entries: Vec<CrossRefEntry> = map
        .into_iter()
        .map(|(address, usages)| {
            let symbol = program
                .resolve_symbol(&address)
                .unwrap_or("")
                .to_string();
            let device_class = extract_device_class(&address);
            let read_count = usages
                .iter()
                .filter(|u| matches!(u.access, AccessKind::Read | AccessKind::ReadWrite))
                .count();
            let write_count = usages
                .iter()
                .filter(|u| matches!(u.access, AccessKind::Write | AccessKind::ReadWrite))
                .count();
            let has_double_coil = usages.iter().filter(|u| u.is_normal_coil).count() > 1;

            CrossRefEntry {
                address,
                symbol,
                device_class,
                usages,
                read_count,
                write_count,
                has_double_coil,
            }
        })
        .collect();

    entries.sort_by(|a, b| sort_key(&a.address).cmp(&sort_key(&b.address)));

    let double_coil_count = entries.iter().filter(|e| e.has_double_coil).count();

    CrossRefReport {
        entries,
        double_coil_count,
    }
}

fn walk_elements(
    elements: &[LadderElement],
    rung_index: usize,
    map: &mut HashMap<String, Vec<CrossRefUsage>>,
) {
    for elem in elements {
        match elem.element_type {
            TypeTag::Branch => {
                for path in &elem.branch_paths {
                    walk_elements(path, rung_index, map);
                }
            }
            TypeTag::Contact => {
                let kind_label = match elem.contact_mode {
                    ContactMode::NormallyOpen => "NO",
                    ContactMode::NormallyClosed => "NC",
                    ContactMode::RisingEdge => "↑",
                    ContactMode::FallingEdge => "↓",
                };
                record_usage(
                    map,
                    &elem.name,
                    CrossRefUsage {
                        rung_index,
                        element_id: elem.id,
                        access: AccessKind::Read,
                        kind_label: kind_label.to_string(),
                        is_normal_coil: false,
                    },
                );
            }
            TypeTag::Coil => {
                let (kind_label, is_normal_coil) = match elem.coil_mode {
                    CoilMode::Normal => ("OUT", true),
                    CoilMode::SetLatch => ("SET", false),
                    CoilMode::ResetUnlatch => ("RST", false),
                };
                record_usage(
                    map,
                    &elem.name,
                    CrossRefUsage {
                        rung_index,
                        element_id: elem.id,
                        access: AccessKind::Write,
                        kind_label: kind_label.to_string(),
                        is_normal_coil,
                    },
                );
            }
            TypeTag::Ton => {
                record_usage(
                    map,
                    &elem.name,
                    CrossRefUsage {
                        rung_index,
                        element_id: elem.id,
                        access: AccessKind::Write,
                        kind_label: "TON".to_string(),
                        is_normal_coil: false,
                    },
                );
            }
            TypeTag::Ctu => {
                record_usage(
                    map,
                    &elem.name,
                    CrossRefUsage {
                        rung_index,
                        element_id: elem.id,
                        access: AccessKind::Write,
                        kind_label: "CTU".to_string(),
                        is_normal_coil: false,
                    },
                );
            }
            TypeTag::FxFunc => {
                if let Some(ref fx) = elem.fx_func {
                    let active = fx.active_args();
                    let label = fx.op.mnemonic().to_string();
                    for (idx, raw_arg) in active.iter().enumerate() {
                        let arg = raw_arg.trim();
                        if arg.is_empty() || parse_int_literal(arg).is_some() {
                            continue;
                        }
                        let access = classify_fx_arg_access(fx.op, idx, active.len());
                        record_usage(
                            map,
                            arg,
                            CrossRefUsage {
                                rung_index,
                                element_id: elem.id,
                                access,
                                kind_label: label.clone(),
                                is_normal_coil: false,
                            },
                        );
                    }
                }
            }
            TypeTag::Comment | TypeTag::Wire | TypeTag::OpenCircuit => {}
        }
    }
}

fn classify_fx_arg_access(op: FxFuncOp, arg_idx: usize, active_len: usize) -> AccessKind {
    match op {
        // Inline contact comparisons: all operands are Read
        FxFuncOp::CmpEq
        | FxFuncOp::CmpGt
        | FxFuncOp::CmpLt
        | FxFuncOp::CmpNe
        | FxFuncOp::CmpLe
        | FxFuncOp::CmpGe => AccessKind::Read,

        // Read-modify-write on arg 0
        FxFuncOp::Inc
        | FxFuncOp::Dec
        | FxFuncOp::Incp
        | FxFuncOp::Decp
        | FxFuncOp::Dinc
        | FxFuncOp::Ddec
        | FxFuncOp::Neg
        | FxFuncOp::Swap
        | FxFuncOp::Rol
        | FxFuncOp::Ror
        | FxFuncOp::Alt
        | FxFuncOp::Altp => {
            if arg_idx == 0 {
                AccessKind::ReadWrite
            } else {
                AccessKind::Read
            }
        }

        // Pulse output: arg 0 is Write
        FxFuncOp::Pls | FxFuncOp::Plf => {
            if arg_idx == 0 {
                AccessKind::Write
            } else {
                AccessKind::Read
            }
        }

        // Exchange: both arg 0 and arg 1 are ReadWrite
        FxFuncOp::Xch => {
            if arg_idx == 0 || arg_idx == 1 {
                AccessKind::ReadWrite
            } else {
                AccessKind::Read
            }
        }

        // Zone reset: arg 0 and arg 1 define the reset range (Write)
        FxFuncOp::Zrst => {
            if arg_idx == 0 || arg_idx == 1 {
                AccessKind::Write
            } else {
                AccessKind::Read
            }
        }

        // Flow-control / read-only ops: no destination write
        FxFuncOp::Cj
        | FxFuncOp::Call
        | FxFuncOp::Sret
        | FxFuncOp::Fend
        | FxFuncOp::For
        | FxFuncOp::Next
        | FxFuncOp::Mcr
        | FxFuncOp::Stl
        | FxFuncOp::Ret => AccessKind::Read,

        // All other FNC instructions with a destination operand
        _ => {
            let dest_idx = op.primary_dest_arg_index();
            if dest_idx < active_len && arg_idx == dest_idx {
                AccessKind::Write
            } else {
                AccessKind::Read
            }
        }
    }
}

fn record_usage(
    map: &mut HashMap<String, Vec<CrossRefUsage>>,
    raw_addr: &str,
    usage: CrossRefUsage,
) {
    let canon = LadderProgram::canonical_address(raw_addr);
    if canon.is_empty() {
        return;
    }
    map.entry(canon).or_default().push(usage);
}

fn extract_device_class(canon_addr: &str) -> String {
    let prefix: String = canon_addr
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if prefix.is_empty() {
        "OTHER".to_string()
    } else {
        prefix
    }
}

fn sort_key(canon_addr: &str) -> (u8, usize, String) {
    let class = extract_device_class(canon_addr);
    let rank = match class.as_str() {
        "X" => 0,
        "Y" => 1,
        "M" => 2,
        "S" => 3,
        "T" => 4,
        "C" => 5,
        "D" => 6,
        _ => 7,
    };
    let num_str = &canon_addr[class.len()..];
    let num = match class.as_str() {
        "X" | "Y" => usize::from_str_radix(num_str, 8)
            .or_else(|_| num_str.parse::<usize>())
            .unwrap_or(usize::MAX),
        _ => num_str.parse::<usize>().unwrap_or(usize::MAX),
    };
    (rank, num, canon_addr.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::{FxFuncParams, Rung};

    fn make_contact(id: u64, name: &str, mode: ContactMode) -> LadderElement {
        LadderElement::new_contact(id, name, name, mode)
    }

    fn make_coil(id: u64, name: &str, mode: CoilMode) -> LadderElement {
        LadderElement::new_coil(id, name, name, mode)
    }

    fn make_fx(id: u64, op: FxFuncOp, args: &[&str]) -> LadderElement {
        let mut params = FxFuncParams::new(op);
        for (i, a) in args.iter().enumerate().take(5) {
            params.args[i] = (*a).to_string();
        }
        let mut e = LadderElement::new_fx_func(id, op);
        e.fx_func = Some(params);
        e
    }

    fn make_rung(id: usize, elements: Vec<LadderElement>) -> Rung {
        Rung {
            id,
            comment: String::new(),
            elements,
            is_energized: false,
        }
    }

    #[test]
    fn test_contacts_coils_and_sorting() {
        let mut prog = LadderProgram::default();
        prog.symbols.set_symbol("X0", "START_PB", None);
        prog.symbols.set_symbol("Y10", "MOTOR_2", None);

        let r0 = make_rung(
            1,
            vec![
                make_contact(10, "x00", ContactMode::NormallyOpen),
                make_contact(11, "X10", ContactMode::NormallyClosed),
                make_contact(12, "M0", ContactMode::RisingEdge),
                make_coil(13, "Y10", CoilMode::Normal),
            ],
        );
        let r1 = make_rung(
            2,
            vec![
                make_contact(20, "X2", ContactMode::FallingEdge),
                make_coil(21, "Y2", CoilMode::SetLatch),
                make_coil(22, "Y2", CoilMode::ResetUnlatch),
            ],
        );
        prog.rungs = vec![r0, r1];

        let report = build_cross_reference(&prog);
        assert_eq!(report.double_coil_count, 0);

        let addrs: Vec<&str> = report.entries.iter().map(|e| e.address.as_str()).collect();
        // Octal order: X0 (0), X2 (2), X10 (8), Y2 (2), Y10 (8), M0
        assert_eq!(addrs, vec!["X0", "X2", "X10", "Y2", "Y10", "M0"]);

        let x0 = report.entries.iter().find(|e| e.address == "X0").unwrap();
        assert_eq!(x0.symbol, "START_PB");
        assert_eq!(x0.read_count, 1);
        assert_eq!(x0.write_count, 0);
        assert_eq!(x0.usages[0].kind_label, "NO");

        let y2 = report.entries.iter().find(|e| e.address == "Y2").unwrap();
        assert_eq!(y2.write_count, 2);
        assert!(!y2.has_double_coil); // SET + RST is NOT a double normal coil
    }

    #[test]
    fn test_double_coil_detection() {
        let mut prog = LadderProgram::default();
        prog.rungs = vec![
            make_rung(
                1,
                vec![
                    make_contact(1, "X0", ContactMode::NormallyOpen),
                    make_coil(2, "Y0", CoilMode::Normal),
                ],
            ),
            make_rung(
                2,
                vec![
                    make_contact(3, "X1", ContactMode::NormallyOpen),
                    make_coil(4, "Y00", CoilMode::Normal),
                ],
            ),
        ];

        let report = build_cross_reference(&prog);
        assert_eq!(report.double_coil_count, 1);
        let y0 = report.entries.iter().find(|e| e.address == "Y0").unwrap();
        assert!(y0.has_double_coil);
        assert_eq!(y0.write_count, 2);
        assert_eq!(y0.usages.len(), 2);
    }

    #[test]
    fn test_branches_timers_and_counters() {
        let branch = LadderElement::new_branch(
            100,
            vec![
                vec![make_contact(101, "X0", ContactMode::NormallyOpen)],
                vec![make_contact(102, "Y0", ContactMode::NormallyOpen)],
            ],
        );

        let ton = LadderElement::new_ton(103, "T0", "T0", 1000);
        let ctu = LadderElement::new_ctu(104, "C0", "C0", 5);

        let mut prog = LadderProgram::default();
        prog.rungs = vec![make_rung(
            1,
            vec![branch, ton, ctu, make_coil(105, "Y0", CoilMode::Normal)],
        )];

        let report = build_cross_reference(&prog);
        let y0 = report.entries.iter().find(|e| e.address == "Y0").unwrap();
        assert_eq!(y0.read_count, 1);
        assert_eq!(y0.write_count, 1);
        assert!(!y0.has_double_coil);

        let t0 = report.entries.iter().find(|e| e.address == "T0").unwrap();
        assert_eq!(t0.write_count, 1);
        assert_eq!(t0.usages[0].kind_label, "TON");

        let c0 = report.entries.iter().find(|e| e.address == "C0").unwrap();
        assert_eq!(c0.write_count, 1);
        assert_eq!(c0.usages[0].kind_label, "CTU");
    }

    #[test]
    fn test_fx_func_instructions() {
        let mut prog = LadderProgram::default();
        prog.rungs = vec![make_rung(
            1,
            vec![
                // CMP= D0 K10 -> D0 Read, K10 skipped
                make_fx(1, FxFuncOp::CmpEq, &["D0", "K10"]),
                // MOV K100 D1 -> K100 skipped, D1 Write
                make_fx(2, FxFuncOp::Mov, &["K100", "D1"]),
                // ADD D1 D2 D3 -> D1 Read, D2 Read, D3 Write
                make_fx(3, FxFuncOp::Add, &["D1", "D2", "D3"]),
                // INC D4 -> D4 ReadWrite
                make_fx(4, FxFuncOp::Inc, &["D4"]),
            ],
        )];

        let report = build_cross_reference(&prog);
        let addrs: Vec<&str> = report.entries.iter().map(|e| e.address.as_str()).collect();
        assert_eq!(addrs, vec!["D0", "D1", "D2", "D3", "D4"]);

        let d0 = report.entries.iter().find(|e| e.address == "D0").unwrap();
        assert_eq!(d0.read_count, 1);
        assert_eq!(d0.write_count, 0);

        let d1 = report.entries.iter().find(|e| e.address == "D1").unwrap();
        assert_eq!(d1.read_count, 1);
        assert_eq!(d1.write_count, 1);

        let d2 = report.entries.iter().find(|e| e.address == "D2").unwrap();
        assert_eq!(d2.read_count, 1);
        assert_eq!(d2.write_count, 0);

        let d3 = report.entries.iter().find(|e| e.address == "D3").unwrap();
        assert_eq!(d3.read_count, 0);
        assert_eq!(d3.write_count, 1);

        let d4 = report.entries.iter().find(|e| e.address == "D4").unwrap();
        assert_eq!(d4.read_count, 1);
        assert_eq!(d4.write_count, 1);
        assert_eq!(d4.usages[0].access, AccessKind::ReadWrite);
    }
}
