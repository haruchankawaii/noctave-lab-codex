use crate::export::{ExportFormat, RenderQuality};
use crate::harmony::{pitch_class_name, TonalMode};
use crate::phosphor::regular as icons;
use crate::theme::{self, colors};
use crate::ui::{AssistantModal, AudioView, DawUi, UiAction};
use crate::widgets;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

pub fn show(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let extra_status_width = if audio.export_pending { 22.0 } else { 0.0 }
        + if audio.count_in_beats_remaining > 0.0 { 90.0 } else { 0.0 }
        + if audio.low_latency_recording_active { 86.0 } else { 0.0 };
    let compact = ctx.available_rect().width() < 1_225.0 + extra_status_width;
    egui::TopBottomPanel::top("top_bar").show_separator_line(false)
        .exact_height(if compact { 86.0 } else { 62.0 })
        .frame(
            egui::Frame::NONE
                .fill(colors().side)
                .stroke(Stroke::new(1.0_f32, colors().line))
                .inner_margin(Margin::symmetric(15, 0)),
        )
        .show(ctx, |ui| {
            let full = ui.available_rect_before_wrap();
            let row_top = if compact { full.top() + 6.0 } else { full.center().y - 17.0 };
            let transport_rect = Rect::from_min_size(Pos2::new(full.left(), row_top), Vec2::new(full.width(), 34.0));
            let transport = ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(transport_rect)
                    .layout(egui::Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.set_height(34.0);
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // ── LEFT: Brand + Project Menu + Workspace Mode Segmented Pill ──
                    let (logo_rect, logo_resp) =
                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                    widgets::draw_brand_logo(ui.painter(), logo_rect);
                    if logo_resp.on_hover_text(crate::branding::NAME).clicked() {
                        ui_state.help_open = !ui_state.help_open;
                    }

                    let session_name = if ui_state.project.name.trim().is_empty() {
                        "Untitled".to_string()
                    } else {
                        ui_state.project.name.clone()
                    };
                    let status_suffix = if ui_state.dirty { "Unsaved" } else { "Saved" };
                    let sub_text = format!("{session_name} · {status_suffix}");
                    let sub_w = ui
                        .painter()
                        .layout_no_wrap(sub_text.clone(), theme::font_regular(10.5), colors().muted)
                        .size()
                        .x;
                    let brand_w = sub_w.clamp(108.0, 174.0);
                    let (brand_rect, file_resp) =
                        ui.allocate_exact_size(Vec2::new(brand_w, 34.0), Sense::click());
                    let p_brand = ui.painter().with_clip_rect(brand_rect);
                    p_brand.text(
                        Pos2::new(brand_rect.left(), brand_rect.center().y - 6.5),
                        Align2::LEFT_CENTER,
                        crate::branding::NAME,
                        theme::font_bold(15.0),
                        colors().text,
                    );
                    let status = format!(" · {status_suffix}");
                    let baseline = brand_rect.center().y + 8.0;
                    let status_w = p_brand.layout_no_wrap(status.clone(), theme::font_regular(10.5), colors().muted).size().x;
                    let split = brand_rect.left() + sub_w.min(brand_w) - status_w;
                    theme::cell_label(&p_brand, Pos2::new(brand_rect.left(), baseline), split, &session_name,
                        theme::font_regular(10.5), if file_resp.hovered() { colors().accent } else { colors().muted });
                    p_brand.text(Pos2::new(split, baseline), Align2::LEFT_CENTER, status,
                        theme::font_regular(10.5), if ui_state.dirty { colors().amber } else { colors().muted });
                    let file_resp = file_resp.on_hover_text(format!("{sub_text}\nProject menu (New, Open, Save, Import, VST3 Scan)"));

                    let file_id = ui.make_persistent_id("top_project_menu");
                    egui::Popup::menu(&file_resp).id(file_id).show(|ui| {
                        ui.set_min_width(210.0);
                        if ui.button("New Project").clicked() {
                            actions.push(UiAction::New);
                            ui.close();
                        }
                        if ui.button("Open Project...  (Ctrl+O)").clicked() {
                            actions.push(UiAction::Open);
                            ui.close();
                        }
                        if ui.button("Save  (Ctrl+S)").clicked() {
                            actions.push(UiAction::Save);
                            ui.close();
                        }
                        if ui.button("Save As...").clicked() {
                            actions.push(UiAction::SaveAs);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Import Audio (WAV / MP3)...").clicked() {
                            actions.push(UiAction::ImportAudio);
                            ui.close();
                        }
                        if ui.button("Import MIDI (.mid)...").clicked() {
                            actions.push(UiAction::ImportMidi);
                            ui.close();
                        }
                        if ui.button("Export MIDI (.mid)...").clicked() {
                            actions.push(UiAction::ExportMidi);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Rescan VST3 Plugins").clicked() {
                            actions.push(UiAction::ScanPlugins);
                            ui.close();
                        }
                        if ui.button("Add VST3 Folder...").clicked() {
                            actions.push(UiAction::ScanPluginFolder);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Audio & MIDI Settings...").clicked() {
                            ui_state.audio_settings_open = true;
                            ui_state.sync_audio_draft(audio);
                            ui.close();
                        }
                        if ui.button("Cache Manager...").clicked() {
                            ui_state.open_cache();
                            ui.close();
                        }
                        if ui.button("Keyboard Shortcuts").clicked() {
                            ui_state.help_open = true;
                            ui.close();
                        }
                    });

                    ui.add_space(2.0);

                    // Workspace selection lives in the left rail.
                    // Reserve the complete right-hand toolbar before centering playback.
                    let ideal = full.width() * 0.5 - 286.0;
                    let right_limit = full.width() - 577.0 - extra_status_width
                        - if compact { 0.0 } else { 391.0 };
                    let start = ideal.min(right_limit);
                    ui.add_space((start - (ui.cursor().left() - full.left())).max(4.0));
                // Circular Play / Pause (32x32 vector)
                let (play_rect, play_resp) =
                    ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                let play_bg = if play_resp.hovered() {
                    colors().hover
                } else {
                    colors().accent
                };
                let play_center = play_rect.center();
                ui.painter().circle_filled(play_center, 16.0, play_bg);
                if audio.playing || play_resp.hovered() {
                    ui.painter().circle_stroke(
                        play_center,
                        15.25,
                        Stroke::new(1.5_f32, colors().outline),
                    );
                }
                if audio.playing {
                    let bar_h = 10.5_f32;
                    let bar_w = 3.2_f32;
                    let gap = 3.2_f32;
                    let left_bar = Rect::from_center_size(
                        play_center + Vec2::new(-(bar_w * 0.5 + gap * 0.5), 0.0),
                        Vec2::new(bar_w, bar_h),
                    );
                    let right_bar = Rect::from_center_size(
                        play_center + Vec2::new(bar_w * 0.5 + gap * 0.5, 0.0),
                        Vec2::new(bar_w, bar_h),
                    );
                    ui.painter()
                        .rect_filled(left_bar, CornerRadius::same(1), colors().on_accent);
                    ui.painter()
                        .rect_filled(right_bar, CornerRadius::same(1), colors().on_accent);
                } else {
                    let c = play_center + Vec2::new(1.2, 0.0);
                    let tri = vec![
                        Pos2::new(c.x - 4.5, c.y - 5.2),
                        Pos2::new(c.x + 5.2, c.y),
                        Pos2::new(c.x - 4.5, c.y + 5.2),
                    ];
                    ui.painter().add(egui::Shape::convex_polygon(
                        tri,
                        colors().on_accent,
                        Stroke::new(1.0_f32, colors().on_accent),
                    ));
                }
                if play_resp
                    .on_hover_text("Play / Pause (Space)")
                    .clicked()
                {
                    if audio.playing {
                        actions.push(UiAction::Pause);
                    } else {
                        actions.push(UiAction::Play);
                    }
                }

                // Circular Stop (32x32 vector)
                let (stop_rect, stop_resp) =
                    ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                theme::tool_background(ui, stop_rect, &stop_resp, false);
                let stop_sq = Rect::from_center_size(stop_rect.center(), Vec2::splat(9.5));
                ui.painter().rect_filled(
                    stop_sq,
                    CornerRadius::same(2),
                    if stop_resp.hovered() {
                        colors().text
                    } else {
                        colors().secondary
                    },
                );
                if stop_resp.on_hover_text("Stop & Return to Start").clicked() {
                    if audio.recording {
                        actions.push(UiAction::StopRecording);
                    }
                    actions.push(UiAction::Stop);
                }

                // Circular Record (32x32 vector)
                let (rec_rect, rec_resp) =
                    ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                let rec_active = audio.recording;
                let rec_center = rec_rect.center();
                if rec_active || rec_resp.hovered() {
                    ui.painter().circle_filled(rec_center, 14.0,
                        if rec_active { colors().danger } else { colors().danger.gamma_multiply(0.16) });
                }
                if rec_active {
                    ui.painter().circle_stroke(
                        rec_center,
                        8.2,
                        Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 110)),
                    );
                    ui.painter().circle_filled(rec_center, 4.6, colors().on_accent);
                } else {
                    ui.painter().circle_filled(
                        rec_center,
                        8.2,
                        Color32::from_rgba_unmultiplied(239, 68, 68, 28),
                    );
                    ui.painter().circle_filled(rec_center, 4.8, colors().danger);
                }
                if rec_resp
                    .on_hover_text("Record on Selected / Armed Track")
                    .clicked()
                {
                    record(ui_state, audio, actions);
                }

                // Playhead | BPM | Time Signature | Key Signature Pills (matching header style)
                ui.add_space(2.0);
                draw_transport_pills(ui_state, ui, audio, actions);

                if audio.count_in_beats_remaining > 0.0 {
                    let (ci_r, _) = ui.allocate_exact_size(Vec2::new(82.0, 24.0), Sense::hover());
                    ui.painter().rect_filled(
                        ci_r,
                        CornerRadius::same(6),
                        colors().amber.gamma_multiply(0.15),
                    );
                    ui.painter().rect_stroke(
                        ci_r,
                        CornerRadius::same(6),
                        Stroke::new(1.0_f32, colors().amber),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        ci_r.center(),
                        Align2::CENTER_CENTER,
                        format!("COUNT-IN {:.0}", audio.count_in_beats_remaining.ceil()),
                        theme::font_semibold(10.0),
                        colors().amber,
                    );
                }

                if audio.low_latency_recording_active {
                    let ll_txt = format!("LL REC ({})", audio.low_latency_bypassed_effects.len());
                    let (ll_r, ll_resp) =
                        ui.allocate_exact_size(Vec2::new(78.0, 24.0), Sense::hover());
                    ui.painter().rect_filled(ll_r, CornerRadius::same(6), colors().soft);
                    ui.painter().rect_stroke(
                        ll_r,
                        CornerRadius::same(6),
                        Stroke::new(1.0_f32, colors().accent),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        ll_r.center(),
                        Align2::CENTER_CENTER,
                        &ll_txt,
                        theme::font_semibold(10.0),
                        colors().accent,
                    );
                    ll_resp.on_hover_text(
                        "Auto low-latency recording active — high-latency effects temporarily bypassed",
                    );
                }

                // Loop Toggle Pill
                let loop_active = ui_state.project.loop_region.is_some();
                let loop_resp =
                    small_icon_pill(ui, icons::REPEAT, loop_active, "Toggle Loop Region");
                let loop_menu_id = ui.make_persistent_id("top_loop_menu");
                if loop_resp.clicked() {
                    ui_state.checkpoint();
                    if ui_state.project.loop_region.is_some() {
                        ui_state.project.loop_region = None;
                    } else {
                        let bpb = ui_state.project.beats_per_bar().max(1.0);
                        ui_state.project.loop_region = Some([0.0, bpb * 4.0]);
                    }
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                }
                egui::Popup::menu(&loop_resp)
                    .id(loop_menu_id)
                    .open_memory(
                        loop_resp
                            .secondary_clicked()
                            .then_some(egui::SetOpenCommand::Toggle),
                    )
                    .show(|ui| {
                    let bpb = ui_state.project.beats_per_bar().max(1.0);
                    for bars in [2.0, 4.0, 8.0, 16.0] {
                        if ui.button(format!("Loop {bars:.0} Bars")).clicked() {
                            ui_state.checkpoint();
                            let start = audio.playback_start.max(0.0);
                            ui_state.project.loop_region = Some([start, start + bars * bpb]);
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                            ui.close();
                        }
                    }
                    if ui.button("Clear Loop").clicked() {
                        ui_state.checkpoint();
                        ui_state.project.loop_region = None;
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                        ui.close();
                    }
                });

                // Metronome Toggle Pill
                let metro_resp = small_icon_pill(
                    ui,
                    icons::METRONOME,
                    audio.metronome,
                    "Toggle Metronome Click",
                );
                if metro_resp.clicked() {
                    actions.push(UiAction::Metronome(!audio.metronome));
                }

                // Snap Toggle Pill (Right-click for grid quantization)
                let snap_resp = small_icon_pill(
                    ui,
                    icons::MAGNET,
                    ui_state.snap_enabled,
                    &format!("Toggle Grid Snap ({})", snap_label(ui_state.snap_beats)),
                );
                let snap_menu_id = ui.make_persistent_id("top_snap_menu");
                if snap_resp.clicked() {
                    ui_state.snap_enabled = !ui_state.snap_enabled;
                }
                egui::Popup::menu(&snap_resp)
                    .id(snap_menu_id)
                    .open_memory(
                        snap_resp
                            .secondary_clicked()
                            .then_some(egui::SetOpenCommand::Toggle),
                    )
                    .show(|ui| {
                    for (beats, label) in [(1.0, "1/4"), (0.5, "1/8"), (0.25, "1/16"), (0.125, "1/32")] {
                        if ui
                            .selectable_label(
                                (ui_state.snap_beats - beats).abs() < 0.01,
                                format!("Grid {label}"),
                            )
                            .clicked()
                        {
                            ui_state.snap_beats = beats;
                            ui_state.snap_enabled = true;
                            ui.close();
                        }
                    }
                });

                // Panic / All Notes Off Pill
                if small_icon_pill(
                    ui,
                    icons::SPEAKER_SLASH,
                    false,
                    "Panic · All Notes Off (Esc)",
                )
                .clicked()
                {
                    actions.push(UiAction::Panic);
                }

            });
            let tools_rect = if compact {
                transport_rect.translate(Vec2::new(0.0, 38.0))
            } else {
                Rect::from_min_max(
                    Pos2::new(transport.response.rect.right(), transport_rect.top()),
                    transport_rect.right_bottom(),
                )
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(tools_rect)
                .layout(egui::Layout::right_to_left(Align::Center)), |ui| {
                    ui.set_height(34.0);
                    ui.spacing_mut().item_spacing.x = 5.0;

                    // Sky Blue Export Button
                    let export_label = if audio.export_pending {
                        format!("{} Exporting...", icons::EXPORT)
                    } else {
                        format!("{} Export", icons::EXPORT)
                    };
                    let export_resp = export_button(ui, &export_label, if audio.export_pending { 108.0 } else { 86.0 }, 32.0)
                        .on_hover_text("Export Master Mix, Stems, MIDI, or Project");
                    let export_id = ui.make_persistent_id("top_export_menu");
                    egui::Popup::menu(&export_resp).id(export_id).show(|ui| {
                        ui.set_min_width(210.0);
                        if audio.export_pending {
                            if ui.button("Cancel Active Export").clicked() {
                                actions.push(UiAction::CancelExport);
                                ui.close();
                            }
                            ui.separator();
                        }
                        if ui.button("Export Master Mix (WAV)...").clicked() {
                            actions.push(UiAction::ExportWav);
                            ui.close();
                        }
                        if ui.button("Export Master Mix (FLAC 24-bit)...").clicked() {
                            actions.push(UiAction::ExportFlac);
                            ui.close();
                        }
                        let project = &ui_state.project;
                        let range = project.loop_region.map(|range| (range, "Loop range"))
                            .or_else(|| ui_state.selected_clip_id().and_then(|id| project.find_clip(id))
                                .map(|clip| ([clip.start_beat, clip.end_beat()], "Selected clip")))
                            .or_else(|| ui_state.selected_section.and_then(|id| project.sections.iter().find(|section| section.id == id))
                                .map(|section| ([section.start_beat, section.start_beat + section.length_beats], "Selected section")));
                        ui.add_enabled_ui(range.is_some() && !audio.export_pending, |ui| {
                            ui.menu_button("Export Selection", |ui| {
                                let Some((range, label)) = range else { return };
                                ui.label(format!("{label} · beats {:.2}–{:.2}", range[0], range[1]));
                                ui.checkbox(&mut ui_state.selection_export_tail, "Include effect tail");
                                for (format, button) in [(ExportFormat::Wav, "WAV..."), (ExportFormat::Flac, "FLAC 24-bit...")] {
                                    if ui.button(button).clicked() {
                                        let selection = crate::export::ExportSelection {
                                            range, include_tail: ui_state.selection_export_tail,
                                        };
                                        actions.push(UiAction::ExportSelection { selection, format });
                                        ui.close();
                                    }
                                }
                            }).response.on_disabled_hover_text("Set a loop or select a clip or song section");
                        });
                        if ui.button("Export Individual Track Stems...").clicked() {
                            actions.push(UiAction::ExportStems);
                            ui.close();
                        }
                        if ui.button("Export Generated Parts...").clicked() {
                            actions.push(UiAction::ExportGeneratedParts);
                            ui.close();
                        }
                        if ui.button("Export Project MIDI (.mid)...").clicked() {
                            actions.push(UiAction::ExportMidi);
                            ui.close();
                        }
                        ui.separator();
                        ui.label(theme::text_semibold("Bundle Audio Format", 11.0, colors().muted));
                        for fmt in [ExportFormat::Wav, ExportFormat::Flac] {
                            if ui
                                .selectable_label(ui_state.export_format_setting == fmt, fmt.label())
                                .clicked()
                            {
                                ui_state.export_format_setting = fmt;
                                ui.close();
                            }
                        }
                        ui.separator();
                        ui.label(theme::text_semibold("Render Quality", 11.0, colors().muted));
                        for q in [RenderQuality::Draft, RenderQuality::HighQuality] {
                            if ui
                                .selectable_label(ui_state.export_quality_setting == q, q.label())
                                .clicked()
                            {
                                ui_state.export_quality_setting = q;
                                ui.close();
                            }
                        }
                    });

                    // Audio & MIDI Settings Gear
                    if small_icon_pill(
                        ui,
                        icons::GEAR,
                        ui_state.audio_settings_open,
                        "Audio & MIDI Device Settings",
                    )
                    .clicked()
                    {
                        ui_state.audio_settings_open = !ui_state.audio_settings_open;
                        if ui_state.audio_settings_open {
                            ui_state.sync_audio_draft(audio);
                        }
                    }

                    // Help & Shortcuts
                    if small_icon_pill(
                        ui,
                        icons::QUESTION,
                        ui_state.help_open,
                        "Keyboard Shortcuts & Help",
                    )
                    .clicked()
                    {
                        ui_state.help_open = !ui_state.help_open;
                    }

                    // Panel visibility toggles: Inspector, Bottom Dock, Library
                    if small_icon_pill(
                        ui,
                        icons::SIDEBAR_SIMPLE,
                        ui_state.show_inspector,
                        "Toggle Right Inspector Panel",
                    )
                    .clicked()
                    {
                        ui_state.show_inspector = !ui_state.show_inspector;
                    }

                    if small_icon_pill(
                        ui,
                        icons::SLIDERS,
                        ui_state.show_bottom_dock,
                        "Toggle Bottom Editor Dock",
                    )
                    .clicked()
                    {
                        ui_state.show_bottom_dock = !ui_state.show_bottom_dock;
                    }

                    if small_icon_pill(
                        ui,
                        icons::SIDEBAR,
                        ui_state.show_library,
                        "Toggle Left Library Browser",
                    )
                    .clicked()
                    {
                        if super::library::expanded(ctx) {
                            super::library::set_expanded(ctx, false);
                            ui_state.show_library = true;
                        } else {
                            ui_state.show_library = !ui_state.show_library;
                        }
                    }

                    // Redo & Undo
                    let can_redo = ui_state.can_redo();
                    let redo_resp = ui
                        .add_enabled_ui(can_redo, |ui| {
                            small_icon_pill(
                                ui,
                                icons::ARROW_CLOCKWISE,
                                false,
                                "Redo (Ctrl+Y / Ctrl+Shift+Z)",
                            )
                        })
                        .inner;
                    if can_redo && redo_resp.clicked() && ui_state.redo() {
                        actions.push(UiAction::ProjectChanged);
                    }

                    let can_undo = ui_state.can_undo();
                    let undo_resp = ui
                        .add_enabled_ui(can_undo, |ui| {
                            small_icon_pill(
                                ui,
                                icons::ARROW_COUNTER_CLOCKWISE,
                                false,
                                "Undo (Ctrl+Z)",
                            )
                        })
                        .inner;
                    if can_undo && undo_resp.clicked() && ui_state.undo() {
                        actions.push(UiAction::ProjectChanged);
                    }

                    // Magic Wand AI & Studio Tools Pill (42x30, colors().soft)
                    let tools_resp = magic_wand_pill(ui, ui_state.assistant_modal != AssistantModal::None)
                        .on_hover_text("AI Assistants & Studio Tools");
                    let tools_id = ui.make_persistent_id("top_ai_tools_menu");
                    egui::Popup::menu(&tools_resp).id(tools_id).show(|ui| {
                        ui.set_min_width(210.0);
                        ui.label(theme::text_semibold("COMPOSING GENERATORS", 10.0, colors().faint));
                        if ui.button("Harmony Generator").clicked() {
                            ui_state.open_harmony();
                            ui.close();
                        }
                        if ui.button("Bassline Generator").clicked() {
                            ui_state.open_bass();
                            ui.close();
                        }
                        if ui.button("Rhythm & Drum Generator").clicked() {
                            ui_state.open_rhythm();
                            ui.close();
                        }
                        if ui.button("Song Structure & Accompaniment").clicked() {
                            ui_state.open_song();
                            ui.close();
                        }
                        if ui.button("Interactive Chord Map...").clicked() {
                            ui_state.chord_map.open = true;
                            ui.close();
                        }
                        ui.separator();
                        ui.label(theme::text_semibold("AI MIX & MASTER", 10.0, colors().faint));
                        if ui.button("Mix Assistant...").clicked() {
                            ui_state.assistant_modal = AssistantModal::Mix;
                            ui.close();
                        }
                        if ui.button("Auto-Mix Generator...").clicked() {
                            ui_state.assistant_modal = AssistantModal::AutoMix;
                            ui.close();
                        }
                        if ui.button("Master Assistant...").clicked() {
                            ui_state.assistant_modal = AssistantModal::Master;
                            ui.close();
                        }
                        ui.separator();
                        ui.label(theme::text_semibold("AUDIO TOOLS", 10.0, colors().faint));
                        audio_tools(ui_state, ui, audio, actions);
                    });

            });
        });
}

