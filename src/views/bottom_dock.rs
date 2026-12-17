use crate::bass;
use crate::drums::{DrumPiece, DrumPreset};
use crate::effects::{AudioEffect, CabType, EffectKind, EffectSettings, EqFilter, PitchQuality};
use crate::external_drum_rack::{self, PadPreset};
use crate::harmony::{
    self, ChordQuality, HarmonyGenre, HarmonyMode, HarmonyMood, TonalMode, pitch_class_name,
};
use crate::ideas::{
    DETECTOR_VERSION, IdeaPreviewMode, IdeaRole, InterpretationStrength, PhraseRange, PrettyGrid,
    PrettyScale, MAX_IDEA_NOTES, source_signature,
};
use crate::model::{
    ClipContent, Note, PluginRef, Project, SongSection, Track, TrackKind,
};
use crate::phosphor;
use crate::rhythm::{
    self, DrumClass, HitCorrection, RhythmLock, RhythmMode, RhythmProfile, RhythmSubdivision,
};
use crate::routing::{self, EffectTarget, MixerNode, SendTap, SidechainRoute};
use crate::song::{SectionEnding, SectionVariation};
use crate::strings::STRING_ROLL_MAX_FRET;
use crate::synth::{NativeInstrument, SynthPreset, SynthSettings, Waveform};
use crate::theme::{self, colors};
use crate::ui::{
    AudioView, BottomTab, DawUi, PianoTool, UiAction, UiPlugin, WorkspaceTab, note_name,
};
use crate::widgets;
use eframe::egui::{
    self, Align, Align2, Color32, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use uuid::Uuid;

pub fn show(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    theme::workspace_frame()
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            // Top 38px underline tab header bar
            let w = ui.available_width();
            let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::hover());
            ui.painter().rect_filled(
                hdr_rect,
                egui::CornerRadius::ZERO,
                colors().panel,
            );
            ui.painter().line_segment(
                [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                Stroke::new(1.0_f32, colors().line),
            );

            ui.scope_builder(
                egui::UiBuilder::new().max_rect(hdr_rect.shrink2(Vec2::new(14.0, 4.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.set_height(30.0);
                        let compact = ui.available_width() < 685.0;
                        ui.spacing_mut().item_spacing.x = if compact { 6.0 } else { 14.0 };
                        let tabs = [
                            (BottomTab::Clip, phosphor::regular::PIANO_KEYS, "Clip"),
                            (BottomTab::Instrumen, phosphor::regular::SLIDERS, "Instrument"),
                            (BottomTab::Efek, phosphor::regular::EQUALIZER, "Effects"),
                            (BottomTab::Harmony, phosphor::regular::MUSIC_NOTES, "Harmony"),
                            (BottomTab::Bass, phosphor::regular::GUITAR, "Bass"),
                            (BottomTab::Song, phosphor::regular::LIST, "Song"),
                            (BottomTab::Rhythm, phosphor::regular::METRONOME, "Rhythm"),
                        ];
                        if ui.available_width() < 422.0 {
                            let selected = tabs.iter()
                                .find(|(tab, _, _)| *tab == ui_state.bottom_tab)
                                .map_or("Clip", |(_, _, label)| *label);
                            egui::ComboBox::from_id_salt("dock_tab_selector")
                                .width((ui.available_width() - 76.0).clamp(46.0, 148.0))
                                .truncate()
                                .selected_text(selected)
                                .show_ui(ui, |ui| {
                                    for (tab, _, label) in tabs {
                                        ui.selectable_value(&mut ui_state.bottom_tab, tab, label);
                                    }
                                });
                        } else {
                            for (tab, icon, label) in tabs {
                                let caption = if compact { label.to_string() } else { format!("{icon}  {label}") };
                                let active = ui_state.bottom_tab == tab;
                                if dock_underline_tab(ui, &caption, active).clicked() {
                                    ui_state.bottom_tab = tab;
                                }
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if theme::outline_button(ui, phosphor::regular::X, 24.0)
                                .on_hover_text("Close bottom dock")
                                .clicked()
                            {
                                ui_state.show_bottom_dock = false;
                            }

                            let cache_label = if audio.cache_status.file_count > 0 {
                                format!(
                                    "{} Cache ({})",
                                    phosphor::regular::HARD_DRIVES,
                                    audio.cache_status.file_count
                                )
                            } else {
                                format!("{} Cache", phosphor::regular::HARD_DRIVES)
                            };
                            let cache_caption = if compact { phosphor::regular::HARD_DRIVES } else { &cache_label };
                            if theme::active_pill_button(ui, cache_caption, ui_state.cache_open, 24.0)
                                .on_hover_text(&cache_label)
                                .clicked()
                            {
                                ui_state.cache_open = !ui_state.cache_open;
                            }

                            if ui.available_width() >= 100.0
                                && let Some((_, ti, ci)) = find_selected_clip(ui_state)
                            {
                                let track_name = &ui_state.project.tracks[ti].name;
                                let clip_name = &ui_state.project.tracks[ti].clips[ci].name;
                                egui::Frame::NONE
                                    .fill(colors().soft)
                                    .stroke(Stroke::new(1.0_f32, colors().outline))
                                    .corner_radius(egui::CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        let label = format!("{track_name} · {clip_name}");
                                        ui.add(egui::Label::new(theme::text_semibold(
                                            &label, 11.0, colors().accent,
                                        )).truncate()).on_hover_text(label);
                                    });
                            }
                        });
                    });
                },
            );

            // Body content inside bottom card
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    let body_h = ui.available_height().max(70.0);
                    ui.set_min_height(body_h);
                    match ui_state.bottom_tab {
                        BottomTab::Clip => show_clip_tab(ui_state, ui, audio, actions),
                        BottomTab::Instrumen => {
                            egui::ScrollArea::vertical().id_salt("dock_instrument_body")
                                .auto_shrink([false, false]).show(ui, |ui| {
                                    show_instrument_tab(ui_state, ui, audio, actions);
                                });
                        }
                        BottomTab::Efek => show_effect_tab(ui_state, ui, audio, actions),
                        BottomTab::Harmony => show_harmony_tab(ui_state, ui, audio, actions),
                        BottomTab::Bass => show_bass_tab(ui_state, ui, audio, actions),
                        BottomTab::Song => {
                            egui::ScrollArea::vertical().id_salt("dock_song_body")
                                .auto_shrink([false, false]).show(ui, |ui| {
                                    show_song_tab(ui_state, ui, audio, actions);
                                });
                        }
                        BottomTab::Rhythm => show_rhythm_tab(ui_state, ui, audio, actions),
                    }
                });
        });
}

fn dock_underline_tab(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), theme::font_semibold(12.0), colors().text);
    let w = galley.size().x + 6.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let fg = if active {
        colors().accent
    } else if resp.hovered() {
        colors().text
    } else {
        colors().muted
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(12.0),
        fg,
    );
    if active {
        ui.painter().line_segment(
            [
                Pos2::new(rect.left(), rect.bottom() - 1.0),
                Pos2::new(rect.right(), rect.bottom() - 1.0),
            ],
            Stroke::new(2.0_f32, colors().accent),
        );
    }
    resp
}

fn find_selected_clip(ui_state: &DawUi) -> Option<(Uuid, usize, usize)> {
    let clip_id = ui_state.selected_clip?;
    for (ti, track) in ui_state.project.tracks.iter().enumerate() {
        if let Some(ci) = track.clips.iter().position(|c| c.id == clip_id) {
            return Some((track.id, ti, ci));
        }
    }
    None
}

fn show_clip_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let Some((track_id, ti, ci)) = find_selected_clip(ui_state) else {
        if ui_state.project.tracks.is_empty() && ui_state.workspace == WorkspaceTab::Arrange
            && ui.available_width() > 360.0 && ui.available_height() > 96.0
        {
            ui.add_space((ui.available_height() - 80.0) * 0.5);
            ui.vertical_centered(|ui| {
                ui.label(theme::text_semibold("Start with a sound", 15.0, colors().text));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let gap = 8.0;
                    let width = 132.0;
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.add_space(((ui.available_width() - 2.0 * width - gap) * 0.5).max(0.0));
                    let browse = format!("{}  Browse sounds", phosphor::regular::PIANO_KEYS);
                    if ui.add_sized([width, 30.0], egui::Button::new(browse)).clicked() {
                        super::library::set_expanded(ui.ctx(), true);
                    }
                    let import = format!("{}  Import audio", phosphor::regular::FOLDER_OPEN);
                    if ui.add_sized([width, 30.0], egui::Button::new(import)).clicked() {
                        actions.push(UiAction::ImportAudio);
                    }
                });
            });
        } else {
            ui.centered_and_justified(|ui| {
                ui.label(theme::text_regular("Select a clip to edit it here.", 13.0, colors().muted));
            });
        }
        return;
    };

    let track_kind = ui_state.project.tracks[ti].kind;
    let is_midi = matches!(
        ui_state.project.tracks[ti].clips[ci].content,
        ClipContent::Midi { .. }
    );

    if is_midi {
        show_midi_clip_editor(ui_state, ui, audio, actions, track_id, ti, ci);
    } else if track_kind == TrackKind::Idea || ui_state.workspace == WorkspaceTab::Ideas {
        show_idea_clip_editor(ui_state, ui, audio, actions, track_id, ti, ci);
    } else {
        show_audio_clip_editor(ui_state, ui, audio, actions, ti, ci);
    }
}

fn show_midi_clip_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    track_id: Uuid,
    ti: usize,
    ci: usize,
) {
    let clip_name = ui_state.project.tracks[ti].clips[ci].name.clone();
    let has_string_layout = ui_state.project.tracks[ti].string_layout.is_some();

    // Toolbar
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
        ui.spacing_mut().slider_width = 56.0;
        ui.label(theme::text_bold(&clip_name, 12.5, colors().text));
        super::hairline_sep(ui);

        for (tool, glyph, label, hint) in [
            (PianoTool::Pointer, phosphor::regular::CURSOR, "Pointer", "Select or move notes · Double-click an empty grid cell to add a note"),
            (PianoTool::Pencil, phosphor::regular::PENCIL_SIMPLE, "Pencil", "Draw notes"),
            (PianoTool::Eraser, phosphor::regular::TRASH, "Eraser", "Erase notes"),
        ] {
            let active = ui_state.piano_tool == tool;
            let text = if ui.max_rect().width() < 620.0 {
                glyph.to_owned()
            } else {
                format!("{glyph}  {label}")
            };
            let button = egui::Button::new(theme::text_semibold(text, 11.5,
                if active { colors().accent } else { colors().secondary }))
                .frame(false).min_size(egui::vec2(26.0, 26.0));
            let button = if active { button.fill(colors().soft) } else { button };
            if ui.add(button).on_hover_text(hint).clicked() {
                ui_state.piano_tool = tool;
            }
        }

        if has_string_layout {
            super::hairline_sep(ui);
            if theme::active_pill_button(
                ui,
                "Piano Roll",
                !ui_state.string_roll_mode,
                26.0,
            )
            .clicked()
            {
                ui_state.string_roll_mode = false;
            }
            if theme::active_pill_button(
                ui,
                "String Roll",
                ui_state.string_roll_mode,
                26.0,
            )
            .clicked()
            {
                ui_state.string_roll_mode = true;
            }

            if let Some(layout) = ui_state.project.tracks[ti].string_layout.clone() {
                let selected_label = match ui_state.string_midi_focus {
                    Some((focus_track, idx)) if focus_track == track_id => {
                        let ui_idx = usize::from(idx);
                        if let Some(&open) = layout.tuning.get(ui_idx) {
                            format!(
                                "String {} · {}",
                                layout.tuning.len() - ui_idx,
                                note_name(open)
                            )
                        } else {
                            "All strings".to_string()
                        }
                    }
                    _ => "All strings".to_string(),
                };
                egui::ComboBox::from_id_salt(("string_midi_focus_cb", track_id))
                    .width(136.0)
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(ui_state.string_midi_focus.is_none(), "All strings")
                            .clicked()
                        {
                            ui_state.string_midi_focus = None;
                        }
                        for (i, &open_pitch) in layout.tuning.iter().enumerate() {
                            let label = format!(
                                "String {} · {}",
                                layout.tuning.len() - i,
                                note_name(open_pitch)
                            );
                            let selected = ui_state.string_midi_focus == Some((track_id, i as u8));
                            if ui.selectable_label(selected, label).clicked() {
                                ui_state.string_midi_focus = Some((track_id, i as u8));
                            }
                        }
                    });
            }
        }

        super::hairline_sep(ui);

        // Quantize grid
        let grids = [(0.5, "1/8"), (0.25, "1/16"), (0.125, "1/32"), (1.0 / 3.0, "1/8T")];
        let grid_label = grids
            .iter()
            .find(|(g, _)| (*g - ui_state.quantize_grid).abs() < 0.01)
            .map(|(_, l)| *l)
            .unwrap_or("1/16");
        egui::ComboBox::from_id_salt("quantize_grid_cb")
            .width(68.0)
            .selected_text(grid_label)
            .show_ui(ui, |ui| {
                for (g, label) in grids {
                    if ui
                        .selectable_label((ui_state.quantize_grid - g).abs() < 0.01, label)
                        .clicked()
                    {
                        ui_state.quantize_grid = g;
                    }
                }
            });

        if theme::outline_button(ui, "Quantize", 26.0).clicked() {
            ui_state.checkpoint();
            let q = ui_state.quantize_grid.max(0.0625);
            let sel = ui_state.selected_note_indices.clone();
            let clip = &ui_state.project.tracks[ti].clips[ci];
            let (offset, length) = (clip.source_offset_beats, clip.length_beats);
            if let ClipContent::Midi { notes } =
                &mut ui_state.project.tracks[ti].clips[ci].content
            {
                for (idx, n) in notes.iter_mut().enumerate() {
                    if (sel.is_empty() || sel.contains(&idx)) && n.start_beat >= offset && n.start_beat < offset + length {
                        n.start_beat = offset + (((n.start_beat - offset) / q).round() * q).clamp(0.0, (length - 1e-6).max(0.0));
                    }
                }
                sort_notes_preserving_selection(notes, &mut ui_state.selected_note_indices);
            }
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }

        show_note_velocity(ui_state, ui, actions, ti, ci);
    });

    ui.add_space(6.0);

    ui.scope(|ui| {
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        ui.visuals_mut().clip_rect_margin = 0.0;
        if has_string_layout && ui_state.string_roll_mode {
            draw_string_roll_canvas(ui_state, ui, actions, track_id, ti, ci);
        } else {
            draw_piano_roll_canvas(ui_state, ui, audio, actions, track_id, ti, ci);
        }
    });
}

