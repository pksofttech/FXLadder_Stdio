use serde::{Deserialize, Serialize};
use crate::ladder::{
    CoilMode, CoilStyle, ContactMode, ContactStyle, InsertPosition, LadderElement, LadderProgram,
    Rung, SchematicStyle, TypeTag,
};
use crate::il_format::IlParser;
use crate::simulation::PlcSimulator;
use crate::plc_state::PlcStatusSnapshot;

const MAX_UNDO_HISTORY: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    pub program: LadderProgram,
    #[serde(default)]
    pub schematic_style: SchematicStyle,
    #[serde(default)]
    pub contact_style: ContactStyle,
    #[serde(default)]
    pub coil_style: CoilStyle,
    #[serde(skip)]
    pub simulator: PlcSimulator,
    #[serde(skip)]
    pub selected_rung_idx: Option<usize>,
    #[serde(skip)]
    pub selected_element_id: Option<u64>,
    #[serde(skip)]
    pub selected_element_ids: Vec<u64>,
    #[serde(skip)]
    pub file_path: Option<String>,
    #[serde(skip)]
    pub is_dirty: bool,
    #[serde(skip)]
    pub undo_stack: Vec<LadderProgram>,
    #[serde(skip)]
    pub redo_stack: Vec<LadderProgram>,
    /// Last transactional edit rejection message (Rule R30), consumed by the UI for toast feedback.
    #[serde(skip)]
    pub last_edit_rejection: Option<String>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            program: LadderProgram::default(),
            schematic_style: SchematicStyle::default(),
            contact_style: ContactStyle::default(),
            coil_style: CoilStyle::default(),
            simulator: PlcSimulator::default(),
            selected_rung_idx: Some(0),
            selected_element_id: None,
            selected_element_ids: Vec::new(),
            file_path: None,
            is_dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_rejection: None,
        }
    }
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn new_empty() -> Self {
        Self {
            program: LadderProgram::new_empty(),
            schematic_style: SchematicStyle::default(),
            contact_style: ContactStyle::default(),
            coil_style: CoilStyle::default(),
            simulator: PlcSimulator::default(),
            selected_rung_idx: Some(0),
            selected_element_id: None,
            selected_element_ids: Vec::new(),
            file_path: None,
            is_dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_rejection: None,
        }
    }

    pub fn set_schematic_style(&mut self, style: SchematicStyle) {
        self.schematic_style = style;
        self.contact_style = style.contact_style();
        self.coil_style = style.coil_style();
        self.is_dirty = true;
    }

    /// Save current program state onto the undo stack before modifying the circuit
    pub fn push_undo_snapshot(&mut self) {
        if self.undo_stack.last() == Some(&self.program) {
            return;
        }
        if self.undo_stack.len() >= MAX_UNDO_HISTORY {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.program.clone());
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.program.clone());
            self.program = prev;
            self.clamp_selection();
            self.is_dirty = true;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.program.clone());
            self.program = next;
            self.clamp_selection();
            self.is_dirty = true;
            true
        } else {
            false
        }
    }

    fn clamp_selection(&mut self) {
        if self.program.rungs.is_empty() {
            self.selected_rung_idx = None;
        } else if let Some(idx) = self.selected_rung_idx {
            if idx >= self.program.rungs.len() {
                self.selected_rung_idx = Some(self.program.rungs.len() - 1);
            }
        }
    }

    pub fn clear(&mut self) {
        let prev_hw = self.program.hardware.clone();
        self.program = LadderProgram::new_empty();
        if !prev_hw.is_empty() {
            self.program.hardware = prev_hw;
        }
        self.simulator = PlcSimulator::default();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.selected_rung_idx = Some(0);
        self.selected_element_id = None;
        self.selected_element_ids.clear();
        self.file_path = None;
        self.is_dirty = false;
        self.last_edit_rejection = None;
    }

    pub fn clear_element_selection(&mut self) {
        self.selected_element_id = None;
        self.selected_element_ids.clear();
    }

    pub fn is_element_selected(&self, id: u64) -> bool {
        self.selected_element_id == Some(id) || self.selected_element_ids.contains(&id)
    }

    pub fn set_single_selection(&mut self, rung_idx: Option<usize>, id: u64) {
        if let Some(r) = rung_idx {
            self.selected_rung_idx = Some(r);
        }
        self.selected_element_id = Some(id);
        self.selected_element_ids = vec![id];
    }

    pub fn toggle_element_selection(&mut self, rung_idx: Option<usize>, id: u64) {
        if let Some(r) = rung_idx {
            self.selected_rung_idx = Some(r);
        }
        if self.selected_element_ids.is_empty() {
            if let Some(cur) = self.selected_element_id {
                self.selected_element_ids.push(cur);
            }
        }
        if let Some(pos) = self.selected_element_ids.iter().position(|&x| x == id) {
            self.selected_element_ids.remove(pos);
            self.selected_element_id = self.selected_element_ids.last().copied();
        } else {
            self.selected_element_ids.push(id);
            self.selected_element_id = Some(id);
        }
    }

    pub fn set_box_selection(&mut self, hits: &[(usize, u64)], additive: bool) {
        if !additive {
            self.selected_element_ids.clear();
            self.selected_element_id = None;
        } else if self.selected_element_ids.is_empty() {
            if let Some(cur) = self.selected_element_id {
                self.selected_element_ids.push(cur);
            }
        }

        for &(r_idx, id) in hits {
            if !self.selected_element_ids.contains(&id) {
                self.selected_element_ids.push(id);
            }
            if self.selected_element_id.is_none() {
                self.selected_rung_idx = Some(r_idx);
            }
        }
        self.selected_element_id = self.selected_element_ids.first().copied();
    }

    pub fn select_all_elements(&mut self) {
        let mut all_ids = Vec::new();
        for rung in &self.program.rungs {
            for el in &rung.elements {
                if el.element_type == TypeTag::Branch {
                    for path in &el.branch_paths {
                        for sub in path {
                            all_ids.push(sub.id);
                        }
                    }
                } else {
                    all_ids.push(el.id);
                }
            }
        }
        self.selected_element_id = all_ids.first().copied();
        self.selected_element_ids = all_ids;
    }

    pub fn add_rung(&mut self) -> usize {
        self.push_undo_snapshot();
        let idx = self.program.add_rung();
        self.selected_rung_idx = Some(idx);
        self.is_dirty = true;
        idx
    }

    pub fn insert_rung(&mut self, index: usize) -> usize {
        self.push_undo_snapshot();
        let idx = self.program.insert_rung(index);
        self.selected_rung_idx = Some(idx);
        self.is_dirty = true;
        idx
    }

    pub fn copy_rung_at(&mut self, src_idx: usize, insert_idx: usize) -> usize {
        self.push_undo_snapshot();
        let idx = self.program.copy_rung_at(src_idx, insert_idx);
        // `reassign_ids` leaves `next_element_id` on the last used id; keep alloc_id collision-free
        self.sync_next_element_id();
        self.selected_rung_idx = Some(idx);
        self.is_dirty = true;
        idx
    }

    pub fn delete_rung(&mut self, index: usize) {
        self.push_undo_snapshot();
        self.program.delete_rung(index);
        self.selected_rung_idx = Some(index.saturating_sub(1));
        self.is_dirty = true;
    }

    pub fn move_rung_up(&mut self, index: usize) -> usize {
        if index > 0 && index < self.program.rungs.len() {
            self.push_undo_snapshot();
            let new_idx = self.program.move_rung_up(index);
            self.selected_rung_idx = Some(new_idx);
            self.is_dirty = true;
            new_idx
        } else {
            index
        }
    }

    pub fn move_rung_down(&mut self, index: usize) -> usize {
        if index + 1 < self.program.rungs.len() {
            self.push_undo_snapshot();
            let new_idx = self.program.move_rung_down(index);
            self.selected_rung_idx = Some(new_idx);
            self.is_dirty = true;
            new_idx
        } else {
            index
        }
    }

    pub fn step_simulation(&mut self, dt_ms: u32) {
        self.simulator.step_scan(&mut self.program, dt_ms);
    }

    pub fn start_simulation(&mut self) {
        self.simulator.start(&mut self.program);
    }

    pub fn stop_simulation(&mut self) {
        self.simulator.stop(&mut self.program);
    }

    pub fn reset_simulation(&mut self) {
        self.simulator.reset(&mut self.program);
    }

    /// Cold reset: stops simulation and wipes both volatile and retentive memory
    /// (`M64..M95`, `D96..D127`), timers, counters, edge states, and element accumulators.
    pub fn reset_simulation_cold(&mut self) {
        self.simulator.reset_including_retain(&mut self.program);
    }

    pub fn single_step_simulation(&mut self, dt_ms: u32) {
        self.simulator.step(&mut self.program, dt_ms);
    }

    pub fn toggle_simulation(&mut self) {
        if self.simulator.is_running() {
            self.stop_simulation();
        } else {
            self.start_simulation();
        }
    }

    pub fn toggle_input(&mut self, name: &str) -> bool {
        let res = self.simulator.toggle_input(name);
        if self.simulator.is_step() {
            self.simulator.step_scan(&mut self.program, 0);
        }
        res
    }

    pub fn set_input(&mut self, name: &str, val: bool) {
        self.simulator.set_input(name, val);
        if self.simulator.is_step() {
            self.simulator.step_scan(&mut self.program, 0);
        }
    }

    pub fn force_bit(&mut self, addr: u8, val: bool) {
        self.simulator.force_bit(addr, val);
        self.simulator.evaluate_conduction_only(&mut self.program);
    }

    pub fn unforce_bit(&mut self, addr: u8) {
        self.simulator.unforce_bit(addr);
        self.simulator.evaluate_conduction_only(&mut self.program);
    }

    pub fn clear_all_forces(&mut self) {
        self.simulator.clear_all_forces();
        self.simulator.evaluate_conduction_only(&mut self.program);
    }

    pub fn is_bit_forced(&self, addr: u8) -> Option<bool> {
        self.simulator.is_bit_forced(addr)
    }

    pub fn write_word_register(&mut self, addr: u8, val: i32) {
        self.simulator.registers.insert(format!("D{}", addr), val);
        if addr < 10 {
            self.simulator.registers.insert(format!("D{:02}", addr), val);
        }
        self.simulator.evaluate_conduction_only(&mut self.program);
    }

    /// Update process image from an Online Monitoring Status Snapshot and re-evaluate ladder conduction
    pub fn apply_online_snapshot(&mut self, snapshot: &PlcStatusSnapshot) {
        self.simulator
            .apply_online_snapshot_with_octal(snapshot, true);
        if snapshot.running {
            self.simulator.evaluate_conduction_only(&mut self.program);
        } else {
            self.simulator.clear_conduction(&mut self.program);
        }
    }

    /// Capture status snapshot from current document/simulator state (including FX program signature)
    pub fn capture_status_snapshot(&self) -> PlcStatusSnapshot {
        let mut snap = self.simulator.capture_status_snapshot();
        let (prog_len, prog_crc) = match crate::fx_compiler::compile_ladder_to_fx(&self.program) {
            Ok(compiled) => (
                compiled.bytes.len().min(u16::MAX as usize) as u16,
                crate::fx_protocol::compute_backup_checksum(&compiled.bytes),
            ),
            Err(_) => (0, 0),
        };
        snap.prog_len = prog_len;
        snap.prog_crc = prog_crc;
        snap
    }

    /// Enable or disable Online Monitoring mode
    pub fn set_online_mode(&mut self, enabled: bool) {
        self.simulator.online_mode = enabled;
        if enabled {
            self.simulator.evaluate_conduction_only(&mut self.program);
        } else if self.simulator.is_stopped() {
            // Clear energized states if not simulating
            self.clear_conduction();
        }
    }

    /// Clear visual power flow and de-energize all elements on the canvas
    pub fn clear_conduction(&mut self) {
        self.simulator.clear_conduction(&mut self.program);
    }

    pub fn selected_rung_mut(&mut self) -> Option<&mut Rung> {
        let idx = self.selected_rung_idx?;
        self.program.rungs.get_mut(idx)
    }

    pub fn selected_element(&self) -> Option<&LadderElement> {
        let target_id = self.selected_element_id?;
        self.element_by_id(target_id)
    }

    pub fn element_by_id(&self, target_id: u64) -> Option<&LadderElement> {
        fn find_in_element(el: &LadderElement, target_id: u64) -> Option<&LadderElement> {
            if el.id == target_id {
                return Some(el);
            }
            for path in &el.branch_paths {
                for sub in path {
                    if let Some(found) = find_in_element(sub, target_id) {
                        return Some(found);
                    }
                }
            }
            None
        }
        for rung in &self.program.rungs {
            for el in &rung.elements {
                if let Some(found) = find_in_element(el, target_id) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn selected_element_mut(&mut self) -> Option<&mut LadderElement> {
        let target_id = self.selected_element_id?;
        self.element_by_id_mut(target_id)
    }

    pub fn element_by_id_mut(&mut self, target_id: u64) -> Option<&mut LadderElement> {
        for rung in &mut self.program.rungs {
            for el in &mut rung.elements {
                if el.id == target_id {
                    return Some(el);
                }
                for path in &mut el.branch_paths {
                    for sub in path {
                        if sub.id == target_id {
                            return Some(sub);
                        }
                    }
                }
            }
        }
        None
    }

    /// Return all occurrences `(rung_idx, elem_id, element_type)` of a given PLC address
    pub fn find_address_usages(&self, addr: &str) -> Vec<(usize, u64, TypeTag)> {
        let clean = addr.trim();
        let canon = LadderProgram::canonical_address(clean);
        let mut usages = Vec::new();
        for (r_idx, rung) in self.program.rungs.iter().enumerate() {
            for el in &rung.elements {
                if el.element_type == TypeTag::Branch {
                    for path in &el.branch_paths {
                        for sub in path {
                            if sub.name.eq_ignore_ascii_case(clean)
                                || sub.name.eq_ignore_ascii_case(&canon)
                                || LadderProgram::canonical_address(&sub.name).eq_ignore_ascii_case(&canon)
                            {
                                usages.push((r_idx, sub.id, sub.element_type));
                            }
                        }
                    }
                } else if el.name.eq_ignore_ascii_case(clean)
                    || el.name.eq_ignore_ascii_case(&canon)
                    || LadderProgram::canonical_address(&el.name).eq_ignore_ascii_case(&canon)
                {
                    usages.push((r_idx, el.id, el.element_type));
                }
            }
        }
        usages
    }

    /// Resolve symbol name for an address from GlobalSymbolTable or IO mappings.
    pub fn resolve_symbol_for_address(&self, address: &str) -> Option<String> {
        self.program.resolve_symbol(address).map(|s| s.to_string())
    }

    /// Resolve display symbol for an element: checks user GlobalSymbolTable / IO table first,
    /// then element's explicit symbol, then built-in FX special register auto-tag, then elem.name.
    pub fn resolve_element_symbol<'a>(&'a self, elem: &'a LadderElement) -> &'a str {
        if let Some(sym) = self.program.resolve_user_symbol(&elem.name) {
            sym
        } else if !elem.symbol.is_empty() && !elem.symbol.eq_ignore_ascii_case(&elem.name) {
            &elem.symbol
        } else if let Some(tag) = crate::special_regs::special_register_auto_tag(&elem.name) {
            tag
        } else {
            &elem.name
        }
    }

    /// Set symbol in Global Symbol Table (Single Source of Truth) and cascade update across all
    /// elements in the project that reference this address, as well as the IO mapping table.
    pub fn set_global_symbol(&mut self, address: &str, symbol: &str, comment: Option<&str>) -> usize {
        let clean_addr = address.trim();
        if clean_addr.is_empty() {
            return 0;
        }
        let canon = LadderProgram::canonical_address(clean_addr);
        let clean_sym = symbol.trim();

        // 1. Update GlobalSymbolTable
        self.program.symbols.set_symbol(clean_addr, clean_sym, comment);

        // 2. Synchronize IO mappings table
        for io in &mut self.program.io_mappings {
            if io.plc_address.eq_ignore_ascii_case(clean_addr)
                || io.iec_address.eq_ignore_ascii_case(clean_addr)
                || io.plc_address.eq_ignore_ascii_case(&canon)
                || io.iec_address.eq_ignore_ascii_case(&canon)
            {
                io.symbol = clean_sym.to_string();
                if let Some(c) = comment {
                    if !c.is_empty() {
                        io.description = c.to_string();
                    }
                }
            }
        }

        // 3. Cascade update all matching elements across all rungs (including parallel branches)
        let mut count = 0;
        fn update_elem_sym(el: &mut LadderElement, raw_addr: &str, canon_addr: &str, new_sym: &str, count: &mut usize) {
            if el.element_type != TypeTag::Branch {
                if el.name.eq_ignore_ascii_case(raw_addr)
                    || el.name.eq_ignore_ascii_case(canon_addr)
                    || LadderProgram::canonical_address(&el.name).eq_ignore_ascii_case(canon_addr)
                {
                    el.symbol = new_sym.to_string();
                    *count += 1;
                }
            }
            for path in &mut el.branch_paths {
                for sub in path {
                    update_elem_sym(sub, raw_addr, canon_addr, new_sym, count);
                }
            }
        }

        for rung in &mut self.program.rungs {
            for el in &mut rung.elements {
                update_elem_sym(el, clean_addr, &canon, clean_sym, &mut count);
            }
        }

        if count > 0 {
            self.is_dirty = true;
        }

        count
    }

    /// Navigate left/right across elements in the currently selected rung
    pub fn select_neighbor_element(&mut self, delta: isize) {
        let r_idx = self.selected_rung_idx.unwrap_or(0);
        let Some(rung) = self.program.rungs.get(r_idx) else {
            return;
        };
        let mut flat_ids = Vec::new();
        for el in &rung.elements {
            if el.element_type == TypeTag::Branch {
                for path in &el.branch_paths {
                    for sub in path {
                        flat_ids.push(sub.id);
                    }
                }
            } else {
                flat_ids.push(el.id);
            }
        }
        if flat_ids.is_empty() {
            self.clear_element_selection();
            return;
        }
        if let Some(cur_id) = self.selected_element_id {
            if let Some(pos) = flat_ids.iter().position(|&id| id == cur_id) {
                let next_pos = (pos as isize + delta).clamp(0, flat_ids.len() as isize - 1) as usize;
                let nid = flat_ids[next_pos];
                self.selected_element_id = Some(nid);
                self.selected_element_ids = vec![nid];
                return;
            }
        }
        let nid = flat_ids[0];
        self.selected_element_id = Some(nid);
        self.selected_element_ids = vec![nid];
    }

    /// Navigate up/down across rungs and select the first element in that rung
    pub fn select_neighbor_rung(&mut self, delta: isize) {
        if self.program.rungs.is_empty() {
            return;
        }
        let cur = self.selected_rung_idx.unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, self.program.rungs.len() as isize - 1) as usize;
        self.selected_rung_idx = Some(next);
        let rung = &self.program.rungs[next];
        let first_id = rung.elements.first().and_then(|el| {
            if el.element_type == TypeTag::Branch {
                el.branch_paths.first().and_then(|p| p.first()).map(|s| s.id)
            } else {
                Some(el.id)
            }
        });
        self.selected_element_id = first_id;
        self.selected_element_ids = first_id.into_iter().collect();
    }

    pub fn select_by_name(&mut self, name: &str) {
        for (r_idx, rung) in self.program.rungs.iter().enumerate() {
            for el in &rung.elements {
                if el.name == name {
                    self.set_single_selection(Some(r_idx), el.id);
                    return;
                }
                for path in &el.branch_paths {
                    for sub in path {
                        if sub.name == name {
                            self.set_single_selection(Some(r_idx), sub.id);
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Remove and return an element by ID from anywhere in the program, cleaning up empty branches
    fn take_element_by_id(&mut self, target_id: u64) -> Option<LadderElement> {
        for rung in &mut self.program.rungs {
            if let Some(pos) = rung.elements.iter().position(|e| e.id == target_id) {
                return Some(rung.elements.remove(pos));
            }
            let mut removed: Option<LadderElement> = None;
            for el in &mut rung.elements {
                for path in &mut el.branch_paths {
                    if let Some(pos) = path.iter().position(|e| e.id == target_id) {
                        removed = Some(path.remove(pos));
                        break;
                    }
                }
                if removed.is_some() {
                    el.branch_paths.retain(|p| !p.is_empty());
                    break;
                }
            }
            if removed.is_some() {
                // Unwrap single-path branch back into series elements if only 1 path remains
                let mut i = 0;
                while i < rung.elements.len() {
                    if rung.elements[i].element_type == TypeTag::Branch {
                        if rung.elements[i].branch_paths.is_empty() {
                            rung.elements.remove(i);
                            continue;
                        } else if rung.elements[i].branch_paths.len() == 1 {
                            let single_path = rung.elements.remove(i).branch_paths.remove(0);
                            for (offset, item) in single_path.into_iter().enumerate() {
                                rung.elements.insert(i + offset, item);
                            }
                        }
                    }
                    i += 1;
                }
                return removed;
            }
        }
        None
    }

    pub fn delete_selected_element(&mut self) {
        let mut targets = self.selected_element_ids.clone();
        if let Some(id) = self.selected_element_id {
            if !targets.contains(&id) {
                targets.push(id);
            }
        }
        if targets.is_empty() {
            return;
        }
        self.push_undo_snapshot();
        let mut any_removed = false;
        for id in targets {
            if self.take_element_by_id(id).is_some() {
                any_removed = true;
            }
        }
        if any_removed {
            self.clear_element_selection();
            self.is_dirty = true;
        } else {
            self.undo_stack.pop();
        }
    }

    pub fn toggle_selected_elements_mode(&mut self) {
        let mut targets = self.selected_element_ids.clone();
        if let Some(id) = self.selected_element_id {
            if !targets.contains(&id) {
                targets.push(id);
            }
        }
        if targets.is_empty() {
            return;
        }
        self.push_undo_snapshot();
        for id in targets {
            if let Some(el) = self.element_by_id_mut(id) {
                match el.element_type {
                    TypeTag::Contact => {
                        el.contact_mode = match el.contact_mode {
                            ContactMode::NormallyOpen => ContactMode::NormallyClosed,
                            ContactMode::NormallyClosed => ContactMode::RisingEdge,
                            ContactMode::RisingEdge => ContactMode::FallingEdge,
                            ContactMode::FallingEdge => ContactMode::NormallyOpen,
                        };
                    }
                    TypeTag::Coil => {
                        el.coil_mode = match el.coil_mode {
                            CoilMode::Normal => CoilMode::SetLatch,
                            CoilMode::SetLatch => CoilMode::ResetUnlatch,
                            CoilMode::ResetUnlatch => CoilMode::Normal,
                        };
                    }
                    _ => {}
                }
            }
        }
        self.is_dirty = true;
    }

    /// Rule R30 Transactional Edit Guard: roll back if an edit introduces new structural/topology errors.
    #[allow(clippy::too_many_arguments)]
    fn rollback_if_structural_regression(
        &mut self,
        before_structural_errors: usize,
        prev_program: LadderProgram,
        pushed_undo: bool,
        prev_rung: Option<usize>,
        prev_sel_id: Option<u64>,
        prev_sel_ids: Vec<u64>,
        prev_dirty: bool,
    ) -> bool {
        let report = crate::validator::validate_program(&self.program);
        let after = report.structural_errors();
        if after.len() > before_structural_errors {
            if pushed_undo {
                self.undo_stack.pop();
            }
            self.program = prev_program;
            self.selected_rung_idx = prev_rung;
            self.selected_element_id = prev_sel_id;
            self.selected_element_ids = prev_sel_ids;
            self.is_dirty = prev_dirty;
            self.last_edit_rejection = after
                .first()
                .map(|i| format!("[{}] {}", i.rule_id, i.message));
            true
        } else {
            self.last_edit_rejection = None;
            false
        }
    }

    /// Drag & Drop: Move an existing element `dragged_id` to `target_rung_idx` (relative to `target_elem_id` or appended to rung)
    pub fn move_element(
        &mut self,
        dragged_id: u64,
        target_rung_idx: usize,
        target_elem_id: Option<u64>,
        pos: InsertPosition,
    ) -> bool {
        if Some(dragged_id) == target_elem_id {
            return false;
        }
        if target_rung_idx >= self.program.rungs.len() {
            return self.move_element_to_new_rung(dragged_id, None);
        }
        let before_errs = crate::validator::validate_program(&self.program)
            .structural_errors()
            .len();
        let prev_program = self.program.clone();
        let prev_rung = self.selected_rung_idx;
        let prev_sel_id = self.selected_element_id;
        let prev_sel_ids = self.selected_element_ids.clone();
        let prev_dirty = self.is_dirty;
        let pushed_undo = self.undo_stack.last() != Some(&self.program);

        self.push_undo_snapshot();
        let elem = match self.take_element_by_id(dragged_id) {
            Some(el) => el,
            None => {
                if pushed_undo {
                    self.undo_stack.pop();
                }
                return false;
            }
        };

        self.selected_rung_idx = Some(target_rung_idx.min(self.program.rungs.len().saturating_sub(1)));
        self.selected_element_id = target_elem_id;
        self.selected_element_ids = target_elem_id.into_iter().collect();
        self.insert_existing_element(elem, pos);
        self.selected_element_id = Some(dragged_id);
        self.selected_element_ids = vec![dragged_id];
        self.is_dirty = true;

        if self.rollback_if_structural_regression(
            before_errs,
            prev_program,
            pushed_undo,
            prev_rung,
            prev_sel_id,
            prev_sel_ids,
            prev_dirty,
        ) {
            return false;
        }
        true
    }

    /// Move an existing element to a newly created rung (either at `insert_at_rung_idx` or appended).
    pub fn move_element_to_new_rung(&mut self, dragged_id: u64, insert_at_rung_idx: Option<usize>) -> bool {
        self.push_undo_snapshot();
        let elem = match self.take_element_by_id(dragged_id) {
            Some(el) => el,
            None => {
                self.undo_stack.pop();
                return false;
            }
        };
        let new_idx = match insert_at_rung_idx {
            Some(idx) => self.program.insert_rung(idx),
            None => self.program.add_rung(),
        };
        self.selected_rung_idx = Some(new_idx);
        self.selected_element_id = None;
        self.selected_element_ids.clear();
        self.insert_existing_element(elem, InsertPosition::AppendRung);
        self.selected_element_id = Some(dragged_id);
        self.selected_element_ids = vec![dragged_id];
        self.is_dirty = true;
        true
    }

    /// Drag & Drop (Ctrl+Drag): Copy an existing element `source_id` to `target_rung_idx`
    /// (relative to `target_elem_id` or appended to rung), keeping the original intact.
    pub fn copy_element(
        &mut self,
        source_id: u64,
        target_rung_idx: usize,
        target_elem_id: Option<u64>,
        pos: InsertPosition,
    ) -> Option<u64> {
        if target_rung_idx >= self.program.rungs.len() {
            return self.copy_element_to_new_rung(source_id, None);
        }
        let mut cloned = self.element_by_id(source_id)?.clone();

        let before_errs = crate::validator::validate_program(&self.program)
            .structural_errors()
            .len();
        let prev_program = self.program.clone();
        let prev_rung = self.selected_rung_idx;
        let prev_sel_id = self.selected_element_id;
        let prev_sel_ids = self.selected_element_ids.clone();
        let prev_dirty = self.is_dirty;
        let pushed_undo = self.undo_stack.last() != Some(&self.program);

        self.push_undo_snapshot();
        self.sync_next_element_id();
        self.assign_fresh_ids(&mut cloned);
        let new_id = cloned.id;

        self.selected_rung_idx = Some(target_rung_idx.min(self.program.rungs.len().saturating_sub(1)));
        self.selected_element_id = target_elem_id;
        self.selected_element_ids = target_elem_id.into_iter().collect();
        self.insert_existing_element(cloned, pos);
        self.selected_element_id = Some(new_id);
        self.selected_element_ids = vec![new_id];
        self.is_dirty = true;

        if self.rollback_if_structural_regression(
            before_errs,
            prev_program,
            pushed_undo,
            prev_rung,
            prev_sel_id,
            prev_sel_ids,
            prev_dirty,
        ) {
            return None;
        }
        Some(new_id)
    }

    /// Copy an existing element to a newly created rung (either at `insert_at_rung_idx` or appended).
    pub fn copy_element_to_new_rung(
        &mut self,
        source_id: u64,
        insert_at_rung_idx: Option<usize>,
    ) -> Option<u64> {
        let mut cloned = self.element_by_id(source_id)?.clone();
        self.push_undo_snapshot();
        self.sync_next_element_id();
        self.assign_fresh_ids(&mut cloned);
        let new_id = cloned.id;
        let new_idx = match insert_at_rung_idx {
            Some(idx) => self.program.insert_rung(idx),
            None => self.program.add_rung(),
        };
        self.selected_rung_idx = Some(new_idx);
        self.selected_element_id = None;
        self.selected_element_ids.clear();
        self.insert_existing_element(cloned, InsertPosition::AppendRung);
        self.selected_element_id = Some(new_id);
        self.selected_element_ids = vec![new_id];
        self.is_dirty = true;
        Some(new_id)
    }

    /// Insert a new element into a newly created rung (either at `insert_at_rung_idx` or appended).
    pub fn insert_element_to_new_rung(&mut self, mut elem: LadderElement, insert_at_rung_idx: Option<usize>) -> usize {
        self.push_undo_snapshot();
        if elem.id == 0 {
            elem.id = self.program.alloc_id();
        }
        for path in &mut elem.branch_paths {
            for sub in path {
                if sub.id == 0 {
                    sub.id = self.program.alloc_id();
                }
            }
        }
        let new_idx = match insert_at_rung_idx {
            Some(idx) => self.program.insert_rung(idx),
            None => self.program.add_rung(),
        };
        self.selected_rung_idx = Some(new_idx);
        self.selected_element_id = None;
        self.selected_element_ids.clear();
        self.insert_existing_element(elem, InsertPosition::AppendRung);
        new_idx
    }

    pub fn insert_element(&mut self, mut elem: LadderElement, pos: InsertPosition) {
        let before_errs = crate::validator::validate_program(&self.program)
            .structural_errors()
            .len();
        let prev_program = self.program.clone();
        let prev_rung = self.selected_rung_idx;
        let prev_sel_id = self.selected_element_id;
        let prev_sel_ids = self.selected_element_ids.clone();
        let prev_dirty = self.is_dirty;
        let pushed_undo = self.undo_stack.last() != Some(&self.program);

        self.push_undo_snapshot();
        if elem.id == 0 {
            elem.id = self.program.alloc_id();
        }
        for path in &mut elem.branch_paths {
            for sub in path {
                if sub.id == 0 {
                    sub.id = self.program.alloc_id();
                }
            }
        }
        self.insert_existing_element(elem, pos);
        self.rollback_if_structural_regression(
            before_errs,
            prev_program,
            pushed_undo,
            prev_rung,
            prev_sel_id,
            prev_sel_ids,
            prev_dirty,
        );
    }

    pub fn insert_parallel_to_selection(&mut self, mut elem: LadderElement, top: bool) {
        let before_errs = crate::validator::validate_program(&self.program)
            .structural_errors()
            .len();
        let prev_program = self.program.clone();
        let prev_rung = self.selected_rung_idx;
        let prev_sel_id = self.selected_element_id;
        let prev_sel_ids = self.selected_element_ids.clone();
        let prev_dirty = self.is_dirty;
        let pushed_undo = self.undo_stack.last() != Some(&self.program);

        self.push_undo_snapshot();
        if elem.id == 0 {
            elem.id = self.program.alloc_id();
        }
        for path in &mut elem.branch_paths {
            for sub in path {
                if sub.id == 0 {
                    sub.id = self.program.alloc_id();
                }
            }
        }
        let pos = if top {
            InsertPosition::TopParallel
        } else {
            InsertPosition::BottomParallel
        };
        self.insert_existing_element(elem, pos);
        self.rollback_if_structural_regression(
            before_errs,
            prev_program,
            pushed_undo,
            prev_rung,
            prev_sel_id,
            prev_sel_ids,
            prev_dirty,
        );
    }

    pub fn insert_series_to_selection(&mut self, mut elem: LadderElement, after: bool) {
        let before_errs = crate::validator::validate_program(&self.program)
            .structural_errors()
            .len();
        let prev_program = self.program.clone();
        let prev_rung = self.selected_rung_idx;
        let prev_sel_id = self.selected_element_id;
        let prev_sel_ids = self.selected_element_ids.clone();
        let prev_dirty = self.is_dirty;
        let pushed_undo = self.undo_stack.last() != Some(&self.program);

        self.push_undo_snapshot();
        if elem.id == 0 {
            elem.id = self.program.alloc_id();
        }
        for path in &mut elem.branch_paths {
            for sub in path {
                if sub.id == 0 {
                    sub.id = self.program.alloc_id();
                }
            }
        }
        let pos = if after {
            InsertPosition::Right
        } else {
            InsertPosition::Left
        };
        self.insert_existing_element(elem, pos);
        self.rollback_if_structural_regression(
            before_errs,
            prev_program,
            pushed_undo,
            prev_rung,
            prev_sel_id,
            prev_sel_ids,
            prev_dirty,
        );
    }

    fn insert_existing_element(&mut self, mut elem: LadderElement, pos: InsertPosition) {
        // Resolve symbol from Global Symbol Table (Single Source of Truth) or special register auto-tag.
        // Skip symbol overwrite for FxFunc elements whose `symbol` holds the instruction mnemonic.
        if elem.element_type != TypeTag::FxFunc {
            if let Some(sym) = self.program.resolve_user_symbol(&elem.name) {
                if !sym.is_empty() {
                    elem.symbol = sym.to_string();
                }
            } else if elem.symbol.is_empty() || elem.symbol.eq_ignore_ascii_case(&elem.name) {
                if let Some(tag) = crate::special_regs::special_register_auto_tag(&elem.name) {
                    elem.symbol = tag.to_string();
                }
            }
        }

        let elem_id = elem.id;
        let branch_alloc_id = self.program.alloc_id();

        let mut sel_ids = self.selected_element_ids.clone();
        if sel_ids.is_empty() {
            if let Some(tid) = self.selected_element_id {
                sel_ids.push(tid);
            }
        }

        if !sel_ids.is_empty() && pos != InsertPosition::AppendRung {
            for (r_idx, rung) in self.program.rungs.iter_mut().enumerate() {
                // Find all matching element indices in this rung
                let matching_indices: Vec<usize> = rung
                    .elements
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| sel_ids.contains(&e.id))
                    .map(|(i, _)| i)
                    .collect();

                if !matching_indices.is_empty() {
                    let min_idx = *matching_indices.iter().min().unwrap();
                    let max_idx = *matching_indices.iter().max().unwrap();

                    match pos {
                        InsertPosition::Left => {
                            rung.elements.insert(min_idx, elem);
                        }
                        InsertPosition::Right => {
                            let next_pos = (max_idx + 1).min(rung.elements.len());
                            rung.elements.insert(next_pos, elem);
                        }
                        InsertPosition::TopParallel => {
                            if matching_indices.len() == 1
                                && rung.elements[min_idx].element_type == TypeTag::Branch
                            {
                                rung.elements[min_idx].branch_paths.insert(0, vec![elem]);
                            } else {
                                let group: Vec<LadderElement> =
                                    rung.elements.drain(min_idx..=max_idx).collect();
                                let branch = LadderElement::new_branch(
                                    branch_alloc_id,
                                    vec![vec![elem], group],
                                );
                                rung.elements.insert(min_idx, branch);
                            }
                        }
                        InsertPosition::BottomParallel => {
                            if matching_indices.len() == 1
                                && rung.elements[min_idx].element_type == TypeTag::Branch
                            {
                                rung.elements[min_idx].branch_paths.push(vec![elem]);
                            } else {
                                let group: Vec<LadderElement> =
                                    rung.elements.drain(min_idx..=max_idx).collect();
                                let branch = LadderElement::new_branch(
                                    branch_alloc_id,
                                    vec![group, vec![elem]],
                                );
                                rung.elements.insert(min_idx, branch);
                            }
                        }
                        InsertPosition::AppendRung => {}
                    }
                    self.selected_rung_idx = Some(r_idx);
                    self.selected_element_id = Some(elem_id);
                    self.selected_element_ids = vec![elem_id];
                    self.is_dirty = true;
                    return;
                }

                // Check inside parallel branch paths
                for el in &mut rung.elements {
                    if el.element_type == TypeTag::Branch {
                        for p_idx in 0..el.branch_paths.len() {
                            let matching_sub: Vec<usize> = el.branch_paths[p_idx]
                                .iter()
                                .enumerate()
                                .filter(|(_, s)| sel_ids.contains(&s.id))
                                .map(|(i, _)| i)
                                .collect();

                            if !matching_sub.is_empty() {
                                let min_sub = *matching_sub.iter().min().unwrap();
                                let max_sub = *matching_sub.iter().max().unwrap();

                                match pos {
                                    InsertPosition::Left => {
                                        el.branch_paths[p_idx].insert(min_sub, elem);
                                    }
                                    InsertPosition::Right | InsertPosition::AppendRung => {
                                        let next_pos =
                                            (max_sub + 1).min(el.branch_paths[p_idx].len());
                                        el.branch_paths[p_idx].insert(next_pos, elem);
                                    }
                                    InsertPosition::TopParallel => {
                                        if min_sub == 0
                                            && max_sub == el.branch_paths[p_idx].len() - 1
                                        {
                                            el.branch_paths.insert(p_idx, vec![elem]);
                                        } else {
                                            let sub_group: Vec<LadderElement> =
                                                el.branch_paths[p_idx]
                                                    .drain(min_sub..=max_sub)
                                                    .collect();
                                            let nested = LadderElement::new_branch(
                                                branch_alloc_id,
                                                vec![vec![elem], sub_group],
                                            );
                                            el.branch_paths[p_idx].insert(min_sub, nested);
                                        }
                                    }
                                    InsertPosition::BottomParallel => {
                                        if min_sub == 0
                                            && max_sub == el.branch_paths[p_idx].len() - 1
                                        {
                                            el.branch_paths.insert(p_idx + 1, vec![elem]);
                                        } else {
                                            let sub_group: Vec<LadderElement> =
                                                el.branch_paths[p_idx]
                                                    .drain(min_sub..=max_sub)
                                                    .collect();
                                            let nested = LadderElement::new_branch(
                                                branch_alloc_id,
                                                vec![sub_group, vec![elem]],
                                            );
                                            el.branch_paths[p_idx].insert(min_sub, nested);
                                        }
                                    }
                                }
                                self.selected_rung_idx = Some(r_idx);
                                self.selected_element_id = Some(elem_id);
                                self.selected_element_ids = vec![elem_id];
                                self.is_dirty = true;
                                return;
                            }
                        }
                    }
                }
            }
        }

        // Default: insert on selected rung (before right-aligned coil if not right-aligned itself)
        let is_right = elem.is_right_aligned();
        if let Some(rung) = self.selected_rung_mut() {
            if !is_right {
                if let Some(coil_pos) = rung
                    .elements
                    .iter()
                    .position(|e| e.is_right_aligned())
                {
                    rung.elements.insert(coil_pos, elem);
                } else {
                    rung.elements.push(elem);
                }
            } else {
                rung.elements.push(elem);
            }
            self.selected_element_id = Some(elem_id);
            self.selected_element_ids = vec![elem_id];
            self.is_dirty = true;
        }
    }

    pub fn add_element_to_selected_rung(&mut self, elem: LadderElement) {
        self.insert_element(elem, InsertPosition::AppendRung);
    }

    pub fn load_from_il_str(&mut self, content: &str) -> Result<(), String> {
        let mut prog = IlParser::parse(content)?;
        prog.sync_symbols_from_elements_and_io();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.program = prog;
        self.simulator = PlcSimulator::default();
        self.selected_rung_idx = Some(0);
        self.selected_element_id = None;
        self.selected_element_ids.clear();
        self.is_dirty = false;
        Ok(())
    }

    pub fn load_from_gxw_bytes(
        &mut self,
        data: &[u8],
    ) -> Result<crate::GxwImportReport, String> {
        let (prog, report) = crate::parse_gxw_bytes(data)?;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.program = prog;
        self.simulator = PlcSimulator::default();
        self.selected_rung_idx = Some(0);
        self.selected_element_id = None;
        self.selected_element_ids.clear();
        self.is_dirty = false;
        Ok(report)
    }

    pub fn load_from_gxw_file(
        &mut self,
        path: &std::path::Path,
    ) -> Result<crate::GxwImportReport, String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read GXW file '{}': {}", path.display(), e))?;
        self.load_from_gxw_bytes(&bytes)
    }

    pub fn export_to_il_str(&self) -> String {
        IlParser::export_il(&self.program)
    }

    pub fn export_gx_works2_steps(&self) -> Result<(Vec<crate::IlStepLine>, usize), String> {
        IlParser::export_gx_works2_steps(&self.program)
    }

    pub fn export_gx_works2_il(&self, include_steps: bool) -> Result<String, String> {
        IlParser::export_gx_works2_il(&self.program, include_steps)
    }

    /// Apply edited Instruction List (Full IEC IL or Pure GX Works2 IL, with or without step
    /// numbers) onto the active Ladder document as a single undoable operation.
    pub fn apply_il_str(&mut self, content: &str) -> Result<(), String> {
        let mut prog = IlParser::parse(content)?;

        let has_var_section = content.lines().any(|l| {
            let t = l.trim();
            t == "VAR"
                || t.starts_with("VAR ")
                || t.starts_with("VAR\t")
                || t == "VAR_INPUT"
                || t == "VAR_OUTPUT"
                || t == "VAR_GLOBAL"
        });
        let has_hw_header = content
            .lines()
            .any(|l| l.contains("Target Hardware:") || l.contains("HARDWARE:"));

        if !has_var_section {
            prog.io_mappings = self.program.io_mappings.clone();
            prog.symbols = self.program.symbols.clone();
            if prog.io_config_counts.is_none() {
                prog.io_config_counts = self.program.io_config_counts;
            }

            fn enrich_from_existing(
                elements: &mut [LadderElement],
                symbols: &crate::ladder::GlobalSymbolTable,
                io_mappings: &[crate::ladder::IOPortMapping],
            ) {
                for el in elements {
                    if el.element_type == TypeTag::Branch {
                        for path in &mut el.branch_paths {
                            enrich_from_existing(path, symbols, io_mappings);
                        }
                    } else if el.element_type != TypeTag::FxFunc {
                        if let Some(rec) = symbols.get_record(&el.name) {
                            if !rec.symbol.is_empty() {
                                el.symbol = rec.symbol.clone();
                            }
                            if !rec.comment.is_empty() {
                                el.comment = rec.comment.clone();
                            }
                        } else {
                            let canon = LadderProgram::canonical_address(&el.name);
                            if let Some(io) = io_mappings.iter().find(|io| {
                                io.plc_address.eq_ignore_ascii_case(&el.name)
                                    || io.iec_address.eq_ignore_ascii_case(&el.name)
                                    || io.plc_address.eq_ignore_ascii_case(&canon)
                                    || io.iec_address.eq_ignore_ascii_case(&canon)
                            }) {
                                if !io.symbol.is_empty() {
                                    el.symbol = io.symbol.clone();
                                }
                                if !io.description.is_empty() {
                                    el.comment = io.description.clone();
                                }
                            } else {
                                el.symbol = el.name.clone();
                                el.comment.clear();
                            }
                        }
                    }
                }
            }

            for rung in &mut prog.rungs {
                enrich_from_existing(
                    &mut rung.elements,
                    &self.program.symbols,
                    &self.program.io_mappings,
                );
            }
        }

        if !has_hw_header {
            prog.hardware = self.program.hardware.clone();
        }
        prog.fx_parameter_header = self.program.fx_parameter_header.clone();
        if !self.program.title.is_empty() {
            prog.title = self.program.title.clone();
        }
        prog.sync_symbols_from_elements_and_io();

        self.push_undo_snapshot();
        self.program = prog;
        self.sync_next_element_id();
        if self.program.rungs.is_empty() {
            self.selected_rung_idx = None;
        } else {
            let idx = self.selected_rung_idx.unwrap_or(0);
            self.selected_rung_idx = Some(idx.min(self.program.rungs.len() - 1));
        }
        self.selected_element_id = None;
        self.selected_element_ids.clear();
        self.is_dirty = true;
        Ok(())
    }

    pub fn load_from_ld_str(&mut self, content: &str) -> Result<(), String> {
        self.load_from_il_str(content)
    }

    pub fn export_to_ld_str(&self) -> String {
        self.export_to_il_str()
    }

    pub fn generate_il_code(&self) -> String {
        IlParser::generate_il_code(&self.program, self.selected_rung_idx)
    }

    pub fn generate_il_code_online(&self) -> String {
        IlParser::generate_il_code_online(&self.program, self.selected_rung_idx)
    }

    pub fn generate_plclib_code(&self) -> String {
        self.generate_il_code()
    }

    pub fn map_io_to_iec_var_table(&self) -> String {
        self.program.map_io_to_iec_var_table()
    }

    pub fn map_io_to_iec_var_table_with_options(&self, use_symbol_name: bool) -> String {
        self.program.map_io_to_iec_var_table_with_options(use_symbol_name)
    }

    // ------------------------------------------------------------------
    // Clipboard (element-level Copy / Cut / Paste, network paste)
    // ------------------------------------------------------------------

    /// Largest element id currently used anywhere in the program (0 if none).
    fn max_element_id(&self) -> u64 {
        fn walk(el: &LadderElement, max: &mut u64) {
            *max = (*max).max(el.id);
            for path in &el.branch_paths {
                for sub in path {
                    walk(sub, max);
                }
            }
        }
        let mut max = 0;
        for rung in &self.program.rungs {
            for el in &rung.elements {
                walk(el, &mut max);
            }
        }
        max
    }

    /// Make sure `next_element_id` is above every id in use, so `alloc_id` never hands out duplicates.
    fn sync_next_element_id(&mut self) {
        let min_next = self.max_element_id() + 1;
        if self.program.next_element_id < min_next {
            self.program.next_element_id = min_next;
        }
    }

    /// Give `el` (and all nested branch elements) brand-new unique ids and clear runtime state.
    fn assign_fresh_ids(&mut self, el: &mut LadderElement) {
        el.id = self.program.alloc_id();
        el.is_energized = false;
        el.current_accum = 0;
        el.is_done = false;
        for path in &mut el.branch_paths {
            for sub in path {
                self.assign_fresh_ids(sub);
            }
        }
    }

    /// All currently selected element ids (multi-selection plus primary selection).
    pub fn selected_ids(&self) -> Vec<u64> {
        let mut ids = self.selected_element_ids.clone();
        if let Some(id) = self.selected_element_id {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    /// Clone the selected elements in program order (rung by rung, left to right).
    pub fn copy_selected(&self) -> Vec<LadderElement> {
        fn walk(el: &LadderElement, ids: &[u64], out: &mut Vec<LadderElement>) {
            if ids.contains(&el.id) {
                out.push(el.clone());
                return;
            }
            for path in &el.branch_paths {
                for sub in path {
                    walk(sub, ids, out);
                }
            }
        }
        let ids = self.selected_ids();
        let mut out = Vec::new();
        if ids.is_empty() {
            return out;
        }
        for rung in &self.program.rungs {
            for el in &rung.elements {
                walk(el, &ids, &mut out);
            }
        }
        out
    }

    /// Copy the selection and then delete it (one undo step). Returns the cut elements.
    pub fn cut_selected(&mut self) -> Vec<LadderElement> {
        let els = self.copy_selected();
        if !els.is_empty() {
            self.delete_selected_element();
        }
        els
    }

    /// Paste clones of `els` relative to the current selection (or appended to the selected rung).
    ///
    /// Every pasted element (including nested branch elements) gets a fresh unique id.
    /// The first element is placed at `pos`; the following ones are chained in series after it.
    /// Pushes exactly one undo snapshot. Returns the new top-level element ids (also selected).
    pub fn paste_elements(&mut self, els: &[LadderElement], pos: InsertPosition) -> Vec<u64> {
        if els.is_empty() {
            return Vec::new();
        }
        let before_errs = crate::validator::validate_program(&self.program)
            .structural_errors()
            .len();
        let prev_program = self.program.clone();
        let prev_rung = self.selected_rung_idx;
        let prev_sel_id = self.selected_element_id;
        let prev_sel_ids = self.selected_element_ids.clone();
        let prev_dirty = self.is_dirty;
        let pushed_undo = self.undo_stack.last() != Some(&self.program);

        self.push_undo_snapshot();
        self.sync_next_element_id();
        if self.program.rungs.is_empty() {
            let idx = self.program.add_rung();
            self.selected_rung_idx = Some(idx);
        }
        if self.selected_rung_idx.map_or(true, |i| i >= self.program.rungs.len()) {
            self.selected_rung_idx = Some(self.program.rungs.len() - 1);
        }
        let mut new_ids = Vec::with_capacity(els.len());
        for (i, src) in els.iter().enumerate() {
            let mut el = src.clone();
            self.assign_fresh_ids(&mut el);
            new_ids.push(el.id);
            let this_pos = if i == 0 || pos == InsertPosition::AppendRung {
                pos
            } else {
                InsertPosition::Right
            };
            self.insert_existing_element(el, this_pos);
        }
        self.selected_element_id = new_ids.first().copied();
        self.selected_element_ids = new_ids.clone();
        self.is_dirty = true;

        if self.rollback_if_structural_regression(
            before_errs,
            prev_program,
            pushed_undo,
            prev_rung,
            prev_sel_id,
            prev_sel_ids,
            prev_dirty,
        ) {
            return Vec::new();
        }
        new_ids
    }

    /// Insert a clone of `rung` (e.g. from a "Copy Network" clipboard) at `insert_idx`,
    /// with fresh element ids. Pushes one undo snapshot and selects the new rung.
    pub fn paste_rung(&mut self, rung: &Rung, insert_idx: usize) -> usize {
        self.push_undo_snapshot();
        self.sync_next_element_id();
        let mut cloned = rung.clone();
        cloned.is_energized = false;
        for el in &mut cloned.elements {
            self.assign_fresh_ids(el);
        }
        let target = insert_idx.min(self.program.rungs.len());
        self.program.rungs.insert(target, cloned);
        self.program.reindex_rungs();
        self.selected_rung_idx = Some(target);
        self.clear_element_selection();
        self.is_dirty = true;
        target
    }

    // ------------------------------------------------------------------
    // Find / Replace
    // ------------------------------------------------------------------

    /// Search all networks' comments and elements' `name / symbol / comment / target_reg / fb.in1 / fb.in2 / fx_func.args`.
    pub fn find_text(&self, query: &str, opts: FindOptions) -> Vec<FindHit> {
        fn walk(el: &LadderElement, r_idx: usize, query: &str, opts: FindOptions, out: &mut Vec<FindHit>) {
            if el.element_type != TypeTag::Branch {
                if el.element_type == TypeTag::FxFunc {
                    if let Some(ref fx) = el.fx_func {
                        for (field, text) in [
                            (FindField::Symbol, &el.symbol),
                            (FindField::Comment, &el.comment),
                        ] {
                            if !find_matches(text, query, opts).is_empty() {
                                out.push(FindHit {
                                    rung_idx: r_idx,
                                    elem_id: el.id,
                                    element_type: el.element_type,
                                    field,
                                    text: text.clone(),
                                });
                            }
                        }
                        let arity = fx.op.arity().min(fx.args.len());
                        for idx in 0..arity {
                            let arg = &fx.args[idx];
                            if !find_matches(arg, query, opts).is_empty() {
                                out.push(FindHit {
                                    rung_idx: r_idx,
                                    elem_id: el.id,
                                    element_type: el.element_type,
                                    field: FindField::FxArg(idx),
                                    text: arg.clone(),
                                });
                            }
                        }
                    } else {
                        for (field, text) in [
                            (FindField::Name, &el.name),
                            (FindField::Symbol, &el.symbol),
                            (FindField::Comment, &el.comment),
                            (FindField::TargetReg, &el.target_reg),
                        ] {
                            if !find_matches(text, query, opts).is_empty() {
                                out.push(FindHit {
                                    rung_idx: r_idx,
                                    elem_id: el.id,
                                    element_type: el.element_type,
                                    field,
                                    text: text.clone(),
                                });
                            }
                        }
                    }
                } else {
                    for (field, text) in [
                        (FindField::Name, &el.name),
                        (FindField::Symbol, &el.symbol),
                        (FindField::Comment, &el.comment),
                        (FindField::TargetReg, &el.target_reg),
                        (FindField::FbIn1, &el.fb.in1),
                        (FindField::FbIn2, &el.fb.in2),
                    ] {
                        if !find_matches(text, query, opts).is_empty() {
                            out.push(FindHit {
                                rung_idx: r_idx,
                                elem_id: el.id,
                                element_type: el.element_type,
                                field,
                                text: text.clone(),
                            });
                        }
                    }
                }
            }
            for path in &el.branch_paths {
                for sub in path {
                    walk(sub, r_idx, query, opts, out);
                }
            }
        }
        let mut out = Vec::new();
        if query.is_empty() {
            return out;
        }
        for (r_idx, rung) in self.program.rungs.iter().enumerate() {
            if !rung.comment.is_empty() && !find_matches(&rung.comment, query, opts).is_empty() {
                out.push(FindHit {
                    rung_idx: r_idx,
                    elem_id: 0,
                    element_type: TypeTag::Comment,
                    field: FindField::RungComment,
                    text: rung.comment.clone(),
                });
            }
            for el in &rung.elements {
                walk(el, r_idx, query, opts, &mut out);
            }
        }
        out
    }

    /// Replace every occurrence of `query` with `replacement` in the searchable fields
    /// (including `FxFunc` operands and network `rung.comment`).
    /// Pushes a single undo snapshot (only if something changed). Returns the number of replacements.
    pub fn replace_all(&mut self, query: &str, replacement: &str, opts: FindOptions) -> usize {
        fn replace_in(text: &mut String, query: &str, replacement: &str, opts: FindOptions) -> usize {
            let matches = find_matches(text, query, opts);
            if matches.is_empty() {
                return 0;
            }
            let mut out = String::with_capacity(text.len());
            let mut last = 0;
            for &(start, end) in &matches {
                out.push_str(&text[last..start]);
                out.push_str(replacement);
                last = end;
            }
            out.push_str(&text[last..]);
            *text = out;
            matches.len()
        }
        fn walk(el: &mut LadderElement, query: &str, replacement: &str, opts: FindOptions) -> usize {
            let mut n = 0;
            if el.element_type != TypeTag::Branch {
                if el.element_type == TypeTag::FxFunc {
                    if let Some(ref mut fx) = el.fx_func {
                        n += replace_in(&mut el.symbol, query, replacement, opts);
                        n += replace_in(&mut el.comment, query, replacement, opts);
                        let arity = fx.op.arity().min(fx.args.len());
                        let primary_idx = fx.op.primary_dest_arg_index();
                        let mut primary_changed = false;
                        for idx in 0..arity {
                            let replaced = replace_in(&mut fx.args[idx], query, replacement, opts);
                            if replaced > 0 && idx == primary_idx {
                                primary_changed = true;
                            }
                            n += replaced;
                        }
                        if primary_changed {
                            let dest = fx.primary_dest().to_string();
                            el.name = dest.clone();
                            el.target_reg = dest;
                        }
                    } else {
                        n += replace_in(&mut el.name, query, replacement, opts);
                        n += replace_in(&mut el.symbol, query, replacement, opts);
                        n += replace_in(&mut el.comment, query, replacement, opts);
                        n += replace_in(&mut el.target_reg, query, replacement, opts);
                    }
                } else {
                    n += replace_in(&mut el.name, query, replacement, opts);
                    n += replace_in(&mut el.symbol, query, replacement, opts);
                    n += replace_in(&mut el.comment, query, replacement, opts);
                    n += replace_in(&mut el.target_reg, query, replacement, opts);
                    n += replace_in(&mut el.fb.in1, query, replacement, opts);
                    n += replace_in(&mut el.fb.in2, query, replacement, opts);
                }
            }
            for path in &mut el.branch_paths {
                for sub in path {
                    n += walk(sub, query, replacement, opts);
                }
            }
            n
        }
        if query.is_empty() || self.find_text(query, opts).is_empty() {
            return 0;
        }
        self.push_undo_snapshot();
        let mut total = 0;
        for rung in &mut self.program.rungs {
            total += replace_in(&mut rung.comment, query, replacement, opts);
            for el in &mut rung.elements {
                total += walk(el, query, replacement, opts);
            }
        }
        if total > 0 {
            self.is_dirty = true;
        }
        total
    }

    // ------------------------------------------------------------------
    // Smart Unused-Address Suggestion & Reusable Circuit Snippets
    // ------------------------------------------------------------------

    fn collect_used_addresses(&self) -> std::collections::HashSet<String> {
        let mut used = std::collections::HashSet::new();
        let report = crate::cross_ref::build_cross_reference(&self.program);
        for entry in &report.entries {
            used.insert(canonical_fx_address(&entry.address));
        }
        for rec in &self.program.symbols.records {
            if !rec.address.trim().is_empty() && !rec.symbol.trim().is_empty() {
                used.insert(canonical_fx_address(&rec.address));
            }
        }
        used
    }

    /// Suggest the lowest unused valid FX device address for `prefix` (case-insensitive),
    /// consulting both the program cross-reference and the Global Symbol Table.
    ///
    /// Respects Mitsubishi FX octal addressing for `X` and `Y` (`X0..X7, X10..X17, ...`,
    /// never returning `X8`/`X9`) and decimal addressing for `M`, `S`, `T`, `C`, `D`, `P`.
    pub fn suggest_next_unused_address(&self, prefix: &str) -> String {
        let used = self.collect_used_addresses();
        next_unused_address_from_set(&used, self.program.fx_series(), prefix)
    }

    /// Insert a reusable, well-commented Mitsubishi FX circuit snippet as a single undoable
    /// operation, automatically picking unused addresses to avoid collisions with existing logic.
    ///
    /// Returns the index of the first inserted rung.
    pub fn insert_circuit_snippet(&mut self, snippet: CircuitSnippet) -> Result<usize, String> {
        let series = self.program.fx_series();
        if snippet.requires_fx3u() && series != crate::ladder::FxSeries::Fx3u {
            return Err(format!(
                "Snippet '{}' requires FX3U series PLC (not supported on {}).",
                snippet.title(),
                series.short_name()
            ));
        }

        let mut used = self.collect_used_addresses();
        let mut alloc_addr = |prefix: &str| -> String {
            let addr = next_unused_address_from_set(&used, series, prefix);
            used.insert(canonical_fx_address(&addr));
            addr
        };

        self.push_undo_snapshot();
        self.sync_next_element_id();

        let new_rungs = match snippet {
            CircuitSnippet::StartStopSealIn => {
                let x_start = alloc_addr("X");
                let x_stop = alloc_addr("X");
                let y_out = alloc_addr("Y");

                let b_id = self.program.alloc_id();
                let c_start_id = self.program.alloc_id();
                let c_seal_id = self.program.alloc_id();
                let c_stop_id = self.program.alloc_id();
                let q_out_id = self.program.alloc_id();

                let seal_branch = LadderElement::new_branch(
                    b_id,
                    vec![
                        vec![LadderElement::new_contact(
                            c_start_id,
                            &x_start,
                            "START",
                            ContactMode::NormallyOpen,
                        )],
                        vec![LadderElement::new_contact(
                            c_seal_id,
                            &y_out,
                            "SEAL",
                            ContactMode::NormallyOpen,
                        )],
                    ],
                );
                let mut r0 = Rung::with_elements(
                    0,
                    vec![
                        seal_branch,
                        LadderElement::new_contact(
                            c_stop_id,
                            &x_stop,
                            "STOP",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_coil(q_out_id, &y_out, "MOTOR", CoilMode::Normal),
                    ],
                );
                r0.comment = format!(
                    "Start/Stop Seal-In: {} Start, {} Stop -> {}",
                    x_start, x_stop, y_out
                );
                vec![r0]
            }

            CircuitSnippet::BlinkerTimer => {
                let x_en = alloc_addr("X");
                let t_off = alloc_addr("T");
                let t_on = alloc_addr("T");
                let y_lamp = alloc_addr("Y");

                let mut r0 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &x_en,
                            "BLINK_EN",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &t_on,
                            "T_ON",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_ton(self.program.alloc_id(), &t_off, "T_OFF", 1000),
                    ],
                );
                r0.comment = format!("Blinker OFF-Delay Timer ({} = 1.0s)", t_off);

                let mut r1 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &t_off,
                            "T_OFF",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_ton(self.program.alloc_id(), &t_on, "T_ON", 1000),
                    ],
                );
                r1.comment = format!("Blinker ON-Delay Timer ({} = 1.0s)", t_on);

                let mut r2 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &t_off,
                            "T_OFF",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_coil(
                            self.program.alloc_id(),
                            &y_lamp,
                            "LAMP",
                            CoilMode::Normal,
                        ),
                    ],
                );
                r2.comment = format!("Blinker Lamp Output ({} toggles 1s ON / 1s OFF)", y_lamp);

                vec![r0, r1, r2]
            }

            CircuitSnippet::EdgeToggle => {
                let x_btn = alloc_addr("X");
                let m_tog = alloc_addr("M");
                let y_out = alloc_addr("Y");

                let altp = make_fx_func_elem(
                    self.program.alloc_id(),
                    crate::ladder::FxFuncOp::Altp,
                    &[&m_tog],
                );
                let mut r0 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &x_btn,
                            "TOGGLE_PB",
                            ContactMode::NormallyOpen,
                        ),
                        altp,
                    ],
                );
                r0.comment = format!("Edge Toggle (ALTP): {} toggles {} on rising edge", x_btn, m_tog);

                let mut r1 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &m_tog,
                            "TOGGLE_BIT",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_coil(
                            self.program.alloc_id(),
                            &y_out,
                            "TOGGLE_OUT",
                            CoilMode::Normal,
                        ),
                    ],
                );
                r1.comment = format!("Edge Toggle Output: {} drives {}", m_tog, y_out);

                vec![r0, r1]
            }

            CircuitSnippet::InputDebounce => {
                let x_raw = alloc_addr("X");
                let t_on = alloc_addr("T");
                let t_off = alloc_addr("T");
                let m_clean = alloc_addr("M");

                let mut r0 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &x_raw,
                            "RAW_IN",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_ton(self.program.alloc_id(), &t_on, "DB_ON", 100),
                    ],
                );
                r0.comment = format!("Debounce ON-Filter: {} stable ON for 100ms -> {}", x_raw, t_on);

                let mut r1 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &x_raw,
                            "RAW_IN",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_ton(self.program.alloc_id(), &t_off, "DB_OFF", 100),
                    ],
                );
                r1.comment = format!("Debounce OFF-Filter: {} stable OFF for 100ms -> {}", x_raw, t_off);

                let b_id = self.program.alloc_id();
                let c_ton_id = self.program.alloc_id();
                let c_seal_id = self.program.alloc_id();
                let c_toff_id = self.program.alloc_id();
                let q_clean_id = self.program.alloc_id();

                let latch_branch = LadderElement::new_branch(
                    b_id,
                    vec![
                        vec![LadderElement::new_contact(
                            c_ton_id,
                            &t_on,
                            "DB_ON",
                            ContactMode::NormallyOpen,
                        )],
                        vec![LadderElement::new_contact(
                            c_seal_id,
                            &m_clean,
                            "CLEAN_IN",
                            ContactMode::NormallyOpen,
                        )],
                    ],
                );
                let mut r2 = Rung::with_elements(
                    0,
                    vec![
                        latch_branch,
                        LadderElement::new_contact(
                            c_toff_id,
                            &t_off,
                            "DB_OFF",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_coil(q_clean_id, &m_clean, "CLEAN_IN", CoilMode::Normal),
                    ],
                );
                r2.comment = format!(
                    "Debounced Signal Latch: {} sets, {} clears -> {}",
                    t_on, t_off, m_clean
                );

                vec![r0, r1, r2]
            }

            CircuitSnippet::StarDeltaStarter => {
                let x_start = alloc_addr("X");
                let x_stop = alloc_addr("X");
                let y_main = alloc_addr("Y");
                let y_star = alloc_addr("Y");
                let y_delta = alloc_addr("Y");
                let t_change = alloc_addr("T");

                let b_id = self.program.alloc_id();
                let c_start_id = self.program.alloc_id();
                let c_seal_id = self.program.alloc_id();
                let c_stop_id = self.program.alloc_id();
                let q_main_id = self.program.alloc_id();

                let main_branch = LadderElement::new_branch(
                    b_id,
                    vec![
                        vec![LadderElement::new_contact(
                            c_start_id,
                            &x_start,
                            "START",
                            ContactMode::NormallyOpen,
                        )],
                        vec![LadderElement::new_contact(
                            c_seal_id,
                            &y_main,
                            "MAIN_K",
                            ContactMode::NormallyOpen,
                        )],
                    ],
                );
                let mut r0 = Rung::with_elements(
                    0,
                    vec![
                        main_branch,
                        LadderElement::new_contact(
                            c_stop_id,
                            &x_stop,
                            "STOP",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_coil(q_main_id, &y_main, "MAIN_K", CoilMode::Normal),
                    ],
                );
                r0.comment = format!("Star-Delta Main Contactor ({}) Start/Stop Latch", y_main);

                let mut r1 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &y_main,
                            "MAIN_K",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_ton(self.program.alloc_id(), &t_change, "T_SD", 5000),
                    ],
                );
                r1.comment = format!("Star-Delta Changeover Timer ({} = 5.0s)", t_change);

                let mut r2 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &y_main,
                            "MAIN_K",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &t_change,
                            "T_SD",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &y_delta,
                            "DELTA_K",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_coil(
                            self.program.alloc_id(),
                            &y_star,
                            "STAR_K",
                            CoilMode::Normal,
                        ),
                    ],
                );
                r2.comment = format!("Star Contactor ({}) interlocked with {}", y_star, y_delta);

                let mut r3 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &y_main,
                            "MAIN_K",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &t_change,
                            "T_SD",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &y_star,
                            "STAR_K",
                            ContactMode::NormallyClosed,
                        ),
                        LadderElement::new_coil(
                            self.program.alloc_id(),
                            &y_delta,
                            "DELTA_K",
                            CoilMode::Normal,
                        ),
                    ],
                );
                r3.comment = format!("Delta Contactor ({}) interlocked with {}", y_delta, y_star);

                vec![r0, r1, r2, r3]
            }

            CircuitSnippet::StlStepSequence => {
                let x_start = alloc_addr("X");
                let x_done = alloc_addr("X");
                let s0 = alloc_addr("S");
                let s1 = alloc_addr("S");
                let s2 = alloc_addr("S");
                let t_step = alloc_addr("T");
                let y1 = alloc_addr("Y");
                let y2 = alloc_addr("Y");

                // Rung 0: First-scan M8002 initializes S0 (Idle)
                let mut r0 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8002",
                            "INIT",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_coil(
                            self.program.alloc_id(),
                            &s0,
                            "S_IDLE",
                            CoilMode::SetLatch,
                        ),
                    ],
                );
                r0.comment = format!("STL Sequence Init: Latch {} on first scan (M8002)", s0);

                // Rung 1: STL s0
                let mut r1 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8000",
                            "RUN",
                            ContactMode::NormallyOpen,
                        ),
                        make_fx_func_elem(
                            self.program.alloc_id(),
                            crate::ladder::FxFuncOp::Stl,
                            &[&s0],
                        ),
                    ],
                );
                r1.comment = format!("STL State {} (Idle)", s0);

                // Rung 2: Transition s0 -> s1 on x_start
                let b_t01 = LadderElement::new_branch(
                    self.program.alloc_id(),
                    vec![
                        vec![LadderElement::new_coil(
                            self.program.alloc_id(),
                            &s1,
                            "S_STEP1",
                            CoilMode::SetLatch,
                        )],
                        vec![LadderElement::new_coil(
                            self.program.alloc_id(),
                            &s0,
                            "S_IDLE",
                            CoilMode::ResetUnlatch,
                        )],
                    ],
                );
                let mut r2 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &x_start,
                            "SEQ_START",
                            ContactMode::NormallyOpen,
                        ),
                        b_t01,
                    ],
                );
                r2.comment = format!("Transition {} -> {} when {} pressed", s0, s1, x_start);

                // Rung 3: STL s1
                let mut r3 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8000",
                            "RUN",
                            ContactMode::NormallyOpen,
                        ),
                        make_fx_func_elem(
                            self.program.alloc_id(),
                            crate::ladder::FxFuncOp::Stl,
                            &[&s1],
                        ),
                    ],
                );
                r3.comment = format!("STL State {} (Step 1)", s1);

                // Rung 4: Step 1 action: OUT y1 + TON t_step (2.0s)
                let b_act1 = LadderElement::new_branch(
                    self.program.alloc_id(),
                    vec![
                        vec![LadderElement::new_coil(
                            self.program.alloc_id(),
                            &y1,
                            "STEP1_OUT",
                            CoilMode::Normal,
                        )],
                        vec![LadderElement::new_ton(
                            self.program.alloc_id(),
                            &t_step,
                            "T_STEP1",
                            2000,
                        )],
                    ],
                );
                let mut r4 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8000",
                            "RUN",
                            ContactMode::NormallyOpen,
                        ),
                        b_act1,
                    ],
                );
                r4.comment = format!("Step 1 Action: Energize {} & run 2.0s timer {}", y1, t_step);

                // Rung 5: Transition s1 -> s2 when t_step done
                let b_t12 = LadderElement::new_branch(
                    self.program.alloc_id(),
                    vec![
                        vec![LadderElement::new_coil(
                            self.program.alloc_id(),
                            &s2,
                            "S_STEP2",
                            CoilMode::SetLatch,
                        )],
                        vec![LadderElement::new_coil(
                            self.program.alloc_id(),
                            &s1,
                            "S_STEP1",
                            CoilMode::ResetUnlatch,
                        )],
                    ],
                );
                let mut r5 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &t_step,
                            "T_STEP1",
                            ContactMode::NormallyOpen,
                        ),
                        b_t12,
                    ],
                );
                r5.comment = format!("Transition {} -> {} when {} completes", s1, s2, t_step);

                // Rung 6: STL s2
                let mut r6 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8000",
                            "RUN",
                            ContactMode::NormallyOpen,
                        ),
                        make_fx_func_elem(
                            self.program.alloc_id(),
                            crate::ladder::FxFuncOp::Stl,
                            &[&s2],
                        ),
                    ],
                );
                r6.comment = format!("STL State {} (Step 2)", s2);

                // Rung 7: Step 2 action: OUT y2
                let mut r7 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8000",
                            "RUN",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_coil(
                            self.program.alloc_id(),
                            &y2,
                            "STEP2_OUT",
                            CoilMode::Normal,
                        ),
                    ],
                );
                r7.comment = format!("Step 2 Action: Energize {}", y2);

                // Rung 8: Transition s2 -> s0 on x_done
                let b_t20 = LadderElement::new_branch(
                    self.program.alloc_id(),
                    vec![
                        vec![LadderElement::new_coil(
                            self.program.alloc_id(),
                            &s0,
                            "S_IDLE",
                            CoilMode::SetLatch,
                        )],
                        vec![LadderElement::new_coil(
                            self.program.alloc_id(),
                            &s2,
                            "S_STEP2",
                            CoilMode::ResetUnlatch,
                        )],
                    ],
                );
                let mut r8 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &x_done,
                            "SEQ_DONE",
                            ContactMode::NormallyOpen,
                        ),
                        b_t20,
                    ],
                );
                r8.comment = format!("Transition {} -> {} when {} triggered", s2, s0, x_done);

                // Rung 9: RET
                let mut r9 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8000",
                            "RUN",
                            ContactMode::NormallyOpen,
                        ),
                        make_fx_func_elem(
                            self.program.alloc_id(),
                            crate::ladder::FxFuncOp::Ret,
                            &[],
                        ),
                    ],
                );
                r9.comment = "RET: Exit STL Step Ladder Block".to_string();

                vec![r0, r1, r2, r3, r4, r5, r6, r7, r8, r9]
            }

            CircuitSnippet::ModbusAdprwRead => {
                let x_en = alloc_addr("X");
                // Reserve two contiguous D registers for K2 words read by ADPRW
                let d_dest = next_unused_contiguous_d_pair(&used, series);
                used.insert(canonical_fx_address(&d_dest));

                let adprw = make_fx_func_elem(
                    self.program.alloc_id(),
                    crate::ladder::FxFuncOp::Adprw,
                    &["K1", "H03", "K0", "K2", &d_dest],
                );
                let mut r0 = Rung::with_elements(
                    0,
                    vec![
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            &x_en,
                            "MB_POLL_EN",
                            ContactMode::NormallyOpen,
                        ),
                        LadderElement::new_contact(
                            self.program.alloc_id(),
                            "M8013",
                            "CLK_1S",
                            ContactMode::RisingEdge,
                        ),
                        adprw,
                    ],
                );
                r0.comment = format!(
                    "FX3U Modbus RTU Master Read: Slave 1, FC03, Reg 0, 2 Words -> {}",
                    d_dest
                );
                vec![r0]
            }
        };

        let replace_initial_blank = self.program.rungs.len() == 1
            && self.program.rungs[0].elements.is_empty()
            && self.program.rungs[0].comment.trim().is_empty();

        let first_idx = if replace_initial_blank {
            self.program.rungs = new_rungs;
            0
        } else {
            let idx = self.program.rungs.len();
            self.program.rungs.extend(new_rungs);
            idx
        };

        self.program.reindex_rungs();
        self.selected_rung_idx = Some(first_idx);
        self.clear_element_selection();
        self.is_dirty = true;
        Ok(first_idx)
    }
}