fn header_readout_pill(
    ui: &mut egui::Ui,
    text: &str,
    min_w: f32,
    font: egui::FontId,
    tooltip: &str,
) -> egui::Response {
    let text_w = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), colors().text)
        .size()
        .x;
    let w = (text_w + 18.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    theme::tool_background(ui, rect, &resp, false);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        if resp.hovered() {
            colors().accent
        } else {
            colors().text
        },
    );
    resp.on_hover_text(tooltip)
}

fn draw_transport_pills(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let bpb = ui_state.project.beats_per_bar().max(0.25);
    let beat_unit = 4.0 / f64::from(ui_state.project.time_signature[1].max(1));
    let pos = audio.position_beats.max(0.0);
    let bar = (pos / bpb).floor() as i64 + 1;
    let beat_in_bar = ((pos % bpb) / beat_unit).floor() as i64 + 1;
    let sub_phase = ((pos % bpb) / beat_unit).fract();
    let sixteenth = ((sub_phase * 4.0).floor() as i64 % 4) + 1;
    let clock_str = format!("{bar:03}.{beat_in_bar:02}.{sixteenth:02}");

    let root_name = pitch_class_name(ui_state.project.harmony_generation.root);
    let mode_short = match ui_state.project.harmony_generation.tonal_mode {
        TonalMode::Major => "Maj",
        TonalMode::Minor => "Min",
        TonalMode::Dorian => "Dor",
        TonalMode::Mixolydian => "Mix",
        TonalMode::Lydian => "Lyd",
    };
    let key_str = format!("{root_name} {mode_short}");
    let meter_str = format!(
        "{}/{}",
        ui_state.project.time_signature[0], ui_state.project.time_signature[1]
    );

    let pill_h = 30.0_f32;
    let prev_gap = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 5.0;

    // 1. Playhead Readout Pill (strict 30px, matches header button background)
    if header_readout_pill(
        ui,
        &clock_str,
        76.0,
        theme::font_mono(15.0),
        "Playhead position (Click to return to start)",
    )
    .clicked()
    {
        actions.push(UiAction::SetPlaybackStart(0.0));
        actions.push(UiAction::Seek(0.0));
    }

    // 2. BPM Editable Pill (strict 30px, single clean border with transparent DragValue)
    let mut bpm = ui_state.project.bpm;
    let bpm_drag_ck_id = ui.make_persistent_id("top_bpm_drag_ck");
    let (bpm_rect, _) = ui.allocate_exact_size(Vec2::new(76.0, pill_h), Sense::hover());
    let bpm_hovered = ui.rect_contains_pointer(bpm_rect);
    if bpm_hovered {
        ui.painter().rect_filled(bpm_rect, 4, colors().raised);
    }
    ui.painter().vline(bpm_rect.left()-2.0, bpm_rect.shrink(6.0).y_range(), Stroke::new(1.0_f32,colors().edge));
    let bpm_inner = bpm_rect.shrink2(Vec2::new(4.0, 2.0));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(bpm_inner)
            .layout(egui::Layout::centered_and_justified(
                egui::Direction::LeftToRight,
            )),
        |ui| {
            ui.spacing_mut().interact_size.y = 24.0;
            ui.spacing_mut().button_padding = Vec2::new(2.0, 1.0);
            ui.style_mut().override_font_id = Some(theme::font_mono(11.5));
            let v = ui.visuals_mut();
            v.extreme_bg_color = Color32::TRANSPARENT;
            v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            v.widgets.inactive.bg_stroke = Stroke::NONE;
            v.widgets.hovered.bg_fill = Color32::TRANSPARENT;
            v.widgets.hovered.weak_bg_fill = Color32::TRANSPARENT;
            v.widgets.hovered.bg_stroke = Stroke::NONE;
            v.widgets.active.bg_fill = Color32::TRANSPARENT;
            v.widgets.active.weak_bg_fill = Color32::TRANSPARENT;
            v.widgets.active.bg_stroke = Stroke::new(1.0_f32, colors().outline);
            v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, colors().text);
            v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, colors().accent);
            v.widgets.active.fg_stroke = Stroke::new(1.0_f32, colors().text);
            let drag = ui
                .add(
                    egui::DragValue::new(&mut bpm)
                        .range(40.0..=260.0)
                        .speed(0.25)
                        .fixed_decimals(0)
                        .suffix(" BPM"),
                )
                .on_hover_text("Drag vertically or double-click to edit BPM");
            if drag.drag_started()
                || (drag.gained_focus()
                    && !ui.data(|d| d.get_temp::<bool>(bpm_drag_ck_id).unwrap_or(false)))
            {
                ui_state.checkpoint();
                ui.data_mut(|d| d.insert_temp(bpm_drag_ck_id, true));
            }
            if drag.changed() {
                if !ui.data(|d| d.get_temp::<bool>(bpm_drag_ck_id).unwrap_or(false)) {
                    ui_state.checkpoint();
                    ui.data_mut(|d| d.insert_temp(bpm_drag_ck_id, true));
                }
                let _ = ui_state.project.set_bpm(bpm.clamp(40.0, 260.0));
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            if drag.drag_stopped() || drag.lost_focus() {
                ui.data_mut(|d| d.insert_temp(bpm_drag_ck_id, false));
            }
        },
    );

    // 3. Editable Time Signature Pill ("4/4 ▾", strict 30px)
    let meter_display = format!("{meter_str} ▾");
    let meter_resp = header_readout_pill(
        ui,
        &meter_display,
        52.0,
        theme::font_mono(11.5),
        "Click to edit time signature (e.g. 1/4, 4/4, 6/8)",
    );
    let meter_id = ui.make_persistent_id("top_meter_menu");
    let meter_draft_id = ui.make_persistent_id("top_meter_draft");
    if meter_resp.clicked() {
        ui.data_mut(|d| d.insert_temp(meter_draft_id, meter_str.clone()));
    }
    egui::Popup::menu(&meter_resp)
        .id(meter_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(220.0);
            ui.label(theme::text_semibold("Time Signature", 11.5, colors().text));
            ui.add_space(4.0);

            let mut draft = ui.data(|d| {
                d.get_temp::<String>(meter_draft_id)
                    .unwrap_or_else(|| meter_str.clone())
            });
            let mut submit_text = false;
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .desired_width(82.0)
                        .hint_text("e.g. 6/8"),
                );
                if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit_text = true;
                }
                if theme::primary_button(ui, "Apply", 24.0).clicked() {
                    submit_text = true;
                }
            });
            ui.data_mut(|d| d.insert_temp(meter_draft_id, draft.clone()));

            if submit_text
                && let Some(sig) = parse_time_signature(&draft)
            {
                apply_time_signature(ui_state, sig, actions);
                ui.data_mut(|d| {
                    d.insert_temp(meter_draft_id, format!("{}/{}", sig[0], sig[1]));
                });
                ui.close();
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::text_regular("Beats:", 11.0, colors().muted));
                let mut num = ui_state.project.time_signature[0];
                if ui
                    .add(egui::DragValue::new(&mut num).range(1..=32).speed(0.1))
                    .changed()
                {
                    let sig = [num, ui_state.project.time_signature[1]];
                    apply_time_signature(ui_state, sig, actions);
                    ui.data_mut(|d| {
                        d.insert_temp(meter_draft_id, format!("{}/{}", sig[0], sig[1]));
                    });
                }
                ui.label(theme::text_regular("/", 12.0, colors().muted));
                let cur_den = ui_state.project.time_signature[1];
                for den in [1u8, 2, 4, 8, 16] {
                    if ui
                        .selectable_label(cur_den == den, format!("{den}"))
                        .clicked()
                    {
                        let sig = [ui_state.project.time_signature[0], den];
                        apply_time_signature(ui_state, sig, actions);
                        ui.data_mut(|d| {
                            d.insert_temp(meter_draft_id, format!("{}/{}", sig[0], sig[1]));
                        });
                    }
                }
            });

            ui.separator();
            ui.label(theme::text_semibold("Presets", 10.5, colors().muted));
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(210.0);
                for sig in [
                    [1, 4],
                    [2, 4],
                    [3, 4],
                    [4, 4],
                    [5, 4],
                    [6, 4],
                    [3, 8],
                    [5, 8],
                    [6, 8],
                    [7, 8],
                    [9, 8],
                    [12, 8],
                ] {
                    let lbl = format!("{}/{}", sig[0], sig[1]);
                    if ui
                        .selectable_label(ui_state.project.time_signature == sig, lbl)
                        .clicked()
                    {
                        apply_time_signature(ui_state, sig, actions);
                        ui.data_mut(|d| {
                            d.insert_temp(meter_draft_id, format!("{}/{}", sig[0], sig[1]));
                        });
                        ui.close();
                    }
                }
            });
        });

    // 4. Musical Key Pill (strict 30px, matches header button background)
    let key_resp = header_readout_pill(
        ui,
        &key_str,
        52.0,
        theme::font_mono(11.5),
        "Click to change project key signature",
    );
    let key_id = ui.make_persistent_id("top_key_menu");
    egui::Popup::menu(&key_resp)
        .id(key_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.label(theme::text_semibold("Root Note", 10.5, colors().muted));
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(190.0);
                for pc in 0..12u8 {
                    let active = ui_state.project.harmony_generation.root == pc;
                    if ui
                        .selectable_label(active, pitch_class_name(pc))
                        .clicked()
                    {
                        ui_state.checkpoint();
                        ui_state.project.harmony_generation.root = pc;
                        ui_state.project.harmony_generation.auto_key = false;
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                }
            });
            ui.separator();
            ui.label(theme::text_semibold("Scale / Mode", 10.5, colors().muted));
            for m in TonalMode::ALL {
                let active = ui_state.project.harmony_generation.tonal_mode == *m;
                if ui.selectable_label(active, m.name()).clicked() {
                    ui_state.checkpoint();
                    ui_state.project.harmony_generation.tonal_mode = *m;
                    ui_state.project.harmony_generation.auto_key = false;
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                    ui.close();
                }
            }
        });

    ui.spacing_mut().item_spacing.x = prev_gap;
    ui.add_space(2.0);
}

