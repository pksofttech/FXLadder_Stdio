use std::time::{Duration, SystemTime, UNIX_EPOCH};

use egui::{RichText, Window};
use fxladder_core::FxRtcDateTime;

use crate::app::CanvasApp;
use crate::panels::dialog_style::{self, DialogAccent};

/// Read the current PC local date & time as an `FxRtcDateTime` (`D8013..D8019`).
/// Uses `localtime_r` on Unix for exact local timezone, and UTC civil-from-days on non-Unix.
pub fn pc_local_rtc_now() -> FxRtcDateTime {
    #[cfg(unix)]
    {
        #[repr(C)]
        struct CTm {
            tm_sec: i32,
            tm_min: i32,
            tm_hour: i32,
            tm_mday: i32,
            tm_mon: i32,
            tm_year: i32,
            tm_wday: i32,
            tm_yday: i32,
            tm_isdst: i32,
            // Generous padding for platform-specific tm_gmtoff / tm_zone fields.
            _pad: [u8; 64],
        }

        extern "C" {
            fn localtime_r(timep: *const i64, result: *mut CTm) -> *mut CTm;
        }

        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let mut tm = CTm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 1,
            tm_mon: 0,
            tm_year: 126,
            tm_wday: 4,
            tm_yday: 0,
            tm_isdst: 0,
            _pad: [0u8; 64],
        };
        let ptr = unsafe { localtime_r(&secs as *const i64, &mut tm as *mut CTm) };
        if !ptr.is_null() {
            let full_year = (1900 + tm.tm_year).clamp(2000, 2099) as u16;
            let month = (tm.tm_mon + 1).clamp(1, 12) as u16;
            let day = tm.tm_mday.clamp(1, 31) as u16;
            let weekday = tm.tm_wday.clamp(0, 6) as u16;
            return FxRtcDateTime {
                second: tm.tm_sec.clamp(0, 59) as u16,
                minute: tm.tm_min.clamp(0, 59) as u16,
                hour: tm.tm_hour.clamp(0, 23) as u16,
                day,
                month,
                year: full_year.saturating_sub(2000),
                weekday,
            };
        }
    }

    // Fallback (Windows / non-Unix): UTC civil-from-days from SystemTime
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let sod = (secs % 86_400) as u32;
    let hour = (sod / 3600) as u16;
    let minute = ((sod % 3600) / 60) as u16;
    let second = (sod % 60) as u16;

    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let mut y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u16;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u16;
    if m <= 2 {
        y += 1;
    }
    let full_year = y.clamp(2000, 2099) as u16;
    let weekday = FxRtcDateTime::compute_weekday(full_year, m, d);

    FxRtcDateTime {
        second,
        minute,
        hour,
        day: d,
        month: m,
        year: full_year.saturating_sub(2000),
        weekday,
    }
}