/// Reusable industrial ladder circuit templates insertable via [`Document::insert_circuit_snippet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitSnippet {
    StartStopSealIn,
    BlinkerTimer,
    EdgeToggle,
    InputDebounce,
    StarDeltaStarter,
    StlStepSequence,
    ModbusAdprwRead,
}

impl CircuitSnippet {
    pub fn all() -> &'static [Self] {
        &[
            Self::StartStopSealIn,
            Self::BlinkerTimer,
            Self::EdgeToggle,
            Self::InputDebounce,
            Self::StarDeltaStarter,
            Self::StlStepSequence,
            Self::ModbusAdprwRead,
        ]
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::StartStopSealIn => "Start / Stop Seal-In",
            Self::BlinkerTimer => "Dual-Timer Blinker",
            Self::EdgeToggle => "Pushbutton Toggle (ALTP)",
            Self::InputDebounce => "Input Debounce Filter",
            Self::StarDeltaStarter => "Star-Delta Starter",
            Self::StlStepSequence => "STL 3-Step Sequence",
            Self::ModbusAdprwRead => "Modbus RTU Read (ADPRW)",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Self::StartStopSealIn => "3-wire latching motor starter with NO start & NC stop.",
            Self::BlinkerTimer => "Self-resetting 1s ON / 1s OFF cyclic flasher (2 TONs).",
            Self::EdgeToggle => "Single-button ON/OFF flip-flop using FX ALTP pulse.",
            Self::InputDebounce => "100ms ON/OFF delay filter to reject switch bounce.",
            Self::StarDeltaStarter => "Main, Star, Delta contactors with interlock & 5s timer.",
            Self::StlStepSequence => "3-state SFC step ladder (S0->S1->S2) with STL / RET.",
            Self::ModbusAdprwRead => "FX3U Modbus RTU FC03 polling every 1s via M8013.",
        }
    }

    pub fn requires_fx3u(&self) -> bool {
        matches!(self, Self::ModbusAdprwRead)
    }
}