fn parse_time_signature(input: &str) -> Option<[u8; 2]> {
    let trimmed = input.trim();
    let (num_s, den_s) = trimmed.split_once('/')?;
    let num: u8 = num_s.trim().parse().ok()?;
    let den: u8 = den_s.trim().parse().ok()?;
    if (1..=32).contains(&num) && (1..=32).contains(&den) && den.is_power_of_two() {
        Some([num, den])
    } else {
        None
    }
}

fn apply_time_signature(ui_state: &mut DawUi, sig: [u8; 2], actions: &mut Vec<UiAction>) {
    if ui_state.project.time_signature == sig {
        return;
    }
    ui_state.checkpoint();
    ui_state.project.time_signature = sig;
    let beat_unit = 4.0 / f64::from(sig[1].max(1));
    ui_state.snap_beats = beat_unit.clamp(0.125, 1.0);
    ui_state.quantize_grid = ui_state.quantize_grid.min(beat_unit).max(0.125);

    ui_state.project_changed();
    actions.push(UiAction::ProjectChanged);
}

#[cfg(test)]
#[test]
fn meter_preset_preserves_locked_clips_and_song_positions() {
    let mut ui = DawUi::new();
    let track = ui.project.add_track(crate::model::TrackKind::Midi);
    let mut clip = crate::model::Clip::midi("take", 1.125, 4.0, vec![]);
    clip.locked = true;
    let id = clip.id;
    ui.project.find_track_mut(track).unwrap().clips.push(clip);
    ui.project.loop_region = Some([1.125, 5.125]);
    apply_time_signature(&mut ui, [3, 4], &mut vec![]);
    let clip = ui.project.find_clip(id).unwrap();
    assert_eq!((clip.start_beat, clip.length_beats), (1.125, 4.0));
    assert_eq!(ui.project.loop_region, Some([1.125, 5.125]));
    assert_eq!(ui.project.beats_per_bar(), 3.0);
}