fn show_note_velocity(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    ti: usize,
    ci: usize,
) {
    let clip = &ui_state.project.tracks[ti].clips[ci];
    let ClipContent::Midi { notes } = &clip.content else {
        return;
    };
    let selected = ui_state.selected_note_indices.iter().find_map(|&index| notes.get(index));
    let Some(note) = selected else {
        ui.label(theme::text_regular("Velocity", 11.5, colors().muted));
        ui.add(egui::Slider::new(&mut ui_state.default_note_velocity, (1.0 / 127.0)..=1.0)
            .max_decimals(2))
            .on_hover_text("Velocity for new notes drawn in the roll");
        return;
    };
    let id = ui.make_persistent_id(("edit_note_velocity", clip.id));
    let mut velocity = (note.velocity * 127.0).round() as u8;
    ui.label(theme::text_regular("Selected Vel", 11.5, colors().muted));
    let response = ui.add_enabled(
        !clip.locked,
        egui::DragValue::new(&mut velocity)
            .range(1..=127)
            .clamp_existing_to_range(false)
            .update_while_editing(false),
    ).on_hover_text("Drag or click to type MIDI velocity for the selected notes (1–127)");
    let drag = response.dragged();
    let mut editing = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false) && drag;
    if response.changed() {
        if !editing {
            ui_state.checkpoint();
        }
        editing = drag;
        if let ClipContent::Midi { notes } = &mut ui_state.project.tracks[ti].clips[ci].content {
            for &index in &ui_state.selected_note_indices {
                if let Some(note) = notes.get_mut(index) {
                    note.velocity = f32::from(velocity) / 127.0;
                }
            }
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
    ui.data_mut(|data| data.insert_temp(id, editing));
}

fn note_velocity_colors(velocity: f32, selected: bool) -> (Color32, Stroke, Color32) {
    let velocity = velocity.clamp(0.0, 1.0);
    let fill: Color32 = egui::lerp(
        egui::Rgba::from(colors().tint)
            ..=egui::Rgba::from(colors().accent),
        velocity,
    ).into();
    let outline = if selected {
        Stroke::new(1.6_f32, colors().playhead)
    } else {
        Stroke::new(0.8_f32, fill.gamma_multiply(0.88))
    };
    let linear = egui::Rgba::from(fill);
    let luminance = linear.r() * 0.2126 + linear.g() * 0.7152 + linear.b() * 0.0722;
    let text = if luminance < 0.19 { Color32::WHITE } else { Color32::from_rgb(20, 22, 41) };
    (fill, outline, text)
}

#[derive(Clone, Debug)]
enum PianoNoteDragMode {
    Move {
        anchor_start: f64,
        anchor_pitch: u8,
        grab_beat_offset: f64,
        peers: Vec<(usize, u8, f64)>,
    },
    ResizeRight { anchor_start: f64 },
    ResizeLeft { anchor_end: f64 },
}

#[derive(Clone, Debug)]
struct PianoNoteDragState {
    clip_id: Uuid,
    note_idx: usize,
    mode: PianoNoteDragMode,
}

#[derive(Clone, Debug)]
struct PianoMarqueeState {
    clip_id: Uuid,
    origin: Pos2,
    current: Pos2,
    base_selection: std::collections::BTreeSet<usize>,
}

pub fn sort_notes_preserving_selection(
    notes: &mut Vec<Note>,
    selected: &mut std::collections::BTreeSet<usize>,
) {
    let mut tagged: Vec<(bool, Note)> = notes
        .drain(..)
        .enumerate()
        .map(|(i, n)| (selected.contains(&i), n))
        .collect();
    tagged.sort_by(|(_, a), (_, b)| {
        a.start_beat
            .total_cmp(&b.start_beat)
            .then_with(|| a.pitch.cmp(&b.pitch))
    });
    selected.clear();
    for (new_idx, (was_sel, n)) in tagged.into_iter().enumerate() {
        if was_sel {
            selected.insert(new_idx);
        }
        notes.push(n);
    }
}

fn draw_piano_roll_canvas(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    track_id: Uuid,
    ti: usize,
    ci: usize,
) {
    let key_col_w = 48.0;
    let ruler_h = 22.0;
    let clip_id = ui_state.project.tracks[ti].clips[ci].id;
    let clip_len = ui_state.project.tracks[ti].clips[ci].length_beats;
    let clip_start = ui_state.project.tracks[ti].clips[ci].start_beat;
    let bpb = ui_state.project.beats_per_bar().max(0.25);
    let beat_unit = 4.0 / f64::from(ui_state.project.time_signature[1].max(1));
    let roll_viewport = ui.available_rect_before_wrap();
    if let Some((_ptr, factor)) = super::consume_ctrl_wheel(ui, roll_viewport) {
        ui_state.piano_pixels_per_beat = (ui_state.piano_pixels_per_beat * factor).clamp(20.0, 220.0);
    }
    let ppb = ui_state.piano_pixels_per_beat.clamp(20.0, 220.0);
    let row_h = ui_state.piano_row_height.clamp(11.0, 24.0);
    let low = ui_state.piano_low_note.min(ui_state.piano_high_note);
    let high = ui_state.piano_high_note.max(low + 12).min(108);
    let num_rows = usize::from(high - low + 1);

    let source_offset = ui_state.project.tracks[ti].clips[ci].source_offset_beats;
    let mut notes = match &ui_state.project.tracks[ti].clips[ci].content {
        ClipContent::Midi { notes } => notes.iter().cloned().map(|mut n| { n.start_beat -= source_offset; n }).collect::<Vec<_>>(),
        _ => return,
    };
    let span_beats = clip_len.max(4.0);
    let total_w = (span_beats as f32 * ppb + key_col_w + 48.0).max(ui.available_width());
    let total_h = num_rows as f32 * row_h;
    let mut notes_modified = false;
    let focus_range = ui_state.active_string_midi_range().filter(|(t, ..)| *t == track_id);
    let max_roll_h = roll_viewport.intersect(ui.clip_rect()).height().max(0.0);

    let salt = ("piano_roll_scroll", ui_state.selected_clip);
    let scroll_id = ui.make_persistent_id(egui::Id::new(salt));
    let mut scroll = egui::ScrollArea::both().id_salt(salt);
    // Only adjust a previously unopened roll. Keep the user's scroll even after edits.
    if egui::scroll_area::State::load(ui.ctx(), scroll_id).is_none() {
        let visible_height = (max_roll_h - ruler_h - ui.spacing().scroll.bar_width).max(row_h);
        let mut pitches = notes.iter()
            .filter(|n| n.start_beat < clip_len && n.start_beat + n.length_beats > 0.0
                && (low..=high).contains(&n.pitch))
            .map(|n| n.pitch)
            .collect::<Vec<_>>();
        if let Some(&highest) = pitches.iter().max()
            && (f32::from(high - highest) + 1.0) * row_h > visible_height
        {
            let mid = pitches.len() / 2;
            let pitch = *pitches.select_nth_unstable(mid).1;
            let center = (f32::from(high - pitch) + 0.5) * row_h;
            scroll = scroll.vertical_scroll_offset((center - visible_height * 0.5).max(0.0));
        }
    }
    scroll
        .max_height(max_roll_h)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let (content_rect, _) = ui.allocate_exact_size(
                Vec2::new(total_w, total_h + ruler_h),
                Sense::hover(),
            );
            let canvas_rect = Rect::from_min_max(
                Pos2::new(content_rect.left(), content_rect.top() + ruler_h),
                content_rect.max,
            );
            let grid_left = canvas_rect.left() + key_col_w;
            let ruler_top = content_rect.top() + viewport.top();
            let ruler_rect = Rect::from_min_size(
                Pos2::new(content_rect.left(), ruler_top),
                Vec2::new(total_w, ruler_h),
            );
            let ruler_timeline = Rect::from_min_max(
                Pos2::new(grid_left, ruler_rect.top()),
                ruler_rect.max,
            );
            let mut visible_notes = canvas_rect.intersect(ui.clip_rect());
            visible_notes.min.y = visible_notes.top().max(ruler_rect.bottom());
            let resp = ui.interact(
                visible_notes,
                ui.id().with("piano_roll_notes"),
                Sense::click_and_drag(),
            );
            let ruler_sense = if audio.recording { Sense::hover() } else { Sense::click_and_drag() };
            let ruler = ui
                .interact(ruler_timeline, ui.id().with("piano_roll_ruler"), ruler_sense)
                .on_hover_text("Click or drag to set the playback and paste position · Alt ignores snap");
            if !audio.recording && (ruler.hovered() || ruler.dragged()) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            let clicked_ruler = ruler.clicked_by(egui::PointerButton::Primary);
            let dragging_ruler = ruler.dragged_by(egui::PointerButton::Primary);
            let mut playhead_beat = audio.position_beats;
            if (clicked_ruler || dragging_ruler)
                && let Some(pos) = ruler.interact_pointer_pos()
            {
                let relative_beat = f64::from((pos.x - grid_left) / ppb);
                let step = ui_state.quantize_grid.max(0.0625);
                let snap = ui_state.snap_enabled && !ui.input(|i| i.modifiers.alt);
                let beat = if snap { (relative_beat / step).round() * step } else { relative_beat };
                playhead_beat = clip_start + beat.clamp(0.0, clip_len);
                if clicked_ruler || (playhead_beat - audio.playback_start).abs() > 1e-6 {
                    actions.push(UiAction::SetPlaybackStart(playhead_beat));
                }
            }

            let p = ui.painter_at(visible_notes);
            p.rect_filled(canvas_rect, 0.0, colors().canvas);

            // Pitch rows + keyboard column
            for r in 0..num_rows {
                let pitch = high - r as u8;
                let y = canvas_rect.top() + r as f32 * row_h;
                let row_rect = Rect::from_min_size(
                    Pos2::new(canvas_rect.left() + key_col_w, y),
                    Vec2::new(canvas_rect.width() - key_col_w, row_h),
                );
                let is_black = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
                let in_focus = focus_range
                    .map(|(_, _, lo, hi)| (lo..=hi).contains(&pitch))
                    .unwrap_or(true);
                let bg = if !in_focus {
                    colors().raised
                } else if is_black {
                    if theme::is_light() { colors().side } else { colors().canvas }
                } else if theme::is_light() {
                    colors().panel
                } else {
                    colors().side
                };
                p.rect_filled(row_rect, 0.0, bg);
                p.line_segment(
                    [row_rect.left_bottom(), row_rect.right_bottom()],
                    Stroke::new(0.5_f32, colors().line),
                );

                // Piano key on left
                let key_rect = Rect::from_min_size(
                    Pos2::new(canvas_rect.left(), y),
                    Vec2::new(key_col_w, row_h),
                );
                let is_held = audio
                    .live_notes
                    .iter()
                    .any(|(t, n)| *t == track_id && *n == pitch)
                    || ui_state
                        .held_keyboard_notes
                        .values()
                        .any(|(t, n)| *t == track_id && *n == pitch);
                let key_fill = if is_held {
                    colors().accent
                } else if is_black {
                    colors().navy
                } else {
                    colors().panel
                };
                p.rect_filled(key_rect, 0.0, key_fill);
                p.rect_stroke(
                    key_rect,
                    0.0,
                    Stroke::new(0.5_f32, colors().edge),
                    StrokeKind::Inside,
                );
                if pitch.is_multiple_of(12) || row_h >= 14.0 {
                    p.text(
                        Pos2::new(key_rect.left() + 4.0, key_rect.center().y),
                        Align2::LEFT_CENTER,
                        note_name(pitch),
                        theme::font_mono(9.0),
                        if is_held {
                            colors().on_accent
                        } else if is_black {
                            Color32::WHITE
                        } else {
                            colors().secondary
                        },
                    );
                }
            }

            // Beat grid lines synced to Time Signature numerator & denominator
            let grid_step = ui_state.quantize_grid.max(0.125).min(beat_unit);
            let num_steps = (span_beats / grid_step).ceil() as usize + 2;
            for step in 0..=num_steps {
                let beat = step as f64 * grid_step;
                let x = canvas_rect.left() + key_col_w + beat as f32 * ppb;
                if x > canvas_rect.right() {
                    break;
                }
                let is_bar = ((beat / bpb) - (beat / bpb).round()).abs() * bpb < 1e-3;
                let is_beat = ((beat / beat_unit) - (beat / beat_unit).round()).abs() * beat_unit < 1e-3;
                let col = if is_bar {
                    colors().edge
                } else if is_beat {
                    colors().line
                } else {
                    colors().raised
                };
                p.line_segment(
                    [Pos2::new(x, canvas_rect.top()), Pos2::new(x, canvas_rect.bottom())],
                    Stroke::new(if is_bar { 1.0_f32 } else { 0.6_f32 }, col),
                );
            }

            // Draw notes
            let pointer_pos = ui.input(|i| i.pointer.latest_pos());
            let mut hit_note_rects: Vec<(usize, Rect)> = Vec::with_capacity(notes.len());
            for (idx, note) in notes.iter().enumerate() {
                let local_start = note.start_beat.max(0.0);
                let local_end = (note.start_beat + note.length_beats).min(clip_len);
                if local_end <= local_start { continue; }
                if note.pitch < low || note.pitch > high {
                    continue;
                }
                let row = usize::from(high - note.pitch);
                let nx = canvas_rect.left() + key_col_w + local_start as f32 * ppb;
                let nw = ((local_end - local_start) as f32 * ppb).max(1.0);
                let ny = canvas_rect.top() + row as f32 * row_h + 1.0;
                let rect = Rect::from_min_size(Pos2::new(nx, ny), Vec2::new(nw, (row_h - 2.0).max(4.0)));
                let selected = ui_state.selected_note_indices.contains(&idx);
                let (fill, outline, text) = note_velocity_colors(note.velocity, selected);
                p.rect_filled(rect, 3.0, fill);
                p.rect_stroke(rect, 3.0, outline, StrokeKind::Inside);
                if nw > 26.0 && row_h >= 12.0 {
                    p.text(
                        Pos2::new(rect.left() + 4.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        note_name(note.pitch),
                        theme::font_mono(9.0),
                        text,
                    );
                }
                hit_note_rects.push((idx, rect));
            }

            let ruler_painter = ui.painter_at(ruler_rect);
            ruler_painter.rect_filled(ruler_rect, 0.0, colors().raised);
            ruler_painter.line_segment(
                [ruler_rect.left_bottom(), ruler_rect.right_bottom()],
                Stroke::new(1.0_f32, colors().line),
            );
            let first_bar = ((f64::from((ui.clip_rect().left() - grid_left) / ppb).max(0.0)) / bpb)
                .floor() as usize;
            let last_bar = (f64::from((ui.clip_rect().right() - grid_left) / ppb).min(clip_len) / bpb)
                .floor().max(0.0) as usize;
            for bar in first_bar..=last_bar {
                let x = grid_left + (bar as f64 * bpb) as f32 * ppb;
                ruler_painter.line_segment(
                    [Pos2::new(x, ruler_rect.top() + 13.0), Pos2::new(x, ruler_rect.bottom())],
                    Stroke::new(1.0_f32, colors().edge),
                );
                ruler_painter.text(
                    Pos2::new(x + 4.0, ruler_rect.top() + 3.0),
                    Align2::LEFT_TOP,
                    (bar + 1).to_string(),
                    theme::font_mono(9.5),
                    colors().secondary,
                );
            }

            let rel_play = playhead_beat - clip_start;
            if (0.0..=clip_len).contains(&rel_play) {
                let px = grid_left + rel_play as f32 * ppb;
                p.line_segment(
                    [Pos2::new(px, canvas_rect.top()), Pos2::new(px, canvas_rect.bottom())],
                    Stroke::new(1.5_f32, colors().playhead),
                );
                ruler_painter.line_segment(
                    [Pos2::new(px, ruler_rect.top() + 11.0), Pos2::new(px, ruler_rect.bottom())],
                    Stroke::new(1.5_f32, colors().playhead),
                );
                ruler_painter.add(egui::Shape::convex_polygon(
                    vec![
                        Pos2::new(px - 5.0, ruler_rect.top() + 4.0),
                        Pos2::new(px + 5.0, ruler_rect.top() + 4.0),
                        Pos2::new(px, ruler_rect.top() + 12.0),
                    ],
                    colors().playhead,
                    Stroke::NONE,
                ));
            }

            // Note move, edge resize, and marquee selection state
            let drag_id = ui.make_persistent_id("piano_roll_note_drag");
            let marquee_id = ui.make_persistent_id("piano_roll_marquee");
            let arm_id = ui.make_persistent_id("piano_roll_marquee_arm");
            let mut note_drag = ui.data(|d| d.get_temp::<Option<PianoNoteDragState>>(drag_id).flatten());
            let mut marquee = ui.data(|d| d.get_temp::<Option<PianoMarqueeState>>(marquee_id).flatten());
            let mut armed: Option<(Pos2, f64)> = ui.data(|d| d.get_temp::<Option<(Pos2, f64)>>(arm_id).flatten());
            if !ui.input(|i| i.pointer.primary_down()) {
                armed = None;
            }
            let mut marquee_just_released = false;

            let press_pos = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| resp.interact_pointer_pos())
                .or(pointer_pos);
            let grid_clip_rect = Rect::from_min_max(
                Pos2::new(canvas_rect.left() + key_col_w, canvas_rect.top()),
                canvas_rect.max,
            );
            let find_note_near = |pos: Pos2| -> Option<(usize, Rect)> {
                hit_note_rects
                    .iter()
                    .rev()
                    .find(|(_, r)| r.contains(pos))
                    .copied()
                    .or_else(|| {
                        hit_note_rects
                            .iter()
                            .rev()
                            .find(|(_, r)| r.expand2(Vec2::new(5.0, 2.0)).contains(pos))
                            .copied()
                    })
            };
            let hit_note_edge = |rect: Rect, pos: Pos2| -> (bool, bool) {
                let inner_edge = (rect.width() * 0.28).clamp(3.0, 9.0).min(rect.width() * 0.36);
                let near_right = pos.x >= rect.right() - inner_edge;
                let near_left = !near_right && pos.x <= rect.left() + inner_edge;
                (near_left, near_right)
            };

            if note_drag.is_none()
                && marquee.is_none()
                && ui_state.piano_tool != PianoTool::Eraser
                && resp.hovered()
                && let Some(pos) = pointer_pos
                    && pos.x >= grid_clip_rect.left()
                        && let Some((_, rect)) = find_note_near(pos) {
                            let (near_left, near_right) = hit_note_edge(rect, pos);
                            if near_left || near_right {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                let ex = if near_left {
                                    rect.left() + 1.0
                                } else {
                                    rect.right() - 1.0
                                };
                                p.line_segment(
                                    [Pos2::new(ex, rect.top() + 1.0), Pos2::new(ex, rect.bottom() - 1.0)],
                                    Stroke::new(2.0_f32, Color32::WHITE),
                                );
                            } else if ui_state.piano_tool == PianoTool::Pointer {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                            }
                        }

            if note_drag.is_none() && marquee.is_none() && ui_state.piano_tool != PianoTool::Eraser {
                if resp.drag_started() {
                    if let Some(pos) = press_pos
                        && pos.x >= grid_clip_rect.left() {
                            if let Some((idx, rect)) = find_note_near(pos) {
                                let (near_left, near_right) = hit_note_edge(rect, pos);
                                if near_right || near_left {
                                    ui_state.selected_note_indices.clear();
                                    ui_state.selected_note_indices.insert(idx);
                                    ui_state.checkpoint();
                                    let mode = if near_right {
                                        PianoNoteDragMode::ResizeRight {
                                            anchor_start: notes[idx].start_beat,
                                        }
                                    } else {
                                        PianoNoteDragMode::ResizeLeft {
                                            anchor_end: notes[idx].start_beat + notes[idx].length_beats,
                                        }
                                    };
                                    note_drag = Some(PianoNoteDragState {
                                        clip_id,
                                        note_idx: idx,
                                        mode,
                                    });
                                    armed = None;
                                } else if ui_state.piano_tool == PianoTool::Pointer {
                                    if !ui_state.selected_note_indices.contains(&idx) {
                                        if !ui.input(|i| i.modifiers.shift) {
                                            ui_state.selected_note_indices.clear();
                                        }
                                        ui_state.selected_note_indices.insert(idx);
                                    }
                                    ui_state.checkpoint();
                                    let raw_b = ((pos.x - grid_clip_rect.left()) / ppb).max(0.0) as f64;
                                    let peers: Vec<(usize, u8, f64)> = ui_state
                                        .selected_note_indices
                                        .iter()
                                        .filter_map(|&i| notes.get(i).map(|n| (i, n.pitch, n.start_beat)))
                                        .collect();
                                    let mode = PianoNoteDragMode::Move {
                                        anchor_start: notes[idx].start_beat,
                                        anchor_pitch: notes[idx].pitch,
                                        grab_beat_offset: (raw_b - notes[idx].start_beat).max(0.0),
                                        peers,
                                    };
                                    note_drag = Some(PianoNoteDragState {
                                        clip_id,
                                        note_idx: idx,
                                        mode,
                                    });
                                    armed = None;
                                }
                            } else if ui_state.piano_tool == PianoTool::Pointer {
                                let base_selection = if ui.input(|i| i.modifiers.shift) {
                                    ui_state.selected_note_indices.clone()
                                } else {
                                    ui_state.selected_note_indices.clear();
                                    std::collections::BTreeSet::new()
                                };
                                marquee = Some(PianoMarqueeState {
                                    clip_id,
                                    origin: pos,
                                    current: pointer_pos.unwrap_or(pos),
                                    base_selection,
                                });
                                armed = None;
                            }
                        }
                } else if ui_state.piano_tool == PianoTool::Pointer && resp.is_pointer_button_down_on() {
                    if armed.is_none()
                        && let Some(p0) = press_pos
                            && grid_clip_rect.contains(p0) && find_note_near(p0).is_none() {
                                armed = Some((p0, ui.input(|i| i.time)));
                            }
                    if let Some((p0, t0)) = armed {
                        let now = ui.input(|i| i.time);
                        let dist = pointer_pos.map_or(0.0, |cur| cur.distance(p0));
                        if dist >= 3.0 || (now - t0) >= 0.22 {
                            let base_selection = if ui.input(|i| i.modifiers.shift) {
                                ui_state.selected_note_indices.clone()
                            } else {
                                ui_state.selected_note_indices.clear();
                                std::collections::BTreeSet::new()
                            };
                            marquee = Some(PianoMarqueeState {
                                clip_id,
                                origin: p0,
                                current: pointer_pos.unwrap_or(p0),
                                base_selection,
                            });
                            armed = None;
                        } else {
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(25));
                        }
                    }
                }
            }
            ui.data_mut(|d| d.insert_temp(arm_id, armed));

            if let Some(d) = note_drag.clone() {
                if d.clip_id == clip_id && d.note_idx < notes.len() {
                    if ui.input(|i| i.pointer.primary_down()) {
                        match d.mode {
                            PianoNoteDragMode::Move { .. } => {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            }
                            PianoNoteDragMode::ResizeLeft { .. }
                            | PianoNoteDragMode::ResizeRight { .. } => {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            }
                        }
                        if let Some(pos) = pointer_pos {
                            let raw_b = ((pos.x - grid_clip_rect.left()) / ppb).max(0.0) as f64;
                            let step = ui_state.quantize_grid.max(0.0625);
                            let snap_on = ui_state.snap_enabled && !ui.input(|i| i.modifiers.alt);
                            match &d.mode {
                                PianoNoteDragMode::Move {
                                    anchor_start,
                                    anchor_pitch,
                                    grab_beat_offset,
                                    peers,
                                } => {
                                    let raw_start = (raw_b - *grab_beat_offset).max(0.0);
                                    let new_anchor_start = if snap_on {
                                        (raw_start / step).round() * step
                                    } else {
                                        raw_start
                                    };
                                    let min_peer_start = peers
                                        .iter()
                                        .map(|(_, _, s)| *s)
                                        .fold(f64::INFINITY, f64::min);
                                    let mut delta_beats = new_anchor_start - *anchor_start;
                                    if min_peer_start.is_finite() {
                                        let last = peers.iter().map(|(_, _, start)| *start).fold(min_peer_start, f64::max);
                                        let earliest = min_peer_start.min(0.0);
                                        delta_beats = delta_beats.clamp(earliest - min_peer_start, (clip_len - 1e-6 - last).max(0.0));
                                    }

                                    let r = ((pos.y - canvas_rect.top()) / row_h).floor() as i32;
                                    let new_anchor_pitch = if r >= 0 && (r as usize) < num_rows {
                                        high - r as u8
                                    } else {
                                        *anchor_pitch
                                    };
                                    let raw_dp = i32::from(new_anchor_pitch) - i32::from(*anchor_pitch);
                                    let min_peer_p = peers
                                        .iter()
                                        .map(|(_, p, _)| i32::from(*p))
                                        .min()
                                        .unwrap_or(i32::from(*anchor_pitch));
                                    let max_peer_p = peers
                                        .iter()
                                        .map(|(_, p, _)| i32::from(*p))
                                        .max()
                                        .unwrap_or(i32::from(*anchor_pitch));
                                    let delta_pitch = raw_dp.clamp(-min_peer_p, 127 - max_peer_p);

                                    let previous_pitch = notes[d.note_idx].pitch;
                                    for &(peer_idx, orig_pitch, orig_start) in peers {
                                        if let Some(note) = notes.get_mut(peer_idx) {
                                            let pitch = (i32::from(orig_pitch) + delta_pitch) as u8;
                                            let start_beat = (orig_start + delta_beats).max(-source_offset);
                                            if note.pitch != pitch || note.start_beat != start_beat {
                                                note.pitch = pitch;
                                                note.start_beat = start_beat;
                                                notes_modified = true;
                                            }
                                        }
                                    }
                                    let anchor = &notes[d.note_idx];
                                    if anchor.pitch != previous_pitch {
                                        actions.push(UiAction::AuditionNote {
                                            track: track_id,
                                            note: anchor.pitch,
                                            velocity: anchor.velocity,
                                        });
                                    }
                                }
                                PianoNoteDragMode::ResizeRight { anchor_start } => {
                                    let min_len = if snap_on { step.min(0.25) } else { 0.0625 };
                                    let raw_end = raw_b.max(*anchor_start + min_len);
                                    let end_b = if snap_on {
                                        ((raw_end / step).round() * step).max(*anchor_start + min_len)
                                    } else {
                                        raw_end
                                    };
                                    notes[d.note_idx].length_beats = (end_b.min(clip_len) - *anchor_start).max(1e-6);
                                    notes_modified = true;
                                }
                                PianoNoteDragMode::ResizeLeft { anchor_end } => {
                                    let min_len = if snap_on { step.min(0.25) } else { 0.0625 };
                                    let max_start = (*anchor_end - min_len).max(0.0);
                                    let new_start = if snap_on {
                                        (raw_b / step).round() * step
                                    } else {
                                        raw_b
                                    }
                                    .clamp(0.0, max_start);
                                    notes[d.note_idx].start_beat = new_start;
                                    notes[d.note_idx].length_beats = (*anchor_end - new_start).max(0.0625);
                                    notes_modified = true;
                                }
                            }
                        }
                    } else {
                        sort_notes_preserving_selection(
                            &mut notes,
                            &mut ui_state.selected_note_indices,
                        );
                        notes_modified = true;
                        note_drag = None;
                    }
                } else {
                    note_drag = None;
                }
            }
            ui.data_mut(|d| d.insert_temp(drag_id, note_drag));

            if let Some(mut mq) = marquee {
                if mq.clip_id == clip_id && ui.input(|i| i.pointer.primary_down()) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    if let Some(pos) = pointer_pos {
                        mq.current = Pos2::new(
                            pos.x.clamp(grid_clip_rect.left(), grid_clip_rect.right()),
                            pos.y.clamp(grid_clip_rect.top(), grid_clip_rect.bottom()),
                        );
                    }
                    let sel_rect = Rect::from_two_pos(mq.origin, mq.current);
                    p.rect_filled(sel_rect, 2.0, colors().accent.gamma_multiply(0.16));
                    p.rect_stroke(
                        sel_rect,
                        2.0,
                        Stroke::new(1.2_f32, colors().accent),
                        StrokeKind::Inside,
                    );
                    ui_state.selected_note_indices = mq.base_selection.clone();
                    for (idx, nrect) in &hit_note_rects {
                        if nrect.intersects(sel_rect) {
                            ui_state.selected_note_indices.insert(*idx);
                        }
                    }
                    marquee = Some(mq);
                } else {
                    marquee_just_released = true;
                    marquee = None;
                }
            }
            ui.data_mut(|d| d.insert_temp(marquee_id, marquee));

            // Piano key audition & single-click actions
            if resp.clicked() && !marquee_just_released
                && let Some(pos) = resp.interact_pointer_pos() {
                    if pos.x < canvas_rect.left() + key_col_w {
                        let r = ((pos.y - canvas_rect.top()) / row_h).floor() as i32;
                        if r >= 0 && (r as usize) < num_rows {
                            let pitch = high - r as u8;
                            actions.push(UiAction::AuditionNote {
                                track: track_id,
                                note: pitch,
                                velocity: ui_state.default_note_velocity,
                            });
                        }
                    } else {
                        let clicked_note = hit_note_rects
                            .iter()
                            .rev()
                            .find(|(_, r)| r.contains(pos))
                            .map(|(i, _)| *i);
                        match ui_state.piano_tool {
                            PianoTool::Pointer | PianoTool::Pencil => {
                                if let Some(idx) = clicked_note {
                                    if ui.input(|i| i.modifiers.shift) {
                                        if !ui_state.selected_note_indices.remove(&idx) {
                                            ui_state.selected_note_indices.insert(idx);
                                        }
                                    } else {
                                        ui_state.selected_note_indices.clear();
                                        ui_state.selected_note_indices.insert(idx);
                                    }
                                    let p_note = notes[idx].pitch;
                                    actions.push(UiAction::AuditionNote {
                                        track: track_id,
                                        note: p_note,
                                        velocity: notes[idx].velocity,
                                    });
                                } else if ui_state.piano_tool == PianoTool::Pencil || resp.double_clicked() {
                                    let r = ((pos.y - canvas_rect.top()) / row_h).floor() as i32;
                                    if r >= 0 && (r as usize) < num_rows {
                                        let pitch = high - r as u8;
                                        let raw_beat = ((pos.x - canvas_rect.left() - key_col_w) / ppb).max(0.0) as f64;
                                        let step = ui_state.quantize_grid.max(0.125);
                                        let start_beat = if ui_state.snap_enabled {
                                            (raw_beat / step).floor() * step
                                        } else {
                                            raw_beat
                                        };
                                        if start_beat >= clip_len { return; }
                                        ui_state.checkpoint();
                                        let new_idx = notes.len();
                                        notes.push(Note {
                                            pitch,
                                            start_beat,
                                            length_beats: step.min(clip_len - start_beat),
                                            velocity: ui_state.default_note_velocity,
                                            string_position: None,
                                        });
                                        ui_state.selected_note_indices.clear();
                                        ui_state.selected_note_indices.insert(new_idx);
                                        sort_notes_preserving_selection(
                                            &mut notes,
                                            &mut ui_state.selected_note_indices,
                                        );
                                        notes_modified = true;
                                        actions.push(UiAction::AuditionNote {
                                            track: track_id,
                                            note: pitch,
                                            velocity: ui_state.default_note_velocity,
                                        });
                                    }
                                } else if !ui.input(|i| i.modifiers.shift) {
                                    ui_state.selected_note_indices.clear();
                                }
                            }
                            PianoTool::Eraser => {
                                if let Some(idx) = clicked_note {
                                    ui_state.checkpoint();
                                    notes.remove(idx);
                                    ui_state.selected_note_indices = ui_state
                                        .selected_note_indices
                                        .iter()
                                        .filter_map(|&s| {
                                            if s == idx {
                                                None
                                            } else if s > idx {
                                                Some(s - 1)
                                            } else {
                                                Some(s)
                                            }
                                        })
                                        .collect();
                                    notes_modified = true;
                                }
                            }
                        }
                    }
                }
            if resp.secondary_clicked()
                && let Some(pos) = resp.interact_pointer_pos()
                    && let Some(idx) = hit_note_rects
                        .iter()
                        .rev()
                        .find(|(_, r)| r.contains(pos))
                        .map(|(i, _)| *i)
                    {
                        ui_state.checkpoint();
                        notes.remove(idx);
                        ui_state.selected_note_indices = ui_state
                            .selected_note_indices
                            .iter()
                            .filter_map(|&s| {
                                if s == idx {
                                    None
                                } else if s > idx {
                                    Some(s - 1)
                                } else {
                                    Some(s)
                                }
                            })
                            .collect();
                        notes_modified = true;
                    }
        });

    if notes_modified {
        if let ClipContent::Midi { notes: dst } =
            &mut ui_state.project.tracks[ti].clips[ci].content
        {
            for n in &mut notes { n.start_beat += source_offset; }
            *dst = notes;
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

fn draw_string_roll_canvas(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    track_id: Uuid,
    ti: usize,
    ci: usize,
) {
    let Some(layout) = ui_state.project.tracks[ti].string_layout.clone() else {
        return;
    };
    let num_strings = layout.tuning.len();
    let clip_len = ui_state.project.tracks[ti].clips[ci].length_beats;
    let roll_viewport = ui.available_rect_before_wrap();
    if let Some((_ptr, factor)) = super::consume_ctrl_wheel(ui, roll_viewport) {
        ui_state.piano_pixels_per_beat = (ui_state.piano_pixels_per_beat * factor).clamp(20.0, 220.0);
    }
    let ppb = ui_state.piano_pixels_per_beat.clamp(20.0, 220.0);
    let label_w = 104.0;
    let row_h = 26.0;
    let total_w = (clip_len as f32 * ppb + label_w + 48.0).max(ui.available_width());
    let total_h = (num_strings as f32 * row_h).max(110.0);

    let source_offset = ui_state.project.tracks[ti].clips[ci].source_offset_beats;
    let mut notes = match &ui_state.project.tracks[ti].clips[ci].content {
        ClipContent::Midi { notes } => notes.iter().cloned().map(|mut n| { n.start_beat -= source_offset; n }).collect::<Vec<_>>(),
        _ => return,
    };
    let mut modified = false;

    let max_str_h = roll_viewport.intersect(ui.clip_rect()).height().max(0.0);
    egui::ScrollArea::both()
        .id_salt(("string_roll_scroll", ui_state.selected_clip))
        .max_height(max_str_h)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let (canvas_rect, resp) = ui.allocate_exact_size(
                Vec2::new(total_w, total_h),
                Sense::click(),
            );
            let p = ui.painter_at(canvas_rect);
            p.rect_filled(canvas_rect, 0.0, colors().canvas);

            for display_row in 0..num_strings {
                let phys_idx = num_strings - 1 - display_row;
                let open_pitch = layout.tuning[phys_idx];
                let y = canvas_rect.top() + display_row as f32 * row_h;
                let is_focused = ui_state.string_midi_focus == Some((track_id, phys_idx as u8));
                let row_rect = Rect::from_min_size(
                    Pos2::new(canvas_rect.left() + label_w, y),
                    Vec2::new(canvas_rect.width() - label_w, row_h),
                );
                p.rect_filled(
                    row_rect,
                    0.0,
                    if is_focused {
                        colors().soft
                    } else {
                        colors().panel
                    },
                );
                // String wire line
                p.line_segment(
                    [
                        Pos2::new(row_rect.left(), row_rect.center().y),
                        Pos2::new(row_rect.right(), row_rect.center().y),
                    ],
                    Stroke::new(1.0 + phys_idx as f32 * 0.25, colors().edge),
                );

                // Left string header
                let hdr_rect = Rect::from_min_size(
                    Pos2::new(canvas_rect.left(), y),
                    Vec2::new(label_w, row_h),
                );
                p.rect_filled(
                    hdr_rect,
                    0.0,
                    if is_focused {
                        colors().tint
                    } else {
                        colors().side
                    },
                );
                p.rect_stroke(
                    hdr_rect,
                    0.0,
                    Stroke::new(0.8_f32, colors().line),
                    StrokeKind::Inside,
                );
                p.text(
                    Pos2::new(hdr_rect.left() + 8.0, hdr_rect.center().y),
                    Align2::LEFT_CENTER,
                    format!("S{} · {}", display_row + 1, note_name(open_pitch)),
                    theme::font_semibold(11.0),
                    colors().text,
                );
            }

            // Draw notes placed onto strings
            for (idx, note) in notes.iter().enumerate() {
                let local_start = note.start_beat.max(0.0);
                let local_end = (note.start_beat + note.length_beats).min(clip_len);
                if local_end <= local_start { continue; }
                let (phys_idx, fret) = if let Some(sp) = note.string_position {
                    (usize::from(sp.string).min(num_strings.saturating_sub(1)), sp.fret)
                } else {
                    // Best fit string
                    let mut best = (0usize, 0u8);
                    let mut best_fret = u8::MAX;
                    for (si, &open) in layout.tuning.iter().enumerate() {
                        if note.pitch >= open {
                            let fret = note.pitch - open;
                            if fret <= STRING_ROLL_MAX_FRET && fret < best_fret {
                                best_fret = fret;
                                best = (si, fret);
                            }
                        }
                    }
                    best
                };
                let display_row = num_strings - 1 - phys_idx;
                let nx = canvas_rect.left() + label_w + local_start as f32 * ppb;
                let nw = ((local_end - local_start) as f32 * ppb).max(1.0);
                let ny = canvas_rect.top() + display_row as f32 * row_h + 4.0;
                let rect = Rect::from_min_size(Pos2::new(nx, ny), Vec2::new(nw, row_h - 8.0));
                let sel = ui_state.selected_note_indices.contains(&idx);
                let (fill, outline, text) = note_velocity_colors(note.velocity, sel);
                p.rect_filled(rect, 4.0, fill);
                p.rect_stroke(rect, 4.0, outline, StrokeKind::Inside);
                p.text(
                    Pos2::new(rect.left() + 6.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    format!("{fret}"),
                    theme::font_mono(10.5),
                    text,
                );
            }

            if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
                    && pos.x >= canvas_rect.left() + label_w && ui_state.piano_tool != PianoTool::Eraser {
                        let display_row = ((pos.y - canvas_rect.top()) / row_h).floor() as usize;
                        if display_row < num_strings {
                            let phys_idx = num_strings - 1 - display_row;
                            let open = layout.tuning[phys_idx];
                            let step = ui_state.quantize_grid.max(0.25);
                            let beat = (((pos.x - canvas_rect.left() - label_w) / ppb).max(0.0) as f64 / step).floor() * step;
                            if beat >= clip_len { return; }
                            ui_state.checkpoint();
                            notes.push(Note {
                                pitch: open,
                                start_beat: beat,
                                length_beats: step.min(clip_len - beat),
                                velocity: ui_state.default_note_velocity,
                                string_position: Some(crate::strings::StringPosition {
                                    string: phys_idx as u8,
                                    fret: 0,
                                }),
                            });
                            notes.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
                            modified = true;
                        }
                    }
        });

    if modified {
        if let ClipContent::Midi { notes: dst } =
            &mut ui_state.project.tracks[ti].clips[ci].content
        {
            for n in &mut notes { n.start_beat += source_offset; }
            *dst = notes;
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

fn apply_audio_clip_fields(clip: &mut crate::model::Clip, start: f64, length: f64, offset: f64, locked: bool) {
    if !clip.locked {
        clip.start_beat = start;
        clip.length_beats = length;
        clip.source_offset_beats = offset;
    }
    clip.locked = locked;
}

fn audio_clip_beat_field(value: &mut f64, minimum: f64) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .speed(0.25)
        .range(minimum..=f64::from(u32::MAX))
        .clamp_existing_to_range(false)
}

#[cfg(test)]
#[test]
fn unlocking_audio_does_not_apply_edits_from_a_locked_frame() {
    let mut clip = crate::model::Clip::midi("geometry", 1.0, 2.0, vec![]);
    clip.locked = true;
    apply_audio_clip_fields(&mut clip, 7.0, 9.5, 3.0, false);
    assert_eq!((clip.start_beat, clip.length_beats, clip.source_offset_beats), (1.0, 2.0, 0.0));
    apply_audio_clip_fields(&mut clip, 7.0, 9.5, 3.0, false);
    assert_eq!((clip.start_beat, clip.length_beats, clip.source_offset_beats), (7.0, 9.5, 3.0));
}

fn show_audio_clip_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    ti: usize,
    ci: usize,
) {
    let clip = ui_state.project.tracks[ti].clips[ci].clone();
    let duration = ui_state.project.seconds_between(clip.start_beat, clip.end_beat());
    let peaks = widgets::clip_waveform_peaks(&clip, ui_state.project.bpm, duration);

    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(&clip.name, 13.0, colors().text));
        ui.label(theme::text_mono(
            format!("• Duration {:.2}s  • Length {:.1} beats", duration, clip.length_beats),
            11.5,
            colors().muted,
        ));
    });
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!audio.recording, egui::Button::new("Detect Tempo…")).clicked() {
            actions.push(UiAction::DetectTempo { clip: clip.id });
        }
        if ui.add_enabled(!clip.locked && !audio.recording && !ui_state.tempo_fit_pending, egui::Button::new("Fit to Tempo…")).clicked() {
            super::open_tempo_fit(ui_state, &clip);
        }
        if theme::outline_button(
            ui,
            &format!("{} AI Stem Separation", phosphor::regular::WAVEFORM),
            26.0,
        ).clicked() {
            ui_state.separation_dialog.source_clip = Some(clip.id);
            ui_state.separation_dialog.open = true;
        }
        if theme::outline_button(
            ui,
            &format!("{} Audio → MIDI", phosphor::regular::PIANO_KEYS),
            26.0,
        ).clicked() {
            ui_state.transcription_dialog.source_clip = Some(clip.id);
            ui_state.transcription_dialog.open = true;
        }
    });

    ui.add_space(6.0);
    let mut locked = clip.locked;
    let mut start_beat = clip.start_beat;
    let mut length_beats = clip.length_beats;
    let mut offset_beats = clip.source_offset_beats;
    let mut changed = false;

    ui.horizontal(|ui| {
        ui.label(theme::text_regular("Start (beats):", 11.5, colors().secondary));
        if ui
            .add_enabled(!clip.locked, audio_clip_beat_field(&mut start_beat, 0.0))
            .changed()
        {
            changed = true;
        }
        ui.label(theme::text_regular("Length:", 11.5, colors().secondary));
        if ui
            .add_enabled(!clip.locked, audio_clip_beat_field(&mut length_beats, 0.25))
            .changed()
        {
            changed = true;
        }
        ui.label(theme::text_regular("Offset:", 11.5, colors().secondary));
        if ui
            .add_enabled(!clip.locked, audio_clip_beat_field(&mut offset_beats, 0.0))
            .changed()
        {
            changed = true;
        }
        if ui.checkbox(&mut locked, "Lock Clip").changed() {
            changed = true;
        }
    });

    if changed {
        ui_state.checkpoint();
        let c = &mut ui_state.project.tracks[ti].clips[ci];
        apply_audio_clip_fields(c, start_beat, length_beats, offset_beats, locked);
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }

    show_audio_clip_levels(ui_state, ui, actions, clip.id, audio.recording);
    ui.add_space(8.0);
    let avail = ui.available_size();
    let (wave_rect, _) = ui.allocate_exact_size(
        Vec2::new(avail.x.max(200.0), avail.y.max(70.0)),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(wave_rect, 8.0, colors().side);
    ui.painter().rect_stroke(
        wave_rect,
        8.0,
        Stroke::new(1.0_f32, colors().line),
        StrokeKind::Inside,
    );
    widgets::draw_waveform_peaks_preview(
        ui.painter(),
        wave_rect.shrink(8.0),
        peaks,
        colors().cyan,
    );
}

fn show_audio_clip_levels(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    clip_id: Uuid,
    recording: bool,
) {
    use crate::clip_audio::{AudioClipEdit, ClipFade};
    let Some(clip) = ui_state.project.find_clip(clip_id) else { return };
    let allowed = !clip.locked && !recording;
    let span = ui_state.project.clip_audio_span(clip);
    let duration_ms = (span[1] - span[0]) * 1000.0;
    let mut edit = clip.audio_edit;
    let can_crossfade = ui_state.project.audio_crossfade_previous(clip_id).is_some();
    let mut changed = false;
    let mut checkpoint = false;
    let mut crossfade = false;
    ui.push_id(("clip_gain_fades", clip_id), |ui| {
        ui.add_enabled_ui(allowed, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut read = |response: egui::Response| {
                    changed |= response.changed();
                    checkpoint |= response.drag_started() || (response.changed() && !response.dragged());
                    response.changed()
                };
                read(ui.add(egui::DragValue::new(&mut edit.gain_db)
                    .prefix("Clip Gain ").suffix(" dB").speed(0.1)
                    .range(AudioClipEdit::MIN_GAIN_DB..=AudioClipEdit::MAX_GAIN_DB)));
                let mut fade_in_ms = edit.fade_in.map_or(0.0, |fade| fade.visible_seconds(span) * 1000.0);
                if read(ui.add(egui::DragValue::new(&mut fade_in_ms)
                    .prefix("Fade In ").suffix(" ms").speed(1.0).range(0.0..=duration_ms))) {
                    edit.fade_in = ClipFade::new(span[0], span[0] + fade_in_ms / 1000.0);
                }
                let mut fade_out_ms = edit.fade_out.map_or(0.0, |fade| fade.visible_seconds(span) * 1000.0);
                if read(ui.add(egui::DragValue::new(&mut fade_out_ms)
                    .prefix("Fade Out ").suffix(" ms").speed(1.0).range(0.0..=duration_ms))) {
                    edit.fade_out = ClipFade::new(span[1] - fade_out_ms / 1000.0, span[1]);
                }
                crossfade = ui.add_enabled(can_crossfade, egui::Button::new("Crossfade with previous"))
                    .on_disabled_hover_text("Overlap two unlocked audio clips on this track")
                    .clicked();
                if !edit.is_default() && ui.button("Reset gain & fades").clicked() {
                    edit = AudioClipEdit::default();
                    changed = true;
                    checkpoint = true;
                }
            });
        });
    });
    if checkpoint {
        ui_state.checkpoint();
    }
    if changed {
        ui_state.project.find_clip_mut(clip_id).unwrap().audio_edit = edit;
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
    if crossfade {
        super::crossfade_clip(ui_state, clip_id, actions);
    }
}

