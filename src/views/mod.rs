pub mod arrange;
mod assistant;
pub mod bottom_dock;
pub mod inspector;
pub mod library;
pub mod mixing;
pub mod modals;
pub mod top_bar;
pub mod preferences;
mod studio;
mod browser;
mod tempo_detect;

use crate::effects::{AudioEffect, EffectKind};
use crate::model::{AudioInputSource, TrackKind};
use crate::routing::MixerNode;
use crate::theme::{self, colors};
use crate::ui::{AudioView, BottomTab, DawUi, UiAction, UiPlugin, WorkspaceTab};
use eframe::egui::{self, Color32, Stroke};
use uuid::Uuid;

pub fn show(ui_state: &mut DawUi, ctx: &egui::Context, audio: &AudioView) -> Vec<UiAction> {
    // Cover the native clear color between docked panels, including fractional DPI seams.
    ctx.layer_painter(egui::LayerId::background()).rect_filled(ctx.content_rect(), 0, colors().line);
    ui_state.reconcile_string_midi_focus();
    let mut actions = Vec::new();

    #[cfg(feature = "ui-screenshot")]
    if std::env::var_os("DAW_SCREENSHOT_OFFLINE").is_some() {
        match std::env::var("DAW_SCREENSHOT_VIEW").as_deref() {
            Ok("studio-library") => library::set_expanded(ctx, true),
            Ok("studio-light") if !theme::is_light() => theme::toggle_theme(ctx),
            Ok("studio-mixer") => {
                ui_state.workspace = WorkspaceTab::Mixing;
                ui_state.show_inspector = false;
                ui_state.show_bottom_dock = false;
                ui_state.show_library = false;
            }
            Ok("studio-chorus") => {
                ui_state.pixels_per_beat = 12.0;
                ui_state.timeline_scroll_beats = 120.0;
            }
            _ => {}
        }
    }
    if library::expanded(ctx) && ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.wants_keyboard_input() {
        library::set_expanded(ctx, false);
    } else if !library::expanded(ctx) || !ctx.input(|i| [egui::Key::ArrowDown,egui::Key::ArrowUp,egui::Key::Enter].iter().any(|k|i.key_pressed(*k))) {
        handle_shortcuts(ui_state, ctx, audio, &mut actions);
    }

    top_bar::show(ui_state, ctx, audio, &mut actions);
    studio::show(ui_state, ctx, audio, &mut actions);

    if library::expanded(ctx) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(colors().canvas))
            .show(ctx, |ui| browser::show(ui_state, ui, audio, &mut actions));
        modals::show(ui_state, ctx, audio, &mut actions);
        return actions;
    }

    let sidebar_min = [if ui_state.show_library { 150.0 } else { 0.0 },
        if ui_state.show_inspector { 180.0 } else { 0.0 }];
    let preferred = [
        if ui_state.show_library { library::preferred_width(ctx) } else { 0.0 },
        if ui_state.show_inspector { inspector::preferred_width(ctx) } else { 0.0 },
    ];
    let minimum = sidebar_min.iter().sum::<f32>();
    let extra = preferred.iter().sum::<f32>() - minimum;
    let scale = ((ctx.available_rect().width() - 540.0 - minimum) / extra.max(1.0)).clamp(0.0, 1.0);
    let panel_width = |index: usize| sidebar_min[index] + (preferred[index] - sidebar_min[index]) * scale;

    // 2. Left library browser
    if ui_state.show_library {
        library::show(ui_state, ctx, audio, &mut actions, panel_width(0));
    }

    // 3. Right track / channel inspector (248px)
    if ui_state.show_inspector {
        inspector::show(ui_state, ctx, audio, &mut actions, panel_width(1));
    }

    // 4. Center workspace: stacked rounded cards (Arrange/Mixing card + Bottom Dock card)
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(colors().canvas)
                .inner_margin(egui::Margin::same(0)),
        )
        .show(ctx, |ui| {
            if let Some(err) = &audio.audio_error {
                egui::Frame::NONE
                    .fill(colors().danger.gamma_multiply(0.14))
                    .stroke(egui::Stroke::new(1.0_f32, colors().danger))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(theme::text_semibold(
                                "Audio Engine:",
                                11.5,
                                colors().danger,
                            ));
                            ui.label(theme::text_regular(err, 11.5, colors().text));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::outline_button(ui, "Audio Settings", 22.0).clicked() {
                                        ui_state.audio_settings_open = true;
                                        ui_state.sync_audio_draft(audio);
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(8.0);
            }

            if !ui_state.status_toast.is_empty() {
                egui::Frame::NONE
                    .fill(colors().soft)
                    .stroke(egui::Stroke::new(1.0_f32, colors().outline))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(theme::text_semibold(
                                &ui_state.status_toast,
                                11.5,
                                colors().accent,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Dismiss").clicked() {
                                        ui_state.status_toast.clear();
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(8.0);
            }

            let full_rect = ui.available_rect_before_wrap();
            let splitter_h = 8.0_f32;
            let dock_id = egui::Id::new("workspace_bottom_dock_h");

            if ui_state.show_bottom_dock {
                let editing_midi = ui_state.bottom_tab == BottomTab::Clip
                    && ui_state
                        .selected_clip
                        .and_then(|id| ui_state.project.find_clip(id))
                        .is_some_and(|clip| matches!(clip.content, crate::model::ClipContent::Midi { .. }));
                let avail_h = full_rect.height().max(if editing_midi { 0.0 } else { 260.0 });
                let splitter_h = splitter_h.min(avail_h);
                let minimum_workspace = if editing_midi {
                    0.0
                } else if ui_state.workspace == WorkspaceTab::Mixing {
                    190.0_f32
                } else {
                    let tempo = if ui_state.show_tempo_lane { 34.0 } else { 0.0 };
                    let toolbar_row = if full_rect.width() < 800.0 { 36.0 } else { 0.0 };
                    176.0 + tempo + toolbar_row
                };
                let min_top_h = minimum_workspace.min((avail_h - splitter_h - 140.0).max(110.0));
                let max_dock_h = avail_h - splitter_h - min_top_h;
                let min_dock_h = 140.0_f32.min(max_dock_h);
                let mut dock_h = ui
                    .ctx()
                    .data(|d| d.get_temp::<f32>(dock_id))
                    .unwrap_or(285.0)
                    .clamp(min_dock_h, max_dock_h);
                let splitter_rect = |height| {
                    egui::Rect::from_min_size(
                        egui::pos2(full_rect.left(), full_rect.top() + (avail_h - splitter_h - height)),
                        egui::vec2(full_rect.width(), splitter_h),
                    )
                };
                let split_resp = ui
                    .interact(
                        splitter_rect(dock_h),
                        egui::Id::new("workspace_dock_splitter"),
                        egui::Sense::click_and_drag(),
                    )
                    .on_hover_text(if editing_midi {
                        "Drag up to expand the MIDI editor · Double-click to reset"
                    } else {
                        "Drag to resize the bottom dock · Double-click to reset"
                    });
                if split_resp.hovered() || split_resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                if split_resp.dragged_by(egui::PointerButton::Primary) {
                    dock_h = (dock_h - split_resp.drag_delta().y).clamp(min_dock_h, max_dock_h);
                    ui.ctx().data_mut(|d| d.insert_temp(dock_id, dock_h));
                }
                if split_resp.double_clicked() {
                    dock_h = 285.0_f32.clamp(min_dock_h, max_dock_h);
                    ui.ctx().data_mut(|d| d.insert_temp(dock_id, dock_h));
                }

                let split_rect = splitter_rect(dock_h);
                let top_rect = egui::Rect::from_min_max(
                    full_rect.min,
                    split_rect.right_top(),
                );
                let dock_rect = egui::Rect::from_min_size(
                    egui::pos2(full_rect.left(), split_rect.bottom()),
                    egui::vec2(full_rect.width(), dock_h),
                );

                if top_rect.height() > 0.0 {
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(top_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                        |ui| {
                            ui.set_clip_rect(top_rect);
                            match ui_state.workspace {
                                WorkspaceTab::Arrange | WorkspaceTab::Ideas => {
                                    arrange::show(ui_state, ui, audio, &mut actions);
                                }
                                WorkspaceTab::Mixing => {
                                    egui::ScrollArea::vertical()
                                        .id_salt("mixing_panel_vscroll")
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            mixing::show(ui_state, ui, audio, &mut actions);
                                        });
                                }
                            }
                        },
                    );
                }

                let active_split = split_resp.hovered() || split_resp.dragged();
                let grip_rect = egui::Rect::from_center_size(
                    split_rect.center(),
                    egui::vec2(if active_split { 64.0 } else { 44.0 }, 3.0),
                );
                ui.painter().rect_filled(
                    grip_rect,
                    egui::CornerRadius::same(2),
                    if split_resp.dragged() {
                        colors().accent
                    } else if split_resp.hovered() {
                        colors().muted
                    } else {
                        colors().edge
                    },
                );

                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(dock_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.set_clip_rect(dock_rect);
                        bottom_dock::show(ui_state, ui, audio, &mut actions);
                    },
                );

                if let Some(payload) = get_library_drag(ctx) {
                    let over_dock = ctx
                        .input(|i| i.pointer.latest_pos())
                        .is_some_and(|pt| dock_rect.contains(pt));
                    if over_dock {
                        ui.painter().rect_filled(
                            dock_rect,
                            egui::CornerRadius::same(5),
                            colors().accent.gamma_multiply(0.06),
                        );
                        ui.painter().rect_stroke(
                            dock_rect,
                            egui::CornerRadius::same(5),
                            Stroke::new(2.0_f32, colors().accent),
                            egui::StrokeKind::Inside,
                        );
                        if !ctx.input(|i| i.pointer.primary_down()) {
                            if payload.is_instrument() {
                                if let Some(tid) = ui_state.selected_track {
                                    apply_library_payload_to_track(ui_state, tid, payload, &mut actions);
                                } else {
                                    apply_library_payload_to_new_track(ui_state, payload, &mut actions);
                                }
                            } else {
                                let node = active_mixer_node(ui_state);
                                match payload {
                                    LibraryDragPayload::NativeEffect(kind) => {
                                        add_native_effect(ui_state, node, kind, &mut actions);
                                    }
                                    LibraryDragPayload::VstEffect(plugin) => {
                                        add_vst_effect(ui_state, node, &plugin, &mut actions);
                                    }
                                    _ => {}
                                }
                            }
                            clear_library_drag(ctx);
                        }
                    }
                }

                ui.advance_cursor_after_rect(full_rect);
            } else {
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(full_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.set_clip_rect(full_rect);
                        match ui_state.workspace {
                            WorkspaceTab::Arrange | WorkspaceTab::Ideas => {
                                arrange::show(ui_state, ui, audio, &mut actions);
                            }
                            WorkspaceTab::Mixing => {
                                egui::ScrollArea::vertical()
                                    .id_salt("mixing_panel_vscroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        mixing::show(ui_state, ui, audio, &mut actions);
                                    });
                            }
                        }
                    },
                );
                ui.advance_cursor_after_rect(full_rect);
            }
        });

    // 5. Floating modals (Settings, Tuner, Chord Map, Separation, Transcription, Assistants, Cache, Help)
    modals::show(ui_state, ctx, audio, &mut actions);

    // 6. Active Library drag-and-drop ghost overlay + fallback cleanup
    if let Some(payload) = get_library_drag(ctx) {
        if ctx.input(|i| i.pointer.primary_down()) {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            draw_library_drag_ghost(ctx, &payload);
        } else {
            clear_library_drag(ctx);
        }
    }

    actions
}

const DAW_CLIPBOARD: &str = "Noctave Lab selection";

