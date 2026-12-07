use egui::{Button, RichText, Ui};
use fxladder_core::SchematicStyle;
use crate::app::{CanvasApp, WorkMode};
use crate::canvas::MouseWheelMode;
use crate::panels::dialog_style::DialogAccent;
use crate::theme::AppTheme;

pub fn render(ui: &mut Ui, app: &mut CanvasApp) {
    let palette = app.theme.palette();
    egui::MenuBar::new().ui(ui, |ui| {
        // --- FILE MENU ---
        ui.menu_button("File", |ui| {
            if ui.add(Button::new("New").shortcut_text("Ctrl+N")).clicked() {
                app.request_new_program();
                ui.close();
            }
            if ui
                .add(Button::new("Open...").shortcut_text("Ctrl+O"))
                .clicked()
            {
                app.request_open_program();
                ui.close();
            }
            ui.menu_button("Open Recent", |ui| {
                if app.recent_files.is_empty() {
                    ui.label(RichText::new("(no recent files)").weak().italics());
                } else {
                    let mut chosen: Option<String> = None;
                    for (i, path) in app.recent_files.iter().enumerate() {
                        let name = std::path::Path::new(path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(path);
                        if ui
                            .button(format!("{}. {}", i + 1, name))
                            .on_hover_text(path.as_str())
                            .clicked()
                        {
                            chosen = Some(path.clone());
                        }
                    }
                    ui.separator();
                    if ui.button("Clear Recent Files").clicked() {
                        app.clear_recent_files();
                        ui.close();
                    }
                    if let Some(path) = chosen {
                        app.request_open_recent(path);
                        ui.close();
                    }
                }
            });
            ui.menu_button("Load Example (.il)", |ui| {
                for &(label, path_str) in FX3U_EXAMPLES {
                    if ui.button(label).clicked() {
                        app.request_load_example(path_str.to_string());
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.add(Button::new("Save").shortcut_text("Ctrl+S")).clicked() {
                app.save_or_save_as();
                ui.close();
            }
            if ui.button("Save As (.il)...").clicked() {
                app.save_program_dialog();
                ui.close();
            }
            if ui.button("Save As (.json)...").clicked() {
                app.save_as_json_dialog();
                ui.close();
            }
            ui.separator();
            if ui.button("Import IL (.il)...").clicked() {
                app.request_import_il();
                ui.close();
            }
            if ui.button("Import GX Works2 (.gxw)...").clicked() {
                app.request_import_gxw();
                ui.close();
            }
            if ui.button("Export IL (.il)...").clicked() {
                app.export_il_dialog();
                ui.close();
            }
            if ui.button("Export Schematic (.svg)...").clicked() {
                app.export_svg_dialog();
                ui.close();
            }
            if ui.button("Export Project Report (HTML/PDF)...").clicked() {
                app.export_project_report_dialog();
                ui.close();
            }
            ui.separator();
            if ui.button("Settings...").clicked() {
                app.settings_tab = 0;
                app.show_settings = true;
                ui.close();
            }
            ui.separator();
            if ui.button("Exit").clicked() {
                app.request_exit(ui.ctx());
                ui.close();
            }
        });

        // --- EDIT MENU ---
        ui.menu_button("Edit", |ui| {
            let is_edit_mode = app.work_mode == WorkMode::Edit;
            if !is_edit_mode {
                if ui
                    .button(RichText::new("Switch to Edit Mode").strong())
                    .clicked()
                {
                    app.set_work_mode(WorkMode::Edit);
                    ui.close();
                }
                ui.separator();
            }
            if ui
                .add_enabled(
                    is_edit_mode && app.doc.can_undo(),
                    Button::new("Undo").shortcut_text("Ctrl+Z"),
                )
                .clicked()
            {
                app.doc.undo();
                ui.close();
            }
            if ui
                .add_enabled(
                    is_edit_mode && app.doc.can_redo(),
                    Button::new("Redo").shortcut_text("Ctrl+Y"),
                )
                .clicked()
            {
                app.doc.redo();
                ui.close();
            }
            ui.separator();
            let has_sel = !app.doc.selected_ids().is_empty();
            if ui
                .add_enabled(
                    is_edit_mode && has_sel,
                    Button::new("Cut").shortcut_text("Ctrl+X"),
                )
                .clicked()
            {
                app.cut_selected_elements(ui.ctx());
                ui.close();
            }
            if ui
                .add_enabled(has_sel, Button::new("Copy").shortcut_text("Ctrl+C"))
                .clicked()
            {
                app.copy_selected_elements(ui.ctx());
                ui.close();
            }
            if ui
                .add_enabled(
                    is_edit_mode && !app.clipboard.is_empty(),
                    Button::new("Paste").shortcut_text("Ctrl+V"),
                )
                .clicked()
            {
                app.paste_clipboard_elements(None);
                ui.close();
            }
            ui.separator();
            if ui
                .add(Button::new("Find / Replace...").shortcut_text("Ctrl+F"))
                .clicked()
            {
                app.open_find();
                ui.close();
            }
            if ui.button("Global Symbol & I/O Table...").clicked() {
                app.show_symbol_table = true;
                ui.close();
            }
            ui.separator();
            let has_rung_sel = app.doc.selected_rung_idx.is_some();
            let can_delete_rung = is_edit_mode && has_rung_sel && app.doc.program.rungs.len() > 1;
            if ui
                .add_enabled(is_edit_mode, Button::new("+ New Network"))
                .clicked()
            {
                app.doc.add_rung();
                ui.close();
            }
            if ui
                .add_enabled(has_rung_sel, Button::new("Copy Network"))
                .clicked()
            {
                app.copy_selected_network();
                ui.close();
            }
            if ui
                .add_enabled(
                    is_edit_mode && app.copied_rung.is_some(),
                    Button::new("Paste Network Below"),
                )
                .clicked()
            {
                app.paste_network_below();
                ui.close();
            }
            ui.separator();
            if ui
                .add_enabled(
                    is_edit_mode && has_sel,
                    Button::new("Delete Element").shortcut_text("Del"),
                )
                .clicked()
            {
                app.doc.delete_selected_element();
                ui.close();
            }
            if ui
                .add_enabled(can_delete_rung, Button::new("Delete Network"))
                .clicked()
            {
                if let Some(idx) = app.doc.selected_rung_idx {
                    app.doc.delete_rung(idx);
                }
                ui.close();
            }
        });

        // --- VIEW MENU ---
        ui.menu_button("View", |ui| {
            ui.menu_button("Theme", |ui| {
                for t in AppTheme::ALL {
                    if ui.selectable_label(app.theme == t, t.label()).clicked() {
                        app.set_theme(t);
                        ui.close();
                    }
                }
            });
            ui.menu_button("Schematic Style", |ui| {
                for st in SchematicStyle::ALL {
                    let is_cur = app.doc.schematic_style == st;
                    if ui
                        .selectable_label(is_cur, st.label())
                        .on_hover_text(st.description())
                        .clicked()
                    {
                        app.doc.set_schematic_style(st);
                        app.save_settings();
                        ui.close();
                    }
                }
            });
            ui.menu_button("Window Size", |ui| {
                let current_size_label = match (app.window_width, app.window_height) {
                    (Some(w), Some(h)) => format!("Current: {:.0} × {:.0}", w, h),
                    _ => "Current: 1280 × 720".to_string(),
                };
                ui.label(RichText::new(current_size_label).weak());
                ui.separator();

                if ui.button("1280 × 720 (Standard HD)").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 720.0)));
                    app.window_width = Some(1280.0);
                    app.window_height = Some(720.0);
                    app.window_maximized = false;
                    app.save_settings();
                    ui.close();
                }
                if ui.button("1440 × 900 (WXGA+)").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1440.0, 900.0)));
                    app.window_width = Some(1440.0);
                    app.window_height = Some(900.0);
                    app.window_maximized = false;
                    app.save_settings();
                    ui.close();
                }
                if ui.button("1600 × 900 (HD+)").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 900.0)));
                    app.window_width = Some(1600.0);
                    app.window_height = Some(900.0);
                    app.window_maximized = false;
                    app.save_settings();
                    ui.close();
                }
                if ui.button("1920 × 1080 (Full HD)").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1920.0, 1080.0)));
                    app.window_width = Some(1920.0);
                    app.window_height = Some(1080.0);
                    app.window_maximized = false;
                    app.save_settings();
                    ui.close();
                }
                ui.separator();
                let max_text = if app.window_maximized {
                    "Restore Window Size"
                } else {
                    "Maximize Window"
                };
                if ui.button(max_text).clicked() {
                    let new_max = !app.window_maximized;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(new_max));
                    app.window_maximized = new_max;
                    app.save_settings();
                    ui.close();
                }
            });
            ui.separator();
            if ui
                .add(
                    Button::new("Left Panel — Tools")
                        .selected(app.show_left_panel)
                        .shortcut_text("Ctrl+B"),
                )
                .clicked()
            {
                app.toggle_left_panel();
                ui.close();
            }
            if ui
                .add(
                    Button::new("Right Panel — Inspector")
                        .selected(app.show_right_panel)
                        .shortcut_text("Ctrl+Shift+B"),
                )
                .clicked()
            {
                app.toggle_right_panel();
                ui.close();
            }
            if app.show_left_panel || app.show_right_panel {
                if ui.button("Focus Canvas (Hide Side Panels)").clicked() {
                    app.show_left_panel = false;
                    app.show_right_panel = false;
                    app.save_settings();
                    ui.close();
                }
            } else if ui.button("Show Both Side Panels").clicked() {
                app.show_left_panel = true;
                app.show_right_panel = true;
                app.save_settings();
                ui.close();
            }
            ui.menu_button("Mouse Wheel Mode", |ui| {
                for m in MouseWheelMode::ALL {
                    if ui
                        .selectable_label(app.mouse_wheel_mode == m, m.label())
                        .clicked()
                    {
                        app.set_mouse_wheel_mode(m);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if ui.button("Fit Width (L1–L2)").clicked() {
                let sz = app.canvas.last_viewport_size;
                app.canvas.fit_width_to_viewport(&app.doc, sz);
                ui.close();
            }
            if ui.button("Fit All Networks").clicked() {
                let sz = app.canvas.last_viewport_size;
                app.canvas.fit_to_viewport(&app.doc, sz);
                ui.close();
            }
            if ui.button("Reset Zoom & Pan").clicked() {
                app.canvas.reset_view();
                ui.close();
            }
            ui.separator();
            if ui.button("Device Memory Batch Monitor...").clicked() {
                app.show_device_monitor = true;
                ui.close();
            }
        });

        // --- PLC MENU ---
        ui.menu_button("PLC", |ui| {
            if ui.button("Connection Setup...").clicked() {
                app.open_plc_connection_dialog();
                ui.close();
            }
            let conn_toggle_lbl = if app.plc_conn.is_connected()
                || app.plc_conn.state().is_connecting_or_reconnecting()
            {
                "Disconnect PLC"
            } else {
                "Connect PLC"
            };
            if ui.button(conn_toggle_lbl).clicked() {
                app.toggle_plc_connection();
                ui.close();
            }
            ui.separator();
            if ui
                .add(Button::new("Edit Mode").selected(app.work_mode == WorkMode::Edit))
                .clicked()
            {
                app.set_work_mode(WorkMode::Edit);
                ui.close();
            }
            if ui
                .add(Button::new("Simulator Mode").selected(app.work_mode == WorkMode::Simulator))
                .clicked()
            {
                app.set_work_mode(WorkMode::Simulator);
                ui.close();
            }
            if ui
                .add(
                    Button::new("Online PLC Debug")
                        .selected(app.work_mode == WorkMode::OnlineDebug)
                        .shortcut_text("F7"),
                )
                .clicked()
            {
                app.request_work_mode(WorkMode::OnlineDebug);
                ui.close();
            }
            ui.separator();
            let is_hw = app.work_mode == WorkMode::OnlineDebug;
            let is_running = if is_hw {
                app.online_mode && app.plc_remote_running
            } else {
                app.doc.simulator.is_running()
            };
            let run_label = if is_hw {
                if is_running {
                    "Stop Hardware PLC"
                } else {
                    "Run Hardware PLC"
                }
            } else if is_running {
                "Pause Simulation"
            } else {
                "Run Simulation"
            };
            if ui
                .add(Button::new(run_label).shortcut_text("F5"))
                .clicked()
            {
                app.toggle_run_mode();
                ui.close();
            }
            if ui
                .add(Button::new("Single Scan Step").shortcut_text("F6"))
                .clicked()
            {
                app.single_step_mode();
                ui.close();
            }
            if ui
                .add(Button::new("Reset / Halt").shortcut_text("Shift+F5"))
                .clicked()
            {
                app.reset_run_mode();
                ui.close();
            }
            if ui
                .add_enabled(!is_hw, Button::new("Cold Reset (Clear Retentive Memory)"))
                .on_hover_text("Clear both volatile and RETAIN memory (M64..M95, D96..D127) in the Simulator")
                .clicked()
            {
                app.cold_reset_simulation();
                ui.close();
            }
            ui.separator();
            if ui.button("Update to PLC...").clicked() {
                app.show_update_plc = true;
                ui.close();
            }
            if ui.button("Read from PLC...").clicked() {
                app.request_upload_from_plc();
                ui.close();
            }
            if ui.button("Verify / Compare with PLC...").clicked() {
                app.show_plc_verify = true;
                ui.close();
            }
            if ui.button("PLC Parameter (0x8000)...").clicked() {
                app.open_plc_parameter_dialog();
                ui.close();
            }
            if ui.button("PLC Clock / RTC (D8013–D8019)...").clicked() {
                app.open_plc_rtc_dialog();
                ui.close();
            }
            if ui.button("PLC Diagnostics (D8004 / D8060–D8067)...").clicked() {
                app.open_plc_diagnostics_dialog();
                ui.close();
            }
            if ui.button("Device Memory Batch Monitor...").clicked() {
                app.show_device_monitor = true;
                ui.close();
            }
            if ui.button("Timing Chart / Waveform Monitor...").clicked() {
                app.timing_chart.open = true;
                ui.close();
            }
            if ui.button("PKS Factory Simulator (Modbus TCP)...").clicked() {
                app.show_factory_io_dialog = true;
                ui.close();
            }
            if ui.button("Preview / Export IL Code...").clicked() {
                app.show_code_export = true;
                ui.close();
            }
        });

        // --- HELP MENU ---
        ui.menu_button("Help", |ui| {
            if ui.button("Check for Updates...").clicked() {
                app.updater.show_window = true;
                if matches!(app.updater.status, crate::updater::UpdateStatus::Idle) {
                    app.updater.check_for_updates(ui.ctx().clone());
                }
                ui.close();
            }
            ui.separator();
            if ui.button("About FXLadder Studio").clicked() {
                app.show_about = true;
                ui.close();
            }
        });

        // --- RIGHT-ALIGNED UPDATE BADGE ---
        if let Some(new_ver) = app.updater.has_pending_update().map(|s| s.to_string()) {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let badge_btn = egui::Button::new(
                    RichText::new(format!("Update v{} Available", new_ver))
                        .size(11.0)
                        .strong()
                        .color(egui::Color32::WHITE),
                )
                .fill(DialogAccent::Green.button_fill(palette))
                .stroke(egui::Stroke::new(1.0, palette.accent_ok))
                .corner_radius(egui::CornerRadius::same(4));

                if ui
                    .add(badge_btn)
                    .on_hover_text("Click to open Software Update & Release Manager")
                    .clicked()
                {
                    app.updater.show_window = true;
                }
            });
        }
    });
}

