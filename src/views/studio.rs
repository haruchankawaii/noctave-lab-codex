//! Studio navigation is view state only. Transport and device commands still use UiAction.
use crate::phosphor::regular as icon;
use crate::theme::{self, colors};
use crate::ui::{AssistantModal, AudioView, BottomTab, DawUi, UiAction, WorkspaceTab};
use eframe::egui::{self, Align2, Sense, Stroke};

fn rail_button(
    ui: &mut egui::Ui,
    glyph: &str,
    label: &str,
    active: bool,
    h: f32,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::click());
    let p = ui.painter();
    if active || r.hovered() || r.has_focus() {
        p.rect_filled(
            rect,
            5,
            if active {
                colors().soft
            } else {
                colors().raised
            },
        );
    }
    if active {
        let start = rect.center().y - h * 0.23;
        p.vline(
            rect.left(),
            start..=start + h * 0.46,
            Stroke::new(2.0_f32, colors().accent),
        );
    }
    let fg = if active {
        colors().accent
    } else if r.hovered() {
        colors().text
    } else {
        colors().secondary
    };
    let caption = h >= 40.0;
    p.text(
        rect.center() - egui::vec2(0., if caption { 8. } else { 0. }),
        Align2::CENTER_CENTER,
        glyph,
        theme::font_regular(18.),
        fg,
    );
    if caption {
        p.text(
            rect.center() + egui::vec2(0., 10.),
            Align2::CENTER_CENTER,
            label,
            theme::font_semibold(10.5),
            fg,
        );
    }
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label)
    });
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub(super) fn show(s: &mut DawUi, ctx: &egui::Context, a: &AudioView, actions: &mut Vec<UiAction>) {
    let frame = egui::Frame::NONE
        .fill(colors().side)
        .stroke(Stroke::new(1.0_f32, colors().line));
    egui::TopBottomPanel::bottom("studio_status")
        .show_separator_line(false)
        .exact_height(27.)
        .frame(frame.inner_margin(egui::Margin::symmetric(12, 0)))
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let current = if super::library::expanded(ctx) {
                    "Library"
                } else {
                    match s.workspace {
                        WorkspaceTab::Arrange => "Arrange",
                        WorkspaceTab::Ideas => "Ideas",
                        WorkspaceTab::Mixing => "Mixing",
                    }
                };
                ui.label(theme::text_semibold(current, 11., colors().secondary));
                ui.separator();
                ui.label(theme::text_regular(
                    format!(
                        "{} {}",
                        s.project.tracks.len(),
                        if s.project.tracks.len() == 1 {
                            "track"
                        } else {
                            "tracks"
                        }
                    ),
                    11.,
                    colors().muted,
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cpu = a
                        .performance
                        .cpu_percent
                        .map_or("—".into(), |c| format!("{c:.0}%"));
                    let ram = a
                        .performance
                        .ram_bytes
                        .map_or("—".into(), |b| format!("{} MB", b / 1048576));
                    if ui
                        .add(
                            egui::Button::new(theme::text_mono(
                                format!("CPU {cpu}    RAM {ram}"),
                                10.5,
                                colors().secondary,
                            ))
                            .frame(false),
                        )
                        .on_hover_text("Cache Manager")
                        .clicked()
                    {
                        s.open_cache();
                    }
                    if ui.available_width() > 185. {
                        let format = if a.sample_rate == 0 || a.actual_buffer_size == 0 {
                            "Audio offline".to_owned()
                        } else {
                            format!("{} Hz    {} samples", a.sample_rate, a.actual_buffer_size)
                        };
                        ui.label(theme::text_mono(format, 10.5, colors().muted));
                    }
                });
            });
        });
    let compact = ctx.available_rect().width() < 1170. || ctx.available_rect().height() < 570.;
    let library = super::library::expanded(ctx);
    let width = if compact { 46. } else { 70. };
    egui::SidePanel::left("studio_rail")
        .show_separator_line(false)
        .resizable(false)
        .exact_width(width)
        .frame(frame.inner_margin(egui::Margin::symmetric(5, 7)))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            let h = ((ui.available_height() - 58.) / 12.)
                .clamp(26., 53.)
                .min(if compact { 36. } else { 53. });
            for (tab, glyph, label) in [
                (WorkspaceTab::Arrange, icon::ROWS, "Arrange"),
                (WorkspaceTab::Ideas, icon::LIGHTBULB, "Ideas"),
                (WorkspaceTab::Mixing, icon::FADERS, "Mix"),
            ] {
                if rail_button(ui, glyph, label, !library && s.workspace == tab, h).clicked() {
                    // Mix has its own full-height layout. Restore the previous
                    // workspace panels on return, including the user's closed panels.
                    let layout_key = egui::Id::new("pre_mix_panels");
                    if tab == WorkspaceTab::Mixing && s.workspace != tab {
                        ctx.data_mut(|d| {
                            d.insert_temp(
                                layout_key,
                                (s.show_library, s.show_bottom_dock, s.show_inspector),
                            )
                        });
                        s.show_library = false;
                        s.show_bottom_dock = false;
                        s.show_inspector = false;
                    } else if tab != WorkspaceTab::Mixing
                        && s.workspace == WorkspaceTab::Mixing
                        && let Some((library, dock, inspector)) =
                            ctx.data_mut(|d| d.remove_temp::<(bool, bool, bool)>(layout_key))
                    {
                        s.show_library = library;
                        s.show_bottom_dock = dock;
                        s.show_inspector = inspector;
                    }
                    s.workspace = tab;
                    super::library::set_expanded(ctx, false);
                }
            }
            ui.separator();
            if rail_button(ui, icon::BOOKS, "Library", library, h).clicked() {
                super::library::set_expanded(ctx, !library);
            }
            for (tab, glyph, name) in [
                (BottomTab::Clip, icon::PIANO_KEYS, "Edit"),
                (BottomTab::Instrumen, icon::WAVEFORM, "Devices"),
            ] {
                if rail_button(ui, glyph, name, false, h).clicked() {
                    super::library::set_expanded(ctx, false);
                    s.show_bottom_dock = true;
                    s.bottom_tab = tab;
                }
            }
            ui.separator();
            let create = rail_button(
                ui,
                icon::MAGIC_WAND,
                "Create",
                s.show_bottom_dock
                    && matches!(
                        s.bottom_tab,
                        BottomTab::Harmony | BottomTab::Bass | BottomTab::Song | BottomTab::Rhythm
                    ),
                h,
            );
            egui::Popup::menu(&create).show(|ui| {
                if ui.button("Harmony").clicked() {
                    super::library::set_expanded(ctx, false);
                    s.open_harmony();
                    ui.close()
                }
                if ui.button("Bass").clicked() {
                    super::library::set_expanded(ctx, false);
                    s.open_bass();
                    ui.close()
                }
                if ui.button("Rhythm").clicked() {
                    super::library::set_expanded(ctx, false);
                    s.open_rhythm();
                    ui.close()
                }
                if ui.button("Song").clicked() {
                    super::library::set_expanded(ctx, false);
                    s.open_song();
                    ui.close()
                }
                if ui.button("Chord Map").clicked() {
                    s.chord_map.open = true;
                    ui.close()
                }
            });
            let assist = rail_button(
                ui,
                icon::SPARKLE,
                "Assist",
                s.assistant_modal != AssistantModal::None,
                h,
            );
            egui::Popup::menu(&assist).show(|ui| {
                for (label, mode) in [
                    ("Mix Assistant", AssistantModal::Mix),
                    ("Auto-Mix", AssistantModal::AutoMix),
                    ("Master Assistant", AssistantModal::Master),
                ] {
                    if ui.button(label).clicked() {
                        s.assistant_modal = mode;
                        ui.close();
                    }
                }
            });
            let tools = rail_button(
                ui,
                icon::WRENCH,
                "Tools",
                s.tuner_open || s.transcription_dialog.open || s.separation_dialog.open,
                h,
            );
            egui::Popup::menu(&tools).show(|ui| {
                super::preferences::menu(ui, s);
                ui.separator();
                super::top_bar::audio_tools(s, ui, a, actions)
            });
            let rec = rail_button(ui, icon::MICROPHONE, "Record", a.recording, h);
            egui::Popup::menu(&rec).show(|ui| {
                if ui
                    .button(if a.recording {
                        "Stop recording"
                    } else {
                        "Record on selected / armed track"
                    })
                    .clicked()
                {
                    super::top_bar::record(s, a, actions);
                    ui.close()
                }
                if ui.button("Audio & MIDI settings").clicked() {
                    s.audio_settings_open = true;
                    s.sync_audio_draft(a);
                    ui.close()
                }
            });
            ui.add_space((ui.available_height() - 2. * h - 4.).max(0.));
            if rail_button(
                ui,
                if theme::is_light() {
                    icon::MOON
                } else {
                    icon::SUN
                },
                if theme::is_light() { "Dark" } else { "Light" },
                false,
                h,
            )
            .clicked()
            {
                theme::toggle_theme(ctx);
            }
            if rail_button(ui, icon::GEAR, "Settings", s.audio_settings_open, h).clicked() {
                s.audio_settings_open = true;
                s.sync_audio_draft(a);
            }
        });
}
