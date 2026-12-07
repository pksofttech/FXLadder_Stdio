use fxladder_core::{
    compile_ladder_to_fx, validate_program, CoilMode, ContactMode, Document, FxSeries, IlParser,
    InsertPosition, LadderElement, LadderProgram, SimState, TypeTag, FX1N_HARDWARE_NAME,
    FX3U_HARDWARE_NAME,
};

#[test]
fn test_demo_program_logic_latch() {
    let mut doc = Document::default();
    doc.simulator.state = SimState::Running;

    // Initially: Motor Y0 should be false
    doc.step_simulation(10);
    assert_eq!(doc.simulator.get_var_value("Y0"), false);

    // Press Start button X0 (momentary)
    doc.simulator.set_input("X0", true);
    doc.step_simulation(10);
    // Motor Y0 should now be ENERGIZED (true)
    assert_eq!(doc.simulator.get_var_value("Y0"), true);
    assert_eq!(doc.simulator.get_var_value("Y1"), true); // Running lamp follows Y0

    // Release Start button X0
    doc.simulator.set_input("X0", false);
    doc.step_simulation(10);
    // Motor Y0 must remain LATCHED ON via parallel contact!
    assert_eq!(doc.simulator.get_var_value("Y0"), true);

    // Press Stop button X1 (NC opening breaks circuit)
    doc.simulator.set_input("X1", true);
    doc.step_simulation(10);
    // Motor Y0 must drop out (turn OFF)
    assert_eq!(doc.simulator.get_var_value("Y0"), false);

    // Release Stop button
    doc.simulator.set_input("X1", false);
    doc.step_simulation(10);
    // Motor should stay OFF until Start is pressed again
    assert_eq!(doc.simulator.get_var_value("Y0"), false);
}

#[test]
fn test_undo_redo_stack() {
    let mut doc = Document::default();
    let initial_rungs = doc.program.rungs.len();
    assert!(!doc.can_undo());
    assert!(!doc.can_redo());

    // Add a new rung
    doc.add_rung();
    assert_eq!(doc.program.rungs.len(), initial_rungs + 1);
    assert!(doc.can_undo());

    // Undo adding the rung
    assert!(doc.undo());
    assert_eq!(doc.program.rungs.len(), initial_rungs);
    assert!(doc.can_redo());

    // Redo adding the rung
    assert!(doc.redo());
    assert_eq!(doc.program.rungs.len(), initial_rungs + 1);
}

#[test]
fn test_cross_rung_move_element() {
    let mut doc = Document::default();
    doc.selected_rung_idx = Some(0);
    let new_id = doc.program.alloc_id();
    doc.insert_element(
        LadderElement::new_contact(new_id, "X2", "SENSOR_A", ContactMode::NormallyOpen),
        InsertPosition::AppendRung,
    );

    // Move element `new_id` from Rung 0 to Rung 1 (cross-rung Drag & Drop)
    let moved = doc.move_element(new_id, 1, None, InsertPosition::AppendRung);
    assert!(moved);
    assert_eq!(doc.selected_rung_idx, Some(1));
    assert_eq!(doc.selected_element_id, Some(new_id));
    assert!(doc.program.rungs[1].elements.iter().any(|e| e.id == new_id));
    assert!(!doc.program.rungs[0].elements.iter().any(|e| e.id == new_id));

    // Undo the cross-rung move and verify it returns to Rung 0
    assert!(doc.undo());
    assert!(doc.program.rungs[0].elements.iter().any(|e| e.id == new_id));
    assert!(!doc.program.rungs[1].elements.iter().any(|e| e.id == new_id));
}


#[test]
fn test_box_selection_and_deselect() {
    let mut doc = Document::default();
    let id_a = doc.program.rungs[1].elements[0].id;
    let id_b = doc.program.rungs[1].elements[1].id;

    // Marquee box selection of 2 elements
    doc.set_box_selection(&[(1, id_a), (1, id_b)], false);
    assert_eq!(doc.selected_element_ids.len(), 2);
    assert!(doc.is_element_selected(id_a));
    assert!(doc.is_element_selected(id_b));

    // Clicking empty space clears selection
    doc.clear_element_selection();
    assert!(doc.selected_element_id.is_none());
    assert!(doc.selected_element_ids.is_empty());

    // Re-select and batch delete
    doc.set_box_selection(&[(1, id_a), (1, id_b)], false);
    doc.delete_selected_element();
    assert!(doc.program.rungs[1].elements.is_empty());
    assert!(doc.selected_element_ids.is_empty());

    // Single Undo restores both deleted elements
    assert!(doc.undo());
    assert_eq!(doc.program.rungs[1].elements.len(), 2);
}

#[test]
fn test_drag_drop_toolbar_elements() {
    let mut doc = Document::default();
    doc.selected_rung_idx = Some(0);

    // 1. Drop a new contact via Left of existing contact
    let existing_id = doc.program.rungs[0].elements[0].id;
    doc.selected_element_id = Some(existing_id);
    let new_contact_id = doc.program.alloc_id();
    doc.insert_element(
        LadderElement::new_contact(new_contact_id, "X10", "SENSOR_X", ContactMode::NormallyOpen),
        InsertPosition::Left,
    );
    assert_eq!(doc.program.rungs[0].elements[0].id, new_contact_id);

    // 2. Drop a parallel element below the new contact
    doc.selected_element_id = Some(new_contact_id);
    let par_id = doc.program.alloc_id();
    doc.insert_element(
        LadderElement::new_contact(par_id, "X11", "BYPASS", ContactMode::NormallyOpen),
        InsertPosition::BottomParallel,
    );
    assert_eq!(doc.program.rungs[0].elements[0].element_type, fxladder_core::TypeTag::Branch);
    assert_eq!(doc.program.rungs[0].elements[0].branch_paths.len(), 2);

    // 3. Drop an element appending to Rung (Contact before terminal Coil, valid under STRICT_EDITOR R08/R30)
    let append_id = doc.program.alloc_id();
    doc.selected_rung_idx = Some(0);
    doc.insert_element(
        LadderElement::new_contact(append_id, "X12", "INTERLOCK", ContactMode::NormallyOpen),
        InsertPosition::AppendRung,
    );
    assert!(doc.program.rungs[0].elements.iter().any(|e| e.id == append_id));

    // 4. Undo and Redo operations
    assert!(doc.undo());
    assert!(!doc.program.rungs[0].elements.iter().any(|e| e.id == append_id));
    assert!(doc.redo());
    assert!(doc.program.rungs[0].elements.iter().any(|e| e.id == append_id));
}

#[test]
fn test_contact_styles_and_serialization() {
    use fxladder_core::{ContactStyle, LadderElement};

    // 1. Verify all 5 styles exist and have descriptions
    assert_eq!(ContactStyle::ALL.len(), 5);
    for st in ContactStyle::ALL {
        assert!(!st.label().is_empty());
        assert!(!st.short_name().is_empty());
        assert!(!st.description().is_empty());
    }

    // 2. Verify Document default
    let doc = Document::default();
    assert_eq!(doc.contact_style, ContactStyle::IecStandard);

    // 3. Verify per-element override and inheritance
    let mut elem = LadderElement::new_contact(1, "X001", "START", fxladder_core::ContactMode::NormallyOpen);
    assert_eq!(elem.contact_style, None); // Inherit by default

    elem.contact_style = Some(ContactStyle::PushButton);
    assert_eq!(elem.contact_style, Some(ContactStyle::PushButton));

    // 4. Test JSON serialization and deserialization
    let json_str = serde_json::to_string(&elem).expect("serialize element");
    assert!(json_str.contains("PushButton"));

    let deserialized: LadderElement = serde_json::from_str(&json_str).expect("deserialize element");
    assert_eq!(deserialized.contact_style, Some(ContactStyle::PushButton));

    // 5. Backward compatibility: JSON missing contact_style field defaults to None
    let mut default_elem = LadderElement::new_contact(99, "X002", "START", fxladder_core::ContactMode::NormallyOpen);
    default_elem.contact_style = Some(ContactStyle::DinEuropean);
    let mut json_val: serde_json::Value = serde_json::to_value(&default_elem).unwrap();
    json_val.as_object_mut().unwrap().remove("contact_style");
    let legacy_elem: LadderElement = serde_json::from_value(json_val).expect("deserialize legacy element");
    assert_eq!(legacy_elem.contact_style, None);
}