/// Curated Mitsubishi PLC FX1N / FX3U example programs shown in `File -> Load Example (.il)`.
/// Every entry is verified by unit tests to parse and compile cleanly with `compile_ladder_to_fx`.
pub const FX3U_EXAMPLES: &[(&str, &str)] = &[
    ("01 - Motor Start/Stop (Latching)", "example/01_motor_start_stop.il"),
    ("02 - Star-Delta Starter (Timer)", "example/02_star_delta_timer.il"),
    ("03 - Traffic Light Controller", "example/03_traffic_light.il"),
    ("04 - Conveyor Counter & Batch Pack", "example/04_counter_batch_pack.il"),
    ("05 - Automatic Sliding Door", "example/05_auto_door_control.il"),
    ("08 - FX3U Demo LED Blink (Y0 / Y1)", "example/08_fx3u_demo_led_blink.il"),
    ("09 - FX3U Modbus RTU & RS-485 (ADPRW / RS)", "example/09_fx3u_modbus_rs485.il"),
    ("10 - FX3U Automatic I/O Test (X0–X3 / Y0–Y3)", "example/10_auto_io_test.il"),
    ("11 - Drum Rhythm Sequencer Demo", "example/11_drum_rhythm_demo.il"),
    ("12 - Pico-PLC Modbus RTU Slave (9600 8N1, ID=1)", "example/12_pico_modbus_rtu_slave.il"),
    ("13 - Pico-PLC Modbus RTU Master (FROM / TO)", "example/13_pico_modbus_rtu_master.il"),
    ("14 - FX1N RS-485 Serial Send/Recv (RS FNC 80)", "example/14_fx1n_rs485_rs.il"),
    ("15 - FX1N Running Light Chaser (Y0–Y17)", "example/15_fx1n_running_light_y0_y17.il"),
    ("17 - Modbus TCP: Conveyor A to B (X0/X1 -> Y0)", "example/17_factory_io_from_a_to_b.il"),
];