fn show_idea_clip_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    track_id: Uuid,
    ti: usize,
    ci: usize,
) {
    let clip = ui_state.project.tracks[ti].clips[ci].clone();
    let role = ui_state.project.tracks[ti]
        .role
        .clone()
        .unwrap_or_else(|| "Melody".to_string());
    let idea_role = IdeaRole::classify(&role);
    let mut settings = ui_state.project.ensure_raw_idea(clip.id).settings.clone();
    let busy_audio = audio.recording || audio.analysis_pending;
    show_audio_clip_levels(ui_state, ui, actions, clip.id, audio.recording);

    let (cached_summary, has_cached, cached_fresh) = {
        let sig = source_signature(&ui_state.project, &clip, &role);
        if let Some(a) = ui_state
            .project
            .raw_idea(clip.id)
            .and_then(|r| r.analysis.as_ref())
        {
            let fresh = a.detector_version == DETECTOR_VERSION && a.signature == sig;
            (
                Some((
                    a.notes.len(),
                    a.phrases.len(),
                    a.raw_notes.len(),
                    a.confidence,
                    a.warnings.clone(),
                )),
                true,
                fresh,
            )
        } else if let Some(a) = audio.analysis.as_ref().filter(|a| a.track == track_id) {
            (
                Some((a.notes.len(), 0, a.notes.len(), a.confidence, a.warnings.clone())),
                false,
                false,
            )
        } else {
            (None, false, false)
        }
    };

    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} Idea Clip: {}", phosphor::regular::SPARKLE, clip.name),
            13.0,
            colors().text,
        ));
        super::hairline_sep(ui);

        ui.label(theme::text_regular("Role:", 11.5, colors().muted));
        let mut selected_role = role.clone();
        ui.add_enabled_ui(!settings.locked && !busy_audio, |ui| {
            egui::ComboBox::from_id_salt(("idea_role_cb", clip.id))
                .width(126.0)
                .selected_text(&role)
                .show_ui(ui, |ui| {
                    for preset in IDEA_ROLE_PRESETS {
                        if ui
                            .selectable_label(role.eq_ignore_ascii_case(preset), preset)
                            .clicked()
                        {
                            selected_role = preset.to_string();
                        }
                    }
                });
        });
        if selected_role != role {
            ui_state.checkpoint();
            ui_state.project.tracks[ti].role = Some(selected_role);
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
        if !idea_role.supports_pitch()
            && theme::outline_button(ui, "Open Rhythm Tab", 26.0)
                .on_hover_text("Drum / beatbox roles use the Rhythm tab for onset & hit-class extraction.")
                .clicked()
        {
            ui_state.project.rhythm_settings.source = Some(clip.id);
            ui_state.bottom_tab = BottomTab::Rhythm;
            ui_state.show_bottom_dock = true;
        }
        super::hairline_sep(ui);

        if audio.analysis_pending {
            ui.spinner();
            if theme::outline_button(ui, "Cancel Analysis", 28.0).clicked() {
                actions.push(UiAction::CancelAnalysis);
            }
        } else if theme::primary_button(ui, "Analyze Idea", 28.0).clicked() {
            actions.push(UiAction::AnalyzeIdea { track: track_id });
        }

        ui.add_enabled_ui(!settings.locked && cached_fresh && !busy_audio, |ui| {
            if theme::outline_button(ui, "Re-interpret", 28.0).clicked() {
                actions.push(UiAction::ReinterpretIdea { source: clip.id });
            }
        });

        let target = ui_state.idea_audition_track();
        let previewing_raw = audio
            .idea_preview
            .is_some_and(|p| p.source == clip.id && p.mode == IdeaPreviewMode::Raw);
        let previewing_interp = audio
            .idea_preview
            .is_some_and(|p| p.source == clip.id && p.mode == IdeaPreviewMode::Interpreted);

        if previewing_raw {
            if theme::active_pill_button(ui, "Stop Raw", true, 28.0).clicked() {
                actions.push(UiAction::StopIdeaPreview);
            }
        } else if theme::outline_button(ui, "Preview Raw", 28.0).clicked() {
            actions.push(UiAction::PreviewIdea {
                source: clip.id,
                mode: IdeaPreviewMode::Raw,
                target: None,
            });
        }

        if previewing_interp {
            if theme::active_pill_button(ui, "Stop Interpreted", true, 28.0).clicked() {
                actions.push(UiAction::StopIdeaPreview);
            }
        } else if theme::outline_button(ui, "Preview Interpreted", 28.0).clicked() {
            actions.push(UiAction::PreviewIdea {
                source: clip.id,
                mode: IdeaPreviewMode::Interpreted,
                target,
            });
        }

        if theme::primary_button(ui, "Apply to MIDI", 28.0).clicked() {
            actions.push(UiAction::ApplyIdeaInterpretation { track: track_id });
        }

        super::hairline_sep(ui);
        let preview_label = target
            .and_then(|id| ui_state.project.find_track(id))
            .map(|t| t.name.clone())
            .unwrap_or_else(|| "Default Synth".to_string());
        let midi_tracks: Vec<(Uuid, String)> = ui_state
            .project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Midi && t.has_pitched_instrument())
            .map(|t| (t.id, t.name.clone()))
            .collect();
        egui::ComboBox::from_id_salt(("idea_preview_inst_cb", track_id))
            .width(128.0)
            .selected_text(format!("Inst: {preview_label}"))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(target.is_none(), "Default Synth")
                    .clicked()
                {
                    ui_state.idea_audition = None;
                }
                for (tid, tname) in &midi_tracks {
                    if ui
                        .selectable_label(target == Some(*tid), tname)
                        .clicked()
                    {
                        ui_state.prepare_idea_preview_instrument(track_id, *tid);
                    }
                }
            });
        let vst_insts: Vec<&UiPlugin> = audio.plugins.iter().filter(|p| !p.is_effect).collect();
        if !vst_insts.is_empty() {
            ui.menu_button("+ VST Preview", |ui| {
                for plug in vst_insts {
                    if ui.button(&plug.name).clicked() {
                        actions.push(UiAction::AddIdeaPreviewInstrument {
                            idea: track_id,
                            plugin: PluginRef {
                                path: plug.path.clone(),
                                class_id: plug.class_id.clone(),
                                name: plug.name.clone(),
                                state: Vec::new(),
                                parameters: Default::default(),
                            },
                        });
                        ui.close();
                    }
                }
            });
        }
    });

    ui.add_space(6.0);

    // Settings row: whole-take lock, interpretation strength, Pretty scale/key/grid, pitch/rhythm locks, section link
    let mut lock_toggled = None;
    let mut section_changed = false;
    let mut interp_changed = false;
    let was_locked = settings.locked;

    ui.horizontal_wrapped(|ui| {
        let mut locked_val = settings.locked;
        if ui
            .checkbox(&mut locked_val, "Lock Take")
            .on_hover_text("Freeze interpreted notes, phrases, and role against reinterpretation or edits")
            .changed()
        {
            lock_toggled = Some(locked_val);
        }

        super::hairline_sep(ui);
        ui.add_enabled_ui(!was_locked && !busy_audio, |ui| {
            ui.label(theme::text_regular("Strength:", 11.5, colors().muted));
            for (st, lbl) in [
                (InterpretationStrength::Exact, "Exact"),
                (InterpretationStrength::Balanced, "Balanced"),
                (InterpretationStrength::Loose, "Loose"),
                (InterpretationStrength::Pretty, "Pretty"),
            ] {
                if theme::active_pill_button(ui, lbl, settings.strength == st, 24.0).clicked() {
                    settings.strength = st;
                    interp_changed = true;
                }
            }

            if settings.strength == InterpretationStrength::Pretty {
                super::hairline_sep(ui);
                egui::ComboBox::from_id_salt(("pretty_scale_cb", clip.id))
                    .width(134.0)
                    .selected_text(settings.pretty.scale.name())
                    .show_ui(ui, |ui| {
                        for s in PrettyScale::ALL {
                            if ui.selectable_label(settings.pretty.scale == s, s.name()).clicked() {
                                settings.pretty.scale = s;
                                interp_changed = true;
                            }
                        }
                    });
                if matches!(settings.pretty.scale, PrettyScale::Major | PrettyScale::Minor) {
                    let key_idx = settings.pretty.key % 12;
                    egui::ComboBox::from_id_salt(("pretty_key_cb", clip.id))
                        .width(62.0)
                        .selected_text(format!("Key {}", pitch_class_name(key_idx)))
                        .show_ui(ui, |ui| {
                            for k in 0..12u8 {
                                if ui
                                    .selectable_label(key_idx == k, pitch_class_name(k))
                                    .clicked()
                                {
                                    settings.pretty.key = k;
                                    interp_changed = true;
                                }
                            }
                        });
                }
                egui::ComboBox::from_id_salt(("pretty_grid_cb", clip.id))
                    .width(62.0)
                    .selected_text(settings.pretty.grid.name())
                    .show_ui(ui, |ui| {
                        for g in PrettyGrid::ALL {
                            if ui.selectable_label(settings.pretty.grid == g, g.name()).clicked() {
                                settings.pretty.grid = g;
                                interp_changed = true;
                            }
                        }
                    });
                if ui.checkbox(&mut settings.pretty.simplify, "Simplify").changed() {
                    interp_changed = true;
                }
                if ui
                    .checkbox(&mut settings.pretty.normalize_velocity, "Normalize Vel")
                    .changed()
                {
                    interp_changed = true;
                }
            }

            super::hairline_sep(ui);
            if ui.checkbox(&mut settings.lock_pitch, "Lock Pitch").changed() {
                interp_changed = true;
            }
            if ui.checkbox(&mut settings.lock_rhythm, "Lock Rhythm").changed() {
                interp_changed = true;
            }

            super::hairline_sep(ui);
            ui.label(theme::text_regular("Section:", 11.5, colors().muted));
            let sec_label = settings
                .section
                .and_then(|sid| ui_state.project.sections.iter().find(|s| s.id == sid))
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "None".to_string());
            egui::ComboBox::from_id_salt(("idea_section_cb", clip.id))
                .width(110.0)
                .selected_text(sec_label)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(settings.section.is_none(), "None").clicked() {
                        settings.section = None;
                        section_changed = true;
                    }
                    for sec in &ui_state.project.sections {
                        if ui
                            .selectable_label(settings.section == Some(sec.id), &sec.name)
                            .clicked()
                        {
                            settings.section = Some(sec.id);
                            section_changed = true;
                        }
                    }
                });
        });
    });

    if let Some(new_locked) = lock_toggled {
        ui_state.checkpoint();
        ui_state.project.ensure_raw_idea(clip.id).settings.locked = new_locked;
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    } else if !was_locked && (interp_changed || section_changed) {
        ui_state.checkpoint();
        ui_state.project.ensure_raw_idea(clip.id).settings = settings.clone();
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
        if interp_changed && cached_fresh {
            actions.push(UiAction::ReinterpretIdea { source: clip.id });
        }
    }

    ui.add_space(6.0);
    if let Some((count, phrase_count, raw_count, conf, warnings)) = cached_summary {
        ui.horizontal_wrapped(|ui| {
            let summary_color = if !has_cached || cached_fresh {
                colors().accent
            } else {
                colors().amber
            };
            ui.label(theme::text_semibold(
                format!(
                    "Analysis Result: {count} notes · {phrase_count} phrases · {:.0}% confidence (raw: {raw_count})",
                    conf * 100.0
                ),
                12.0,
                summary_color,
            ));
            if let Some(w) = warnings.first() {
                ui.label(theme::text_regular(
                    format!("• Note: {w}"),
                    11.5,
                    colors().amber,
                ));
            }
        });
        if has_cached && !cached_fresh {
            ui.add_space(4.0);
            ui.label(theme::text_regular(
                "Stale analysis: clip, tempo, or role changed since detection. Click 'Analyze Idea' to refresh before editing notes or locks.",
                11.5,
                colors().amber,
            ));
        }
    } else {
        ui.label(theme::text_regular(
            "Click 'Analyze Idea' to detect pitch and rhythm from this audio recording.",
            12.0,
            colors().muted,
        ));
    }

    if matches!(clip.content, ClipContent::Audio { .. }) {
        let duration = ui_state.project.seconds_between(clip.start_beat, clip.end_beat());
        let peaks = widgets::clip_waveform_peaks(&clip, ui_state.project.bpm, duration);
        ui.add_space(4.0);
        let avail_w = ui.available_width().max(200.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 38.0), Sense::hover());
        ui.painter().rect_filled(rect, 8.0, colors().side);
        widgets::draw_waveform_peaks_preview(ui.painter(), rect.shrink(6.0), peaks, colors().accent);
    }

    if has_cached {
        ui.add_space(6.0);
        let can_edit_notes = cached_fresh && !lock_toggled.unwrap_or(was_locked) && !busy_audio;
        show_idea_analysis_editor(ui_state, ui, actions, clip.id, can_edit_notes);
    }
}

const IDEA_ROLE_PRESETS: [&str; 8] = [
    "Melody",
    "Vocal / humming",
    "Bass",
    "Lead guitar",
    "Rhythm guitar",
    "Drums / beatbox",
    "Harmony / chords",
    "Synth / texture",
];

fn show_idea_analysis_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    clip_id: Uuid,
    can_edit_notes: bool,
) {
    let Some(idea_snapshot) = ui_state.project.raw_idea(clip_id).cloned() else {
        return;
    };
    let Some(analysis) = idea_snapshot.analysis.as_ref() else {
        return;
    };
    let audition_track = ui_state.idea_audition_track();

    // Release any held note-grid audition pitch once the primary pointer is released.
    let held_id = egui::Id::new("idea_table_audition_held");
    if !ui.input(|i| i.pointer.primary_down())
        && let Some((old_t, old_p)) = ui.ctx().data_mut(|d| d.get_temp::<(Uuid, u8)>(held_id))
    {
        actions.push(UiAction::NoteOff {
            track: old_t,
            note: old_p,
        });
        ui.ctx().data_mut(|d| d.remove::<(Uuid, u8)>(held_id));
    }

    egui::ScrollArea::vertical()
        .id_salt(("idea_detail_scroll", clip_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // 1. Phrase Locks
            if !analysis.phrases.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::text_semibold(
                        "Phrase Locks:",
                        11.5,
                        colors().muted,
                    ));
                    for (idx, phrase) in analysis.phrases.iter().enumerate() {
                        let was_locked = idea_snapshot.settings.locked_phrases.contains(phrase);
                        let mut checked = was_locked;
                        let resp = ui.add_enabled(
                            can_edit_notes,
                            egui::Checkbox::new(
                                &mut checked,
                                format!("P{} {:.1}–{:.1}", idx + 1, phrase.start_beat, phrase.end_beat),
                            ),
                        );
                        if resp.changed() {
                            apply_idea_phrase_lock(
                                ui_state,
                                actions,
                                clip_id,
                                phrase.clone(),
                                checked,
                            );
                        }
                    }
                });
                ui.add_space(6.0);
            }

            // 2. Interpreted Notes Correction Grid
            if analysis.notes.is_empty() {
                ui.label(theme::text_regular(
                    "No interpreted notes detected for this take.",
                    11.5,
                    colors().muted,
                ));
            } else {
                show_idea_notes_grid(
                    ui_state,
                    ui,
                    actions,
                    clip_id,
                    &idea_snapshot.settings,
                    analysis,
                    audition_track,
                    held_id,
                    can_edit_notes,
                );
            }

            // 3. Collapsible Original Detector Evidence when interpretation altered raw output
            if analysis.raw_notes != analysis.notes {
                ui.add_space(6.0);
                egui::CollapsingHeader::new(format!(
                    "Original detector evidence ({} raw notes)",
                    analysis.raw_notes.len()
                ))
                .id_salt(("idea_raw_evidence", clip_id))
                .show(ui, |ui| {
                    show_idea_raw_evidence(ui, &analysis.raw_notes, &analysis.observations);
                });
            }
        });
}

fn apply_idea_phrase_lock(
    ui_state: &mut DawUi,
    actions: &mut Vec<UiAction>,
    clip_id: Uuid,
    phrase: PhraseRange,
    locked: bool,
) {
    ui_state.checkpoint();
    if let Some(idea) = ui_state.project.raw_idea_mut(clip_id) {
        match idea.set_phrase_lock(phrase, locked) {
            Ok(true) => {
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            Ok(false) => {}
            Err(err) => {
                ui_state.status_toast = err;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_idea_notes_grid(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    clip_id: Uuid,
    settings: &crate::ideas::IdeaSettings,
    analysis: &crate::ideas::IdeaAnalysis,
    audition_track: Option<Uuid>,
    held_id: egui::Id,
    can_edit_notes: bool,
) {
    egui::Grid::new(("idea_notes_grid", clip_id))
        .num_columns(8)
        .spacing([8.0, 4.0])
        .striped(true)
        .show(ui, |ui| {
            for heading in ["#", "Play", "Pitch", "Detected", "Start", "Length", "Vel", "Lock"] {
                ui.label(theme::text_semibold(heading, 11.0, colors().muted));
            }
            ui.end_row();

            let max_len = analysis.source_length_beats.max(0.05);
            for (idx, note) in analysis.notes.iter().enumerate() {
                let row_locked = settings.note_locked(idx, note);
                let row_editable = can_edit_notes && !row_locked;
                let mut draft = note.clone();
                let mut note_edited = false;
                let mut drag_started_or_keyboard = false;

                ui.label(theme::text_regular(format!("{}", idx + 1), 11.0, colors().muted));

                // Hold-to-audition button
                let play_label = format!("▶ {}", note_name(note.pitch));
                let play_resp = ui
                    .add_enabled(
                        audition_track.is_some(),
                        egui::Button::new(theme::text_regular(play_label, 11.0, colors().text))
                            .sense(Sense::click_and_drag())
                            .min_size(Vec2::new(58.0, 22.0)),
                    )
                    .on_disabled_hover_text("Select an Inst MIDI track above to audition individual notes");
                if let Some(aud_tid) = audition_track
                    && play_resp.is_pointer_button_down_on()
                {
                    let prev = ui.ctx().data(|d| d.get_temp::<(Uuid, u8)>(held_id));
                    if prev != Some((aud_tid, note.pitch)) {
                        if let Some((old_t, old_p)) = prev {
                            actions.push(UiAction::NoteOff {
                                track: old_t,
                                note: old_p,
                            });
                        }
                        actions.push(UiAction::NoteOn {
                            track: aud_tid,
                            note: note.pitch,
                            velocity: note.velocity.clamp(0.1, 1.0),
                        });
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(held_id, (aud_tid, note.pitch));
                        });
                    }
                }

                // Pitch, Start, Length, Velocity edits
                ui.add_enabled_ui(row_editable, |ui| {
                    let pitch_resp = ui.add(
                        egui::DragValue::new(&mut draft.pitch)
                            .range(0..=127)
                            .speed(0.15)
                            .custom_formatter(|v, _| format!("{} ({})", note_name(v as u8), v as u8)),
                    );
                    if pitch_resp.changed() {
                        note_edited = true;
                        drag_started_or_keyboard |= pitch_resp.drag_started() || !pitch_resp.dragged();
                    }

                    // Detected Hz + periodicity read-only column
                    let obs_text = analysis
                        .observations
                        .get(idx)
                        .map(|o| format!("{:.1} Hz · {:.0}%", o.frequency_hz, o.confidence * 100.0))
                        .unwrap_or_else(|| "—".to_string());
                    ui.label(theme::text_regular(obs_text, 11.0, colors().muted));

                    let max_start = (max_len - draft.length_beats).max(0.0);
                    let start_resp = ui.add(
                        egui::DragValue::new(&mut draft.start_beat)
                            .range(0.0..=max_start)
                            .speed(0.04)
                            .fixed_decimals(2)
                            .suffix(" b"),
                    );
                    if start_resp.changed() {
                        note_edited = true;
                        drag_started_or_keyboard |= start_resp.drag_started() || !start_resp.dragged();
                    }

                    let max_dur = (max_len - draft.start_beat).max(0.05);
                    let len_resp = ui.add(
                        egui::DragValue::new(&mut draft.length_beats)
                            .range(0.05..=max_dur)
                            .speed(0.04)
                            .fixed_decimals(2)
                            .suffix(" b"),
                    );
                    if len_resp.changed() {
                        note_edited = true;
                        drag_started_or_keyboard |= len_resp.drag_started() || !len_resp.dragged();
                    }

                    let mut vel_pct = (draft.velocity * 100.0).round().clamp(1.0, 100.0) as u8;
                    let vel_resp = ui.add(
                        egui::DragValue::new(&mut vel_pct)
                            .range(1..=100)
                            .speed(0.5)
                            .suffix("%"),
                    );
                    if vel_resp.changed() {
                        draft.velocity = (vel_pct as f32) / 100.0;
                        note_edited = true;
                        drag_started_or_keyboard |= vel_resp.drag_started() || !vel_resp.dragged();
                    }
                });

                if note_edited {
                    let ckpt_id = egui::Id::new(("idea_note_drag_ckpt", clip_id, idx));
                    let already_ckpt = ui.ctx().data(|d| d.get_temp::<bool>(ckpt_id)).unwrap_or(false);
                    if drag_started_or_keyboard || !already_ckpt {
                        ui_state.checkpoint();
                        ui.ctx().data_mut(|d| d.insert_temp(ckpt_id, true));
                    }
                    if let Some(idea) = ui_state.project.raw_idea_mut(clip_id) {
                        match idea.correct_note(idx, draft) {
                            Ok(true) => {
                                ui_state.project_changed();
                                actions.push(UiAction::ProjectChanged);
                            }
                            Ok(false) => {}
                            Err(err) => {
                                ui_state.status_toast = err;
                            }
                        }
                    }
                } else if !ui.input(|i| i.pointer.primary_down()) {
                    ui.ctx()
                        .data_mut(|d| d.remove::<bool>(egui::Id::new(("idea_note_drag_ckpt", clip_id, idx))));
                }

                // Individual note lock checkbox
                let mut note_locked_val = settings.locked_notes.contains(&idx);
                let lock_resp = ui.add_enabled(
                    can_edit_notes,
                    egui::Checkbox::without_text(&mut note_locked_val),
                );
                if lock_resp.changed() {
                    ui_state.checkpoint();
                    if let Some(idea) = ui_state.project.raw_idea_mut(clip_id) {
                        match idea.set_note_lock(idx, note_locked_val) {
                            Ok(true) => {
                                ui_state.project_changed();
                                actions.push(UiAction::ProjectChanged);
                            }
                            Ok(false) => {}
                            Err(err) => {
                                ui_state.status_toast = err;
                            }
                        }
                    }
                }
                ui.end_row();
            }
        });
}

fn show_idea_raw_evidence(
    ui: &mut egui::Ui,
    raw_notes: &[Note],
    observations: &[crate::ideas::PitchObservation],
) {
    egui::Grid::new("idea_raw_evidence_grid")
        .num_columns(6)
        .spacing([10.0, 3.0])
        .striped(true)
        .show(ui, |ui| {
            for heading in ["#", "Pitch", "Hz / Periodicity", "Start", "Length", "Vel"] {
                ui.label(theme::text_semibold(heading, 11.0, colors().muted));
            }
            ui.end_row();
            for (idx, note) in raw_notes.iter().enumerate() {
                ui.label(theme::text_regular(format!("{}", idx + 1), 11.0, colors().muted));
                ui.label(theme::text_regular(
                    format!("{} ({})", note_name(note.pitch), note.pitch),
                    11.0,
                    colors().text,
                ));
                let obs_text = observations
                    .get(idx)
                    .map(|o| format!("{:.1} Hz · {:.0}%", o.frequency_hz, o.confidence * 100.0))
                    .unwrap_or_else(|| "—".to_string());
                ui.label(theme::text_regular(obs_text, 11.0, colors().muted));
                ui.label(theme::text_regular(format!("{:.2} b", note.start_beat), 11.0, colors().muted));
                ui.label(theme::text_regular(format!("{:.2} b", note.length_beats), 11.0, colors().muted));
                ui.label(theme::text_regular(
                    format!("{:.0}%", note.velocity * 100.0),
                    11.0,
                    colors().muted,
                ));
                ui.end_row();
            }
        });
}

// =========================================================================
// TAB: INSTRUMEN
// =========================================================================

fn show_instrument_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let Some(track_id) = ui_state.selected_track else {
        ui.centered_and_justified(|ui| {
            ui.label(theme::text_regular("Select a MIDI track to edit its instrument.", 13.0, colors().muted));
        });
        return;
    };
    let Some(track) = ui_state.project.find_track(track_id).cloned() else {
        return;
    };
    if track.kind != TrackKind::Midi {
        ui.centered_and_justified(|ui| {
            ui.label(theme::text_regular(
                format!("Track '{}' is {:?}. Select a MIDI track to edit its instrument.", track.name, track.kind),
                12.5,
                colors().muted,
            ));
        });
        return;
    }

    if let Some(pad_meta) = track.external_drum_pad {
        theme::inner_card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::text_bold(
                    format!(
                        "{} Drum Pad Sub-Lane · Input Note {}",
                        phosphor::regular::METRONOME,
                        pad_meta.input_note
                    ),
                    12.0,
                    colors().accent,
                ));
                if theme::outline_button(ui, "Select Parent Drum Rack", 24.0).clicked() {
                    ui_state.select_track(pad_meta.source_track);
                    ui_state.selected_mixer_node = Some(MixerNode::Track(pad_meta.source_track));
                }
                if theme::outline_button(ui, "Panic", 24.0).clicked() {
                    actions.push(UiAction::Panic);
                }
            });
        });
        ui.add_space(6.0);
    }

    match track.native_instrument.clone() {
        Some(NativeInstrument::Synth(settings)) => {
            show_synth_editor(ui_state, ui, actions, &track, settings);
        }
        Some(NativeInstrument::Drums(settings)) => {
            show_drums_editor(ui_state, ui, actions, &track, *settings);
        }
        None => {
            if track.plugin.is_some() {
                show_vst_instrument_editor(ui_state, ui, audio, actions, &track);
            } else {
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    ui.label(theme::text_bold(
                        format!("MIDI track '{}' has no instrument loaded.", track.name),
                        13.0,
                        colors().text,
                    ));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "Load Noctave Synth", 30.0).clicked() {
                            actions.push(UiAction::LoadNativeSynth {
                                track: Some(track.id),
                                settings: SynthSettings::default(),
                            });
                        }
                        if theme::outline_button(ui, "Load Noctave Drums", 30.0).clicked() {
                            actions.push(UiAction::LoadNativeDrums {
                                track: Some(track.id),
                                settings: Box::default(),
                            });
                        }
                    });
                });
            }
        }
    }
}

fn show_synth_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    track: &Track,
    mut settings: SynthSettings,
) {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} Noctave Synth — {}", phosphor::regular::PIANO_KEYS, track.name),
            13.0,
            colors().text,
        ));
        super::hairline_sep(ui);

        let preset_name = settings
            .preset
            .map(|p| p.name())
            .unwrap_or("Custom Preset");
        egui::ComboBox::from_id_salt(("synth_preset_cb", track.id))
            .width(210.0)
            .selected_text(preset_name)
            .show_ui(ui, |ui| {
                for p in SynthPreset::ALL {
                    if ui
                        .selectable_label(settings.preset == Some(p), p.name())
                        .clicked()
                    {
                        settings = p.settings();
                        changed = true;
                    }
                }
            });

        if theme::outline_button(ui, "Import", 26.0).clicked() {
            actions.push(UiAction::ImportSynthPreset { track: track.id });
        }
        if theme::outline_button(ui, "Export", 26.0).clicked() {
            actions.push(UiAction::ExportSynthPreset { track: track.id });
        }
    });

    ui.add_space(8.0);
    responsive_sections(ui, 3, 230.0, |index, ui| match index {
            // Column 1: OSC 1 & OSC 2
        0 => {
            theme::inner_card_frame().show(ui, |ui| {
                ui.label(theme::text_bold("OSCILLATORS", 11.5, colors().accent));
                ui.add_space(4.0);
                for (lbl, osc, salt) in [
                    ("OSC 1", &mut settings.osc1, "o1"),
                    ("OSC 2", &mut settings.osc2, "o2"),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::text_semibold(lbl, 11.5, colors().text));
                        egui::ComboBox::from_id_salt(("synth_wf", track.id, salt))
                            .width(86.0)
                            .selected_text(osc.waveform.name())
                            .show_ui(ui, |ui| {
                                for wf in Waveform::ALL {
                                    if ui.selectable_label(osc.waveform == wf, wf.name()).clicked() {
                                        osc.waveform = wf;
                                        changed = true;
                                    }
                                }
                            });
                    });
                    ui.horizontal_wrapped(|ui| {
                        changed |= widgets::knob_f32(
                            ui,
                            ui.id().with(("lvl", salt)),
                            58.0,
                            "Level",
                            &mut osc.level,
                            0.0,
                            1.0,
                            0.5,
                            18.0,
                            |v| format!("{:.0}%", v * 100.0),
                        );
                        changed |= widgets::knob_f32(
                            ui,
                            ui.id().with(("det", salt)),
                            58.0,
                            "Detune",
                            &mut osc.detune_cents,
                            -50.0,
                            50.0,
                            0.0,
                            18.0,
                            |v| format!("{v:+.0}c"),
                        );
                    });
                }
            });
        }

            // Column 2: FILTER & AMP ENV
        1 => {
            theme::inner_card_frame().show(ui, |ui| {
                ui.label(theme::text_bold("FILTER & ENVELOPE", 11.5, colors().purple));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    changed |= widgets::knob_log_hz(
                        ui,
                        ui.id().with("synth_cut"),
                        62.0,
                        "Cutoff",
                        &mut settings.cutoff_hz,
                        40.0,
                        18000.0,
                        8500.0,
                        18.0,
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("synth_res"),
                        62.0,
                        "Reso",
                        &mut settings.resonance,
                        0.0,
                        0.95,
                        0.12,
                        18.0,
                        |v| format!("{:.0}%", v * 100.0),
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("synth_env"),
                        62.0,
                        "Env Amt",
                        &mut settings.filter_env_amount,
                        -4.0,
                        4.0,
                        0.0,
                        18.0,
                        |v| format!("{v:+.1}"),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("amp_a"),
                        48.0,
                        "Atk",
                        &mut settings.amp.attack_ms,
                        0.5,
                        2000.0,
                        8.0,
                        15.0,
                        |v| format!("{v:.0}ms"),
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("amp_d"),
                        48.0,
                        "Dec",
                        &mut settings.amp.decay_ms,
                        5.0,
                        3000.0,
                        260.0,
                        15.0,
                        |v| format!("{v:.0}ms"),
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("amp_s"),
                        48.0,
                        "Sus",
                        &mut settings.amp.sustain,
                        0.0,
                        1.0,
                        0.7,
                        15.0,
                        |v| format!("{:.0}%", v * 100.0),
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("amp_r"),
                        48.0,
                        "Rel",
                        &mut settings.amp.release_ms,
                        5.0,
                        4000.0,
                        160.0,
                        15.0,
                        |v| format!("{v:.0}ms"),
                    );
                });
            });
        }

            // Column 3: OUTPUT & SUB
        2 => {
            theme::inner_card_frame().show(ui, |ui| {
                ui.label(theme::text_bold("SUB & OUTPUT", 11.5, colors().green));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("synth_sub"),
                        54.0,
                        "Sub",
                        &mut settings.sub_level,
                        0.0,
                        1.0,
                        0.0,
                        18.0,
                        |v| format!("{:.0}%", v * 100.0),
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("synth_noise"),
                        54.0,
                        "Noise",
                        &mut settings.noise_level,
                        0.0,
                        1.0,
                        0.0,
                        18.0,
                        |v| format!("{:.0}%", v * 100.0),
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("synth_width"),
                        54.0,
                        "Width",
                        &mut settings.stereo_width,
                        0.0,
                        1.0,
                        0.15,
                        18.0,
                        |v| format!("{:.0}%", v * 100.0),
                    );
                    changed |= widgets::knob_f32(
                        ui,
                        ui.id().with("synth_out"),
                        54.0,
                        "Out",
                        &mut settings.output_db,
                        -36.0,
                        6.0,
                        -12.0,
                        18.0,
                        |v| format!("{v:+.1}dB"),
                    );
                });
            });
        }
        _ => unreachable!(),
    });

    if changed {
        settings.preset = None;
        let normalized = settings.normalized();
        if let Some(tr) = ui_state.project.find_track_mut(track.id) {
            tr.native_instrument = Some(NativeInstrument::Synth(normalized.clone()));
            tr.render_cache = None;
        }
        ui_state.project_changed();
        actions.push(UiAction::LoadNativeSynth {
            track: Some(track.id),
            settings: normalized,
        });
        actions.push(UiAction::ProjectChanged);
    }
}