#[test]
fn test_coil_styles_and_serialization() {
    use fxladder_core::{CoilMode, CoilStyle, LadderElement};

    // 1. Verify all 5 styles exist and have descriptions
    assert_eq!(CoilStyle::ALL.len(), 5);
    for st in CoilStyle::ALL {
        assert!(!st.label().is_empty());
        assert!(!st.short_name().is_empty());
        assert!(!st.description().is_empty());
    }

    // 2. Verify Document default
    let mut doc = Document::default();
    assert_eq!(doc.coil_style, CoilStyle::IecParentheses);

    doc.coil_style = CoilStyle::CircleRelay;
    assert_eq!(doc.coil_style, CoilStyle::CircleRelay);

    // 3. Verify per-element override and inheritance
    let mut elem = LadderElement::new_coil(1, "Y001", "PUMP_VALVE", CoilMode::Normal);
    assert_eq!(elem.coil_style, None); // Inherit global theme by default

    elem.coil_style = Some(CoilStyle::SolenoidValve);
    assert_eq!(elem.coil_style, Some(CoilStyle::SolenoidValve));

    // 4. Test JSON serialization and deserialization of element
    let json_str = serde_json::to_string(&elem).expect("serialize coil element");
    assert!(json_str.contains("SolenoidValve"));

    let deserialized: LadderElement = serde_json::from_str(&json_str).expect("deserialize coil element");
    assert_eq!(deserialized.coil_style, Some(CoilStyle::SolenoidValve));

    // 5. Test JSON serialization and deserialization of Document
    let doc_json = serde_json::to_string(&doc).expect("serialize document");
    assert!(doc_json.contains("CircleRelay"));
    let deserialized_doc: Document = serde_json::from_str(&doc_json).expect("deserialize document");
    assert_eq!(deserialized_doc.coil_style, CoilStyle::CircleRelay);

    // 6. Backward compatibility: JSON missing coil_style field defaults to None for element and IecParentheses for doc
    let mut default_elem = LadderElement::new_coil(99, "Y002", "LIGHT", CoilMode::Normal);
    default_elem.coil_style = Some(CoilStyle::PilotLight);
    let mut json_val: serde_json::Value = serde_json::to_value(&default_elem).unwrap();
    json_val.as_object_mut().unwrap().remove("coil_style");
    let legacy_elem: LadderElement = serde_json::from_value(json_val).expect("deserialize legacy coil element");
    assert_eq!(legacy_elem.coil_style, None);

    let mut doc_val: serde_json::Value = serde_json::to_value(&doc).unwrap();
    doc_val.as_object_mut().unwrap().remove("coil_style");
    let legacy_doc: Document = serde_json::from_value(doc_val).expect("deserialize legacy doc");
    assert_eq!(legacy_doc.coil_style, CoilStyle::IecParentheses);
}

#[test]
fn test_unified_schematic_style() {
    use fxladder_core::{CoilStyle, ContactStyle, Document, SchematicStyle};

    let mut doc = Document::default();
    assert_eq!(doc.schematic_style, SchematicStyle::IecStandard);
    assert_eq!(doc.contact_style, ContactStyle::IecStandard);
    assert_eq!(doc.coil_style, CoilStyle::IecParentheses);

    // Change to JIC / NEMA
    doc.set_schematic_style(SchematicStyle::JicNema);
    assert_eq!(doc.schematic_style, SchematicStyle::JicNema);
    assert_eq!(doc.contact_style, ContactStyle::JicSchematic);
    assert_eq!(doc.coil_style, CoilStyle::NemaBox);

    // Change to DIN European / JIS
    doc.set_schematic_style(SchematicStyle::DinEuropean);
    assert_eq!(doc.schematic_style, SchematicStyle::DinEuropean);
    assert_eq!(doc.contact_style, ContactStyle::DinEuropean);
    assert_eq!(doc.coil_style, CoilStyle::CircleRelay);

    // Change to Panel Devices (Push Button & Pilot Lamp)
    doc.set_schematic_style(SchematicStyle::PushBtnPilot);
    assert_eq!(doc.schematic_style, SchematicStyle::PushBtnPilot);
    assert_eq!(doc.contact_style, ContactStyle::PushButton);
    assert_eq!(doc.coil_style, CoilStyle::PilotLight);

    // Test JSON Serialization
    let json_str = serde_json::to_string(&doc).expect("serialize doc");
    assert!(json_str.contains("PushBtnPilot"));
    let deserialized: Document = serde_json::from_str(&json_str).expect("deserialize doc");
    assert_eq!(deserialized.schematic_style, SchematicStyle::PushBtnPilot);
}

#[test]
fn test_group_selection_parallel_and_series_insertion() {
    use fxladder_core::{ContactMode, Document, LadderElement, TypeTag};

    let mut doc = Document::new_empty();

    // 1. Set up a rung with 3 contacts: [X00, X01, X02]
    let id1 = 1;
    let id2 = 2;
    let id3 = 3;
    let elem1 = LadderElement::new_contact(id1, "X00", "PB1", ContactMode::NormallyOpen);
    let elem2 = LadderElement::new_contact(id2, "X01", "PB2", ContactMode::NormallyOpen);
    let elem3 = LadderElement::new_contact(id3, "X02", "PB3", ContactMode::NormallyOpen);

    doc.insert_element(elem1, fxladder_core::InsertPosition::AppendRung);
    doc.insert_element(elem2, fxladder_core::InsertPosition::AppendRung);
    doc.insert_element(elem3, fxladder_core::InsertPosition::AppendRung);

    assert_eq!(doc.program.rungs[0].elements.len(), 3);

    // 2. Select a group of elements: [X00, X01] (IDs: 1, 2)
    doc.selected_element_ids = vec![id1, id2];
    doc.selected_element_id = Some(id1);

    // 3. Insert in Parallel across the selected group [X00, X01] with new contact X_PAR
    let id_par = 4;
    let elem_par = LadderElement::new_contact(id_par, "X_PAR", "PAR", ContactMode::NormallyOpen);
    doc.insert_parallel_to_selection(elem_par, false);

    // Verify rung structure:
    // Elements on rung should now be: [Branch(path0: [X00, X01], path1: [X_PAR]), X02]
    assert_eq!(doc.program.rungs[0].elements.len(), 2);
    let branch = &doc.program.rungs[0].elements[0];
    assert_eq!(branch.element_type, TypeTag::Branch);
    assert_eq!(branch.branch_paths.len(), 2);

    // Path 0 has the selected group: [X00, X01]
    assert_eq!(branch.branch_paths[0].len(), 2);
    assert_eq!(branch.branch_paths[0][0].name, "X00");
    assert_eq!(branch.branch_paths[0][1].name, "X01");

    // Path 1 has the newly inserted parallel element: [X_PAR]
    assert_eq!(branch.branch_paths[1].len(), 1);
    assert_eq!(branch.branch_paths[1][0].name, "X_PAR");

    // Element after the branch is still X02
    assert_eq!(doc.program.rungs[0].elements[1].name, "X02");

    // 4. Test Undo: Reverts back to 3 series elements [X00, X01, X02]
    assert!(doc.undo());
    assert_eq!(doc.program.rungs[0].elements.len(), 3);
    assert_eq!(doc.program.rungs[0].elements[0].name, "X00");
    assert_eq!(doc.program.rungs[0].elements[1].name, "X01");
    assert_eq!(doc.program.rungs[0].elements[2].name, "X02");

    // 5. Test Redo: Restores the parallel branch circuit
    assert!(doc.redo());
    assert_eq!(doc.program.rungs[0].elements.len(), 2);
    assert_eq!(doc.program.rungs[0].elements[0].element_type, TypeTag::Branch);

    // 6. Test Series Insertion:
    // Select the branch and X02 as a group
    let branch_id = doc.program.rungs[0].elements[0].id;
    doc.selected_element_ids = vec![branch_id, id3];
    doc.selected_element_id = Some(id3);

    // Insert in Series Right (After)
    let id_ser = 5;
    let elem_ser = LadderElement::new_contact(id_ser, "X_SER", "SER", ContactMode::NormallyOpen);
    doc.insert_series_to_selection(elem_ser, true);

    // Verify elements are [Branch, X02, X_SER]
    assert_eq!(doc.program.rungs[0].elements.len(), 3);
    assert_eq!(doc.program.rungs[0].elements[0].element_type, TypeTag::Branch);
    assert_eq!(doc.program.rungs[0].elements[1].name, "X02");
    assert_eq!(doc.program.rungs[0].elements[2].name, "X_SER");

    // Insert in Series Left (Before)
    doc.selected_element_ids = vec![branch_id];
    let id_front = 6;
    let elem_front = LadderElement::new_contact(id_front, "X_FRONT", "FRONT", ContactMode::NormallyOpen);
    doc.insert_series_to_selection(elem_front, false);

    // Verify elements are [X_FRONT, Branch, X02, X_SER]
    assert_eq!(doc.program.rungs[0].elements.len(), 4);
    assert_eq!(doc.program.rungs[0].elements[0].name, "X_FRONT");
    assert_eq!(doc.program.rungs[0].elements[1].element_type, TypeTag::Branch);
    assert_eq!(doc.program.rungs[0].elements[2].name, "X02");
    assert_eq!(doc.program.rungs[0].elements[3].name, "X_SER");
}

