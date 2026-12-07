use fxladder_core::{CoilMode, ContactMode, FxFuncOp, LadderElement, TypeTag};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTool {
    Select,
    Pan,
    Comment,
    ContactNo,
    ContactNc,
    ContactRising,
    ContactFalling,
    CoilNormal,
    CoilSet,
    CoilReset,
    Ton,
    Ctu,
    FxFunc(FxFuncOp),
    Wire,
    Branch,
}

impl ActiveTool {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Pan => "Pan Canvas",
            Self::Comment => "Comment",
            Self::ContactNo => "Contact (NO) —[ ]—",
            Self::ContactNc => "Contact (NC) —[/]—",
            Self::ContactRising => "LDP — Rising Edge Contact —[↑]—",
            Self::ContactFalling => "LDF — Falling Edge Contact —[↓]—",
            Self::CoilNormal => "Coil (OUT) —( )—",
            Self::CoilSet => "Set Coil (SET) —(S)—",
            Self::CoilReset => "Reset Coil (RST) —(R)—",
            Self::Ton => "TON Timer (T0–T255)",
            Self::Ctu => "CTU Counter (C0–C199)",
            Self::FxFunc(op) => match op {
                FxFuncOp::Mov => "MOV — Move 16-bit",
                FxFuncOp::Dmov => "DMOV — Move 32-bit",
                FxFuncOp::Movp => "MOVP — Move Pulse",
                FxFuncOp::Bmov => "BMOV — Block Move",
                FxFuncOp::Fmov => "FMOV — Fill Move",
                FxFuncOp::Xch => "XCH — Exchange",
                FxFuncOp::Zrst => "ZRST — Zone Reset",
                FxFuncOp::Bcd => "BCD — BIN to BCD (FNC 18)",
                FxFuncOp::Bin => "BIN — BCD to BIN (FNC 19)",
                FxFuncOp::Swap => "SWAP — Byte Swap (FNC 147)",
                FxFuncOp::Cmp => "CMP — Compare",
                FxFuncOp::Dcmp => "DCMP — Compare 32-bit (FNC 10)",
                FxFuncOp::Zcp => "ZCP — Zone Compare",
                FxFuncOp::CmpEq => "= — Contact Compare Equal (LD= / AND= / OR=, FNC 224/232/240)",
                FxFuncOp::CmpGt => "> — Contact Compare Greater (LD> / AND> / OR>, FNC 225/233/241)",
                FxFuncOp::CmpLt => "< — Contact Compare Less (LD< / AND< / OR<, FNC 226/234/242)",
                FxFuncOp::CmpNe => "<> — Contact Compare Not Equal (LD<> / AND<> / OR<>, FNC 228/236/244)",
                FxFuncOp::CmpLe => "<= — Contact Compare Less/Equal (LD<= / AND<= / OR<=, FNC 229/237/245)",
                FxFuncOp::CmpGe => ">= — Contact Compare Greater/Equal (LD>= / AND>= / OR>=, FNC 230/238/246)",
                FxFuncOp::Add => "ADD — Add 16-bit",
                FxFuncOp::Sub => "SUB — Subtract 16-bit",
                FxFuncOp::Mul => "MUL — Multiply",
                FxFuncOp::Div => "DIV — Divide",
                FxFuncOp::Inc => "INC — Increment",
                FxFuncOp::Dec => "DEC — Decrement",
                FxFuncOp::Incp => "INCP — Increment Pulse",
                FxFuncOp::Decp => "DECP — Decrement Pulse",
                FxFuncOp::Dadd => "DADD — Add 32-bit (FNC 20)",
                FxFuncOp::Dsub => "DSUB — Subtract 32-bit (FNC 21)",
                FxFuncOp::Dmul => "DMUL — Multiply 32-bit (FNC 22)",
                FxFuncOp::Ddiv => "DDIV — Divide 32-bit (FNC 23)",
                FxFuncOp::Dinc => "DINC — Increment 32-bit (FNC 24)",
                FxFuncOp::Ddec => "DDEC — Decrement 32-bit (FNC 25)",
                FxFuncOp::Neg => "NEG — Negate 16-bit (FNC 29)",
                FxFuncOp::Wand => "WAND — Bitwise AND",
                FxFuncOp::Wor => "WOR — Bitwise OR",
                FxFuncOp::Wxor => "WXOR — Bitwise XOR",
                FxFuncOp::Rol => "ROL — Rotate Left",
                FxFuncOp::Ror => "ROR — Rotate Right",
                FxFuncOp::Alt => "ALT — Alternate Bit (FNC 66)",
                FxFuncOp::Altp => "ALTP — Alternate Bit Pulse (FNC 66)",
                FxFuncOp::Deco => "DECO — Decode (FNC 41)",
                FxFuncOp::Enco => "ENCO — Encode (FNC 42)",
                FxFuncOp::Pls => "PLS — Rising-Edge Pulse Output (FNC 216)",
                FxFuncOp::Plf => "PLF — Falling-Edge Pulse Output (FNC 217)",
                FxFuncOp::Sfwr => "SFWR — FIFO Write",
                FxFuncOp::Sfrd => "SFRD — FIFO Read",
                FxFuncOp::Sftr => "SFTR — Bit Shift Right (FNC 34)",
                FxFuncOp::Sftl => "SFTL — Bit Shift Left (FNC 35)",
                FxFuncOp::Cj => "CJ — Conditional Jump (FNC 0)",
                FxFuncOp::Call => "CALL — Call Subroutine (FNC 1)",
                FxFuncOp::Sret => "SRET — Subroutine Return (FNC 2)",
                FxFuncOp::Fend => "FEND — Main Routine End (FNC 6)",
                FxFuncOp::For => "FOR — Start Loop (FNC 8)",
                FxFuncOp::Next => "NEXT — End Loop (FNC 9)",
                FxFuncOp::Mc => "MC — Master Control Start (FNC 218)",
                FxFuncOp::Mcr => "MCR — Master Control Reset (FNC 219)",
                FxFuncOp::Stl => "STL — Step Ladder Start (FNC 220)",
                FxFuncOp::Ret => "RET — Step Ladder Return (FNC 221)",
                FxFuncOp::Plsy => "PLSY — Pulse Output (FNC 57)",
                FxFuncOp::Pwm => "PWM — PWM Output (FNC 58)",
                FxFuncOp::Plsr => "PLSR — Pulse Output w/ Ramp (FNC 59)",
                FxFuncOp::Zrn => "ZRN — Zero Return / Homing (FNC 156)",
                FxFuncOp::Drvi => "DRVI — Relative Positioning (FNC 158)",
                FxFuncOp::Drva => "DRVA — Absolute Positioning (FNC 159)",
                FxFuncOp::Trd => "TRD — Read RTC Clock (FNC 166)",
                FxFuncOp::Twr => "TWR — Write RTC Clock (FNC 167)",
                FxFuncOp::From => "FROM — Modbus Master Read (FNC 78)",
                FxFuncOp::To => "TO — Modbus Master Write (FNC 79)",
                FxFuncOp::Rs => "RS — Serial RS-485 (FNC 80)",
                FxFuncOp::Adprw => "ADPRW — Modbus RTU Master (FNC 276)",
                FxFuncOp::Ivck => "IVCK — Inverter Check (FNC 270)",
                FxFuncOp::Ivdr => "IVDR — Inverter Drive Control (FNC 271)",
                FxFuncOp::Ivrd => "IVRD — Inverter Param Read (FNC 272)",
                FxFuncOp::Ivwr => "IVWR — Inverter Param Write (FNC 273)",
            },
            Self::Wire => "Wire",
            Self::Branch => "Parallel Branch",
        }
    }

    pub fn element_type(&self) -> Option<TypeTag> {
        match self {
            Self::Comment => Some(TypeTag::Comment),
            Self::ContactNo
            | Self::ContactNc
            | Self::ContactRising
            | Self::ContactFalling => Some(TypeTag::Contact),
            Self::CoilNormal | Self::CoilSet | Self::CoilReset => Some(TypeTag::Coil),
            Self::Ton => Some(TypeTag::Ton),
            Self::Ctu => Some(TypeTag::Ctu),
            Self::FxFunc(_) => Some(TypeTag::FxFunc),
            Self::Wire => Some(TypeTag::Wire),
            Self::Branch => Some(TypeTag::Branch),
            Self::Select | Self::Pan => None,
        }
    }

    pub fn create_default_element(&self, id: u64) -> Option<LadderElement> {
        match self {
            Self::Comment => Some(LadderElement::new_comment(id, "COMMENT")),
            Self::ContactNo => {
                Some(LadderElement::new_contact(id, "X0", "START_PB", ContactMode::NormallyOpen))
            }
            Self::ContactNc => {
                Some(LadderElement::new_contact(id, "X1", "STOP_PB", ContactMode::NormallyClosed))
            }
            Self::ContactRising => {
                Some(LadderElement::new_contact(id, "X0", "EDGE_UP", ContactMode::RisingEdge))
            }
            Self::ContactFalling => {
                Some(LadderElement::new_contact(id, "X0", "EDGE_DN", ContactMode::FallingEdge))
            }
            Self::CoilNormal => {
                Some(LadderElement::new_coil(id, "Y0", "MOTOR_RUN", CoilMode::Normal))
            }
            Self::CoilSet => {
                Some(LadderElement::new_coil(id, "Y0", "MOTOR_RUN", CoilMode::SetLatch))
            }
            Self::CoilReset => {
                Some(LadderElement::new_coil(id, "Y0", "MOTOR_RUN", CoilMode::ResetUnlatch))
            }
            Self::Ton => Some(LadderElement::new_ton(id, "T0", "TIMER_DELAY", 1000)),
            Self::Ctu => Some(LadderElement::new_ctu(id, "C0", "COUNTER_UP", 10)),
            Self::FxFunc(op) => Some(LadderElement::new_fx_func(id, *op)),
            Self::Wire => Some(LadderElement::new_wire(id)),
            Self::Branch => Some(LadderElement::new_branch(
                id,
                vec![
                    vec![LadderElement::new_contact(
                        id + 1,
                        "X0",
                        "START_PB",
                        ContactMode::NormallyOpen,
                    )],
                    vec![LadderElement::new_contact(
                        id + 2,
                        "Y0",
                        "MOTOR_RUN",
                        ContactMode::NormallyOpen,
                    )],
                ],
            )),
            Self::Select | Self::Pan => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fx3u_tools_create_valid_default_elements() {
        let tools = [
            (ActiveTool::ContactNo, TypeTag::Contact),
            (ActiveTool::ContactNc, TypeTag::Contact),
            (ActiveTool::ContactRising, TypeTag::Contact),
            (ActiveTool::ContactFalling, TypeTag::Contact),
            (ActiveTool::CoilNormal, TypeTag::Coil),
            (ActiveTool::CoilSet, TypeTag::Coil),
            (ActiveTool::CoilReset, TypeTag::Coil),
            (ActiveTool::Ton, TypeTag::Ton),
            (ActiveTool::Ctu, TypeTag::Ctu),
            (ActiveTool::Branch, TypeTag::Branch),
            (ActiveTool::Wire, TypeTag::Wire),
            (ActiveTool::Comment, TypeTag::Comment),
        ];

        for (idx, (tool, expected_tag)) in tools.iter().enumerate() {
            assert_eq!(tool.element_type(), Some(*expected_tag));
            let el = tool
                .create_default_element(100 + idx as u64)
                .expect("tool should create default element");
            assert_eq!(el.element_type, *expected_tag);
            assert!(!tool.name().is_empty());
        }

        // Verify all 24 FX3U Applied Instructions
        for (idx, op) in FxFuncOp::ALL.iter().enumerate() {
            let tool = ActiveTool::FxFunc(*op);
            assert_eq!(tool.element_type(), Some(TypeTag::FxFunc));
            assert!(!tool.name().is_empty());
            let el = tool
                .create_default_element(200 + idx as u64)
                .expect("FxFunc tool should create default element");
            assert_eq!(el.element_type, TypeTag::FxFunc);
            let fx = el.fx_func.as_ref().expect("fx_func params must be present");
            assert_eq!(fx.op, *op);
            assert!(!fx.format_instruction().is_empty());
        }

        assert!(ActiveTool::Select.element_type().is_none());
        assert!(ActiveTool::Select.create_default_element(1).is_none());
        assert!(ActiveTool::Pan.element_type().is_none());
        assert!(ActiveTool::Pan.create_default_element(2).is_none());

        let no = ActiveTool::ContactNo.create_default_element(10).unwrap();
        assert_eq!(no.name, "X0");
        assert_eq!(no.contact_mode, ContactMode::NormallyOpen);

        let nc = ActiveTool::ContactNc.create_default_element(11).unwrap();
        assert_eq!(nc.name, "X1");
        assert_eq!(nc.contact_mode, ContactMode::NormallyClosed);

        let coil = ActiveTool::CoilNormal.create_default_element(12).unwrap();
        assert_eq!(coil.name, "Y0");
        assert_eq!(coil.coil_mode, CoilMode::Normal);

        let set = ActiveTool::CoilSet.create_default_element(13).unwrap();
        assert_eq!(set.coil_mode, CoilMode::SetLatch);

        let rst = ActiveTool::CoilReset.create_default_element(14).unwrap();
        assert_eq!(rst.coil_mode, CoilMode::ResetUnlatch);

        let ton = ActiveTool::Ton.create_default_element(15).unwrap();
        assert_eq!(ton.name, "T0");
        assert_eq!(ton.preset_value, 1000);

        let ctu = ActiveTool::Ctu.create_default_element(16).unwrap();
        assert_eq!(ctu.name, "C0");
        assert_eq!(ctu.preset_value, 10);
    }
}
