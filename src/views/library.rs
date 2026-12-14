use crate::drums::DrumPreset;
use crate::effects::EffectKind;
use crate::model::{PluginRef, TrackKind};
use crate::phosphor::regular as icons;
use crate::synth::{SynthPreset, SynthSettings};
use crate::theme::{self, colors};
use crate::ui::{AudioView, DawUi, LibraryFilter, UiAction};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

pub(super) fn set_expanded(ctx: &egui::Context, expanded: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("studio_library_expanded"), expanded));
}

pub(super) fn expanded(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::new("studio_library_expanded")).unwrap_or(false))
}

pub(super) fn preferred_width(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::new("library_panel_width")))
        .unwrap_or(252.0).clamp(150.0, 420.0)
}

pub fn show(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    panel_w: f32,
) {
    let width_id = egui::Id::new("library_panel_width");

    let panel_resp = egui::SidePanel::left("library_panel").show_separator_line(false)
        .exact_width(panel_w)
        .resizable(false)
        .frame(
            egui::Frame::NONE
                .fill(colors().side)
                .stroke(Stroke::new(1.0_f32, colors().line))
                .inner_margin(Margin::symmetric(12, 12)),
        )
        .show(ctx, |ui| {
            let inner_w = (panel_w - 24.0).max(120.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);

            // Header: Title + Scan VST3 + Add Folder + Collapse
            ui.horizontal(|ui| {
                ui.label(theme::text_bold("Library", 14.5, colors().text));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if tiny_header_icon(ui, icons::SIDEBAR, "Collapse Library panel").clicked() {
                        ui_state.show_library = false;
                        set_expanded(ctx, false);
                    }
                    if inner_w > 200.0 && tiny_header_icon(ui, icons::ARROWS_OUT, "Toggle wide browser").clicked() {
                        set_expanded(ctx, !expanded(ctx));
                    }
                    if tiny_header_icon(ui, icons::FOLDER_OPEN, "Add VST3 folder & scan").clicked() {
                        actions.push(UiAction::ScanPluginFolder);
                    }
                    if tiny_header_icon(ui, icons::ARROW_CLOCKWISE, "Rescan VST3 plugins").clicked() {
                        actions.push(UiAction::ScanPlugins);
                    }
                });
            });

            ui.add_space(10.0);

            // Search box (32px)
            let search_w = ui.available_width();
            let (search_rect, _) =
                ui.allocate_exact_size(Vec2::new(search_w, 32.0), Sense::hover());
            ui.painter()
                .rect_filled(search_rect, CornerRadius::same(5), colors().panel);
            ui.painter().rect_stroke(
                search_rect,
                CornerRadius::same(5),
                Stroke::new(1.0_f32, colors().edge),
                StrokeKind::Inside,
            );
            ui.painter().text(
                Pos2::new(search_rect.left() + 14.0, search_rect.center().y),
                Align2::CENTER_CENTER,
                icons::MAGNIFYING_GLASS,
                theme::font_regular(13.0),
                colors().faint,
            );
            let inner = Rect::from_min_max(
                Pos2::new(search_rect.left() + 26.0, search_rect.top() + 3.0),
                Pos2::new(search_rect.right() - 24.0, search_rect.bottom() - 3.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut ui_state.library_search)
                        .frame(false)
                        .hint_text(
                            egui::RichText::new("Search...")
                                .font(theme::font_regular(11.5))
                                .color(colors().muted),
                        )
                        .font(theme::font_regular(12.0))
                        .desired_width(inner.width()),
                );
            });
            if !ui_state.library_search.is_empty() {
                let clr_rect = Rect::from_min_size(
                    Pos2::new(search_rect.right() - 22.0, search_rect.top() + 5.0),
                    Vec2::splat(22.0),
                );
                let clr = ui
                    .interact(clr_rect, ui.id().with("lib_clr"), Sense::click())
                    .on_hover_text("Clear search");
                ui.painter().text(
                    clr_rect.center(),
                    Align2::CENTER_CENTER,
                    icons::X,
                    theme::font_regular(11.0),
                    colors().muted,
                );
                if clr.clicked() {
                    ui_state.library_search.clear();
                }
            }

            ui.add_space(9.0);

            // Filter pills: All | Instruments | Effects | Media
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 4.0);
                for (filter, label) in [
                    (LibraryFilter::Semua, "All"),
                    (LibraryFilter::Instrumen, "Instruments"),
                    (LibraryFilter::Efek, "Effects"),
                    (LibraryFilter::Media, "Media"),
                ] {
                    if filter_pill(ui, label, ui_state.library_filter == filter).clicked() {
                        ui_state.library_filter = filter;
                    }
                }
            });

            ui.add_space(10.0);

            // Reserve space for the track and import menu
            let bottom_reserve = 52.0;
            let list_height = (ui.available_height() - bottom_reserve).max(120.0);
            let query = ui_state.library_search.trim().to_ascii_lowercase();
            let active_node = super::active_mixer_node(ui_state);
            let selected_midi_track = ui_state.selected_track.filter(|id| {
                ui_state
                    .project
                    .find_track(*id)
                    .is_some_and(|t| t.kind == TrackKind::Midi)
            });

            egui::ScrollArea::vertical()
                .id_salt("library_items_scroll")
                .max_height(list_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;

                    let show_inst = matches!(
                        ui_state.library_filter,
                        LibraryFilter::Semua | LibraryFilter::Instrumen
                    );
                    let show_fx = matches!(
                        ui_state.library_filter,
                        LibraryFilter::Semua | LibraryFilter::Efek
                    );
                    let show_media = matches!(
                        ui_state.library_filter,
                        LibraryFilter::Semua | LibraryFilter::Media
                    );

                    // ── Built-in & VST3 Instruments ──
                    if show_inst {
                        let synth_matches = query.is_empty()
                            || "noctave synth built-in synthesizer keys pad lead bass"
                                .contains(&query);
                        if synth_matches {
                            let r = draw_library_row(
                                ui,
                                "Noctave Synth",
                                "Built-in · Synthesizer",
                                icons::PIANO_KEYS,
                            );
                            if r.drag_started() {
                                super::set_library_drag(
                                    ui.ctx(),
                                    super::LibraryDragPayload::NativeSynth,
                                );
                            }
                            if r.clicked() {
                                actions.push(UiAction::LoadNativeSynth {
                                    track: selected_midi_track,
                                    settings: SynthSettings::default(),
                                });
                            }
                            r.context_menu(|ui| {
                                if let Some(tid) = selected_midi_track
                                    && ui.button("Load on Selected Track").clicked() {
                                        actions.push(UiAction::LoadNativeSynth {
                                            track: Some(tid),
                                            settings: SynthSettings::default(),
                                        });
                                        ui.close();
                                    }
                                if ui.button("Create New Synth Track").clicked() {
                                    actions.push(UiAction::LoadNativeSynth {
                                        track: None,
                                        settings: SynthSettings::default(),
                                    });
                                    ui.close();
                                }
                                ui.separator();
                                ui.label(theme::text_semibold("Load Preset", 10.5, colors().muted));
                                for preset in SynthPreset::ALL {
                                    if ui.button(preset.name()).clicked() {
                                        actions.push(UiAction::LoadNativeSynth {
                                            track: selected_midi_track,
                                            settings: preset.settings(),
                                        });
                                        ui.close();
                                    }
                                }
                            });
                        }

                        let drums_matches = query.is_empty()
                            || "noctave drums built-in percussion kit"
                                .contains(&query);
                        if drums_matches {
                            let r = draw_library_row(
                                ui,
                                "Noctave Drums",
                                "Built-in · Drum Kit",
                                icons::METRONOME,
                            );
                            if r.drag_started() {
                                super::set_library_drag(
                                    ui.ctx(),
                                    super::LibraryDragPayload::NativeDrums,
                                );
                            }
                            if r.clicked() {
                                actions.push(UiAction::LoadNativeDrums {
                                    track: selected_midi_track,
                                    settings: Box::new(DrumPreset::NaturalStudio.settings()),
                                });
                            }
                            r.context_menu(|ui| {
                                if let Some(tid) = selected_midi_track
                                    && ui.button("Load on Selected Track").clicked() {
                                        actions.push(UiAction::LoadNativeDrums {
                                            track: Some(tid),
                                            settings: Box::new(DrumPreset::NaturalStudio.settings()),
                                        });
                                        ui.close();
                                    }
                                if ui.button("Create New Drum Track").clicked() {
                                    actions.push(UiAction::LoadNativeDrums {
                                        track: None,
                                        settings: Box::new(DrumPreset::NaturalStudio.settings()),
                                    });
                                    ui.close();
                                }
                                ui.separator();
                                ui.label(theme::text_semibold("Kit Presets", 10.5, colors().muted));
                                for preset in DrumPreset::ALL {
                                    if ui.button(preset.name()).clicked() {
                                        actions.push(UiAction::LoadNativeDrums {
                                            track: selected_midi_track,
                                            settings: Box::new(preset.settings()),
                                        });
                                        ui.close();
                                    }
                                }
                            });
                        }

                        // Scanned VST3 Instruments
                        let vst_insts: Vec<_> = audio
                            .plugins
                            .iter()
                            .filter(|p| !p.is_effect)
                            .filter(|p| {
                                query.is_empty()
                                    || p.name.to_ascii_lowercase().contains(&query)
                                    || p.vendor.to_ascii_lowercase().contains(&query)
                            })
                            .collect();

                        for p in &vst_insts {
                            let sub = if p.vendor.trim().is_empty() {
                                "VST3 · Instrument".to_string()
                            } else {
                                format!("{} · VST3", p.vendor)
                            };
                            let r = draw_library_row(
                                ui,
                                &p.name,
                                &sub,
                                icons::PLUG,
                            );
                            let pref = PluginRef {
                                path: p.path.clone(),
                                class_id: p.class_id.clone(),
                                name: p.name.clone(),
                                state: Vec::new(),
                                parameters: Default::default(),
                            };
                            if r.drag_started() {
                                super::set_library_drag(
                                    ui.ctx(),
                                    super::LibraryDragPayload::VstInstrument(pref.clone()),
                                );
                            }
                            if r.clicked() {
                                if let Some(tid) = selected_midi_track {
                                    actions.push(UiAction::LoadPlugin {
                                        track: tid,
                                        plugin: pref.clone(),
                                    });
                                } else {
                                    actions.push(UiAction::AddInstrumentTrack {
                                        plugin: pref.clone(),
                                    });
                                }
                            }
                            r.context_menu(|ui| {
                                if let Some(tid) = selected_midi_track
                                    && ui.button("Load on Selected Track").clicked() {
                                        actions.push(UiAction::LoadPlugin {
                                            track: tid,
                                            plugin: pref.clone(),
                                        });
                                        ui.close();
                                    }
                                if ui.button("Add New Instrument Track").clicked() {
                                    actions.push(UiAction::AddInstrumentTrack { plugin: pref });
                                    ui.close();
                                }
                            });
                        }
                    }

                    // ── Built-in & VST3 Effects ──
                    if show_fx {
                        for kind in EffectKind::ALL {
                            let name = kind.name();
                            if !query.is_empty() && !name.to_ascii_lowercase().contains(&query) {
                                continue;
                            }
                            let r = draw_library_row(
                                ui,
                                name,
                                "Built-in · Audio FX",
                                super::effect_icon(kind),
                            );
                            if r.drag_started() {
                                super::set_library_drag(
                                    ui.ctx(),
                                    super::LibraryDragPayload::NativeEffect(kind),
                                );
                            }
                            if r.clicked() {
                                super::add_native_effect(ui_state, active_node, kind, actions);
                            }
                        }

                        for p in audio.plugins.iter().filter(|p| p.is_effect) {
                            if !query.is_empty()
                                && !p.name.to_ascii_lowercase().contains(&query)
                                && !p.vendor.to_ascii_lowercase().contains(&query)
                            {
                                continue;
                            }
                            let sub = if p.vendor.trim().is_empty() {
                                "VST3 · Audio FX".to_string()
                            } else {
                                format!("{} · VST3 FX", p.vendor)
                            };
                            let r = draw_library_row(
                                ui,
                                &p.name,
                                &sub,
                                icons::SLIDERS,
                            );
                            if r.drag_started() {
                                super::set_library_drag(
                                    ui.ctx(),
                                    super::LibraryDragPayload::VstEffect(p.clone()),
                                );
                            }
                            if r.clicked() {
                                super::add_vst_effect(ui_state, active_node, p, actions);
                            }
                        }
                    }

                    // If no VST3 plugins scanned yet, offer inline Scan button
                    if (show_inst || show_fx) && audio.plugins.is_empty() {
                        ui.add_space(4.0);
                        if theme::outline_button(
                            ui,
                            &format!("{} Scan VST3 Plugins", icons::ARROW_CLOCKWISE),
                            30.0,
                        )
                        .clicked()
                        {
                            actions.push(UiAction::ScanPlugins);
                        }
                    }

                    // ── Media & Studio Tools ──
                    if show_media {
                        for (title, sub, icon, kind_idx) in [
                            (
                                "Import Audio (WAV / MP3)",
                                "Load a WAV or MP3 clip to track",
                                icons::WAVEFORM,
                                0u8,
                            ),
                            (
                                "Import MIDI (.mid)",
                                "Load standard MIDI file",
                                icons::MUSIC_NOTES,
                                1u8,
                            ),
                            (
                                "AI Stem Separation",
                                "Split vocals, bass, drums",
                                icons::SPARKLE,
                                2u8,
                            ),
                            (
                                "Audio -> MIDI",
                                "Transcribe notes from audio",
                                icons::PIANO_KEYS,
                                3u8,
                            ),
                            (
                                "Chromatic Tuner",
                                "Tune guitar & instruments",
                                icons::GUITAR,
                                4u8,
                            ),
                        ] {
                            if !query.is_empty() && !title.to_ascii_lowercase().contains(&query) {
                                continue;
                            }
                            let r = draw_library_row(ui, title, sub, icon);
                            if r.clicked() {
                                match kind_idx {
                                    0 => actions.push(UiAction::ImportAudio),
                                    1 => actions.push(UiAction::ImportMidi),
                                    2 => ui_state.separation_dialog.open = true,
                                    3 => ui_state.transcription_dialog.open = true,
                                    _ => ui_state.tuner_open = true,
                                }
                            }
                        }
                    }
                });

            ui.add_space(8.0);
            ui.separator();
            let drop_resp = ui.add_sized(
                [ui.available_width(), 30.0],
                egui::Button::new(theme::text_semibold(
                    format!("{}  Add or import", icons::PLUS),
                    12.0,
                    colors().secondary,
                )).frame(false),
            );
            let drop_id = ui.make_persistent_id("lib_drop_target_menu");
            egui::Popup::menu(&drop_resp).id(drop_id).show(|ui| {
                if ui.button("Add Empty MIDI Track").clicked() {
                    ui_state.checkpoint();
                    let id = ui_state.project.add_track(TrackKind::Midi);
                    ui_state.select_track(id);
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                    ui.close();
                }
                if ui.button("Add Empty Audio Track").clicked() {
                    ui_state.checkpoint();
                    let id = ui_state.project.add_track(TrackKind::Audio);
                    ui_state.select_track(id);
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                    ui.close();
                }
                ui.menu_button("Add Guitar DI Track", |ui| {
                    if let Some(action) = super::guitar_di_inputs(ui, audio) {
                        actions.push(action);
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Import Audio (WAV / MP3)...").clicked() {
                    actions.push(UiAction::ImportAudio);
                    ui.close();
                }
                if ui.button("Import MIDI (.mid)...").clicked() {
                    actions.push(UiAction::ImportMidi);
                    ui.close();
                }
            });
        });

    // Dedicated interactive resize handle on the right edge (prevents SidePanel min_rect snap-back)
    let panel_rect = panel_resp.response.rect;
    let handle_pos = Pos2::new(panel_rect.right() - 4.0, panel_rect.top());
    egui::Area::new(egui::Id::new("library_resize_handle_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(handle_pos)
        .show(ctx, |ui| {
            let (hrect, hresp) = ui.allocate_exact_size(
                Vec2::new(8.0, panel_rect.height().max(40.0)),
                Sense::click_and_drag(),
            );
            if hresp.hovered() || hresp.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                ui.painter().line_segment(
                    [
                        Pos2::new(hrect.center().x, hrect.top()),
                        Pos2::new(hrect.center().x, hrect.bottom()),
                    ],
                    Stroke::new(2.0_f32, colors().accent),
                );
            }
            if hresp.dragged()
                && let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) {
                    let panel_w = (pos.x - panel_rect.left()).clamp(150.0, 420.0);
                    ctx.data_mut(|d| d.insert_temp(width_id, panel_w));
                    ctx.request_repaint();
                }
            if hresp.double_clicked() {
                ctx.data_mut(|d| d.insert_temp(width_id, 252.0_f32));
            }
        });
}