fn show_drums_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    track: &Track,
    mut settings: crate::drums::DrumSettings,
) {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} Noctave Drums — {}", phosphor::regular::METRONOME, track.name),
            13.0,
            colors().text,
        ));
        super::hairline_sep(ui);

        let preset_name = settings.preset.map(|p| p.name()).unwrap_or("Custom Kit");
        egui::ComboBox::from_id_salt(("drum_preset_cb", track.id))
            .width(170.0)
            .selected_text(preset_name)
            .show_ui(ui, |ui| {
                for p in DrumPreset::ALL {
                    if ui
                        .selectable_label(settings.preset == Some(p), p.name())
                        .clicked()
                    {
                        settings = p.settings();
                        changed = true;
                    }
                }
            });

        if theme::outline_button(ui, "Import", 26.0).clicked() {
            actions.push(UiAction::ImportDrumPreset { track: track.id });
        }
        if theme::outline_button(ui, "Export", 26.0).clicked() {
            actions.push(UiAction::ExportDrumPreset { track: track.id });
        }
    });

    ui.add_space(6.0);
    let sel_idx = ui_state
        .selected_drum_piece
        .min(DrumPiece::ALL.len().saturating_sub(1));

    responsive_sections(ui, 2, 252.0, |index, ui| match index {
        // Left: 12-Piece Pad Bank
        0 => {
        theme::inner_card_frame().show(ui, |ui| {
            ui.label(theme::text_bold("KIT PADS (Click to audition)", 11.5, colors().amber));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                    for (idx, piece) in DrumPiece::ALL.iter().enumerate() {
                        let active = idx == sel_idx;
                        if theme::active_pill_button(ui, piece.name(), active, 28.0).clicked() {
                            ui_state.selected_drum_piece = idx;
                            actions.push(UiAction::AuditionDrum {
                                track: track.id,
                                note: piece.midi_note(),
                                velocity: ui_state.drum_audition_velocity,
                            });
                        }
                    }
                });
        });
        }

        // Right: Selected Piece + Global Room Controls
        1 => {
        theme::inner_card_frame().show(ui, |ui| {
            let piece_def = DrumPiece::ALL[sel_idx];
            ui.label(theme::text_bold(
                format!("{} — PAD & ROOM DETAILS", piece_def.name()),
                11.5,
                colors().accent,
            ));
            ui.add_space(4.0);
            let p = &mut settings.pieces[sel_idx];
            ui.horizontal_wrapped(|ui| {
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with(("dtune", sel_idx)),
                    52.0,
                    "Tune",
                    &mut p.tuning_semitones,
                    -12.0,
                    12.0,
                    0.0,
                    16.0,
                    |v| format!("{v:+.1}st"),
                );
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with(("ddec", sel_idx)),
                    52.0,
                    "Decay",
                    &mut p.decay,
                    0.2,
                    3.0,
                    1.0,
                    16.0,
                    |v| format!("{v:.2}x"),
                );
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with(("dbody", sel_idx)),
                    52.0,
                    "Body",
                    &mut p.body,
                    0.0,
                    1.0,
                    0.65,
                    16.0,
                    |v| format!("{:.0}%", v * 100.0),
                );
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with(("datk", sel_idx)),
                    52.0,
                    "Attack",
                    &mut p.attack,
                    0.0,
                    1.0,
                    0.65,
                    16.0,
                    |v| format!("{:.0}%", v * 100.0),
                );
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with(("dlvl", sel_idx)),
                    52.0,
                    "Level",
                    &mut p.level_db,
                    -24.0,
                    6.0,
                    0.0,
                    16.0,
                    |v| format!("{v:+.1}dB"),
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with("d_room_mix"),
                    60.0,
                    "Room",
                    &mut settings.room_mix,
                    0.0,
                    1.0,
                    0.18,
                    15.0,
                    |v| format!("{:.0}%", v * 100.0),
                );
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with("d_width"),
                    60.0,
                    "Width",
                    &mut settings.width,
                    0.0,
                    1.0,
                    0.8,
                    15.0,
                    |v| format!("{:.0}%", v * 100.0),
                );
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with("d_hum"),
                    60.0,
                    "Humanize",
                    &mut settings.humanize,
                    0.0,
                    1.0,
                    0.28,
                    15.0,
                    |v| format!("{:.0}%", v * 100.0),
                );
                changed |= widgets::knob_f32(
                    ui,
                    ui.id().with("d_out"),
                    60.0,
                    "Out",
                    &mut settings.output_db,
                    -36.0,
                    6.0,
                    -7.0,
                    15.0,
                    |v| format!("{v:+.1}dB"),
                );
            });
        });
        }
        _ => unreachable!(),
    });

    if changed {
        settings.preset = None;
        let normalized = settings.normalized();
        if let Some(tr) = ui_state.project.find_track_mut(track.id) {
            tr.native_instrument = Some(NativeInstrument::Drums(Box::new(normalized.clone())));
            tr.render_cache = None;
        }
        ui_state.project_changed();
        actions.push(UiAction::LoadNativeDrums {
            track: Some(track.id),
            settings: Box::new(normalized),
        });
        actions.push(UiAction::ProjectChanged);
    }
}

fn show_vst_instrument_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    track: &Track,
) {
    let plugin_name = track
        .plugin
        .as_ref()
        .map(|p| p.name.as_str())
        .unwrap_or("VST3 Instrument");

    let multi_output = ui_state.project.routing.has_instrument_outputs(track.id);
    let frozen = multi_output && !track.armed && !track.monitor
        && track.render_cache.is_some()
        && ui_state.frozen_clips_for_track(track).is_some_and(|clips| !clips.is_empty());
    if frozen {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_bold(format!("{plugin_name} · Frozen"), 13.0, colors().text));
            if theme::primary_button(ui, "Unfreeze Track", 28.0).clicked() {
                actions.push(UiAction::UnfreezeTrack { track: track.id });
            }
        });
        ui.label("The instrument's cached outputs stay connected to the Mixer.");
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} {} — {}", phosphor::regular::SLIDERS, plugin_name, track.name),
            13.0,
            colors().text,
        ));
        super::hairline_sep(ui);

        if theme::primary_button(ui, "Open Plug-in Window", 28.0).clicked() {
            actions.push(UiAction::OpenPluginEditor { track: track.id });
        }
        if theme::outline_button(ui, "Unload Plug-in", 28.0).clicked() {
            actions.push(UiAction::UnloadPlugin { track: track.id });
        }
        if multi_output && theme::outline_button(ui, "Freeze Track", 28.0).clicked() {
            actions.push(UiAction::FreezeTrack { track: track.id });
        }

        // Host release controls
        super::hairline_sep(ui);
        let mut hr = track.host_release;
        let mut hr_changed = false;
        if ui.checkbox(&mut hr.enabled, "Host Hold").changed() {
            hr_changed = true;
        }
        if hr.enabled
            && ui
                .add(egui::DragValue::new(&mut hr.hold_ms).speed(10.0).range(0.0..=5000.0).suffix(" ms"))
                .changed()
            {
                hr_changed = true;
            }
        if hr_changed {
            actions.push(UiAction::SetHostRelease {
                track: track.id,
                settings: hr,
            });
        }

        ui.add_sized(
            Vec2::new(150.0, 26.0),
            egui::TextEdit::singleline(&mut ui_state.param_search)
                .hint_text("Search parameters..."),
        );
        ui.checkbox(&mut ui_state.show_all_vst_params, "All Parameters");
    });

    ui.add_space(6.0);

    // External Drum Rack section if MT Power Drum Kit or rack enabled
    if external_drum_rack::is_mt_track(track) || track.external_drum_rack.is_some() {
        show_external_drum_rack(ui_state, ui, audio, actions, track);
        ui.add_space(6.0);
    }
    if !external_drum_rack::is_mt_track(track) && !audio.instrument_outputs.is_empty() {
        egui::CollapsingHeader::new("Instrument Outputs").id_salt(track.id).show(ui, |ui| {
            let buses = &ui_state.project.routing.buses;
            for port in &audio.instrument_outputs {
                let source = crate::routing::InstrumentOutput { track: track.id, index: port.index };
                let connected = buses.iter().find(|bus| bus.instrument_input == Some(source));
                ui.horizontal_wrapped(|ui| {
                    let channels = if port.channels == 1 { "Mono" } else { "Stereo" };
                    ui.label(format!("{} · {channels}", port.name));
                    egui::ComboBox::from_id_salt((track.id, port.index))
                        .selected_text(connected.map_or("Unassigned", |bus| bus.name.as_str()))
                        .show_ui(ui, |ui| {
                            if connected.is_some() && ui.selectable_label(false, "Disconnect").clicked() {
                                actions.push(UiAction::RouteInstrumentOutput { source, bus: None, name: None });
                            }
                            for bus in buses.iter().filter(|bus| bus.instrument_input.is_none() || bus.instrument_input == Some(source)) {
                                let selected = bus.instrument_input == Some(source);
                                if ui.selectable_label(selected, &bus.name).clicked() && !selected {
                                    actions.push(UiAction::RouteInstrumentOutput { source, bus: Some(bus.id), name: None });
                                }
                            }
                            if ui.selectable_label(false, "Create Mixer Bus…").clicked() {
                                let name = format!("{} · {}", track.name, port.name);
                                actions.push(UiAction::RouteInstrumentOutput { source, bus: None, name: Some(name) });
                            }
                        });
                });
            }
        });
    }

    // Parameter grid
    let query = ui_state.param_search.trim().to_lowercase();
    let max_items = if ui_state.show_all_vst_params {
        audio.parameters.len()
    } else {
        audio.parameters.len().min(32)
    };
    // Keep the dock as small as the instrument. Source-specific controls
    // remain available through search, All Parameters or the plug-in editor.
    use crate::plugins::orchestra::{CLASS, P as Orchestral, PROGRAMS};
    let compact = !ui_state.show_all_vst_params && query.is_empty()
        && track.plugin.as_ref().is_some_and(|p| p.class_id.eq_ignore_ascii_case(CLASS));
    let vocal = compact && audio.parameters.iter()
        .find(|param| param.id == Orchestral::Program as u32)
        .is_some_and(|param| (219..299).contains(&((param.value * (PROGRAMS-1) as f64).round() as usize)));
    let quick = [
        Orchestral::Program, Orchestral::Output,
        if vocal { Orchestral::Morph } else { Orchestral::Dynamics },
        if vocal { Orchestral::VoiceAttack } else { Orchestral::Attack },
        Orchestral::Release, Orchestral::Room, Orchestral::Tone, Orchestral::Width,
    ];
    let filtered: Vec<&crate::ui::UiParameter> = audio
        .parameters
        .iter()
        .filter(|param| !compact || quick.iter().any(|id| *id as u32 == param.id))
        .filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query))
        .take(max_items)
        .collect();

    if filtered.is_empty() {
        ui.label(theme::text_regular(
            if audio.parameters.is_empty() {
                "Click 'Open Plug-in Window' to edit this external VST3 instrument."
            } else {
                "No parameters match your search filter."
            },
            12.0,
            colors().muted,
        ));
    } else {
        let gap = 8.0;
        let width = ui.available_width();
        let columns = card_columns(width, 157.0, gap, 4);
        let col_w = (width - (columns - 1) as f32 * gap) / columns as f32;
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        for row in filtered.chunks(columns) {
            ui.horizontal(|ui| {
                    for param in row {
                        let (new_val, _) = widgets::draw_interactive_param_card(
                            ui,
                            ui.id().with(("vst_p", param.id)),
                            col_w,
                            &param.name,
                            &param.display,
                            param.value as f32,
                            param.default_value as f32,
                            param.step_count,
                            param.read_only,
                            param.pending,
                        );
                        if let Some(v) = new_val {
                            actions.push(UiAction::SetParameter {
                                track: track.id,
                                id: param.id,
                                value: f64::from(v),
                            });
                        }
                    }
            });
        }
    }
}

fn card_columns(width: f32, minimum: f32, gap: f32, maximum: usize) -> usize {
    (((width + gap) / (minimum + gap)).floor() as usize).clamp(1, maximum)
}

// Keep controls together within a section, and give each section a full row
// when two cards cannot fit beside each other.
fn responsive_sections(
    ui: &mut egui::Ui,
    sections: usize,
    min_width: f32,
    mut draw: impl FnMut(usize, &mut egui::Ui),
) {
    let columns = card_columns(ui.available_width(), min_width, ui.spacing().item_spacing.x, sections);
    for row in (0..sections).step_by(columns) {
        let count = columns.min(sections - row);
        ui.columns(count, |cells| {
            for (column, cell) in cells.iter_mut().enumerate() {
                draw(row + column, cell);
            }
        });
    }
}

fn show_external_drum_rack(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    track: &Track,
) {
    theme::inner_card_frame().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_bold(
                "MT Power Drum Rack Routing",
                12.0,
                colors().amber,
            ));
            if track.external_drum_rack.is_none() {
                if audio.external_drum_pending {
                    ui.spinner();
                } else if theme::primary_button(ui, "Create Drum Rack", 26.0).clicked() {
                    actions.push(UiAction::CreateExternalDrumRack { track: track.id });
                }
            } else {
                if theme::outline_button(ui, "Rebuild Rack", 26.0).clicked() {
                    actions.push(UiAction::RebuildExternalDrumRack { rack: track.id });
                }
                for preset in PadPreset::ALL {
                    if theme::outline_button(ui, preset.label(), 26.0).clicked() {
                        actions.push(UiAction::ApplyExternalDrumPreset {
                            rack: track.id,
                            preset,
                        });
                    }
                }
                if let Some(rack) = &track.external_drum_rack {
                    ui.menu_button("+ Add Pad", |ui| {
                        let mut any_added = false;
                        for &(note, label) in &external_drum_rack::MAIN_PADS {
                            if !rack.bindings.iter().any(|b| b.input_note == note) {
                                any_added = true;
                                if ui.button(format!("{note} · {label}")).clicked() {
                                    actions.push(UiAction::AddExternalDrumPad {
                                        rack: track.id,
                                        note,
                                    });
                                    ui.close();
                                }
                            }
                        }
                        if !any_added {
                            ui.label("All main kit pads already added");
                        }
                    });
                }
            }
        });
        if let Some(rack) = &track.external_drum_rack {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for binding in &rack.bindings {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if theme::outline_button(ui, &binding.name, 24.0).clicked() {
                            actions.push(UiAction::AuditionExternalDrumPad {
                                rack: track.id,
                                note: binding.input_note,
                                velocity: 0.9,
                            });
                        }
                        if theme::active_pill_button(
                            ui,
                            "Lane",
                            ui_state.selected_track == Some(binding.track_id),
                            24.0,
                        )
                        .on_hover_text("Select this drum pad MIDI sub-lane")
                        .clicked()
                        {
                            ui_state.select_track(binding.track_id);
                            ui_state.selected_mixer_node = Some(MixerNode::Track(binding.track_id));
                        }
                    });
                }
            });
        }
    });
}

// =========================================================================
// TAB: EFEK
// =========================================================================

fn node_effects_mut(ui_state: &mut DawUi, node: MixerNode) -> Option<&mut Vec<AudioEffect>> {
    match node {
        MixerNode::Track(id) => ui_state
            .project
            .find_track_mut(id)
            .map(|t| &mut t.effects),
        MixerNode::Bus(id) => ui_state
            .project
            .routing
            .find_bus_mut(id)
            .map(|b| &mut b.effects),
        MixerNode::Master => Some(&mut ui_state.project.master_effects),
    }
}

#[derive(Clone)]
struct FxRackDrag {
    project: Uuid,
    node: MixerNode,
    effect: Uuid,
    name: String,
    icon: &'static str,
}

fn move_rack_effect(
    ui_state: &mut DawUi,
    node: MixerNode,
    effect: Uuid,
    before: Option<Uuid>,
    actions: &mut Vec<UiAction>,
) {
    let Some(chain) = routing::effect_chain(&ui_state.project, node) else { return };
    let Some(source) = chain.iter().position(|slot| slot.id == effect) else { return };
    let boundary = if let Some(id) = before {
        let Some(index) = chain.iter().position(|slot| slot.id == id) else { return };
        index
    } else {
        chain.len()
    };
    let dest = boundary - usize::from(source < boundary);
    if dest == source {
        return;
    }

    ui_state.checkpoint();
    if let Some(chain) = node_effects_mut(ui_state, node) {
        let slot = chain.remove(source);
        chain.insert(dest, slot);
    }
    if let MixerNode::Track(id) = node
        && let Some(track) = ui_state.project.find_track_mut(id)
    {
        track.render_cache = None;
    }
    ui_state.project_changed();
    actions.push(UiAction::ProjectChanged);
}

