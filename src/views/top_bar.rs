use crate::export::RenderQuality;
use crate::harmony::{pitch_class_name, TonalMode};
use crate::phosphor::regular as icons;
use crate::theme::{
    self, ACCENT_BLUE, ACCENT_BLUE_BORDER, ACCENT_BLUE_HOVER, ACCENT_BLUE_SOFT, BORDER_STRONG,
    BORDER_SUBTLE, PLAYHEAD_RED, SURFACE_MUTED, SURFACE_SUBTLE, SURFACE_WHITE, TEXT_FAINT,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{AssistantModal, AudioView, DawUi, UiAction, WorkspaceTab};
use crate::widgets;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

const SKY_BAR_BG: Color32 = Color32::from_rgb(224, 242, 254);
const SKY_BAR_BORDER: Color32 = Color32::from_rgb(125, 211, 252);
const SKY_INNER_BORDER: Color32 = Color32::from_rgb(186, 230, 253);
const SKY_TEXT: Color32 = Color32::from_rgb(3, 105, 161);
const SKY_SOLID: Color32 = Color32::from_rgb(14, 165, 233);
const SKY_SOLID_HOVER: Color32 = Color32::from_rgb(2, 132, 199);

pub fn show(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    egui::TopBottomPanel::top("top_bar")
        .exact_height(56.0)
        .frame(
            egui::Frame::NONE
                .fill(SURFACE_WHITE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(14, 0)),
        )
        .show(ctx, |ui| {
            let full = ui.available_rect_before_wrap();
            let avail_mid = full.width();
            let centered_rect = Rect::from_min_max(
                Pos2::new(full.left(), (full.center().y - 17.0).max(full.top())),
                Pos2::new(full.right(), (full.center().y + 17.0).min(full.bottom())),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(centered_rect)
                    .layout(egui::Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.set_height(34.0);
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // ── LEFT: Brand + Project Menu + Workspace Mode Segmented Pill ──
                    let (logo_rect, logo_resp) =
                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                    widgets::draw_brand_logo(ui.painter(), logo_rect);
                    if logo_resp.on_hover_text("Noctave Lab").clicked() {
                        ui_state.help_open = !ui_state.help_open;
                    }

                    let session_name = if ui_state.project.name.trim().is_empty() {
                        "Untitled".to_string()
                    } else {
                        ui_state.project.name.clone()
                    };
                    let status_suffix = if ui_state.dirty { "Unsaved" } else { "Saved" };
                    let sub_text = format!("{session_name} · {status_suffix} ▾");
                    let sub_w = ui
                        .painter()
                        .layout_no_wrap(sub_text.clone(), theme::font_regular(10.5), TEXT_MUTED)
                        .size()
                        .x;
                    let brand_w = sub_w.max(92.0).clamp(96.0, 156.0);
                    let (brand_rect, file_resp) =
                        ui.allocate_exact_size(Vec2::new(brand_w, 34.0), Sense::click());
                    let p_brand = ui.painter().with_clip_rect(brand_rect);
                    p_brand.text(
                        Pos2::new(brand_rect.left(), brand_rect.center().y - 6.5),
                        Align2::LEFT_CENTER,
                        "Noctave Lab",
                        theme::font_bold(13.5),
                        TEXT_PRIMARY,
                    );
                    p_brand.text(
                        Pos2::new(brand_rect.left(), brand_rect.center().y + 8.0),
                        Align2::LEFT_CENTER,
                        sub_text,
                        theme::font_regular(10.5),
                        if file_resp.hovered() { ACCENT_BLUE } else { TEXT_MUTED },
                    );
                    let file_resp = file_resp
                        .on_hover_text("Project menu (New, Open, Save, Import, VST3 Scan)");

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
                        if ui.button("Import Audio (WAV)...").clicked() {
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

                    // Segmented Workspace Mode Switcher: Arrange | Ideas | Mixing (strict 32px height)
                    let seg_specs = [
                        (WorkspaceTab::Arrange, "Arrange"),
                        (WorkspaceTab::Ideas, "Ideas"),
                        (WorkspaceTab::Mixing, "Mixing"),
                    ];
                    let seg_widths: Vec<f32> = seg_specs
                        .iter()
                        .map(|(_, lbl)| {
                            ui.painter()
                                .layout_no_wrap(lbl.to_string(), theme::font_semibold(12.0), TEXT_PRIMARY)
                                .size()
                                .x
                                + 20.0
                        })
                        .collect();
                    let seg_total_w = seg_widths.iter().sum::<f32>() + 10.0;
                    let (seg_shell_rect, _) =
                        ui.allocate_exact_size(Vec2::new(seg_total_w, 32.0), Sense::hover());
                    ui.painter()
                        .rect_filled(seg_shell_rect, CornerRadius::same(10), SURFACE_SUBTLE);
                    ui.painter().rect_stroke(
                        seg_shell_rect,
                        CornerRadius::same(10),
                        Stroke::new(1.0_f32, BORDER_SUBTLE),
                        StrokeKind::Inside,
                    );
                    let mut sx = seg_shell_rect.left() + 3.0;
                    for ((tab, label), w) in seg_specs.into_iter().zip(seg_widths) {
                        let btn_rect = Rect::from_min_size(
                            Pos2::new(sx, seg_shell_rect.center().y - 13.0),
                            Vec2::new(w, 26.0),
                        );
                        let resp = ui.interact(btn_rect, ui.id().with(("ws_seg", label)), Sense::click());
                        let active = ui_state.workspace == tab;
                        if active {
                            ui.painter()
                                .rect_filled(btn_rect, CornerRadius::same(7), SURFACE_WHITE);
                            ui.painter().rect_stroke(
                                btn_rect,
                                CornerRadius::same(7),
                                Stroke::new(1.0_f32, BORDER_SUBTLE),
                                StrokeKind::Inside,
                            );
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                btn_rect,
                                CornerRadius::same(7),
                                Color32::from_rgba_unmultiplied(255, 255, 255, 160),
                            );
                        }
                        ui.painter().text(
                            btn_rect.center(),
                            Align2::CENTER_CENTER,
                            label,
                            theme::font_semibold(12.0),
                            if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
                        );
                        if resp.clicked() {
                            ui_state.workspace = tab;
                        }
                        sx += w + 2.0;
                    }

                    ui.add_space(4.0);

                    // ── CENTER: Transport Buttons + Sky Blue LCD Pill + Loop/Metronome/Snap ──
                    let show_full_transport = avail_mid > 760.0;

                // Circular Play/Pause (34px)
                let (play_rect, play_resp) =
                    ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                let play_bg = if audio.playing {
                    if play_resp.hovered() {
                        ACCENT_BLUE_HOVER
                    } else {
                        ACCENT_BLUE
                    }
                } else if play_resp.hovered() {
                    ACCENT_BLUE_HOVER
                } else {
                    ACCENT_BLUE
                };
                ui.painter()
                    .circle_filled(play_rect.center(), 17.0, play_bg);
                ui.painter().text(
                    play_rect.center() + Vec2::new(if audio.playing { 0.0 } else { 1.0 }, 0.0),
                    Align2::CENTER_CENTER,
                    if audio.playing {
                        icons::PAUSE
                    } else {
                        icons::PLAY
                    },
                    theme::font_regular(14.5),
                    Color32::WHITE,
                );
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

                // Circular Stop (30px)
                let (stop_rect, stop_resp) =
                    ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                let stop_bg = if stop_resp.hovered() {
                    SURFACE_MUTED
                } else {
                    SURFACE_WHITE
                };
                ui.painter().circle_filled(stop_rect.center(), 15.0, stop_bg);
                ui.painter().circle_stroke(
                    stop_rect.center(),
                    14.5,
                    Stroke::new(1.0_f32, BORDER_STRONG),
                );
                ui.painter().text(
                    stop_rect.center(),
                    Align2::CENTER_CENTER,
                    icons::STOP,
                    theme::font_regular(13.0),
                    TEXT_PRIMARY,
                );
                if stop_resp.on_hover_text("Stop & Return to Start").clicked() {
                    if audio.recording {
                        actions.push(UiAction::StopRecording);
                    }
                    actions.push(UiAction::Stop);
                }

                // Circular Record (30px)
                let (rec_rect, rec_resp) =
                    ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                let rec_active = audio.recording;
                let rec_bg = if rec_active {
                    PLAYHEAD_RED
                } else if rec_resp.hovered() {
                    Color32::from_rgb(254, 242, 242)
                } else {
                    SURFACE_WHITE
                };
                ui.painter().circle_filled(rec_rect.center(), 15.0, rec_bg);
                ui.painter().circle_stroke(
                    rec_rect.center(),
                    14.5,
                    Stroke::new(
                        1.0_f32,
                        if rec_active {
                            PLAYHEAD_RED
                        } else {
                            BORDER_STRONG
                        },
                    ),
                );
                ui.painter().text(
                    rec_rect.center(),
                    Align2::CENTER_CENTER,
                    icons::RECORD,
                    theme::font_regular(13.5),
                    if rec_active {
                        Color32::WHITE
                    } else {
                        PLAYHEAD_RED
                    },
                );
                if rec_resp
                    .on_hover_text("Record on Selected / Armed Track")
                    .clicked()
                {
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

                // Dark Digital LCD Pill (bars.beats.sixteenths | BPM | Time Sig | Key)
                if show_full_transport {
                    draw_lcd_transport_pill(ui_state, ui, audio, actions);
                }

                if audio.count_in_beats_remaining > 0.0 {
                    let (ci_r, _) = ui.allocate_exact_size(Vec2::new(82.0, 24.0), Sense::hover());
                    ui.painter().rect_filled(
                        ci_r,
                        CornerRadius::same(12),
                        Color32::from_rgb(254, 243, 199),
                    );
                    ui.painter().rect_stroke(
                        ci_r,
                        CornerRadius::same(12),
                        Stroke::new(1.0_f32, theme::ACCENT_AMBER),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        ci_r.center(),
                        Align2::CENTER_CENTER,
                        format!("COUNT-IN {:.0}", audio.count_in_beats_remaining.ceil()),
                        theme::font_semibold(10.0),
                        theme::ACCENT_AMBER,
                    );
                }

                if audio.low_latency_recording_active {
                    let ll_txt = format!("LL REC ({})", audio.low_latency_bypassed_effects.len());
                    let (ll_r, ll_resp) =
                        ui.allocate_exact_size(Vec2::new(78.0, 24.0), Sense::hover());
                    ui.painter().rect_filled(ll_r, CornerRadius::same(12), ACCENT_BLUE_SOFT);
                    ui.painter().rect_stroke(
                        ll_r,
                        CornerRadius::same(12),
                        Stroke::new(1.0_f32, ACCENT_BLUE),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        ll_r.center(),
                        Align2::CENTER_CENTER,
                        &ll_txt,
                        theme::font_semibold(10.0),
                        ACCENT_BLUE,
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

                // ── RIGHT CLUSTER: Export | Settings | Help | Layout Toggles | Undo/Redo | AI Tools | CPU/RAM ──
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // Sky Blue Export Button
                    let export_label = if audio.export_pending {
                        format!("{} Exporting...", icons::EXPORT)
                    } else {
                        format!("{} Export", icons::EXPORT)
                    };
                    let export_resp = sky_export_button(ui, &export_label, 86.0, 32.0)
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
                        ui.label(theme::text_semibold("Render Quality", 11.0, TEXT_MUTED));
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
                        ui_state.show_library = !ui_state.show_library;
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

                    // Magic Wand AI & Studio Tools Pill (42x30, ACCENT_BLUE_SOFT)
                    let tools_resp = magic_wand_pill(ui, ui_state.assistant_modal != AssistantModal::None)
                        .on_hover_text("AI Assistants & Studio Tools");
                    let tools_id = ui.make_persistent_id("top_ai_tools_menu");
                    egui::Popup::menu(&tools_resp).id(tools_id).show(|ui| {
                        ui.set_min_width(210.0);
                        ui.label(theme::text_semibold("COMPOSING GENERATORS", 10.0, TEXT_FAINT));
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
                        ui.label(theme::text_semibold("AI MIX & MASTER", 10.0, TEXT_FAINT));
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
                        ui.label(theme::text_semibold("AUDIO TOOLS", 10.0, TEXT_FAINT));
                        if ui.button("AI Stem Separation...").clicked() {
                            ui_state.separation_dialog.open = true;
                            ui.close();
                        }
                        if ui.button("Audio → MIDI Transcription...").clicked() {
                            ui_state.transcription_dialog.open = true;
                            ui.close();
                        }
                        if ui.button("Chromatic Tuner...").clicked() {
                            ui_state.tuner_open = true;
                            ui.close();
                        }
                    });

                    // CPU / RAM Status Pill (strict 30px height, shown when space allows)
                    if full.width() > 960.0 {
                        let cpu_str = audio
                            .performance
                            .cpu_percent
                            .map(|c| format!("{c:.0}%"))
                            .unwrap_or_else(|| "--%".to_string());
                        let ram_str = audio
                            .performance
                            .ram_bytes
                            .map(|b| format!("{} MB", b / (1024 * 1024)))
                            .unwrap_or_else(|| "-- MB".to_string());
                        let status_text = format!("{} CPU {cpu_str} · {ram_str}", icons::CPU);
                        let pill_w = ui
                            .painter()
                            .layout_no_wrap(status_text.clone(), theme::font_mono(10.5), TEXT_SECONDARY)
                            .size()
                            .x
                            + 16.0;
                        let (perf_rect, perf_resp) =
                            ui.allocate_exact_size(Vec2::new(pill_w, 30.0), Sense::click());
                        ui.painter()
                            .rect_filled(perf_rect, CornerRadius::same(8), SURFACE_SUBTLE);
                        ui.painter().rect_stroke(
                            perf_rect,
                            CornerRadius::same(8),
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            perf_rect.center(),
                            Align2::CENTER_CENTER,
                            status_text,
                            theme::font_mono(10.5),
                            TEXT_SECONDARY,
                        );
                        if perf_resp
                            .on_hover_text("Click to open Cache Manager")
                            .clicked()
                        {
                            ui_state.open_cache();
                        }
                    }
                });
            });
        });
}

fn draw_lcd_transport_pill(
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

    egui::Frame::NONE
        .fill(SKY_BAR_BG)
        .stroke(Stroke::new(1.0_f32, SKY_BAR_BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.set_height(26.0);
            ui.horizontal(|ui| {
                ui.set_height(26.0);
                ui.spacing_mut().item_spacing.x = 6.0;

                // Clock readout (clickable to seek to 0 / playback start)
                let clk_resp = ui
                    .add(
                        egui::Label::new(theme::text_mono(clock_str, 13.0, SKY_TEXT))
                            .sense(Sense::click()),
                    )
                    .on_hover_text("Playhead position (Click to return to start)");
                if clk_resp.clicked() {
                    actions.push(UiAction::SetPlaybackStart(0.0));
                    actions.push(UiAction::Seek(0.0));
                }

                lcd_divider(ui);

                // BPM White Rounded Pill with DragValue (checkpoint only once on drag_started)
                let mut bpm = ui_state.project.bpm;
                let bpm_drag_ck_id = ui.make_persistent_id("top_bpm_drag_ck");
                egui::Frame::NONE
                    .fill(SURFACE_WHITE)
                    .stroke(Stroke::new(1.0_f32, SKY_INNER_BORDER))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(7, 2))
                    .show(ui, |ui| {
                        ui.set_height(20.0);
                        ui.scope(|ui| {
                            let v = ui.visuals_mut();
                            v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
                            v.widgets.hovered.bg_fill = SKY_BAR_BG;
                            v.widgets.active.bg_fill = ACCENT_BLUE_SOFT;
                            v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
                            v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, SKY_TEXT);
                            v.widgets.active.fg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
                            let drag = ui
                                .add(
                                    egui::DragValue::new(&mut bpm)
                                        .range(40.0..=260.0)
                                        .speed(0.25)
                                        .fixed_decimals(0)
                                        .suffix(" BPM"),
                                )
                                .on_hover_text("Drag vertically or double-click to edit BPM");
                            if drag.drag_started() || (drag.gained_focus() && !ui.data(|d| d.get_temp::<bool>(bpm_drag_ck_id).unwrap_or(false))) {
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
                        });
                    });

                // Editable Time Signature Pill ("4/4", "1/4", "6/8", etc.)
                let meter_display = format!("{meter_str} ▾");
                let meter_w = (meter_display.len() as f32 * 6.8 + 14.0).max(46.0);
                let (meter_rect, meter_resp) =
                    ui.allocate_exact_size(Vec2::new(meter_w, 24.0), Sense::click());
                ui.painter().rect_filled(
                    meter_rect,
                    CornerRadius::same(7),
                    if meter_resp.hovered() { SURFACE_SUBTLE } else { SURFACE_WHITE },
                );
                ui.painter().rect_stroke(
                    meter_rect,
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, if meter_resp.hovered() { SKY_SOLID } else { SKY_INNER_BORDER }),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    meter_rect.center(),
                    Align2::CENTER_CENTER,
                    &meter_display,
                    theme::font_mono(11.5),
                    SKY_TEXT,
                );
                let meter_resp = meter_resp.on_hover_text("Click to edit time signature (e.g. 1/4, 4/4, 6/8)");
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
                    ui.label(theme::text_semibold("Time Signature", 11.5, TEXT_PRIMARY));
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
                        && let Some(sig) = parse_time_signature(&draft) {
                            apply_time_signature(ui_state, sig, actions);
                            ui.data_mut(|d| {
                                d.insert_temp(meter_draft_id, format!("{}/{}", sig[0], sig[1]));
                            });
                            ui.close();
                        }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(theme::text_regular("Beats:", 11.0, TEXT_MUTED));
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
                        ui.label(theme::text_regular("/", 12.0, TEXT_MUTED));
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
                    ui.label(theme::text_semibold("Presets", 10.5, TEXT_MUTED));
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

                // Musical Key Pill
                let key_w = ui
                    .painter()
                    .layout_no_wrap(key_str.clone(), theme::font_mono(11.5), ACCENT_BLUE)
                    .size()
                    .x
                    + 14.0;
                let (key_rect, key_resp) =
                    ui.allocate_exact_size(Vec2::new(key_w, 24.0), Sense::click());
                ui.painter().rect_filled(
                    key_rect,
                    CornerRadius::same(7),
                    if key_resp.hovered() { SURFACE_SUBTLE } else { SURFACE_WHITE },
                );
                ui.painter().rect_stroke(
                    key_rect,
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, if key_resp.hovered() { SKY_SOLID } else { SKY_INNER_BORDER }),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    key_rect.center(),
                    Align2::CENTER_CENTER,
                    &key_str,
                    theme::font_mono(11.5),
                    ACCENT_BLUE,
                );
                let key_resp = key_resp.on_hover_text("Click to change project key signature");
                let key_id = ui.make_persistent_id("top_key_menu");
                egui::Popup::menu(&key_resp)
                    .id(key_id)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                    ui.label(theme::text_semibold("Root Note", 10.5, TEXT_MUTED));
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
                    ui.label(theme::text_semibold("Scale / Mode", 10.5, TEXT_MUTED));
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
            });
        });
}