#[test]
fn test_plc_standard_ladder_elements_and_conduction() {
    use fxladder_core::{
        CoilMode, ContactMode, Document, InsertPosition, LadderElement, PlcSimulator, TypeTag,
    };

    // 1. Verify right-aligned output element rules
    assert!(TypeTag::Coil.is_right_aligned());
    assert!(TypeTag::Ctu.is_right_aligned());
    assert!(TypeTag::FxFunc.is_right_aligned());
    assert!(!TypeTag::Contact.is_right_aligned());
    assert!(!TypeTag::Branch.is_right_aligned());

    // 2. Build a standard PLC motor latching circuit:
    // Rung 0: [ Branch([X00 (START)], [Y00 (SEAL_IN)]), X01 (STOP_NC), Y00 (MOTOR_COIL) ]
    let mut doc = Document::new_empty();

    let start_contact = LadderElement::new_contact(1, "X00", "START_PB", ContactMode::NormallyOpen);
    let seal_contact = LadderElement::new_contact(2, "Y00", "SEAL_IN", ContactMode::NormallyOpen);
    let stop_contact = LadderElement::new_contact(3, "X01", "STOP_PB", ContactMode::NormallyClosed);
    let motor_coil = LadderElement::new_coil(4, "Y00", "MOTOR", CoilMode::Normal);

    // Create parallel branch with START and SEAL_IN
    let branch = LadderElement {
        id: 10,
        element_type: TypeTag::Branch,
        name: "Branch".to_string(),
        symbol: "OR".to_string(),
        branch_paths: vec![vec![start_contact], vec![seal_contact]],
        ..Default::default()
    };

    doc.insert_element(branch, InsertPosition::AppendRung);
    doc.insert_element(stop_contact, InsertPosition::AppendRung);
    doc.insert_element(motor_coil, InsertPosition::AppendRung);

    assert_eq!(doc.program.rungs[0].elements.len(), 3);
    assert_eq!(doc.program.rungs[0].elements[0].element_type, TypeTag::Branch);
    assert_eq!(doc.program.rungs[0].elements[1].name, "X01");
    assert_eq!(doc.program.rungs[0].elements[2].name, "Y00");
    assert!(doc.program.rungs[0].elements[2].element_type.is_right_aligned());

    // 3. Simulate step:
    let mut sim = PlcSimulator::new();

    // Initial state: X00=false, X01=false, Y00=false
    // NC contact X01 conducts because X01 is false.
    // Branch does NOT conduct because both X00 and Y00 are false.
    sim.step_scan(&mut doc.program, 10);
    assert!(!doc.program.rungs[0].is_energized);
    assert!(!doc.program.rungs[0].elements[0].is_energized);
    assert!(!*sim.outputs.get("Y00").unwrap_or(&false));

    // Press START (X00 = true)
    sim.set_input("X00", true);
    sim.step_scan(&mut doc.program, 10);

    // Motor should now be energized and rung conducting!
    assert!(doc.program.rungs[0].is_energized);
    assert!(doc.program.rungs[0].elements[0].is_energized);
    assert!(doc.program.rungs[0].elements[2].is_energized);
    assert!(*sim.outputs.get("Y00").unwrap_or(&false));

    // Release START (X00 = false), Motor should STAY latched via SEAL_IN (Y00)
    sim.set_input("X00", false);
    sim.step_scan(&mut doc.program, 10);

    assert!(doc.program.rungs[0].is_energized);
    assert!(doc.program.rungs[0].elements[0].is_energized);
    assert!(*sim.outputs.get("Y00").unwrap_or(&false));

    // Press STOP (X01 = true)
    sim.set_input("X01", true);
    sim.step_scan(&mut doc.program, 10);

    // Motor should drop out and rung de-energize
    assert!(!doc.program.rungs[0].is_energized);
    assert!(!*sim.outputs.get("Y00").unwrap_or(&false));
}

#[test]
fn test_iec_61131_3_il_roundtrip() {
    let demo = LadderProgram::new_demo_program();
    let il_text = IlParser::export_il(&demo);

    assert!(il_text.contains("Mitsubishi PLC FX3U Instruction List (IL) Program"));
    assert!(il_text.contains("PROGRAM MainProgram"));
    assert!(il_text.contains("VAR"));
    assert!(il_text.contains("END_VAR"));
    assert!(il_text.contains("\nEND\n"));
    assert!(il_text.contains("LD  "));
    assert!(il_text.contains("OUT "));

    // Verify auto-detection identifies it as FX3U IL
    assert!(IlParser::is_iec_il(&il_text));

    // Parse it back
    let loaded = IlParser::parse(&il_text).expect("Failed to parse FX3U IL");
    assert_eq!(loaded.hardware, demo.hardware);
    assert_eq!(loaded.rungs.len(), demo.rungs.len());
    assert!(!loaded.io_mappings.is_empty());
}

#[test]
fn test_fx3u_il_manual_script() {
    let script = r#"
(* ==================================================================== *)
(* Mitsubishi PLC FX3U Instruction List (IL) Program                    *)
(* Target Hardware: Mitsubishi PLC FX3U                                 *)
(* ==================================================================== *)

PROGRAM MainProgram
VAR
    X0 AT X0 : BOOL; (* Pin: X0 | Symbol: START | Start PB *)
    X1 AT X1 : BOOL; (* Pin: X1 | Symbol: STOP | Stop PB *)
    Y0 AT Y0 : BOOL; (* Pin: Y0 | Symbol: MOTOR | Motor Contactor *)
    T0 : TON; (* Preset: 3000ms *)
END_VAR

(* Network 01: Motor Start/Stop with Self-Holding *)
    LD   X0
    OR   Y0
    ANI  X1
    OUT  Y0

(* Network 02: Timer Rung *)
    LD   Y0
    OUT  T0 K30
    OUT  Y1

END
"#;

    let prog = IlParser::parse(script).expect("Failed to parse manual FX3U IL");
    assert_eq!(prog.hardware, FX3U_HARDWARE_NAME);
    assert_eq!(prog.rungs.len(), 2);
    assert_eq!(prog.rungs[0].comment, "Motor Start/Stop with Self-Holding");
    assert_eq!(prog.rungs[0].elements.len(), 3);
    assert_eq!(prog.rungs[0].elements[0].element_type, TypeTag::Branch);
    assert_eq!(prog.rungs[0].elements[1].element_type, TypeTag::Contact);
    assert_eq!(prog.rungs[0].elements[1].contact_mode, ContactMode::NormallyClosed);
    assert_eq!(prog.rungs[0].elements[2].element_type, TypeTag::Coil);

    assert_eq!(prog.rungs[1].elements.len(), 2);
    assert_eq!(prog.rungs[1].elements[0].element_type, TypeTag::Contact);
    assert_eq!(prog.rungs[1].elements[0].name, "Y0");
    assert_eq!(prog.rungs[1].elements[1].element_type, TypeTag::Branch);
    assert_eq!(prog.rungs[1].elements[1].branch_paths.len(), 2);
    assert_eq!(prog.rungs[1].elements[1].branch_paths[0].len(), 1);
    assert_eq!(prog.rungs[1].elements[1].branch_paths[0][0].element_type, TypeTag::Ton);
    assert_eq!(prog.rungs[1].elements[1].branch_paths[0][0].preset_value, 3000);
    assert_eq!(prog.rungs[1].elements[1].branch_paths[1].len(), 1);
    assert_eq!(prog.rungs[1].elements[1].branch_paths[1][0].element_type, TypeTag::Coil);
    assert_eq!(prog.rungs[1].elements[1].branch_paths[1][0].name, "Y1");
}