fn handle_shortcuts(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let text_focused = ctx.wants_keyboard_input();

    #[derive(Default)]
    struct ShortcutKeys {
        undo: bool,
        redo: bool,
        save: bool,
        save_as: bool,
        open: bool,
        new_project: bool,
        space: bool,
        delete: bool,
        record: bool,
        home: bool,
        escape: bool,
        oct_down: bool,
        oct_up: bool,
        select_all: bool,
        copy: bool,
        cut: bool,
        paste: bool,
        duplicate: bool,
        split: bool,
    }

    let keys = ctx.input(|i| {
        let cmd = i.modifiers.command || i.modifiers.ctrl;
        let plain_cmd = cmd && !i.modifiers.shift && !i.modifiers.alt;
        let no_mods = !cmd && !i.modifiers.alt;
        ShortcutKeys {
            undo: cmd && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
            redo: (cmd && i.key_pressed(egui::Key::Y))
                || (cmd && i.modifiers.shift && i.key_pressed(egui::Key::Z)),
            save: cmd && !i.modifiers.shift && i.key_pressed(egui::Key::S),
            save_as: cmd && i.modifiers.shift && i.key_pressed(egui::Key::S),
            open: plain_cmd && i.key_pressed(egui::Key::O),
            new_project: plain_cmd && i.key_pressed(egui::Key::N),
            space: !text_focused && i.key_pressed(egui::Key::Space),
            delete: !text_focused
                && (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)),
            record: !text_focused && no_mods && i.key_pressed(egui::Key::R),
            home: !text_focused && no_mods && i.key_pressed(egui::Key::Home),
            escape: !text_focused && i.key_pressed(egui::Key::Escape),
            oct_down: !text_focused && no_mods && i.key_pressed(egui::Key::Minus),
            oct_up: !text_focused
                && no_mods
                && (i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals)),
            select_all: !text_focused && plain_cmd && i.key_pressed(egui::Key::A),
            copy: !text_focused && ((plain_cmd && i.key_pressed(egui::Key::C))
                || i.events.iter().any(|e| matches!(e, egui::Event::Copy))),
            cut: !text_focused && ((plain_cmd && i.key_pressed(egui::Key::X))
                || i.events.iter().any(|e| matches!(e, egui::Event::Cut))),
            paste: !text_focused && ((plain_cmd && i.key_pressed(egui::Key::V))
                || i.events.iter().any(|e| matches!(e, egui::Event::Paste(text) if text == DAW_CLIPBOARD))),
            duplicate: !text_focused && plain_cmd && i.key_pressed(egui::Key::D),
            split: !text_focused && plain_cmd && i.key_pressed(egui::Key::E),
        }
    });

    if !text_focused && ((keys.undo && ui_state.undo()) || (keys.redo && ui_state.redo())) {
        actions.push(UiAction::ProjectChanged);
    }

    if keys.new_project {
        actions.push(UiAction::New);
    }
    if keys.open {
        actions.push(UiAction::Open);
    }
    if keys.save_as {
        actions.push(UiAction::SaveAs);
    } else if keys.save {
        actions.push(UiAction::Save);
    }

    if keys.space {
        if audio.playing {
            actions.push(UiAction::Pause);
        } else {
            actions.push(UiAction::Play);
        }
    }

    if keys.record {
        if audio.recording {
            actions.push(UiAction::StopRecording);
        } else {
            let target = ui_state
                .selected_track
                .or_else(|| ui_state.project.tracks.iter().find(|t| t.armed).map(|t| t.id))
                .or_else(|| ui_state.project.tracks.first().map(|t| t.id));
            if let Some(track) = target {
                actions.push(UiAction::StartRecording { track });
            }
        }
    }

    if keys.home {
        actions.push(UiAction::SetPlaybackStart(0.0));
        actions.push(UiAction::Seek(0.0));
    }

    if keys.escape && !egui::Popup::is_any_open(ctx) {
        close_modals_and_panic(ui_state, actions);
    }

    if keys.oct_down {
        ui_state.keyboard_octave = (ui_state.keyboard_octave - 1).clamp(1, 7);
    }
    if keys.oct_up {
        ui_state.keyboard_octave = (ui_state.keyboard_octave + 1).clamp(1, 7);
    }

    if keys.select_all {
        if ui_state.show_bottom_dock
            && ui_state.bottom_tab == BottomTab::Clip
            && let Some(clip_id) = ui_state.selected_clip
            && let Some(clip) = ui_state.project.find_clip(clip_id)
            && let crate::model::ClipContent::Midi { notes } = &clip.content
        {
            ui_state.selected_note_indices = notes.iter().enumerate().filter(|(_, n)| n.start_beat < clip.source_offset_beats + clip.length_beats && n.start_beat + n.length_beats > clip.source_offset_beats).map(|(i, _)| i).collect();
        } else if ui_state.selected_clip.is_none()
            && let Some(cid) = ui_state
                .selected_track
                .and_then(|tid| ui_state.project.find_track(tid))
                .and_then(|t| t.clips.first().map(|c| c.id))
        {
            ui_state.select_clip(cid);
        }
    }

    if (keys.copy || keys.cut) && copy_selected_notes_or_clip(ui_state) {
        // egui-winit emits Paste only when the system clipboard contains text.
        ctx.copy_text(DAW_CLIPBOARD.to_owned());
        if keys.cut {
            delete_selected_notes_or_clip(ui_state, actions);
        }
    }

    if keys.paste {
        paste_clipboard(ui_state, audio.position_beats, actions);
    }

    if keys.duplicate {
        duplicate_selected(ui_state, actions);
    }

    if keys.split {
        split_selected_clip(ui_state, audio, actions);
    }

    if keys.delete {
        delete_selected_notes_or_clip(ui_state, actions);
    }

    // Move selected MIDI notes in Piano Roll with arrow keys (Shift+Up/Down = +/- 1 octave)
    if !text_focused
        && ui_state.show_bottom_dock
        && ui_state.bottom_tab == BottomTab::Clip
        && !ui_state.selected_note_indices.is_empty()
    {
        let (up, down, left, right, shift, ctrl) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.modifiers.shift,
                i.modifiers.ctrl || i.modifiers.command,
            )
        });
        if !ctrl && (up || down || left || right) {
            ctx.input_mut(|i| {
                for key in [
                    egui::Key::ArrowUp,
                    egui::Key::ArrowDown,
                    egui::Key::ArrowLeft,
                    egui::Key::ArrowRight,
                ] {
                    i.consume_key(egui::Modifiers::NONE, key);
                    i.consume_key(egui::Modifiers::SHIFT, key);
                }
            });
            if let Some(clip_id) = ui_state.selected_clip {
                let is_unlocked = ui_state
                    .project
                    .find_clip(clip_id)
                    .is_some_and(|c| !c.locked);
                if is_unlocked {
                    let dp_raw = if up {
                        if shift { 12 } else { 1 }
                    } else if down {
                        if shift { -12 } else { -1 }
                    } else {
                        0
                    };
                    let step = ui_state.quantize_grid.max(0.0625);
                    let db_raw = if right {
                        step
                    } else if left {
                        -step
                    } else {
                        0.0
                    };
                    let mut audition: Option<(Uuid, u8, f32)> = None;
                    let mut moved = false;
                    let selected_snapshot = ui_state.selected_note_indices.clone();
                    if let Some(track) = ui_state
                        .project
                        .tracks
                        .iter()
                        .find(|t| t.clips.iter().any(|c| c.id == clip_id))
                    {
                        let track_id = track.id;
                        if let Some(clip) = track.clips.iter().find(|c| c.id == clip_id)
                            && let crate::model::ClipContent::Midi { notes } = &clip.content
                        {
                            let sel_notes: Vec<&crate::model::Note> = selected_snapshot
                                .iter()
                                .filter_map(|&idx| notes.get(idx))
                                .collect();
                            if !sel_notes.is_empty() {
                                let min_p = sel_notes
                                    .iter()
                                    .map(|n| i32::from(n.pitch))
                                    .min()
                                    .unwrap_or(0);
                                let max_p = sel_notes
                                    .iter()
                                    .map(|n| i32::from(n.pitch))
                                    .max()
                                    .unwrap_or(127);
                                let dp = dp_raw.clamp(-min_p, 127 - max_p);
                                let min_b = sel_notes
                                    .iter()
                                    .map(|n| n.start_beat)
                                    .fold(f64::INFINITY, f64::min);
                                let db = if min_b.is_finite() {
                                    db_raw.max((clip.source_offset_beats - min_b).min(0.0))
                                } else {
                                    db_raw
                                };
                                if dp != 0 || db.abs() > 1e-9 {
                                    ui_state.checkpoint();
                                    if let Some(clip_mut) = ui_state.project.find_clip_mut(clip_id)
                                        && let crate::model::ClipContent::Midi { notes } =
                                            &mut clip_mut.content
                                    {
                                        for &idx in &selected_snapshot {
                                            if let Some(n) = notes.get_mut(idx) {
                                                n.pitch = (i32::from(n.pitch) + dp) as u8;
                                                n.start_beat = (n.start_beat + db).max(0.0);
                                                moved = true;
                                            }
                                        }
                                        if moved {
                                            bottom_dock::sort_notes_preserving_selection(
                                                notes,
                                                &mut ui_state.selected_note_indices,
                                            );
                                            if dp != 0
                                                && ui_state.selected_note_indices.len() == 1
                                                && let Some(&idx) =
                                                    ui_state.selected_note_indices.iter().next()
                                                && let Some(n) = notes.get(idx)
                                            {
                                                audition = Some((track_id, n.pitch, n.velocity));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if moved {
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                    if let Some((tid, pitch, vel)) = audition {
                        actions.push(UiAction::AuditionNote {
                            track: tid,
                            note: pitch,
                            velocity: vel,
                        });
                    }
                }
            }
        }
    }

    // Computer QWERTY musical keyboard when no text box has focus and a MIDI track is selected/armed
    if !text_focused {
        let target_track = ui_state
            .selected_track
            .filter(|id| {
                ui_state
                    .project
                    .find_track(*id)
                    .is_some_and(|t| t.kind == TrackKind::Midi)
            })
            .or_else(|| {
                ui_state
                    .project
                    .tracks
                    .iter()
                    .find(|t| t.kind == TrackKind::Midi && (t.armed || t.monitor))
                    .map(|t| t.id)
            });

        if let Some(track) = target_track {
            let no_mods = ctx.input(|i| !i.modifiers.ctrl && !i.modifiers.command && !i.modifiers.alt);
            if no_mods {
                const MAP: [(egui::Key, i32); 13] = [
                    (egui::Key::A, 0),
                    (egui::Key::W, 1),
                    (egui::Key::S, 2),
                    (egui::Key::E, 3),
                    (egui::Key::D, 4),
                    (egui::Key::F, 5),
                    (egui::Key::T, 6),
                    (egui::Key::G, 7),
                    (egui::Key::Y, 8),
                    (egui::Key::H, 9),
                    (egui::Key::U, 10),
                    (egui::Key::J, 11),
                    (egui::Key::K, 12),
                ];
                let base = i32::from(ui_state.keyboard_octave + 1) * 12;
                let events: Vec<(egui::Key, u8, bool)> = ctx.input(|i| {
                    let mut out = Vec::new();
                    for (key, offset) in MAP {
                        let pitch = (base + offset).clamp(0, 127) as u8;
                        if i.key_pressed(key) {
                            out.push((key, pitch, true));
                        } else if i.key_released(key) {
                            out.push((key, pitch, false));
                        }
                    }
                    out
                });
                for (key, pitch, down) in events {
                    if down {
                        if let std::collections::hash_map::Entry::Vacant(e) =
                            ui_state.held_keyboard_notes.entry(key)
                        {
                            e.insert((track, pitch));
                            actions.push(UiAction::NoteOn {
                                track,
                                note: pitch,
                                velocity: ui_state.default_note_velocity,
                            });
                        }
                    } else if let Some((held_track, held_pitch)) =
                        ui_state.held_keyboard_notes.remove(&key)
                    {
                        actions.push(UiAction::NoteOff {
                            track: held_track,
                            note: held_pitch,
                        });
                    }
                }
            }
        }
    }
}

fn close_modals_and_panic(ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    ui_state.tuner_open = false;
    ui_state.chord_map.open = false;
    ui_state.help_open = false;
    ui_state.cache_open = false;
    ui_state.audio_settings_open = false;
    ui_state.assistant_modal = crate::ui::AssistantModal::None;
    ui_state.selected_note_indices.clear();
    actions.push(UiAction::Panic);
}

fn delete_selected_notes_or_clip(ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    if ui_state.bottom_tab == BottomTab::Clip && !ui_state.selected_note_indices.is_empty() {
        if let Some(clip_id) = ui_state.selected_clip
            && let Some(clip) = ui_state.project.find_clip(clip_id)
            && !clip.locked
        {
            let indices = ui_state.selected_note_indices.clone();
            ui_state.checkpoint();
            if let Some(clip_mut) = ui_state.project.find_clip_mut(clip_id)
                && let crate::model::ClipContent::Midi { notes } = &mut clip_mut.content
            {
                for idx in indices.into_iter().rev() {
                    if idx < notes.len() {
                        notes.remove(idx);
                    }
                }
                ui_state.selected_note_indices.clear();
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
        }
    } else if let Some(clip_id) = ui_state.selected_clip {
        delete_clip(ui_state, clip_id, actions);
    }
}

fn open_tempo_fit(ui_state: &mut DawUi, clip: &crate::model::Clip) {
    if !ui_state.tempo_fit_pending {
        let target_beats = ui_state.project.loop_region.map_or(clip.length_beats, |[start, end]| end - start);
        match crate::audio_warp::editable_markers(&ui_state.project, clip, target_beats) {
            Ok((source_seconds, markers)) => {
                ui_state.tempo_fit_dialog = Some(crate::ui::TempoFitDialog {
                    clip: clip.id, target_beats, source_seconds, markers, snap_request: None,
                });
                ui_state.tempo_fit_message.clear();
            }
            Err(error) => ui_state.status_toast = error,
        }
    }
}

fn crossfade_clip(ui_state: &mut DawUi, clip_id: Uuid, actions: &mut Vec<UiAction>) {
    let mut candidate = ui_state.project.clone();
    if candidate.crossfade_audio_clip(clip_id).is_ok() {
        ui_state.checkpoint();
        ui_state.project = candidate;
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

fn delete_clip(ui_state: &mut DawUi, clip_id: Uuid, actions: &mut Vec<UiAction>) {
    if ui_state.project.find_clip(clip_id).is_none_or(|c| c.locked) {
        return;
    }
    ui_state.checkpoint();
    if ui_state.project.remove_clip(clip_id).is_ok() {
        if ui_state.selected_clip == Some(clip_id) {
            ui_state.selected_clip = None;
            ui_state.selected_note_indices.clear();
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

fn copy_selected_notes_or_clip(ui_state: &mut DawUi) -> bool {
    if ui_state.bottom_tab == BottomTab::Clip
        && !ui_state.selected_note_indices.is_empty()
        && let Some(clip_id) = ui_state.selected_clip
        && let Some(clip) = ui_state.project.find_clip(clip_id)
        && let crate::model::ClipContent::Midi { notes } = &clip.content
    {
        let copied: Vec<_> = ui_state
            .selected_note_indices
            .iter()
            .filter_map(|&idx| notes.get(idx).cloned())
            .collect();
        if !copied.is_empty() {
            ui_state.clip_clipboard = None;
            ui_state.note_clipboard = copied;
            return true;
        }
    }
    if let Some(clip_id) = ui_state.selected_clip
        && let Some(clip) = ui_state.project.find_clip(clip_id)
    {
        copy_clip(ui_state, clip.clone());
        return true;
    }
    false
}

fn copy_clip(ui_state: &mut DawUi, clip: crate::model::Clip) {
    ui_state.clip_clipboard = Some(clip);
    ui_state.note_clipboard.clear();
}

fn paste_clipboard(ui_state: &mut DawUi, position_beats: f64, actions: &mut Vec<UiAction>) {
    if ui_state.bottom_tab == BottomTab::Clip
        && !ui_state.note_clipboard.is_empty()
        && let Some(clip_id) = ui_state.selected_clip
        && let Some(clip) = ui_state.project.find_clip(clip_id)
        && !clip.locked
        && matches!(clip.content, crate::model::ClipContent::Midi { .. })
    {
        let min_start = ui_state
            .note_clipboard
            .iter()
            .map(|n| n.start_beat)
            .fold(f64::INFINITY, f64::min);
        let paste_rel = clip.source_offset_beats + (position_beats - clip.start_beat).max(0.0);
        let to_paste = ui_state.note_clipboard.clone();
        ui_state.checkpoint();
        if let Some(clip_mut) = ui_state.project.find_clip_mut(clip_id)
            && let crate::model::ClipContent::Midi { notes } = &mut clip_mut.content
        {
            let old_len = notes.len();
            let mut max_end = clip_mut.length_beats;
            for mut n in to_paste {
                n.start_beat = (paste_rel + (n.start_beat - min_start)).max(0.0);
                max_end = max_end.max(n.start_beat + n.length_beats - clip_mut.source_offset_beats);
                notes.push(n);
            }
            clip_mut.length_beats = max_end;
            ui_state.selected_note_indices = (old_len..notes.len()).collect();
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
        return;
    }

    paste_clip(ui_state, position_beats, actions);
}

fn paste_clip(ui_state: &mut DawUi, position_beats: f64, actions: &mut Vec<UiAction>) {
    if let Some(mut clip) = ui_state.clip_clipboard.clone() {
        let wants_midi = matches!(clip.content, crate::model::ClipContent::Midi { .. });
        let matches_kind = |t: &&crate::model::Track| {
            if wants_midi {
                t.kind == TrackKind::Midi
            } else {
                t.kind == TrackKind::Audio || t.kind == TrackKind::Idea
            }
        };
        let target_tid = match ui_state.selected_track {
            Some(id) => ui_state.project.find_track(id).filter(matches_kind),
            None => ui_state.project.tracks.iter().find(matches_kind),
        }.map(|track| track.id);
        if target_tid.is_none() {
            ui_state.status_toast = "Select a compatible track to paste this clip".into();
        }
        if let Some(tid) = target_tid {
            let new_id = Uuid::new_v4();
            clip.id = new_id;
            clip.start_beat = position_beats.max(0.0);
            ui_state.checkpoint();
            if let Some(track) = ui_state.project.find_track_mut(tid) {
                track.clips.push(clip);
            }
            ui_state.select_clip(new_id);
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
    }
}

fn duplicate_selected(ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    if ui_state.bottom_tab == BottomTab::Clip
        && !ui_state.selected_note_indices.is_empty()
        && let Some(clip_id) = ui_state.selected_clip
        && let Some(clip) = ui_state.project.find_clip(clip_id)
        && !clip.locked
        && let crate::model::ClipContent::Midi { notes } = &clip.content
    {
        let selected: Vec<_> = ui_state
            .selected_note_indices
            .iter()
            .filter_map(|&idx| notes.get(idx).cloned())
            .collect();
        if selected.is_empty() {
            return;
        }
        let min_start = selected
            .iter()
            .map(|n| n.start_beat)
            .fold(f64::INFINITY, f64::min);
        let max_end = selected
            .iter()
            .map(|n| n.start_beat + n.length_beats)
            .fold(0.0_f64, f64::max);
        let span = (max_end - min_start).max(0.25);
        ui_state.checkpoint();
        if let Some(clip_mut) = ui_state.project.find_clip_mut(clip_id)
            && let crate::model::ClipContent::Midi { notes } = &mut clip_mut.content
        {
            let old_len = notes.len();
            for mut n in selected {
                n.start_beat += span;
                clip_mut.length_beats = clip_mut.length_beats.max(n.start_beat + n.length_beats - clip_mut.source_offset_beats);
                notes.push(n);
            }
            ui_state.selected_note_indices = (old_len..notes.len()).collect();
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
        return;
    }

    if let Some(cid) = ui_state.selected_clip
        && ui_state.project.find_clip(cid).is_some()
    {
        ui_state.checkpoint();
        if let Ok(new_id) = ui_state.project.duplicate_clip(cid) {
            ui_state.select_clip(new_id);
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
    }
}

fn split_selected_clip(ui_state: &mut DawUi, audio: &AudioView, actions: &mut Vec<UiAction>) {
    if let Some(cid) = ui_state.selected_clip
        && let Some(clip) = ui_state.project.find_clip(cid)
        && !clip.locked
        && audio.position_beats > clip.start_beat + 1e-4
        && audio.position_beats < clip.start_beat + clip.length_beats - 1e-4
    {
        ui_state.checkpoint();
        if let Ok(new_id) = ui_state.project.split_clip(cid, audio.position_beats) {
            ui_state.select_clip(new_id);
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
    }
}

pub fn add_native_effect(
    ui_state: &mut DawUi,
    node: MixerNode,
    kind: EffectKind,
    actions: &mut Vec<UiAction>,
) {
    ui_state.checkpoint();
    let effect = AudioEffect::new(kind);
    let effect_id = effect.id;
    let added = match node {
        MixerNode::Track(id) => {
            if let Some(track) = ui_state.project.find_track_mut(id) {
                track.effects.push(effect);
                track.render_cache = None;
                true
            } else {
                false
            }
        }
        MixerNode::Bus(id) => {
            if let Some(bus) = ui_state.project.routing.find_bus_mut(id) {
                bus.effects.push(effect);
                true
            } else {
                false
            }
        }
        MixerNode::Master => {
            ui_state.project.master_effects.push(effect);
            true
        }
    };
    if added {
        ui_state.project_changed();
        ui_state.select_effect(node, effect_id);
        actions.push(UiAction::ProjectChanged);
    }
}

pub fn add_vst_effect(
    ui_state: &mut DawUi,
    node: MixerNode,
    plugin: &UiPlugin,
    actions: &mut Vec<UiAction>,
) {
    let plugin_ref = crate::model::PluginRef {
        path: plugin.path.clone(),
        class_id: plugin.class_id.clone(),
        name: plugin.name.clone(),
        state: Vec::new(),
        parameters: Default::default(),
    };
    let index = match node {
        MixerNode::Track(id) => ui_state
            .project
            .find_track(id)
            .map(|t| t.effects.len())
            .unwrap_or(0),
        MixerNode::Bus(id) => ui_state
            .project
            .routing
            .find_bus(id)
            .map(|b| b.effects.len())
            .unwrap_or(0),
        MixerNode::Master => ui_state.project.master_effects.len(),
    };
    actions.push(UiAction::LoadEffectPlugin {
        target: node,
        plugin: plugin_ref,
        index,
    });
    ui_state.show_bottom_dock = true;
    ui_state.bottom_tab = BottomTab::Efek;
}

pub fn mixer_node_label(project: &crate::model::Project, node: MixerNode) -> String {
    match node {
        MixerNode::Track(id) => project
            .find_track(id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| "Track".into()),
        MixerNode::Bus(id) => project
            .routing
            .find_bus(id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| "Bus".into()),
        MixerNode::Master => "Master".into(),
    }
}

pub fn active_mixer_node(ui_state: &DawUi) -> MixerNode {
    if let Some(node) = ui_state.selected_mixer_node {
        let valid = match node {
            MixerNode::Track(id) => ui_state.project.find_track(id).is_some(),
            MixerNode::Bus(id) => ui_state.project.routing.find_bus(id).is_some(),
            MixerNode::Master => true,
        };
        if valid {
            return node;
        }
    }
    ui_state
        .selected_track
        .map(MixerNode::Track)
        .unwrap_or(MixerNode::Master)
}

pub fn remove_effect(
    ui_state: &mut DawUi,
    node: MixerNode,
    effect_id: Uuid,
    actions: &mut Vec<UiAction>,
) {
    ui_state.checkpoint();
    let removed = match node {
        MixerNode::Track(id) => ui_state.project.find_track_mut(id).is_some_and(|t| {
            let before = t.effects.len();
            t.effects.retain(|e| e.id != effect_id);
            if t.effects.len() != before {
                t.automation.retain(|lane| lane.target.effect() != Some(effect_id));
                t.render_cache = None;
                true
            } else {
                false
            }
        }),
        MixerNode::Bus(id) => ui_state.project.routing.find_bus_mut(id).is_some_and(|b| {
            let before = b.effects.len();
            b.effects.retain(|e| e.id != effect_id);
            if b.effects.len() != before {
                b.automation.retain(|lane| lane.target.effect() != Some(effect_id));
                true
            } else {
                false
            }
        }),
        MixerNode::Master => {
            let before = ui_state.project.master_effects.len();
            ui_state.project.master_effects.retain(|e| e.id != effect_id);
            if ui_state.project.master_effects.len() != before {
                ui_state.project.master_automation.retain(|lane| lane.target.effect() != Some(effect_id));
                true
            } else {
                false
            }
        }
    };
    if removed {
        if ui_state
            .selected_effect
            .is_some_and(|t| t.node == node && t.effect == effect_id)
        {
            ui_state.selected_effect = None;
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

pub fn hairline_sep(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(1.0, 20.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, colors().line);
}

fn guitar_di_inputs(ui: &mut egui::Ui, audio: &AudioView) -> Option<UiAction> {
    for (label, input) in [("Mono 1", AudioInputSource::Mono1), ("Mono 2", AudioInputSource::Mono2)] {
        let available = audio.input_channels == 0 || input.is_available(audio.input_channels);
        if ui.add_enabled(available && !audio.recording, egui::Button::new(label))
            .on_hover_text("Arm this input and monitor it through My Tone")
            .clicked()
        {
            return Some(UiAction::AddGuitarDiTrack { input });
        }
    }
    None
}

pub fn effect_short_name(effect: &AudioEffect) -> String {
    match &effect.settings {
        crate::effects::EffectSettings::Vst3 { plugin } => plugin.name.clone(),
        other => other.kind().name().to_string(),
    }
}

mod mix_controls;
mod spectrum_panel;

pub fn effect_icon(kind: EffectKind) -> &'static str {
    use crate::phosphor::regular as icons;
    match kind {
        EffectKind::Eq | EffectKind::DynamicEq | EffectKind::Spectrum => icons::EQUALIZER,
        EffectKind::Reverb => icons::WAVES,
        EffectKind::Delay => icons::TIMER,
        EffectKind::Chorus => icons::WAVE_SINE,
        EffectKind::Compressor | EffectKind::BusCompressor => icons::GAUGE,
        EffectKind::Saturation => icons::FIRE_SIMPLE,
        EffectKind::Distortion => icons::LIGHTNING,
        EffectKind::Overdrive => icons::FIRE,
        EffectKind::Fuzz => icons::WAVE_SQUARE,
        EffectKind::SuperThin => icons::FUNNEL,
        EffectKind::Limiter => icons::SHIELD_CHECK,
        EffectKind::Gain => icons::FADERS,
        EffectKind::StereoWidth => icons::ARROWS_OUT_LINE_HORIZONTAL,
        EffectKind::GuitarFocus => icons::GUITAR,
        EffectKind::Forge | EffectKind::GuitarAmpCab => icons::SPEAKER_HIFI,
        EffectKind::GuitarDenoise => icons::SPARKLE,
        EffectKind::PitchShift => icons::ARROWS_DOWN_UP,
        EffectKind::Vst3 => icons::PLUG,
    }
}

pub fn consume_ctrl_wheel(ui: &egui::Ui, viewport: egui::Rect) -> Option<(egui::Pos2, f32)> {
    let pointer = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()))?;
    if !viewport.contains(pointer) {
        return None;
    }
    let factor = ui.ctx().input_mut(|input| {
        let mut scroll = 0.0_f32;
        if input.modifiers.ctrl || input.modifiers.command {
            let mut kept = Vec::with_capacity(input.events.len());
            for ev in input.events.drain(..) {
                match ev {
                    egui::Event::MouseWheel { unit, delta, .. } => {
                        let raw = if delta.y.abs() >= delta.x.abs() {
                            delta.y
                        } else {
                            delta.x
                        };
                        let scaled = match unit {
                            egui::MouseWheelUnit::Point => raw / 28.0,
                            egui::MouseWheelUnit::Line => raw,
                            egui::MouseWheelUnit::Page => raw * 3.0,
                        };
                        scroll += scaled;
                    }
                    egui::Event::Zoom(z) => {
                        if (z - 1.0).abs() > 1e-3 {
                            scroll += (z - 1.0) * 8.0;
                        }
                    }
                    other => kept.push(other),
                }
            }
            input.events = kept;
            if scroll.abs() > 1e-4 {
                input.raw_scroll_delta = egui::Vec2::ZERO;
                input.smooth_scroll_delta = egui::Vec2::ZERO;
            }
        }
        if scroll.abs() <= 1e-4 {
            None
        } else {
            Some((1.0_f32 + scroll.clamp(-6.0, 6.0) * 0.14).clamp(0.70, 1.42))
        }
    })?;
    Some((pointer, factor))
}

pub fn meter_bar(ui: &mut egui::Ui, peak: f32, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(width, height), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, colors().line);
    let frac = peak.clamp(0.0, 1.0);
    if frac > 0.005 {
        let fill = egui::Rect::from_min_max(
            rect.min,
            egui::Pos2::new(rect.left() + rect.width() * frac, rect.bottom()),
        );
        let color = if peak > 0.92 {
            colors().danger
        } else if peak > 0.72 {
            colors().amber
        } else {
            colors().green
        };
        p.rect_filled(fill, 3.0, color);
    }
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(0.8_f32, colors().line),
        egui::StrokeKind::Inside,
    );
}

#[derive(Clone, Debug)]
pub enum LibraryDragPayload {
    NativeSynth,
    NativeDrums,
    VstInstrument(crate::model::PluginRef),
    NativeEffect(EffectKind),
    VstEffect(UiPlugin),
}

impl LibraryDragPayload {
    pub fn label(&self) -> String {
        match self {
            Self::NativeSynth => "Noctave Synth".to_string(),
            Self::NativeDrums => "Noctave Drums".to_string(),
            Self::VstInstrument(p) => p.name.clone(),
            Self::NativeEffect(k) => k.name().to_string(),
            Self::VstEffect(p) => p.name.clone(),
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self {
            Self::NativeSynth | Self::NativeDrums => "Instrument · Drop onto track",
            Self::VstInstrument(_) => "VST3 Instrument · Drop onto track",
            Self::NativeEffect(_) => "Audio Effect · Drop onto track",
            Self::VstEffect(_) => "VST3 Effect · Drop onto track",
        }
    }

    pub fn icon(&self) -> &'static str {
        use crate::phosphor::regular as icons;
        match self {
            Self::NativeSynth => icons::PIANO_KEYS,
            Self::NativeDrums => icons::METRONOME,
            Self::VstInstrument(_) => icons::PLUG,
            Self::NativeEffect(k) => effect_icon(*k),
            Self::VstEffect(_) => icons::SLIDERS,
        }
    }

    pub fn is_instrument(&self) -> bool {
        matches!(
            self,
            Self::NativeSynth | Self::NativeDrums | Self::VstInstrument(_)
        )
    }
}

const LIBRARY_DRAG_KEY: &str = "library_drag_payload";

pub fn set_library_drag(ctx: &egui::Context, payload: LibraryDragPayload) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(LIBRARY_DRAG_KEY), Some(payload)));
}

pub fn get_library_drag(ctx: &egui::Context) -> Option<LibraryDragPayload> {
    ctx.data(|d| {
        d.get_temp::<Option<LibraryDragPayload>>(egui::Id::new(LIBRARY_DRAG_KEY))
            .flatten()
    })
}

pub fn clear_library_drag(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(LIBRARY_DRAG_KEY),
            None::<LibraryDragPayload>,
        )
    });
}

pub fn apply_library_payload_to_new_track(
    ui_state: &mut DawUi,
    payload: LibraryDragPayload,
    actions: &mut Vec<UiAction>,
) {
    match payload {
        LibraryDragPayload::NativeSynth => {
            actions.push(UiAction::LoadNativeSynth {
                track: None,
                settings: crate::synth::SynthSettings::default(),
            });
            ui_state.show_bottom_dock = true;
            ui_state.bottom_tab = BottomTab::Instrumen;
        }
        LibraryDragPayload::NativeDrums => {
            actions.push(UiAction::LoadNativeDrums {
                track: None,
                settings: Box::new(crate::drums::DrumPreset::NaturalStudio.settings()),
            });
            ui_state.show_bottom_dock = true;
            ui_state.bottom_tab = BottomTab::Instrumen;
        }
        LibraryDragPayload::VstInstrument(plugin) => {
            actions.push(UiAction::AddInstrumentTrack { plugin });
            ui_state.show_bottom_dock = true;
            ui_state.bottom_tab = BottomTab::Instrumen;
        }
        LibraryDragPayload::NativeEffect(kind) => {
            let node = active_mixer_node(ui_state);
            add_native_effect(ui_state, node, kind, actions);
        }
        LibraryDragPayload::VstEffect(plugin) => {
            let node = active_mixer_node(ui_state);
            add_vst_effect(ui_state, node, &plugin, actions);
        }
    }
}

pub fn apply_library_payload_to_track(
    ui_state: &mut DawUi,
    track_id: Uuid,
    payload: LibraryDragPayload,
    actions: &mut Vec<UiAction>,
) {
    ui_state.select_track(track_id);
    let track_kind = ui_state.project.find_track(track_id).map(|t| t.kind);
    let is_midi = track_kind == Some(TrackKind::Midi);
    let is_idea = track_kind == Some(TrackKind::Idea);
    match payload {
        LibraryDragPayload::NativeSynth => {
            if is_midi {
                actions.push(UiAction::LoadNativeSynth {
                    track: Some(track_id),
                    settings: crate::synth::SynthSettings::default(),
                });
            } else {
                ui_state.status_toast =
                    "Instruments can only be dropped onto MIDI tracks. Created a new MIDI track instead."
                        .to_string();
                actions.push(UiAction::LoadNativeSynth {
                    track: None,
                    settings: crate::synth::SynthSettings::default(),
                });
            }
            ui_state.show_bottom_dock = true;
            ui_state.bottom_tab = BottomTab::Instrumen;
        }
        LibraryDragPayload::NativeDrums => {
            if is_midi {
                actions.push(UiAction::LoadNativeDrums {
                    track: Some(track_id),
                    settings: Box::new(crate::drums::DrumPreset::NaturalStudio.settings()),
                });
            } else {
                ui_state.status_toast =
                    "Instruments can only be dropped onto MIDI tracks. Created a new MIDI track instead."
                        .to_string();
                actions.push(UiAction::LoadNativeDrums {
                    track: None,
                    settings: Box::new(crate::drums::DrumPreset::NaturalStudio.settings()),
                });
            }
            ui_state.show_bottom_dock = true;
            ui_state.bottom_tab = BottomTab::Instrumen;
        }
        LibraryDragPayload::VstInstrument(plugin) => {
            if is_midi {
                actions.push(UiAction::LoadPlugin {
                    track: track_id,
                    plugin,
                });
                ui_state.show_bottom_dock = true;
                ui_state.bottom_tab = BottomTab::Instrumen;
            } else if is_idea {
                actions.push(UiAction::AddIdeaPreviewInstrument {
                    idea: track_id,
                    plugin,
                });
                ui_state.show_bottom_dock = true;
                ui_state.bottom_tab = BottomTab::Clip;
            } else {
                ui_state.status_toast =
                    "Instruments can only be dropped onto MIDI or Idea tracks. Created a new MIDI track instead."
                        .to_string();
                actions.push(UiAction::AddInstrumentTrack { plugin });
                ui_state.show_bottom_dock = true;
                ui_state.bottom_tab = BottomTab::Instrumen;
            }
        }
        LibraryDragPayload::NativeEffect(kind) => {
            add_native_effect(ui_state, MixerNode::Track(track_id), kind, actions);
        }
        LibraryDragPayload::VstEffect(plugin) => {
            add_vst_effect(ui_state, MixerNode::Track(track_id), &plugin, actions);
        }
    }
}

fn draw_library_drag_ghost(ctx: &egui::Context, payload: &LibraryDragPayload) {
    draw_drag_card(
        ctx,
        "library_drag_ghost",
        payload.icon(),
        &payload.label(),
        payload.subtitle(),
        payload.is_instrument(),
    );
}

fn draw_drag_card(
    ctx: &egui::Context,
    id: &'static str,
    icon: &str,
    title: &str,
    subtitle: &str,
    is_inst: bool,
) {
    let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let card_w = 216.0_f32;
    let card_h = 42.0_f32;
    let screen = ctx.content_rect();
    let origin = egui::pos2(
        (pos.x + 14.0).min(screen.right() - card_w - 6.0).max(screen.left()),
        (pos.y + 10.0).min(screen.bottom() - card_h - 6.0).max(screen.top()),
    );
    let badge_bg = if is_inst {
        colors().soft
    } else {
        colors().soft
    };
    let badge_fg = if is_inst {
        colors().accent
    } else {
        colors().cyan
    };

    let rect = egui::Rect::from_min_size(origin, egui::vec2(card_w, card_h));
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new(id)));
    p.rect_filled(
        rect.translate(egui::vec2(0.0, 2.0)),
        egui::CornerRadius::same(9),
        Color32::from_rgba_unmultiplied(15, 23, 42, 28),
    );
    p.rect_filled(rect, egui::CornerRadius::same(9), colors().panel);
    p.rect_stroke(
        rect,
        egui::CornerRadius::same(9),
        Stroke::new(1.5_f32, colors().accent),
        egui::StrokeKind::Inside,
    );
    let badge_rect = egui::Rect::from_min_size(
        egui::Pos2::new(rect.left() + 7.0, rect.center().y - 14.0),
        egui::Vec2::splat(28.0),
    );
    crate::widgets::icon_badge(&p, badge_rect, badge_bg, None, icon, badge_fg, 14.0, 7);
    let tx = badge_rect.right() + 8.0;
    let p_clip = p.with_clip_rect(rect.shrink(4.0));
    p_clip.text(
        egui::Pos2::new(tx, rect.top() + 8.0),
        egui::Align2::LEFT_TOP,
        title,
        theme::font_semibold(12.0),
        colors().text,
    );
    p_clip.text(
        egui::Pos2::new(tx, rect.top() + 23.0),
        egui::Align2::LEFT_TOP,
        subtitle,
        theme::font_regular(10.0),
        colors().accent,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AudioInputSource, Clip, ClipContent, Note};
    use crate::routing::add_bus;
    use crate::tempo::{TempoCurve, TempoPoint};
    use crate::ui::AssistantModal;

    fn run_frame(
        ctx: &egui::Context,
        ui: &mut DawUi,
        audio: &AudioView,
        key: Option<(egui::Modifiers, egui::Key)>,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let (modifiers, events) = match key {
            Some((mods, k)) => (
                mods,
                vec![egui::Event::Key {
                    key: k,
                    physical_key: Some(k),
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                }],
            ),
            None => (egui::Modifiers::NONE, Vec::new()),
        };
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            focused: true,
            modifiers,
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            actions = show(ui, ctx, audio);
        });
        actions
    }

    #[test]
    fn sky_ui_renders_arrange_ideas_and_mixing_without_panic() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();
        for tab in [WorkspaceTab::Arrange, WorkspaceTab::Ideas, WorkspaceTab::Mixing] {
            ui.workspace = tab;
            let _ = run_frame(&ctx, &mut ui, &audio, None);
        }
    }

    #[test]
    fn mixer_channel_meter_honesty_policy() {
        let mut ui = DawUi::new();
        let audio_tid = ui.project.add_track(TrackKind::Audio);
        let midi_tid = ui.project.add_track(TrackKind::Midi);
        let idea_tid = ui.project.add_track(TrackKind::Idea);
        let bus_id = add_bus(&mut ui.project, "Verb").expect("add bus");

        let audio = AudioView {
            peak_left: 0.72,
            peak_right: 0.41,
            input_peak: 0.33,
            input_peak_channels: [0.55, 0.25],
            ..Default::default()
        };

        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Master, &ui.project, &audio),
            (0.72, 0.41, true)
        );
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Track(audio_tid), &ui.project, &audio),
            (0.0, 0.0, false)
        );
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Track(midi_tid), &ui.project, &audio),
            (0.0, 0.0, false)
        );
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Bus(bus_id), &ui.project, &audio),
            (0.0, 0.0, false)
        );

        ui.project.find_track_mut(audio_tid).unwrap().armed = true;
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Track(audio_tid), &ui.project, &audio),
            (0.55, 0.55, true)
        );

        ui.project.find_track_mut(audio_tid).unwrap().audio_input = Some(AudioInputSource::Stereo);
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Track(audio_tid), &ui.project, &audio),
            (0.55, 0.25, true)
        );

        ui.project.find_track_mut(idea_tid).unwrap().monitor = true;
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Track(idea_tid), &ui.project, &audio),
            (0.55, 0.55, true)
        );

        let mut live_audio = audio;
        live_audio.channel_peaks.insert(midi_tid, [0.61, 0.38]);
        live_audio.channel_peaks.insert(bus_id, [0.45, 0.42]);
        live_audio.channel_peaks.insert(audio_tid, [0.20, 0.70]);
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Track(midi_tid), &ui.project, &live_audio),
            (0.61, 0.38, true)
        );
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Bus(bus_id), &ui.project, &live_audio),
            (0.45, 0.42, true)
        );
        // Armed stereo track merges playback peak and input monitoring peak cleanly.
        assert_eq!(
            mixing::mixer_channel_meter(MixerNode::Track(audio_tid), &ui.project, &live_audio),
            (0.55, 0.70, true)
        );

        let ctx = egui::Context::default();
        ui.workspace = WorkspaceTab::Arrange;
        let _ = run_frame(&ctx, &mut ui, &live_audio, None);
        ui.workspace = WorkspaceTab::Mixing;
        let _ = run_frame(&ctx, &mut ui, &live_audio, None);
    }

    #[test]
    fn tempo_automation_lane_renders_and_evaluates() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.workspace = WorkspaceTab::Arrange;
        ui.show_tempo_lane = true;
        ui.project
            .tempo_map
            .push(TempoPoint::new(0.0, 120.0, TempoCurve::Linear));
        ui.project
            .tempo_map
            .push(TempoPoint::new(4.0, 160.0, TempoCurve::Linear));

        let mid_bpm = ui.project.tempo_timeline().tempo_at(2.0);
        assert!((mid_bpm - 140.0).abs() < 1e-6, "got {mid_bpm}");

        let _ = run_frame(&ctx, &mut ui, &AudioView::default(), None);
    }

    #[test]
    fn native_clipboard_events_paste_midi_only_on_compatible_tracks() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let midi = ui.project.add_track(TrackKind::Midi);
        let idea = ui.project.add_track(TrackKind::Idea);
        let clip = Clip::midi("phrase", 0.0, 2.0, vec![]);
        let id = clip.id;
        ui.project.find_track_mut(midi).unwrap().clips.push(clip);
        ui.select_clip(id);
        let send = |ui: &mut DawUi, event| {
            let input = egui::RawInput { events: vec![event], ..Default::default() };
            let _ = ctx.run(input, |ctx| handle_shortcuts(ui, ctx, &AudioView::default(), &mut vec![]));
        };
        send(&mut ui, egui::Event::Copy);
        assert!(ui.clip_clipboard.is_some());
        ui.selected_track = Some(idea);
        send(&mut ui, egui::Event::Paste(DAW_CLIPBOARD.into()));
        assert!(ui.project.find_track(idea).unwrap().clips.is_empty());
        assert_eq!(ui.project.find_track(midi).unwrap().clips.len(), 1);
        ui.select_track(midi);
        send(&mut ui, egui::Event::Paste(DAW_CLIPBOARD.into()));
        assert_eq!(ui.project.find_track(midi).unwrap().clips.len(), 2);
        send(&mut ui, egui::Event::Cut);
        assert_eq!(ui.project.find_track(midi).unwrap().clips.len(), 1);
    }

    #[test]
    fn shortcuts_clipboard_and_clip_ops() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let mut audio = AudioView::default();

        // Escape closes modals, clears note selection, and emits Panic
        ui.tuner_open = true;
        ui.chord_map.open = true;
        ui.help_open = true;
        ui.cache_open = true;
        ui.audio_settings_open = true;
        ui.assistant_modal = AssistantModal::AutoMix;
        ui.selected_note_indices.insert(0);
        let actions = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::NONE, egui::Key::Escape)));
        assert!(!ui.tuner_open);
        assert!(!ui.chord_map.open);
        assert!(!ui.help_open);
        assert!(!ui.cache_open);
        assert!(!ui.audio_settings_open);
        assert!(matches!(ui.assistant_modal, AssistantModal::None));
        assert!(ui.selected_note_indices.is_empty());
        assert!(actions.contains(&UiAction::Panic));

        // Home seeks to beat 0 and resets playback start
        let actions = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::NONE, egui::Key::Home)));
        assert!(actions.contains(&UiAction::SetPlaybackStart(0.0)));
        assert!(actions.contains(&UiAction::Seek(0.0)));

        // Octave - / +
        let oct0 = ui.keyboard_octave;
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::NONE, egui::Key::Minus)));
        assert_eq!(ui.keyboard_octave, (oct0 - 1).clamp(1, 7));
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::NONE, egui::Key::Plus)));
        assert_eq!(ui.keyboard_octave, oct0.clamp(1, 7));

        // Setup a dedicated MIDI track + 4-beat clip for Ctrl+D, Ctrl+E, Ctrl+C/V
        let midi_tid = ui.project.add_track(TrackKind::Midi);
        let clip_id = Uuid::new_v4();
        ui.project.find_track_mut(midi_tid).unwrap().clips.push(Clip {
            id: clip_id,
            name: "Test MIDI".into(),
            start_beat: 0.0,
            length_beats: 4.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Midi {
                notes: vec![Note {
                    pitch: 60,
                    start_beat: 0.5,
                    length_beats: 1.0,
                    velocity: 0.8,
                    string_position: None,
                }],
            },
        });
        ui.select_clip(clip_id);

        // Ctrl+D duplicates clip when no notes are selected
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::D)));
        assert_eq!(ui.project.find_track(midi_tid).unwrap().clips.len(), 2);

        // Select original clip and split at beat 2.0 via Ctrl+E
        ui.select_clip(clip_id);
        audio.position_beats = 2.0;
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::E)));
        assert_eq!(ui.project.find_track(midi_tid).unwrap().clips.len(), 3);

        // Ctrl+C then Ctrl+V pastes clip at beat 8.0
        ui.select_clip(clip_id);
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::C)));
        assert!(ui.clip_clipboard.is_some());
        audio.position_beats = 8.0;
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::V)));
        assert_eq!(ui.project.find_track(midi_tid).unwrap().clips.len(), 4);
        assert!(
            ui.project
                .find_track(midi_tid)
                .unwrap()
                .clips
                .iter()
                .any(|c| (c.start_beat - 8.0).abs() < 1e-6)
        );

        // Ctrl+A selects all notes in BottomTab::Clip, Ctrl+C/V copies & pastes note at playhead
        ui.select_clip(clip_id);
        ui.show_bottom_dock = true;
        ui.bottom_tab = BottomTab::Clip;
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::A)));
        assert_eq!(ui.selected_note_indices.len(), 1);
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::C)));
        assert_eq!(ui.note_clipboard.len(), 1);
        audio.position_beats = 1.5;
        let _ = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::V)));
        if let ClipContent::Midi { notes } = &ui.project.find_clip(clip_id).unwrap().content {
            assert_eq!(notes.len(), 2);
            assert!((notes[1].start_beat - 1.5).abs() < 1e-6);
        } else {
            panic!("expected MIDI clip");
        }
    }

    #[test]
    fn trimmed_clip_paste_and_waveform_use_the_visible_source_window() {
        use crate::model::{Clip, ClipContent, Note, TrackKind};
        let mut state = DawUi::new();
        let track = state.project.add_track(TrackKind::Midi);
        let mut clip = Clip::midi("Right half", 4.0, 2.0, vec![]);
        clip.source_offset_beats = 2.0;
        let id = clip.id;
        state.project.find_track_mut(track).unwrap().clips.push(clip);
        state.select_clip(id);
        state.bottom_tab = BottomTab::Clip;
        state.note_clipboard.push(Note { pitch: 72, start_beat: 0.0, length_beats: 0.25, velocity: 0.8, string_position: None });
        paste_clipboard(&mut state, 4.5, &mut vec![]);
        let clip = state.project.find_clip_mut(id).unwrap();
        assert_eq!(clip.effective_notes()[0].start_beat, 0.5);
        assert_eq!(clip.length_beats, 2.0);
        clip.content = ClipContent::Audio { path: "split.wav".into(), source_duration_seconds: 2.0, peaks: vec![0.0, 0.0, 0.8, 0.9] };
        assert_eq!(crate::widgets::clip_waveform_peaks(clip, 120.0, 1.0), [0.8, 0.9]);
        clip.source_offset_beats = 0.0;
        assert_eq!(crate::widgets::clip_waveform_peaks(clip, 120.0, 1.0), [0.0, 0.0]);
    }

    #[test]
    fn prepare_library_search_screenshot_sets_search_state() {
        let mut ui = DawUi::new();
        ui.prepare_library_search_screenshot("BBC");
        assert_eq!(ui.workspace, WorkspaceTab::Arrange);
        assert!(ui.show_library);
        assert_eq!(ui.library_search, "BBC");

        ui.prepare_library_search_screenshot("");
        assert_eq!(ui.library_search, "EQ");
    }

    #[test]
    fn raw_idea_editor_renders_fresh_stale_locked_and_drum_roles() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();

        let midi_tid = ui.project.add_track(TrackKind::Midi);
        ui.idea_audition = Some(midi_tid);

        let idea_tid = ui.project.add_track(TrackKind::Idea);
        ui.project.find_track_mut(idea_tid).unwrap().role = Some("Melody".into());
        let clip_id = Uuid::new_v4();
        let clip = Clip {
            id: clip_id,
            name: "Hummed Hook".into(),
            start_beat: 0.0,
            length_beats: 8.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "take.wav".into(),
                peaks: vec![0.1, 0.5, 0.3, 0.7],
                source_duration_seconds: 4.0,
            },
        };
        ui.project.find_track_mut(idea_tid).unwrap().clips.push(clip.clone());

        let sig = crate::ideas::source_signature(&ui.project, &clip, "Melody");
        let raw_notes = vec![
            Note {
                pitch: 60,
                start_beat: 0.1,
                length_beats: 0.9,
                velocity: 0.75,
                string_position: None,
            },
            Note {
                pitch: 64,
                start_beat: 2.05,
                length_beats: 1.0,
                velocity: 0.85,
                string_position: None,
            },
        ];
        let mut notes = raw_notes.clone();
        notes[0].start_beat = 0.0;

        {
            let idea = ui.project.ensure_raw_idea(clip_id);
            idea.settings.strength = crate::ideas::InterpretationStrength::Pretty;
            idea.settings.pretty.scale = crate::ideas::PrettyScale::Major;
            idea.settings.pretty.key = 2;
            idea.analysis = Some(crate::ideas::IdeaAnalysis {
                signature: sig,
                detector_version: crate::ideas::DETECTOR_VERSION,
                source_length_beats: 8.0,
                role: "Melody".into(),
                raw_notes,
                notes,
                observations: vec![
                    crate::ideas::PitchObservation {
                        frequency_hz: 261.6,
                        confidence: 0.91,
                    },
                    crate::ideas::PitchObservation {
                        frequency_hz: 329.6,
                        confidence: 0.88,
                    },
                ],
                phrases: vec![crate::ideas::PhraseRange {
                    start_beat: 0.0,
                    end_beat: 4.0,
                }],
                confidence: 0.9,
                warnings: Vec::new(),
            });
        }

        ui.workspace = WorkspaceTab::Ideas;
        ui.select_clip(clip_id);
        ui.show_bottom_dock = true;
        ui.bottom_tab = BottomTab::Clip;

        // Fresh editable Pretty Major frame with phrase + note table + raw evidence
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        // Toggle whole-take lock and ensure locked view renders cleanly
        ui.project.ensure_raw_idea(clip_id).settings.locked = true;
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        // Switch role to non-pitched Drums -> stale signature + Open Rhythm Tab hint
        ui.project.ensure_raw_idea(clip_id).settings.locked = false;
        ui.project.find_track_mut(idea_tid).unwrap().role = Some("Drums / beatbox".into());
        let _ = run_frame(&ctx, &mut ui, &audio, None);
    }

    #[test]
    fn detect_tempo_opens_from_the_clip_editor_and_auditions_the_edited_grid() {
        use crate::tempo_detection::{TempoAnalysis, TempoCandidate, TempoGrid, TempoSource};
        use crate::ui::{TempoDetectDialog, TempoDetectPhase};

        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.show_library = false;
        ui.show_inspector = false;
        let audio = AudioView::default();
        let track = ui.project.add_track(TrackKind::Audio);
        let clip = Uuid::new_v4();
        ui.project.find_track_mut(track).unwrap().clips.push(Clip {
            id: clip,
            name: "Guitar phrase".into(),
            start_beat: 0.0,
            length_beats: 8.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "guitar.wav".into(),
                peaks: vec![0.2, 0.5, 0.3],
                source_duration_seconds: 4.0,
            },
        });
        ui.select_clip(clip);
        ui.show_bottom_dock = true;
        ui.bottom_tab = BottomTab::Clip;
        run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let detector = find_rendered_text(&frame, "Detect Tempo…").0.expect("clip editor entry");
        assert!(click_at(&ctx, &mut ui, &audio, detector).contains(&UiAction::DetectTempo { clip }));
        ui.tempo_detect_dialog = Some(TempoDetectDialog {
            source: TempoSource::from_clip(&ui.project, clip).unwrap(),
            grid: TempoGrid { bpm: 160.0, downbeat_seconds: 0.21, bar: None, set_project_tempo: true },
            phase: TempoDetectPhase::Ready,
            analysis: Some(TempoAnalysis {
                candidates: vec![TempoCandidate { bpm: 160.0, downbeat_seconds: 0.21 }],
                weak_pulse: false,
                first_attack_seconds: 0.0,
                seconds: 4.0,
                peaks: vec![0.2, 0.5, 0.3],
            }),
            message: String::new(),
            tempo_map: Vec::new(),
        });
        run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let half = find_rendered_text(&frame, "Half-time").0.expect("half-time control");
        click_at(&ctx, &mut ui, &audio, half);
        assert_eq!(ui.tempo_detect_dialog.as_ref().unwrap().grid.bpm, 80.0);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let preview = find_rendered_text(&frame, "Preview with Click").0.expect("preview action");
        assert!(click_at(&ctx, &mut ui, &audio, preview).contains(&UiAction::PreviewDetectedTempo));
    }

    #[test]
    fn generator_fields_fit_a_narrow_dock_with_both_sidebars_open() {
        fn readable(shape: &egui::epaint::Shape, clip: egui::Rect, label: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(text) => {
                    text.galley.text() == label
                        && text.galley.rows.len() == 1
                        && !text.galley.elided
                        && clip.expand(1.0).contains_rect(text.visual_bounding_rect())
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().any(|shape| readable(shape, clip, label))
                }
                _ => false,
            }
        }

        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();
        ui.workspace = WorkspaceTab::Arrange;
        ui.show_bottom_dock = true;
        ui.project.rhythm_settings.mode = crate::rhythm::RhythmMode::StyleTransform;
        ui.project.rhythm_settings.profile = crate::rhythm::RhythmProfile::Breakcore;
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::new("workspace_bottom_dock_h"), 340.0_f32);
        });
        let frame = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1024.0, 640.0),
            )),
            focused: true,
            ..Default::default()
        };
        for (tab, labels) in [
            (BottomTab::Harmony, ["Harmony mode", "Auto Modal", "Arrangement range", "Genre"]),
            (BottomTab::Bass, ["Write MIDI to", "Melody reference", "Note density", "Syncopation"]),
            (BottomTab::Rhythm, ["Idea audio source", "Beat grid", "Humanize", "Chaos"]),
        ] {
            ui.bottom_tab = tab;
            let _ = ctx.run(frame(), |ctx| { ui.show(ctx, &audio); });
            let output = ctx.run(frame(), |ctx| { ui.show(ctx, &audio); });
            for label in labels {
                assert!(
                    output.shapes.iter().any(|item| readable(&item.shape, item.clip_rect, label)),
                    "{label:?} should be fully visible on one line in {tab:?}"
                );
            }
        }
    }

    #[test]
    fn harmony_bass_and_rhythm_tabs_render_all_controls_and_previews() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();

        // Setup Idea track + pitched humming clip for Bass ref + Harmony source
        let idea_tid = ui.project.add_track(TrackKind::Idea);
        ui.project.find_track_mut(idea_tid).unwrap().role = Some("Vocal / humming".into());
        let idea_cid = Uuid::new_v4();
        let idea_clip = Clip {
            id: idea_cid,
            name: "Hum Ref".into(),
            start_beat: 0.0,
            length_beats: 8.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "hum.wav".into(),
                peaks: vec![0.2, 0.6, 0.3],
                source_duration_seconds: 4.0,
            },
        };
        ui.project.find_track_mut(idea_tid).unwrap().clips.push(idea_clip.clone());
        let hum_sig = crate::ideas::source_signature(&ui.project, &idea_clip, "Vocal / humming");
        let hum_notes = vec![
            Note {
                pitch: 48,
                start_beat: 0.0,
                length_beats: 2.0,
                velocity: 0.8,
                string_position: None,
            },
            Note {
                pitch: 55,
                start_beat: 2.0,
                length_beats: 2.0,
                velocity: 0.85,
                string_position: None,
            },
        ];
        {
            let raw = ui.project.ensure_raw_idea(idea_cid);
            raw.analysis = Some(crate::ideas::IdeaAnalysis {
                signature: hum_sig,
                detector_version: crate::ideas::DETECTOR_VERSION,
                source_length_beats: 8.0,
                role: "Vocal / humming".into(),
                raw_notes: hum_notes.clone(),
                notes: hum_notes,
                observations: vec![
                    crate::ideas::PitchObservation {
                        frequency_hz: 130.81,
                        confidence: 0.9,
                    },
                    crate::ideas::PitchObservation {
                        frequency_hz: 196.0,
                        confidence: 0.88,
                    },
                ],
                phrases: vec![crate::ideas::PhraseRange {
                    start_beat: 0.0,
                    end_beat: 4.0,
                }],
                confidence: 0.9,
                warnings: Vec::new(),
            });
        }

        // 1. Harmony tab with manual key, creativity, bars_per_chord, include_parts & generated preview
        ui.workspace = WorkspaceTab::Arrange;
        ui.show_bottom_dock = true;
        ui.bottom_tab = BottomTab::Harmony;
        ui.project.harmony_generation.auto_key = false;
        ui.project.harmony_generation.root = 9;
        ui.project.harmony_generation.tonal_mode = crate::harmony::TonalMode::Minor;
        ui.project.harmony_generation.creativity = 0.7;
        ui.project.harmony_generation.bars_per_chord = 2;
        ui.project.harmony_generation.include_parts = true;
        ui.project.harmony_generation.source_ids = vec![idea_cid];
        let harm_preview = crate::harmony::generate(&ui.project, &ui.project.harmony_generation)
            .expect("generate harmony");
        ui.harmony_preview_state = Some(harm_preview.clone());
        let _ = run_frame(&ctx, &mut ui, &audio, None);
        let (with_chords, _) =
            crate::harmony::apply_candidate(&ui.project, &harm_preview, 0, None)
                .expect("apply harmony");
        ui.project = with_chords;

        // 2. Bass tab with Humming Reference contour preview, register, color, fill & generated preview
        ui.bottom_tab = BottomTab::Bass;
        ui.project.bass_generation.reference_source = Some(idea_cid);
        ui.project.bass_generation.reference_strength = 0.8;
        ui.project.bass_generation.color = 0.65;
        ui.project.bass_generation.fill = 0.55;
        assert!(crate::bass::reference_preview(&ui.project, &ui.project.bass_generation).is_ok());
        ui.bass_preview_state = Some(
            crate::bass::generate(&ui.project, &ui.project.bass_generation).expect("generate bass"),
        );
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        // 3. Rhythm tab with RhythmAnalysis hits, rapid burst, lane lock & Breakcore chaos
        let drum_tid = ui.project.add_track(TrackKind::Idea);
        ui.project.find_track_mut(drum_tid).unwrap().role = Some("Drums".into());
        let drum_cid = Uuid::new_v4();
        let drum_clip = Clip {
            id: drum_cid,
            name: "Beatbox".into(),
            start_beat: 0.0,
            length_beats: 4.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "drums.wav".into(),
                peaks: vec![0.4, 0.8, 0.2, 0.6],
                source_duration_seconds: 2.0,
            },
        };
        ui.project.find_track_mut(drum_tid).unwrap().clips.push(drum_clip.clone());
        let r_sig = crate::rhythm::source_signature(&ui.project, &drum_clip);
        let c_sig = ui.project.drum_calibration.signature();
        let feat = crate::rhythm::DrumFeature {
            low_energy: 0.8,
            mid_energy: 0.3,
            high_energy: 0.1,
            centroid: 0.2,
            zero_crossing: 0.1,
            attack: 0.2,
            decay: 0.3,
            transient: 0.9,
        };
        ui.project.ensure_raw_idea(drum_cid).rhythm = Some(crate::rhythm::RhythmAnalysis {
            signature: r_sig,
            calibration_signature: c_sig,
            audio_fingerprint: "test-fp".into(),
            detector_version: crate::rhythm::DETECTOR_VERSION,
            source_length_beats: 4.0,
            raw_hits: vec![
                crate::rhythm::DrumHit {
                    index: 0,
                    start_beat: 0.0,
                    seconds: 0.0,
                    velocity: 0.9,
                    class: crate::rhythm::DrumClass::Kick,
                    feature: feat.clone(),
                    similarity: 0.9,
                    ambiguity: 0.05,
                },
                crate::rhythm::DrumHit {
                    index: 1,
                    start_beat: 0.25,
                    seconds: 0.125,
                    velocity: 0.85,
                    class: crate::rhythm::DrumClass::Kick,
                    feature: feat,
                    similarity: 0.88,
                    ambiguity: 0.1,
                },
            ],
            raw_bursts: vec![crate::rhythm::RapidBurst {
                index: 0,
                start_beat: 0.0,
                end_beat: 0.35,
                hit_indices: vec![0, 1],
                raw_count: 2,
            }],
            corrections: Vec::new(),
            burst_corrections: Vec::new(),
            locks: vec![crate::rhythm::RhythmLock {
                class: Some(crate::rhythm::DrumClass::Kick),
                start_beat: 0.0,
                end_beat: 4.0,
            }],
            warnings: Vec::new(),
        });
        ui.bottom_tab = BottomTab::Rhythm;
        ui.project.rhythm_settings.source = Some(drum_cid);
        ui.project.rhythm_settings.mode = crate::rhythm::RhythmMode::StyleTransform;
        ui.project.rhythm_settings.profile = crate::rhythm::RhythmProfile::Breakcore;
        ui.project.rhythm_settings.chaos = 0.65;
        ui.project.rhythm_settings.swing = 0.25;
        ui.project.rhythm_settings.humanize = 0.15;
        ui.project.rhythm_settings.strength = 0.7;
        ui.rhythm_preview_state = Some(
            crate::rhythm::generate(&ui.project, &ui.project.rhythm_settings)
                .expect("generate rhythm"),
        );
        let _ = run_frame(&ctx, &mut ui, &audio, None);
    }

    #[test]
    fn assistant_modal_and_inspector_locks_expose_all_controls() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();

        let track_a = ui.project.add_track(TrackKind::Midi);
        let track_b = ui.project.add_track(TrackKind::Audio);
        ui.project.master_mix_locks.eq = true;
        ui.project.find_track_mut(track_a).unwrap().mix_locks.gain = true;

        ui.show_inspector = true;
        ui.selected_track = Some(track_a);
        ui.selected_mixer_node = Some(crate::routing::MixerNode::Track(track_a));
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        ui.selected_mixer_node = Some(crate::routing::MixerNode::Master);
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        let sample_metrics = crate::mix_assistant::MixMetrics {
            peak_db: Some(-3.2),
            rms_db: Some(-16.4),
            loudness_lufs: Some(-14.2),
            crest_db: Some(11.0),
            correlation: Some(0.78),
            stereo_width: 0.34,
            bands: [0.125; 8],
            active_rms_db: Some(-15.0),
        };

        ui.assistant_modal = crate::ui::AssistantModal::Mix;
        ui.mix_report_state = Some(crate::mix_assistant::MixReport {
            signature: "sig".into(),
            settings: ui.project.mix_settings.clone(),
            sample_rate: 48_000,
            tracks: vec![crate::mix_assistant::TrackAnalysis {
                track: track_a,
                name: "Lead Synth".into(),
                metrics: sample_metrics.clone(),
            }],
            master: sample_metrics.clone(),
            masking: vec![crate::mix_assistant::MaskingPair {
                left: track_a,
                right: track_b,
                band: 2,
                windows: 12,
                overlap: 0.42,
            }],
            suggestions: vec![
                crate::mix_assistant::MixSuggestion {
                    id: 0,
                    track: Some(track_a),
                    title: "Trim Lead gain by -2.0 dB".into(),
                    reason: "Active level sits above target mix headroom".into(),
                    change: crate::mix_assistant::MixChange::Gain { delta_db: -2.0 },
                },
                crate::mix_assistant::MixSuggestion {
                    id: 1,
                    track: Some(track_b),
                    title: "Carve 280 Hz -2.5 dB".into(),
                    reason: "Masks Lead Synth in 200-500 Hz".into(),
                    change: crate::mix_assistant::MixChange::Eq {
                        frequency_hz: 280.0,
                        gain_db: -2.5,
                        q: 1.4,
                    },
                },
            ],
            notes: vec!["48 kHz integrated BS.1770-5 measurement".into()],
        });
        ui.mix_selected_ids.insert(1);
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        ui.assistant_modal = crate::ui::AssistantModal::AutoMix;
        let baseline_report = ui.mix_report_state.as_ref().unwrap().clone();
        let sec_id = Uuid::new_v4();
        ui.project.sections.push(crate::model::SongSection {
            id: sec_id,
            name: "Chorus".into(),
            start_beat: 0.0,
            length_beats: 8.0,
            locked: false,
            design: Default::default(),
        });
        ui.project.auto_mix_settings.section = Some(sec_id);
        let score = crate::auto_mix::MixScore {
            total: 84.5,
            headroom: 88.0,
            masking: 78.0,
            dynamics: 85.0,
            phase: 92.0,
            intent: 80.0,
        };
        ui.auto_mix_preview_state = Some(crate::auto_mix::AutoMixPreview {
            signature: "auto_sig".into(),
            settings: ui.project.auto_mix_settings.clone(),
            baseline: baseline_report.clone(),
            candidates: vec![crate::auto_mix::AutoMixCandidate {
                style: crate::auto_mix::AutoMixStyle::Punchy,
                changes: baseline_report.suggestions.clone(),
                score,
                report: baseline_report,
                sections: vec![crate::auto_mix::SectionMixScore {
                    section: sec_id,
                    name: "Chorus".into(),
                    energy: 0.72,
                    score,
                }],
                reasons: vec!["Adds punch while preserving locked Mix channels".into()],
            }],
        });
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        ui.assistant_modal = crate::ui::AssistantModal::Master;
        ui.project.master_settings.saturation = true;
        ui.project.master_settings.stereo_control = true;
        ui.project.master_settings.locks.limiter = true;
        let master_report = crate::master_assistant::MasterReport {
            metrics: sample_metrics,
            estimated_true_peak_db: Some(-1.05),
            sample_rate: 48_000,
            suggestions: vec![crate::master_assistant::MasterSuggestion {
                id: 0,
                title: "Safety True-Peak Limiter".into(),
                reason: "Holds output under -1.0 dBTP".into(),
                change: crate::master_assistant::MasterChange::AppendEffect {
                    settings: crate::effects::EffectSettings::Limiter {
                        ceiling_db: -1.0,
                        release_ms: 80.0,
                        true_peak: true,
                    },
                },
            }],
            notes: vec!["4-phase Annex 2 FIR true-peak estimate at 48 kHz".into()],
        };
        ui.master_preview_state = Some(crate::master_assistant::MasterPreview {
            signature: "m_sig".into(),
            project_signature: "p_sig".into(),
            settings: ui.project.master_settings.clone(),
            baseline: master_report.clone(),
            candidates: vec![crate::master_assistant::MasterCandidate {
                target: crate::master_assistant::MasterTarget::Balanced,
                changes: master_report.suggestions.clone(),
                report: master_report,
                score: 91.0,
                reasons: vec!["Hits -14 LUFS balanced loudness without overshoot".into()],
            }],
        });
        ui.master_selected_candidate = 0;
        let _ = run_frame(&ctx, &mut ui, &audio, None);
    }

    #[test]
    fn arrange_and_mixing_render_parameter_automation_lanes_and_badges() {
        let mut ui = DawUi::new();
        let tid = ui.project.add_track(crate::model::TrackKind::Midi);
        let sec = crate::model::SongSection::new("Verse", 0.0, 8.0);
        let sec_id = sec.id;
        ui.project.sections.push(sec);
        let mut vol_lane = crate::automation::AutomationLane::new(
            crate::automation::AutomationTarget::Volume,
        );
        vol_lane.insert_or_update_point(
            0.0,
            0.5,
            crate::automation::AutomationCurve::Linear,
            Some(sec_id),
        );
        vol_lane.insert_or_update_point(
            4.0,
            1.4,
            crate::automation::AutomationCurve::Step,
            Some(sec_id),
        );
        ui.project.find_track_mut(tid).unwrap().automation.push(vol_lane);

        let ctx = egui::Context::default();
        let mut audio = AudioView {
            position_beats: 2.0,
            ..AudioView::default()
        };

        ui.workspace = WorkspaceTab::Arrange;
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        ui.workspace = WorkspaceTab::Mixing;
        let _ = run_frame(&ctx, &mut ui, &audio, None);

        audio.position_beats = 6.0;
        ui.workspace = WorkspaceTab::Arrange;
        let _ = run_frame(&ctx, &mut ui, &audio, None);
        ui.project.validate().unwrap();
    }

    fn run_frame_events(
        ctx: &egui::Context,
        ui: &mut DawUi,
        audio: &AudioView,
        events: Vec<egui::Event>,
    ) -> (Vec<UiAction>, egui::FullOutput) {
        let mut actions = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            focused: true,
            events,
            ..Default::default()
        };
        let output = ctx.run(raw, |ctx| {
            actions = show(ui, ctx, audio);
        });
        (actions, output)
    }

    fn walk_shapes_text(
        shapes: &[egui::epaint::Shape],
        needle: &str,
        all_texts: &mut Vec<String>,
    ) -> Option<egui::Pos2> {
        for shape in shapes {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    let s = t.galley.text().to_string();
                    let found = s.contains(needle);
                    let center = t.pos + t.galley.size() * 0.5;
                    all_texts.push(s);
                    if found {
                        return Some(center);
                    }
                }
                egui::epaint::Shape::Vec(inner) => {
                    if let Some(pos) = walk_shapes_text(inner, needle, all_texts) {
                        return Some(pos);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn find_rendered_text(output: &egui::FullOutput, needle: &str) -> (Option<egui::Pos2>, Vec<String>) {
        let mut all_texts = Vec::new();
        for clipped in &output.shapes {
            let mut batch = Vec::new();
            let hit = match &clipped.shape {
                egui::epaint::Shape::Text(t) => {
                    let s = t.galley.text().to_string();
                    let found = s.contains(needle);
                    let center = t.pos + t.galley.size() * 0.5;
                    batch.push(s);
                    if found { Some(center) } else { None }
                }
                egui::epaint::Shape::Vec(inner) => walk_shapes_text(inner, needle, &mut batch),
                _ => None,
            };
            all_texts.extend(batch);
            if hit.is_some() {
                return (hit, all_texts);
            }
        }
        (None, all_texts)
    }

    fn find_exact_text_near_y(
        output: &egui::FullOutput,
        exact: &str,
        target_y: f32,
    ) -> Option<egui::Pos2> {
        fn walk(shapes: &[egui::epaint::Shape], exact: &str, target_y: f32) -> Option<egui::Pos2> {
            for shape in shapes.iter().rev() {
                match shape {
                    egui::epaint::Shape::Text(t) => {
                        let center = t.pos + t.galley.size() * 0.5;
                        if t.galley.text() == exact && (center.y - target_y).abs() < 22.0 {
                            return Some(center);
                        }
                    }
                    egui::epaint::Shape::Vec(inner) => {
                        if let Some(pos) = walk(inner, exact, target_y) {
                            return Some(pos);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        for clipped in output.shapes.iter().rev() {
            let hit = match &clipped.shape {
                egui::epaint::Shape::Text(t) => {
                    let center = t.pos + t.galley.size() * 0.5;
                    if t.galley.text() == exact && (center.y - target_y).abs() < 22.0 {
                        Some(center)
                    } else {
                        None
                    }
                }
                egui::epaint::Shape::Vec(inner) => walk(inner, exact, target_y),
                _ => None,
            };
            if hit.is_some() {
                return hit;
            }
        }
        None
    }

    fn click_at(
        ctx: &egui::Context,
        ui: &mut DawUi,
        audio: &AudioView,
        pos: egui::Pos2,
    ) -> Vec<UiAction> {
        click_button_at(ctx, ui, audio, pos, egui::PointerButton::Primary)
    }

    #[test]
    fn studio_theme_is_context_local_and_leaves_project_untouched() {
        let ctx = egui::Context::default();
        let other = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();
        let before = serde_json::to_value(&ui.project).unwrap();
        for (context, light) in [(&ctx, false), (&ctx, true), (&other, false), (&ctx, true)] {
            let _ = context.run(egui::RawInput::default(), |c| {
                let _ = ui.show(c, &audio);
                assert_eq!(theme::is_light(), light);
                assert_eq!(c.style().visuals.dark_mode, !light);
                assert_ne!(colors().accent, colors().on_accent);
            });
            if !light && std::ptr::eq(context, &ctx) { theme::toggle_theme(&ctx); }
        }
        assert_eq!(before, serde_json::to_value(&ui.project).unwrap());
    }

    #[test]
    fn studio_browser_loads_real_factory_preset_only_on_confirmation() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();
        let before = serde_json::to_value(&ui.project).unwrap();
        let _ = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let rail = find_rendered_text(&frame, "Library").0.unwrap();
        assert!(click_at(&ctx, &mut ui, &audio, rail).is_empty());
        assert!(library::expanded(&ctx));
        let _ = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let preset = crate::synth::SynthPreset::ALL[0];
        let (name, character) = preset.name().split_once(" · ").unwrap();
        let row = find_rendered_text(&frame, name).0.unwrap();
        assert!(find_rendered_text(&frame, character).0.is_some());
        assert!(click_at(&ctx, &mut ui, &audio, row).is_empty());
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let load = find_rendered_text(&frame, "Create MIDI track").0.unwrap();
        let actions = click_at(&ctx, &mut ui, &audio, load);
        assert!(matches!(actions.as_slice(), [UiAction::LoadNativeSynth {track:None,settings}] if *settings == preset.settings()));
        assert!(!library::expanded(&ctx));
        library::set_expanded(&ctx, true);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let recent = find_rendered_text(&frame, "Recently used").0.unwrap();
        assert!(click_at(&ctx, &mut ui, &audio, recent).is_empty());
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        assert!(find_rendered_text(&frame, preset.name()).0.is_some());
        assert!(find_rendered_text(&frame, crate::synth::SynthPreset::ALL[1].name()).0.is_none());
        assert_eq!(before, serde_json::to_value(&ui.project).unwrap());
    }

    fn piano_roll_fixture(
        notes: Vec<Note>,
        source_offset: f64,
    ) -> (egui::Context, DawUi, AudioView, Uuid, egui::Pos2) {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.show_library = false;
        ui.show_inspector = false;
        let track = ui.project.add_track(TrackKind::Midi);
        let mut clip = Clip::midi("Piano part", 8.0, 8.0, notes);
        clip.source_offset_beats = source_offset;
        let clip_id = clip.id;
        ui.project.find_track_mut(track).unwrap().clips.push(clip);
        ui.select_clip(clip_id);
        let audio = AudioView {
            position_beats: 8.0,
            playback_start: 8.0,
            ..AudioView::default()
        };
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let grid_origin = piano_roll_grid_origin(&frame);
        (ctx, ui, audio, clip_id, grid_origin)
    }

    fn piano_roll_grid_origin(frame: &egui::FullOutput) -> egui::Pos2 {
        frame.shapes.iter().find_map(|shape| {
            if let egui::Shape::LineSegment { points, stroke } = &shape.shape
                && stroke.color == colors().playhead
                && (stroke.width - 1.5).abs() < 0.01
                && points[1].y - points[0].y > 100.0
            {
                Some(points[0])
            } else {
                None
            }
        }).expect("the piano roll playhead at the left edge of the note grid")
    }

    fn piano_roll_pointer(
        ctx: &egui::Context,
        ui: &mut DawUi,
        audio: &AudioView,
        pos: egui::Pos2,
        pressed: bool,
    ) -> Vec<UiAction> {
        if pressed {
            run_frame_events(ctx, ui, audio, vec![egui::Event::PointerMoved(pos)]);
        }
        run_frame_events(ctx, ui, audio, vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]).0
    }

    #[test]
    fn piano_roll_pointer_needs_double_click_and_pencil_needs_one_click() {
        let (ctx, mut ui, audio, clip_id, grid) = piano_roll_fixture(vec![], 0.0);
        let cell = grid + egui::vec2(ui.piano_pixels_per_beat * 0.62, ui.piano_row_height * 1.5);
        let actions = click_at(&ctx, &mut ui, &audio, cell);
        assert!(!actions.contains(&UiAction::ProjectChanged));
        assert!(ui.project.find_clip(clip_id).unwrap().effective_notes().is_empty());
        let actions = click_at(&ctx, &mut ui, &audio, cell);
        assert!(actions.contains(&UiAction::ProjectChanged));
        let drawn = ui.project.find_clip(clip_id).unwrap().effective_notes();
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].start_beat, 0.5);
        assert_eq!(drawn[0].pitch, ui.piano_high_note - 1);

        ui.piano_tool = crate::ui::PianoTool::Pencil;
        let pencil_cell = cell + egui::vec2(ui.piano_pixels_per_beat, 0.0);
        assert!(click_at(&ctx, &mut ui, &audio, pencil_cell).contains(&UiAction::ProjectChanged));
        assert_eq!(ui.project.find_clip(clip_id).unwrap().effective_notes().len(), 2);
    }

    #[test]
    fn piano_roll_ruler_drag_sets_transport_and_pastes_at_the_new_position() {
        let (ctx, mut ui, mut audio, clip_id, grid) = piano_roll_fixture(vec![], 2.0);
        let ruler = grid - egui::vec2(0.0, 10.0);
        let first = ruler + egui::vec2(ui.piano_pixels_per_beat * 1.25, 0.0);
        let last = ruler + egui::vec2(ui.piano_pixels_per_beat * 3.02, 0.0);
        let click = click_at(&ctx, &mut ui, &audio, first);
        assert!(click.contains(&UiAction::SetPlaybackStart(9.25)));
        audio.position_beats = 9.25;
        audio.playback_start = 9.25;
        piano_roll_pointer(&ctx, &mut ui, &audio, first, true);
        let (actions, _) = run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::PointerMoved(last)]);
        assert!(actions.contains(&UiAction::SetPlaybackStart(11.0)));
        assert!(!actions.contains(&UiAction::ProjectChanged));
        audio.position_beats = 11.0;
        audio.playback_start = 11.0;
        piano_roll_pointer(&ctx, &mut ui, &audio, last, false);

        ui.note_clipboard = vec![
            Note { pitch: 60, start_beat: 1.75, length_beats: 0.5, velocity: 0.8, string_position: None },
            Note { pitch: 64, start_beat: 2.5, length_beats: 0.5, velocity: 0.5, string_position: None },
        ];
        run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::CTRL, egui::Key::V)));
        let notes = ui.project.find_clip(clip_id).unwrap().effective_notes();
        assert_eq!(notes.len(), 2);
        assert_eq!((notes[0].start_beat, notes[1].start_beat), (3.0, 3.75));
    }

    #[test]
    fn dragging_a_piano_roll_note_auditions_each_new_pitch_once() {
        let note = Note {
            pitch: 80,
            start_beat: 0.5,
            length_beats: 1.0,
            velocity: 0.72,
            string_position: None,
        };
        let (ctx, mut ui, audio, clip_id, grid) = piano_roll_fixture(vec![note], 0.0);
        let row_h = ui.piano_row_height;
        let start = grid + egui::vec2(ui.piano_pixels_per_beat, row_h * 4.5);
        let end = start - egui::vec2(0.0, row_h * 2.0);
        piano_roll_pointer(&ctx, &mut ui, &audio, start, true);
        let mut auditions = Vec::new();
        for pos in [start - egui::vec2(0.0, row_h), end, end + egui::vec2(4.0, 0.0)] {
            let (actions, _) = run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::PointerMoved(pos)]);
            auditions.extend(actions.into_iter().filter_map(|action| {
                if let UiAction::AuditionNote { track, note, velocity } = action {
                    Some((track, note, velocity))
                } else {
                    None
                }
            }));
        }
        piano_roll_pointer(&ctx, &mut ui, &audio, end, false);
        let track = ui.selected_track.unwrap();
        assert_eq!(auditions, [(track, 81, 0.72), (track, 82, 0.72)]);
        let notes = ui.project.find_clip(clip_id).unwrap().effective_notes();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].pitch, 82);
    }

    #[test]
    fn piano_roll_bottom_key_stays_clickable_with_horizontal_scrolling() {
        for dock_height in [285.0_f32, 175.0] {
            let (ctx, mut ui, audio, clip_id, _) = piano_roll_fixture(vec![], 0.0);
            ui.project.find_clip_mut(clip_id).unwrap().length_beats = 64.0;
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("workspace_bottom_dock_h"), dock_height));
            let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
            let scroll_point = piano_roll_grid_origin(&frame) + egui::vec2(80.0, 12.0);
            let (_, mut last) = run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::PointerMoved(scroll_point)]);
            for _ in 0..8 {
                (_, last) = run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -1200.0),
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            let low_key = crate::ui::note_name(ui.piano_low_note);
            let row_h = ui.piano_row_height;
            let last_key_pos = last.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(key_label) = &shape.shape
                    && key_label.galley.text() == low_key
                {
                    let center = key_label.pos + key_label.galley.size() * 0.5;
                    let point = center + egui::vec2(12.0, row_h * 0.5 - 2.0);
                    shape.clip_rect.contains(point).then_some(point)
                } else {
                    None
                }
            }).expect("the bottom edge of the lowest key is visible");
            for _ in 0..8 {
                run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::PointerMoved(last_key_pos)]);
            }
            let actions = click_at(&ctx, &mut ui, &audio, last_key_pos);
            assert!(actions.contains(&UiAction::AuditionNote {
                track: ui.selected_track.unwrap(),
                note: ui.piano_low_note,
                velocity: ui.default_note_velocity,
            }), "dock height {dock_height}");
        }
    }

    #[test]
    fn midi_clip_editor_splitter_reaches_the_top_of_the_workspace() {
        let (ctx, mut ui, audio, _, _) = piano_roll_fixture(vec![], 0.0);
        let grip_center = |frame: &egui::FullOutput| {
            frame.shapes.iter().find_map(|shape| {
                if let egui::Shape::Rect(rect) = &shape.shape
                    && (rect.rect.width() == 44.0 || rect.rect.width() == 64.0)
                    && rect.rect.height() == 3.0
                    && rect.corner_radius == egui::CornerRadius::same(2)
                    && [colors().edge, colors().muted, colors().accent].contains(&rect.fill)
                {
                    Some(rect.rect.center())
                } else {
                    None
                }
            }).expect("the workspace divider grip")
        };
        let (_, start_frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let grip = grip_center(&start_frame);
        piano_roll_pointer(&ctx, &mut ui, &audio, grip, true);
        let near_top = egui::pos2(grip.x, 18.0);
        let (_, expanded_frame) = run_frame_events(
            &ctx, &mut ui, &audio, vec![egui::Event::PointerMoved(near_top)],
        );
        let expanded_grip = grip_center(&expanded_frame);
        assert!(expanded_grip.y < 110.0, "{expanded_grip:?}");
        assert!(grip.y - expanded_grip.y > 350.0);
        piano_roll_pointer(&ctx, &mut ui, &audio, near_top, false);

        click_at(&ctx, &mut ui, &audio, expanded_grip);
        click_at(&ctx, &mut ui, &audio, expanded_grip);
        let (_, restored_frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        assert!((grip_center(&restored_frame).y - grip.y).abs() < 1.0);
    }

    fn click_button_at(
        ctx: &egui::Context,
        ui: &mut DawUi,
        audio: &AudioView,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) -> Vec<UiAction> {
        let _ = run_frame_events(ctx, ui, audio, vec![egui::Event::PointerMoved(pos)]);
        let (actions, _) = run_frame_events(
            ctx,
            ui,
            audio,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        actions
    }

    fn open_context_menu(
        ctx: &egui::Context,
        ui: &mut DawUi,
        audio: &AudioView,
        pos: egui::Pos2,
    ) -> egui::FullOutput {
        let actions = click_button_at(ctx, ui, audio, pos, egui::PointerButton::Secondary);
        assert!(!actions.contains(&UiAction::ProjectChanged));
        run_frame_events(ctx, ui, audio, vec![]).1
    }

    #[test]
    fn playback_follows_at_the_middle_of_the_timeline() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.show_bottom_dock = false;
        let mut audio = AudioView { playing: true, ..AudioView::default() };
        let mut playhead = |beat| {
            audio.position_beats = beat;
            let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
            frame.shapes.iter().find_map(|shape| {
                if let egui::Shape::LineSegment { points, stroke } = &shape.shape
                    && stroke.color == colors().playhead
                    && (points[1].y - points[0].y) > 200.0
                {
                    Some((points[0].x, shape.clip_rect.center().x))
                } else {
                    None
                }
            }).expect("playhead runs through the ruler and track viewport")
        };
        let (first, _) = playhead(1.0);
        let (second, center) = playhead(3.0);
        assert!(first < second && second < center);
        for beat in [60.0, 98.0] {
            let (line, center) = playhead(beat);
            assert!((line - center).abs() < 0.1);
        }
    }

    #[test]
    fn arrangement_scroll_shows_the_waveform_for_the_visible_beats() {
        use crate::model::{Clip, ClipContent};
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.show_bottom_dock = false;
        ui.project.bpm = 120.0;
        let track = ui.project.add_track(TrackKind::Audio);
        let mut clip = Clip::midi("Quiet first half", 0.0, 160.0, vec![]);
        clip.content = ClipContent::Audio {
            path: "fixture.wav".into(),
            peaks: [vec![0.0; 80], vec![0.95; 80]].concat(),
            source_duration_seconds: 80.0,
        };
        ui.project.find_track_mut(track).unwrap().clips.push(clip);
        let audio = AudioView::default();
        let peak_height = |ui: &mut DawUi, scroll| {
            ui.timeline_scroll_beats = scroll;
            let (_, frame) = run_frame_events(&ctx, ui, &audio, vec![]);
            frame.shapes.iter().filter_map(|shape| {
                if let egui::Shape::LineSegment { points, stroke } = &shape.shape
                    && stroke.color == colors().cyan
                    && stroke.width == 1.4
                {
                    Some((points[1].y - points[0].y).abs())
                } else {
                    None
                }
            }).reduce(f32::max).expect("visible waveform columns")
        };
        assert!(peak_height(&mut ui, 0.0) < 4.0);
        assert!(peak_height(&mut ui, 100.0) > 15.0);
    }

    #[test]
    fn opening_an_audio_clip_editor_preserves_long_clip_timing() {
        use crate::model::{Clip, ClipContent};

        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.project.set_bpm(193.0).unwrap();
        let track = ui.project.add_track(TrackKind::Audio);

        let start = 640.0;
        let offset = 600.0;
        let duration = 228.995;
        let length = ui.project.advance_beats(start, duration) - start;
        let mut clip = Clip::midi("Long audio", start, length, vec![]);
        clip.source_offset_beats = offset;
        clip.content = ClipContent::Audio {
            path: "long.wav".into(),
            peaks: vec![0.6; 512],
            source_duration_seconds: 500.0,
        };
        let clip_id = clip.id;
        ui.project.find_track_mut(track).unwrap().clips.push(clip);
        ui.select_clip(clip_id);

        let (actions, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        assert!(find_rendered_text(&frame, "Duration 229.00s").0.is_some());
        assert!(!actions.contains(&UiAction::ProjectChanged));
        let clip = ui.project.find_clip(clip_id).unwrap();
        assert_eq!((clip.start_beat, clip.length_beats, clip.source_offset_beats), (start, length, offset));
    }

    #[test]
    fn double_click_in_empty_ideas_creates_one_idea_track_in_place() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.workspace = WorkspaceTab::Ideas;
        ui.show_bottom_dock = false;
        ui.project.add_track(TrackKind::Midi);
        let audio = AudioView::default();
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let hint = find_rendered_text(&frame, "Double-click to add an Idea track").0.unwrap();
        let empty = hint + egui::vec2(0.0, 95.0);
        assert!(!click_at(&ctx, &mut ui, &audio, empty).contains(&UiAction::ProjectChanged));
        assert!(click_at(&ctx, &mut ui, &audio, empty).contains(&UiAction::ProjectChanged));
        assert_eq!(ui.workspace, WorkspaceTab::Ideas);
        assert_eq!(ui.project.tracks.len(), 2);
        let idea = ui.project.tracks.last().unwrap();
        assert_eq!(idea.kind, TrackKind::Idea);
        assert!(idea.clips.is_empty());
        assert_eq!(ui.selected_track, Some(idea.id));

        click_at(&ctx, &mut ui, &audio, hint);
        click_at(&ctx, &mut ui, &audio, hint);
        assert_eq!(ui.project.tracks.len(), 2);
        assert_eq!(ui.workspace, WorkspaceTab::Ideas);
    }

    #[test]
    fn mixer_keeps_stereo_output_visible_in_large_sessions() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.workspace = WorkspaceTab::Mixing;
        ui.show_bottom_dock = false;
        ui.show_inspector = false;
        for _ in 0..20 {
            ui.project.add_track(TrackKind::Midi);
        }
        let (_, frame) = run_frame_events(&ctx, &mut ui, &AudioView::default(), vec![]);
        let output = find_rendered_text(&frame, "Stereo output").0.unwrap();
        assert!(output.x > 1240.0 && output.x < 1440.0);
    }

    #[test]
    fn piano_roll_opens_low_clips_in_view_without_moving_notes() {
        let note = Note { pitch: 42, start_beat: 0.0, length_beats: 1.0, velocity: 0.75, string_position: None };
        let (ctx, mut ui, audio, id, _) = piano_roll_fixture(vec![note], 0.0);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let origin = piano_roll_grid_origin(&frame);
        let pitch = crate::ui::note_name(42);
        assert!(frame.shapes.iter().any(|shape| {
            if let egui::Shape::Text(t) = &shape.shape {
                t.galley.text() == pitch && t.pos.x > origin.x && t.pos.y >= origin.y
                    && shape.clip_rect.contains(t.pos)
            } else { false }
        }));
        assert_eq!(ui.project.find_clip(id).unwrap().effective_notes()[0].pitch, 42);
    }

    #[test]
    fn mixer_faders_align_for_tracks_with_inserts_and_master() {
        use crate::effects::{AudioEffect, EffectKind};
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.workspace = WorkspaceTab::Mixing;
        ui.show_bottom_dock = false;
        let track = ui.project.add_track(TrackKind::Audio);
        ui.project.add_track(TrackKind::Midi);
        ui.project.find_track_mut(track).unwrap().effects = vec![
            AudioEffect::new(EffectKind::Gain),
            AudioEffect::new(EffectKind::Delay),
        ];
        let (_, frame) = run_frame_events(&ctx, &mut ui, &AudioView::default(), vec![]);
        let tick_y: Vec<_> = frame.shapes.iter().filter_map(|s| {
            if let egui::Shape::Text(label) = &s.shape && label.galley.text() == "-24" {
                Some(label.pos.y)
            } else {
                None
            }
        }).collect();
        assert_eq!(tick_y.len(), 3, "audio, MIDI, and Master");
        assert!(tick_y.iter().all(|&y| (y - tick_y[0]).abs() < 0.5));
        assert!(find_rendered_text(&frame, "+ Insert").0.is_none());
        assert_eq!(ui.project.find_track(track).unwrap().effects.len(), 2);
    }

    #[test]
    fn inspector_wraps_freeze_and_signal_path_as_whole_controls() {
        let mut ui = DawUi::new();
        let track = ui.project.add_track(TrackKind::Midi);
        ui.project.find_track_mut(track).unwrap().plugin = Some(crate::model::PluginRef {
            path: "fixture.vst3".into(),
            class_id: "test".into(),
            name: "SSDSampler5".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        ui.select_track(track);
        ui.show_bottom_dock = false;
        for width in [340.0_f32, 182.0] {
            let ctx = egui::Context::default();
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("inspector_panel_width"), width));
            let (_, frame) = run_frame_events(&ctx, &mut ui, &AudioView::default(), vec![]);
            let labels: Vec<_> = frame.shapes.iter().filter_map(|s| {
                if let egui::Shape::Text(label) = &s.shape
                    && label.pos.x >= 1440.0 - width
                {
                    Some((label.galley.text(), label.pos + label.galley.size() * 0.5, label.galley.rows.len()))
                } else {
                    None
                }
            }).collect();
            let (_, monitor, _) = labels.iter().find(|label| label.0 == "I").unwrap();
            let (_, freeze, _) = labels.iter().find(|label| label.0.contains("Freeze")).unwrap();
            let (_, path, _) = labels.iter().find(|label| label.0 == "SIGNAL PATH").unwrap();
            let (_, master, rows) = labels.iter().find(|label| label.0 == "Master" && label.1.y > path.y).unwrap();
            assert_eq!(*rows, 1);
            assert!(master.x < 1440.0);
            if width > 200.0 {
                assert!((freeze.y - monitor.y).abs() < 2.0 && freeze.x > monitor.x);
            } else {
                assert!(freeze.y - monitor.y > 18.0);
            }
        }
    }

    #[test]
    fn arrange_right_click_targets_track_controls_overlapping_clips_and_lane_bar() {
        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.show_library = false;
        ui.show_inspector = false;
        ui.show_bottom_dock = false;
        let tid = ui.project.add_track(TrackKind::Midi);
        let track = ui.project.find_track_mut(tid).unwrap();
        track.name = "Context test track".into();
        for name in ["Lower riff", "Upper riff"] {
            track.clips.push(crate::model::Clip::midi(name, 0.0, 4.0, Vec::new()));
        }
        let other = ui.project.add_track(TrackKind::Midi);
        ui.select_track(other);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let header = find_rendered_text(&frame, "Context test track").0.unwrap();
        let mute = find_exact_text_near_y(&frame, "M", header.y + 18.0).unwrap();
        let clip = find_rendered_text(&frame, "Upper riff").0.unwrap();
        let menu = open_context_menu(&ctx, &mut ui, &audio, mute);
        assert!(find_rendered_text(&menu, "Duplicate Track").0.is_some(), "right-click on M");
        assert!(!ui.project.find_track(tid).unwrap().muted);
        assert_eq!(ui.selected_track, Some(tid));

        let menu = open_context_menu(&ctx, &mut ui, &audio, clip + egui::vec2(65.0, 0.0));
        let lock = find_rendered_text(&menu, "Lock Clip").0.expect("top clip menu");
        assert!(click_at(&ctx, &mut ui, &audio, lock).contains(&UiAction::ProjectChanged));
        let clips = &ui.project.find_track(tid).unwrap().clips;
        assert!(!clips[0].locked && clips[1].locked);
        assert_eq!(ui.selected_clip, Some(clips[1].id));

        let lane = clip + egui::vec2(12.0 * ui.pixels_per_beat, 0.0);
        let menu = open_context_menu(&ctx, &mut ui, &audio, lane);
        assert!(find_rendered_text(&menu, "Context test track · Bar 4").0.is_some());
        let create = find_rendered_text(&menu, "Create Empty MIDI Clip (2 Bars)").0.unwrap();
        assert!(click_at(&ctx, &mut ui, &audio, create).contains(&UiAction::ProjectChanged));
        let added = ui.project.find_track(tid).unwrap().clips.last().unwrap();
        assert_eq!((added.start_beat, added.length_beats), (12.0, 8.0));
        assert!(ui.project.find_track(other).unwrap().clips.is_empty());
    }

    #[test]
    fn arrange_right_click_pastes_imports_and_adds_automation_at_clicked_position() {
        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.show_library = false;
        ui.show_inspector = false;
        ui.show_bottom_dock = false;
        ui.snap_enabled = true;
        ui.snap_beats = 4.0;
        let tid = ui.project.add_track(TrackKind::Midi);
        let track = ui.project.find_track_mut(tid).unwrap();
        track.clips.push(Clip::midi("Riff", 0.0, 4.0, vec![]));
        track.automation.push(crate::automation::AutomationLane::new(crate::automation::AutomationTarget::Volume));
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let clip = find_rendered_text(&frame, "Riff").0.unwrap();
        let lane = clip + egui::vec2(ui.pixels_per_beat * 12.0, 0.0);
        let menu = open_context_menu(&ctx, &mut ui, &audio, clip);
        let copy = find_rendered_text(&menu, "Copy Clip").0.unwrap();
        assert!(!click_at(&ctx, &mut ui, &audio, copy).contains(&UiAction::ProjectChanged));
        assert_eq!(ui.clip_clipboard.as_ref().unwrap().name, "Riff");
        for (label, action) in [
            ("Import Audio (WAV / MP3) Here...", UiAction::ImportAudioAt { track: tid, beat: 12.0 }),
            ("Import MIDI Here...", UiAction::ImportMidiAt { track: Some(tid), beat: 12.0 }),
        ] {
            let menu = open_context_menu(&ctx, &mut ui, &audio, lane);
            let import = find_rendered_text(&menu, label).0.unwrap();
            assert!(click_at(&ctx, &mut ui, &audio, import).contains(&action));
        }
        let menu = open_context_menu(&ctx, &mut ui, &audio, lane);
        let paste = find_rendered_text(&menu, "Paste Clip Here").0.unwrap();
        assert!(click_at(&ctx, &mut ui, &audio, paste).contains(&UiAction::ProjectChanged));
        assert_eq!(ui.project.find_track(tid).unwrap().clips[1].start_beat, 12.0);
        let menu = open_context_menu(&ctx, &mut ui, &audio, lane + egui::vec2(0.0, 55.0));
        let add = find_rendered_text(&menu, "Add Point at Cursor").0.expect("automation lane menu");
        assert!(click_at(&ctx, &mut ui, &audio, add).contains(&UiAction::ProjectChanged));
        assert_eq!(ui.project.find_track(tid).unwrap().automation[0].points[0].beat, 12.0);
    }

    #[test]
    fn arrange_right_click_adds_tracks_in_empty_list_and_unused_timeline() {
        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.show_bottom_dock = false;
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let list = find_rendered_text(&frame, "Guitar DI").0.unwrap() + egui::vec2(0.0, 95.0);
        let timeline = find_rendered_text(&frame, "Double-click to add a MIDI clip").0.unwrap()
            + egui::vec2(0.0, 95.0);
        for (pos, label, kind) in [
            (list, "Add New Audio Track", TrackKind::Audio),
            (timeline, "Add New MIDI Track", TrackKind::Midi),
        ] {
            let count = ui.project.tracks.len();
            let menu = open_context_menu(&ctx, &mut ui, &audio, pos);
            let add = find_rendered_text(&menu, label).0.expect("background track menu");
            assert_eq!(ui.project.tracks.len(), count);
            assert!(click_at(&ctx, &mut ui, &audio, add).contains(&UiAction::ProjectChanged));
            assert_eq!(ui.project.tracks.len(), count + 1);
            assert_eq!(ui.project.tracks.last().unwrap().kind, kind);
        }
    }

    #[test]
    fn arrange_right_click_ideas_heading_and_mixer_strip_use_the_correct_menu() {
        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.workspace = WorkspaceTab::Ideas;
        ui.show_library = false;
        ui.show_inspector = false;
        ui.show_bottom_dock = false;
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let heading = find_rendered_text(&frame, "BAR / BEAT").0.unwrap();
        let menu = open_context_menu(&ctx, &mut ui, &audio, heading);
        let add = find_rendered_text(&menu, "Add New Idea Track").0.expect("list heading menu");
        assert!(click_at(&ctx, &mut ui, &audio, add).contains(&UiAction::ProjectChanged));
        assert_eq!(ui.project.tracks.last().unwrap().kind, TrackKind::Idea);

        let tid = ui.project.add_track(TrackKind::Audio);
        ui.project.find_track_mut(tid).unwrap().name = "Drum room".into();
        ui.workspace = WorkspaceTab::Mixing;
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let title = find_rendered_text(&frame, "Drum room").0.unwrap();
        let menu = open_context_menu(&ctx, &mut ui, &audio, title);
        assert!(find_rendered_text(&menu, "Duplicate Track").0.is_some());
        let escape = run_frame(&ctx, &mut ui, &audio, Some((egui::Modifiers::NONE, egui::Key::Escape)));
        assert!(!escape.contains(&UiAction::Panic));
        assert!(!egui::Popup::is_any_open(&ctx));
        let menu = open_context_menu(&ctx, &mut ui, &audio, title);
        let duplicate = find_rendered_text(&menu, "Duplicate Track").0.unwrap();
        assert!(click_at(&ctx, &mut ui, &audio, duplicate).contains(&UiAction::ProjectChanged));
        assert_eq!(ui.project.tracks.last().unwrap().name, "Drum room Copy");
    }

    #[test]
    fn audio_settings_loopback_controls_and_cache_granularity_modal_work() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let mut audio = AudioView {
            input_device: "Loopback Mic".into(),
            ..AudioView::default()
        };

        // 1. Audio Settings: idle loopback button emits RunLoopbackTest on click.
        ui.audio_settings_open = true;
        let _ = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (pos, _) = find_rendered_text(&out, "Measure Loopback");
        let btn_pos = pos.expect("Measure Loopback button should render in Audio Settings");
        let actions = click_at(&ctx, &mut ui, &audio, btn_pos);
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::RunLoopbackTest)),
            "clicking Measure Loopback should emit RunLoopbackTest, got: {actions:?}"
        );

        // 2. Audio Settings: running loopback state shows spinner & Cancel Test emits CancelLoopbackTest.
        audio.loopback_running = true;
        let (_, out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (cancel_pos, texts) = find_rendered_text(&out, "Cancel Test");
        assert!(
            texts.iter().any(|t| t.contains("Measuring round-trip latency")),
            "running loopback status label missing"
        );
        let cancel_actions = click_at(
            &ctx,
            &mut ui,
            &audio,
            cancel_pos.expect("Cancel Test button should render"),
        );
        assert!(
            cancel_actions
                .iter()
                .any(|a| matches!(a, UiAction::CancelLoopbackTest)),
            "clicking Cancel Test should emit CancelLoopbackTest"
        );

        // 3. Audio Settings: Ok measurement & Err readout render cleanly.
        audio.loopback_running = false;
        audio.loopback_result = Some(Ok(crate::recording_timing::LoopbackMeasurement {
            total_round_trip_ms: 10.67,
            recommended_offset_ms: -10.67,
            peak_correlation: 0.98,
            snr_db: 28.4,
            channel_label: "L",
            sample_rate: 48_000,
        }));
        let (_, out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        assert!(
            find_rendered_text(&out, "Round-trip: 10.67 ms").0.is_some(),
            "Ok measurement metrics should render in Audio Settings"
        );

        audio.loopback_result = Some(Err("No return signal detected".into()));
        let (_, out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        assert!(
            find_rendered_text(&out, "No return signal detected").0.is_some(),
            "Err measurement message should render in Audio Settings"
        );

        // 4. Cache Manager: granularity pills switch setting and region_summaries render.
        ui.audio_settings_open = false;
        let tid = ui.project.add_track(TrackKind::Midi);
        ui.cache_open = true;
        audio.cache_status.states = vec![(tid, "Ready".into())];
        audio
            .cache_status
            .region_summaries
            .insert(tid, "2/3 clips frozen".into());
        let _ = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        assert!(
            find_rendered_text(&out, "2/3 clips frozen").0.is_some(),
            "region cache summary should render next to track state"
        );
        let gran_y = find_rendered_text(&out, "Granularity:")
            .0
            .expect("Granularity row should render in Cache Manager")
            .y;
        let clip_pill_pos = find_exact_text_near_y(&out, "Clip", gran_y)
            .expect("Clip granularity pill should render");
        let clip_actions = click_at(&ctx, &mut ui, &audio, clip_pill_pos);
        assert_eq!(
            ui.project.cache_settings.granularity,
            crate::cache::CacheGranularity::Clip
        );
        assert!(
            clip_actions
                .iter()
                .any(|a| matches!(a, UiAction::ProjectChanged)),
            "switching cache granularity should emit ProjectChanged"
        );

        let (_, out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let sec_pill_pos = find_exact_text_near_y(&out, "Section", gran_y)
            .expect("Section granularity pill should render");
        let _ = click_at(&ctx, &mut ui, &audio, sec_pill_pos);
        assert_eq!(
            ui.project.cache_settings.granularity,
            crate::cache::CacheGranularity::Section
        );
    }

    #[test]
    fn assistant_reference_track_panel_renders_metrics_bands_and_actions() {
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let mut ui = DawUi::new();
        let audio = AudioView::default();
        let ref_profile = crate::mix_assistant::ReferenceProfile {
            name: "Studio Reference".into(),
            source_path: None,
            source_offset_seconds: None,
            source_sample_rate: 48_000,
            duration_seconds: 12.5,
            metrics: crate::mix_assistant::MixMetrics {
                peak_db: Some(-1.0),
                rms_db: Some(-12.2),
                loudness_lufs: Some(-11.4),
                crest_db: Some(8.6),
                correlation: Some(0.62),
                stereo_width: 0.36,
                bands: [0.18, 0.16, 0.14, 0.12, 0.12, 0.11, 0.10, 0.07],
                active_rms_db: Some(-12.2),
            },
            estimated_true_peak_db: Some(-0.9),
        };

        ui.project.auto_mix_settings.reference = Some(ref_profile.clone());
        ui.project.auto_mix_settings.match_strength = 0.75;
        ui.assistant_modal = crate::ui::AssistantModal::AutoMix;
        let _ = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, collapsed) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let reference_panel = find_rendered_text(&collapsed, "Reference track")
            .0
            .expect("Auto Mix reference controls should be expandable");
        let _ = click_at(&ctx, &mut ui, &audio, reference_panel);
        let (_, auto_out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        for expected in [
            "Match strength",
            "Studio Reference",
            "-11.4 LUFS",
            "-0.9 dBTP",
            "Reference spectrum",
        ] {
            assert!(
                find_rendered_text(&auto_out, expected).0.is_some(),
                "expected '{expected}' in Auto-Mix reference panel"
            );
        }
        let spectrum = find_rendered_text(&auto_out, "Reference spectrum").0.unwrap();
        let bars = auto_out.shapes.iter().filter(|clipped| {
            let egui::Shape::Rect(shape) = &clipped.shape else { return false };
            shape.fill == colors().accent
                && shape.corner_radius == egui::CornerRadius::same(2)
                && shape.rect.top() > spectrum.y
                && (shape.rect.bottom() - spectrum.y) < 75.0
        }).count();
        assert_eq!(bars, 8, "The reference spectrum shows all eight frequency bands");

        let load_pos = find_rendered_text(&auto_out, "Load audio file")
            .0
            .expect("Reference file picker should render");
        let load_actions = click_at(&ctx, &mut ui, &audio, load_pos);
        assert!(
            load_actions
                .iter()
                .any(|a| matches!(a, UiAction::LoadReferenceTrack { for_master: false })),
            "The Auto Mix file picker should request a reference"
        );

        let clear_pos = find_exact_text_near_y(&auto_out, "Clear", load_pos.y)
            .expect("Clear button should render when reference is loaded");
        let clear_actions = click_at(&ctx, &mut ui, &audio, clear_pos);
        assert!(
            clear_actions
                .iter()
                .any(|a| matches!(a, UiAction::ClearReferenceTrack { for_master: false })),
            "clicking Clear in Auto-Mix should emit ClearReferenceTrack {{ for_master: false }}"
        );

        ui.project.master_settings.reference = Some(ref_profile);
        ui.project.master_settings.match_strength = 0.80;
        ui.assistant_modal = crate::ui::AssistantModal::Master;
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let _ = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, collapsed) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let reference_panel = find_rendered_text(&collapsed, "Reference track")
            .0
            .expect("Master reference controls should be expandable");
        let _ = click_at(&ctx, &mut ui, &audio, reference_panel);
        let (_, master_out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let master_ref_y = find_rendered_text(&master_out, "Load audio file")
            .0
            .expect("Master reference file picker should render")
            .y;
        let master_clear = find_exact_text_near_y(&master_out, "Clear", master_ref_y)
            .expect("Clear button should render in Master modal");
        let master_actions = click_at(&ctx, &mut ui, &audio, master_clear);
        assert!(
            master_actions
                .iter()
                .any(|a| matches!(a, UiAction::ClearReferenceTrack { for_master: true })),
            "clicking Clear in Master should emit ClearReferenceTrack {{ for_master: true }}"
        );
    }

    #[test]
    fn empty_arrangement_guitar_di_buttons_select_one_input_without_starting_a_take() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        ui.workspace = WorkspaceTab::Arrange;
        let mut audio = AudioView { input_channels: 2, ..Default::default() };
        let _ = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let (_, output) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let label = find_rendered_text(&output, "Guitar DI").0.unwrap();
        let first = find_rendered_text(&output, "Mono 1").0.unwrap();
        let second = find_rendered_text(&output, "Mono 2").0.unwrap();
        assert!(label.y < first.y && first.y == second.y && first.x < second.x);
        assert_eq!(
            click_at(&ctx, &mut ui, &audio, second),
            vec![UiAction::AddGuitarDiTrack { input: AudioInputSource::Mono2 }],
        );
        audio.input_channels = 1;
        let (_, mono_output) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        assert!(click_at(&ctx, &mut ui, &audio, second).is_empty());
        let first = find_rendered_text(&mono_output, "Mono 1").0.unwrap();
        assert_eq!(
            click_at(&ctx, &mut ui, &audio, first),
            vec![UiAction::AddGuitarDiTrack { input: AudioInputSource::Mono1 }],
        );
    }

    #[test]
    fn pitch_shift_number_can_be_typed_in_display_units() {
        use crate::effects::{AudioEffect, EffectKind, EffectSettings};
        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.show_library = false;
        ui.show_inspector = false;
        ui.show_bottom_dock = true;
        ui.bottom_tab = BottomTab::Efek;
        let track = ui.project.add_track(TrackKind::Audio);
        ui.select_track(track);
        ui.project.find_track_mut(track).unwrap().effects.push(AudioEffect::new(EffectKind::PitchShift));
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("workspace_bottom_dock_h"), 390.0_f32));
        run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let formant = find_rendered_text(&frame, "70%").0.expect("Formant value pill");
        click_at(&ctx, &mut ui, &audio, formant);
        run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::Text("37,25%".into())]);
        let actions = run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]).0;
        let (later, view) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let effect = &ui.project.find_track(track).unwrap().effects[0];
        assert!(matches!(effect.settings, EffectSettings::PitchShift { tone_preserve, .. }
            if (tone_preserve - 0.3725).abs() < 1e-6));
        assert!(actions.contains(&UiAction::ProjectChanged) || later.contains(&UiAction::ProjectChanged));
        assert!(find_rendered_text(&view, "37.25%").0.is_some());
    }

    #[test]
    fn effect_rack_drag_inserts_on_drop_and_undo_restores_effect_ids() {
        use crate::effects::{AudioEffect, EffectKind};
        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.show_library = false;
        ui.show_inspector = false;
        ui.show_bottom_dock = true;
        ui.bottom_height = 410.0;
        ui.bottom_tab = BottomTab::Efek;
        let track = ui.project.add_track(TrackKind::Audio);
        ui.select_track(track);
        let chain = [EffectKind::Gain, EffectKind::Delay, EffectKind::Reverb].map(AudioEffect::new);
        let ids = chain.each_ref().map(|effect| effect.id);
        ui.project.find_track_mut(track).unwrap().effects = chain.to_vec();
        run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let title = |name| format!("{}  {name}", crate::phosphor::regular::DOTS_SIX_VERTICAL);
        let source = find_rendered_text(&frame, &title(EffectKind::Gain.name())).0.expect("gain card")
            + egui::vec2(108.0, 0.0);
        let end = find_rendered_text(&frame, &title("Reverb")).0.expect("reverb card")
            + egui::vec2(160.0, 0.0);
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::PointerMoved(source)]);
        run_frame_events(&ctx, &mut ui, &audio, vec![click(source, true)]);
        let (preview, ghost) = run_frame_events(&ctx, &mut ui, &audio, vec![egui::Event::PointerMoved(end)]);
        assert!(!preview.contains(&UiAction::ProjectChanged));
        assert!(find_rendered_text(&ghost, "Move Effect").0.is_some());
        let (actions, _) = run_frame_events(&ctx, &mut ui, &audio, vec![click(end, false)]);
        assert_eq!(actions.iter().filter(|a| **a == UiAction::ProjectChanged).count(), 1);
        let order = |ui: &DawUi| ui.project.find_track(track).unwrap().effects.iter().map(|fx| fx.id).collect::<Vec<_>>();
        assert_eq!(order(&ui), [ids[1], ids[2], ids[0]]);
        assert!(ui.undo());
        assert_eq!(order(&ui), ids);
        assert!(!ui.can_undo());
    }

    #[test]
    fn mono_monitor_toggle_leaves_the_project_and_undo_history_alone() {
        let ctx = egui::Context::default();
        let audio = AudioView::default();
        let mut ui = DawUi::new();
        ui.workspace = WorkspaceTab::Mixing;
        ui.show_bottom_dock = false;
        let (_, frame) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let mono = find_rendered_text(&frame, "Mono").0.unwrap();
        let before = serde_json::to_vec(&ui.project).unwrap();
        for expected in [true, false] {
            let actions = click_at(&ctx, &mut ui, &audio, mono);
            assert_eq!(ui.monitor_mono, expected);
            assert!(!actions.contains(&UiAction::ProjectChanged));
        }
        assert_eq!(serde_json::to_vec(&ui.project).unwrap(), before);
        assert!(!ui.can_undo());
    }

    #[test]
    fn signature_tone_buttons_target_the_selected_audio_track() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();
        let track = ui.project.add_track(TrackKind::Audio);
        ui.project.find_track_mut(track).unwrap().effects = crate::guitar_tones::metalcore_di();
        ui.select_track(track);
        ui.show_bottom_dock = true;
        ui.bottom_height = 380.0;
        ui.bottom_tab = BottomTab::Efek;

        let _ = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let (_, rack) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let recall = find_rendered_text(&rack, "My Tone").0.unwrap();
        assert!(click_at(&ctx, &mut ui, &audio, recall).contains(&UiAction::RecallSignatureTone { track }));

        let menu = find_rendered_text(&rack, "Guitar tone").0.unwrap();
        click_at(&ctx, &mut ui, &audio, menu);
        let (_, popup) = run_frame_events(&ctx, &mut ui, &audio, vec![]);
        let save = find_rendered_text(&popup, "Save rack as My Tone").0.unwrap();
        assert!(click_at(&ctx, &mut ui, &audio, save).contains(&UiAction::SaveSignatureTone { track }));
    }

    #[test]
    fn slice9_song_curve_editor_counterpoint_auto_modal_and_amp_cab_render_cleanly() {
        let ctx = egui::Context::default();
        let mut ui = DawUi::new();
        let audio = AudioView::default();
        ui.workspace = WorkspaceTab::Arrange;
        ui.show_library = false;
        ui.show_inspector = false;
        ui.show_bottom_dock = true;
        ui.bottom_height = 420.0;

        let tid = ui.project.add_track(crate::model::TrackKind::Midi);
        ui.project
            .find_track_mut(tid)
            .unwrap()
            .effects
            .push(crate::effects::AudioEffect::new(
                crate::effects::EffectKind::GuitarAmpCab,
            ));
        ui.selected_track = Some(tid);
        ui.selected_mixer_node = Some(crate::routing::MixerNode::Track(tid));

        let mut sec_a = crate::model::SongSection::new("Verse", 0.0, 8.0);
        sec_a.design.energy = 0.3;
        let mut sec_b = crate::model::SongSection::new("Chorus", 8.0, 8.0);
        sec_b.design.energy = 0.85;
        ui.selected_section = Some(sec_b.id);
        ui.project.sections.push(sec_a);
        ui.project.sections.push(sec_b);

        // 1) Harmony tab: Auto Key default true, Auto Modal checkbox toggles cleanly.
        ui.bottom_tab = BottomTab::Harmony;
        ui.project.harmony_generation.auto_key = true;
        ui.project.harmony_generation.auto_modal = false;
        let _ = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, harm_out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let auto_modal_pos = find_rendered_text(&harm_out, "Auto Modal")
            .0
            .expect("Auto Modal checkbox should render in Harmony tab");
        let _ = click_at(&ctx, &mut ui, &audio, auto_modal_pos);
        assert!(
            ui.project.harmony_generation.auto_modal,
            "clicking Auto Modal should enable modal center scanning"
        );

        // 2) Song tab: Counterpoint checkbox + Structure Curves + Generate Backing action.
        ui.bottom_tab = BottomTab::Song;
        let _ = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, song_out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        assert!(
            find_rendered_text(&song_out, "Structure Curves:").0.is_some(),
            "Structure Curves overview header should render in Song tab"
        );
        let tension_pill = find_rendered_text(&song_out, "Tension")
            .0
            .expect("Tension curve pill should render in Song tab");
        let _ = click_at(&ctx, &mut ui, &audio, tension_pill);
        assert!(ui.song_curve_edit_tension);

        let cp_pos = find_rendered_text(&song_out, "Counterpoint")
            .0
            .expect("Counterpoint checkbox should render in Song tab");
        let _ = click_at(&ctx, &mut ui, &audio, cp_pos);
        assert!(ui.song_include_counterpoint);

        let (_, song_out2) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let gen_pos = find_rendered_text(&song_out2, "Generate Backing")
            .0
            .expect("Generate Backing button should render in Song tab");
        let gen_actions = click_at(&ctx, &mut ui, &audio, gen_pos);
        assert!(
            gen_actions.iter().any(|a| matches!(
                a,
                UiAction::GenerateAccompaniment {
                    include_counterpoint: true,
                    ..
                }
            )),
            "clicking Generate Backing with Counterpoint enabled should emit GenerateAccompaniment {{ include_counterpoint: true }}"
        );

        // 3) Effects tab: GuitarAmpCab renders cabinet pills and knobs cleanly.
        ui.bottom_tab = BottomTab::Efek;
        let _ = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        let (_, fx_out) = run_frame_events(&ctx, &mut ui, &audio, Vec::new());
        for expected in ["1x12 Combo", "4x12 Stack", "Gain", "CabDark"] {
            assert!(
                find_rendered_text(&fx_out, expected).0.is_some(),
                "expected '{expected}' in GuitarAmpCab card"
            );
        }
    }
}