fn show_effect_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let node = super::active_mixer_node(ui_state);
    let node_label = super::mixer_node_label(&ui_state.project, node);

    let effects_snapshot: Vec<AudioEffect> = match node {
        MixerNode::Track(id) => ui_state
            .project
            .find_track(id)
            .map(|t| t.effects.clone())
            .unwrap_or_default(),
        MixerNode::Bus(id) => ui_state
            .project
            .routing
            .find_bus(id)
            .map(|b| b.effects.clone())
            .unwrap_or_default(),
        MixerNode::Master => ui_state.project.master_effects.clone(),
    };

    let selected_id = ui_state
        .selected_effect
        .filter(|t| t.node == node && effects_snapshot.iter().any(|e| e.id == t.effect))
        .map(|t| t.effect)
        .or_else(|| effects_snapshot.first().map(|e| e.id));

    if let Some(eid) = selected_id
        && ui_state.selected_effect.map(|t| t.effect) != Some(eid) {
            ui_state.selected_effect = Some(crate::routing::EffectTarget { node, effect: eid });
        }

    // Signal Chain Header Bar (Image 5 layout: SIGNAL CHAIN + channel selector + Add + Guitar tone + flow)
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(theme::text_semibold("SIGNAL CHAIN", 10.5, colors().faint));

        let track_choices: Vec<(Uuid, String)> = ui_state
            .project
            .tracks
            .iter()
            .filter(|t| t.kind != TrackKind::Idea)
            .map(|t| (t.id, t.name.clone()))
            .collect();
        let bus_choices: Vec<(Uuid, String)> = ui_state
            .project
            .routing
            .buses
            .iter()
            .map(|b| (b.id, b.name.clone()))
            .collect();

        egui::ComboBox::from_id_salt("fx_signal_chain_node_cb")
            .width(148.0)
            .selected_text(&node_label)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(node == MixerNode::Master, "Master")
                    .clicked()
                {
                    ui_state.selected_mixer_node = Some(MixerNode::Master);
                    ui_state.selected_effect = None;
                }
                if !track_choices.is_empty() {
                    ui.separator();
                    for (tid, tname) in &track_choices {
                        let target = MixerNode::Track(*tid);
                        if ui.selectable_label(node == target, tname).clicked() {
                            ui_state.selected_mixer_node = Some(target);
                            ui_state.selected_track = Some(*tid);
                            ui_state.selected_effect = None;
                        }
                    }
                }
                if !bus_choices.is_empty() {
                    ui.separator();
                    for (bid, bname) in &bus_choices {
                        let target = MixerNode::Bus(*bid);
                        if ui
                            .selectable_label(node == target, format!("Bus: {bname}"))
                            .clicked()
                        {
                            ui_state.selected_mixer_node = Some(target);
                            ui_state.selected_effect = None;
                        }
                    }
                }
            });

        let add_resp = theme::outline_button(ui, "+ Add Effect", 26.0);
        let add_pop = ui.make_persistent_id(("dock_add_fx_top", node));
        fx_add_popup_menu(ui_state, &add_resp, add_pop, audio, actions, node);

        let audio_track = match node {
            MixerNode::Track(id) => ui_state.project.find_track(id)
                .filter(|track| track.kind == TrackKind::Audio)
                .map(|track| track.id),
            _ => None,
        };
        if let Some(track) = audio_track
            && theme::outline_button(ui, "My Tone", 26.0)
                .on_hover_text("Replace this track’s rack with your saved guitar tone (initially Metalcore DI). Undo restores the rack.")
                .clicked()
        {
            actions.push(UiAction::RecallSignatureTone { track });
        }
        let guitar_resp = theme::outline_button(ui, "Guitar tone", 26.0);
        let guitar_pop = ui.make_persistent_id(("dock_guitar_tone_menu", node));
        egui::Popup::menu(&guitar_resp).id(guitar_pop).show(|ui| {
            ui.set_min_width(300.0);
            ui.label(theme::text_semibold("Guitar Tone Chains", 10.5, colors().muted));
            if let Some(track) = audio_track {
                if ui.button("Use Metalcore DI (Focus + Amp & Cab)")
                    .on_hover_text("Replace this audio track’s effects with the factory tone")
                    .clicked()
                {
                    actions.push(UiAction::ApplyMetalcoreTone { track });
                    ui.close();
                }
                let can_save = !effects_snapshot.is_empty()
                    && effects_snapshot.iter().all(|effect| effect.kind() != EffectKind::Vst3);
                if ui.add_enabled(can_save, egui::Button::new("Save rack as My Tone"))
                    .on_hover_text("Save these built-in effects as your tone across projects")
                    .on_disabled_hover_text("My Tone needs a nonempty rack of built-in effects")
                    .clicked()
                {
                    actions.push(UiAction::SaveSignatureTone { track });
                    ui.close();
                }
                use crate::ui::GuitarToneAction;
                let name_id = ui.make_persistent_id(("guitar_tone_name", track));
                let mut name: String = ui.data(|data| data.get_temp(name_id).unwrap_or_default());
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut name)
                        .hint_text("New tone name")
                        .char_limit(48)
                        .desired_width(144.0));
                    if ui.add_enabled(can_save && !name.trim().is_empty(), egui::Button::new("Save new"))
                        .on_disabled_hover_text("Enter a name and use a rack of built-in effects")
                        .clicked()
                    {
                        actions.push(UiAction::GuitarTones(GuitarToneAction::Save { track, name: name.clone() }));
                    }
                });
                ui.data_mut(|data| data.insert_temp(name_id, name));
                if !ui_state.saved_guitar_tones.is_empty() {
                    egui::ScrollArea::vertical().max_height(182.0).show(ui, |ui| {
                        for &(tone, ref label) in &ui_state.saved_guitar_tones {
                            ui.push_id(tone, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button(label).on_hover_text("Load this rack on the selected track").clicked() {
                                        actions.push(UiAction::GuitarTones(GuitarToneAction::Recall { track, tone }));
                                        ui.close();
                                    }
                                    let favorite = ui_state.favorite_guitar_tone == Some(tone);
                                    if ui.add_enabled(!favorite, egui::Button::new(if favorite { "My Tone" } else { "Favorite" }))
                                        .on_hover_text("Use this rack for the My Tone button")
                                        .clicked()
                                    {
                                        actions.push(UiAction::GuitarTones(GuitarToneAction::Favorite(tone)));
                                    }
                                    if ui.add_enabled(can_save, egui::Button::new("Update"))
                                        .on_hover_text("Replace this saved rack with the current rack")
                                        .clicked()
                                    {
                                        actions.push(UiAction::GuitarTones(GuitarToneAction::Update { track, tone }));
                                    }
                                    if ui.button("Delete").on_hover_text("Remove this saved rack from the library").clicked() {
                                        actions.push(UiAction::GuitarTones(GuitarToneAction::Delete(tone)));
                                    }
                                });
                            });
                        }
                    });
                }
                ui.separator();
            }
            if ui.button("Shoegaze Clarity (Focus + Distortion + EQ)").clicked() {
                apply_effect_chain(
                    ui_state,
                    node,
                    crate::guitar_tones::shoegaze_clarity(),
                    actions,
                );
                ui.close();
            }
            if ui.button("Boutique Clean (Guitar Focus + Chorus + Reverb)").clicked() {
                apply_effect_chain(
                    ui_state,
                    node,
                    vec![
                        AudioEffect::new(EffectKind::GuitarFocus),
                        AudioEffect::new(EffectKind::Chorus),
                        AudioEffect::new(EffectKind::Reverb),
                    ],
                    actions,
                );
                ui.close();
            }
            if ui.button("Crunch Drive (Overdrive + EQ)").clicked() {
                apply_effect_chain(
                    ui_state,
                    node,
                    vec![
                        AudioEffect::new(EffectKind::Overdrive),
                        AudioEffect::new(EffectKind::Eq),
                    ],
                    actions,
                );
                ui.close();
            }
        });

        if ui.available_width() >= 225.0 {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(theme::text_regular(
                    "Instrument  ->  Effects  ->  Fader  ->  Output",
                    11.0,
                    colors().muted,
                ));
            });
        }
    });

    ui.add_space(10.0);

    // Keep drag handles and titles aligned across the rack.
    let sc_track_choices: Vec<(Uuid, String)> = ui_state
        .project
        .tracks
        .iter()
        .filter(|t| t.kind != TrackKind::Idea)
        .map(|t| (t.id, t.name.clone()))
        .collect();
    let sc_bus_choices: Vec<(Uuid, String)> = ui_state
        .project
        .routing
        .buses
        .iter()
        .map(|b| (b.id, b.name.clone()))
        .collect();
    let total_fx = effects_snapshot.len();
    let mut updated_effects: Vec<AudioEffect> = Vec::new();
    let mut mix_checkpoint = false;
    let mut remove_ids: Vec<Uuid> = Vec::new();
    let project_id = ui_state.project.id;
    let mut effect_move = None;

    let max_rack_h = ui.available_height().max(110.0);
    egui::ScrollArea::both()
        .id_salt(("fx_rack_cards_scroll", node))
        .max_height(max_rack_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let mut cards = Vec::with_capacity(total_fx);

                for (card_idx, mut effect) in effects_snapshot.into_iter().enumerate() {
                    let eff_id = effect.id;
                    let kind = effect.kind();
                    let name = super::effect_short_name(&effect);
                    let is_selected = Some(eff_id) == selected_id;
                    let lifted = egui::DragAndDrop::payload::<FxRackDrag>(ui.ctx())
                        .is_some_and(|drag| drag.project == project_id && drag.node == node
                            && drag.effect == eff_id);
                    let lift = ui.ctx().animate_bool_with_time(ui.id().with(("fx_card_lift", eff_id)), lifted, 0.12);
                    let card_w = 304.0_f32;
                    let mut eff_changed = false;

                    let card = egui::Frame::NONE
                        .fill(egui::lerp(egui::Rgba::from(colors().panel)..=egui::Rgba::from(colors().soft), lift).into())
                        .stroke(Stroke::new(
                            if is_selected { 1.5_f32 } else { 1.0_f32 },
                            if is_selected {
                                colors().accent
                            } else {
                                colors().line
                            },
                        ))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
                                let inner_card_w = card_w - 24.0;
                                ui.set_width(inner_card_w);
                                ui.set_max_width(inner_card_w);
                                ui.set_min_height(216.0);

                                // Compact Card Header: Checkbox + 01 + Name + "..." Menu
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (switch,response)=ui.allocate_exact_size(Vec2::new(26.,20.),Sense::click());
                                    if response.clicked(){
                                        effect.enabled = !effect.enabled;
                                        eff_changed = true;
                                    }
                                    let bg=if effect.enabled {colors().accent}else{colors().edge};
                                    ui.painter().rect_filled(switch.shrink2(Vec2::new(0.,3.)),7,bg);
                                    let x=if effect.enabled{switch.right()-7.}else{switch.left()+7.};
                                    ui.painter().circle_filled(Pos2::new(x,switch.center().y),5.,if effect.enabled{colors().on_accent}else{colors().secondary});
                                    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox,true,effect.enabled,"Enable effect"));
                                    response.on_hover_text(if effect.enabled{"Bypass effect"}else{"Enable effect"});
                                    ui.label(theme::text_mono(
                                        format!("{:02}", card_idx + 1),
                                        11.0,
                                        colors().faint,
                                    ));
                                    let ll_track_id = match node {
                                        MixerNode::Track(id) | MixerNode::Bus(id) => Some(id),
                                        MixerNode::Master => None,
                                    };
                                    let ll_target = crate::recording_mode::EffectTarget {
                                        track_id: ll_track_id,
                                        effect_id: eff_id,
                                    };
                                    let is_ll_bypassed = audio.low_latency_recording_active
                                        && audio.low_latency_bypassed_effects.contains(&ll_target);
                                    let reserved = if is_ll_bypassed { 96.0 } else { 35.0 };
                                    let (title_rect, title_resp) = ui.allocate_exact_size(
                                        Vec2::new((ui.available_width() - reserved).max(38.0), 27.0),
                                        Sense::click_and_drag(),
                                    );
                                    let title_resp = title_resp
                                        .on_hover_text(format!("{name} · Drag the title to reorder"))
                                        .on_hover_cursor(egui::CursorIcon::Grab);
                                    if title_resp.hovered() || lifted {
                                        ui.painter().rect_filled(title_rect, 5.0, colors().soft);
                                    }
                                    theme::cell_label(&ui.painter().with_clip_rect(title_rect),
                                        Pos2::new(title_rect.left() + 5.0, title_rect.center().y),
                                        title_rect.right()-3.,
                                        &format!("{}  {name}", phosphor::regular::DOTS_SIX_VERTICAL),
                                        theme::font_bold(13.0),
                                        if effect.enabled { colors().text } else { colors().muted },
                                    );
                                    let started = title_resp.drag_started_by(egui::PointerButton::Primary);
                                    if title_resp.clicked() || started {
                                        ui_state.select_effect(node, eff_id);
                                    }
                                    if started {
                                        title_resp.dnd_set_drag_payload(FxRackDrag {
                                            project: project_id, node, effect: eff_id, name: name.clone(),
                                            icon: super::effect_icon(kind),
                                        });
                                    }
                                    if is_ll_bypassed {
                                        ui.label(theme::text_semibold(
                                            "LL BYPASS",
                                            9.5,
                                            colors().amber,
                                        ))
                                        .on_hover_text(
                                            "Temporarily bypassed during auto low-latency recording",
                                        );
                                    }

                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        let dots_resp = ui
                                            .add(
                                                egui::Button::new(theme::text_bold(
                                                    "...",
                                                    12.5,
                                                    colors().secondary,
                                                ))
                                                .frame(false),
                                            )
                                            .on_hover_text("Effect options & presets");
                                        let menu_id = ui.make_persistent_id(("fx_card_dots", eff_id));
                                        if dots_resp.clicked() {
                                            ui_state.select_effect(node, eff_id);
                                        }
                                        egui::Popup::menu(&dots_resp).id(menu_id).show(|ui| {
                                            ui.set_min_width(175.0);
                                            if matches!(effect.settings, EffectSettings::Vst3 { .. })
                                                && ui.button("Open Plug-in Window").clicked()
                                            {
                                                actions.push(UiAction::OpenEffectEditor {
                                                    target: node,
                                                    effect: eff_id,
                                                });
                                                ui.close();
                                            }
                                            let presets = EffectSettings::presets(kind);
                                            if !presets.is_empty() {
                                                ui.label(theme::text_semibold(
                                                    "Presets",
                                                    10.5,
                                                    colors().muted,
                                                ));
                                                for pr in &presets {
                                                    if ui.button(pr.name).clicked() {
                                                        effect.settings = pr.settings.clone();
                                                        eff_changed = true;
                                                        ui.close();
                                                    }
                                                }
                                                ui.separator();
                                            }
                                            if card_idx > 0 && ui.button("Move Left").clicked() {
                                                effect_move = Some((eff_id, card_idx - 1));
                                                ui.close();
                                            }
                                            if card_idx + 1 < total_fx
                                                && ui.button("Move Right").clicked()
                                            {
                                                effect_move = Some((eff_id, card_idx + 2));
                                                ui.close();
                                            }
                                            if ui
                                                .button(if effect.enabled {
                                                    "Bypass Effect"
                                                } else {
                                                    "Enable Effect"
                                                })
                                                .clicked()
                                            {
                                                effect.enabled = !effect.enabled;
                                                eff_changed = true;
                                                ui.close();
                                            }
                                            if ui.button("Remove Effect").clicked() {
                                                remove_ids.push(eff_id);
                                                ui.close();
                                            }
                                        });
                                    });
                                });

                                ui.add_space(6.0);

                                match &mut effect.settings {
                                    EffectSettings::Vst3 { .. } => {
                                        let is_loaded = audio.effect_parameter_target
                                            == Some(crate::routing::EffectTarget {
                                                node,
                                                effect: eff_id,
                                            })
                                            && !audio.effect_parameters.is_empty();
                                        if is_loaded {
                                            if audio.effect_parameters.iter().any(|p| p.can_automate && !p.read_only) {
                                                ui.menu_button("Automate Parameter…", |ui| {
                                                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                                        for parameter in audio.effect_parameters.iter().filter(|p| p.can_automate && !p.read_only) {
                                                            if ui.button(&parameter.name).clicked() {
                                                                actions.push(UiAction::AutomateVstParameter {
                                                                    target: crate::routing::EffectTarget { node, effect: eff_id },
                                                                    parameter: parameter.id, beat: audio.position_beats,
                                                                });
                                                                ui.close();
                                                            }
                                                        }
                                                    });
                                                });
                                            }
                                            let col_w = 134.0;
                                            egui::ScrollArea::vertical()
                                                .id_salt(("vst_fx_card_params", eff_id))
                                                .max_height(155.0)
                                                .show_rows(ui, 58.0, audio.effect_parameters.len().div_ceil(2), |ui, rows| {
                                                    egui::Grid::new(("vst_fx_grid", eff_id))
                                                        .num_columns(2)
                                                        .spacing([8.0, 8.0])
                                                        .start_row(rows.start)
                                                        .show(ui, |ui| {
                                                            for (i, param) in audio
                                                                .effect_parameters
                                                                .iter()
                                                                .skip(rows.start * 2)
                                                                .take(rows.len() * 2)
                                                                .enumerate()
                                                            {
                                                                let (nv, _) =
                                                                    widgets::draw_interactive_param_card(
                                                                        ui,
                                                                        ui.id().with((
                                                                            "fxp", eff_id, param.id,
                                                                        )),
                                                                        col_w,
                                                                        &param.name,
                                                                        &param.display,
                                                                        param.value as f32,
                                                                        param.default_value as f32,
                                                                        param.step_count,
                                                                        param.read_only,
                                                                        param.pending,
                                                                    );
                                                                if let Some(v) = nv {
                                                                    actions.push(
                                                                        UiAction::SetEffectParameter {
                                                                            target: node,
                                                                            effect: eff_id,
                                                                            id: param.id,
                                                                            value: f64::from(v),
                                                                        },
                                                                    );
                                                                }
                                                                if (i + 1) % 2 == 0 {
                                                                    ui.end_row();
                                                                }
                                                            }
                                                        });
                                                });
                                        } else {
                                            let viz_w = inner_card_w;
                                            draw_fx_viz_box(ui, viz_w, 82.0, |p, rect| {
                                                p.text(
                                                    Pos2::new(rect.center().x, rect.center().y - 8.0),
                                                    Align2::CENTER_CENTER,
                                                    super::effect_icon(EffectKind::Vst3),
                                                    theme::font_regular(22.0),
                                                    colors().accent,
                                                );
                                                p.text(
                                                    Pos2::new(rect.center().x, rect.center().y + 14.0),
                                                    Align2::CENTER_CENTER,
                                                    "VST3 Effect Plug-in",
                                                    theme::font_regular(11.0),
                                                    colors().muted,
                                                );
                                            });
                                            ui.add_space(10.0);
                                            ui.vertical_centered(|ui| {
                                                if theme::primary_button(
                                                    ui,
                                                    "Open Plug-in Window",
                                                    28.0,
                                                )
                                                .clicked()
                                                {
                                                    ui_state.select_effect(node, eff_id);
                                                    actions.push(UiAction::OpenEffectEditor {
                                                        target: node,
                                                        effect: eff_id,
                                                    });
                                                }
                                            });
                                        }
                                    }
                                    other => {
                                        let mix_tool = matches!(other, EffectSettings::Spectrum { .. } | EffectSettings::BusCompressor { .. } | EffectSettings::DynamicEq { .. });
                                        eff_changed |= show_native_effect_editor(ui, eff_id, other, actions, node, &sc_track_choices, effect.enabled);
                                        mix_checkpoint |= eff_changed && mix_tool;
                                    }
                                }

                                let supports_sc = matches!(
                                    effect.settings,
                                    EffectSettings::Compressor { .. } | EffectSettings::DynamicEq { .. } | EffectSettings::BusCompressor { .. }
                                ) || (matches!(effect.settings, EffectSettings::Vst3 { .. })
                                    && is_selected
                                    && audio.effect_sidechain_supported);
                                if supports_sc {
                                    ui.add_space(6.0);
                                    let eff_target = EffectTarget {
                                        node,
                                        effect: eff_id,
                                    };
                                    let current_sc = ui_state
                                        .project
                                        .routing
                                        .sidechains
                                        .iter()
                                        .find(|r| r.target == eff_target)
                                        .cloned();
                                    let sc_label = current_sc
                                        .as_ref()
                                        .map(|r| super::mixer_node_label(&ui_state.project, r.source))
                                        .unwrap_or_else(|| "None".to_string());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(theme::text_semibold(
                                            "Sidechain:",
                                            10.0,
                                            colors().muted,
                                        ));
                                        egui::ComboBox::from_id_salt(("fx_sc_src", eff_id))
                                            .width(142.0)
                                            .selected_text(&sc_label)
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(
                                                        current_sc.is_none(),
                                                        "None (Internal)",
                                                    )
                                                    .clicked()
                                                    && let Some(sc) = &current_sc
                                                {
                                                    ui_state.checkpoint();
                                                    let _ = routing::remove_sidechain(
                                                        &mut ui_state.project,
                                                        sc.id,
                                                    );
                                                    ui_state.project_changed();
                                                    actions.push(UiAction::ProjectChanged);
                                                }
                                                for (tid, tname) in &sc_track_choices {
                                                    let src = MixerNode::Track(*tid);
                                                    if src == node {
                                                        continue;
                                                    }
                                                    let active = current_sc
                                                        .as_ref()
                                                        .is_some_and(|r| r.source == src);
                                                    if ui.selectable_label(active, tname).clicked() {
                                                        ui_state.checkpoint();
                                                        let mut route = current_sc
                                                            .clone()
                                                            .unwrap_or_else(|| {
                                                                SidechainRoute::new(src, eff_target)
                                                            });
                                                        route.source = src;
                                                        let _ = routing::set_sidechain(
                                                            &mut ui_state.project,
                                                            route,
                                                        );
                                                        ui_state.project_changed();
                                                        actions.push(UiAction::ProjectChanged);
                                                    }
                                                }
                                                for (bid, bname) in &sc_bus_choices {
                                                    let src = MixerNode::Bus(*bid);
                                                    if src == node {
                                                        continue;
                                                    }
                                                    let active = current_sc
                                                        .as_ref()
                                                        .is_some_and(|r| r.source == src);
                                                    if ui
                                                        .selectable_label(
                                                            active,
                                                            format!("Bus: {bname}"),
                                                        )
                                                        .clicked()
                                                    {
                                                        ui_state.checkpoint();
                                                        let mut route = current_sc
                                                            .clone()
                                                            .unwrap_or_else(|| {
                                                                SidechainRoute::new(src, eff_target)
                                                            });
                                                        route.source = src;
                                                        let _ = routing::set_sidechain(
                                                            &mut ui_state.project,
                                                            route,
                                                        );
                                                        ui_state.project_changed();
                                                        actions.push(UiAction::ProjectChanged);
                                                    }
                                                }
                                            });
                                        if let Some(mut route) = current_sc {
                                            let is_pre = route.tap == SendTap::PreFader;
                                            if theme::active_pill_button(
                                                ui,
                                                if is_pre { "Pre" } else { "Post" },
                                                is_pre,
                                                20.0,
                                            )
                                            .on_hover_text("Toggle Pre/Post-fader sidechain tap")
                                            .clicked()
                                            {
                                                ui_state.checkpoint();
                                                route.tap = if is_pre {
                                                    SendTap::PostFader
                                                } else {
                                                    SendTap::PreFader
                                                };
                                                let _ = routing::set_sidechain(
                                                    &mut ui_state.project,
                                                    route,
                                                );
                                                ui_state.project_changed();
                                                actions.push(UiAction::ProjectChanged);
                                            }
                                        }
                                    });
                                }
                            });
                        });

                    cards.push((eff_id, card.response.rect));
                    if eff_changed {
                        updated_effects.push(effect);
                    }
                }

                // Dashed "+ Drop effect" card at the end of the rack
                let (drop_rect, drop_resp) =
                    ui.allocate_exact_size(Vec2::new(146.0, 216.0), Sense::click());
                ui.painter().rect_filled(
                    drop_rect,
                    egui::CornerRadius::same(5),
                    if drop_resp.hovered() {
                        colors().soft
                    } else {
                        colors().side
                    },
                );
                theme::dashed_rect_stroke(
                    ui.painter(),
                    drop_rect.shrink(0.5),
                    10.0,
                    if drop_resp.hovered() {
                        colors().accent
                    } else {
                        colors().edge
                    },
                    1.2,
                );
                ui.painter().text(
                    Pos2::new(drop_rect.center().x, drop_rect.center().y - 12.0),
                    Align2::CENTER_CENTER,
                    "+",
                    theme::font_bold(22.0),
                    if drop_resp.hovered() {
                        colors().accent
                    } else {
                        colors().muted
                    },
                );
                ui.painter().text(
                    Pos2::new(drop_rect.center().x, drop_rect.center().y + 12.0),
                    Align2::CENTER_CENTER,
                    "Add Effect",
                    theme::font_semibold(12.0),
                    if drop_resp.hovered() {
                        colors().accent
                    } else {
                        colors().secondary
                    },
                );
                let drop_pop = ui.make_persistent_id(("dock_drop_fx", node));
                fx_add_popup_menu(ui_state, &drop_resp, drop_pop, audio, actions, node);

                let clip = ui.clip_rect();
                let rack = clip.intersect(Rect::from_min_max(
                    Pos2::new(clip.left(), drop_rect.top()),
                    Pos2::new(clip.right(), ui.min_rect().bottom()),
                ));
                if let Some(payload) = egui::DragAndDrop::payload::<FxRackDrag>(ui.ctx())
                    && payload.project == project_id && payload.node == node
                    && !ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary))
                {
                    super::draw_drag_card(ui.ctx(), "fx_rack_drag_ghost", payload.icon,
                        &payload.name, "Move Effect", false);
                }
                if let Some(payload) = egui::DragAndDrop::payload::<FxRackDrag>(ui.ctx())
                    && payload.project == project_id
                    && payload.node == node
                    && rack.width() > 4.0
                    && ui.rect_contains_pointer(rack)
                    && let Some(pos) = ui.ctx().pointer_interact_pos()
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    let boundary = cards.iter().position(|(_, rect)| pos.x < rect.center().x)
                        .unwrap_or(cards.len());
                    let x = cards.get(boundary).map_or(drop_rect.left(), |(_, rect)| rect.left()) - 6.0;
                    let x = x.clamp(rack.left() + 2.0, rack.right() - 2.0);
                    ui.painter().rect_filled(
                        Rect::from_min_max(Pos2::new(x - 5.0, rack.top()), Pos2::new(x + 5.0, rack.bottom())),
                        5.0, colors().tint,
                    );
                    ui.painter().line_segment(
                        [Pos2::new(x, rack.top() + 2.0), Pos2::new(x, rack.bottom() - 2.0)],
                        Stroke::new(3.0_f32, colors().accent),
                    );
                    if ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary)) {
                        egui::DragAndDrop::take_payload::<FxRackDrag>(ui.ctx());
                        effect_move = Some((payload.effect, boundary));
                    } else {
                        let edge = 28.0;
                        let speed = ((rack.left() + edge - pos.x).max(0.0)
                            - (pos.x - rack.right() + edge).max(0.0)) * 18.0;
                        if speed != 0.0 {
                            let dt = ui.input(|i| i.stable_dt.min(0.04));
                            ui.scroll_with_delta_animation(
                                Vec2::new(speed * dt, 0.0),
                                egui::style::ScrollAnimation::none(),
                            );
                            ui.ctx().request_repaint();
                        }
                    }
                }
                if let Some((source, slot)) = effect_move {
                    move_rack_effect(ui_state, node, source, cards.get(slot).map(|(id, _)| *id), actions);
                }
            });
        });

    for eff_id in remove_ids {
        super::remove_effect(ui_state, node, eff_id, actions);
    }

    if !updated_effects.is_empty() {
        if mix_checkpoint { ui_state.checkpoint(); }
        if let Some(list) = node_effects_mut(ui_state, node) {
            for updated in updated_effects {
                if let Some(slot) = list.iter_mut().find(|e| e.id == updated.id) {
                    *slot = updated;
                }
            }
        }
        if let MixerNode::Track(id) = node
            && let Some(t) = ui_state.project.find_track_mut(id) {
                t.render_cache = None;
            }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

fn apply_effect_chain(
    ui_state: &mut DawUi,
    node: MixerNode,
    chain: Vec<AudioEffect>,
    actions: &mut Vec<UiAction>,
) {
    if chain.is_empty() {
        return;
    }
    ui_state.checkpoint();
    let first_added = chain.first().map(|e| e.id);
    let added = if let Some(list) = node_effects_mut(ui_state, node) {
        for eff in chain {
            if list.len() >= crate::effects::MAX_EFFECTS {
                break;
            }
            list.push(eff);
        }
        true
    } else {
        false
    };
    if added {
        if let MixerNode::Track(id) = node
            && let Some(t) = ui_state.project.find_track_mut(id) {
                t.render_cache = None;
            }
        if let Some(eid) = first_added {
            ui_state.selected_effect = Some(crate::routing::EffectTarget { node, effect: eid });
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

fn fx_add_popup_menu(
    ui_state: &mut DawUi,
    anchor: &egui::Response,
    pop_id: egui::Id,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    node: MixerNode,
) {
    egui::Popup::menu(anchor)
        .id(pop_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
        ui.set_min_width(215.0);
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            ui.label(theme::text_semibold("Built-in Audio FX", 10.5, colors().muted));
            for kind in EffectKind::ALL {
                let ico = super::effect_icon(kind);
                if ui.button(format!("{ico}  {}", kind.name())).clicked() {
                    super::add_native_effect(ui_state, node, kind, actions);
                    ui.close();
                }
            }
            let vst_fx: Vec<UiPlugin> = audio.plugins.iter().filter(|p| p.is_effect).cloned().collect();
            if !vst_fx.is_empty() {
                ui.separator();
                ui.label(theme::text_semibold("VST3 Effects", 10.5, colors().muted));
                let vst_ico = super::effect_icon(EffectKind::Vst3);
                for plug in vst_fx {
                    if ui.button(format!("{vst_ico}  {}", plug.name)).clicked() {
                        super::add_vst_effect(ui_state, node, &plug, actions);
                        ui.close();
                    }
                }
            }
        });
    });
}

fn draw_fx_viz_box(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    draw_fn: impl FnOnce(&egui::Painter, Rect),
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, egui::CornerRadius::same(5), colors().side);
    p.rect_stroke(
        rect,
        egui::CornerRadius::same(5),
        Stroke::new(1.0_f32, colors().line),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(Vec2::new(8.0, 7.0));
    draw_fn(&p.with_clip_rect(rect.shrink(1.5)), inner);
    rect
}

fn draw_fx_curve(
    p: &egui::Painter,
    plot: Rect,
    samples: usize,
    eval_y_norm: impl Fn(f32) -> f32,
) {
    let steps = samples.max(8);
    let mut top_pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let tx = i as f32 / steps as f32;
        let yn = eval_y_norm(tx).clamp(0.03, 0.97);
        top_pts.push(Pos2::new(
            plot.left() + plot.width() * tx,
            plot.bottom() - plot.height() * yn,
        ));
    }
    let fill = colors().accent.gamma_multiply(0.12);
    for pair in top_pts.windows(2) {
        p.add(egui::Shape::convex_polygon(
            vec![
                pair[0],
                pair[1],
                Pos2::new(pair[1].x, plot.bottom()),
                Pos2::new(pair[0].x, plot.bottom()),
            ],
            fill,
            Stroke::NONE,
        ));
    }
    p.add(egui::Shape::line(top_pts, Stroke::new(2.0_f32, colors().accent)));
}