fn lcd_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 16.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, SKY_BAR_BORDER);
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
    let old_bpb = ui_state.project.beats_per_bar().max(0.25);
    ui_state.project.time_signature = sig;
    let new_bpb = ui_state.project.beats_per_bar().max(0.25);
    let ratio = new_bpb / old_bpb;
    let beat_unit = 4.0 / f64::from(sig[1].max(1));
    ui_state.snap_beats = beat_unit.clamp(0.125, 1.0);
    ui_state.quantize_grid = ui_state.quantize_grid.min(beat_unit).max(0.125);

    if (ratio - 1.0).abs() > 1e-6 {
        for sec in &mut ui_state.project.sections {
            sec.start_beat = (sec.start_beat * ratio * 4.0).round() / 4.0;
            sec.length_beats = ((sec.length_beats * ratio * 4.0).round() / 4.0).max(beat_unit);
        }
        for ev in &mut ui_state.project.harmony {
            ev.start_beat = (ev.start_beat * ratio * 4.0).round() / 4.0;
            ev.length_beats = ((ev.length_beats * ratio * 4.0).round() / 4.0).max(beat_unit);
        }
        for tr in &mut ui_state.project.tracks {
            tr.render_cache = None;
            for clip in &mut tr.clips {
                clip.start_beat = (clip.start_beat * ratio * 4.0).round() / 4.0;
                clip.length_beats =
                    ((clip.length_beats * ratio * 4.0).round() / 4.0).max(beat_unit);
                if let crate::model::ClipContent::Midi { notes } = &mut clip.content {
                    for note in notes.iter_mut() {
                        note.start_beat = (note.start_beat * ratio).max(0.0);
                        note.length_beats = (note.length_beats * ratio).max(0.0625);
                    }
                }
            }
        }
        if let Some([ls, le]) = ui_state.project.loop_region {
            let new_ls = (ls * ratio * 4.0).round() / 4.0;
            let new_le = ((le * ratio * 4.0).round() / 4.0).max(new_ls + new_bpb);
            ui_state.project.loop_region = Some([new_ls, new_le]);
        }
    }

    ui_state.project_changed();
    actions.push(UiAction::ProjectChanged);
}

