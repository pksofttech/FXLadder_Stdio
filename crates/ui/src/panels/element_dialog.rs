use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Window,
};
use fxladder_core::{
    CoilMode, CoilStyle, ContactMode, ContactStyle, Document, LadderElement, TypeTag,
};
use crate::icons::{paint_icon, VectorIcon};
use crate::panels::dialog_style::{self, DialogAccent};
use crate::theme::ThemePalette;

#[derive(Debug, Clone, Default)]
pub struct ElementConfigModal {
    pub is_open: bool,
    pub target_id: u64,
    pub rung_idx: Option<usize>,
    pub rung_comment: String,
    pub draft: LadderElement,
}

pub fn draw_modal_backdrop(ctx: &egui::Context, palette: ThemePalette) {
    dialog_style::draw_modal_backdrop(ctx, palette);
}

impl ElementConfigModal {
    pub fn open_for(&mut self, elem: &LadderElement, rung_idx: Option<usize>, rung_comment: &str) {
        self.is_open = true;
        self.target_id = elem.id;
        self.rung_idx = rung_idx;
        self.rung_comment = rung_comment.to_string();
        self.draft = elem.clone();
    }

    pub fn open_for_rung(&mut self, rung_idx: usize, rung: &fxladder_core::Rung) {
        self.is_open = true;
        self.target_id = rung.elements.first().map(|e| e.id).unwrap_or(0);
        self.rung_idx = Some(rung_idx);
        self.rung_comment = rung.comment.clone();
        if let Some(first_el) = rung.elements.first() {
            self.draft = first_el.clone();
        } else {
            self.draft = LadderElement::default();
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
    }

    pub fn show(&mut self, ctx: &egui::Context, doc: &mut Document, palette: ThemePalette) {
        if !self.is_open {
            return;
        }

        let screen_rect = ctx.content_rect();

        let mut apply_clicked = false;
        let mut cancel_clicked = false;
        let mut delete_clicked = false;
        let mut multiline_focused = false;

        // Keyboard shortcuts inside modal: Escape to Cancel, Ctrl+Enter to Apply anytime
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancel_clicked = true;
        }
        let enter_pressed = ctx.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
        let ctrl_enter_pressed = ctx.input(|i| {
            i.key_pressed(egui::Key::Enter) && (i.modifiers.command || i.modifiers.ctrl)
        });

        let title = if self.draft.is_inline_compare() {
            "Configure Contact Compare (LD/AND/OR)".to_string()
        } else {
            format!("Configure {}", self.draft.element_type.display_name())
        };

        let max_w = (screen_rect.width() - 32.0).max(460.0);
        let target_w = 520.0_f32.min(max_w);
        let max_h = (screen_rect.height() - 24.0).max(480.0);
        // Only enable vertical scroll if the viewport is too short to fit the full dialog
        let needs_vscroll = screen_rect.height() < 560.0;

        Window::new(&title)
            .id(egui::Id::unique("element_config_modal_window"))
            .title_bar(false)
            .order(egui::Order::Foreground)
            .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Blue))
            .collapsible(false)
            .resizable(true)
            .min_width(target_w)
            .default_width(target_w)
            .max_width(max_w)
            .max_height(max_h)
            .vscroll(needs_vscroll)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(target_w - 28.0);

                // --- 0. Industrial HMI Header ---
                if dialog_style::draw_dialog_header_closable(
                    ui,
                    palette,
                    DialogAccent::Blue,
                    "ELEMENT",
                    &title,
                    Some("Mitsubishi FX1N / FX3U Ladder Instruction & Symbol Mapping"),
                ) {
                    cancel_clicked = true;
                }

                ui.add_space(8.0);

                // --- 1. Compact Header Strip ---
                self.draw_live_preview_banner(ui, doc.contact_style, doc.coil_style, palette);

                ui.add_space(8.0);

                // --- 2. Primary Form (Address & Symbol) ---
                section_frame(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    egui::Grid::new("elem_modal_addr_grid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .min_col_width(84.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new("FX Address").color(palette.rung_text_dim));
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.draft.name)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text("X0–X377, Y0–Y377, M0–M7679, M8013, T0, C0, D0")
                                        .desired_width(136.0),
                                );
                                if resp.changed() {
                                    self.draft.name = self.draft.name.to_ascii_uppercase();
                                    // Auto-resolve symbol from Special Register table or Global Symbol Table
                                    if self.draft.element_type == TypeTag::FxFunc {
                                        sync_fx_primary_arg_from_name(&mut self.draft);
                                    } else if let Some(sr) =
                                        fxladder_core::lookup_special_register(&self.draft.name)
                                    {
                                        self.draft.symbol = sr.tag.to_string();
                                    } else if let Some(sym) =
                                        doc.resolve_symbol_for_address(&self.draft.name)
                                    {
                                        if !sym.is_empty() {
                                            self.draft.symbol = sym;
                                        }
                                    } else if fxladder_core::FX_SPECIAL_REGISTERS
                                        .iter()
                                        .any(|s| s.tag == self.draft.symbol)
                                    {
                                        self.draft.symbol.clear();
                                    }
                                }

                                let next_free_btn = egui::Button::new(
                                    RichText::new("Next Free")
                                        .small()
                                        .strong()
                                        .color(palette.accent_ok),
                                )
                                .fill(palette.pill_bg)
                                .stroke(Stroke::new(1.0, palette.accent_ok.gamma_multiply(0.55)))
                                .corner_radius(CornerRadius::same(4));
                                if ui
                                    .add(next_free_btn)
                                    .on_hover_text("Suggest next unused address (avoids double-coil)")
                                    .clicked()
                                {
                                    let prev_name = self.draft.name.clone();
                                    let prefix = infer_suggest_prefix(&self.draft);
                                    let suggested = doc.suggest_next_unused_address(prefix);
                                    self.draft.name = suggested;
                                    if self.draft.element_type == TypeTag::FxFunc {
                                        sync_fx_primary_arg_from_name(&mut self.draft);
                                    } else if let Some(sr) =
                                        fxladder_core::lookup_special_register(&self.draft.name)
                                    {
                                        self.draft.symbol = sr.tag.to_string();
                                    } else if let Some(sym) =
                                        doc.resolve_symbol_for_address(&self.draft.name)
                                    {
                                        if !sym.is_empty() {
                                            self.draft.symbol = sym;
                                        }
                                    } else if self.draft.symbol.eq_ignore_ascii_case(&prev_name)
                                        || fxladder_core::FX_SPECIAL_REGISTERS
                                            .iter()
                                            .any(|s| s.tag == self.draft.symbol)
                                        || doc
                                            .program
                                            .symbols
                                            .is_symbol_taken_by_other(&self.draft.symbol, &self.draft.name)
                                    {
                                        self.draft.symbol.clear();
                                    }
                                }

                                // Inline picker for existing FX3U elements and I/O mappings
                                let existing_iec = doc.program.collect_all_iec_elements();
                                let combo_w = (ui.available_width() - 4.0).max(100.0);
                                egui::ComboBox::from_id_salt("existing_tag_picker")
                                    .selected_text("Pick...")
                                    .width(combo_w)
                                    .show_ui(ui, |ui| {
                                        for (raw, _iec_addr, sym, t_type, _) in &existing_iec {
                                            if ui
                                                .selectable_label(
                                                    self.draft.name == *raw,
                                                    format!("{} — {} ({})", raw, sym, t_type.display_name()),
                                                )
                                                .clicked()
                                            {
                                                self.draft.name = raw.clone();
                                                if self.draft.element_type == TypeTag::FxFunc {
                                                    sync_fx_primary_arg_from_name(&mut self.draft);
                                                } else {
                                                    self.draft.symbol = sym.clone();
                                                }
                                            }
                                        }
                                        for io in &doc.program.io_mappings {
                                            let fx_addr = &io.plc_address;
                                            if ui
                                                .selectable_label(
                                                    self.draft.name == *fx_addr,
                                                    format!(
                                                        "{} — {} [Pin {}]",
                                                        fx_addr, io.symbol, io.hw_pin
                                                    ),
                                                )
                                                .clicked()
                                            {
                                                self.draft.name = fx_addr.clone();
                                                if self.draft.element_type == TypeTag::FxFunc {
                                                    sync_fx_primary_arg_from_name(&mut self.draft);
                                                } else {
                                                    self.draft.symbol = io.symbol.clone();
                                                }
                                            }
                                        }
                                    });
                            });
                            ui.end_row();

                            ui.label(RichText::new("Symbol").color(palette.rung_text_dim));
                            let sym_w = (ui.available_width() - 4.0).max(200.0);
                            let is_fx_func = self.draft.element_type == TypeTag::FxFunc;
                            let special_reg =
                                fxladder_core::lookup_special_register(&self.draft.name);
                            if is_fx_func {
                                let mut sr_ops: Vec<&'static fxladder_core::SpecialRegisterInfo> =
                                    Vec::new();
                                if let Some(ref fx) = self.draft.fx_func {
                                    for arg in fx.active_args() {
                                        if let Some(sr) =
                                            fxladder_core::lookup_special_register(arg.trim())
                                        {
                                            if !sr_ops
                                                .iter()
                                                .any(|existing| existing.address == sr.address)
                                            {
                                                sr_ops.push(sr);
                                            }
                                        }
                                    }
                                }
                                let resp = egui::Frame::new()
                                    .fill(palette.pill_bg)
                                    .stroke(Stroke::new(1.0, palette.card_border))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.set_min_width((sym_w - 16.0).max(160.0));
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if !sr_ops.is_empty() {
                                                ui.label(
                                                    RichText::new("AUTO")
                                                        .small()
                                                        .strong()
                                                        .color(palette.rung_text_dim),
                                                );
                                                let summary = sr_ops
                                                    .iter()
                                                    .map(|sr| format!("{}:{}", sr.address, sr.tag))
                                                    .collect::<Vec<_>>()
                                                    .join(" · ");
                                                ui.label(
                                                    RichText::new(summary)
                                                        .monospace()
                                                        .strong()
                                                        .color(palette.text_primary),
                                                );
                                            } else if self.draft.is_inline_compare() {
                                                let cmp_label = self
                                                    .draft
                                                    .fx_func
                                                    .as_ref()
                                                    .map(|f| f.op.display_label())
                                                    .unwrap_or(self.draft.symbol.as_str());
                                                ui.label(
                                                    RichText::new("CMP")
                                                        .small()
                                                        .strong()
                                                        .color(palette.accent_ok),
                                                );
                                                ui.label(
                                                    RichText::new(cmp_label)
                                                        .monospace()
                                                        .strong()
                                                        .color(palette.text_primary),
                                                );
                                            } else {
                                                let mnemonic = self
                                                    .draft
                                                    .fx_func
                                                    .as_ref()
                                                    .map(|f| f.op.mnemonic())
                                                    .unwrap_or(self.draft.symbol.as_str());
                                                ui.label(
                                                    RichText::new("FNC")
                                                        .small()
                                                        .strong()
                                                        .color(palette.rung_text_dim),
                                                );
                                                ui.label(
                                                    RichText::new(mnemonic)
                                                        .monospace()
                                                        .strong()
                                                        .color(palette.text_primary),
                                                );
                                            }
                                        });
                                    })
                                    .response;
                                if !sr_ops.is_empty() {
                                    let hover = sr_ops
                                        .iter()
                                        .map(|sr| {
                                            format!(
                                                "{} [{}] — {}\n{}",
                                                sr.address, sr.tag, sr.name, sr.description
                                            )
                                        })
                                        .collect::<Vec<_>>()
                                        .join("\n\n");
                                    resp.on_hover_text(hover);
                                } else if self.draft.is_inline_compare() {
                                    resp.on_hover_text(
                                        "Contact compare automatically compiles as LD, AND, or OR depending on its position in the rung.",
                                    );
                                } else {
                                    resp.on_hover_text(
                                        "Instruction mnemonic is fixed by the selected FX3U function.",
                                    );
                                }
                            } else if let Some(sr) = special_reg {
                                if self.draft.symbol != sr.tag {
                                    self.draft.symbol = sr.tag.to_string();
                                }
                                egui::Frame::new()
                                    .fill(palette.accent_heading.gamma_multiply(0.10))
                                    .stroke(Stroke::new(
                                        1.0,
                                        palette.accent_heading.gamma_multiply(0.45),
                                    ))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.set_min_width((sym_w - 16.0).max(160.0));
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            ui.label(
                                                RichText::new("SYSTEM")
                                                    .small()
                                                    .strong()
                                                    .color(palette.accent_heading),
                                            );
                                            ui.label(
                                                RichText::new(sr.tag)
                                                    .monospace()
                                                    .strong()
                                                    .color(palette.text_primary),
                                            );
                                            ui.label(
                                                RichText::new(format!("· {}", sr.name))
                                                    .small()
                                                    .color(palette.rung_text_dim),
                                            );
                                        });
                                    })
                                    .response
                                    .on_hover_text(format!(
                                        "{} [{}] — {}\n{}\nSystem tag is fixed automatically. Use Remark below for local notes.",
                                        sr.address, sr.tag, sr.name, sr.description
                                    ));
                            } else {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.draft.symbol)
                                        .hint_text("e.g. START_PB, MOTOR_RUN")
                                        .desired_width(sym_w),
                                );
                            }
                            ui.end_row();
                        });

                    // Contextual 1-line status strip (rendered ONLY when at least one meaningful item exists)
                    let hw_pin = doc
                        .program
                        .io_mappings
                        .iter()
                        .find(|m| {
                            m.iec_address.eq_ignore_ascii_case(&self.draft.name)
                                || m.plc_address.eq_ignore_ascii_case(&self.draft.name)
                        })
                        .map(|m| format!("Pin: {} ({})", m.hw_pin, if m.is_input { "IN" } else { "OUT" }));

                    let retain_addr = [
                        &self.draft.name,
                        &self.draft.target_reg,
                        &self.draft.fb.in1,
                        &self.draft.fb.in2,
                    ]
                    .into_iter()
                    .find(|a| is_retain_address(a))
                    .cloned();

                    let is_fx_func = self.draft.element_type == TypeTag::FxFunc;
                    let special_reg = fxladder_core::lookup_special_register(&self.draft.name);
                    let show_special_strip = is_fx_func && special_reg.is_some();
                    let usages = doc.find_address_usages(&self.draft.name);
                    let has_refs = usages.len() > 1;
                    let has_conflict = !is_fx_func
                        && special_reg.is_none()
                        && doc
                            .program
                            .symbols
                            .is_symbol_taken_by_other(&self.draft.symbol, &self.draft.name);

                    if hw_pin.is_some()
                        || retain_addr.is_some()
                        || show_special_strip
                        || has_refs
                        || has_conflict
                    {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if show_special_strip {
                                if let Some(sr) = special_reg {
                                    ui.label(
                                        RichText::new(format!("SPECIAL: {} — {}", sr.tag, sr.name))
                                            .small()
                                            .strong()
                                            .color(palette.accent_heading)
                                            .background_color(
                                                palette.accent_heading.gamma_multiply(0.14),
                                            ),
                                    )
                                    .on_hover_text(sr.description);
                                }
                            }
                            if let Some(pin_text) = hw_pin {
                                ui.label(
                                    RichText::new(pin_text)
                                        .small()
                                        .strong()
                                        .color(palette.accent_ok)
                                        .background_color(palette.accent_ok.gamma_multiply(0.12)),
                                );
                            }
                            if let Some(addr) = retain_addr {
                                ui.label(
                                    RichText::new("RETAIN")
                                        .small()
                                        .strong()
                                        .color(palette.accent_ok)
                                        .background_color(palette.accent_ok.gamma_multiply(0.15)),
                                )
                                .on_hover_text(format!(
                                    "{} is in the RETAIN area (M64..M95 / D96..D127): saved to Flash by the \
                                     firmware and restored after power loss",
                                    addr
                                ));
                            }
                            if has_refs {
                                let r_list: Vec<String> = usages
                                    .iter()
                                    .map(|(r, _, t)| format!("R{:02}({})", r + 1, t.display_name()))
                                    .collect();
                                ui.label(
                                    RichText::new(format!("{} refs", usages.len()))
                                        .small()
                                        .color(palette.rung_text_dim),
                                )
                                .on_hover_text(r_list.join(", "));
                            }
                            if has_conflict {
                                ui.label(
                                    RichText::new("Symbol conflict: used by another address")
                                        .small()
                                        .color(palette.accent_warn),
                                );
                            }
                        });
                    }
                });

                ui.add_space(8.0);

                // --- 3. Type-Specific Parameters Section ---
                section_frame(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    match self.draft.element_type {
                        TypeTag::Contact => {
                            let pill_w = ((ui.available_width() - 6.0) * 0.5).max(110.0);
                            egui::Grid::new("contact_mode_pills_grid")
                                .num_columns(2)
                                .spacing([6.0, 6.0])
                                .show(ui, |ui| {
                                    segmented_mode_pill(
                                        ui,
                                        pill_w,
                                        Some(VectorIcon::ContactNo),
                                        "NO [ ]",
                                        "Normally Open — conducts when ON (1)",
                                        self.draft.contact_mode == ContactMode::NormallyOpen,
                                        palette,
                                        || self.draft.contact_mode = ContactMode::NormallyOpen,
                                    );
                                    segmented_mode_pill(
                                        ui,
                                        pill_w,
                                        Some(VectorIcon::ContactNc),
                                        "NC [/]",
                                        "Normally Closed — conducts when OFF (0)",
                                        self.draft.contact_mode == ContactMode::NormallyClosed,
                                        palette,
                                        || self.draft.contact_mode = ContactMode::NormallyClosed,
                                    );
                                    ui.end_row();
                                    segmented_mode_pill(
                                        ui,
                                        pill_w,
                                        Some(VectorIcon::ContactNo),
                                        "Rising (LDP ↑)",
                                        "Rising Edge — conducts 1 scan on 0 -> 1",
                                        self.draft.contact_mode == ContactMode::RisingEdge,
                                        palette,
                                        || self.draft.contact_mode = ContactMode::RisingEdge,
                                    );
                                    segmented_mode_pill(
                                        ui,
                                        pill_w,
                                        Some(VectorIcon::ContactNc),
                                        "Falling (LDF ↓)",
                                        "Falling Edge — conducts 1 scan on 1 -> 0",
                                        self.draft.contact_mode == ContactMode::FallingEdge,
                                        palette,
                                        || self.draft.contact_mode = ContactMode::FallingEdge,
                                    );
                                    ui.end_row();
                                });
                        }

                        TypeTag::Coil => {
                            let pill_w = ((ui.available_width() - 12.0) / 3.0).max(100.0);
                            egui::Grid::new("coil_mode_pills_grid")
                                .num_columns(3)
                                .spacing([6.0, 6.0])
                                .show(ui, |ui| {
                                    segmented_mode_pill(
                                        ui,
                                        pill_w,
                                        Some(VectorIcon::Coil),
                                        "OUT ( )",
                                        "Energized while network is true",
                                        self.draft.coil_mode == CoilMode::Normal,
                                        palette,
                                        || self.draft.coil_mode = CoilMode::Normal,
                                    );
                                    segmented_mode_pill(
                                        ui,
                                        pill_w,
                                        Some(VectorIcon::CoilSet),
                                        "SET (S)",
                                        "Latches ON when network is true",
                                        self.draft.coil_mode == CoilMode::SetLatch,
                                        palette,
                                        || self.draft.coil_mode = CoilMode::SetLatch,
                                    );
                                    segmented_mode_pill(
                                        ui,
                                        pill_w,
                                        Some(VectorIcon::CoilReset),
                                        "RST (R)",
                                        "Resets OFF when network is true",
                                        self.draft.coil_mode == CoilMode::ResetUnlatch,
                                        palette,
                                        || self.draft.coil_mode = CoilMode::ResetUnlatch,
                                    );
                                    ui.end_row();
                                });
                        }

                        TypeTag::Ton => {
                            ui.label(RichText::new("TON (On-Delay Timer — T0..T255, 100ms K-tick)").strong().size(11.5));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label("Preset Time PT (ms):");
                                ui.add(
                                    egui::DragValue::new(&mut self.draft.preset_value)
                                        .range(100..=3_276_700)
                                        .speed(100)
                                        .suffix(" ms"),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "(K{} / {:.2}s)",
                                        (self.draft.preset_value / 100).max(1),
                                        self.draft.preset_value as f32 / 1000.0
                                    ))
                                    .monospace()
                                    .color(palette.accent_ok),
                                );
                            });

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Quick Presets:").small().color(palette.rung_text_dim));
                                for (ms, lbl) in [
                                    (100, "100ms"),
                                    (500, "0.5s"),
                                    (1000, "1.0s"),
                                    (2000, "2.0s"),
                                    (3000, "3.0s"),
                                    (5000, "5.0s"),
                                    (10000, "10s"),
                                ] {
                                    if ui
                                        .selectable_label(self.draft.preset_value == ms, lbl)
                                        .clicked()
                                    {
                                        self.draft.preset_value = ms;
                                    }
                                }
                            });
                        }

                        TypeTag::Ctu => {
                            ui.label(RichText::new("CTU (Count Up Counter — C0..C255)").strong().size(11.5));
                            ui.add_space(6.0);
                            egui::Grid::new("counter_params_grid")
                                .num_columns(2)
                                .spacing([10.0, 6.0])
                                .show(ui, |ui| {
                                    ui.label("Target Preset (PV):");
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add(
                                            egui::DragValue::new(&mut self.draft.preset_value)
                                                .range(1..=32_767)
                                                .speed(1),
                                        );
                                        for pv in [1, 3, 5, 10, 20, 50, 100] {
                                            if ui
                                                .selectable_label(
                                                    self.draft.preset_value == pv,
                                                    format!("{}", pv),
                                                )
                                                .clicked()
                                            {
                                                self.draft.preset_value = pv;
                                            }
                                        }
                                    });
                                    ui.end_row();
                                });
                        }

                        TypeTag::FxFunc => {
                            let cur_op = self
                                .draft
                                .fx_func
                                .get_or_insert_with(|| {
                                    fxladder_core::FxFuncParams::new(fxladder_core::FxFuncOp::Mov)
                                })
                                .op;
                            let mut chosen_op = cur_op;
                            if cur_op.is_inline_compare() {
                                let cmp_ops = [
                                    fxladder_core::FxFuncOp::CmpEq,
                                    fxladder_core::FxFuncOp::CmpGt,
                                    fxladder_core::FxFuncOp::CmpLt,
                                    fxladder_core::FxFuncOp::CmpNe,
                                    fxladder_core::FxFuncOp::CmpLe,
                                    fxladder_core::FxFuncOp::CmpGe,
                                ];
                                let pill_w = ((ui.available_width() - 30.0) / 6.0).max(48.0);
                                egui::Grid::new("inline_cmp_op_pills_grid")
                                    .num_columns(6)
                                    .spacing([6.0, 6.0])
                                    .show(ui, |ui| {
                                        for op in cmp_ops {
                                            let sym =
                                                op.inline_compare_symbol().unwrap_or(op.mnemonic());
                                            segmented_mode_pill(
                                                ui,
                                                pill_w,
                                                None,
                                                sym,
                                                op.description(),
                                                chosen_op == op,
                                                palette,
                                                || chosen_op = op,
                                            );
                                        }
                                        ui.end_row();
                                    });
                                ui.add_space(6.0);
                            }
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Instruction:").strong().size(11.5));
                                egui::ComboBox::from_id_salt("elem_dlg_fx_func_op")
                                    .width(260.0)
                                    .selected_text(format!(
                                        "{} — {}",
                                        cur_op.display_label(),
                                        cur_op.description()
                                    ))
                                    .show_ui(ui, |ui| {
                                        for op in fxladder_core::FxFuncOp::ALL {
                                            let lbl = format!(
                                                "{} — {}",
                                                op.display_label(),
                                                op.description()
                                            );
                                            if ui.selectable_label(chosen_op == op, lbl).clicked() {
                                                chosen_op = op;
                                            }
                                        }
                                    });
                            });
                            if chosen_op != cur_op {
                                apply_fx_op_change(&mut self.draft, chosen_op);
                            }

                            let fx = self.draft.fx_func.get_or_insert_with(|| {
                                fxladder_core::FxFuncParams::new(fxladder_core::FxFuncOp::Mov)
                            });

                            ui.add_space(6.0);
                            let labels = fx.op.operand_labels();
                            let defs = fx.op.default_args();
                            let arity = fx.op.arity();
                            let primary_idx = fx.op.primary_dest_arg_index();
                            egui::Grid::new("elem_dlg_fx_func_args")
                                .num_columns(2)
                                .spacing([12.0, 6.0])
                                .show(ui, |ui| {
                                    for idx in 0..arity {
                                        ui.label(RichText::new(labels[idx]).size(11.5));
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut fx.args[idx])
                                                        .hint_text(defs[idx])
                                                        .font(egui::TextStyle::Monospace)
                                                        .desired_width(140.0),
                                                )
                                                .changed()
                                            {
                                                fx.args[idx] = fx.args[idx].to_ascii_uppercase();
                                                if idx == primary_idx {
                                                    let d = fx.args[idx].trim().to_string();
                                                    self.draft.name = d.clone();
                                                    self.draft.target_reg = d;
                                                }
                                            }
                                            let trimmed_arg = fx.args[idx].trim();
                                            if let Some(tag) =
                                                doc.resolve_symbol_for_address(trimmed_arg)
                                            {
                                                let pill_resp = egui::Frame::new()
                                                    .fill(
                                                        palette
                                                            .accent_heading
                                                            .gamma_multiply(0.14),
                                                    )
                                                    .stroke(Stroke::new(
                                                        1.0,
                                                        palette
                                                            .accent_heading
                                                            .gamma_multiply(0.5),
                                                    ))
                                                    .corner_radius(CornerRadius::same(3))
                                                    .inner_margin(egui::Margin::symmetric(5, 1))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(&tag)
                                                                .monospace()
                                                                .small()
                                                                .strong()
                                                                .color(palette.accent_heading),
                                                        );
                                                    });
                                                if let Some(sr) =
                                                    fxladder_core::lookup_special_register(
                                                        trimmed_arg,
                                                    )
                                                {
                                                    pill_resp.response.on_hover_text(format!(
                                                        "{} ({}) — {}",
                                                        sr.address, sr.name, sr.description
                                                    ));
                                                }
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(fx.op.description())
                                    .small()
                                    .color(palette.rung_text_dim),
                            );
                        }

                        _ => {
                            ui.label("Standard instruction element.");
                        }
                    }
                });

                ui.add_space(6.0);

                // --- 4. Collapsible Notes & Style Section (Collapsed by Default) ---
                let notes_header = if self.draft.element_type == TypeTag::Coil {
                    "Notes & Style"
                } else {
                    "Notes"
                };
                egui::CollapsingHeader::new(
                    RichText::new(notes_header)
                        .small()
                        .strong()
                        .color(palette.rung_text_dim),
                )
                .id_salt("elem_cfg_notes_style")
                .default_open(false)
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    egui::Grid::new("elem_modal_notes_grid")
                        .num_columns(2)
                        .spacing([10.0, 6.0])
                        .min_col_width(84.0)
                        .show(ui, |ui| {
                            ui.label(RichText::new("Remark").color(palette.rung_text_dim));
                            let field_w = (ui.available_width() - 4.0).max(200.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.draft.comment)
                                    .hint_text("Element description / remark...")
                                    .desired_width(field_w),
                            );
                            ui.end_row();

                            let rung_lbl = if let Some(r_idx) = self.rung_idx {
                                format!("Network #{:02}", r_idx + 1)
                            } else {
                                "Network".to_string()
                            };
                            ui.label(RichText::new(rung_lbl).color(palette.rung_text_dim));
                            let field_w = (ui.available_width() - 4.0).max(200.0);
                            let rc_resp = ui.add(
                                egui::TextEdit::multiline(&mut self.rung_comment)
                                    .desired_rows(2)
                                    .hint_text("Network comment (supports multiple lines)...")
                                    .desired_width(field_w),
                            );
                            if rc_resp.has_focus() {
                                multiline_focused = true;
                            }
                            ui.end_row();

                            if self.draft.element_type == TypeTag::Coil {
                                ui.label(RichText::new("Coil Style").color(palette.rung_text_dim));
                                ui.horizontal_wrapped(|ui| {
                                    let is_auto = self.draft.coil_style.is_none();
                                    if ui.selectable_label(is_auto, "Auto").clicked() {
                                        self.draft.coil_style = None;
                                    }
                                    for &st in &CoilStyle::ALL {
                                        let selected = self.draft.coil_style == Some(st);
                                        let label = match st {
                                            CoilStyle::IecParentheses => "IEC",
                                            CoilStyle::CircleRelay => "DIN Relay",
                                            CoilStyle::NemaBox => "NEMA",
                                            CoilStyle::SolenoidValve => "Solenoid",
                                            CoilStyle::PilotLight => "Pilot Lamp",
                                        };
                                        if ui.selectable_label(selected, label).clicked() {
                                            self.draft.coil_style = Some(st);
                                        }
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                // --- 5. Pro IDE Footer Action Bar ---
                ui.horizontal(|ui| {
                    if ui
                        .add(dialog_style::danger_outline_button("Delete", palette, 78.0))
                        .clicked()
                    {
                        delete_clicked = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let apply_btn =
                            dialog_style::primary_button("Apply", palette, DialogAccent::Blue, 100.0);

                        if ui
                            .add(apply_btn)
                            .on_hover_text("Apply changes [Enter]")
                            .clicked()
                        {
                            apply_clicked = true;
                        }

                        if ui
                            .add(dialog_style::secondary_button("Cancel", palette, 80.0))
                            .on_hover_text("Discard changes [Esc]")
                            .clicked()
                        {
                            cancel_clicked = true;
                        }
                    });
                });
            });

        if ctrl_enter_pressed || (enter_pressed && !multiline_focused) {
            apply_clicked = true;
        }

        if cancel_clicked {
            self.is_open = false;
        } else if delete_clicked {
            doc.selected_element_id = Some(self.target_id);
            doc.delete_selected_element();
            self.is_open = false;
        } else if apply_clicked {
            doc.push_undo_snapshot();
            let clean_name = self.draft.name.trim().replace(' ', "_");
            let clean_symbol = self.draft.symbol.trim().to_string();

            let special_reg = if self.draft.element_type != TypeTag::FxFunc {
                fxladder_core::lookup_special_register(&clean_name)
            } else {
                None
            };

            if let Some(target) = doc.element_by_id_mut(self.target_id) {
                let mut updated = self.draft.clone();
                if !clean_name.is_empty() {
                    updated.name = clean_name.clone();
                }
                if let Some(sr) = special_reg {
                    updated.symbol = sr.tag.to_string();
                } else {
                    updated.symbol = clean_symbol.clone();
                }
                *target = updated;
            }

            // Global Symbol Table (Single Source of Truth) update & cascade propagate to all elements with this address
            if !clean_name.is_empty()
                && self.draft.element_type != TypeTag::FxFunc
                && special_reg.is_none()
            {
                doc.set_global_symbol(&clean_name, &clean_symbol, Some(&self.draft.comment));
            }

            if let Some(r_idx) = self.rung_idx {
                if let Some(rung) = doc.program.rungs.get_mut(r_idx) {
                    rung.comment = self
                        .rung_comment
                        .trim_matches(|c| c == '\r' || c == '\n' || c == ' ')
                        .to_string();
                }
            }
            doc.is_dirty = true;
            self.is_open = false;
        }
    }

    fn draw_live_preview_banner(
        &self,
        ui: &mut Ui,
        global_contact_style: ContactStyle,
        global_coil_style: CoilStyle,
        palette: ThemePalette,
    ) {
        let width = ui.available_width();
        let height = 48.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let p = ui.painter();

        p.rect_filled(rect, CornerRadius::same(6), palette.canvas_bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0, palette.banner_border),
            StrokeKind::Inside,
        );

        // Left Schematic Preview Zone
        let schem_w = 104.0;
        let schem_rect = Rect::from_min_max(
            rect.min,
            pos2(rect.min.x + schem_w, rect.max.y),
        );
        let c = schem_rect.center();
        let l_rail = schem_rect.min.x + 12.0;
        let r_rail = schem_rect.max.x - 12.0;

        // Mini L1 & L2 rails
        p.line_segment(
            [pos2(l_rail, rect.min.y + 8.0), pos2(l_rail, rect.max.y - 8.0)],
            Stroke::new(2.5, palette.l1_rail),
        );
        p.line_segment(
            [pos2(r_rail, rect.min.y + 8.0), pos2(r_rail, rect.max.y - 8.0)],
            Stroke::new(2.5, palette.l2_rail),
        );
        p.line_segment(
            [pos2(l_rail, c.y), pos2(c.x - 20.0, c.y)],
            Stroke::new(1.8, palette.wire_idle),
        );
        p.line_segment(
            [pos2(c.x + 20.0, c.y), pos2(r_rail, c.y)],
            Stroke::new(1.8, palette.wire_idle),
        );

        // Hairline divider between schematic zone and summary text
        p.line_segment(
            [
                pos2(schem_rect.max.x, rect.min.y + 6.0),
                pos2(schem_rect.max.x, rect.max.y - 6.0),
            ],
            Stroke::new(1.0, palette.banner_border),
        );

        if self.draft.element_type == TypeTag::Contact {
            let active_style = global_contact_style;
            let is_nc = self.draft.contact_mode == ContactMode::NormallyClosed;
            let stroke_col = palette.accent_heading;
            let wire_col = palette.wire_idle;

            match active_style {
                ContactStyle::IecStandard => {
                    let gap = 9.0;
                    let plate_h = 11.0;
                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(c.x - gap, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(c.x + gap, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(c.x - gap, c.y - plate_h), pos2(c.x - gap, c.y + plate_h)], Stroke::new(2.4, stroke_col));
                    p.line_segment([pos2(c.x + gap, c.y - plate_h), pos2(c.x + gap, c.y + plate_h)], Stroke::new(2.4, stroke_col));
                    if is_nc {
                        p.line_segment([pos2(c.x - gap - 2.5, c.y + plate_h + 1.5), pos2(c.x + gap + 2.5, c.y - plate_h - 1.5)], Stroke::new(2.0, palette.accent_danger));
                    }
                }
                ContactStyle::JicSchematic => {
                    let gap = 13.0;
                    let term_r = 3.0;
                    let p_left = pos2(c.x - gap, c.y);
                    let p_right = pos2(c.x + gap, c.y);
                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(p_left.x - term_r, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(p_right.x + term_r, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.circle_stroke(p_left, term_r, Stroke::new(1.8, stroke_col));
                    p.circle_stroke(p_right, term_r, Stroke::new(1.8, stroke_col));
                    if is_nc {
                        p.line_segment([pos2(p_left.x + term_r, c.y), pos2(p_right.x - term_r, c.y)], Stroke::new(2.2, stroke_col));
                        p.line_segment([pos2(c.x - 4.5, c.y + 5.5), pos2(c.x + 4.5, c.y - 5.5)], Stroke::new(1.8, palette.accent_danger));
                    } else {
                        p.line_segment([pos2(p_left.x + 1.0, c.y - 2.0), pos2(p_right.x - 2.0, c.y - 10.0)], Stroke::new(2.2, stroke_col));
                    }
                }
                ContactStyle::PushButton => {
                    let gap = 12.0;
                    let term_r = 3.0;
                    let p_left = pos2(c.x - gap, c.y);
                    let p_right = pos2(c.x + gap, c.y);
                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(p_left.x - term_r, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(p_right.x + term_r, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.circle_stroke(p_left, term_r, Stroke::new(1.8, stroke_col));
                    p.circle_stroke(p_right, term_r, Stroke::new(1.8, stroke_col));
                    let bar_y = if is_nc { c.y - term_r } else { c.y - 7.0 };
                    let bar_col = if is_nc { palette.accent_ok } else { stroke_col };
                    p.line_segment([pos2(c.x - gap - 2.0, bar_y), pos2(c.x + gap + 2.0, bar_y)], Stroke::new(2.2, bar_col));
                    p.line_segment([pos2(c.x, bar_y), pos2(c.x, bar_y - 6.5)], Stroke::new(1.8, palette.rung_text_dim));
                    p.line_segment([pos2(c.x - 5.5, bar_y - 6.5), pos2(c.x + 5.5, bar_y - 6.5)], Stroke::new(2.6, palette.accent_warn));
                }
                ContactStyle::DinEuropean => {
                    let gap = 10.0;
                    let c_left = pos2(c.x - gap, c.y);
                    let c_right = pos2(c.x + gap, c.y);

                    p.line_segment([pos2(c.x - 20.0, c.y), c_left], Stroke::new(1.8, wire_col));
                    p.line_segment([c_right, pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.circle_filled(c_left, 2.5, stroke_col);

                    let stub_h = 6.5;
                    if is_nc {
                        let stub_bottom = pos2(c_right.x, c.y + stub_h);
                        p.line_segment([c_right, stub_bottom], Stroke::new(1.8, stroke_col));
                        p.line_segment([c_left, pos2(stub_bottom.x + 1.5, stub_bottom.y)], Stroke::new(2.2, stroke_col));
                    } else {
                        let stub_top = pos2(c_right.x, c.y - stub_h);
                        p.line_segment([c_right, stub_top], Stroke::new(1.8, stroke_col));
                        p.line_segment([c_left, pos2(c_right.x - 2.0, c.y - stub_h - 6.0)], Stroke::new(2.2, stroke_col));
                    }
                }
                ContactStyle::ToggleSwitch => {
                    let sw_w = 38.0;
                    let sw_h = 18.0;
                    let sw_rect = Rect::from_center_size(c, vec2(sw_w, sw_h));
                    let knob_r = 6.0;
                    let (bg, knob_x, label, label_col) = if is_nc {
                        (palette.card_bg, sw_rect.min.x + knob_r + 3.0, "NC", palette.accent_danger)
                    } else {
                        (palette.card_bg, sw_rect.max.x - knob_r - 3.0, "NO", palette.accent_ok)
                    };
                    p.rect_filled(sw_rect, CornerRadius::same(9), bg);
                    p.rect_stroke(sw_rect, CornerRadius::same(9), Stroke::new(1.4, stroke_col), StrokeKind::Inside);
                    p.circle_filled(pos2(knob_x, c.y), knob_r, stroke_col);
                    p.text(
                        pos2(if is_nc { sw_rect.max.x - 10.0 } else { sw_rect.min.x + 10.0 }, c.y),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::monospace(8.5),
                        label_col,
                    );
                }
            }
        } else if self.draft.element_type == TypeTag::Coil {
            let active_style = self.draft.coil_style.unwrap_or(global_coil_style);
            let is_memory = self.draft.name.trim_start_matches('%').starts_with('M');
            let stroke_col = if is_memory {
                if palette.is_light() {
                    Color32::from_rgb(126, 34, 206)
                } else {
                    Color32::from_rgb(192, 132, 252)
                }
            } else {
                palette.accent_heading
            };
            let wire_col = palette.wire_idle;

            match active_style {
                CoilStyle::IecParentheses => {
                    let gap = 11.0;
                    let arc_half_h = 11.0;
                    let tip_dx = 4.0;

                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(c.x - gap, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(c.x + gap, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));

                    let lp0 = pos2(c.x - gap + tip_dx, c.y - arc_half_h);
                    let lp1 = pos2(c.x - gap - tip_dx, c.y);
                    let lp2 = pos2(c.x - gap + tip_dx, c.y + arc_half_h);
                    let mut prev_l = lp0;
                    for i in 1..=8 {
                        let t = i as f32 / 8.0;
                        let omt = 1.0 - t;
                        let cur = pos2(
                            omt * omt * lp0.x + 2.0 * omt * t * lp1.x + t * t * lp2.x,
                            omt * omt * lp0.y + 2.0 * omt * t * lp1.y + t * t * lp2.y,
                        );
                        p.line_segment([prev_l, cur], Stroke::new(2.2, stroke_col));
                        prev_l = cur;
                    }

                    let rp0 = pos2(c.x + gap - tip_dx, c.y - arc_half_h);
                    let rp1 = pos2(c.x + gap + tip_dx, c.y);
                    let rp2 = pos2(c.x + gap - tip_dx, c.y + arc_half_h);
                    let mut prev_r = rp0;
                    for i in 1..=8 {
                        let t = i as f32 / 8.0;
                        let omt = 1.0 - t;
                        let cur = pos2(
                            omt * omt * rp0.x + 2.0 * omt * t * rp1.x + t * t * rp2.x,
                            omt * omt * rp0.y + 2.0 * omt * t * rp1.y + t * t * rp2.y,
                        );
                        p.line_segment([prev_r, cur], Stroke::new(2.2, stroke_col));
                        prev_r = cur;
                    }

                    match self.draft.coil_mode {
                        CoilMode::Normal => {}
                        CoilMode::SetLatch => {
                            p.text(c, Align2::CENTER_CENTER, "S", FontId::monospace(11.0), stroke_col);
                        }
                        CoilMode::ResetUnlatch => {
                            p.text(c, Align2::CENTER_CENTER, "R", FontId::monospace(11.0), stroke_col);
                        }
                    }
                }

                CoilStyle::CircleRelay => {
                    let coil_r = 12.0;
                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(c.x - coil_r, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(c.x + coil_r, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.circle_filled(c, coil_r, palette.card_bg);
                    p.circle_stroke(c, coil_r, Stroke::new(2.2, stroke_col));

                    match self.draft.coil_mode {
                        CoilMode::Normal => {}
                        CoilMode::SetLatch => {
                            p.text(c, Align2::CENTER_CENTER, "S", FontId::monospace(11.0), stroke_col);
                        }
                        CoilMode::ResetUnlatch => {
                            p.text(c, Align2::CENTER_CENTER, "R", FontId::monospace(11.0), stroke_col);
                        }
                    }
                }

                CoilStyle::NemaBox => {
                    let box_w = 30.0;
                    let box_h = 20.0;
                    let box_rect = Rect::from_center_size(c, vec2(box_w, box_h));
                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(box_rect.min.x, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(box_rect.max.x, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.rect_filled(box_rect, CornerRadius::same(3), palette.card_bg);
                    p.rect_stroke(box_rect, CornerRadius::same(3), Stroke::new(1.8, stroke_col), StrokeKind::Inside);

                    let box_txt = match self.draft.coil_mode {
                        CoilMode::Normal => "M",
                        CoilMode::SetLatch => "S",
                        CoilMode::ResetUnlatch => "R",
                    };
                    p.text(c, Align2::CENTER_CENTER, box_txt, FontId::monospace(11.0), stroke_col);
                }

                CoilStyle::SolenoidValve => {
                    let sol_w = 32.0;
                    let sol_h = 20.0;
                    let sol_rect = Rect::from_center_size(c, vec2(sol_w, sol_h));
                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(sol_rect.min.x, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(sol_rect.max.x, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.rect_filled(sol_rect, CornerRadius::same(2), palette.card_bg);
                    p.rect_stroke(sol_rect, CornerRadius::same(2), Stroke::new(1.8, stroke_col), StrokeKind::Inside);

                    p.line_segment(
                        [pos2(sol_rect.min.x, sol_rect.max.y), pos2(sol_rect.max.x, sol_rect.min.y)],
                        Stroke::new(1.4, palette.rung_text_dim),
                    );

                    let sol_txt = match self.draft.coil_mode {
                        CoilMode::Normal => "SOL",
                        CoilMode::SetLatch => "S",
                        CoilMode::ResetUnlatch => "R",
                    };
                    p.text(
                        pos2(c.x, sol_rect.min.y + 6.0),
                        Align2::CENTER_CENTER,
                        sol_txt,
                        FontId::monospace(7.5),
                        stroke_col,
                    );
                }

                CoilStyle::PilotLight => {
                    let lamp_r = 12.0;
                    p.line_segment([pos2(c.x - 20.0, c.y), pos2(c.x - lamp_r, c.y)], Stroke::new(1.8, wire_col));
                    p.line_segment([pos2(c.x + lamp_r, c.y), pos2(c.x + 20.0, c.y)], Stroke::new(1.8, wire_col));
                    p.circle_filled(c, lamp_r, palette.card_bg);
                    p.circle_stroke(c, lamp_r, Stroke::new(2.0, stroke_col));

                    let d = lamp_r * std::f32::consts::FRAC_1_SQRT_2;
                    p.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], Stroke::new(1.6, stroke_col));
                    p.line_segment([pos2(c.x - d, c.y + d), pos2(c.x + d, c.y - d)], Stroke::new(1.6, stroke_col));

                    match self.draft.coil_mode {
                        CoilMode::Normal => {}
                        CoilMode::SetLatch => {
                            p.text(pos2(c.x + lamp_r + 2.0, c.y - lamp_r + 2.0), Align2::LEFT_TOP, "S", FontId::monospace(8.5), stroke_col);
                        }
                        CoilMode::ResetUnlatch => {
                            p.text(pos2(c.x + lamp_r + 2.0, c.y - lamp_r + 2.0), Align2::LEFT_TOP, "R", FontId::monospace(8.5), stroke_col);
                        }
                    }
                }
            }
        } else {
            let icon = match self.draft.element_type {
                TypeTag::Coil => VectorIcon::Coil,
                TypeTag::Ton => VectorIcon::Timer,
                TypeTag::Ctu => VectorIcon::Counter,
                TypeTag::FxFunc => VectorIcon::FunctionBlock,
                TypeTag::Comment => VectorIcon::Comment,
                _ => VectorIcon::MasterRelay,
            };

            let icon_box = Rect::from_center_size(c, vec2(28.0, 28.0));
            paint_icon(p, icon_box, icon, palette.accent_heading);
        }

        // Right Summary Info Area (clipped cleanly within banner)
        let info_x = schem_rect.max.x + 12.0;
        let info_clip = Rect::from_min_max(
            pos2(info_x, rect.min.y),
            pos2(rect.max.x - 8.0, rect.max.y),
        );
        let ip = p.with_clip_rect(info_clip);

        // Line 1: Bold monospace address + optional symbol
        let display_addr = if self.draft.name.trim().is_empty() {
            "UNASSIGNED"
        } else {
            self.draft.name.as_str()
        };
        let name_rect = ip.text(
            pos2(info_x, rect.min.y + 16.0),
            Align2::LEFT_CENTER,
            display_addr,
            FontId::monospace(13.0),
            palette.accent_warn,
        );
        let display_sym = if self.draft.is_inline_compare() {
            self.draft
                .fx_func
                .as_ref()
                .map(|f| f.op.display_label())
                .unwrap_or(self.draft.symbol.trim())
        } else {
            self.draft.symbol.trim()
        };
        if !display_sym.is_empty() {
            ip.text(
                pos2(name_rect.max.x, rect.min.y + 16.0),
                Align2::LEFT_CENTER,
                format!("  —  {}", display_sym),
                FontId::proportional(12.0),
                palette.text_primary,
            );
        }

        // Line 2: Clean concise 1-line summary
        let detail_summary = match self.draft.element_type {
            TypeTag::Contact => {
                let mode_str = match self.draft.contact_mode {
                    ContactMode::NormallyOpen => "NO — Normally Open",
                    ContactMode::NormallyClosed => "NC — Normally Closed",
                    ContactMode::RisingEdge => "LDP — Rising Edge (↑)",
                    ContactMode::FallingEdge => "LDF — Falling Edge (↓)",
                };
                format!("{}  |  {}", mode_str, global_contact_style.short_name())
            }
            TypeTag::Coil => {
                let st = self.draft.coil_style.unwrap_or(global_coil_style);
                let mode_str = match self.draft.coil_mode {
                    CoilMode::Normal => "OUT ( )",
                    CoilMode::SetLatch => "SET (S)",
                    CoilMode::ResetUnlatch => "RST (R)",
                };
                format!("{}  |  {}", mode_str, st.short_name())
            }
            TypeTag::Ton => format!(
                "PT = {}ms (K{})",
                self.draft.preset_value,
                (self.draft.preset_value / 100).max(1)
            ),
            TypeTag::Ctu => format!("PV = K{}", self.draft.preset_value.max(1)),
            TypeTag::FxFunc => self
                .draft
                .fx_func
                .as_ref()
                .map(|f| format!("[ {} ]", f.format_display_instruction()))
                .unwrap_or_else(|| "FX3U FNC".to_string()),
            _ => self.draft.element_type.display_name().to_string(),
        };

        ip.text(
            pos2(info_x, rect.min.y + 34.0),
            Align2::LEFT_CENTER,
            detail_summary,
            FontId::monospace(10.5),
            palette.rung_text_dim,
        );
    }
}

fn section_frame(palette: ThemePalette) -> egui::Frame {
    egui::Frame::NONE
        .fill(palette.pill_bg)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(12, 10))
}

fn segmented_mode_pill(
    ui: &mut Ui,
    pill_w: f32,
    icon: Option<VectorIcon>,
    label: &str,
    tooltip: &str,
    selected: bool,
    palette: ThemePalette,
    on_click: impl FnOnce(),
) {
    let (rect, resp) = ui.allocate_exact_size(vec2(pill_w, 28.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let bg = if selected {
            palette.rung_badge_sel_bg
        } else if hovered {
            palette.rung_badge_hov_bg
        } else {
            palette.canvas_bg
        };
        let border = if selected {
            palette.rung_badge_sel_border
        } else if hovered {
            palette.accent_heading
        } else {
            palette.rung_badge_border
        };
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(4), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(if selected { 1.4 } else { 1.0 }, border),
            StrokeKind::Inside,
        );

        let text_col = if selected {
            palette.rung_text_sel
        } else {
            palette.text_primary
        };
        let icon_col = if selected {
            palette.rung_text_sel
        } else {
            palette.accent_heading
        };

        if let Some(ic) = icon {
            let icon_size = 14.0;
            let icon_r = Rect::from_center_size(
                pos2(rect.min.x + 15.0, rect.center().y),
                vec2(icon_size, icon_size),
            );
            paint_icon(p, icon_r, ic, icon_col);
            p.text(
                pos2(rect.min.x + 28.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(11.5),
                text_col,
            );
        } else {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.5),
                text_col,
            );
        }
    }
    let clicked = resp.on_hover_text(tooltip).clicked();
    if clicked {
        on_click();
    }
}

fn sync_fx_primary_arg_from_name(draft: &mut LadderElement) {
    if draft.element_type == TypeTag::FxFunc {
        if let Some(ref mut fx) = draft.fx_func {
            let arity = fx.op.arity();
            let primary_idx = fx.op.primary_dest_arg_index();
            if arity > 0 && primary_idx < arity {
                let cleaned = draft.name.trim().to_ascii_uppercase();
                fx.args[primary_idx] = cleaned.clone();
                draft.target_reg = cleaned;
            }
        }
    }
}

fn apply_fx_op_change(draft: &mut LadderElement, chosen_op: fxladder_core::FxFuncOp) {
    let fx = draft
        .fx_func
        .get_or_insert_with(|| fxladder_core::FxFuncParams::new(fxladder_core::FxFuncOp::Mov));
    let cur_op = fx.op;
    if chosen_op == cur_op {
        return;
    }
    let preserve_args = cur_op.is_inline_compare() && chosen_op.is_inline_compare();
    fx.op = chosen_op;
    if !preserve_args {
        let defs = chosen_op.default_args();
        fx.args = [
            defs[0].to_string(),
            defs[1].to_string(),
            defs[2].to_string(),
            defs[3].to_string(),
            defs[4].to_string(),
        ];
    }
    let dest = fx.primary_dest().to_string();
    draft.name = dest.clone();
    draft.target_reg = dest;
    draft.symbol = chosen_op.mnemonic().to_string();
}

/// `true` if `addr` lies in the RETAIN area (`M64..M95`, `D96..D127`).
/// Delegates to the core helper [`IlParser::check_persistent_address`](fxladder_core::IlParser::check_persistent_address).
pub fn is_retain_address(addr: &str) -> bool {
    !addr.trim().is_empty() && fxladder_core::IlParser::check_persistent_address(addr).is_some()
}

/// Infer the Mitsubishi FX device prefix (`X`, `Y`, `M`, `S`, `T`, `C`, `D`, `P`)
/// for the "Next Free" button from the draft element's current address or type.
fn infer_suggest_prefix(draft: &LadderElement) -> &'static str {
    match draft.element_type {
        TypeTag::Ton => return "T",
        TypeTag::Ctu => return "C",
        _ => {}
    }

    let trimmed = draft.name.trim();
    let alpha: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    match alpha.as_str() {
        "X" => "X",
        "Y" => "Y",
        "M" => "M",
        "S" => "S",
        "T" => "T",
        "C" => "C",
        "D" => "D",
        "P" => "P",
        _ => match draft.element_type {
            TypeTag::Contact => "X",
            TypeTag::Coil => "Y",
            TypeTag::Ton => "T",
            TypeTag::Ctu => "C",
            TypeTag::FxFunc => "D",
            _ => "M",
        },
    }
}

#[cfg(test)]
mod retain_tests {
    use super::{
        apply_fx_op_change, infer_suggest_prefix, is_retain_address, sync_fx_primary_arg_from_name,
    };
    use fxladder_core::{CoilMode, ContactMode, FxFuncOp, FxFuncParams, LadderElement};

    #[test]
    fn retain_address_fx3u() {
        for a in ["M64", "m95", "D96", "d127"] {
            assert!(is_retain_address(a), "{} should be RETAIN", a);
        }
        for a in ["", "M63", "M96", "D95", "D128", "X0", "T0"] {
            assert!(!is_retain_address(a), "{} should not be RETAIN", a);
        }
    }

    #[test]
    fn inline_compare_display_label_and_format() {
        let cases = [
            (FxFuncOp::CmpEq, "[= ] (LD=/AND=/OR=)", "= D10 K1"),
            (FxFuncOp::CmpGt, "[> ] (LD>/AND>/OR>)", "> D10 K1"),
            (FxFuncOp::CmpLt, "[< ] (LD</AND</OR<)", "< D10 K1"),
            (FxFuncOp::CmpNe, "[<>] (LD<>/AND<>/OR<>)", "<> D10 K1"),
            (FxFuncOp::CmpLe, "[<=] (LD<=/AND<=/OR<=)", "<= D10 K1"),
            (FxFuncOp::CmpGe, "[>=] (LD>=/AND>=/OR>=)", ">= D10 K1"),
        ];
        for (op, expected_label, expected_fmt) in cases {
            assert_eq!(op.display_label(), expected_label);
            let mut params = FxFuncParams::new(op);
            params.args[0] = "D10".to_string();
            params.args[1] = "K1".to_string();
            assert_eq!(params.format_display_instruction(), expected_fmt);
        }

        assert_eq!(FxFuncOp::Mov.display_label(), "MOV");
        let mov = FxFuncParams::new(FxFuncOp::Mov);
        assert_eq!(mov.format_display_instruction(), mov.format_instruction());
        assert_eq!(mov.format_display_instruction(), "MOV K100 D0");
    }

    #[test]
    fn apply_fx_op_change_preserves_inline_compare_args_and_resets_for_other_ops() {
        let mut el = LadderElement::new_fx_func(1, FxFuncOp::CmpEq);
        {
            let fx = el.fx_func.as_mut().unwrap();
            fx.args[0] = "D10".to_string();
            fx.args[1] = "K1".to_string();
        }
        el.name = "D10".to_string();
        el.target_reg = "D10".to_string();

        apply_fx_op_change(&mut el, FxFuncOp::CmpGe);
        let fx = el.fx_func.as_ref().unwrap();
        assert_eq!(fx.op, FxFuncOp::CmpGe);
        assert_eq!(fx.args[0], "D10");
        assert_eq!(fx.args[1], "K1");
        assert_eq!(el.name, "D10");
        assert_eq!(el.target_reg, "D10");
        assert_eq!(el.symbol, "LD>=");

        apply_fx_op_change(&mut el, FxFuncOp::Mov);
        let fx = el.fx_func.as_ref().unwrap();
        assert_eq!(fx.op, FxFuncOp::Mov);
        let defs = FxFuncOp::Mov.default_args();
        assert_eq!(fx.args[0], defs[0]);
        assert_eq!(fx.args[1], defs[1]);
        assert_eq!(el.name, "D0");
        assert_eq!(el.target_reg, "D0");
        assert_eq!(el.symbol, "MOV");
    }

    #[test]
    fn sync_fx_primary_arg_from_name_updates_arg0_and_target_without_touching_symbol() {
        let mut el = LadderElement::new_fx_func(1, FxFuncOp::CmpEq);
        let orig_symbol = el.symbol.clone();
        el.name = "  d25 ".to_string();

        sync_fx_primary_arg_from_name(&mut el);

        let fx = el.fx_func.as_ref().unwrap();
        assert_eq!(fx.args[0], "D25");
        assert_eq!(el.target_reg, "D25");
        assert_eq!(el.symbol, orig_symbol);
    }

    #[test]
    fn infer_suggest_prefix_uses_address_or_element_type() {
        let mut c = LadderElement::new_contact(1, "M12", "FLAG", ContactMode::NormallyOpen);
        assert_eq!(infer_suggest_prefix(&c), "M");
        c.name = "x7".to_string();
        assert_eq!(infer_suggest_prefix(&c), "X");
        c.name.clear();
        assert_eq!(infer_suggest_prefix(&c), "X");

        let mut q = LadderElement::new_coil(2, "", "", CoilMode::Normal);
        assert_eq!(infer_suggest_prefix(&q), "Y");
        q.name = "S0".to_string();
        assert_eq!(infer_suggest_prefix(&q), "S");

        let ton = LadderElement::new_ton(3, "", "", 1000);
        assert_eq!(infer_suggest_prefix(&ton), "T");

        let ctu = LadderElement::new_ctu(4, "", "", 5);
        assert_eq!(infer_suggest_prefix(&ctu), "C");

        let mut fx = LadderElement::new_fx_func(5, FxFuncOp::Mov);
        fx.name.clear();
        assert_eq!(infer_suggest_prefix(&fx), "D");
    }
}