#[test]
fn test_direct_parallel_coils_il_parse_validate_and_compile() {
    let script = r#"
(* ==================================================================== *)
(* Mitsubishi PLC FX3U Instruction List (IL) Program                    *)
(* Target Hardware: Mitsubishi PLC FX3U                                 *)
(* ==================================================================== *)

PROGRAM MainProgram
VAR
    X0 AT X0 : BOOL; (* Pin: GP10 | Symbol: X0 | FX3U Digital Input *)
    X1 AT X1 : BOOL; (* Pin: GP11 | Symbol: X1 | FX3U Digital Input *)
    Y0 AT Y0 : BOOL; (* Pin: GP15 | Symbol: Y0 | FX3U Digital Output *)
    Y1 AT Y1 : BOOL; (* Pin: GP14 | Symbol: Y1 | FX3U Digital Output *)
    Y10 AT Y10 : BOOL; (* Pin: - | Symbol: สายพาน | FX3U Digital Output *)
    Y11 AT Y11 : BOOL; (* Pin: - | Symbol: ปล่อยกล่อง | FX3U Digital Output *)
END_VAR

(* Network 01: Start Latch M0 *)
    LD   X0
    SET  M0

(* Network 02: Stop Reset M0 *)
    LD   X1
    RST  M0

(* Network 03: Run Output Y0 *)
    LD   M0
    OUT  Y0

(* Network 04: Stop Output Y1 *)
    LDI  M0
    OUT  Y1

(* Network 05: Direct Parallel Coils - ปล่อยกล่อง & สายพาน *)
    LD   M0
    OUT  Y11
    OUT  Y10

END
"#;

    let prog = IlParser::parse(script).expect("Failed to parse 5-network direct parallel coils IL");
    assert_eq!(prog.rungs.len(), 5);

    // Network 05 must parse as [Contact(M0), Branch([[Coil(Y11)], [Coil(Y10)]])]
    let r4 = &prog.rungs[4].elements;
    assert_eq!(r4.len(), 2);
    assert_eq!(r4[0].element_type, TypeTag::Contact);
    assert_eq!(r4[0].name, "M0");
    assert_eq!(r4[1].element_type, TypeTag::Branch);
    assert_eq!(r4[1].branch_paths.len(), 2);
    assert_eq!(r4[1].branch_paths[0].len(), 1);
    assert_eq!(r4[1].branch_paths[0][0].element_type, TypeTag::Coil);
    assert_eq!(r4[1].branch_paths[0][0].name, "Y11");
    assert_eq!(r4[1].branch_paths[0][0].symbol, "ปล่อยกล่อง");
    assert_eq!(r4[1].branch_paths[1].len(), 1);
    assert_eq!(r4[1].branch_paths[1][0].element_type, TypeTag::Coil);
    assert_eq!(r4[1].branch_paths[1][0].name, "Y10");
    assert_eq!(r4[1].branch_paths[1][0].symbol, "สายพาน");

    // Must validate with 0 errors and 0 warnings
    let report = validate_program(&prog);
    assert_eq!(
        report.error_count(),
        0,
        "Expected 0 validation errors, got: {:?}",
        report.issues
    );
    assert_eq!(
        report.warning_count(),
        0,
        "Expected 0 validation warnings, got: {:?}",
        report.issues
    );

    // Round-trip via export_il
    let exported = IlParser::export_il(&prog);
    assert!(!exported.contains("MPS"), "Direct parallel coils should not emit MPS");
    assert!(!exported.contains("MPP"), "Direct parallel coils should not emit MPP");
    assert!(exported.contains("OUT  Y11"));
    assert!(exported.contains("OUT  Y10"));

    let reparsed = IlParser::parse(&exported).expect("Failed to re-parse exported IL");
    assert_eq!(reparsed.rungs.len(), 5);
    assert_eq!(reparsed.rungs[4].elements.len(), 2);
    assert_eq!(reparsed.rungs[4].elements[1].element_type, TypeTag::Branch);
    assert_eq!(reparsed.rungs[4].elements[1].branch_paths.len(), 2);
    let reparsed_report = validate_program(&reparsed);
    assert_eq!(reparsed_report.error_count(), 0);
    assert_eq!(reparsed_report.warning_count(), 0);

    // Compile cleanly with compile_ladder_to_fx and verify identical bytes after round-trip
    let fx_orig = compile_ladder_to_fx(&prog).expect("Failed to compile original program to FX");
    let fx_reparsed =
        compile_ladder_to_fx(&reparsed).expect("Failed to compile reparsed program to FX");
    assert!(!fx_orig.bytes.is_empty());
    assert_eq!(fx_orig.bytes, fx_reparsed.bytes);
}

#[test]
fn test_load_all_example_il_files() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let example_dir = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.join("example"))
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| {
            std::env::current_dir()
                .expect("Failed to read current_dir")
                .join("example")
        });

    let files = [
        "01_motor_start_stop",
        "02_star_delta_timer",
        "03_traffic_light",
        "04_counter_batch_pack",
        "05_auto_door_control",
        "08_fx3u_demo_led_blink",
        "09_fx3u_modbus_rs485",
        "10_auto_io_test",
        "11_drum_rhythm_demo",
        "12_pico_modbus_rtu_slave",
        "13_pico_modbus_rtu_master",
        "14_fx1n_rs485_rs",
        "15_fx1n_running_light_y0_y17",
        "17_factory_io_from_a_to_b",
    ];

    for base in files {
        let il_path = example_dir.join(format!("{}.il", base));
        let il_content = std::fs::read_to_string(&il_path).expect(&format!("Failed to read {:?}", il_path));
        let prog = IlParser::parse(&il_content).expect(&format!("Failed to parse {:?}", il_path));
        let (expected_hw, expected_series) = match base {
            "12_pico_modbus_rtu_slave"
            | "13_pico_modbus_rtu_master"
            | "14_fx1n_rs485_rs"
            | "15_fx1n_running_light_y0_y17" => {
                (FX1N_HARDWARE_NAME, FxSeries::Fx1n)
            }
            _ => (FX3U_HARDWARE_NAME, FxSeries::Fx3u),
        };
        assert_eq!(
            prog.hardware, expected_hw,
            "Example {} unexpected hardware: {}",
            base, prog.hardware
        );
        assert_eq!(
            prog.fx_series(),
            expected_series,
            "Example {} unexpected FX series: {:?}",
            base,
            prog.fx_series()
        );
        assert!(!prog.rungs.is_empty());
        assert!(!prog.io_mappings.is_empty());

        let report = validate_program(&prog);
        assert!(
            report.can_compile(),
            "Example {} failed validation: {:?}",
            base,
            report.issues
        );
        let compiled = compile_ladder_to_fx(&prog);
        assert!(
            compiled.is_ok(),
            "Example {} failed FX compilation: {:?}",
            base,
            compiled.err()
        );

        // Verify all hardware I/O mappings use pure FX3U octal X*/Y* addresses and non-empty symbols
        for io in &prog.io_mappings {
            assert!(
                io.plc_address.starts_with('X') || io.plc_address.starts_with('Y'),
                "Example {} has non-FX3U io_mapping plc_address: {}",
                base,
                io.plc_address
            );
            assert!(
                io.iec_address == io.plc_address,
                "Example {} has non-FX3U io_mapping iec_address: {}",
                base,
                io.iec_address
            );
            assert!(!io.symbol.is_empty(), "Example {} has empty symbol", base);
        }

        // Verify all collected elements have valid FX3U addresses and symbols
        let fx_elems = prog.collect_all_iec_elements();
        assert!(!fx_elems.is_empty());
        for (_, _, symbol, _, _) in &fx_elems {
            assert!(!symbol.is_empty());
        }

        // Re-export and verify round-trip
        let exported = IlParser::export_il(&prog);
        let reloaded = IlParser::parse(&exported).expect(&format!("Failed to reload {:?}", il_path));
        assert_eq!(reloaded.hardware, prog.hardware);
        assert_eq!(reloaded.fx_series(), prog.fx_series());
        assert_eq!(reloaded.rungs.len(), prog.rungs.len());
        assert_eq!(reloaded.io_mappings.len(), prog.io_mappings.len());
    }
}