fn small_icon_pill(ui: &mut egui::Ui, icon: &str, active: bool, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let bg = if active {
        ACCENT_BLUE_SOFT
    } else if resp.hovered() {
        SURFACE_MUTED
    } else {
        SURFACE_WHITE
    };
    let border = if active {
        ACCENT_BLUE_BORDER
    } else {
        BORDER_SUBTLE
    };
    let fg = if active { ACCENT_BLUE } else { TEXT_SECONDARY };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::font_regular(14.0),
        fg,
    );
    resp.on_hover_text(tooltip)
}

fn magic_wand_pill(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(42.0, 28.0), Sense::click());
    let bg = if active || resp.hovered() {
        theme::ACCENT_BLUE_TINT
    } else {
        ACCENT_BLUE_SOFT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, ACCENT_BLUE_BORDER),
        StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        icons::MAGIC_WAND,
        theme::font_regular(14.0),
        ACCENT_BLUE,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::CENTER_CENTER,
        icons::CARET_DOWN,
        theme::font_regular(9.5),
        ACCENT_BLUE,
    );
    resp
}

fn sky_export_button(ui: &mut egui::Ui, label: &str, width: f32, height: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let bg = if resp.hovered() {
        SKY_SOLID_HOVER
    } else {
        SKY_SOLID
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(12.0),
        Color32::WHITE,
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