fn small_icon_pill(ui: &mut egui::Ui, icon: &str, active: bool, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let fg = if active { colors().accent } else if resp.hovered() { colors().text } else { colors().secondary };
    theme::tool_background(ui, rect, &resp, active);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::font_regular(16.5),
        fg,
    );
    resp.on_hover_text(tooltip)
}

fn magic_wand_pill(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, 30.0), Sense::click());
    theme::tool_background(ui, rect, &resp, active);
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        icons::MAGIC_WAND,
        theme::font_regular(14.0),
        colors().accent,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::CENTER_CENTER,
        icons::CARET_DOWN,
        theme::font_regular(9.5),
        colors().accent,
    );
    resp
}

fn export_button(ui: &mut egui::Ui, label: &str, width: f32, height: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        colors().soft
    } else {
        colors().raised
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(12.0),
        colors().text,
    );
    resp
}

fn snap_label(beats: f64) -> &'static str {
    if (beats - 1.0).abs() < 0.01 {
        "1/4"
    } else if (beats - 0.5).abs() < 0.01 {
        "1/8"
    } else if (beats - 0.25).abs() < 0.01 {
        "1/16"
    } else {
        "1/32"
    }
}


pub(super) fn record(ui_state: &mut DawUi, audio: &AudioView, actions: &mut Vec<UiAction>) {
    if audio.recording {
        actions.push(UiAction::StopRecording);
    } else if let Some(track) = ui_state
        .selected_track
        .or_else(|| ui_state.project.tracks.iter().find(|t| t.armed).map(|t| t.id))
        .or_else(|| ui_state.project.tracks.first().map(|t| t.id))
    {
        if let Some(t) = ui_state.project.find_track_mut(track) {
            t.armed = true;
        }
        actions.push(UiAction::StartRecording { track });
    }
}


pub(super) fn audio_tools(ui_state: &mut DawUi, ui: &mut egui::Ui, audio: &AudioView, actions: &mut Vec<UiAction>) {
    let selected_audio = ui_state.selected_clip.filter(|id| {
        ui_state.project.find_clip(*id).is_some_and(|clip|
            matches!(clip.content, crate::model::ClipContent::Audio { .. }))
    });
    if ui
        .add_enabled(selected_audio.is_some() && !audio.recording, egui::Button::new("Detect Tempo & Downbeat…"))
        .on_disabled_hover_text("Select an audio clip and finish any active take.")
        .clicked()
        && let Some(clip) = selected_audio
    {
        actions.push(UiAction::DetectTempo { clip });
        ui.close();
    }
    if ui.button("AI Stem Separation...").clicked() {
        ui_state.separation_dialog.open = true;
        ui.close();
    }
    if ui.button("Audio → MIDI Transcription...").clicked() {
        ui_state.transcription_dialog.open = true;
        ui.close();
    }
    if ui.button("Guitar & Bass Tuner...").clicked() {
        ui_state.tuner_open = true;
        ui.close();
    }
}