fn show_native_effect_editor(
    ui: &mut egui::Ui,
    eff_id: Uuid,
    settings: &mut EffectSettings,
    actions: &mut Vec<UiAction>,
    node: MixerNode,
    tracks: &[(Uuid,String)],
    enabled: bool,
) -> bool {
    let mut changed = false;
    let inner_w = ui.available_width().clamp(250.0, 280.0);

    match settings {
        EffectSettings::Spectrum { bands } => {
            changed |= super::spectrum_panel::show(ui,eff_id,node,tracks,bands,enabled);
        }
        EffectSettings::DynamicEq { .. } | EffectSettings::BusCompressor { .. } => {
            changed |= super::mix_controls::dynamics(ui, eff_id, settings);
        }
        EffectSettings::Eq { bands } => {
            let active_key = ui.id().with(("eq_active_band", eff_id));
            let mut active_band = ui.data(|d| d.get_temp::<usize>(active_key).unwrap_or(3));
            if active_band >= bands.len() {
                active_band = 0;
            }
            changed |= widgets::draw_interactive_eq_graph(
                ui,
                bands,
                &mut active_band,
                inner_w,
                82.0,
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (i, band) in bands.iter().enumerate() {
                    let active = active_band == i;
                    let enabled = band.enabled;
                    let (prect, presp) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::click());
                    let bg = if active {
                        colors().accent
                    } else if presp.hovered() {
                        colors().raised
                    } else {
                        Color32::TRANSPARENT
                    };
                    if bg != Color32::TRANSPARENT {
                        ui.painter().rect_filled(prect, egui::CornerRadius::same(5), bg);
                    }
                    ui.painter().text(
                        prect.center(),
                        Align2::CENTER_CENTER,
                        format!("{}", i + 1),
                        theme::font_semibold(10.5),
                        if active {
                            Color32::WHITE
                        } else if enabled {
                            colors().text
                        } else {
                            colors().faint
                        },
                    );
                    if presp.clicked() {
                        active_band = i;
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let b = &mut bands[active_band];
                    egui::ComboBox::from_id_salt(("eq_filter", eff_id, active_band))
                        .width(78.0)
                        .selected_text(format!("{:?}", b.filter))
                        .show_ui(ui, |ui| {
                            for f in [
                                EqFilter::HighPass,
                                EqFilter::LowShelf,
                                EqFilter::Bell,
                                EqFilter::HighShelf,
                                EqFilter::LowPass,
                            ] {
                                if ui.selectable_label(b.filter == f, format!("{f:?}")).clicked() {
                                    b.filter = f;
                                    b.enabled = true;
                                    changed = true;
                                }
                            }
                        });
                });
            });
            ui.add_space(4.0);

            let b = &mut bands[active_band];
            let k_w = ((inner_w - 8.0) / 3.0).max(74.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if widgets::knob_log_hz(
                    ui,
                    ui.id().with(("eq_hz", eff_id)),
                    k_w,
                    "Frequency",
                    &mut b.frequency_hz,
                    20.0,
                    20000.0,
                    1000.0,
                    13.5,
                ) {
                    b.enabled = true;
                    changed = true;
                }
                if widgets::knob_f32(
                    ui,
                    ui.id().with(("eq_gain", eff_id)),
                    k_w,
                    "Gain",
                    &mut b.gain_db,
                    -24.0,
                    24.0,
                    0.0,
                    13.5,
                    |v| format!("{v:+.1} dB"),
                ) {
                    b.enabled = true;
                    changed = true;
                }
                if widgets::knob_f32(
                    ui,
                    ui.id().with(("eq_q", eff_id)),
                    k_w,
                    "Q / Width",
                    &mut b.q,
                    0.1,
                    18.0,
                    0.707,
                    13.5,
                    |v| format!("{v:.2}"),
                ) {
                    b.enabled = true;
                    changed = true;
                }
            });
            ui.data_mut(|d| d.insert_temp(active_key, active_band));
        }
        EffectSettings::Reverb {
            mix,
            size,
            damping,
            predelay_ms,
            decay_seconds,
        } => {
            let rv_presets = EffectSettings::presets(EffectKind::Reverb);
            let active_preset = rv_presets
                .iter()
                .find(|p| match p.settings {
                    EffectSettings::Reverb {
                        mix: pm,
                        size: ps,
                        damping: pd,
                        predelay_ms: pp,
                        decay_seconds: pt,
                    } => {
                        (pm - *mix).abs() < 0.015
                            && (ps - *size).abs() < 0.015
                            && (pd - *damping).abs() < 0.015
                            && (pp - *predelay_ms).abs() < 1.5
                            && pt == *decay_seconds
                    }
                    _ => false,
                })
                .map(|p| p.name)
                .unwrap_or("Custom");
            egui::ComboBox::from_id_salt(("rv_preset_box", eff_id))
                .width(inner_w)
                .selected_text(active_preset)
                .show_ui(ui, |ui| {
                    for pr in &rv_presets {
                        if let EffectSettings::Reverb {
                            mix: pm,
                            size: ps,
                            damping: pd,
                            predelay_ms: pp,
                            decay_seconds: pt,
                        } = pr.settings
                            && ui.selectable_label(active_preset == pr.name, pr.name).clicked() {
                                *mix = pm;
                                *size = ps;
                                *damping = pd;
                                *predelay_ms = pp;
                                *decay_seconds = pt;
                                changed = true;
                            }
                    }
                });
            let room_decay = crate::effects::reverb_room_decay_seconds(*size) as f32;
            let mut decay = decay_seconds.unwrap_or(room_decay);
            ui.add_space(6.0);
            widgets::draw_reverb_waveform_params(
                ui,
                inner_w,
                58.0,
                decay,
                *damping,
                *predelay_ms,
                *mix,
            );
            ui.add_space(6.0);
            let k_w = ((inner_w - 12.0) / 4.0).max(58.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("rv_mix", eff_id)), k_w, "Wet", mix, 0.0, 1.0, 0.25, 13.0, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("rv_sz", eff_id)), k_w, "Room", size, 0.0, 1.0, 0.5, 13.0, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("rv_dmp", eff_id)), k_w, "Damp", damping, 0.0, 1.0, 0.4, 13.0, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("rv_pre", eff_id)), k_w, "Pre-dly", predelay_ms, 0.0, 200.0, 12.0, 13.0, |v| format!("{v:.0}ms"));
            });
            ui.horizontal(|ui| {
                if ui
                    .add(egui::DragValue::new(&mut decay).prefix("Decay ").suffix(" s")
                        .range(0.2..=12.0).speed(0.04).fixed_decimals(2))
                    .on_hover_text("Nominal time for the reverb tail to fall by 60 dB")
                    .changed()
                {
                    *decay_seconds = Some(decay);
                    changed = true;
                }
                if decay_seconds.is_some() && ui.small_button("Link to Room").clicked() {
                    *decay_seconds = None;
                    changed = true;
                }
            });
        }
        EffectSettings::Compressor {
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
            knee_db,
            makeup_db,
        } => {
            widgets::draw_compressor_graph_params(
                ui,
                inner_w,
                82.0,
                *threshold_db,
                *ratio,
                *makeup_db,
            );
            ui.add_space(6.0);
            let k_w = ((inner_w - 10.0) / 6.0).max(44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("cp_th", eff_id)), k_w, "Thresh", threshold_db, -60.0, 0.0, -18.0, 12.0, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("cp_rat", eff_id)), k_w, "Ratio", ratio, 1.0, 20.0, 4.0, 12.0, |v| format!("{v:.0}:1"));
                changed |= widgets::knob_f32(ui, ui.id().with(("cp_atk", eff_id)), k_w, "Attack", attack_ms, 0.1, 100.0, 10.0, 12.0, |v| format!("{v:.0}ms"));
                changed |= widgets::knob_f32(ui, ui.id().with(("cp_rel", eff_id)), k_w, "Release", release_ms, 10.0, 2000.0, 120.0, 12.0, |v| format!("{v:.0}ms"));
                changed |= widgets::knob_f32(ui, ui.id().with(("cp_kn", eff_id)), k_w, "Knee", knee_db, 0.0, 24.0, 4.0, 12.0, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("cp_mk", eff_id)), k_w, "Makeup", makeup_db, -12.0, 24.0, 0.0, 12.0, |v| format!("{v:+.0}dB"));
            });
        }
        EffectSettings::Delay { time_ms, feedback, mix, repeats_low_pass_hz } => {
            let tm = *time_ms;
            let fb = *feedback;
            let mx = *mix;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                let taps = 8usize;
                let spacing_factor = (tm / 2000.0).clamp(0.18, 1.0);
                for i in 0..taps {
                    let x = plot.left() + (i as f32 / (taps as f32 - 0.5)) * plot.width() * spacing_factor;
                    if x > plot.right() {
                        break;
                    }
                    let amp = if i == 0 {
                        0.85
                    } else {
                        fb.clamp(0.05, 0.95).powi(i as i32) * (0.35 + 0.65 * mx)
                    };
                    let top_y = plot.bottom() - plot.height() * amp.clamp(0.06, 0.92);
                    p.line_segment(
                        [Pos2::new(x, plot.bottom()), Pos2::new(x, top_y)],
                        Stroke::new(3.0_f32, if i == 0 { colors().muted } else { colors().accent }),
                    );
                }
                p.text(
                    Pos2::new(plot.right() - 2.0, plot.top() + 2.0),
                    Align2::RIGHT_TOP,
                    format!("{tm:.0} ms · {:.0}% FB", fb * 100.0),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            let k_w = ((inner_w - 8.0) / 3.0).max(74.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("dl_t", eff_id)), k_w, "Time", time_ms, 1.0, 2000.0, 320.0, 13.5, |v| format!("{v:.0}ms"));
                changed |= widgets::knob_f32(ui, ui.id().with(("dl_f", eff_id)), k_w, "Feedback", feedback, 0.0, 0.95, 0.35, 13.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("dl_m", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 0.25, 13.5, |v| format!("{:.0}%", v * 100.0));
            });
            ui.horizontal(|ui| {
                let mut active = repeats_low_pass_hz.is_some();
                if ui.checkbox(&mut active, "Filter repeats").changed() {
                    *repeats_low_pass_hz = active.then_some(4000.0);
                    changed = true;
                }
                if let Some(hz) = repeats_low_pass_hz {
                    changed |= ui
                        .add(egui::DragValue::new(hz).range(500.0..=16000.0).speed(40.0).suffix(" Hz"))
                        .on_hover_text("Low-pass cutoff in the delay feedback path")
                        .changed();
                }
            });
        }
        EffectSettings::Chorus { rate_hz, depth_ms, mix } => {
            let rt = *rate_hz;
            let dp = *depth_ms;
            let mx = *mix;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                let cy = plot.center().y;
                let cyc = (1.5 + rt * 0.65).clamp(1.5, 8.0);
                let amp = (plot.height() * 0.22 * (0.35 + dp / 15.0)).min(plot.height() * 0.42);
                let phase = 0.6 + dp * 0.14;
                let mut pts1 = Vec::with_capacity(49);
                let mut pts2 = Vec::with_capacity(49);
                for i in 0..=48 {
                    let t = i as f32 / 48.0;
                    let x = plot.left() + plot.width() * t;
                    let a = t * cyc * std::f32::consts::TAU;
                    pts1.push(Pos2::new(x, cy - a.sin() * amp * (0.4 + 0.6 * mx)));
                    pts2.push(Pos2::new(x, cy - (a + phase).sin() * amp * 0.72));
                }
                p.add(egui::Shape::line(pts2, Stroke::new(1.5_f32, colors().outline)));
                p.add(egui::Shape::line(pts1, Stroke::new(2.0_f32, colors().accent)));
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.bottom() - 2.0),
                    Align2::LEFT_BOTTOM,
                    format!("{rt:.2} Hz · {dp:.1} ms"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            let k_w = ((inner_w - 8.0) / 3.0).max(74.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("ch_r", eff_id)), k_w, "Rate", rate_hz, 0.05, 10.0, 1.2, 13.5, |v| format!("{v:.2}Hz"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ch_d", eff_id)), k_w, "Depth", depth_ms, 0.1, 15.0, 4.5, 13.5, |v| format!("{v:.1}ms"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ch_m", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 0.4, 13.5, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::Saturation { drive_db, mix } => {
            let dr = *drive_db;
            let mx = *mix;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                p.line_segment(
                    [Pos2::new(plot.left(), plot.bottom()), Pos2::new(plot.right(), plot.top())],
                    Stroke::new(1.0_f32, colors().edge),
                );
                let gain = 1.0 + (dr / 12.0).clamp(0.0, 3.5);
                draw_fx_curve(p, plot, 40, |tx| {
                    let shaped = (tx * gain).tanh() / gain.tanh().max(0.2);
                    tx * (1.0 - mx) + shaped * mx
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("+{dr:.1} dB Drive"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            let k_w = ((inner_w - 8.0) / 2.0).max(100.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("sat_d", eff_id)), k_w, "Drive", drive_db, 0.0, 36.0, 6.0, 14.0, |v| format!("{v:.1}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("sat_m", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 0.5, 14.0, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::Distortion {
            drive_db,
            tightness,
            tone_hz,
            presence,
            gate_db,
            output_db,
            mix,
        } => {
            let dr = *drive_db;
            let tg = *tightness;
            let tn = *tone_hz;
            draw_fx_viz_box(ui, inner_w, 60.0, |p, plot| {
                let gain = 1.5 + (dr / 10.0).clamp(0.0, 5.0);
                let asym = 0.15 * tg;
                draw_fx_curve(p, plot, 44, |tx| {
                    let x = tx * 2.0 - 1.0;
                    let y = (x * gain + asym).tanh().clamp(-0.92, 0.92);
                    0.5 + 0.45 * y
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("{dr:.1} dB · {tn:.0} Hz"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(4.0);
            let k4 = ((inner_w - 12.0) / 4.0).max(58.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("ds_dr", eff_id)), k4, "Drive", drive_db, 0.0, 48.0, 22.0, 11.5, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ds_tg", eff_id)), k4, "Tight", tightness, 0.0, 1.0, 0.5, 11.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_log_hz(ui, ui.id().with(("ds_tn", eff_id)), k4, "Tone", tone_hz, 1200.0, 16000.0, 5200.0, 11.5);
                changed |= widgets::knob_f32(ui, ui.id().with(("ds_pr", eff_id)), k4, "Pres", presence, 0.0, 1.0, 0.5, 11.5, |v| format!("{:.0}%", v * 100.0));
            });
            let k3 = ((inner_w - 8.0) / 3.0).max(74.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("ds_gt", eff_id)), k3, "Gate", gate_db, -80.0, 0.0, -60.0, 11.5, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ds_ou", eff_id)), k3, "Out", output_db, -24.0, 12.0, 0.0, 11.5, |v| format!("{v:+.1}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ds_mx", eff_id)), k3, "Mix", mix, 0.0, 1.0, 1.0, 11.5, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::Overdrive {
            drive_db,
            tone_hz,
            bite,
            output_db,
            mix,
        } => {
            let dr = *drive_db;
            let bt = *bite;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                let gain = 1.2 + (dr / 9.0).clamp(0.0, 4.0);
                draw_fx_curve(p, plot, 42, |tx| {
                    let x = tx * 2.0 - 1.0;
                    let clip = (x * gain).tanh() * (1.0 - bt * 0.15) + x.signum() * bt * 0.12;
                    0.5 + 0.44 * clip.clamp(-1.0, 1.0)
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("+{dr:.1} dB · Bite {:.0}%", bt * 100.0),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            let k_w = ((inner_w - 12.0) / 5.0).max(48.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("od_dr", eff_id)), k_w, "Drive", drive_db, 0.0, 36.0, 14.0, 12.5, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_log_hz(ui, ui.id().with(("od_tn", eff_id)), k_w, "Tone", tone_hz, 700.0, 14000.0, 4200.0, 12.5);
                changed |= widgets::knob_f32(ui, ui.id().with(("od_bt", eff_id)), k_w, "Bite", bite, 0.0, 1.0, 0.5, 12.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("od_ou", eff_id)), k_w, "Out", output_db, -24.0, 12.0, 0.0, 12.5, |v| format!("{v:+.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("od_mx", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 1.0, 12.5, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::Fuzz {
            drive_db,
            tone_hz,
            bias,
            sag,
            output_db,
            mix,
        } => {
            let dr = *drive_db;
            let bs = *bias;
            let sg = *sag;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                let gain = 2.0 + (dr / 7.0).clamp(0.0, 6.0);
                draw_fx_curve(p, plot, 44, |tx| {
                    let x = tx * 2.0 - 1.0;
                    let sag_mod = 1.0 - sg * 0.25 * x.abs();
                    let y = ((x + bs * 0.35) * gain).tanh() * sag_mod;
                    0.5 + 0.44 * y.clamp(-1.0, 1.0)
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("Fuzz +{dr:.0} dB · Sag {:.0}%", sg * 100.0),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            let k_w = ((inner_w - 10.0) / 6.0).max(44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("fz_dr", eff_id)), k_w, "Drive", drive_db, 0.0, 48.0, 26.0, 12.0, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_log_hz(ui, ui.id().with(("fz_tn", eff_id)), k_w, "Tone", tone_hz, 700.0, 14000.0, 3800.0, 12.0);
                changed |= widgets::knob_f32(ui, ui.id().with(("fz_bs", eff_id)), k_w, "Bias", bias, -1.0, 1.0, 0.0, 12.0, |v| format!("{v:+.2}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("fz_sg", eff_id)), k_w, "Sag", sag, 0.0, 1.0, 0.3, 12.0, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("fz_ou", eff_id)), k_w, "Out", output_db, -24.0, 12.0, 0.0, 12.0, |v| format!("{v:+.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("fz_mx", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 1.0, 12.0, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::SuperThin {
            low_cut_hz,
            high_cut_hz,
            focus_hz,
            resonance,
            edge,
            output_db,
            mix,
        } => {
            let lc = *low_cut_hz;
            let hc = *high_cut_hz;
            let fc = *focus_hz;
            let rs = *resonance;
            draw_fx_viz_box(ui, inner_w, 60.0, |p, plot| {
                let lmin = 40.0_f32.log10();
                let lmax = 20000.0_f32.log10();
                draw_fx_curve(p, plot, 48, |tx| {
                    let f = 10.0_f32.powf(lmin + (lmax - lmin) * tx);
                    let hp = if f < lc { (f / lc).powi(2) } else { 1.0 };
                    let lp = if f > hc { (hc / f).powi(2) } else { 1.0 };
                    let diff = (f.log10() - fc.clamp(100.0, 12000.0).log10()) / 0.25;
                    let peak = 1.0 + rs * 0.9 * (-diff * diff).exp();
                    (hp * lp * peak * 0.5).clamp(0.04, 0.95)
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("{lc:.0}–{hc:.0} Hz · {fc:.0} Hz"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(4.0);
            let k4 = ((inner_w - 12.0) / 4.0).max(58.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                changed |= widgets::knob_log_hz(ui, ui.id().with(("st_lc", eff_id)), k4, "LoCut", low_cut_hz, 60.0, 1200.0, 280.0, 11.5);
                changed |= widgets::knob_log_hz(ui, ui.id().with(("st_hc", eff_id)), k4, "HiCut", high_cut_hz, 1200.0, 18000.0, 4800.0, 11.5);
                changed |= widgets::knob_log_hz(ui, ui.id().with(("st_fc", eff_id)), k4, "Focus", focus_hz, 400.0, 6000.0, 1600.0, 11.5);
                changed |= widgets::knob_f32(ui, ui.id().with(("st_rs", eff_id)), k4, "Reso", resonance, 0.0, 1.0, 0.35, 11.5, |v| format!("{:.0}%", v * 100.0));
            });
            let k3 = ((inner_w - 8.0) / 3.0).max(74.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("st_ed", eff_id)), k3, "Edge", edge, 0.0, 1.0, 0.5, 11.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("st_ou", eff_id)), k3, "Out", output_db, -24.0, 12.0, 0.0, 11.5, |v| format!("{v:+.1}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("st_mx", eff_id)), k3, "Mix", mix, 0.0, 1.0, 1.0, 11.5, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::Limiter { ceiling_db, release_ms, true_peak } => {
            let cl = *ceiling_db;
            let tp = *true_peak;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                p.line_segment(
                    [Pos2::new(plot.left(), plot.bottom()), Pos2::new(plot.right(), plot.top())],
                    Stroke::new(1.0_f32, colors().edge),
                );
                let ceil_norm = ((cl + 24.0) / 24.0).clamp(0.12, 0.94);
                draw_fx_curve(p, plot, 32, |tx| tx.min(ceil_norm));
                let mode_tag = if tp { " · TP 4x" } else { " · Sample" };
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.bottom() - 2.0),
                    Align2::LEFT_BOTTOM,
                    format!("Ceiling {cl:.1} dB{mode_tag}"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::active_pill_button(ui, "4x True-Peak", *true_peak, 24.0).clicked() {
                    *true_peak = !*true_peak;
                    changed = true;
                }
            });
            ui.add_space(4.0);
            let k_w = ((inner_w - 8.0) / 2.0).max(100.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("lm_c", eff_id)), k_w, "Ceiling", ceiling_db, -24.0, 0.0, -0.5, 14.0, |v| format!("{v:.1}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("lm_r", eff_id)), k_w, "Release", release_ms, 10.0, 2000.0, 80.0, 14.0, |v| format!("{v:.0}ms"));
            });
        }
        EffectSettings::Gain { gain_db } => {
            let db = *gain_db;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                let norm = ((db + 60.0) / 84.0).clamp(0.02, 1.0);
                let bar = Rect::from_min_max(
                    Pos2::new(plot.left() + 6.0, plot.center().y - 6.0),
                    Pos2::new(plot.right() - 6.0, plot.center().y + 6.0),
                );
                p.rect_filled(bar, egui::CornerRadius::same(4), colors().line);
                p.rect_filled(
                    Rect::from_min_size(bar.min, Vec2::new(bar.width() * norm, bar.height())),
                    egui::CornerRadius::same(4),
                    colors().accent,
                );
                p.text(
                    Pos2::new(plot.center().x, plot.top() + 8.0),
                    Align2::CENTER_TOP,
                    format!("{db:+.1} dB"),
                    theme::font_mono(11.0),
                    colors().text,
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let pad = ((inner_w - 96.0) * 0.5).max(0.0);
                ui.add_space(pad);
                changed |= widgets::knob_f32(ui, ui.id().with(("gn_db", eff_id)), 96.0, "Gain", gain_db, -60.0, 24.0, 0.0, 15.0, |v| format!("{v:+.1}dB"));
            });
        }
        EffectSettings::StereoWidth { width } => {
            let w = *width;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                let c = plot.center();
                let hw = (plot.width() * 0.42 * (w * 0.5).clamp(0.04, 1.0)).max(3.0);
                let hh = plot.height() * 0.40;
                p.add(egui::Shape::convex_polygon(
                    vec![
                        Pos2::new(c.x, c.y - hh),
                        Pos2::new(c.x + hw, c.y),
                        Pos2::new(c.x, c.y + hh),
                        Pos2::new(c.x - hw, c.y),
                    ],
                    colors().accent.gamma_multiply(0.18),
                    Stroke::new(2.0_f32, colors().accent),
                ));
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.bottom() - 2.0),
                    Align2::LEFT_BOTTOM,
                    format!("Width {:.0}%", w * 100.0),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let pad = ((inner_w - 96.0) * 0.5).max(0.0);
                ui.add_space(pad);
                changed |= widgets::knob_f32(ui, ui.id().with(("sw_w", eff_id)), 96.0, "Width", width, 0.0, 2.0, 1.0, 15.0, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::GuitarFocus {
            low_cut_hz,
            body_hz,
            body_db,
            definition,
            input_trim_db,
            mix,
        } => {
            let lc = *low_cut_hz;
            let bhz = *body_hz;
            let bdb = *body_db;
            let def = *definition;
            draw_fx_viz_box(ui, inner_w, 82.0, |p, plot| {
                let lmin = 30.0_f32.log10();
                let lmax = 12000.0_f32.log10();
                draw_fx_curve(p, plot, 44, |tx| {
                    let f = 10.0_f32.powf(lmin + (lmax - lmin) * tx);
                    let lc_att = if f < lc { (f / lc).powi(2) } else { 1.0 };
                    let b_diff = (f.log10() - bhz.log10()) / 0.22;
                    let body = (bdb / 18.0) * (-b_diff * b_diff).exp();
                    let air = def * 0.25 * tx.powi(2);
                    (0.55 * lc_att + body + air).clamp(0.05, 0.95)
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("HPF {lc:.0}Hz · Body {bdb:+.1}dB"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(6.0);
            let k_w = ((inner_w - 10.0) / 6.0).max(44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= widgets::knob_log_hz(ui, ui.id().with(("gf_lc", eff_id)), k_w, "LoCut", low_cut_hz, 30.0, 200.0, 90.0, 12.0);
                changed |= widgets::knob_log_hz(ui, ui.id().with(("gf_bhz", eff_id)), k_w, "BodyHz", body_hz, 150.0, 700.0, 280.0, 12.0);
                changed |= widgets::knob_f32(ui, ui.id().with(("gf_bdb", eff_id)), k_w, "Body", body_db, -9.0, 3.0, -2.0, 12.0, |v| format!("{v:+.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gf_def", eff_id)), k_w, "Def", definition, 0.0, 1.0, 0.5, 12.0, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("gf_in", eff_id)), k_w, "Trim", input_trim_db, -18.0, 6.0, 0.0, 12.0, |v| format!("{v:+.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gf_mx", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 1.0, 12.0, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::Forge { patch, files } => {
            let key = egui::Id::new(("forge-editor", eff_id));
            let mut open = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
            let rig = &noctave_forge::factory()[patch.ix(0)];
            ui.label(theme::text_semibold(rig.name, 15., colors().text));
            ui.label(theme::text_regular(rig.genre, 12., colors().muted));
            if theme::primary_button(ui, "Open Noctave Forge", 30.).clicked() { open = true; }
            if open {
                egui::Window::new("Noctave Forge").id(key.with("window")).open(&mut open)
                    .default_size(egui::vec2(1000.,636.)).resizable(true).scroll([true,true])
                    .show(ui.ctx(), |ui| {
                        let result = noctave_forge::native_editor(ui, patch, files, eff_id.as_u128());
                        changed |= result.changed;
                        if let Some(take) = result.audition {
                            actions.push(UiAction::PreviewLibrary(Box::new(crate::audition::Sound::Forge {
                                take, patch: patch.clone(), files: files.clone(),
                            })));
                        }
                    });
            }
            ui.data_mut(|d| d.insert_temp(key, open));
        }
        EffectSettings::GuitarAmpCab {
            cabinet,
            gain_db,
            bass_db,
            mid_db,
            treble_db,
            presence_db,
            cab_darken,
            output_db,
            mix,
        } => {
            let cab = *cabinet;
            let gd = *gain_db;
            let b_db = *bass_db;
            let m_db = *mid_db;
            let t_db = *treble_db;
            let p_db = *presence_db;
            let dark = *cab_darken;
            draw_fx_viz_box(ui, inner_w, 68.0, |p, plot| {
                let lmin = 40.0_f32.log10();
                let lmax = 12000.0_f32.log10();
                let res_hz = match cab {
                    CabType::Combo1x12 => 145.0_f32,
                    CabType::Stack4x12 => 112.0_f32,
                    CabType::Open2x12 => 170.0_f32,
                    CabType::Vintage1x15 => 92.0_f32,
                };
                let lpf_hz = (5200.0 - dark * 2600.0).clamp(1800.0, 6000.0);
                draw_fx_curve(p, plot, 48, |tx| {
                    let f = 10.0_f32.powf(lmin + (lmax - lmin) * tx);
                    let bass = (b_db / 24.0) * (1.0 / (1.0 + (f / 140.0).powi(2)));
                    let mid_d = (f.log10() - 700.0_f32.log10()) / 0.25;
                    let mid = (m_db / 24.0) * (-mid_d * mid_d).exp();
                    let treb = (t_db / 24.0) * (f / (f + 2200.0));
                    let pres = (p_db / 24.0) * (f / (f + 4200.0));
                    let res_d = (f.log10() - res_hz.log10()) / 0.14;
                    let res = 0.12 * (-res_d * res_d).exp();
                    let cab_cut = 1.0 / (1.0 + (f / lpf_hz).powi(3));
                    let sub_cut = (f / 75.0).powi(2) / (1.0 + (f / 75.0).powi(2));
                    ((0.52 + bass + mid + treb + pres + res) * cab_cut * sub_cut).clamp(0.04, 0.95)
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("{} · +{gd:.1}dB · Dark {:.0}%", cab.label(), dark * 100.0),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for &c in &CabType::ALL {
                    if theme::active_pill_button(ui, c.label(), *cabinet == c, 20.0).clicked() {
                        *cabinet = c;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            let k_w = ((inner_w - 6.0) / 4.0).max(46.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_gn", eff_id)), k_w, "Gain", gain_db, 0.0, 42.0, 11.0, 11.5, |v| format!("+{v:.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_bs", eff_id)), k_w, "Bass", bass_db, -12.0, 12.0, 0.5, 11.5, |v| format!("{v:+.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_md", eff_id)), k_w, "Mid", mid_db, -12.0, 12.0, 1.5, 11.5, |v| format!("{v:+.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_tr", eff_id)), k_w, "Treble", treble_db, -12.0, 12.0, 1.0, 11.5, |v| format!("{v:+.1}"));
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_pr", eff_id)), k_w, "Pres", presence_db, -6.0, 12.0, 1.5, 11.5, |v| format!("{v:+.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_dk", eff_id)), k_w, "CabDark", cab_darken, 0.0, 1.0, 0.35, 11.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_out", eff_id)), k_w, "Out", output_db, -24.0, 12.0, -2.0, 11.5, |v| format!("{v:+.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gac_mx", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 1.0, 11.5, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::GuitarDenoise {
            noise_floor_db,
            reduction_db,
            sensitivity,
            transient_protect,
            release_ms,
            hum_hz,
            mix,
        } => {
            let nf = *noise_floor_db;
            let rd = *reduction_db;
            let hum = *hum_hz;
            draw_fx_viz_box(ui, inner_w, 54.0, |p, plot| {
                let thresh_t = ((nf + 100.0) / 75.0).clamp(0.15, 0.85);
                let red_drop = (rd / 30.0).clamp(0.1, 0.9);
                draw_fx_curve(p, plot, 36, |tx| {
                    if tx < thresh_t {
                        tx * (1.0 - red_drop * 0.7)
                    } else {
                        tx
                    }
                });
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("Floor {nf:.0}dB · -{rd:.0}dB · Hum {hum:.0}Hz"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(theme::text_regular("Hum:", 10.5, colors().muted));
                for (h, lbl) in [(0.0f32, "Off"), (50.0, "50Hz"), (60.0, "60Hz")] {
                    if theme::active_pill_button(ui, lbl, (*hum_hz - h).abs() < 0.1, 20.0).clicked()
                    {
                        *hum_hz = h;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            let k_w = ((inner_w - 10.0) / 6.0).max(44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("gd_nf", eff_id)), k_w, "Floor", noise_floor_db, -100.0, -25.0, -60.0, 11.5, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gd_rd", eff_id)), k_w, "Reduct", reduction_db, 0.0, 30.0, 14.0, 11.5, |v| format!("{v:.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gd_sn", eff_id)), k_w, "Sens", sensitivity, 0.5, 3.0, 1.2, 11.5, |v| format!("{v:.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gd_tp", eff_id)), k_w, "Trans", transient_protect, 0.0, 1.0, 0.6, 11.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("gd_rl", eff_id)), k_w, "Rel", release_ms, 20.0, 500.0, 80.0, 11.5, |v| format!("{v:.0}ms"));
                changed |= widgets::knob_f32(ui, ui.id().with(("gd_mx", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 1.0, 11.5, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::PitchShift {
            quality,
            semitones,
            cents,
            tone_preserve,
            transient_protect,
            output_db,
            mix,
        } => {
            let st = *semitones;
            let cn = *cents;
            draw_fx_viz_box(ui, inner_w, 54.0, |p, plot| {
                let shift_t = ((st + 24.0) / 36.0).clamp(0.05, 0.95);
                let orig_x = plot.left() + plot.width() * (24.0 / 36.0);
                let dest_x = plot.left() + plot.width() * shift_t;
                p.line_segment(
                    [Pos2::new(orig_x, plot.bottom()), Pos2::new(orig_x, plot.top() + 12.0)],
                    Stroke::new(2.0_f32, colors().edge),
                );
                p.line_segment(
                    [Pos2::new(orig_x, plot.center().y), Pos2::new(dest_x, plot.center().y)],
                    Stroke::new(1.5_f32, colors().accent),
                );
                p.line_segment(
                    [Pos2::new(dest_x, plot.bottom()), Pos2::new(dest_x, plot.top() + 8.0)],
                    Stroke::new(3.0_f32, colors().accent),
                );
                p.text(
                    Pos2::new(plot.left() + 2.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("{st:+.1} st · {cn:+.0} c"),
                    theme::font_mono(9.5),
                    colors().muted,
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(theme::text_regular("Mode:", 10.5, colors().muted));
                for q in [PitchQuality::Quick, PitchQuality::Live, PitchQuality::Detail] {
                    if theme::active_pill_button(ui, &format!("{q:?}"), *quality == q, 20.0).clicked()
                    {
                        *quality = q;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            let k_w = ((inner_w - 10.0) / 6.0).max(44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                changed |= widgets::knob_f32(ui, ui.id().with(("ps_st", eff_id)), k_w, "Semi", semitones, -24.0, 12.0, 0.0, 11.5, |v| format!("{v:+.1}"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ps_cn", eff_id)), k_w, "Cents", cents, -100.0, 100.0, 0.0, 11.5, |v| format!("{v:+.0}c"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ps_tp", eff_id)), k_w, "Formant", tone_preserve, 0.0, 1.0, 0.5, 11.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("ps_tr", eff_id)), k_w, "Trans", transient_protect, 0.0, 1.0, 0.5, 11.5, |v| format!("{:.0}%", v * 100.0));
                changed |= widgets::knob_f32(ui, ui.id().with(("ps_ou", eff_id)), k_w, "Out", output_db, -24.0, 12.0, 0.0, 11.5, |v| format!("{v:+.0}dB"));
                changed |= widgets::knob_f32(ui, ui.id().with(("ps_mx", eff_id)), k_w, "Mix", mix, 0.0, 1.0, 1.0, 11.5, |v| format!("{:.0}%", v * 100.0));
            });
        }
        EffectSettings::Vst3 { .. } => {}
    }
    changed
}

// =========================================================================
// TAB: HARMONY
// =========================================================================

fn next_generator_seed(seed: u64) -> u64 {
    let mut value = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

fn generator_settings(ui: &mut egui::Ui, enabled: bool, controls: impl FnOnce(&mut egui::Ui)) {
    theme::inner_card_frame()
        .fill(colors().side)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(12.0, 7.0);
            ui.add_enabled_ui(enabled, controls);
        });
}

fn generator_row(ui: &mut egui::Ui, fields: impl FnOnce(&mut egui::Ui)) {
    ui.with_layout(egui::Layout::left_to_right(Align::Min).with_main_wrap(true), fields);
}

fn generator_field(ui: &mut egui::Ui, label: &str, width: f32, control: impl FnOnce(&mut egui::Ui)) {
    let width = width.min(ui.max_rect().width());
    ui.allocate_ui_with_layout(Vec2::new(width, 0.0), egui::Layout::top_down(Align::Min), |ui| {
        ui.set_min_width(width);
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(theme::text_semibold(label, 11.5, colors().secondary));
        control(ui);
    });
}

fn generator_slider(ui: &mut egui::Ui, label: &str, value: &mut f32, help: &str) {
    let width = ((ui.max_rect().width() - ui.spacing().item_spacing.x) / 2.0)
        .clamp(84.0, 146.0);
    generator_field(ui, label, width, |ui| {
        if width < 146.0 {
            ui.add(egui::DragValue::new(value).range(0.0..=1.0).speed(0.01).max_decimals(2))
                .on_hover_text(help);
            return;
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.spacing_mut().slider_width = 88.0;
        ui.visuals_mut().widgets.inactive.bg_fill = colors().edge;
        ui.add(egui::Slider::new(value, 0.0..=1.0).max_decimals(2).trailing_fill(true))
            .on_hover_text(help);
    });
}

fn show_seed_control(ui: &mut egui::Ui, seed: &mut u64) {
    generator_field(ui, "Variation seed", 250.0, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::DragValue::new(seed).speed(1.0))
                .on_hover_text("Reuse the same seed and settings to reproduce a variation.");
            if theme::outline_button(ui, "New Seed", 22.0).clicked() {
                *seed = next_generator_seed(*seed);
            }
        });
    });
}

fn show_section_range_control(
    ui: &mut egui::Ui,
    id_prefix: &str,
    sections: &[SongSection],
    beats_per_bar: f64,
    max_bars: f64,
    section: &mut Option<Uuid>,
    (start_beat, length_beats): (&mut f64, &mut f64),
) -> bool {
    let mut changed = false;
    let bar = beats_per_bar.max(0.25);
    let mut start_bar = (*start_beat / bar + 1.0).max(1.0);
    let mut len_bars = (*length_beats / bar).clamp(0.03125, max_bars);
    let sec_label = section
        .and_then(|sid| sections.iter().find(|s| s.id == sid))
        .map_or("Custom range", |s| s.name.as_str());

    egui::ComboBox::from_id_salt((id_prefix, "section"))
        .width(116.0)
        .truncate()
        .selected_text(sec_label)
        .show_ui(ui, |ui| {
            if ui.selectable_label(section.is_none(), "Custom range").clicked() {
                *section = None;
                changed = true;
            }
            for s in sections {
                if ui.selectable_label(*section == Some(s.id), &s.name).clicked() {
                    *section = Some(s.id);
                    start_bar = (s.start_beat / bar + 1.0).max(1.0);
                    len_bars = (s.length_beats / bar).clamp(0.03125, max_bars);
                    changed = true;
                }
            }
        })
        .response
        .on_hover_text(sec_label);

    let a = ui.add(
        egui::DragValue::new(&mut start_bar)
            .prefix("Bar ")
            .speed(0.25)
            .range(1.0..=25_000.0)
            .max_decimals(2),
    )
    .on_hover_text("Starting bar");
    let b = ui.add(
        egui::DragValue::new(&mut len_bars)
            .suffix(" bars")
            .speed(0.25)
            .range(0.03125..=max_bars)
            .max_decimals(2),
    )
    .on_hover_text("Length in bars");
    if a.changed() || b.changed() {
        *section = None;
        changed = true;
    }
    if changed {
        *start_beat = (start_bar - 1.0) * bar;
        *length_beats = (len_bars * bar).clamp(0.001, 4096.0);
    }
    changed
}

fn show_harmony_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let original = ui_state.project.harmony_generation.clone();
    let mut cfg = original.clone();
    let busy = ui_state.harmony_pending || audio.recording || audio.analysis_pending;
    let beats_per_bar = ui_state.project.beats_per_bar();

    let pitched_midi_tracks: Vec<(Uuid, String)> = ui_state
        .project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Midi && t.has_pitched_instrument())
        .map(|t| (t.id, t.name.clone()))
        .collect();
    let source_candidates: Vec<(Uuid, String, bool)> = ui_state
        .project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Idea || t.kind == TrackKind::Midi)
        .flat_map(|t| {
            t.clips.iter().filter_map(move |c| match (&t.kind, &c.content) {
                (TrackKind::Idea, ClipContent::Audio { .. }) => Some((
                    c.id,
                    format!("{} · {} (Idea)", t.name, c.name),
                    t.role.as_deref().is_none_or(|r| IdeaRole::classify(r).supports_pitch()),
                )),
                (TrackKind::Midi, ClipContent::Midi { notes }) if !notes.is_empty() => {
                    Some((c.id, format!("{} · {} (MIDI)", t.name, c.name), true))
                }
                _ => None,
            })
        })
        .collect();

    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} Harmony Generator", phosphor::regular::MUSIC_NOTES),
            13.0,
            colors().text,
        ));
        if ui_state.harmony_pending {
            ui.spinner();
            if theme::outline_button(ui, "Cancel", 26.0).clicked() {
                actions.push(UiAction::CancelHarmony);
            }
        } else {
            let can_gen = cfg.validate().is_ok() && !busy;
            ui.add_enabled_ui(can_gen, |ui| {
                if theme::primary_button(ui, "Generate Harmony", 26.0).clicked() {
                    if ui_state.harmony_previewing {
                        actions.push(UiAction::StopHarmonyPreview);
                    }
                    actions.push(UiAction::GenerateHarmony);
                }
            });
        }
        if theme::outline_button(ui, "Open Chord Map", 26.0).clicked() {
            ui_state.chord_map.open = true;
        }
    });

    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .id_salt("harmony_dock_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !ui_state.harmony_message.is_empty() {
                ui.label(theme::text_regular(
                    &ui_state.harmony_message,
                    11.5,
                    colors().muted,
                ));
            }
            generator_settings(ui, !busy, |ui| {
                generator_row(ui, |ui| {
                    generator_field(ui, "Harmony mode", 182.0, |ui| {
                        egui::ComboBox::from_id_salt("harm_mode_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(cfg.mode.name())
                            .show_ui(ui, |ui| {
                                for &m in HarmonyMode::ALL {
                                    ui.selectable_value(&mut cfg.mode, m, m.name());
                                }
                            });
                    });
                    generator_field(ui, "Source layers", 90.0, |ui| {
                        let src_label = if cfg.source_ids.is_empty() {
                            "All layers".to_string()
                        } else {
                            format!("{} selected", cfg.source_ids.len())
                        };
                        ui.menu_button(src_label, |ui| {
                            if ui
                                .selectable_label(cfg.source_ids.is_empty(), "All layers (Auto)")
                                .clicked()
                            {
                                cfg.source_ids.clear();
                            }
                            ui.separator();
                            for (cid, label, pitched) in &source_candidates {
                                let mut checked = cfg.source_ids.contains(cid);
                                if ui
                                    .add_enabled(*pitched, egui::Checkbox::new(&mut checked, label))
                                    .changed()
                                {
                                    if checked {
                                        cfg.source_ids.push(*cid);
                                    } else {
                                        cfg.source_ids.retain(|id| id != cid);
                                    }
                                }
                            }
                        })
                        .response
                        .on_hover_text("Choose which Idea audio and MIDI clips inform the harmony.");
                    });
                    generator_field(ui, "Genre", 158.0, |ui| {
                        egui::ComboBox::from_id_salt("harm_genre_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(cfg.genre.name())
                            .show_ui(ui, |ui| {
                                for &genre in HarmonyGenre::ALL {
                                    ui.selectable_value(&mut cfg.genre, genre, genre.name());
                                }
                            });
                    });
                    generator_field(ui, "Key & scale", 350.0, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            ui.checkbox(&mut cfg.auto_key, "Auto Key")
                                .on_hover_text("Detect the key from the selected source layers.");
                            ui.add_enabled(
                                cfg.auto_key,
                                egui::Checkbox::new(&mut cfg.auto_modal, "Auto Modal"),
                            )
                            .on_hover_text("Also detect Dorian, Mixolydian, and Lydian.");
                            ui.add_enabled_ui(!cfg.auto_key, |ui| {
                                let root_idx = cfg.root % 12;
                                egui::ComboBox::from_id_salt("harm_root_cb")
                                    .width(53.0)
                                    .selected_text(pitch_class_name(root_idx))
                                    .show_ui(ui, |ui| {
                                        for pc in 0..12u8 {
                                            ui.selectable_value(&mut cfg.root, pc, pitch_class_name(pc));
                                        }
                                    });
                            });
                            let mut chosen_mode = cfg.tonal_mode;
                            egui::ComboBox::from_id_salt("harm_tonal_cb")
                                .width(99.0)
                                .selected_text(chosen_mode.name())
                                .show_ui(ui, |ui| {
                                    for &t in TonalMode::ALL {
                                        ui.selectable_value(&mut chosen_mode, t, t.name());
                                    }
                                })
                                .response
                                .on_hover_text("Choosing a scale manually turns off Auto Key.");
                            if chosen_mode != cfg.tonal_mode {
                                cfg.tonal_mode = chosen_mode;
                                cfg.auto_key = false;
                            }
                        });
                    });
                });

                generator_row(ui, |ui| {
                    generator_field(ui, "Arrangement range", 296.0, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            show_section_range_control(
                                ui,
                                "harmony",
                                &ui_state.project.sections,
                                beats_per_bar,
                                64.0,
                                &mut cfg.section,
                                (&mut cfg.start_beat, &mut cfg.length_beats),
                            );
                        });
                    });
                    generator_field(ui, "Bars per chord", 92.0, |ui| {
                        ui.add(egui::DragValue::new(&mut cfg.bars_per_chord).range(1..=4));
                    });
                    generator_field(ui, "Audition instrument", 165.0, |ui| {
                        let selected = ui_state.harmony_audition_track();
                        let audition = selected
                            .and_then(|id| pitched_midi_tracks.iter().find(|(tid, _)| *tid == id))
                            .map_or("Default Synth", |(_, name)| name.as_str());
                        egui::ComboBox::from_id_salt("harm_audition_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(audition)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut ui_state.harmony_audition, None, "Default Synth");
                                for (tid, name) in &pitched_midi_tracks {
                                    ui.selectable_value(&mut ui_state.harmony_audition, Some(*tid), name);
                                }
                            })
                            .response
                            .on_hover_text(format!("Audition with {audition}"));
                    });
                    generator_field(ui, "Mood", 108.0, |ui| {
                        ui.add_enabled_ui(cfg.genre != HarmonyGenre::JapaneseMathRock, |ui| {
                            egui::ComboBox::from_id_salt("harm_mood_cb")
                                .width(ui.available_width())
                                .selected_text(cfg.mood.name())
                                .show_ui(ui, |ui| {
                                    for &m in HarmonyMood::ALL {
                                        ui.selectable_value(&mut cfg.mood, m, m.name());
                                    }
                                });
                        })
                        .response
                        .on_disabled_hover_text("This genre uses its own chord graph.");
                    });
                    generator_field(ui, "Additional MIDI", 172.0, |ui| {
                        ui.checkbox(&mut cfg.include_parts, "Include accompaniment")
                            .on_hover_text("Generate supporting MIDI parts alongside the chord lane.");
                    });
                });

                ui.collapsing("Advanced · Complexity, creativity & seed", |ui| {
                    generator_row(ui, |ui| {
                        generator_slider(ui, "Complexity", &mut cfg.complexity, "Favors richer chord voicings.");
                        generator_slider(ui, "Creativity", &mut cfg.creativity, "Allows less predictable chord choices.");
                        show_seed_control(ui, &mut cfg.seed);
                    });
                });
            });

            if cfg != original {
                ui_state.project.harmony_generation = cfg.clone();
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                if ui_state.harmony_previewing {
                    actions.push(UiAction::StopHarmonyPreview);
                }
            }

            ui.add_space(6.0);
            if let Some(mut preview) = ui_state.harmony_preview_state.take() {
                let is_stale = preview.signature != harmony::input_signature(&ui_state.project, &cfg);
                if is_stale {
                    ui.label(theme::text_regular(
                        "Preview candidates are stale after source, chord, or control edits. Click 'Generate Harmony' to refresh.",
                        11.5,
                        colors().amber,
                    ));
                    ui.add_space(4.0);
                }
                for (idx, cand) in preview.candidates.iter_mut().enumerate() {
                    let chords_summary: String = cand
                        .chords
                        .iter()
                        .map(|c| {
                            if let Some(ch) = &c.chord {
                                format!("{} ({})", c.name, ch.roman)
                            } else {
                                c.name.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" → ");
                    theme::inner_card_frame().show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(theme::text_bold(
                                format!(
                                    "Candidate #{} — {} ({}) · Score {:.0}%",
                                    idx + 1,
                                    cand.name,
                                    cand.key.name(),
                                    cand.score * 100.0
                                ),
                                12.0,
                                colors().text,
                            ));
                            ui.label(theme::text_mono(chords_summary, 11.5, colors().accent));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if theme::primary_button(ui, "Apply", 24.0).clicked() {
                                    actions.push(UiAction::ApplyHarmony { candidate: idx });
                                }
                                if ui_state.harmony_previewing && ui_state.harmony_selected_candidate == idx {
                                    if theme::active_pill_button(ui, "Stop", true, 24.0).clicked() {
                                        actions.push(UiAction::StopHarmonyPreview);
                                    }
                                } else if theme::outline_button(ui, "Preview", 24.0).clicked() {
                                    ui_state.harmony_selected_candidate = idx;
                                    actions.push(UiAction::PreviewHarmony { candidate: idx });
                                }
                            });
                        });

                        egui::CollapsingHeader::new("Theory breakdown, compatibility & chord edits")
                            .id_salt(("harmony_cand_detail", idx))
                            .default_open(idx == ui_state.harmony_selected_candidate)
                            .show(ui, |ui| {
                                show_harmony_candidate_details(
                                    ui,
                                    &ui_state.project,
                                    &cfg,
                                    cand,
                                    &mut ui_state.harmony_message,
                                    busy || is_stale,
                                    beats_per_bar,
                                );
                            });
                    });
                    ui.add_space(4.0);
                }
                ui_state.harmony_preview_state = Some(preview);
            }
        });
}

fn show_harmony_candidate_details(
    ui: &mut egui::Ui,
    project: &Project,
    settings: &harmony::HarmonySettings,
    cand: &mut harmony::HarmonyCandidate,
    message_out: &mut String,
    disabled: bool,
    beats_per_bar: f64,
) {
    let mut edited = false;
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(!disabled, |ui| {
            for (label, semi) in [("Transpose -1", -1i8), ("Transpose +1", 1i8)] {
                if theme::outline_button(ui, label, 22.0).clicked() {
                    match harmony::transpose_candidate(cand, semi) {
                        Ok(()) => edited = true,
                        Err(err) => *message_out = err,
                    }
                }
            }
        });
        ui.label(theme::text_regular(
            "Preview edits apply on 'Apply'",
            11.0,
            colors().muted,
        ));
    });

    for exp in &cand.explanations {
        ui.label(theme::text_regular(format!("• {exp}"), 11.0, colors().muted));
    }

    if !cand.compatibility.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_semibold("Layer fit:", 11.0, colors().muted));
            for layer in &cand.compatibility {
                ui.label(theme::text_regular(
                    format!("{} ({}) {:.0}% [{}n]", layer.name, layer.role, layer.score * 100.0, layer.notes),
                    11.0,
                    colors().accent,
                ));
            }
        });
    }

    let key = cand.key.clone();
    let bar = beats_per_bar.max(0.25);
    for (ci, event) in cand.chords.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            let roman = event.chord.as_ref().map_or("Text", |c| c.roman.as_str());
            ui.label(theme::text_semibold(
                format!("{roman} · {}", event.name),
                11.5,
                if event.locked { colors().amber } else { colors().accent },
            ));
            ui.label(theme::text_regular(
                format!(
                    "Bar {:.2} ({:.2}b){}",
                    event.start_beat / bar + 1.0,
                    event.length_beats / bar,
                    if event.locked { " [LOCKED]" } else { "" }
                ),
                11.0,
                colors().muted,
            ));
            if let Some(ch) = event.chord.as_ref() {
                let mut root = ch.root % 12;
                let mut quality = ch.quality;
                let voicing: String = ch
                    .notes
                    .iter()
                    .map(|p| note_name(*p))
                    .collect::<Vec<_>>()
                    .join(" ");
                let explanation = ch.explanation.clone();
                ui.add_enabled_ui(!disabled && !event.locked, |ui| {
                    egui::ComboBox::from_id_salt(("harm_cand_root", ci))
                        .width(54.0)
                        .selected_text(pitch_class_name(root))
                        .show_ui(ui, |ui| {
                            for pc in 0..12u8 {
                                ui.selectable_value(&mut root, pc, pitch_class_name(pc));
                            }
                        });
                    egui::ComboBox::from_id_salt(("harm_cand_qual", ci))
                        .width(118.0)
                        .selected_text(quality.name())
                        .show_ui(ui, |ui| {
                            for &q in ChordQuality::ALL {
                                ui.selectable_value(&mut quality, q, q.name());
                            }
                        });
                });
                if root != ch.root || quality != ch.quality {
                    match harmony::correct_chord(event, root, quality, &key) {
                        Ok(()) => edited = true,
                        Err(err) => *message_out = err,
                    }
                }
                ui.label(theme::text_mono(voicing, 10.5, colors().text));
                ui.label(theme::text_regular(explanation, 10.5, colors().muted));
            }
        });
    }

    if edited && let Err(err) = harmony::rescore_candidate(project, settings, cand) {
        *message_out = err;
    }
}

// =========================================================================
// TAB: BASS
// =========================================================================

fn show_bass_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let original = ui_state.project.bass_generation.clone();
    let mut cfg = original.clone();
    let busy = ui_state.bass_pending || audio.recording || audio.analysis_pending;
    let beats_per_bar = ui_state.project.beats_per_bar();

    let midi_tracks: Vec<(Uuid, String, bool)> = ui_state
        .project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Midi)
        .map(|t| (t.id, t.name.clone(), t.has_pitched_instrument()))
        .collect();
    let humming_sources: Vec<(Uuid, String, bool)> = ui_state
        .project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Idea)
        .flat_map(|t| {
            t.clips
                .iter()
                .filter(|c| matches!(c.content, ClipContent::Audio { .. }))
                .map(move |c| {
                    let pitched = t
                        .role
                        .as_deref()
                        .is_none_or(|r| IdeaRole::classify(r).supports_pitch());
                    (c.id, format!("{} · {}", t.name, c.name), pitched)
                })
        })
        .collect();

    let ref_check = cfg
        .reference_source
        .map(|_| bass::reference_preview(&ui_state.project, &cfg));
    let can_gen = !busy
        && cfg.validate().is_ok()
        && ref_check.as_ref().is_none_or(|r| r.is_ok());

    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} Bass Generator", phosphor::regular::GUITAR),
            13.0,
            colors().text,
        ));
        if ui_state.bass_pending {
            ui.spinner();
            if theme::outline_button(ui, "Cancel", 26.0).clicked() {
                actions.push(UiAction::CancelBass);
            }
        } else {
            ui.add_enabled_ui(can_gen, |ui| {
                if theme::primary_button(ui, "Generate Bass", 26.0).clicked() {
                    if ui_state.bass_previewing {
                        actions.push(UiAction::StopBassPreview);
                    }
                    actions.push(UiAction::GenerateBass);
                }
            });
        }
    });

    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .id_salt("bass_dock_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !ui_state.bass_message.is_empty() {
                ui.label(theme::text_regular(
                    &ui_state.bass_message,
                    11.5,
                    colors().muted,
                ));
            }
            generator_settings(ui, !busy, |ui| {
                generator_row(ui, |ui| {
                    generator_field(ui, "Write MIDI to", 184.0, |ui| {
                        let target_label = cfg
                            .target
                            .and_then(|id| midi_tracks.iter().find(|(tid, _, _)| *tid == id))
                            .map_or("Create new bass track", |(_, n, _)| n.as_str());
                        egui::ComboBox::from_id_salt("bass_target_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(target_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut cfg.target, None, "Create new bass track");
                                for (id, name, pitched) in &midi_tracks {
                                    let label = if *pitched {
                                        name.clone()
                                    } else {
                                        format!("{name} (no pitched instrument)")
                                    };
                                    ui.selectable_value(&mut cfg.target, Some(*id), label);
                                }
                            })
                            .response
                            .on_hover_text(target_label);
                    });
                    generator_field(ui, "Melody reference", 208.0, |ui| {
                        let ref_label = cfg
                            .reference_source
                            .and_then(|id| humming_sources.iter().find(|(cid, _, _)| *cid == id))
                            .map_or("Follow chord lane", |(_, n, _)| n.as_str());
                        egui::ComboBox::from_id_salt("bass_ref_source_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(ref_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut cfg.reference_source,
                                    None,
                                    "Follow chord lane",
                                );
                                ui.separator();
                                for (cid, name, pitched) in &humming_sources {
                                    if ui
                                        .add_enabled(
                                            *pitched,
                                            egui::Button::selectable(
                                                cfg.reference_source == Some(*cid),
                                                name,
                                            ),
                                        )
                                        .clicked()
                                    {
                                        cfg.reference_source = Some(*cid);
                                    }
                                }
                            })
                            .response
                            .on_hover_text(format!(
                                "{ref_label}\nChoose a pitched Idea audio clip, such as a hummed bass line."
                            ));
                    });
                    generator_field(ui, "Genre", 158.0, |ui| {
                        egui::ComboBox::from_id_salt("bass_genre_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(cfg.genre.name())
                            .show_ui(ui, |ui| {
                                for &g in HarmonyGenre::ALL {
                                    ui.selectable_value(&mut cfg.genre, g, g.name());
                                }
                            });
                    });
                    generator_field(ui, "Arrangement range", 296.0, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            show_section_range_control(
                                ui,
                                "bass",
                                &ui_state.project.sections,
                                beats_per_bar,
                                256.0,
                                &mut cfg.section,
                                (&mut cfg.start_beat, &mut cfg.length_beats),
                            );
                        });
                    });
                });

                if let Some(ref_id) = cfg.reference_source {
                    ui.horizontal_wrapped(|ui| {
                        generator_slider(
                            ui,
                            "Reference strength",
                            &mut cfg.reference_strength,
                            "Controls how closely the bass follows the reference melody.",
                        );
                        if theme::outline_button(ui, "Review Idea", 22.0).clicked() {
                            ui_state.select_clip(ref_id);
                            ui_state.bottom_tab = BottomTab::Clip;
                            ui_state.show_bottom_dock = true;
                        }
                    });
                }

                if let Some(res) = &ref_check {
                    match res {
                        Ok(notes) => {
                            let len = cfg
                                .section
                                .and_then(|id| ui_state.project.sections.iter().find(|s| s.id == id))
                                .map_or(cfg.length_beats, |s| s.length_beats);
                            draw_bass_contour_preview(ui, notes, len);
                        }
                        Err(err) => {
                            ui.label(theme::text_regular(err, 11.0, colors().amber));
                        }
                    }
                }

                generator_row(ui, |ui| {
                    for (label, value, help) in [
                        ("Note density", &mut cfg.activity, "Controls how often the bass plays."),
                        ("Syncopation", &mut cfg.syncopation, "Changes how often notes land off the beat."),
                        ("Passing notes", &mut cfg.color, "Adds melodic color between chord tones."),
                        ("Groove", &mut cfg.groove, "Adds variation to note timing and accent."),
                        ("Fills", &mut cfg.fill, "Adds movement near phrase endings."),
                    ] {
                        generator_slider(ui, label, value, help);
                    }
                });

                ui.collapsing("Advanced · Note range, max leap & seed", |ui| {
                    generator_row(ui, |ui| {
                        for (label, note) in [
                            ("Lowest note", &mut cfg.low_note),
                            ("Highest note", &mut cfg.high_note),
                        ] {
                            generator_field(ui, label, 98.0, |ui| {
                                ui.add(
                                    egui::DragValue::new(note).range(12..=84).custom_formatter(
                                        |v, _| format!("{} ({})", note_name(v as u8), v as u8),
                                    ),
                                );
                            });
                        }
                        generator_field(ui, "Max leap", 118.0, |ui| {
                            ui.add(egui::DragValue::new(&mut cfg.max_leap).range(1..=24).suffix(" st"))
                                .on_hover_text("Largest preferred jump between notes, in semitones.");
                        });
                        show_seed_control(ui, &mut cfg.seed);
                    });
                });
                cfg.low_note = cfg.low_note.min(cfg.high_note);
            });

            ui_state.bass_audition = cfg.target.filter(|id| {
                ui_state
                    .project
                    .find_track(*id)
                    .is_some_and(|t| t.kind == TrackKind::Midi && t.has_pitched_instrument())
            });
            if cfg != original {
                ui_state.project.bass_generation = cfg.clone();
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                if ui_state.bass_previewing {
                    actions.push(UiAction::StopBassPreview);
                }
            }

            ui.add_space(6.0);
            if let Some(preview) = &ui_state.bass_preview_state {
                for (idx, cand) in preview.candidates.iter().enumerate() {
                    theme::inner_card_frame().show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(theme::text_bold(
                                format!(
                                    "Bass #{} — {} ({} notes · {:.0}% within leap)",
                                    idx + 1,
                                    cand.name,
                                    cand.notes.len(),
                                    cand.playability * 100.0
                                ),
                                12.0,
                                colors().text,
                            ));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if theme::primary_button(ui, "Apply", 24.0).clicked() {
                                    actions.push(UiAction::ApplyBass { candidate: idx });
                                }
                                if ui_state.bass_previewing && ui_state.bass_selected_candidate == idx {
                                    if theme::active_pill_button(ui, "Stop", true, 24.0).clicked() {
                                        actions.push(UiAction::StopBassPreview);
                                    }
                                } else if theme::outline_button(ui, "Preview", 24.0).clicked() {
                                    ui_state.bass_selected_candidate = idx;
                                    actions.push(UiAction::PreviewBass { candidate: idx });
                                }
                            });
                        });
                        for exp in &cand.explanations {
                            ui.label(theme::text_regular(format!("• {exp}"), 11.0, colors().muted));
                        }
                    });
                    ui.add_space(4.0);
                }
            }
        });
}