#[test]
fn test_simulation_mode_transitions_and_safety() {
    let mut doc = Document::default();

    // 1. Initial State: Stopped
    assert!(doc.simulator.is_stopped());
    assert!(!doc.simulator.is_running());
    assert!(!doc.simulator.is_active());
    assert_eq!(doc.simulator.scan_count, 0);

    // 2. Transition: Stopped -> Running
    doc.start_simulation();
    assert!(doc.simulator.is_running());
    assert!(doc.simulator.is_active());
    assert!(!doc.simulator.is_stopped());
    // Initial scan executed immediately on start
    assert_eq!(doc.simulator.scan_count, 1);

    // Latch motor circuit: Start button X0 = true
    doc.simulator.set_input("X0", true);
    doc.step_simulation(10);
    assert_eq!(doc.simulator.get_var_value("Y0"), true);
    assert!(doc.program.rungs[0].is_energized);

    // Release X0: Y0 stays latched ON
    doc.simulator.set_input("X0", false);
    doc.step_simulation(10);
    assert_eq!(doc.simulator.get_var_value("Y0"), true);

    // 3. Transition: Running -> Stopped (Emergency / Safe Stop)
    // Standard PLC Safety Rule: All physical outputs MUST turn OFF immediately!
    doc.stop_simulation();
    assert!(doc.simulator.is_stopped());
    assert!(!doc.simulator.is_running());
    assert!(!doc.simulator.is_active());

    // Verify all physical outputs are safely de-energized
    assert_eq!(doc.simulator.get_var_value("Y0"), false);
    assert_eq!(doc.simulator.get_var_value("Y1"), false);
    assert!(!doc.program.rungs[0].is_energized);
    assert!(!doc.program.rungs[0].elements[0].is_energized);

    // 4. Transition: Stopped -> Step mode
    doc.single_step_simulation(10);
    assert!(doc.simulator.is_step());
    assert!(doc.simulator.is_active());
    assert!(!doc.simulator.is_running());

    // In step mode, toggling input immediately evaluates the current scan step
    let old_scans = doc.simulator.scan_count;
    doc.toggle_input("X0");
    assert_eq!(doc.simulator.get_var_value("X0"), true);
    // Since X0 is now true, motor Y0 energizes in this step
    assert_eq!(doc.simulator.get_var_value("Y0"), true);
    assert!(doc.program.rungs[0].is_energized);

    // Step scan count updated
    assert!(doc.simulator.scan_count >= old_scans);

    // 5. Transition: Step -> Running (Resume continuous)
    doc.toggle_simulation();
    assert!(doc.simulator.is_running());
    assert!(doc.simulator.is_active());

    // 6. Transition: Running -> Reset
    doc.reset_simulation();
    assert!(doc.simulator.is_stopped());
    assert!(!doc.simulator.is_active());
    assert_eq!(doc.simulator.scan_count, 0);
    assert_eq!(doc.simulator.simulation_time_ms, 0);
    assert_eq!(doc.simulator.get_var_value("Y0"), false);
    assert_eq!(doc.simulator.get_var_value("Y1"), false);
    assert!(!doc.program.rungs[0].is_energized);
}

#[test]
fn test_map_io_to_fx3u_var_table() {
    use fxladder_core::{IlParser, LadderProgram};

    let prog = LadderProgram::new_demo_program();

    // 1. Structured Entries mapping
    let entries = prog.map_io_to_iec_var_entries(false);
    assert_eq!(entries.len(), prog.io_mappings.len());
    assert_eq!(entries[0].name, "X0");
    assert_eq!(entries[0].address, "X0");
    assert_eq!(entries[0].symbol, "START_PB");
    assert_eq!(entries[0].data_type, "BOOL");
    assert_eq!(entries[0].hw_pin, "X0");

    // 2. Symbolic entries mapping
    let sym_entries = prog.map_io_to_iec_var_entries(true);
    assert_eq!(sym_entries[0].name, "START_PB");
    assert_eq!(sym_entries[0].address, "X0");

    // 3. FX3U VAR Table text generation
    let var_table = prog.map_io_to_iec_var_table();
    assert!(var_table.starts_with("VAR\n"));
    assert!(var_table.ends_with("END_VAR"));
    assert!(var_table.contains("X0 AT X0 : BOOL;"));
    assert!(var_table.contains("X1 AT X1 : BOOL;"));
    assert!(var_table.contains("Y0 AT Y0 : BOOL;"));
    assert!(var_table.contains("Y1 AT Y1 : BOOL;"));
    assert!(var_table.contains("T0 : TON;"));

    // 4. Symbolic VAR Table text generation
    let sym_var_table = prog.map_io_to_iec_var_table_with_options(true);
    assert!(sym_var_table.contains("START_PB AT X0 : BOOL;"));
    assert!(sym_var_table.contains("STOP_PB AT X1 : BOOL;"));
    assert!(sym_var_table.contains("MOTOR_RUN AT Y0 : BOOL;"));

    // 5. Verification with IlParser export and parse
    let full_il = IlParser::export_il(&prog);
    assert!(full_il.contains(&var_table));
    let parsed = IlParser::parse(&full_il).expect("Failed to parse IL generated with VAR table");
    assert_eq!(parsed.io_mappings.len(), prog.io_mappings.len());

    // 6. Verification with custom edited FX3U octal address
    let mut custom_prog = prog.clone();
    custom_prog.io_mappings[0].iec_address = "X27".to_string();
    let custom_table = custom_prog.map_io_to_iec_var_table();
    assert!(custom_table.contains("X0 AT X27 : BOOL;"));
}

#[test]
fn test_new_program_clear_state() {
    let mut doc = Document::default();
    doc.program.hardware = FX3U_HARDWARE_NAME.to_string();
    doc.file_path = Some("example/01_motor_start_stop.il".to_string());
    doc.add_rung();
    doc.start_simulation();
    doc.simulator.set_input("X0", true);
    doc.step_simulation(10);

    assert!(doc.can_undo());
    assert!(doc.simulator.is_running());
    assert!(doc.simulator.get_var_value("X0"));
    assert!(doc.simulator.get_var_value("Y0"));

    // Execute New Program (clear)
    doc.clear();

    assert_eq!(doc.program.rungs.len(), 1);
    assert!(doc.program.rungs[0].elements.is_empty());
    assert!(doc.program.io_mappings.is_empty());
    assert_eq!(doc.program.hardware, FX3U_HARDWARE_NAME);
    assert!(doc.simulator.is_stopped());
    assert!(!doc.simulator.get_var_value("X0"));
    assert!(!doc.simulator.get_var_value("Y0"));
    assert!(!doc.can_undo());
    assert!(!doc.can_redo());
    assert_eq!(doc.selected_rung_idx, Some(0));
    assert!(doc.selected_element_id.is_none());
    assert!(doc.selected_element_ids.is_empty());
    assert!(doc.file_path.is_none());
    assert!(!doc.is_dirty);
}