pub fn render_plc_rtc_dialog(ctx: &egui::Context, app: &mut CanvasApp) {
    if !app.show_plc_rtc_dialog {
        return;
    }

    // Keep live PC clock ticking while dialog is open
    ctx.request_repaint_after(Duration::from_millis(500));

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.show_plc_rtc_dialog = false;
        return;
    }

    let palette = app.theme.palette();
    let pc_now = pc_local_rtc_now();
    let mut trigger_sync_pc = false;
    let mut trigger_read = false;
    let mut trigger_load_pc = false;
    let mut trigger_write_manual = false;
    let mut close_clicked = false;

    let draft_err = app.plc_rtc_draft.validate().err();
    let can_write_manual = draft_err.is_none();

    let max_w = (ctx.content_rect().width() - 32.0).max(480.0);
    let target_w = 540.0_f32.min(max_w);

    Window::new("PLC Real-Time Clock (RTC) — D8013–D8019")
        .title_bar(false)
        .order(egui::Order::Foreground)
        .frame(dialog_style::dialog_window_frame(palette, DialogAccent::Blue))
        .min_width(target_w)
        .default_width(target_w)
        .max_width(max_w)
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            if dialog_style::draw_dialog_header_closable(
                ui,
                palette,
                DialogAccent::Blue,
                "RTC CLOCK",
                "PLC Real-Time Clock (RTC)",
                Some("Mitsubishi FX1N / FX3U Special Data Registers D8013–D8019"),
            ) {
                close_clicked = true;
            }

            // 1. Live Clock Comparison Card + Sync from PC Quick Action
            dialog_style::dialog_section_card(ui, palette, Some("Clock Comparison"), |ui| {
                egui::Grid::new("fx_rtc_compare_grid")
                    .num_columns(2)
                    .spacing([14.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("PC Local Time")
                                .size(11.5)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(
                            RichText::new(pc_now.format_display())
                                .monospace()
                                .strong()
                                .size(12.5)
                                .color(palette.accent_ok),
                        );
                        ui.end_row();

                        ui.label(
                            RichText::new("PLC RTC (D8013–D8019)")
                                .size(11.5)
                                .color(palette.rung_text_dim),
                        );
                        let plc_text = match app.plc_rtc_last_read {
                            Some(r) => r.format_display(),
                            None => "Not read yet".to_string(),
                        };
                        ui.label(
                            RichText::new(plc_text)
                                .monospace()
                                .strong()
                                .size(12.5)
                                .color(if app.plc_rtc_last_read.is_some() {
                                    palette.text_primary
                                } else {
                                    palette.rung_text_dim
                                }),
                        );
                        ui.end_row();
                    });

                ui.add_space(6.0);
                let sync_btn = dialog_style::primary_button(
                    "Sync from PC & Write to PLC",
                    palette,
                    DialogAccent::Blue,
                    ui.available_width(),
                );

                if ui
                    .add(sync_btn)
                    .on_hover_text(
                        "Copy current PC local time into D8013–D8019 using M8015 handshake and verify readback",
                    )
                    .clicked()
                {
                    trigger_sync_pc = true;
                }
            });

            // 2. Manual Setting Grid (D8013–D8019)
            dialog_style::dialog_section_card(ui, palette, None, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Manual Setting (FX1N / FX3U RTC Registers)")
                            .strong()
                            .size(11.0)
                            .color(palette.accent_heading),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.checkbox(
                            &mut app.plc_rtc_auto_weekday,
                            RichText::new("Auto Day of Week").size(11.0),
                        );
                    });
                });
                ui.add_space(6.0);

                let mut date_changed = false;
                let mut full_year = app.plc_rtc_draft.full_year().clamp(2000, 2099);

                egui::Grid::new("fx_rtc_manual_grid")
                    .num_columns(3)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        // D8018 Year
                        ui.label(
                            RichText::new("D8018")
                                .monospace()
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(RichText::new("Year (2000–2099)").size(11.5));
                        if ui
                            .add(egui::DragValue::new(&mut full_year).range(2000..=2099))
                            .changed()
                        {
                            app.plc_rtc_draft.year = if app.plc_rtc_draft.year >= 2000 {
                                full_year
                            } else {
                                full_year.saturating_sub(2000)
                            };
                            date_changed = true;
                        }
                        ui.end_row();

                        // D8017 Month
                        ui.label(
                            RichText::new("D8017")
                                .monospace()
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(RichText::new("Month (1–12)").size(11.5));
                        if ui
                            .add(egui::DragValue::new(&mut app.plc_rtc_draft.month).range(1..=12))
                            .changed()
                        {
                            date_changed = true;
                        }
                        ui.end_row();

                        // Clamp day to days_in_month whenever year/month changes
                        let max_day = FxRtcDateTime::days_in_month(
                            app.plc_rtc_draft.full_year().clamp(2000, 2099),
                            app.plc_rtc_draft.month.clamp(1, 12),
                        );
                        if app.plc_rtc_draft.day > max_day {
                            app.plc_rtc_draft.day = max_day;
                        }
                        if app.plc_rtc_draft.day < 1 {
                            app.plc_rtc_draft.day = 1;
                        }

                        // D8016 Day
                        ui.label(
                            RichText::new("D8016")
                                .monospace()
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(RichText::new(format!("Day (1–{})", max_day)).size(11.5));
                        if ui
                            .add(
                                egui::DragValue::new(&mut app.plc_rtc_draft.day)
                                    .range(1..=max_day),
                            )
                            .changed()
                        {
                            date_changed = true;
                        }
                        ui.end_row();

                        if date_changed && app.plc_rtc_auto_weekday {
                            app.plc_rtc_draft.weekday = FxRtcDateTime::compute_weekday(
                                app.plc_rtc_draft.full_year().clamp(2000, 2099),
                                app.plc_rtc_draft.month,
                                app.plc_rtc_draft.day,
                            );
                        }

                        // D8019 Day of Week
                        ui.label(
                            RichText::new("D8019")
                                .monospace()
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(RichText::new("Day of Week (0–6)").size(11.5));
                        let weekday_label = format!(
                            "{} = {}",
                            app.plc_rtc_draft.weekday,
                            FxRtcDateTime::weekday_name(app.plc_rtc_draft.weekday)
                        );
                        ui.add_enabled_ui(!app.plc_rtc_auto_weekday, |ui| {
                            egui::ComboBox::from_id_salt("fx_rtc_weekday_combo")
                                .width(110.0)
                                .selected_text(weekday_label)
                                .show_ui(ui, |ui| {
                                    for w in 0u16..=6 {
                                        ui.selectable_value(
                                            &mut app.plc_rtc_draft.weekday,
                                            w,
                                            format!("{} = {}", w, FxRtcDateTime::weekday_name(w)),
                                        );
                                    }
                                });
                        });
                        ui.end_row();

                        // D8015 Hour
                        ui.label(
                            RichText::new("D8015")
                                .monospace()
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(RichText::new("Hour (0–23)").size(11.5));
                        ui.add(egui::DragValue::new(&mut app.plc_rtc_draft.hour).range(0..=23));
                        ui.end_row();

                        // D8014 Minute
                        ui.label(
                            RichText::new("D8014")
                                .monospace()
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(RichText::new("Minute (0–59)").size(11.5));
                        ui.add(
                            egui::DragValue::new(&mut app.plc_rtc_draft.minute).range(0..=59),
                        );
                        ui.end_row();

                        // D8013 Second
                        ui.label(
                            RichText::new("D8013")
                                .monospace()
                                .size(11.0)
                                .color(palette.rung_text_dim),
                        );
                        ui.label(RichText::new("Second (0–59)").size(11.5));
                        ui.add(
                            egui::DragValue::new(&mut app.plc_rtc_draft.second).range(0..=59),
                        );
                        ui.end_row();
                    });
            });

            // 3. Validation / Status Banner
            if let Some(ref err) = draft_err {
                dialog_style::dialog_status_banner(
                    ui,
                    palette,
                    DialogAccent::Red,
                    "Invalid RTC",
                    Some(err),
                );
            }

            if !app.plc_rtc_status.is_empty() {
                let (accent, title) = if app.plc_rtc_is_error {
                    (DialogAccent::Red, "RTC Error")
                } else {
                    (DialogAccent::Green, "RTC Status")
                };
                dialog_style::dialog_status_banner(
                    ui,
                    palette,
                    accent,
                    title,
                    Some(&app.plc_rtc_status),
                );
            }

            // 4. Action Row
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(dialog_style::secondary_button("Read from PLC", palette, 108.0))
                    .on_hover_text("Read D8013–D8019 from FX1N / FX3U PLC")
                    .clicked()
                {
                    trigger_read = true;
                }

                if ui
                    .add(dialog_style::secondary_button("Load PC Time", palette, 102.0))
                    .on_hover_text("Populate manual fields with current PC local time")
                    .clicked()
                {
                    trigger_load_pc = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let write_btn = dialog_style::primary_button(
                        "Write Manual Time to PLC",
                        palette,
                        DialogAccent::Orange,
                        178.0,
                    );

                    if ui
                        .add_enabled(can_write_manual, write_btn)
                        .on_hover_text("Write manual D8013–D8019 values to PLC and verify readback")
                        .clicked()
                    {
                        trigger_write_manual = true;
                    }

                    if ui
                        .add(dialog_style::secondary_button("Close", palette, 72.0))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
        });

    if close_clicked {
        app.show_plc_rtc_dialog = false;
    }

    if trigger_load_pc {
        app.plc_rtc_draft = pc_local_rtc_now();
        app.plc_rtc_is_error = false;
        app.plc_rtc_status = format!(
            "Loaded PC local time into manual fields: {}",
            app.plc_rtc_draft.format_display()
        );
    }

    if trigger_sync_pc {
        let now = pc_local_rtc_now();
        app.plc_rtc_draft = now;
        app.write_plc_rtc_to_plc(now);
    }

    if trigger_read {
        app.read_plc_rtc_from_plc();
    }

    if trigger_write_manual {
        let manual = app.plc_rtc_draft;
        app.write_plc_rtc_to_plc(manual);
    }
}