fn draw_bass_contour_preview(ui: &mut egui::Ui, notes: &[Note], length_beats: f64) {
    let w = ui.available_width().max(180.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 42.0), Sense::hover());
    ui.painter().rect_filled(rect, 6.0, colors().side);
    if notes.is_empty() {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No reference notes inside range",
            egui::FontId::proportional(11.0),
            colors().muted,
        );
        return;
    }
    let body = rect.shrink(6.0);
    let low = notes.iter().map(|n| n.pitch).min().unwrap_or(0);
    let high = notes.iter().map(|n| n.pitch).max().unwrap_or(1).max(low + 1);
    let len = length_beats.max(0.25) as f32;
    let point = |n: &Note| {
        Pos2::new(
            body.left() + (n.start_beat as f32 / len).clamp(0.0, 1.0) * body.width(),
            body.bottom() - f32::from(n.pitch - low) / f32::from(high - low) * body.height(),
        )
    };
    for pair in notes.windows(2) {
        ui.painter().line_segment(
            [point(&pair[0]), point(&pair[1])],
            Stroke::new(1.0_f32, colors().purple.gamma_multiply(0.35)),
        );
    }
    for n in notes {
        let a = point(n);
        let b = Pos2::new(
            (a.x + (n.length_beats as f32 / len) * body.width()).min(body.right()),
            a.y,
        );
        ui.painter().line_segment([a, b], Stroke::new(2.5_f32, colors().purple));
        ui.painter().circle_filled(a, 2.5_f32, colors().accent);
    }
}

// =========================================================================
// TAB: SONG
// =========================================================================

fn apply_song_section_edit(project: &mut crate::model::Project, idx: usize, mut edited: crate::model::SongSection) {
    let previous = &project.sections[idx];
    let (start, length) = (previous.start_beat, previous.length_beats);
    if previous.locked {
        edited.start_beat = start;
        edited.length_beats = length;
    }
    if edited.length_beats != length {
        super::arrange::scale_project_section_automation(project, edited.id, start, length, edited.start_beat, edited.length_beats);
    } else if edited.start_beat != start {
        super::arrange::shift_project_section_automation(project, edited.id, edited.start_beat - start);
    }
    project.sections[idx] = edited;
}

#[test]
fn song_inspector_moves_and_resizes_linked_automation() {
    use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};
    let mut p = crate::model::Project::new();
    p.sections.push(crate::model::SongSection::new("Verse", 2.0, 4.0));
    let sec = &p.sections[0];
    let mut lane = AutomationLane::new(AutomationTarget::Volume);
    lane.insert_or_update_point(sec.start_beat + sec.length_beats / 2.0, 0.5, AutomationCurve::Linear, Some(sec.id));
    p.master_automation.push(lane);
    let mut edited = p.sections[0].clone();
    edited.start_beat = 12.0;
    edited.length_beats = 8.0;
    apply_song_section_edit(&mut p, 0, edited);
    assert_eq!(p.master_automation[0].points[0].beat, 16.0);
    let mut moved = p.sections[0].clone();
    moved.start_beat = 20.0;
    apply_song_section_edit(&mut p, 0, moved);
    assert_eq!(p.master_automation[0].points[0].beat, 24.0);
}

fn show_song_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    _audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} Song Structure & Accompaniment", phosphor::regular::LIST),
            13.0,
            colors().text,
        ));
        if theme::outline_button(ui, "+ Add Section", 26.0).clicked() {
            ui_state.checkpoint();
            let start = ui_state
                .project
                .sections
                .iter()
                .map(|s| s.start_beat + s.length_beats)
                .fold(0.0, f64::max);
            let idx = ui_state.project.sections.len() + 1;
            let sec = SongSection::new(format!("Section {idx}"), start, 16.0);
            ui_state.selected_section = Some(sec.id);
            ui_state.project.sections.push(sec);
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }

        ui.checkbox(&mut ui_state.song_include_counterpoint, "Counterpoint")
            .on_hover_text("Include a generated voice-led melodic counterpoint part alongside chords, bass, and drums.");

        if ui_state.accompaniment_pending_flag {
            ui.spinner();
            if theme::outline_button(ui, "Cancel", 26.0).clicked() {
                actions.push(UiAction::CancelAccompaniment);
            }
        } else if theme::primary_button(ui, "Generate Backing", 26.0).clicked() {
            actions.push(UiAction::GenerateAccompaniment {
                section: ui_state.selected_section,
                include_counterpoint: ui_state.song_include_counterpoint,
            });
        }
        if ui_state.accompaniment_preview_state.is_some() {
            if theme::outline_button(ui, "Preview Accompaniment", 26.0).clicked() {
                actions.push(UiAction::PreviewAccompaniment);
            }
            if theme::primary_button(ui, "Apply Accompaniment", 26.0).clicked() {
                actions.push(UiAction::ApplyAccompaniment);
            }
        }
        if !ui_state.song_message.is_empty() {
            ui.label(theme::text_regular(&ui_state.song_message, 11.5, colors().muted));
        } else if !ui_state.accompaniment_message.is_empty() {
            ui.label(theme::text_regular(&ui_state.accompaniment_message, 11.5, colors().muted));
        }
    });

    ui.add_space(6.0);
    let sel_id = ui_state
        .selected_section
        .or_else(|| ui_state.project.sections.first().map(|s| s.id));
    if sel_id != ui_state.selected_section {
        ui_state.selected_section = sel_id;
    }

    if !ui_state.project.sections.is_empty() {
        show_song_structure_curve_editor(ui_state, ui, actions);
        ui.add_space(6.0);
    }

    ui.columns(2, |cols| {
        // Left: Sections list
        egui::ScrollArea::vertical().max_height(172.0).show(&mut cols[0], |ui| {
            for sec in &ui_state.project.sections {
                let active = Some(sec.id) == ui_state.selected_section;
                let lbl = format!(
                    "{} ({:.0}–{:.0} beats)",
                    sec.name,
                    sec.start_beat,
                    sec.start_beat + sec.length_beats
                );
                if theme::active_pill_button(ui, &lbl, active, 28.0).clicked() {
                    ui_state.selected_section = Some(sec.id);
                }
                ui.add_space(4.0);
            }
        });

        // Right: Selected section editor
        if let Some(sec_id) = ui_state.selected_section
            && let Some(idx) = ui_state.project.sections.iter().position(|s| s.id == sec_id) {
                let mut sec = ui_state.project.sections[idx].clone();
                let mut changed = false;
                theme::inner_card_frame().show(&mut cols[1], |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::text_semibold("Name:", 11.5, colors().muted));
                        changed |= ui
                            .add_sized(Vec2::new(140.0, 24.0), egui::TextEdit::singleline(&mut sec.name))
                            .changed();
                        changed |= ui.checkbox(&mut sec.locked, "Lock").changed();
                    });
                    ui.add_enabled_ui(!ui_state.project.sections[idx].locked, |ui| ui.horizontal_wrapped(|ui| {
                        ui.label(theme::text_semibold("Start:", 11.5, colors().muted));
                        changed |= ui
                            .add(egui::DragValue::new(&mut sec.start_beat).speed(1.0).range(0.0..=512.0))
                            .changed();
                        ui.label(theme::text_semibold("Length:", 11.5, colors().muted));
                        changed |= ui
                            .add(egui::DragValue::new(&mut sec.length_beats).speed(1.0).range(4.0..=256.0))
                            .changed();
                    }));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(theme::text_semibold("Energy:", 11.5, colors().muted));
                        changed |= ui
                            .add(egui::Slider::new(&mut sec.design.energy, 0.0..=1.0).max_decimals(2))
                            .changed();
                        egui::ComboBox::from_id_salt(("sec_var", sec_id))
                            .width(120.0)
                            .selected_text(sec.design.variation.name())
                            .show_ui(ui, |ui| {
                                for &v in SectionVariation::ALL {
                                    if ui.selectable_label(sec.design.variation == v, v.name()).clicked() {
                                        sec.design.variation = v;
                                        changed = true;
                                    }
                                }
                            });
                        egui::ComboBox::from_id_salt(("sec_end", sec_id))
                            .width(120.0)
                            .selected_text(sec.design.ending.name())
                            .show_ui(ui, |ui| {
                                for &e in SectionEnding::ALL {
                                    if ui.selectable_label(sec.design.ending == e, e.name()).clicked() {
                                        sec.design.ending = e;
                                        changed = true;
                                    }
                                }
                            });
                        if theme::outline_button(ui, "Duplicate to End", 26.0).clicked() {
                            let end = ui_state
                                .project
                                .sections
                                .iter()
                                .map(|s| s.start_beat + s.length_beats)
                                .fold(0.0, f64::max);
                            actions.push(UiAction::DuplicateSection {
                                section: sec_id,
                                start_beat: end,
                                variation: ui_state.song_variation,
                            });
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                            ui.label(theme::text_semibold("Tension:", 10.5, colors().muted));
                            changed |= ui
                                .add(egui::Slider::new(&mut sec.design.tension, 0.0..=1.0).max_decimals(2))
                                .changed();
                            ui.label(theme::text_semibold("Complexity:", 10.5, colors().muted));
                            changed |= ui
                                .add(egui::Slider::new(&mut sec.design.complexity, 0.0..=1.0).max_decimals(2))
                                .changed();
                            ui.end_row();

                            ui.label(theme::text_semibold("Familiarity:", 10.5, colors().muted));
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut sec.design.harmonic_familiarity, 0.0..=1.0)
                                        .max_decimals(2),
                                )
                                .changed();
                            ui.label(theme::text_semibold("Bass Act.:", 10.5, colors().muted));
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut sec.design.bass_activity, 0.0..=1.0)
                                        .max_decimals(2),
                                )
                                .changed();
                            ui.end_row();

                            ui.label(theme::text_semibold("Drum Act.:", 10.5, colors().muted));
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut sec.design.drum_activity, 0.0..=1.0)
                                        .max_decimals(2),
                                )
                                .changed();
                            ui.label(theme::text_semibold("Seed:", 10.5, colors().muted));
                            changed |= ui
                                .add(egui::DragValue::new(&mut sec.design.seed).speed(1))
                                .changed();
                            ui.end_row();
                        });
                });
                if changed {
                    ui_state.checkpoint();
                    apply_song_section_edit(&mut ui_state.project, idx, sec);
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                }
            }
    });
}