#[cfg(test)]
mod tests {
    use super::FX3U_EXAMPLES;

    #[test]
    fn all_fx3u_menu_examples_parse_and_compile_to_fx() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();

        for &(label, rel_path) in FX3U_EXAMPLES {
            let full_path = workspace_root.join(rel_path);
            let content = std::fs::read_to_string(&full_path)
                .unwrap_or_else(|e| panic!("Failed to read {} ({}): {}", label, full_path.display(), e));
            let prog = fxladder_core::IlParser::parse(&content)
                .unwrap_or_else(|e| panic!("Failed to parse {} ({}): {}", label, rel_path, e));
            assert!(
                prog.hardware == fxladder_core::FX1N_HARDWARE_NAME
                    || prog.hardware == fxladder_core::FX3U_HARDWARE_NAME,
                "Unexpected target hardware '{}' for {} ({})",
                prog.hardware,
                label,
                rel_path
            );
            let val_report = fxladder_core::validate_program(&prog);
            assert!(
                val_report.can_compile(),
                "Validation failed for {} ({}): {:?}",
                label,
                rel_path,
                val_report.issues
            );
            let compiled = fxladder_core::compile_ladder_to_fx(&prog)
                .unwrap_or_else(|e| panic!("Failed to compile {} ({}) to FX3U: {}", label, rel_path, e));
            assert!(
                !compiled.bytes.is_empty(),
                "Compiled FX3U bytes for {} should not be empty",
                label
            );
        }
    }
}