fn tiny_header_icon(ui: &mut egui::Ui, icon: &str, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), colors().raised);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::font_regular(13.5),
        colors().muted,
    );
    resp.on_hover_text(tooltip)
}

fn filter_pill(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), theme::font_semibold(11.0), colors().text);
    let w = (galley.size().x + 12.0).max(32.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
    let bg = if active {
        colors().soft
    } else if resp.hovered() {
        colors().raised
    } else {
        colors().side
    };
    let border = if active { colors().soft } else { bg };
    let fg = if active {
        colors().accent
    } else {
        colors().secondary
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(11.0),
        fg,
    );
    resp
}

fn draw_library_row(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    icon: &str,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click_and_drag());
    if resp.dragged() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), colors().soft);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.5_f32, colors().accent),
            StrokeKind::Inside,
        );
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), colors().side);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, colors().outline),
            StrokeKind::Inside,
        );
    }
    // A single monochrome glyph leaves preset titles aligned without category chips.
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER, icon, theme::font_regular(16.0),
        if resp.hovered() { colors().accent } else { colors().secondary },
    );
    let tx = rect.left() + 33.0;
    let wide = w >= 365.0;
    let split = if wide { rect.left() + w * 0.57 } else { rect.right() };
    let mut title_rect = rect.shrink(3.0);
    title_rect.max.x = split - 4.0;
    let title_y = if wide { rect.center().y } else { rect.top() + 13.0 };
    theme::cell_label(&ui.painter().with_clip_rect(title_rect),
        Pos2::new(tx, title_y), title_rect.right(), title, theme::font_semibold(12.0), colors().text,
    );
    theme::cell_label(&ui.painter().with_clip_rect(rect.shrink(3.0)),
        if wide { Pos2::new(split, rect.center().y) } else { Pos2::new(tx, rect.top() + 28.0) },
        rect.right() - 4.0, subtitle, theme::font_regular(if wide { 11.5 } else { 10.5 }), colors().muted,
    );
    if wide {
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, colors().line));
    }
    resp.on_hover_text(format!("{title} · {subtitle}"))
}