#[test]
fn test_drop_to_new_rung() {
    let mut doc = Document::default();
    let initial_rungs = doc.program.rungs.len();

    // 1. Insert new element onto a new rung (appended at end)
    let elem_id = doc.program.alloc_id();
    let elem = fxladder_core::LadderElement::new_contact(
        elem_id,
        "X100",
        "",
        fxladder_core::ContactMode::NormallyOpen,
    );
    let new_rung_idx = doc.insert_element_to_new_rung(elem, None);
    assert_eq!(new_rung_idx, initial_rungs);
    assert_eq!(doc.program.rungs.len(), initial_rungs + 1);
    assert_eq!(doc.program.rungs[new_rung_idx].elements.len(), 1);
    assert_eq!(doc.program.rungs[new_rung_idx].elements[0].id, elem_id);
    assert_eq!(doc.selected_rung_idx, Some(new_rung_idx));

    // 2. Undo should remove the new rung and the element atomically in 1 step
    assert!(doc.can_undo());
    doc.undo();
    assert_eq!(doc.program.rungs.len(), initial_rungs);

    // 3. Redo should restore it
    assert!(doc.can_redo());
    doc.redo();
    assert_eq!(doc.program.rungs.len(), initial_rungs + 1);

    // 4. Move an existing element from Rung 0 to a newly created rung at the end
    let moving_elem_id = doc.program.rungs[0].elements[0].id;
    let moved = doc.move_element_to_new_rung(moving_elem_id, None);
    assert!(moved);
    let last_rung_idx = doc.program.rungs.len() - 1;
    assert_eq!(doc.selected_rung_idx, Some(last_rung_idx));
    assert!(doc.program.rungs[last_rung_idx].elements.iter().any(|e| e.id == moving_elem_id));
}

#[test]
fn test_online_monitoring_snapshot_and_conduction() {
    let mut doc = Document::default();
    doc.program = LadderProgram::new_empty();
    doc.program.rungs.clear();

    // Rung 0: LD X0 -> OUT Y0
    let mut r0 = fxladder_core::Rung::new(1);
    r0.elements.push(LadderElement::new_contact(1, "X0", "START", ContactMode::NormallyOpen));
    r0.elements.push(LadderElement::new_coil(2, "Y0", "MOTOR", CoilMode::Normal));
    doc.program.rungs.push(r0);

    // Initial state: not energized
    assert!(!doc.program.rungs[0].is_energized);
    assert!(!doc.program.rungs[0].elements[0].is_done);

    // Create a live snapshot from PLC: X0 = 1, Y0 = 1, Running = true
    let mut snapshot = fxladder_core::PlcStatusSnapshot::default();
    snapshot.running = true;
    snapshot.scan_count = 555;
    snapshot.bit_mem[0] = 1;      // X0 = 1
    snapshot.bit_mem[0x20] = 1;   // Y0 = 1
    snapshot.acc_bool = true;

    // Apply snapshot to document
    doc.apply_online_snapshot(&snapshot);

    // Verify conduction states update immediately
    assert!(doc.simulator.is_active());
    assert!(doc.program.rungs[0].is_energized, "Rung 0 should be energized");
    assert!(doc.program.rungs[0].elements[0].is_done, "Contact X0 should be closed (ON)");
    assert!(doc.program.rungs[0].elements[0].is_energized);
    assert!(doc.program.rungs[0].elements[1].is_done, "Coil Y0 should be ON");
    assert!(doc.program.rungs[0].elements[1].is_energized);

    // Verify Process Image values in simulator maps
    assert_eq!(doc.simulator.inputs.get("X0"), Some(&true));
    assert_eq!(doc.simulator.outputs.get("Y0"), Some(&true));
    assert_eq!(doc.simulator.scan_count, 555);

    // Now send snapshot with X0 = 0
    snapshot.bit_mem[0] = 0;
    doc.apply_online_snapshot(&snapshot);
    assert!(!doc.program.rungs[0].is_energized, "Rung 0 should drop out");
    assert!(!doc.program.rungs[0].elements[0].is_done, "Contact X0 should be OPEN");
}

#[test]
fn test_document_force_io_and_write_registers() {
    let mut doc = Document::default();
    // Program: LD X0; OUT Y0
    let il = "LD X0\nOUT Y0\n";
    doc.program = IlParser::parse(il).expect("Parse IL failed");

    // Start simulation
    doc.simulator.start(&mut doc.program);

    // Initial state: X0 is false -> Y0 is false
    assert!(!doc.simulator.get_var_value("Y0"));
    assert!(!doc.simulator.get_var_value("X0"));

    // 1. Force X0 ON (addr 0x00)
    doc.force_bit(0, true);
    assert_eq!(doc.is_bit_forced(0), Some(true));
    doc.simulator.step_scan(&mut doc.program, 10);
    assert!(doc.simulator.get_var_value("Y0"), "Y0 should be ON when X0 is forced ON");

    // 2. Force Y0 OFF (addr 0x20)
    doc.force_bit(0x20, false);
    assert_eq!(doc.is_bit_forced(0x20), Some(false));
    doc.simulator.step_scan(&mut doc.program, 10);
    assert!(!doc.simulator.get_var_value("Y0"), "Y0 should be OFF when forced OFF");

    // 3. Write Word Register D5 = 12345
    doc.write_word_register(5, 12345);
    assert_eq!(doc.simulator.registers.get("D5").copied(), Some(12345));

    // 4. Unforce Y0
    doc.unforce_bit(0x20);
    assert_eq!(doc.is_bit_forced(0x20), None);
    doc.simulator.step_scan(&mut doc.program, 10);
    assert!(doc.simulator.get_var_value("Y0"), "Y0 should be ON again after unforcing");

    // 5. Clear all forces
    doc.clear_all_forces();
    assert_eq!(doc.is_bit_forced(0), None);
}

#[test]
fn test_special_system_markers_and_registers() {
    use fxladder_core::plc_state::parse_direct_address;

    // 1. Verify direct address parser handles M8000..M8255 and D8000..D8255
    let (addr, region, canon) = parse_direct_address("M8000", false).unwrap();
    assert_eq!(addr, 0xA0);
    assert_eq!(region, "SM");
    assert_eq!(canon, "M8000");

    let (addr, _, canon) = parse_direct_address("M8002", false).unwrap();
    assert_eq!(addr, 0xA2);
    assert_eq!(canon, "M8002");

    let (addr, region, canon) = parse_direct_address("D8000", true).unwrap();
    assert_eq!(addr, 0xA0);
    assert_eq!(region, "SD");
    assert_eq!(canon, "D8000");

    // 2. Ladder Logic:
    // Rung 1: LD M8000 -> OUT Y0 (Always ON)
    // Rung 2: LD M8002 -> OUT Y1 (First scan pulse only)
    let il = "LD M8000\nOUT Y0\nLD M8002\nOUT Y1\n";
    let mut doc = Document::default();
    doc.program = IlParser::parse(il).expect("Parse IL failed");

    // Scan cycle 1: First scan
    doc.simulator.step_scan(&mut doc.program, 10);
    assert!(doc.simulator.get_var_value("M8000"), "M8000 must be Always ON");
    assert!(doc.simulator.get_var_value("M8002"), "M8002 must be true on First Scan");
    assert!(doc.simulator.get_var_value("Y0"), "Y0 must be energised by M8000");
    assert!(doc.simulator.get_var_value("Y1"), "Y1 must be energised by M8002 on first scan");

    // Special registers on Scan 1
    assert_eq!(doc.simulator.registers.get("D8000").copied(), Some(100)); // Watchdog preset
    assert_eq!(doc.simulator.registers.get("D8004").copied(), Some(1));   // Scan count = 1

    // Scan cycle 2: Second scan
    doc.simulator.step_scan(&mut doc.program, 10);
    assert!(doc.simulator.get_var_value("M8000"), "M8000 remains Always ON");
    assert!(!doc.simulator.get_var_value("M8002"), "M8002 must be false after first scan");
    assert!(doc.simulator.get_var_value("Y0"), "Y0 remains ON");
    assert!(!doc.simulator.get_var_value("Y1"), "Y1 must turn OFF after first scan");
    assert_eq!(doc.simulator.registers.get("D8004").copied(), Some(2));   // Scan count = 2
}