fn canonical_fx_address(addr: &str) -> String {
    let canon = LadderProgram::canonical_address(addr);
    if let Some(rest) = canon.strip_prefix('S') {
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = rest.parse::<usize>() {
                return format!("S{}", n);
            }
        }
    }
    if let Some(rest) = canon.strip_prefix('P') {
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = rest.parse::<usize>() {
                return format!("P{}", n);
            }
        }
    }
    canon
}

fn next_unused_address_from_set(
    used: &std::collections::HashSet<String>,
    series: crate::ladder::FxSeries,
    prefix: &str,
) -> String {
    let pfx: String = prefix
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let pfx = if pfx.is_empty() { "M" } else { pfx.as_str() };

    match pfx {
        "X" | "Y" => {
            let max_idx = if pfx == "X" {
                usize::from(series.max_x_index())
            } else {
                usize::from(series.max_y_index())
            };
            for idx in 0..=max_idx {
                let candidate = format!("{}{:o}", pfx, idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            format!("{}0", pfx)
        }
        "M" => {
            let max_idx = usize::from(series.max_m_index());
            for idx in 0..=max_idx {
                let candidate = format!("M{}", idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            "M0".to_string()
        }
        "S" => {
            let max_idx = usize::from(series.max_s_index());
            for idx in 0..=max_idx {
                let candidate = format!("S{}", idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            "S0".to_string()
        }
        "T" => {
            let max_idx = usize::from(series.max_t_index());
            for idx in 0..=max_idx {
                let candidate = format!("T{}", idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            "T0".to_string()
        }
        "C" => {
            let max_idx = usize::from(series.max_c_index());
            for idx in 0..=max_idx {
                let candidate = format!("C{}", idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            "C0".to_string()
        }
        "D" => {
            let max_idx = usize::from(series.max_d_index());
            for idx in 0..=max_idx {
                let candidate = format!("D{}", idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            "D0".to_string()
        }
        "P" => {
            let max_idx = usize::from(series.max_p_index());
            for idx in 0..=max_idx {
                let candidate = format!("P{}", idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            "P0".to_string()
        }
        other => {
            for idx in 0..=9999usize {
                let candidate = format!("{}{}", other, idx);
                if !used.contains(&candidate) {
                    return candidate;
                }
            }
            format!("{}0", other)
        }
    }
}

fn next_unused_contiguous_d_pair(
    used: &std::collections::HashSet<String>,
    series: crate::ladder::FxSeries,
) -> String {
    let max_idx = usize::from(series.max_d_index());
    for idx in 0..max_idx {
        let d0 = format!("D{}", idx);
        let d1 = format!("D{}", idx + 1);
        if !used.contains(&d0) && !used.contains(&d1) {
            return d0;
        }
    }
    next_unused_address_from_set(used, series, "D")
}

fn make_fx_func_elem(id: u64, op: crate::ladder::FxFuncOp, args: &[&str]) -> LadderElement {
    let mut el = LadderElement::new_fx_func(id, op);
    let mut params = crate::ladder::FxFuncParams::new(op);
    for (i, a) in args.iter().enumerate().take(5) {
        params.args[i] = (*a).to_string();
    }
    let primary = params.primary_dest().to_string();
    if !primary.is_empty() {
        el.name = primary.clone();
        el.target_reg = primary;
    }
    el.fx_func = Some(params);
    el
}

/// Options for [`Document::find_text`] / [`Document::replace_all`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_word: bool,
}

/// Which element or network field a [`FindHit`] matched in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindField {
    Name,
    Symbol,
    Comment,
    TargetReg,
    FbIn1,
    FbIn2,
    FxArg(usize),
    RungComment,
}

impl FindField {
    pub fn label(self) -> &'static str {
        match self {
            FindField::Name => "name",
            FindField::Symbol => "symbol",
            FindField::Comment => "comment",
            FindField::TargetReg => "target_reg",
            FindField::FbIn1 => "fb.in1",
            FindField::FbIn2 => "fb.in2",
            FindField::FxArg(0) => "arg1",
            FindField::FxArg(1) => "arg2",
            FindField::FxArg(2) => "arg3",
            FindField::FxArg(3) => "arg4",
            FindField::FxArg(4) => "arg5",
            FindField::FxArg(_) => "arg",
            FindField::RungComment => "rung.comment",
        }
    }
}

/// A single Find result.
#[derive(Debug, Clone, PartialEq)]
pub struct FindHit {
    pub rung_idx: usize,
    pub elem_id: u64,
    pub element_type: TypeTag,
    pub field: FindField,
    pub text: String,
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Non-overlapping byte ranges of `needle` in `hay` honouring [`FindOptions`].
/// Case-insensitive matching is ASCII-only (keeps byte offsets valid for replacement).
pub fn find_matches(hay: &str, needle: &str, opts: FindOptions) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() || needle.len() > hay.len() {
        return out;
    }
    let (h, n): (std::borrow::Cow<str>, std::borrow::Cow<str>) = if opts.match_case {
        (hay.into(), needle.into())
    } else {
        (hay.to_ascii_lowercase().into(), needle.to_ascii_lowercase().into())
    };
    let hb = h.as_bytes();
    let mut from = 0;
    while let Some(rel) = h[from..].find(n.as_ref()) {
        let start = from + rel;
        let end = start + n.len();
        let ok = !opts.whole_word
            || ((start == 0 || !is_word_byte(hb[start - 1])) && (end == hb.len() || !is_word_byte(hb[end])));
        if ok {
            out.push((start, end));
            from = end;
        } else {
            // advance by one char to keep slicing on a char boundary
            from = start + h[start..].chars().next().map_or(1, |c| c.len_utf8());
        }
        if from >= h.len() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod clipboard_find_tests {
    use super::*;
    use crate::ladder::{CoilMode, ContactMode};

    fn sample_doc() -> Document {
        let mut doc = Document::new_empty();
        let a = doc.program.alloc_id();
        let b = doc.program.alloc_id();
        doc.program.rungs[0].elements.push(LadderElement::new_contact(a, "X0", "START", ContactMode::NormallyOpen));
        doc.program.rungs[0].elements.push(LadderElement::new_coil(b, "Y0", "MOTOR", CoilMode::Normal));
        doc
    }

    fn all_ids(doc: &Document) -> Vec<u64> {
        fn walk(el: &LadderElement, out: &mut Vec<u64>) {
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

    #[test]
    fn find_matches_options() {
        let cs = FindOptions { match_case: true, whole_word: false };
        let ci = FindOptions::default();
        let ww = FindOptions { match_case: false, whole_word: true };
        assert_eq!(find_matches("D3 d30", "D3", cs), vec![(0, 2)]);
        assert_eq!(find_matches("D3 d30", "D3", ci), vec![(0, 2), (3, 5)]);
        assert_eq!(find_matches("D3 d30", "D3", ww), vec![(0, 2)]);
        assert!(find_matches("abc", "", ci).is_empty());
    }

    #[test]
    fn copy_paste_assigns_unique_ids_and_single_undo() {
        let mut doc = sample_doc();
        let first = doc.program.rungs[0].elements[0].id;
        doc.set_single_selection(Some(0), first);
        let clip = doc.copy_selected();
        assert_eq!(clip.len(), 1);
        let undo_before = doc.undo_stack.len();
        let new_ids = doc.paste_elements(&clip, InsertPosition::Right);
        assert_eq!(new_ids.len(), 1);
        assert_eq!(doc.undo_stack.len(), undo_before + 1);
        let ids = all_ids(&doc);
        let mut dedup = ids.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(ids.len(), dedup.len(), "ids must be unique: {:?}", ids);
        assert_eq!(doc.program.rungs[0].elements.len(), 3);
        // A subsequently allocated id must not collide either
        let next = doc.program.alloc_id();
        assert!(!ids.contains(&next));
        assert!(doc.undo());
        assert_eq!(doc.program.rungs[0].elements.len(), 2);
    }

    #[test]
    fn paste_rung_fresh_ids() {
        let mut doc = sample_doc();
        let rung = doc.program.rungs[0].clone();
        doc.program.rungs[0].elements.clear(); // rung clone survives source edits
        let idx = doc.paste_rung(&rung, 1);
        assert_eq!(idx, 1);
        assert_eq!(doc.program.rungs[1].elements.len(), 2);
        let new_ids: Vec<u64> = doc.program.rungs[1].elements.iter().map(|e| e.id).collect();
        for e in &rung.elements {
            assert!(!new_ids.contains(&e.id));
        }
        // Pasting the same network twice still yields unique ids
        doc.paste_rung(&rung, 2);
        let ids = all_ids(&doc);
        let mut dedup = ids.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(ids.len(), dedup.len());
    }

    #[test]
    fn find_and_replace_all_single_undo() {
        let mut doc = sample_doc();
        let hits = doc.find_text("motor", FindOptions::default());
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].field, FindField::Symbol);
        assert!(doc.find_text("motor", FindOptions { match_case: true, whole_word: false }).is_empty());
        let undo_before = doc.undo_stack.len();
        let n = doc.replace_all("X0", "X5", FindOptions { match_case: false, whole_word: true });
        assert_eq!(n, 1);
        assert_eq!(doc.undo_stack.len(), undo_before + 1);
        assert_eq!(doc.program.rungs[0].elements[0].name, "X5");
        assert_eq!(doc.replace_all("nothing", "x", FindOptions::default()), 0);
        assert_eq!(doc.undo_stack.len(), undo_before + 1);
        doc.undo();
        assert_eq!(doc.program.rungs[0].elements[0].name, "X0");
    }

    #[test]
    fn r30_transactional_edit_rejects_coil_in_series_and_branch_merge() {
        let mut doc = Document::new_empty();
        // 1. Inserting a first Contact onto an empty rung (incomplete R02 draft) MUST be allowed
        let c1 = LadderElement::new_contact(1, "X0", "A", ContactMode::NormallyOpen);
        doc.insert_element(c1, InsertPosition::AppendRung);
        assert_eq!(doc.program.rungs[0].elements.len(), 1);
        assert!(doc.last_edit_rejection.is_none());

        // Add terminal Coil Y0
        let q0 = LadderElement::new_coil(2, "Y0", "Q0", CoilMode::Normal);
        doc.insert_element(q0, InsertPosition::AppendRung);
        assert_eq!(doc.program.rungs[0].elements.len(), 2);
        assert!(doc.last_edit_rejection.is_none());

        // 2. Pasting another Coil in series (Right of Y0) -> rejected by R30 (R08)
        doc.set_single_selection(Some(0), 2);
        let q1 = LadderElement::new_coil(3, "Y1", "Q1", CoilMode::Normal);
        let snapshot_before = doc.program.clone();
        let pasted = doc.paste_elements(&[q1.clone()], InsertPosition::Right);
        assert!(pasted.is_empty(), "series coil paste must be rolled back");
        assert_eq!(doc.program, snapshot_before);
        assert!(doc
            .last_edit_rejection
            .as_deref()
            .unwrap_or("")
            .contains("[R08]"));

        // 3. Build parallel contact branch before Y0, then try moving a Coil into the branch -> rejected by R30 (R21)
        doc.set_single_selection(Some(0), 1);
        let c2 = LadderElement::new_contact(4, "X1", "B", ContactMode::NormallyOpen);
        doc.insert_parallel_to_selection(c2, false);
        assert!(doc.last_edit_rejection.is_none());

        doc.add_rung();
        let q_other = LadderElement::new_coil(5, "Y2", "Q2", CoilMode::Normal);
        doc.insert_element(q_other, InsertPosition::AppendRung);
        let snapshot_before_move = doc.program.clone();
        let moved = doc.move_element(5, 0, Some(1), InsertPosition::Right);
        assert!(!moved, "moving coil into branch before merge must be rolled back");
        assert_eq!(doc.program, snapshot_before_move);
        assert!(doc
            .last_edit_rejection
            .as_deref()
            .unwrap_or("")
            .contains("[R21]"));

        // 4. Deleting an offending element from an already-invalid draft MUST always be allowed
        doc.program.rungs[0]
            .elements
            .push(LadderElement::new_coil(99, "Y3", "BAD", CoilMode::Normal));
        doc.set_single_selection(Some(0), 99);
        doc.delete_selected_element();
        assert!(doc.element_by_id(99).is_none());
    }

    #[test]
    fn copy_element_series_and_self_drop_unique_ids_and_undo() {
        let mut doc = sample_doc();
        let x0_id = doc.program.rungs[0].elements[0].id;
        let y0_id = doc.program.rungs[0].elements[1].id;

        // 1. Copy X0 to the Left of Y0 (another element)
        let undo_before = doc.undo_stack.len();
        let copy1 = doc
            .copy_element(x0_id, 0, Some(y0_id), InsertPosition::Left)
            .expect("copy next to another element should succeed");
        assert_ne!(copy1, x0_id);
        assert_eq!(doc.undo_stack.len(), undo_before + 1);
        assert_eq!(doc.program.rungs[0].elements.len(), 3);
        assert_eq!(doc.program.rungs[0].elements[0].id, x0_id);
        assert_eq!(doc.program.rungs[0].elements[1].id, copy1);
        assert_eq!(doc.program.rungs[0].elements[1].name, "X0");
        assert_eq!(doc.program.rungs[0].elements[1].symbol, "START");
        assert_eq!(doc.program.rungs[0].elements[2].id, y0_id);
        assert_eq!(doc.selected_element_id, Some(copy1));

        // 2. Self-drop: copy X0 directly to the Right of itself
        let copy2 = doc
            .copy_element(x0_id, 0, Some(x0_id), InsertPosition::Right)
            .expect("self-drop Right should succeed");
        assert_ne!(copy2, x0_id);
        assert_ne!(copy2, copy1);
        assert_eq!(doc.program.rungs[0].elements.len(), 4);
        assert_eq!(doc.program.rungs[0].elements[0].id, x0_id);
        assert_eq!(doc.program.rungs[0].elements[1].id, copy2);

        // 3. Self-drop: copy X0 directly to the Left of itself
        let copy3 = doc
            .copy_element(x0_id, 0, Some(x0_id), InsertPosition::Left)
            .expect("self-drop Left should succeed");
        assert_eq!(doc.program.rungs[0].elements.len(), 5);
        assert_eq!(doc.program.rungs[0].elements[0].id, copy3);
        assert_eq!(doc.program.rungs[0].elements[1].id, x0_id);

        // All IDs across document must be unique
        let ids = all_ids(&doc);
        let mut dedup = ids.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(ids.len(), dedup.len(), "all ids must be unique: {:?}", ids);

        // Single undo reverts copy3 cleanly
        assert!(doc.undo());
        assert_eq!(doc.program.rungs[0].elements.len(), 4);
        assert!(doc.element_by_id(copy3).is_none());
        assert!(doc.element_by_id(x0_id).is_some());
    }

    #[test]
    fn copy_element_parallel_self_and_coil() {
        let mut doc = sample_doc();
        let x0_id = doc.program.rungs[0].elements[0].id;
        let y0_id = doc.program.rungs[0].elements[1].id;

        // TopParallel self-drop on Contact X0
        let x0_copy = doc
            .copy_element(x0_id, 0, Some(x0_id), InsertPosition::TopParallel)
            .expect("TopParallel self-drop on contact should succeed");
        assert_ne!(x0_copy, x0_id);
        assert_eq!(doc.program.rungs[0].elements[0].element_type, TypeTag::Branch);
        assert_eq!(doc.program.rungs[0].elements[0].branch_paths.len(), 2);
        assert_eq!(doc.program.rungs[0].elements[0].branch_paths[0][0].id, x0_copy);
        assert_eq!(doc.program.rungs[0].elements[0].branch_paths[1][0].id, x0_id);
        assert!(doc.element_by_id(x0_id).is_some());
        assert!(doc.element_by_id(x0_copy).is_some());

        // BottomParallel self-drop on Coil Y0 -> valid parallel output branch
        let y0_copy = doc
            .copy_element(y0_id, 0, Some(y0_id), InsertPosition::BottomParallel)
            .expect("BottomParallel self-drop on coil should succeed");
        assert_ne!(y0_copy, y0_id);
        let tail = doc.program.rungs[0].elements.last().unwrap();
        assert_eq!(tail.element_type, TypeTag::Branch);
        assert_eq!(tail.branch_paths.len(), 2);
        assert_eq!(tail.branch_paths[0][0].id, y0_id);
        assert_eq!(tail.branch_paths[1][0].id, y0_copy);
        assert!(doc.last_edit_rejection.is_none());
    }

    #[test]
    fn copy_element_to_new_rung_and_undo() {
        let mut doc = sample_doc();
        let x0_id = doc.program.rungs[0].elements[0].id;
        assert_eq!(doc.program.rungs.len(), 1);

        // Append copy to new rung at end
        let copy_end = doc
            .copy_element_to_new_rung(x0_id, None)
            .expect("copy_element_to_new_rung append should succeed");
        assert_eq!(doc.program.rungs.len(), 2);
        assert_eq!(doc.program.rungs[0].elements[0].id, x0_id);
        assert_eq!(doc.program.rungs[1].elements.len(), 1);
        assert_eq!(doc.program.rungs[1].elements[0].id, copy_end);
        assert_eq!(doc.program.rungs[1].elements[0].name, "X0");
        assert_eq!(doc.selected_rung_idx, Some(1));
        assert_eq!(doc.selected_element_id, Some(copy_end));

        // Insert copy at specific index 0
        let copy_idx0 = doc
            .copy_element_to_new_rung(x0_id, Some(0))
            .expect("copy_element_to_new_rung insert at 0 should succeed");
        assert_eq!(doc.program.rungs.len(), 3);
        assert_eq!(doc.program.rungs[0].elements[0].id, copy_idx0);
        assert_eq!(doc.program.rungs[1].elements[0].id, x0_id);
        assert_eq!(doc.selected_rung_idx, Some(0));
        assert_eq!(doc.selected_element_id, Some(copy_idx0));

        // Single undo reverts insertion at index 0 cleanly
        assert!(doc.undo());
        assert_eq!(doc.program.rungs.len(), 2);
        assert!(doc.element_by_id(copy_idx0).is_none());
        assert!(doc.element_by_id(x0_id).is_some());
    }

    #[test]
    fn copy_element_rolls_back_on_structural_regression() {
        let mut doc = sample_doc();
        let y0_id = doc.program.rungs[0].elements[1].id;
        let snapshot_before = doc.program.clone();
        let undo_len_before = doc.undo_stack.len();

        // Series Coil (Right of Y0) violates R08 and must be rolled back
        let res = doc.copy_element(y0_id, 0, Some(y0_id), InsertPosition::Right);
        assert!(res.is_none(), "series coil copy must return None");
        assert_eq!(doc.program, snapshot_before);
        assert_eq!(doc.undo_stack.len(), undo_len_before);
        assert!(doc
            .last_edit_rejection
            .as_deref()
            .unwrap_or("")
            .contains("[R08]"));
    }

    #[test]
    fn copy_element_resets_runtime_state() {
        let mut doc = sample_doc();
        let x0_id = doc.program.rungs[0].elements[0].id;
        {
            let src = doc.element_by_id_mut(x0_id).unwrap();
            src.is_energized = true;
            src.current_accum = 42;
            src.is_done = true;
        }

        let copy_id = doc
            .copy_element(x0_id, 0, Some(x0_id), InsertPosition::Right)
            .expect("copy should succeed");
        let copied = doc.element_by_id(copy_id).expect("copied element must exist");
        assert!(!copied.is_energized);
        assert_eq!(copied.current_accum, 0);
        assert!(!copied.is_done);

        // Source element keeps its runtime state untouched
        let src = doc.element_by_id(x0_id).expect("source element must remain");
        assert!(src.is_energized);
        assert_eq!(src.current_accum, 42);
        assert!(src.is_done);
    }

    #[test]
    fn apply_il_str_preserves_symbols_and_supports_single_undo() {
        let mut doc = sample_doc();
        doc.program.hardware = crate::FX1N_HARDWARE_NAME.to_string();
        doc.program.title = "Conveyor Line A".to_string();
        doc.set_global_symbol("X0", "ปุ่มเริ่ม", Some("Start button"));
        doc.set_global_symbol("Y10", "สายพาน", Some("Main conveyor motor"));
        doc.is_dirty = false;

        let original_program = doc.program.clone();
        let undo_before = doc.undo_stack.len();

        // Apply edited Pure GX Works2 IL (no VAR section, no Target Hardware header, with step numbers)
        let edited_gx_il = "   0  LD   X0\n   1  OUT  Y10\n   2  LD   X1\n   3  OUT  Y0\n   4  END\n";
        doc.apply_il_str(edited_gx_il)
            .expect("apply_il_str should accept pure GX Works2 IL");

        assert!(doc.is_dirty);
        assert_eq!(doc.undo_stack.len(), undo_before + 1);
        assert_eq!(doc.program.rungs.len(), 2);
        assert_eq!(doc.program.hardware, crate::FX1N_HARDWARE_NAME);
        assert_eq!(doc.program.title, "Conveyor Line A");

        // Verify custom symbols were preserved and re-enriched onto the new elements
        assert_eq!(doc.program.symbols.get_symbol("Y10"), Some("สายพาน"));
        assert_eq!(doc.program.symbols.get_symbol("X0"), Some("ปุ่มเริ่ม"));
        assert_eq!(doc.program.rungs[0].elements[0].name, "X0");
        assert_eq!(doc.program.rungs[0].elements[0].symbol, "ปุ่มเริ่ม");
        assert_eq!(doc.program.rungs[0].elements[1].name, "Y10");
        assert_eq!(doc.program.rungs[0].elements[1].symbol, "สายพาน");
        assert_eq!(doc.program.rungs[0].elements[1].comment, "Main conveyor motor");

        // Single undo restores the original program completely
        assert!(doc.undo());
        assert_eq!(doc.program, original_program);
    }

    #[test]
    fn find_and_replace_fx_func_operands_and_syncs_dest() {
        let mut doc = Document::new_empty();
        let x0_id = doc.program.alloc_id();
        let mov_id = doc.program.alloc_id();
        let add_id = doc.program.alloc_id();

        let mut mov = LadderElement::new_fx_func(mov_id, crate::ladder::FxFuncOp::Mov);
        if let Some(ref mut fx) = mov.fx_func {
            fx.args[0] = "K100".to_string();
            fx.args[1] = "D10".to_string();
        }
        mov.name = "D10".to_string();
        mov.target_reg = "D10".to_string();

        let mut add = LadderElement::new_fx_func(add_id, crate::ladder::FxFuncOp::Add);
        if let Some(ref mut fx) = add.fx_func {
            fx.args[0] = "D10".to_string();
            fx.args[1] = "D100".to_string();
            fx.args[2] = "D20".to_string();
        }
        add.name = "D20".to_string();
        add.target_reg = "D20".to_string();

        doc.program.rungs[0].elements.push(LadderElement::new_contact(
            x0_id,
            "X0",
            "TRIG",
            ContactMode::NormallyOpen,
        ));
        doc.program.rungs[0].elements.push(mov);
        doc.add_rung();
        doc.program.rungs[1].elements.push(add);

        // Whole-word search for D10 hits MOV arg2 and ADD arg1, skipping D100
        let ww = FindOptions {
            match_case: false,
            whole_word: true,
        };
        let hits = doc.find_text("d10", ww);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].elem_id, mov_id);
        assert_eq!(hits[0].field, FindField::FxArg(1));
        assert_eq!(hits[0].field.label(), "arg2");
        assert_eq!(hits[1].elem_id, add_id);
        assert_eq!(hits[1].field, FindField::FxArg(0));
        assert_eq!(hits[1].field.label(), "arg1");

        // Replace D10 -> D50 updates both FxFunc args AND keeps MOV's name/target_reg in sync
        let undo_before = doc.undo_stack.len();
        let replaced = doc.replace_all("D10", "D50", ww);
        assert_eq!(replaced, 2);
        assert_eq!(doc.undo_stack.len(), undo_before + 1);

        let mov_el = doc.element_by_id(mov_id).unwrap();
        assert_eq!(mov_el.fx_func.as_ref().unwrap().args[1], "D50");
        assert_eq!(mov_el.name, "D50");
        assert_eq!(mov_el.target_reg, "D50");

        let add_el = doc.element_by_id(add_id).unwrap();
        assert_eq!(add_el.fx_func.as_ref().unwrap().args[0], "D50");
        assert_eq!(add_el.fx_func.as_ref().unwrap().args[1], "D100");
        assert_eq!(add_el.fx_func.as_ref().unwrap().args[2], "D20");

        // Single undo reverts all operand replacements cleanly
        assert!(doc.undo());
        assert_eq!(doc.element_by_id(mov_id).unwrap().fx_func.as_ref().unwrap().args[1], "D10");
        assert_eq!(doc.element_by_id(mov_id).unwrap().name, "D10");
        assert_eq!(doc.element_by_id(add_id).unwrap().fx_func.as_ref().unwrap().args[0], "D10");
    }

    #[test]
    fn find_and_replace_rung_comments_and_undo() {
        let mut doc = sample_doc();
        doc.program.rungs[0].comment = "Pump A Start Interlock".to_string();
        doc.add_rung();
        doc.program.rungs[1].comment = "pump a Alarm Reset".to_string();

        // Case-insensitive search finds both rung comments
        let ci_hits = doc.find_text("pump a", FindOptions::default());
        assert_eq!(ci_hits.len(), 2);
        assert_eq!(ci_hits[0].rung_idx, 0);
        assert_eq!(ci_hits[0].elem_id, 0);
        assert_eq!(ci_hits[0].field, FindField::RungComment);
        assert_eq!(ci_hits[0].field.label(), "rung.comment");
        assert_eq!(ci_hits[1].rung_idx, 1);
        assert_eq!(ci_hits[1].field, FindField::RungComment);

        // Case-sensitive search finds only rung 0
        let cs = FindOptions {
            match_case: true,
            whole_word: false,
        };
        let cs_hits = doc.find_text("Pump A", cs);
        assert_eq!(cs_hits.len(), 1);
        assert_eq!(cs_hits[0].rung_idx, 0);

        // Replace All updates both comments in one undo step
        let undo_before = doc.undo_stack.len();
        let n = doc.replace_all("Pump A", "Pump B", FindOptions::default());
        assert_eq!(n, 2);
        assert_eq!(doc.undo_stack.len(), undo_before + 1);
        assert_eq!(doc.program.rungs[0].comment, "Pump B Start Interlock");
        assert_eq!(doc.program.rungs[1].comment, "Pump B Alarm Reset");

        assert!(doc.undo());
        assert_eq!(doc.program.rungs[0].comment, "Pump A Start Interlock");
        assert_eq!(doc.program.rungs[1].comment, "pump a Alarm Reset");
    }

    #[test]
    fn reset_simulation_cold_clears_retain_memory_while_warm_reset_preserves_it() {
        let mut doc = sample_doc();
        doc.start_simulation();
        // Write to both volatile and retentive memory (M64..M95, D96..D127)
        doc.simulator.set_var_value("M0", true);
        doc.simulator.set_var_value("M64", true);
        doc.simulator.set_var_value("M95", true);
        doc.simulator.write_word("D0", 123);
        doc.simulator.write_word("D96", 4567);
        doc.simulator.write_word("D127", -890);
        doc.step_simulation(50);

        // Warm reset preserves RETAIN area, wipes volatile
        doc.reset_simulation();
        assert!(doc.simulator.is_stopped());
        assert_eq!(doc.simulator.scan_count, 0);
        assert!(!doc.simulator.get_var_value("M0"));
        assert_eq!(doc.simulator.read_word("D0"), 0);
        assert!(doc.simulator.get_var_value("M64"));
        assert!(doc.simulator.get_var_value("M95"));
        assert_eq!(doc.simulator.read_word("D96"), 4567);
        assert_eq!(doc.simulator.read_word("D127"), -890);

        // Cold reset wipes BOTH volatile AND RETAIN memory cleanly
        doc.start_simulation();
        doc.step_simulation(50);
        doc.reset_simulation_cold();
        assert!(doc.simulator.is_stopped());
        assert_eq!(doc.simulator.scan_count, 0);
        assert_eq!(doc.simulator.simulation_time_ms, 0);
        assert!(!doc.simulator.get_var_value("M64"));
        assert!(!doc.simulator.get_var_value("M95"));
        assert_eq!(doc.simulator.read_word("D96"), 0);
        assert_eq!(doc.simulator.read_word("D127"), 0);
        assert!(doc.simulator.get_var_value("M8000"));
        assert_eq!(doc.simulator.read_word("D8000"), 100);
    }

    #[test]
    fn suggest_next_unused_address_respects_octal_and_symbol_table() {
        let mut doc = Document::new_empty();
        assert_eq!(doc.suggest_next_unused_address("x"), "X0");
        assert_eq!(doc.suggest_next_unused_address("Y"), "Y0");
        assert_eq!(doc.suggest_next_unused_address("m"), "M0");
        assert_eq!(doc.suggest_next_unused_address("s"), "S0");
        assert_eq!(doc.suggest_next_unused_address("t"), "T0");
        assert_eq!(doc.suggest_next_unused_address("c"), "C0");
        assert_eq!(doc.suggest_next_unused_address("d"), "D0");

        // Occupy X0..X7 in ladder + symbol table -> must jump to X10 (never X8/X9!)
        for oct in 0..8 {
            let addr = format!("X{:o}", oct);
            if oct < 4 {
                let id = doc.program.alloc_id();
                doc.program.rungs[0].elements.push(LadderElement::new_contact(
                    id,
                    &addr,
                    &format!("IN_{}", oct),
                    ContactMode::NormallyOpen,
                ));
            } else {
                doc.program
                    .symbols
                    .set_symbol(&addr, &format!("SYM_X{}", oct), None);
            }
        }
        assert_eq!(doc.suggest_next_unused_address("X"), "X10");
        assert_eq!(doc.suggest_next_unused_address("x"), "X10");

        // Occupy X10..X17 -> must jump to X20
        for oct in 8..16 {
            doc.program
                .symbols
                .set_symbol(&format!("X{:o}", oct), &format!("SYM_X{:o}", oct), None);
        }
        assert_eq!(doc.suggest_next_unused_address("X"), "X20");

        // Octal check on Y as well: Y0..Y7 -> Y10
        for oct in 0..8 {
            doc.program
                .symbols
                .set_symbol(&format!("Y{:o}", oct), &format!("OUT_{}", oct), None);
        }
        assert_eq!(doc.suggest_next_unused_address("y"), "Y10");

        // Decimal addressing for M, S, T, C, D: M0..M7 -> M8 (decimal!)
        for dec in 0..8 {
            doc.program
                .symbols
                .set_symbol(&format!("M{}", dec), &format!("FLAG_{}", dec), None);
        }
        assert_eq!(doc.suggest_next_unused_address("M"), "M8");
        doc.program.symbols.set_symbol("M8", "FLAG_8", None);
        doc.program.symbols.set_symbol("M9", "FLAG_9", None);
        assert_eq!(doc.suggest_next_unused_address("m"), "M10");

        // Symbol-table-only reservation on T0, C0, D0, S0
        doc.program.symbols.set_symbol("T0", "TIMER_0", None);
        doc.program.symbols.set_symbol("C0", "CNT_0", None);
        doc.program.symbols.set_symbol("D0", "REG_0", None);
        doc.program.symbols.set_symbol("S0", "STATE_0", None);
        assert_eq!(doc.suggest_next_unused_address("T"), "T1");
        assert_eq!(doc.suggest_next_unused_address("C"), "C1");
        assert_eq!(doc.suggest_next_unused_address("D"), "D1");
        assert_eq!(doc.suggest_next_unused_address("S"), "S1");
    }

    #[test]
    fn all_circuit_snippets_validate_compile_avoid_collisions_and_undo() {
        assert_eq!(CircuitSnippet::all().len(), 7);
        assert!(CircuitSnippet::ModbusAdprwRead.requires_fx3u());

        for &snippet in CircuitSnippet::all() {
            assert!(!snippet.title().is_empty());
            assert!(!snippet.description().is_empty());

            // 1. Insert into empty FX3U document
            let mut doc = Document::new_empty();
            doc.program.set_fx_series(crate::ladder::FxSeries::Fx3u);
            let before = doc.program.clone();
            let undo_before = doc.undo_stack.len();

            let first_idx = doc
                .insert_circuit_snippet(snippet)
                .unwrap_or_else(|e| panic!("Snippet {:?} failed on FX3U: {}", snippet, e));
            assert_eq!(first_idx, 0);
            assert_eq!(doc.selected_rung_idx, Some(0));
            assert_eq!(doc.undo_stack.len(), undo_before + 1);
            assert!(doc.is_dirty);

            // Must validate with zero errors and compile cleanly to FX3U bytecode
            let report = crate::validator::validate_program(&doc.program);
            assert!(
                report.can_compile(),
                "Snippet {:?} failed validation: {:?}",
                snippet,
                report.issues
            );
            assert_eq!(
                report.warning_count(),
                0,
                "Snippet {:?} produced warnings: {:?}",
                snippet,
                report.issues
            );
            crate::fx_compiler::compile_ladder_to_fx(&doc.program)
                .unwrap_or_else(|e| panic!("Snippet {:?} failed FX3U compile: {}", snippet, e));

            // Every element ID must be unique
            let ids = all_ids(&doc);
            let mut dedup = ids.clone();
            dedup.sort();
            dedup.dedup();
            assert_eq!(ids.len(), dedup.len(), "Duplicate IDs in {:?}", snippet);

            // 2. Inserting the SAME snippet a second time must avoid address collisions (no double-coil!)
            let rungs_after_first = doc.program.rungs.len();
            let second_idx = doc
                .insert_circuit_snippet(snippet)
                .unwrap_or_else(|e| panic!("Second insert of {:?} failed: {}", snippet, e));
            assert_eq!(second_idx, rungs_after_first);
            let report2 = crate::validator::validate_program(&doc.program);
            assert!(
                report2.can_compile(),
                "Second insert of {:?} failed validation: {:?}",
                snippet,
                report2.issues
            );
            let xref = crate::cross_ref::build_cross_reference(&doc.program);
            assert_eq!(
                xref.double_coil_count, 0,
                "Second insert of {:?} caused double-coil collision!",
                snippet
            );
            crate::fx_compiler::compile_ladder_to_fx(&doc.program).unwrap_or_else(|e| {
                panic!("Second insert of {:?} failed FX3U compile: {}", snippet, e)
            });

            // 3. Single undo removes the second insert; second undo restores the empty program
            assert!(doc.undo());
            assert_eq!(doc.program.rungs.len(), rungs_after_first);
            assert!(doc.undo());
            assert_eq!(doc.program, before);

            // 4. Verify FX1N gating
            let mut fx1n_doc = Document::new_empty();
            fx1n_doc.program.set_fx_series(crate::ladder::FxSeries::Fx1n);
            let res = fx1n_doc.insert_circuit_snippet(snippet);
            if snippet.requires_fx3u() {
                assert!(res.is_err(), "FX3U-only snippet {:?} must fail on FX1N", snippet);
            } else {
                res.unwrap_or_else(|e| panic!("Snippet {:?} should work on FX1N: {}", snippet, e));
                let r1n = crate::validator::validate_program(&fx1n_doc.program);
                assert!(
                    r1n.can_compile(),
                    "Snippet {:?} failed FX1N validation: {:?}",
                    snippet,
                    r1n.issues
                );
                crate::fx_compiler::compile_ladder_to_fx(&fx1n_doc.program).unwrap_or_else(|e| {
                    panic!("Snippet {:?} failed FX1N compile: {}", snippet, e)
                });
            }
        }
    }
}