fn show_song_structure_curve_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
) {
    let mut order: Vec<usize> = (0..ui_state.project.sections.len()).collect();
    order.sort_by(|&a, &b| {
        ui_state.project.sections[a]
            .start_beat
            .total_cmp(&ui_state.project.sections[b].start_beat)
            .then(
                ui_state.project.sections[a]
                    .id
                    .cmp(&ui_state.project.sections[b].id),
            )
    });

    ui.horizontal(|ui| {
        ui.label(theme::text_semibold("Structure Curves:", 11.0, colors().muted));
        if theme::active_pill_button(ui, "Energy", !ui_state.song_curve_edit_tension, 20.0).clicked()
        {
            ui_state.song_curve_edit_tension = false;
        }
        if theme::active_pill_button(ui, "Tension", ui_state.song_curve_edit_tension, 20.0).clicked()
        {
            ui_state.song_curve_edit_tension = true;
        }
        ui.label(theme::text_regular(
            "Drag handles or click section bands to sculpt arc",
            10.5,
            colors().muted,
        ));
    });
    ui.add_space(3.0);

    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 84.0), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6.0, colors().panel);
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, colors().line),
        StrokeKind::Inside,
    );

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 4.0, rect.top() + 18.0),
        Pos2::new(rect.right() - 4.0, rect.bottom() - 6.0),
    );
    let total_beats = order
        .iter()
        .map(|&idx| {
            let s = &ui_state.project.sections[idx];
            s.start_beat + s.length_beats
        })
        .fold(16.0_f64, f64::max)
        .max(1.0);
    let x_for = |beat: f64| -> f32 {
        plot.left() + ((beat / total_beats).clamp(0.0, 1.0) as f32) * plot.width()
    };
    let y_for = |norm: f32| -> f32 { plot.bottom() - norm.clamp(0.0, 1.0) * plot.height() };

    struct NodeGeom {
        idx: usize,
        id: Uuid,
        x0: f32,
        x1: f32,
        mid_x: f32,
        energy_y: f32,
        tension_y: f32,
    }
    let mut nodes = Vec::with_capacity(order.len());

    // Reference horizontal mid-grid line at 50%
    let mid_line_y = y_for(0.5);
    p.line_segment(
        [Pos2::new(plot.left(), mid_line_y), Pos2::new(plot.right(), mid_line_y)],
        Stroke::new(0.8_f32, colors().line),
    );

    for (pos_i, &idx) in order.iter().enumerate() {
        let sec = &ui_state.project.sections[idx];
        let x0 = x_for(sec.start_beat);
        let x1 = x_for(sec.start_beat + sec.length_beats).max(x0 + 6.0);
        let selected = ui_state.selected_section == Some(sec.id);
        let band_rect = Rect::from_min_max(Pos2::new(x0, rect.top() + 1.0), Pos2::new(x1, rect.bottom() - 1.0));
        if selected {
            p.rect_filled(
                band_rect,
                0.0,
                Color32::from_rgba_unmultiplied(colors().accent.r(), colors().accent.g(), colors().accent.b(), 18),
            );
        } else if pos_i % 2 == 1 {
            p.rect_filled(band_rect, 0.0, colors().side);
        }
        if pos_i > 0 {
            p.line_segment(
                [Pos2::new(x0, rect.top() + 2.0), Pos2::new(x0, rect.bottom() - 2.0)],
                Stroke::new(1.0_f32, colors().line),
            );
        }
        let energy_y = y_for(sec.design.energy);
        let tension_y = y_for(sec.design.tension);
        p.rect_filled(
            Rect::from_min_max(Pos2::new(x0 + 1.0, energy_y), Pos2::new(x1 - 1.0, plot.bottom())),
            0.0,
            Color32::from_rgba_unmultiplied(colors().accent.r(), colors().accent.g(), colors().accent.b(), 26),
        );
        if x1 - x0 >= 30.0 {
            p.text(
                Pos2::new(x0 + 5.0, rect.top() + 3.0),
                Align2::LEFT_TOP,
                &sec.name,
                theme::font_semibold(10.0),
                if selected { colors().accent } else { colors().muted },
            );
        }
        nodes.push(NodeGeom {
            idx,
            id: sec.id,
            x0,
            x1,
            mid_x: (x0 + x1) * 0.5,
            energy_y,
            tension_y,
        });
    }

    if nodes.len() >= 2 {
        let energy_pts: Vec<Pos2> = nodes.iter().map(|n| Pos2::new(n.mid_x, n.energy_y)).collect();
        let tension_pts: Vec<Pos2> = nodes.iter().map(|n| Pos2::new(n.mid_x, n.tension_y)).collect();
        p.add(egui::Shape::line(energy_pts, Stroke::new(2.0_f32, colors().accent)));
        p.add(egui::Shape::line(tension_pts, Stroke::new(1.8_f32, colors().purple)));
    }
    for n in &nodes {
        let selected = ui_state.selected_section == Some(n.id);
        let e_r = if !ui_state.song_curve_edit_tension { 5.2 } else { 4.0 };
        let t_r = if ui_state.song_curve_edit_tension { 5.2 } else { 4.0 };
        p.circle_filled(Pos2::new(n.mid_x, n.tension_y), t_r, colors().purple);
        p.circle_stroke(
            Pos2::new(n.mid_x, n.tension_y),
            t_r,
            Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, Color32::WHITE),
        );
        p.circle_filled(Pos2::new(n.mid_x, n.energy_y), e_r, colors().accent);
        p.circle_stroke(
            Pos2::new(n.mid_x, n.energy_y),
            e_r,
            Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, Color32::WHITE),
        );
    }

    // Interaction: click/drag handle or band selects section and adjusts curve
    let target_state_id = ui.id().with("song_curve_drag_target");
    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.drag_started() || resp.clicked() {
            let mut best_handle: Option<(Uuid, bool, f32)> = None;
            for n in &nodes {
                let d_e = pos.distance(Pos2::new(n.mid_x, n.energy_y));
                let d_t = pos.distance(Pos2::new(n.mid_x, n.tension_y));
                let (is_t, d) = if ui_state.song_curve_edit_tension {
                    if d_t <= d_e + 3.0 { (true, d_t) } else { (false, d_e) }
                } else if d_e <= d_t + 3.0 {
                    (false, d_e)
                } else {
                    (true, d_t)
                };
                if d <= 16.0 && best_handle.is_none_or(|(_, _, bd)| d < bd) {
                    best_handle = Some((n.id, is_t, d));
                }
            }
            let picked = if let Some((id, is_t, _)) = best_handle {
                ui_state.song_curve_edit_tension = is_t;
                Some((id, is_t))
            } else {
                nodes
                    .iter()
                    .find(|n| pos.x >= n.x0 && pos.x <= n.x1)
                    .or_else(|| nodes.iter().min_by(|a, b| (pos.x - a.mid_x).abs().total_cmp(&(pos.x - b.mid_x).abs())))
                    .map(|n| (n.id, ui_state.song_curve_edit_tension))
            };
            if let Some((sec_id, is_tension)) = picked {
                ui_state.selected_section = Some(sec_id);
                ui_state.checkpoint();
                ui.ctx().data_mut(|d| d.insert_temp(target_state_id, (sec_id, is_tension)));
            }
        }
        if (resp.dragged() || resp.clicked())
            && let Some((sec_id, is_tension)) =
                ui.ctx().data_mut(|d| d.get_temp::<(Uuid, bool)>(target_state_id))
            && let Some(sec) = ui_state.project.sections.iter_mut().find(|s| s.id == sec_id)
        {
            let norm = ((plot.bottom() - pos.y) / plot.height().max(1.0)).clamp(0.0, 1.0);
            if is_tension {
                sec.design.tension = norm;
            } else {
                sec.design.energy = norm;
            }
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
    } else if !resp.dragged() {
        ui.ctx().data_mut(|d| d.remove::<(Uuid, bool)>(target_state_id));
    }

    if let Some(hover) = resp.hover_pos()
        && let Some(n) = nodes.iter().find(|n| hover.x >= n.x0 && hover.x <= n.x1)
    {
        let sec = &ui_state.project.sections[n.idx];
        resp.on_hover_text(format!(
            "{} · Energy {:.0}% · Tension {:.0}%",
            sec.name,
            sec.design.energy * 100.0,
            sec.design.tension * 100.0
        ));
    }
}

// =========================================================================
// TAB: RHYTHM
// =========================================================================

fn show_rhythm_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let original = ui_state.project.rhythm_settings.clone();
    let mut cfg = original.clone();
    let busy =
        ui_state.rhythm_pending || ui_state.rhythm_preview_verifying || audio.recording || audio.analysis_pending;

    let idea_sources: Vec<(Uuid, String)> = ui_state
        .project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Idea)
        .flat_map(|t| {
            t.clips
                .iter()
                .filter(|c| matches!(c.content, ClipContent::Audio { .. }))
                .map(move |c| (c.id, format!("{} · {}", t.name, c.name)))
        })
        .collect();
    let drum_targets: Vec<(Uuid, String)> = ui_state
        .project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Midi && t.has_instrument())
        .map(|t| (t.id, t.name.clone()))
        .collect();

    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_bold(
            format!("{} Rhythm & Drum Capture", phosphor::regular::METRONOME),
            13.0,
            colors().text,
        ));
        if ui_state.rhythm_pending || ui_state.rhythm_preview_verifying {
            ui.spinner();
            if theme::outline_button(ui, "Cancel", 26.0).clicked() {
                actions.push(UiAction::CancelRhythm);
            }
        } else {
            ui.add_enabled_ui(!busy && cfg.validate().is_ok() && cfg.source.is_some(), |ui| {
                if theme::primary_button(ui, "Generate Rhythm", 26.0).clicked() {
                    if ui_state.rhythm_previewing {
                        actions.push(UiAction::StopRhythmPreview);
                    }
                    actions.push(UiAction::GenerateRhythm);
                }
                if theme::outline_button(ui, "Analyze Beats", 26.0).clicked() {
                    actions.push(UiAction::AnalyzeRhythm);
                }
            });
        }
    });

    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .id_salt("rhythm_dock_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !ui_state.rhythm_message_text.is_empty() {
                ui.label(theme::text_regular(
                    &ui_state.rhythm_message_text,
                    11.5,
                    colors().muted,
                ));
            } else if cfg.source.is_none() {
                let hint = if idea_sources.is_empty() {
                    "Add an audio clip to an Idea track to get started."
                } else {
                    "Choose an Idea audio take to enable beat analysis and rhythm generation."
                };
                ui.label(theme::text_regular(hint, 11.5, colors().muted));
            }
            generator_settings(ui, !busy, |ui| {
                generator_row(ui, |ui| {
                    generator_field(ui, "Idea audio source", 214.0, |ui| {
                        let src_label = cfg
                            .source
                            .and_then(|id| idea_sources.iter().find(|(cid, _)| *cid == id))
                            .map_or("Choose Idea audio take", |(_, n)| n.as_str());
                        egui::ComboBox::from_id_salt("rhy_src_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(src_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut cfg.source, None, "Choose Idea audio take");
                                for (cid, name) in &idea_sources {
                                    ui.selectable_value(&mut cfg.source, Some(*cid), name);
                                }
                            })
                            .response
                            .on_hover_text(src_label);
                    });
                    generator_field(ui, "Write MIDI to", 178.0, |ui| {
                        let tgt_label = cfg
                            .target
                            .and_then(|id| drum_targets.iter().find(|(tid, _)| *tid == id))
                            .map_or("MIDI only (new track)", |(_, n)| n.as_str());
                        egui::ComboBox::from_id_salt("rhy_tgt_cb")
                            .width(ui.available_width())
                            .truncate()
                            .selected_text(tgt_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut cfg.target, None, "MIDI only (new track)");
                                for (tid, name) in &drum_targets {
                                    ui.selectable_value(&mut cfg.target, Some(*tid), name);
                                }
                            })
                            .response
                            .on_hover_text(format!("{tgt_label}\nChoose a loaded drum instrument track for audition."));
                    });
                    generator_field(ui, "Timing mode", 134.0, |ui| {
                        egui::ComboBox::from_id_salt("rhy_mode_cb")
                            .width(ui.available_width())
                            .selected_text(cfg.mode.name())
                            .show_ui(ui, |ui| {
                                for &m in RhythmMode::ALL {
                                    ui.selectable_value(&mut cfg.mode, m, m.name())
                                        .on_hover_text(match m {
                                            RhythmMode::Literal => "Preserve the performed timing and accents.",
                                            RhythmMode::Quantized => "Snap unlocked hits to the chosen grid.",
                                            RhythmMode::Assist => "Tighten the timing and add controlled variation.",
                                            RhythmMode::StyleTransform => "Adapt the performance to the chosen style.",
                                        });
                                }
                            });
                    });
                    generator_field(ui, "Drum style", 130.0, |ui| {
                        egui::ComboBox::from_id_salt("rhy_prof_cb")
                            .width(ui.available_width())
                            .selected_text(cfg.profile.name())
                            .show_ui(ui, |ui| {
                                for &p in RhythmProfile::ALL {
                                    ui.selectable_value(&mut cfg.profile, p, p.name());
                                }
                            });
                    });
                    generator_field(ui, "Beat grid", 111.0, |ui| {
                        egui::ComboBox::from_id_salt("rhy_sub_cb")
                            .width(ui.available_width())
                            .selected_text(cfg.subdivision.name())
                            .show_ui(ui, |ui| {
                                for &s in RhythmSubdivision::ALL {
                                    ui.selectable_value(&mut cfg.subdivision, s, s.name());
                                }
                            });
                    });
                });

                if cfg.mode != RhythmMode::Literal {
                    generator_row(ui, |ui| {
                        if cfg.mode != RhythmMode::Quantized {
                            generator_slider(ui, "Humanize", &mut cfg.humanize, "Varies hit timing and velocity.");
                        }
                        if cfg.mode == RhythmMode::StyleTransform
                            && cfg.profile == RhythmProfile::Breakcore
                        {
                            generator_slider(ui, "Chaos", &mut cfg.chaos, "Adds more irregular Breakcore hits and timing.");
                        }
                        if cfg.mode != RhythmMode::Quantized {
                            generator_slider(ui, "Strength", &mut cfg.strength, "Controls how closely hits follow the grid.");
                        }
                        generator_slider(ui, "Swing", &mut cfg.swing, "Delays every other grid step.");
                    });
                }

                ui.collapsing("Advanced · MIDI notes, calibration & seed", |ui| {
                    generator_row(ui, |ui| {
                        for (label, note) in [
                            ("Kick MIDI note", &mut cfg.kick_note),
                            ("Snare MIDI note", &mut cfg.snare_note),
                            ("Hat MIDI note", &mut cfg.hat_note),
                        ] {
                            generator_field(ui, label, 94.0, |ui| {
                                ui.add(
                                    egui::DragValue::new(note).range(0..=127).custom_formatter(
                                        |v, _| format!("{} ({})", note_name(v as u8), v as u8),
                                    ),
                                );
                            });
                        }
                        show_seed_control(ui, &mut cfg.seed);
                    });
                    ui.label(theme::text_semibold("Sound calibration", 11.5, colors().secondary));
                    ui.horizontal_wrapped(|ui| {
                        for &dc in DrumClass::ALL {
                            let count = ui_state
                                .project
                                .drum_calibration
                                .templates
                                .iter()
                                .find(|t| t.class == dc)
                                .map_or(0, |t| t.sample_count);
                            let label = if count > 0 {
                                format!("{} ({count})", dc.name())
                            } else {
                                dc.name().to_string()
                            };
                            ui.add_enabled_ui(cfg.source.is_some(), |ui| {
                                if theme::active_pill_button(ui, &label, count > 0, 24.0)
                                    .on_hover_text("Use the selected take to recognize this drum sound.")
                                    .clicked()
                                {
                                    actions.push(UiAction::CalibrateDrums { class: dc });
                                }
                            });
                        }
                        if !ui_state.project.drum_calibration.templates.is_empty()
                            && theme::outline_button(ui, "Reset Calibration", 24.0).clicked()
                        {
                            actions.push(UiAction::ResetDrumCalibration);
                        }
                        if theme::outline_button(ui, "Reset Edits", 24.0).clicked() {
                            actions.push(UiAction::ResetRhythmEdits);
                        }
                    });
                });
                if cfg.kick_note == cfg.snare_note
                    || cfg.kick_note == cfg.hat_note
                    || cfg.snare_note == cfg.hat_note
                {
                    ui.label(theme::text_regular(
                        "Choose a different MIDI note for each drum under Advanced.",
                        11.5,
                        colors().amber,
                    ));
                }
            });

            ui_state.rhythm_audition = cfg.target;
            if cfg != original {
                ui_state.project.rhythm_settings = cfg.clone();
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                if ui_state.rhythm_previewing {
                    actions.push(UiAction::StopRhythmPreview);
                }
            }

            // Source onset / hit-class / burst / lane-lock editor
            if let Some(src_id) = cfg.source {
                ui.add_space(6.0);
                show_rhythm_analysis_editor(ui_state, ui, actions, src_id, !busy);
            }

            ui.add_space(6.0);
            if let Some(preview) = &ui_state.rhythm_preview_state {
                for (idx, cand) in preview.candidates.iter().enumerate() {
                    theme::inner_card_frame().show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(theme::text_bold(
                                format!("Rhythm #{} — {} ({} hits)", idx + 1, cand.name, cand.notes.len()),
                                12.0,
                                colors().text,
                            ));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if theme::primary_button(ui, "Apply", 24.0).clicked() {
                                    actions.push(UiAction::ApplyRhythm { candidate: idx });
                                }
                                if ui_state.rhythm_previewing && ui_state.rhythm_selected_candidate == idx {
                                    if theme::active_pill_button(ui, "Stop", true, 24.0).clicked() {
                                        actions.push(UiAction::StopRhythmPreview);
                                    }
                                } else if theme::outline_button(ui, "Preview", 24.0).clicked() {
                                    ui_state.rhythm_selected_candidate = idx;
                                    actions.push(UiAction::PreviewRhythm { candidate: idx });
                                }
                            });
                        });
                        for exp in &cand.explanations {
                            ui.label(theme::text_regular(format!("• {exp}"), 11.0, colors().muted));
                        }
                    });
                    ui.add_space(4.0);
                }
            }
        });
    let _ = MAX_IDEA_NOTES;
}

fn rhythm_span_section_locked(
    project: &Project,
    clip_start: f64,
    local_start: f64,
    local_end: f64,
) -> bool {
    let abs_start = clip_start + local_start;
    let abs_end = clip_start + local_end;
    project.sections.iter().any(|s| {
        s.locked && abs_start < s.start_beat + s.length_beats && abs_end > s.start_beat
    })
}

fn drum_class_color(class: DrumClass) -> Color32 {
    match class {
        DrumClass::Kick => colors().accent,
        DrumClass::Snare => colors().amber,
        DrumClass::Hat => colors().cyan,
        DrumClass::Unknown => colors().muted,
    }
}

fn show_rhythm_analysis_editor(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    source_id: Uuid,
    can_interact: bool,
) {
    let Some(clip) = ui_state.project.find_clip(source_id).cloned() else {
        return;
    };
    let take_locked = clip.locked
        || ui_state
            .project
            .raw_idea(source_id)
            .is_some_and(|i| i.settings.locked);
    let Some(analysis) = ui_state
        .project
        .raw_idea(source_id)
        .and_then(|i| i.rhythm.clone())
    else {
        ui.label(theme::text_regular(
            "Click 'Analyze Beats' to detect drum onsets, rapid bursts, and hit classes for this take.",
            11.5,
            colors().muted,
        ));
        return;
    };

    let fresh = analysis.detector_version == rhythm::DETECTOR_VERSION
        && analysis.signature == rhythm::source_signature(&ui_state.project, &clip)
        && analysis.calibration_signature == ui_state.project.drum_calibration.signature()
        && (analysis.source_length_beats - clip.length_beats).abs() <= 1e-7;
    if !fresh {
        ui.label(theme::text_regular(
            "Stale beat analysis: source, tempo, role, or calibration changed. Click 'Analyze Beats' to refresh before editing.",
            11.5,
            colors().amber,
        ));
    }

    let editable = can_interact && fresh && !take_locked;
    let hit_id = egui::Id::new(("rhythm_selected_hit", source_id));
    let mut selected_hit = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(hit_id))
        .filter(|idx| analysis.raw_hits.iter().any(|h| h.index == *idx))
        .or_else(|| analysis.raw_hits.first().map(|h| h.index));

    // Waveform + clickable detected onset markers
    if matches!(clip.content, ClipContent::Audio { .. }) {
        let duration = ui_state.project.seconds_between(clip.start_beat, clip.end_beat());
        let peaks = widgets::clip_waveform_peaks(&clip, ui_state.project.bpm, duration);
        let w = ui.available_width().max(200.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
        ui.painter().rect_filled(rect, 6.0, colors().side);
        widgets::draw_waveform_peaks_preview(ui.painter(), rect.shrink(4.0), peaks, colors().accent);
        let len = clip.length_beats.max(1e-6);
        for hit in &analysis.raw_hits {
            let x = rect.left() + (hit.start_beat / len).clamp(0.0, 1.0) as f32 * rect.width();
            let stroke_w = if selected_hit == Some(hit.index) {
                2.5_f32
            } else {
                1.2_f32
            };
            ui.painter().line_segment(
                [Pos2::new(x, rect.top() + 2.0), Pos2::new(x, rect.bottom() - 2.0)],
                Stroke::new(stroke_w, drum_class_color(hit.class)),
            );
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let beat = f64::from(((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0)) * len;
            selected_hit = analysis
                .raw_hits
                .iter()
                .min_by(|a, b| (a.start_beat - beat).abs().total_cmp(&(b.start_beat - beat).abs()))
                .map(|h| h.index);
        }
    }

    let mut edited_analysis: Option<rhythm::RhythmAnalysis> = None;
    let mut apply_edit = |ui_state: &mut DawUi, next_res: Result<(bool, rhythm::RhythmAnalysis), String>| {
        match next_res {
            Ok((true, next)) => {
                ui_state.checkpoint();
                if let Some(idea) = ui_state.project.raw_idea_mut(source_id) {
                    idea.rhythm = Some(next);
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                if ui_state.rhythm_previewing || ui_state.rhythm_preview_verifying {
                    actions.push(UiAction::StopRhythmPreview);
                }
            }
            Ok((false, _)) => {}
            Err(err) => ui_state.set_rhythm_message(err),
        }
    };

    // Hit correction editor
    if let Some(sel_idx) = selected_hit
        && let Some(raw) = analysis.raw_hits.iter().find(|h| h.index == sel_idx)
    {
        let prev = analysis
            .corrections
            .iter()
            .find(|c| c.index == raw.index)
            .cloned()
            .unwrap_or(HitCorrection {
                index: raw.index,
                class: None,
                start_beat: None,
                velocity: None,
                muted: false,
            });
        let mut corr = prev.clone();
        let mut class = corr.class.unwrap_or(raw.class);
        let mut beat = corr.start_beat.unwrap_or(raw.start_beat);
        let mut vel = corr.velocity.unwrap_or(raw.velocity);
        let max_beat = (analysis.source_length_beats - 0.0001).max(0.0);
        let sec_locked = rhythm_span_section_locked(&ui_state.project, clip.start_beat, beat, beat + 0.0001);
        let lane_locked = analysis.locks.iter().any(|l| {
            l.class.is_none_or(|c| c == class) && beat >= l.start_beat && beat < l.end_beat
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_semibold("Onset Hit:", 11.0, colors().accent));
            egui::ComboBox::from_id_salt(("rhy_hit_pick", source_id))
                .width(155.0)
                .selected_text(format!("#{} · {} · {:.2}b", raw.index + 1, class.name(), beat))
                .show_ui(ui, |ui| {
                    for h in &analysis.raw_hits {
                        ui.selectable_value(
                            &mut selected_hit,
                            Some(h.index),
                            format!("#{} · {} · {:.2}b", h.index + 1, h.class.name(), h.start_beat),
                        );
                    }
                });

            ui.add_enabled_ui(editable && !sec_locked && !lane_locked, |ui| {
                egui::ComboBox::from_id_salt(("rhy_hit_class", raw.index))
                    .width(96.0)
                    .selected_text(class.name())
                    .show_ui(ui, |ui| {
                        for dc in [DrumClass::Kick, DrumClass::Snare, DrumClass::Hat, DrumClass::Unknown] {
                            if ui.selectable_label(class == dc, dc.name()).clicked() {
                                class = dc;
                                corr.class = Some(dc);
                            }
                        }
                    });
                if ui
                    .add(
                        egui::DragValue::new(&mut beat)
                            .speed(0.02)
                            .range(0.0..=max_beat)
                            .max_decimals(3)
                            .suffix(" b"),
                    )
                    .changed()
                {
                    corr.start_beat = Some(beat);
                }
                if ui
                    .add(
                        egui::DragValue::new(&mut vel)
                            .speed(0.02)
                            .range(0.0..=1.0)
                            .fixed_decimals(2)
                            .prefix("vel "),
                    )
                    .changed()
                {
                    corr.velocity = Some(vel);
                }
                ui.checkbox(&mut corr.muted, "Mute");
                if theme::outline_button(ui, "Raw", 22.0).clicked() {
                    corr = HitCorrection {
                        index: raw.index,
                        class: None,
                        start_beat: None,
                        velocity: None,
                        muted: false,
                    };
                }
            });
        });

        if corr != prev {
            let mut candidate = analysis.clone();
            let res = rhythm::set_hit_correction(&mut candidate, &corr)
                .and_then(|c| candidate.validate().map(|()| (c, candidate)));
            if let Ok((true, ref next)) = res {
                edited_analysis = Some(next.clone());
            }
            apply_edit(ui_state, res);
        }
    }

    if let Some(hit_idx) = selected_hit {
        ui.ctx().data_mut(|d| d.insert_temp(hit_id, hit_idx));
    }

    let current = edited_analysis.as_ref().unwrap_or(&analysis);
    // Rapid kick bursts
    if !current.raw_bursts.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_semibold("Rapid Bursts:", 11.0, colors().accent));
            for burst in &current.raw_bursts {
                let mut cnt = current
                    .burst_corrections
                    .iter()
                    .find(|c| c.index == burst.index)
                    .map_or(burst.raw_count, |c| c.count);
                let orig = cnt;
                let locked = rhythm_span_section_locked(
                    &ui_state.project,
                    clip.start_beat,
                    burst.start_beat,
                    burst.end_beat,
                );
                ui.add_enabled_ui(editable && !locked, |ui| {
                    ui.label(theme::text_regular(
                        format!("{:.1}–{:.1}b:", burst.start_beat, burst.end_beat),
                        11.0,
                        colors().muted,
                    ));
                    ui.add(egui::DragValue::new(&mut cnt).range(1..=32).suffix("x"));
                });
                if cnt != orig {
                    let mut candidate = current.clone();
                    let res = rhythm::set_burst_count(&mut candidate, burst.index, cnt)
                        .and_then(|c| candidate.validate().map(|()| (c, candidate)));
                    apply_edit(ui_state, res);
                }
            }
        });
    }

    // Lane & bar span locks
    egui::CollapsingHeader::new(format!(
        "Lane & Bar Locks ({} active)",
        current.locks.len()
    ))
    .id_salt(("rhy_locks_hdr", source_id))
    .show(ui, |ui| {
        let len = current.source_length_beats;
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal_wrapped(|ui| {
                for &dc in DrumClass::ALL {
                    let lock = RhythmLock {
                        class: Some(dc),
                        start_beat: 0.0,
                        end_beat: len,
                    };
                    let was = current.locks.contains(&lock);
                    let mut enabled = was;
                    if ui.checkbox(&mut enabled, format!("Lock {}", dc.name())).changed() {
                        let mut candidate = current.clone();
                        let res = rhythm::set_lock(&mut candidate, lock, enabled)
                            .and_then(|c| candidate.validate().map(|()| (c, candidate)));
                        apply_edit(ui_state, res);
                    }
                }
            });

            let span_id = egui::Id::new(("rhy_lock_span", source_id));
            let bar = ui_state.project.beats_per_bar();
            let (mut l_start, mut l_end, mut l_class) = ui
                .ctx()
                .data(|d| d.get_temp::<(f64, f64, Option<DrumClass>)>(span_id))
                .unwrap_or((0.0, len.min(bar), None));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(&mut l_start).range(0.0..=len).speed(0.25).prefix("Start "));
                ui.add(egui::DragValue::new(&mut l_end).range(0.0..=len).speed(0.25).prefix("End "));
                egui::ComboBox::from_id_salt(("rhy_span_class", source_id))
                    .width(90.0)
                    .selected_text(l_class.map_or("All lanes", |c| c.name()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut l_class, None, "All lanes");
                        for &dc in DrumClass::ALL {
                            ui.selectable_value(&mut l_class, Some(dc), dc.name());
                        }
                    });
                if l_end > l_start && theme::outline_button(ui, "Protect Span", 22.0).clicked() {
                    let lock = RhythmLock {
                        class: l_class,
                        start_beat: l_start,
                        end_beat: l_end,
                    };
                    let mut candidate = current.clone();
                    let res = rhythm::set_lock(&mut candidate, lock, true)
                        .and_then(|c| candidate.validate().map(|()| (c, candidate)));
                    apply_edit(ui_state, res);
                }
            });
            ui.ctx().data_mut(|d| d.insert_temp(span_id, (l_start, l_end, l_class)));

            for lock in &current.locks {
                ui.horizontal(|ui| {
                    ui.label(theme::text_regular(
                        format!(
                            "{} · {:.2}–{:.2} b",
                            lock.class.map_or("All lanes", |c| c.name()),
                            lock.start_beat,
                            lock.end_beat
                        ),
                        11.0,
                        colors().amber,
                    ));
                    if theme::outline_button(ui, "Unlock", 20.0).clicked() {
                        let mut candidate = current.clone();
                        let res = rhythm::set_lock(&mut candidate, lock.clone(), false)
                            .and_then(|c| candidate.validate().map(|()| (c, candidate)));
                        apply_edit(ui_state, res);
                    }
                });
            }
        });
    });
}