#[test]
fn test_fx3u_var_retain_persistent_export() {
    // Ladder with non-retain M0, retain bit M64, retain word D100 and non-retain D128
    let il = "LD M0\nOUT M64\nLD D100\nLD D128\n";
    let prog = IlParser::parse(il).expect("Parse IL failed");
    let table = prog.map_io_to_iec_var_table();

    // Verify regular VAR block exists
    assert!(table.contains("VAR\n"), "Table must contain regular VAR");

    // Verify VAR RETAIN PERSISTENT block exists and contains M64 and D100
    assert!(table.contains("VAR RETAIN PERSISTENT\n"), "Table must contain VAR RETAIN PERSISTENT");
    assert!(table.contains("M64 AT M64 : BOOL := FALSE;"), "Table must declare M64");
    assert!(table.contains("D100 AT D100 : INT := 0;"), "Table must declare D100");
    assert!(!table.contains("D128 AT D128"), "D128 is outside M64..M95 / D96..D127 RETAIN range");
}

#[test]
fn test_data_registers_and_cpu_temperature_snapshot() {
    let mut sim = fxladder_core::PlcSimulator::new();

    // Default contains D0..D127
    assert_eq!(*sim.registers.get("D0").unwrap(), 0);

    let mut snap = fxladder_core::PlcStatusSnapshot {
        running: true,
        scan_count: 500,
        acc_bool: false,
        acc_word: 0,
        bit_mem: [0u8; 256],
        timer_cv: [0u32; 16],
        counter_cv: [0i32; 16],
        data_reg: [0i32; 32],
        special_comm_reg: [0i32; 11],
        prog_len: 10,
        prog_crc: 0x1234,
        ..Default::default()
    };
    snap.data_reg[0] = 1000;
    snap.data_reg[1] = 2048;
    snap.data_reg[2] = 3500;
    snap.data_reg[3] = 876;
    snap.data_reg[20] = -420;
    snap.special_comm_reg[0] = 0x0C81;
    snap.special_comm_reg[10] = 0x1234;

    sim.apply_online_snapshot(&snap);

    assert_eq!(*sim.registers.get("D0").unwrap(), 1000);
    assert_eq!(*sim.registers.get("D1").unwrap(), 2048);
    assert_eq!(*sim.registers.get("D2").unwrap(), 3500);
    assert_eq!(*sim.registers.get("D3").unwrap(), 876);
    assert_eq!(*sim.registers.get("D20").unwrap(), -420);
    assert_eq!(*sim.registers.get("D8120").unwrap(), 0x0C81);
    assert_eq!(*sim.registers.get("D8130").unwrap(), 0x1234);

    // Verify D8006 CPU temperature calculation (around 270 = 27.0 °C)
    let temp_c01 = *sim.registers.get("D8006").unwrap();
    assert!((260..=280).contains(&temp_c01), "Temp should be around 27.0 °C, got {}", temp_c01);
}

#[test]
fn test_online_mode_stop_clears_ladder_conduction() {
    let mut doc = Document::default();
    doc.program = LadderProgram::new_empty();
    doc.program.rungs.clear();

    // Rung 0: LD X0 -> OUT Y0
    let mut r0 = fxladder_core::Rung::new(1);
    r0.elements.push(LadderElement::new_contact(1, "X0", "START", ContactMode::NormallyOpen));
    r0.elements.push(LadderElement::new_coil(2, "Y0", "MOTOR", CoilMode::Normal));
    doc.program.rungs.push(r0);

    // 1. Online Snapshot with RUN state: X0 = 1, Y0 = 1, running = true
    let mut snap = fxladder_core::PlcStatusSnapshot::default();
    snap.running = true;
    snap.bit_mem[0] = 1;
    snap.bit_mem[0x20] = 1;

    doc.set_online_mode(true);
    doc.apply_online_snapshot(&snap);

    assert!(doc.simulator.is_active(), "Simulator must be active while remote PLC is in RUN");
    assert!(doc.simulator.remote_running);
    assert!(doc.program.rungs[0].is_energized, "Rung should be energized when RUN");
    assert!(doc.program.rungs[0].elements[0].is_energized);
    assert!(doc.program.rungs[0].elements[1].is_energized);

    // 2. Online Snapshot with STOP state (User pressed STOP button or PLC halted)
    snap.running = false;
    doc.apply_online_snapshot(&snap);

    assert!(!doc.simulator.is_active(), "Simulator must NOT be active while remote PLC is in STOP");
    assert!(!doc.simulator.remote_running);
    assert!(!doc.program.rungs[0].is_energized, "Rung conduction must be de-energized on STOP");
    assert!(!doc.program.rungs[0].elements[0].is_energized, "Contact conduction must be cleared on STOP");
    assert!(!doc.program.rungs[0].elements[1].is_energized, "Coil conduction must be cleared on STOP");
}

#[test]
fn test_word_register_canonical_d() {
    let mut sim = fxladder_core::PlcSimulator::new();

    // Writing to D5 updates D5 and D05
    sim.write_word("D5", 4242);
    assert_eq!(sim.read_word("D5"), 4242);
    assert_eq!(sim.read_word("D05"), 4242);

    // Writing to D05 updates D5
    sim.write_word("D05", -1234);
    assert_eq!(sim.read_word("D5"), -1234);
    assert_eq!(sim.read_word("D05"), -1234);

    // Canonical word key is identical across D5 and D05
    assert_eq!(
        fxladder_core::PlcSimulator::canonical_word_key("D5"),
        fxladder_core::PlcSimulator::canonical_word_key("D05")
    );
}

#[test]
fn test_retain_range_m64_m95_and_d96_d127_preserved_on_stop_run_and_reset() {
    // 1. Verify check_persistent_address covers M64..M95 and D96..D127, NOT D128..D159
    assert!(IlParser::check_persistent_address("M63").is_none());
    assert!(IlParser::check_persistent_address("M64").is_some());
    assert!(IlParser::check_persistent_address("M95").is_some());
    assert!(IlParser::check_persistent_address("M96").is_none());

    assert!(IlParser::check_persistent_address("D95").is_none());
    assert!(IlParser::check_persistent_address("D96").is_some());
    assert!(IlParser::check_persistent_address("D127").is_some());
    assert!(IlParser::check_persistent_address("D128").is_none());
    assert!(IlParser::check_persistent_address("D159").is_none());

    // 2. Verify Simulator Stop -> Run and Reset preserve M64..M95 and D96..D127 while clearing non-retain
    let mut doc = Document::new_empty();
    doc.start_simulation();

    // Set non-retain and retain bits/words
    doc.simulator.set_var_value("M10", true);
    doc.simulator.set_var_value("M64", true);
    doc.simulator.set_var_value("M95", true);
    doc.simulator.write_word("D10", 111);
    doc.simulator.write_word("D96", 7777);
    doc.simulator.write_word("D127", -8888);

    // Stop -> Run transition preserves retain memory
    doc.stop_simulation();
    doc.start_simulation();
    assert!(doc.simulator.get_var_value("M64"));
    assert!(doc.simulator.get_var_value("M95"));
    assert_eq!(doc.simulator.read_word("D96"), 7777);
    assert_eq!(doc.simulator.read_word("D127"), -8888);

    // Full Simulator reset (power-cycle simulation) clears non-retain M10 and D10,
    // but preserves RETAIN M64..M95 and D96..D127!
    doc.reset_simulation();
    assert!(!doc.simulator.get_var_value("M10"), "Non-retain M10 must be cleared on reset");
    assert_eq!(doc.simulator.read_word("D10"), 0, "Non-retain D10 must be cleared on reset");
    assert!(doc.simulator.get_var_value("M64"), "Retain M64 must be preserved on reset");
    assert!(doc.simulator.get_var_value("M95"), "Retain M95 must be preserved on reset");
    assert_eq!(doc.simulator.read_word("D96"), 7777, "Retain D96 must be preserved on reset");
    assert_eq!(doc.simulator.read_word("D127"), -8888, "Retain D127 must be preserved on reset");

    // reset_including_retain wipes retain area as well
    doc.simulator.reset_including_retain(&mut doc.program);
    assert!(!doc.simulator.get_var_value("M64"));
    assert_eq!(doc.simulator.read_word("D96"), 0);
}

#[test]
fn test_global_symbol_table_single_source_of_truth() {
    let mut doc = Document::new();

    // The demo program has 3 rungs with X0 (START_PB), Y0 (MOTOR_RUN), X1 (STOP_PB), Y1 (LAMP_RUN), Y2 (ALARM_BUZZER)
    // Verify initial symbol resolution from Global Symbol Table
    assert_eq!(doc.resolve_symbol_for_address("X0"), Some("START_PB".to_string()));
    assert_eq!(doc.resolve_symbol_for_address("X00"), Some("START_PB".to_string()));
    assert_eq!(doc.resolve_symbol_for_address("Y0"), Some("MOTOR_RUN".to_string()));

    // Verify uniqueness check
    assert!(doc.program.symbols.is_symbol_taken_by_other("START_PB", "X1"));
    assert!(!doc.program.symbols.is_symbol_taken_by_other("START_PB", "X0"));
    assert!(!doc.program.symbols.is_symbol_taken_by_other("START_PB", "X00"));

    // Multiple elements in the demo program reference Y0 (MOTOR_RUN):
    // Rung 0 has Contact Y0 and Coil Y0, Rung 1 has Contact Y0, Rung 2 has Contact Y0!
    let usages = doc.find_address_usages("Y0");
    assert_eq!(usages.len(), 4, "Should find 4 references to Y0 in demo program");

    // Single Source of Truth Update: Rename MOTOR_RUN to PUMP_MAIN
    let updated_count = doc.set_global_symbol("Y0", "PUMP_MAIN", Some("Primary Coolant Pump"));
    assert_eq!(updated_count, 4, "All 4 elements referencing Y0 should be updated");

    // Verify Global Symbol Table now has PUMP_MAIN
    assert_eq!(doc.resolve_symbol_for_address("Y0"), Some("PUMP_MAIN".to_string()));
    assert_eq!(doc.resolve_symbol_for_address("Y00"), Some("PUMP_MAIN".to_string()));

    // Verify all 4 elements in ladder have symbol == PUMP_MAIN
    for rung in &doc.program.rungs {
        for el in &rung.elements {
            if el.name == "Y0" {
                assert_eq!(el.symbol, "PUMP_MAIN");
                assert_eq!(doc.resolve_element_symbol(el), "PUMP_MAIN");
            }
            for path in &el.branch_paths {
                for sub in path {
                    if sub.name == "Y0" {
                        assert_eq!(sub.symbol, "PUMP_MAIN");
                        assert_eq!(doc.resolve_element_symbol(sub), "PUMP_MAIN");
                    }
                }
            }
        }
    }

    // Verify IO mapping table is also updated
    let io_y0 = doc.program.io_mappings.iter().find(|m| m.plc_address == "Y0");
    assert!(io_y0.is_some());
    assert_eq!(io_y0.unwrap().symbol, "PUMP_MAIN");

    // Verify inserting a new element with Y0 automatically inherits PUMP_MAIN
    let new_contact = LadderElement::new_contact(999, "Y0", "", ContactMode::NormallyOpen);
    doc.insert_element(new_contact, InsertPosition::AppendRung);
    let inserted = doc.element_by_id(999).expect("Element 999 should be inserted");
    assert_eq!(inserted.symbol, "PUMP_MAIN");
}

#[test]
fn test_multiline_network_comment_il_roundtrip() {
    let mut doc = Document::new_empty();
    let multi_comment = "Main Conveyor Drive\nLine 2: Interlocked with E-Stop\nLine 3: Auto/Manual Ready";
    doc.program.rungs[0].comment = multi_comment.to_string();
    let id1 = doc.program.alloc_id();
    let id2 = doc.program.alloc_id();
    doc.program.rungs[0].elements.push(LadderElement::new_contact(
        id1,
        "X0",
        "START",
        ContactMode::NormallyOpen,
    ));
    doc.program.rungs[0].elements.push(LadderElement::new_coil(
        id2,
        "Y0",
        "MOTOR",
        CoilMode::Normal,
    ));

    let il_str = doc.export_to_il_str();
    assert!(il_str.contains("(* Network 01: Main Conveyor Drive *)"));
    assert!(il_str.contains("(*   Line 2: Interlocked with E-Stop *)"));
    assert!(il_str.contains("(*   Line 3: Auto/Manual Ready *)"));

    let mut reloaded = Document::new_empty();
    reloaded.load_from_il_str(&il_str).expect("Should parse multiline network comment IL");
    assert_eq!(reloaded.program.rungs[0].comment, multi_comment);
}

#[test]
fn test_special_register_auto_tag_resolution_and_override() {
    use fxladder_core::{export_program_to_svg, FxFuncOp, SvgExportOptions};

    let mut doc = Document::new_empty();

    // Built-in auto-tag resolution for D8xxx and M8xxx
    assert_eq!(
        doc.resolve_symbol_for_address("D8013"),
        Some("RTC_SEC".to_string())
    );
    assert_eq!(
        doc.resolve_symbol_for_address("D8000"),
        Some("WDT_TIME".to_string())
    );
    assert_eq!(
        doc.resolve_symbol_for_address("D8120"),
        Some("COM1_FMT".to_string())
    );
    assert_eq!(
        doc.resolve_symbol_for_address("M8000"),
        Some("RUN_ON".to_string())
    );
    assert_eq!(
        doc.resolve_symbol_for_address("M8013"),
        Some("CLK_1S".to_string())
    );

    // Inserting a Contact with M8000 and empty symbol auto-fills "RUN_ON"
    let id_auto = doc.program.alloc_id();
    let auto_contact = LadderElement::new_contact(id_auto, "M8000", "", ContactMode::NormallyOpen);
    doc.insert_element(auto_contact, InsertPosition::AppendRung);
    let inserted_auto = doc.element_by_id(id_auto).expect("auto M8000 contact inserted");
    assert_eq!(inserted_auto.symbol, "RUN_ON");
    assert_eq!(doc.resolve_element_symbol(inserted_auto), "RUN_ON");

    // Inserting a Contact with M8000 and explicit custom symbol keeps "CUSTOM_RUN"
    let id_custom = doc.program.alloc_id();
    let custom_contact =
        LadderElement::new_contact(id_custom, "M8000", "CUSTOM_RUN", ContactMode::NormallyOpen);
    doc.insert_element(custom_contact, InsertPosition::AppendRung);
    let inserted_custom = doc
        .element_by_id(id_custom)
        .expect("custom M8000 contact inserted");
    assert_eq!(inserted_custom.symbol, "CUSTOM_RUN");
    assert_eq!(doc.resolve_element_symbol(inserted_custom), "CUSTOM_RUN");

    // Custom Global Symbol Table entry overrides built-in auto-tag
    doc.set_global_symbol("D8013", "MY_RTC_SEC", None);
    assert_eq!(
        doc.resolve_symbol_for_address("D8013"),
        Some("MY_RTC_SEC".to_string())
    );

    // SVG export renders "RUN_ON" for M8000 contact and "D8013:RTC_SEC" for [ MOV D8013 D0 ]
    let mut svg_doc = Document::new_empty();
    let c_id = svg_doc.program.alloc_id();
    let mut mov_el = LadderElement::new_fx_func(svg_doc.program.alloc_id(), FxFuncOp::Mov);
    if let Some(ref mut fx) = mov_el.fx_func {
        fx.args[0] = "D8013".to_string();
        fx.args[1] = "D0".to_string();
    }
    mov_el.name = "D0".to_string();
    mov_el.target_reg = "D0".to_string();
    svg_doc.program.rungs[0]
        .elements
        .push(LadderElement::new_contact(
            c_id,
            "M8000",
            "",
            ContactMode::NormallyOpen,
        ));
    svg_doc.program.rungs[0].elements.push(mov_el);

    let svg = export_program_to_svg(&svg_doc.program, &SvgExportOptions::default());
    assert!(
        svg.contains("RUN_ON"),
        "SVG export should render RUN_ON tag for M8000 contact"
    );
    assert!(
        svg.contains("D8013:RTC_SEC"),
        "SVG export should render D8013:RTC_SEC tag for [ MOV D8013 D0 ]"
    );
}




